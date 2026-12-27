//! Exact roots of polynomials from degree 3 as Mathcad writes them: `x^n = c`, cubics by Cardano's formula and
//! `x⁴ + b·x² + c` (recordings, radicals.txt).

use crate::plain::{self, Factors, Rat, Sum, polynomial_with, rat, with_number};
use crate::simplest::{Form, by_degree, whole_numbers};
use crate::{Fricas, Task};
use hypatia_model::{Expr, Ident, Op};
use std::collections::BTreeMap;

pub(crate) fn whole(n: i128) -> Expr {
    if n < 0 {
        Expr::apply(Op::Neg, [Expr::real(n.unsigned_abs().to_string())])
    } else {
        Expr::real(n.to_string())
    }
}

fn paren(e: Expr) -> Expr {
    Expr::Parens(Box::new(e))
}

fn power(b: Expr, k: Rat) -> Expr {
    match k {
        (1, 1) => b,
        (1, 2) => Expr::apply(Op::Sqrt, [b]),
        (n, 1) => Expr::apply(Op::Pow, [b, whole(n)]),
        (n, d) => Expr::apply(Op::Pow, [b, Expr::apply(Op::Div, [whole(n), whole(d)])]),
    }
}

pub(crate) fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// A whole number times powers of whole numbers, of `e^(k·π·i)`, of `i` and of the root `T` of a cubic.
#[derive(Debug, Clone, PartialEq)]
struct Term {
    number: i128,
    roots: BTreeMap<i128, Rat>,
    i: bool,
    /// The angle of `e^(k·π·i)` as a part of `π`.
    turn: Rat,
    /// The exponent of `T` in thirds.
    thirds: i32,
    /// `a²`, behind the roots.
    names: Factors,
}

impl Term {
    fn new(number: i128) -> Self {
        Term {
            number,
            roots: BTreeMap::new(),
            i: false,
            turn: (0, 1),
            thirds: 0,
            names: Factors::new(),
        }
    }

    /// Times `base^k`; whole powers go into the number.
    fn root(mut self, base: i128, k: Rat) -> Option<Self> {
        if base == 1 {
            return Some(self);
        }
        let old = self.roots.remove(&base).unwrap_or((0, 1));
        let sum = rat(old.0 * k.1 + k.0 * old.1, old.1 * k.1)?;
        let up = sum.0.div_euclid(sum.1);
        self.number = self.number.checked_mul(base.checked_pow(up.try_into().ok()?)?)?;
        let rest = rat(sum.0 - up * sum.1, sum.1)?;
        if rest.0 != 0 {
            self.roots.insert(base, rest);
        }
        Some(self)
    }

    fn times_i(mut self) -> Self {
        self.i = true;
        self
    }

    fn negative(mut self) -> Self {
        self.number = -self.number;
        self
    }

    fn times(&self, by: i128) -> Option<Self> {
        let mut t = self.clone();
        t.number = t.number.checked_mul(by)?;
        Some(t)
    }

    /// Without its minus.
    fn show(&self, t: Option<&Expr>) -> Expr {
        let n = self.number.abs();
        let mut items: Vec<Expr> = vec![];
        for (b, k) in &self.roots {
            items.push(power(whole(*b), *k));
        }
        if !self.names.is_empty() {
            for (a, k) in &self.names {
                items.extend(plain::show_product(&Factors::from([(a.clone(), *k)]), (1, 1)));
            }
        }
        if self.turn.0 != 0 {
            let pi = Expr::id("π");
            let top = match self.turn.0 {
                1 => pi,
                k => Expr::apply(Op::Mult, [whole(k), pi]),
            };
            let top = Expr::apply(Op::Mult, [top, Expr::real("1i")]);
            let k = Expr::apply(Op::Div, [top, whole(self.turn.1)]);
            items.push(Expr::apply(Op::Pow, [Expr::id("e"), k]));
        }
        if self.i {
            items.push(Expr::real("1i"));
        }
        if let (Some(t), true) = (t, self.thirds != 0) {
            items.push(power(t.clone(), (self.thirds.into(), 3)));
        }
        if n != 1 || items.is_empty() {
            items.insert(0, whole(n));
        }
        items.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b])).unwrap_or_else(|| whole(1))
    }
}

/// The first term with its sign, the others behind it.
fn sum(terms: &[Term], t: Option<&Expr>) -> Expr {
    let items = terms.iter().map(|x| (x.number < 0, x.show(t))).collect();
    crate::simplest::joined_terms(items)
}

/// `above/below` without a common whole number.
fn fraction(mut above: Vec<Term>, mut below: Vec<Term>, t: Option<&Expr>) -> Expr {
    let g = above.iter().chain(&below).fold(0, |g, x| gcd(g, x.number)).max(1);
    above.iter_mut().chain(&mut below).for_each(|x| x.number /= g);
    if below == [Term::new(1)] {
        return sum(&above, t);
    }
    if let ([n], [d]) = (above.as_slice(), below.as_slice())
        && n.number < 0
        && *n == Term::new(n.number)
    {
        let size = Expr::apply(Op::Div, [whole(-n.number), d.show(t)]);
        return plain::negated(size);
    }
    // `−2^(2/3)/2`: the minus goes over the line.
    Expr::apply(Op::Div, [sum(&above, t), sum(&below, t)])
}

/// `n` as `k·m^(1/p)` with the largest `k`.
pub(crate) fn taken_out(n: i128, p: u32) -> (i128, i128) {
    let (mut k, mut m) = (1, n);
    let mut d = 2i128;
    while let Some(q) = d.checked_pow(p).filter(|q| *q <= m) {
        while m % q == 0 {
            m /= q;
            k *= d;
        }
        d += 1;
        if d > 100_000 {
            break;
        }
    }
    (k, m)
}

/// The solutions of `x^n = c`; `None` for what is not recorded.
fn nth_roots(n: u32, c: Rat) -> Option<Vec<Expr>> {
    nth_roots_over(n, c, 1)
}

/// The `n` numbers with `x^n = b`, each over `n`, with `minus` as `−r, −r·ω, −r·ω²`: what `LambertW` is
/// taken of for `x^n = b·e^x`.
pub(crate) fn roots_over(n: u32, b: Rat, minus: bool) -> Option<Vec<Expr>> {
    if n == 3 {
        return nth_roots_over(3, if minus { (-b.0, b.1) } else { b }, 3);
    }
    let count = i128::from(n);
    let ((k, p), (l, q)) = (taken_out(b.0, n), taken_out(b.1, n));
    let r = Term::new(k).root(p, (1, count))?.root(q, rat(count - 1, count)?)?;
    let below = Term::new(l.checked_mul(q)?.checked_mul(count)?);
    let r = if minus { r.negative() } else { r };
    let i = r.clone().times_i();
    let all = match n {
        2 => vec![r.clone(), r.negative()],
        4 => vec![r.clone(), i.clone(), r.negative(), i.negative()],
        _ => return None,
    };
    Some(all.into_iter().map(|t| fraction(vec![t], vec![below.clone()], None)).collect())
}

