use hypatia_model::{Expr, Op, Strength, strength};

/// Child indices from the root.
pub type Path = Vec<usize>;

/// The editable children of `e`, in reading order.
pub fn arity(e: &Expr) -> usize {
    match e {
        Expr::Parens(_) | Expr::Eval { .. } => 1,
        Expr::Apply { args, .. } => args.len(),
        Expr::Call { args, .. } => 1 + args.len(),
        Expr::Define { .. } => 2,
        Expr::SymEval { command, .. } => 1 + usize::from(command.is_some()),
        Expr::Sequence(items) | Expr::Stack(items) => items.len(),
        Expr::Matrix { items, .. } => items.len(),
        Expr::Real(_) | Expr::Str(_) | Expr::Id { .. } | Expr::Placeholder | Expr::Raw(_) => 0,
    }
}

pub fn child(e: &Expr, i: usize) -> Option<&Expr> {
    match (e, i) {
        (Expr::Parens(a) | Expr::Eval { expr: a, .. } | Expr::SymEval { expr: a, .. }, 0) => {
            Some(a)
        }
        (Expr::SymEval { command, .. }, 1) => command.as_deref(),
        // What cannot be edited, only moved through and selected: see `result.rs`.
        (Expr::SymEval { result, .. }, 2) => result.as_deref(),
        (Expr::Eval { unit, .. }, 1) => unit.as_deref(),
        (
            Expr::Apply { args, .. }
            | Expr::Sequence(args)
            | Expr::Stack(args)
            | Expr::Matrix { items: args, .. },
            i,
        ) => args.get(i),
        (Expr::Call { func, .. }, 0) => Some(func),
        (Expr::Call { args, .. }, i) => args.get(i - 1),
        (Expr::Define { lhs, .. }, 0) => Some(lhs),
        (Expr::Define { rhs, .. }, 1) => Some(rhs),
        _ => None,
    }
}

pub fn child_mut(e: &mut Expr, i: usize) -> Option<&mut Expr> {
    match (e, i) {
        (Expr::Parens(a) | Expr::Eval { expr: a, .. } | Expr::SymEval { expr: a, .. }, 0) => {
            Some(a)
        }
        (Expr::SymEval { command, .. }, 1) => command.as_deref_mut(),
        (
            Expr::Apply { args, .. }
            | Expr::Sequence(args)
            | Expr::Stack(args)
            | Expr::Matrix { items: args, .. },
            i,
        ) => args.get_mut(i),
        (Expr::Call { func, .. }, 0) => Some(func),
        (Expr::Call { args, .. }, i) => args.get_mut(i - 1),
        (Expr::Define { lhs, .. }, 0) => Some(lhs),
        (Expr::Define { rhs, .. }, 1) => Some(rhs),
        _ => None,
    }
}

pub fn get<'a>(root: &'a Expr, path: &[usize]) -> Option<&'a Expr> {
    path.iter().try_fold(root, |e, i| child(e, *i))
}

pub fn get_mut<'a>(root: &'a mut Expr, path: &[usize]) -> Option<&'a mut Expr> {
    path.iter().try_fold(root, |e, i| child_mut(e, *i))
}

/// Put `new` at `path`; returns what was there.
pub fn replace(root: &mut Expr, path: &[usize], new: Expr) -> Option<Expr> {
    get_mut(root, path).map(|slot| std::mem::replace(slot, new))
}

/// Written between its operands on one line: fractions and powers are not.
pub fn is_infix(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op, args } if args.len() == 2 && infix_op(*op))
}

pub fn infix_op(op: Op) -> bool {
    !matches!(
        op,
        Op::Div
            | Op::Pow
            | Op::Neg
            | Op::Not
            | Op::Sqrt
            | Op::NthRoot
            | Op::Factorial
            | Op::Percent
            | Op::FunctionDerivative
            | Op::Index
            | Op::Transpose
            | Op::Column
            | Op::Row
            | Op::Abs
            | Op::Norm
            | Op::Vectorize
            | Op::Conjugate
            | Op::Derivative
            | Op::PartDerivative
            | Op::Integral
            | Op::Summation
            | Op::Product
            | Op::Limit(_)
    )
}

