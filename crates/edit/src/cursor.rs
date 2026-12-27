use crate::result::result_child;
use crate::row::{line, root_of};
use crate::tree::{
    Path, arity, child, get, has_middle, has_sign, is_big, is_infix, is_postfix, is_prefix,
};
use hypatia_model::{Expr, NO_RESULT, Op, RawXml};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    /// The node the cursor is in or at.
    pub path: Path,
    pub at: At,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// Before the n-th character of a name, number or string.
    Base(usize),
    /// The same inside a literal subscript.
    Sub(usize),
    /// In an empty placeholder.
    Hole,
    /// Just before or after a whole construct.
    Left,
    Right,
    /// On the operator of a line like `1 + 2`: the next operator typed replaces it.
    Op,
    /// On the comma before child `n` of a call or a list: an operator takes its place too.
    Comma(usize),
    /// On the `d` before the variable of an integral: nothing can be typed there. In a limit, the place for
    /// the side it comes from.
    Sign,
    /// On a bracket of a pair or a call: operators go outside, deleting takes the pair away. `Open` of a
    /// square root is the empty place for its index.
    Open,
    Close,
    /// The whole node is selected.
    Whole,
    /// Some neighbouring operands of the line at `path` are selected, as in `1 + [2 + 3]`: the
    /// first and the last, counted along the line. Need not be a part of the tree.
    Run(usize, usize),
}

/// Every place the cursor can be, in the order the right arrow visits them.
pub fn stops(e: &Expr) -> Vec<Cursor> {
    let mut out = Vec::new();
    walk(e, &mut Vec::new(), &mut out);
    out
}

/// `stops` of the node at `path`, as absolute cursors.
pub fn stops_at(e: &Expr, path: &[usize]) -> Vec<Cursor> {
    let mut out = Vec::new();
    walk(e, &mut path.to_vec(), &mut out);
    out
}

/// Which of the [`stops`] the cursor is at. The start of an index (a new one, or after Strg+-) is none of
/// its own: the arrows go on from the end of the name in front of it (recorded).
pub fn stop_of(all: &[Cursor], c: &Cursor) -> Option<usize> {
    match c.at {
        At::Sub(0) => all.iter().rposition(|s| s.path == c.path && matches!(s.at, At::Base(_))),
        _ => all.iter().position(|s| s == c),
    }
}

/// Whether the cursor can be there: one of the [`stops`], the start of an index, or a selection.
pub fn valid(e: &Expr, c: &Cursor) -> bool {
    match c.at {
        At::Sub(0) => matches!(get(e, &c.path), Some(Expr::Id { name, .. }) if name.sub.is_some()),
        At::Whole => get(e, &c.path).is_some(),
        At::Run(i, j) => i < j && get(e, &c.path).is_some_and(|e| j < line(e).operands.len()),
        _ => stops(e).contains(c),
    }
}

/// The nodes that are selected, or the one the cursor is at.
pub fn covered(e: &Expr, c: &Cursor) -> Vec<Path> {
    match (c.at, get(e, &c.path)) {
        (At::Run(i, j), Some(e)) => {
            let paths = line(e).paths;
            paths[i.min(paths.len())..(j + 1).min(paths.len())]
                .iter()
                .map(|p| [c.path.as_slice(), p].concat())
                .collect()
        }
        _ => vec![c.path.clone()],
    }
}

/// The selection from one place to another: whole operands along the line they share, else the
/// smallest node around both (Mathcad never selects single digits).
pub fn between(e: &Expr, a: &Cursor, b: &Cursor) -> Cursor {
    if a == b {
        return a.clone();
    }
    let n = a.path.iter().zip(&b.path).take_while(|(x, y)| x == y).count();
    let shared = &a.path[..n];
    let whole = |path: &[usize]| Cursor { path: path.to_vec(), at: At::Whole };
    // An `=` or `→` is one more operator between what is in front of it and its result.
    let statement = get(e, shared).and_then(result_child);
    if statement.is_none() && !get(e, shared).is_some_and(is_infix) {
        return whole(shared);
    }
    let top = root_of(e, shared);
    let Some(node) = get(e, &top) else { return whole(shared) };
    let paths = line(node).paths;
    // First and last operand at a place; an operator counts with both its neighbours.
    let at = |c: &Cursor| {
        let rel = &c.path[top.len()..];
        // The keywords belong to their arrow.
        if let Some(r) = statement
            && (rel.is_empty() || r == 2 && rel[0] == 1)
        {
            // (one inside of brackets, which only a damaged file has, comes without a result)
            let i = paths.iter().position(|p| p.first() == Some(&r))?;
            return Some((i.checked_sub(1)?, i));
        }
        if c.at == At::Op {
            let right = [rel, &[1]].concat();
            // (one inside an operand, as of a power, is a part of that)
            if let Some(i) = paths.iter().position(|p| p.starts_with(&right)) {
                return Some((i.checked_sub(1)?, i));
            }
        }
        paths.iter().position(|p| rel.starts_with(p)).map(|i| (i, i))
    };
    let (Some(a), Some(b)) = (at(a), at(b)) else { return whole(shared) };
    let (i, j) = (a.0.min(b.0), a.1.max(b.1));
    if i == 0 && j + 1 == paths.len() {
        whole(&top)
    } else if i == j {
        whole(&[top.as_slice(), &paths[i]].concat())
    } else {
        Cursor { path: top, at: At::Run(i, j) }
    }
}

