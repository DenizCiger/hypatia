//! `laplace`, `invlaplace`, `ztrans`, `invztrans`, `fourier` and `invfourier`, as recorded from
//! Mathcad (recordings, set 23). `F(ω) = ∫ f(t)·e^(+iωt) dt`, with `Δ` for Dirac's impulse
//! (`Δ(2, t)`: its second derivative), `Φ` for the step and `δ(n, 0)` for Kronecker's.
//!
//! Forward, a formula is taken apart into products of powers, exponentials, steps and the like, each
//! with a rule of its own. Backward, fractions are split over the factors of the denominator, which
//! FriCAS finds.

use crate::field::{self, Frac, Kernel, Look, Mono, Pen, Poly, cos_pi, sin_pi};
use crate::plain::{self, Atom, Factors, Rat, Sum};
use crate::system::mentions;
use crate::{Fricas, input, output};
use hypatia_model::{Expr, Ident, Op, imag_literal};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Laplace,
    InvLaplace,
    Z,
    InvZ,
    Fourier,
    InvFourier,
}

impl Kind {
    pub fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "laplace" => Kind::Laplace,
            "invlaplace" => Kind::InvLaplace,
            "ztrans" => Kind::Z,
            "invztrans" => Kind::InvZ,
            "fourier" => Kind::Fourier,
            "invfourier" => Kind::InvFourier,
            _ => return None,
        })
    }

    pub fn word(self) -> &'static str {
        match self {
            Kind::Laplace => "laplace",
            Kind::InvLaplace => "invlaplace",
            Kind::Z => "ztrans",
            Kind::InvZ => "invztrans",
            Kind::Fourier => "fourier",
            Kind::InvFourier => "invfourier",
        }
    }

    /// The letters used if none are given: of the formula and of the result.
    pub fn letters(self) -> (&'static str, &'static str) {
        match self {
            Kind::Laplace => ("t", "s"),
            Kind::InvLaplace => ("s", "t"),
            Kind::Z => ("n", "z"),
            Kind::InvZ => ("z", "n"),
            Kind::Fourier => ("t", "ω"),
            Kind::InvFourier => ("ω", "t"),
        }
    }
}

/// `Ok(None)`: no rule for it.
type Found<T> = Result<Option<T>, String>;

/// The `?` of an `Option` inside a [`Found`].
macro_rules! some {
    ($e:expr) => {
        match $e {
            Some(x) => x,
            None => return Ok(None),
        }
    };
}

fn cases() -> String {
    "Hängt vom Vorzeichen einer Unbekannten ab.\nFallunterscheidungen gibt es hier nicht.".into()
}

fn undefined() -> String {
    "Integral oder Summe hat keinen Wert.".into()
}

fn int(n: i128) -> Frac {
    Frac::int(n)
}

fn factorial(n: u32) -> Option<i128> {
    (1..=i128::from(n)).try_fold(1i128, |a, b| a.checked_mul(b))
}

/// Whether `1i` was typed.
fn has_i(e: &Expr) -> bool {
    match e {
        Expr::Real(s) => imag_literal(s).is_some(),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(has_i),
        Expr::Parens(a) => has_i(a),
        _ => false,
    }
}

fn call_of(e: &Expr) -> Option<(&str, &[Expr])> {
    match e {
        Expr::Call { func, args } => match func.as_ref() {
            Expr::Id { name, .. } if name.sub.is_none() => Some((&name.base, args)),
            _ => None,
        },
        Expr::Parens(a) => call_of(a),
        _ => None,
    }
}

fn cosine(b: &Frac) -> Option<Frac> {
    trig(b, "cos", cos_pi, 1)
}

fn sine(b: &Frac) -> Option<Frac> {
    trig(b, "sin", sin_pi, -1)
}

fn trig(b: &Frac, name: &'static str, exact: fn(Rat) -> Option<Frac>, odd: i128) -> Option<Frac> {
    let half_turns = b.div(&Frac::pi())?.as_number();
    if let Some(x) = half_turns.and_then(exact) {
        return Some(x);
    }
    if b.n.values().all(|r| r.0 < 0) {
        return int(odd).mul(&Frac::call(name, vec![b.neg()]));
    }
    Some(Frac::call(name, vec![b.clone()]))
}

/// A formula as a fraction; what is no polynomial in it becomes a kernel.
pub(crate) fn frac(e: &Expr) -> Option<Frac> {
    Some(match e {
        Expr::Real(s) => match imag_literal(s) {
            Some((n, _)) => Frac::i().times(plain::decimal(n)?)?,
            None => Frac::number(plain::decimal(s)?),
        },
        Expr::Id { name, .. } if name.is_infinity() => return None,
        Expr::Id { name, .. } if name.sub.is_none() && name.base == "e" => int(1).exp()?,
        Expr::Id { name, .. } => Frac::name(name),
        Expr::Parens(a) => frac(a)?,
        Expr::Apply { op, args } => match (op, args.as_slice()) {
            (Op::Plus, [a, b]) => frac(a)?.add(&frac(b)?)?,
            (Op::Minus, [a, b]) => frac(a)?.sub(&frac(b)?)?,
            (Op::Minus | Op::Neg, [a]) => frac(a)?.neg(),
            (Op::Mult | Op::Scale, [a, b]) => frac(a)?.mul(&frac(b)?)?,
            (Op::Div, [a, b]) => frac(a)?.div(&frac(b)?)?,
            (Op::Sqrt, [a]) => frac(a)?.root(false)?,
            (Op::Abs, [a]) => Frac::call("absval", vec![frac(a)?]),
            (Op::Factorial, [a]) => {
                let n = frac(a)?.as_number().filter(|n| n.1 == 1 && (0..=30).contains(&n.0))?;
                int(factorial(n.0 as u32)?)
            }
            (Op::Pow, [a, b]) => {
                let (a, b) = (frac(a)?, frac(b)?);
                match b.as_number() {
                    Some((k, 1)) if k.abs() <= 30 => a.pow(k as i32)?,
                    Some((k, 2)) if k.abs() <= 30 => a.root(false)?.pow(k as i32)?,
                    _ if a == int(1).exp()? => b.exp()?,
                    // `2^k`
                    _ if let Expr::Id { name, .. } = &args[1] => {
                        Frac::kernel(Kernel::Power(Box::new(a), field::sortable(name)))
                    }
                    _ => return None,
                }
            }
            _ => return None,
        },
        Expr::Call { .. } => match call_of(e)? {
            ("exp", [a]) => frac(a)?.exp()?,
            ("sqrt", [a]) => frac(a)?.root(false)?,
            ("abs", [a]) => Frac::call("absval", vec![frac(a)?]),
            ("sin", [a]) => sine(&frac(a)?)?,
            ("cos", [a]) => cosine(&frac(a)?)?,
            ("ln", [a]) => Frac::call("ln", vec![frac(a)?]),
            ("Φ", [a]) => Frac::call("Φ", vec![frac(a)?]),
            ("Δ", [a]) => Frac::call("Δ", vec![frac(a)?]),
            ("Δ", [k, a]) => Frac::call("Δ", vec![frac(a)?, frac(k)?]),
            ("δ", [a, b]) => Frac::call("δ", vec![frac(a)?, frac(b)?]),
            ("erf", [a]) => Frac::call("erf", vec![frac(a)?]),
            ("atan", [a]) => Frac::call("atan", vec![frac(a)?]),
            _ => return None,
        },
        _ => return None,
    })
}

/// The value, for the sign.
fn value(f: &Frac) -> Option<f64> {
    fn side(p: &Poly) -> Option<f64> {
        p.iter().try_fold(0.0, |sum, (m, r)| {
            let mut x = r.0 as f64 / r.1 as f64;
            for (k, e) in m {
                let one = match k {
                    Kernel::Root(n) if *n > 0 => (*n as f64).sqrt(),
                    Kernel::Name(n) if n == "π" => std::f64::consts::PI,
                    Kernel::Surd(q) => value(q)?.sqrt(),
                    Kernel::Fun("exp", a) => value(&a[0])?.exp(),
                    Kernel::Fun("ln", a) => value(&a[0])?.ln(),
                    Kernel::Fun("sin", a) => value(&a[0])?.sin(),
                    Kernel::Fun("cos", a) => value(&a[0])?.cos(),
                    _ => return None,
                };
                x *= one.powi(*e);
            }
            Some(sum + x)
        })
    }
    Some(side(&f.n)? / side(&f.d)?)
}

fn sign(f: &Frac) -> Result<i32, String> {
    match value(f) {
        _ if f.is_zero() => Ok(0),
        Some(x) if x > 0.0 => Ok(1),
        Some(x) if x < 0.0 => Ok(-1),
        _ => Err(cases()),
    }
}

/// `c·v^(k/2)·e^(q·v² + a·v)·e^(−r·|v|)·base^v` with a sine or cosine, a step or an impulse, over
/// polynomials in `v`.
#[derive(Debug, Clone)]
struct Term {
    c: Frac,
    /// Twice the power.
    k: i32,
    a: Frac,
    q: Frac,
    r: Option<Frac>,
    base: Frac,
    /// `cos(b·v + c)`, else `sin(b·v + c)`.
    trig: Option<(bool, Frac, Frac)>,
    /// `Φ(v − at)`, or `Φ(at − v)` if false.
    step: Option<(bool, Frac)>,
    /// The `n`-th derivative of `Δ(v − at)`.
    impulse: Option<(u32, Frac)>,
    under: Vec<Vec<Frac>>,
}

impl Term {
    fn new(c: Frac) -> Self {
        Term {
            c,
            k: 0,
            a: int(0),
            q: int(0),
            r: None,
            base: int(1),
            trig: None,
            step: None,
            impulse: None,
            under: vec![],
        }
    }

    fn times(&self, b: &Self) -> Option<Self> {
        fn one<T: Clone>(a: &Option<T>, b: &Option<T>) -> Option<Option<T>> {
            match (a, b) {
                (Some(_), Some(_)) => None,
                (a, b) => Some(a.clone().or(b.clone())),
            }
        }
        let step = match (&self.step, &b.step) {
            // The later one counts.
            (Some((true, x)), Some((true, y))) => {
                Some((true, if value(x)? > value(y)? { x.clone() } else { y.clone() }))
            }
            (x, y) => one(x, y)?,
        };
        Some(Term {
            c: self.c.mul(&b.c)?,
            k: self.k + b.k,
            a: self.a.add(&b.a)?,
            q: self.q.add(&b.q)?,
            r: match (&self.r, &b.r) {
                (Some(x), Some(y)) => Some(x.add(y)?),
                (x, y) => x.clone().or(y.clone()),
            },
            base: self.base.mul(&b.base)?,
            trig: one(&self.trig, &b.trig)?,
            step,
            impulse: one(&self.impulse, &b.impulse)?,
            under: self.under.iter().chain(&b.under).cloned().collect(),
        })
    }

    fn inverse(&self) -> Option<Self> {
        let plain = self.r.is_none()
            && self.trig.is_none()
            && self.step.is_none()
            && self.impulse.is_none()
            && self.under.is_empty()
            && (self.k <= 0 || self.k == 1);
        if !plain {
            return None;
        }
        Some(Term {
            c: int(1).div(&self.c)?,
            k: -self.k,
            a: self.a.neg(),
            q: self.q.neg(),
            base: int(1).div(&self.base)?,
            ..Term::new(int(1))
        })
    }

    fn power(&self) -> Option<u32> {
        (self.k % 2 == 0).then(|| u32::try_from(self.k / 2).ok())?
    }
}

/// `b·v + c` as `(b, c)`.
fn linear(e: &Expr, v: &Ident) -> Option<(Frac, Frac)> {
    match frac(e)?.coefficients(v)?.as_slice() {
        [c, b] => Some((b.clone(), c.clone())),
        _ => None,
    }
}

/// `|v|` as a letter.
fn hide_abs(e: &Expr, v: &Ident) -> Expr {
    let is_v = |a: &Expr| matches!(a, Expr::Id { name, .. } if name == v);
    let all = |args: &[Expr]| args.iter().map(|a| hide_abs(a, v)).collect::<Vec<_>>();
    match e {
        Expr::Apply { op: Op::Abs, args } if is_v(&args[0]) => Expr::id("|v|"),
        Expr::Call { args, .. } if call_of(e).is_some_and(|c| c.0 == "abs") && is_v(&args[0]) => {
            Expr::id("|v|")
        }
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Parens(a) => Expr::Parens(Box::new(hide_abs(a, v))),
        e => e.clone(),
    }
}

struct Reader<'a> {
    v: &'a Ident,
    /// For `ztrans`: sines and powers stay as they are.
    z: bool,
    /// For `fourier`: sines of other letters are powers of e, too.
    all: bool,
}