/// Derivative, integral, sum and product: a template with places for the variable, the bounds
/// and the body, written in two dimensions.
pub fn is_big(e: &Expr) -> bool {
    matches!(
        e,
        Expr::Apply {
            op: Op::Derivative
                | Op::PartDerivative
                | Op::Integral
                | Op::Summation
                | Op::Product
                | Op::Limit(_),
            ..
        }
    )
}

/// The ones with a sign that the cursor can stand on, between the first place and the second (and
/// for the integral, the `d` before the variable).
pub fn has_sign(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Integral | Op::Summation | Op::Product | Op::Limit(_), .. })
}

pub fn is_prefix(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Neg | Op::Not | Op::Minus, args } if args.len() == 1)
}

/// A construct whose first part stands in the line, with something behind it: `x` of `x²`, `x!`,
/// `f(x)`, `v[1]`.
pub fn has_base(e: &Expr) -> bool {
    matches!(
        e,
        Expr::Call { .. }
            | Expr::Apply {
                op: Op::Pow
                    | Op::Factorial
                    | Op::Percent
                    | Op::FunctionDerivative
                    | Op::Transpose
                    | Op::Column
                    | Op::Row
                    | Op::Index,
                ..
            }
    )
}

/// An operator behind its only operand: `x!`.
pub fn is_postfix(e: &Expr) -> bool {
    matches!(
        e,
        Expr::Apply {
            op: Op::Factorial | Op::Percent | Op::FunctionDerivative | Op::Transpose,
            ..
        }
    )
}

/// Two places one behind the other, with a stop between them: the bar of a fraction, or between a
/// base and its exponent.
pub fn has_middle(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Div | Op::Pow | Op::NthRoot | Op::Column | Op::Row, .. } => true,
        Expr::Call { func, .. } => hypatia_model::is_index(func),
        e => is_infix(e),
    }
}

/// Strength a child needs to stand at `i` in `parent` without brackets.
pub fn needed(parent: &Expr, i: usize) -> Strength {
    let s = strength(parent);
    match parent {
        Expr::Apply { op: Op::Pow, .. } if i == 0 => 9,
        Expr::Apply { op: Op::Factorial | Op::Percent, .. } => 9,
        Expr::Apply { op: Op::FunctionDerivative | Op::Transpose, .. } => 10,
        Expr::Apply { op: Op::Column | Op::Row, .. } if i == 0 => 10,
        Expr::Apply { op: Op::Range, .. } if i == 0 => 1,
        Expr::Apply {
            op:
                Op::Div
                | Op::Pow
                | Op::Sqrt
                | Op::NthRoot
                | Op::Abs
                | Op::Norm
                | Op::Vectorize
                | Op::Conjugate,
            ..
        } => 2,
        e if is_prefix(e) => s + 1,
        e if is_infix(e) => s + u8::from(i == 1),
        Expr::Call { .. } if i == 0 => 10,
        Expr::Call { .. } | Expr::Sequence(_) | Expr::Parens(_) | Expr::Matrix { .. } => 2,
        _ => 0,
    }
}

/// Like [`strength`], but a fraction holds together by itself.
pub fn holds(e: &Expr) -> Strength {
    match e {
        Expr::Apply { op: Op::Div, .. } => 8,
        _ => strength(e),
    }
}

/// Whether `e` stands without brackets as operand `i` of `parent`. An implied product stays together
/// behind a dot: `5·3 x` is `5·(3 x)`, as in Mathcad.
pub fn fits(parent: &Expr, i: usize, e: &Expr) -> bool {
    let factor = i == 1
        && matches!(parent, Expr::Apply { op: Op::Mult, .. })
        && matches!(e, Expr::Apply { op: Op::Scale, .. });
    factor || holds(e) >= needed(parent, i)
}

pub fn parens(e: Expr) -> Expr {
    Expr::Parens(Box::new(e))
}

/// `e`, bracketed if it cannot stand where `min` is needed.
pub fn bracket(e: Expr, min: Strength) -> Expr {
    if holds(&e) < min { parens(e) } else { e }
}
