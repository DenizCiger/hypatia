//! Fractions of polynomials in several names, as the inverse of a matrix with names has them
//! (recordings, set 27). Mathcad writes the entries of an inverse as one fraction in lowest
//! terms, but keeps the products of a sum apart that is worked out with them:
//! `-(b·y)/(a·d − b·c) + (d·x)/(a·d − b·c)`.

use crate::field::{Frac, Kernel, Look, Pen, Poly, append, minus, paren, sortable};
use crate::plain::{self, Atom, Factors, Rat, Sum};
use crate::rows::{self, Row};
use crate::transform::frac;
use crate::{input, output};
use hypatia_model::{Expr, Ident, Op};
use std::cmp::Ordering;

fn pen(decimal: bool) -> Pen {
    if decimal { Pen::DECIMAL } else { Pen::EXACT }
}

/// Letters for what [`Frac`] would take out of a denominator: `1/(a − √2)` stays. A decimal of 20 digits
/// is the fraction it was made from.
fn prepared(e: &Expr) -> Expr {
    let all = |v: &[Expr]| v.iter().map(prepared).collect::<Vec<_>>();
    match e {
        Expr::Real(s) => fraction_of(s).unwrap_or_else(|| e.clone()),
        Expr::Parens(a) => paren(prepared(a)),
        Expr::Apply { op: Op::Sqrt, args } if matches!(args.as_slice(), [Expr::Real(_)]) => {
            match plain::read(e) {
                Some(s) => match s.keys().next().and_then(|f| f.keys().next()) {
                    Some(Atom::Name(n)) => Expr::id(n.clone()),
                    _ => e.clone(),
                },
                None => e.clone(),
            }
        }
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        e => e.clone(),
    }
}

fn fraction_of(s: &str) -> Option<Expr> {
    if !s.contains('.') || s.trim_start_matches(['-', '0', '.']).len() < 18 {
        return None;
    }
    let (n, d) = plain::decimal(s)?;
    let (mut a, mut b) = (n.checked_abs()?, d);
    let (mut p, mut q) = ((0i128, 1i128), (1i128, 0i128));
    while b != 0 {
        let k = a / b;
        (p, q) =
            (q, (k.checked_mul(q.0)?.checked_add(p.0)?, k.checked_mul(q.1)?.checked_add(p.1)?));
        if q.1 > 1_000_000 {
            return None;
        }
        // Twenty digits right: this is it.
        let off = n.abs().checked_mul(q.1)?.checked_sub(q.0.checked_mul(d)?)?.abs();
        if off <= q.1 * (n.abs() / 1_000_000_000_000_000_000).max(1) {
            let e = over(Expr::real(q.0.to_string()), Expr::real(q.1.to_string()));
            return Some(paren(if n < 0 { minus(e) } else { e }));
        }
        (a, b) = (b, a % b);
    }
    None
}

/// `e` as a fraction, and whether it is written with decimals.
fn known(e: &Expr) -> Option<Frac> {
    let f = frac(&prepared(e))?;
    let squared =
        f.n.keys()
            .chain(f.d.keys())
            .flatten()
            .any(|(k, e)| *e > 1 && matches!(k, Kernel::Name(n) if n.starts_with(plain::ROOT)));
    if squared { frac(e) } else { Some(f) }
}

/// A fraction written down: `-2.0/(a − 1.0)`, but `−(2/(a − 1))`.
fn shown(f: &Frac, decimal: bool, look: Look) -> Option<Expr> {
    let e = pen(decimal).show(f, look)?;
    Some(match &e {
        Expr::Apply { op: Op::Neg, args } if decimal => match args.as_slice() {
            [Expr::Apply { op: Op::Div, args }] if matches!(&args[0], Expr::Real(_)) => {
                over(minus(args[0].clone()), args[1].clone())
            }
            _ => e,
        },
        _ => e,
    })
}

/// `e` as one fraction in lowest terms, `None` if it has no name in it or something that is no fraction.
pub(crate) fn joined(e: &Expr, decimal: bool) -> Option<Expr> {
    let f = known(e)?;
    if f.as_number().is_some() {
        return None;
    }
    shown(&f, decimal || input::has_decimal(e), Look::Top)
}

/// Whether there is a name below a fraction line or something to a negative power.
pub(crate) fn has_name_below(e: &Expr) -> bool {
    match e {
        Expr::Parens(a) => has_name_below(a),
        Expr::Apply { op: Op::Div, args } => {
            args.get(1).is_some_and(crate::simplest::has_name) || args.iter().any(has_name_below)
        }
        Expr::Apply { args, .. } => args.iter().any(has_name_below),
        _ => false,
    }
}

