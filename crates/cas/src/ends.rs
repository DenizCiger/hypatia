//! Integrals FriCAS gives in a form nobody can read, or not at all (recordings, set 32): `√(4 − x²)`,
//! `1/√(4 − x²)`, `1/(2 + cos(x))`, `tan(x)` and `sin(x)/(2 + cos(x))`, also with a polynomial or a wave beside
//! them. The antiderivative is written down product by product, as Mathcad has it, and taken at the ends.

use crate::field::{self, BRACKET, Frac, Kernel, Mono, by, turned};
use crate::plain::{Rat, rat, sortable};
use crate::poles::{self, Condition};
use crate::rows::{self, Row};
use crate::{Fricas, Task};
use hypatia_model::{Expr, Ident, Op};
use std::f64::consts::PI;

/// One product of the function, without the number and the names in front.
enum Kind {
    /// `x^n`, with a `√x` beside it if the second is 1.
    Power(i32, i32),
    /// `sin`, `cos`, `exp` of `k·x`
    Wave(&'static str, Row),
    /// `√(a − b²·x²)`
    Root(Row, i128),
    /// `x²·√(a − b²·x²)`, or `x²/√(a − b²·x²)` if the last is true
    Square(Row, i128, bool),
    /// `√(x² + a)`, or 1 over it if the last is true
    Above(Row, bool),
    /// `x·√q` for a square `q`, or `x/√q` if the last is true; the number is the one of `x²` in it.
    Side(Row, Rat, bool),
    /// `1/√(a − b²·x²)`
    Under(Row, i128),
    /// `1/(p + q·cos(k·x))`, or with a sine if the last is true.
    Turn(i128, i128, Rat, bool),
    /// `tan(k·x + b)`, or `cot`
    Tan(&'static str, Rat, Row),
    /// The derivative of `ln` of this, which is above 0. The two logarithms stay apart if the last is true.
    Log(Row, bool),
    /// `1/cosh(k·x)²`
    Bell(Row),
}

/// The word over the arrow behind `assume`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Plain,
    Simplify,
    Expand,
}

/// Where the value is taken: a pole of the antiderivative at a limit is approached from inside.
#[derive(Clone, Copy)]
struct End<'a> {
    at: &'a Row,
    upper: bool,
    /// Both limits are numbers: the jumps between them are known.
    numbers: bool,
    /// The root in front of a bracket: `√3·(2·cos(x) + 1)/(3·sin(x))`.
    apart: bool,
}

/// An integral with what its value is.
pub(crate) struct Found {
    pub value: Expr,
    /// The integral alone and its value, if something stood beside it.
    pub integral: Expr,
    pub alone: Expr,
    /// The value product by product, if `float` has a form of its own for it.
    sum: Option<Row>,
    /// Where the antiderivative ends to hold: the zeros of these formulas.
    pub edges: Vec<Expr>,
}

const ONE: Rat = (1, 1);

fn pi(r: Rat) -> Row {
    match r {
        (0, _) => Row::new(),
        r => Row::from([(Mono::from([(Kernel::Name("π".into()), 1)]), r)]),
    }
}

fn is_number(u: &Row) -> bool {
    u.keys().flat_map(|m| m.keys()).all(|k| !names(k))
}

fn names(k: &Kernel) -> bool {
    match k {
        Kernel::Name(n) => n != "π",
        Kernel::Surd(q) => q.has(&names),
        Kernel::Fun(_, a) => a.iter().any(|a| a.has(&names)),
        _ => false,
    }
}

fn value(u: &Row) -> Option<f64> {
    if u.is_empty() {
        return Some(0.0);
    }
    poles::number(&rows::plain_row(u)?, &vec![]).filter(|x| x.is_finite())
}

/// `x` as a part of `π`.
fn part_of_pi(x: f64) -> Option<Rat> {
    [1, 2, 3, 4, 5, 6, 8, 10, 12].into_iter().find_map(|d| {
        let n = (x / PI * f64::from(d)).round();
        ((x / PI * f64::from(d) - n).abs() < 1e-11).then(|| rat(n as i128, d.into()))?
    })
}

/// `n` as `c²·d`.
fn square_out(n: i128) -> (i128, i128) {
    let (mut c, mut d) = (1, n);
    let mut p = 2;
    while p * p <= d {
        while d % (p * p) == 0 {
            d /= p * p;
            c *= p;
        }
        p += 1;
    }
    (c, d)
}

fn root_of(n: i128) -> Option<i128> {
    let (c, d) = square_out(n);
    (d == 1 && n > 0).then_some(c)
}

/// `atan(q)`, known parts of `π` worked out.
fn atan(q: &Row) -> Option<Row> {
    if is_number(q)
        && let Some(r) = part_of_pi(value(q)?.atan())
    {
        return Some(pi(r));
    }
    rows::function("atan", q)
}

fn ln(g: &Row) -> Option<Row> {
    let power = |k: &Kernel| matches!(k, Kernel::Fun("exp", _));
    if g.keys().flat_map(|m| m.keys()).any(power) {
        return rows::function("ln", g);
    }
    // `ln(2/(e^a + 1))`
    rows::function("ln", g).or_else(|| rows::call("ln", std::slice::from_ref(g)))
}

/// `k·x + b`: `(k, b)`
fn line(a: &Frac, v: &Ident) -> Option<(Row, Row)> {
    let c = a.coefficients(v).filter(|c| c.len() == 2)?;
    Some((rows::outside(&c[1])?, rows::outside(&c[0])?))
}

/// `(a, b, k)` of `(a − b²·x²)/k²`.
fn under_root(q: &Frac, v: &Ident) -> Option<(Row, i128, Row)> {
    let c = q.coefficients(v).filter(|c| c.len() == 3 && c[1].is_zero())?;
    let (a, c) = (rows::outside(&c[0])?, rows::outside(&c[2])?);
    let (m, r) = c.iter().next().filter(|_| c.len() == 1)?;
    // `1 − x²/a²` is `(a² − x²)/a²`.
    let mut k = Mono::new();
    for (name, e) in m {
        (matches!(name, Kernel::Name(_)) && *e < 0 && e % 2 == 0).then_some(())?;
        k.insert(name.clone(), -e / 2);
    }
    let k = Row::from([(k, (root_of(r.1)?, 1))]);
    let a = field::mul(&a, &rows::power(&k, 2)?)?;
    // `4`, `r²`
    let fits = a.len() == 1
        && a.iter().all(|(m, r)| {
            r.0 > 0 && r.1 == 1 && m.iter().all(|(k, e)| matches!(k, Kernel::Name(_)) && *e == 2)
        });
    Some((a, root_of(-r.0).filter(|_| fits)?, k))
}

/// `(q, a, c)` of `q = a + c·x²`.
fn square_under_root(f: &Frac, v: &Ident) -> Option<(Row, Row, Rat)> {
    let c = f.coefficients(v).filter(|c| c.len() == 3 && c[1].is_zero())?;
    Some((rows::outside(f)?, rows::outside(&c[0])?, c[2].as_number()?))
}

