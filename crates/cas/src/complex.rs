//! Formulas with `i` and names in them (recordings, set 32): `x·2i` is `2i·x`, `x·2i + x` is
//! `(1 + 2i)·x`. FriCAS and all that reads its answers get a letter for `i`; what they give is put
//! together again here.

use crate::field::{self, BRACKET, Frac, Kernel, Mono, Poly, by, plus, turned};
use crate::plain::{Rat, rat};
use crate::rows::{self, Row, Writer};
use crate::{Fricas, Task, input, poles, quotient, simplest};
use hypatia_model::{Expr, Ident, Op, imag_literal};

/// The letter for `i`, a name like any other.
const LETTER: &str = "ⅈ";
/// What [`rows::read`] takes for `i` itself.
pub(crate) const UNIT: &str = "ⅉ";
/// The complex number in front of a product, as a factor of it.
pub(crate) const NUMBER: &str = "ℂ";

const ONE: Rat = (1, 1);
const ZERO: Rat = (0, 1);

pub(crate) fn has_i(e: &Expr) -> bool {
    match e {
        Expr::Real(s) => imag_literal(s).is_some(),
        Expr::Parens(a) => has_i(a),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(has_i),
        _ => false,
    }
}

/// `2i` as `2·ⅈ`
fn lettered(e: &Expr) -> Expr {
    let all = |v: &[Expr]| v.iter().map(lettered).collect::<Vec<_>>();
    match e {
        Expr::Real(s) => match imag_literal(s) {
            Some(("1", _)) => Expr::id(LETTER),
            Some((n, _)) => {
                let n = match n.strip_prefix('-') {
                    Some(n) => Expr::apply(Op::Neg, [Expr::real(n)]),
                    None => Expr::real(n),
                };
                field::paren(Expr::apply(Op::Mult, [n, Expr::id(LETTER)]))
            }
            None => e.clone(),
        },
        Expr::Parens(a) => field::paren(lettered(a)),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
        e => e.clone(),
    }
}

/// `2i` as `2·i` for [`rows::read`]
pub(crate) fn with_unit(e: &Expr) -> Expr {
    if !has_i(e) {
        return e.clone();
    }
    simplest::put_in(&lettered(e), &[(Expr::id(LETTER), Expr::id(UNIT))])
}

/// A complex number.
type Number = (Rat, Rat);

fn times(a: Number, b: Number) -> Option<Number> {
    let minus = |r: Rat| (-r.0, r.1);
    Some((plus(by(a.0, b.0)?, minus(by(a.1, b.1)?))?, plus(by(a.0, b.1)?, by(a.1, b.0)?)?))
}

fn to_the(a: Number, e: i32) -> Option<Number> {
    let a = if e < 0 {
        let size = turned(plus(by(a.0, a.0)?, by(a.1, a.1)?)?)?;
        (by(a.0, size)?, by((-a.1.0, a.1.1), size)?)
    } else {
        a
    };
    (0..e.abs()).try_fold((ONE, ZERO), |out, _| times(out, a))
}

fn imaginary() -> Mono {
    Mono::from([(Kernel::I, 1)])
}

/// The number that a factor is, if it has an `i` in it.
fn number_of(k: &Kernel) -> Option<Number> {
    match k {
        Kernel::I => Some((ZERO, ONE)),
        Kernel::Fun(BRACKET, a) => {
            let p = field::reduced(&rows::outside(&a[0])?)?;
            let only = p.keys().all(|m| m.is_empty() || *m == imaginary());
            let at = |m: &Mono| p.get(m).copied().unwrap_or(ZERO);
            (only && p.contains_key(&imaginary())).then(|| (at(&Mono::new()), at(&imaginary())))
        }
        _ => None,
    }
}

fn row_of(n: Number) -> Row {
    let mut out = field::number(n.0);
    if n.1.0 != 0 {
        out.insert(imaginary(), n.1);
    }
    out
}