/// `e` with every product as a fraction of its own; `digits` for `float`.
pub(crate) fn parts(e: &Expr, digits: Option<u32>) -> Option<Expr> {
    if !has_name_below(e) {
        return None;
    }
    let writer = Writer { decimal: digits.is_some() || input::has_decimal(e) };
    let f = known(e)?;
    let e = match read(&prepared(e)) {
        None => shown(&f, writer.decimal, Look::Top)?,
        Some(s) => {
            let sums = s.keys().flatten().any(|(a, k)| *k > 0 && matches!(a, Atom::Sum(_)));
            if !sums && (f.as_number().is_some() || is_whole(&f)) {
                shown(&f, writer.decimal, Look::Top)?
            } else {
                writer.sum(&s)?
            }
        }
    };
    Some(match digits {
        Some(n) => rounded(e, n as usize),
        None => e,
    })
}

/// Everything multiplied out, above and below, one fraction for each product: `expand`.
pub(crate) fn expanded(e: &Expr) -> Option<Expr> {
    if !has_name_below(e) || input::has_decimal(e) {
        return None;
    }
    let f = known(e)?;
    let polynomial = |p| -> Option<Sum> {
        plain::polynomial(&pen(false).show(&Frac::new(p, Frac::int(1).n)?, Look::Top)?)
    };
    let d = polynomial(f.d.clone())?;
    if d.len() < 2 || d.keys().flatten().any(|(a, _)| !matches!(a, Atom::Name(_))) {
        return None;
    }
    // In the order the products had before.
    let mut found: Vec<Part> = vec![];
    for (f, r) in in_order(&read(&prepared(e))?)? {
        let one = Writer { decimal: false }.product(&f, (r.0.checked_abs()?, r.1), false)?;
        let one = known(&one)?;
        let (n, below) = (polynomial(one.n)?, polynomial(one.d)?);
        if below != d {
            return None;
        }
        let sign = if r.0 < 0 { -1 } else { 1 };
        found.extend(plain::in_line(&n).into_iter().map(|(f, r)| (f.clone(), (sign * r.0, r.1))));
    }
    let below = in_a_row(&d)?;
    let mut out: Option<Expr> = None;
    let alone = found.len() == 1;
    for (f, r) in &found {
        let top = plain::show_product(f, (r.0.checked_abs()?, r.1))?;
        out = Some(match out {
            // A minus belongs to the letters above, but stands in front of `1/…`.
            None if r.0 < 0 && alone && !f.is_empty() => over(minus(top), below.clone()),
            None if r.0 < 0 => minus(over(top, below.clone())),
            None => over(top, below.clone()),
            Some(o) => {
                let op = if r.0 < 0 { Op::Minus } else { Op::Plus };
                Expr::apply(op, [o, over(top, below.clone())])
            }
        });
    }
    out
}

fn over(n: Expr, d: Expr) -> Expr {
    Expr::apply(Op::Div, [n, d])
}

/// A polynomial with every product by itself.
fn in_a_row(s: &Sum) -> Option<Expr> {
    let mut out: Option<Expr> = None;
    for (f, r) in plain::in_line(s) {
        let one = plain::show_product(f, (r.0.checked_abs()?, r.1))?;
        out = Some(match out {
            None if r.0 < 0 => minus(one),
            None => one,
            Some(o) => Expr::apply(if r.0 < 0 { Op::Minus } else { Op::Plus }, [o, one]),
        });
    }
    out
}

/// What the engine made of a fraction, with a minus above the line, `(−b)/(a·d − b·c)`, and the
/// polynomials gathered by their letters.
pub(crate) fn arranged(e: Expr) -> Expr {
    fn inside(e: &Expr) -> &Expr {
        if let Expr::Parens(a) = e { a } else { e }
    }
    let side = |e: &Expr| -> Expr {
        let s = plain::polynomial(e);
        let flat = plain::read(e).is_some_and(|r| Some(r) == s) || is_gathered(e);
        match s.filter(|_| flat).and_then(|s| frac(&in_a_row(&s)?)) {
            Some(f) => pen(false).show(&f, Look::Inner).unwrap_or_else(|| e.clone()),
            None => e.clone(),
        }
    };
    let (negative, f) = match &e {
        Expr::Apply { op: Op::Neg, args } if args.len() == 1 => (true, inside(&args[0])),
        e => (false, e),
    };
    let Expr::Apply { op: Op::Div, args } = f else { return e };
    let (n, d) = (side(&args[0]), side(&args[1]));
    if !negative {
        return over(n, d);
    }
    if !crate::simplest::has_name(&n) {
        return minus(over(n, d));
    }
    let sum = matches!(&n, Expr::Apply { op: Op::Plus | Op::Minus, .. });
    over(minus(if sum { paren(n) } else { n }), d)
}

/// `(a + 1)·d − b·c + a`: sums only as the factor in front of one letter.
fn is_gathered(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Plus | Op::Minus, args } => args.iter().all(is_gathered),
        Expr::Apply { op: Op::Neg, args } => args.iter().all(is_gathered),
        Expr::Apply { op: Op::Mult, args } => match args.as_slice() {
            [Expr::Parens(a), Expr::Id { .. }] => is_gathered(a),
            [a, b] => !matches!(a, Expr::Parens(_)) && !matches!(b, Expr::Parens(_)),
            _ => false,
        },
        Expr::Apply { op: Op::Pow, args } => !matches!(&args[0], Expr::Parens(_)),
        Expr::Real(_) | Expr::Id { .. } => true,
        Expr::Parens(a) => is_gathered(a),
        _ => false,
    }
}