/// `(f, k, p, q)` of `p + q·cos(k·x)`.
fn wave_and_number(p: &Row, v: &Ident) -> Option<(&'static str, Row, Rat, Rat)> {
    let mut out = None;
    let mut flat = (0, 1);
    for (m, r) in p {
        match m.iter().next() {
            None => flat = *r,
            Some((Kernel::Fun(f @ ("sin" | "cos" | "exp"), a), 1)) if m.len() == 1 => {
                let (k, b) = line(&a[0], v)?;
                if !b.is_empty() || out.replace((*f, k, *r)).is_some() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let (f, k, q) = out?;
    Some((f, k, flat, q))
}

/// The product as a number or names in front and one of the known functions.
fn kind(m: &Mono, r: Rat, v: &Ident) -> Option<Vec<(Row, Kind)>> {
    let x = Kernel::Name(sortable(v));
    let has = |k: &Kernel| *k == x || Frac::kernel(k.clone()).has(&|k| *k == x);
    let (with, front): (Mono, Mono) =
        m.iter().map(|(k, e)| (k.clone(), *e)).partition(|(k, _)| has(k));
    let front = Row::from([(front, r)]);
    let with: Vec<(Kernel, i32)> = with.into_iter().collect();
    let half = |k: &Kernel| match k {
        Kernel::Surd(q) => *q.as_ref() == Frac::kernel(x.clone()),
        _ => false,
    };
    let bracket = |k: &Kernel| match k {
        Kernel::Fun(BRACKET, a) => rows::outside(&a[0]),
        _ => None,
    };
    // `1/(p + q·cos(k·x))` with the number in front of it
    let turn = |k: &Kernel, front: &Row| {
        let (f @ ("sin" | "cos"), k, p, q) = wave_and_number(&bracket(k)?, v)? else {
            return None;
        };
        let k = rows::as_number(&k)?;
        let whole = |r: Rat| (r.1 == 1).then_some(r.0);
        let (p, q) = (whole(p)?, whole(q)?);
        if p.abs() <= q.abs() || q == 0 || k.0 <= 0 {
            return None;
        }
        let sign = p.signum();
        Some((
            f,
            q * sign,
            (field::scale(front, (sign, 1))?, Kind::Turn(p * sign, q * sign, k, f == "sin")),
        ))
    };
    Some(vec![match with.as_slice() {
        [] => (front, Kind::Power(0, 0)),
        [(k, e)] if *k == x && *e > 0 => (front, Kind::Power(*e, 0)),
        [(k, e @ (1 | -1))] if half(k) => (front, Kind::Power((e - 1) / 2, 1)),
        [(k, n), (s, 1)] | [(s, 1), (k, n)] if *k == x && *n > 0 && half(s) => {
            (front, Kind::Power(*n, 1))
        }
        [(Kernel::Fun(f @ ("sin" | "cos" | "exp"), a), 1)] => {
            let (k, b) = line(&a[0], v)?;
            if !b.is_empty() {
                return None;
            }
            (front, Kind::Wave(f, k))
        }
        [(Kernel::Fun("cosh", a), -2)] => {
            let (k, b) = line(&a[0], v)?;
            (b.is_empty()).then_some((front, Kind::Bell(k)))?
        }
        [(Kernel::Fun(f @ ("tan" | "cot"), a), 1)] => {
            let (k, b) = line(&a[0], v)?;
            let k = rows::as_number(&k).filter(|k| k.0 > 0 && is_number(&b))?;
            (front, Kind::Tan(f, k, b))
        }
        [(Kernel::Surd(q), e @ (1 | -1))] => match under_root(q, v) {
            Some((a, b, k)) if *e == 1 => (rows::div(&front, &k)?, Kind::Root(a, b)),
            Some((a, b, k)) => (rows::mul(&front, &k)?, Kind::Under(a, b)),
            None => {
                let (_, a, (1, 1)) = square_under_root(q, v)? else { return None };
                let fits = a.len() == 1
                    && a.iter().all(|(m, r)| {
                        r.1 == 1 && m.iter().all(|(k, e)| matches!(k, Kernel::Name(_)) && *e == 2)
                    });
                (front, fits.then_some(Kind::Above(a, *e == -1))?)
            }
        },
        [(k, 1), (Kernel::Surd(q), e @ (1 | -1))] | [(Kernel::Surd(q), e @ (1 | -1)), (k, 1)]
            if *k == x =>
        {
            let (q, _, c) = square_under_root(q, v)?;
            (front, Kind::Side(q, c, *e == -1))
        }
        [(k, 2), (Kernel::Surd(q), e @ (1 | -1))] | [(Kernel::Surd(q), e @ (1 | -1)), (k, 2)]
            if *k == x =>
        {
            let (a, b, k) = under_root(q, v)?;
            let front = if *e == 1 { rows::div(&front, &k)? } else { rows::mul(&front, &k)? };
            (front, Kind::Square(a, b, *e == -1))
        }
        [(k, -1)] if turn(k, &front).is_some() => turn(k, &front)?.2,
        // `1/(p + q·e^(k·x))` is `1/p` without `q·e^(k·x)/(p + q·e^(k·x))/p`.
        [(k, -1)] => {
            let below = bracket(k)?;
            let ("exp", k, p, q) = wave_and_number(&below, v)? else { return None };
            if p.0 <= 0 || q.0 <= 0 {
                return None;
            }
            let front = field::scale(&front, turned(p)?)?;
            return Some(vec![
                (front.clone(), Kind::Power(0, 0)),
                (field::negated(&rows::div(&front, &k)?), Kind::Log(below, false)),
            ]);
        }
        // `cos(x)/(2 + cos(x))` is `1 − 2/(2 + cos(x))`.
        [(Kernel::Fun(g @ ("sin" | "cos"), a), 1), (k, -1)]
        | [(k, -1), (Kernel::Fun(g @ ("sin" | "cos"), a), 1)]
            if turn(k, &front).is_some_and(|(f, ..)| f == *g) =>
        {
            let (_, q, (front, one)) = turn(k, &front)?;
            let Kind::Turn(p, _, speed, _) = &one else { return None };
            let (k, b) = line(&a[0], v)?;
            if rows::as_number(&k) != Some(*speed) || !b.is_empty() {
                return None;
            }
            return Some(vec![
                (field::scale(&front, rat(1, q)?)?, Kind::Power(0, 0)),
                (field::scale(&front, rat(-p, q)?)?, one),
            ]);
        }
        [(Kernel::Fun(g, a), 1), (k, -1)] | [(k, -1), (Kernel::Fun(g, a), 1)]
            if bracket(k).is_some() =>
        {
            let below = bracket(k)?;
            let (f, k, p, q) = wave_and_number(&below, v)?;
            let (k2, b) = line(&a[0], v)?;
            let sign = match (*g, f) {
                ("sin", "cos") => -1,
                ("cos", "sin") | ("exp", "exp") => 1,
                _ => return None,
            };
            if k != k2 || !b.is_empty() || p.0 <= 0 || q.0 <= 0 {
                return None;
            }
            let always = f == "exp" || p.0 * q.1 > q.0 * p.1 && rows::as_number(&k) == Some(ONE);
            let slope = rows::scaled(&k, (q.0 * sign, q.1))?;
            (rows::div(&front, &slope)?, Kind::Log(below, !always))
        }
        // `cos(x)/sin(x)`, `sinh(x)/cosh(x)`
        [(Kernel::Fun(g, a), 1), (Kernel::Fun(f, b), -1)]
        | [(Kernel::Fun(f, b), -1), (Kernel::Fun(g, a), 1)]
            if a == b && matches!((*g, *f), ("cos", "sin") | ("sin", "cos") | ("sinh", "cosh")) =>
        {
            let (k, _) = line(&a[0], v)?;
            let k = if *f == "cos" { field::negated(&k) } else { k };
            (rows::div(&front, &k)?, Kind::Log(rows::kernel(Kernel::Fun(f, b.clone())), true))
        }
        [(Kernel::Fun("tanh", a), 1)] => {
            let (k, _) = line(&a[0], v)?;
            (rows::div(&front, &k)?, Kind::Log(rows::kernel(Kernel::Fun("cosh", a.clone())), true))
        }
        _ => return None,
    }])
}

/// `p` with `u` for the name `v`.
fn put(p: &Row, v: &Ident, u: &Row) -> Option<Row> {
    let id = Expr::Id { name: v.clone(), label: None, contextual: false };
    let at = field::paren(shown_plain(u)?);
    rows::read(&crate::simplest::put_in(&rows::plain_row(p)?, &[(id, at)]))
}

fn shown_plain(u: &Row) -> Option<Expr> {
    if u.is_empty() { Some(Expr::real("0")) } else { rows::plain_row(u) }
}

impl Kind {
    /// Whether FriCAS does not do it well by itself.
    fn special(&self) -> bool {
        !matches!(self, Kind::Power(_, 0) | Kind::Wave(..))
    }

    /// The antiderivative at `end`.
    fn at(&self, end: End, v: &Ident, known: &[Condition]) -> Option<Row> {
        let u = end.at;
        Some(match self {
            Kind::Power(n, half) => {
                let e = field::plus((i128::from(*n) + 1, 1), (i128::from(*half), 2))?;
                let mut p = rows::power(u, n + 1)?;
                if *half == 1 {
                    if u.is_empty() {
                        return Some(Row::new());
                    }
                    p = rows::mul(&p, &rows::root(u)?)?;
                }
                rows::scaled(&p, turned(e)?)?
            }
            Kind::Wave(f, k) => {
                let a = rows::mul(k, u)?;
                let (g, sign) = match *f {
                    "sin" => (rows::function("cos", &a)?, -1),
                    "cos" => (rows::function("sin", &a)?, 1),
                    _ => (rows::exponential(&a)?, 1),
                };
                rows::scaled(&rows::div(&g, k)?, (sign, 1))?
            }
            Kind::Bell(k) => rows::div(&rows::function("tanh", &rows::mul(k, u)?)?, k)?,
            Kind::Root(a, b) | Kind::Square(a, b, _) => {
                let bu = rows::scaled(u, (*b, 1))?;
                let left = rows::sub(a, &rows::power(&bu, 2)?)?;
                if value(&left).is_some_and(|x| x < 0.0) {
                    return None;
                }
                let (turn, side) = if left.is_empty() {
                    (pi((sign_of(&bu)?, 2)), Row::new())
                } else {
                    let s = rows::root(&left)?;
                    let turn = angle(&bu, a, || match rows::as_number(&left) {
                        Some(l) => field::scale(&rows::mul(&bu, &s)?, turned(l)?),
                        None => rows::div(&bu, &s),
                    });
                    (turn?, rows::mul(&bu, &s)?)
                };
                match self {
                    Kind::Square(_, _, true) => {
                        let sum = rows::sub(&field::mul(a, &turn)?, &side)?;
                        field::scale(&sum, rat(1, 2 * b * b * b)?)?
                    }
                    Kind::Square(..) => {
                        // `a − 2·b²·u²`
                        let more = field::scale(&rows::power(&bu, 2)?, (2, 1))?;
                        let side = field::mul(&rows::sub(a, &more)?, &side)?;
                        let turn = field::mul(&rows::power(a, 2)?, &turn)?;
                        field::scale(&rows::sub(&turn, &side)?, rat(1, 8 * b * b * b)?)?
                    }
                    _ => {
                        let sum = field::add(&field::mul(a, &turn)?, &side)?;
                        field::scale(&sum, rat(1, 2 * b)?)?
                    }
                }
            }
            Kind::Under(a, b) => {
                let bu = rows::scaled(u, (*b, 1))?;
                let left = rows::sub(a, &rows::power(&bu, 2)?)?;
                if value(&left).is_some_and(|x| x < 0.0) {
                    return None;
                }
                let whole = rows::as_number(a).and_then(|a| root_of(a.0));
                let out = match whole {
                    Some(k) => {
                        if left.is_empty() {
                            pi((sign_of(&bu)?, 2))
                        } else if u.is_empty() {
                            Row::new()
                        } else if let Some(r) = nice_angle(&bu, a) {
                            pi(r)
                        } else {
                            let top = rows::sub(&rows::root(&left)?, &rows::number((k, 1)))?;
                            rows::scaled(&atan(&rows::div(&top, &bu)?)?, (-2, 1))?
                        }
                    }
                    None => {
                        if left.is_empty() {
                            Row::new()
                        } else if u.is_empty() {
                            pi((if end.upper { 1 } else { -1 }, 2))
                        } else if let Some(r) = nice_angle(&bu, a) {
                            pi(field::plus(r, (if r.0 > 0 { -1 } else { 1 }, 2))?)
                        } else {
                            let q = rows::div(&rows::root(&left)?, &bu)?;
                            rows::scaled(&atan(&q)?, (-1, 1))?
                        }
                    }
                };
                rows::scaled(&out, rat(1, *b)?)?
            }
            Kind::Above(a, under) => {
                let s = rows::root(&field::add(&rows::power(u, 2)?, a)?)?;
                if *under {
                    return Some(field::negated(&ln(&rows::sub(&s, u)?)?));
                }
                let log = field::mul(a, &ln(&field::add(&s, u)?)?)?;
                field::scale(&field::add(&log, &field::mul(u, &s)?)?, (1, 2))?
            }
            Kind::Side(q, c, under) => {
                let q = put(q, v, u)?;
                let s = rows::root(&q)?;
                if *under {
                    field::scale(&s, turned(*c)?)?
                } else {
                    field::scale(&field::mul(&q, &s)?, turned(by(*c, (3, 1))?)?)?
                }
            }
            Kind::Turn(p, q, k, sine) => turn_at((*p, *q, *k, *sine), end)?,
            Kind::Tan(f, k, b) => {
                let a = rows::add(&rows::scaled(u, *k)?, b)?;
                let sign = if *f == "tan" { 1 } else { -1 };
                let double = !b.is_empty() || *k == (1, 2) || k.1 == 1 && k.0 % 2 == 0;
                let wave = if *f == "tan" { "cos" } else { "sin" };
                let all = if positive_there(u, &a, wave, known) {
                    rows::scaled(&ln(&rows::function(wave, &a)?)?, (2, 1))?
                } else if double {
                    let c = rows::scaled(
                        &rows::function("cos", &rows::scaled(&a, (2, 1))?)?,
                        (sign, 1),
                    )?;
                    let sum = rows::add(&c, &rows::number(ONE))?;
                    if is_number(u) {
                        let half = ln(&rows::scaled(&sum, (1, 2))?)?;
                        rows::add(&half, &ln(&rows::number((2, 1)))?)?
                    } else {
                        ln(&sum)?
                    }
                } else {
                    ln(&rows::power(&rows::function(wave, &a)?, 2)?)?
                };
                rows::scaled(&all, rat(-sign * k.1, 2 * k.0)?)?
            }
            Kind::Log(g, _) => ln(&put(g, v, u)?)?,
        })
    }
}

/// Whether `u` is above 0: names stand for lengths here.
fn sign_of(u: &Row) -> Option<i128> {
    match value(u) {
        Some(x) => Some(if x < 0.0 { -1 } else { 1 }),
        None => Some(if u.values().all(|r| r.0 < 0) { -1 } else { 1 }),
    }
}

/// `asin(u/√a)` if it is a known part of `π`.
fn nice_angle(u: &Row, a: &Row) -> Option<Rat> {
    let ratio = if is_number(u) && is_number(a) {
        value(u)? / value(a)?.sqrt()
    } else {
        // `r/2` of `r`
        let square = rows::div(&rows::power(u, 2)?, a)?;
        let r = rows::as_number(&square)?;
        (r.0 as f64 / r.1 as f64).sqrt() * sign_of(u)? as f64
    };
    (ratio.abs() <= 1.0).then(|| part_of_pi(ratio.asin()))?
}

fn angle(u: &Row, a: &Row, q: impl FnOnce() -> Option<Row>) -> Option<Row> {
    match nice_angle(u, a) {
        Some(r) => Some(pi(r)),
        None => rows::function("atan", &q()?),
    }
}

/// Whether `assume` says of the only name in `u` from where to where it is, and the wave has no minus there.
fn positive_there(u: &Row, a: &Row, wave: &str, known: &[Condition]) -> bool {
    let below = |op: Op| matches!(op, Op::Less | Op::LessOrEqual);
    let above = |op: Op| matches!(op, Op::Greater | Op::GreaterOrEqual);
    let mut all = u.keys().flat_map(|m| m.keys()).filter(|k| names(k));
    let (Some(Kernel::Name(n)), None) = (all.next(), all.next()) else { return false };
    let limit = |fits: &dyn Fn(Op) -> bool| {
        known
            .iter()
            .find(|(name, op, _)| sortable(name) == *n && fits(*op))
            .and_then(|(name, _, e)| Some((name.clone(), poles::number(e, &vec![])?)))
    };
    let (Some((name, lo)), Some((_, hi))) = (limit(&above), limit(&below)) else { return false };
    let Some(e) = rows::plain_row(a) else { return false };
    (0..=20).all(|i| {
        let x = lo + (hi - lo) * f64::from(i) / 20.0;
        let Some(x) = poles::number(&e, &vec![(name.clone(), x)]) else { return false };
        (if wave == "cos" { x.cos() } else { x.sin() }) > -1e-9
    })
}

/// The antiderivative of `1/(p + q·cos(k·x))`.
fn turn_at((p, q, k, sine): (i128, i128, Rat, bool), end: End) -> Option<Row> {
    let (u, apart) = (end.at, end.apart);
    let slower = |d: i128| rat(k.1, d.checked_mul(k.0)?);
    let (c, d) = square_out(p * p - q * q);
    // `1/√(p² − q²)`
    let root = if d == 1 { rows::number(ONE) } else { rows::kernel(Kernel::Root(d)) };
    let front = rows::scaled(&root, slower(if sine { c * d } else { -c * d })?)?;
    let a = rows::scaled(u, k)?;
    let mut jumps = 0;
    if is_number(u) {
        let turns = value(&a)? / PI + if sine { 0.5 } else { 0.0 };
        let whole = turns.round();
        let at_jump = (turns - whole).abs() < 1e-11;
        if end.numbers {
            // A limit at a jump counts as seen from the right, wherever it is.
            jumps = if at_jump { whole } else { turns.floor() } as i128;
        }
        if at_jump {
            // Before a jump the value is `π/2`, behind it `−π/2`, in units of `1/√(p² − q²)`.
            let half = if end.upper && !end.numbers { 1 } else { -1 };
            let all = pi(field::plus((half, 2), (jumps, 1))?);
            return rows::scaled(&rows::mul(&root, &all)?, slower(c * d)?);
        }
    }
    let (main, other) = if sine { ("sin", "cos") } else { ("cos", "sin") };
    let g = field::gcd_of(field::gcd_of(p, q), c * d);
    // `cos(2·x)` is `2·cos(x)² − 1` there.
    let wave = if k == (2, 1) && !sine && !apart {
        let square = rows::power(&rows::function("cos", u)?, 2)?;
        rows::sub(&rows::scaled(&square, (2, 1))?, &rows::number(ONE))?
    } else {
        rows::function(main, &a)?
    };
    let sum = field::add(&field::scale(&wave, (p / g, 1))?, &rows::number((q / g, 1)))?;
    let below = rows::scaled(&rows::function(other, &a)?, (c * d / g, 1))?;
    let q = if apart {
        rows::mul(&root, &rows::div(&sum, &below)?)?
    } else {
        rows::div(&field::mul(&sum, &root)?, &below)?
    };
    // `atan((√3 − 2·√3·sin(a))/…)` turned round
    let minus = largest_is_minus(&sum);
    let angle = atan(&if minus { rows::scaled(&q, (-1, 1))? } else { q })?;
    let out = rows::mul(&front, &rows::scaled(&angle, (if minus { -1 } else { 1 }, 1))?)?;
    let more = rows::scaled(&rows::mul(&root, &pi((jumps, 1)))?, slower(c * d)?)?;
    rows::add(&out, &more)
}

fn largest_is_minus(p: &Row) -> bool {
    p.iter().any(|(m, r)| r.0 < 0 && m.keys().any(names))
}

/// `1/(p + q·cos(k·x))` from 0 to a number before the first jump: `√3·atan(√3·sin(1)/(2·cos(1) + 1))/3`
fn turn_from_0((p, q, k): (i128, i128, Rat), hi: &Row) -> Option<Row> {
    let a = rows::scaled(hi, k)?;
    let x = value(&a)?;
    let (c, d) = square_out(p * p - q * q);
    if x <= 0.0 || p as f64 * x.cos() + q as f64 <= 1e-9 || x > PI {
        return None;
    }
    let root = if d == 1 { rows::number(ONE) } else { rows::kernel(Kernel::Root(d)) };
    let above = rows::scaled(&rows::mul(&root, &rows::function("sin", &a)?)?, (c, 1))?;
    let cos = rows::scaled(&rows::function("cos", &a)?, (p, 1))?;
    let below = field::add(&cos, &rows::number((q, 1)))?;
    let angle = atan(&rows::div(&above, &below)?)?;
    rows::scaled(&rows::mul(&root, &angle)?, rat(k.1, c * d * k.0)?)
}

/// `n·v` over one line with the number `n`, or each product by itself.
fn shown(v: &Row, joined: bool) -> Option<Expr> {
    if v.is_empty() {
        return Some(Expr::real("0"));
    }
    let d = v.values().try_fold(1i128, |d, r| (d / field::gcd_of(d, r.1)).checked_mul(r.1))?;
    // What has a name in it comes before `atan(1)`.
    let sum = |v: &Row, nested: bool| {
        let named = |m: &Mono| m.keys().any(names);
        let (a, b): (Row, Row) =
            v.iter().map(|(m, r)| (m.clone(), *r)).partition(|(m, _)| named(m));
        // `atan(b) + ((b·√(1 − b²) − a·√(1 − a²)) − atan(a))`
        let turns: Vec<(&Mono, &Rat)> = v
            .iter()
            .filter(|(m, _)| m.keys().any(|k| matches!(k, Kernel::Fun("atan", _))))
            .collect();
        if let [one, two] = turns.as_slice()
            && (one.1.0 < 0) != (two.1.0 < 0)
            && v.len() > 2
            && b.is_empty()
        {
            let (plus, less) = if one.1.0 > 0 { (one, two) } else { (two, one) };
            let rest: Row =
                v.iter().filter(|t| t != plus && t != less).map(|(m, r)| (m.clone(), *r)).collect();
            let one = |(m, r): &(&Mono, &Rat)| {
                rows::typed_row(&Row::from([((*m).clone(), (r.0.abs(), r.1))]), true)
            };
            let rest = Expr::apply(Op::Minus, [rows::typed_rest(&rest)?, one(less)?]);
            return Some(Expr::apply(Op::Plus, [one(plus)?, field::paren(rest)]));
        }
        // `ln((cos(4) + 1)/2)` too, but not `ln(2)`
        let has = |wanted: &dyn Fn(&Kernel) -> bool| {
            b.keys().flat_map(|m| m.keys()).any(|k| Frac::kernel(k.clone()).has(wanted))
        };
        let atan = has(&|k| matches!(k, Kernel::Fun("atan", _)));
        let ln = has(&|k| match k {
            Kernel::Fun("ln", a) => a[0].has(&|k| matches!(k, Kernel::Fun("sin" | "cos", _))),
            _ => false,
        });
        if a.is_empty() || !(atan || ln && a.len() == 1) {
            return rows::typed_row(v, nested);
        }
        let minus = b.values().all(|r| r.0 < 0);
        let b = rows::typed_row(&if minus { field::negated(&b) } else { b }, true)?;
        let b = if minus && matches!(b, Expr::Apply { op: Op::Plus | Op::Minus, .. }) {
            field::paren(b)
        } else {
            b
        };
        Some(Expr::apply(if minus { Op::Minus } else { Op::Plus }, [rows::typed_row(&a, true)?, b]))
    };
    if !joined || d == 1 {
        return sum(v, false);
    }
    let above = sum(&field::scale(v, (d, 1))?, true)?;
    Some(Expr::apply(Op::Div, [above, Expr::real(d.to_string())]))
}

/// The function of the integral, product by product.
fn read(f: &Expr, v: &Ident) -> Option<Vec<(Row, Kind)>> {
    if crate::input::has_decimal(f) {
        return None;
    }
    let x = Kernel::Name(sortable(v));
    let row = rows::read(f)?;
    let mut all = vec![];
    for (m, r) in &row {
        for (front, one) in kind(m, *r, v)? {
            if front
                .keys()
                .flat_map(|m| m.keys())
                .any(|k| Frac::kernel(k.clone()).has(&|k| *k == x))
            {
                return None;
            }
            all.push((front, one));
        }
    }
    Some(all)
}

/// The integral `e`, or a sum with one, in Mathcad's form.
pub(crate) fn integral(e: &Expr, known: Option<&[Condition]>, way: Way) -> Option<Found> {
    let (integral, beside) = match e {
        Expr::Apply { op: op @ (Op::Plus | Op::Minus), args } if args.len() == 2 => {
            let rest = rows::read(&args[1])?;
            (&args[0], if *op == Op::Plus { rest } else { field::negated(&rest) })
        }
        e => (e, Row::new()),
    };
    let Expr::Apply { op: Op::Integral, args } = integral else { return None };
    let [lo, hi, f, Expr::Id { name: v, .. }] = args.as_slice() else { return None };
    let all = read(f, v)?;
    if !all.iter().any(|(_, k)| k.special()) {
        return None;
    }
    let found = |value: Expr, alone: Option<Expr>| {
        let alone = alone.unwrap_or_else(|| value.clone());
        Some(Found { value, integral: integral.clone(), alone, sum: None, edges: edges(&all, v) })
    };
    let conditions = known.unwrap_or_default();
    let open = [lo, hi].iter().all(|e| **e == Expr::Placeholder);
    if open {
        return found(
            indefinite(&all, v).filter(|_| beside.is_empty() && way == Way::Plain)?,
            None,
        );
    }
    let (lo, hi) = (rows::read(lo)?, rows::read(hi)?);
    if [&lo, &hi].iter().any(|u| {
        u.keys().flat_map(|m| m.keys()).any(|k| matches!(k, Kernel::Name(n) if *n == sortable(v)))
    }) {
        return None;
    }
    let numbers = is_number(&lo) && is_number(&hi);
    if numbers
        && all.iter().all(|(_, k)| {
            matches!(
                k,
                Kind::Tan(..) | Kind::Log(..) | Kind::Power(..) | Kind::Wave(..) | Kind::Bell(_)
            )
        })
    {
        return None;
    }
    let mirrored = lo == field::negated(&hi) && !is_number(&hi);
    let turn = |k: &Kind| matches!(k, Kind::Turn(..));
    let apart = way == Way::Simplify && all.len() == 1 && turn(&all[0].1);
    let mut sum = Row::new();
    for (front, one) in &all {
        if let Kind::Log(g, false) = one {
            let part = quotient(front, g, v, (&lo, &hi), known.is_some())?;
            sum = field::add(&sum, &part)?;
            continue;
        }
        let ends = |lo: &Row, hi: &Row| -> Option<Row> {
            let b = one.at(End { at: hi, upper: true, numbers, apart }, v, conditions)?;
            let a = one.at(End { at: lo, upper: false, numbers, apart }, v, conditions)?;
            rows::sub(&b, &a)
        };
        let part = match one {
            Kind::Turn(_, _, _, false) if mirrored => {
                rows::scaled(&ends(&Row::new(), &hi)?, (2, 1))?
            }
            Kind::Turn(p, q, k, false) if numbers && lo.is_empty() => {
                turn_from_0((*p, *q, *k), &hi).or_else(|| ends(&lo, &hi))?
            }
            Kind::Above(a, under) if !lo.is_empty() || *under => {
                above(a, *under, (&lo, &hi)).or_else(|| ends(&lo, &hi))?
            }
            _ => ends(&lo, &hi)?,
        };
        // Products of a number and a sum are written out.
        sum = field::add(&sum, &field::reduced(&field::mul(front, &part)?)?)?;
    }
    let has = |wanted: &dyn Fn(&Kind) -> bool| all.iter().any(|(_, k)| wanted(k));
    let tan = has(&|k| matches!(k, Kind::Tan(..)));
    let doubled = has(
        &|k| matches!(k, Kind::Tan(_, k, b) if !b.is_empty() || *k == (1, 2) || k.1 == 1 && k.0 % 2 == 0),
    );
    let root = has(&|k| matches!(k, Kind::Root(..) | Kind::Square(..)));
    let several = all.len() > 1;
    let write = |sum: &Row| {
        if apart && let Some(e) = with_root_in_front(sum) {
            return Some(e);
        }
        let mut below = sum.values().map(|r| r.1);
        let same = below.next().is_some_and(|d| below.all(|e| e == d));
        let joined = if numbers {
            same && has(&|k| matches!(k, Kind::Above(..)))
        } else if way == Way::Expand && root {
            false
        } else if tan {
            !(doubled && several) && (way == Way::Plain || !several)
        } else {
            has(&turn) || root || same
        };
        let e = shown(sum, joined)?;
        Some(if way == Way::Expand { angles_apart(e) } else { e })
    };
    let alone = if beside.is_empty() { None } else { Some(write(&sum)?) };
    let sum = field::add(&beside, &sum)?;
    let own =
        has(&|k| matches!(k, Kind::Root(..) | Kind::Square(..) | Kind::Under(..) | Kind::Turn(..)));
    let found = found(write(&sum)?, alone)?;
    Some(Found { sum: (own && !numbers).then_some(sum), ..found })
}

/// `√(x² + a)` from `lo` to `hi` with one logarithm: `ln((√2 − 1)/(√(a² + 1) − a))`
fn above(a: &Row, under: bool, (lo, hi): (&Row, &Row)) -> Option<Row> {
    let root = |u: &Row| rows::root(&field::add(&rows::power(u, 2)?, a)?);
    let (s, t) = (root(lo)?, root(hi)?);
    if under && a.values().any(|r| r.0 < 0) {
        return ln(&rows::div(&field::add(&t, hi)?, &field::add(&s, lo)?)?);
    }
    if under {
        let (one, two) = (rows::sub(&s, lo)?, rows::sub(&t, hi)?);
        if let Some(r) = rows::as_number(&one).filter(|r| *r == ONE || is_number(&two)) {
            return Some(field::negated(&ln(&field::scale(&two, turned(r)?)?)?));
        }
        return ln(&rows::div(&one, &two)?);
    }
    if rows::as_number(a)? != ONE {
        return None;
    }
    let (one, two) = (field::add(&s, lo)?, field::add(&t, hi)?);
    let log = field::negated(&ln(&rows::div(&one, &two)?)?);
    let side = rows::sub(&field::mul(hi, &t)?, &field::mul(lo, &s)?)?;
    field::scale(&field::add(&log, &side)?, (1, 2))
}

/// `−(√3·(2·atan(√3·(2·cos(a) + 1)/(3·sin(a))) − π))/6`
fn with_root_in_front(sum: &Row) -> Option<Expr> {
    let root = sum.keys().next()?.keys().find(|k| matches!(k, Kernel::Root(_)))?.clone();
    let d = sum.values().try_fold(1i128, |d, r| (d / field::gcd_of(d, r.1)).checked_mul(r.1))?;
    let mut inner = Row::new();
    for (m, r) in sum {
        let mut m = m.clone();
        (m.remove(&root)? == 1).then_some(())?;
        inner.insert(m, by(*r, (d, 1))?);
    }
    let turn = |m: &Mono| m.keys().any(|k| matches!(k, Kernel::Fun("atan", _)));
    let minus = inner.iter().any(|(m, r)| turn(m) && r.0 < 0);
    let inner = if minus { field::negated(&inner) } else { inner };
    let all = Expr::apply(
        Op::Mult,
        [rows::typed_row(&rows::kernel(root), true)?, field::paren(rows::typed_row(&inner, true)?)],
    );
    let all = if minus { field::minus(field::paren(all)) } else { all };
    Some(Expr::apply(Op::Div, [all, Expr::real(d.to_string())]))
}

/// `atan((√(1 − a²) − 1)/a)` as `atan(√(1 − a²)/a − 1/a)`, for `expand`
fn angles_apart(e: Expr) -> Expr {
    match e {
        Expr::Call { func, args } => {
            let split = |e: Expr| match &e {
                Expr::Apply { op: Op::Div, args } => match &args[0] {
                    Expr::Apply { op: op @ (Op::Plus | Op::Minus), args: sum }
                        if sum.len() == 2 =>
                    {
                        let over = |a: &Expr| Expr::apply(Op::Div, [a.clone(), args[1].clone()]);
                        Expr::apply(*op, [over(&sum[0]), over(&sum[1])])
                    }
                    _ => e,
                },
                _ => e,
            };
            Expr::Call { func, args: args.into_iter().map(split).collect() }
        }
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(angles_apart).collect() }
        }
        Expr::Parens(a) => field::paren(angles_apart(*a)),
        e => e,
    }
}

impl Fricas {
    /// `float` of such a value: `0.5·atan(a/(−1.0·a² + 1.0)^0.5)`
    pub(crate) fn floated_at_the_ends(&mut self, found: &Found, task: &Task) -> Option<Expr> {
        match &found.sum {
            Some(sum) => self.in_decimals(sum, task),
            None => self.evaluate(&found.value, task).ok(),
        }
    }

    fn in_decimals(&mut self, sum: &Row, task: &Task) -> Option<Expr> {
        let mut out: Option<Expr> = None;
        for (m, r) in rows::in_order(sum) {
            let (less, e) = self.one_in_decimals(&m, r, task, out.is_none())?;
            out = Some(match out {
                None => e,
                Some(o) => Expr::apply(if less { Op::Minus } else { Op::Plus }, [o, e]),
            });
        }
        out
    }

    /// One product, and whether it has a minus that is not in it: `−0.5774·atan(…)` in front.
    fn one_in_decimals(
        &mut self,
        m: &Mono,
        r: Rat,
        task: &Task,
        first: bool,
    ) -> Option<(bool, Expr)> {
        let (named, number): (Mono, Mono) =
            m.iter().map(|(k, e)| (k.clone(), *e)).partition(|(k, _)| names(k));
        let number = Row::from([(number, (r.0.abs(), r.1))]);
        let number = self.evaluate(&rows::plain_row(&number)?, task).ok()?;
        let Expr::Real(number) = field::one_in_front(number) else { return None };
        let is_one = number.parse::<f64>().ok()? == 1.0;
        let number = if first && r.0 < 0 { format!("-{number}") } else { number };
        let mut above = vec![];
        if named.is_empty() || !is_one || first && r.0 < 0 {
            above.push(Expr::Real(number));
        }
        let mut below = vec![];
        for (k, e) in &named {
            let base = match k {
                Kernel::Surd(q) => {
                    let q = field::paren(self.in_decimals(&rows::outside(q)?, task)?);
                    Expr::apply(Op::Pow, [q, Expr::real("0.5")])
                }
                Kernel::Fun(BRACKET, a) => {
                    field::paren(self.in_decimals(&rows::outside(&a[0])?, task)?)
                }
                Kernel::Fun("atan", a) => {
                    let a = rows::outside(&a[0])?;
                    // `(2·√3·cos(a) + √3)/(3·sin(a))` with the numbers divided
                    let a = match a.iter().next() {
                        Some((m, r)) if a.len() == 1 => {
                            let mut m = m.clone();
                            let sum =
                                m.keys().find(|k| matches!(k, Kernel::Fun(BRACKET, _))).cloned();
                            match sum {
                                Some(k @ Kernel::Fun(..)) if m[&k] == 1 => {
                                    m.remove(&k);
                                    let Kernel::Fun(_, inner) = &k else { return None };
                                    let up: Mono = m
                                        .iter()
                                        .filter(|(_, e)| **e > 0)
                                        .map(|(k, e)| (k.clone(), *e))
                                        .collect();
                                    m.retain(|_, e| *e < 0);
                                    let by = Row::from([(up, *r)]);
                                    let top = field::mul(&rows::outside(&inner[0])?, &by)?;
                                    let top = field::reduced(&top)?;
                                    let top = self.in_decimals(&top, task)?;
                                    let below = Row::from([(
                                        m.iter().map(|(k, e)| (k.clone(), -e)).collect(),
                                        ONE,
                                    )]);
                                    Expr::apply(Op::Div, [top, self.in_decimals(&below, task)?])
                                }
                                _ => self.in_decimals(&a, task)?,
                            }
                        }
                        _ => self.in_decimals(&a, task)?,
                    };
                    Expr::call(crate::output::function("atan"), [a])
                }
                k => rows::typed_row(&rows::kernel(k.clone()), true)?,
            };
            let power = |e: i32| match e {
                1 => base.clone(),
                e => Expr::apply(Op::Pow, [base.clone(), Expr::real(e.to_string())]),
            };
            if *e > 0 { above.push(power(*e)) } else { below.push(power(-e)) }
        }
        let times = |all: Vec<Expr>| all.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b]));
        let above = times(above).unwrap_or_else(|| Expr::real("1.0"));
        Some((
            r.0 < 0,
            match times(below) {
                Some(d) => Expr::apply(Op::Div, [above, d]),
                None => above,
            },
        ))
    }
}