fn nth_roots_over(n: u32, c: Rat, by: i128) -> Option<Vec<Expr>> {
    let negative = c.0 < 0;
    let ((k, p), (l, q)) = (taken_out(c.0.checked_abs()?, n), taken_out(c.1, n));
    let l = l.checked_mul(by)?;
    let of = |t: Vec<Term>, b: Vec<Term>| fraction(t, b, None);
    let part = (1, i128::from(n));
    // `c^(1/n)` over a line without roots below it, and with them.
    let clean = Term::new(k).root(p, part)?.root(q, rat(i128::from(n) - 1, i128::from(n))?)?;
    let clean_below = Term::new(l.checked_mul(q)?);
    let sign = |t: Term, minus: bool| if minus { t.negative() } else { t };
    let mut out = vec![];
    match n {
        3 => {
            let above = Term::new(k).root(p, part)?;
            let below = Term::new(2 * l).root(q, part)?;
            let im = above.clone().root(3, (1, 2))?.times_i();
            out.push(of(vec![sign(clean, negative)], vec![clean_below]));
            for minus in [negative, !negative] {
                out.push(of(
                    vec![sign(im.clone(), minus), sign(above.clone(), !negative)],
                    vec![below.clone()],
                ));
            }
        }
        4 if negative && p == 1 && q == 1 => {
            // `(1 + i)·k/√2`
            let r = Term::new(k).root(2, (1, 2))?;
            let i = r.clone().times_i();
            for (a, b) in [(false, false), (false, true), (true, true), (true, false)] {
                out.push(of(vec![sign(i.clone(), a), sign(r.clone(), b)], vec![Term::new(2 * l)]));
            }
        }
        4 if negative && p == 4 && q == 1 && l == 1 => {
            for (a, b) in [(false, false), (true, false), (false, true), (true, true)] {
                let i = sign(Term::new(k).times_i(), a);
                out.push(of(vec![i, sign(Term::new(k), b)], vec![Term::new(1)]));
            }
        }
        4 | 6 if negative => {
            if q != 1 || l != 1 {
                return None;
            }
            // `(−2)^(1/4)`
            let r = clean.times(-1).filter(|t| t.number == -1)?;
            let base = r.roots.keys().next().copied().unwrap_or(1);
            let name = power(paren(whole(-base)), part);
            return with_root(n, &name);
        }
        4 => {
            let i = clean.clone().times_i();
            for t in [clean.clone(), i.clone(), clean.negative(), i.negative()] {
                out.push(of(vec![t], vec![clean_below.clone()]));
            }
        }
        6 | 8 if !negative => {
            let s = if n == 6 { 3 } else { 2 };
            let one = |x: &Term| if n == 6 { Some(x.clone()) } else { x.clone().root(2, (1, 2)) };
            let i = clean.clone().root(s, (1, 2))?.times_i();
            let two = clean_below.times(2)?;
            let r = clean_below.clone();
            let side = |minus| Some(sign(one(&clean)?, minus));
            let bottom = |minus: bool| -> Option<Vec<Term>> {
                let i = clean_below.clone().root(s, (1, 2))?.times_i();
                Some(vec![i, sign(one(&clean_below)?, minus)])
            };
            let up =
                |minus: bool| Some(of(vec![sign(clean.clone().times_i(), minus)], vec![r.clone()]));
            out.push(of(vec![i.clone(), side(true)?], vec![two.clone()]));
            if n == 8 {
                out.push(up(false)?);
            }
            out.push(of(vec![i, side(false)?], vec![two]));
            out.push(of(vec![clean.clone()], vec![r.clone()]));
            out.push(of(vec![clean.times(2)?], bottom(false)?));
            if n == 8 {
                out.push(up(true)?);
            }
            out.push(of(vec![clean.times(2)?], bottom(true)?));
            out.push(of(vec![clean.clone().negative()], vec![r.clone()]));
        }
        n if n >= 5 && (n % 2 == 1 || !negative) => {
            let most = (i128::from(n) - 1) / 2;
            for j in (-most..=most).rev() {
                let mut above = sign(clean.clone(), negative);
                let mut below = clean_below.clone();
                let turn = rat(2 * j.abs(), i128::from(n))?;
                if j > 0 {
                    above.turn = turn;
                } else if j < 0 {
                    below.turn = turn;
                }
                out.push(of(vec![above], vec![below]));
            }
            if n % 2 == 0 {
                out.push(of(vec![clean.negative()], vec![clean_below]));
            }
        }
        _ => return None,
    }
    Some(out)
}

