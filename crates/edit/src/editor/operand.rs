//! Strg+← and Strg+→: to the start or end of the operand the cursor is at, then to the next one along
//! the line, then out of the construct around it (recorded).
use super::Editor;
use crate::cursor::{At, Cursor, stops_at};
use crate::result::{result_child, statements};
use crate::tree::{Path, child, get, has_base, is_infix};
use hypatia_model::Expr;

/// What only holds operands beside each other.
fn is_line(e: &Expr) -> bool {
    let holder = matches!(e, Expr::Define { .. } | Expr::Sequence(_) | Expr::Stack(_));
    holder || is_infix(e)
}

fn operands(e: &Expr, path: &mut Path, out: &mut Vec<Path>) {
    if !is_line(e) {
        return out.push(path.clone());
    }
    for (i, c) in (0..).map_while(|i| child(e, i).map(|c| (i, c))) {
        path.push(i);
        operands(c, path, out);
        path.pop();
    }
}

impl Editor {
    pub(super) fn go_beside(&mut self, right: bool) {
        // A selection stays as it is.
        if matches!(self.cursor.at, At::Whole | At::Run(..)) {
            return;
        }
        // In an empty place they are the plain arrows.
        if self.cursor.at == At::Hole {
            return self.step(if right { 1 } else { -1 });
        }
        let view = self.view();
        let here = self.cursor.clone();
        // The two ends of an operand: the one in the direction of the key, and the other.
        let ends = |path: &[usize]| {
            let all = get(&view, path).map(|e| stops_at(e, path)).unwrap_or_default();
            let (a, b) = (all.first().cloned(), all.last().cloned());
            if right { (b, a) } else { (a, b) }
        };
        let around: Vec<&[usize]> = (0..=here.path.len())
            .map(|n| &here.path[..n])
            .filter(|p| get(&view, p).is_some_and(|e| !is_line(e) && result_child(e).is_none()))
            .collect();
        // The base of a power is an operand of its own, the name of a function is not.
        let base = |p: &[usize]| {
            get(&view, p).is_some_and(|e| has_base(e) && !matches!(e, Expr::Call { .. }))
        };
        let is = |c: Option<Cursor>| c.as_ref() == Some(&here);
        let at_far = around.iter().find(|p| is(ends(p).1) && !is(ends(p).0) && !(right && base(p)));
        let at_near = around.iter().find(|p| is(ends(p).0));
        let to = if let Some(p) = at_far {
            ends(p).0
        } else if let (At::Open | At::Close, true) = (here.at, at_near.is_none()) {
            // From bracket to bracket.
            let at = if right { At::Close } else { At::Open };
            if here.at == at { ends(&here.path).0 } else { Some(Cursor { at, ..here.clone() }) }
        } else if let (At::Op | At::Comma(_), None) = (here.at, at_near) {
            // On an operator: the operand beside it.
            let k = if let At::Comma(k) = here.at { k } else { 1 };
            let mut list = vec![];
            let i = if right { k } else { k - 1 };
            let path = [here.path.as_slice(), &[i]].concat();
            if let Some(e) = get(&view, &path) {
                operands(e, &mut path.clone(), &mut list);
            }
            (if right { list.first() } else { list.last() }).and_then(|p| ends(p).0)
        } else if let Some(own) = at_near {
            // The neighbour in the line, else what is around the line.
            let outer = around.iter().rev().find(|p| p.len() < own.len());
            let mut list = vec![];
            match outer.and_then(|p| get(&view, p).map(|e| (p, e))) {
                Some((p, Expr::Call { args, .. })) if own[p.len()] > 0 => {
                    for (i, a) in args.iter().enumerate() {
                        operands(a, &mut [p, &[i + 1][..]].concat(), &mut list);
                    }
                }
                Some((p, _)) => {
                    let part = own[..=p.len()].to_vec();
                    if let Some(e) = get(&view, &part) {
                        operands(e, &mut part.clone(), &mut list);
                    }
                }
                None => {
                    let inner = statements(&view).into_iter().rev().find(|s| own.starts_with(s));
                    let part = inner.map_or(vec![], |s| own[..=s.len()].to_vec());
                    if let Some(e) = get(&view, &part) {
                        operands(e, &mut part.clone(), &mut list);
                    }
                }
            }
            let next = list.iter().position(|p| p == own).and_then(|i| {
                if right { list.get(i + 1) } else { i.checked_sub(1).and_then(|i| list.get(i)) }
            });
            // An `=` or `→` is around what is in front of it and its result.
            let statement = statements(&view)
                .into_iter()
                .rev()
                .find(|s| own.starts_with(s) && outer.is_none_or(|p| p.len() <= s.len()));
            match (next, outer, statement) {
                (Some(p), ..) => ends(p).0,
                (None, _, Some(s)) if !is(ends(&s).0) => ends(&s).0,
                (None, Some(p), _) => ends(p).0,
                (None, None, _) => ends(&[]).0,
            }
        } else {
            around.last().and_then(|p| ends(p).0)
        };
        if let Some(c) = to {
            self.cursor = c;
        }
    }
}