/// A sum below the line as Mathcad writes it, and the number taken out of it: `1i·x + 1` is
/// `1i·(x − 1i)`, `−x + 2i` is `−(x − 2i)`.
fn turned_below(a: &Frac) -> Option<(Row, Number)> {
    let p = rows::outside(a)?;
    let bare = |m: &Mono| -> Mono {
        m.iter().filter(|(k, _)| **k != Kernel::I).map(|(k, e)| (k.clone(), *e)).collect()
    };
    let lead = p.keys().map(bare).max_by(rows::in_front).filter(|m| !m.is_empty())?;
    let mut with = lead.clone();
    with.insert(Kernel::I, 1);
    let sign = |less: bool| (if less { -1 } else { 1 }, 1);
    let (out, by) = match (p.get(&lead), p.get(&with)) {
        (Some(r), _) if r.0 > 0 || !p.keys().any(|m| m.contains_key(&Kernel::I)) => return None,
        (Some(_), _) => ((sign(true), ZERO), row_of((sign(true), ZERO))),
        (None, r) => {
            let less = r?.0 < 0;
            ((ZERO, sign(less)), row_of((ZERO, sign(!less))))
        }
    };
    Some((field::reduced(&field::mul(&p, &by)?)?, out))
}

/// `1i^(−1)` is `−1i`.
fn unit_above(p: &Row) -> Option<Row> {
    let mut out = Row::new();
    for (m, r) in p {
        let (mut m, mut r) = (m.clone(), *r);
        if let Some(e) = m.get(&Kernel::I).copied().filter(|e| *e < 0) {
            m.insert(Kernel::I, -e);
            r = if e % 2 == 0 { r } else { (-r.0, r.1) };
        }
        out = field::add(&out, &Row::from([(m, r)]))?;
    }
    field::reduced(&out)
}

/// The complex numbers of each product worked out, and into the sum they stand in front of (not if
/// `factored`).
fn spread(p: &Row, factored: bool) -> Option<Row> {
    let mut out = Row::new();
    for (m, r) in p {
        let mut rest = Mono::new();
        let mut n = (*r, ZERO);
        for (k, e) in m {
            let below = match k {
                Kernel::Fun(BRACKET, a) if *e < 0 => turned_below(&a[0]),
                _ => None,
            };
            match number_of(k) {
                // `x/(1 + 1i)` stays.
                Some(one) if *e > 0 || one.0.0 == 0 => n = times(n, to_the(one, *e)?)?,
                _ if let Some((p, one)) = below => {
                    n = times(n, to_the(one, *e)?)?;
                    if p.len() == 1 {
                        return None;
                    }
                    rest.insert(Kernel::Fun(BRACKET, vec![rows::inside(&p)?]), *e);
                }
                _ => {
                    rest.insert(k.clone(), *e);
                }
            }
        }
        if n.1.0 == 0 || factored {
            let one = field::mul(&row_of(n), &Row::from([(rest, ONE)]))?;
            out = field::add(&out, &one)?;
            continue;
        }
        // The only sum above the line takes the number.
        let mut above = rest.iter().filter(|(_, e)| **e > 0);
        let sum = match (above.next(), above.next()) {
            (Some((k @ Kernel::Fun(BRACKET, a), 1)), None) => {
                Some((k.clone(), rows::outside(&a[0])?))
            }
            _ => None,
        };
        let one = match sum {
            // `(x + 1i)/2i` is `(−(1i·x) + 1)/2`.
            Some((k, sum)) => {
                rest.remove(&k);
                let d = (n.0.1 / field::gcd_of(n.0.1, n.1.1)).checked_mul(n.1.1)?;
                let whole = (by(n.0, (d, 1))?, by(n.1, (d, 1))?);
                let sum = field::reduced(&field::mul(&row_of(whole), &spread(&sum, false)?)?)?;
                let sum = rows::scaled(&sum, (1, d))?;
                if rest.is_empty() { sum } else { rows::mul(&sum, &Row::from([(rest, ONE)]))? }
            }
            None => field::mul(&row_of(n), &Row::from([(rest, ONE)]))?,
        };
        out = field::add(&out, &one)?;
    }
    Some(out)
}

