//! Where in a formula an error is: Mathcad frames only that part. The rules are recorded
//! (recordings, set 18). What is empty or undefined is found before anything is calculated; for the
//! rest the formula is worked out again part by part, which only happens once it has failed.
use crate::calculus::failed_at;
use crate::expr::{Scope, each, eval, range_names};
use crate::{Error, Func, Value, builtins};
use hypatia_model::{Expr, Ident, Op};

/// Child indices from the root, counted as in the editor.
pub type Path = Vec<usize>;
/// The parts of a formula one frame goes around; an empty path is the whole formula.
pub type Place = Vec<Path>;

fn whole() -> Place {
    vec![vec![]]
}

pub(crate) fn under(i: usize, place: Place) -> Place {
    place.into_iter().map(|p| [&[i], p.as_slice()].concat()).collect()
}

/// What `check` found.
type Found = Option<(Error, Path)>;

fn within(i: usize, found: Found) -> Found {
    found.map(|(e, p)| (e, [&[i], p.as_slice()].concat()))
}

/// The first place in `e` that is empty, or a name that is not defined, from left to right. `bound` are
/// names that get their value inside: parameters, and the variables of sums and integrals.
pub(crate) fn check(e: &Expr, scope: &Scope, bound: &mut Vec<Ident>) -> Found {
    let one = |i: usize, a: &Expr, bound: &mut Vec<Ident>| within(i, check(a, scope, bound));
    let with = |i: usize, a: &Expr, var: Option<&Ident>, bound: &mut Vec<Ident>| {
        let before = bound.len();
        bound.extend(var.cloned());
        let found = within(i, check(a, scope, bound));
        bound.truncate(before);
        found
    };
    let name = |e: &Expr| if let Expr::Id { name, .. } = e { Some(name.clone()) } else { None };
    match e {
        Expr::Placeholder => Some((Error::Placeholder, vec![])),
        Expr::Id { name, .. } => {
            let known = bound.contains(name)
                || scope.contains_key(name)
                || name.is_infinity()
                || (name.sub.is_none()
                    && (builtins::constant(&name.base).is_some()
                        || builtins::setting(&name.base).is_some()
                        || builtins::is_builtin(&name.base)));
            (!known).then(|| (Error::Undefined(name.clone()), vec![]))
        }
        Expr::Parens(a) | Expr::Eval { expr: a, .. } => one(0, a, bound),
        Expr::Apply { op: Op::Derivative | Op::PartDerivative, args } if args.len() == 3 => {
            let order = |bound: &mut Vec<Ident>| match &args[1] {
                Expr::Placeholder => None,
                n => one(1, n, bound),
            };
            let var = name(&args[0]);
            one(0, &args[0], bound)
                .or_else(|| order(bound))
                .or_else(|| with(2, &args[2], var.as_ref(), bound))
        }
        Expr::Apply { op: Op::Integral, args } if args.len() == 4 => {
            let var = name(&args[3]);
            let empty = var.is_none().then(|| (Error::Placeholder, vec![3]));
            empty
                .or_else(|| one(0, &args[0], bound))
                .or_else(|| one(1, &args[1], bound))
                .or_else(|| with(2, &args[2], var.as_ref(), bound))
        }
        // A limit has no value with `=`: what is missing in it is told first.
        Expr::Apply { op: Op::Limit(_), args } if args.len() == 3 => {
            let var = name(&args[0]);
            let empty = var.is_none().then(|| (Error::Placeholder, vec![0]));
            empty
                .or_else(|| one(1, &args[1], bound))
                .or_else(|| with(2, &args[2], var.as_ref(), bound))
                .or_else(|| Some((Error::Unsupported("Grenzwert mit =, nur mit →"), vec![])))
        }
        Expr::Apply { op: Op::Summation | Op::Product, args } if args.len() == 3 => {
            let missing = |e: &Expr, at: &[usize]| {
                (*e == Expr::Placeholder).then(|| (Error::Placeholder, at.to_vec()))
            };
            let (var, limits) = match &args[0] {
                Expr::Apply { op: Op::Equal, args: from } if from.len() == 2 => {
                    let var = name(&from[0]);
                    let empty = var.is_none().then(|| (Error::Placeholder, vec![0, 0]));
                    let limits = empty
                        .or_else(|| missing(&from[1], &[0, 1]))
                        .or_else(|| missing(&args[1], &[1]))
                        .or_else(|| within(0, one(1, &from[1], bound)))
                        .or_else(|| one(1, &args[1], bound));
                    (var, limits)
                }
                // All values of a range.
                Expr::Id { name, .. }
                    if args[1] == Expr::Placeholder
                        && matches!(scope.get(name), Some(Value::Range(_))) =>
                {
                    (Some(name.clone()), None)
                }
                // No start.
                _ => (None, Some((Error::Placeholder, vec![0]))),
            };
            limits.or_else(|| with(2, &args[2], var.as_ref(), bound))
        }
        Expr::Apply { args, .. } | Expr::Sequence(args) | Expr::Matrix { items: args, .. } => {
            args.iter().enumerate().find_map(|(i, a)| one(i, a, bound))
        }
        Expr::Call { func, args } => one(0, func, bound)
            .or_else(|| args.iter().enumerate().find_map(|(i, a)| one(i + 1, a, bound))),
        // A symbolic result may hold names without a value.
        Expr::SymEval { .. }
        | Expr::Define { .. }
        | Expr::Real(_)
        | Expr::Str(_)
        | Expr::Stack(_)
        | Expr::Raw(_) => None,
    }
}

