mod behind;
mod line;
mod operand;
mod selection;

use crate::cursor::{At, Cursor, stops, stops_at, valid};
use crate::result::Results;
use crate::row::{self, Row};
use crate::tree::{
    Path, bracket, child, child_mut, get, get_mut, has_base, has_sign, holds, infix_op, is_big,
    is_infix, is_postfix, is_prefix, needed, parens, replace,
};
use crate::{Cells, Command};
use hypatia_model::{
    Expr, Ident, Label, MAX_DEPTH, Op, Side, imag_literal, is_number, number_or_name, strength,
};

#[derive(Debug, Clone)]
pub struct Editor {
    expr: Expr,
    cursor: Cursor,
    /// Where the selection began and where it was extended to.
    range: Option<(Cursor, Cursor)>,
    /// The selection began at its start: what is typed goes in front of it.
    from_start: bool,
    /// Backspace has selected the arguments of a call; once more deletes them.
    arguments: bool,
    /// What the formula shows behind `=` and `→`.
    results: Results,
    /// Backspace or Delete has marked the `=` or `→` with its result; once more takes it away.
    marked: bool,
    /// The last command would have made the formula too deep.
    refused: bool,
    undo: Vec<(Expr, Cursor)>,
    redo: Vec<(Expr, Cursor)>,
}

const MAX_UNDO: usize = 500;

/// What a command does while the cursor is in or on a result.
enum Behind {
    /// The same as elsewhere.
    Usual,
    /// The same as behind the whole; if that changes nothing the cursor stays where it was.
    FromItsEnd,
    /// Nothing more.
    Nothing,
    /// The result is gone, and the command goes on behind what was in front of it. With what was before.
    Deleted((Expr, Cursor)),
}

/// Whether a name can hold this character.
pub fn name_char(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(c, '_' | '?' | '∞' | '\'' | '°' | ';' | '#' | '&' | '$' | '~' | '@' | '€' | '§')
}

fn greek(c: char) -> Option<char> {
    const LATIN: &str = "abgdezhqiklmnxoprstufcywvjABGDEZHQIKLMNXOPRSTUFCYW";
    const GREEK: &str = "αβγδεζηθικλμνξοπρστυφχψωςϑΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ";
    let find =
        |from: &str, to: &str| from.chars().position(|x| x == c).and_then(|i| to.chars().nth(i));
    find(LATIN, GREEK).or_else(|| find(GREEK, LATIN))
}

/// Whether keyword lines are only over arrows and every limit has its three parts: anything else could not
/// be saved. `command`: `e` stands over an arrow.
fn sound(e: &Expr, command: bool) -> bool {
    match e {
        Expr::Stack(_) if !command => false,
        Expr::Apply { op: Op::Limit(_), args } if args.len() != 3 => false,
        Expr::SymEval { expr, command, result } => {
            sound(expr, false)
                && command.as_ref().is_none_or(|c| sound(c, true))
                && result.as_ref().is_none_or(|r| sound(r, false))
        }
        e => e.parts().all(|p| sound(p, false)),
    }
}

fn insert_at(s: &mut String, i: usize, c: char) {
    let at = s.char_indices().nth(i).map_or(s.len(), |(b, _)| b);
    s.insert(at, c);
}

fn remove_at(s: &mut String, i: usize) {
    if let Some((at, _)) = s.char_indices().nth(i) {
        s.remove(at);
    }
}

fn split_at(s: &str, i: usize) -> (String, String) {
    (s.chars().take(i).collect(), s.chars().skip(i).collect())
}

fn len(s: &str) -> usize {
    s.chars().count()
}

impl Editor {
    /// Cursor at the end.
    pub fn new(expr: Expr) -> Self {
        let mut e = Self {
            expr,
            cursor: Cursor { path: vec![], at: At::Hole },
            range: None,
            from_start: false,
            arguments: false,
            results: Results::default(),
            marked: false,
            refused: false,
            undo: vec![],
            redo: vec![],
        };
        e.go_end(&[]);
        e.settle();
        e
    }

    pub fn expr(&self) -> &Expr {
        &self.expr
    }

    pub fn cursor(&self) -> &Cursor {
        &self.cursor
    }

    pub fn is_empty(&self) -> bool {
        self.expr == Expr::Placeholder
    }

    /// Put the cursor at one of the [`stops`] or restore a selection; anything else is ignored.
    pub fn set_cursor(&mut self, c: Cursor) {
        // In a result it may be right only once the result is there: see `set_results`.
        if valid(&self.expr, &c) || self.is_behind(&c) {
            self.cursor = c;
            self.range = None;
            self.unmark();
        }
    }

    /// Returns whether the expression changed.
    pub fn run(&mut self, command: &Command) -> bool {
        use Command::{Expand, Left, NotYet, Right, SelectAll, SelectLeft, SelectRight};
        self.refused = false;
        self.settle();
        // With a selection Strg+→ is → and Strg+← leaves it.
        let command = match command {
            Command::OperandRight if self.selection().is_some() => &Right,
            Command::OperandLeft if self.selection().is_some() => return false,
            c => c,
        };
        let start = self.cursor.clone();
        let mut back = false;
        let deleted = match self.in_result(command) {
            Behind::Nothing => return false,
            Behind::Deleted(before) => Some(before),
            Behind::Usual => None,
            Behind::FromItsEnd => {
                back = true;
                None
            }
        };
        if !matches!(
            command,
            SelectLeft | SelectRight | Expand | SelectAll | Left | Right | NotYet(_)
        ) {
            self.range = None;
        }
        match command {
            Command::Undo => return self.travel(true),
            Command::Redo => return self.travel(false),
            _ => {}
        }
        // Taking the result away and what is typed then are one step.
        let taken = deleted.is_some();
        let before = deleted.unwrap_or_else(|| (self.expr.clone(), start.clone()));
        let arguments = std::mem::take(&mut self.arguments);
        // What is typed over them takes their place.
        if arguments && matches!(command, Command::Char(_) | Command::Infix(_)) {
            self.delete_arguments();
        }
        match command {
            Command::Backspace | Command::Delete if taken => {}
            Command::Backspace | Command::Delete if arguments => self.delete_arguments(),
            // Only no longer selected (recorded).
            Command::Left | Command::Right if arguments => self.go_end(&self.cursor.path.clone()),
            _ if self.on_define() && self.at_define(command) => {}
            Command::Char(c) => self.char(*c),
            Command::Infix(_) if self.cursor.at == At::Sign => {}
            Command::Infix(_) if self.cursor.at == At::Op && is_big(self.node()) => {}
            Command::Infix(Op::Scale) => self.scaling(),
            Command::Infix(op) => {
                if self.step_off_bracket() {
                    self.infix(*op);
                }
            }
            Command::Template(op) => self.template(*op),
            Command::Symbolic => self.symbolic(),
            Command::NewLine if self.in_matrix().is_some() => self.matrix_grow(false),
            Command::NewLine => self.new_line(),
            Command::Matrix => self.matrix_of(1, 1),
            Command::MatrixOf(rows, cols) => self.matrix_of(*rows, *cols),
            Command::Cells(c) => self.cells(*c),
            Command::Function(name, places) => self.function(name, *places),
            Command::Keyword(k) => self.keyword(k),
            Command::NewColumn => self.matrix_grow(true),
            Command::Tab => self.matrix_tab(),
            Command::Up | Command::Down => {}
            Command::Transpose | Command::Prime if self.cursor.at == At::Close => {
                let prime = *command == Command::Prime;
                self.cursor.at = At::Right;
                self.behind_operand(if prime { Op::FunctionDerivative } else { Op::Transpose });
            }
            Command::Subscript
            | Command::Greek
            | Command::Not
            | Command::Prime
            | Command::Transpose
            | Command::Conjugate
            | Command::MatrixColumn
            | Command::MatrixRow
                if matches!(
                    self.cursor.at,
                    At::Op | At::Comma(_) | At::Sign | At::Open | At::Close
                ) => {}
            Command::Subscript => self.subscript(),
            Command::Greek => self.greek(),
            Command::Name(n) => self.name(n),
            Command::Not if self.selected() => {}
            Command::Not => self.beside(|e| Expr::apply(Op::Not, [bracket(e, 8)])),
            Command::Prime => self.behind_operand(Op::FunctionDerivative),
            Command::Vectorize => self.over(Op::Vectorize),
            Command::Conjugate => self.over(Op::Conjugate),
            Command::Transpose => self.behind_operand(Op::Transpose),
            Command::Norm if self.cursor.at == At::Op => {
                let e = self.node().clone();
                self.put(Expr::apply(Op::Norm, [e]));
                self.cursor.path.push(0);
            }
            Command::Norm => self.beside(|e| Expr::apply(Op::Norm, [e])),
            Command::Global => self.define_everywhere(),
            Command::Comma => self.comma(false),
            Command::Index if self.cursor.at == At::Hole => {
                let base = Expr::apply(Op::Index, [Expr::Placeholder]);
                self.put(Expr::call(base, [Expr::Placeholder]));
                let base = [self.cursor.path.as_slice(), &[0]].concat();
                self.go_start(&base);
            }
            Command::Index => self.open_index(),
            Command::MatrixColumn => self.numbered(Op::Column),
            Command::MatrixRow => self.numbered(Op::Row),
            Command::Left => self.step(-1),
            Command::Right => self.step(1),
            Command::OperandLeft => self.go_beside(false),
            Command::OperandRight => self.go_beside(true),
            Command::Home => self.go_start(&[]),
            Command::End => self.go_end(&[]),
            Command::Backspace => self.backspace(),
            Command::Delete => self.delete(),
            Command::Expand
                if matches!((self.node(), self.cursor.at), (Expr::Str(_), At::Base(_))) =>
            {
                self.char(' ')
            }
            Command::Expand => self.expand(),
            Command::SelectAll => {
                self.remember_start();
                self.cursor = Cursor { path: vec![], at: At::Whole };
            }
            Command::SelectLeft => self.extend(-1),
            Command::SelectRight => self.extend(1),
            Command::LeafStart => self.go_leaf(false),
            Command::LeafEnd => self.go_leaf(true),
            Command::Paste(e) => self.paste(e),
            Command::Undo | Command::Redo | Command::Plot | Command::NotYet(_) => {}
        }
        self.drop_empty_indexes();
        // Brackets around keywords, for example.
        if !sound(&self.expr, false) && sound(&before.0, false) {
            (self.expr, self.cursor) = before;
            self.settle();
            return false;
        }
        // It could not be opened again.
        if self.expr.deeper_than(MAX_DEPTH)
            && self.expr != before.0
            && !before.0.deeper_than(MAX_DEPTH)
        {
            (self.expr, self.cursor) = before;
            self.settle();
            self.refused = true;
            return false;
        }
        if self.expr == before.0 {
            // What does nothing in a result does not move the cursor either.
            if back {
                self.cursor = start;
            }
            self.settle();
            return false;
        }
        self.drop_stale();
        self.results = Results::default();
        self.settle();
        self.undo.push(before);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// The last command did nothing, because the formula would have become too deep.
    pub fn refused(&self) -> bool {
        self.refused
    }

    /// [`Expr::tidy`], when the formula is left.
    pub fn tidy(&mut self) -> bool {
        if !self.expr.tidy() {
            return false;
        }
        if !valid(&self.expr, &self.cursor) {
            self.go_end(&[]);
        }
        true
    }

    /// Whether Strg+Y brings something back.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    fn travel(&mut self, back: bool) -> bool {
        let (from, to) =
            if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some((e, c)) = from.pop() else { return false };
        to.push((std::mem::replace(&mut self.expr, e), std::mem::replace(&mut self.cursor, c)));
        self.results = Results::default();
        true
    }

    /// A symbolic result no longer fits once something inside its statement changed.
    fn drop_stale(&mut self) {
        for n in 0..=self.cursor.path.len() {
            if let Some(Expr::SymEval { result, .. }) =
                get_mut(&mut self.expr, &self.cursor.path[..n])
            {
                *result = None;
            }
        }
    }

