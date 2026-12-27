//! The forms Mathcad gives sums of sines and cosines (set 30): an integral of them over `0 … a`,
//! `0 … 2·a` and `−a … a`, and powers of `sin(x) + cos(x)` with `simplify`. A form that is not in the
//! recordings is left to [`crate::waves`]; the values are checked against numbers by
//! [`crate::poles::settled`].

use crate::field::{self, Kernel, Mono, minus, paren};
use crate::plain::{Rat, rat};
use crate::poly::join;
use crate::rows::{self, Row};
use hypatia_model::{Expr, Ident, Op};
use std::collections::BTreeMap;

fn real(n: i128) -> Expr {
    Expr::real(n.to_string())
}

fn plus(a: Expr, b: Expr) -> Expr {
    Expr::apply(Op::Plus, [a, b])
}

fn less(a: Expr, b: Expr) -> Expr {
    Expr::apply(Op::Minus, [a, b])
}

/// `n·e`, the number in front of all.
fn times(n: i128, e: Expr) -> Expr {
    if n == 1 {
        return e;
    }
    match e {
        Expr::Apply { op: Op::Mult, mut args } if args.len() == 2 => {
            let last = args.remove(1);
            Expr::apply(Op::Mult, [times(n, args.remove(0)), last])
        }
        e => Expr::apply(Op::Mult, [real(n), e]),
    }
}

fn product(a: Expr, b: Expr) -> Expr {
    Expr::apply(Op::Mult, [a, b])
}

fn over(a: Expr, d: i128) -> Expr {
    if d == 1 { a } else { Expr::apply(Op::Div, [a, real(d)]) }
}

/// `|r|·e` as `3·e/2`.
fn part(r: Rat, e: Expr) -> Expr {
    over(times(r.0.abs(), e), r.1)
}

/// `|r|` as a number.
fn number(r: Rat) -> Expr {
    over(real(r.0.abs()), r.1)
}

fn power(e: Expr, n: i128) -> Expr {
    Expr::apply(Op::Pow, [e, real(n)])
}

fn call(f: &'static str, a: Expr) -> Expr {
    Expr::call(crate::output::function(f), [a])
}

fn root(n: i128) -> Expr {
    Expr::apply(Op::Sqrt, [real(n)])
}

/// `a − b`, `a + b`, by the sign of `r`; nothing for 0.
fn signed(r: Rat, e: Expr) -> Option<(bool, Expr)> {
    (r.0 != 0).then(|| (r.0 < 0, part(r, e)))
}

/// `(3/2 − cos(a))`: a sum behind a plus, one without a minus first.
fn behind(mut all: Vec<(bool, Expr)>) -> Expr {
    if let Some(i) = all.iter().position(|(less, _)| !less) {
        let first = all.remove(i);
        all.insert(0, first);
    }
    let mixed = all.iter().any(|(less, _)| *less);
    let e = join(all);
    if mixed { paren(e) } else { e }
}

/// A sum of products of `sin(k·x)`, `cos(k·x)`, powers of `x` and other names, as `e^(i·k·x)`: by
/// `k`, the power of `x` and the names the two parts of the number.
type Turns = BTreeMap<(Rat, i32, Mono), (Rat, Rat)>;

fn sum(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.1)?.checked_add(b.0.checked_mul(a.1)?)?, a.1.checked_mul(b.1)?)
}

fn turns(row: &Row, x: &Kernel) -> Option<Turns> {
    let one = ((0, 1), 0, Mono::new());
    let mut out = Turns::new();
    for (m, r) in row {
        let mut all = Turns::from([(one.clone(), (*r, (0, 1)))]);
        for (k, e) in m {
            if !(1..=6).contains(e) {
                return None;
            }
            let factor: Turns = match k {
                k if k == x => Turns::from([(((0, 1), 1, Mono::new()), ((1, 1), (0, 1)))]),
                Kernel::Fun(f @ ("sin" | "cos"), a) => {
                    let inside = rows::outside(a.first()?)?;
                    let (m, k) = inside.iter().next().filter(|_| inside.len() == 1)?;
                    if m.len() != 1 || m.get(x) != Some(&1) || k.0 < 0 {
                        return None;
                    }
                    let (half, below) = ((1, 2), (-k.0, k.1));
                    let at = |k: Rat| (k, 0, Mono::new());
                    if *f == "cos" {
                        Turns::from([(at(*k), (half, (0, 1))), (at(below), (half, (0, 1)))])
                    } else {
                        Turns::from([(at(*k), ((0, 1), (-1, 2))), (at(below), ((0, 1), half))])
                    }
                }
                // `(1 + sin(x))²`
                Kernel::Fun(field::BRACKET, a) => turns(&rows::outside(a.first()?)?, x)?,
                Kernel::Name(_) => {
                    let name = Mono::from([(k.clone(), 1)]);
                    Turns::from([(((0, 1), 0, name), ((1, 1), (0, 1)))])
                }
                _ => return None,
            };
            for _ in 0..*e {
                all = multiplied(&all, &factor)?;
            }
        }
        for (k, (a, b)) in all {
            let old = out.remove(&k).unwrap_or(((0, 1), (0, 1)));
            out.insert(k, (sum(old.0, a)?, sum(old.1, b)?));
        }
    }
    out.retain(|_, (a, b)| a.0 != 0 || b.0 != 0);
    Some(out)
}