/// `(1 + 2i)·x` as one product, with its number as a factor.
fn gathered(p: &Row, decimal: bool) -> Option<Row> {
    let mut out = p.clone();
    for (m, im) in p {
        let mut rest = m.clone();
        if rest.remove(&Kernel::I) != Some(1) {
            continue;
        }
        let Some(re) = p.get(&rest).copied().filter(|_| !rest.is_empty()) else {
            out.remove(m);
            rest.insert(Kernel::Fun(NUMBER, vec![Frac::i()]), 1);
            out.insert(rest, *im);
            continue;
        };
        let d = if decimal { 1 } else { (re.1 / field::gcd_of(re.1, im.1)).checked_mul(im.1)? };
        let n = Frac::new(row_of((by(re, (d, 1))?, by(*im, (d, 1))?)), field::number(ONE))?;
        out.remove(&rest);
        out.remove(m);
        rest.insert(Kernel::Fun(NUMBER, vec![n]), 1);
        out.insert(rest, rat(1, d)?);
    }
    Some(out)
}

/// `p` as it is to be written.
pub(crate) fn prepared(p: &Row, factored: bool, decimal: bool) -> Option<Row> {
    gathered(&spread(p, factored)?, decimal)
}

/// The complex number in front, at which the order of the products does not look.
pub(crate) fn is_number(k: &Kernel) -> bool {
    matches!(k, Kernel::Fun(NUMBER, _))
}

/// `1 + 2i`, `-2 + 1i`, `1i/2`; `minus` is for what stands in front of a number without a sign.
pub(crate) fn number_shown(writer: Writer, p: &Row) -> Option<Expr> {
    let one = |r: Rat, unit: &str| -> Option<Expr> {
        let decimal = writer.pen.decimal;
        let n = if decimal { r } else { (r.0, 1) };
        let mut e = Expr::Real(format!("{}{unit}", writer.pen.number(n)?));
        if !decimal && r.1 != 1 {
            e = Expr::apply(Op::Div, [e, Expr::real(r.1.to_string())]);
        }
        Some(e)
    };
    let mut all = Row::new();
    for (m, r) in p {
        let one = match m.keys().next() {
            Some(Kernel::Fun(NUMBER, a)) => rows::outside(&a[0])?,
            _ => Row::from([(m.clone(), ONE)]),
        };
        all = field::add(&all, &field::scale(&one, *r)?)?;
    }
    let p = &all;
    let re = p.get(&Mono::new()).filter(|r| r.0 != 0);
    let im = p.get(&imaginary()).filter(|r| r.0 != 0);
    let first = |r: Rat, unit: &str| -> Option<Expr> {
        let e = one(r, unit)?;
        Some(if r.0 < 0 { writer.pen.leading_minus(e) } else { e })
    };
    Some(match (re, im) {
        (None, None) => Expr::real("0"),
        (Some(re), None) => first(*re, "")?,
        (None, Some(im)) => first(*im, "i")?,
        (Some(re), Some(im)) => {
            let op = if im.0 < 0 { Op::Minus } else { Op::Plus };
            Expr::apply(op, [first(*re, "")?, one(*im, "i")?])
        }
    })
}

fn writer(decimal: bool) -> Writer {
    Writer { typed: !decimal, complex: true, ..Writer::new(decimal) }
}

/// Whether there is more in it than a complex number.
fn has_more(p: &Row) -> bool {
    p.keys().flat_map(|m| m.keys()).any(|k| number_of(k).is_none())
}

fn length(e: &Expr) -> usize {
    match e {
        Expr::Apply { args, .. } | Expr::Call { args, .. } => {
            1 + args.iter().map(length).sum::<usize>()
        }
        Expr::Parens(a) => length(a),
        _ => 1,
    }
}

/// `c·(x + b/2)²` for a polynomial of degree 2 that is a square.
fn square(p: &Row) -> Option<Row> {
    let f = rows::inside(p)?;
    let names: std::collections::BTreeSet<&String> = p
        .keys()
        .flat_map(|m| m.keys())
        .filter_map(|k| if let Kernel::Name(n) = k { Some(n) } else { None })
        .collect();
    let [name] = names.into_iter().collect::<Vec<_>>()[..] else { return None };
    let x = Kernel::Name(name.clone());
    let parts = field::by_power(&f.n, &x);
    let at = |e: i32| Frac::new(parts.get(&e).cloned().unwrap_or_default(), f.d.clone());
    if parts.keys().next_back() != Some(&2) {
        return None;
    }
    let (a, b, c) = (at(2)?.as_number()?, at(1)?, at(0)?);
    let half = b.times(turned(by(a, (2, 1))?)?)?;
    if half.mul(&half)?.times(a)?.sub(&c)?.is_zero() {
        let sum = rows::outside(&half.add(&Frac::kernel(x))?)?;
        return field::scale(&rows::power(&sum, 2)?, a);
    }
    None
}

