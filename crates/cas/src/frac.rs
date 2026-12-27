//! `series` and `parfrac`: FriCAS's answers shaped the way Mathcad shows them (recorded from
//! Mathcad in series*.txt and parfrac.txt).

use crate::plain::{self, Factors, Sum, polynomial_with};
use crate::poly::join;
use crate::simplest::whole_numbers;
use hypatia_model::{Expr, Ident, Op};

/// `(negative, numerator, denominator)` of a whole number or a quotient of whole numbers.
fn rational(e: &Expr) -> Option<(bool, String, String)> {
    let whole = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    match e {
        Expr::Real(s) if whole(s) => Some((false, s.clone(), "1".into())),
        Expr::Real(s) if s.starts_with('-') && whole(&s[1..]) => {
            Some((true, s[1..].into(), "1".into()))
        }
        Expr::Apply { op: Op::Neg, args } if args.len() == 1 => {
            rational(&args[0]).map(|(n, a, b)| (!n, a, b))
        }
        Expr::Apply { op: Op::Div, args } if args.len() == 2 => match (&args[0], &args[1]) {
            (a, Expr::Real(b)) if whole(b) => {
                rational(a).map(|(neg, a, one)| (neg, a, if one == "1" { b.clone() } else { one }))
            }
            _ => None,
        },
        _ => None,
    }
}

fn is_sum(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Plus | Op::Minus, .. })
}

/// `x − a` as a factor of a series, for a power other than 1 or beside a number.
pub struct Step {
    pub plain: Expr,
    pub factor: Expr,
}

impl Step {
    pub fn new(v: &Ident, at: Option<&Expr>) -> Self {
        let x = Expr::Id { name: v.clone(), label: None, contextual: false };
        let zero = |e: &Expr| matches!(e, Expr::Real(s) if s.parse() == Ok(0.0));
        let at = match at {
            Some(Expr::Parens(a)) => a.as_ref().clone(),
            Some(a) if !zero(a) => a.clone(),
            _ => return Step { plain: x.clone(), factor: x },
        };
        let is_pi = |e: &Expr| matches!(e, Expr::Id { name, .. } if name.base == "π");
        let plain = match &at {
            Expr::Real(s) if s.starts_with('-') => {
                Expr::apply(Op::Plus, [x, Expr::real(s[1..].to_owned())])
            }
            Expr::Apply { op: Op::Neg, args } if args.len() == 1 => {
                Expr::apply(Op::Plus, [x, args[0].clone()])
            }
            // `−π + x`, `(−π + 2·x)/2`, `(4·x − π)/4`.
            e if is_pi(e) => Expr::apply(Op::Plus, [Expr::apply(Op::Neg, [at]), x]),
            Expr::Apply { op: Op::Div, args } if args.len() == 2 && is_pi(&args[0]) => {
                let (pi, below) = (args[0].clone(), args[1].clone());
                let x = Expr::apply(Op::Mult, [below.clone(), x]);
                let above = if below == Expr::real("2") {
                    Expr::apply(Op::Plus, [Expr::apply(Op::Neg, [pi]), x])
                } else {
                    Expr::apply(Op::Minus, [x, pi])
                };
                let e = Expr::apply(Op::Div, [above, below]);
                return Step { plain: e.clone(), factor: e };
            }
            e if is_sum(e) => Expr::apply(Op::Minus, [x, Expr::Parens(Box::new(at))]),
            _ => Expr::apply(Op::Minus, [x, at]),
        };
        Step { factor: Expr::Parens(Box::new(plain.clone())), plain }
    }
}