impl Reader<'_> {
    fn exponential(&self, e: &Expr) -> Option<Term> {
        let hidden = hide_abs(e, self.v);
        let all = frac(&hidden)?.coefficients(&Ident::new("|v|"))?;
        let r = match all.as_slice() {
            [_] => None,
            [_, r] if !r.has(&|k| *k == Kernel::Name(field::sortable(self.v))) => Some(r.neg()),
            _ => return None,
        };
        let c = all[0].coefficients(self.v)?;
        if c.len() > 3 {
            return None;
        }
        let at = |i: usize| c.get(i).cloned().unwrap_or(int(0));
        let mut t = Term { r, q: at(2), ..Term::new(at(0).exp()?) };
        if self.z {
            t.base = at(1).exp()?;
        } else {
            t.a = at(1);
        }
        Some(t)
    }

    fn sum(&self, all: &[(Frac, Frac)]) -> Vec<Term> {
        all.iter().map(|(c, a)| Term { a: a.clone(), ..Term::new(c.clone()) }).collect()
    }

    fn read(&self, e: &Expr) -> Option<Vec<Term>> {
        let v = self.v;
        if !mentions(e, v) {
            let other = |f: &Frac| {
                self.all
                    && f.has(&|k| match k {
                        Kernel::Fun("sin" | "cos", a) => {
                            a[0].has(&|k| matches!(k, Kernel::Name(n) if n != "π"))
                        }
                        _ => false,
                    })
            };
            let f = frac(e)?;
            if !other(&f) {
                return Some(vec![Term::new(f)]);
            }
            let f = as_powers(&f)?;
            return Some(vec![Term::new(f)]);
        }
        let product = |a: &[Term], b: &[Term]| -> Option<Vec<Term>> {
            if a.len() * b.len() > 300 {
                return None;
            }
            a.iter().flat_map(|x| b.iter().map(move |y| x.times(y))).collect()
        };
        let turned = |all: Vec<Term>| -> Vec<Term> {
            all.into_iter().map(|t| Term { c: t.c.neg(), ..t }).collect()
        };
        Some(match e {
            Expr::Id { .. } => vec![Term { k: 2, ..Term::new(int(1)) }],
            Expr::Parens(a) => self.read(a)?,
            Expr::Apply { op, args } => match (op, args.as_slice()) {
                (Op::Plus, [a, b]) => {
                    let mut all = self.read(a)?;
                    all.extend(self.read(b)?);
                    all
                }
                (Op::Minus, [a, b]) => {
                    let mut all = self.read(a)?;
                    all.extend(turned(self.read(b)?));
                    all
                }
                (Op::Minus | Op::Neg, [a]) => turned(self.read(a)?),
                (Op::Mult | Op::Scale, [a, b]) => product(&self.read(a)?, &self.read(b)?)?,
                (Op::Div, [a, b]) => product(&self.read(a)?, &self.under(b)?)?,
                (Op::Sqrt, [Expr::Id { .. }]) => {
                    vec![Term { k: 1, ..Term::new(int(1)) }]
                }
                (Op::Pow, [a, b]) if !mentions(b, v) => {
                    let (k, d) = frac(b)?.as_number()?;
                    if d == 2 && matches!(a, Expr::Id { .. }) && k.abs() < 30 {
                        return Some(vec![Term { k: k as i32, ..Term::new(int(1)) }]);
                    }
                    if d != 1 || k.abs() > 12 {
                        return None;
                    }
                    let one = if k < 0 { self.under(a)? } else { self.read(a)? };
                    (0..k.abs()).try_fold(vec![Term::new(int(1))], |all, _| product(&all, &one))?
                }
                (Op::Pow, [a, b]) if !mentions(a, v) => {
                    let a = frac(a)?;
                    if a == int(1).exp()? {
                        return Some(vec![self.exponential(b)?]);
                    }
                    let (b, c) = linear(b, v)?;
                    if self.z {
                        // `2^(n/2)` is `√2^n`.
                        let power = |f: &Frac| match f.as_number()? {
                            (k, 1) if k.abs() < 30 => a.pow(k as i32),
                            (k, 2) if k.abs() < 30 => a.root(false)?.pow(k as i32),
                            _ => None,
                        };
                        vec![Term { base: power(&b)?, ..Term::new(power(&c)?) }]
                    } else {
                        let ln = Frac::call("ln", vec![a]);
                        vec![Term { a: b.mul(&ln)?, ..Term::new(c.mul(&ln)?.exp()?) }]
                    }
                }
                _ => return None,
            },
            Expr::Call { .. } => self.call(e)?,
            _ => return None,
        })
    }

    /// `1/e`
    fn under(&self, e: &Expr) -> Option<Vec<Term>> {
        if let Some(all) = self.read(e)
            && let [t] = all.as_slice()
            && let Some(t) = t.inverse()
        {
            return Some(vec![t]);
        }
        let c = frac(e)?.coefficients(self.v)?;
        Some(vec![Term { under: vec![c], ..Term::new(int(1)) }])
    }

    fn call(&self, e: &Expr) -> Option<Vec<Term>> {
        let v = self.v;
        let half = |x: i128| Frac::number((x, 2));
        Some(match call_of(e)? {
            ("exp", [a]) => vec![self.exponential(a)?],
            (f @ ("sin" | "cos"), [a]) if self.z => {
                let (b, c) = linear(a, v)?;
                vec![Term { trig: Some((f == "cos", b, c)), ..Term::new(int(1)) }]
            }
            (f @ ("sin" | "cos"), [a]) => {
                let (b, c) = linear(a, v)?;
                let (b, c) = (b.mul(&Frac::i())?, c.mul(&Frac::i())?);
                // e^(i·x)/(2·i) − e^(−i·x)/(2·i)
                let k = if f == "cos" { half(1) } else { half(-1).mul(&Frac::i())? };
                let l = if f == "cos" { k.clone() } else { k.neg() };
                self.sum(&[(k.mul(&c.exp()?)?, b.clone()), (l.mul(&c.neg().exp()?)?, b.neg())])
            }
            (f @ ("sinh" | "cosh"), [a]) if !self.z => {
                let (b, c) = linear(a, v)?;
                let l = if f == "cosh" { half(1) } else { half(-1) };
                self.sum(&[
                    (half(1).mul(&c.exp()?)?, b.clone()),
                    (l.mul(&c.neg().exp()?)?, b.neg()),
                ])
            }
            ("Φ", [a]) => {
                let (b, c) = linear(a, v)?;
                let up = b.as_number()?.0 > 0;
                vec![Term { step: Some((up, c.div(&b)?.neg())), ..Term::new(int(1)) }]
            }
            ("Δ", [a]) => {
                let (b, c) = linear(a, v)?;
                let size = b.as_number()?;
                let at = c.div(&b)?.neg();
                let size = Frac::number((size.1, size.0.abs()));
                vec![Term { impulse: Some((0, at)), ..Term::new(size) }]
            }
            ("Δ", [k, a]) => {
                let (b, c) = linear(a, v)?;
                let (k, 1) = frac(k)?.as_number()? else { return None };
                if b != int(1) {
                    return None;
                }
                vec![Term { impulse: Some((u32::try_from(k).ok()?, c.neg())), ..Term::new(int(1)) }]
            }
            ("δ", [a, b]) if self.z => {
                let difference = Expr::apply(Op::Minus, [a.clone(), b.clone()]);
                let (b, c) = linear(&difference, v)?;
                if b.as_number()?.0.abs() != 1 {
                    return None;
                }
                vec![Term { impulse: Some((0, c.div(&b)?.neg())), ..Term::new(int(1)) }]
            }
            ("combin", [Expr::Id { .. }, k]) => {
                let (k, 1) = frac(k)?.as_number()? else { return None };
                if !(0..=6).contains(&k) {
                    return None;
                }
                let mut all = vec![Term::new(Frac::number((1, factorial(k as u32)?)))];
                for i in 0..k {
                    all = all
                        .iter()
                        .flat_map(|t| {
                            let less = t.c.times((-i, 1)).map(|c| Term { c, ..t.clone() });
                            [Some(Term { k: t.k + 2, ..t.clone() }), less]
                        })
                        .collect::<Option<_>>()?;
                }
                all
            }
            _ => return None,
        })
    }
}

/// Real and imaginary part, each with its digits.
#[derive(Debug, Clone)]
struct Complex((f64, String), (f64, String));

impl Complex {
    /// `(0.1 − 0.2i)`, with a minus of both parts taken out if `turn`.
    fn shown(&self, turn: bool) -> (bool, Expr) {
        let Complex((a, re), (b, im)) = self;
        let size = |s: &str| s.trim_start_matches('-').to_owned();
        let turn = turn && *a <= 0.0 && *b <= 0.0;
        let real = Expr::Real(if turn { size(re) } else { re.clone() });
        if *b == 0.0 {
            return (turn, real);
        }
        let op = if *b < 0.0 && !turn { Op::Minus } else { Op::Plus };
        let e = Expr::apply(op, [real, Expr::Real(format!("{}i", size(im)))]);
        (turn, Expr::Parens(Box::new(e)))
    }
}

// Polynomials in one letter, the constant coefficient first.

fn trimmed(mut p: Vec<Frac>) -> Vec<Frac> {
    while p.last().is_some_and(Frac::is_zero) {
        p.pop();
    }
    p
}

fn product(a: &[Frac], b: &[Frac]) -> Option<Vec<Frac>> {
    if a.is_empty() || b.is_empty() {
        return Some(vec![]);
    }
    let mut out = vec![int(0); a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] = out[i + j].add(&x.mul(y)?)?;
        }
    }
    Some(out)
}

/// The value at `x`.
fn at_place(p: &[Frac], x: &Frac) -> Option<Frac> {
    p.iter().rev().try_fold(int(0), |sum, c| sum.mul(x)?.add(c))
}

/// Quotient and rest.
fn divided(n: &[Frac], d: &[Frac]) -> Option<(Vec<Frac>, Vec<Frac>)> {
    let mut rest = trimmed(n.to_vec());
    let d = trimmed(d.to_vec());
    let lead = d.last()?;
    let mut q = vec![int(0); (rest.len() + 1).saturating_sub(d.len())];
    while rest.len() >= d.len() {
        let shift = rest.len() - d.len();
        let c = rest.last()?.div(lead)?;
        for (i, x) in d.iter().enumerate() {
            rest[shift + i] = rest[shift + i].sub(&c.mul(x)?)?;
        }
        rest.pop();
        rest = trimmed(rest);
        q[shift] = c;
    }
    Some((q, rest))
}

/// `n / Π f^m` as `Σ a/f^j`: for every factor the numerators `a` for `j = 1, 2, …`.
fn split(n: &[Frac], factors: &[(Vec<Frac>, u32)]) -> Option<Vec<Vec<Vec<Frac>>>> {
    let all = factors
        .iter()
        .flat_map(|(f, m)| std::iter::repeat_n(f, *m as usize))
        .try_fold(vec![int(1)], |p, f| product(&p, f))?;
    let size = all.len() - 1;
    let mut columns: Vec<Vec<Frac>> = vec![];
    for (f, m) in factors {
        for j in 1..=*m {
            let power = (0..j).try_fold(vec![int(1)], |p, _| product(&p, f))?;
            let (others, _) = divided(&all, &power)?;
            for k in 0..f.len() - 1 {
                let mut c = vec![int(0); k];
                c.extend(others.iter().cloned());
                c.resize(size, int(0));
                columns.push(c);
            }
        }
    }
    let at = |p: &[Frac], i: usize| p.get(i).cloned().unwrap_or(int(0));
    let mut rows: Vec<Vec<Frac>> = (0..size)
        .map(|i| columns.iter().map(|c| c[i].clone()).chain([at(n, i)]).collect())
        .collect();
    for i in 0..size {
        let pivot = (i..size).find(|r| !rows[*r][i].is_zero())?;
        rows.swap(i, pivot);
        let p = rows[i][i].clone();
        for x in &mut rows[i][i..] {
            *x = x.div(&p)?;
        }
        let row = rows[i].clone();
        for (r, other) in rows.iter_mut().enumerate() {
            if r == i || other[i].is_zero() {
                continue;
            }
            let c = other[i].clone();
            for (x, y) in other[i..].iter_mut().zip(&row[i..]) {
                *x = x.sub(&c.mul(y)?)?;
            }
        }
    }
    let mut found = rows.into_iter().map(|mut r| r.pop());
    factors
        .iter()
        .map(|(f, m)| {
            (0..*m).map(|_| (1..f.len()).map(|_| found.next().flatten()).collect()).collect()
        })
        .collect()
}

/// `f` with `name` replaced, also inside of functions.
fn put(f: &Frac, name: &Kernel, new: &Frac) -> Option<Frac> {
    f.map(&|k, e| {
        let one = match k {
            k if k == name => new.clone(),
            Kernel::Fun("exp", a) => {
                return put(&a[0], name, new)?.times((i128::from(e), 1))?.exp();
            }
            Kernel::Fun(g, a) => {
                Frac::call(g, a.iter().map(|a| put(a, name, new)).collect::<Option<_>>()?)
            }
            k => Frac::kernel(k.clone()),
        };
        one.pow(e)
    })
}

fn impulse(k: usize, at: Frac) -> Frac {
    let mut args = vec![at];
    if k > 0 {
        args.push(int(k as i128));
    }
    Frac::call("Δ", args)
}

/// What the parts of a Fourier transform have to know of the whole.
#[derive(Clone, Copy)]
struct How {
    back: bool,
    decimal: bool,
    /// Bell curves of different widths.
    several_bells: bool,
    /// More than one bell curve.
    several: bool,
}

/// The parts of a Fourier transform, which Mathcad does not bring over one denominator.
#[derive(Default)]
struct Parts {
    /// `c·Δ(…)`
    impulses: Vec<Frac>,
    /// Fractions in the letter of the result, each with the `e^…` in front of it.
    fractions: Vec<(Frac, Frac)>,
    /// `c·Φ(…)`, and what is taken off each of them.
    steps: Vec<Frac>,
    less: Vec<Frac>,
    /// Bell curves and what has no denominator.
    others: Vec<Frac>,
}

fn total(all: &[Frac]) -> Option<Frac> {
    all.iter().try_fold(int(0), |a, b| a.add(b))
}