/// `r·(cos(u) + 1i·sin(u))` as `r·e^(1i·u)`
fn turning(p: &Row) -> Option<Row> {
    let wave = |m: &Mono| {
        let mut m = m.clone();
        let k = m.keys().find(|k| matches!(k, Kernel::Fun("sin" | "cos", _))).cloned()?;
        let Kernel::Fun(f, a) = &k else { return None };
        let turned = m.remove(&Kernel::I).is_some();
        (m.remove(&k) == Some(1) && turned == (*f == "sin")).then(|| (*f, a[0].clone(), m))
    };
    let all: Vec<_> = p.iter().map(|(m, r)| Some((wave(m)?, *r))).collect::<Option<_>>()?;
    let [((f, a, m), r), ((g, b, n), s)] = all.as_slice() else { return None };
    if a != b || m != n || f == g || r.0.abs() != s.0.abs() || r.1 != s.1 {
        return None;
    }
    let (cos, sin) = if *f == "cos" { (r, s) } else { (s, r) };
    let sign = if cos == sin { 1 } else { -1 };
    let e = rows::outside(&a.mul(&Frac::i())?.times((sign, 1))?)?;
    field::mul(&rows::exponential(&e)?, &Row::from([(m.clone(), *cos)]))
}

/// What FriCAS gave for a formula with the letter, with `i² = −1`.
fn read(e: &Expr) -> Option<Row> {
    let e = simplest::put_in(e, &[(Expr::id(LETTER), Expr::id(UNIT))]);
    unit_above(&rows::read(&e).filter(has_more)?)
}

/// `cosh(1i·x)` is `cos(x)`, `sinh(1i·x)` is `1i·sin(x)`, and with `apart` `e^(1i·x)` is
/// `cos(x) + 1i·sin(x)`.
fn as_waves(p: &Row, apart: bool) -> Option<Row> {
    let i = || Row::from([(imaginary(), ONE)]);
    let mut out = Row::new();
    for (m, r) in p {
        let mut one = field::number(*r);
        for (k, e) in m {
            let turned = |a: &Frac| {
                let (re, im) = a.parts()?;
                re.is_zero().then(|| rows::outside(&im))?
            };
            let new = match k {
                Kernel::Fun("cosh", a) if let Some(u) = turned(&a[0]) => rows::function("cos", &u)?,
                Kernel::Fun("sinh", a) if let Some(u) = turned(&a[0]) => {
                    field::mul(&i(), &rows::function("sin", &u)?)?
                }
                // `(e^(1i·x))²`
                Kernel::Fun("exp", a)
                    if apart && let Some(u) = turned(&a[0].times((i128::from(*e), 1))?) =>
                {
                    let sin = field::mul(&i(), &rows::function("sin", &u)?)?;
                    one = field::mul(&one, &field::add(&rows::function("cos", &u)?, &sin)?)?;
                    continue;
                }
                k => rows::kernel(k.clone()),
            };
            one = if new.len() == 1 && new.values().all(|r| r.0 == 1 && r.1 == 1) {
                (0..e.abs()).try_fold(one, |one, _| {
                    let new = if *e > 0 { new.clone() } else { inverse(&new) };
                    field::mul(&one, &new)
                })?
            } else {
                return None;
            };
        }
        out = field::add(&out, &one)?;
    }
    field::reduced(&out)
}

fn inverse(p: &Row) -> Row {
    p.iter().map(|(m, r)| (m.iter().map(|(k, e)| (k.clone(), -e)).collect(), *r)).collect()
}