fn multiplied(a: &Turns, b: &Turns) -> Option<Turns> {
    let mut out = Turns::new();
    for ((k, n, m), (p, q)) in a {
        for ((l, j, w), (r, s)) in b {
            let mut m = m.clone();
            for (k, e) in w {
                *m.entry(k.clone()).or_insert(0) += e;
            }
            let by = |a: &Rat, b: &Rat| rat(a.0.checked_mul(b.0)?, a.1.checked_mul(b.1)?);
            let re = sum(by(p, r)?, by(&(-q.0, q.1), s)?)?;
            let im = sum(by(p, s)?, by(q, r)?)?;
            let key = (sum(*k, *l)?, n + j, m);
            let old = out.remove(&key).unwrap_or(((0, 1), (0, 1)));
            out.insert(key, (sum(old.0, re)?, sum(old.1, im)?));
        }
    }
    Some(out)
}

/// `Σ s·sin(k·x) + c·cos(k·x)` with numbers, and a polynomial in `x` beside it.
struct Waves {
    of: BTreeMap<Rat, (Rat, Rat)>,
    rest: Vec<(i32, Mono, Rat)>,
}

const ZERO: Rat = (0, 1);
const ONE: Rat = (1, 1);

impl Waves {
    fn read(e: &Expr, x: &Ident) -> Option<Self> {
        let x = Kernel::Name(crate::plain::sortable(x));
        let mut of = BTreeMap::new();
        let mut rest = vec![];
        for ((k, n, m), (re, im)) in turns(&rows::read(e)?, &x)? {
            if k.0 == 0 {
                rest.push((n, m, re));
            } else if n != 0 || !m.is_empty() {
                return None;
            } else if k.0 > 0 {
                of.insert(k, (rat(-2 * im.0, im.1)?, rat(2 * re.0, re.1)?));
            }
        }
        Some(Self { of, rest })
    }

    /// The numbers of `sin(k·x)` and `cos(k·x)`.
    fn at(&self, k: i128) -> (Rat, Rat) {
        self.of.get(&(k, 1)).copied().unwrap_or((ZERO, ZERO))
    }

    fn only(&self, all: &[i128]) -> bool {
        self.of.keys().all(|k| k.1 == 1 && all.contains(&k.0))
    }

    /// The integral of the polynomial from 0 to `u`.
    fn rest_to(&self, u: &Row) -> Option<Row> {
        let mut out = Row::new();
        for (n, m, r) in &self.rest {
            let one = Row::from([(m.clone(), rat(r.0, r.1.checked_mul(i128::from(n + 1))?)?)]);
            out = rows::add(&out, &rows::mul(&one, &rows::power(u, n + 1)?)?)?;
        }
        Some(out)
    }
}

/// What the upper limit is made of.
#[derive(PartialEq, Clone, Copy)]
enum Limit {
    /// `n·a`
    Times(i128),
    /// `a/2`
    Half,
    /// `a + 1`
    Sum,
}

fn limit(u: &Row) -> Option<Limit> {
    let name = |m: &Mono| {
        m.len() == 1 && m.iter().all(|(k, e)| *e == 1 && matches!(k, Kernel::Name(n) if n != "π"))
    };
    if u.len() == 1 {
        let (_, r) = u.iter().next().filter(|(m, _)| name(m))?;
        return match r {
            (n, 1) if *n > 0 => Some(Limit::Times(*n)),
            (1, 2) => Some(Limit::Half),
            _ => None,
        };
    }
    u.iter().all(|(m, r)| r.1 == 1 && (m.is_empty() || name(m))).then_some(Limit::Sum)
}

/// The integral `args` in Mathcad's form, `bare` without a keyword.
pub(crate) fn integral(args: &[Expr], bare: bool) -> Option<Expr> {
    let [lo, hi, f, Expr::Id { name: x, .. }] = args else { return None };
    if crate::input::has_decimal(f) || [lo, hi].iter().any(|e| **e == Expr::Placeholder) {
        return None;
    }
    let (lo, hi) = (rows::read(lo)?, rows::read(hi)?);
    if lo == field::negated(&hi) && !hi.is_empty() {
        let turned = field::leading(&hi)?.1.0 < 0;
        let u = if turned { lo } else { hi };
        return exponential(f, x, &u, true, turned)
            .or_else(|| bare.then(|| both_sides(&Waves::read(f, x)?, &u, turned)).flatten());
    }
    if !lo.is_empty() {
        return None;
    }
    if let Some(e) = exponential(f, x, &hi, false, false) {
        return Some(e);
    }
    let kind = limit(&hi)?;
    if kind == Limit::Times(2)
        && let Some(e) = moved_wave(f, x, &hi)
    {
        return Some(e);
    }
    from_zero(&Waves::read(f, x)?, &hi, kind)
}

fn shown(u: &Row) -> Option<Expr> {
    rows::plain_row(u)
}