    // --- moving ---------------------------------------------------------------------------

    fn node(&self) -> &Expr {
        get(&self.expr, &self.cursor.path).unwrap_or(&self.expr)
    }

    fn go_start(&mut self, path: &[usize]) {
        if let Some(c) = get(&self.expr, path).and_then(|e| stops_at(e, path).first().cloned()) {
            self.cursor = c;
        }
    }

    fn go_end(&mut self, path: &[usize]) {
        if let Some(c) = get(&self.expr, path).and_then(|e| stops_at(e, path).last().cloned()) {
            self.cursor = c;
        }
    }

    /// To one end of operand `i` of the line at the cursor's path.
    fn go_operand(&mut self, i: usize, end: bool) {
        let Some(p) = row::flatten(self.node()).paths.get(i).cloned() else { return };
        let path = [self.cursor.path.as_slice(), &p].concat();
        if end { self.go_end(&path) } else { self.go_start(&path) }
    }

    fn go_leaf(&mut self, end: bool) {
        if matches!(self.cursor.at, At::Base(_) | At::Sub(_)) {
            let path = self.cursor.path.clone();
            if end { self.go_end(&path) } else { self.go_start(&path) }
        }
    }

    // --- typing ---------------------------------------------------------------------------

    /// Whether the cursor is on the `:=` of a definition.
    fn on_define(&self) -> bool {
        self.cursor.at == At::Op && matches!(self.node(), Expr::Define { .. })
    }

    /// On `:=` an operator takes its place, `=` and `→` work out the right side, deleting joins
    /// both sides; nothing else happens. False if `command` is none of the editor's changes.
    fn at_define(&mut self, command: &Command) -> bool {
        let op = match command {
            Command::Char(c) => match c {
                '+' => Op::Plus,
                '-' | '−' => Op::Minus,
                '*' | '·' => Op::Mult,
                '<' => Op::Less,
                '>' => Op::Greater,
                '/' => Op::Div,
                '^' => Op::Pow,
                '\\' => Op::NthRoot,
                '[' => Op::Index,
                '=' => {
                    self.cursor.path = vec![1];
                    self.evaluate();
                    return true;
                }
                _ => return true,
            },
            Command::Infix(op) => *op,
            Command::Symbolic => {
                self.cursor.path = vec![1];
                self.symbolic();
                return true;
            }
            Command::Backspace | Command::Delete => {
                self.join_parts(&[], 1);
                return true;
            }
            Command::Left
            | Command::Right
            | Command::OperandLeft
            | Command::OperandRight
            | Command::Home
            | Command::End
            | Command::Expand
            | Command::SelectAll
            | Command::SelectLeft
            | Command::SelectRight
            | Command::LeafStart
            | Command::LeafEnd => return false,
            _ => return true,
        };
        let Expr::Define { lhs, rhs, .. } = &self.expr else { return true };
        // With a result behind it the right side is no operand.
        if matches!(**rhs, Expr::Eval { .. } | Expr::SymEval { .. }) {
            return true;
        }
        let (a, b) = ((**lhs).clone(), (**rhs).clone());
        if op == Op::Index {
            self.expr = Expr::call(Expr::apply(Op::Index, [a]), [b]);
            self.cursor = Cursor { path: vec![], at: At::Op };
        } else if infix_op(op) {
            let min = row::op_strength(op);
            let (mut r, mut right) = (row::flatten(&a), row::flatten(&bracket(b, min)));
            let i = r.ops.len();
            r.ops.push(op);
            r.operands.append(&mut right.operands);
            r.ops.append(&mut right.ops);
            // Stay on the operator.
            self.expr = row::build(r);
            let mut p = row::flatten(&self.expr).paths.get(i + 1).cloned().unwrap_or_default();
            while p.pop() == Some(0) {}
            self.cursor = Cursor { path: p, at: At::Op };
        } else {
            let a = if op == Op::Pow { power_base(a) } else { a };
            self.expr = Expr::apply(op, [a, b]);
            self.cursor = Cursor { path: vec![], at: At::Op };
        }
        true
    }

    /// In the name (or the name and parameters) being defined, but not in an index of it:
    /// operators have no place there.
    fn in_defined_name(&self) -> bool {
        let (Expr::Define { lhs, .. }, Some(0)) = (&self.expr, self.cursor.path.first()) else {
            return false;
        };
        match &**lhs {
            Expr::Id { .. } | Expr::Placeholder => true,
            Expr::Call { func, args } => {
                !hypatia_model::is_index(func)
                    && args.iter().all(|a| matches!(a, Expr::Id { .. } | Expr::Placeholder))
            }
            _ => false,
        }
    }

    /// The name being defined becomes the parameter of a function still to be named.
    fn name_to_parameter(&mut self, at: At) {
        let id = self.node().clone();
        self.put(Expr::call(Expr::Placeholder, [id]));
        self.cursor = Cursor { path: vec![0, 1], at };
    }

    /// In the place behind the point of a limit: from which side it goes there.
    fn set_side(&mut self, side: Side) {
        if let Some(Expr::Apply { op: Op::Limit(s), .. }) =
            get_mut(&mut self.expr, &self.cursor.path)
        {
            *s = side;
        }
    }

    fn char(&mut self, c: char) {
        if let (Expr::Str(_), At::Base(i)) = (self.node(), self.cursor.at) {
            if let Some(Expr::Str(s)) = get_mut(&mut self.expr, &self.cursor.path) {
                insert_at(s, i, c);
                self.cursor.at = At::Base(i + 1);
            }
            return;
        }
        // On an operator only another operator (or a whole statement) does something; on the sign
        // of an integral or a sum nothing does.
        // `²` and `³` go through the same guards as `^`.
        let (c, digit) = match c {
            '²' => ('^', Some('2')),
            '³' => ('^', Some('3')),
            c => (c, None),
        };
        // On the sign of a template: something around all of it.
        let limit = matches!(self.node(), Expr::Apply { op: Op::Limit(_), .. });
        if is_big(self.node())
            && (self.cursor.at == At::Op || self.cursor.at == At::Sign && !limit)
            && matches!(c, '(' | ')' | '|')
        {
            return if c == '|' { self.abs_of_line() } else { self.bracket_line() };
        }
        if self.cursor.at == At::Sign {
            match c {
                '+' => self.set_side(Side::Right),
                '-' | '−' => self.set_side(Side::Left),
                // Everything before the cursor is one statement also there.
                '=' => self.evaluate(),
                _ => {}
            }
            return;
        }
        if matches!(self.cursor.at, At::Comma(_)) && !"+-−*·<>=/^\\[".contains(c)
            || self.cursor.at == At::Op
                && (is_big(self.node()) || !"+-−*·<>=:/^()\\[|,".contains(c))
        {
            return;
        }
        if self.variable_char(c) {
            return;
        }
        // The empty place for the index of a root.
        if self.cursor.at == At::Open
            && let Expr::Apply { op: Op::Sqrt, args } = self.node()
        {
            if c.is_ascii_digit() || name_char(c) {
                let index = if c.is_ascii_digit() { Expr::real(c) } else { Expr::id(c) };
                let root = Expr::apply(Op::NthRoot, [index, args[0].clone()]);
                self.put(root);
                self.cursor.path.push(0);
                self.cursor.at = At::Base(1);
            }
            return;
        }
        if self.at_closing_bracket(c) {
            return;
        }
        if matches!(self.cursor.at, At::Open | At::Close)
            && (!"+-−*·<>=:/^!%,".contains(c) || !self.step_off_bracket())
        {
            return;
        }
        // At the start of the name being defined (`Home` on `a := 1`) Mathcad takes no digit or
        // operator, and `(` still makes a function definition (recorded).
        let param = matches!(&self.expr, Expr::Define { lhs, .. }
            if matches!(&**lhs, Expr::Call { func, .. } if **func == Expr::Placeholder));
        if self.cursor.at == At::Base(0)
            && (self.cursor.path == [0] || param && self.cursor.path == [0, 1])
            && matches!(self.node(), Expr::Id { .. })
            && matches!(self.expr, Expr::Define { .. })
        {
            if c == '(' && !param {
                return self.name_to_parameter(At::Base(0));
            } else if c.is_ascii_digit() || !name_char(c) {
                return;
            }
        }
        if !matches!(self.cursor.at, At::Whole | At::Run(..)) && self.in_defined_name() {
            let one_name = self.cursor.path == [0];
            match c {
                '(' if one_name && self.cursor.at == At::Hole => {
                    self.put(Expr::call(Expr::Placeholder, [Expr::Placeholder]));
                    self.cursor = Cursor { path: vec![0, 1], at: At::Hole };
                    return;
                }
                ')' if one_name && matches!(self.node(), Expr::Id { .. }) => {
                    return self.name_to_parameter(self.cursor.at);
                }
                c if c.is_ascii_digit() && self.cursor.at == At::Hole => return,
                '(' | ')' | '[' | ',' | '=' | ':' | '.' => {}
                c if name_char(c) => {}
                _ => return,
            }
        }
        match c {
            '+' => self.infix(Op::Plus),
            '-' | '−' => self.minus(),
            '*' | '·' => self.infix(Op::Mult),
            '<' => self.infix(Op::Less),
            '>' if self.upgrade(Op::Less, Op::NotEqual) => {}
            '>' => self.infix(Op::Greater),
            '=' if self.upgrade(Op::Less, Op::LessOrEqual) => {}
            '=' if self.upgrade(Op::Greater, Op::GreaterOrEqual) => {}
            // Under a sum sign `=` gives the start value: `i = 1`.
            '=' if self.in_range_place() => self.infix(Op::Equal),
            '=' => self.evaluate(),
            ':' => self.define(),
            '/' => self.in_two(Op::Div),
            '^' => match digit {
                Some(d) => self.power_typed(d),
                None => self.in_two(Op::Pow),
            },
            '!' => self.behind_operand(Op::Factorial),
            '(' => self.open(),
            '[' => self.open_index(),
            ')' => self.close(),
            ',' => self.comma(true),
            '\\' if self.cursor.at == At::Hole => self.wrap(|e| Expr::apply(Op::Sqrt, [e])),
            '\\' => self.in_two(Op::NthRoot),
            '|' if self.cursor.at == At::Op => {
                self.abs_of_line();
            }
            '|' if self.close_abs() => {}
            '|' => self.beside(|e| Expr::apply(Op::Abs, [e])),
            '%' => self.behind_operand(Op::Percent),
            '"' if self.cursor.at == At::Hole => {
                self.put(Expr::Str(String::new()));
                self.cursor.at = At::Base(0);
            }
            c if c.is_ascii_digit() || c == '.' || name_char(c) => self.glyph(c),
            _ => {}
        }
    }

    /// Make selected neighbours one operand, selected as a whole. It has no brackets yet, even
    /// where it needs them: for a command that replaces it or puts something around it.
    fn gather(&mut self) {
        let At::Run(i, j) = self.cursor.at else { return };
        let top = self.cursor.path.clone();
        let mut r = row::flatten(self.node());
        let inner = row::build(row::part(r.clone(), i, j));
        r.operands.splice(i..=j, [Expr::Placeholder]);
        r.ops.drain(i..j);
        replace(&mut self.expr, &top, row::build(r));
        let p = get(&self.expr, &top).and_then(|e| row::flatten(e).paths.get(i).cloned());
        let path = [top.as_slice(), &p.unwrap_or_default()].concat();
        replace(&mut self.expr, &path, inner);
        self.cursor = Cursor { path, at: At::Whole };
    }

