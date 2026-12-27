//! What is selected, how it grows, and where the arrow keys go from it (recorded).
use super::Editor;
use crate::cursor::{At, Cursor, between, covered, stop_of, stops, stops_at, valid};
use crate::row;
use crate::tree::{Path, child, fits, get, is_infix};
use hypatia_model::{Expr, Op, strength};

/// The operands of a sum or a product of any length, from the left: `a`, `b·c`, `d` of `a − b·c + d`.
fn terms(root: &Expr, path: &[usize]) -> Vec<Path> {
    let (mut at, mut out) = (path.to_vec(), vec![]);
    while let Some(node) = get(root, &at).filter(|e| is_infix(e)) {
        out.push([at.as_slice(), &[1]].concat());
        let left = child(node, 0);
        at.push(0);
        let scale = |e: &Expr| matches!(e, Expr::Apply { op: Op::Scale, .. });
        if !left.is_some_and(|l| {
            is_infix(l)
                && fits(node, 0, l)
                && strength(l) == strength(node)
                && scale(l) == scale(node)
        }) {
            break;
        }
    }
    out.push(at);
    out.reverse();
    out
}

impl Editor {
    /// Whether something is selected; an empty place that is selected is only an empty place.
    pub(super) fn selected(&self) -> bool {
        match self.cursor.at {
            At::Whole => *self.node() != Expr::Placeholder,
            At::Run(..) => true,
            _ => false,
        }
    }

    /// Select from one of the [`stops`] to another, as dragging the mouse does.
    pub fn select(&mut self, from: Cursor, to: Cursor) {
        let view = self.view();
        if valid(&view, &from) && valid(&view, &to) {
            self.unmark();
            self.cursor = between(&view, &from, &to);
            self.from_start = self.follows(&to, &from);
            self.range = Some((from, to));
        }
    }

    /// Whether `a` comes after `b`.
    fn follows(&self, a: &Cursor, b: &Cursor) -> bool {
        let all = stops(&self.view());
        stop_of(&all, a) > stop_of(&all, b)
    }

    /// The first and the last stop of what is selected.
    fn ends(&self) -> Option<(Cursor, Cursor)> {
        let view = self.view();
        let paths = covered(&view, &self.cursor);
        let at = |p: &Path| Some(stops_at(get(&view, p)?, p));
        let first = at(paths.first()?)?.first()?.clone();
        Some((first, at(paths.last()?)?.last()?.clone()))
    }

    /// Out of a selection the cursor goes to the side where that began, or, if the arrow points away from
    /// the selection there, one stop further.
    pub(super) fn step(&mut self, by: isize) {
        let selected = matches!(self.cursor.at, At::Whole | At::Run(..));
        let range = self.range.take();
        if selected {
            let Some((first, last)) = self.ends() else { return };
            self.cursor = if self.from_start { first } else { last };
            if self.from_start != (by < 0) {
                return;
            }
        } else if let Some((from, _)) = range {
            self.cursor = from;
            return;
        }
        let all = stops(&self.view());
        if let Some(i) = stop_of(&all, &self.cursor)
            && let Some(c) = i.checked_add_signed(by).and_then(|i| all.get(i))
        {
            self.cursor = c.clone();
        }
    }

    /// Move the far end of the selection until something else is selected.
    pub(super) fn extend(&mut self, by: isize) {
        let (from, mut to) = match self.range.take() {
            Some(r) => r,
            // A selection made another way is extended over its far side.
            None if matches!(self.cursor.at, At::Whole | At::Run(..)) => {
                let Some((first, last)) = self.ends() else { return };
                if by < 0 { (last, first) } else { (first, last) }
            }
            None => (self.cursor.clone(), self.cursor.clone()),
        };
        let view = self.view();
        let all = stops(&view);
        let mut i = stop_of(&all, &to);
        while let Some(c) = i.and_then(|i| i.checked_add_signed(by)).and_then(|i| all.get(i)) {
            to = c.clone();
            i = i.and_then(|i| i.checked_add_signed(by));
            let new = between(&view, &from, &to);
            if new != self.cursor {
                self.cursor = new;
                break;
            }
        }
        self.from_start = self.follows(&to, &from);
        self.range = Some((from, to));
    }

