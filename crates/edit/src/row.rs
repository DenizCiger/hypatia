//! Operators typed into a line of operands: the line is taken apart, changed and put together
//! again by precedence, so that the result never depends on the order of typing.
use crate::result::result_child;
use crate::tree::{Path, bracket, child, fits, get, has_base, is_infix, is_prefix, parens};
use hypatia_model::{Expr, Op, Strength, strength};

/// The line around `path`: the path of its topmost operator (or of the node itself).
pub fn root_of(root: &Expr, path: &[usize]) -> Path {
    let mut top = path.to_vec();
    while let Some((&i, up)) = top.split_last() {
        let (Some(parent), Some(node)) = (get(root, up), get(root, &top)) else { break };
        let part = (is_infix(parent) || is_prefix(parent)) && fits(parent, i, node);
        if !part && !(i == 0 && has_base(parent)) || is_start(root, up, i) {
            break;
        }
        top.truncate(up.len());
    }
    top
}

/// Whether child `i` of the node at `up` is the variable or the start of `k = 1` below a sum: no
/// line goes on over its `=`.
fn is_start(root: &Expr, up: &[usize], i: usize) -> bool {
    let equal = matches!(get(root, up), Some(Expr::Apply { op: Op::Equal, .. }));
    equal
        && i < 2
        && up.split_last().is_some_and(|(k, big)| {
            *k == 0
                && matches!(
                    get(root, big),
                    Some(Expr::Apply { op: Op::Summation | Op::Product, .. })
                )
        })
}

#[derive(Clone)]
pub struct Row {
    pub operands: Vec<Expr>,
    pub ops: Vec<Op>,
    /// Where each operand was, relative to the row.
    pub paths: Vec<Path>,
}

pub fn flatten(e: &Expr) -> Row {
    let mut row = Row { operands: Vec::new(), ops: Vec::new(), paths: Vec::new() };
    collect(e, &mut Vec::new(), &mut row);
    row
}

/// The line that `e` is for selecting: what is in front of an `=` or `→` and its result, or a plain line.
pub fn line(e: &Expr) -> Row {
    let Some((r, result)) = result_child(e).and_then(|r| Some((r, child(e, r)?))) else {
        return flatten(e);
    };
    let mut row = Row { operands: Vec::new(), ops: Vec::new(), paths: Vec::new() };
    for (i, side) in [(0, child(e, 0).unwrap_or(&Expr::Placeholder)), (r, result)] {
        if i > 0 {
            // Any operator: the two sides are never put together with it.
            row.ops.push(Op::Equal);
        }
        if is_infix(side) {
            collect(side, &mut vec![i], &mut row);
        } else {
            row.operands.push(side.clone());
            row.paths.push(vec![i]);
        }
    }
    row
}

fn collect(e: &Expr, path: &mut Path, row: &mut Row) {
    let Expr::Apply { op, .. } = e else {
        row.operands.push(e.clone());
        row.paths.push(path.clone());
        return;
    };
    if !is_infix(e) {
        row.operands.push(e.clone());
        row.paths.push(path.clone());
        return;
    }
    for i in 0..2 {
        if i == 1 {
            row.ops.push(*op);
        }
        let Some(c) = child(e, i) else { continue };
        path.push(i);
        if is_infix(c) && fits(e, i, c) {
            collect(c, path, row);
        } else {
            row.operands.push(c.clone());
            row.paths.push(path.clone());
        }
        path.pop();
    }
}

/// Operands `i` to `j` and the operators between them.
pub fn part(mut r: Row, i: usize, j: usize) -> Row {
    let operands = r.operands.drain(i..=j).collect();
    Row { operands, ops: r.ops.drain(i..j).collect(), paths: vec![] }
}

pub fn op_strength(op: Op) -> Strength {
    strength(&Expr::apply(op, [Expr::Placeholder, Expr::Placeholder]))
}

/// Put a row together by precedence, grouping to the left, but `a·b c` as `a·(b c)`.
pub fn build(row: Row) -> Expr {
    let alone = row.operands.len() == 1;
    let mut values: Vec<Expr> = Vec::new();
    let mut pending: Vec<Op> = Vec::new();
    let reduce = |values: &mut Vec<Expr>, op: Op| {
        let b = values.pop().unwrap_or(Expr::Placeholder);
        let a = values.pop().unwrap_or(Expr::Placeholder);
        let s = op_strength(op);
        let factor = op == Op::Mult && matches!(b, Expr::Apply { op: Op::Scale, .. });
        let b = if factor { b } else { bracket(b, s + 1) };
        values.push(Expr::apply(op, [bracket(a, s), b]));
    };
    let mut ops = row.ops.into_iter();
    for e in row.operands {
        // An operand that is itself a line was grouped on purpose: keep it together.
        values.push(if is_infix(&e) && !alone { parens(e) } else { e });
        if let Some(op) = ops.next() {
            // A factor without a dot belongs to the one before it.
            let stays = |t: Op| t == Op::Mult && op == Op::Scale;
            while let Some(top) =
                pending.pop_if(|t| op_strength(*t) >= op_strength(op) && !stays(*t))
            {
                reduce(&mut values, top);
            }
            pending.push(op);
        }
    }
    while let Some(op) = pending.pop() {
        reduce(&mut values, op);
    }
    values.pop().unwrap_or(Expr::Placeholder)
}