    /// Into an empty place or over the selection; elsewhere nothing happens, as in Mathcad.
    /// What is pasted continues the line where that keeps its value (`4 + 2 + 3`), else it gets
    /// brackets (`4 * (2 + 3)`).
    fn paste(&mut self, e: &Expr) {
        if !matches!(self.cursor.at, At::Hole | At::Whole | At::Run(..)) {
            return;
        }
        let (parent, i) = match self.cursor.path.split_last() {
            Some((&i, up)) => (get(&self.expr, up), i),
            None => (None, 0),
        };
        // A run may be all but a part of a statement's line, never the statement itself.
        let fits = match (e, parent) {
            _ if matches!(self.cursor.at, At::Run(..)) => strength(e) > 1,
            (_, None) => true,
            (Expr::Define { .. }, _) => false,
            (Expr::Eval { .. } | Expr::SymEval { .. }, Some(Expr::Define { .. })) => i == 1,
            (Expr::Eval { .. } | Expr::SymEval { .. }, _) => false,
            (Expr::Sequence(_), p) => i == 1 && matches!(p, Some(Expr::SymEval { .. })),
            (e, Some(Expr::Call { .. })) if i == 0 => matches!(e, Expr::Id { .. }),
            _ => true,
        };
        if !fits {
            return;
        }
        self.gather();
        self.put(Expr::Placeholder);
        let path = self.cursor.path.clone();
        let top = row::root_of(&self.expr, &path);
        let mut r = get(&self.expr, &top).map(row::flatten).unwrap_or_else(|| row::flatten(e));
        let at = r.paths.iter().position(|p| *p == path[top.len()..]);
        let Some(i) = at.filter(|_| r.operands.len() > 1) else {
            let min = path.split_last().and_then(|(&i, up)| Some(needed(get(&self.expr, up)?, i)));
            self.put(bracket(e.clone(), min.unwrap_or(0)));
            return self.go_end(&path);
        };
        let s = strength(e);
        let left = i.checked_sub(1).map(|l| r.ops[l]).is_none_or(|l| {
            let joins = matches!(l, Op::Plus | Op::Mult | Op::And | Op::Or);
            s > row::op_strength(l) || joins && s == row::op_strength(l)
        });
        let right = r.ops.get(i).is_none_or(|o| s >= row::op_strength(*o));
        let mut last = i;
        if is_infix(e) && left && right {
            last = splice(&mut r, i, e);
        } else {
            let l = i.checked_sub(1).map_or(0, |l| row::op_strength(r.ops[l]) + 1);
            let o = r.ops.get(i).map_or(0, |o| row::op_strength(*o));
            r.operands[i] = bracket(e.clone(), l.max(o));
        }
        replace(&mut self.expr, &top, row::build(r));
        self.cursor.path = top;
        self.go_operand(last, true);
    }

    /// What goes on behind the closing bracket of a pair, a matrix or `|x|` as soon as the cursor is on
    /// it, and what a bracket typed there does (recorded, set 35). True if that was all.
    fn at_closing_bracket(&mut self, c: char) -> bool {
        let bracket = matches!(c, '(' | ')');
        let on = self.cursor.at == At::Close;
        match self.node() {
            // `max(|x|` with `)`: a bracket that closes takes the bar's place.
            Expr::Apply { op: Op::Abs | Op::Norm, args }
                if bracket && (on || c == '(' && self.cursor.at == At::Right) =>
            {
                let inner = Expr::Parens(Box::new(args[0].clone()));
                self.put(inner);
                self.cursor.at = At::Right;
                return true;
            }
            Expr::Matrix { .. } if on && c == ')' => {
                let inner = Expr::Parens(Box::new(self.node().clone()));
                self.put(inner);
                self.cursor.at = At::Right;
                return true;
            }
            Expr::Matrix { .. } if on && c == '(' => self.cursor.at = At::Right,
            Expr::Apply { op: Op::Abs | Op::Norm, .. } if on && c == '|' => {}
            Expr::Apply { op: Op::Abs | Op::Norm, .. } if on && c == '[' => {
                let path = [self.cursor.path.as_slice(), &[1]].concat();
                let base = self.node().clone();
                self.put(Expr::call(Expr::apply(Op::Index, [base]), [Expr::Placeholder]));
                self.go_start(&path);
                return true;
            }
            _ if on && c == '|' => {
                self.cursor.at = At::Right;
                self.infix(Op::Scale);
                if self.cursor.at == At::Hole {
                    self.wrap(|e| Expr::apply(Op::Abs, [e]));
                }
                return true;
            }
            _ if on && "[\\".contains(c) => self.cursor.at = At::Right,
            _ => {}
        }
        false
    }

    /// What is typed on a bracket goes outside of it. False where there is no place for it.
    fn step_off_bracket(&mut self) -> bool {
        match (self.cursor.at, self.node()) {
            (At::Close, _) => self.cursor.at = At::Right,
            (
                At::Open,
                Expr::Parens(_) | Expr::Matrix { .. } | Expr::Apply { op: Op::Abs | Op::Norm, .. },
            ) => self.cursor.at = At::Left,
            // At a function's bracket it is the same as behind the name.
            (At::Open, Expr::Call { .. }) => self.off_call(),
            (At::Open, _) => return false,
            _ => {}
        }
        true
    }

    /// Put the contents of the brackets or root at the cursor's path in its place. They continue
    /// the line as if typed: `2*(a+b)` becomes `2*a+b`.
    fn unwrap(&mut self, end: bool) {
        let path = self.cursor.path.clone();
        let inner = match self.node() {
            Expr::Parens(e) => (**e).clone(),
            Expr::Apply {
                op: Op::Sqrt | Op::Abs | Op::Norm | Op::Vectorize | Op::Conjugate,
                args,
            } if args.len() == 1 => args[0].clone(),
            _ => return,
        };
        self.put(Expr::Placeholder);
        let top = row::root_of(&self.expr, &path);
        let r = get(&self.expr, &top).map(row::flatten);
        if let Some(mut r) = r
            && let Some(i) = r.paths.iter().position(|p| *p == path[top.len()..])
            && r.operands.len() > 1
        {
            let last = splice(&mut r, i, &inner);
            replace(&mut self.expr, &top, row::build(r));
            self.cursor.path = top;
            self.go_operand(if end { last } else { i }, end);
        } else {
            self.put(inner);
            if end {
                self.go_end(&path)
            } else {
                self.go_start(&path)
            }
            self.fit(&path);
        }
    }

    /// Replace the current node.
    fn put(&mut self, e: Expr) {
        let path = self.cursor.path.clone();
        replace(&mut self.expr, &path, e);
    }

    fn glyph(&mut self, c: char) {
        if matches!(self.cursor.at, At::Op | At::Comma(_) | At::Sign | At::Open | At::Close) {
            return;
        }
        self.gather();
        let digit = c.is_ascii_digit() || c == '.';
        // `v[7]` with the cursor behind `v`: Mathcad takes no digit there.
        if digit
            && matches!(self.cursor.at, At::Base(i) if i > 0)
            && let Some((&0, up)) = self.cursor.path.split_last()
            && matches!(get(&self.expr, up), Some(Expr::Apply { op: Op::Index, .. }))
        {
            return;
        }
        let fresh = if digit { Expr::real(c) } else { Expr::id(c) };
        match (self.node(), self.cursor.at) {
            (Expr::Placeholder, _) | (_, At::Whole) => {
                let path = self.cursor.path.clone();
                self.put(fresh);
                self.go_end(&path);
            }
            // `0..5`, `a..b`: the second dot after a dot makes a range, where there can be one.
            (Expr::Real(s), At::Base(i)) if c == '.' && i == len(s) && s.ends_with('.') => {
                if self.takes_range() {
                    self.remove_char(i - 1, false);
                    self.range_op();
                }
            }
            (Expr::Id { name, .. }, At::Base(i))
                if c == '.'
                    && i == len(&name.base)
                    && name.sub.is_none()
                    && name.base.ends_with('.') =>
            {
                if self.takes_range() {
                    self.remove_char(i - 1, false);
                    self.range_op();
                }
            }
            (Expr::Id { name, .. }, At::Sub(i))
                if c == '.'
                    && name.sub.as_deref().is_some_and(|s| i == len(s) && s.ends_with('.')) =>
            {
                if self.takes_range() {
                    self.remove_char(i - 1, true);
                    self.range_op();
                }
            }
            // `0.5.` waits for the second dot of `0.5..2`.
            (Expr::Real(s), At::Base(i))
                if c == '.'
                    && i == len(s)
                    && s.matches('.').count() == 1
                    && !s.contains(['e', 'E']) =>
            {
                if let Some(Expr::Real(s)) = get_mut(&mut self.expr, &self.cursor.path) {
                    insert_at(s, i, c);
                    self.cursor.at = At::Base(i + 1);
                }
            }
            (Expr::Real(s), At::Base(_)) if digit && s.matches('.').count() > 1 => {}
            (Expr::Real(s), At::Base(_)) if c == '.' && s.contains('.') => {}
            // `1e-9` stays a number.
            (Expr::Real(s), At::Base(i)) if digit && s.contains(['e', 'E']) => {
                let mut s = s.clone();
                insert_at(&mut s, i, c);
                if is_number(&s) {
                    self.put(Expr::Real(s));
                    self.cursor.at = At::Base(i + 1);
                }
            }
            // In front of a number a letter makes it a name (`y2`, `x1.5`), inside one it is
            // dropped.
            (Expr::Real(s), At::Base(i)) if !digit && i < len(s) => {
                if i == 0 {
                    let name = format!("{c}{s}");
                    self.put(Expr::id(name));
                    self.cursor.at = At::Base(1);
                }
            }
            // `4i`, `2.5j`: the symbol at the end of a number makes it imaginary.
            (Expr::Real(s), At::Base(i))
                if matches!(c, 'i' | 'j')
                    && i == len(s)
                    && imag_literal(s).is_none()
                    && s.ends_with(|d: char| d.is_ascii_digit()) =>
            {
                if let Some(Expr::Real(s)) = get_mut(&mut self.expr, &self.cursor.path) {
                    insert_at(s, i, c);
                    self.cursor.at = At::Base(i + 1);
                }
            }
            // Recorded: nothing but a name can follow the symbol. A digit is dropped (`4i5` stays
            // `4i`); a letter makes the `i` part of a name, `4ix` is 4 times `ix`.
            (Expr::Real(s), At::Base(i)) if i == len(s) && imag_literal(s).is_some() => {
                if c.is_ascii_digit() {
                    return;
                }
                let Some((digits, symbol)) = imag_literal(s) else { return };
                let path = self.cursor.path.clone();
                let product = Expr::apply(Op::Scale, [Expr::real(digits), Expr::id(symbol)]);
                self.put(product);
                self.go_end(&[path.as_slice(), &[1]].concat());
                self.glyph(c);
            }
            (Expr::Real(_), At::Base(i)) if digit => {
                if let Some(Expr::Real(s)) = get_mut(&mut self.expr, &self.cursor.path) {
                    insert_at(s, i, c);
                    self.cursor.at = At::Base(i + 1);
                }
            }
            // Typed after a dot alone, a letter makes it part of the name: `.a`.
            (Expr::Real(s), At::Base(1)) if !digit && s == "." => {
                let path = self.cursor.path.clone();
                self.put(Expr::id(format!(".{c}")));
                self.go_end(&path);
            }
            // A digit at the very start of a name would make it a number: 2|x is 2 times x.
            // In front of the name `i` a number is imaginary again.
            (Expr::Id { name, .. }, At::Base(0))
                if c.is_ascii_digit()
                    && name.sub.is_none()
                    && matches!(name.base.as_str(), "i" | "j") =>
            {
                let imaginary = format!("{c}{}", name.base);
                self.put(Expr::Real(imaginary));
                self.cursor.at = At::Base(1);
            }
            (Expr::Id { .. }, At::Base(0)) if digit => self.multiply(c),
            // A name typed in front of brackets is a function's.
            (Expr::Parens(inner), At::Left) if !digit => {
                let func = Expr::Id {
                    name: Ident::new(c),
                    label: Some(Label::Function),
                    contextual: true,
                };
                let call = Expr::call(func, [(**inner).clone()]);
                self.put(call);
                self.cursor.path.push(0);
                self.cursor.at = At::Base(1);
            }
            (Expr::Id { .. }, at) => {
                if let Some(Expr::Id { name, label, contextual }) =
                    get_mut(&mut self.expr, &self.cursor.path)
                {
                    (*label, *contextual) = (None, false);
                    match at {
                        At::Sub(i) => {
                            insert_at(name.sub.get_or_insert_default(), i, c);
                            self.cursor.at = At::Sub(i + 1);
                        }
                        At::Base(i) => {
                            insert_at(&mut name.base, i, c);
                            self.cursor.at = At::Base(i + 1);
                        }
                        _ => {}
                    }
                }
            }
            // After a result nothing can be typed.
            (Expr::Eval { .. } | Expr::SymEval { .. }, _) => {}
            _ => self.multiply(c),
        }
    }