/// `k·x` for the solutions of `x^n = c` in a system of equations, or `k/x`: there they go by their angle, and
/// those from degree 5 on have sine and cosine in them. `None` for what is not recorded.
pub(crate) fn in_a_system(n: u32, c: Rat, k: Rat, inverse: bool) -> Option<Vec<Expr>> {
    let ((a, p), (l, q)) = (taken_out(c.0, n), taken_out(c.1, n));
    if c.0 <= 0 || k.0 <= 0 || p == 1 && q == 1 {
        return None;
    }
    let count = i128::from(n);
    let part = (1, count);
    let of = |t: Vec<Term>, b: Vec<Term>| fraction(t, b, None);
    let number = |a: i128, b: i128| a.checked_mul(b).map(Term::new);
    let three = |x: &Term| Some(x.clone().root(3, (1, 2))?.times_i());
    let sign = |t: &Term, minus: bool| if minus { t.clone().negative() } else { t.clone() };
    if inverse {
        if n != 3 || q > 2 {
            return None;
        }
        let above = number(k.0, l)?.root(p, (2, 3))?;
        let below = number(k.1, a)?.times(p)?;
        let clean = of(vec![above.clone().root(q, part)?], vec![below.clone()]);
        let below = if q == 2 { below.root(2, (2, 3))? } else { below.times(2)? };
        let i = three(&above)?;
        let one = |minus| of(vec![sign(&i, minus), sign(&above, true)], vec![below.clone()]);
        return Some(vec![clean, one(true), one(false)]);
    }
    let clean_below = number(k.1, l)?.times(q)?;
    let clean = number(k.0, a)?.root(p, part)?.root(q, rat(count - 1, count)?)?;
    let above = number(k.0, a)?.root(p, part)?;
    let below = number(k.1, l)?.root(q, part)?;
    let mut out = vec![of(vec![clean.clone()], vec![clean_below.clone()])];
    match n {
        3 | 6 => {
            let (i, below) = (three(&above)?, below.times(2)?);
            let mut one = |i_minus, minus| {
                out.push(of(vec![sign(&i, i_minus), sign(&above, minus)], vec![below.clone()]));
            };
            if n == 3 {
                one(false, true);
                one(true, true);
            } else {
                one(false, false);
                one(false, true);
                one(true, true);
                one(true, false);
                out.insert(3, of(vec![clean.negative()], vec![clean_below]));
            }
        }
        4 => {
            let i = clean.clone().times_i();
            for t in [i.clone(), clean.negative(), i.negative()] {
                out.push(of(vec![t], vec![clean_below.clone()]));
            }
        }
        5 | 7 if k == (1, 1) && (q == 1 && l == 1 || above == Term::new(1) && l == 1) => {
            let mul = |a: Expr, b: Expr| Expr::apply(Op::Mult, [a, b]);
            for j in 1..count {
                let angle = Expr::apply(Op::Div, [mul(whole(2 * j), Expr::id("π")), whole(count)]);
                let of_angle = |f: &str| Expr::call(crate::output::function(f), [angle.clone()]);
                let (sine, cosine, i) = (of_angle("sin"), of_angle("cos"), Expr::real("1i"));
                out.push(if q == 1 {
                    let r = || above.show(None);
                    Expr::apply(Op::Plus, [mul(mul(r(), i), sine), mul(r(), cosine)])
                } else {
                    let sum = Expr::apply(Op::Plus, [mul(i, sine), cosine]);
                    Expr::apply(Op::Div, [sum, below.show(None)])
                });
            }
        }
        _ => return None,
    }
    Some(out)
}

/// The same with a root that stays as it is: `(−2)^(1/4)`, `a^(1/5)`.
/// `k·y^m` for the three solutions of `y³ = c`: the real one, then with `+√3·i` and `−√3·i`.
pub(crate) fn of_a_cube(c: Rat, k: Rat, m: i32) -> Option<Vec<Expr>> {
    let mul = |a: Rat, b: Rat| rat(a.0.checked_mul(b.0)?, a.1.checked_mul(b.1)?);
    if c.0 <= 0 || k.0 <= 0 {
        return None;
    }
    // `y^m` with `m` 1 or 2.
    let whole_steps = m.div_euclid(3);
    let mut k = k;
    for _ in 0..whole_steps.abs() {
        k = mul(k, if whole_steps > 0 { c } else { (c.1, c.0) })?;
    }
    let m = m.rem_euclid(3);
    if m == 0 {
        return None;
    }
    let ((p, above), (q, below)) = (taken_out(c.0, 3), taken_out(c.1, 3));
    // `y³ = 8` is no root.
    if above == 1 && below == 1 {
        return None;
    }
    for _ in 0..m {
        k = mul(k, (p, q))?;
    }
    let power = (i128::from(m), 3);
    let real = Term::new(k.0).root(above, power)?.root(below, (3 - power.0, 3))?;
    let down = if below == 1 { k.1 } else { k.1.checked_mul(below)? };
    let mut out = vec![fraction(vec![real], vec![Term::new(down)], None)];
    for plus in [m == 1, m == 2] {
        let r = Term::new(k.0).root(above, power)?;
        let i = r.clone().root(3, (1, 2))?.times_i();
        let i = if plus { i } else { i.negative() };
        let down = Term::new(k.1.checked_mul(2)?).root(below, power)?;
        out.push(fraction(vec![i, r.negative()], vec![down], None));
    }
    Some(out)
}

fn with_root(n: u32, r: &Expr) -> Option<Vec<Expr>> {
    let i = || Expr::real("1i");
    let mul = |a: Expr, b: Expr| Expr::apply(Op::Mult, [a, b]);
    let div = |a: Expr, b: Expr| Expr::apply(Op::Div, [a, b]);
    let neg = plain::negated;
    let sqrt3 = || mul(Expr::apply(Op::Sqrt, [whole(3)]), i());
    let letter = crate::simplest::has_name(r);
    Some(match n {
        3 => {
            let w = |minus: bool| {
                let s = if minus { neg(sqrt3()) } else { sqrt3() };
                let s = paren(Expr::apply(Op::Minus, [s, whole(1)]));
                div(mul(s, r.clone()), whole(2))
            };
            vec![r.clone(), w(false), w(true)]
        }
        4 => {
            let ri = if letter { mul(i(), r.clone()) } else { mul(r.clone(), i()) };
            vec![r.clone(), ri.clone(), neg(r.clone()), neg(ri)]
        }
        6 => {
            let rs = mul(mul(r.clone(), Expr::apply(Op::Sqrt, [whole(3)])), i());
            let above = |op| div(Expr::apply(op, [rs.clone(), r.clone()]), whole(2));
            let below = |op| div(mul(whole(2), r.clone()), Expr::apply(op, [sqrt3(), whole(1)]));
            vec![
                above(Op::Minus),
                above(Op::Plus),
                r.clone(),
                below(Op::Plus),
                below(Op::Minus),
                neg(r.clone()),
            ]
        }
        5 | 7 => {
            let e = |j: i128| Term { turn: (2 * j, n.into()), ..Term::new(1) }.show(None);
            let most = (i128::from(n) - 1) / 2;
            (-most..=most)
                .rev()
                .map(|j| match j {
                    0 => r.clone(),
                    j if j > 0 => mul(r.clone(), e(j)),
                    j => div(r.clone(), e(-j)),
                })
                .collect()
        }
        _ => return None,
    })
}

