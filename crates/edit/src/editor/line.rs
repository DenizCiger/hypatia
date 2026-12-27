//! Operators, brackets and lists typed into a line: Mathcad takes the line apart where the cursor is.
//! What follows the cursor goes to the new operator's right side, also what stands behind a base:
//! `x|²` and `+` give `x + □²` (recordings, typing.txt).
use super::{Editor, index_base, power_base};
use crate::cursor::{At, Cursor, stops_at};
use crate::row::{self, Row};
use crate::tree::{
    Path, bracket, child, get, get_mut, has_base, infix_op, is_big, is_infix, is_postfix,
    is_prefix, needed, parens, replace,
};
use hypatia_model::{Expr, Label, Op, RawXml, strength};

/// Whether more of the same goes on without brackets: `a + (b + c)` is `a + b + c`.
fn joins(op: Op) -> bool {
    matches!(op, Op::Plus | Op::Mult | Op::And | Op::Or) || row::op_strength(op) == 4
}

/// Strength from which on something can stand in the body of a sum without brackets.
const IN_BODY: u8 = 6;

/// `a op b` in two dimensions: a fraction, a power, a root, an index.
fn pair(op: Op, a: Expr, b: Expr) -> Expr {
    match op {
        Op::Pow => Expr::apply(op, [power_base(a), b]),
        Op::Index => Expr::call(Expr::apply(op, [index_base(a)]), [b]),
        _ => Expr::apply(op, [a, b]),
    }
}

/// What the operator under the cursor stands between; behind `x!` there is nothing yet.
fn parts(e: &Expr) -> Option<(Expr, Expr)> {
    match e {
        Expr::Apply { op: Op::Div | Op::Pow | Op::NthRoot | Op::Column | Op::Row, args } => {
            Some((args.first()?.clone(), args.get(1)?.clone()))
        }
        Expr::Apply { op: Op::Sqrt, args } => Some((Expr::Placeholder, args.first()?.clone())),
        Expr::Call { func, args } if args.len() == 1 => match &**func {
            Expr::Apply { op: Op::Index, args: base } => {
                Some((base.first()?.clone(), args[0].clone()))
            }
            _ => None,
        },
        Expr::Apply { args, .. } if is_postfix(e) => {
            Some((args.first()?.clone(), Expr::Placeholder))
        }
        Expr::Apply { args, .. } if is_prefix(e) => {
            Some((Expr::Placeholder, args.first()?.clone()))
        }
        _ => None,
    }
}

/// `e` with another base: `□²` from `x²`. Brackets of a call without its name are brackets.
fn with_base(e: &Expr, base: Expr) -> Expr {
    match (e, &base) {
        (Expr::Call { func, args }, Expr::Placeholder | Expr::Real(_))
            if args.len() == 1 && !hypatia_model::is_index(func) =>
        {
            let args = parens(args[0].clone());
            if base == Expr::Placeholder { args } else { Expr::apply(Op::Scale, [base, args]) }
        }
        (Expr::Call { args, .. }, _) => Expr::call(called(base), args.clone()),
        (Expr::Apply { op, args }, _) => {
            let mut args = args.clone();
            args[0] = if *op == Op::Pow { power_base(base) } else { base };
            Expr::apply(*op, args)
        }
        _ => base,
    }
}

/// A name with brackets behind it is a function's.
fn called(e: Expr) -> Expr {
    match e {
        Expr::Id { name, .. } => Expr::Id { name, label: Some(Label::Function), contextual: true },
        e => e,
    }
}

/// Whether `e` can stand on the left of `:=`: a name, a function with names as parameters, an index, a
/// column or a row, a matrix, or nothing yet (recorded; after anything else `:` does nothing).
fn definable(e: &Expr) -> bool {
    let name = |e: &Expr| matches!(e, Expr::Id { .. } | Expr::Placeholder);
    match e {
        Expr::Matrix { .. } | Expr::Raw(_) => true,
        Expr::Apply { op: Op::Column | Op::Row, .. } => true,
        Expr::Call { func, args } => {
            hypatia_model::is_index(func) || name(func) && args.iter().all(name)
        }
        e => name(e),
    }
}

/// A place of a template that holds only its variable.
struct Variable {
    big: Path,
    op: Op,
}

impl Editor {
    /// The operand at `here` (`operand`) taken apart at the cursor, which is in or behind its base.
    fn cut(&self, operand: &Expr, here: &[usize]) -> Option<(Expr, Expr)> {
        let rel = self.cursor.path.get(here.len()..)?;
        let mut on_way = Vec::new();
        let mut node = operand;
        for &i in rel {
            if i != 0 || !(has_base(node) || is_prefix(node)) {
                return None;
            }
            on_way.push(node);
            node = child(node, 0)?;
        }
        let (mut a, mut b) = if self.splits() {
            self.split(node, &self.cursor.path)
        } else {
            let ends = stops_at(node, &self.cursor.path);
            if ends.last() == Some(&self.cursor) {
                (node.clone(), Expr::Placeholder)
            } else if ends.first() == Some(&self.cursor) {
                // Behind a sign: `−|x` is `−□` and `x`.
                (Expr::Placeholder, node.clone())
            } else {
                return None;
            }
        };
        for up in on_way.into_iter().rev() {
            if let (Expr::Apply { op, .. }, true) = (up, is_prefix(up)) {
                a = Expr::apply(*op, [a]);
            } else {
                b = with_base(up, b);
            }
        }
        Some((a, b))
    }