/// Terms with their signs: only at the beginning of the formula a minus comes first.
fn chain(mut items: Vec<(bool, Expr)>, leads: bool, nested: bool) -> Option<Expr> {
    if items.is_empty() {
        return None;
    }
    let (negative, first) = items.remove(0);
    let first = if negative && !leads && items.iter().any(|(n, _)| !n) {
        return Some(Expr::apply(Op::Minus, [chain(items, false, nested)?, first]));
    } else if negative {
        field::minus(first)
    } else {
        first
    };
    if items.is_empty() {
        return Some(first);
    }
    let paren = |e| Expr::Parens(Box::new(e));
    let several = items.len() > 1;
    if items.iter().all(|(n, _)| *n) {
        let e = chain(items.into_iter().map(|(_, e)| (false, e)).collect(), true, true)?;
        return Some(Expr::apply(Op::Minus, [first, if several { paren(e) } else { e }]));
    }
    let e = chain(items, false, nested)?;
    let minus = several && matches!(&e, Expr::Apply { op: Op::Minus, .. });
    Some(if minus {
        Expr::apply(Op::Plus, [first, paren(e)])
    } else if nested {
        Expr::apply(Op::Plus, [first, e])
    } else {
        field::append(first, e)
    })
}

/// `f` without a minus in front, and whether there was one.
fn signed(f: &Frac, pen: Pen, look: Look) -> Option<(bool, Expr)> {
    let e = pen.show(f, look)?;
    let single = !pen.decimal && f.n.len() == 1 && f.n.values().all(|r| r.0 < 0);
    Some(match pen.show(&f.neg(), look) {
        Some(other) if single || matches!(&e, Expr::Apply { op: Op::Neg, .. }) => (true, other),
        _ => (false, e),
    })
}

/// Above and below as polynomials in `w` with whole complex numbers and no common divisor.
fn lowest(f: &Frac, w: &Ident) -> Option<(Frac, Frac)> {
    let below = Frac::new(f.d.clone(), Poly::from([(Mono::new(), (1, 1))]))?;
    let above = Frac::new(f.n.clone(), Poly::from([(Mono::new(), (1, 1))]))?;
    let (n, d) = (above.coefficients(w)?, below.coefficients(w)?);
    let (mut a, mut b) = (d.clone(), n.clone());
    while !b.is_empty() {
        let (_, r) = divided(&a, &b)?;
        (a, b) = (b, r);
    }
    let (n, _) = divided(&n, &a)?;
    let (d, _) = divided(&d, &a)?;
    let lead = d.last()?.clone();
    let x = Frac::name(w);
    let whole = |p: Vec<Frac>| -> Option<Frac> {
        let mut out = int(0);
        for (k, c) in p.iter().enumerate() {
            out = out.add(&c.div(&lead)?.mul(&x.pow(k as i32)?)?)?;
        }
        Some(out)
    };
    let (n, d) = (whole(n)?, whole(d)?);
    // Whole numbers above and below.
    let k = Frac::new(d.d.clone(), Poly::from([(Mono::new(), (1, 1))]))?;
    let k = k.mul(&Frac::new(n.mul(&k)?.d, Poly::from([(Mono::new(), (1, 1))]))?)?;
    Some((n.mul(&k)?, d.mul(&k)?))
}

/// `1/(1i + ω)` rather than `(ω − 1i)/(ω² + 1)`.
fn complex_fraction(
    f: &Frac,
    front: &Frac,
    w: &Ident,
    pen: Pen,
    turn: bool,
) -> Option<(bool, Expr)> {
    let (mut n, mut d) = lowest(f, w)?;
    if !turn && field::starts_negative(&d) {
        (n, d) = (n.neg(), d.neg());
    }
    let show = |d: &Frac| if turn { pen.show(d, Look::Inner) } else { pen.later(d) };
    let (mut minus, mut below) = (false, show(&d)?);
    if matches!(first_of(&below), Expr::Apply { op: Op::Neg, .. })
        || matches!(first_of(&below), Expr::Real(r) if r.starts_with('-'))
    {
        (n, d) = (n.neg(), d.neg());
        below = pen.show(&d, Look::Inner)?;
    }
    let n = n.mul(front)?;
    let (mut n, single) = (n.clone(), n.n.len() == 1);
    if single && !pen.complex && n.n.values().all(|r| r.0 < 0) {
        (minus, n) = (true, n.neg());
    }
    if d.as_number() == Some((1, 1)) {
        return signed(&f.mul(front)?, pen, Look::Inner);
    }
    Some((minus, Expr::apply(Op::Div, [pen.show(&n, Look::Inner)?, below])))
}

/// The number below the line, if there is nothing else.
fn as_whole(d: &Poly) -> Option<i128> {
    let (m, r) = d.iter().next().filter(|_| d.len() == 1)?;
    (m.is_empty() && r.1 == 1).then_some(r.0)
}

fn first_of(e: &Expr) -> &Expr {
    match e {
        Expr::Apply { op: Op::Plus | Op::Minus, args } if args.len() == 2 => first_of(&args[0]),
        e => e,
    }
}

impl Parts {
    /// `1.0i/(1.0i + 3.3·ω)` for one pole, `1.0/(ω² + 0.25)` for more.
    fn lone_decimal(&self, w: &Ident) -> Option<Expr> {
        let all: Option<Vec<Frac>> = self.fractions.iter().map(|(e, f)| e.mul(f)).collect();
        let (n, d) = lowest(&total(&all?)?, w)?;
        let c = d.coefficients(w)?;
        let scale = match c.as_slice() {
            [c, _] => {
                let (re, im) = c.parts()?;
                (if re.is_zero() { im } else { re }).as_number()?
            }
            c => c.last()?.as_number()?,
        };
        let scale = Frac::number((scale.1, scale.0.abs()));
        let show = |f: &Frac| Pen::DECIMAL.show(&f.mul(&scale)?, Look::Inner);
        Some(Expr::apply(Op::Div, [show(&n)?, show(&d)?]))
    }

    /// `over_two_pi` for the way back.
    fn show(&self, w: &Ident, pen: Pen, over_two_pi: bool) -> Option<Expr> {
        let two_pi = Frac::pi().times((2, 1))?;
        let over = |f: &Frac| if over_two_pi { f.div(&two_pi) } else { Some(f.clone()) };
        let look = if over_two_pi { Look::Inner } else { Look::Top };
        let below = |e: Expr| -> Option<Expr> {
            if !over_two_pi {
                return Some(e);
            }
            Some(Expr::apply(Op::Div, [e, pen.show(&two_pi, Look::Inner)?]))
        };
        let same = |all: &[Frac]| all.windows(2).all(|p| p[0].d == p[1].d);
        let impulses: Vec<Frac> = self.impulses.iter().filter(|f| !f.is_zero()).cloned().collect();
        let (steps, less) = (total(&self.steps)?, total(&self.less)?);
        let fractions =
            total(&self.fractions.iter().map(|(e, f)| e.mul(f)).collect::<Option<Vec<_>>>()?)?;
        let polynomial = |f: &Frac| {
            Frac::new(f.d.clone(), Poly::from([(Mono::new(), (1, 1))]))
                .is_some_and(|d| d.as_number().is_some())
        };
        if fractions.is_zero() || polynomial(&fractions) && steps.is_zero() {
            let others = total(&self.others)?.add(&fractions)?;
            if steps.is_zero() && less.is_zero() {
                if same(&impulses) || pen.decimal || !others.is_zero() {
                    return pen.show(&over(&total(&impulses)?.add(&others)?)?, Look::Top);
                }
                let mut items = sorted(&impulses, pen)?;
                if items.iter().all(|(n, _)| *n)
                    && let Some((n, e @ Expr::Apply { op: Op::Div, .. })) = items.first_mut()
                {
                    // `(−π·Δ(ω − 1))/e^2i − …`
                    (*n, *e) = (false, minus_first(e.clone()));
                }
                return below(chain(items, true, look == Look::Inner)?);
            }
            let both = steps.add(&less)?;
            if pen.decimal
                || impulses.is_empty()
                    && (both.d == steps.d || over_two_pi && as_whole(&steps.d) != Some(1))
            {
                return pen.show(&over(&both.add(&total(&impulses)?)?.add(&others)?)?, Look::Top);
            }
            if impulses.is_empty() {
                // `−X/2 + Y·Φ(ω)`, but `−ω²·π·1i·Φ(ω) + ω²·π·1i/2`
                let first = less.n.len() <= 1;
                let s = match pen.later(&steps)? {
                    s if first => signed(&steps, pen, Look::Inner).unwrap_or((false, s)),
                    s => (false, s),
                };
                // `… − (…)·Φ(−t)`
                let s = match s {
                    (false, Expr::Apply { op: Op::Neg, mut args }) if less.n.len() > 1 => {
                        match args.remove(0) {
                            Expr::Parens(e) => (true, *e),
                            e => (true, e),
                        }
                    }
                    s => s,
                };
                let l = signed(&less, pen, Look::Inner)?;
                let l = if less.n.len() > 1 { fraction_with_minus(&less, pen)? } else { l };
                let items = if less.n.len() > 1 { vec![l, s] } else { vec![s, l] };
                return below(chain(items, true, look == Look::Inner)?);
            }
            // `2·π·Δ(ω) − (… + …)`
            let all = over(&both.add(&total(&impulses)?)?)?;
            let d = Frac::new(all.d.clone(), Poly::from([(Mono::new(), (1, 1))]))?;
            let i = over(&total(&impulses)?)?.mul(&d)?;
            let b = over(&both)?.mul(&d)?;
            let negative = b.n.values().all(|r| r.0 < 0);
            let rest = pen.show(&if negative { b.neg() } else { b.clone() }, Look::Inner)?;
            let rest = if b.n.len() > 1 { Expr::Parens(Box::new(rest)) } else { rest };
            let op = if negative { Op::Minus } else { Op::Plus };
            let e = Expr::apply(op, [pen.show(&i, Look::Inner)?, rest]);
            return Some(match d.as_number() {
                Some((1, 1)) => e,
                _ => Expr::apply(Op::Div, [e, pen.show(&d, Look::Inner)?]),
            });
        }
        if !steps.is_zero() || !less.is_zero() || !self.others.is_empty() {
            return None;
        }
        if impulses.is_empty() {
            // One fraction for all with the same `e^…`.
            let mut groups: Vec<(Frac, Frac)> = vec![];
            for (e, f) in &self.fractions {
                match groups.iter_mut().find(|(g, _)| g == e) {
                    Some((_, sum)) => *sum = sum.add(f)?,
                    None => groups.push((e.clone(), f.clone())),
                }
            }
            if let [(e, f)] = groups.as_slice() {
                let f = over(f)?;
                if f.is_zero() {
                    return Some(Expr::real("0"));
                }
                if f.d.keys().flat_map(|m| m.keys()).any(|k| *k == Kernel::Name("π".into())) {
                    return pen.show(&e.mul(&f)?, Look::Top);
                }
                let (minus, shown) = complex_fraction(&f, e, w, pen, true)?;
                return Some(if minus { minus_first(shown) } else { shown });
            }
            return pen.show(&over(&fractions)?, Look::Top);
        }
        // Impulses and fractions side by side, those with the same `e^…` in one.
        let mut groups: Vec<(Frac, Frac)> = vec![];
        for (e, f) in &self.fractions {
            match groups.iter_mut().find(|(g, _)| g == e) {
                Some((_, sum)) => *sum = sum.add(f)?,
                None => groups.push((e.clone(), f.clone())),
            }
        }
        groups.retain(|(_, f)| !f.is_zero());
        let exponent = |f: &Frac| f.n.keys().next().and_then(|m| m.keys().next_back().cloned());
        groups.sort_by_key(|(e, _)| std::cmp::Reverse(exponent(e)));
        let mut right = vec![];
        for (e, f) in &groups {
            if over_two_pi && groups.len() == 1 {
                // `2·π·(1i/(2·t·π))`
                let (minus, inner) = signed(&f.div(&two_pi)?, pen, Look::Inner)?;
                let front = pen.show(&two_pi.mul(e)?, Look::Inner)?;
                right.push((minus, Expr::apply(Op::Mult, [front, inner])));
                continue;
            }
            right.push(complex_fraction(f, e, w, pen, true)?);
        }
        let left = total(&impulses)?;
        let place = |f: &Frac| f.n.keys().next().and_then(|m| m.keys().next_back().cloned());
        let mixed = groups.len() > 1 && impulses.iter().any(|f| place(f) != place(&impulses[0]));
        if mixed && !over_two_pi {
            // `sin(t)·Φ(t − 1)`: each kind in one.
            right = vec![signed(&fractions, pen, Look::Inner)?];
        }
        let mut items = if groups.len() > 1 && (!mixed || over_two_pi) {
            sorted(&impulses, pen)?
        } else if left.d.iter().any(|(m, r)| m.is_empty() && r.0 != 1) {
            vec![fraction_with_minus(&left, pen)?]
        } else {
            vec![signed(&left, pen, Look::Inner)?]
        };
        items.extend(right);
        below(chain(items, true, look == Look::Inner)?)
    }
}

/// `−(4·ω·1i)/(…)`, but `−(1/(…))`: the minus of a fraction that is all there is.
fn minus_first(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Div, mut args } if !matches!(args[0], Expr::Real(_)) => {
            let below = args.remove(1);
            Expr::apply(Op::Div, [field::minus(args.remove(0)), below])
        }
        Expr::Apply { op: Op::Div, mut args } if matches!(&args[0], Expr::Real(n) if n.ends_with('i')) =>
        {
            if let Expr::Real(n) = &mut args[0] {
                n.insert(0, '-');
            }
            Expr::Apply { op: Op::Div, args }
        }
        e => field::minus(e),
    }
}