/// `x³ + a·x² + b·x + c = 0` without a rational solution.
fn cubic(a: Rat, b: Rat, c: Rat) -> Option<Vec<Expr>> {
    let mul = |x: Rat, y: Rat| rat(x.0.checked_mul(y.0)?, x.1.checked_mul(y.1)?);
    let add = |x: Rat, y: Rat| {
        rat(x.0.checked_mul(y.1)?.checked_add(y.0.checked_mul(x.1)?)?, x.1.checked_mul(y.1)?)
    };
    let shift = mul(a, (-1, 3))?;
    let p = add(b, mul(mul(a, a)?, (-1, 3))?)?;
    let q = add(add(mul(mul(mul(a, a)?, a)?, (2, 27))?, mul(mul(a, b)?, (-1, 3))?)?, c)?;
    if p.0 == 0 {
        // `(x − 1)³ = 2`
        let (k, m) = taken_out(q.0.checked_abs()?, 3);
        if q.0 > 0 || q.1 != 1 || shift.1 != 1 || shift.0 < 0 || m == 1 {
            return None;
        }
        let r = Term::new(k).root(m, (1, 3))?;
        let i = r.clone().root(3, (1, 2))?.times_i();
        let rest = Expr::apply(Op::Minus, [whole(2 * shift.0), r.show(None)]);
        let mut out = vec![sum(&[r, Term::new(shift.0)], None)];
        for minus in [false, true] {
            let i = if minus { plain::negated(i.show(None)) } else { i.show(None) };
            let above = Expr::apply(Op::Plus, [i, paren(rest.clone())]);
            out.push(Expr::apply(Op::Div, [above, whole(2)]));
        }
        return Some(out);
    }
    // `s³ = −q/2 + √(q²/4 + p³/27) = T/N`
    let half = mul(q, (-1, 2))?;
    let inside = add(mul(half, half)?, mul(mul(mul(p, p)?, p)?, (1, 27))?)?;
    // `√(q²/4 + p³/27)` is `√R/18`; what is left under the root of the numerator of `R` and of its
    // denominator are roots of their own.
    let r = mul(inside, (324, 1))?;
    let complex = r.0 < 0;
    let ((up, m), (down, s)) = (taken_out(r.0.checked_abs()?, 2), taken_out(r.1, 2));
    let below = down.checked_mul(s)?.checked_mul(18)?;
    let g = gcd(up, below);
    let (k, l) = (up / g, below / g);
    let n = l.checked_mul(half.1 / gcd(l, half.1))?;
    let (root, number) = (k * (n / l), half.0 * (n / half.1));
    // The largest cube in `N`, and what `T` and `N` have in common with it.
    let g = gcd(root, gcd(number, n));
    let (root, number, n) = (root / g, number / g, n / g);
    let (cube, n) = taken_out(n, 3);
    // Every number so far is over `cube`.
    let real = |r: Rat| Sum::from([(Factors::new(), r)]);
    let named = |r: Rat| if r.0 == 0 { Sum::new() } else { real(r) };
    if !complex && m == 1 && s == 1 {
        let v = root + number;
        let (k, m) = taken_out(v.checked_abs()?, 3);
        return numbers_only(rat(v.signum() * k, cube)?, m, n, shift, p);
    }
    let t = if complex && m == 1 && s == 1 {
        // `5 + 10i`
        let i = |k: i128| Expr::real(format!("{k}i"));
        if number == 0 {
            return None;
        }
        Expr::apply(Op::Plus, [whole(number), i(root)])
    } else {
        let front = Term::new(root).root(s, (1, 2))?;
        let e = if complex && m != 1 {
            // `5·(√19·i)`
            let i = Term::new(1).root(m, (1, 2))?.times_i().show(None);
            if front == Term::new(1) { i } else { Expr::apply(Op::Mult, [front.show(None), i]) }
        } else {
            let all = front.root(m, (1, 2))?;
            if complex { all.times_i().show(None) } else { all.show(None) }
        };
        crate::simplest::joined_terms(vec![(false, e), (number < 0, whole(number.abs()))])
    };
    // A name for the sum: shown in brackets below its exponent.
    cardano(&paren(t), cube, n, &named(shift), &named(p))
}

/// What a sum with fractions is over: a number and names.
fn denominator(s: &Sum) -> (i128, Factors) {
    let mut names = Factors::new();
    for (a, k) in s.keys().flatten().filter(|(_, k)| **k < 0) {
        let old = names.entry(a.clone()).or_insert(0);
        *old = (*old).max(-k);
    }
    (s.values().fold(1, |l, r| l / gcd(l, r.1) * r.1), names)
}

/// `x³ + a·x² + b·x + c = 0` with names in it, which may stand below a fraction line.
fn cubic_with_names(a: &Sum, b: &Sum, c: &Sum) -> Option<Vec<Expr>> {
    let times = |items: &[&Sum], k: Rat| -> Option<Sum> {
        let mut out = Sum::from([(Factors::new(), k)]);
        for s in items {
            let mut next = Sum::new();
            for (f, r) in s.iter() {
                next = plain::add(&next, &plain::times(&out, f, *r)?, 1)?;
            }
            out = next;
        }
        Some(out)
    };
    let sum =
        |parts: &[Sum]| parts.iter().try_fold(Sum::new(), |all, part| plain::add(&all, part, 1));
    let none = Factors::new();
    let r = sum(&[
        times(&[a, a, a, c], (12, 1))?,
        times(&[c, c], (81, 1))?,
        times(&[a, b, c], (-54, 1))?,
        times(&[b, b, b], (12, 1))?,
        times(&[a, a, b, b], (-3, 1))?,
    ])?;
    // `s³ = (3·√R + W)/54`
    let w = sum(&[times(&[a, b], (9, 1))?, times(&[a, a, a], (-2, 1))?, times(&[c], (-27, 1))?])?;
    if w.is_empty() || r.is_empty() {
        return None;
    }
    let ((down, r_names), (below, names)) = (denominator(&r), denominator(&w));
    let above = plain::times(&r, &r_names, (down, 1))?;
    // The denominator stays under the root beside names, else it is a root of its own.
    let (under, s, d) = if r_names.is_empty() {
        let (d, s) = taken_out(down, 2);
        (last_letter_first(&above)?, s, d * s)
    } else {
        let g = above.values().fold(down, |g, r| gcd(g, r.0));
        let above = plain::times(&above, &none, (1, g))?;
        let below = plain::show_product(&r_names, (down / g, 1))?;
        (Expr::apply(Op::Div, [plain::show(&above)?, below]), 1, 1)
    };
    let all = below / gcd(below, d) * d;
    let (front, n) = (3 * all / d, all.checked_mul(54)?);
    let w = plain::times(&w, &names, (all, 1))?;
    let g = w.values().fold(gcd(front, n), |g, r| gcd(g, r.0));
    let (w, front, n) = (plain::times(&w, &none, (1, g))?, front / g, n / g);
    let mut root = Term::new(front).root(s, (1, 2))?;
    root.names = names.clone();
    let under = Expr::apply(Op::Sqrt, [under]);
    let root =
        if root == Term::new(1) { under } else { Expr::apply(Op::Mult, [root.show(None), under]) };
    let less = w.values().all(|r| r.0 < 0);
    let mixed = !less && w.values().any(|r| r.0 < 0);
    let w = if less { plain::times(&w, &none, (-1, 1))? } else { w };
    let size = added_first(&w)?;
    let size = if less || mixed { in_brackets(size) } else { size };
    let t = Expr::apply(if less { Op::Minus } else { Op::Plus }, [root, size]);
    let shift = plain::times(a, &none, (-1, 3))?;
    let p = plain::add(b, &times(&[a, a], (-1, 3))?, 1)?;
    if names.is_empty() {
        let (cube, n) = taken_out(n, 3);
        return cardano(&paren(t), cube, n, &shift, &p);
    }
    let t = Expr::apply(Op::Div, [t, plain::show_product(&names, (n, 1))?]);
    cardano(&paren(t), 1, 1, &shift, &p)
}