    /// From the bracket of a call to the end of its name, where typing does the same.
    pub(super) fn off_call(&mut self) {
        if self.cursor.at == At::Open && matches!(self.node(), Expr::Call { .. }) {
            let name = [self.cursor.path.as_slice(), &[0]].concat();
            self.go_end(&name);
        }
    }

    /// Whether the cursor is in the place for the variable of a template.
    fn in_variable(&self) -> Option<Variable> {
        let path = &self.cursor.path;
        let (&i, up) = path.split_last()?;
        let of = |up: &[usize], i: usize| match get(&self.expr, up) {
            Some(e @ Expr::Apply { op, .. }) if is_big(e) => (i
                == if *op == Op::Integral { 3 } else { 0 })
            .then(|| Variable { big: up.to_vec(), op: *op }),
            _ => None,
        };
        if !matches!(self.node(), Expr::Id { .. } | Expr::Real(_) | Expr::Placeholder) {
            return None;
        }
        // Also the `k` of `k = 1`.
        let equal = matches!(get(&self.expr, up), Some(Expr::Apply { op: Op::Equal, .. }));
        match up.split_last() {
            Some((&k, big)) if equal && i == 0 && k == 0 => of(big, 0),
            _ => of(up, i),
        }
    }

    /// Typed in the place of a variable, which takes only a name: after an integral it goes on behind all of
    /// it, elsewhere nothing happens. True if that was it.
    pub(super) fn variable_char(&mut self, c: char) -> bool {
        if matches!(self.cursor.at, At::Whole | At::Run(..)) {
            return false;
        }
        let Some(v) = self.in_variable() else { return false };
        let empty = *self.node() == Expr::Placeholder;
        let digit = c.is_ascii_digit();
        if matches!(c, '=' | ':') || super::name_char(c) && !(digit && empty) || c == '.' && !empty
        {
            return false;
        }
        match v.op {
            Op::Integral if c != ')' => self.behind(&v.big, |e| e.char(c)),
            // A number is where the sum begins.
            Op::Summation | Op::Product if digit => {
                self.put(Expr::apply(Op::Equal, [Expr::Placeholder, Expr::real(c)]));
                let start = [v.big.as_slice(), &[0, 1]].concat();
                self.go_end(&start);
            }
            _ => {}
        }
        true
    }

    /// Do something with the cursor behind the integral at `big`. If its variable is missing, the cursor
    /// waits there after an operator.
    fn behind(&mut self, big: &[usize], act: impl FnOnce(&mut Self)) {
        // Something without letters stands for it meanwhile.
        const WHOLE: &str = "whole";
        let empty = *self.node() == Expr::Placeholder;
        let Some(whole) = get(&self.expr, big).cloned() else { return };
        replace(&mut self.expr, big, Expr::Raw(RawXml(WHOLE.into())));
        self.cursor = Cursor { path: big.to_vec(), at: At::Right };
        act(self);
        fn find(e: &Expr, path: &mut Path) -> bool {
            if matches!(e, Expr::Raw(x) if x.0 == WHOLE) {
                return true;
            }
            for i in 0..crate::tree::arity(e) {
                path.push(i);
                if child(e, i).is_some_and(|c| find(c, path)) {
                    return true;
                }
                path.pop();
            }
            false
        }
        let mut path = Path::new();
        if !find(&self.expr, &mut path) {
            return;
        }
        let base = path.split_last().is_some_and(|(&i, up)| {
            i == 0 && matches!(get(&self.expr, up), Some(Expr::Apply { op: Op::Pow, .. }))
        });
        replace(&mut self.expr, &path, if base { parens(whole) } else { whole });
        if base {
            path.push(0);
        }
        let waits = path.split_last().is_some_and(|(_, up)| {
            get(&self.expr, up).is_some_and(is_infix)
                && self.cursor == Cursor { path: [up, &[1]].concat(), at: At::Hole }
        });
        if empty && waits {
            path.push(3);
            self.cursor = Cursor { path, at: At::Hole };
        } else if self.cursor.path == path {
            self.go_end(&path);
        }
    }