/// The series from `coeffs` (the coefficient of `(v − a)^k` at index `k − lowest`): `n` orders from
/// the first non-zero power on, so `n = 4` of `ln(1 + x)` ends at `x⁴`, `n = 4` of `exp(x)` at `x³`.
pub fn series(
    coeffs: &[Expr],
    lowest: i32,
    step: &Step,
    n: usize,
    decimal: bool,
) -> Result<Expr, String> {
    let zero = |e: &Expr| matches!(e, Expr::Real(s) if s.parse() == Ok(0.0));
    let Some(first) = coeffs.iter().position(|c| !zero(c)) else {
        return Ok(Expr::real(if decimal { "0.0" } else { "0" }));
    };
    if first + n > coeffs.len() {
        return Err("series: zu viele Ordnungen.".into());
    }
    let mut items: Vec<(bool, Expr)> = Vec::new();
    for (i, c) in coeffs.iter().enumerate().take(first + n).skip(first) {
        let k = lowest + i as i32;
        if zero(c) {
            continue;
        }
        let (neg, magnitude) = match (rational(c), c) {
            (Some((neg, a, b)), _) => (
                neg,
                if b == "1" {
                    Expr::Real(a)
                } else {
                    Expr::apply(Op::Div, [Expr::Real(a), Expr::Real(b)])
                },
            ),
            (None, Expr::Real(s)) if s.starts_with('-') => (true, Expr::real(s[1..].to_owned())),
            (None, Expr::Apply { op: Op::Neg, args }) if args.len() == 1 => (true, args[0].clone()),
            (None, other) => (false, other.clone()),
        };
        let unit = matches!(&magnitude, Expr::Real(s) if s.parse() == Ok(1.0));
        let leading = items.is_empty();
        let power = match k {
            0 => None,
            1 if unit && leading => Some(step.plain.clone()),
            1 => Some(step.factor.clone()),
            _ => {
                let k = if decimal { format!("{k}.0") } else { k.to_string() };
                let base = match &step.factor {
                    e @ (Expr::Parens(_) | Expr::Id { .. }) => e.clone(),
                    e => Expr::Parens(Box::new(e.clone())),
                };
                Some(Expr::apply(Op::Pow, [base, Expr::Real(k)]))
            }
        };
        let term = match power {
            None => magnitude,
            Some(p) if unit => p,
            Some(p) => {
                let m = if is_sum(&magnitude) {
                    Expr::Parens(Box::new(magnitude))
                } else if neg && leading {
                    // A leading minus on a coefficient is bracketed: `(−1/6)·x³`.
                    return_neg(&mut items, magnitude, p);
                    continue;
                } else {
                    magnitude
                };
                Expr::apply(Op::Mult, [m, p])
            }
        };
        items.push((neg, term));
    }
    Ok(join(items))
}

/// Pushes `(−c)·p` as a first term, with the minus inside the bracket and no sign outside.
fn return_neg(items: &mut Vec<(bool, Expr)>, magnitude: Expr, p: Expr) {
    let c = Expr::Parens(Box::new(Expr::apply(Op::Neg, [magnitude])));
    items.push((false, Expr::apply(Op::Mult, [c, p])));
}

/// The summands of `e` with their signs.
fn terms(e: &Expr) -> Vec<(bool, Expr)> {
    let flip = |v: Vec<(bool, Expr)>| v.into_iter().map(|(n, e)| (!n, e)).collect::<Vec<_>>();
    match e {
        Expr::Parens(a) => terms(a),
        Expr::Apply { op: Op::Plus, args } if args.len() == 2 => {
            let mut v = terms(&args[0]);
            v.extend(terms(&args[1]));
            v
        }
        Expr::Apply { op: Op::Minus, args } if args.len() == 2 => {
            let mut v = terms(&args[0]);
            v.extend(flip(terms(&args[1])));
            v
        }
        Expr::Apply { op: Op::Neg, args } if args.len() == 1 => flip(terms(&args[0])),
        Expr::Real(s) if s.starts_with('-') => vec![(true, Expr::Real(s[1..].into()))],
        Expr::Apply { op: Op::Mult, args } if args.len() == 2 => match &args[0] {
            Expr::Apply { op: Op::Neg, args: inner } if inner.len() == 1 => {
                let rest = if inner[0] == Expr::real("1") {
                    args[1].clone()
                } else {
                    Expr::apply(Op::Mult, [inner[0].clone(), args[1].clone()])
                };
                vec![(true, rest)]
            }
            Expr::Real(s) if s.starts_with('-') => {
                let c = Expr::Real(s[1..].into());
                let rest = if s == "-1" {
                    args[1].clone()
                } else {
                    Expr::apply(Op::Mult, [c, args[1].clone()])
                };
                vec![(true, rest)]
            }
            _ => vec![(false, e.clone())],
        },
        other => vec![(false, other.clone())],
    }
}