/// `−(a − b)/2` for `(−a + b)/2`.
fn fraction_with_minus(f: &Frac, pen: Pen) -> Option<(bool, Expr)> {
    let e = pen.show(f, Look::Inner)?;
    let Expr::Apply { op: Op::Div, args } = &e else { return Some((false, e)) };
    Some(match first_of(&args[0]) {
        Expr::Apply { op: Op::Neg, .. } => (true, pen.show(&f.neg(), Look::Inner)?),
        _ => (false, e),
    })
}

/// Each by itself, in the order of their last kernels.
fn sorted(all: &[Frac], pen: Pen) -> Option<Vec<(bool, Expr)>> {
    let mut all: Vec<&Frac> = all.iter().collect();
    let key = |f: &Frac| {
        f.n.keys().next().map(|m| m.iter().rev().map(|(k, _)| k.clone()).collect::<Vec<_>>())
    };
    all.sort_by_key(|f| std::cmp::Reverse(key(f)));
    // `π·e^2i·Δ(ω + 1)` is last if its number has a negative real part.
    all.sort_by_key(|f| turns_back(f));
    all.into_iter().map(|f| signed(f, pen, Look::Inner)).collect()
}

/// Whether the real part of the number in front, seen without its minus, is below 0.
fn turns_back(f: &Frac) -> bool {
    let Some(m) = f.n.keys().next().filter(|_| f.n.len() == 1) else { return false };
    let angle = m.iter().find_map(|(k, e)| match k {
        Kernel::Fun("exp", a) => {
            let r = a[0].div(&Frac::i())?.as_number()?;
            Some(r.0 as f64 / r.1 as f64 * f64::from(*e))
        }
        _ => None,
    });
    let quarter = if m.contains_key(&Kernel::I) { std::f64::consts::FRAC_PI_2 } else { 0.0 };
    angle.is_some_and(|a| (a + quarter).cos() < 0.0)
}

impl Fricas {
    pub(crate) fn transform(
        &mut self,
        e: &Expr,
        kind: Kind,
        v: &Ident,
        to: &Ident,
    ) -> Result<Expr, String> {
        if mentions(e, to) || v == to {
            return Err(format!(
                "{}: „{to}“ darf hier nicht vorkommen.\nEs ist die Variable des Ergebnisses.",
                kind.word()
            ));
        }
        let complex = !matches!(kind, Kind::Fourier | Kind::InvFourier) && has_i(e);
        let pen = Pen { decimal: self.has_decimal(e), complex, apart: kind == Kind::Laplace };
        let found = match kind {
            Kind::Laplace => self.laplace(e, v, to, pen),
            Kind::InvLaplace => self.laplace_back(e, v, to, pen),
            Kind::Z => self.z(e, v, to, pen),
            Kind::InvZ => self.z_back(e, v, to, pen),
            Kind::Fourier => self.fourier(e, v, to, pen, false),
            Kind::InvFourier => self.fourier(e, v, to, pen, true),
        }?;
        found.ok_or_else(|| format!("{}: dafür kennt Hypatia keine Regel.", kind.word()))
    }

    /// `float, 4` behind a transform.
    pub(crate) fn transform_decimals(&mut self, e: &Expr, digits: u32) -> Option<Expr> {
        let f = self.rounded(&frac(e)?)?;
        let e = Pen::DECIMAL.show(&f, Look::Top)?;
        Some(fewer_digits(&e, digits))
    }

    /// A result written down.
    fn written(&mut self, f: &Frac, pen: Pen) -> Found<Expr> {
        let f = if pen.decimal { some!(self.rounded(f)) } else { f.clone() };
        Ok(pen.show(&f, Look::Top))
    }

    pub(crate) fn rounded(&mut self, f: &Frac) -> Option<Frac> {
        field::decimals(f, &mut |e| {
            let mut names = input::Names::default();
            match self.decimal(e, &mut names, 24) {
                Ok(Expr::Real(s)) => plain::decimal(&s),
                _ => None,
            }
        })
    }

    /// `p` as a product of factors with `v`, each as its coefficients, and what is left.
    #[allow(clippy::type_complexity)]
    fn factors_with(&mut self, p: &Frac, v: &Ident) -> Found<(Frac, Vec<(Vec<Frac>, u32)>)> {
        let c = some!(p.coefficients(v));
        if c.len() == 1 {
            return Ok(Some((p.clone(), vec![])));
        }
        if c.len() == 2 {
            return Ok(Some((int(1), vec![(c, 1)])));
        }
        // Functions and roots are letters to FriCAS.
        let mut hidden: Vec<Kernel> = vec![];
        let mut sum = Sum::new();
        for (m, r) in &p.n {
            let mut f = Factors::new();
            for (k, e) in m {
                let name = match k {
                    Kernel::Name(n) => n.clone(),
                    k => {
                        let i = hidden.iter().position(|h| h == k).unwrap_or_else(|| {
                            hidden.push(k.clone());
                            hidden.len() - 1
                        });
                        format!("\u{f700}{i}")
                    }
                };
                f.insert(Atom::Name(name), *e);
            }
            sum.insert(f, *r);
        }
        let found = some!(self.factors(&sum)?);
        let mut factors = vec![];
        let mut rest = p.clone();
        for (s, m) in found.factors {
            let mut f = Poly::new();
            for (g, r) in &s {
                let mono: Option<Mono> = g
                    .iter()
                    .map(|(a, e)| match a {
                        Atom::Name(n) => Some((
                            match n.strip_prefix('\u{f700}') {
                                Some(i) => hidden.get(i.parse::<usize>().ok()?)?.clone(),
                                None if n == "\u{3}δ" => Kernel::Name("δ".into()),
                                None => Kernel::Name(n.clone()),
                            },
                            *e,
                        )),
                        _ => None,
                    })
                    .collect();
                f.insert(some!(mono), *r);
            }
            let f = some!(Frac::new(f, Poly::from([(Mono::new(), (1, 1))])));
            let c = some!(f.coefficients(v));
            if c.len() > 1 {
                rest = some!(f.pow(-m).and_then(|q| rest.mul(&q)));
                factors.push((c, m.unsigned_abs()));
            }
        }
        Ok(Some((rest, factors)))
    }

    /// The same with factors `v − x` only: `(x, how often)`.
    fn poles(&mut self, p: &Frac, v: &Ident) -> Found<(Frac, Vec<(Frac, u32)>)> {
        let (mut rest, factors) = some!(self.factors_with(p, v)?);
        let mut out = vec![];
        for (f, m) in factors {
            let lead = some!(f.last()).clone();
            rest = some!(lead.pow(m as i32).and_then(|l| rest.mul(&l)));
            match f.as_slice() {
                [q, p] => out.push((some!(q.div(p)).neg(), m)),
                [r, q, p] => {
                    let (half, root) = some!(vertex(r, q, p));
                    let root = some!(root.root(false));
                    out.push((some!(half.add(&root)), m));
                    out.push((some!(half.sub(&root)), m));
                }
                f => out.extend(some!(corners(f)).into_iter().map(|x| (x, m))),
            }
        }
        Ok(Some((rest, out)))
    }

    fn laplace(&mut self, e: &Expr, v: &Ident, to: &Ident, pen: Pen) -> Found<Expr> {
        let s = Frac::name(to);
        let Some(terms) = (Reader { v, z: false, all: false }).read(e) else {
            return self.laplace_other(e, v, to, pen);
        };
        if terms.iter().any(|t| !t.under.is_empty() || !t.q.is_zero()) {
            return self.laplace_other(e, v, to, pen);
        }
        let mut sum = int(0);
        for mut t in terms {
            if let Some(r) = t.r.take() {
                t.a = some!(t.a.sub(&r));
            }
            if let Some((n, at)) = &t.impulse {
                let k = some!(t.power());
                if t.step.is_some() || *n > 0 && (k > 0 || !t.a.is_zero()) {
                    return Ok(None);
                }
                if sign(at)? >= 0 {
                    let up = || {
                        let e = t.a.sub(&s)?.mul(at)?.exp()?;
                        t.c.mul(&s.pow(*n as i32)?)?.mul(&at.pow(k as i32)?)?.mul(&e)
                    };
                    sum = some!(up().and_then(|x| sum.add(&x)));
                }
                continue;
            }
            // ∫ from `at` on
            let from = |at: &Frac| -> Option<Frac> {
                let k = t.power()?;
                let below = s.sub(&t.a)?;
                let mut out = int(0);
                for j in 0..=k {
                    let r = factorial(k)? / factorial(k - j)?;
                    let one = at.pow((k - j) as i32)?.times((r, 1))?;
                    out = out.add(&one.div(&below.pow(j as i32 + 1)?)?)?;
                }
                let e = below.neg().mul(at)?.exp()?;
                t.c.mul(&out)?.mul(&e)
            };
            if t.k % 2 != 0 {
                if t.step.is_some() || t.k < -1 {
                    return Ok(None);
                }
                // Γ(k/2 + 1) = (2·m)!/(4^m·m!)·√π
                let m = (t.k + 1) as u32 / 2;
                let x = || {
                    let r = (factorial(2 * m)?, 4i128.checked_pow(m)?.checked_mul(factorial(m)?)?);
                    let c = t.c.times(r)?.mul(&Frac::pi().root(false)?)?;
                    let below = s.sub(&t.a)?;
                    c.div(&below.pow(m as i32)?.mul(&below.root(false)?)?)
                };
                sum = some!(x().and_then(|x| sum.add(&x)));
                continue;
            }
            let whole = some!(from(&int(0)));
            let part = match &t.step {
                None => whole,
                Some((up, at)) => {
                    let after = if sign(at)? > 0 { some!(from(at)) } else { whole.clone() };
                    if *up { after } else { some!(whole.sub(&after)) }
                }
            };
            sum = some!(sum.add(&part));
        }
        if pen.complex
            && !pen.decimal
            && let Some((minus, e)) = complex_fraction(&sum, &int(1), to, pen, false)
        {
            return Ok(Some(if minus { minus_first(e) } else { e }));
        }
        self.written(&sum, pen)
    }

    /// What has a rule of its own, or stays an integral.
    fn laplace_other(&mut self, e: &Expr, v: &Ident, to: &Ident, pen: Pen) -> Found<Expr> {
        let s = Frac::name(to);
        let is_v = |a: &Expr| matches!(a, Expr::Id { name, .. } if name == v);
        if let Some(("ln", [a])) = call_of(e)
            && let Some((c, zero)) = linear(a, v)
            && zero.is_zero()
        {
            let ln = Frac::call("ln", vec![s.clone()]);
            let mut n = some!(ln.neg().sub(&Frac::name(&Ident::new("γ"))));
            if c != int(1) {
                n = some!(n.add(&Frac::call("ln", vec![c])));
            }
            let f = n.div(&s);
            return self.written(&some!(f), pen);
        }
        if let Some(("exp", [a])) = call_of(e)
            && let Some([zero, b, q]) = frac(a).and_then(|a| a.coefficients(v)).as_deref()
            && zero.is_zero()
            && b.is_zero()
        {
            sign(q)?;
            let f = || {
                // √(π/a)/2·e^(s²/(4·a))·(1 − erf(s/(2·√a)))
                let root = q.neg().root(false)?;
                let erf = Frac::call("erf", vec![s.div(&root.times((2, 1))?)?]);
                let front = Frac::pi().root(false)?.div(&root.times((2, 1))?)?;
                let e = s.pow(2)?.div(&q.times((-4, 1))?)?.exp()?;
                if q.as_number().is_some_and(|q| q.0 > 0) {
                    // `−i·√π·erf(i·s/2) − i·√π`
                    let root = q.root(false)?;
                    let x = s.div(&root.times((2, 1))?)?.mul(&Frac::i())?;
                    // `1i·√π`: the `i` stands in front here.
                    let turned = match root.as_number() {
                        Some(_) => root.mul(&Frac::kernel(Kernel::Root(-1)))?,
                        None => q.neg().root(true)?,
                    };
                    let front = turned.mul(&Frac::pi().root(false)?)?;
                    let front = front.div(&q.times((-2, 1))?)?;
                    return int(1).add(&Frac::call("erf", vec![x]))?.mul(&front)?.mul(&e);
                }
                int(1).sub(&erf)?.mul(&front)?.mul(&e)
            };
            return self.written(&some!(f()), pen);
        }
        if let Expr::Apply { op: Op::Div, args } = e
            && is_v(&args[1])
            && let Some(("sin", [a])) = call_of(&args[0])
            && let Some((b, c)) = linear(a, v)
            && c.is_zero()
        {
            let f = Frac::call("atan", vec![some!(b.div(&s))]);
            return self.written(&f, pen);
        }
        let x = Frac::name(v);
        let kernel = some!(s.mul(&x).map(|e| e.neg()).and_then(|e| e.exp()));
        let body = some!(self.with_kernel(e, &kernel, pen));
        Ok(Some(integral(Expr::real("0"), infinity(), body, v)))
    }

    /// `f(t)·e^…` for an integral or a sum that stays. None if it would hide a rule not known here.
    fn with_kernel(&mut self, e: &Expr, kernel: &Frac, pen: Pen) -> Option<Expr> {
        if crate::is_unknown_call(e) && !matches!(call_of(e), Some(("Φ" | "Δ" | "δ", _))) {
            let k = pen.show(kernel, Look::Inner)?;
            return Some(Expr::apply(Op::Mult, [e.clone(), k]));
        }
        let mut f = frac(e)?.mul(kernel)?;
        if pen.decimal {
            f = self.rounded(&f)?;
        }
        pen.show(&f, Look::Inner)
    }