    /// An operator with a place on both sides.
    pub(super) fn infix(&mut self, mut op: Op) {
        if self.after_result() {
            return;
        }
        if self.selected() {
            return self.infix_over(op);
        }
        if matches!(self.cursor.at, At::Op | At::Comma(_)) {
            return self.swap(op);
        }
        self.off_call();
        if let Some(v) = self.in_variable() {
            let start = matches!(v.op, Op::Summation | Op::Product)
                && op == Op::Equal
                && self.cursor.path.len() == v.big.len() + 1;
            if v.op == Op::Integral {
                return self.behind(&v.big, |e| e.infix(op));
            } else if !start {
                return;
            }
        }
        if self.beside_derivative(op) {
            return;
        }
        let top = self.out_of_body(row::root_of(&self.expr, &self.cursor.path), op);
        let Some(line) = get(&self.expr, &top) else { return };
        let mut r = row::flatten(line);
        let rel = self.cursor.path[top.len()..].to_vec();
        let Some(i) = r.paths.iter().position(|p| rel.starts_with(p)) else { return };
        let here = [top.as_slice(), r.paths[i].as_slice()].concat();
        let ends = stops_at(&r.operands[i], &here);
        let (first, last) = (ends.first() == Some(&self.cursor), ends.last() == Some(&self.cursor));
        // Between the factors of `5 x` it takes the place of the sign that is not there.
        let tight = matches!(op, Op::Scale | Op::Div | Op::Pow);
        let hole = if r.operands[i] == Expr::Placeholder {
            // Empty: the cursor stays, the second operand is new.
            r.operands.insert(i + 1, Expr::Placeholder);
            i
        } else if first && i > 0 && r.ops[i - 1] == Op::Scale && !tight {
            r.ops[i - 1] = op;
            return self.rebuild(&top, r, i);
        } else if first {
            // In front of `-x` its sign becomes the operator: `5 - x` (recorded).
            let positive = match &r.operands[i] {
                Expr::Apply { op: Op::Neg, args } => Some(args[0].clone()),
                Expr::Real(s) => s.strip_prefix('-').map(Expr::real),
                _ => None,
            };
            if let (Op::Scale, Some(e)) = (op, positive) {
                (r.operands[i], op) = (e, Op::Minus);
            }
            r.operands.insert(i, Expr::Placeholder);
            i
        } else if last && r.ops.get(i) == Some(&Op::Scale) && !tight {
            r.ops[i] = op;
            return self.rebuild(&top, r, i + 1);
        } else if let Some((a, b)) = (!last).then(|| self.cut(&r.operands[i], &here)).flatten() {
            let sign = matches!(&a, Expr::Apply { args, .. } if is_prefix(&a) && args[0] == Expr::Placeholder);
            r.operands[i] = a;
            r.operands.insert(i + 1, b);
            if sign {
                r.ops.insert(i, op);
                replace(&mut self.expr, &top, row::build(r));
                let new = self.operand(&top, i);
                return self.go_end(&new);
            }
            i + 1
        } else {
            r.operands.insert(i + 1, Expr::Placeholder);
            i + 1
        };
        r.ops.insert(i, op);
        self.rebuild(&top, r, hole);
    }

    /// `a·d/dx x` and then `+ 1`: Mathcad puts the sum in brackets, `a·(d/dx x + 1)`. Only for
    /// derivatives, and only behind a dot.
    fn beside_derivative(&mut self, op: Op) -> bool {
        let path = &self.cursor.path;
        let Some(big) = (0..path.len()).rev().map(|n| path[..n].to_vec()).find(|p| {
            matches!(
                get(&self.expr, p),
                Some(Expr::Apply { op: Op::Derivative | Op::PartDerivative, .. })
            )
        }) else {
            return false;
        };
        let body = [big.as_slice(), &[2]].concat();
        let factor = big.split_last().is_some_and(|(&i, up)| {
            i == 1 && matches!(get(&self.expr, up), Some(Expr::Apply { op: Op::Mult, .. }))
        });
        let at_end =
            get(&self.expr, &body).is_some_and(|e| stops_at(e, &body).last() == Some(&self.cursor));
        if !factor || !at_end || row::op_strength(op) >= IN_BODY {
            return false;
        }
        let Some(e) = get(&self.expr, &big).cloned() else { return false };
        let new = Row { operands: vec![e, Expr::Placeholder], ops: vec![op], paths: vec![] };
        let hole = self.place(&big, new, 1, false);
        self.go_start(&hole);
        true
    }

    /// An operator with something selected: that is its operand, in brackets where the two would not belong
    /// together otherwise (`a·x`, `x` selected and `+` gives `a·(x + □)`). What was selected from its start
    /// comes second.
    fn infix_over(&mut self, op: Op) {
        self.gather();
        let path = self.cursor.path.clone();
        let e = self.node().clone();
        let s = row::op_strength(op);
        // Without a dot it belongs to a single factor.
        let one = op == Op::Scale && !matches!(e, Expr::Apply { op: Op::Scale, .. });
        let min = if one || self.from_start && !joins(op) { s + 1 } else { s };
        let mut r = row::flatten(&bracket(e, min));
        let hole = if self.from_start {
            r.operands.insert(0, Expr::Placeholder);
            r.ops.insert(0, op);
            0
        } else {
            r.operands.push(Expr::Placeholder);
            r.ops.push(op);
            r.ops.len()
        };
        let hole = self.place(&path, r, hole, false);
        self.go_start(&hole);
    }