/// A fraction with both sides gathered by `v`: `d/(a·d − c·b)`.
fn sides_collected(f: &Frac, decimal: bool, v: &Ident) -> Option<Expr> {
    let names = |p: &Poly| p.keys().flatten().all(|(k, _)| matches!(k, Kernel::Name(_)));
    if !names(&f.n) || !names(&f.d) {
        return shown(f, decimal, Look::Top);
    }
    // Scaled and with the sign it is written with.
    let e = pen(decimal).show(f, Look::Top)?;
    let side = |e: &Expr| -> Option<Expr> {
        let e = in_a_row(&plain::polynomial(e)?)?;
        let f = known(&e)?;
        let k = Kernel::Name(sortable(v));
        if f.has(&|x| *x == k) && f.has(&|x| *x > k) {
            return Some(crate::poly::Poly::parse(&e, decimal).ok()?.collect(v));
        }
        pen(decimal).show(&f, Look::Inner)
    };
    Some(match &e {
        Expr::Apply { op: Op::Neg, args } => match args.as_slice() {
            [Expr::Apply { op: Op::Div, args }] => {
                let d = side(&args[1])?;
                if decimal {
                    over(minus(args[0].clone()), d)
                } else {
                    minus(over(args[0].clone(), d))
                }
            }
            _ => side(&e)?,
        },
        Expr::Apply { op: Op::Div, args } => over(side(&args[0])?, side(&args[1])?),
        e => side(e)?,
    })
}

/// Letters for functions and roots, to be put back by [`plain::unhide`].
pub(crate) fn hidden(e: &Expr, letters: &mut Vec<(String, Expr)>) -> Expr {
    let number = |e: &Expr| matches!(e, Expr::Real(_));
    let stays = match e {
        Expr::Call { .. } => Some('\u{f900}'),
        Expr::Apply { op: Op::Sqrt, args } if number(&args[0]) => Some(plain::ROOT),
        Expr::Apply { op: Op::Sqrt, .. } => Some('\u{f900}'),
        Expr::Apply { op: Op::Pow, args } if !number(&args[1]) => Some('\u{f900}'),
        _ => None,
    };
    if let Some(front) = stays {
        let known = letters.iter().find(|(_, x)| x == e).map(|(l, _)| l.clone());
        return Expr::id(known.unwrap_or_else(|| {
            // `sin(x)` is behind `cos(x)`.
            let letter = format!("{front}{e}");
            letters.push((letter.clone(), e.clone()));
            letter
        }));
    }
    match e {
        Expr::Parens(a) => Expr::Parens(Box::new(hidden(a, letters))),
        Expr::Apply { op, args } => {
            Expr::Apply { op: *op, args: args.iter().map(|a| hidden(a, letters)).collect() }
        }
        e => e.clone(),
    }
}

/// [`hidden`], the letters in the order Mathcad has the functions in: `sin(2·x)` behind `sin(x)`.
pub(crate) fn hidden_in_order(e: &Expr, letters: &mut Vec<(String, Expr)>) -> Expr {
    let mut seen = vec![];
    let e = hidden(e, &mut seen);
    let place = |(l, e): &(String, Expr)| {
        let p = crate::rows::read(e).filter(|_| l.starts_with('\u{f900}'))?;
        let (m, _) = p.iter().next().filter(|_| p.len() == 1)?;
        m.keys().next().filter(|_| m.len() == 1).cloned()
    };
    let mut known: Vec<_> =
        seen.iter().enumerate().filter_map(|(i, one)| Some((place(one)?, i))).collect();
    known.sort();
    let mut names = vec![];
    for (place, (_, i)) in known.into_iter().enumerate() {
        let new = format!("\u{f900}\u{1}{place:04}{}", seen[i].0);
        names.push((seen[i].0.clone(), Expr::id(new.clone())));
        seen[i].0 = new;
    }
    letters.extend(seen);
    plain::unhide(e, &names)
}

/// `coeffs, v` for a fraction: over a denominator with `v` in it those of the numerator, and a 0 for
/// each higher power there.
pub(crate) fn coefficients(e: &Expr, v: &Ident) -> Option<Expr> {
    let decimal = input::has_decimal(e);
    let f = known(e)?;
    let all = match f.coefficients(v) {
        Some(all) => all,
        None => {
            let side = |p: &Poly| Frac::new(p.clone(), Frac::int(1).n)?.coefficients(v);
            let (mut n, d) = (side(&f.n)?, side(&f.d)?);
            while n.len() < d.len() {
                n.push(Frac::int(0));
            }
            n
        }
    };
    Some(Expr::Sequence(all.iter().map(|c| shown(c, decimal, Look::Top)).collect::<Option<_>>()?))
}