fn indefinite(all: &[(Row, Kind)], v: &Ident) -> Option<Expr> {
    let x = rows::kernel(Kernel::Name(sortable(v)));
    let mut sum = Row::new();
    for (front, one) in all {
        // The logarithms are others there.
        if matches!(one, Kind::Tan(..) | Kind::Log(..)) {
            return None;
        }
        let part = one.at(End { at: &x, upper: true, numbers: false, apart: true }, v, &[])?;
        sum = field::add(&sum, &field::reduced(&field::mul(front, &part)?)?)?;
    }
    shown(&sum, all.len() == 1 && matches!(all[0].1, Kind::Turn(..)))
}

/// `c·ln(g)` between two limits: `ln(3/(cos(a) + 2))`, `−ln(2/(sin(a) + 2))`, `−(2·ln(g)) + 2·ln(3)`.
fn quotient(front: &Row, g: &Row, v: &Ident, (lo, hi): (&Row, &Row), known: bool) -> Option<Row> {
    let (a, b) = (put(g, v, lo)?, put(g, v, hi)?);
    let apart = |front: &Row| field::mul(front, &rows::sub(&ln(&b)?, &ln(&a)?)?);
    let Some(c) = rows::as_number(front).filter(|c| c.0.abs() == 1) else { return apart(front) };
    let wave =
        |f| g.keys().flat_map(|m| m.keys()).any(|k| matches!(k, Kernel::Fun(g, _) if *g == f));
    if known && !wave("exp") {
        if c.1 != 1 || !is_number(lo) {
            return apart(front);
        }
        // `ln(1/(cos(a) + 2)) + ln(3)`
        let sum = field::add(&ln(&rows::power(&b, -1)?)?, &ln(&a)?)?;
        return field::scale(&sum, (-c.0, 1));
    }
    let turned = wave("cos") && (c.1 != 1 || !is_number(lo));
    let (above, below, sign) = if turned { (&b, &a, 1) } else { (&a, &b, -1) };
    field::scale(&ln(&rows::div(above, below)?)?, by(c, (sign, 1))?)
}