fn walk(e: &Expr, path: &mut Path, out: &mut Vec<Cursor>) {
    let mut put = |path: &Path, at| out.push(Cursor { path: path.clone(), at });
    match e {
        Expr::Real(s) => {
            (0..=s.chars().count()).for_each(|i| put(path, At::Base(i)));
            return;
        }
        // The quotes belong to it: there are stops outside of them.
        Expr::Str(s) => {
            put(path, At::Left);
            (0..=s.chars().count()).for_each(|i| put(path, At::Base(i)));
            put(path, At::Right);
            return;
        }
        Expr::Id { name, .. } => {
            (0..=name.base.chars().count()).for_each(|i| put(path, At::Base(i)));
            if let Some(s) = &name.sub {
                (1..=s.chars().count()).for_each(|i| put(path, At::Sub(i)));
            }
            return;
        }
        Expr::Placeholder => {
            put(path, At::Hole);
            return;
        }
        // No result, and a matrix in a matrix, of which only the size is seen.
        Expr::Raw(RawXml(s)) if s == NO_RESULT => {
            put(path, At::Right);
            return;
        }
        Expr::Raw(RawXml(s)) if s.starts_with('[') => {
            put(path, At::Op);
            return;
        }
        Expr::Raw(_) => {
            put(path, At::Left);
            put(path, At::Right);
            return;
        }
        _ => {}
    }
    let (left, right) = edges(e);
    if left {
        put(path, At::Left);
    }
    let pair = matches!(
        e,
        Expr::Parens(_) | Expr::Matrix { .. } | Expr::Apply { op: Op::Abs | Op::Norm, .. }
    );
    let call = matches!(e, Expr::Call { func, .. } if !hypatia_model::is_index(func));
    // A square root is a root with an empty place for its index.
    if matches!(e, Expr::Apply { op: Op::Sqrt, .. }) {
        out.push(Cursor { path: path.clone(), at: At::Open });
        out.push(Cursor { path: path.clone(), at: At::Op });
    }
    // The sign of `-x` is a stop like an operator.
    if is_prefix(e) {
        out.push(Cursor { path: path.clone(), at: At::Op });
    }
    let order: Vec<usize> = match e {
        Expr::Matrix { rows, cols, .. } => {
            (0..*rows).flat_map(|r| (0..*cols).map(move |c| c * rows + r)).collect()
        }
        _ => (0..arity(e)).collect(),
    };
    for i in order {
        let integral = matches!(e, Expr::Apply { op: Op::Integral, .. });
        // On an operator, also on one that is not seen: a fraction's bar, between the factors of
        // `2 x`, between a base and its exponent, a matrix and its column number. And on `:=`.
        let define = matches!(e, Expr::Define { .. });
        if i == 1 && (has_middle(e) || has_sign(e) || define) {
            out.push(Cursor { path: path.clone(), at: At::Op });
        }
        if i == 3 && integral || i == 2 && matches!(e, Expr::Apply { op: Op::Limit(_), .. }) {
            out.push(Cursor { path: path.clone(), at: At::Sign });
        }
        if i == 0 && pair || i == 1 && call {
            out.push(Cursor { path: path.clone(), at: At::Open });
        }
        if i > 1 && matches!(e, Expr::Call { .. }) || i > 0 && matches!(e, Expr::Sequence(_)) {
            out.push(Cursor { path: path.clone(), at: At::Comma(i) });
        }
        if let Some(c) = child(e, i) {
            path.push(i);
            walk(c, path, out);
            path.pop();
        }
    }
    if let Some((i, r)) = result_of(e) {
        out.push(Cursor { path: path.clone(), at: At::Op });
        path.push(i);
        walk(r, path, out);
        path.pop();
        return;
    }
    if pair || call {
        out.push(Cursor { path: path.clone(), at: At::Close });
    }
    if is_postfix(e) {
        out.push(Cursor { path: path.clone(), at: At::Op });
    }
    if right {
        out.push(Cursor { path: path.clone(), at: At::Right });
    }
}

/// The result of an `=` or `→` and which child it is. The one of an `=` is only there in a view.
fn result_of(e: &Expr) -> Option<(usize, &Expr)> {
    let i = result_child(e)?;
    let r = child(e, i)?;
    let seen = i == 2 || matches!(r, Expr::Apply { op: Op::Scale, .. });
    seen.then_some((i, r))
}

/// Whether the cursor can stand before and after `e` itself, apart from its children's ends.
fn edges(e: &Expr) -> (bool, bool) {
    match e {
        e if is_infix(e) => (false, false),
        Expr::Apply { op: Op::Index, .. } => (false, false),
        Expr::Apply {
            op:
                Op::Pow
                | Op::Factorial
                | Op::Percent
                | Op::FunctionDerivative
                | Op::Transpose
                | Op::Column
                | Op::Row,
            ..
        } => (false, true),
        Expr::Apply { op: Op::Neg | Op::Not | Op::Minus, .. } => (true, false),
        // Mathcad leaves these with the next arrow key: no stop behind them.
        e if is_big(e) => (true, false),
        Expr::Apply { .. } | Expr::Parens(_) | Expr::Matrix { .. } => (true, true),
        Expr::Call { .. } | Expr::Eval { .. } | Expr::SymEval { .. } => (false, true),
        _ => (false, false),
    }
}