/// `collect, v` for a fraction. If its denominator is free of `v` each power has one of its own:
/// `(d/(a·d − b·c))·x − …`.
pub(crate) fn collected(e: &Expr, v: &Ident) -> Option<Expr> {
    if !crate::system::mentions(e, v)
        && let Some(e) = crate::known::rooted(e, false)
    {
        return Some(e);
    }
    let decimal = input::has_decimal(e);
    let f = known(e)?;
    if f.is_zero() {
        return shown(&f, decimal, Look::Top);
    }
    let Some(all) = f.coefficients(v).filter(|all| all.len() > 1 || parts(e, None).is_none())
    else {
        return sides_collected(&f, decimal, v).or_else(|| shown(&f, decimal, Look::Top));
    };
    let mut terms: Vec<(bool, Expr)> = vec![];
    for (k, c) in all.iter().enumerate().rev().filter(|(_, c)| !c.is_zero()) {
        let negative = c.n.values().all(|r| r.0 < 0);
        let c = if negative { c.neg() } else { c.clone() };
        let c = (c != Frac::int(1) || k == 0).then(|| shown(&c, decimal, Look::Inner));
        let power = match k {
            0 => None,
            1 => Some(Expr::Id { name: v.clone(), label: None, contextual: false }),
            k => Some(Expr::apply(
                Op::Pow,
                [
                    Expr::Id { name: v.clone(), label: None, contextual: false },
                    Expr::real(k.to_string()),
                ],
            )),
        };
        let sum = |c: Expr| {
            let sum = matches!(&c, Expr::Apply { op: Op::Plus | Op::Minus, .. });
            if sum { paren(c) } else { c }
        };
        let term = match (c, power) {
            // `a·((sin(x) + b·cos(x))/b)`
            (Some(Some(c)), Some(p))
                if crate::field::is(&c, Op::Div) && crate::waves::has_waves_in(&c) =>
            {
                Expr::apply(Op::Mult, [p, c])
            }
            (Some(c), Some(p)) => Expr::apply(Op::Mult, [sum(c?), p]),
            (Some(c), None) => c?,
            (None, p) => p?,
        };
        terms.push((negative, term));
    }
    // `(1i + 1)·x`
    let finished = |e: Expr| match e {
        Expr::Apply { op: Op::Mult, args } => match <[Expr; 2]>::try_from(args) {
            Ok([Expr::Parens(a), b]) => {
                Expr::apply(Op::Mult, [paren(crate::known::finished(*a)), b])
            }
            Ok([a, b]) => Expr::apply(Op::Mult, [a, b]),
            Err(args) => Expr::Apply { op: Op::Mult, args },
        },
        e => e,
    };
    let mut terms: Vec<(bool, Expr)> =
        terms.into_iter().map(|(negative, e)| (negative, finished(e))).collect();
    // A plus first.
    let start = terms.iter().position(|(negative, _)| !negative).unwrap_or(0);
    let (negative, first) = terms.remove(start);
    let first = if negative { minus(first) } else { first };
    Some(terms.into_iter().fold(first, |out, (negative, t)| {
        Expr::apply(if negative { Op::Minus } else { Op::Plus }, [out, t])
    }))
}

fn is_whole(f: &Frac) -> bool {
    f.d.keys().all(|m| m.is_empty())
}

pub(crate) fn rounded(e: Expr, digits: usize) -> Expr {
    match e {
        Expr::Real(s) if s.contains('.') => Expr::Real(output::rounded(&s, digits)),
        Expr::Apply { op: Op::Pow, args } => {
            Expr::apply(Op::Pow, args.into_iter().map(|a| rounded(a, digits)).collect::<Vec<_>>())
        }
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(|a| rounded(a, digits)).collect() }
        }
        Expr::Call { func, args } => {
            Expr::Call { func, args: args.into_iter().map(|a| rounded(a, digits)).collect() }
        }
        Expr::Parens(a) => paren(rounded(*a, digits)),
        e => e,
    }
}

/// `e` as products of names and of sums that stay together, a sum over a sum too.
fn read(e: &Expr) -> Option<Sum> {
    if matches!(e, Expr::Apply { op: Op::Plus | Op::Minus, .. })
        && is_gathered(e)
        && let Some(s) = plain::polynomial(e)
    {
        return Some(s);
    }
    Some(match e {
        Expr::Parens(a) => read(a)?,
        Expr::Apply { op, args } => match (op, args.as_slice()) {
            (Op::Plus, [a, b]) => plain::add(&read(a)?, &read(b)?, 1)?,
            (Op::Minus, [a, b]) => plain::add(&read(a)?, &read(b)?, -1)?,
            (Op::Neg | Op::Minus, [a]) => plain::add(&Sum::new(), &read(a)?, -1)?,
            (Op::Mult | Op::Scale, [a, b]) => plain::mul(&read(a)?, &read(b)?)?,
            (Op::Div, [a, b]) => {
                let (a, b) = (read(a)?, read(b)?);
                if b.is_empty() {
                    return None;
                }
                let below = plain::power(&b, -1)?;
                let (f, r) = below.iter().next()?;
                let number = f.is_empty();
                let above = if a.len() > 1 && !number {
                    let (f, r) = plain::whole(&a, 1);
                    Sum::from([(f, r)])
                } else {
                    a
                };
                plain::times(&above, f, *r)?
            }
            (Op::Pow, [a, Expr::Real(k)]) => {
                plain::power(&read(a)?, k.parse().ok().filter(|k| (1..=30).contains(k))?)?
            }
            _ => plain::read(e)?,
        },
        e => plain::read(e)?,
    })
}