/// The value of an integral with logarithms of polynomials: `ln(a) + (1 − 1/a)`, `ln(3·a − 3) − ln(a + 1)`,
/// `a·(ln(a) − 1)`.
pub(crate) fn with_logarithms(integral: &Expr, value: &Expr) -> Option<Expr> {
    let Expr::Apply { op: Op::Integral, args } = integral else { return None };
    let [lo, hi, _, _] = args.as_slice() else { return None };
    if crate::input::has_decimal(value) {
        return None;
    }
    let sum = rows::read(&crate::complex::with_unit(value))?;
    if let Some(e) = over_the_limit(&sum) {
        return Some(e);
    }
    // `(ln(a − 1) − ln(a + 1) + ln(3))/2`
    let mut factors = sum.keys().flat_map(|m| m.iter());
    let single = sum.len() == 1;
    let sum = if single && factors.any(|(k, e)| matches!(k, Kernel::Fun(BRACKET, _)) && *e == 1) {
        let open = rows::outside(&rows::inside(&sum)?.open()?)?;
        let log = |k: &&Kernel| matches!(k, Kernel::Fun("ln", _));
        let logs = open.keys().flat_map(|m| m.keys()).filter(log).count();
        if logs == 1 || sum.keys().all(|m| m.len() == 1) { open } else { sum }
    } else {
        sum
    };
    let polynomial = |a: &Frac| {
        !a.has(&|k| !matches!(k, Kernel::Name(_) | Kernel::Fun(BRACKET, _))) && a.d.len() == 1
    };
    let mut logs = 0;
    for k in sum.keys().flat_map(|m| m.keys()) {
        match k {
            Kernel::Fun("ln", a) if polynomial(&a[0]) => logs += usize::from(names(k)),
            Kernel::Name(_) | Kernel::I => {}
            Kernel::Fun(BRACKET, a) if polynomial(&a[0]) => {}
            _ => return None,
        }
    }
    if logs == 0 {
        return None;
    }
    let sum = field::reduced(&sum)?;
    let open = *lo == Expr::Placeholder && *hi == Expr::Placeholder;
    if let Some(e) = around_one(&sum) {
        return Some(e);
    }
    if open {
        return None;
    }
    let (lo, hi) = (rows::read(lo)?, rows::read(hi)?);
    // `−(a·(ln(a) − 1)) + (b·ln(b) − b)`
    let letter = |u: &Row| match u.iter().next()?.0.iter().next()? {
        (Kernel::Name(n), 1) if u.len() == 1 && u.keys().all(|m| m.len() == 1) => Some(n.clone()),
        _ => None,
    };
    if let (Some(a), Some(b)) = (letter(&lo), letter(&hi))
        && a != b
    {
        let of = |n: &str| -> Row {
            let has = |m: &Mono| {
                m.keys().any(|k| {
                    Frac::kernel(k.clone()).has(&|k| matches!(k, Kernel::Name(l) if l == n))
                })
            };
            sum.iter().filter(|(m, _)| has(m)).map(|(m, r)| (m.clone(), *r)).collect()
        };
        let (a, b) = (of(&a), of(&b));
        if a.len() + b.len() == sum.len()
            && let Some(first) = around_one(&field::negated(&a))
        {
            let rest = rows::typed_row(&b, true)?;
            return Some(Expr::apply(
                Op::Plus,
                [field::minus(field::paren(first)), field::paren(rest)],
            ));
        }
    }
    let sum = numbers_in_one(&sum)?;
    let turned = sum.keys().any(|m| m.contains_key(&Kernel::I));
    let only_logs =
        sum.keys().all(|m| m.len() == 1 && m.keys().all(|k| matches!(k, Kernel::Fun("ln", _))));
    let joined = (turned || only_logs || !lo.is_empty()) && sum.values().all(|r| r.1 != 1);
    shown(&sum, joined)
}