/// `12·b³ + 36·a·b² + (12·a³ + 81)`: what is without the last letter keeps together.
fn last_letter_first(s: &Sum) -> Option<Expr> {
    let last = s.keys().filter_map(|f| f.keys().last()).max()?;
    let part = |with: bool| -> Sum {
        s.iter()
            .filter(|(f, _)| f.contains_key(last) == with)
            .map(|(f, r)| (f.clone(), *r))
            .collect()
    };
    let (with, without) = (part(true), part(false));
    if without.len() < 2 || without.values().any(|r| r.0 < 0) {
        return plain::show(s);
    }
    Some(Expr::apply(Op::Plus, [plain::show(&with)?, plain::show(&without)?]))
}

fn in_brackets(e: Expr) -> Expr {
    if matches!(e, Expr::Apply { op: Op::Plus | Op::Minus, .. }) { paren(e) } else { e }
}

/// `9·a − 2·a³ − 27`: what is added stands before what is taken off.
fn added_first(s: &Sum) -> Option<Expr> {
    let part = |minus: bool| -> Sum {
        s.iter().filter(|(_, r)| (r.0 < 0) == minus).map(|(f, r)| (f.clone(), *r)).collect()
    };
    let (more, less) = (part(false), part(true));
    if more.is_empty() || less.is_empty() {
        return plain::show(s);
    }
    let mut out = plain::show(&more)?;
    let less = plain::times(&less, &Factors::new(), (-1, 1))?;
    for (f, r) in plain::in_line(&less) {
        out = Expr::apply(Op::Minus, [out, plain::show_product(f, r)?]);
    }
    Some(out)
}

/// `x = shift + s·ω − p/(3·s·ω)` with `s = T^(1/3)/(cube·N^(1/3))`.
fn cardano(t: &Expr, cube: i128, n: i128, shift: &Sum, p: &Sum) -> Option<Vec<Expr>> {
    // `[T^(2/3) + shift·cube·N^(1/3)·T^(1/3) − (p/3)·cube²·N^(2/3)] / (cube·N^(1/3)·T^(1/3))`
    let middle = plain::times(shift, &Factors::new(), (cube, 1))?;
    let last = plain::times(p, &Factors::new(), (cube.checked_mul(cube)?.checked_neg()?, 3))?;
    let ((x, mut names), (y, more)) = (denominator(&middle), denominator(&last));
    let all = x / gcd(x, y) * y;
    for (a, k) in more {
        let old = names.entry(a).or_insert(0);
        *old = (*old).max(k);
    }
    let named = |k: i128| {
        let mut t = Term::new(k);
        t.names = names.clone();
        t
    };
    let below = all.checked_mul(cube)?;
    let terms = |s: &Sum, by: i128, k: Rat| -> Option<Vec<Term>> {
        let s = plain::times(s, &names, (1, 1))?;
        let mut all_terms: Vec<_> = s.iter().collect();
        all_terms.sort_by(|a, b| plain::by_letters(a.0, b.0));
        all_terms
            .into_iter()
            .map(|(f, r)| {
                let number = r.0.checked_mul(all / r.1)?.checked_mul(by)?;
                let mut t = Term::new(number).root(n, k)?;
                t.names = f.clone();
                Some(t)
            })
            .collect()
    };
    if middle.len() > 1 || last.is_empty() {
        return None;
    }
    let n1 = |k: i128| named(k).root(n, (1, 3));
    let i3 = |t: Term| Some(t.root(3, (1, 2))?.times_i());
    let mut out = vec![];
    for (which, by) in [(0, 1), (1, 2), (2, 2)] {
        // The parts with `T^(2/3)`, `T^(1/3)` and without it, and what is below.
        let mut square = vec![named(all)];
        let mut linear = terms(&middle, 1, (1, 3))?;
        let mut constant = terms(&last, if which == 2 { -by } else { by }, (2, 3))?;
        let mut under = vec![n1(below)?];
        if which > 0 {
            let s = if which == 1 { -1 } else { 1 };
            square = vec![i3(named(-all))?, named(s * all)];
            if let Some(m) = linear.pop() {
                linear = vec![i3(m.clone())?, m.times(s)?];
            }
            under = vec![i3(n1(below)?)?, n1(s * below)?];
        }
        let parts = [&mut square, &mut linear, &mut constant, &mut under];
        let g = parts.iter().flat_map(|x| x.iter()).fold(0, |g, x| gcd(g, x.number)).max(1);
        parts.into_iter().flatten().for_each(|x| x.number /= g);
        let front = |terms: &[Term], thirds: i32| -> Expr {
            let t = power(t.clone(), (thirds.into(), 3));
            match terms {
                [one] if *one == Term::new(1) => t,
                [one] => Expr::apply(Op::Mult, [one.show(None), t]),
                many => Expr::apply(Op::Mult, [paren(sum(many, None)), t]),
            }
        };
        let top = front(&square, 2);
        // `6·2^(2/3) − 2·2^(2/3)·a²`: what is added first.
        constant.sort_by_key(|x| x.number < 0);
        let several = constant.len() > 1;
        let minus = constant.iter().all(|x| x.number < 0);
        let mixed = !minus && constant.iter().any(|x| x.number < 0);
        if minus {
            constant.iter_mut().for_each(|x| x.number = -x.number);
        }
        let last = sum(&constant, None);
        let last =
            if several && (minus || mixed) && linear.is_empty() { paren(last) } else { last };
        let join = |op, a, b| Expr::apply(op, [a, b]);
        let above = if linear.is_empty() {
            join(if minus { Op::Minus } else { Op::Plus }, top, last)
        } else {
            // Behind the first part two others: along if both are added, else in brackets.
            // `(2^(1/3) − 2^(1/3)·√3·i)`, a number first if the root is taken off.
            let written = |terms: &[Term]| -> Expr {
                match terms {
                    [i, r] if i.number < 0 && r.number > 0 => {
                        let e = join(Op::Minus, r.show(None), i.show(None));
                        Expr::apply(Op::Mult, [paren(e), power(t.clone(), (1, 3))])
                    }
                    terms => front(terms, 1),
                }
            };
            if linear.iter().all(|x| x.number < 0) {
                let taken: Vec<Term> = linear.iter().map(|x| x.clone().negative()).collect();
                let l = written(&taken);
                if minus {
                    join(Op::Minus, top, paren(join(Op::Plus, l, last)))
                } else {
                    join(Op::Plus, top, paren(join(Op::Minus, last, l)))
                }
            } else {
                let l = written(&linear);
                if minus {
                    join(Op::Plus, top, paren(join(Op::Minus, l, last)))
                } else {
                    let last = if mixed { paren(last) } else { last };
                    join(Op::Plus, top, join(Op::Plus, l, last))
                }
            }
        };
        let below = front(&under, 1);
        out.push(Expr::apply(Op::Div, [above, below]));
    }
    Some(out)
}