/// `√2·(sin(π/4 + a) − sin(π/4 − a))` for `∫ (sin(x) + cos(x))` from `−a` to `a`.
fn both_sides(w: &Waves, u: &Row, turned: bool) -> Option<Expr> {
    if u.keys().any(|m| m.contains_key(&Kernel::Name("π".into()))) {
        return None;
    }
    let mut pairs = w.of.iter().filter(|(_, (s, c))| s.0 != 0 && c.0 != 0);
    let (k, (s, c)) = pairs.next()?;
    if pairs.next().is_some() || s.0.abs() != c.0.abs() || s.1 != c.1 {
        return None;
    }
    let r = rat(c.0.checked_mul(k.1)?, c.1.checked_mul(k.0)?)?;
    let less_than_0 = (r.0 < 0) != turned;
    let at = shown(&rows::scaled(u, *k)?)?;
    let quarter = over(Expr::Id { name: Ident::new("π"), label: None, contextual: false }, 4);
    let a = call("sin", plus(quarter.clone(), at.clone()));
    let b = call("sin", less(quarter, at));
    let front = times(r.0.abs(), root(2));
    // What is odd in `x` is gone.
    let mut rest = Row::new();
    for (n, m, r) in w.rest.iter().filter(|(n, _, _)| n % 2 == 0) {
        let one = Row::from([(m.clone(), rat(2 * r.0, r.1 * i128::from(n + 1))?)]);
        rest = rows::add(&rest, &rows::mul(&one, &rows::power(u, n + 1)?)?)?;
    }
    for (l, (_, c)) in w.of.iter().filter(|(l, (_, c))| *l != k && c.0 != 0) {
        let wave = rows::function("sin", &rows::scaled(u, *l)?)?;
        rest = rows::add(&rest, &rows::scaled(&wave, rat(2 * c.0 * l.1, c.1 * l.0)?)?)?;
    }
    if rest.is_empty() {
        let e = over(product(front, paren(less(a, b))), r.1);
        return Some(if less_than_0 { minus(paren(e)) } else { e });
    }
    if less_than_0 || r.1 != 1 || rest.len() != 1 || rest.values().any(|r| r.0 < 0) {
        return None;
    }
    let rest = less(shown(&rest)?, product(front.clone(), b));
    Some(plus(product(front, a), paren(rest)))
}

/// `2·sinh(a)` for `∫ e^x` from `−a` to `a`, `2·cosh(a) − 2` for `∫ (e^x − e^(−x))` from 0 to `a`.
fn exponential(f: &Expr, x: &Ident, u: &Row, both: bool, turned: bool) -> Option<Expr> {
    if turned {
        return None;
    }
    let x = Kernel::Name(crate::plain::sortable(x));
    let mut of: BTreeMap<Rat, Rat> = BTreeMap::new();
    let mut flat: Rat = ZERO;
    for (m, r) in rows::read(f)? {
        let mut k = ZERO;
        for (one, e) in &m {
            let Kernel::Fun("exp", a) = one else { return None };
            let inside = rows::outside(a.first()?)?;
            let (m, r) = inside.iter().next().filter(|_| inside.len() == 1)?;
            if m.len() != 1 || m.get(&x) != Some(&1) {
                return None;
            }
            k = sum(k, (r.0.checked_mul(i128::from(*e))?, r.1))?;
        }
        if k.0 == 0 {
            flat = sum(flat, r)?;
        } else {
            of.insert(k, r);
        }
    }
    let (k, _) = of.last_key_value()?;
    let k = (k.0.abs(), k.1);
    if of.keys().any(|l| (l.0.abs(), l.1) != k) || flat.1 != 1 {
        return None;
    }
    let (p, q) =
        (of.get(&k).copied().unwrap_or(ZERO), of.get(&(-k.0, k.1)).copied().unwrap_or(ZERO));
    let by = |r: Rat| rat(r.0.checked_mul(k.1)?, r.1.checked_mul(k.0)?);
    let at = shown(&rows::scaled(u, k)?)?;
    let (r, name) = if both {
        (by(rat(2 * (p.0 * q.1 + q.0 * p.1), p.1 * q.1)?)?, "sinh")
    } else if p == q {
        (by(rat(2 * p.0, p.1)?)?, "sinh")
    } else if p.0 == -q.0 && p.1 == q.1 && flat.0 == 0 {
        (by(rat(2 * p.0, p.1)?)?, "cosh")
    } else {
        return None;
    };
    if r.0 <= 0 {
        return None;
    }
    let e = part(r, call(name, at));
    if name == "cosh" {
        return Some(less(e, number(r)));
    }
    if flat.0 == 0 {
        return Some(e);
    }
    let by = if both { 2 } else { 1 };
    let line = rows::scaled(u, (flat.0 * by, 1))?;
    (flat.0 > 0 && line.len() == 1).then(|| Some(plus(e, shown(&line)?)))?
}

/// `2·a·sin(2·a) − 2·sin(a)²` for `∫ x·cos(x)` from 0 to `2·a`.
fn moved_wave(f: &Expr, x: &Ident, u: &Row) -> Option<Expr> {
    let id = Expr::Id { name: x.clone(), label: None, contextual: false };
    let wanted = rows::read(&product(id.clone(), call("cos", id)))?;
    if rows::read(f)? != wanted {
        return None;
    }
    let (a, at) = (shown(&rows::scaled(u, (1, 2))?)?, shown(u)?);
    Some(less(product(at.clone(), call("sin", at)), times(2, power(call("sin", a), 2))))
}