    /// Put a line in the place at `path`. It goes on with the line there if that keeps its value, else it
    /// gets brackets. `loose`: also where only the order of working out changes, `x − 12/34` to
    /// `x − 12 − 34`. Returns where its operand `at` is.
    fn place(&mut self, path: &[usize], new: Row, at: usize, loose: bool) -> Path {
        replace(&mut self.expr, path, Expr::Placeholder);
        let top = row::root_of(&self.expr, path);
        let mut r = row::flatten(get(&self.expr, &top).unwrap_or(&Expr::Placeholder));
        let weakest = new.ops.iter().map(|o| row::op_strength(*o)).min().unwrap_or(10);
        let line = row::build(new);
        let inner = row::flatten(&line).paths.get(at).cloned().unwrap_or_default();
        let i = r.paths.iter().position(|p| *p == path[top.len()..]);
        let Some(i) = i.filter(|_| r.operands.len() > 1) else {
            let min = match path.split_last() {
                Some((&i, up)) => match get(&self.expr, up) {
                    Some(e @ Expr::Apply { op, .. })
                        if is_big(e) && *op != Op::Integral && i == 2 =>
                    {
                        IN_BODY
                    }
                    Some(e) => needed(e, i),
                    None => 0,
                },
                None => 0,
            };
            let line = bracket(line, min);
            let inside: &[usize] = if matches!(line, Expr::Parens(_)) { &[0] } else { &[] };
            replace(&mut self.expr, path, line);
            return [path, inside, &inner].concat();
        };
        let left = i.checked_sub(1).map(|l| r.ops[l]).is_none_or(|l| {
            weakest > row::op_strength(l) || (loose || joins(l)) && weakest == row::op_strength(l)
        });
        let right = r.ops.get(i).is_none_or(|o| weakest >= row::op_strength(*o));
        let at = if left && right {
            super::splice(&mut r, i, &line);
            replace(&mut self.expr, &top, row::build(r));
            return self.operand(&top, i + at);
        } else {
            i
        };
        r.operands[i] = parens(line);
        replace(&mut self.expr, &top, row::build(r));
        [self.operand(&top, at).as_slice(), &[0], &inner].concat()
    }

    /// Where operand `i` of the line at `top` is.
    fn operand(&self, top: &[usize], i: usize) -> Path {
        let p = get(&self.expr, top).and_then(|e| row::flatten(e).paths.get(i).cloned());
        [top, &p.unwrap_or_default()].concat()
    }

    /// Onto the operator in front of the operand at `path`.
    fn stand_before(&mut self, mut path: Path) {
        while path.pop() == Some(0) {}
        self.cursor = Cursor { path, at: At::Op };
    }

    /// Typed on an operator: the new one takes its place, and the cursor stays on it.
    pub(super) fn swap(&mut self, op: Op) {
        if let At::Comma(i) = self.cursor.at
            && !self.drop_comma(i)
        {
            return;
        }
        if let Some((top, mut r, i)) = self.on_operator() {
            if infix_op(op) {
                r.ops[i] = op;
                replace(&mut self.expr, &top, row::build(r));
                let right = self.operand(&top, i + 1);
                self.stand_before(right);
                self.fit(&top);
                return;
            }
            let b = r.operands.remove(i + 1);
            let a = std::mem::replace(&mut r.operands[i], Expr::Placeholder);
            r.operands[i] = pair(op, a, b);
            r.ops.remove(i);
            replace(&mut self.expr, &top, row::build(r));
            self.cursor = Cursor { path: self.operand(&top, i), at: At::Op };
            return;
        }
        let path = self.cursor.path.clone();
        let Some((a, b)) = parts(self.node()) else { return };
        if infix_op(op) {
            let s = row::op_strength(op);
            let mut r = row::flatten(&bracket(a, s));
            r.ops.push(op);
            let at = r.ops.len();
            let right = row::flatten(&bracket(b, if joins(op) { s } else { s + 1 }));
            r.operands.extend(right.operands);
            r.ops.extend(right.ops);
            let right = self.place(&path, r, at, true);
            self.stand_before(right);
        } else {
            replace(&mut self.expr, &path, pair(op, a, b));
            self.cursor.at = At::Op;
            self.fit(&path);
        }
    }

    /// Two neighbours of a list become one line, with the cursor on the operator between them. False if
    /// the list needs both.
    fn drop_comma(&mut self, i: usize) -> bool {
        let up = self.cursor.path.clone();
        let (Some(a), Some(b)) = (child(self.node(), i - 1), child(self.node(), i)) else {
            return false;
        };
        let (mut r, right) = (row::flatten(a), row::flatten(b));
        let k = r.ops.len();
        r.ops.push(Op::Scale);
        r.operands.extend(right.operands);
        r.ops.extend(right.ops);
        let line = row::build(r);
        let at = match get_mut(&mut self.expr, &up) {
            Some(Expr::Call { args, .. }) => {
                args.remove(i - 1);
                args[i - 2] = line;
                [up.as_slice(), &[i - 1]].concat()
            }
            Some(Expr::Sequence(items)) if items.len() > 2 => {
                items.remove(i);
                items[i - 1] = line;
                [up.as_slice(), &[i - 1]].concat()
            }
            Some(e @ Expr::Sequence(_)) => {
                *e = line;
                up
            }
            _ => return false,
        };
        let right = self.operand(&at, k + 1);
        self.stand_before(right);
        true
    }

