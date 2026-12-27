//! Exact fractions of polynomials over names, roots, `i` and functions ("kernels"), and the way Mathcad
//! writes them: gathered by the last kernel, again and again. Everything the transforms give goes
//! through here (recordings, set 23).

use crate::plain::{self, Rat, rat};
use crate::simplest::decimal_text;
use hypatia_model::{Expr, Ident, Label, Op};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// [`plain::sortable`], but `δ` is behind the other names in what the transforms give.
pub(crate) fn sortable(id: &Ident) -> String {
    if id.base == "δ" && id.sub.is_none() { id.base.clone() } else { plain::sortable(id) }
}

/// The name under a root.
fn halves(k: &Kernel) -> Option<Kernel> {
    let Kernel::Surd(q) = k else { return None };
    let (one, r) = q.n.iter().next().filter(|_| is_one(&q.d) && q.n.len() == 1)?;
    one.keys().next().filter(|_| one.len() == 1 && *r == (1, 1)).cloned()
}

/// What a product is made of. The order is the one products are written in; sums run the other way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kernel {
    /// `√3`, or `√3·1i` as one thing for `-3`; `-1` is an `i` that stands in front.
    Root(i128),
    /// A name as [`plain::sortable`] has it.
    Name(String),
    I,
    /// The root of something with a name or `π` in it.
    Surd(Box<Frac>),
    /// A function of its arguments. `Δ(2, t)` has the 2 last: the argument decides the order.
    Fun(&'static str, Vec<Frac>),
    /// `2^n`: something to the power of a name.
    Power(Box<Frac>, String),
}

/// `e^x` that was typed below a fraction line, where it stays.
pub(crate) const EXP_BELOW: &str = "exp/";
/// A sum that stays together as a factor.
pub(crate) const BRACKET: &str = "()";
/// Something to the power of a formula: `x^(m + 1)`.
pub(crate) const POWER: &str = "^";

pub(crate) type Mono = BTreeMap<Kernel, i32>;
pub(crate) type Poly = BTreeMap<Mono, Rat>;

/// In lowest terms, the denominator without `i` and roots of numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Frac {
    pub n: Poly,
    pub d: Poly,
}

impl Kernel {
    /// How many functions and roots are inside of each other: those with more come later.
    fn depth(&self) -> u8 {
        let of =
            |f: &Frac| f.n.keys().chain(f.d.keys()).flat_map(|m| m.keys()).map(Kernel::depth).max();
        match self {
            Kernel::Surd(q) | Kernel::Power(q, _) => 1 + of(q).unwrap_or(0),
            // A sum in brackets is as deep as what is in it.
            Kernel::Fun(BRACKET, a) => a.iter().filter_map(of).max().unwrap_or(0),
            Kernel::Fun(_, a) => 1 + a.iter().filter_map(of).max().unwrap_or(0),
            _ => 0,
        }
    }

    pub(crate) fn rank(&self) -> (u8, &str) {
        match self {
            Kernel::Root(_) => (0, ""),
            Kernel::Name(_) => (1, ""),
            Kernel::I => (2, ""),
            // `√t` and `√π` are behind the names, `√(cos(1)² − 1)` behind `cos(1)`.
            Kernel::Surd(_) if halves(self).is_some_and(|k| k != Kernel::Name("π".into())) => {
                (1, "\u{1}")
            }
            Kernel::Surd(q) if !q.has(&|k| matches!(k, Kernel::Name(n) if n != "π")) => {
                (1, if self.depth() > 1 { "~" } else { "\u{2}" })
            }
            Kernel::Surd(_) if self.depth() == 1 => (3, ""),
            Kernel::Surd(_) => (3 + self.depth(), ""),
            // `cos(1)` is a constant.
            Kernel::Fun(f @ ("sin" | "cos" | "sinh" | "cosh" | "exp" | "ln"), a)
                if a.iter().all(|a| a.as_number().is_some()) =>
            {
                (1, f)
            }
            Kernel::Fun(BRACKET, a) => {
                // `sin(x)·(x/2 + 1)`, `(2·x − 4)·(1/2 + x)`
                let below = as_number(&a[0].d).unwrap_or((1, 1));
                let broken = |r: &Rat| r.1 * below.0 != 0 && r.0 * below.1 % (r.1 * below.0) != 0;
                if a[0].n.iter().any(|(m, r)| !m.is_empty() && broken(r)) {
                    (5 + self.depth(), "~")
                } else if a[0].n.get(&Mono::new()).is_some_and(broken) {
                    (3 + self.depth(), "~~")
                } else {
                    (3 + self.depth(), "~")
                }
            }
            Kernel::Fun(crate::complex::NUMBER, _) => (0, "i"),
            Kernel::Fun(EXP_BELOW, _) => (3 + self.depth(), "exp"),
            Kernel::Fun(POWER, _) => (3 + self.depth(), "power"),
            // Before the powers.
            Kernel::Fun("Γ", _) => (3 + self.depth(), "gamma"),
            Kernel::Fun(f, _) => (3 + self.depth(), f),
            Kernel::Power(..) => (3 + self.depth(), "power"),
        }
    }

    /// Its square, for what is no letter.
    fn square(&self) -> Option<Poly> {
        match self {
            Kernel::Root(n) => Some(number((*n, 1))),
            Kernel::I => Some(number((-1, 1))),
            Kernel::Surd(q) => scale(&q.n, turned(as_number(&q.d)?)?),
            _ => None,
        }
    }
}

impl Ord for Kernel {
    fn cmp(&self, other: &Self) -> Ordering {
        let inside = || match (self, other) {
            (Kernel::Root(a), Kernel::Root(b)) => a.cmp(b),
            (Kernel::Name(a), Kernel::Name(b)) => a.cmp(b),
            (Kernel::Surd(a), Kernel::Surd(b)) => a.compare(b),
            (Kernel::Fun(_, a), Kernel::Fun(_, b)) => a
                .iter()
                .zip(b)
                .map(|(a, b)| a.compare(b))
                .find(|o| o.is_ne())
                .unwrap_or(a.len().cmp(&b.len())),
            (Kernel::Power(a, n), Kernel::Power(b, m)) => a.compare(b).then(n.cmp(m)),
            _ => Ordering::Equal,
        };
        self.rank().cmp(&other.rank()).then_with(inside)
    }
}

