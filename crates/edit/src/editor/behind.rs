//! The cursor in the result of `=` or `→`: see `result.rs`.
use super::{Behind, Editor};
use crate::Command;
use crate::cursor::{At, Cursor, stops_at, valid};
use crate::result::{Results, result_child, statements, with_results};
use crate::row;
use crate::tree::{Path, get, replace};
use hypatia_model::{Expr, NO_RESULT, Op, RawXml};

impl Editor {
    /// The formula with the results it shows, in which the cursor moves.
    pub fn view(&self) -> Expr {
        with_results(&self.expr, &self.results)
    }

    /// Tell what the formula shows behind `=` and `→` now.
    pub fn set_results(&mut self, results: Results) {
        if self.results != results {
            self.results = results;
            // A selection that no longer fits is gone.
            let view = self.view();
            if let Some((a, b)) = &self.range
                && !(valid(&view, a) && valid(&view, b))
            {
                self.range = None;
            }
        }
        self.settle();
    }

    /// The `=` or `→` that is marked to be taken away, or the call whose arguments are.
    pub fn marked(&self) -> Option<Path> {
        if self.arguments {
            return Some(self.cursor.path.clone());
        }
        self.marked.then(|| self.result_here().or_else(|| self.keywords_here())).flatten()
    }

    /// Take the mark away; whether there was one. All that keys do then that go elsewhere.
    pub fn unmark(&mut self) -> bool {
        std::mem::take(&mut self.marked) | std::mem::take(&mut self.arguments)
    }

    /// Whether the cursor or the selection is in or on a result, where nothing can be typed.
    pub fn behind_formula(&self) -> bool {
        self.result_here().is_some()
    }

    /// The `=` or `→` in whose result the cursor `c` is, or that it is on.
    fn place_of(&self, c: &Cursor) -> Option<Path> {
        statements(&self.expr).into_iter().find(|s| {
            let Some(inside) = c.path.strip_prefix(s.as_slice()) else { return false };
            match inside.first() {
                None => matches!(c.at, At::Op | At::Run(..)),
                Some(i) => get(&self.expr, s).and_then(result_child) == Some(*i),
            }
        })
    }

    fn result_here(&self) -> Option<Path> {
        self.place_of(&self.cursor)
    }

    /// The `→` over which the cursor is, in its keywords or their empty place.
    fn keywords_here(&self) -> Option<Path> {
        statements(&self.expr).into_iter().find(|s| {
            matches!(get(&self.expr, s), Some(Expr::SymEval { command: Some(_), .. }))
                && self
                    .cursor
                    .path
                    .strip_prefix(s.as_slice())
                    .is_some_and(|p| p.first() == Some(&1))
        })
    }

    pub(super) fn is_behind(&self, c: &Cursor) -> bool {
        self.place_of(c).is_some()
    }

    /// Behind an `=` or `→` with its result.
    pub(super) fn at_end_of_statement(&self) -> bool {
        self.cursor.at == At::Right
            && get(&self.expr, &self.cursor.path).and_then(result_child).is_some()
    }

    /// Behind an `=` or `→` the cursor is at the end of its result. It also goes there if its place in
    /// the result is no more.
    pub(super) fn settle(&mut self) {
        let end = if self.at_end_of_statement() {
            Some(self.cursor.path.clone())
        } else {
            self.result_here().filter(|_| !valid(&self.view(), &self.cursor))
        };
        if let Some(path) = end
            && let Some(c) =
                get(&self.view(), &path).and_then(|e| stops_at(e, &path).last().cloned())
        {
            self.cursor = c;
        }
    }