fn from_zero(w: &Waves, u: &Row, kind: Limit) -> Option<Expr> {
    let ((s1, c1), (s2, c2), (s4, c4)) = (w.at(1), w.at(2), w.at(4));
    let whole = |r: Rat| r.1 == 1 && r.0 != 0;
    let rest = w.rest_to(u)?;
    let alone = rest.is_empty();
    let (sines, cosines) = (c1.0 == 0 && c2.0 == 0, s1.0 == 0 && s2.0 == 0);
    let two = w.only(&[1, 2]);
    let at = shown(u)?;
    let double = shown(&rows::scaled(u, (2, 1))?)?;
    let (sin, cos) = (|| call("sin", at.clone()), || call("cos", at.clone()));
    let (sin2, cos2) = (|| call("sin", double.clone()), || call("cos", double.clone()));
    let even = matches!(kind, Limit::Times(n) if n % 2 == 0);
    let single = kind == Limit::Times(1);
    let half = (1, 2);
    if !two {
        return if single { products(w, u, (s1, s2, s4), (c1, c2, c4), &rest) } else { None };
    }
    // `−((cos(4·a) + cos(2·a))/2) + 1`
    if sines && alone && s1 == half && s2 == ONE && (single || even) {
        return Some(plus(minus(over(plus(cos2(), cos()), 2)), real(1)));
    }
    // `−4·cos(a)⁴ + 2·cos(a)² + 2·a + 2`, `2·sin(a)² + 2·a`
    if kind == Limit::Times(2) && sines && whole(s1) {
        let a = shown(&rows::scaled(u, half)?)?;
        let positive = rest.values().all(|r| r.0 > 0);
        if s2.0 == 0 && !alone && rest.len() == 1 && positive && s1.0 > 0 {
            return Some(plus(times(2 * s1.0, power(call("sin", a), 2)), shown(&rest)?));
        }
        if whole(s2)
            && (s1.0, s2.0) != (2, -1)
            && s2.0.abs() != 2 * s1.0.abs()
            && rest.len() < 2
            && positive
        {
            let cos = |n| power(call("cos", a.clone()), n);
            let mut all: Vec<(bool, Expr)> = vec![];
            all.extend(signed((-4 * s2.0, 1), cos(4)));
            all.extend(signed((4 * s2.0 - 2 * s1.0, 1), cos(2)));
            if !alone {
                all.push((false, shown(&rest)?));
            }
            all.push((s1.0 < 0, real(2 * s1.0.abs())));
            return Some(join(all));
        }
        return None;
    }
    if !single && sines && s1.0 == 0 && whole(s2) && s2.0 > 0 && (even || kind == Limit::Sum) {
        if alone {
            let above = plus(minus_first(times(s2.0, cos2())), real(s2.0));
            return Some(over(above, 2));
        }
        if s2 == ONE && rest.len() == 1 {
            let wave = minus(over(less(cos2(), real(1)), 2));
            return Some(plus(wave, shown(&rest)?));
        }
    }
    let not_single = even || matches!(kind, Limit::Sum | Limit::Half);
    if not_single
        && alone
        && s1.0 == 0
        && c2.0 == 0
        && whole(c1)
        && whole(s2)
        && c1.0 > 0
        && s2.0 > 0
    {
        let turned = less(number(rat(s2.0, 2)?), part((s2.0, 2), cos2()));
        return Some(plus(times(c1.0, sin()), paren(turned)));
    }
    if kind == Limit::Sum && alone && sines && s1 == ONE && s2 == ONE {
        return Some(plus(minus(over(cos2(), 2)), paren(less(number((3, 2)), cos()))));
    }
    if cosines && alone && c1 == ONE {
        match kind {
            Limit::Sum if c2 == ONE => return Some(plus(over(sin2(), 2), sin())),
            Limit::Times(2) if c2 == (-1, 1) => {
                return Some(plus(minus(over(sin2(), 2)), sin()));
            }
            Limit::Times(n) if n > 1 && n % 2 == 1 && c2 == ONE => {
                return Some(product(sin(), paren(plus(cos(), real(1)))));
            }
            _ => {}
        }
    }
    if !single {
        return None;
    }
    if cosines && whole(c1) && c1.0 > 0 && c2.0 > 0 {
        if alone && c2 == (3, 1) && c1.0 < 3 {
            return Some(plus(part((3, 2), sin2()), times(c1.0, sin())));
        }
        if alone && c1 == ONE && c2.0 == 1 && (2..=4).contains(&c2.1) {
            let sum = paren(plus(cos(), real(c2.1)));
            return Some(over(product(sin(), sum), c2.1));
        }
        if c1 == ONE && c2 == ONE && is_line(w) {
            return Some(plus(plus(over(sin2(), 2), sin()), shown(&rest)?));
        }
    }
    if !sines || !whole(s1) || !whole(s2) || s1.0 < 0 {
        return None;
    }
    let squared = || power(cos(), 2);
    if alone {
        return match (s1.0, s2.0) {
            (1, 3..=6) => Some(join(vec![
                (true, times(s2.0, squared())),
                (true, cos()),
                (false, real(s2.0 + 1)),
            ])),
            (1, -4) => {
                Some(product(paren(less(cos(), real(1))), paren(plus(times(4, cos()), real(3)))))
            }
            (2, 4) => Some(minus(paren(product(
                product(real(2), paren(less(cos(), real(1)))),
                paren(plus(times(2, cos()), real(3))),
            )))),
            _ => None,
        };
    }
    let beside = |all: Vec<(bool, Expr)>, rest: &Row, n: Rat| -> Option<Expr> {
        let e = shown(&rows::add(rest, &rows::number(n))?)?;
        Some(plus(join(all), paren(less(e, cos()))))
    };
    let polynomial: Vec<(i32, bool, Rat)> =
        w.rest.iter().map(|(n, m, r)| (*n, m.is_empty(), *r)).collect();
    match (polynomial.as_slice(), s1.0, s2.0) {
        // `−((cos(2·a) − (a² + 3))/2) − cos(a)`
        ([(1, _, (1, 1))], 1 | 2, 1) => {
            let twice = rows::add(&rows::scaled(&rest, (2, 1))?, &rows::number((2 * s1.0 + 1, 1)))?;
            let above = less(cos2(), paren(shown(&twice)?));
            Some(less(minus(over(above, 2)), times(s1.0, cos())))
        }
        ([(1, true, (2, 1)) | (0, true, (1, 1))], 1, 1) => {
            let all =
                vec![(true, squared()), (true, cos()), (false, shown(&rest)?), (false, real(2))];
            Some(join(all))
        }
        ([(1, true, (1, 1))], 1, 2) => beside(vec![(true, times(2, squared()))], &rest, (3, 1)),
        ([(0, true, (1, 1)), (1, true, (1, 1))], 1, 1) => {
            let line = shown(&rows::scaled(u, ONE)?)?;
            let square = over(power(at.clone(), 2), 2);
            let sum = plus(square, plus(line, number((3, 2))));
            Some(plus(minus(over(cos2(), 2)), paren(less(sum, cos()))))
        }
        _ => None,
    }
}

