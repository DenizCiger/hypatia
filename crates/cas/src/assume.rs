//! `assume, x > 0` before other keywords or alone: roots, absolute values, logarithms and functions of whole
//! multiples of `π` get simpler, as recorded from Mathcad (recordings, assume.txt).

use crate::plain::{self, Atom, Factors, Rat, Sum, polynomial_with, rat, with_number};
use crate::{Fricas, Task};
use hypatia_model::{Expr, Ident, Op};

/// What is known of a name.
#[derive(Debug, Clone, Default)]
struct Known {
    whole: bool,
    from: Option<(f64, bool)>,
    to: Option<(f64, bool)>,
}

/// The conditions of `assume`, by name.
#[derive(Debug, Clone, Default)]
pub(crate) struct Assumed(Vec<(Ident, Known)>);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sign {
    Plus,
    Minus,
    Unknown,
}

fn paren(e: Expr) -> Expr {
    Expr::Parens(Box::new(e))
}

fn strip(e: &Expr) -> &Expr {
    if let Expr::Parens(a) = e { strip(a) } else { e }
}

fn whole(n: i128) -> Expr {
    Expr::real(n.to_string())
}

fn is_whole(r: Rat) -> bool {
    r.1 == 1
}

/// A formula as factors with their exponents, not multiplied out.
fn factors_of(e: &Expr, k: Rat, out: &mut Vec<(Expr, Rat)>) -> Option<()> {
    match e {
        Expr::Parens(a) => factors_of(a, k, out)?,
        Expr::Apply { op: Op::Mult | Op::Scale, args } => {
            for a in args {
                factors_of(a, k, out)?;
            }
        }
        Expr::Apply { op: Op::Div, args } => {
            factors_of(&args[0], k, out)?;
            factors_of(&args[1], (-k.0, k.1), out)?;
        }
        Expr::Apply { op: Op::Neg, args } => {
            out.push((whole(-1), k));
            factors_of(&args[0], k, out)?;
        }
        Expr::Apply { op: Op::Sqrt, args } => factors_of(&args[0], rat(k.0, k.1 * 2)?, out)?,
        Expr::Apply { op: Op::Pow, args } => match with_number(&args[1]) {
            Some(r) => factors_of(&args[0], rat(k.0 * r.0, k.1 * r.1)?, out)?,
            None => out.push((e.clone(), k)),
        },
        Expr::Real(s) if s.starts_with('-') => {
            out.push((whole(-1), k));
            out.push((Expr::real(&s[1..]), k));
        }
        e => match out.iter_mut().find(|(f, _)| f == e) {
            Some((_, j)) => *j = rat(j.0 * k.1 + k.0 * j.1, j.1 * k.1)?,
            None => out.push((e.clone(), k)),
        },
    }
    Some(())
}

fn power(e: Expr, k: Rat) -> Expr {
    let e = match e {
        Expr::Id { .. } | Expr::Real(_) | Expr::Call { .. } | Expr::Parens(_) => e,
        Expr::Apply { op: Op::Abs, .. } => e,
        e => paren(e),
    };
    match k {
        (1, 1) => e,
        (1, 2) => Expr::apply(Op::Sqrt, [e]),
        (n, 1) => Expr::apply(Op::Pow, [e, whole(n)]),
        (n, d) => Expr::apply(Op::Pow, [e, Expr::apply(Op::Div, [whole(n), whole(d)])]),
    }
}

/// `x²/y` from factors; nothing is 1.
fn product(all: Vec<(Expr, Rat)>) -> Expr {
    let of = |all: &[(Expr, Rat)]| {
        all.iter()
            .map(|(e, k)| power(e.clone(), (k.0.abs(), k.1)))
            .reduce(|a, b| Expr::apply(Op::Mult, [a, b]))
    };
    let (above, below): (Vec<_>, Vec<_>) =
        all.into_iter().filter(|(_, k)| k.0 != 0).partition(|(_, k)| k.0 > 0);
    let top = of(&above).unwrap_or_else(|| whole(1));
    match of(&below) {
        Some(b) => Expr::apply(Op::Div, [top, b]),
        None => top,
    }
}