    fn laplace_back(&mut self, e: &Expr, v: &Ident, to: &Ident, pen: Pen) -> Found<Expr> {
        let f = some!(frac(e));
        let (s, t) = (Kernel::Name(field::sortable(v)), Frac::name(to));
        let root = Kernel::Surd(Box::new(Frac::name(v)));
        // `1/√(s + a)` is `e^(−a·t)` times that of `1/√s`.
        let moved = |k: &Kernel| match k {
            Kernel::Surd(q) if *k != root => match q.coefficients(v)?.as_slice() {
                [a, b] if b.as_number() == Some((1, 1)) => Some(a.clone()),
                _ => None,
            },
            _ => None,
        };
        let shift = f.n.keys().chain(f.d.keys()).flat_map(|m| m.keys()).find_map(moved);
        let (f, front) = match shift {
            None => (f, int(1)),
            Some(a) => {
                let new = some!(Frac::name(v).sub(&a));
                let f = f.map(&|k, e| match k {
                    Kernel::Surd(q) => put(q, &s, &new)?.root(false)?.pow(e),
                    k if *k == s => new.pow(e),
                    k => Frac::kernel(k.clone()).pow(e),
                });
                (some!(f), some!(a.mul(&t).and_then(|x| x.neg().exp())))
            }
        };
        if f.has(&|k| *k == root) {
            // c/s^(m + 1/2) is c·t^(m − 1/2)·4^m·m!/((2·m)!·√π)
            let one = Poly::from([(Mono::new(), (1, 1))]);
            let below = field::by_power(&f.d, &root);
            // Without the root below the line: `1/√s` is `√s/s`.
            let (n, d) = match (below.get(&0), below.get(&1)) {
                (_, None) => (f.n.clone(), f.d.clone()),
                (a, Some(b)) => {
                    let r = Frac::kernel(root.clone());
                    let whole = |p: &Poly| Frac::new(p.clone(), one.clone());
                    let b = some!(whole(b).and_then(|b| b.mul(&r)));
                    let turned = match a {
                        Some(a) => some!(whole(a).and_then(|a| a.sub(&b))),
                        None => b,
                    };
                    let n = some!(whole(&f.n).and_then(|n| n.mul(&turned)));
                    let d = some!(whole(&f.d).and_then(|d| d.mul(&turned)));
                    (n.n, d.n)
                }
            };
            let above = field::by_power(&n, &root);
            let mut plain = int(0);
            if let Some(n) = above.get(&0) {
                let f = some!(Frac::new(n.clone(), d.clone()));
                let mut others = vec![];
                let (a, b) = some!(self.rational_back(&f, v, &t, pen, &mut others)?);
                if !others.is_empty() {
                    return Ok(None);
                }
                plain = some!(a.add(&b));
            }
            // √s·c/s^(m + 1)
            let c = some!(
                above
                    .get(&1)
                    .and_then(|n| Frac::new(n.clone(), d))
                    .and_then(|c| c.mul(&Frac::name(v)))
            );
            if !Frac::new(c.d.clone(), one.clone()).is_some_and(|d| d.has(&|k| *k == s))
                && c.n.keys().any(|m| m.contains_key(&s))
            {
                return Ok(Some(field::constant("undefined")));
            }
            let d = some!(some!(Frac::new(c.d.clone(), one.clone())).coefficients(v));
            let n = some!(Frac::new(c.n.clone(), one));
            if n.has(&|k| *k == s || *k == root) || d.iter().rev().skip(1).any(|c| !c.is_zero()) {
                return Ok(None);
            }
            let m = d.len() as u32 - 1;
            let x = || {
                let r = (4i128.checked_pow(m)?.checked_mul(factorial(m)?)?, factorial(2 * m)?);
                let time = if m == 0 {
                    int(1).div(&t.root(false)?)?
                } else {
                    t.pow(m as i32 - 1)?.mul(&t.root(false)?)?
                };
                n.div(d.last()?)?.times(r)?.mul(&time)?.div(&Frac::pi().root(false)?)
            };
            let sum = x().and_then(|x| x.add(&plain)).and_then(|x| x.mul(&front));
            return self.written(&some!(sum), pen);
        }
        let mut others = vec![];
        let mut sum = int(0);
        for (exp, n) in some!(by_exponential(&f, &s)) {
            let c = some!(exp.coefficients(v));
            let [front, shift] = match c.as_slice() {
                [c] => [c.clone(), int(0)],
                [c, b] => [c.clone(), b.clone()],
                _ => return Ok(None),
            };
            let shift = shift.neg();
            sign(&shift)?;
            let n =
                some!(n.div(&some!(Frac::new(f.d.clone(), Poly::from([(Mono::new(), (1, 1))])))));
            let (mut impulses, mut rest) =
                some!(self.rational_back(&n, v, &t, pen, &mut others)?);
            if !others.is_empty() && !(shift.is_zero() && front.is_zero()) {
                return Ok(None);
            }
            if !shift.is_zero() {
                let later = some!(t.sub(&shift));
                let name = Kernel::Name(field::sortable(to));
                impulses = some!(put(&impulses, &name, &later));
                rest = some!(
                    put(&rest, &name, &later).and_then(|r| r.mul(&Frac::call("Φ", vec![later])))
                );
            }
            let part = || impulses.add(&rest)?.mul(&front.exp()?);
            sum = some!(part().and_then(|p| sum.add(&p)));
        }
        if !others.is_empty() {
            let t = Expr::Id { name: to.clone(), label: None, contextual: false };
            return self.with_others(&sum, &others, pen, &|x| {
                let up = Expr::apply(Op::Mult, [x, t.clone()]);
                Expr::apply(Op::Pow, [field::constant("e"), up])
            });
        }
        let shown = self.written(&sum, pen)?;
        // The one factor below with such a root.
        let below = Frac::new(f.d.clone(), Poly::from([(Mono::new(), (1, 1))]));
        let q = below.and_then(|d| d.coefficients(v)).as_deref().and_then(fourth_root);
        Ok(match q {
            // Without its letter nothing changes.
            Some(q) => shown.map(|e| fourth_shown(e, q)),
            None => shown,
        })
    }

    /// The impulses, and the rest.
    ///
    /// Behind a factor with no exact roots known here come `(c, x)` for `c·e^(x·t)`.
    fn rational_back(
        &mut self,
        f: &Frac,
        s: &Ident,
        t: &Frac,
        pen: Pen,
        others: &mut Vec<[Complex; 2]>,
    ) -> Found<(Frac, Frac)> {
        let one = Poly::from([(Mono::new(), (1, 1))]);
        let d = some!(Frac::new(f.d.clone(), one.clone()));
        let n = some!(some!(Frac::new(f.n.clone(), one)).coefficients(s));
        let (rest, factors) = if pen.complex {
            // `e^(−1i·t)` rather than sines.
            let (rest, poles) = some!(self.poles(&d, s)?);
            (rest, poles.into_iter().map(|(x, m)| (vec![x.neg(), int(1)], m)).collect())
        } else {
            some!(self.factors_with(&d, s)?)
        };
        let n = some!(n.iter().map(|c| c.div(&rest)).collect::<Option<Vec<_>>>());
        let all = some!(
            factors
                .iter()
                .flat_map(|(f, m)| std::iter::repeat_n(f, *m as usize))
                .try_fold(vec![int(1)], |p, f| product(&p, f))
        );
        let (whole, n) = some!(divided(&n, &all));
        let mut impulses = int(0);
        for (k, c) in whole.iter().enumerate() {
            impulses = some!(c.mul(&impulse(k, t.clone())).and_then(|x| impulses.add(&x)));
        }
        let mut out = int(0);
        for ((f, m), parts) in factors.iter().zip(some!(split(&n, &factors))) {
            if f.len() > 3 {
                if *m > 1 {
                    return Ok(None);
                }
                let fourth = factors.len() == 1 && !pen.decimal && needs_fourth_root(f);
                let Some(poles) = corners(f).filter(|_| !fourth) else {
                    if fourth {
                        let r = Frac::name(&Ident::new(FOURTH));
                        let turned = some!(r.mul(&Frac::i()));
                        for x in [turned.clone(), r.clone(), r.neg(), turned.neg()] {
                            let part = || {
                                let slope = x.pow(3)?.mul(&f[4])?.times((4, 1))?;
                                at_place(&parts[0], &x)?.div(&slope)?.mul(&x.mul(t)?.exp()?)
                            };
                            out = some!(part().and_then(|p| out.add(&p)));
                        }
                        continue;
                    }
                    others.extend(some!(self.numeric_poles(f, &parts[0])?));
                    continue;
                };
                for x in poles {
                    // a(x)/f'(x)
                    let part = || {
                        let slope = x.pow(3)?.mul(&f[4])?.times((4, 1))?;
                        at_place(&parts[0], &x)?.div(&slope)?.mul(&x.mul(t)?.exp()?)
                    };
                    out = some!(part().and_then(|p| out.add(&p)));
                }
                continue;
            }
            for (j, a) in parts.iter().enumerate() {
                let part = match f.as_slice() {
                    [q, p] => exponential_back(&a[0], q, p, j, t),
                    [r, q, p] => sines_back(a, [r, q, p], j, t),
                    _ => return Ok(None),
                };
                out = some!(part.and_then(|p| out.add(&p)));
            }
        }
        Ok(Some((impulses, out)))
    }

    /// The roots `x` of `f` with `a(x)/f'(x)` in front of each: `[c, x]`.
    fn numeric_poles(&mut self, f: &[Frac], a: &[Frac]) -> Found<Vec<[Complex; 2]>> {
        // `x` keeps its value in FriCAS: the letter of the polynomial is another one.
        let text = |p: &[Frac], from: usize, x: &str| -> Option<String> {
            let one = |(k, c): (usize, &Frac)| {
                let (n, d) = c.as_number()?;
                let n = if from == 1 { n.checked_mul(k as i128)? } else { n };
                Some(format!("({n}/{d})*{x}^{}", k - from))
            };
            Some(p.iter().enumerate().skip(from).map(one).collect::<Option<Vec<_>>>()?.join("+"))
        };
        let (whole, slope, above) =
            (some!(text(f, 0, "vv")), some!(text(f, 1, "xx")), some!(text(a, 0, "xx")));
        let part = |p: &str| format!("convert({p})@String");
        let got = self.raw(&format!(
            "(digits(45); output(concat([concat([{}, \",\", {}, \",\", {}, \",\", {}, \";\"]) for r in \
             complexSolve(({whole})::Fraction(Polynomial(Integer)), 1/10^40)])))",
            part("numeric(real(rhs(r)), 40)"),
            part("numeric(imag(rhs(r)), 40)"),
            part(&format!("(xx := complexNumeric(rhs(r), 40); real(({above})/({slope})))")),
            part(&format!("(xx := complexNumeric(rhs(r), 40); imag(({above})/({slope})))")),
        ))?;
        let mut all = vec![];
        for r in got.trim_matches('"').split(';').filter(|r| !r.trim_matches('"').is_empty()) {
            let n: Option<Vec<(f64, String)>> = r
                .split(',')
                .map(|s| {
                    let s = output::decimal(s);
                    Some((s.parse::<f64>().ok()?, s))
                })
                .collect();
            let Some([re, im, a, b]) = n.and_then(|n| <[_; 4]>::try_from(n).ok()) else {
                return Ok(None);
            };
            let tidy = |(x, s): (f64, String)| {
                if x.abs() < 1e-22 { (0.0, "0.0".into()) } else { (x, output::rounded(&s, 20)) }
            };
            all.push([Complex(tidy(a), tidy(b)), Complex(tidy(re), tidy(im))]);
        }
        all.sort_by(|[_, a], [_, b]| {
            let same = (a.0.0 - b.0.0).abs() < 1e-15;
            if same { b.1.0.total_cmp(&a.1.0) } else { b.0.0.total_cmp(&a.0.0) }
        });
        // The largest, the smallest, the one between.
        if all.len() == 3 && all.iter().all(|[_, x]| x.1.0 == 0.0) {
            all.swap(1, 2);
        }
        Ok(Some(all))
    }

    /// `exact` and `c·e^(x·t)` (or `c·x^n`) for each of `others`.
    fn with_others(
        &mut self,
        exact: &Frac,
        others: &[[Complex; 2]],
        pen: Pen,
        term: &dyn Fn(Expr) -> Expr,
    ) -> Found<Expr> {
        let mut items = vec![];
        if !exact.is_zero() {
            let exact = if pen.decimal { some!(self.rounded(exact)) } else { exact.clone() };
            items.push(some!(signed(&exact, pen, Look::Inner)));
        }
        for [c, x] in others {
            let first = items.is_empty();
            let (minus, c) = c.shown(!first);
            items.push((minus, Expr::apply(Op::Mult, [c, term(x.shown(false).1)])));
        }
        Ok(chain(items, true, false))
    }