/// `4·b + 2i·a` as `2·(2·b + 1i·a)`
fn divided_out(p: &Row) -> Option<Row> {
    let content = |p: &Row| {
        if p.values().any(|r| r.1 != 1) {
            return 1;
        }
        p.values().fold(0, |g, r| field::gcd_of(g, r.0))
    };
    let as_factor = |p: &Row| Some(Kernel::Fun(BRACKET, vec![rows::inside(p)?]));
    if p.len() > 1 {
        let g = content(p);
        if g < 2 {
            return Some(p.clone());
        }
        let inner = field::scale(p, (1, g))?;
        return Some(Row::from([(Mono::from([(as_factor(&inner)?, 1)]), (g, 1))]));
    }
    let (m, r) = p.iter().next()?;
    let mut r = *r;
    let mut out = Mono::new();
    for (k, e) in m {
        let inner = match k {
            Kernel::Fun(BRACKET, a) if *e > 0 => rows::outside(&a[0])?,
            _ => {
                out.insert(k.clone(), *e);
                continue;
            }
        };
        let g = content(&inner);
        r = (0..*e).try_fold(r, |r, _| by(r, (g, 1)))?;
        *out.entry(as_factor(&field::scale(&inner, (1, g))?)?).or_insert(0) += e;
    }
    Some(Row::from([(out, r)]))
}

/// All brackets multiplied out: products over what is below the line.
fn open(p: &Row) -> Option<Row> {
    let f = rows::inside(p)?.open()?;
    if f.d.len() != 1 {
        return None;
    }
    let (m, r) = f.d.iter().next()?;
    let below: Mono = m.iter().map(|(k, e)| (k.clone(), -e)).collect();
    field::mul(&f.n, &Poly::from([(below, turned(*r)?)]))
}

/// `p/1i` if every product has an `i`.
fn without_i(p: &Row) -> Option<Row> {
    let one = |(m, r): (&Mono, &Rat)| {
        let mut m = m.clone();
        (m.remove(&Kernel::I)? == 1).then_some((m, *r))
    };
    p.iter().map(one).collect()
}

/// `√x` as `x^0.5`
fn roots_as_powers(e: Expr) -> Expr {
    let all = |v: Vec<Expr>| v.into_iter().map(roots_as_powers).collect::<Vec<_>>();
    match rows::root_as_power(&e).unwrap_or(e) {
        Expr::Apply { op, args } => Expr::Apply { op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func, args: all(args) },
        Expr::Parens(a) => field::paren(roots_as_powers(*a)),
        e => e,
    }
}