impl Assumed {
    pub(crate) fn new(
        conds: &[(Ident, Op, Expr)],
        mut value: impl FnMut(&Expr) -> Option<f64>,
    ) -> Self {
        let mut all: Vec<(Ident, Known)> = vec![];
        for (name, op, limit) in conds {
            let i = all.iter().position(|(n, _)| n == name).unwrap_or_else(|| {
                all.push((name.clone(), Known::default()));
                all.len() - 1
            });
            let known = &mut all[i].1;
            if let (Op::Equal, Expr::Id { name, .. }) = (op, limit) {
                known.whole |= name.base == "integer";
                continue;
            }
            let Some(x) = value(limit) else { continue };
            match op {
                Op::Greater => known.from = Some((x, false)),
                Op::GreaterOrEqual => known.from = Some((x, true)),
                Op::Less => known.to = Some((x, false)),
                Op::LessOrEqual => known.to = Some((x, true)),
                _ => {}
            }
        }
        Self(all)
    }

    /// The names that are whole numbers.
    pub(crate) fn whole_names(&self) -> impl Iterator<Item = &Ident> {
        self.0.iter().filter(|(_, k)| k.whole).map(|(n, _)| n)
    }

    /// Whether it is above 0, `None` if that is not known.
    pub(crate) fn is_above(&self, e: &Expr) -> Option<bool> {
        match self.sign(e) {
            Sign::Plus => Some(true),
            Sign::Minus => Some(false),
            Sign::Unknown => None,
        }
    }

    /// Whether `|e| < 1`.
    pub(crate) fn is_below_one(&self, e: &Expr) -> bool {
        // `e^(−x)`
        if let Expr::Apply { op: Op::Pow, args } = strip(e)
            && let Expr::Id { name, .. } = strip(&args[0])
            && name.base == "e"
        {
            return self.sign(&args[1]) == Sign::Minus;
        }
        let one = |op| Expr::apply(op, [whole(1), paren(e.clone())]);
        self.sign(&one(Op::Minus)) == Sign::Plus && self.sign(&one(Op::Plus)) == Sign::Plus
    }