impl PartialOrd for Kernel {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub(crate) fn plus(a: Rat, b: Rat) -> Option<Rat> {
    let top = a.0.checked_mul(b.1)?.checked_add(b.0.checked_mul(a.1)?)?;
    rat(top, a.1.checked_mul(b.1)?).or((top == 0).then_some((0, 1)))
}

pub(crate) fn by(a: Rat, b: Rat) -> Option<Rat> {
    if a.0 == 0 || b.0 == 0 {
        return Some((0, 1));
    }
    rat(a.0.checked_mul(b.0)?, a.1.checked_mul(b.1)?)
}

pub(crate) fn turned(a: Rat) -> Option<Rat> {
    rat(a.1, a.0).filter(|_| a.0 != 0)
}

pub(crate) fn number(r: Rat) -> Poly {
    if r.0 == 0 { Poly::new() } else { Poly::from([(Mono::new(), r)]) }
}

pub(crate) fn is_one(p: &Poly) -> bool {
    as_number(p) == Some((1, 1))
}

/// The number a polynomial is, if it is one.
pub(crate) fn as_number(p: &Poly) -> Option<Rat> {
    match p.iter().next() {
        None => Some((0, 1)),
        Some((m, r)) if p.len() == 1 && m.is_empty() => Some(*r),
        _ => None,
    }
}

pub(crate) fn add(a: &Poly, b: &Poly) -> Option<Poly> {
    let mut out = a.clone();
    for (m, r) in b {
        let sum = plus(out.get(m).copied().unwrap_or((0, 1)), *r)?;
        if sum.0 == 0 {
            out.remove(m);
        } else {
            out.insert(m.clone(), sum);
        }
    }
    Some(out)
}

pub(crate) fn scale(a: &Poly, r: Rat) -> Option<Poly> {
    if r.0 == 0 {
        return Some(Poly::new());
    }
    a.iter().map(|(m, c)| Some((m.clone(), by(*c, r)?))).collect()
}

pub(crate) fn negated(a: &Poly) -> Poly {
    a.iter().map(|(m, r)| (m.clone(), (-r.0, r.1))).collect()
}

pub(crate) fn joined(a: &Mono, b: &Mono) -> Mono {
    let mut out = a.clone();
    for (k, e) in b {
        let sum = out.get(k).copied().unwrap_or(0) + e;
        if sum == 0 {
            out.remove(k);
        } else {
            out.insert(k.clone(), sum);
        }
    }
    out
}

pub(crate) fn mul(a: &Poly, b: &Poly) -> Option<Poly> {
    let mut out = Poly::new();
    for (m, r) in a {
        let part: Poly =
            b.iter().map(|(n, s)| Some((joined(m, n), by(*r, *s)?))).collect::<Option<_>>()?;
        out = add(&out, &part)?;
    }
    Some(out)
}

fn power(a: &Poly, k: i32) -> Option<Poly> {
    (0..k).try_fold(number((1, 1)), |acc, _| reduced(&mul(&acc, a)?))
}

/// `i² = −1`, `(√3)² = 3`.
pub(crate) fn reduced(p: &Poly) -> Option<Poly> {
    let mut out = Poly::new();
    let mut again = false;
    for (m, r) in p {
        match m.iter().find(|(k, e)| **e >= 2 && k.square().is_some()) {
            None => out = add(&out, &Poly::from([(m.clone(), *r)]))?,
            Some((k, e)) => {
                again = true;
                let mut rest = m.clone();
                rest.remove(k);
                if e % 2 == 1 {
                    rest.insert(k.clone(), 1);
                }
                let value = k.square()?;
                let mut part = Poly::from([(rest, *r)]);
                for _ in 0..e / 2 {
                    part = mul(&part, &value)?;
                }
                out = add(&out, &part)?;
            }
        }
    }
    if again { reduced(&out) } else { Some(out) }
}

/// Which product comes first: the one with more of the last kernel.
pub(crate) fn first(a: &Mono, b: &Mono) -> Ordering {
    let (mut x, mut y) = (a.iter().rev().peekable(), b.iter().rev().peekable());
    loop {
        match (x.peek(), y.peek()) {
            (None, None) => return Ordering::Equal,
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (Some((k, e)), Some((l, f))) => match k.cmp(l).then(e.cmp(f)) {
                Ordering::Equal => {
                    x.next();
                    y.next();
                }
                o => return o,
            },
        }
    }
}

pub(crate) fn leading(p: &Poly) -> Option<(&Mono, Rat)> {
    p.iter().max_by(|a, b| first(a.0, b.0)).map(|(m, r)| (m, *r))
}

pub(crate) fn main(p: &Poly) -> Option<&Kernel> {
    p.keys().filter_map(|m| m.keys().next_back()).max()
}

/// The coefficients of the powers of `k`.
pub(crate) fn by_power(p: &Poly, k: &Kernel) -> BTreeMap<i32, Poly> {
    let mut out: BTreeMap<i32, Poly> = BTreeMap::new();
    for (m, r) in p {
        let mut m = m.clone();
        let e = m.remove(k).unwrap_or(0);
        out.entry(e).or_default().insert(m, *r);
    }
    out
}

pub(crate) fn gcd_of(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd_of(b, a % b) }
}

/// What makes the numbers of `all` whole and without a common divisor.
pub(crate) fn whole(all: &[&Poly]) -> Option<Rat> {
    let numbers = || all.iter().flat_map(|p| p.values());
    let mut below = 1i128;
    for r in numbers() {
        below = below.checked_mul(r.1 / gcd_of(below, r.1))?;
    }
    let mut common = 0;
    for r in numbers() {
        common = gcd_of(common, r.0.checked_mul(below / r.1)?);
    }
    if common == 0 { Some((1, 1)) } else { rat(below, common) }
}

fn primitive(p: &Poly) -> Option<Poly> {
    scale(p, whole(&[p])?)
}

/// `a / b`, if that goes.
pub(crate) fn divided(a: &Poly, b: &Poly) -> Option<Option<Poly>> {
    if let Some(r) = as_number(b) {
        return Some(Some(scale(a, turned(r)?)?));
    }
    let (lead, r) = leading(b)?;
    let mut rest = a.clone();
    let mut out = Poly::new();
    while let Some((m, c)) = leading(&rest) {
        let inverse: Mono = lead.iter().map(|(k, e)| (k.clone(), -e)).collect();
        let q = joined(m, &inverse);
        if q.values().any(|e| *e < 0) {
            return Some(None);
        }
        let q = Poly::from([(q, by(c, turned(r)?)?)]);
        rest = add(&rest, &negated(&mul(&q, b)?))?;
        out = add(&out, &q)?;
    }
    Some(Some(out))
}