/// `a·x⁶ + b·x³ + c = 0`: the three cube roots of each solution for `x³`.
fn cubes_of_two(a: Rat, b: Rat, c: Rat) -> Option<Vec<Expr>> {
    if a.1 != 1 || b.1 != 1 || c.1 != 1 {
        return None;
    }
    let (a, b, c) = (a.0, b.0, c.0);
    let inside = b.checked_mul(b)?.checked_sub(a.checked_mul(c)?.checked_mul(4)?)?;
    let (k, d) = taken_out(inside.checked_abs()?, 2);
    if d == 1 && inside > 0 || b == 0 {
        return None;
    }
    // `x³ = (u ± k·√d)/w`
    let g = gcd(gcd(k, b), 2 * a);
    let (u, k, w) = (-b / g, k / g, 2 * a / g);
    let (cube, w) = taken_out(w, 3);
    if cube != 1 {
        return None;
    }
    let mut out = vec![];
    for minus in [false, true] {
        let t = if d == 1 {
            // `1 + 2i`, `−2i + 1`
            let i = Expr::real(format!("{}{k}i", if minus { "-" } else { "" }));
            let (x, y) = if minus { (i, whole(u)) } else { (whole(u), i) };
            Expr::apply(Op::Plus, [x, y])
        } else {
            let r = Term::new(if minus { -k } else { k }).root(d, (1, 2))?;
            let r = if inside < 0 { r.times_i() } else { r };
            sum(&[r, Term::new(u)], None)
        };
        let root = power(paren(t), (1, 3));
        let times = |front: Expr, below: Expr| {
            Expr::apply(Op::Div, [Expr::apply(Op::Mult, [front, root.clone()]), below])
        };
        out.push(match w {
            1 => root.clone(),
            w => times(power(whole(w), (2, 3)), whole(w)),
        });
        for i in [1, -1] {
            let front = [Term::new(i).root(3, (1, 2))?.times_i(), Term::new(-1)];
            let below = Term::new(2).root(w, (1, 3))?.show(None);
            out.push(times(paren(sum(&front, None)), below));
        }
    }
    Some(out)
}

/// `T` is a number: `(2^(2/3) − 2)/2^(1/3)`; only where `s = −2^(1/3)` or the like and `p/3` a whole number.
fn numbers_only(k: Rat, m: i128, n: i128, shift: Rat, p: Rat) -> Option<Vec<Expr>> {
    if shift.0 != 0 || n != 1 || k.1 != 1 || p.1 != 1 || p.0 % 3 != 0 || k.0.abs() != 1 {
        return None;
    }
    let below = p.0 / 3 * k.0.signum();
    let square = Term::new(k.0.signum()).root(m, (2, 3))?;
    let _ = (square, below);
    // `s − (p/3)/s`: over `m^(1/3)`.
    let first = fraction(
        vec![Term::new(k.0).root(m, (2, 3))?, Term::new(-below)],
        vec![Term::new(1).root(m, (1, 3))?],
        None,
    );
    let i3 = |t: Term| Some(t.root(3, (1, 2))?.times_i());
    let m2 = |k: i128| Term::new(k).root(m, (2, 3));
    let under = |s: i128| -> Option<Expr> {
        let one = Term::new(1).root(m, (1, 3))?;
        Some(sum(&[i3(one.clone())?, one.times(s)?], None))
    };
    let mut out = vec![first];
    for s in [-1, 1] {
        // `(−√3·i ± 1)·s² ∓ 2·p/3`, by the sign of `s`.
        let a = i3(m2(-k.0)?)?;
        let b = m2(s * k.0)?;
        let c = Term::new(s * below * 2);
        let minus = |t: &Term| t.number < 0;
        let (x, y, z) = (a.show(None), b.show(None), c.show(None));
        let x = if minus(&a) { plain::negated(x) } else { x };
        let join = |op, a, b| Expr::apply(op, [a, b]);
        let above = match (minus(&b), minus(&c)) {
            (false, false) => join(Op::Plus, x, join(Op::Plus, y, z)),
            (true, true) => join(Op::Minus, x, paren(join(Op::Plus, y, z))),
            (false, true) => join(Op::Plus, x, paren(join(Op::Minus, y, z))),
            (true, false) => join(Op::Plus, x, paren(join(Op::Minus, z, y))),
        };
        out.push(Expr::apply(Op::Div, [above, under(s)?]));
    }
    Some(out)
}

/// `x⁴ + b·x² + c = 0` with whole numbers, that has no rational factor.
fn biquadratic(b: i128, c: i128) -> Option<Vec<Expr>> {
    let inside = b.checked_mul(b)?.checked_sub(c.checked_mul(4)?)?;
    let (k, d) = taken_out(inside.checked_abs()?, 2);
    if d == 1 && inside > 0 {
        return None;
    }
    // `x² = (u ± k·√d)/w`
    let g = if k % 2 == 0 && b % 2 == 0 { 2 } else { 1 };
    let (u, k, w) = (-b / g, k / g, 2 / g);
    let real = inside > 0;
    let mut out = vec![];
    for minus in [false, true] {
        let size = Term::new(k).root(d, (1, 2))?;
        let size = if real { size } else { size.times_i() };
        // Below 0 with the root taken off: `i·√(√5 + 3)`.
        let value = u as f64 - k as f64 * (d as f64).sqrt();
        let turned = minus && real && value < 0.0;
        let (first, number) = match (minus, turned) {
            (_, true) => (size, -u),
            (true, false) => (size.negative(), u),
            _ => (size, u),
        };
        let terms = if number == 0 { vec![first] } else { vec![first, Term::new(number)] };
        let root = Expr::apply(Op::Sqrt, [sum(&terms, None)]);
        let i = || Expr::real("1i");
        let front = match (w, turned) {
            (2, false) => Some(Expr::apply(Op::Sqrt, [whole(2)])),
            (2, true) => Some(Expr::apply(Op::Mult, [Expr::apply(Op::Sqrt, [whole(2)]), i()])),
            (_, true) => Some(i()),
            _ => None,
        };
        let e = match front {
            Some(f) => Expr::apply(Op::Mult, [f, root]),
            None => root,
        };
        for minus in [false, true] {
            let e = if minus { plain::negated(e.clone()) } else { e.clone() };
            out.push(if w == 2 { Expr::apply(Op::Div, [e, whole(2)]) } else { e });
        }
    }
    Some(out)
}