    /// Commands while the cursor is in or on a result (recorded).
    pub(super) fn in_result(&mut self, command: &Command) -> Behind {
        let marked = std::mem::take(&mut self.marked);
        let Some(at) = self.result_here() else { return self.beside_sign(command, marked) };
        let moves = moves(command);
        let deletes = matches!(command, Command::Backspace | Command::Delete);
        if marked {
            return match command {
                // The mark goes, the cursor stays.
                _ if moves => Behind::Nothing,
                Command::Char('=') | Command::Symbolic => {
                    self.marked = true;
                    Behind::Nothing
                }
                Command::Undo | Command::Redo | Command::NotYet(_) | Command::Plot => Behind::Usual,
                Command::Up | Command::Down | Command::Paste(_) => Behind::Nothing,
                _ => self.take_away(&at),
            };
        }
        if moves || matches!(command, Command::Undo | Command::Redo | Command::NotYet(_)) {
            return Behind::Usual;
        }
        let on_sign = self.cursor.at == At::Op && self.cursor.path == at;
        if deletes {
            let selected = matches!(self.cursor.at, At::Whole | At::Run(..));
            let first = [at.as_slice(), &[self.result_of(&at)]].concat();
            let first =
                get(&self.view(), &first).and_then(|e| stops_at(e, &first).first().cloned());
            // The `?` has only one place, and that is its end.
            let start = *command == Command::Backspace
                && first.as_ref() == Some(&self.cursor)
                && first.is_some_and(|c| c.at != At::Right);
            if on_sign || start {
                return self.take_away(&at);
            }
            self.marked = !selected;
            return Behind::Nothing;
        }
        // On an arrow a keyword goes to its place over it.
        if on_sign && matches!(command, Command::Keyword(_)) && self.result_of(&at) == 2 {
            self.go_end(&[at.as_slice(), &[1]].concat());
        } else {
            // As behind the whole: most things do nothing there.
            self.cursor = Cursor { path: at, at: At::Right };
        }
        Behind::FromItsEnd
    }

    /// Deleting next to the `=` or `→` or over the arrow (recorded).
    fn beside_sign(&mut self, command: &Command, marked: bool) -> Behind {
        let over = self.keywords_here();
        if marked && let Some(at) = &over {
            return match command {
                _ if moves(command) => Behind::Nothing,
                Command::Undo | Command::Redo | Command::NotYet(_) | Command::Plot => Behind::Usual,
                Command::Up | Command::Down | Command::Paste(_) => Behind::Nothing,
                _ => self.take_away(at),
            };
        }
        let back = *command == Command::Backspace;
        if !back && *command != Command::Delete {
            return Behind::Usual;
        }
        let ends = |path: &[usize]| {
            let stops = get(&self.expr, path).map(|e| stops_at(e, path)).unwrap_or_default();
            (stops.first() == Some(&self.cursor), stops.last() == Some(&self.cursor))
        };
        let Some(at) = over else {
            // In front of the sign.
            let at =
                statements(&self.expr).into_iter().find(|s| ends(&[s.as_slice(), &[0]].concat()).1);
            // An empty place there stays, and so does the sign.
            if at.is_some() && !back && self.cursor.at == At::Hole && self.cursor.path.len() > 1 {
                return Behind::Nothing;
            }
            return at.filter(|_| !back).map_or(Behind::Usual, |at| self.take_away(&at));
        };
        let place = [at.as_slice(), &[1]].concat();
        let (first, last) = ends(&place);
        if self.cursor.at == At::Hole {
            let line = self.cursor.path.split_last().is_some_and(|(_, up)| *up == place)
                && matches!(get(&self.expr, &place), Some(Expr::Stack(_)));
            return match (self.cursor.path == place || line && last && !back, back) {
                (false, _) => Behind::Usual,
                (_, true) => Behind::Nothing,
                (_, false) => self.take_away(&at),
            };
        }
        self.marked = last && !back;
        if self.marked || first && back { Behind::Nothing } else { Behind::Usual }
    }

    fn result_of(&self, at: &[usize]) -> usize {
        get(&self.expr, at).and_then(result_child).unwrap_or(1)
    }