    /// `/`, `^`, `\` and `[`: what is before the cursor and what is behind it, one above the other.
    pub(super) fn in_two(&mut self, op: Op) {
        if self.after_result() {
            return;
        }
        if matches!(self.cursor.at, At::Op | At::Comma(_)) {
            return self.swap(op);
        }
        self.off_call();
        if let Some(v) = self.in_variable().filter(|_| !self.selected()) {
            if v.op == Op::Integral {
                self.behind(&v.big, |e| e.in_two(op));
            }
            return;
        }
        let selected = self.selected();
        self.gather();
        let mut path = self.cursor.path.clone();
        let (a, b, go) = if self.node() == &Expr::Placeholder {
            (Expr::Placeholder, Expr::Placeholder, 0)
        } else if selected {
            let e = self.node().clone();
            if self.from_start { (Expr::Placeholder, e, 0) } else { (e, Expr::Placeholder, 1) }
        } else {
            let top = row::root_of(&self.expr, &path);
            let Some(line) = get(&self.expr, &top) else { return };
            let r = row::flatten(line);
            let rel = &path[top.len()..];
            let Some(i) = r.paths.iter().position(|p| rel.starts_with(p)) else { return };
            path = [top.as_slice(), &r.paths[i]].concat();
            let mut operand = r.operands[i].clone();
            let is_first = |e: &Expr, at: &[usize]| stops_at(e, at).first() == Some(&self.cursor);
            // A sign goes into the numerator with what it belongs to: `-x/2` is `(-x)/2`. Else it stays
            // in front.
            while is_prefix(&operand) && !is_first(&operand, &path) {
                let inside = [path.as_slice(), &[0]].concat();
                let Some(inner) = child(&operand, 0).cloned() else { break };
                let sign = !matches!(operand, Expr::Apply { op: Op::Not, .. });
                if op == Op::Div && sign && !is_first(&inner, &inside) {
                    break;
                }
                (path, operand) = (inside, inner);
            }
            if is_first(&operand, &path) {
                (Expr::Placeholder, operand, 0)
            } else if stops_at(&operand, &path).last() == Some(&self.cursor) {
                (operand, Expr::Placeholder, 1)
            } else if let Some((a, b)) = self.cut(&operand, &path) {
                (a, b, 1)
            } else {
                (operand, Expr::Placeholder, 1)
            }
        };
        replace(&mut self.expr, &path, pair(op, a, b));
        self.go_start(&[path.as_slice(), &[go]].concat());
        self.fit(&path);
    }

    /// The line at `top` in two where the cursor is, and whether the first part ends in a new empty place.
    fn cut_line(&self, top: &[usize]) -> Option<(Expr, Expr, bool)> {
        if self.selected()
            || matches!(self.cursor.at, At::Op | At::Comma(_) | At::Sign)
            || row::root_of(&self.expr, &self.cursor.path) != top
        {
            return None;
        }
        let mut r = row::flatten(get(&self.expr, top)?);
        let rel = &self.cursor.path[top.len()..];
        let i = r.paths.iter().position(|p| rel.starts_with(p))?;
        let here = [top, &r.paths[i]].concat();
        let ends = stops_at(&r.operands[i], &here);
        let (a, b) = if r.operands[i] == Expr::Placeholder && r.operands.len() > 1 {
            (Expr::Placeholder, Expr::Placeholder)
        } else if ends.first() == Some(&self.cursor) {
            (Expr::Placeholder, r.operands[i].clone())
        } else if ends.last() == Some(&self.cursor) {
            (r.operands[i].clone(), Expr::Placeholder)
        } else {
            self.cut(&r.operands[i], &here)?
        };
        let new = a == Expr::Placeholder;
        let rest = Row {
            operands: std::iter::once(b).chain(r.operands.drain(i + 1..)).collect(),
            ops: r.ops.drain(i..).collect(),
            paths: vec![],
        };
        r.operands[i] = a;
        r.paths.clear();
        Some((row::build(r), row::build(rest), new))
    }

    /// `,` in a formula that is no list: a range `1, 3..9` with what is before the cursor as its first value
    /// and what is behind it as its end.
    pub(super) fn range_list(&mut self) {
        if self.after_result() {
            return;
        }
        let top = row::root_of(&self.expr, &self.cursor.path);
        // Over a selection nothing happens, unless it is all of the formula (as recorded).
        if self.selected() {
            let statement = matches!(
                self.node(),
                Expr::Define { .. } | Expr::Eval { .. } | Expr::SymEval { .. }
            ) || super::is_range(self.node());
            if self.cursor.at == At::Whole && self.cursor.path.is_empty() && !statement {
                let list = Expr::Sequence(vec![self.node().clone(), Expr::Placeholder]);
                self.put(Expr::apply(Op::Range, [list, Expr::Placeholder]));
                self.go_place(&[top.as_slice(), &[0]].concat(), 0, false);
            }
            return;
        }
        self.off_call();
        let top = row::root_of(&self.expr, &self.cursor.path);
        let Some((first, end, new)) = self.cut_line(&top) else { return };
        let list = Expr::Sequence(vec![first, Expr::Placeholder]);
        replace(&mut self.expr, &top, Expr::apply(Op::Range, [list, end]));
        self.go_place(&[top.as_slice(), &[0]].concat(), 0, new);
    }

    /// To the end of child `i` of the list at `list`, where a new place is, or to the next one.
    fn go_place(&mut self, list: &[usize], i: usize, new: bool) {
        if new {
            self.go_end(&[list, &[i]].concat());
        } else {
            self.go_start(&[list, &[i + 1]].concat());
        }
    }