fn bracket(d: Expr) -> Expr {
    match d {
        d if is_sum(&d) => Expr::Parens(Box::new(d)),
        Expr::Apply { op: Op::Pow, mut args } if args.len() == 2 && is_sum(&args[0]) => {
            let b = args.remove(0);
            Expr::apply(Op::Pow, [Expr::Parens(Box::new(b)), args.remove(0)])
        }
        d => d,
    }
}

/// FriCAS's partial fractions as Mathcad writes them: `5/(3·(x − 1)) + 1/(3·(x + 2))`, a negative
/// numerator as a minus in front of the fraction, `−(2·x + 1)/x²` as `− (2·x + 1)/x²`.
/// The same polynomial written as Mathcad does (`x² − 2·x + 1`, no `+ (−2)·x`).
pub fn tidy_sum(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Div, mut args } if args.len() == 2 => {
            let d = args.remove(1);
            Expr::apply(Op::Div, [args.remove(0), tidy_sum(d)])
        }
        e if is_sum(&e) => join(terms(&e)),
        e => e,
    }
}

pub fn parfrac(e: &Expr, v: &hypatia_model::Ident) -> Expr {
    parts(e, v).unwrap_or_else(|| {
        // Something else than polynomials.
        join(terms(e).into_iter().map(|(neg, t)| fraction(neg, t)).collect())
    })
}