    fn of(&self, name: &Ident) -> Option<&Known> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, k)| k)
    }

    /// Every name in it is assumed to be something, and so real.
    fn is_real(&self, e: &Expr) -> bool {
        match e {
            Expr::Id { name, .. } => self.of(name).is_some() || !crate::simplest::has_name(e),
            Expr::Real(s) => hypatia_model::imag_literal(s).is_none(),
            Expr::Parens(a) => self.is_real(a),
            Expr::Apply { op: Op::Plus | Op::Minus | Op::Neg | Op::Mult | Op::Div, args } => {
                args.iter().all(|a| self.is_real(a))
            }
            Expr::Apply { op: Op::Pow, args } => {
                self.is_real(&args[0]) && with_number(&args[1]).is_some_and(is_whole)
            }
            _ => false,
        }
    }

    /// The range a sum of names lies in: `x − 1` above 0 for `x > 1`.
    fn sign(&self, e: &Expr) -> Sign {
        if let Some(r) = with_number(e) {
            return if r.0 > 0 { Sign::Plus } else { Sign::Minus };
        }
        if let Expr::Id { name, .. } = strip(e)
            && name.sub.is_none()
            && matches!(name.base.as_str(), "e" | "π")
        {
            return Sign::Plus;
        }
        let Some(s) = polynomial_with(e, true) else { return Sign::Unknown };
        // Each product is a number times one name.
        let (mut low, mut high) = (Some(0.0), Some(0.0));
        for (f, r) in &s {
            let c = r.0 as f64 / r.1 as f64;
            let (mut a, mut b) = (Some(c), Some(c));
            if let Some((atom, k)) = f.iter().next() {
                let known = plain::show(&Sum::from([(Factors::from([(atom.clone(), 1)]), (1, 1))]))
                    .and_then(|e| match e {
                        Expr::Id { name, .. } => self.of(&name).cloned(),
                        _ => None,
                    });
                let Some(known) = known.filter(|_| f.len() == 1 && *k == 1) else {
                    return Sign::Unknown;
                };
                let (from, to) = (known.from.map(|x| x.0), known.to.map(|x| x.0));
                (a, b) = if c > 0.0 {
                    (from.map(|x| x * c), to.map(|x| x * c))
                } else {
                    (to.map(|x| x * c), from.map(|x| x * c))
                };
            }
            low = low.zip(a).map(|(x, y)| x + y);
            high = high.zip(b).map(|(x, y)| x + y);
        }
        if low.is_some_and(|x| x >= 0.0) {
            Sign::Plus
        } else if high.is_some_and(|x| x <= 0.0) {
            Sign::Minus
        } else {
            Sign::Unknown
        }
    }

    /// `√(x²·y)` as `x·√y`: what comes out of the root, and what stays.
    fn root(&self, e: &Expr, words: bool) -> Option<Expr> {
        let mut all = vec![];
        factors_of(e, (1, 1), &mut all)?;
        // `simplify` keeps `√(a·b)` in one piece.
        if words && all.len() > 1 && all.iter().all(|(_, k)| *k == (1, 1)) {
            return None;
        }
        let (mut out, mut stays) = (vec![], vec![]);
        for (f, k) in all {
            let half = rat(k.0, k.1 * 2)?;
            if let Some(r) = with_number(&f) {
                let root = (r.0 as f64).sqrt().round() as i128;
                if r.1 == 1 && root * root == r.0 {
                    out.push((whole(root), k));
                } else {
                    stays.push((f, k));
                }
                continue;
            }
            let even = k.1 == 1 && k.0 % 2 == 0;
            match self.sign(&f) {
                Sign::Plus => out.push((f, half)),
                Sign::Minus if even && half.0 % 2 == 0 => out.push((f, half)),
                Sign::Minus if even => out.push((negative(&f), half)),
                _ if even && self.is_real(&f) => {
                    let size = Expr::apply(Op::Abs, [f.clone()]);
                    out.push((if half.0 % 2 == 0 { f } else { size }, half));
                }
                _ => stays.push((f, k)),
            }
        }
        if out.is_empty() {
            return None;
        }
        let stays = stays
            .is_empty()
            .then_some(())
            .map_or_else(|| Some(Expr::apply(Op::Sqrt, [product(stays.clone())])), |()| None);
        out.retain(|(e, _)| *e != whole(1));
        Some(match stays {
            Some(r) if out.is_empty() => r,
            Some(r) => Expr::apply(Op::Mult, [product(out), r]),
            None => product(out),
        })
    }

    fn size(&self, e: &Expr) -> Option<Expr> {
        match self.sign(e) {
            Sign::Plus => return Some(strip(e).clone()),
            Sign::Minus => return Some(negative(strip(e))),
            Sign::Unknown => {}
        }
        let mut all = vec![];
        factors_of(e, (1, 1), &mut all)?;
        if all.len() < 2 {
            return None;
        }
        let (mut out, mut stays) = (vec![], vec![]);
        for (f, k) in all {
            match self.sign(&f) {
                Sign::Plus => out.push((f, k)),
                Sign::Minus if f == whole(-1) => {}
                Sign::Minus => out.push((negative(&f), k)),
                Sign::Unknown => stays.push((f, k)),
            }
        }
        if stays.is_empty() {
            return Some(product(out));
        }
        let rest = Expr::apply(Op::Abs, [product(stays)]);
        Some(if out.is_empty() { rest } else { Expr::apply(Op::Mult, [product(out), rest]) })
    }

    /// `ln(x²·y)` as `2·ln(x) + ln(y)`.
    fn logarithm(&self, e: &Expr) -> Option<Expr> {
        let ln = |e: Expr| Expr::call(crate::output::function("ln"), [e]);
        if let Expr::Apply { op: Op::Pow, args } = strip(e)
            && self.sign(&args[0]) == Sign::Plus
        {
            return Some(Expr::apply(
                Op::Mult,
                [paren(args[1].clone()), ln(strip(&args[0]).clone())],
            ));
        }
        let mut all = vec![];
        factors_of(e, (1, 1), &mut all)?;
        if all.len() < 2 || all.iter().any(|(f, _)| self.sign(f) != Sign::Plus) {
            return None;
        }
        all.into_iter()
            .map(|(f, k)| match k {
                // `ln(1/y)` stays.
                (-1, 1) => ln(Expr::apply(Op::Div, [whole(1), f])),
                (1, 1) => ln(f),
                (n, d) => Expr::apply(
                    Op::Mult,
                    [paren(Expr::apply(Op::Div, [whole(n), whole(d)])), ln(f)],
                ),
            })
            .reduce(|a, b| Expr::apply(Op::Plus, [a, b]))
    }

    /// `(−1)^p` for a sum `p` of whole numbers.
    fn sign_power(&self, p: &Sum) -> Option<Expr> {
        let mut odd = Sum::new();
        for (f, r) in p {
            if !self.is_whole_product(f) || r.1 != 1 {
                return None;
            }
            if r.0 % 2 != 0 {
                odd.insert(f.clone(), (1, 1));
            }
        }
        let minus = odd.remove(&Factors::new()).is_some();
        if odd.is_empty() {
            return Some(if minus { Expr::apply(Op::Neg, [whole(1)]) } else { whole(1) });
        }
        let base = paren(Expr::apply(Op::Neg, [whole(1)]));
        let e = Expr::apply(Op::Pow, [base, plain::show(&odd)?]);
        Some(if minus { Expr::apply(Op::Neg, [e]) } else { e })
    }

    fn is_whole_product(&self, f: &Factors) -> bool {
        f.iter().all(|(a, k)| {
            let e = plain::show(&Sum::from([(Factors::from([(a.clone(), 1)]), (1, 1))]));
            *k > 0
                && matches!(e, Some(Expr::Id { name, .. }) if self.of(&name).is_some_and(|k| k.whole))
        })
    }

    /// The angle as a multiple of `π`, if that is all it is.
    fn turns(angle: &Expr) -> Option<Sum> {
        let s = polynomial_with(angle, true)?;
        let pi = Atom::Name("π".into());
        let mut out = Sum::new();
        for (f, r) in &s {
            let mut f = f.clone();
            if f.remove(&pi)? != 1 {
                return None;
            }
            out.insert(f, *r);
        }
        Some(out)
    }

    fn function(&self, f: &str, angle: &Expr) -> Option<Expr> {
        if !self.0.iter().any(|(_, k)| k.whole) {
            return None;
        }
        let turns = Self::turns(angle)?;
        if let Some(sign) = self.sign_power(&turns) {
            return Some(if f == "cos" { sign } else { whole(0) });
        }
        let less = Sum::from([(Factors::new(), (1, 2))]);
        let sign = self.sign_power(&plain::add(&turns, &less, -1)?)?;
        match f {
            "sin" => Some(sign),
            "cos" => Some(whole(0)),
            _ => None,
        }
    }

    /// `e` with everything the conditions make simpler; `words` if `simplify` is asked for.
    pub(crate) fn applied(&self, e: &Expr, words: bool) -> Expr {
        let go = |e: &Expr| self.applied(e, words);
        let bracket = |e: Expr| match e {
            e @ Expr::Apply { op: Op::Plus | Op::Minus | Op::Neg | Op::Mult | Op::Div, .. } => {
                paren(e)
            }
            e => e,
        };
        match e {
            Expr::Parens(a) => match go(a) {
                a @ (Expr::Id { .. } | Expr::Parens(_)) => a,
                a => paren(a),
            },
            Expr::Call { func, args } if args.len() == 1 => {
                let a = go(&args[0]);
                let f = match func.as_ref() {
                    Expr::Id { name, .. } if name.sub.is_none() => name.base.as_str(),
                    _ => "",
                };
                let new = match f {
                    "abs" => self.size(&a).or_else(|| Some(Expr::apply(Op::Abs, [a.clone()]))),
                    "ln" => self.logarithm(&a),
                    "sin" | "cos" | "tan" => self.function(f, &a),
                    _ => None,
                };
                new.map_or_else(|| Expr::Call { func: func.clone(), args: vec![a] }, bracket)
            }
            Expr::Apply { op: Op::Abs, args } => {
                let a = go(&args[0]);
                self.size(&a).map_or_else(|| Expr::apply(Op::Abs, [a]), bracket)
            }
            Expr::Apply { op: Op::Sqrt, args } => {
                let a = go(&args[0]);
                self.root(&a, words).map_or_else(|| Expr::apply(Op::Sqrt, [a]), bracket)
            }
            Expr::Apply { op: Op::Pow, args } => {
                let (a, k) = (go(&args[0]), go(&args[1]));
                if with_number(&k) == Some((1, 2))
                    && let Some(r) = self.root(&a, words)
                {
                    return bracket(r);
                }
                // `|x|²`, `(√x)²`
                if let Some(r) = with_number(&k).filter(|r| r.1 == 1 && r.0 % 2 == 0) {
                    match strip(&a) {
                        Expr::Apply { op: Op::Abs, args } if self.is_real(&args[0]) => {
                            return Expr::apply(Op::Pow, [bracket(args[0].clone()), k]);
                        }
                        Expr::Apply { op: Op::Sqrt, args } => {
                            return bracket(power(args[0].clone(), (r.0 / 2, 1)));
                        }
                        _ => {}
                    }
                }
                if with_number(&a) == Some((-1, 1))
                    && let Some(e) = polynomial_with(&k, true).and_then(|p| self.sign_power(&p))
                {
                    return bracket(e);
                }
                // `e^(2·π·n·i)`
                if words
                    && matches!(strip(&a), Expr::Id { name, .. } if name.base == "e")
                    && let Some(angle) = without_i(&k)
                    && let Some(e) = Self::turns(&angle).and_then(|p| self.sign_power(&p))
                {
                    return bracket(e);
                }
                Expr::apply(Op::Pow, [a, k])
            }
            // `√a·√b` is `√(a·b)`.
            Expr::Apply { op: Op::Mult, args }
                if words
                    && let [
                        Expr::Apply { op: Op::Sqrt, args: a },
                        Expr::Apply { op: Op::Sqrt, args: b },
                    ] = args.as_slice()
                    && self.sign(&a[0]) == Sign::Plus
                    && self.sign(&b[0]) == Sign::Plus =>
            {
                go(&Expr::apply(
                    Op::Sqrt,
                    [Expr::apply(Op::Mult, [bracket(a[0].clone()), bracket(b[0].clone())])],
                ))
            }
            Expr::Apply { op, args } => {
                Expr::Apply { op: *op, args: args.iter().map(go).collect() }
            }
            Expr::Call { func, args } => {
                Expr::Call { func: func.clone(), args: args.iter().map(go).collect() }
            }
            Expr::Sequence(all) => Expr::Sequence(all.iter().map(go).collect()),
            Expr::Matrix { rows, cols, items } => {
                Expr::Matrix { rows: *rows, cols: *cols, items: items.iter().map(go).collect() }
            }
            e => e.clone(),
        }
    }
}