    /// The arrow of vectorize or the bar of the conjugate: over what is selected, else as a new
    /// factor beside the cursor.
    fn over(&mut self, op: Op) {
        if self.in_function_name() || self.after_result() || self.in_defined_name() {
            return;
        }
        let put = |e| Expr::apply(op, [e]);
        match self.cursor.at {
            At::Hole | At::Whole | At::Run(..) => self.wrap(put),
            _ => {
                if self.new_factor() {
                    self.wrap(put);
                }
            }
        }
    }

    /// An empty factor beside the cursor, in between if that is inside a name.
    fn new_factor(&mut self) -> bool {
        let inside = self.splits();
        self.infix(Op::Scale);
        if inside {
            self.infix(Op::Scale);
        }
        self.cursor.at == At::Hole
    }

    /// Strg+Umschalt+U: a product without a dot, with an empty place where the cursor is.
    fn scaling(&mut self) {
        if self.splits() {
            if !self.in_function_name() && !self.in_defined_name() {
                self.new_factor();
            }
        } else if self.step_off_bracket() {
            self.infix(Op::Scale);
        }
    }

    /// `!` and `%`: behind what is before the cursor, `x!·y` in the middle of `xy`; at the start of
    /// something behind an empty place. Nothing happens where a selection began at its start.
    fn behind_operand(&mut self, op: Op) {
        if self.in_function_name() || self.after_result() || self.selected() && self.from_start {
            return;
        }
        if !self.selected() && self.cursor.at != At::Hole {
            if self.splits() {
                self.infix(Op::Scale);
                let Some((_, up)) = self.cursor.path.split_last() else { return };
                let before = [up, &[0]].concat();
                self.go_end(&before);
            } else if stops_at(self.node(), &self.cursor.path).first() == Some(&self.cursor) {
                self.infix(Op::Scale);
            }
        }
        self.wrap(|e| {
            let bare = match op {
                Op::Transpose | Op::FunctionDerivative => !is_infix(&e) && !is_prefix(&e),
                _ => !matches!(e, Expr::Apply { .. }) || is_conjugate(&e) || is_postfix(&e),
            };
            Expr::apply(op, [if bare { e } else { parens(e) }])
        });
    }

    /// `2x`, `(a)b`, `x` typed right beside a fraction: the new part is a factor, an implied product
    /// without a dot. Only `*` gives one with a dot.
    fn multiply(&mut self, c: char) {
        let before = self.cursor.clone();
        self.infix(Op::Scale);
        if self.cursor != before {
            self.glyph(c);
        }
    }

    /// The word or number that is all of the formula: a space makes a text of it.
    pub fn word(&self) -> Option<String> {
        match &self.expr {
            Expr::Id { name, .. } if name.sub.is_none() => Some(name.base.clone()),
            Expr::Real(s) => Some(s.clone()),
            _ => None,
        }
    }

    fn name(&mut self, n: &str) {
        n.chars().for_each(|c| self.glyph(c));
    }

    /// In the name of a called function only names make sense.
    fn in_function_name(&self) -> bool {
        let Some((&0, up)) = self.cursor.path.split_last() else { return false };
        matches!(get(&self.expr, up), Some(Expr::Call { .. })) && self.cursor.at != At::Base(0)
    }

    /// After `=` or `→` results only moving makes sense.
    fn after_result(&self) -> bool {
        matches!(self.node(), Expr::Eval { .. } | Expr::SymEval { .. } | Expr::Define { .. })
    }

    /// The body of a sum, a product or a derivative holds only what binds tighter than `+`: a sum or
    /// a comparison typed at its end goes around the whole template (recorded: `Σ 2·k + 1` is the
    /// sum of `2·k`, plus 1), and so does one typed after the variable of an integral. An integral
    /// takes everything up to its `d`.
    fn out_of_body(&self, mut top: Path, op: Op) -> Path {
        // A product's body also lets go of `·` (recorded: `Π k·2` is the product of `k`, times 2).
        while let Some((&i, up)) = top.split_last()
            && let Some(Expr::Apply { op: template, .. }) = get(&self.expr, up)
            && let leaves = match (i, template) {
                (2, Op::Product) => row::op_strength(op) <= 5 || op == Op::Mult,
                (2, Op::Summation | Op::Derivative | Op::PartDerivative | Op::Limit(_))
                | (3, Op::Integral) => row::op_strength(op) <= 5,
                _ => false,
            }
            && leaves
        {
            top = row::root_of(&self.expr, up);
        }
        top
    }

    /// The line around the operator the cursor is on, and which of its operators that is.
    fn on_operator(&self) -> Option<(Path, Row, usize)> {
        if self.cursor.at != At::Op {
            return None;
        }
        let path = &self.cursor.path;
        let mut n = path.len();
        while n > 0 {
            let (parent, node) = (get(&self.expr, &path[..n - 1])?, get(&self.expr, &path[..n])?);
            if !is_infix(parent) || holds(node) < needed(parent, path[n - 1]) {
                break;
            }
            n -= 1;
        }
        let r = row::flatten(get(&self.expr, &path[..n])?);
        let right = [&path[n..], &[1]].concat();
        let i = r.paths.iter().position(|p| p.starts_with(&right))?.checked_sub(1)?;
        Some((path[..n].to_vec(), r, i))
    }

    /// Backspace at the start of a denominator, an exponent, an argument or the right side of
    /// `:=` joins it to what is before it, as if an operator stood there. At the start of
    /// brackets or a root it takes those away.
    fn join_back(&mut self) -> bool {
        for n in (0..self.cursor.path.len()).rev() {
            let (up, k) = (self.cursor.path[..n].to_vec(), self.cursor.path[n]);
            let here = &self.cursor.path[..=n];
            let first = get(&self.expr, here).and_then(|e| stops_at(e, here).first().cloned());
            if first.as_ref() != Some(&self.cursor) {
                return false;
            }
            if k > 0 {
                return self.join_parts(&up, k);
            }
            if matches!(
                get(&self.expr, &up),
                Some(Expr::Parens(_) | Expr::Apply { op: Op::Sqrt, .. })
            ) {
                self.cursor.path = up;
                self.unwrap(false);
                return true;
            }
        }
        false
    }

    /// Delete at the end of a numerator, a base, an argument or the left side of `:=`.
    fn join_forward(&mut self) -> bool {
        for n in (0..self.cursor.path.len()).rev() {
            let (up, k) = (self.cursor.path[..n].to_vec(), self.cursor.path[n]);
            let here = &self.cursor.path[..=n];
            let last = get(&self.expr, here).and_then(|e| stops_at(e, here).last().cloned());
            if last.as_ref() != Some(&self.cursor) {
                return false;
            }
            if self.join_parts(&up, k + 1) {
                return true;
            }
        }
        false
    }

    /// Whether the cursor is strictly inside a number or name.
    fn splits(&self) -> bool {
        match (self.node(), self.cursor.at) {
            (Expr::Real(s), At::Base(i)) => i > 0 && i < len(s),
            (Expr::Id { name, .. }, At::Base(i)) => i > 0 && i < len(&name.base),
            _ => false,
        }
    }

    /// Split the operand at the cursor, which is inside a leaf of it.
    fn split(&self, operand: &Expr, here: &[usize]) -> (Expr, Expr) {
        let At::Base(i) = self.cursor.at else { return (operand.clone(), Expr::Placeholder) };
        let mut left = operand.clone();
        let right = match get_mut(&mut left, &self.cursor.path[here.len()..]) {
            Some(Expr::Real(s)) => {
                let (a, b) = split_at(s, i);
                let whole = !s.contains(['e', 'E']);
                *s = a;
                match b.as_str() {
                    "i" | "j" => Expr::id(b),
                    _ if whole => Expr::Real(b),
                    // `1e309` falls apart.
                    _ => {
                        let first = number_or_name(s);
                        replace(&mut left, &self.cursor.path[here.len()..], first);
                        number_or_name(&b)
                    }
                }
            }
            Some(Expr::Id { name, label, contextual }) => {
                let (a, b) = split_at(&name.base, i);
                let sub = name.sub.take();
                name.base = a;
                (*label, *contextual) = (None, false);
                if sub.is_none() && b.chars().all(|c| c.is_ascii_digit()) {
                    Expr::Real(b)
                } else {
                    Expr::Id { name: Ident { base: b, sub }, label: None, contextual: false }
                }
            }
            _ => Expr::Placeholder,
        };
        (left, right)
    }

    /// Write the row back; the cursor goes to the start of operand `hole`.
    fn rebuild(&mut self, top: &Path, r: Row, hole: usize) {
        replace(&mut self.expr, top, row::build(r));
        if let Some(p) = get(&self.expr, top).and_then(|e| row::flatten(e).paths.get(hole).cloned())
        {
            self.go_start(&[top.as_slice(), p.as_slice()].concat());
        }
    }

    fn at_line_start(&self) -> bool {
        let top = row::root_of(&self.expr, &self.cursor.path);
        matches!(self.cursor.at, At::Base(_) | At::Left)
            && get(&self.expr, &top).and_then(|e| stops_at(e, &top).first().cloned()).as_ref()
                == Some(&self.cursor)
    }

    fn minus(&mut self) {
        if self.cursor.at == At::Hole {
            self.put(Expr::apply(Op::Neg, [Expr::Placeholder]));
            self.cursor.path.push(0);
        } else if self.selected() && self.from_start {
            self.step(1);
            self.minus();
        } else if self.at_line_start() {
            // Before everything else on the line it is a sign, for all of a power or a call.
            let mut path = self.cursor.path.clone();
            while let Some((0, up)) = path.split_last() {
                match get(&self.expr, up) {
                    Some(Expr::Call { .. }) => {}
                    Some(Expr::Apply {
                        op:
                            Op::Pow
                            | Op::Factorial
                            | Op::Percent
                            | Op::FunctionDerivative
                            | Op::Index
                            | Op::Transpose
                            | Op::Column
                            | Op::Row,
                        ..
                    }) => {}
                    _ => break,
                }
                path.pop();
            }
            let Some(node) = get(&self.expr, &path) else { return };
            let e = match node {
                e @ Expr::Apply { op: Op::Div, .. } => e.clone(),
                e => bracket(e.clone(), 8),
            };
            replace(&mut self.expr, &path, Expr::apply(Op::Neg, [e]));
            self.go_start(&[path.as_slice(), &[0]].concat());
        } else {
            self.infix(Op::Minus);
        }
    }

    /// `<` then `=`: turn the fresh operator into another one.
    fn upgrade(&mut self, from: Op, to: Op) -> bool {
        let Some((&1, up)) = self.cursor.path.split_last() else { return false };
        if self.cursor.at != At::Hole {
            return false;
        }
        match get_mut(&mut self.expr, up) {
            Some(Expr::Apply { op, .. }) if *op == from => {
                *op = to;
                true
            }
            _ => false,
        }
    }