/// `(x + h)⁴ = c` multiplied out.
fn shifted_fourth(c: &[Rat]) -> Option<Vec<Expr>> {
    let mul = |x: Rat, y: Rat| rat(x.0.checked_mul(y.0)?, x.1.checked_mul(y.1)?);
    let h = mul(c[3], (1, 4))?;
    let h2 = mul(h, h)?;
    if h.0 == 0 || c[2] != mul(h2, (6, 1))? || c[1] != mul(mul(h2, h)?, (4, 1))? {
        return None;
    }
    let (h4, a) = (mul(h2, h2)?, c[0]);
    let top = h4.0.checked_mul(a.1)?.checked_sub(a.0.checked_mul(h4.1)?)?;
    let r = rat(top, h4.1.checked_mul(a.1)?)?;
    if r.0 <= 0 {
        return None;
    }
    // `√r = k·√d/w`, and in front of both parts `1/√(2·w/k) = f·√s/t`.
    let (k, d) = taken_out(r.0.checked_mul(r.1)?, 2);
    if d == 1 {
        return None;
    }
    let half = rat(k, r.1.checked_mul(2)?)?;
    let (f, s) = taken_out(half.0.checked_mul(half.1)?, 2);
    let front = rat(f, half.1)?;
    let i = Term::new(1).root(d, (1, 2))?.times_i().show(None);
    let inner = Expr::apply(Op::Sqrt, [plain::negated(i)]);
    let outer = power(Expr::real(format!("(-{d})")), (1, 4));
    let shift = rat(-h.0, h.1)?;
    let apart = front.1 != 1 && shift.1 == 1;
    let below = if apart { front.1 } else { front.1 / gcd(front.1, shift.1) * shift.1 };
    let size = front.0 * (below / front.1);
    let number = if apart { shift.0 } else { shift.0 * (below / shift.1) };
    let join = |items: Vec<Expr>| {
        items.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b])).unwrap_or_else(|| whole(1))
    };
    let root = |n: i128| (n != 1).then(|| Expr::apply(Op::Sqrt, [whole(n)]));
    let times = || (size != 1).then(|| whole(size));
    let first = {
        let front: Vec<Expr> = times().into_iter().chain(root(s)).collect();
        join(if front.is_empty() { vec![inner] } else { vec![join(front), inner] })
    };
    let second = join(times().into_iter().chain([outer]).chain(root(s)).collect());
    let plus = |a: Expr, minus: bool, b: Expr| {
        Expr::apply(if minus { Op::Minus } else { Op::Plus }, [a, b])
    };
    let over = |e: Expr| if below == 1 { e } else { Expr::apply(Op::Div, [e, whole(below)]) };
    let add = |e: Expr, n: i128| plus(e, n < 0, whole(n.abs()));
    let mut out = vec![];
    for (a, b) in [(false, false), (true, false), (false, true), (true, true)] {
        out.push(if apart && a && b {
            let all = over(plus(first.clone(), false, second.clone()));
            add(Expr::apply(Op::Neg, [all]), number)
        } else {
            let x = if a { plain::negated(first.clone()) } else { first.clone() };
            if apart {
                add(over(plus(x, b, second.clone())), number)
            } else {
                // Taken off, the number changes its sign inside.
                let rest = add(second.clone(), if b { -number } else { number });
                over(plus(x, b, paren(rest)))
            }
        });
    }
    Some(out)
}

/// The sides of an equation as one polynomial that is to be 0.
pub(crate) fn as_zero(e: &Expr) -> Option<Sum> {
    match e {
        Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
            plain::add(&polynomial_with(&args[0], true)?, &polynomial_with(&args[1], true)?, -1)
        }
        e => polynomial_with(e, true),
    }
}

/// The coefficients of a polynomial in `v` alone, the constant one first.
pub(crate) fn coefficients(s: &Sum, v: &Ident) -> Option<Vec<Sum>> {
    let id = Expr::Id { name: v.clone(), label: None, contextual: false };
    let x = polynomial_with(&id, true)?.keys().next()?.keys().next()?.clone();
    let mut out: Vec<Sum> = vec![];
    for (f, r) in s {
        let mut f = f.clone();
        let k = usize::try_from(f.remove(&x).unwrap_or(0)).ok()?;
        while out.len() <= k {
            out.push(Sum::new());
        }
        out[k].insert(f, *r);
    }
    Some(out)
}

pub(crate) fn numbers(c: &[Sum]) -> Option<Vec<Rat>> {
    c.iter()
        .map(|s| match s.len() {
            0 => Some((0, 1)),
            1 => s.get(&Factors::new()).copied(),
            _ => None,
        })
        .collect()
}

fn quotient(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.1)?, a.1.checked_mul(b.0)?)
}

/// The solutions of one factor from degree 3 on.
fn of_factor(c: &[Rat]) -> Option<Vec<Expr>> {
    let n = c.len() - 1;
    let lead = c[n];
    let monic: Vec<Rat> = c.iter().map(|r| quotient(*r, lead)).collect::<Option<_>>()?;
    let zero = |k: usize| monic[k].0 == 0;
    if (1..n).all(zero) {
        return nth_roots(n.try_into().ok()?, (monic[0].0.checked_neg()?, monic[0].1));
    }
    match n {
        3 => cubic(monic[2], monic[1], monic[0]),
        4 if zero(1) && zero(3) && monic.iter().all(|r| r.1 == 1) => {
            biquadratic(monic[2].0, monic[0].0)
        }
        4 => shifted_fourth(&monic),
        6 if zero(1) && zero(2) && zero(4) && zero(5) && lead.0 > 0 => {
            cubes_of_two(lead, c[3], c[0])
        }
        _ => None,
    }
}