/// The greatest common divisor (numbers left out).
pub(crate) fn common(a: &Poly, b: &Poly) -> Option<Poly> {
    if a.is_empty() || b.is_empty() {
        return primitive(if a.is_empty() { b } else { a });
    }
    let (Some(x), Some(y)) = (main(a), main(b)) else { return Some(number((1, 1))) };
    let k = x.max(y).clone();
    let content = |p: &Poly| {
        by_power(p, &k).values().try_fold(Poly::new(), |g, c| {
            if as_number(&g).is_some_and(|r| r.0 != 0) { Some(g) } else { common(&g, c) }
        })
    };
    let (ca, cb) = (content(a)?, content(b)?);
    let g = common(&ca, &cb)?;
    let (mut pa, mut pb) = (divided(a, &ca)??, divided(b, &cb)??);
    let degree = |p: &Poly| by_power(p, &k).keys().next_back().copied().unwrap_or(0);
    if degree(&pa) < degree(&pb) {
        std::mem::swap(&mut pa, &mut pb);
    }
    while degree(&pb) > 0 {
        let mut r = pa.clone();
        let lead = by_power(&pb, &k).pop_last()?;
        while !r.is_empty() && degree(&r) >= lead.0 {
            let top = by_power(&r, &k).pop_last()?;
            let shift = if top.0 > lead.0 {
                Mono::from([(k.clone(), top.0 - lead.0)])
            } else {
                Mono::new()
            };
            let less = mul(&mul(&top.1, &Poly::from([(shift, (1, 1))]))?, &pb)?;
            r = primitive(&add(&mul(&lead.1, &r)?, &negated(&less))?)?;
        }
        if r.is_empty() {
            return primitive(&mul(&g, &pb)?);
        }
        let c = content(&r)?;
        pa = pb;
        pb = divided(&r, &c)??;
    }
    primitive(&g)
}

impl Frac {
    pub fn new(n: Poly, d: Poly) -> Option<Self> {
        let (mut n, mut d) = (reduced(&n)?, reduced(&d)?);
        if d.is_empty() {
            return None;
        }
        // No `i` and no roots of numbers below the line.
        let numeric = |k: &&Kernel| matches!(k, Kernel::Root(_) | Kernel::I);
        while let Some(k) = d.keys().flat_map(|m| m.keys()).find(numeric).cloned() {
            let parts = by_power(&d, &k);
            let turned =
                negated(&mul(parts.get(&1)?, &Poly::from([(Mono::from([(k, 1)]), (1, 1))]))?);
            let other = match parts.get(&0) {
                Some(p) => add(p, &turned)?,
                None => turned,
            };
            n = reduced(&mul(&n, &other)?)?;
            d = reduced(&mul(&d, &other)?)?;
            if d.is_empty() {
                return None;
            }
        }
        if as_number(&d).is_none() {
            // Each part of `n` beside its roots, as `d` has none.
            let mut parts: BTreeMap<Mono, Poly> = BTreeMap::new();
            for (m, r) in &n {
                let (roots, rest): (Mono, Mono) =
                    m.clone().into_iter().partition(|(k, _)| numeric(&k));
                parts.entry(roots).or_default().insert(rest, *r);
            }
            let g = parts.values().try_fold(d.clone(), |g, p| common(&g, p))?;
            if as_number(&g).is_none() {
                n = divided(&n, &g)??;
                d = divided(&d, &g)??;
            }
        }
        let mut r = whole(&[&n, &d])?;
        if leading(&d)?.1.0 < 0 {
            r.0 = -r.0;
        }
        Some(Frac { n: scale(&n, r)?, d: scale(&d, r)? })
    }

    pub fn number(r: Rat) -> Self {
        Frac { n: number((r.0, 1)), d: number((r.1, 1)) }
    }

    pub fn int(n: i128) -> Self {
        Self::number((n, 1))
    }

    pub fn kernel(k: Kernel) -> Self {
        Frac { n: Poly::from([(Mono::from([(k, 1)]), (1, 1))]), d: number((1, 1)) }
    }

    pub fn name(id: &Ident) -> Self {
        Self::kernel(Kernel::Name(sortable(id)))
    }

    pub fn i() -> Self {
        Self::kernel(Kernel::I)
    }

    pub fn pi() -> Self {
        Self::name(&Ident::new("π"))
    }

    pub fn add(&self, b: &Self) -> Option<Self> {
        if self.d == b.d {
            return Self::new(add(&self.n, &b.n)?, self.d.clone());
        }
        Self::new(add(&mul(&self.n, &b.d)?, &mul(&b.n, &self.d)?)?, mul(&self.d, &b.d)?)
    }

    pub fn neg(&self) -> Self {
        Frac { n: negated(&self.n), d: self.d.clone() }
    }

    pub fn sub(&self, b: &Self) -> Option<Self> {
        self.add(&b.neg())
    }

    pub fn mul(&self, b: &Self) -> Option<Self> {
        Self::new(mul(&self.n, &b.n)?, mul(&self.d, &b.d)?)
    }

    pub fn div(&self, b: &Self) -> Option<Self> {
        Self::new(mul(&self.n, &b.d)?, mul(&self.d, &b.n)?)
    }

    pub fn times(&self, r: Rat) -> Option<Self> {
        self.mul(&Self::number(r))
    }

    pub fn pow(&self, k: i32) -> Option<Self> {
        let e = k.abs();
        let (n, d) = (power(&self.n, e)?, power(&self.d, e)?);
        if k < 0 { Self::new(d, n) } else { Self::new(n, d) }
    }

    pub fn is_zero(&self) -> bool {
        self.n.is_empty()
    }

    pub fn as_number(&self) -> Option<Rat> {
        by(as_number(&self.n)?, turned(as_number(&self.d)?)?)
    }

    /// `(re, im)` if both are free of `i`.
    pub fn parts(&self) -> Option<(Self, Self)> {
        let mut p = by_power(&self.n, &Kernel::I);
        let im = p.remove(&1).unwrap_or_default();
        let re = p.remove(&0).unwrap_or_default();
        Some((Self::new(re, self.d.clone())?, Self::new(im, self.d.clone())?))
    }

    /// Which one is larger once the last letter is: the order of the arguments of a function.
    pub(crate) fn compare(&self, b: &Self) -> Ordering {
        if self == b {
            return Ordering::Equal;
        }
        // Only what stands in brackets here, not deeper: this is asked very often.
        let bracket = |f: &Self| {
            f.n.keys()
                .chain(f.d.keys())
                .any(|m| m.keys().any(|k| matches!(k, Kernel::Fun(BRACKET | EXP_BELOW, _))))
        };
        if (bracket(self) || bracket(b))
            && let (Some(x), Some(y)) = (self.open(), b.open())
            && x != y
        {
            return x.compare(&y);
        }
        match self.sub(b).and_then(|d| leading(&d.n).map(|(_, r)| r.0)) {
            Some(r) if r > 0 => Ordering::Greater,
            Some(_) => Ordering::Less,
            None => format!("{self:?}").cmp(&format!("{b:?}")),
        }
    }