/// Whether it has a fraction line with a name below.
fn is_fraction(f: &Factors) -> bool {
    f.values().any(|k| *k < 0)
}

struct Writer {
    decimal: bool,
}

/// A product of a sum: what it is made of, and its number.
type Part = (Factors, Rat);

/// The products of a sum in the order they are written in: with sums above the line first, those with a
/// plus before the others; then by the letters above, and what is no fraction last.
fn in_order(s: &Sum) -> Option<Vec<Part>> {
    let products = s.keys().filter(|f| has_sum_above(f) && lone_sum(f).is_none()).count();
    let mut all: Vec<Part> = s.iter().map(|(f, r)| signed(f, *r, products > 1)).collect();
    let class = |(f, r): &Part| {
        let sum = f.iter().any(|(a, k)| *k > 0 && matches!(a, Atom::Sum(_)));
        match (is_fraction(f), sum) {
            (_, true) if r.0 > 0 => 0,
            (_, true) => 1,
            (true, _) => 2,
            _ => 3,
        }
    };
    let letters = |f: &Factors| -> Factors {
        f.iter()
            .filter(|(a, k)| **k > 0 && !matches!(a, Atom::Sum(_)))
            .map(|(a, k)| (a.clone(), *k))
            .collect()
    };
    all.sort_by(|a, b| {
        class(a)
            .cmp(&class(b))
            .then_with(|| plain::by_letters(&letters(&a.0), &letters(&b.0)))
            .then_with(|| b.0.cmp(&a.0))
    });
    Some(all)
}

impl Writer {
    fn sum(&self, s: &Sum) -> Option<Expr> {
        let has_sums = |f: &Factors| f.keys().any(|a| matches!(a, Atom::Sum(_)));
        if !s.keys().any(|f| is_fraction(f) || has_sums(f)) {
            // A polynomial, gathered by its letters.
            return pen(self.decimal).show(&known(&in_a_row(s)?)?, Look::Inner);
        }
        let all = in_order(s)?;
        if let [(f, r)] = all.as_slice() {
            // `-(−a − b)/((a − b)·c)`: the minus goes into the sum, which may cancel then.
            if let Some(sum) = lone_sum(f).filter(|_| r.0 < 0)
                && f.values().filter(|k| **k < 0).count() > 1
            {
                let mut new = f.clone();
                new.remove(sum);
                times_power(&mut new, opposite(sum)?, 1);
                return self.single(&new, (-r.0, r.1));
            }
            return self.single(f, *r);
        }
        self.row(&all, true)
    }

    /// Grouped to the right, a minus at the beginning only where a formula begins:
    /// `a + (b + c)`, `a + (c − b)`, `a − (b + c)`.
    fn row(&self, all: &[Part], leads: bool) -> Option<Expr> {
        let ((f, r), rest) = all.split_first()?;
        if !all.iter().any(|(f, _)| is_fraction(f)) {
            let s: Sum = all.iter().cloned().collect();
            let f = known(&in_a_row_with_sums(self, &s)?)?;
            return if leads {
                pen(self.decimal).show(&f, Look::Inner)
            } else {
                pen(self.decimal).later(&f)
            };
        }
        let one = self.product(f, (r.0.checked_abs()?, r.1), false)?;
        if r.0 < 0 && !leads && rest.iter().any(|(_, r)| r.0 > 0) {
            return Some(Expr::apply(Op::Minus, [self.row(rest, false)?, self.one_times(one)]));
        }
        let first = if r.0 >= 0 {
            one
        } else if self.decimal {
            Expr::apply(Op::Mult, [Expr::real("-1.0"), one])
        } else {
            minus(one)
        };
        if rest.is_empty() {
            return Some(first);
        }
        if rest.iter().all(|(_, r)| r.0 < 0) {
            let turned: Vec<Part> = rest.iter().map(|(f, r)| (f.clone(), (-r.0, r.1))).collect();
            let e = self.row(&turned, true)?;
            let several = matches!(&e, Expr::Apply { op: Op::Plus | Op::Minus, .. });
            let e = if several { paren(e) } else { self.one_times(e) };
            return Some(Expr::apply(Op::Minus, [first, e]));
        }
        let e = self.row(rest, false)?;
        let bracket = matches!(&e, Expr::Apply { op: Op::Minus, args } if args.len() == 2);
        Some(Expr::apply(Op::Plus, [first, if bracket { paren(e) } else { e }]))
    }