/// `(−ln(a) + (a − 1))/a` as `−((ln(a) + 1)/a) + 1`
fn over_the_limit(sum: &Row) -> Option<Expr> {
    let (m, r) = sum.iter().next().filter(|_| sum.len() == 1)?;
    let x = m.iter().find(|(k, e)| matches!(k, Kernel::Name(_)) && **e == -1)?.0.clone();
    let (Some((Kernel::Fun(BRACKET, a), 1)), (1, 1)) = (m.iter().find(|(k, _)| **k != x), *r)
    else {
        return None;
    };
    let name = Mono::from([(x.clone(), 1)]);
    let mut inner = rows::outside(&a[0])?;
    let whole = inner.remove(&name)?;
    let log = Mono::from([(Kernel::Fun("ln", vec![Frac::kernel(x.clone())]), 1)]);
    let least = inner.get(&log)?.0;
    if m.len() != 2 || inner.len() != 2 || !inner.contains_key(&Mono::new()) || least >= 0 {
        return None;
    }
    let above = rows::typed_row(&field::negated(&inner), true)?;
    let front = Expr::apply(Op::Div, [above, rows::typed_row(&rows::kernel(x), true)?]);
    (whole.0 > 0).then(|| {
        Some(Expr::apply(
            Op::Plus,
            [field::minus(front), rows::typed_row(&rows::number(whole), true)?],
        ))
    })?
}