    /// Without brackets.
    pub(crate) fn open(&self) -> Option<Self> {
        self.map(&|k, e| match k {
            Kernel::Fun(BRACKET, a) => a[0].open()?.pow(e),
            Kernel::Fun(EXP_BELOW, a) => Self::kernel(Kernel::Fun("exp", a.clone())).pow(e),
            k => Self::kernel(k.clone()).pow(e),
        })
    }

    pub fn has(&self, wanted: &dyn Fn(&Kernel) -> bool) -> bool {
        fn go(p: &Poly, wanted: &dyn Fn(&Kernel) -> bool) -> bool {
            p.keys().flat_map(|m| m.keys()).any(|k| {
                wanted(k)
                    || match k {
                        Kernel::Surd(q) | Kernel::Power(q, _) => q.has(wanted),
                        Kernel::Fun(_, a) => a.iter().any(|a| a.has(wanted)),
                        _ => false,
                    }
            })
        }
        go(&self.n, wanted) || go(&self.d, wanted)
    }

    /// The coefficients of a polynomial in `v`, the constant one first.
    pub fn coefficients(&self, v: &Ident) -> Option<Vec<Self>> {
        let k = Kernel::Name(sortable(v));
        let mentions = |x: &Kernel| *x == k;
        let below = Frac { n: self.d.clone(), d: number((1, 1)) };
        if below.has(&mentions) {
            return None;
        }
        let parts = by_power(&self.n, &k);
        let top = parts.keys().next_back().copied().unwrap_or(0);
        (0..=top)
            .map(|e| {
                let c = parts.get(&e).cloned().unwrap_or_default();
                let c = Self::new(c, self.d.clone())?;
                (!c.has(&mentions)).then_some(c)
            })
            .collect()
    }

    /// `√q`: `3`, `2·√5`, `√5·1i`, `√(a²)`. With `glued` the `√5·1i` is one thing.
    pub fn root(&self, glued: bool) -> Option<Self> {
        if let Some((n, d)) = self.as_number() {
            let (mut inside, mut outside) = (n.checked_abs()?.checked_mul(d)?, 1i128);
            let mut k = 2;
            while k * k <= inside && k < 100_000 {
                while inside % (k * k) == 0 {
                    inside /= k * k;
                    outside *= k;
                }
                k += 1;
            }
            let out = Self::number(rat(outside, d)?);
            return Some(match (n < 0, inside) {
                (_, 0) => Self::int(0),
                (false, 1) => out,
                (true, 1) => out.mul(&Self::i())?,
                (false, k) => out.mul(&Self::kernel(Kernel::Root(k)))?,
                (true, k) if glued => out.mul(&Self::kernel(Kernel::Root(-k)))?,
                (true, k) => out.mul(&Self::kernel(Kernel::Root(k)))?.mul(&Self::i())?,
            });
        }
        Some(Self::kernel(Kernel::Surd(Box::new(self.clone()))))
    }

    /// `e^self`; powers of `e` with a number stay apart, `e^(π·1i/2)` is `1i`.
    pub fn exp(&self) -> Option<Self> {
        if self.is_zero() {
            return Some(Self::int(1));
        }
        let (re, im) = self.parts()?;
        if re.is_zero()
            && let Some(r) = im.div(&Self::pi())?.as_number()
            && let (Some(c), Some(s)) = (cos_pi(plus(r, (0, 1))?), sin_pi(r))
        {
            return c.add(&s.mul(&Self::i())?);
        }
        // `e^(−2·a)` is the square of `e^(−a)`, so that they reduce.
        let whole = whole(&[&self.n])?;
        let (times, one) = rat(whole.1, whole.0).filter(|r| r.1 == 1)?;
        let base = Self::new(scale(&self.n, (1, times.abs()))?, scale(&self.d, (one, 1))?)?;
        let (base, k) = match base.as_number() {
            Some((n, d)) if n < 0 => (Self::number((-n, d)), -times),
            // `e^(−1i)` is `1/e^1i`, `e^2i` is `(e^1i)²`.
            None if re.is_zero() && im.as_number().is_some_and(|r| r.0 < 0) => (base.neg(), -times),
            _ => (base, times),
        };
        Self::kernel(Kernel::Fun("exp", vec![base])).pow(i32::try_from(k).ok()?)
    }

    pub fn call(f: &'static str, args: Vec<Self>) -> Self {
        Self::kernel(Kernel::Fun(f, args))
    }

    /// The same with `f` done to every kernel.
    pub fn map(&self, f: &dyn Fn(&Kernel, i32) -> Option<Frac>) -> Option<Self> {
        let side = |p: &Poly| -> Option<Frac> {
            let mut out = Self::int(0);
            for (m, r) in p {
                let mut part = Self::number(*r);
                for (k, e) in m {
                    part = part.mul(&f(k, *e)?)?;
                }
                out = out.add(&part)?;
            }
            Some(out)
        };
        side(&self.n)?.div(&side(&self.d)?)
    }
}

/// `cos(r·π)`, if it is a root of a whole number over 2.
pub(crate) fn cos_pi((n, d): Rat) -> Option<Frac> {
    if 12 % d != 0 {
        return None;
    }
    let k = (n * (12 / d)).rem_euclid(24);
    let (k, sign) = match k {
        0..=6 => (k, 1),
        7..=12 => (12 - k, -1),
        13..=18 => (k - 12, -1),
        _ => (24 - k, 1),
    };
    match k {
        0 => Some(Frac::int(sign)),
        2 => Frac::kernel(Kernel::Root(3)).times((sign, 2)),
        3 => Frac::kernel(Kernel::Root(2)).times((sign, 2)),
        4 => Some(Frac::number((sign, 2))),
        6 => Some(Frac::int(0)),
        _ => None,
    }
}

pub(crate) fn sin_pi(r: Rat) -> Option<Frac> {
    cos_pi(plus((1, 2), (-r.0, r.1))?)
}

/// How a fraction is written.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Look {
    /// The whole result: `(a + b) + c`.
    Top,
    /// Inside of something: `a + (b + c)`, in the file only.
    Inner,
    /// Inside, every product over its own number: `ω·1i − ω²/4`.
    Split,
}