    /// Replace the operand at the cursor by `f(operand)`; the cursor ends in the new node's hole
    /// or after its operand.
    fn wrap(&mut self, f: impl Fn(Expr) -> Expr) {
        if self.in_function_name() || self.after_result() {
            return;
        }
        self.gather();
        let path = self.cursor.path.clone();
        let Some(e) = get(&self.expr, &path).cloned() else { return };
        let empty = e == Expr::Placeholder;
        replace(&mut self.expr, &path, f(e));
        if empty {
            let inside = [path.as_slice(), &[0]].concat();
            self.go_start(&inside);
        } else {
            self.go_end(&path);
        }
    }

    /// The innermost matrix around the cursor: its path, and the index of the cell the cursor is in.
    fn in_matrix(&self) -> Option<(Path, usize)> {
        let path = &self.cursor.path;
        let view = self.view();
        (0..path.len()).rev().find_map(|n| {
            matches!(get(&view, &path[..n]), Some(Expr::Matrix { .. }))
                .then(|| (path[..n].to_vec(), path[n]))
        })
    }

    /// Whether the cursor is in a place of a matrix.
    pub fn in_matrix_cell(&self) -> bool {
        self.in_matrix().is_some()
    }

    fn cell_start(&mut self, mp: &[usize], r: usize, c: usize) {
        let view = self.view();
        let Some(Expr::Matrix { rows, .. }) = get(&view, mp) else { return };
        let at = [mp, &[c * rows + r]].concat();
        if let Some(c) = get(&view, &at).and_then(|e| stops_at(e, &at).first().cloned()) {
            self.cursor = c;
        }
    }

    /// A matrix of this size with the cursor in its first place. What is selected goes into that
    /// place, and the cursor behind the matrix.
    fn matrix_of(&mut self, rows: usize, cols: usize) {
        if rows == 0 || cols == 0 {
            return;
        }
        let filled = matches!(self.cursor.at, At::Whole | At::Run(..));
        if !filled && !self.empty_factor() {
            return;
        }
        self.gather();
        let path = self.cursor.path.clone();
        let mut items = vec![Expr::Placeholder; rows * cols];
        if filled {
            if self.in_function_name() || self.in_defined_name() || self.after_result() {
                return;
            }
            items[0] = self.node().clone();
        }
        self.put(Expr::Matrix { rows, cols, items });
        if filled {
            self.go_end(&path);
        } else {
            self.go_start(&[path.as_slice(), &[0]].concat());
        }
    }

    /// An empty place to put something into: the one the cursor is in, else a new factor beside it.
    fn empty_factor(&mut self) -> bool {
        if self.cursor.at == At::Hole {
            return true;
        }
        if self.in_function_name() || self.after_result() || self.in_defined_name() {
            return false;
        }
        if matches!(self.cursor.at, At::Op | At::Comma(_) | At::Sign) || !self.step_off_bracket() {
            return false;
        }
        self.new_factor()
    }

    /// A function from a menu: its name and empty places, the cursor in the first. Nothing happens
    /// with something selected (the menus are grey then in Mathcad).
    fn function(&mut self, name: &str, places: usize) {
        if matches!(self.cursor.at, At::Whole | At::Run(..)) || !self.empty_factor() {
            return;
        }
        let path = self.cursor.path.clone();
        let func =
            Expr::Id { name: Ident::new(name), label: Some(Label::Function), contextual: true };
        self.put(Expr::call(func, vec![Expr::Placeholder; places.max(1)]));
        self.go_start(&[path.as_slice(), &[1]].concat());
    }

    /// A keyword from the menu: over a new arrow, else as a line of its own after the cursor's, or
    /// before it if the cursor is at the start of the line or in front of the arrow.
    fn keyword(&mut self, k: &str) {
        if matches!(self.cursor.at, At::Whole | At::Run(..)) {
            return;
        }
        let Some(mut at) = self.statement() else { return };
        // Of several arrows the one the cursor is at.
        while matches!(get(&self.expr, &at), Some(Expr::SymEval { expr, .. })
            if matches!(**expr, Expr::SymEval { .. }))
            && self.cursor.path.starts_with(&[at.as_slice(), &[0]].concat())
        {
            at.push(0);
        }
        // These come with empty places for what they need, and the cursor in the first.
        let (word, place): (Expr, &[usize]) = match k {
            "assume" | "float" => (Expr::Sequence(vec![Expr::id(k), Expr::Placeholder]), &[1]),
            "substitute" => {
                let pair = Expr::apply(Op::Equal, [Expr::Placeholder, Expr::Placeholder]);
                (Expr::Sequence(vec![Expr::id(k), pair]), &[1, 0])
            }
            _ => (Expr::id(k), &[]),
        };
        let command = [at.as_slice(), &[1]].concat();
        match get(&self.expr, &at).cloned() {
            None | Some(Expr::Eval { .. }) => {}
            Some(Expr::SymEval { command: Some(lines), .. }) => {
                let mut lines = match *lines {
                    Expr::Stack(lines) => lines,
                    one => vec![one],
                };
                let path = &self.cursor.path;
                let before = !path.starts_with(&command);
                let line = match path.get(command.len()) {
                    Some(i) if lines.len() > 1 && !before => (*i).min(lines.len() - 1),
                    _ => 0,
                };
                let line = if lines[line] == Expr::Placeholder {
                    lines[line] = word;
                    line
                } else {
                    let own = if lines.len() > 1 {
                        [command.as_slice(), &[line]].concat()
                    } else {
                        command.clone()
                    };
                    let start = stops_at(&self.expr, &own).first() == Some(&self.cursor);
                    let line = line + usize::from(!before && !start);
                    lines.insert(line, word);
                    line
                };
                let many = lines.len() > 1;
                let new = if many { Expr::Stack(lines) } else { lines.remove(0) };
                replace(&mut self.expr, &command, new);
                let own = if many { [command.as_slice(), &[line]].concat() } else { command };
                self.go_end(&[own.as_slice(), place].concat());
            }
            Some(e) => {
                let empty = e == Expr::Placeholder;
                let new = Expr::SymEval {
                    expr: Box::new(e),
                    command: Some(Box::new(word)),
                    result: None,
                };
                replace(&mut self.expr, &at, new);
                // Nothing in front of the arrow yet: that comes first.
                if empty {
                    self.go_start(&[at.as_slice(), &[0]].concat());
                } else {
                    self.go_end(&[command.as_slice(), place].concat());
                }
            }
        }
    }

    /// Rows and columns are added beside the cursor's place and taken away with it. Without its
    /// last row or column a matrix has one empty place left.
    fn cells(&mut self, what: Cells) {
        let Some((mp, i)) = self.in_matrix() else { return };
        let Some(Expr::Matrix { rows, cols, items }) = get_mut(&mut self.expr, &mp) else { return };
        let (r, c) = (i % *rows, i / *rows);
        let (r, c) = match what {
            Cells::RowAbove | Cells::RowBelow => {
                let at = r + usize::from(what == Cells::RowBelow);
                for k in (0..*cols).rev() {
                    items.insert(k * *rows + at, Expr::Placeholder);
                }
                *rows += 1;
                (at, c)
            }
            Cells::ColumnLeft | Cells::ColumnRight => {
                let at = c + usize::from(what == Cells::ColumnRight);
                items.splice(at * *rows..at * *rows, vec![Expr::Placeholder; *rows]);
                *cols += 1;
                (r, at)
            }
            Cells::DeleteRow if *rows > 1 => {
                for k in (0..*cols).rev() {
                    items.remove(k * *rows + r);
                }
                *rows -= 1;
                (r.min(*rows - 1), c)
            }
            Cells::DeleteColumn if *cols > 1 => {
                items.drain(c * *rows..(c + 1) * *rows);
                *cols -= 1;
                (r, c.min(*cols - 1))
            }
            Cells::DeleteRow | Cells::DeleteColumn => {
                (*rows, *cols, *items) = (1, 1, vec![Expr::Placeholder]);
                (0, 0)
            }
            Cells::Clear => {
                items[i] = Expr::Placeholder;
                (r, c)
            }
        };
        self.cell_start(&mp, r, c);
    }

    /// A new column after the cursor's, or a new row below it. The cursor goes to the new place
    /// in the same row or column.
    fn matrix_grow(&mut self, column: bool) {
        let Some((mp, i)) = self.in_matrix() else { return };
        let Some(Expr::Matrix { rows, cols, items }) = get_mut(&mut self.expr, &mp) else { return };
        let (r, c) = (i % *rows, i / *rows);
        if column {
            let at = (c + 1) * *rows;
            items.splice(at..at, vec![Expr::Placeholder; *rows]);
            *cols += 1;
            self.cell_start(&mp, r, c + 1);
        } else {
            for k in (0..*cols).rev() {
                items.insert(k * *rows + r + 1, Expr::Placeholder);
            }
            *rows += 1;
            self.cell_start(&mp, r + 1, c);
        }
    }

    /// Tab: the next place in reading order; after the last, a new row.
    fn matrix_tab(&mut self) {
        let Some((mp, i)) = self.in_matrix() else { return };
        let view = self.view();
        let Some(Expr::Matrix { rows, cols, .. }) = get(&view, &mp) else { return };
        let (rows, cols) = (*rows, *cols);
        let (r, c) = (i % rows, i / rows);
        if c + 1 < cols {
            self.cell_start(&mp, r, c + 1);
        } else if r + 1 < rows {
            self.cell_start(&mp, r + 1, 0);
        } else {
            let Some(Expr::Matrix { rows, cols, items }) = get_mut(&mut self.expr, &mp) else {
                return;
            };
            for k in (0..*cols).rev() {
                items.insert((k + 1) * *rows, Expr::Placeholder);
            }
            *rows += 1;
            let r = *rows - 1;
            self.cell_start(&mp, r, 0);
        }
    }

    /// Umschalt+Tab: the start of the place before; `false` in the first one and outside of a matrix.
    pub fn previous_cell(&mut self) -> bool {
        let Some((mp, i)) = self.in_matrix() else { return false };
        let view = self.view();
        let Some(Expr::Matrix { rows, cols, .. }) = get(&view, &mp) else { return false };
        let (rows, cols) = (*rows, *cols);
        let (r, c) = (i % rows, i / rows);
        match (r, c) {
            (0, 0) => return false,
            (r, 0) => self.cell_start(&mp, r - 1, cols - 1),
            (r, c) => self.cell_start(&mp, r, c - 1),
        }
        self.range = None;
        true
    }

    /// Up and Down inside a matrix: to the start of the place above or below. `false` if there is
    /// none (the cursor leaves the formula then).
    pub fn move_cell(&mut self, down: bool) -> bool {
        let Some((mp, i)) = self.in_matrix() else { return false };
        let view = self.view();
        let Some(Expr::Matrix { rows, .. }) = get(&view, &mp) else { return false };
        let (r, c) = (i % rows, i / rows);
        let r = if down { r + 1 } else { r.wrapping_sub(1) };
        if r >= *rows {
            return false;
        }
        self.range = None;
        self.cell_start(&mp, r, c);
        true
    }

    /// Whether the cursor is in the first place of a sum or product.
    fn in_range_place(&self) -> bool {
        let path = &self.cursor.path;
        (1..=path.len()).any(|n| {
            path[n - 1] == 0
                && matches!(
                    get(&self.expr, &path[..n - 1]),
                    Some(Expr::Apply { op: Op::Summation | Op::Product, .. })
                )
        })
    }