/// `a·ln(a) − a` as `a·(ln(a) − 1)`
fn around_one(sum: &Row) -> Option<Expr> {
    let (one, log) = {
        let mut all = sum.iter();
        let (a, b) = (all.next()?, all.next()?);
        if all.next().is_some() {
            return None;
        }
        if a.0.len() < b.0.len() { (a, b) } else { (b, a) }
    };
    let (Kernel::Name(n), 1) = one.0.iter().next().filter(|_| one.0.len() == 1)? else {
        return None;
    };
    let x = Kernel::Name(n.clone());
    let ln_x = Kernel::Fun("ln", vec![Frac::kernel(x.clone())]);
    let fits = one.1.0 == -log.1.0
        && one.1.1 == 1
        && log.1.1 == 1
        && log.1.0 > 0
        && *log.0 == Mono::from([(x.clone(), 1), (ln_x.clone(), 1)]);
    let inner = field::add(&rows::kernel(ln_x), &rows::number((-1, 1)))?;
    fits.then_some(Expr::apply(
        Op::Mult,
        [
            rows::typed_row(&rows::scaled(&rows::kernel(x), *log.1)?, true)?,
            field::paren(rows::typed_row(&inner, true)?),
        ],
    ))
}

/// The logarithms of numbers as one, inside of another one where they can be: `ln(3·a − 3)` for
/// `ln(a − 1) + ln(3)`, `ln(4)` for `2·ln(2)`.
fn numbers_in_one(sum: &Row) -> Option<Row> {
    let log = |m: &Mono| match m.iter().next()? {
        (Kernel::Fun("ln", a), 1) if m.len() == 1 => Some(a[0].clone()),
        _ => None,
    };
    let number = |m: &Mono| log(m).and_then(|a| a.as_number()).filter(|n| n.0 > 0);
    let (numbers, rest): (Row, Row) =
        sum.iter().map(|(m, r)| (m.clone(), *r)).partition(|(m, _)| number(m).is_some());
    if numbers.is_empty() {
        return Some(sum.clone());
    }
    // `ln(n)/d` for all of them
    let d =
        numbers.values().try_fold(1i128, |d, r| (d / field::gcd_of(d, r.1)).checked_mul(r.1))?;
    let mut n = ONE;
    for (m, r) in &numbers {
        let one = number(m)?;
        let e = u32::try_from((r.0 * (d / r.1)).abs()).ok().filter(|e| *e <= 12)?;
        let power = (one.0.checked_pow(e)?, one.1.checked_pow(e)?);
        n = by(n, if r.0 < 0 { turned(power)? } else { power })?;
    }
    if n == ONE {
        return Some(rest);
    }
    let (n, sign) = if n.0 < n.1 { (turned(n)?, -1) } else { (n, 1) };
    let c = rat(sign, d)?;
    if n.0 > 100_000 {
        return Some(sum.clone());
    }
    let with = rest.iter().find(|(m, r)| **r == c && sign > 0 && log(m).is_some());
    if let Some((m, _)) = with {
        let inner = field::reduced(&rows::outside(&log(m)?)?)?;
        let mut out = rest.clone();
        out.remove(m);
        let new = ln(&field::scale(&inner, n)?)?;
        return field::add(&out, &field::scale(&new, c)?);
    }
    field::add(&rest, &field::scale(&ln(&rows::number(n))?, c)?)
}

/// Where the value of an integral over this function ends to hold: the zeros of these formulas.
/// With a root there is no value on the other side, else the antiderivative jumps.
fn edges(all: &[(Row, Kind)], v: &Ident) -> Vec<Expr> {
    let id = Expr::Id { name: v.clone(), label: None, contextual: false };
    let one = |(_, one): &(Row, Kind)| match one {
        Kind::Turn(_, _, k, sine) => {
            let top = Expr::apply(Op::Mult, [Expr::real(k.0.to_string()), id.clone()]);
            let a = Expr::apply(Op::Div, [top, Expr::real(k.1.to_string())]);
            Some(Expr::call(crate::output::function(if *sine { "cos" } else { "sin" }), [a]))
        }
        Kind::Root(a, b) | Kind::Square(a, b, _) => {
            let square = Expr::apply(Op::Pow, [id.clone(), Expr::real("2")]);
            let square = Expr::apply(Op::Mult, [Expr::real((b * b).to_string()), square]);
            Some(Expr::apply(Op::Minus, [shown_plain(a)?, square]))
        }
        _ => None,
    };
    all.iter().filter_map(one).collect()
}