/// A fraction with its sign, and the polynomial beside the fractions.
fn parts(e: &Expr, v: &hypatia_model::Ident) -> Option<Expr> {
    let mentions = |e: &Expr| crate::system::mentions(e, v);
    let whole = |n: i128| Expr::real(n.to_string());
    let one = Sum::from([(Factors::new(), (1, 1))]);
    let mut fractions: Vec<(bool, Expr)> = vec![];
    let mut rest = Sum::new();
    let no_whole_part = terms(e)
        .iter()
        .all(|(_, t)| matches!(t, Expr::Apply { op: Op::Div, args } if mentions(&args[1])));
    // `(1 − x)/x²` stands behind `1/(x + 1)`.
    let mut turned: Vec<(bool, Expr)> = vec![];
    for (neg, t) in in_order(terms(e), v) {
        let (n, d) = match &t {
            Expr::Apply { op: Op::Div, args } if mentions(&args[1]) => (&args[0], &args[1]),
            t => {
                rest = plain::add(&rest, &polynomial_with(t, true)?, if neg { -1 } else { 1 })?;
                continue;
            }
        };
        // `(1/(b − a))/(x − b)`
        let (n, letters) = match strip_neg(n) {
            (minus, Expr::Apply { op: Op::Div, args })
                if plain::with_number(&args[1]).is_none() =>
            {
                (
                    if minus { Expr::apply(Op::Neg, [args[0].clone()]) } else { args[0].clone() },
                    Some(args[1].clone()),
                )
            }
            _ => (n.clone(), None),
        };
        let n = polynomial_with(&n, true)?;
        let n = if neg { plain::times(&n, &Factors::new(), (-1, 1))? } else { n };
        let (n, k) = whole_numbers(&n, &one)?;
        let k = k.values().next()?.0;
        // Beside a whole-number part `−x/(x² + 1)` keeps its minus above the line.
        let minus = n.values().all(|r| r.0 < 0)
            && (no_whole_part || n.len() == 1 && !plain::show(&n).is_some_and(|e| mentions(&e)));
        let n = if minus { plain::times(&n, &Factors::new(), (-1, 1))? } else { n };
        let (front, below) = whole_numbers(&polynomial_with(d, true)?, &one)?;
        let below = below.values().next()?.0;
        let d = plain::show(&front)?;
        let d = if below == 1 { d } else { Expr::apply(Op::Div, [d, whole(below)]) };
        let sum = |e: Expr| match e {
            e @ Expr::Apply { op: Op::Plus | Op::Minus, .. } => Expr::Parens(Box::new(e)),
            e => e,
        };
        let mut fronts: Vec<Expr> = if k == 1 { vec![] } else { vec![whole(k)] };
        fronts
            .extend(letters.map(|l| {
                sum(polynomial_with(&l, true).and_then(|s| plain::show(&s)).unwrap_or(l))
            }));
        let d = match fronts.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b])) {
            Some(f) => Expr::apply(Op::Mult, [f, sum(d)]),
            None => d,
        };
        let first = plain::show(&n)?;
        let above = number_first(&n)?;
        let f = Expr::apply(Op::Div, [above.clone(), d]);
        if above != first && no_whole_part { &mut turned } else { &mut fractions }.push((minus, f));
    }
    fractions.extend(turned);
    let below = rest.values().fold(1i128, |l, r| l / crate::simplest::gcd(l, r.1) * r.1);
    let has_minus = |s: &Sum| s.values().any(|r| r.0 < 0);
    if below != 1 {
        // `(2·3/(x − 2) + (x + 2))/2`
        let mut above: Vec<(bool, Expr)> = vec![];
        for (minus, f) in fractions {
            let f = if minus { Expr::apply(Op::Neg, [f]) } else { f };
            above.push((false, Expr::apply(Op::Mult, [whole(below), f])));
        }
        let rest = plain::times(&rest, &Factors::new(), (below, 1))?;
        let shown = plain::show(&rest)?;
        let shown = if has_minus(&rest) { Expr::Parens(Box::new(shown)) } else { shown };
        above.push((false, shown));
        return Some(Expr::apply(Op::Div, [join(above), whole(below)]));
    }
    let rest_terms: Vec<(bool, Expr)> =
        if rest.is_empty() { vec![] } else { terms(&plain::show(&rest)?) };
    if rest_terms.is_empty() || fractions.is_empty() {
        // The ones added first.
        fractions.sort_by_key(|(minus, _)| *minus);
        let more = fractions.iter().filter(|(minus, _)| !minus).count();
        if rest_terms.is_empty() && more > 0 {
            let mut less = fractions.split_off(more);
            if less.len() > 1 {
                // `1/x − ((x + 1)/(2·(x² + 1)) + 1/(2·(x + 1)))`: the higher powers first.
                less.sort_by_key(|(_, f)| match f {
                    Expr::Apply { args, .. } => degree_of(&args[1], v),
                    _ => 0,
                });
                let all = less.into_iter().rev().map(|(_, f)| (false, f)).collect();
                less = vec![(true, Expr::Parens(Box::new(join(all))))];
            }
            if more > 1 && !less.is_empty() {
                // `1/(2·x) + (1/(2·(x + 2)) − 1/(x + 1))`
                less.splice(0..0, fractions.pop());
                less = vec![(false, Expr::Parens(Box::new(join(less))))];
            }
            fractions.extend(less);
        }
        fractions.extend(rest_terms);
        return Some(join(fractions));
    }
    let (less, mut more): (Vec<_>, Vec<_>) = fractions.into_iter().partition(|(minus, _)| *minus);
    let bracket = |items: Vec<(bool, Expr)>| {
        let several = items.len() > 1;
        let e = join(items);
        if several { Expr::Parens(Box::new(e)) } else { e }
    };
    if more.is_empty() && rest.values().all(|r| r.0 < 0) {
        let mut out = less;
        out.push((true, bracket(rest_terms.into_iter().map(|(_, e)| (false, e)).collect())));
        return Some(join(out));
    }
    if less.is_empty() && (!has_minus(&rest) || rest.len() == 1) {
        more.extend(rest_terms);
        return Some(join(more));
    }
    let mut inner = rest_terms;
    inner.extend(less);
    if more.is_empty() {
        return Some(join(inner));
    }
    more.push((false, bracket(inner)));
    Some(join(more))
}