/// `2·π·n` for `2·π·n·i`.
fn without_i(e: &Expr) -> Option<Expr> {
    match e {
        Expr::Real(s) => {
            let (n, _) = hypatia_model::imag_literal(s)?;
            Some(Expr::real(n))
        }
        Expr::Parens(a) => without_i(a).map(paren),
        Expr::Apply { op: Op::Neg, args } => without_i(&args[0]).map(|a| Expr::apply(Op::Neg, [a])),
        Expr::Apply { op: op @ (Op::Mult | Op::Div), args } => {
            let (a, b) = (&args[0], &args[1]);
            if let Some(a) = without_i(a) {
                return Some(Expr::apply(*op, [a, b.clone()]));
            }
            without_i(b).filter(|_| *op == Op::Mult).map(|b| Expr::apply(Op::Mult, [a.clone(), b]))
        }
        _ => None,
    }
}

/// `−x`, `−(x + 1)` for something below 0.
fn negative(e: &Expr) -> Expr {
    if let Some(s) = polynomial_with(e, true)
        && let Some(e) = plain::times(&s, &Factors::new(), (-1, 1)).and_then(|s| plain::show(&s))
    {
        return e;
    }
    Expr::apply(Op::Neg, [paren(e.clone())])
}

/// What `simplify` knows without any condition: `√(4·x²)` is `2·|x|`, `√(x⁴)` is `x²`.
pub(crate) fn root_of_square(e: &Expr) -> Option<Expr> {
    if !crate::simplest::has_name(e) {
        return None;
    }
    let mut all = vec![];
    factors_of(e, (1, 1), &mut all)?;
    let mut out = vec![];
    for (f, k) in all {
        if let Some(r) = with_number(&f) {
            let root = (r.0 as f64).sqrt().round() as i128;
            if r.1 != 1 || r.0 <= 0 || root * root != r.0 {
                return None;
            }
            if root != 1 {
                out.push((whole(root), k));
            }
            continue;
        }
        if k.1 != 1 || k.0 % 2 != 0 || !crate::simplest::has_name(&f) {
            return None;
        }
        let half = k.0 / 2;
        out.push((if half % 2 == 0 { f } else { Expr::apply(Op::Abs, [f]) }, (half, 1)));
    }
    (!out.is_empty()).then(|| product(out))
}