/// The same for a statement: `a := …`, `f(x) := …`, `… =`.
pub(crate) fn check_statement(e: &Expr, scope: &Scope) -> Found {
    let Expr::Define { lhs, rhs, .. } = e else {
        return if matches!(e, Expr::Eval { .. }) { check(e, scope, &mut vec![]) } else { None };
    };
    let mut bound = vec![];
    let left = match lhs.as_ref() {
        Expr::Placeholder => Some((Error::Placeholder, vec![0])),
        Expr::Call { func, args } => match func.as_ref() {
            // A function may call itself.
            Expr::Id { name, .. } => {
                bound.push(name.clone());
                args.iter().enumerate().find_map(|(i, a)| match a {
                    Expr::Placeholder => Some((Error::Placeholder, vec![0, i + 1])),
                    Expr::Id { name, .. } => {
                        bound.push(name.clone());
                        None
                    }
                    _ => None,
                })
            }
            _ => args
                .iter()
                .enumerate()
                .find_map(|(i, a)| within(0, within(i + 1, check(a, scope, &mut vec![])))),
        },
        Expr::Apply { op: Op::Column | Op::Row, args } if args.len() == 2 => {
            within(0, within(1, check(&args[1], scope, &mut vec![])))
        }
        _ => None,
    };
    left.or_else(|| within(1, check(rhs, scope, &mut bound)))
}

/// Where the statement `e`, which has failed, went wrong. `scope` is as it was before it.
pub(crate) fn find_statement(e: &Expr, scope: &Scope) -> Place {
    let failing = |a: &Expr| {
        let mut at = None;
        let mut s = scope.clone();
        let _ = each(&range_names(a, scope), &mut s, &mut |s| {
            eval(a, s, 0).map(|_| ()).inspect_err(|_| at = Some(find(a, s)))
        });
        at
    };
    match e {
        Expr::Define { lhs, rhs, .. } => {
            let index: Vec<(usize, &Expr)> = match lhs.as_ref() {
                Expr::Call { func, args } if !matches!(func.as_ref(), Expr::Id { .. }) => {
                    args.iter().enumerate().map(|(i, a)| (i + 1, a)).collect()
                }
                Expr::Apply { op: Op::Column | Op::Row, args } if args.len() == 2 => {
                    vec![(1, &args[1])]
                }
                _ => vec![],
            };
            let left = index.iter().find_map(|(i, a)| Some(under(*i, failing(a)?)));
            left.map(|p| under(0, p))
                .or_else(|| failing(rhs).map(|p| under(1, p)))
                .unwrap_or_else(|| under(usize::from(index.is_empty()), whole()))
        }
        e => failing(e).unwrap_or_else(whole),
    }
}