/// Writes fractions down; with decimals the numbers are decimals of 20 digits.
#[derive(Clone, Copy)]
pub(crate) struct Pen {
    pub decimal: bool,
    /// With `1i` typed the numbers are complex ones: `z − (1 + 1i)`, `1i·ω`.
    pub complex: bool,
    /// `(e^1i)²` rather than `e^2i`, as `laplace` has it.
    pub apart: bool,
}

impl Pen {
    pub const EXACT: Self = Pen { decimal: false, complex: false, apart: false };
    pub const DECIMAL: Self = Pen { decimal: true, complex: false, apart: false };
}

pub(crate) fn is(e: &Expr, op: Op) -> bool {
    matches!(e, Expr::Apply { op: o, args } if *o == op && args.len() == 2)
}

pub(crate) fn paren(e: Expr) -> Expr {
    Expr::Parens(Box::new(e))
}

/// `1.0·a·b`
pub(crate) fn one_in_front(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Mult, mut args } if args.len() == 2 => {
            let last = args.remove(1);
            Expr::apply(Op::Mult, [one_in_front(args.remove(0)), last])
        }
        Expr::Real(_) => e,
        e => Expr::apply(Op::Mult, [Expr::real("1.0"), e]),
    }
}

fn times(all: Vec<Expr>) -> Option<Expr> {
    all.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b]))
}

/// A minus in front: `−x`, `−(a·b)`, `-3`.
pub(crate) fn minus(e: Expr) -> Expr {
    match e {
        Expr::Real(n) if n.ends_with('i') => Expr::apply(Op::Neg, [Expr::Real(n)]),
        Expr::Real(n) => Expr::Real(format!("-{n}")),
        e => plain::negated(e),
    }
}

/// `a + (b + c)` as `(a + b) + c`.
pub(crate) fn append(a: Expr, b: Expr) -> Expr {
    match b {
        Expr::Apply { op: Op::Plus, mut args } if args.len() == 2 => {
            let last = args.remove(1);
            Expr::apply(Op::Plus, [append(a, args.remove(0)), last])
        }
        b => Expr::apply(Op::Plus, [a, b]),
    }
}

/// A product to be written: with a minus or not, its factors, what is below the line.
struct Term {
    minus: bool,
    factors: Vec<Expr>,
    below: i128,
}

impl Pen {
    pub(crate) fn number(self, r: Rat) -> Option<String> {
        if self.decimal {
            decimal_text((r.0.checked_abs()?, r.1))
        } else {
            Some(r.0.abs().to_string())
        }
    }

    /// `e^(−a)` squared is written `e^(−2·a)`; so is `e²`.
    fn powers_of_e(self, p: &Poly) -> Option<Poly> {
        p.iter()
            .map(|(m, r)| {
                let m = m
                    .iter()
                    .map(|(k, e)| match k {
                        Kernel::Fun("exp", a)
                            if *e != 1
                                && !(self.apart && a[0].div(&Frac::i())?.as_number().is_some()) =>
                        {
                            Some((Kernel::Fun("exp", vec![a[0].times((i128::from(*e), 1))?]), 1))
                        }
                        k => Some((k.clone(), *e)),
                    })
                    .collect::<Option<Mono>>()?;
                Some((m, *r))
            })
            .collect()
    }

    pub fn show(self, f: &Frac, look: Look) -> Option<Expr> {
        let (mut n, mut d) = (self.powers_of_e(&f.n)?, self.powers_of_e(&f.d)?);
        let (_, r) = leading(&d)?;
        if self.decimal {
            // No number in front of the highest power below the line.
            (n, d) = (scale(&n, turned(r)?)?, scale(&d, turned(r)?)?);
        } else if r.0 < 0 {
            (n, d) = (negated(&n), negated(&d));
        }
        if look == Look::Split
            && let Some(r) = as_number(&d)
        {
            return self.sum(&scale(&n, turned(r)?)?, true, true);
        }
        if is_one(&d) {
            return self.sum(&n, true, look != Look::Top);
        }
        let below = self.sum(&d, true, true)?;
        if let Some(r) = as_number(&n).filter(|r| r.0 < 0) {
            let above = Expr::Real(self.number(r)?);
            return Some(minus(Expr::apply(Op::Div, [above, below])));
        }
        Some(Expr::apply(Op::Div, [self.sum(&n, true, true)?, below]))
    }

    /// Not at the beginning of a formula: `a − b` for `−b + a`.
    pub fn later(self, f: &Frac) -> Option<Expr> {
        if is_one(&f.d) && !self.decimal {
            return self.sum(&self.powers_of_e(&f.n)?, false, true);
        }
        self.show(f, Look::Inner)
    }

    pub(crate) fn base(self, k: &Kernel) -> Option<Expr> {
        let inner = |f: &Frac| self.show(f, Look::Inner);
        Some(match k {
            Kernel::Root(-1) => Expr::real("1i"),
            Kernel::Root(n) if *n < 0 => {
                let root = Expr::apply(Op::Sqrt, [Expr::real((-n).to_string())]);
                Expr::apply(Op::Mult, [root, Expr::real("1i")])
            }
            Kernel::Root(n) => Expr::apply(Op::Sqrt, [Expr::real(n.to_string())]),
            Kernel::Name(n) => match plain::name(n) {
                Expr::Id { name, .. }
                    if name.sub.is_none() && matches!(name.base.as_str(), "π" | "γ") =>
                {
                    constant(&name.base)
                }
                e => e,
            },
            Kernel::I => Expr::real(if self.decimal { "1.0i" } else { "1i" }),
            Kernel::Surd(q) => Expr::apply(Op::Sqrt, [inner(q)?]),
            Kernel::Fun("exp", a) => match a[0].as_number() {
                Some((1, 1)) if !self.decimal => constant("e"),
                Some((1, 2)) if !self.decimal => Expr::apply(Op::Sqrt, [constant("e")]),
                // A second argument asks for `−(t²/4) + t/2`.
                _ if a.len() > 1 => {
                    Expr::apply(Op::Pow, [constant("e"), self.show(&a[0], Look::Split)?])
                }
                _ => {
                    let complex_square = a[0].has(&|k| *k == Kernel::I) && {
                        a[0].n.keys().any(|m| m.values().any(|e| *e > 1))
                    };
                    let look = if complex_square { Look::Split } else { Look::Inner };
                    Expr::apply(Op::Pow, [constant("e"), self.show(&a[0], look)?])
                }
            },
            Kernel::Fun("Δ", a) => {
                // `Δ(−t)` is `Δ(t)`, `Δ(−t + 1)` is `Δ(t − 1)`; the order is that of the first form.
                let even = !self.decimal && is_minus_a_name(&a[0]);
                let arg = if even { a[0].neg() } else { a[0].clone() };
                let mut args = vec![self.show(&arg, Look::Split)?];
                if let Some(k) = a.get(1) {
                    args.insert(0, inner(k)?);
                }
                function("Δ", args)
            }
            Kernel::Fun(f @ ("Φ" | "δ"), a) => {
                function(f, a.iter().map(|a| self.show(a, Look::Split)).collect::<Option<_>>()?)
            }
            Kernel::Fun("∮", a) => {
                let k = a[1].as_number()?.0;
                crate::transform::around_the_circle(inner(&a[0])?, u32::try_from(k).ok()?)
            }
            Kernel::Fun("absval", a) => crate::transform::absolute(inner(&a[0])?),
            Kernel::Fun(f, a) => function(f, a.iter().map(inner).collect::<Option<_>>()?),
            Kernel::Power(b, v) => {
                let e = inner(b)?;
                let bare = match &e {
                    Expr::Id { .. } => true,
                    Expr::Real(n) => {
                        !n.starts_with('-') && (n == "1i" && !self.complex || !n.ends_with('i'))
                    }
                    _ => false,
                };
                Expr::apply(Op::Pow, [if bare { e } else { paren(e) }, plain::name(v)])
            }
        })
    }