/// Whether the polynomial is `x`.
fn is_line(w: &Waves) -> bool {
    matches!(w.rest.as_slice(), [(1, m, (1, 1))] if m.is_empty())
}

/// Integrals from 0 to a name of `cos(x)·sin(3·x)`, `(2 + sin(x))²` and the like.
fn products(
    w: &Waves,
    u: &Row,
    (s1, s2, s4): (Rat, Rat, Rat),
    (c1, c2, c4): (Rat, Rat, Rat),
    rest: &Row,
) -> Option<Expr> {
    if !w.only(&[1, 2, 4]) || c1.0 != 0 {
        return None;
    }
    let a = shown(u)?;
    let wave = |f, k: i128| Some(call(f, shown(&rows::scaled(u, (k, 1))?)?));
    let alone = rest.is_empty();
    // `cos(x)·sin(3·x)`
    if alone && s1.0 == 0 && c2.0 == 0 && c4.0 == 0 && s2 == (1, 2) && s4 == (1, 2) {
        let cos = |n| power(call("cos", a.clone()), n);
        return Some(join(vec![(true, cos(4)), (false, over(cos(2), 2)), (false, number((1, 2)))]));
    }
    // `sin(x)·sin(3·x)`
    if alone && (s1, s2, s4) == (ZERO, ZERO, ZERO) && (c2, c4) == ((1, 2), (-1, 2)) {
        let cos = call("cos", a.clone());
        let by = plus(minus(power(cos.clone(), 3)), cos);
        return Some(product(paren(by), call("sin", a)));
    }
    // `2·sin(x)·sin(3·x)`
    if alone
        && s1.0 == 0
        && s2.0 == 0
        && s4.0 == 0
        && c2.0 == 1
        && c4.0 == -1
        && c2.1 == c4.1
        && c2.1 != 2
    {
        let (two, four) = (wave("sin", 2)?, wave("sin", 4)?);
        return Some(plus(minus(over(four, 4 * c4.1)), over(two, 2 * c2.1)));
    }
    let [(0, m, flat)] = w.rest.as_slice() else { return None };
    if !m.is_empty() {
        return None;
    }
    // `(1 − sin(2·x))²`
    if (s1, s2, s4, c2, c4, *flat) == (ZERO, (-2, 1), ZERO, ZERO, (-1, 2), (3, 2)) {
        let waves = plus(minus(over(wave("sin", 4)?, 8)), wave("cos", 2)?);
        return Some(plus(waves, paren(less(part((3, 2), a), real(1)))));
    }
    None
}

/// `(c + sin(x))²`
fn square_beside_number(w: &Waves, u: &Row) -> Option<Expr> {
    let ((s1, c1), (s2, c2)) = (w.at(1), w.at(2));
    let [(0, m, flat)] = w.rest.as_slice() else { return None };
    if !w.only(&[1, 2]) || !m.is_empty() || (c1, s2, c2) != (ZERO, ZERO, (-1, 2)) || s1.1 != 1 {
        return None;
    }
    let c = s1.0 / 2;
    if s1.0 % 2 != 0 || c == 0 || *flat != rat(2 * c * c + 1, 2)? {
        return None;
    }
    let (a, two) = (shown(u)?, shown(&rows::scaled(u, (2, 1))?)?);
    let above = less(call("sin", two), times(4 * c * c + 2, a.clone()));
    let n = 2 * c.abs();
    let cos = times(n, call("cos", a));
    let turned = if c > 0 { less(real(n), cos) } else { less(cos, real(n)) };
    Some(plus(minus(over(above, 4)), paren(turned)))
}

/// `−3·cos(x)`: the minus is that of the number or of all.
fn minus_first(e: Expr) -> Expr {
    if matches!(e, Expr::Apply { op: Op::Mult, .. }) { minus(paren(e)) } else { minus(e) }
}

/// `∫ (sin(x) + x)²` and its like from 0 to a name: gathered by `sin(a)`, over one line if that has a
/// fraction: `((−(3·cos(a)) + 12)·sin(a) + (2·a³ + 3·a − 12·a·cos(a)))/6`.
fn with_moved_wave(f: &Expr, x: &Ident, u: &Row) -> Option<Expr> {
    let key = Kernel::Name(crate::plain::sortable(x));
    let (mut flat, mut square, mut double) = (ZERO, ZERO, ZERO);
    // `x·sin(x)` and `x·cos(x)`
    let (mut by_sine, mut by_cosine) = (ZERO, ZERO);
    for ((k, n, m), (re, im)) in turns(&rows::read(f)?, &key)? {
        if !m.is_empty() {
            return None;
        }
        match (k, n) {
            (ZERO, 0) => flat = re,
            (ZERO, 2) => square = re,
            ((2, 1), 0) if im == ZERO => double = rat(2 * re.0, re.1)?,
            ((1, 1), 1) => {
                (by_sine, by_cosine) = (rat(-2 * im.0, im.1)?, rat(2 * re.0, re.1)?);
            }
            ((-2 | -1, 1), _) => {}
            _ => return None,
        }
    }
    let moved = sum(by_sine, by_cosine)?;
    if double == ZERO || moved == ZERO || (by_sine != ZERO && by_cosine != ZERO) || moved.1 != 1 {
        return None;
    }
    let sine = by_sine != ZERO;
    let mut rest = rows::add(
        &rows::scaled(u, flat)?,
        &rows::scaled(&rows::power(u, 3)?, rat(square.0, 3 * square.1)?)?,
    )?;
    if !sine {
        rest = rows::add(&rest, &rows::number((-moved.0, 1)))?;
    }
    let d =
        if double.1 == 1 { 1 } else { rest.values().fold(double.1, |d, r| d / gcd(d, r.1) * r.1) };
    let double = rat(double.0 * d, double.1)?;
    let (n, front) = (moved.0 * d, moved.0 > 0);
    let a = shown(u)?;
    let cos = call("cos", a.clone());
    let second = if sine { real(n.abs()) } else { times(n.abs(), a.clone()) };
    let by = join(vec![(double.0 < 0, part(double, cos.clone())), (!front, second)]);
    let sines = product(paren(by), call("sin", a.clone()));
    let rest = shown(&rows::scaled(&rest, (d, 1))?)?;
    let beside = if sine { product(times(n.abs(), a), cos) } else { times(n.abs(), cos) };
    let sum = if sine == front {
        plus(sines, paren(less(rest, beside)))
    } else {
        let mixed = matches!(rest, Expr::Apply { op: Op::Minus, .. });
        plus(sines, plus(beside, if mixed { paren(rest) } else { rest }))
    };
    Some(over(sum, d))
}

fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Whether `e` is `(…)^n` with a number in front.
fn is_power(e: &Expr, n: &str) -> bool {
    match e {
        Expr::Apply { op: Op::Pow, args } => args[1] == Expr::real(n),
        Expr::Apply { op: Op::Mult | Op::Div | Op::Neg, args } => {
            let (powers, others): (Vec<&Expr>, Vec<&Expr>) =
                args.iter().partition(|a| is_power(a, n));
            powers.len() == 1 && others.iter().all(|e| matches!(e, Expr::Real(_)))
        }
        Expr::Parens(a) => is_power(a, n),
        _ => false,
    }
}

/// `n·√2·sin(3·π/4 + k·u)`, or with a minus for `k < 0`
struct Turned {
    n: Rat,
    k: i128,
}

impl Turned {
    /// The two in the antiderivative of `r·(sin(x) + cos(x))³` or `r·(sin(x) − cos(x))³`, that with the
    /// plus first; both have a minus in front.
    fn of_cube(w: &Waves) -> Option<(Rat, [Self; 2])> {
        let ((s1, c1), (s3, c3)) = (w.at(1), w.at(3));
        if !w.only(&[1, 3]) || !w.rest.is_empty() || s1.0 == 0 {
            return None;
        }
        let r = rat(2 * s1.0, 3 * s1.1)?;
        let minus = |r: Rat| (-r.0, r.1);
        let half = rat(r.0, 2 * r.1)?;
        let one = Self { n: s1, k: if c1 == s1 { 1 } else { -1 } };
        let three = Self { n: rat(r.0, 6 * r.1)?, k: -3 * one.k };
        let fits = c1 == if one.k > 0 { s1 } else { minus(s1) }
            && s3 == half
            && c3 == if one.k > 0 { minus(half) } else { half };
        fits.then_some((r, if one.k > 0 { [one, three] } else { [three, one] }))
    }

    /// `d·n·√2·sin(…)` without its sign.
    fn at(&self, u: &Row, d: i128) -> Option<Expr> {
        let angle = shown(&rows::scaled(u, (self.k.abs(), 1))?)?;
        let front =
            over(times(3, Expr::Id { name: Ident::new("π"), label: None, contextual: false }), 4);
        let angle = if self.k > 0 { plus(front, angle) } else { less(front, angle) };
        Some(part(rat(self.n.0 * d, self.n.1)?, product(root(2), call("sin", angle))))
    }
}