/// Where in `e`, which cannot be worked out, the error is.
fn find(e: &Expr, scope: &Scope) -> Place {
    let into = |i: usize, a: &Expr| eval(a, scope, 0).is_err().then(|| under(i, find(a, scope)));
    // The body of a sum or integral, with the variable where it failed.
    let body = |i: usize, a: &Expr, var: &Expr| {
        failed_at();
        let _ = eval(e, scope, 0);
        let (Some(t), Expr::Id { name, .. }) = (failed_at(), var) else { return None };
        let mut inner = scope.clone();
        inner.insert(name.clone(), Value::Real(t));
        eval(a, &inner, 0).is_err().then(|| under(i, find(a, &inner)))
    };
    let limit = |i: usize, a: &Expr| if infinite(a) { None } else { into(i, a) };
    let inside = match e {
        Expr::Parens(a) | Expr::Eval { expr: a, .. } => into(0, a),
        Expr::SymEval { .. } => Some(under(0, whole())),
        Expr::Apply { op: Op::Derivative | Op::PartDerivative, args } if args.len() == 3 => {
            let order = if args[1] == Expr::Placeholder { None } else { into(1, &args[1]) };
            order.or_else(|| body(2, &args[2], &args[0]))
        }
        Expr::Apply { op: Op::Integral, args } if args.len() == 4 => limit(0, &args[0])
            .or_else(|| limit(1, &args[1]))
            .or_else(|| body(2, &args[2], &args[3])),
        Expr::Apply { op: Op::Summation | Op::Product, args } if args.len() == 3 => {
            match &args[0] {
                // `k = 1..5` with an upper limit as well.
                Expr::Apply { op: Op::Equal, args: from }
                    if from.len() == 2
                        && matches!(eval(&from[1], scope, 0), Ok(Value::Range(_))) =>
                {
                    Some(vec![vec![0, 0]])
                }
                Expr::Apply { op: Op::Equal, args: from } if from.len() == 2 => into(1, &from[1])
                    .map(|p| under(0, p))
                    .or_else(|| into(1, &args[1]))
                    .or_else(|| body(2, &args[2], &from[0])),
                var => body(2, &args[2], var),
            }
        }
        Expr::Apply { op: Op::Range, args } => args.iter().enumerate().find_map(|(i, a)| match a {
            Expr::Sequence(l) => {
                l.iter().enumerate().find_map(|(k, a)| into(k, a)).map(|p| under(i, p))
            }
            a => into(i, a),
        }),
        // Its operators work on single places, which the parts alone do not know.
        Expr::Apply { op: Op::Vectorize | Op::Limit(_), .. } => None,
        Expr::Apply { op, args } => {
            let inner = args.iter().enumerate().find_map(|(i, a)| into(i, a));
            inner.or_else(|| {
                let vals: Vec<Value> = args.iter().filter_map(|a| eval(a, scope, 0).ok()).collect();
                operand(*op, &vals).map(|i| vec![vec![i]])
            })
        }
        Expr::Call { func, args } => {
            let base = match func.as_ref() {
                Expr::Apply { op: Op::Index, args } if args.len() == 1 => Some(&args[0]),
                _ => None,
            };
            base.and_then(|b| into(0, b).map(|p| under(0, p)))
                .or_else(|| args.iter().enumerate().find_map(|(i, a)| into(i + 1, a)))
                .or_else(|| {
                    let vals: Vec<Value> =
                        args.iter().filter_map(|a| eval(a, scope, 0).ok()).collect();
                    match base {
                        Some(b) => Some(index(&eval(b, scope, 0).ok()?, &vals)),
                        None => argument(func, &vals, scope),
                    }
                })
        }
        Expr::Matrix { items, .. } => items.iter().enumerate().find_map(|(i, a)| into(i, a)),
        _ => None,
    };
    inside.unwrap_or_else(whole)
}

fn infinite(e: &Expr) -> bool {
    match e {
        Expr::Id { name, .. } => name.is_infinity(),
        Expr::Parens(a) => infinite(a),
        Expr::Apply { op: Op::Neg | Op::Minus, args } if args.len() == 1 => infinite(&args[0]),
        _ => false,
    }
}

/// The operand at fault; `None` is the whole operation (sizes that do not fit, too big a result).
fn operand(op: Op, vals: &[Value]) -> Option<usize> {
    let matrix = |i: usize| matches!(vals.get(i), Some(Value::Matrix(_) | Value::Nested(_)));
    // A function or a text where a number belongs.
    if let Some(i) = vals.iter().position(|v| matches!(v, Value::Func(_) | Value::Str(_))) {
        return Some(i);
    }
    match op {
        Op::Div if vals.get(1) == Some(&Value::Real(0.0)) => Some(1),
        Op::Pow if matrix(0) => Some(0),
        Op::NthRoot if vals.first() == Some(&Value::Real(0.0)) => Some(0),
        Op::Factorial => Some(0),
        Op::Column | Op::Row => Some(usize::from(matrix(0))),
        _ => None,
    }
}

/// `v[i]`, `A[i, j]`: the number in a vector, both numbers in a matrix, or the name if it has not that
/// many.
fn index(base: &Value, vals: &[Value]) -> Place {
    let vector = match base {
        Value::Matrix(m) => m.cols == 1,
        Value::Nested(m) => m.cols == 1,
        _ => return vec![vec![0, 0]],
    };
    match vals.len() {
        1 if vector => vec![vec![1]],
        2 => vec![vec![1], vec![2]],
        _ => vec![vec![0, 0]],
    }
}

/// The argument of a function at fault, or its name if it takes another number of them.
fn argument(func: &Expr, vals: &[Value], scope: &Scope) -> Option<Place> {
    let name = Some(vec![vec![0]]);
    let only = (vals.len() == 1).then(|| vec![vec![1]]);
    let Expr::Id { name: id, .. } = func else { return None };
    let f = match scope.get(id) {
        Some(Value::Func(Func::User(u))) => {
            return if u.params.len() == vals.len() { None } else { name };
        }
        Some(Value::Func(Func::Builtin(b))) => b.name,
        Some(_) => return name,
        None => id.base.as_str(),
    };
    let counted = match crate::matrix::arity(f) {
        Some(n) => n == vals.len(),
        None if matches!(f, "augment" | "stack") => !vals.is_empty(),
        None => builtins::find(f).is_none_or(|b| b.takes(vals.len())),
    };
    if !counted {
        return name;
    }
    let bad = if vals.iter().any(|v| matches!(v, Value::Matrix(_) | Value::Nested(_))) {
        matrix_argument(f, vals)
    } else {
        let reals: Option<Vec<f64>> = vals.iter().map(|v| v.real().ok()).collect();
        reals.and_then(|v| number_argument(f, &v))
    };
    match bad {
        Some(i) => Some(vec![vec![i]]),
        // `exp(1000)` as a whole.
        None if builtins::find(f).is_some_and(|b| b.too_big(vals)) => None,
        None => only,
    }
}