    fn with_power(self, k: &Kernel, e: i32) -> Option<Expr> {
        let base = self.base(k)?;
        if e == 1 {
            return Some(base);
        }
        let base = if is(&base, Op::Pow) { paren(base) } else { base };
        Some(Expr::apply(Op::Pow, [base, Expr::real(e.to_string())]))
    }

    fn push(self, all: &mut Vec<Expr>, k: &Kernel, e: i32) -> Option<()> {
        if *k == Kernel::I && e == 1 {
            match all.as_slice() {
                [] => {
                    all.push(Expr::real(if self.decimal { "1.0i" } else { "1i" }));
                    return Some(());
                }
                [Expr::Real(n)] => {
                    all[0] = Expr::real(format!("{n}i"));
                    return Some(());
                }
                _ => {}
            }
        }
        all.push(self.with_power(k, e)?);
        Some(())
    }

    /// `p` as factors (none for 1), if every product has the same power of the last kernel, else in brackets.
    fn factors(self, p: &Poly, leads: bool) -> Option<Term> {
        if p.len() == 1 {
            let (m, r) = p.iter().next()?;
            let below = if self.decimal { 1 } else { r.1 };
            let r = if self.decimal { *r } else { (r.0, 1) };
            let shown = r.0.abs() != r.1 || self.decimal && r.0 < 0;
            let mut factors = if shown { vec![Expr::Real(self.number(r)?)] } else { vec![] };
            let mut m = m.clone();
            if let Some((root, name)) = m.keys().find_map(|k| Some((k.clone(), halves(k)?)))
                && let Some(whole) = m.get(&name).copied()
            {
                // `s·√s` is `s^(3/2)`.
                m.remove(&name);
                m.remove(&root);
                for (k, e) in m.range(..name.clone()) {
                    self.push(&mut factors, k, *e)?;
                }
                let e = Expr::apply(
                    Op::Div,
                    [Expr::real((2 * whole + 1).to_string()), Expr::real("2")],
                );
                factors.push(Expr::apply(Op::Pow, [self.base(&name)?, e]));
                m = m.range(name..).map(|(k, e)| (k.clone(), *e)).collect();
            }
            for (k, e) in &m {
                self.push(&mut factors, k, *e)?;
            }
            return Some(Term { minus: r.0 < 0, factors, below });
        }
        let k = main(p)?.clone();
        let parts = by_power(p, &k);
        if parts.len() == 1 {
            let (e, c) = parts.into_iter().next()?;
            let mut t = self.factors(&c, leads)?;
            self.push(&mut t.factors, &k, e)?;
            return Some(t);
        }
        let turn = !leads && p.values().all(|r| r.0 < 0);
        let sum = if turn {
            let p = negated(p);
            match complex_number(&p) {
                // `2 − (1 + 1i)·…`, though `(1i + 1)·…` comes first.
                Some((re, (1, 1))) => {
                    Expr::apply(Op::Plus, [self.sum(&number(re), true, true)?, Expr::real("1i")])
                }
                _ => self.sum(&p, true, true)?,
            }
        } else {
            self.sum(p, leads, true)?
        };
        Some(Term { minus: turn, factors: vec![paren(sum)], below: 1 })
    }

    fn write(self, t: Term) -> Option<(bool, Expr)> {
        let e = times(t.factors)?;
        let below = |e| Expr::apply(Op::Div, [e, Expr::real(t.below.to_string())]);
        Some((t.minus, if t.below == 1 { e } else { below(e) }))
    }

    /// `leads` is whether it is the beginning of the formula: only there a minus comes first.
    pub fn sum(self, p: &Poly, leads: bool, nested: bool) -> Option<Expr> {
        if self.complex && !self.decimal && p.keys().any(|m| m.contains_key(&Kernel::I)) {
            return self.complex_sum(p);
        }
        let Some(k) = main(p).cloned() else {
            let r = as_number(p)?;
            let mut e = Expr::Real(self.number(r)?);
            if !self.decimal && r.1 != 1 {
                e = Expr::apply(Op::Div, [e, Expr::real(r.1.to_string())]);
            }
            return Some(if r.0 < 0 { minus(e) } else { e });
        };
        if let Some((re, im)) = complex_number(p)
            && self.decimal
        {
            // `0.5 - 0.5i`
            let (a, b) = (self.sum(&number(re), true, true)?, self.number(im)?);
            let op = if im.0 < 0 { Op::Minus } else { Op::Plus };
            return Some(Expr::apply(op, [a, Expr::real(format!("{b}i"))]));
        }
        if let Some((re, im)) = complex_number(p)
            && im.0 > im.1
        {
            // `-1 + 2i`
            let (a, b) = (self.sum(&number(re), true, true)?, self.number(im)?);
            return Some(Expr::apply(Op::Plus, [a, Expr::real(format!("{b}i"))]));
        }
        if p.len() == 1
            && let Some(name) = halves(&k)
            && p.keys().any(|m| m.contains_key(&name))
        {
            let (negative, e) = self.write(self.factors(p, leads)?)?;
            return Some(if negative { self.leading_minus(e) } else { e });
        }
        let mut parts = by_power(p, &k);
        let rest = parts.remove(&0).unwrap_or_default();
        let mut items = vec![];
        for (i, (e, c)) in parts.iter().rev().enumerate() {
            let mut t = self.factors(c, i == 0 && leads)?;
            self.push(&mut t.factors, &k, *e)?;
            items.push((self.write(t)?, *e, c));
        }
        let ((negative, _), e, c) = items.first()?;
        let some_plus = p.values().any(|r| r.0 > 0);
        if *negative && !leads && some_plus {
            // `3 − x` rather than `−x + 3`
            let power = Poly::from([(Mono::from([(k.clone(), *e)]), (1, 1))]);
            let others = add(p, &negated(&mul(c, &power)?))?;
            let ((_, first), ..) = items.swap_remove(0);
            return Some(Expr::apply(Op::Minus, [self.sum(&others, false, nested)?, first]));
        }
        let mut out: Option<Expr> = None;
        for ((negative, e), ..) in items {
            out = Some(match out {
                None if negative => self.leading_minus(e),
                None => e,
                Some(o) => Expr::apply(if negative { Op::Minus } else { Op::Plus }, [o, e]),
            });
        }
        let out = out?;
        if rest.is_empty() {
            return Some(out);
        }
        if rest.values().all(|r| r.0 < 0) {
            let e = self.sum(&negated(&rest), true, true)?;
            let e = match rest.iter().next() {
                // `a − 1.0·b`
                Some((m, (-1, 1))) if self.decimal && rest.len() == 1 && !m.is_empty() => {
                    one_in_front(e)
                }
                _ => e,
            };
            let several = is(&e, Op::Plus) || is(&e, Op::Minus);
            return Some(Expr::apply(Op::Minus, [out, if several { paren(e) } else { e }]));
        }
        let e = self.sum(&rest, false, nested)?;
        Some(if is(&e, Op::Minus) {
            Expr::apply(Op::Plus, [out, paren(e)])
        } else if nested {
            Expr::apply(Op::Plus, [out, e])
        } else {
            append(out, e)
        })
    }