    fn z(&mut self, e: &Expr, v: &Ident, to: &Ident, pen: Pen) -> Found<Expr> {
        let z = Frac::name(to);
        let terms = (Reader { v, z: true, all: false }).read(e);
        let Some(terms) = terms.filter(|all| all.iter().all(|t| t.under.is_empty())) else {
            // c/(n + m) is −c·z^m·(ln((z − 1)/z) + Σ 1/(j·z^j)), j < m.
            let one = Poly::from([(Mono::new(), (1, 1))]);
            if let Some(f) = frac(e)
                && let Some([q, p]) =
                    Frac::new(f.d.clone(), one.clone()).and_then(|d| d.coefficients(v)).as_deref()
                && let Some([c]) =
                    Frac::new(f.n.clone(), one).and_then(|n| n.coefficients(v)).as_deref()
                && let Some((m, 1)) = q.div(p).and_then(|m| m.as_number())
            {
                if m <= 0 {
                    return Ok(Some(field::constant("undefined")));
                }
                if m <= 12 {
                    let sum = || {
                        let mut sum = Frac::call("ln", vec![z.sub(&int(1))?.div(&z)?]);
                        for j in 1..m {
                            sum = sum.add(&z.pow(-(j as i32))?.times((1, j))?)?;
                        }
                        Some(sum.mul(&z.pow(m as i32)?)?.mul(c)?.div(p)?.neg())
                    };
                    return self.written(&some!(sum()), pen);
                }
            }
            let k = Ident::new("_n");
            let renamed = crate::simplest::put_in(
                e,
                &[(Expr::Id { name: v.clone(), label: None, contextual: false }, Expr::id("_n"))],
            );
            let shown = Expr::apply(
                Op::Pow,
                [Expr::id(to.base.clone()), Expr::apply(Op::Neg, [Expr::id("_n")])],
            );
            let body = Expr::apply(Op::Mult, [renamed, shown]);
            let from = Expr::apply(
                Op::Equal,
                [Expr::Id { name: k, label: None, contextual: false }, Expr::real("0")],
            );
            return Ok(Some(Expr::apply(Op::Summation, [from, infinity(), body])));
        };
        let mut sum = int(0);
        for t in terms {
            let k = some!(t.power());
            if !t.q.is_zero() || t.r.is_some() {
                return Ok(None);
            }
            // f(j) without `z`
            let at = |j: i32| -> Option<Frac> {
                let n = i128::from(j);
                let one = t.c.mul(&int(n).pow(k as i32)?)?.mul(&t.base.pow(j)?)?;
                match &t.trig {
                    None => Some(one),
                    Some((cos, b, c)) => {
                        let x = b.times((n, 1))?.add(c)?;
                        match cos {
                            true => one.mul(&cosine(&x)?),
                            false if x.is_zero() => Some(int(0)),
                            false => one.mul(&sine(&x)?),
                        }
                    }
                }
            };
            let whole = |f: &Frac| -> Result<i32, String> {
                match f.as_number() {
                    Some((n, 1)) if n.abs() <= 60 => Ok(n as i32),
                    Some(_) => Err(undefined()),
                    None => Err(cases()),
                }
            };
            if let Some((_, place)) = &t.impulse {
                let j = whole(place)?;
                if j >= 0 && t.step.is_none() {
                    sum = some!(at(j).and_then(|f| f.div(&z.pow(j)?)).and_then(|f| sum.add(&f)));
                }
                continue;
            }
            let all = || -> Option<Frac> {
                let b = &t.base;
                let mut g = match &t.trig {
                    None => z.div(&z.sub(b)?)?,
                    Some((cos, w, c)) => {
                        // z·(z·cos(c) − b·cos(c − w))/(z² − 2·b·z·cos(w) + b²)
                        let f = |x: &Frac| match cos {
                            true => cosine(x),
                            false if x.is_zero() => Some(int(0)),
                            false => sine(x),
                        };
                        let zb = z.mul(b)?;
                        let d =
                            z.pow(2)?.sub(&zb.mul(&cosine(w)?)?.times((2, 1))?)?.add(&b.pow(2)?)?;
                        let n = z.pow(2)?.mul(&f(c)?)?.sub(&zb.mul(&f(&c.sub(w)?)?)?)?;
                        n.div(&d)?
                    }
                };
                for _ in 0..k {
                    g = derivative(&g, to)?.mul(&z)?.neg();
                }
                g.mul(&t.c)
            };
            let mut part = some!(all());
            if let Some((up, from)) = &t.step {
                let m = whole(from)?;
                let mut before = int(0);
                for j in 0..=m {
                    let f = some!(at(j).and_then(|f| f.div(&z.pow(j)?)));
                    let f = if j == m { some!(f.times((1, 2))) } else { f };
                    before = some!(before.add(&f));
                }
                part = if *up { some!(part.sub(&before)) } else { before };
            }
            sum = some!(sum.add(&part));
        }
        let numeric = |k: &Kernel| matches!(k, Kernel::I | Kernel::Root(_));
        if !pen.decimal
            && (pen.complex || sum.n.keys().any(|m| m.keys().any(numeric)))
            && let Some((minus, e)) = complex_fraction(&sum, &int(1), to, pen, false)
        {
            return Ok(Some(if minus { minus_first(e) } else { e }));
        }
        self.written(&sum, pen)
    }

    fn z_back(&mut self, e: &Expr, v: &Ident, to: &Ident, pen: Pen) -> Found<Expr> {
        let (z, n) = (Frac::name(v), Frac::name(to));
        let f = some!(frac(e));
        // e^(1/z) and ln(z/(z − 1))
        if f == some!(some!(int(1).div(&z)).exp()) {
            let n = Expr::Id { name: to.clone(), label: None, contextual: false };
            let below = Expr::apply(Op::Factorial, [n]);
            return Ok(Some(Expr::apply(Op::Div, [Expr::real("1"), below])));
        }
        if f == Frac::call("ln", vec![some!(z.sub(&int(1)).and_then(|d| z.div(&d)))]) {
            let step = Frac::call("Φ", vec![some!(n.sub(&int(1)))]);
            return self.written(&some!(step.div(&n)), pen);
        }
        let g = some!(f.div(&z));
        let one = Poly::from([(Mono::new(), (1, 1))]);
        let d = some!(Frac::new(g.d.clone(), one.clone()));
        let above = some!(some!(Frac::new(g.n.clone(), one)).coefficients(v));
        if d.has(&|k| matches!(k, Kernel::Fun("sin" | "cos", _))) {
            let (rest, factors) = some!(self.factors_with(&d, v)?);
            let above = some!(above.iter().map(|c| c.div(&rest)).collect::<Option<Vec<_>>>());
            let [(f, 1)] = factors.as_slice() else { return Ok(None) };
            let sum = some!(on_a_circle(&above, f, &n, to));
            return self.written(&sum, pen);
        }
        let fourth = !pen.decimal
            && some!(d.coefficients(v)).as_slice().len() == 5
            && needs_fourth_root(&some!(d.coefficients(v)));
        let Some((rest, poles)) = (if fourth { None } else { self.poles(&d, v)? }) else {
            // `0.3·(−1.2 + 0.4i)^n`, if the roots have no simple form.
            let (rest, factors) = some!(self.factors_with(&d, v)?);
            let above = some!(above.iter().map(|c| c.div(&rest)).collect::<Option<Vec<_>>>());
            if factors.iter().any(|(_, m)| *m > 1) {
                return Ok(None);
            }
            if let [(f, 1)] = factors.as_slice()
                && let Some(q) = fourth_root(f).filter(|_| !pen.decimal)
            {
                // a(x)·x^n/(4·x³) with `4·q` below
                let r = Frac::name(&Ident::new(FOURTH));
                let turned = some!(r.mul(&Frac::i()));
                let mut sum = int(0);
                for x in [turned.clone(), r.clone(), r.neg(), turned.neg()] {
                    let part = || {
                        let c = at_place(&above, &x)?.mul(&x)?.div(&f[4])?.times((1, q))?;
                        c.times((1, 4))?.mul(&to_the(&x, &n, to)?)
                    };
                    sum = some!(part().and_then(|p| sum.add(&p)));
                }
                return Ok(self.written(&sum, pen)?.map(|e| fourth_shown(e, q)));
            }
            let mut others = vec![];
            for ((f, _), parts) in factors.iter().zip(some!(split(&above, &factors))) {
                others.extend(some!(self.numeric_poles(f, &parts[0])?));
            }
            let up = Expr::Id { name: to.clone(), label: None, contextual: false };
            return self.with_others(&int(0), &others, pen, &|x| {
                let bare = matches!(&x, Expr::Real(s) if !s.starts_with('-'));
                let wrapped = matches!(x, Expr::Parens(_));
                let x = if bare || wrapped { x } else { Expr::Parens(Box::new(x)) };
                Expr::apply(Op::Pow, [x, up.clone()])
            });
        };
        let above = some!(above.iter().map(|c| c.div(&rest)).collect::<Option<Vec<_>>>());
        let factors: Vec<(Vec<Frac>, u32)> =
            poles.iter().map(|(x, m)| (vec![x.neg(), int(1)], *m)).collect();
        let all = some!(
            factors
                .iter()
                .flat_map(|(f, m)| std::iter::repeat_n(f, *m as usize))
                .try_fold(vec![int(1)], |p, f| product(&p, f))
        );
        let (whole, above) = some!(divided(&above, &all));
        let mut sum = int(0);
        for (k, c) in whole.iter().enumerate() {
            // `z` has no inverse: the integral stays.
            let part = c.mul(&Frac::call("∮", vec![n.clone(), int(k as i128 + 1)]));
            sum = some!(part.and_then(|p| sum.add(&p)));
        }
        for ((x, _), parts) in poles.iter().zip(some!(split(&above, &factors))) {
            for (j, a) in parts.iter().enumerate() {
                let part = || -> Option<Frac> {
                    if x.is_zero() {
                        let at = n.sub(&int(j as i128))?;
                        return a[0].mul(&Frac::call("δ", vec![at, int(0)]));
                    }
                    // C(n, j)·x^(n − j)
                    let mut c = a[0].div(&x.pow(j as i32)?)?;
                    for i in 0..j as i128 {
                        c = c.mul(&n.sub(&int(i))?)?.times((1, i + 1))?;
                    }
                    c.mul(&to_the(x, &n, to)?)
                };
                sum = some!(part().and_then(|p| sum.add(&p)));
            }
        }
        self.written(&sum, pen)
    }

    fn fourier(&mut self, e: &Expr, v: &Ident, to: &Ident, pen: Pen, back: bool) -> Found<Expr> {
        let x = Frac::name(to);
        let w = if back { x.neg() } else { x };
        let grows = |t: &Term| {
            let up = |f: &Frac| f.parts().and_then(|(re, _)| value(&re)).is_some_and(|x| x > 0.0);
            let down = |f: &Frac| up(&f.neg());
            up(&t.q)
                || t.q.is_zero()
                    && t.r.is_none()
                    && matches!(&t.step, Some((later, _)) if if *later { up(&t.a) } else { down(&t.a) })
        };
        let Some(terms) = (Reader { v, z: false, all: true })
            .read(e)
            .filter(|all| all.iter().all(|t| t.k % 2 == 0 && !grows(t)))
        else {
            // It stays an integral.
            let phase = some!(w.mul(&Frac::name(v)).and_then(|p| p.mul(&Frac::i())));
            let body = some!(self.with_kernel(e, &some!(phase.exp()), pen));
            let e = integral(Expr::apply(Op::Neg, [infinity()]), infinity(), body, v);
            let two_pi = some!(Frac::pi().times((2, 1)).and_then(|p| pen.show(&p, Look::Inner)));
            return Ok(Some(if back { Expr::apply(Op::Div, [e, two_pi]) } else { e }));
        };
        let several_bells = terms.iter().filter(|t| !t.q.is_zero()).map(|t| &t.q);
        let several_bells = {
            let mut all: Vec<&Frac> = several_bells.collect();
            all.dedup();
            all.len() > 1
        };
        let several = terms.iter().filter(|t| !t.q.is_zero()).count() > 1;
        let how = How { back, decimal: pen.decimal, several_bells, several };
        let mut parts = Parts::default();
        let mut bells = 0;
        for t in &terms {
            some!(self.fourier_of(t, v, &w, &mut parts, how)?);
            bells += i32::from(!t.q.is_zero());
        }
        // `e^(−t²/4)` over `2·√π`: already without the 2·π.
        if bells > 0 && back {
            if bells < terms.len() as i32 {
                return Ok(None);
            }
            return self.written(&some!(total(&parts.others)), pen);
        }
        let lone = parts.impulses.is_empty()
            && parts.steps.is_empty()
            && parts.less.is_empty()
            && parts.others.is_empty();
        if pen.decimal && lone {
            // `2.0i/(1.0i + 2.0·ω)`: the exact one with decimals for the numbers.
            if !back && let Some(e) = parts.lone_decimal(to) {
                return Ok(Some(e));
            }
            let e = some!(parts.show(to, Pen::EXACT, back));
            return Ok(Some(ones_before_steps(with_points(&e))));
        }
        if pen.decimal {
            let mut round = |all: &mut Vec<Frac>| -> Option<()> {
                for f in all {
                    *f = self.rounded(f)?;
                }
                Some(())
            };
            let two_pi = some!(Frac::pi().times((2, 1)));
            if back {
                let all =
                    [&mut parts.impulses, &mut parts.steps, &mut parts.less, &mut parts.others];
                for f in all.into_iter().flatten() {
                    *f = some!(f.div(&two_pi));
                }
                for (_, f) in &mut parts.fractions {
                    *f = some!(f.div(&two_pi));
                }
            }
            let fractions =
                some!(parts.fractions.iter().map(|(e, f)| e.mul(f)).collect::<Option<Vec<_>>>());
            let mut all: Vec<Frac> =
                [parts.impulses, parts.steps, parts.less, parts.others, fractions].concat();
            all = vec![some!(total(&all))];
            some!(round(&mut all));
            let e = pen.show(&all[0], Look::Top);
            return Ok(if back { e.map(ones_before_steps) } else { e });
        }
        // The same impulse once: `(π − π·1i)·Δ(ω + 1)`.
        let mut impulses: Vec<Frac> = vec![];
        let last = |f: &Frac| f.n.keys().next().map(|m| m.keys().cloned().collect::<Vec<_>>());
        for f in std::mem::take(&mut parts.impulses) {
            let same_place = |g: &&mut Frac| {
                let of = |f: &Frac| last(f).and_then(|k| k.into_iter().next_back());
                let exp = |f: &Frac| f.has(&|k| matches!(k, Kernel::Fun("exp", _)));
                of(g) == of(&f) && !exp(g) && !exp(&f)
            };
            match impulses.iter_mut().find(same_place) {
                Some(g) => *g = some!(g.add(&f)),
                None => impulses.push(f),
            }
        }
        parts.impulses = impulses;
        Ok(parts.show(to, pen, back))
    }