/// Counted from 1.
fn number_argument(f: &str, v: &[f64]) -> Option<usize> {
    let count = |x: f64| x >= 0.0 && x.fract() == 0.0;
    let part = |x: f64| (0.0..=1.0).contains(&x);
    let first = |ok: &[bool]| ok.iter().position(|ok| !ok).map(|i| i + 1);
    match (f, v) {
        ("log", [x, _]) => Some(if *x == 0.0 { 1 } else { 2 }),
        ("mod" | "round", [_, _]) => Some(2),
        ("dnorm" | "pnorm", [_, _, sd]) => first(&[true, true, *sd > 0.0]),
        ("qnorm", [p, _, sd]) => first(&[*p > 0.0 && *p < 1.0, true, *sd > 0.0]),
        ("dbinom" | "pbinom", [k, n, p]) => first(&[k.fract() == 0.0, count(*n), part(*p)]),
        ("qbinom", [p, n, q]) => first(&[part(*p), count(*n), part(*q)]),
        ("dpois" | "ppois", [k, l]) => first(&[k.fract() == 0.0, *l >= 0.0]),
        ("qpois", [p, l]) => first(&[part(*p), *l >= 0.0]),
        ("permut" | "combin", [n, k]) => first(&[count(*n), count(*k)]),
        ("qhypergeom", [p, ..]) => first(&[part(*p)]),
        ("dt" | "pt" | "dchisq" | "pchisq" | "dexp" | "pexp", [_, d]) => first(&[true, *d > 0.0]),
        ("qt" | "qchisq" | "qexp", [p, d]) => first(&[*p > 0.0 && *p < 1.0, *d > 0.0]),
        ("dF" | "pF", [_, a, b]) => first(&[true, *a > 0.0, *b > 0.0]),
        ("qF", [p, a, b]) => first(&[*p > 0.0 && *p < 1.0, *a > 0.0, *b > 0.0]),
        _ => None,
    }
}

fn matrix_argument(f: &str, vals: &[Value]) -> Option<usize> {
    let size = |i: usize| match vals.get(i) {
        Some(Value::Matrix(m)) => Some((m.rows, m.cols)),
        _ => None,
    };
    let number = |i: usize| vals.get(i).and_then(|v| v.real().ok()).unwrap_or(-1.0);
    let place = |x: f64, len: usize| x >= 0.0 && x.fract() == 0.0 && x < len as f64;
    let first = |ok: &[bool]| ok.iter().position(|ok| !ok).map(|i| i + 1);
    match f {
        "lsolve" => match (size(0), size(1)) {
            (Some(_), Some(_)) => None,
            (a, _) => Some(if a.is_none() { 1 } else { 2 }),
        },
        "augment" | "stack" => Some((0..vals.len()).find(|i| size(*i).is_none()).unwrap_or(1) + 1),
        "corr" | "cvar" | "slope" | "intercept" => Some(if size(0).is_none() { 1 } else { 2 }),
        "csort" | "rsort" => {
            let len = size(0).map_or(0, |(r, c)| if f == "csort" { c } else { r });
            first(&[len > 0, place(number(1), len)])
        }
        "submatrix" => {
            let (r, c) = size(0)?;
            let ok: Vec<bool> =
                (1..5).map(|i| place(number(i), if i < 3 { r } else { c })).collect();
            first(&[&[true], ok.as_slice()].concat())
        }
        _ if vals.len() == 1 => Some(1),
        _ => None,
    }
}

/// The empty places in front of a `→`: those it cannot do without.
pub(crate) fn empty(e: &Expr) -> Option<Path> {
    let deeper = |i: usize, a: &Expr| empty(a).map(|p| [&[i], p.as_slice()].concat());
    match e {
        Expr::Placeholder => Some(vec![]),
        Expr::Apply { op, args } => {
            let both = args.iter().take(2).all(|a| *a == Expr::Placeholder);
            args.iter().enumerate().find_map(|(i, a)| match op {
                Op::Derivative | Op::PartDerivative if i == 1 && *a == Expr::Placeholder => None,
                Op::Integral if i < 2 && both => None,
                _ => deeper(i, a),
            })
        }
        Expr::Parens(a) | Expr::Eval { expr: a, .. } => deeper(0, a),
        Expr::Sequence(args) | Expr::Matrix { items: args, .. } => {
            args.iter().enumerate().find_map(|(i, a)| deeper(i, a))
        }
        Expr::Call { func, args } => {
            deeper(0, func).or_else(|| args.iter().enumerate().find_map(|(i, a)| deeper(i + 1, a)))
        }
        _ => None,
    }
}