    /// `z² − (1 + 1i)·z + 1i`
    fn complex_sum(self, p: &Poly) -> Option<Expr> {
        let all = by_complex(p);
        let last = all.first()?.0.keys().next_back().cloned();
        let front = all.iter().take_while(|(m, _)| m.keys().next_back() == last.as_ref()).count();
        let mut out: Option<Expr> = None;
        for (m, n) in &all[..front] {
            let (negative, e) = self.complex_term(m, *n)?;
            out = Some(match out {
                None if negative => self.leading_minus(e),
                None => e,
                Some(o) => Expr::apply(if negative { Op::Minus } else { Op::Plus }, [o, e]),
            });
        }
        let (out, rest) = (out?, &all[front..]);
        let Some((m, n)) = rest.first() else { return Some(out) };
        let mut others = p.clone();
        others.retain(|m, _| {
            let mut m = m.clone();
            m.remove(&Kernel::I);
            rest.iter().any(|(n, _)| *n == m)
        });
        if rest.len() == 1 {
            let (negative, e) = self.complex_term(m, *n)?;
            // `s + 2 + 3i`, but `s − (2 + 3i)` and `s + (−2 + 3i)`
            let e = match e {
                Expr::Parens(a) if m.is_empty() && !negative && n.0.0 > 0 && n.1.0 > 0 => *a,
                e => e,
            };
            return Some(Expr::apply(if negative { Op::Minus } else { Op::Plus }, [out, e]));
        }
        if others.values().all(|r| r.0 < 0) {
            let e = self.complex_sum(&negated(&others))?;
            return Some(Expr::apply(Op::Minus, [out, paren(e)]));
        }
        Some(Expr::apply(Op::Plus, [out, self.complex_sum(&others)?]))
    }

    /// `(1 + 1i)·z`, and whether a minus belongs in front.
    fn complex_term(self, m: &Mono, (re, im): (Rat, Rat)) -> Option<(bool, Expr)> {
        if re.1 != 1 || im.1 != 1 {
            return None;
        }
        let (re, im) = (re.0, im.0);
        let imaginary = |n: i128| Expr::real(format!("{}i", n.abs()));
        let negative = re <= 0 && im <= 0;
        let mut factors = match (re, im) {
            (r, 0) if r.abs() == 1 && !m.is_empty() => vec![],
            (r, 0) => vec![Expr::real(r.abs().to_string())],
            (0, i) => vec![imaginary(i)],
            (r, i) => {
                let (r, i) = if negative { (-r, -i) } else { (r, i) };
                let op = if i < 0 { Op::Minus } else { Op::Plus };
                vec![paren(Expr::apply(op, [Expr::real(r.to_string()), imaginary(i)]))]
            }
        };
        for (k, e) in m {
            factors.push(self.with_power(k, *e)?);
        }
        Some((negative, times(factors)?))
    }

    /// A minus at the beginning belongs to a number in front, if that is a decimal or `2i`.
    pub(crate) fn leading_minus(self, e: Expr) -> Expr {
        fn into_number(e: &mut Expr) -> bool {
            match e {
                Expr::Real(n) => {
                    n.insert(0, '-');
                    true
                }
                Expr::Apply { op: Op::Mult, args } => into_number(&mut args[0]),
                _ => false,
            }
        }
        if self.decimal || matches!(&e, Expr::Real(_)) {
            let mut new = e.clone();
            if into_number(&mut new) {
                return new;
            }
        }
        minus(e)
    }
}

/// The products without `i`, the first one first, with their complex numbers.
fn by_complex(p: &Poly) -> Vec<(Mono, (Rat, Rat))> {
    let mut out: Vec<(Mono, (Rat, Rat))> = vec![];
    for (m, r) in p {
        let mut m = m.clone();
        let imaginary = m.remove(&Kernel::I).is_some();
        let i = out.iter().position(|(n, _)| *n == m).unwrap_or_else(|| {
            out.push((m, ((0, 1), (0, 1))));
            out.len() - 1
        });
        if imaginary { out[i].1.1 = *r } else { out[i].1.0 = *r }
    }
    out.sort_by(|a, b| first(&b.0, &a.0));
    out
}

/// Whether the first product has a minus, `i` seen as part of its number.
pub(crate) fn starts_negative(f: &Frac) -> bool {
    by_complex(&f.n).first().is_some_and(|(_, (re, im))| re.0 <= 0 && im.0 <= 0)
}

/// `−t`, `−t + 1`: beside `−t` only numbers.
pub(crate) fn is_minus_a_name(f: &Frac) -> bool {
    as_number(&f.d).is_some()
        && f.n.iter().all(|(m, r)| {
            m.is_empty()
                || m.len() == 1
                    && r.0 < 0
                    && m.iter().all(|(k, e)| *e == 1 && matches!(k, Kernel::Name(_)))
        })
        && f.n.keys().filter(|m| !m.is_empty()).count() == 1
}