impl Fricas {
    /// The exact solutions of a polynomial equation that has a factor of degree 3 or more; `None` if there
    /// is none or one without a form.
    pub(crate) fn exact_roots(&mut self, e: &Expr, v: &Ident) -> Result<Option<Vec<Expr>>, String> {
        let Some(s) = as_zero(e) else { return Ok(None) };
        let Some(c) = coefficients(&s, v).filter(|c| c.len() > 3) else { return Ok(None) };
        let Some(numbers_) = numbers(&c) else { return self.root_of_a_name(&c) };
        // `x^n = c` as a whole, even if it has factors.
        let n = numbers_.len() - 1;
        if n != 4 && n != 3 && (1..n).all(|k| numbers_[k].0 == 0) && numbers_[0].0 != 0 {
            return Ok(of_factor(&numbers_));
        }
        if numbers_[0].0 != 0
            && (n == 3 || n == 4)
            && (1..n).all(|k| numbers_[k].0 == 0)
            && let Some(c) = quotient(numbers_[0], numbers_[n])
            && (n == 3 || c.0 > 0)
        {
            return Ok(of_factor(&numbers_));
        }
        let one = Sum::from([(Factors::new(), (1, 1))]);
        let Some((whole, _)) = whole_numbers(&s, &one) else { return Ok(None) };
        let Some(p) = self.factors(&whole)? else { return Ok(None) };
        let Some(factors) = by_degree(&Form::Product(p)) else { return Ok(None) };
        let quadratics = factors.iter().filter(|f| degree(f) == 2).count();
        if factors.iter().all(|f| degree(f) < 3) && quadratics < 2 {
            return Ok(None);
        }
        let mut out = vec![];
        for f in &factors {
            if degree(f) < 3 {
                let Some(e) = plain::show(f) else { return Ok(None) };
                match self.evaluate(&e, &Task::Solve(Some(v.clone())))? {
                    Expr::Sequence(all) => out.extend(all),
                    one => out.push(one),
                }
                continue;
            }
            let c = coefficients(f, v).and_then(|c| numbers(&c));
            match c.and_then(|c| of_factor(&c)) {
                Some(all) => out.extend(all),
                // Other quartics only as decimals.
                None if degree(f) == 4 => {
                    let Some(e) = plain::show(f) else { return Ok(None) };
                    let mut names = crate::Names::default();
                    let text = names.translate(&e)?;
                    let v = names.name(v);
                    match self.all_roots(&text, &v, crate::DIGITS as usize, 4..=4)? {
                        Some(all) => out.extend(all),
                        None => return Ok(None),
                    }
                }
                None => return Ok(None),
            }
        }
        Ok(Some(out))
    }

    /// `x³ = a`
    fn root_of_a_name(&mut self, c: &[Sum]) -> Result<Option<Vec<Expr>>, String> {
        let n = c.len() - 1;
        let one = c[n].len() == 1 && c[n].get(&Factors::new()) == Some(&(1, 1));
        if n == 3 && !c[0].is_empty() && !(c[1].is_empty() && c[2].is_empty()) && c[3].len() == 1 {
            let made = || {
                let (f, r) = c[3].iter().next()?;
                let one_over: Factors = f.iter().map(|(a, k)| (a.clone(), -k)).collect();
                let over = |s: &Sum| plain::times(s, &one_over, rat(r.1, r.0)?);
                cubic_with_names(&over(&c[2])?, &over(&c[1])?, &over(&c[0])?)
            };
            return Ok(made());
        }
        if !one || (1..n).any(|k| !c[k].is_empty()) || c[0].len() != 1 {
            return Ok(None);
        }
        let made = || {
            let (f, r) = c[0].iter().next()?;
            let name =
                f.iter().next().filter(|(_, k)| **k == 1 && f.len() == 1 && *r == (-1, 1))?;
            let base = plain::show(&Sum::from([(Factors::from([(name.0.clone(), 1)]), (1, 1))]))?;
            let n = u32::try_from(n).ok()?;
            with_root(n, &power(base, (1, n.into())))
        };
        Ok(made())
    }
}

fn degree(s: &Sum) -> i32 {
    s.keys().map(|f| f.values().sum()).max().unwrap_or(0)
}

/// Whether `e` is a number that is not real, or may be one.
pub(crate) fn with_i(e: &Expr) -> bool {
    match e {
        Expr::Real(s) => hypatia_model::imag_literal(s).is_some(),
        Expr::Parens(a) => with_i(a),
        // `(−2)^(1/4)`
        Expr::Apply { op: Op::Pow, args }
            if with_number(&args[0]).is_some_and(|r| r.0 < 0)
                && with_number(&args[1]).is_some_and(|r| r.1 != 1) =>
        {
            true
        }
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(with_i),
        _ => false,
    }
}

/// `(√3·i)/2 − 1/2` for `(√3·i − 1)/2`: a complex number after `expand`.
pub(crate) fn taken_apart(e: &Expr) -> Expr {
    fn terms(e: &Expr, minus: bool, out: &mut Vec<(bool, Expr)>) {
        match e {
            Expr::Parens(a) => terms(a, minus, out),
            Expr::Apply { op: op @ (Op::Plus | Op::Minus), args } if args.len() == 2 => {
                terms(&args[0], minus, out);
                terms(&args[1], minus != (*op == Op::Minus), out);
            }
            Expr::Apply { op: Op::Neg, args } => terms(&args[0], !minus, out),
            e => out.push((minus, e.clone())),
        }
    }
    let Expr::Apply { op: Op::Div, args } = e else { return e.clone() };
    let mut all = vec![];
    terms(&args[0], false, &mut all);
    let over = |e: Expr| Expr::apply(Op::Div, [e, args[1].clone()]);
    crate::simplest::joined_terms(all.into_iter().map(|(m, e)| (m, over(e))).collect())
}

/// The four numbers with a fourth power below 0.
pub(crate) fn fourth_roots_of_negative(e: &Expr, v: &Ident) -> Option<Vec<Expr>> {
    let c = numbers(&coefficients(&as_zero(e)?, v)?).filter(|c| c.len() == 5)?;
    let c = (1..4).all(|k| c[k].0 == 0).then(|| quotient(c[0], c[4]))?.filter(|c| c.0 > 0)?;
    let below = Expr::apply(Op::Div, [whole(-c.0), whole(c.1)]);
    with_root(4, &power(paren(below), (1, 4)))
}

/// `x⁵ = 2`: an equation of two products.
pub(crate) fn two_terms(e: &Expr) -> bool {
    as_zero(e).is_some_and(|s| {
        s.len() == 2
            && s.contains_key(&Factors::new())
            && degree(&s) > 2
            && with_number(e).is_none()
    })
}