/// The highest power of `v` in a polynomial.
fn degree_of(e: &Expr, v: &hypatia_model::Ident) -> usize {
    polynomial_with(e, true)
        .and_then(|s| crate::radicals::coefficients(&s, v))
        .map_or(0, |c| c.len())
}

/// `1/x` between `1/(x − 1)` and `1/(x + 1)`, where newer versions of FriCAS have it, and Mathcad;
/// 1.3.10 has it last.
fn in_order(mut all: Vec<(bool, Expr)>, v: &hypatia_model::Ident) -> Vec<(bool, Expr)> {
    // The number behind `x`, or `None` for other denominators than `(x + 2)^n`.
    let number = |e: &Expr| {
        let Expr::Apply { op: Op::Div, args } = e else { return None };
        let mut d = &args[1];
        while let Expr::Parens(a) = d {
            d = a;
        }
        if let Expr::Apply { op: Op::Pow, args } = d {
            d = &args[0];
        }
        let c = crate::radicals::coefficients(&polynomial_with(d, true)?, v)?;
        let [c, one] = c.as_slice() else { return None };
        (plain::show(one)? == Expr::real("1")).then_some(())?;
        match c.iter().next() {
            None => Some(0.0),
            Some((f, r)) if c.len() == 1 && f.is_empty() => Some(r.0 as f64 / r.1 as f64),
            _ => None,
        }
    };
    let last = all.iter().rposition(|(_, t)| number(t) == Some(0.0));
    if let Some(last) = last
        && let Some(first) = all.iter().position(|(_, t)| number(t).is_some_and(|c| c > 0.0))
        && first < last
    {
        let x = all.remove(last);
        all.insert(first, x);
    }
    all
}

fn strip_neg(e: &Expr) -> (bool, Expr) {
    match e {
        Expr::Parens(a) => strip_neg(a),
        Expr::Apply { op: Op::Neg, args } => {
            let (m, e) = strip_neg(&args[0]);
            (!m, e)
        }
        e => (false, e.clone()),
    }
}

/// `1 − x` and `a − 2·b`, but `−x − 1`.
fn number_first(s: &Sum) -> Option<Expr> {
    if s.len() == 2
        && let Some((f, more)) = s.iter().find(|(_, r)| r.0 > 0)
        && let Some((g, less)) = s.iter().find(|(_, r)| r.0 < 0)
        && plain::in_line(s).first().is_some_and(|(_, r)| r.0 < 0)
    {
        let (x, y) = (plain::show_product(f, *more)?, plain::show_product(g, (-less.0, less.1))?);
        return Some(Expr::apply(Op::Minus, [x, y]));
    }
    plain::show(s)
}

/// Number of summands that are fractions.
pub fn fractions(e: &Expr) -> usize {
    terms(e).iter().filter(|(_, t)| matches!(t, Expr::Apply { op: Op::Div, .. })).count()
}