    fn fourier_of(
        &mut self,
        t: &Term,
        v: &Ident,
        w: &Frac,
        parts: &mut Parts,
        how: How,
    ) -> Found<()> {
        let decimal = how.decimal;
        let i = Frac::i();
        let two_pi = some!(Frac::pi().times((2, 1)));
        let k = some!(t.power());
        if let Some((n, at)) = &t.impulse {
            if t.step.is_some() || t.r.is_some() || !t.under.is_empty() || *n > 0 && k > 0 {
                return Ok(None);
            }
            if *n > 0 && !(t.a.is_zero() && t.q.is_zero()) {
                return Ok(None);
            }
            let f = || {
                let e = w.mul(&i)?.add(&t.a)?.add(&t.q.mul(at)?)?.mul(at)?.exp()?;
                t.c.mul(&w.mul(&i)?.neg().pow(*n as i32)?)?.mul(&at.pow(k as i32)?)?.mul(&e)
            };
            parts.others.push(some!(f()));
            return Ok(Some(()));
        }
        if !t.q.is_zero() {
            if t.step.is_some() || t.r.is_some() || !t.under.is_empty() {
                return Ok(None);
            }
            if sign(&t.q)? > 0 {
                return Ok(None);
            }
            parts.others.push(some!(bell(t, k, w, how)));
            return Ok(Some(()));
        }
        // The place `ω − i·a`
        let place = some!(t.a.mul(&i).and_then(|a| w.sub(&a)));
        let (re, _) = some!(t.a.parts());
        if let Some(r) = &t.r {
            if t.step.is_some() || !t.under.is_empty() || sign(r)? <= 0 || !re.is_zero() {
                return if value(r).is_none() { Err(cases()) } else { Ok(None) };
            }
            // Mathcad has the other sign for an odd power (`t·e^(−|t|)`).
            let f = || {
                let ip = place.mul(&i)?;
                let one = int(factorial(k)?).div(&r.sub(&ip)?.pow(k as i32 + 1)?)?;
                let two = int(factorial(k)?).div(&r.add(&ip)?.pow(k as i32 + 1)?)?;
                if k % 2 == 0 { one.add(&two)?.mul(&t.c) } else { two.sub(&one)?.mul(&t.c) }
            };
            parts.fractions.push((int(1), some!(f())));
            return Ok(Some(()));
        }
        let hit = |k: u32, c: &Frac| -> Option<Frac> {
            // (−i)^k·Δ(k, place), turned round for `−t`
            let mut c = c.mul(&i.neg().pow(k as i32)?)?;
            if decimal || !field::is_minus_a_name(&place) {
                return c.mul(&impulse(k as usize, place.clone()));
            }
            if k % 2 == 1 {
                c = c.neg();
            }
            // `Δ(−t)` keeps its place behind the others.
            let at = if place.n.len() > 1 { place.neg() } else { place.clone() };
            c.mul(&impulse(k as usize, at))
        };
        if let Some((up, at)) = &t.step {
            if !t.under.is_empty() {
                return Ok(None);
            }
            if !re.is_zero() {
                sign(at)?;
            }
            let decays = if *up { -sign(&re)? } else { sign(&re)? };
            if decays < 0 {
                return Ok(None);
            }
            let slope = some!(place.mul(&i));
            let front = some!(slope.mul(at).and_then(|x| x.exp()));
            if decays == 0 {
                if k > 0 && !at.is_zero() {
                    return Ok(None);
                }
                let c = || t.c.mul(&Frac::pi())?.mul(&front);
                parts.impulses.push(some!(c().and_then(|c| hit(k, &c))));
            }
            let f = || {
                let mut sum = int(0);
                for j in 0..=k {
                    let r = factorial(k)? / factorial(k - j)?;
                    let r = if (j % 2 == 0) == *up { -r } else { r };
                    let one = at.pow((k - j) as i32)?.times((r, 1))?;
                    sum = sum.add(&one.div(&slope.pow(j as i32 + 1)?)?)?;
                }
                sum.mul(&t.c)
            };
            parts.fractions.push((front, some!(f())));
            return Ok(Some(()));
        }
        if t.under.is_empty() {
            let c = some!(t.c.mul(&two_pi));
            parts.impulses.push(some!(hit(k, &c)));
            return Ok(Some(()));
        }
        if !re.is_zero() {
            return Ok(None);
        }
        // A fraction: over its poles.
        let all = some!(t.under.iter().try_fold(vec![int(1)], |p, f| product(&p, f)));
        let x = Frac::name(v);
        let mut d = int(0);
        for (e, c) in all.iter().enumerate() {
            d = some!(x.pow(e as i32).and_then(|p| p.mul(c)).and_then(|p| d.add(&p)));
        }
        let (rest, poles) = some!(self.complex_poles(&d, v)?);
        let mut n = vec![int(0); k as usize];
        n.push(some!(t.c.div(&rest)));
        let factors: Vec<(Vec<Frac>, u32)> =
            poles.iter().map(|(x, m)| (vec![x.neg(), int(1)], *m)).collect();
        let all = some!(
            factors
                .iter()
                .flat_map(|(f, m)| std::iter::repeat_n(f, *m as usize))
                .try_fold(vec![int(1)], |p, f| product(&p, f))
        );
        let (whole, n) = some!(divided(&n, &all));
        for (k, c) in whole.iter().enumerate().filter(|(_, c)| !c.is_zero()) {
            let c = some!(c.mul(&two_pi));
            parts.impulses.push(some!(hit(k as u32, &c)));
        }
        // `√(−a²)` may be anything.
        let unknown = |k: &Kernel| matches!(k, Kernel::Surd(q) if q.has(&|k| matches!(k, Kernel::Name(n) if n != "π")));
        if poles.iter().any(|(x, _)| x.has(&unknown)) {
            return Err(cases());
        }
        for ((at, _), found) in poles.iter().zip(some!(split(&n, &factors))) {
            let (_, im) = some!(at.parts());
            let side = sign(&im)?;
            for (j, a) in found.iter().enumerate() {
                // 1/(t − at)^(j+1) is 2·π·i·(i·ω)^j/j!·e^(i·ω·at) times Φ(ω), −Φ(−ω) or Φ(ω) − 1/2.
                let c = || {
                    let slope = place.mul(&i)?;
                    let e = slope.mul(at)?.exp()?;
                    let c = two_pi.mul(&i)?.mul(&slope.pow(j as i32)?)?.mul(&e)?.mul(&a[0])?;
                    c.times((1, factorial(j as u32)?))
                };
                let c = some!(c());
                let (c, place) = if side < 0 { (c.neg(), place.neg()) } else { (c, place.clone()) };
                parts.steps.push(some!(c.mul(&Frac::call("Φ", vec![place]))));
                if side == 0 {
                    parts.less.push(some!(c.times((-1, 2))));
                }
            }
        }
        Ok(Some(()))
    }

    /// The poles of a denominator that may have `i` in it.
    fn complex_poles(&mut self, d: &Frac, v: &Ident) -> Found<(Frac, Vec<(Frac, u32)>)> {
        if !d.has(&|k| *k == Kernel::I) {
            return self.poles(d, v);
        }
        // Powers of `v − x`: x is minus the second coefficient over the degree.
        let c = some!(d.coefficients(v));
        let (n, lead) = (c.len() - 1, some!(c.last()).clone());
        let x = some!(c[n - 1].div(&lead).and_then(|x| x.times((-1, n as i128))));
        let power = some!((0..n).try_fold(vec![int(1)], |p, _| product(&p, &[x.neg(), int(1)])));
        let same = some!(power.iter().map(|p| p.mul(&lead)).collect::<Option<Vec<_>>>());
        if same == c {
            return Ok(Some((lead, vec![(x, n as u32)])));
        }
        if n == 2 {
            let (half, root) = some!(vertex(&c[0], &c[1], &c[2]));
            // −9/4 and the like: with `i` inside the root nothing comes out.
            if root.as_number().is_some() {
                let root = some!(root.root(false));
                let both = vec![(some!(half.add(&root)), 1), (some!(half.sub(&root)), 1)];
                return Ok(Some((lead, both)));
            }
        }
        Ok(None)
    }
}

/// `x⁴ + c = 0` at `√(√c/2)·(±1 ± 1i)`.
fn corners(f: &[Frac]) -> Option<Vec<Frac>> {
    let [c, a, b, d, p] = f else { return None };
    if ![a, b, d].iter().all(|x| x.is_zero()) {
        return None;
    }
    let square = c.div(p)?;
    let r = square.root(false).filter(|_| square.as_number().is_some_and(|r| r.0 > 0))?;
    r.as_number()?;
    let side = r.times((1, 2))?.root(false)?;
    let turned = side.mul(&Frac::i())?;
    Some(vec![side.add(&turned)?, turned.sub(&side)?, side.sub(&turned)?, side.add(&turned)?.neg()])
}

/// `p·x² + q·x + r = 0` at `−q/(2·p) ± √(…)`.
fn vertex(r: &Frac, q: &Frac, p: &Frac) -> Option<(Frac, Frac)> {
    let half = q.div(&p.times((-2, 1))?)?;
    Some((half.clone(), half.pow(2)?.sub(&r.div(p)?)?))
}

/// Sines and cosines as powers of e.
fn as_powers(f: &Frac) -> Option<Frac> {
    f.map(&|k, n| {
        let one = match k {
            Kernel::Fun(f @ ("sin" | "cos"), a) => {
                let (x, i) = (a[0].mul(&Frac::i())?, Frac::i());
                let (p, m) = (x.exp()?, x.neg().exp()?);
                if *f == "cos" {
                    p.add(&m)?.times((1, 2))?
                } else {
                    m.sub(&p)?.mul(&i)?.times((1, 2))?
                }
            }
            k => Frac::kernel(k.clone()),
        };
        one.pow(n)
    })
}

/// `(b·z + a)/(p·z² + q·z + r)` times `z`, with a cosine in `q`: `sin(b·n)/sin(b)` on the circle of
/// radius 1, otherwise with the root as it is.
fn on_a_circle(above: &[Frac], f: &[Frac], n: &Frac, name: &Ident) -> Option<Frac> {
    let [r, q, p] = f else { return None };
    let a = above.first()?.div(p)?;
    let b = above.get(1).map_or(Some(int(0)), |b| b.div(p))?;
    if above.len() > 2 {
        return None;
    }
    let (middle, square) = vertex(r, q, p)?;
    // Beside the middle.
    let a = a.add(&b.mul(&middle)?)?;
    let angle = middle.n.keys().flat_map(|m| m.keys()).find_map(|k| match k {
        Kernel::Fun("cos", x) => Some(x[0].clone()),
        _ => None,
    })?;
    // Only the sine or the cosine alone has its own rule.
    if r == p && middle == cosine(&angle)? && (a.is_zero() || b.is_zero()) {
        let x = angle.mul(n)?;
        return b.mul(&cosine(&x)?)?.add(&a.mul(&sine(&x)?)?.div(&sine(&angle)?)?);
    }
    let root = square.root(false)?;
    let below = square.times((2, 1))?;
    let part = |root: Frac| {
        let c = a.mul(&root)?.add(&b.mul(&square)?)?.div(&below)?;
        c.mul(&to_the(&middle.add(&root)?, n, name)?)
    };
    part(root.clone())?.add(&part(root.neg())?)
}

fn derivative(f: &Frac, z: &Ident) -> Option<Frac> {
    let one = Poly::from([(Mono::new(), (1, 1))]);
    let side = |p: &Poly| -> Option<(Frac, Frac)> {
        let whole = Frac::new(p.clone(), one.clone())?;
        let mut out = int(0);
        for (k, c) in whole.coefficients(z)?.iter().enumerate().skip(1) {
            out = out.add(&Frac::name(z).pow(k as i32 - 1)?.mul(c)?.times((k as i128, 1))?)?;
        }
        Some((whole, out))
    };
    let ((n, dn), (d, dd)) = (side(&f.n)?, side(&f.d)?);
    dn.mul(&d)?.sub(&n.mul(&dd)?)?.div(&d.pow(2)?)
}

/// `x^n`; `(e^a)^n` is `e^(a·n)`.
fn to_the(x: &Frac, n: &Frac, name: &Ident) -> Option<Frac> {
    if x.as_number() == Some((1, 1)) {
        return Some(int(1));
    }
    let single = |p: &Poly| -> Option<(Kernel, i32)> {
        let (m, r) = p.iter().next().filter(|(_, r)| **r == (1, 1) && p.len() == 1)?;
        (r.0 == 1 && m.len() == 1).then(|| m.iter().next().map(|(k, e)| (k.clone(), *e)))?
    };
    let one = Poly::from([(Mono::new(), (1, 1))]);
    for (p, other, sign) in [(&x.n, &x.d, 1), (&x.d, &x.n, -1)] {
        if *other == one
            && let Some((Kernel::Fun("exp", a), e)) = single(p)
        {
            return a[0].mul(n)?.times((i128::from(e * sign), 1))?.exp();
        }
    }
    Some(Frac::kernel(Kernel::Power(Box::new(x.clone()), field::sortable(name))))
}