/// Where an `… →` went wrong whose error is `why`; `works` tells whether a part of it can be worked out.
pub(crate) fn find_symbolic(
    expr: &Expr,
    command: Option<&Expr>,
    why: &Error,
    works: &mut dyn FnMut(&Expr) -> bool,
) -> Place {
    if let Some(p) = empty(expr) {
        return vec![[&[0], p.as_slice()].concat()];
    }
    // The first range variable that cannot be there.
    if let Error::Ranges(names) = why
        && let Some(p) = names.first().and_then(|n| first(expr, n))
    {
        return vec![[&[0], p.as_slice()].concat()];
    }
    let why = why.to_string();
    // Nothing to solve for in it.
    if why.starts_with("solve:") && matches!(expr, Expr::Real(_)) {
        return under(0, whole());
    }
    // An empty place after a keyword, or the name to solve for that has a value.
    let command = command.filter(|c| **c != Expr::Placeholder);
    let named = |c: &Expr| solved_name(c, &why);
    if let Some(p) =
        command.and_then(|c| empty_word(c).or_else(|| named(c)).or_else(|| keyword(c, &why)))
    {
        return vec![[&[1], p.as_slice()].concat()];
    }
    // An engine that takes too long would do so for every part.
    let slow = why.contains("Zeit");
    // Without a solution all of it is to blame, also a whole system.
    let unsolved = why.starts_with("Keine Lösung");
    if slow || unsolved || (command.is_some() && works(expr)) {
        return under(0, whole());
    }
    under(0, vec![descend(expr, works)])
}

/// Where `name` stands first in `e`.
fn first(e: &Expr, name: &Ident) -> Option<Path> {
    let deeper = |i: usize, a: &Expr| Some([vec![i], first(a, name)?].concat());
    match e {
        Expr::Id { name: n, .. } => (n == name).then(Vec::new),
        Expr::Parens(a) => deeper(0, a),
        Expr::Apply { args, .. } | Expr::Matrix { items: args, .. } => {
            args.iter().enumerate().find_map(|(i, a)| deeper(i, a))
        }
        Expr::Call { args, .. } => args.iter().enumerate().find_map(|(i, a)| deeper(i + 1, a)),
        _ => None,
    }
}

/// The first empty place in the keyword lines.
fn empty_word(command: &Expr) -> Option<Path> {
    match command {
        Expr::Placeholder => Some(vec![]),
        Expr::Sequence(parts) | Expr::Stack(parts) | Expr::Apply { args: parts, .. } => {
            parts.iter().enumerate().find_map(|(i, a)| Some([vec![i], empty_word(a)?].concat()))
        }
        _ => None,
    }
}

/// The name after `solve` that has a value already, if `why` says so.
fn solved_name(command: &Expr, why: &str) -> Option<Path> {
    match command {
        Expr::Id { name, .. } => why.starts_with(&format!("solve: „{name}“ hat")).then(Vec::new),
        Expr::Sequence(parts) | Expr::Stack(parts) => parts
            .iter()
            .enumerate()
            .find_map(|(i, a)| Some([vec![i], solved_name(a, why)?].concat())),
        _ => None,
    }
}

/// The keyword that the message `why` names.
fn keyword(command: &Expr, why: &str) -> Option<Path> {
    match command {
        Expr::Id { name, .. } => {
            let (word, start) = (&name.base, format!("{}:", name.base));
            (why.contains(&format!("„{word}“ gibt")) || why.starts_with(&start)).then(Vec::new)
        }
        // The condition of an `assume` that is none.
        Expr::Sequence(items) if why.starts_with("assume:") => {
            keyword(items.first()?, why)?;
            // As recorded, around the word if there is only a number.
            if items.iter().any(|e| matches!(e, Expr::Real(_))) {
                return Some(vec![0]);
            }
            let name = |e: &Expr| matches!(e, Expr::Id { .. });
            let bad = |e: &Expr| matches!(e, Expr::Apply { args, .. } if !args.iter().any(name));
            Some(vec![items.iter().position(bad).unwrap_or(1)])
        }
        Expr::Sequence(items) => {
            keyword(items.first()?, why).map(|p| [&[0], p.as_slice()].concat())
        }
        Expr::Stack(lines) => lines
            .iter()
            .enumerate()
            .find_map(|(i, l)| keyword(l, why).map(|p| [&[i], p.as_slice()].concat())),
        _ => None,
    }
}