    /// `,` over an arrow in the word at child `i` of `up`, a line of keywords or all there is: what is
    /// behind the cursor is the next word.
    pub(super) fn next_word(&mut self, up: &[usize], i: usize) {
        let here = [up, &[i]].concat();
        let two = if self.selected() { None } else { self.cut_line(&here) };
        let (a, b, new) = match two {
            Some(two) => two,
            None => {
                let Some(word) = get(&self.expr, &here).cloned() else { return };
                (word, Expr::Placeholder, false)
            }
        };
        if let Some(Expr::Sequence(items)) = get_mut(&mut self.expr, up) {
            items[i] = a;
            items.insert(i + 1, b);
            self.go_place(up, i, new);
        } else {
            replace(&mut self.expr, &here, Expr::Sequence(vec![a, b]));
            self.go_place(&here, 0, new);
        }
    }

    /// `,` in argument `i` of the call at `up`: what is behind the cursor is the next one.
    pub(super) fn next_argument(&mut self, up: &[usize], i: usize) {
        let here = [up, &[i]].concat();
        let two = if self.cursor.at == At::Op {
            // The comma takes the place of an operator.
            let Some((_, mut r, k)) = self.on_operator().filter(|o| o.0 == here) else { return };
            let rest = Row {
                operands: r.operands.drain(k + 1..).collect(),
                ops: r.ops.drain(k + 1..).collect(),
                paths: vec![],
            };
            r.ops.pop();
            r.paths.clear();
            Some((row::build(r), row::build(rest), false))
        } else {
            self.cut_line(&here)
        };
        let Some(Expr::Call { args, .. }) = get_mut(&mut self.expr, up) else { return };
        match two {
            Some((a, b, new)) => {
                args[i - 1] = a;
                args.insert(i, b);
                self.go_place(up, i, new);
            }
            None => {
                args.insert(i, Expr::Placeholder);
                self.go_start(&[up, &[i + 1]].concat());
            }
        }
    }

    /// `≡`: as `:`, for the whole sheet. Nothing in a definition or a sum (recorded).
    pub(super) fn define_everywhere(&mut self) {
        if !matches!(self.expr, Expr::Define { .. }) {
            self.define();
            if let Expr::Define { global, .. } = &mut self.expr {
                *global = true;
            }
        }
    }

    /// `:`: what is before the cursor is defined as what is behind it.
    pub(super) fn define(&mut self) {
        if matches!(self.expr, Expr::Define { .. } | Expr::Eval { .. } | Expr::SymEval { .. })
            || self.selected()
        {
            return;
        }
        self.off_call();
        let on_line = row::root_of(&self.expr, &self.cursor.path).is_empty();
        let (lhs, rhs, new) = if self.cursor.at == At::Op {
            if let Some((top, mut r, i)) = self.on_operator() {
                if !top.is_empty() {
                    return;
                }
                let rest = Row {
                    operands: r.operands.drain(i + 1..).collect(),
                    ops: r.ops.drain(i + 1..).collect(),
                    paths: vec![],
                };
                r.ops.pop();
                r.paths.clear();
                (row::build(r), row::build(rest), false)
            } else if let (Expr::Apply { op: Op::Div, args }, true) =
                (&self.expr, self.cursor.path.is_empty())
            {
                (args[0].clone(), args[1].clone(), false)
            } else {
                return;
            }
        } else if on_line && let Some(two) = self.cut_line(&[]) {
            two
        } else {
            // In an index or a parameter: all of it.
            (self.expr.clone(), Expr::Placeholder, false)
        };
        let lhs = match lhs {
            // `(x)` is a function still to be named.
            Expr::Parens(e) if matches!(*e, Expr::Id { .. }) => {
                self.expr = Expr::define(Expr::call(Expr::Placeholder, [*e]), rhs);
                return self.go_start(&[0, 0]);
            }
            e if definable(&e) => e,
            _ => return,
        };
        self.expr = Expr::define(lhs, rhs);
        self.go_place(&[], 0, new);
    }

    /// The place a template is in when typed: what is selected or behind the cursor becomes its body.
    pub(super) fn template(&mut self, op: Op) {
        let places = if op == Op::Integral { 4 } else { 3 };
        let new = |body: Expr| {
            let mut args = vec![Expr::Placeholder; places];
            args[2] = body;
            Expr::apply(op, args)
        };
        if self.cursor.at == At::Hole {
            let path = self.cursor.path.clone();
            self.put(new(Expr::Placeholder));
            return self.go_start(&[path.as_slice(), &[0]].concat());
        }
        if self.after_result()
            || self.in_defined_name()
            || self.in_variable().is_some()
            || matches!(self.cursor.at, At::Op | At::Comma(_) | At::Sign)
        {
            return;
        }
        if self.selected() {
            return self.template_over(op, new);
        }
        if !self.step_off_bracket() {
            return;
        }
        if op == Op::Integral {
            if self.new_factor() {
                self.template(op);
            }
            return;
        }
        let top = row::root_of(&self.expr, &self.cursor.path);
        let Some(line) = get(&self.expr, &top) else { return };
        let mut r = row::flatten(line);
        let rel = &self.cursor.path[top.len()..];
        let Some(i) = r.paths.iter().position(|p| rel.starts_with(p)) else { return };
        let here = [top.as_slice(), &r.paths[i]].concat();
        let operand = r.operands[i].clone();
        let ends = stops_at(&operand, &here);
        let first = ends.first() == Some(&self.cursor);
        let (before, behind) = if first {
            (None, operand)
        } else {
            let two = (ends.last() != Some(&self.cursor)).then(|| self.cut(&operand, &here));
            let (a, b) = two.flatten().unwrap_or((operand, Expr::Placeholder));
            (Some(a), b)
        };
        // The factors that follow are part of it; a product lets go of `·`.
        let inside =
            |o: &Op| row::op_strength(*o) >= IN_BODY && !(op == Op::Product && *o == Op::Mult);
        let n = r.ops[i..].iter().take_while(|o| inside(o)).count();
        let body = Row {
            operands: std::iter::once(behind).chain(r.operands.drain(i + 1..=i + n)).collect(),
            ops: r.ops.drain(i..i + n).collect(),
            paths: vec![],
        };
        r.operands[i] = new(row::build(body));
        let at = i + usize::from(before.is_some());
        if let Some(a) = before {
            r.operands.insert(i, a);
            r.ops.insert(i, Op::Scale);
        }
        replace(&mut self.expr, &top, row::build(r));
        let path = self.operand(&top, at);
        self.go_start(&[path.as_slice(), &[0]].concat());
    }