fn fraction(neg: bool, t: Expr) -> (bool, Expr) {
    let Expr::Apply { op: Op::Div, mut args } = t else { return (neg, t) };
    if args.len() != 2 {
        return (neg, Expr::apply(Op::Div, args));
    }
    let d = args.remove(1);
    let n = args.remove(0);
    let mut neg = neg;
    // A quotient of whole numbers on top moves its denominator below.
    let (n, extra) = match rational(&n) {
        Some((s, a, b)) => {
            neg ^= s;
            (Expr::Real(a), (b != "1").then_some(b))
        }
        None => {
            let mut parts = terms(&n);
            if parts.first().is_some_and(|(s, _)| *s) {
                neg = !neg;
                parts.iter_mut().for_each(|(s, _)| *s = !*s);
            }
            (join(parts), None)
        }
    };
    let d = match extra {
        Some(b) => Expr::apply(Op::Mult, [Expr::Real(b), bracket(d)]),
        None => match d {
            Expr::Apply { op: Op::Pow, .. } => bracket(d),
            d => d,
        },
    };
    (neg, Expr::apply(Op::Div, [n, d]))
}

/// `e^(−1)` as `1/e`, `e^(−2)` as `1/e²`: a limit's value as Mathcad writes it.
pub fn e_below(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Pow, args }
            if matches!(args.first(), Some(Expr::Id { name, .. }) if name.base == "e")
                && args.get(1).and_then(rational).is_some_and(|r| r.0) =>
        {
            let (_, a, b) = rational(&args[1]).unwrap_or_default();
            let up = if b == "1" {
                Expr::Real(a)
            } else {
                Expr::apply(Op::Div, [Expr::Real(a), Expr::Real(b)])
            };
            Expr::apply(Op::Div, [Expr::real("1"), Expr::apply(Op::Pow, [Expr::id("e"), up])])
        }
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(e_below).collect() }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(e_below(*a))),
        e => e,
    }
}

/// A derivative or integral as Mathcad writes it: `e` and not `e^1`, a minus in front of a fraction
/// and not in its numerator (`−(1/x²)`), a sum as a factor in brackets (`(x + 1)·e^x`).
pub fn calculus_tidy(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Pow, args } if matches!(args.as_slice(), [Expr::Id { name, .. }, Expr::Real(one)] if name.base == "e" && one == "1") => {
            Expr::id("e")
        }
        Expr::Apply { op: Op::Div, args } if args.len() == 2 => {
            let mut args: Vec<Expr> = args.into_iter().map(calculus_tidy).collect();
            let d = args.remove(1);
            match args.remove(0) {
                Expr::Real(s) if s.starts_with('-') => {
                    Expr::apply(Op::Neg, [Expr::apply(Op::Div, [Expr::Real(s[1..].into()), d])])
                }
                Expr::Apply { op: Op::Neg, mut args } if args.len() == 1 => {
                    Expr::apply(Op::Neg, [Expr::apply(Op::Div, [args.remove(0), d])])
                }
                n => Expr::apply(Op::Div, [n, d]),
            }
        }
        // `(e^x)²` is `e^(2·x)`.
        Expr::Apply { op: Op::Pow, mut args }
            if args.len() == 2
                && matches!(&args[0], Expr::Apply { op: Op::Pow, args: inner }
                    if matches!(inner.first(), Some(Expr::Id { name, .. }) if name.base == "e")
                        && inner.len() == 2)
                && matches!(&args[1], Expr::Real(_)) =>
        {
            let k = args.remove(1);
            let Expr::Apply { args: mut inner, .. } = args.remove(0) else { unreachable!() };
            let a = calculus_tidy(inner.remove(1));
            Expr::apply(Op::Pow, [inner.remove(0), Expr::apply(Op::Mult, [k, a])])
        }
        // `3·ln(2)` is `ln(8)`: a whole number in front of a logarithm goes into it.
        Expr::Apply { op: Op::Mult, args }
            if matches!(args.as_slice(), [Expr::Real(c), Expr::Call { func, args: l }]
                if c.parse::<u32>().is_ok_and(|c| (2..=6).contains(&c))
                    && matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "ln")
                    && matches!(l.as_slice(), [Expr::Real(n)] if n.parse::<u64>().is_ok_and(|n| n < 1000))) =>
        {
            let (Expr::Real(c), Expr::Call { func, args: l }) = (&args[0], &args[1]) else {
                unreachable!()
            };
            let (c, Expr::Real(n)) = (c.parse::<u32>().unwrap_or(1), &l[0]) else { unreachable!() };
            let n = n.parse::<u64>().unwrap_or(1).pow(c);
            Expr::Call { func: func.clone(), args: vec![Expr::Real(n.to_string())] }
        }
        // `−2·cos(x)·sin(x)` is `−(2·cos(x)·sin(x))`.
        Expr::Apply { op: Op::Mult, args } if leading_negative(&args).is_some() => {
            let positive = leading_negative(&args).expect("checked by the guard");
            Expr::apply(Op::Neg, [Expr::Parens(Box::new(calculus_tidy(positive)))])
        }
        // `1/3·x³` is `x³/3`.
        Expr::Apply { op: Op::Mult, mut args }
            if args.len() == 2
                && matches!(&args[0], Expr::Apply { op: Op::Div, args: q }
                    if matches!(q.as_slice(), [Expr::Real(one), Expr::Real(_)] if one == "1")) =>
        {
            let y = calculus_tidy(args.remove(1));
            let Expr::Apply { args: mut q, .. } = args.remove(0) else { unreachable!() };
            let n = q.remove(1);
            Expr::apply(Op::Div, [y, n])
        }
        Expr::Apply { op: op @ (Op::Mult | Op::Scale), args } => Expr::Apply {
            op,
            args: args
                .into_iter()
                .map(|a| {
                    let a = calculus_tidy(a);
                    if is_sum(&a) { Expr::Parens(Box::new(a)) } else { a }
                })
                .collect(),
        },
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(calculus_tidy).collect() }
        }
        Expr::Call { func, args } => {
            Expr::Call { func, args: args.into_iter().map(calculus_tidy).collect() }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(calculus_tidy(*a))),
        e => e,
    }
}