    /// Between decimals a term with a minus is `− 1.0·…`.
    fn one_times(&self, e: Expr) -> Expr {
        if self.decimal && !matches!(e, Expr::Real(_)) {
            Expr::apply(Op::Mult, [Expr::real("1.0"), e])
        } else {
            e
        }
    }

    /// The whole result: numbers go into the sum below, and a minus above the line.
    fn single(&self, f: &Factors, r: Rat) -> Option<Expr> {
        let (mut above, mut below) = ((0, 0), (0, 0));
        let mut squares = false;
        for (a, k) in f {
            let side = if *k > 0 { &mut above } else { &mut below };
            if matches!(a, Atom::Sum(_)) {
                side.0 += 1;
                squares |= k.abs() > 1;
            } else {
                side.1 += 1;
            }
        }
        // `(1 − a·b)/(a·b − 1)`
        if let Some(sum) = lone_sum(f)
            && f.len() == 2
            && r.1 == 1
            && r.0.abs() == 1
            && opposite(sum).is_some_and(|o| f.get(&o) == Some(&-1))
        {
            let e = self.product(f, (1, 1), r.0 > 0)?;
            let Expr::Apply { op: Op::Div, args } = &e else { return None };
            let Atom::Sum(sum) = sum else { return None };
            let later = pen(self.decimal).later(&known(&in_a_row(sum)?)?)?;
            return Some(if r.0 > 0 { e } else { over(minus(paren(later)), args[1].clone()) });
        }
        let apart = below.0 > 0 && below.1 > 0 || above.0 > 0 && above.1 > 0;
        if !squares && !apart && above.0 < 2 && below.0 < 2 && !nested(f) {
            let e = self.product(f, (r.0.checked_abs()?, r.1), r.0 > 0)?;
            let f = known(&e)?;
            return shown(&if r.0 < 0 { f.neg() } else { f }, self.decimal, Look::Top);
        }
        let e = self.product(f, (r.0.checked_abs()?, r.1), r.0 > 0)?;
        Some(match e {
            e if r.0 >= 0 => e,
            Expr::Apply { op: Op::Div, mut args } if is_name_above(f) => {
                let d = args.pop()?;
                over(minus(args.pop()?), d)
            }
            e => minus(e),
        })
    }

    fn product(&self, f: &Factors, r: Rat, leads: bool) -> Option<Expr> {
        let (mut names, mut sums, mut below, mut under) = (Factors::new(), vec![], vec![], vec![]);
        let sum_below = f.iter().filter(|(a, k)| **k == -1 && matches!(a, Atom::Sum(_))).count();
        let names_above = f.iter().filter(|(a, k)| **k > 0 && !matches!(a, Atom::Sum(_))).count();
        // The number of the denominator goes into the sum there.
        let mut left = r.1;
        for (a, k) in in_product(f) {
            match a {
                Atom::Sum(s) => {
                    let mut s = s.clone();
                    if *k == -1 && sum_below == 1 && !self.decimal && left != 1 {
                        s = plain::times(&s, &Factors::new(), (left, 1))?;
                        left = 1;
                    }
                    let lone = names_above == 0 && f.values().filter(|k| **k > 0).count() == 1;
                    let has = |f: &Factors| f.keys().any(|a| matches!(a, Atom::Sum(_)));
                    let e =
                        if *k > 0 && !lone && !leads && !s.keys().any(|f| is_fraction(f) || has(f))
                        {
                            // `x·(d·x − c·y)`: in brackets no minus comes first.
                            pen(self.decimal).later(&known(&in_a_row(&s)?)?)?
                        } else {
                            self.sum(&s)?
                        };
                    if *k > 0 { &mut sums } else { &mut under }.push((e, k.abs()));
                }
                a if *k > 0 => {
                    names.insert(a.clone(), *k);
                }
                a => below.push((a.clone(), -k)),
            }
        }
        let power = |e: Expr, k: i32, alone: bool| match k {
            1 if alone => e,
            1 => paren(e),
            k => Expr::apply(Op::Pow, [paren(e), Expr::real(k.to_string())]),
        };
        let times = |all: Vec<Expr>| all.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b]));
        let number = |n: Rat| -> Option<Expr> {
            Some(Expr::Real(if self.decimal {
                crate::simplest::decimal_text(n)?
            } else {
                n.0.to_string()
            }))
        };
        let line = !below.is_empty() || !under.is_empty() || !self.decimal && left != 1;
        let n = if self.decimal { r } else { (r.0, 1) };
        let mut top = if n == (1, 1) { vec![] } else { vec![number(n)?] };
        for (a, k) in &names {
            top.push(plain::show_product(&Factors::from([(a.clone(), *k)]), (1, 1))?);
        }
        let alone = line && top.is_empty() && sums.len() == 1;
        top.extend(sums.into_iter().map(|(e, k)| power(e, k, alone)));
        let top = match times(top) {
            Some(e) => e,
            None => number((1, 1))?,
        };
        if !line {
            return Some(top);
        }
        let mut bottom =
            if self.decimal || left == 1 { vec![] } else { vec![Expr::real(left.to_string())] };
        for (a, k) in below {
            bottom.push(plain::show_product(&Factors::from([(a, k)]), (1, 1))?);
        }
        let alone = bottom.is_empty() && under.len() == 1;
        bottom.extend(under.into_iter().map(|(e, k)| power(e, k, alone)));
        Some(over(top, times(bottom)?))
    }
}