    /// Typed `²` or `³`: what is before the cursor gets that exponent, and the cursor is behind the
    /// power. Unlike Mathcad, where they are letters (wanted by the user). In an empty place the
    /// base is still to be typed. On an operator, which `^` would replace, nothing happens.
    fn power_typed(&mut self, digit: char) {
        if matches!(self.cursor.at, At::Op | At::Comma(_))
            || self.in_function_name()
            || self.after_result()
        {
            return;
        }
        if self.splits() {
            // `x|y` is `x²·y`; the rest of the name is no exponent.
            self.infix(Op::Scale);
            let n = self.cursor.path.len() - 1;
            let before = [&self.cursor.path[..n], &[0]].concat();
            self.go_end(&before);
        }
        let empty = *self.node() == Expr::Placeholder;
        self.gather();
        let path = self.cursor.path.clone();
        let base = power_base(self.node().clone());
        self.put(Expr::apply(Op::Pow, [base, Expr::Placeholder]));
        self.go_start(&[path.as_slice(), &[usize::from(!empty)]].concat());
        if empty {
            let n = self.cursor.path.len() - 1;
            let exponent = [&self.cursor.path[..n], &[1]].concat();
            replace(&mut self.expr, &exponent, Expr::real(digit));
        } else {
            self.glyph(digit);
            self.step(1);
        }
    }

    /// `[` after a name or a matrix: the index of `v[i]`, `A[i, j]`.
    fn open_index(&mut self) {
        if self.in_function_name() || self.after_result() {
            return;
        }
        if self.cursor.at == At::Hole {
            return self.matrix_of(1, 1);
        }
        let start = if self.selected() {
            self.from_start
        } else {
            stops_at(self.node(), &self.cursor.path).first() == Some(&self.cursor)
        };
        if matches!(self.cursor.at, At::Op | At::Comma(_)) || start || self.splits() {
            return self.in_two(Op::Index);
        }
        let chosen = self.selected();
        if chosen {
            self.gather();
        }
        let path = self.cursor.path.clone();
        let ok = match (self.node(), self.cursor.at) {
            _ if chosen => true,
            (Expr::Real(_), _) => true,
            (Expr::Id { .. }, at) => at != At::Base(0) && !self.splits(),
            (Expr::Matrix { .. } | Expr::Parens(_), At::Right) => true,
            (Expr::Apply { op: Op::Conjugate, .. }, At::Right) => true,
            (Expr::Apply { op: Op::Column | Op::Row | Op::Transpose | Op::Pow, .. }, At::Right) => {
                true
            }
            (Expr::Call { func, .. }, At::Right) => !hypatia_model::is_index(func),
            _ => false,
        };
        if ok {
            let base = index_base(self.node().clone());
            self.put(Expr::call(Expr::apply(Op::Index, [base]), [Expr::Placeholder]));
            self.go_start(&[path.as_slice(), &[1]].concat());
        }
    }

    /// `Strg+Umschalt+C` and `R`: a column or row of what is before the cursor, by its number.
    fn numbered(&mut self, op: Op) {
        if self.in_function_name() || self.after_result() {
            return;
        }
        if !self.selected() && self.cursor.at != At::Hole && (self.at_front() || self.splits()) {
            return self.in_two(op);
        }
        self.gather();
        let path = self.cursor.path.clone();
        let base = match self.node().clone() {
            e @ Expr::Apply { op: Op::Column | Op::Row, .. } => parens(e),
            e if is_infix(&e) => parens(e),
            e => e,
        };
        self.put(Expr::apply(op, [base, Expr::Placeholder]));
        self.go_start(&[path.as_slice(), &[1]].concat());
    }

    /// Brackets around what is selected; the cursor stays on the side where that began.
    fn bracket_selection(&mut self) {
        let start = self.selected() && self.from_start;
        self.wrap(parens);
        if start {
            let path = self.cursor.path.clone();
            self.go_start(&path);
        }
    }

    /// `|` typed on an operator: around all it belongs to.
    fn abs_of_line(&mut self) {
        let e = self.node().clone();
        self.put(Expr::apply(Op::Abs, [e]));
        self.cursor.path.push(0);
    }

    /// `(` or `)` typed on an operator: around all it belongs to.
    fn bracket_line(&mut self) {
        let e = self.node().clone();
        self.put(parens(e));
        self.cursor.path.push(0);
    }

    /// Whether the cursor is in front of an operand.
    fn at_front(&self) -> bool {
        stops_at(self.node(), &self.cursor.path).first() == Some(&self.cursor)
    }

    /// `(` in front of an operand: brackets around it, with the cursor inside. What stands behind a base
    /// stays outside: `(x)²`, but `(x/2)` and `(f(x))`.
    fn bracket_operand(&mut self) {
        let mut path = self.cursor.path.clone();
        while let Some((&0, up)) = path.split_last() {
            let Some(e) = get(&self.expr, up) else { break };
            let base = matches!(e, Expr::Apply { op: Op::Index, .. })
                || has_base(e)
                    && !matches!(e, Expr::Call { func, .. } if !hypatia_model::is_index(func));
            if is_infix(e) || base || stops_at(e, up).first() != Some(&self.cursor) {
                break;
            }
            path.pop();
        }
        let Some(e) = get(&self.expr, &path).cloned() else { return };
        replace(&mut self.expr, &path, parens(e));
        path.push(0);
        self.go_start(&path);
    }

    fn open(&mut self) {
        if self.in_function_name() || self.after_result() {
            return;
        }
        let path = self.cursor.path.clone();
        match (self.node(), self.cursor.at) {
            (_, At::Hole | At::Whole | At::Run(..)) => self.bracket_selection(),
            (_, At::Op) => self.bracket_line(),
            // `f′(`: the derivative of a function is called like a function.
            (Expr::Apply { op: Op::FunctionDerivative, .. }, At::Right) => {
                let f = self.node().clone();
                self.put(Expr::call(f, [Expr::Placeholder]));
                self.go_start(&[path.as_slice(), &[1]].concat());
            }
            (Expr::Id { name, .. }, at) if at != At::Base(0) && !self.splits() => {
                let label = match name.base.as_str() {
                    "clear" => Label::Keyword,
                    _ => Label::Function,
                };
                let func = Expr::Id { name: name.clone(), label: Some(label), contextual: true };
                self.put(Expr::call(func, [Expr::Placeholder]));
                self.go_start(&[path.as_slice(), &[1]].concat());
            }
            // Inside a name: its rest becomes the argument.
            (e @ Expr::Id { .. }, at) if at != At::Base(0) => {
                let (name, rest) = self.split(e, &path);
                let func = match name {
                    Expr::Id { name, .. } => {
                        Expr::Id { name, label: Some(Label::Function), contextual: true }
                    }
                    e => e,
                };
                self.put(Expr::call(func, [rest]));
                self.go_start(&[path.as_slice(), &[1]].concat());
            }
            _ => {
                if !self.at_front() {
                    self.infix(Op::Scale);
                    if self.cursor.at == At::Hole {
                        return self.wrap(parens);
                    }
                }
                self.bracket_operand();
            }
        }
    }

    /// `|`, `‖` and `¬`: around what is selected; otherwise with an empty place beside the operand, as
    /// a factor.
    fn beside(&mut self, f: impl Fn(Expr) -> Expr) {
        if self.selected() || self.cursor.at == At::Hole {
            return self.wrap(f);
        }
        if self.in_function_name() || self.after_result() || !self.step_off_bracket() {
            return;
        }
        if self.new_factor() {
            self.wrap(f);
        }
    }

    /// `|` at the end of an absolute value closes it, on purpose unlike Mathcad, where `|x|` typed as
    /// it is read becomes `|x·|□||`.
    fn close_abs(&mut self) -> bool {
        let path = self.cursor.path.clone();
        for n in (0..path.len()).rev() {
            if let Some(Expr::Apply { op: Op::Abs, args }) = get(&self.expr, &path[..n]) {
                let end = stops_at(&args[0], &[&path[..n], &[0]].concat()).last().cloned();
                let closes = !self.selected() && end.as_ref() == Some(&self.cursor);
                if closes {
                    self.cursor = Cursor { path: path[..n].to_vec(), at: At::Right };
                }
                return closes;
            }
        }
        false
    }

    /// `)`: leave the innermost brackets, unless a place of its own ([`walled`]) is in between; then,
    /// and with no brackets to leave, it puts some around what is before the cursor.
    fn close(&mut self) {
        if matches!(self.cursor.at, At::Whole | At::Run(..)) {
            return self.bracket_selection();
        }
        if self.in_function_name() || self.after_result() {
            return;
        }
        let path = self.cursor.path.clone();
        for n in (0..path.len()).rev() {
            let up = &path[..n];
            let Some(e) = get(&self.expr, up) else { break };
            let inside = match e {
                Expr::Parens(_) => true,
                Expr::Call { func, .. } => path[n] > 0 && !hypatia_model::is_index(func),
                _ => false,
            };
            if inside {
                self.cursor = Cursor { path: up.to_vec(), at: At::Right };
                return;
            }
            if walled(e, path[n]) {
                break;
            }
        }
        match self.cursor.at {
            At::Hole => return self.wrap(parens),
            At::Op => return self.bracket_line(),
            // Behind `|x|` with no bracket open: it takes the bar's place, too.
            At::Right if matches!(self.node(), Expr::Apply { op: Op::Abs | Op::Norm, .. }) => {
                let Expr::Apply { args, .. } = self.node() else { return };
                let inner = Expr::Parens(Box::new(args[0].clone()));
                return self.put(inner);
            }
            _ => {}
        }
        let first = stops_at(self.node(), &path).first() == Some(&self.cursor);
        if first {
            // Nothing before the cursor: empty brackets there.
            self.infix(Op::Scale);
            if self.cursor.at != At::Hole {
                return;
            }
            let hole = self.cursor.path.clone();
            self.wrap(parens);
            self.cursor = Cursor { path: hole, at: At::Right };
            return;
        }
        if self.splits() {
            self.infix(Op::Scale);
            let Some((_, up)) = self.cursor.path.split_last() else { return };
            let before = [up, &[0]].concat();
            self.go_end(&before);
        }
        self.wrap(parens);
    }

    /// The path of the range the cursor is in, and which of its places.
    fn in_range(&self) -> Option<(Path, usize)> {
        let path = &self.cursor.path;
        (0..path.len()).rev().find_map(|n| {
            matches!(get(&self.expr, &path[..n]), Some(Expr::Apply { op: Op::Range, .. }))
                .then(|| (path[..n].to_vec(), path[n]))
        })
    }

    /// Whether `..` makes a range here: not among the arguments of a function or beside another index,
    /// and not in the end of a range (as recorded, the dot is dropped there). In the second value of
    /// `1, 3` it goes on to the end.
    fn takes_range(&self) -> bool {
        let path = &self.cursor.path;
        match self.in_range() {
            Some((at, 0)) => path.get(at.len() + 1) == Some(&1),
            Some(_) => false,
            None => (0..path.len()).all(|n| match get(&self.expr, &path[..n]) {
                Some(Expr::Call { func, args }) => hypatia_model::is_index(func) && args.len() == 1,
                Some(Expr::Sequence(_)) => false,
                _ => true,
            }),
        }
    }

    /// `..` after the operand.
    fn range_op(&mut self) {
        // `1, 1.5..3`: the range is there since the comma; the dots go to its end.
        if let Some((at, 0)) = self.in_range() {
            return self.go_start(&[at.as_slice(), &[1]].concat());
        }
        // `sin(1)..5`: the first dot had begun a factor.
        if *self.node() == Expr::Placeholder
            && let Some((&1, up)) = self.cursor.path.split_last()
            && let Some(Expr::Apply { op: Op::Scale, args }) = get(&self.expr, up)
        {
            let (up, first) = (up.to_vec(), args[0].clone());
            replace(&mut self.expr, &up, first);
            self.go_end(&up);
        }
        self.infix(Op::Range);
    }