/// The innermost part that does not work.
fn descend(e: &Expr, works: &mut dyn FnMut(&Expr) -> bool) -> Path {
    let parts: Vec<(usize, &Expr)> = match e {
        Expr::Parens(a) => vec![(0, a)],
        Expr::Apply { args, .. } | Expr::Matrix { items: args, .. } => {
            args.iter().enumerate().collect()
        }
        Expr::Call { args, .. } => args.iter().enumerate().map(|(i, a)| (i + 1, a)).collect(),
        _ => vec![],
    };
    let atom = |e: &Expr| matches!(e, Expr::Placeholder | Expr::Real(_) | Expr::Id { .. });
    for (i, a) in parts {
        if !atom(a) && !works(a) {
            return [&[i], descend(a, works).as_slice()].concat();
        }
    }
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evaluate;
    use hypatia_model::{Content, Frame, Math, MathResult, Region, Worksheet};

    fn id(s: &str) -> Expr {
        Expr::id(s)
    }
    fn n(v: f64) -> Expr {
        let digits = Expr::real(v.abs().to_string());
        if v < 0.0 { Expr::apply(Op::Neg, [digits]) } else { digits }
    }
    fn op(o: Op, a: Expr, b: Expr) -> Expr {
        Expr::apply(o, [a, b])
    }
    fn plus(a: Expr, b: Expr) -> Expr {
        op(Op::Plus, a, b)
    }
    fn over(a: Expr, b: Expr) -> Expr {
        op(Op::Div, a, b)
    }
    fn call(f: &str, args: &[f64]) -> Expr {
        Expr::call(id(f), args.iter().map(|v| n(*v)).collect::<Vec<_>>())
    }
    fn of(f: &str, args: &[&str]) -> Expr {
        Expr::call(id(f), args.iter().map(|a| id(a)).collect::<Vec<_>>())
    }
    fn matrix(rows: usize, cols: usize, items: &[f64]) -> Expr {
        Expr::Matrix { rows, cols, items: items.iter().map(|v| n(*v)).collect() }
    }

    /// The error places of the last formula, under the definitions the recordings were made with.
    fn at(e: Expr) -> Place {
        let mut all = vec![
            Expr::define(id("a"), n(2.0)),
            Expr::define(id("x"), n(0.0)),
            Expr::define(id("r"), op(Op::Range, n(0.0), n(2.0))),
            Expr::define(id("A"), matrix(2, 1, &[1.0, 2.0])),
            Expr::define(id("B"), matrix(1, 2, &[1.0, 2.0])),
            Expr::define(id("M"), matrix(2, 3, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0])),
            Expr::define(id("S"), matrix(2, 2, &[1.0, 3.0, 2.0, 5.0])),
            Expr::define(Expr::call(id("k"), [id("t")]), over(n(1.0), id("t"))),
            Expr::define(Expr::call(id("f"), [id("t")]), plus(id("t"), id("q"))),
        ];
        all.push(e);
        let regions = all
            .into_iter()
            .enumerate()
            .map(|(i, expr)| Region {
                id: i as u32,
                frame: Frame { top: i as f64, ..Frame::default() },
                content: Content::Math(Math {
                    expr,
                    result: MathResult::default(),
                    format: None,
                    kept: None,
                }),
            })
            .collect();
        let ws = Worksheet { regions, ..Worksheet::default() };
        let last = evaluate(&ws).unwrap().pop().unwrap();
        assert_eq!(last.value.is_err(), !last.at.is_empty());
        last.at
    }
    /// The places in a formula with `=`.
    fn eval_at(e: Expr) -> Place {
        let whole = at(Expr::eval(e));
        whole.into_iter().map(|p| p.strip_prefix(&[0]).unwrap().to_vec()).collect()
    }

    // Recorded from Mathcad, as all of these (recordings, set 18).
    #[test]
    fn what_is_empty_or_undefined_comes_first() {
        let zero = || Expr::Parens(Box::new(over(n(1.0), n(0.0))));
        assert_eq!(eval_at(plus(zero(), id("q"))), [[1]]);
        assert_eq!(eval_at(plus(n(1.0), Expr::Placeholder)), [[1]]);
        assert_eq!(eval_at(call("f", &[1.0])), [[0]]);
        assert_eq!(at(Expr::define(id("c"), plus(n(2.0), id("q")))), [[1, 1]]);
        let h = Expr::call(id("h"), [id("t")]);
        assert_eq!(at(Expr::define(h.clone(), plus(id("t"), Expr::Placeholder))), [[1, 1]]);
        // A function may call itself.
        assert!(at(Expr::define(h.clone(), h)).is_empty());
        let int = |body, var| Expr::apply(Op::Integral, [n(0.0), n(1.0), body, var]);
        assert_eq!(eval_at(int(id("y"), Expr::Placeholder)), [[3]]);
        assert_eq!(eval_at(int(plus(id("y"), id("q")), id("y"))), [[2, 1]]);
        let d = Expr::apply(Op::Derivative, [id("y"), Expr::Placeholder, id("y")]);
        assert_eq!(eval_at(d), [[0]]);
    }

    #[test]
    fn operators_blame_an_operand_or_the_operation() {
        assert_eq!(eval_at(plus(over(n(1.0), n(0.0)), n(1.0))), [[0, 1]]);
        assert_eq!(eval_at(plus(op(Op::Pow, n(0.0), n(-1.0)), n(1.0))), [[0]]);
        assert_eq!(eval_at(op(Op::Pow, n(10.0), n(400.0))), [[] as [usize; 0]]);
        assert_eq!(eval_at(Expr::apply(Op::Factorial, [n(2.5)])), [[0]]);
        assert_eq!(eval_at(plus(n(3.0), id("sin"))), [[1]]);
        assert_eq!(eval_at(plus(id("A"), id("B"))), [[] as [usize; 0]]);
        assert_eq!(eval_at(op(Op::Pow, id("B"), n(2.0))), [[0]]);
        assert_eq!(eval_at(op(Op::Pow, id("S"), n(0.5))), [[0]]);
        assert_eq!(eval_at(op(Op::Column, id("M"), n(3.0))), [[1]]);
        // The range is gone through until it fails.
        assert_eq!(eval_at(plus(n(1.0), over(n(1.0), id("r")))), [[1, 1]]);
        // Redefining a name from itself.
        assert_eq!(at(Expr::define(id("a"), over(id("a"), n(0.0)))), [[1, 1]]);
    }

    #[test]
    fn functions_blame_the_argument_or_the_name_or_the_call() {
        for (f, args, place) in [
            ("sin", &[1.0, 2.0][..], 0),
            ("ln", &[0.0], 1),
            ("log", &[0.0], 1),
            ("log", &[0.0, 2.0], 1),
            ("log", &[5.0, 1.0], 2),
            ("log", &[5.0, 0.0], 2),
            ("mod", &[5.0, 0.0], 2),
            ("round", &[5.0, 1.5], 2),
            ("qnorm", &[0.0, 0.0, 1.0], 1),
            ("qnorm", &[1.0, 0.0, 1.0], 1),
            ("qnorm", &[0.5, 0.0, -1.0], 3),
            ("pnorm", &[1.0, 0.0, -1.0], 3),
            ("dnorm", &[1.0, 0.0, 0.0], 3),
            ("dbinom", &[1.0, 2.5, 0.5], 2),
            ("dbinom", &[1.0, 2.0, 5.0], 3),
            ("pbinom", &[1.0, -2.0, 0.5], 2),
            ("qbinom", &[2.0, 3.0, 0.5], 1),
            ("qbinom", &[0.5, -3.0, 0.5], 2),
            ("dpois", &[1.0, -3.0], 2),
            ("qpois", &[2.0, 3.0], 1),
            ("qpois", &[0.5, -3.0], 2),
            ("permut", &[2.5, 1.0], 1),
            ("combin", &[-3.0, 2.0], 1),
            ("qhypergeom", &[2.0, 2.0, 3.0, 2.0], 1),
            ("identity", &[-1.0], 1),
            ("a", &[2.0], 0),
            ("k", &[1.0, 2.0], 0),
        ] {
            assert_eq!(eval_at(call(f, args)), [[place]], "{f} {args:?}");
        }
        for (f, args) in [
            ("combin", &[3.0, 5.0][..]),
            ("dhypergeom", &[1.0, 2.0, 3.0, 9.0]),
            ("exp", &[1000.0]),
            ("k", &[0.0]),
        ] {
            assert_eq!(eval_at(plus(call(f, args), n(1.0))), [[0]], "{f} {args:?}");
        }
        assert_eq!(eval_at(Expr::call(id("k"), [call("k", &[0.0])])), [[1]]);
    }

    #[test]
    fn matrices_blame_the_number_or_the_name() {
        let index = |m: &str, i: &[f64]| {
            let i: Vec<_> = i.iter().map(|v| n(*v)).collect();
            Expr::call(Expr::apply(Op::Index, [id(m)]), i)
        };
        assert_eq!(eval_at(index("A", &[7.0])), [[1]]);
        assert_eq!(eval_at(index("M", &[0.0, 5.0])), [[1], [2]]);
        assert_eq!(eval_at(index("A", &[0.0, 2.0])), [[1], [2]]);
        assert_eq!(eval_at(index("M", &[1.0])), [[0, 0]]);
        assert_eq!(eval_at(index("B", &[2.0])), [[0, 0]]);
        for (f, args, place) in [
            ("det", &["A"][..], 1),
            ("tr", &["M"], 1),
            ("sin", &["B"], 1),
            ("lsolve", &["A", "a"], 2),
            ("augment", &["A", "B"], 2),
            ("corr", &["S", "a"], 2),
        ] {
            assert_eq!(eval_at(of(f, args)), [[place]], "{f} {args:?}");
        }
        assert_eq!(eval_at(plus(of("lsolve", &["S", "B"]), n(1.0))), [[0]]);
        let with = |f: &str, m: &str, rest: &[f64]| {
            let rest = rest.iter().map(|v| n(*v));
            Expr::call(id(f), std::iter::once(id(m)).chain(rest).collect::<Vec<_>>())
        };
        assert_eq!(eval_at(with("submatrix", "S", &[0.0, 5.0, 0.0, 1.0])), [[3]]);
        assert_eq!(eval_at(with("csort", "S", &[7.0])), [[2]]);
    }

    #[test]
    fn bodies_are_looked_into_where_they_fail() {
        let less = Expr::Parens(Box::new(op(Op::Minus, id("i"), n(2.0))));
        let from = op(Op::Equal, id("i"), n(1.0));
        let sum = Expr::apply(Op::Summation, [from, n(3.0), over(n(1.0), less)]);
        assert_eq!(eval_at(sum), [[2, 1]]);
        let d = [id("x"), Expr::Placeholder, over(n(1.0), id("x"))];
        assert_eq!(eval_at(Expr::apply(Op::Derivative, d)), [[2, 1]]);
    }

    // Recorded (set 31).
    #[test]
    fn sums_and_limits_blame_what_is_missing_first() {
        let e = || Expr::Placeholder;
        let sum = |from, upper, body| eval_at(Expr::apply(Op::Summation, [from, upper, body]));
        let is = |v: Expr| op(Op::Equal, id("k"), v);
        let range = || op(Op::Range, n(1.0), n(5.0));
        assert_eq!(sum(is(range()), e(), id("k")), [[1]]);
        assert_eq!(sum(is(range()), n(5.0), id("k")), [[0, 0]]);
        assert_eq!(sum(is(op(Op::Scale, n(1.0), id("q"))), e(), id("k")), [[1]]);
        assert_eq!(sum(is(id("q")), n(5.0), id("k")), [[0, 1]]);
        assert_eq!(sum(is(n(1.0)), id("q"), id("k")), [[1]]);
        assert_eq!(sum(is(n(1.0)), n(3.0), id("q")), [[2]]);
        assert_eq!(sum(e(), id("q"), id("p")), [[0]]);
        assert_eq!(sum(id("q"), e(), id("p")), [[0]]);
        let limit = |point, body| {
            eval_at(Expr::apply(Op::Limit(hypatia_model::Side::Both), [id("y"), point, body]))
        };
        assert_eq!(limit(n(0.0), id("y")), [[] as [usize; 0]]);
        assert_eq!(limit(n(0.0), id("q")), [[2]]);
        assert_eq!(limit(id("q"), id("y")), [[1]]);
    }

    struct Nothing;
    impl crate::Symbolic for Nothing {
        // Division by a plain 0 and empty places fail, all else is given back.
        fn symbolic(&mut self, e: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
            fn zero(e: &Expr) -> bool {
                match e {
                    Expr::Apply { op: Op::Div, args } if args[1] == Expr::real("0") => true,
                    Expr::Apply { args, .. } => args.iter().any(zero),
                    Expr::Parens(a) => zero(a),
                    e => *e == Expr::Placeholder,
                }
            }
            match command {
                Some(Expr::Id { name, .. }) if name.base == "foo" => {
                    Err("Das Schlüsselwort „foo“ gibt es noch nicht.".into())
                }
                Some(Expr::Sequence(l)) if l[0] == id("clear") => Err("clear: geht nur ...".into()),
                Some(Expr::Sequence(_)) => Err("Keine Lösung gefunden.".into()),
                _ if zero(e) => Err("Division durch null.".into()),
                _ => Ok(e.clone()),
            }
        }
    }

    #[test]
    fn symbolic_errors_frame_the_operation_the_keyword_or_the_expression() {
        let at = |expr: Expr, command: Option<Expr>| {
            let expr = Expr::SymEval {
                expr: Box::new(expr),
                command: command.map(Box::new),
                result: None,
            };
            let content = Content::Math(Math {
                expr,
                result: MathResult::default(),
                format: None,
                kept: None,
            });
            let regions = vec![Region { id: 1, frame: Frame::default(), content }];
            let ws = Worksheet { regions, ..Worksheet::default() };
            crate::evaluate_with(&ws, Some(&mut Nothing)).unwrap().pop().unwrap().at
        };
        let sum = |b: Expr| plus(id("y"), b);
        assert_eq!(at(sum(over(n(1.0), n(0.0))), None), [[0, 1]]);
        assert_eq!(at(sum(Expr::Placeholder), None), [[0, 1]]);
        assert_eq!(at(sum(id("q")), Some(id("foo"))), [[1]]);
        let solve = Expr::Sequence(vec![id("solve"), id("x")]);
        assert_eq!(at(sum(id("q")), Some(solve)), [[0]]);
        assert!(at(sum(id("q")), None).is_empty());
        let clear = Expr::Sequence(vec![id("clear"), id("q")]);
        assert_eq!(at(sum(id("q")), Some(clear)), [[1, 0]]);
        let substitute = |b: Expr| {
            let pair = Expr::apply(Op::Equal, [id("x"), b]);
            Expr::Sequence(vec![id("foo"), pair, Expr::Placeholder])
        };
        assert_eq!(at(sum(id("q")), Some(substitute(Expr::Placeholder))), [[1, 1, 1]]);
        assert_eq!(at(sum(id("q")), Some(substitute(n(3.0)))), [[1, 2]]);
    }
}