/// The sum `−a − b` as `a + b`, `None` for any other.
fn turned(a: &Atom) -> Option<Atom> {
    match a {
        Atom::Sum(s) if s.values().all(|r| r.0 < 0) => opposite(a),
        _ => None,
    }
}

/// `b − a` for `a − b`.
fn opposite(a: &Atom) -> Option<Atom> {
    let Atom::Sum(s) = a else { return None };
    Some(Atom::Sum(plain::add(&Sum::new(), s, -1)?))
}

/// With the powers of equal factors added.
fn times_power(f: &mut Factors, a: Atom, k: i32) {
    let sum = f.remove(&a).unwrap_or(0) + k;
    if sum != 0 {
        f.insert(a, sum);
    }
}

/// `1/(−a − b)` as `−1/(a + b)`.
fn turned_below(f: &Factors, mut r: Rat) -> Part {
    let mut out = Factors::new();
    for (a, k) in f {
        match turned(a).filter(|_| *k < 0) {
            Some(t) => {
                times_power(&mut out, t, *k);
                r.0 *= if k % 2 == 0 { 1 } else { -1 };
            }
            None => times_power(&mut out, a.clone(), *k),
        }
    }
    (out, r)
}

/// The sum above the line if there is nothing else.
fn lone_sum(f: &Factors) -> Option<&Atom> {
    let mut above = f.iter().filter(|(_, k)| **k > 0);
    match (above.next(), above.next()) {
        (Some((a @ Atom::Sum(_), 1)), None) => Some(a),
        _ => None,
    }
}

fn has_sum_above(f: &Factors) -> bool {
    f.iter().any(|(a, k)| *k > 0 && matches!(a, Atom::Sum(_)))
}

/// In a sum: `x·(−a − b)` as `−(x·(a + b))` beside another such product.
fn signed(f: &Factors, r: Rat, beside: bool) -> Part {
    let (f, mut r) = turned_below(f, r);
    if !beside || lone_sum(&f).is_some() {
        return (f, r);
    }
    let mut out = Factors::new();
    for (a, k) in &f {
        // `(−a − b)/(a + b)` stays.
        match turned(a).filter(|t| *k > 0 && !f.contains_key(t)) {
            Some(t) => {
                times_power(&mut out, t, *k);
                r.0 *= if k % 2 == 0 { 1 } else { -1 };
            }
            None => times_power(&mut out, a.clone(), *k),
        }
    }
    (out, r)
}

/// The factors of a product: of two sums the one comes first whose difference to the other begins with a
/// minus, `(a − 1)·(a² − 1)`, `(b + a)·(a·b² + a²·b − 1)`.
fn in_product(f: &Factors) -> Vec<(&Atom, &i32)> {
    let mut all: Vec<(&Atom, &i32)> = f.iter().collect();
    all.sort_by(|(a, _), (b, _)| match (a, b) {
        (Atom::Sum(a), Atom::Sum(b)) => match plain::add(a, b, -1) {
            Some(d) => plain::in_line(&d).first().map_or(Ordering::Equal, |(_, r)| r.0.cmp(&0)),
            None => a.cmp(b),
        },
        _ => a.cmp(b),
    });
    all
}

/// Whether a sum in it has fractions of its own.
fn nested(f: &Factors) -> bool {
    f.keys().any(|a| matches!(a, Atom::Sum(s) if s.keys().any(|f| is_fraction(f) || nested(f))))
}

fn is_name_above(f: &Factors) -> bool {
    f.iter().any(|(_, k)| *k > 0)
}

/// What has no fraction in it, products of sums among it, as a formula to be read again.
fn in_a_row_with_sums(w: &Writer, s: &Sum) -> Option<Expr> {
    let mut out: Option<Expr> = None;
    for (f, r) in s {
        let one = w.product(f, (r.0.checked_abs()?, r.1), false)?;
        out = Some(match out {
            None if r.0 < 0 => minus(one),
            None => one,
            Some(o) if r.0 < 0 => Expr::apply(Op::Minus, [o, one]),
            Some(o) => append(o, one),
        });
    }
    out
}

/// A polynomial as [`Kernel::Name`]s, with whole numbers.
fn polynomial_of(e: &Expr) -> Option<Frac> {
    let f = known(e)?;
    let whole = is_whole(&f)
        && f.d.values().all(|r| *r == (1, 1))
        && f.n.iter().all(|(m, r)| {
            r.1 == 1 && m.iter().all(|(k, p)| *p > 0 && matches!(k, Kernel::Name(_)))
        });
    whole.then_some(f)
}