/// `∫ (sin(x) + cos(x))³` (set 32): `−(3·√2·sin(3·π/4 + a)/2) + (5/3 − √2·sin(3·π/4 − 3·a)/6)`
fn cube(args: &[Expr], word: Option<bool>) -> Option<Expr> {
    let [lo, hi, f, Expr::Id { name: x, .. }] = args else { return None };
    if !is_power(f, "3") || crate::input::has_decimal(f) {
        return None;
    }
    let (r, [a, b]) = Turned::of_cube(&Waves::read(f, x)?)?;
    let sum = b.k < 0 && b.k == -3;
    let wave = |f, k: i128, u: &Row| Some(call(f, shown(&rows::scaled(u, (k, 1))?)?));
    if *lo == Expr::Placeholder && *hi == Expr::Placeholder {
        if r != ONE || word.is_some() {
            return None;
        }
        let u = rows::kernel(Kernel::Name(crate::plain::sortable(x)));
        let sin = times(9, wave("sin", 1, &u)?);
        let cos = plus(wave("cos", 3, &u)?, times(9, wave("cos", 1, &u)?));
        let three = wave("sin", 3, &u)?;
        let all = if sum {
            plus(minus(three), paren(less(sin, paren(cos))))
        } else {
            less(three, paren(plus(sin, cos)))
        };
        return Some(over(all, 6));
    }
    if [lo, hi].iter().any(|e| **e == Expr::Placeholder) {
        return None;
    }
    let (lo, hi) = (rows::read(lo)?, rows::read(hi)?);
    let pi = |u: &Row| u.keys().any(|m| m.contains_key(&Kernel::Name("π".into())));
    if pi(&lo) || pi(&hi) || lo == field::negated(&hi) || r.0 == 0 {
        return None;
    }
    let single = |u: &Row| limit(u) == Some(Limit::Times(1));
    let number_of = rat(5 * r.0, 3 * r.1)?;
    match word {
        Some(expand) => {
            if !lo.is_empty() || !single(&hi) || r != ONE || !sum {
                return None;
            }
            let (s1, c1) = (wave("sin", 1, &hi)?, wave("cos", 1, &hi)?);
            let (s3, c3) = (wave("sin", 3, &hi)?, wave("cos", 3, &hi)?);
            if expand {
                let three = plus(over(s3, 6), over(c3, 6));
                let one = less(part((3, 2), c1), part((3, 2), s1));
                return Some(plus(less(minus(paren(three)), paren(one)), number(number_of)));
            }
            let rest = less(less(real(10), times(9, c1)), c3);
            Some(over(plus(minus(s3), plus(times(9, s1), paren(rest))), 6))
        }
        None if !lo.is_empty() => {
            if r.0 < 0 || !single(&lo) || !single(&hi) {
                return None;
            }
            let front = plus(minus(a.at(&hi, 1)?), a.at(&lo, 1)?);
            Some(plus(front, paren(less(b.at(&lo, 1)?, b.at(&hi, 1)?))))
        }
        None => {
            let d = number_of.1.max(a.n.1).max(b.n.1);
            // Over one line: `(√2·sin(3·π/4 + 3·a) + (9·√2·sin(3·π/4 − a) − 10))/6`
            if r.0 < 0 {
                let rest = less(b.at(&hi, d)?, real(number_of.0.abs() * d / number_of.1));
                return Some(over(plus(a.at(&hi, d)?, paren(rest)), d));
            }
            let d = if single(&hi) { 1 } else { d };
            let front = a.at(&hi, d)?;
            let front = if d == 1 && a.n.1 != 1 { minus(front) } else { minus(paren(front)) };
            let rest = less(number(rat(number_of.0 * d, number_of.1)?), b.at(&hi, d)?);
            Some(over(plus(front, paren(rest)), d))
        }
    }
}

/// `∫ (sin(x) + cos(x))⁴`: `−((sin(4·a) − 12·a)/8) + 2·sin(a)²`, and `∫ (sin(2·x) + 1)²`.
fn fourth(args: &[Expr]) -> Option<Expr> {
    let [lo, hi, f, Expr::Id { name: x, .. }] = args else { return None };
    if !is_power(f, "4") && !is_power(f, "2") {
        return None;
    }
    let w = Waves::read(f, x)?;
    let [(0, m, (3, 2))] = w.rest.as_slice() else { return None };
    if !m.is_empty() || w.of.len() != 2 || w.at(2) != ((2, 1), ZERO) || w.at(4) != (ZERO, (-1, 2)) {
        return None;
    }
    let open = *lo == Expr::Placeholder && *hi == Expr::Placeholder;
    let u = if open {
        rows::kernel(Kernel::Name(crate::plain::sortable(x)))
    } else {
        rows::read(hi).filter(|u| *lo == real(0) && limit(u) == Some(Limit::Times(1)))?
    };
    let wave = |f, k: i128| Some(call(f, shown(&rows::scaled(&u, (k, 1))?)?));
    let a = shown(&u)?;
    if is_power(f, "2") {
        if open {
            return None;
        }
        let rest = less(plus(part((3, 2), a), real(1)), wave("cos", 2)?);
        return Some(plus(minus(over(wave("sin", 4)?, 8)), paren(rest)));
    }
    let front = minus(over(less(wave("sin", 4)?, times(12, a)), 8));
    let square = |f| Some(times(2, power(wave(f, 1)?, 2)));
    Some(if open { less(front, square("cos")?) } else { plus(front, square("sin")?) })
}

/// The same, where there is no other form for the keyword (`expand` or `simplify`) than these.
pub(crate) fn of_powers(args: &[Expr], word: Option<bool>) -> Option<Expr> {
    cube(args, word).or_else(|| word.is_none().then(|| fourth(args)).flatten())
}

/// `∫` as [`integral`], squares of a sum with a number too.
pub(crate) fn of_integral(args: &[Expr], bare: bool) -> Option<Expr> {
    if let [lo, hi, f, Expr::Id { name: x, .. }] = args
        && *lo == Expr::real("0")
        && let Some(u) = rows::read(hi).filter(|u| limit(u) == Some(Limit::Times(1)))
        && let Some(e) = Waves::read(f, x)
            .and_then(|w| square_beside_number(&w, &u))
            .or_else(|| with_moved_wave(f, x, &u))
    {
        return Some(e);
    }
    integral(args, bare)
}