    fn take_away(&mut self, at: &[usize]) -> Behind {
        let before = (self.expr.clone(), self.cursor.clone());
        if let Some(Expr::Eval { expr, .. } | Expr::SymEval { expr, .. }) = get(&self.expr, at) {
            let inner = (**expr).clone();
            replace(&mut self.expr, at, inner);
            self.go_end(at);
        }
        Behind::Deleted(before)
    }

    /// What is selected, for pasting it again: without the results behind `=`. `None` also where that is
    /// no part of a formula: `3 = 36` of `12·3 = 36`, or no result.
    pub fn selection(&self) -> Option<Expr> {
        if matches!(self.cursor.at, At::Run(..))
            && self.result_here() == Some(self.cursor.path.clone())
        {
            return None;
        }
        let mut e = self.selected_in(&self.view())?;
        fn plain(e: &mut Expr) {
            match e {
                Expr::Define { rhs, .. } => plain(rhs),
                Expr::Eval { expr, unit } => {
                    *unit = Some(Box::new(Expr::Placeholder));
                    plain(expr);
                }
                Expr::SymEval { result, .. } if result.as_deref().is_some_and(no_formula) => {
                    *result = None;
                }
                _ => {}
            }
        }
        plain(&mut e);
        (!no_formula(&e)).then_some(e)
    }

    /// What is selected with the results in it as they are shown, for other programs.
    pub fn selection_shown(&self) -> Option<Expr> {
        self.selected_in(&self.view())
    }

    fn selected_in(&self, view: &Expr) -> Option<Expr> {
        let node = get(view, &self.cursor.path)?;
        let e = match self.cursor.at {
            At::Whole => node.clone(),
            At::Run(i, j) => match node {
                Expr::Eval { .. } | Expr::SymEval { .. } => part_of_statement(node, i, j)?,
                _ => row::build(row::part(row::flatten(node), i, j)),
            },
            _ => return None,
        };
        (e != Expr::Placeholder).then_some(e)
    }
}

/// Operands `i` to `j` of the line that an `=` or `→` and its result are.
fn part_of_statement(e: &Expr, i: usize, j: usize) -> Option<Expr> {
    let row = row::line(e);
    let all = row.operands.len();
    let left = row.paths.iter().filter(|p| p[0] == 0).count();
    if i >= left || j < left {
        return None;
    }
    // What is complete stays as it is grouped.
    let from = if i == 0 {
        get(e, &[0])?.clone()
    } else {
        row::build(row::part(row.clone(), i, left - 1))
    };
    let to = match e {
        _ if j + 1 == all => get(e, &[result_child(e)?]).cloned()?,
        Expr::Eval { .. } if j + 2 == all => get(e, &[1, 0]).cloned()?,
        _ => row::build(row::part(row, left, j)),
    };
    let (from, to) = (Box::new(from), Box::new(to));
    Some(match e {
        Expr::SymEval { command, .. } => {
            Expr::SymEval { expr: from, command: command.clone(), result: Some(to) }
        }
        // With the place for the unit or without it.
        _ if j + 1 == all => Expr::Eval { expr: from, unit: Some(to) },
        _ => Expr::Eval { expr: from, unit: Some(Box::new(Expr::Stack(vec![*to]))) },
    })
}

/// Whether there is something in it that only a result can have.
fn no_formula(e: &Expr) -> bool {
    match e {
        Expr::Raw(RawXml(s)) => s == NO_RESULT || s.starts_with('['),
        Expr::Apply { op: Op::Scale, args } => args.iter().any(no_formula),
        Expr::Matrix { items, .. } => items.iter().any(no_formula),
        _ => false,
    }
}

/// Whether it moves the cursor or selects.
fn moves(command: &Command) -> bool {
    matches!(
        command,
        Command::Left
            | Command::Right
            | Command::OperandLeft
            | Command::OperandRight
            | Command::Home
            | Command::End
            | Command::LeafStart
            | Command::LeafEnd
            | Command::Expand
            | Command::SelectAll
            | Command::SelectLeft
            | Command::SelectRight
            | Command::Tab
    )
}