    /// With something selected: only an integral goes around what was selected from its end; the others do
    /// nothing then (recorded). Selected from its start, the cursor goes on to another place.
    fn template_over(&mut self, op: Op, new: impl Fn(Expr) -> Expr) {
        if !self.from_start && op != Op::Integral {
            return;
        }
        self.gather();
        let mut path = self.cursor.path.clone();
        let body = self.node().clone();
        let big = if op == Op::Integral { new(body) } else { new(bracket(body, IN_BODY)) };
        replace(&mut self.expr, &path, big.clone());
        if let Some((&0, up)) = path.split_last() {
            let up = up.to_vec();
            match get(&self.expr, &up).cloned() {
                Some(Expr::Call { func, args })
                    if !hypatia_model::is_index(&func) && args.len() == 1 =>
                {
                    let args = parens(args[0].clone());
                    replace(&mut self.expr, &up, Expr::apply(Op::Scale, [parens(big), args]));
                    path.push(0);
                }
                Some(e)
                    if (op != Op::Integral || !is_infix(&e))
                        && (has_base(&e) || is_infix(&e) && strength(&e) >= IN_BODY) =>
                {
                    replace(&mut self.expr, &path, parens(big));
                    path.push(0);
                }
                _ => {}
            }
        }
        path.push(match op {
            Op::Integral if self.from_start => 0,
            Op::Integral => 3,
            Op::Derivative | Op::PartDerivative => 0,
            _ => 1,
        });
        self.go_start(&path);
    }

    /// Delete the operator under the cursor: `1+2` becomes `12`, `a+b` becomes `ab`; what
    /// cannot be one number or name becomes an implied product.
    pub(super) fn join(&mut self) {
        if let Some((top, r, i)) = self.on_operator() {
            return self.join_at(top, r, i);
        }
        let path = self.cursor.path.clone();
        if let At::Comma(i) = self.cursor.at {
            if self.drop_comma(i) {
                self.join();
            }
        } else if is_prefix(self.node()) {
            let inner = child(self.node(), 0).cloned().unwrap_or(Expr::Placeholder);
            self.put(inner);
            self.go_start(&path);
        } else if is_postfix(self.node()) || matches!(self.node(), Expr::Apply { op: Op::Sqrt, .. })
        {
            let inner = child(self.node(), 0).cloned().unwrap_or(Expr::Placeholder);
            self.put(inner);
            self.go_end(&path);
            self.fit(&path);
        } else {
            self.join_parts(&path, 1);
        }
    }

    /// Make children `k - 1` and `k` of the construct at `up` one line and join them there.
    pub(super) fn join_parts(&mut self, up: &[usize], k: usize) -> bool {
        let Some(parent) = get(&self.expr, up) else { return false };
        if matches!(parent, Expr::Stack(_)) {
            return self.join_lines(up, k);
        }
        let whole = match parent {
            Expr::Apply { op: Op::Div | Op::Pow | Op::Column | Op::Row, .. }
            | Expr::Define { .. } => k == 1,
            // The brackets of `f(3)` go: `f3`. With several arguments they stay.
            Expr::Call { args, .. } if k == 1 => args.len() == 1,
            _ => false,
        };
        let pair = whole || k > 1 && matches!(parent, Expr::Call { .. });
        let (true, Some(a), Some(b)) = (pair, child(parent, k - 1), child(parent, k)) else {
            return false;
        };
        // The name in an index: `v[7]` becomes `v7`.
        let a = match a {
            Expr::Apply { op: Op::Index, args } => args.first().unwrap_or(a),
            a => a,
        };
        // `x:1=` becomes `x1=`: the result stays at the end of the statement.
        let (mut b, mut deep) = (b, 0);
        while let Expr::Eval { expr, .. } | Expr::SymEval { expr, .. } = b {
            (b, deep) = (expr, deep + 1);
        }
        let mut r = row::flatten(a);
        let i = r.ops.len();
        let right = row::flatten(b);
        r.operands.extend(right.operands);
        r.ops.push(Op::Scale);
        r.ops.extend(right.ops);
        let top = match get_mut(&mut self.expr, up) {
            Some(Expr::Define { rhs, .. })
                if matches!(**rhs, Expr::Eval { .. } | Expr::SymEval { .. }) =>
            {
                let statement = std::mem::replace(rhs.as_mut(), Expr::Placeholder);
                replace(&mut self.expr, up, statement);
                [up, &vec![0; deep]].concat()
            }
            Some(Expr::Call { args, .. }) if !whole => {
                args.remove(k - 1);
                [up, &[k - 1]].concat()
            }
            _ => {
                // It goes on with the line around it: `2·f(a + b)` becomes `2·fa + b`.
                replace(&mut self.expr, up, Expr::Placeholder);
                let top = row::root_of(&self.expr, up);
                let mut line = row::flatten(get(&self.expr, &top).unwrap_or(&Expr::Placeholder));
                let at = line.paths.iter().position(|p| *p == up[top.len()..]);
                if let Some(at) = at.filter(|_| line.operands.len() > 1) {
                    line.operands.splice(at..=at, r.operands);
                    line.ops.splice(at..at, r.ops);
                    self.join_at(top, line, at + i);
                    return true;
                }
                up.to_vec()
            }
        };
        self.join_at(top.clone(), r, i);
        self.fit(&top);
        true
    }