/// `simplify` of powers of `sin(x) + cos(x)` and of `2·cos(2·x) + sin(2·x)`.
pub(crate) fn simplified(e: &Expr) -> Option<Expr> {
    if crate::input::has_decimal(e) || !crate::waves::has_waves_in(e) {
        return None;
    }
    if let Some(e) = power_of_sum(e) {
        return Some(e);
    }
    // `sin(x) + sin(x)/cos(x)`
    if let Expr::Apply { op: Op::Plus, args } = e
        && let [q @ Expr::Apply { op: Op::Div, args: parts }, s] = args.as_slice()
        && parts[0] == *s
        && let (Some(("sin", a)), Some(("cos", b))) = (called(s), called(&parts[1]))
        && a == b
    {
        return Some(plus(s.clone(), q.clone()));
    }
    // `sin(2·x) + (4·cos(x)² − 2)`
    let row = rows::read(e)?;
    let mut found: [Option<(Row, Rat)>; 2] = [None, None];
    let mut flat = ZERO;
    for (m, r) in &row {
        match m.iter().next() {
            None => flat = *r,
            Some((Kernel::Fun(f, a), 1)) if m.len() == 1 && matches!(*f, "sin" | "cos") => {
                let i = usize::from(*f == "cos");
                if found[i].replace((rows::outside(a.first()?)?, *r)).is_some() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let [Some((a, m)), Some((b, k))] = found else { return None };
    let twice = a.len() == 1 && a.values().all(|r| *r == (2, 1));
    if a != b
        || !twice
        || m.0.abs() == k.0.abs()
        || m.1 != 1
        || k.1 != 1
        || k.0.abs() < 2
        || flat.1 != 1
    {
        return None;
    }
    let half = shown(&rows::scaled(&a, (1, 2))?)?;
    let square = times(2 * k.0.abs(), power(call("cos", half), 2));
    let n = flat.0 - k.0;
    let mut behind_it = vec![(k.0 < 0, square)];
    if n != 0 {
        behind_it.push((n < 0, real(n.abs())));
    }
    if behind_it.iter().all(|(less, _)| *less) {
        return None;
    }
    let sine = times(m.0.abs(), call("sin", shown(&a)?));
    Some(plus(if m.0 < 0 { minus_first(sine) } else { sine }, behind(behind_it)))
}

fn called(e: &Expr) -> Option<(&'static str, &Expr)> {
    let Expr::Call { func, args } = e else { return None };
    let name = match func.to_string().as_str() {
        "sin" => "sin",
        "cos" => "cos",
        _ => return None,
    };
    Some((name, args.first()?))
}

fn power_of_sum(e: &Expr) -> Option<Expr> {
    let (by, e) = match e {
        Expr::Apply { op: Op::Mult, args } if args.len() == 2 => (args[0].clone(), &args[1]),
        Expr::Apply { op: Op::Div, args } => {
            (Expr::apply(Op::Div, [real(1), args[1].clone()]), &args[0])
        }
        e => (real(1), e),
    };
    // `(sin(x) + cos(x))²·sin(x)`
    if let Expr::Apply { op: Op::Pow, args } = &by
        && args[1] == real(2)
        && let Some(("sin", a)) = called(e)
        && let (Expr::Parens(inner), Some(u)) = (&args[0], rows::read(a))
        && let Some((1, 1, 0)) = parts(inner, &u)
    {
        let cos = call("cos", a.clone());
        let turned = less(times(2, cos.clone()), times(2, power(cos, 3)));
        return Some(plus(e.clone(), paren(turned)));
    }
    let by = rows::as_number(&rows::read(&by)?)?;
    let Expr::Apply { op: Op::Pow, args } = e else { return None };
    let (Expr::Parens(inner), Expr::Real(n)) = (&args[0], &args[1]) else { return None };
    let u = first_angle(inner)?;
    let (s, c, flat) = parts(inner, &u)?;
    let wave = |f, k: i128| Some(call(f, shown(&rows::scaled(&u, (k, 1))?)?));
    let (sin, cos) = (wave("sin", 1)?, wave("cos", 1)?);
    let squared = power(cos.clone(), 2);
    match (n.as_str(), s, c, flat) {
        ("3", 1, 1 | -1, 0) if by.0 > 0 => {
            let half = rat(by.0, 2 * by.1)?;
            let (three, one) = (wave("cos", 3)?, times(3, cos));
            let turned = paren(if c > 0 { less(one, three) } else { less(three, one) });
            let (three, one) = (wave("sin", 3)?, times(3, sin));
            match half {
                (1, 1) => Some(plus(plus(three, one), turned)),
                (1, d) => Some(over(plus(three, plus(one, turned)), d)),
                _ => None,
            }
        }
        _ if by != ONE => None,
        ("4", 1, 1, 0) => {
            let front = minus(over(less(wave("cos", 4)?, real(3)), 2));
            Some(plus(front, times(2, wave("sin", 2)?)))
        }
        ("3", 2, 1, 0) => {
            let front = paren(plus(minus(paren(times(2, squared))), real(8)));
            let turned = less(times(12, cos.clone()), times(11, power(cos, 3)));
            Some(plus(product(front, sin), paren(turned)))
        }
        ("2", 2, 1, 0) => {
            let turned = paren(less(real(4), times(3, squared)));
            Some(plus(times(2, wave("sin", 2)?), turned))
        }
        ("3", 1 | -1, 0, 1) => {
            let turned = paren(less(real(4), times(3, squared.clone())));
            let front = if s > 0 { plus(minus(squared), real(4)) } else { less(squared, real(4)) };
            Some(plus(product(paren(front), sin), turned))
        }
        _ => None,
    }
}

/// `u` of the first `sin(u)` or `cos(u)`, if that has one part.
fn first_angle(e: &Expr) -> Option<Row> {
    let row = rows::read(e)?;
    let angle = row.keys().flat_map(Mono::keys).find_map(|k| match k {
        Kernel::Fun("sin" | "cos", a) => rows::outside(a.first()?),
        _ => None,
    })?;
    (angle.len() == 1).then_some(angle)
}

/// `(s, c, n)` of `s·sin(u) + c·cos(u) + n`.
fn parts(e: &Expr, u: &Row) -> Option<(i128, i128, i128)> {
    let mut out = (0, 0, 0);
    for (m, r) in rows::read(e)? {
        if r.1 != 1 {
            return None;
        }
        match m.iter().next() {
            None => out.2 = r.0,
            Some((Kernel::Fun(f, a), 1)) if m.len() == 1 && rows::outside(a.first()?)? == *u => {
                match *f {
                    "sin" => out.0 = r.0,
                    "cos" => out.1 = r.0,
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    Some(out)
}