/// `a + b·i` with `a` and `b` not 0.
fn complex_number(p: &Poly) -> Option<(Rat, Rat)> {
    let im = p.get(&Mono::from([(Kernel::I, 1)]))?;
    let re = p.get(&Mono::new())?;
    (p.len() == 2).then_some((*re, *im))
}

pub(crate) fn constant(name: &str) -> Expr {
    Expr::Id { name: Ident::new(name), label: Some(Label::Constant), contextual: false }
}

pub(crate) fn function(name: &str, args: Vec<Expr>) -> Expr {
    Expr::call(
        Expr::Id { name: Ident::new(name), label: Some(Label::Function), contextual: false },
        args,
    )
}

/// Numbers for the roots, `π`, `e` and functions of numbers in `f`; `value` gives them.
pub(crate) fn decimals(f: &Frac, value: &mut dyn FnMut(&Expr) -> Option<Rat>) -> Option<Frac> {
    fn numeric(k: &Kernel) -> bool {
        let plain = |a: &Frac| !a.has(&|k| matches!(k, Kernel::I) || !numeric(k));
        match k {
            Kernel::Root(_) => true,
            Kernel::Name(n) => n == "π",
            Kernel::Surd(q) => plain(q),
            Kernel::Fun("Δ" | "Φ" | "δ", _) => false,
            Kernel::Fun(BRACKET, _) => false,
            Kernel::Fun(_, a) => a.iter().all(plain),
            _ => false,
        }
    }
    fn side(p: &Poly, value: &mut dyn FnMut(&Expr) -> Option<Rat>) -> Option<Poly> {
        let mut parts: BTreeMap<Mono, Poly> = BTreeMap::new();
        for (m, r) in p {
            let (mut front, mut rest) = (Mono::new(), Mono::new());
            for (k, e) in m {
                match k {
                    // `√2·1i` in one piece
                    Kernel::Root(n) if *n < 0 && *e == 1 => {
                        front.insert(Kernel::Root(-n), 1);
                        rest.insert(Kernel::I, 1);
                    }
                    k if numeric(k) => {
                        front.insert(k.clone(), *e);
                    }
                    Kernel::Fun(f, a) => {
                        let a = a.iter().map(|a| decimals(a, value)).collect::<Option<_>>()?;
                        rest.insert(Kernel::Fun(f, a), *e);
                    }
                    Kernel::Surd(q) => {
                        rest.insert(Kernel::Surd(Box::new(decimals(q, value)?)), *e);
                    }
                    Kernel::Power(q, v) => {
                        rest.insert(Kernel::Power(Box::new(decimals(q, value)?), v.clone()), *e);
                    }
                    k => {
                        rest.insert(k.clone(), *e);
                    }
                }
            }
            parts.entry(rest).or_default().insert(front, *r);
        }
        let mut out = Poly::new();
        for (m, c) in parts {
            let r = match as_number(&c) {
                Some(r) => r,
                None => {
                    let below = whole(&[&c])?;
                    let above = Pen::EXACT.sum(&scale(&c, below)?, true, true)?;
                    by(value(&above)?, turned(below)?)?
                }
            };
            out = add(&out, &Poly::from([(m, r)]))?;
        }
        Some(out)
    }
    if as_number(&f.d).is_none()
        && let Some((m, r)) = f.d.iter().next()
        && f.d.len() == 1
        && m.keys().all(numeric)
    {
        // One number for `√(2·π)/(2·π)`: two of 24 digits are too long to be divided.
        let below: Mono = m.iter().map(|(k, e)| (k.clone(), -e)).collect();
        let n = f.n.iter().map(|(m, r)| (joined(m, &below), *r)).collect();
        return decimals(&Frac { n, d: number(*r) }, value);
    }
    let (n, d) = (side(&f.n, value)?, side(&f.d, value)?);
    match as_number(&d) {
        // Not [`Frac::new`]: a number of 24 digits is no fraction to be worked with.
        Some(r) => Some(Frac { n: scale(&n, turned(r)?)?, d: number((1, 1)) }),
        None => {
            let r = turned(leading(&d)?.1)?;
            Some(Frac { n: scale(&n, r)?, d: scale(&d, r)? })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> Frac {
        Frac::name(&Ident::new(s))
    }

    #[test]
    fn fractions_reduce() {
        let (a, b) = (name("a"), name("b"));
        // (a² − b²)/(a − b) = a + b
        let n = a.mul(&a).unwrap().sub(&b.mul(&b).unwrap()).unwrap();
        assert_eq!(n.div(&a.sub(&b).unwrap()).unwrap(), a.add(&b).unwrap());
        // 1/(1 + i) = (1 − i)/2
        let one = Frac::int(1);
        let q = one.div(&one.add(&Frac::i()).unwrap()).unwrap();
        assert_eq!(q, one.sub(&Frac::i()).unwrap().times((1, 2)).unwrap());
        // (s² + 1)/(s − i) = s + i
        let s = name("s");
        let n = s.mul(&s).unwrap().add(&one).unwrap();
        assert_eq!(n.div(&s.sub(&Frac::i()).unwrap()).unwrap(), s.add(&Frac::i()).unwrap());
        assert_eq!(
            Frac::int(12).root(false).unwrap(),
            Frac::kernel(Kernel::Root(3)).times((2, 1)).unwrap()
        );
    }

    #[test]
    fn angles() {
        assert_eq!(cos_pi((1, 3)).unwrap(), Frac::number((1, 2)));
        assert_eq!(sin_pi((3, 2)).unwrap(), Frac::int(-1));
        assert_eq!(sin_pi((1, 6)).unwrap(), Frac::number((1, 2)));
        assert!(cos_pi((1, 5)).is_none());
    }

    #[test]
    fn written_by_the_last_letter() {
        let pen = Pen::EXACT;
        let s = name("s");
        let e = |k| s.times((k, 1)).unwrap().exp().unwrap();
        let f = e(-1).times((-1, 1)).unwrap().add(&Frac::int(1)).unwrap();
        assert_eq!(pen.show(&f, Look::Top).unwrap().to_string(), "-e^(-s) + 1");
        // e^3s − 3·e^2s + 3·e^s − 1
        let f = e(3).sub(&e(2).times((3, 1)).unwrap()).unwrap();
        let f = f.add(&e(1).times((3, 1)).unwrap()).unwrap().sub(&Frac::int(1)).unwrap();
        assert_eq!(
            pen.show(&f, Look::Top).unwrap().to_string(),
            "e^(3*s) + (3*e^s - 1 - 3*e^(2*s))"
        );
    }
}