    /// Two lines of keywords become one: `simplify` over `expand` is `simplifyexpand` (recorded).
    fn join_lines(&mut self, up: &[usize], k: usize) -> bool {
        let Some(Expr::Stack(mut lines)) = get(&self.expr, up).cloned() else { return false };
        if k == 0 || k >= lines.len() {
            return false;
        }
        let items = |e: Expr| if let Expr::Sequence(v) = e { v } else { vec![e] };
        let (mut front, mut back) = (items(lines[k - 1].clone()), items(lines.remove(k)));
        let (Some(last), first) = (front.pop(), back.remove(0)) else { return false };
        let n = front.len();
        front.push(first.clone());
        front.append(&mut back);
        let several = front.len() > 1;
        lines[k - 1] = if several { Expr::Sequence(front) } else { first.clone() };
        let mut at = up.to_vec();
        if lines.len() == 1 {
            replace(&mut self.expr, up, lines.remove(0));
        } else {
            replace(&mut self.expr, up, Expr::Stack(lines));
            at.push(k - 1);
        }
        if several {
            at.push(n);
        }
        // An empty line just goes.
        if last == Expr::Placeholder {
            self.go_start(&at);
            return true;
        }
        let mut r = row::flatten(&last);
        let i = r.ops.len();
        let right = row::flatten(&first);
        r.operands.extend(right.operands);
        r.ops.push(Op::Scale);
        r.ops.extend(right.ops);
        self.join_at(at.clone(), r, i);
        self.fit(&at);
        true
    }

    fn join_at(&mut self, top: Path, mut r: Row, i: usize) {
        let Some((joined, deep, at)) = join_leaves(&r.operands[i], &r.operands[i + 1]) else {
            // `f(-3)` becomes `f - 3`.
            r.ops[i] = Op::Scale;
            if let Expr::Apply { op: Op::Neg, args } = &r.operands[i + 1] {
                let inner = args[0].clone();
                (r.operands[i + 1], r.ops[i]) = (inner, Op::Minus);
            }
            return self.rebuild(&top, r, i + 1);
        };
        r.operands[i] = joined;
        r.operands.remove(i + 1);
        r.ops.remove(i);
        replace(&mut self.expr, &top, row::build(r));
        let path = [self.operand(&top, i), vec![0; deep]].concat();
        match at {
            None => self.go_end(&path),
            Some(0) => self.go_start(&path),
            Some(n) => self.cursor = Cursor { path, at: At::Base(n) },
        }
    }
}

/// Two neighbours as one number or name, how deep in the result that is, and where they meet in it (`None`:
/// at the end). The second may have something behind it: `a` and `x²` are `ax²`.
fn join_leaves(a: &Expr, b: &Expr) -> Option<(Expr, usize, Option<usize>)> {
    use super::{Ident, imag_literal, len};
    let plain = |s: &Option<String>| s.is_none();
    Some(match (a, b) {
        (a, Expr::Placeholder) => (a.clone(), 0, None),
        (Expr::Placeholder, b) => (b.clone(), 0, Some(0)),
        (Expr::Real(a), Expr::Real(b))
            if !(a.contains('.') && b.contains('.')) && imag_literal(a).is_none() =>
        {
            (Expr::Real(format!("{a}{b}")), 0, Some(len(a)))
        }
        (Expr::Id { name: a, .. }, Expr::Real(b)) if plain(&a.sub) && !b.contains('.') => {
            (Expr::id(format!("{}{b}", a.base)), 0, Some(len(&a.base)))
        }
        (Expr::Id { name: a, .. }, Expr::Id { name: b, .. }) if plain(&a.sub) => {
            let name = Ident { base: format!("{}{}", a.base, b.base), sub: b.sub.clone() };
            (Expr::Id { name, label: None, contextual: false }, 0, Some(len(&a.base)))
        }
        // A name and brackets are a function.
        (Expr::Id { name, .. }, Expr::Parens(e)) => {
            (Expr::call(called(a.clone()), [(**e).clone()]), 1, Some(len(&name.base)))
        }
        (Expr::Id { .. } | Expr::Real(_), b) if has_base(b) && child(b, 0).is_some() => {
            let (base, deep, at) = join_leaves(a, child(b, 0)?)?;
            (with_base(b, base), deep + 1, at)
        }
        _ => return None,
    })
}