/// `√(x²)` stays without a keyword, and `ln(x·y)` behind `expand`.
pub(crate) fn stays(e: &Expr, expand: bool) -> bool {
    match e {
        Expr::Apply { op: Op::Sqrt, args } => root_of_square(&args[0]).is_some(),
        Expr::Call { func, args } if expand && args.len() == 1 => {
            matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "ln" && name.sub.is_none())
                && crate::simplest::has_name(&args[0])
                && matches!(strip(&args[0]), Expr::Apply { op: Op::Mult | Op::Div, .. })
        }
        _ => false,
    }
}

/// Everything that `stays` under a name of its own.
pub(crate) fn hide_what_stays(e: &Expr, expand: bool, seen: &mut Vec<(String, Expr)>) -> Expr {
    if stays(e, expand) {
        // Without the brackets a name was put in with.
        let e = &match e {
            Expr::Apply { op: Op::Sqrt, args } => Expr::apply(Op::Sqrt, [strip(&args[0]).clone()]),
            e => e.clone(),
        };
        let name = format!("\u{f900}{e}");
        if !seen.iter().any(|(n, _)| *n == name) {
            seen.push((name.clone(), e.clone()));
        }
        return Expr::id(name);
    }
    let mut go = |e: &Expr| hide_what_stays(e, expand, seen);
    match e {
        Expr::Parens(a) => paren(go(a)),
        Expr::Call { func, args } => {
            Expr::Call { func: func.clone(), args: args.iter().map(go).collect() }
        }
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: args.iter().map(go).collect() },
        e => e.clone(),
    }
}