    /// Next argument of a call, next word above a symbolic arrow, or the second value of a range.
    fn comma(&mut self, range: bool) {
        let (mut inner, mut brackets) = (false, false);
        for n in (0..self.cursor.path.len()).rev() {
            let up = self.cursor.path[..n].to_vec();
            let i = self.cursor.path[n];
            // In a denominator or the like among arguments a comma is dropped.
            let was = inner;
            inner |= get(&self.expr, &up).is_some_and(|e| walled(e, i));
            if was
                && matches!(get(&self.expr, &up),
                    Some(Expr::Call { .. } | Expr::Sequence(_) | Expr::Stack(_) | Expr::SymEval { .. }) if i > 0)
            {
                return;
            }
            // The list of a range has two values.
            if up.split_last().is_some_and(|(_, p)| get(&self.expr, p).is_some_and(is_range)) {
                return;
            }
            match get_mut(&mut self.expr, &up) {
                Some(Expr::Apply { op: Op::Range, .. }) => return,
                Some(Expr::Define { .. }) if i == 0 => return,
                Some(Expr::Call { .. }) if i > 0 => return self.next_argument(&up, i),
                Some(Expr::Sequence(_) | Expr::Stack(_)) => return self.next_word(&up, i),
                Some(Expr::SymEval { command: Some(_), .. }) if i == 1 => {
                    return self.next_word(&up, i);
                }
                Some(Expr::Parens(_)) => brackets = true,
                _ => {}
            }
        }
        if range && !brackets {
            self.range_list();
        }
    }

    /// Umschalt+Eingabe above an arrow: a new keyword line below the one the cursor is in.
    fn new_line(&mut self) {
        let path = self.cursor.path.clone();
        for n in (0..path.len()).rev() {
            if path[n] != 1 || !matches!(get(&self.expr, &path[..n]), Some(Expr::SymEval { .. })) {
                continue;
            }
            let at = [&path[..n], &[1]].concat();
            let Some(command) = get(&self.expr, &at).cloned() else { return };
            let (lines, line) = match command {
                Expr::Stack(lines) => {
                    let line = path.get(n + 1).copied().unwrap_or(0).min(lines.len() - 1);
                    (lines, line)
                }
                single => (vec![single], 0),
            };
            let mut lines = lines;
            lines.insert(line + 1, Expr::Placeholder);
            replace(&mut self.expr, &at, Expr::Stack(lines));
            self.go_start(&[at.as_slice(), &[line + 1]].concat());
            return;
        }
    }

    /// The part `=` and `→` apply to: the right side of a definition, else everything.
    /// `None` on the left side of a definition.
    fn statement(&self) -> Option<Path> {
        match (&self.expr, self.cursor.path.first()) {
            (Expr::Define { .. }, Some(0) | None) => None,
            (Expr::Define { .. }, Some(_)) => Some(vec![1]),
            _ => Some(vec![]),
        }
    }

    fn evaluate(&mut self) {
        let Some(path) = self.statement() else { return };
        let Some(e) = get(&self.expr, &path).cloned() else { return };
        if !matches!(e, Expr::Eval { .. }) {
            let e = Expr::Eval { expr: Box::new(e), unit: Some(Box::new(Expr::Placeholder)) };
            replace(&mut self.expr, &path, e);
        }
        self.cursor = Cursor { path, at: At::Right };
    }

    /// `→` around what the cursor is in: in front of an arrow what is there, over it that arrow with all
    /// before it, so that the next one goes on with its result; from the left side of a definition around
    /// all of the right side (recorded).
    fn symbolic(&mut self) {
        let left = self.cursor.path.first() == Some(&0) && matches!(self.expr, Expr::Define { .. });
        let Some(mut path) = (if left { Some(vec![1]) } else { self.statement() }) else { return };
        while let Some(e @ (Expr::Eval { .. } | Expr::SymEval { .. })) = get(&self.expr, &path) {
            let front = [path.as_slice(), &[0]].concat();
            if self.cursor.path.starts_with(&front) {
                path = front;
            } else if matches!(e, Expr::Eval { .. }) && !left {
                return;
            } else {
                break;
            }
        }
        let Some(e) = get(&self.expr, &path).cloned() else { return };
        // Nothing in front of the arrow yet: that comes first.
        let slot = usize::from(e != Expr::Placeholder);
        let e = Expr::SymEval {
            expr: Box::new(e),
            command: Some(Box::new(Expr::Placeholder)),
            result: None,
        };
        replace(&mut self.expr, &path, e);
        self.go_start(&[path.as_slice(), &[slot]].concat());
    }

    fn subscript(&mut self) {
        let at = self.cursor.at;
        if let Some(Expr::Id { name, label, contextual }) =
            get_mut(&mut self.expr, &self.cursor.path)
        {
            match at {
                At::Base(i) => {
                    // Inside a name its rest is lost (recorded).
                    if i > 0 {
                        name.base = split_at(&name.base, i).0;
                    }
                    name.sub.get_or_insert_default();
                    (*label, *contextual) = (None, false);
                    self.cursor.at = At::Sub(0);
                }
                At::Sub(_) => {
                    if name.sub.as_deref() == Some("") {
                        name.sub = None;
                    }
                    self.cursor.at = At::Base(len(&name.base));
                }
                _ => {}
            }
        }
    }

    /// There is an empty index only while the cursor is in it (recorded).
    fn drop_empty_indexes(&mut self) {
        fn walk(e: &mut Expr, keep: Option<&[usize]>) {
            if let Expr::Id { name, .. } = e
                && name.sub.as_deref() == Some("")
                && keep != Some(&[])
            {
                name.sub = None;
            }
            for i in 0.. {
                let Some(c) = child_mut(e, i) else { break };
                walk(c, keep.and_then(|k| k.split_first()).filter(|k| *k.0 == i).map(|k| k.1));
            }
        }
        let keep = (self.cursor.at == At::Sub(0)).then(|| self.cursor.path.clone());
        walk(&mut self.expr, keep.as_deref());
    }

    fn greek(&mut self) {
        let at = self.cursor.at;
        if let Some(Expr::Id { name, label, contextual }) =
            get_mut(&mut self.expr, &self.cursor.path)
        {
            let (s, i) = match at {
                At::Base(i) if i > 0 => (&mut name.base, i - 1),
                At::Sub(i) if i > 0 => match &mut name.sub {
                    Some(s) => (s, i - 1),
                    None => return,
                },
                _ => return,
            };
            if let Some(g) = s.chars().nth(i).and_then(greek) {
                remove_at(s, i);
                insert_at(s, i, g);
                (*label, *contextual) = (None, false);
            }
        }
    }

    // --- deleting -------------------------------------------------------------------------

    /// Backspace and Delete never carry the cursor from one place of a matrix to another (recorded).
    fn stay_in_cell(&mut self, act: fn(&mut Self)) {
        let before = (self.expr.clone(), self.cursor.clone(), self.in_matrix());
        act(self);
        let after = self.in_matrix();
        if let (Some((mp, i)), Some((mq, j))) = (&before.2, &after)
            && mp == mq
            && i != j
            && matches!((get(&before.0, mp), get(&self.expr, mp)),
                (Some(Expr::Matrix { items: a, .. }), Some(Expr::Matrix { items: b, .. })) if a.len() == b.len())
        {
            self.expr = before.0;
            self.cursor = before.1;
        }
    }

    fn backspace(&mut self) {
        self.stay_in_cell(Self::backspace_at);
    }

    fn delete(&mut self) {
        self.stay_in_cell(Self::delete_at);
    }

    fn backspace_at(&mut self) {
        self.gather();
        let path = self.cursor.path.clone();
        match (self.node().clone(), self.cursor.at) {
            (_, At::Whole) => {
                self.put(Expr::Placeholder);
                self.cursor.at = At::Hole;
            }
            (_, At::Hole) => self.remove_hole(),
            (Expr::Apply { op: Op::Limit(_), .. }, At::Sign) => self.set_side(Side::Both),
            (_, At::Sign) => self.select_node(),
            (e, At::Op) if is_big(&e) || with_list(&e) => self.select_node(),
            // Between a name and an index of several numbers.
            (Expr::Call { args, .. }, At::Op) if args.len() > 1 => self.select_node(),
            (_, At::Op | At::Comma(_)) => self.join(),
            (_, At::Base(i)) if i > 0 => self.remove_char(i - 1, false),
            (_, At::Sub(i)) if i > 0 => self.remove_char(i - 1, true),
            // The start of an index is the end of the name in front of it (recorded).
            (Expr::Id { name, .. }, At::Sub(_)) => {
                self.cursor.at = At::Base(len(&name.base));
                self.drop_empty_indexes();
                self.backspace_at();
            }
            // Take back `=`, `→`, `!` or `%`.
            (Expr::Eval { expr, .. } | Expr::SymEval { expr, .. }, At::Right) => {
                self.put(*expr);
                self.go_end(&path);
            }
            (
                Expr::Apply {
                    op: Op::Factorial | Op::Percent | Op::FunctionDerivative | Op::Transpose,
                    args,
                },
                At::Right,
            ) => {
                self.put(args.into_iter().next().unwrap_or(Expr::Placeholder));
                self.go_end(&path);
                self.fit(&path);
            }
            (Expr::Parens(_), at @ (At::Open | At::Close | At::Right))
            | (Expr::Apply { op: Op::Abs | Op::Norm, .. }, at @ (At::Open | At::Close)) => {
                self.unwrap(at != At::Open);
            }
            // After a matrix of one place the brackets go; after a bigger one it is selected first.
            (Expr::Matrix { rows: 1, cols: 1, items }, At::Close) => {
                self.put(items.into_iter().next().unwrap_or(Expr::Placeholder));
                self.go_end(&path);
            }
            (Expr::Matrix { .. }, At::Close) => self.select_node(),
            (Expr::Matrix { .. } | Expr::Apply { .. }, At::Open) => {}
            // The brackets of a call go, unless there are several arguments: they are selected first.
            (Expr::Call { func, args }, at) if !hypatia_model::is_index(&func) => {
                let behind = Cursor { path: path.clone(), at: At::Right };
                let all = stops(&self.expr);
                let after = all.iter().rev().position(|c| *c == behind).unwrap_or(0);
                if !self.join_parts(&path, 1) {
                    let bracket = matches!(at, At::Right | At::Open | At::Close);
                    self.arguments = args.len() > 1 && bracket;
                } else if at != At::Open {
                    // Behind what was the argument.
                    let all = stops(&self.expr);
                    if let Some(c) = all.len().checked_sub(1 + after).and_then(|i| all.get(i)) {
                        self.cursor = c.clone();
                    }
                }
            }
            // A whole construct: select first, so that nothing big vanishes by accident.
            (_, At::Right) => self.select_node(),
            _ => {
                // At the start of an operand whose left neighbour is empty: drop the operator.
                if let Some((&1, up)) = path.split_last()
                    && get(&self.expr, up).is_some_and(is_infix)
                    && get(&self.expr, &[up, &[0]].concat()) == Some(&Expr::Placeholder)
                {
                    self.cursor = Cursor { path: [up, &[0]].concat(), at: At::Hole };
                    self.remove_hole();
                } else if !self.join_back() {
                    self.step(-1);
                    self.join();
                }
            }
        }
    }

    /// Whether Delete does nothing in the empty place the cursor is in: there is nothing behind it that
    /// could go (recorded).
    fn stays_empty(&self) -> bool {
        let Some((i, up)) = self.cursor.path.split_last() else { return false };
        match get(&self.expr, up) {
            Some(Expr::Apply { op, args }) => match op {
                Op::Div | Op::Pow | Op::NthRoot => *i == 1,
                Op::Sqrt => true,
                Op::Derivative | Op::PartDerivative => true,
                Op::Integral => matches!(i, 1 | 2),
                Op::Summation | Op::Product => *i == 2 || *i == 1 && args[0] != Expr::Placeholder,
                _ => false,
            },
            Some(Expr::Call { func, args }) => hypatia_model::is_index(func) && args.len() == 1,
            _ => false,
        }
    }