    /// The arrow keys come back here after a selection.
    pub(super) fn remember_start(&mut self) {
        if !matches!(self.cursor.at, At::Whole | At::Run(..)) {
            // On an operator or behind something it counts as begun at the end.
            self.from_start = match self.cursor.at {
                At::Hole => false,
                At::Open => true,
                _ => {
                    let view = self.view();
                    let own = get(&view, &self.cursor.path)
                        .map_or(vec![], |e| stops_at(e, &self.cursor.path));
                    own.first() == Some(&self.cursor)
                }
            };
            self.range = Some((self.cursor.clone(), self.cursor.clone()));
        }
    }

    /// Whether Left or Right only end a selection, or lead back to where one was begun.
    pub fn selecting(&self) -> bool {
        self.range.is_some() || matches!(self.cursor.at, At::Whole | At::Run(..))
    }

    /// Leertaste: the next bigger part; from the whole formula back to where the cursor was. In a sum it
    /// takes one term after the other to the left: `c`, `b + c`, `a + b + c`.
    pub(super) fn expand(&mut self) {
        if self.cursor.at == At::Whole && self.cursor.path.is_empty() {
            match &self.range {
                // The next Left or Right only ends this: the cursor stays (recorded).
                Some((from, _)) => self.cursor = from.clone(),
                None => self.go_end(&[]),
            }
            return;
        }
        self.remember_start();
        // From the empty place for a unit the whole result is next (recorded).
        if self.cursor.at == At::Hole && self.is_behind(&self.cursor) {
            self.cursor.path.pop();
            self.cursor.at = At::Whole;
            return;
        }
        if let Some(c) = self.one_more_term() {
            self.cursor = c;
            return;
        }
        // An empty place is selected as it is (recorded: space-empty.txt).
        if matches!(self.cursor.at, At::Whole | At::Hole) {
            self.cursor.path.pop();
        }
        self.cursor.at = At::Whole;
    }

    /// The selection with the term before it, in a line of them; on an operator, both its neighbours.
    fn one_more_term(&self) -> Option<Cursor> {
        let view = self.view();
        let path = &self.cursor.path;
        let node = get(&view, path)?;
        let whole = |path: &[usize]| Cursor { path: path.to_vec(), at: At::Whole };
        // The line, and its first term that is covered already.
        let (line, first) = match self.cursor.at {
            At::Op if is_infix(node) => {
                let n = terms(&view, path).len() - 1;
                (path.clone(), n)
            }
            At::Whole | At::Hole => {
                let (&i, up) = path.split_last()?;
                let parent = get(&view, up).filter(|e| i == 1 && is_infix(e))?;
                if !fits(parent, 1, node) {
                    return None;
                }
                (up.to_vec(), terms(&view, up).len() - 1)
            }
            At::Run(i, j) => {
                let paths = row::flatten(node).paths;
                let (a, b) = (paths.get(i)?, paths.get(j)?);
                let n = a.iter().zip(b).take_while(|(x, y)| x == y).count();
                let line = [path.as_slice(), &b[..n]].concat();
                let start = [path.as_slice(), a].concat();
                let all = terms(&view, &line);
                (line, all.iter().position(|t| start.starts_with(t))?)
            }
            _ => return None,
        };
        let all = terms(&view, &line);
        if first <= 1 {
            return Some(whole(&line));
        }
        let from = stops_at(get(&view, &all[first - 1])?, &all[first - 1]);
        let to = stops_at(get(&view, all.last()?)?, all.last()?);
        Some(between(&view, from.first()?, to.last()?))
    }
}