/// `f` by the powers of `e` with `s` in the exponent: `(exponent, numerator)`.
fn by_exponential(f: &Frac, s: &Kernel) -> Option<Vec<(Frac, Frac)>> {
    let late = |k: &Kernel| matches!(k, Kernel::Fun("exp", a) if a[0].has(&|k| k == s));
    let one = Poly::from([(Mono::new(), (1, 1))]);
    if Frac::new(f.d.clone(), one.clone())?.has(&late) {
        return None;
    }
    let mut out: Vec<(Frac, Poly)> = vec![];
    for (m, r) in &f.n {
        let mut exponent = int(0);
        let mut rest = Mono::new();
        for (k, e) in m {
            match k {
                Kernel::Fun("exp", a) if late(k) => {
                    exponent = exponent.add(&a[0].times((i128::from(*e), 1))?)?;
                }
                k => {
                    rest.insert(k.clone(), *e);
                }
            }
        }
        match out.iter_mut().find(|(x, _)| *x == exponent) {
            Some((_, p)) => {
                p.insert(rest, *r);
            }
            None => out.push((exponent, Poly::from([(rest, *r)]))),
        }
    }
    out.into_iter().map(|(x, p)| Some((x, Frac::new(p, one.clone())?))).collect()
}

/// `a/(p·s + q)^(j + 1)`
fn exponential_back(a: &Frac, q: &Frac, p: &Frac, j: usize, t: &Frac) -> Option<Frac> {
    let e = q.div(p)?.mul(t)?.neg().exp()?;
    let c = a.div(&p.pow(j as i32 + 1)?)?.times((1, factorial(j as u32)?))?;
    c.mul(&t.pow(j as i32)?)?.mul(&e)
}

/// `(a[1]·s + a[0])/(p·s² + q·s + r)^(j + 1)`
fn sines_back(a: &[Frac], [r, q, p]: [&Frac; 3], j: usize, t: &Frac) -> Option<Frac> {
    let (middle, below) = vertex(r, q, p)?;
    // ω²; with a minus Mathcad has `sin(√2·1i·t)`.
    let square = below.neg();
    let w = square.root(true)?;
    let wt = match w.as_number() {
        Some(_) => w.mul(t)?,
        None => t.mul(&w)?,
    };
    let (sin, cos) = (Frac::call("sin", vec![wt.clone()]), Frac::call("cos", vec![wt.clone()]));
    let over_w = |f: &Frac, d: &Frac| f.div(&w)?.div(d);
    // The function to 1/(s² + ω²)^(j+1), and to s over it.
    let (plain, with_s) = match j {
        0 => (over_w(&sin, &int(1))?, cos),
        1 => {
            let one = over_w(&sin, &int(1))?.sub(&t.mul(&cos)?)?.div(&square.times((2, 1))?)?;
            (one, over_w(&t.mul(&sin)?, &int(2))?)
        }
        2 => {
            // ((3 − ω²·t²)·sin − 3·ω·t·cos)/(8·ω⁵)
            let first = int(3).sub(&square.mul(&t.pow(2)?)?)?;
            let first = over_w(&first.mul(&sin)?, &int(1))?;
            let one = first.sub(&t.mul(&cos)?.times((3, 1))?)?;
            let one = one.div(&square.pow(2)?.times((8, 1))?)?;
            let two = over_w(&sin, &int(1))?.sub(&t.mul(&cos)?)?.div(&square.times((2, 1))?)?;
            (one, two.mul(t)?.times((1, 4))?)
        }
        _ => return None,
    };
    let front = middle.mul(t)?.exp()?.div(&p.pow(j as i32 + 1)?)?;
    let c = a[0].add(&a[1].mul(&middle)?)?;
    with_s.mul(&a[1])?.add(&plain.mul(&c)?)?.mul(&front)
}

/// `t^k·e^(q·t² + a·t)`, with `back` already over `2·π`.
fn bell(t: &Term, k: u32, w: &Frac, how: How) -> Option<Frac> {
    let (back, several) = (how.back, how.several_bells);
    let i = Frac::i();
    let q = t.q.neg();
    let four = q.times((4, 1))?;
    // The exponent is (a + i·ω)²/(4·q): its number stands in front.
    let b = t.a.add(&w.mul(&i)?)?;
    let exponent = b.pow(2)?.div(&four)?;
    let mut number = Poly::new();
    let mut rest = Poly::new();
    let letters = |k: &Kernel| matches!(k, Kernel::Name(n) if n != "π");
    for (m, r) in &exponent.n {
        if m.keys().any(letters) { &mut rest } else { &mut number }.insert(m.clone(), *r);
    }
    let front = Frac::new(number, exponent.d.clone())?.exp()?;
    let bell = Frac::new(rest, exponent.d.clone())?;
    let moved = !t.a.is_zero() && !bell.has(&|k| *k == Kernel::I);
    let bell = if back && !how.several && moved && !how.decimal {
        Frac::call("exp", vec![bell, int(0)])
    } else {
        bell.exp()?
    };
    // √(π/q)
    let pi = Frac::pi();
    let of_pi = q.div(&pi)?.as_number();
    let (outside, inside) = match (q.as_number(), of_pi) {
        (_, Some((n, d))) => (Frac::number((d, n)).root(false)?, 0),
        (Some((n, d)), _) => {
            let r = Frac::number((n.checked_mul(d)?, 1)).root(false)?;
            let inside = r.n.keys().flat_map(|m| m.keys()).find_map(|k| match k {
                Kernel::Root(x) => Some(*x),
                _ => None,
            });
            let whole = match inside {
                Some(x) => r.div(&Frac::kernel(Kernel::Root(x)))?,
                None => r,
            };
            (whole.times((1, n))?, inside.unwrap_or(1))
        }
        _ => {
            let r = q.root(false)?;
            (int(1).div(&r)?, 1)
        }
    };
    // The powers of t: (d/db)^k, Hermite's polynomials.
    let mut hermite = int(1);
    let slope = b.div(&q.times((2, 1))?)?;
    let mut last = int(0);
    for m in 0..k {
        let next =
            slope.mul(&hermite)?.add(&last.times((i128::from(m), 1))?.div(&q.times((2, 1))?)?)?;
        last = std::mem::replace(&mut hermite, next);
    }
    let mut c = t.c.mul(&front)?.mul(&outside)?.mul(&hermite)?;
    // `√(−π)` for `i·√π`: with the sign Mathcad has, which is the wrong one for `t·e^(−t²)`.
    let (re, im) = c.parts()?;
    let mut negative = false;
    if re.is_zero() && inside > 0 && (k % 2 == 1 || t.k == 0 && !t.a.is_zero()) {
        negative = true;
        c = if k % 2 == 1 { im.neg() } else { im };
    }
    let two_pi = pi.times((2, 1))?;
    if inside == 0 {
        let c = c.mul(&bell)?;
        return if back { c.div(&two_pi) } else { Some(c) };
    }
    let signed = |x: i128| if negative { -x } else { x };
    if back && inside == 1 && k == 0 && !negative && (!how.several || several) {
        return c.div(&pi.root(false)?.times((2, 1))?)?.mul(&bell);
    }
    let root = if several && inside > 1 && !negative {
        Frac::kernel(Kernel::Root(inside)).mul(&pi.root(false)?)?
    } else {
        pi.times((signed(inside), 1))?.root(false)?
    };
    let c = c.mul(&root)?;
    if back { c.div(&two_pi)?.mul(&bell) } else { c.mul(&bell) }
}

/// `1.0·e^(0.5·t)·Φ(t)`
fn ones_before_steps(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Mult, args }
            if matches!(call_of(&args[1]), Some(("Φ", _)))
                && !matches!(&args[0], Expr::Parens(_)) =>
        {
            field::one_in_front(Expr::Apply { op: Op::Mult, args })
        }
        Expr::Apply { op: op @ (Op::Plus | Op::Minus | Op::Div), args } => {
            Expr::Apply { op, args: args.into_iter().map(ones_before_steps).collect() }
        }
        e => e,
    }
}

/// `v⁴ − q` with a whole `q`; written with `q^(1/4)`.
fn fourth_root(f: &[Frac]) -> Option<i128> {
    let [c, a, b, d, p] = f else { return None };
    if ![a, b, d].iter().all(|x| x.is_zero()) {
        return None;
    }
    match c.div(p)?.as_number()? {
        (c, 1) if c != 0 => c.checked_neg(),
        _ => None,
    }
}

/// Whether the roots of `v⁴ − q` are better written with `q^(1/4)`: not for `x⁴ + 1` or `x⁴ + 4`,
/// where `√2` is enough.
fn needs_fourth_root(f: &[Frac]) -> bool {
    let plain = |x: Frac| x.has(&|k| matches!(k, Kernel::Root(n) if *n != 2));
    fourth_root(f).is_some() && corners(f).is_none_or(|all| all.into_iter().any(plain))
}

/// The letter for `q^(1/4)` while calculating.
const FOURTH: &str = "\u{1}q";

/// Its powers put in: `(−2)^(3/4)`, `√2·1i`.
fn fourth_shown(e: Expr, q: i128) -> Expr {
    let is_it = |e: &Expr| matches!(e, Expr::Id { name, .. } if name.base == FOURTH);
    let root = |k: &str| {
        let up = Expr::apply(Op::Div, [Expr::real(k), Expr::real("4")]);
        let q = Expr::real(q.to_string());
        let q = if matches!(&q, Expr::Real(n) if n.starts_with('-')) { field::paren(q) } else { q };
        Expr::apply(Op::Pow, [q, up])
    };
    match e {
        e if is_it(&e) => root("1"),
        Expr::Apply { op: Op::Pow, args } if is_it(&args[0]) => match &args[1] {
            Expr::Real(k) if k == "2" => {
                let r = Expr::apply(Op::Sqrt, [Expr::real(q.abs().to_string())]);
                if q < 0 { Expr::apply(Op::Mult, [r, Expr::real("1i")]) } else { r }
            }
            Expr::Real(k) => root(k),
            up => Expr::apply(Op::Pow, [field::paren(root("1")), up.clone()]),
        },
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(|a| fourth_shown(a, q)).collect() }
        }
        Expr::Parens(a) => field::paren(fourth_shown(*a, q)),
        e => e,
    }
}

/// `2·ω` as `2.0·ω`; powers stay whole.
fn with_points(e: &Expr) -> Expr {
    match e {
        Expr::Real(s) => match s.strip_suffix('i') {
            Some(n) => Expr::Real(format!("{n}.0i")),
            None => Expr::Real(format!("{s}.0")),
        },
        Expr::Parens(a) => Expr::Parens(Box::new(with_points(a))),
        Expr::Apply { op: Op::Pow, args } if matches!(args[1], Expr::Real(_)) => {
            Expr::apply(Op::Pow, [with_points(&args[0]), args[1].clone()])
        }
        Expr::Apply { op, args } => {
            Expr::Apply { op: *op, args: args.iter().map(with_points).collect() }
        }
        e => e.clone(),
    }
}

fn fewer_digits(e: &Expr, digits: u32) -> Expr {
    let all = |v: &[Expr]| v.iter().map(|e| fewer_digits(e, digits)).collect::<Vec<_>>();
    match e {
        Expr::Real(s) => {
            let (sign, s) = s.strip_prefix('-').map_or(("", s.as_str()), |s| ("-", s));
            let (n, i) = s.strip_suffix('i').map_or((s, ""), |n| (n, "i"));
            // The powers stay whole.
            if !n.contains('.') {
                return e.clone();
            }
            let short = crate::output::rounded(n, digits as usize);
            let point = if short.contains('.') { "" } else { ".0" };
            Expr::Real(format!("{sign}{short}{point}{i}"))
        }
        Expr::Parens(a) => Expr::Parens(Box::new(fewer_digits(a, digits))),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
        e => e.clone(),
    }
}

fn infinity() -> Expr {
    field::constant("∞")
}

fn integral(from: Expr, to: Expr, body: Expr, v: &Ident) -> Expr {
    let v = Expr::Id { name: v.clone(), label: None, contextual: false };
    Expr::apply(Op::Integral, [from, to, body, v])
}

/// `∫ (e^(_n·1i))^k·e^(_n·n·1i) d_n` over `2·π`: what Mathcad leaves of `z^k`.
pub(crate) fn around_the_circle(n: Expr, k: u32) -> Expr {
    let v = || Expr::id("_n");
    let times = |a: Expr, b: Expr| Expr::apply(Op::Mult, [a, b]);
    let power = |x: Expr| Expr::apply(Op::Pow, [field::constant("e"), x]);
    let mut first = power(times(v(), Expr::real("1i")));
    if k > 1 {
        first = Expr::apply(Op::Pow, [Expr::Parens(Box::new(first)), Expr::real(k.to_string())]);
    }
    let body = times(first, power(times(times(v(), n), Expr::real("1i"))));
    let pi = || field::constant("π");
    let e = integral(Expr::apply(Op::Neg, [pi()]), pi(), body, &Ident::new("_n"));
    Expr::apply(Op::Div, [e, times(Expr::real("2"), pi())])
}

/// `|x|`
pub(crate) fn absolute(x: Expr) -> Expr {
    Expr::apply(Op::Abs, [x])
}