/// Sines, logarithms, roots and `e^(1i·n·π)` with names in them as letters.
fn letters_for_functions(e: &Expr, seen: &mut Vec<(String, Expr)>) -> Expr {
    let keep = match e {
        Expr::Apply { op: Op::Sqrt, .. } => crate::simplest::has_name(e),
        Expr::Apply { op: Op::Pow, args } => crate::radicals::with_i(&args[1]),
        Expr::Call { func, args } => {
            matches!(func.as_ref(), Expr::Id { name, .. }
                if name.sub.is_none() && matches!(name.base.as_str(), "sin" | "cos" | "tan" | "ln"))
                && args.iter().any(crate::simplest::has_name)
        }
        _ => false,
    };
    if keep {
        let e = match e {
            Expr::Apply { op: Op::Pow, args } => {
                Expr::apply(Op::Pow, [args[0].clone(), strip(&args[1]).clone()])
            }
            e => e.clone(),
        };
        let name = format!("\u{f900}{e}");
        if !seen.iter().any(|(n, _)| *n == name) {
            seen.push((name.clone(), e));
        }
        return Expr::id(name);
    }
    if crate::input::has_template(e) {
        return e.clone();
    }
    let mut go = |e: &Expr| letters_for_functions(e, seen);
    match e {
        Expr::Parens(a) => paren(go(a)),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: args.iter().map(go).collect() },
        e => e.clone(),
    }
}

impl Fricas {
    pub(crate) fn assumed(&mut self, conds: &[(Ident, Op, Expr)]) -> Assumed {
        Assumed::new(conds, |e| self.value(e).ok().flatten())
    }

    /// A formula with what is assumed put to use; `last` if no other keyword follows.
    pub(crate) fn with_assumed(
        &mut self,
        e: &Expr,
        known: &Assumed,
        words: bool,
        last: bool,
    ) -> Result<Expr, String> {
        let new = known.applied(e, words);
        if !last {
            return Ok(new);
        }
        // Functions with names in them have their form.
        let mut seen = vec![];
        let new = letters_for_functions(&new, &mut seen);
        self.evaluate(&new, &Task::Simplify).map(|e| plain::unhide(e, &seen))
    }
}