    fn delete_at(&mut self) {
        match (self.node().clone(), self.cursor.at) {
            (_, At::Hole) if self.stays_empty() => {}
            // Other than with Backspace an empty sum, integral or limit goes.
            (_, At::Hole)
                if self.cursor.path.last() == Some(&0)
                    && self
                        .cursor
                        .path
                        .split_last()
                        .and_then(|(_, up)| get(&self.expr, up))
                        .is_some_and(|e| {
                            has_sign(e) || matches!(e, Expr::Apply { op: Op::Limit(_), .. })
                        }) =>
            {
                self.cursor.path.pop();
                self.put(Expr::Placeholder);
                self.cursor.at = At::Hole;
            }
            (_, At::Whole | At::Run(..) | At::Hole | At::Op | At::Comma(_) | At::Sign) => {
                self.backspace_at()
            }
            (Expr::Real(s) | Expr::Str(s), At::Base(i)) if i < len(&s) => {
                self.remove_char(i, false);
            }
            (Expr::Id { name, .. }, At::Base(i)) if i < len(&name.base) => {
                self.remove_char(i, false);
            }
            (Expr::Id { name, .. }, At::Sub(i)) if i < name.sub.as_deref().map_or(0, len) => {
                self.remove_char(i, true);
            }
            (Expr::Id { name, .. }, at @ At::Base(_)) if name.sub.is_some() => {
                self.remove_char(0, true);
                self.cursor.at = at;
            }
            (Expr::Parens(_), at @ (At::Left | At::Open | At::Close))
            | (Expr::Apply { op: Op::Abs | Op::Norm, .. }, at @ (At::Open | At::Close)) => {
                self.unwrap(at == At::Close);
            }
            (Expr::Matrix { .. }, At::Open | At::Close) => {}
            (Expr::Apply { op: Op::Sqrt, args }, At::Open) => {
                let path = self.cursor.path.clone();
                self.put(args[0].clone());
                self.go_start(&path);
                self.fit(&path);
            }
            (Expr::Call { func, args }, At::Open | At::Close)
                if !hypatia_model::is_index(&func) =>
            {
                self.arguments = !self.join_parts(&self.cursor.path.clone(), 1) && args.len() > 1;
            }
            (Expr::Apply { op: Op::Vectorize | Op::Conjugate, .. }, At::Left) => {
                self.unwrap(false);
            }
            (e, At::Left) if is_prefix(&e) => {
                self.cursor.at = At::Op;
                self.join();
            }
            (_, At::Left) => self.select_node(),
            _ if self.join_forward() => {}
            _ => {
                let before = self.cursor.clone();
                self.step(1);
                if self.cursor.at == At::Hole {
                    // The next place of a matrix stays, and so does an empty fraction.
                    let cell = self.cursor.path.split_last().is_some_and(|(_, up)| {
                        matches!(get(&self.expr, up), Some(Expr::Matrix { .. }))
                    });
                    if cell || self.stays_empty() {
                        self.cursor = before;
                        return;
                    }
                    self.remove_hole();
                } else if matches!(self.cursor.at, At::Op | At::Comma(_)) {
                    self.join();
                } else if matches!(self.cursor.at, At::Right | At::Open | At::Close) {
                    self.cursor = before;
                }
            }
        }
    }

    /// Remove character `i` of the leaf; the cursor ends where it was.
    fn remove_char(&mut self, i: usize, sub: bool) {
        let Some(node) = get_mut(&mut self.expr, &self.cursor.path) else { return };
        let empty = match node {
            Expr::Real(s) | Expr::Str(s) => {
                remove_at(s, i);
                s.is_empty()
            }
            Expr::Id { name, label, contextual } => {
                (*label, *contextual) = (None, false);
                match &mut name.sub {
                    Some(s) if sub => remove_at(s, i),
                    _ => remove_at(&mut name.base, i),
                }
                if name.base.is_empty()
                    && let Some(s) = name.sub.take()
                {
                    name.base = s;
                }
                name.base.is_empty()
            }
            _ => return,
        };
        // `4i` without its digits is a name.
        if let Expr::Real(s) = node
            && matches!(s.as_str(), "i" | "j")
        {
            *node = Expr::id(std::mem::take(s));
        }
        // And `1e9` without the 1.
        let mut most = usize::MAX;
        if let Expr::Real(s) = node
            && s.contains(['e', 'E'])
            && !is_number(s)
        {
            *node = number_or_name(s);
            most = match node {
                Expr::Real(s) => len(s),
                Expr::Id { name, .. } => len(&name.base),
                _ => 0,
            };
        }
        // `y12` without its letter is a number.
        if let Expr::Id { name, .. } = node
            && name.sub.is_none()
            && name.base.starts_with(|c: char| c.is_ascii_digit() || c == '.')
            && name.base.contains(|c: char| c.is_ascii_digit())
            && (name.base.parse::<f64>().is_ok() || imag_literal(&name.base).is_some())
        {
            *node = Expr::Real(std::mem::take(&mut name.base));
        }
        if empty {
            *node = Expr::Placeholder;
            self.cursor.at = At::Hole;
        } else {
            self.cursor.at = if sub { At::Sub(i) } else { At::Base(i.min(most)) };
        }
    }

    /// Select the construct the cursor is at, before it is deleted.
    fn select_node(&mut self) {
        self.cursor.at = At::Whole;
        self.from_start = false;
    }

    /// `f(1, 2)` without its arguments is `f`.
    fn delete_arguments(&mut self) {
        let path = self.cursor.path.clone();
        if let Expr::Call { func, .. } = self.node().clone() {
            self.put(*func);
            self.go_end(&path);
        }
    }

    /// The cursor is in an empty placeholder: remove the construct that needed it.
    fn remove_hole(&mut self) {
        let Some((&i, up)) = self.cursor.path.split_last() else { return };
        let up = up.to_vec();
        let Some(parent) = get(&self.expr, &up).cloned() else { return };
        // The empty first place of a sum or an integral stays (recorded); elsewhere the whole
        // template goes, like an empty fraction.
        if has_sign(&parent) && i == 0 {
            return;
        }
        // `0, 1..▯` is selected first and goes as a whole (recorded).
        if with_list(&parent) && i == 1 {
            self.cursor = Cursor { path: up, at: At::Whole };
            return;
        }
        // An empty place of a matrix (recorded): a vector loses that place, the cursor going to the
        // end of the one before (or the start of the next); a single place takes the matrix with
        // it; a table stays.
        if let Expr::Matrix { rows, cols, mut items } = parent {
            if items.len() == 1 {
                replace(&mut self.expr, &up, Expr::Placeholder);
                self.cursor = Cursor { path: up, at: At::Hole };
            } else if rows == 1 || cols == 1 {
                items.remove(i);
                let (rows, cols) = if rows == 1 { (1, cols - 1) } else { (rows - 1, 1) };
                replace(&mut self.expr, &up, Expr::Matrix { rows, cols, items });
                if i > 0 {
                    self.go_end(&[up.as_slice(), &[i - 1]].concat());
                } else {
                    self.go_start(&[up.as_slice(), &[0]].concat());
                }
            }
            return;
        }
        // What replaces the parent, and whether the cursor goes to its end.
        let (new, end) = match parent {
            Expr::Apply { op, ref args }
                if args.len() == 2 && (infix_op(op) || !is_prefix(&parent)) =>
            {
                (args[1 - i].clone(), i == 1)
            }
            Expr::Apply { .. } | Expr::Parens(_) | Expr::Eval { .. } => (Expr::Placeholder, true),
            Expr::Define { lhs, rhs, .. } => (if i == 1 { *lhs } else { *rhs }, i == 1),
            Expr::SymEval { expr, result, .. } if i == 1 => {
                (Expr::SymEval { expr, command: None, result }, true)
            }
            Expr::SymEval { .. } => (Expr::Placeholder, true),
            Expr::Call { args, .. } if i == 0 => (Expr::Parens(Box::new(one_or_list(args))), false),
            Expr::Call { func, mut args } => {
                if args.len() == 1 {
                    (base_of(*func), true)
                } else {
                    args.remove(i - 1);
                    replace(&mut self.expr, &up, Expr::Call { func, args });
                    if i > 1 {
                        self.go_end(&[up.as_slice(), &[i - 1]].concat());
                    } else {
                        self.go_start(&[up.as_slice(), &[1]].concat());
                    }
                    return;
                }
            }
            Expr::Sequence(mut items) => {
                items.remove(i);
                (one_or_list(items), true)
            }
            Expr::Stack(mut lines) => {
                lines.remove(i);
                let end = i > 0;
                let at = i.saturating_sub(1);
                let new = if lines.len() == 1 { lines.remove(0) } else { Expr::Stack(lines) };
                let single = !matches!(new, Expr::Stack(_));
                replace(&mut self.expr, &up, new);
                let line = if single { up.clone() } else { [up.as_slice(), &[at]].concat() };
                if end {
                    self.go_end(&line)
                } else {
                    self.go_start(&line)
                }
                return;
            }
            _ => return,
        };
        replace(&mut self.expr, &up, new);
        if end {
            self.go_end(&up)
        } else {
            self.go_start(&up)
        }
        self.fit(&up);
    }

    /// Bracket the node at `path` if it can no longer stand where it is.
    fn fit(&mut self, path: &[usize]) {
        let Some((&i, up)) = path.split_last() else { return };
        let (Some(parent), Some(node)) = (get(&self.expr, up), get(&self.expr, path)) else {
            return;
        };
        if holds(node) < needed(parent, i) && child(parent, i).is_some() {
            let node = node.clone();
            replace(&mut self.expr, path, parens(node));
            self.cursor.path.insert(path.len(), 0);
        }
    }
}

fn is_conjugate(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Conjugate, .. })
}

/// Whether child `i` of `e` is a place of its own in two dimensions, which `)` and `,` typed in it
/// do not leave: a denominator, an exponent, a root, `|…|`, an index, a place of a matrix. A sum
/// typed after the body of `Σ` goes around it, so its body is none (recorded).
fn walled(e: &Expr, i: usize) -> bool {
    match e {
        Expr::Apply { op, .. } => match op {
            Op::Pow => i == 1,
            Op::Column | Op::Row => i == 1,
            Op::Div
            | Op::Sqrt
            | Op::NthRoot
            | Op::Abs
            | Op::Norm
            | Op::Vectorize
            | Op::Conjugate
            | Op::Index => true,
            Op::Summation | Op::Product | Op::Derivative | Op::PartDerivative | Op::Limit(_) => {
                i != 2
            }
            Op::Integral => i != 3,
            _ => false,
        },
        Expr::Call { func, .. } => i > 0 && hypatia_model::is_index(func),
        Expr::Matrix { .. } => true,
        _ => false,
    }
}

fn is_range(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Range, .. })
}

/// A range with a second value, `0, 1..5`.
fn with_list(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Range, args } if matches!(args.first(), Some(Expr::Sequence(_))))
}

/// Put `e` in place of operand `i`, continuing the line; returns where its last operand is.
fn splice(r: &mut Row, i: usize, e: &Expr) -> usize {
    let part = row::flatten(e);
    let last = i + part.ops.len();
    r.operands.splice(i..=i, part.operands);
    r.ops.splice(i..i, part.ops);
    last
}

fn index_base(e: Expr) -> Expr {
    match e {
        e if is_conjugate(&e) => e,
        e @ Expr::Apply { .. } => parens(e),
        e => e,
    }
}

/// What an index stands on, or the function itself.
fn base_of(func: Expr) -> Expr {
    match func {
        Expr::Apply { op: Op::Index, mut args } if !args.is_empty() => args.remove(0),
        func => func,
    }
}

/// A fraction as base always needs visible brackets; `88%` does not (Mathcad's files).
fn power_base(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Percent | Op::Conjugate, .. } => e,
        Expr::Apply { .. } => parens(e),
        e => e,
    }
}

fn one_or_list(mut items: Vec<Expr>) -> Expr {
    match items.len() {
        0 => Expr::Placeholder,
        1 => items.remove(0),
        _ => Expr::Sequence(items),
    }
}
