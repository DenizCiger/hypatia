//! Derivative, integral, sum and product with `=`. Mathcad works these out numerically
//! (recordings, set 8): sums and products term by term, the others to about 13 digits, where
//! its own last digits come from its method (`12.000000000000014` for `d/dx x³` at 2) and cannot be matched.

use crate::Error;
use crate::complex::Cx;
use crate::expr::{Func, Scope, UserFn, Value, eval, origin};
use hypatia_model::{Expr, Ident, Op};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// More terms than this are an error, not a hang.
const MAX_TERMS: f64 = 1.0e8;

pub fn template(op: Op, args: &[Expr], scope: &Scope, depth: usize) -> Result<Value, Error> {
    match (op, args) {
        (Op::Derivative | Op::PartDerivative, [var, order, body]) => {
            derivative(var, order, body, scope, depth)
        }
        (Op::Integral, [lo, hi, body, var]) => integral(lo, hi, body, var, scope, depth),
        (Op::Summation | Op::Product, [from, upper, body]) => {
            series(op == Op::Product, from, upper, body, scope, depth)
        }
        _ => Err(Error::Unsupported("Vorlage mit dieser Anzahl von Stellen")),
    }
}

thread_local! {
    /// The value of the variable at which the body of a derivative, integral or sum failed last.
    static FAILED: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// Where a body failed since this was last asked, for the frame around the error.
pub fn failed_at() -> Option<f64> {
    FAILED.take()
}

/// `f′` and `f″`: the function and how often it is differentiated.
pub fn primed(func: &Expr) -> Option<(&Expr, usize)> {
    let mut e = func;
    let mut n = 0;
    while let Expr::Apply { op: Op::FunctionDerivative, args } = e {
        let [inner] = args.as_slice() else { return None };
        e = inner;
        n += 1;
    }
    (n > 0).then_some((e, n))
}

/// How often a function that is a derivative itself (see [`derived`]) is differentiated, and of what.
fn of_derivative(u: &UserFn) -> Option<(usize, &Expr)> {
    match (&u.body, u.params.as_slice()) {
        (Expr::Apply { op: Op::Derivative, args }, [param]) => match args.as_slice() {
            [Expr::Id { name, .. }, n, body] if name == param => match n {
                Expr::Placeholder => Some((1, body)),
                Expr::Real(n) => n.parse().ok().map(|n| (n, body)),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// `f′` as a function: the derivative of a function of one variable (`Strg+Ä`), as in `h := f′`.
pub fn derived(f: &Expr, order: usize, scope: &Scope, depth: usize) -> Result<UserFn, Error> {
    let f = match eval(f, scope, depth + 1)? {
        Value::Func(f) => f,
        _ => {
            return Err(match f {
                Expr::Id { name, .. } => Error::NotAFunction(name.clone()),
                _ => Error::Unsupported("Aufruf eines Ausdrucks"),
            });
        }
    };
    let several = |name: String| Error::ArgCount { name, got: 1 };
    let (name, param, body, before, inner) = match &f {
        Func::User(u) => {
            let [param] = u.params.as_slice() else { return Err(several(u.name.to_string())) };
            // Once more is the next order, not the derivative of numbers that are derivatives.
            let (n, body) = of_derivative(u).unwrap_or((0, &u.body));
            let mut inner = u.scope.clone();
            inner.insert(u.name.clone(), Value::Func(f.clone()));
            (u.name.to_string(), param.clone(), body.clone(), n, inner)
        }
        Func::Builtin(b) if b.takes(1) => {
            let x = Expr::id("x");
            (b.name.to_owned(), Ident::new("x"), Expr::call(Expr::id(b.name), [x]), 0, Scope::new())
        }
        Func::Builtin(b) => return Err(several(b.name.to_owned())),
    };
    let order = order + before;
    if order > 8 {
        return Err(Error::Unsupported("Ordnung der Ableitung"));
    }
    let var = Expr::Id { name: param.clone(), label: None, contextual: false };
    let body = Expr::apply(Op::Derivative, [var, Expr::real(order.to_string()), body]);
    Ok(UserFn::new(Ident::new(format!("{name}′")), vec![param], body, &inner))
}

/// `f′(a)`: the derivative of a function of one variable at a point.
pub fn prime_call(
    f: &Expr,
    order: usize,
    args: &[Expr],
    scope: &Scope,
    depth: usize,
) -> Result<Value, Error> {
    let u = derived(f, order, scope, depth)?;
    let ([param], [arg], Some((order, body))) = (u.params.as_slice(), args, of_derivative(&u))
    else {
        return Err(Error::ArgCount { name: u.name.to_string(), got: args.len() });
    };
    let x = eval(arg, scope, depth + 1)?;
    derivative_at(&mut Body::new(body, param, u.scope.clone(), depth), x, order)
}

fn name(e: &Expr) -> Result<&Ident, Error> {
    match e {
        Expr::Id { name, .. } => Ok(name),
        _ => Err(Error::Placeholder),
    }
}

fn real(e: &Expr, scope: &Scope, depth: usize) -> Result<f64, Error> {
    eval(e, scope, depth + 1)?.real()
}

/// The body as a function of the real variable `var`.
struct Body<'a> {
    body: &'a Expr,
    var: &'a Ident,
    scope: Scope,
    depth: usize,
    /// The largest absolute value seen, to tell noise from a result.
    biggest: f64,
    /// The variable's value for `t` is `from + t·along`.
    from: Cx,
    along: Cx,
    part: Which,
}

/// Which part of the body's values is meant.
#[derive(Clone, Copy)]
enum Which {
    /// All of it; a complex value is an error.
    Real,
    Re,
    Im,
}

impl<'a> Body<'a> {
    fn new(body: &'a Expr, var: &'a Ident, scope: Scope, depth: usize) -> Self {
        let (from, along) = (Cx::real(0.0), Cx::real(1.0));
        Self { body, var, scope, depth, biggest: 0.0, from, along, part: Which::Real }
    }

    fn at(&mut self, t: f64) -> Result<f64, Error> {
        let place = self.from.add(Cx::new(t * self.along.re, t * self.along.im));
        self.scope.insert(self.var.clone(), Value::complex(place));
        let part = self.part;
        let v = eval(self.body, &self.scope, self.depth + 1)
            .and_then(|v| match (part, v) {
                (Which::Re, Value::Complex(z)) => Ok(z.re),
                (Which::Im, Value::Complex(z)) => Ok(z.im),
                (Which::Im, v) => v.real().map(|_| 0.0),
                (_, v) => v.real(),
            })
            .inspect_err(|_| FAILED.set(Some(t)))?;
        self.biggest = self.biggest.max(v.abs());
        if v.is_finite() { Ok(v) } else { Err(Error::Overflow) }
    }
}

fn derivative(
    var: &Expr,
    order: &Expr,
    body: &Expr,
    scope: &Scope,
    depth: usize,
) -> Result<Value, Error> {
    let var = name(var)?;
    let n = match order {
        Expr::Placeholder => 1.0,
        e => real(e, scope, depth)?,
    };
    if n < 0.0 || n.fract() != 0.0 || n > 8.0 {
        return Err(Error::Unsupported("Ordnung der Ableitung"));
    }
    let x = scope.get(var).ok_or_else(|| Error::Undefined(var.clone()))?.clone();
    let mut f = Body::new(body, var, scope.clone(), depth);
    derivative_at(&mut f, x, n as usize)
}

/// The derivative at a real or complex place, real or complex itself: then both parts by themselves, going
/// along the real axis.
fn derivative_at(f: &mut Body, x: Value, n: usize) -> Result<Value, Error> {
    let t = match x {
        Value::Complex(z) => {
            f.from = Cx::new(0.0, z.im);
            z.re
        }
        x => {
            let t = x.real()?;
            match nth_derivative(f, t, n) {
                Ok(v) => return Ok(Value::Real(v)),
                Err(e) => {
                    // An error of its own, or a complex value?
                    f.part = Which::Im;
                    if !f.at(t).is_ok_and(|v| v != 0.0) {
                        return Err(e);
                    }
                }
            }
            t
        }
    };
    let mut part = |p| {
        f.part = p;
        f.biggest = 0.0;
        nth_derivative(f, t, n)
    };
    let (re, im) = (part(Which::Re)?, part(Which::Im)?);
    // One of the two is often only what is left of rounding.
    let clean = |v: f64, other: f64| if v.abs() < 1e-13 * other.abs() { 0.0 } else { v };
    Ok(Value::complex(Cx::new(clean(re, im), clean(im, re))))
}

/// The derivative of order `n` at `x`. How wide the function's features are is not known (`x = 254`
/// with a bell curve 4 wide, `sin(100·x)`), so several first steps are tried and the one whose
/// extrapolation settles best wins.
fn nth_derivative(f: &mut Body, x: f64, n: usize) -> Result<f64, Error> {
    // Mathcad reports an error where the function itself has none (`1/x` at 0).
    let centre = f.at(x)?;
    if n == 0 {
        return Ok(centre);
    }
    let mut found: Option<(f64, f64)> = None;
    let mut failed = Error::Overflow;
    let mut h = 0.05 * x.abs().max(0.1);
    for _ in 0..6 {
        match ridders(f, x, n, h) {
            Ok((value, err)) if found.is_none_or(|(_, e)| err < e) => found = Some((value, err)),
            Ok(_) => {}
            // Too wide a step leaves the function's domain (`ln x` near 0).
            Err(e) => failed = e,
        }
        h /= 8.0;
    }
    found.map(|(value, _)| value).ok_or(failed)
}

/// Central differences of order `n` for steps shrinking from `first`, extrapolated to step 0
/// (Ridders' method): the value and how far it may be off.
fn ridders(f: &mut Body, x: f64, n: usize, first: f64) -> Result<(f64, f64), Error> {
    const SHRINK: f64 = 1.4;
    const LEVELS: usize = 10;
    let mut binom = vec![1.0f64];
    for k in 1..=n {
        binom.push(binom[k - 1] * (n - k + 1) as f64 / k as f64);
    }
    let central = |f: &mut Body, h: f64| -> Result<f64, Error> {
        let mut sum = 0.0;
        for (k, c) in binom.iter().enumerate() {
            let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
            sum += sign * c * f.at(x + (n as f64 / 2.0 - k as f64) * h)?;
        }
        Ok(sum / h.powi(n as i32))
    };
    let mut h = first;
    f.biggest = 0.0;
    let mut table = vec![vec![0.0; LEVELS]; LEVELS];
    table[0][0] = central(f, h)?;
    let (mut best, mut err) = (table[0][0], f64::MAX);
    let mut reached = h;
    for i in 1..LEVELS {
        h /= SHRINK;
        table[0][i] = central(f, h)?;
        let mut fac = SHRINK * SHRINK;
        for j in 1..=i {
            table[j][i] = (table[j - 1][i] * fac - table[j - 1][i - 1]) / (fac - 1.0);
            fac *= SHRINK * SHRINK;
            let e = (table[j][i] - table[j - 1][i])
                .abs()
                .max((table[j][i] - table[j - 1][i - 1]).abs());
            if e <= err {
                err = e;
                best = table[j][i];
                reached = h;
            }
        }
        // The error grows again once rounding wins.
        if (table[i][i] - table[i - 1][i - 1]).abs() >= 2.0 * err {
            break;
        }
    }
    // What is left of rounding next to the sizes involved is zero (`|x − 2|` at 2: Mathcad gives 0).
    if best.abs() < 1e-12 * f.biggest / first.powi(n as i32) {
        best = 0.0;
    }
    // Entries that agree by chance do not make it better than rounding allows.
    let rounding = f64::EPSILON * f.biggest / reached.powi(n as i32);
    if best.is_finite() { Ok((best, err.max(rounding))) } else { Err(Error::Overflow) }
}

fn integral(
    lo: &Expr,
    hi: &Expr,
    body: &Expr,
    var: &Expr,
    scope: &Scope,
    depth: usize,
) -> Result<Value, Error> {
    let var = name(var)?;
    let (a, b) = (bound(lo, scope, depth)?, bound(hi, scope, depth)?);
    let mut f = Body::new(body, var, scope.clone(), depth);
    if a == b {
        return Ok(Value::Real(0.0));
    }
    let (sign, a, b) = if a < b { (1.0, a, b) } else { (-1.0, b, a) };
    // The sheet is worked out again at every key, and these take their time.
    let key = if a.is_finite() && b.is_finite() {
        None
    } else {
        let mut key = format!("{sign} {a:?} {b:?} {var:?} ");
        known_by(body, scope, 0, &mut key).then_some(key)
    };
    if let Some(key) = &key
        && let Ok(done) = DONE.lock()
        && let Some(r) = done.get(key)
    {
        return r.clone();
    }
    let mut result = area(&mut f, a, b, sign);
    if result.is_err() {
        // A complex integrand: both parts by themselves.
        f.part = Which::Im;
        let some = |a: f64, b: f64| if a.is_finite() { (a, b) } else { (-b, b) };
        let (from, to) = if b.is_finite() { some(a, b) } else { some(a, a.max(0.0) + 1.0) };
        let mut places = [0.5, 0.01, 0.25, 0.75, 0.99].iter().map(|k| from + k * (to - from));
        if places.any(|t| f.at(t).is_ok_and(|v| v != 0.0)) {
            f.part = Which::Re;
            let re = area(&mut f, a, b, sign).and_then(|v| v.real());
            f.part = Which::Im;
            let im = area(&mut f, a, b, sign).and_then(|v| v.real());
            result = re.and_then(|re| Ok(Value::complex(Cx::new(re, im?))));
        }
    }
    if let Some(key) = key
        && !crate::kept::given_up()
        && let Ok(mut done) = DONE.lock()
    {
        if done.len() > 500 {
            done.clear();
        }
        done.insert(key, result.clone());
    }
    result
}

/// Improper integrals worked out before, by what they depend on.
static DONE: LazyLock<Mutex<HashMap<String, Result<Value, Error>>>> = LazyLock::new(Mutex::default);

/// `e` and all values it uses, as text; false if they cannot be written down.
fn known_by(e: &Expr, scope: &Scope, depth: usize, out: &mut String) -> bool {
    use std::fmt::Write;
    fn names<'a>(e: &'a Expr, all: &mut Vec<&'a Ident>) {
        match e {
            Expr::Id { name, .. } => {
                if !all.contains(&name) {
                    all.push(name);
                }
            }
            Expr::Parens(a) => names(a, all),
            Expr::Apply { args, .. } | Expr::Sequence(args) | Expr::Stack(args) => {
                args.iter().for_each(|a| names(a, all));
            }
            Expr::Matrix { items, .. } => items.iter().for_each(|a| names(a, all)),
            Expr::Call { func, args } => {
                names(func, all);
                args.iter().for_each(|a| names(a, all));
            }
            _ => {}
        }
    }
    if depth > 8 || out.len() > 20_000 || write!(out, "{e:?}").is_err() {
        return false;
    }
    // `v[1` hangs on it without naming it.
    if write!(out, "|{}", origin(scope)).is_err() {
        return false;
    }
    let mut all = vec![];
    names(e, &mut all);
    all.into_iter().all(|n| match scope.get(n) {
        None => true,
        Some(Value::Func(Func::User(f))) => {
            write!(out, "|{n:?}({:?})=", f.params).is_ok()
                && known_by(&f.body, &f.scope, depth + 1, out)
        }
        Some(Value::Func(_)) => false,
        Some(v) => write!(out, "|{n:?}={v:?}").is_ok(),
    })
}

fn area(f: &mut Body, a: f64, b: f64, sign: f64) -> Result<Value, Error> {
    let total = match (a.is_finite(), b.is_finite()) {
        (true, true) => adaptive(f, a, b, 2000)?.0,
        (true, false) => tail(f, a, 1.0)?,
        (false, true) => tail(f, b, -1.0)?,
        (false, false) => tail(f, 0.0, -1.0)? + tail(f, 0.0, 1.0)?,
    };
    if total.is_finite() { Ok(Value::Real(sign * total)) } else { Err(Error::Overflow) }
}

/// A limit of an integral; `∞` and `−∞` are allowed only here.
fn bound(e: &Expr, scope: &Scope, depth: usize) -> Result<f64, Error> {
    match e {
        Expr::Id { name, .. } if name.is_infinity() && !scope.contains_key(name) => {
            Ok(f64::INFINITY)
        }
        Expr::Parens(a) => bound(a, scope, depth),
        Expr::Apply { op: Op::Neg | Op::Minus, args } if args.len() == 1 => {
            Ok(-bound(&args[0], scope, depth)?)
        }
        e => real(e, scope, depth),
    }
}

/// The integral from `from` on without end, upwards (`dir` 1) or downwards (−1): pieces that
/// double in length, until they add nothing. Pieces that do not shrink have no sum.
fn tail(f: &mut Body, from: f64, dir: f64) -> Result<f64, Error> {
    /// A bell curve somewhere to the right must not be missed: go on at least to `2^EARLY`.
    const EARLY: i32 = 16;
    const LAST: i32 = 900;
    let none = || Error::Domain { name: "Integral".into(), rule: "ein endlicher Wert".into() };
    let (mut total, mut size) = (0.0f64, 0.0f64);
    let mut small = 0;
    let mut before = f64::INFINITY;
    for k in 0..LAST {
        let (s, e) = (if k == 0 { 0.0 } else { 2f64.powi(k - 1) }, 2f64.powi(k));
        let parts = if k <= EARLY { 8 } else { 1 };
        let step = (e - s) / f64::from(parts);
        let (mut piece, mut err) = (0.0, 0.0);
        for i in 0..parts {
            let a = from + dir * (s + step * f64::from(i));
            let b = from + dir * (s + step * f64::from(i + 1));
            let (v, d) = match adaptive(f, a.min(b), a.max(b), 200) {
                Ok(r) => r,
                // `x²` itself overflows far out, where nothing is left to add.
                Err(_) if k > EARLY && before < 1e-12 * size => return Ok(total),
                Err(e) => return Err(e),
            };
            piece += v;
            err += d;
        }
        total += piece;
        size = size.max(total.abs());
        if err > 1e-9 * size {
            return Err(none());
        }
        small = if piece.abs() <= 1e-17 * size { small + 1 } else { 0 };
        if k >= EARLY && small >= 3 {
            return Ok(total);
        }
        before = piece.abs();
    }
    if before < 1e-12 * size { Ok(total) } else { Err(none()) }
}

/// The integral over a finite interval and its estimated error.
fn adaptive(f: &mut Body, a: f64, b: f64, splits: usize) -> Result<(f64, f64), Error> {
    // Adaptive Gauss-Kronrod (7, 15); the worst interval is halved until the error is small.
    let mut parts = vec![kronrod(f, a, b)?];
    for _ in 0..splits {
        let total: f64 = parts.iter().map(|p| p.value).sum();
        let err: f64 = parts.iter().map(|p| p.err).sum();
        if err <= 1e-14 * total.abs().max(1e-300) || err < 1e-300 {
            break;
        }
        let worst = (0..parts.len())
            .max_by(|&i, &j| parts[i].err.total_cmp(&parts[j].err))
            .expect("one part");
        let p = parts.swap_remove(worst);
        let mid = 0.5 * (p.a + p.b);
        if mid <= p.a || mid >= p.b {
            parts.push(p);
            break;
        }
        parts.push(kronrod(f, p.a, mid)?);
        parts.push(kronrod(f, mid, p.b)?);
    }
    parts.sort_by(|p, q| p.a.total_cmp(&q.a));
    Ok((parts.iter().map(|p| p.value).sum(), parts.iter().map(|p| p.err).sum()))
}

struct Part {
    a: f64,
    b: f64,
    value: f64,
    err: f64,
}

const XGK: [f64; 8] = [
    0.991_455_371_120_812_6,
    0.949_107_912_342_758_5,
    0.864_864_423_359_769_1,
    0.741_531_185_599_394_4,
    0.586_087_235_467_691_1,
    0.405_845_151_377_397_2,
    0.207_784_955_007_898_47,
    0.0,
];
const WGK: [f64; 8] = [
    0.022_935_322_010_529_225,
    0.063_092_092_629_978_55,
    0.104_790_010_322_250_18,
    0.140_653_259_715_525_92,
    0.169_004_726_639_267_9,
    0.190_350_578_064_785_4,
    0.204_432_940_075_298_9,
    0.209_482_141_084_727_82,
];
const WG: [f64; 4] = [
    0.129_484_966_168_869_7,
    0.279_705_391_489_276_7,
    0.381_830_050_505_118_9,
    0.417_959_183_673_469_4,
];

fn kronrod(f: &mut Body, a: f64, b: f64) -> Result<Part, Error> {
    let (c, h) = (0.5 * (a + b), 0.5 * (b - a));
    let mut k = 0.0;
    let mut g = 0.0;
    for (i, (x, w)) in XGK.iter().zip(WGK).enumerate() {
        let v = if i == 7 { f.at(c)? } else { f.at(c - h * x)? + f.at(c + h * x)? };
        k += w * v;
        // The odd nodes of the 15-point rule are the 7-point rule's.
        if i % 2 == 1 {
            g += WG[i / 2] * v;
        }
    }
    Ok(Part { a, b, value: k * h, err: ((k - g) * h).abs() })
}

fn series(
    product: bool,
    from: &Expr,
    upper: &Expr,
    body: &Expr,
    scope: &Scope,
    depth: usize,
) -> Result<Value, Error> {
    // Over a range: `Σ i` with the upper place empty takes all its values.
    if let (Expr::Id { name, .. }, Expr::Placeholder) = (from, upper)
        && let Some(Value::Range(v)) = scope.get(name)
    {
        return total(product, name, v.iter().copied(), body, scope, depth);
    }
    // `k = 1`; a bare `k` has no start and Mathcad reports an error.
    let (var, start) = match from {
        Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
            (name(&args[0])?, real(&args[1], scope, depth)?)
        }
        _ => return Err(Error::Placeholder),
    };
    let end = real(upper, scope, depth)?;
    // Counts down when the end is below the start, and takes the whole numbers up to the end.
    let step = if end < start { -1.0 } else { 1.0 };
    if (end - start).abs() > MAX_TERMS {
        return Err(Error::Overflow);
    }
    let all = std::iter::successors(Some(start), |k| Some(k + step))
        .take_while(|k| if step > 0.0 { *k <= end } else { *k >= end });
    total(product, var, all, body, scope, depth)
}

/// The sum or product of `body` over the values `at` of `var`.
fn total(
    product: bool,
    var: &Ident,
    at: impl Iterator<Item = f64>,
    body: &Expr,
    scope: &Scope,
    depth: usize,
) -> Result<Value, Error> {
    let mut inner = scope.clone();
    let mut acc = Cx::real(if product { 1.0 } else { 0.0 });
    for k in at {
        inner.insert(var.clone(), Value::Real(k));
        let t = match eval(body, &inner, depth + 1).inspect_err(|_| FAILED.set(Some(k)))? {
            Value::Real(v) => Cx::real(v),
            Value::Complex(z) => z,
            _ => return Err(Error::NotANumber),
        };
        acc = if product { acc.mul(t) } else { acc.add(t) };
    }
    if acc.is_finite() { Ok(Value::complex(acc)) } else { Err(Error::Overflow) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(v: &str) -> Expr {
        Expr::real(v)
    }
    fn op(o: Op, a: Expr, b: Expr) -> Expr {
        Expr::apply(o, [a, b])
    }
    fn neg(e: Expr) -> Expr {
        Expr::apply(Op::Neg, [e])
    }
    fn call(f: &str, e: Expr) -> Expr {
        Expr::call(Expr::id(f), [e])
    }
    /// `exp(−(x − 250)²/32)`: a bell curve 4 wide.
    fn bell() -> Expr {
        let d = Expr::Parens(Box::new(op(Op::Minus, Expr::id("x"), n("250"))));
        call("exp", neg(op(Op::Div, op(Op::Pow, d, n("2")), n("32"))))
    }
    fn close(v: Result<Value, Error>, want: f64) {
        let Ok(Value::Real(v)) = v else { panic!("{v:?} instead of {want}") };
        assert!((v - want).abs() <= 1e-9 * want.abs().max(1e-3), "{v} instead of {want}");
    }

    #[test]
    fn derivatives_do_not_depend_on_the_scale() {
        let at = |body: Expr, order: &str, x: f64| {
            let scope = Scope::from([(Ident::new("x"), Value::Real(x))]);
            derivative(&Expr::id("x"), &n(order), &body, &scope, 0)
        };
        // Inflection points of the bell curve, and its steepest descent.
        close(at(bell(), "2", 254.0), 0.0);
        close(at(bell(), "1", 254.0), -0.25 * (-0.5f64).exp());
        let wave = call("sin", op(Op::Mult, n("100"), Expr::id("x")));
        close(at(wave, "1", 20.0), 100.0 * 2000f64.cos());
        close(at(call("ln", Expr::id("x")), "1", 0.001), 1000.0);
    }

    #[test]
    fn integrals_to_infinity() {
        let int = |a: Expr, b: Expr, body: Expr| {
            integral(&a, &b, &body, &Expr::id("x"), &Scope::new(), 0)
        };
        let inf = || Expr::id("∞");
        let area = (32.0 * std::f64::consts::PI).sqrt();
        close(int(neg(inf()), inf(), bell()), area);
        close(int(inf(), neg(inf()), bell()), -area);
        let x = || Expr::id("x");
        close(int(n("1"), inf(), op(Op::Div, n("1"), op(Op::Pow, x(), n("2")))), 1.0);
        close(int(n("0"), inf(), op(Op::Mult, x(), call("exp", neg(x())))), 1.0);
        assert!(int(n("1"), inf(), op(Op::Div, n("1"), x())).is_err());
        assert!(int(n("0"), inf(), call("sin", x())).is_err());
    }

    // Recorded (set 31): the variable moves along the real numbers, whatever the place and the values.
    #[test]
    fn derivatives_and_integrals_with_complex_values() {
        let x = || Expr::id("x");
        let i = || n("1i");
        let same = |v: Result<Value, Error>, (re, im): (f64, f64)| {
            let z = v.and_then(|v| v.cx()).unwrap();
            assert!((z.re - re).hypot(z.im - im) < 3e-8 * re.hypot(im), "{z:?} not {re}, {im}");
        };
        let at = |body: Expr, order: &str, re: f64, im: f64| {
            let scope = Scope::from([(Ident::new("x"), Value::complex(Cx::new(re, im)))]);
            derivative(&x(), &n(order), &body, &scope, 0)
        };
        let paren = |e: Expr| Expr::Parens(Box::new(e));
        let square = op(Op::Pow, paren(op(Op::Plus, x(), n("2i"))), n("2"));
        same(at(square, "1", 2.0, 0.0), (4.0, 4.0));
        same(at(call("ln", op(Op::Mult, x(), i())), "1", 2.0, 0.0), (0.5, 0.0));
        let root = |e| Expr::apply(Op::Sqrt, [e]);
        same(at(root(op(Op::Mult, x(), i())), "1", 2.0, 0.0), (0.25, 0.25));
        same(at(call("exp", op(Op::Mult, i(), x())), "2", 2.0, 0.0), (0.41614684, -0.90929743));
        same(at(root(x()), "1", -2.0, 0.0), (0.0, -0.35355339));
        same(at(op(Op::Div, n("1"), x()), "1", 1.0, 1.0), (0.0, 0.5));
        same(at(call("exp", x()), "1", 1.0, 1.0), (1.4686939, 2.2873553));
        same(at(Expr::apply(Op::Abs, [x()]), "1", 1.0, 1.0), (0.5f64.sqrt(), 0.0));
        same(at(op(Op::Pow, x(), n("4")), "2", 1.0, 1.0), (0.0, 24.0));

        let int = |body: Expr| integral(&n("0"), &n("1"), &body, &x(), &Scope::new(), 0);
        let product = op(Op::Mult, paren(op(Op::Plus, x(), n("2i"))), x());
        same(int(product), (1.0 / 3.0, 1.0));
        same(int(call("exp", op(Op::Mult, i(), x()))), (0.84147098, 0.45969769));
        let below = paren(op(Op::Plus, x(), i()));
        same(int(op(Op::Div, n("1"), below)), (2f64.ln() / 2.0, -std::f64::consts::FRAC_PI_4));
        // The way goes along the real numbers only.
        assert!(integral(&n("0"), &i(), &x(), &x(), &Scope::new(), 0).is_err());
    }

    // Recorded (set 31).
    #[test]
    fn derivatives_of_functions_by_their_name() {
        let prime = |f: Expr| Expr::apply(Op::FunctionDerivative, [f]);
        let at = |f: Expr, x: &str, scope: &Scope| eval(&Expr::call(f, [n(x)]), scope, 0);
        let mut scope = Scope::new();
        let sin = || Expr::id("sin");
        close(at(prime(sin()), "2", &scope), 2f64.cos());
        close(at(prime(prime(sin())), "1", &scope), -1f64.sin());
        close(at(prime(Expr::id("exp")), "1", &scope), 1f64.exp());
        assert!(at(prime(Expr::id("q")), "1", &scope).is_err());
        assert!(eval(&Expr::call(prime(Expr::id("mod")), [n("1"), n("2")]), &scope, 0).is_err());
        // `h := g′` for `g(x) := x³`.
        let cube = op(Op::Pow, Expr::id("x"), n("3"));
        let g = UserFn::new(Ident::new("g"), vec![Ident::new("x")], cube, &scope);
        scope.insert(Ident::new("g"), Value::Func(Func::User(g.into())));
        let h = eval(&prime(Expr::id("g")), &scope, 0).unwrap();
        scope.insert(Ident::new("h"), h);
        close(at(Expr::id("h"), "3", &scope), 27.0);
        close(at(prime(Expr::id("h")), "2", &scope), 12.0);
        close(at(prime(prime(Expr::id("h"))), "2", &scope), 6.0);
    }

    // Integrals to infinity are remembered: `v[1` is another number once ORIGIN is 1.
    #[test]
    fn a_remembered_integral_knows_origin() {
        let v = crate::matrix::Matrix::new(2, 1, vec![2.0, 5.0]);
        let entry = Expr::call(Expr::apply(Op::Index, [Expr::id("v")]), [n("1")]);
        let body = op(Op::Mult, entry, call("exp", neg(Expr::id("x"))));
        let mut scope = Scope::from([(Ident::new("v"), Value::Matrix(v))]);
        let at = |scope: &Scope| integral(&n("0"), &Expr::id("∞"), &body, &Expr::id("x"), scope, 0);
        close(at(&scope), 5.0);
        scope.insert(Ident::new("ORIGIN"), Value::Real(1.0));
        close(at(&scope), 2.0);
    }
}