impl Fricas {
    /// The answer to `→` for a formula with `i` and names; `None` leaves it to others.
    pub(crate) fn with_i(&mut self, e: &Expr, task: &Task) -> Option<Expr> {
        let decimal = input::has_decimal(e);
        match task {
            Task::Then(all) => {
                let (first, rest) = all.split_first()?;
                let e = self.with_i(e, first)?;
                if rest.is_empty() {
                    return Some(e);
                }
                return self.with_i(&e, &Task::Then(rest.to_vec()));
            }
            Task::Substitute(pairs) => {
                if !has_i(e) && !pairs.iter().any(|(_, new)| has_i(new)) {
                    return None;
                }
                let new = simplest::put_in(e, pairs);
                if !has_i(&new) {
                    return None;
                }
                return self.with_i(&new, &Task::Simplify).or_else(|| {
                    let p = unit_above(&rows::read(&with_unit(&new))?)?;
                    let number = p.keys().all(|m| m.is_empty() || *m == imaginary());
                    number.then(|| number_shown(writer(false), &p))?
                });
            }
            // Where there is nothing that could be negative.
            Task::Assume(_) => {
                let p = read(&lettered(e))?;
                let plain = |k: &Kernel| {
                    !matches!(k, Kernel::Name(_) | Kernel::I | Kernel::Fun(BRACKET, _))
                };
                let known = !input::has_template(e) && !rows::inside(&p)?.has(&plain);
                return if known { self.with_i(e, &Task::Simplify) } else { None };
            }
            _ => {}
        }
        let integral = poles::has_integral(e);
        if !has_i(e)
            || !(simplest::has_name(e) || rows::read(&lettered(e)).is_some_and(|p| has_more(&p)))
        {
            return None;
        }
        let new = lettered(e);
        match task {
            Task::Simplify if decimal => self.decimal_with_i(&new, &Task::Float(None)),
            // `sin(x) − 1i·cos(x)`; the others have their `i` at the end.
            Task::Simplify if integral => {
                let p = open(&read(&self.evaluate(&new, task).ok()?)?)?;
                let Some(q) = as_waves(&p, true).filter(|q| *q != p) else {
                    return Writer::new(false).show(&p, false);
                };
                let d = q
                    .values()
                    .try_fold(1i128, |d, r| (d / field::gcd_of(d, r.1)).checked_mul(r.1))?;
                writer(false).show(&rows::scaled(&field::scale(&q, (d, 1))?, (1, d))?, false)
            }
            _ if integral => None,
            Task::Simplify => {
                let p = match read(&new) {
                    Some(p) => p,
                    None if input::has_template(e) => read(&self.evaluate(&new, task).ok()?)?,
                    None => return None,
                };
                writer(false).show(&p, false)
            }
            Task::Float(_) => self.decimal_with_i(&new, task),
            Task::Expand if !decimal => {
                let e = self.worked_out(&new, None, task).ok()?;
                let p = field::reduced(&open(&read(&e)?)?)?;
                Writer { complex: true, ..Writer::flat() }.show(&p, false)
            }
            Task::SimplifyWord if !decimal => self.short(e, &new),
            // `2i·(x + 2)`
            Task::Factor if !decimal && let Some(p) = without_i(&open(&read(&new)?)?) => {
                let e = Writer::new(false).show(&p, false)?;
                let p = read(&self.evaluate(&e, task).ok()?)?;
                let (mut m, r) = match p.iter().next().filter(|_| p.len() == 1) {
                    Some((m, r)) => (m.clone(), *r),
                    None => {
                        let n = p.values().fold(0, |n, r| field::gcd_of(n, r.0));
                        let d = p.values().fold(1, |d, r| d / field::gcd_of(d, r.1) * r.1);
                        let p = rows::scaled(&p, (d, n))?;
                        (Mono::from([(Kernel::Fun(BRACKET, vec![rows::inside(&p)?]), 1)]), (n, d))
                    }
                };
                m.insert(Kernel::I, 1);
                Writer { factored: true, ..writer(false) }.show(&Row::from([(m, r)]), false)
            }
            Task::Factor if !decimal => {
                let e = self.evaluate(&new, task).ok()?;
                let p = read(&e)?;
                let p = square(&open(&p)?).map_or_else(|| divided_out(&p), Some)?;
                Writer { factored: true, ..writer(false) }.show(&p, false)
            }
            Task::Collect(v) if !decimal && *v != Ident::new(LETTER) => {
                let e = quotient::collected(&new, v)?;
                writer(false).show(&read(&e)?, false)
            }
            _ => None,
        }
    }

    fn decimal_with_i(&mut self, e: &Expr, task: &Task) -> Option<Expr> {
        let e = self.evaluate(e, task).ok()?;
        writer(true).show(&read(&e)?, false).map(roots_as_powers)
    }

    /// `simplify`: the shortest of what is known of the formula.
    fn short(&mut self, typed: &Expr, new: &Expr) -> Option<Expr> {
        // `(e^(1i·x) + e^(−1i·x))/2` is `cos(x)`.
        if let Ok(e) = self.evaluate(typed, &Task::SimplifyWord)
            && !has_i(&e)
            && simplest::has_name(&e)
        {
            return Some(rows::ordered(e));
        }
        let p = read(new)?;
        let p = as_waves(&p, false).unwrap_or(p);
        let fraction = |p: &Row| {
            let f = rows::inside(p)?.open()?;
            rows::div(&f.n, &f.d)
        };
        let mut all = vec![Some(p.clone()), fraction(&p)];
        if let Ok(e) = self.evaluate(new, &Task::SimplifyWord) {
            all.push(read(&e).map(|p| as_waves(&p, false).unwrap_or(p)));
        }
        let opened = all[1].clone();
        all.push(opened.as_ref().and_then(square));
        all.push(opened.as_ref().and_then(turning));
        let shown = all.into_iter().flatten().filter_map(|p| writer(false).show(&p, false));
        shown.min_by_key(length)
    }
}