/// Multiplied out, every sum but the first product in brackets.
pub(crate) fn spread(e: &Expr) -> Option<Expr> {
    if input::has_decimal(e) {
        return None;
    }
    let f = polynomial_of(e)?;
    if f.as_number().is_some() {
        return None;
    }
    rows::Writer::new(false).show(&f.n, true)
}

/// An entry of a product of matrices. A name or sum times a sum stays; all others are added up.
pub(crate) fn products(e: &Expr) -> Option<Expr> {
    if input::has_decimal(e) {
        return None;
    }
    fn terms<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
        match e {
            Expr::Parens(a) => terms(a, out),
            Expr::Apply { op: Op::Plus, args } => args.iter().for_each(|a| terms(a, out)),
            e => out.push(e),
        }
    }
    let mut all = vec![];
    terms(e, &mut all);
    let mut sum = Row::new();
    let mut kept = false;
    for t in all {
        let one = match t {
            Expr::Apply { op: Op::Mult | Op::Scale, args } => {
                let [a, b] = args.as_slice() else { return None };
                let (a, b) = (polynomial_of(a)?, polynomial_of(b)?);
                let number = |f: &Frac| f.as_number().is_some();
                kept |= (a.n.len() > 1 || b.n.len() > 1) && !number(&a) && !number(&b);
                rows::mul(&a.n, &b.n)?
            }
            t => polynomial_of(t)?.n,
        };
        sum = rows::add(&sum, &one)?;
    }
    if kept { rows::Writer::new(false).show(&rows::without_zeros(sum)?, true) } else { None }
}

/// `a·y/(a·d − b·c) − c·x/(a·d − b·c)`, from a matrix that has such fractions already: the last letter above
/// the line first, or no fraction if everything cancels.
fn over_the_same(e: &Expr, s: &Sum) -> Option<Expr> {
    if s.len() < 2 {
        return None;
    }
    let mut terms: Vec<(Factors, &Factors, Rat)> = vec![];
    let mut below = None;
    for (f, r) in s {
        let (sums, names): (Vec<_>, Vec<_>) =
            f.iter().partition(|(a, _)| matches!(a, Atom::Sum(_)));
        let ([(sum, k)], true) =
            (sums.as_slice(), names.iter().all(|(a, k)| **k > 0 && matches!(a, Atom::Name(_))))
        else {
            return None;
        };
        if **k != -1 || *below.get_or_insert(*sum) != *sum {
            return None;
        }
        terms.push((names.into_iter().map(|(a, k)| (a.clone(), *k)).collect(), f, *r));
    }
    if let Some(n) = known(e)?.as_number().filter(|n| n.1 == 1) {
        return Some(Expr::real(n.0.to_string()));
    }
    if let Some(e) = joined(e, false).filter(|e| !has_name_below(e)) {
        return Some(e);
    }
    terms.sort_by(|a, b| plain::by_letters(&a.0, &b.0));
    let mut out: Option<Expr> = None;
    for (_, f, r) in terms {
        let term = plain::show_product(f, (r.0.checked_abs()?, r.1))?;
        out = Some(match out {
            None if r.0 < 0 => minus(term),
            None => term,
            Some(o) => Expr::apply(if r.0 < 0 { Op::Minus } else { Op::Plus }, [o, term]),
        });
    }
    out
}

/// An entry of a matrix without fractions, if the names have an order of their own there: polynomials
/// are gathered by the last letter, halves stay apart.
pub(crate) fn entry(e: &Expr, nested: bool) -> Option<Expr> {
    if input::has_decimal(e) {
        return None;
    }
    // A determinant is finished.
    let bare = if let Expr::Parens(a) = e { a } else { e };
    let product = matches!(bare, Expr::Apply { op: Op::Mult, .. });
    let finished = |e: Option<Expr>| e.as_ref() == Some(bare);
    if !product && (finished(joined(bare, false)) || finished(spread(bare))) {
        return Some(bare.clone());
    }
    let s = read(e)?;
    let names = |f: &Factors| f.iter().all(|(a, k)| *k > 0 && matches!(a, Atom::Name(_)));
    if s.keys().all(Factors::is_empty) {
        return None;
    }
    if let Some(e) = over_the_same(e, &s) {
        return Some(e);
    }
    if !s.keys().all(names) {
        // `x·(a·d − b·c)`
        let product = |f: &Factors| {
            f.iter().all(|(a, k)| match a {
                Atom::Name(_) => *k > 0,
                Atom::Sum(s) => *k == 1 && s.len() > 1 && s.keys().all(names),
                Atom::Call(..) => false,
            })
        };
        let whole = s.values().all(|r| r.1 == 1);
        return if s.len() == 1 && whole && s.keys().all(product) {
            Writer { decimal: false }.sum(&s)
        } else {
            None
        };
    }
    if s.values().all(|r| r.1 == 1) {
        let look = if nested { Look::Inner } else { Look::Top };
        return pen(false).show(&known(&in_a_row(&s)?)?, look);
    }
    let one = plain::show_terms(&s)?;
    Some(match &one {
        Expr::Apply { op: Op::Neg, .. } if s.len() == 1 => arranged(one),
        _ => one,
    })
}