/// A product starting with a negative number (`−2·c·s`, written `(−2·c)·s`) as the same product
/// with the number positive.
fn leading_negative(args: &[Expr]) -> Option<Expr> {
    fn first(e: &Expr) -> Option<Expr> {
        match e {
            Expr::Real(s) if s.starts_with('-') => Some(Expr::Real(s[1..].into())),
            Expr::Apply { op: Op::Neg, args } if matches!(args.as_slice(), [Expr::Real(_)]) => {
                Some(args[0].clone())
            }
            Expr::Apply { op: Op::Mult, args } if args.len() == 2 => {
                let f = first(&args[0])?;
                Some(Expr::apply(Op::Mult, [f, args[1].clone()]))
            }
            _ => None,
        }
    }
    let f = first(&args[0])?;
    Some(Expr::apply(Op::Mult, [f, args.get(1)?.clone()]))
}

/// `exp(x)` written as `e^x`, as Mathcad shows what it could not work out.
pub fn exp_calls(e: &Expr) -> Expr {
    match e {
        Expr::Call { func, args }
            if matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "exp")
                && args.len() == 1 =>
        {
            Expr::apply(Op::Pow, [Expr::id("e"), exp_calls(&args[0])])
        }
        Expr::Call { func, args } => {
            Expr::Call { func: func.clone(), args: args.iter().map(exp_calls).collect() }
        }
        Expr::Apply { op, args } => {
            Expr::Apply { op: *op, args: args.iter().map(exp_calls).collect() }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(exp_calls(a))),
        e => e.clone(),
    }
}

/// Whether `e` calls the function `name`.
pub fn calls(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Call { func, args } => {
            matches!(func.as_ref(), Expr::Id { name: n, .. } if n.base == name)
                || args.iter().any(|a| calls(a, name))
        }
        Expr::Apply { args, .. } => args.iter().any(|a| calls(a, name)),
        Expr::Parens(a) => calls(a, name),
        _ => false,
    }
}
