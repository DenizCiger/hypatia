//! Student's t, chi-squared, F, exponential, uniform, geometric and negative binomial distribution, with
//! the arguments in Mathcad's order (recordings, set 35).

use crate::{Domain, Res};

/// `ln Γ(x)` for `x > 0`: Stirling's series, moved far enough up for it.
fn ln_gamma(x: f64) -> f64 {
    let (mut z, mut below) = (x, 1.0);
    while z < 15.0 {
        below *= z;
        z += 1.0;
    }
    (z - 0.5) * z.ln() - z + 0.5 * (2.0 * std::f64::consts::PI).ln() + stirling(z) - below.ln()
}

/// What is left over in Stirling's formula for `ln Γ(z)`, for `z >= 15`.
fn stirling(z: f64) -> f64 {
    let y = 1.0 / (z * z);
    (1.0 / 12.0 - y * (1.0 / 360.0 - y * (1.0 / 1260.0 - y * (1.0 / 1680.0 - y / 1188.0)))) / z
}

/// `ln Γ(a + b) − ln Γ(a)`, which keeps its digits for a very large `a`, too.
fn ln_gamma_step(a: f64, b: f64) -> f64 {
    if a < 15.0 {
        return ln_gamma(a + b) - ln_gamma(a);
    }
    (a - 0.5) * (b / a).ln_1p() + b * (a + b).ln() - b + stirling(a + b) - stirling(a)
}

/// Lentz's way to work out `b0 + a1/(b1 + a2/(b2 + …))`; `term` gives `a` and `b` of each step.
pub(crate) fn continued(b0: f64, term: impl Fn(f64) -> (f64, f64)) -> f64 {
    const TINY: f64 = 1e-300;
    let lift = |v: f64| if v.abs() < TINY { TINY } else { v };
    let (mut f, mut c, mut d) = (lift(b0), lift(b0), 0.0);
    for j in 1..100_000 {
        let (a, b) = term(f64::from(j));
        d = 1.0 / lift(b + a * d);
        c = lift(b + a / c);
        f *= c * d;
        if (c * d - 1.0).abs() < 1e-16 {
            break;
        }
    }
    f
}

/// The incomplete gamma functions `P(a, x)` and `Q(a, x)`, which are 1 together.
fn gamma_pq(a: f64, x: f64) -> (f64, f64) {
    if x <= 0.0 {
        return (0.0, 1.0);
    }
    let front = (a * x.ln() - x - ln_gamma(a)).exp();
    if x < a + 1.0 {
        let (mut term, mut sum, mut n) = (1.0 / a, 1.0 / a, a);
        while term > 1e-17 * sum {
            n += 1.0;
            term *= x / n;
            sum += term;
        }
        let p = (front * sum).min(1.0);
        (p, 1.0 - p)
    } else {
        let f = continued(x + 1.0 - a, |j| (-j * (j - a), x + 1.0 - a + 2.0 * j));
        let q = (front / f).min(1.0);
        (1.0 - q, q)
    }
}

/// The incomplete beta function `I(a, b)` at `x` and what it lacks to 1; `y` is `1 − x`.
fn beta_pq(a: f64, b: f64, x: f64, y: f64) -> (f64, f64) {
    if x <= 0.0 {
        return (0.0, 1.0);
    }
    if y <= 0.0 {
        return (1.0, 0.0);
    }
    // The logarithm of `v`, of which `w` is what it lacks to 1.
    let ln = |v: f64, w: f64| if w < 0.5 { (-w).ln_1p() } else { v.ln() };
    let (large, small) = (a.max(b), a.min(b));
    let gammas = ln_gamma_step(large, small) - ln_gamma(small);
    let front = (a * ln(x, y) + b * ln(y, x) + gammas).exp();
    let part = |a: f64, b: f64, x: f64| {
        let f = continued(1.0, |j| {
            let m = (j / 2.0).floor();
            let up = if j % 2.0 == 0.0 {
                m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m))
            } else {
                -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0))
            };
            (up, 1.0)
        });
        (front / (a * f)).min(1.0)
    };
    if x < (a + 1.0) / (a + b + 2.0) {
        let p = part(a, b, x);
        (p, 1.0 - p)
    } else {
        let q = part(b, a, y);
        (1.0 - q, q)
    }
}

fn real(x: f64) -> Result<f64, Domain> {
    if x.is_nan() { Err(Domain("x must be a number")) } else { Ok(x) }
}

fn positive(v: f64) -> Result<f64, Domain> {
    if v > 0.0 && v.is_finite() { Ok(v) } else { Err(Domain("Parameter > 0")) }
}

/// For distributions that begin at 0.
fn from_zero(q: f64) -> Result<f64, Domain> {
    if (0.0..1.0).contains(&q) { Ok(q) } else { Err(Domain("0 ≤ q < 1")) }
}

fn open_unit(q: f64) -> Result<f64, Domain> {
    if q > 0.0 && q < 1.0 { Ok(q) } else { Err(Domain("0 < q < 1")) }
}

/// Where a growing function reaches `q`, for `x > 0`. `tails` gives it and what it lacks to 1: the
/// smaller of the two is compared, so that no digits are lost near 1.
fn inverse(q: f64, tails: impl Fn(f64) -> (f64, f64)) -> f64 {
    if q == 0.0 {
        return 0.0;
    }
    let below = |x: f64| {
        let (p, r) = tails(x);
        if q <= 0.5 { p < q } else { r > 1.0 - q }
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    while below(hi) && hi < 1e300 {
        (lo, hi) = (hi, hi * 2.0);
    }
    if lo == 0.0 {
        // Very small ones: near by a factor first.
        lo = 1.0;
        while !below(lo) && lo > 1e-300 {
            (lo, hi) = (lo / 2.0, lo);
        }
    }
    loop {
        let mid = lo + (hi - lo) / 2.0;
        if mid <= lo || mid >= hi {
            return mid;
        }
        if below(mid) { lo = mid } else { hi = mid }
    }
}

// ---------------------------------------------------------------- Student's t

pub fn dt(x: f64, d: f64) -> Res {
    let (x, d) = (real(x)?, positive(d)?);
    let half = (d + 1.0) / 2.0;
    let front = ln_gamma_step(d / 2.0, 0.5) - 0.5 * (d * std::f64::consts::PI).ln();
    Ok((front - half * (x * x / d).ln_1p()).exp())
}

/// The part on the far side of `|x|`.
fn t_tail(x: f64, d: f64) -> f64 {
    let s = d + x * x;
    let (p, _) = if s.is_finite() { beta_pq(d / 2.0, 0.5, d / s, x * x / s) } else { (0.0, 1.0) };
    p / 2.0
}

pub fn pt(x: f64, d: f64) -> Res {
    let (x, d) = (real(x)?, positive(d)?);
    let tail = t_tail(x, d);
    Ok(if x < 0.0 { tail } else { 1.0 - tail })
}

pub fn qt(q: f64, d: f64) -> Res {
    let (q, d) = (open_unit(q)?, positive(d)?);
    if q == 0.5 {
        return Ok(0.0);
    }
    let p = q.min(1.0 - q);
    // How far out only `p` is left.
    let x = inverse(1.0 - p, |x| {
        let tail = t_tail(x, d);
        (1.0 - tail, if tail > p { 1.0 } else { 0.0 })
    });
    Ok(if q < 0.5 { -x } else { x })
}

// ---------------------------------------------------------------- chi-squared

pub fn dchisq(x: f64, d: f64) -> Res {
    let (x, d) = (real(x)?, positive(d)?);
    if x < 0.0 {
        return Ok(0.0);
    }
    let a = d / 2.0;
    if x == 0.0 {
        return if d < 2.0 { Err(Domain("x > 0")) } else { Ok(if d == 2.0 { 0.5 } else { 0.0 }) };
    }
    Ok(0.5 * ((a - 1.0) * (x / 2.0).ln() - x / 2.0 - ln_gamma(a)).exp())
}

pub fn pchisq(x: f64, d: f64) -> Res {
    let (x, d) = (real(x)?, positive(d)?);
    Ok(gamma_pq(d / 2.0, x / 2.0).0)
}

pub fn qchisq(q: f64, d: f64) -> Res {
    let (q, d) = (from_zero(q)?, positive(d)?);
    Ok(inverse(q, |x| gamma_pq(d / 2.0, x / 2.0)))
}

// ---------------------------------------------------------------- F

/// Both tails at `x`.
fn f_tails(x: f64, a: f64, b: f64) -> (f64, f64) {
    let s = a * x + b;
    beta_pq(a / 2.0, b / 2.0, a * x / s, b / s)
}

#[allow(non_snake_case)]
pub fn dF(x: f64, a: f64, b: f64) -> Res {
    let (x, a, b) = (real(x)?, positive(a)?, positive(b)?);
    if x < 0.0 || x == 0.0 && a > 2.0 {
        return Ok(0.0);
    }
    if x == 0.0 {
        return if a == 2.0 { Ok(1.0) } else { Err(Domain("x > 0")) };
    }
    let (m, n) = (a / 2.0, b / 2.0);
    let front = ln_gamma(m + n) - ln_gamma(m) - ln_gamma(n);
    Ok((front + m * (a / b).ln() + (m - 1.0) * x.ln() - (m + n) * (a * x / b).ln_1p()).exp())
}

#[allow(non_snake_case)]
pub fn pF(x: f64, a: f64, b: f64) -> Res {
    let (x, a, b) = (real(x)?, positive(a)?, positive(b)?);
    Ok(if x <= 0.0 { 0.0 } else { f_tails(x, a, b).0 })
}

#[allow(non_snake_case)]
pub fn qF(q: f64, a: f64, b: f64) -> Res {
    let (q, a, b) = (from_zero(q)?, positive(a)?, positive(b)?);
    Ok(inverse(q, |x| f_tails(x, a, b)))
}

// ---------------------------------------------------------------- exponential, uniform

pub fn dexp(x: f64, r: f64) -> Res {
    let (x, r) = (real(x)?, positive(r)?);
    Ok(if x < 0.0 { 0.0 } else { r * (-r * x).exp() })
}

pub fn pexp(x: f64, r: f64) -> Res {
    let (x, r) = (real(x)?, positive(r)?);
    Ok(if x <= 0.0 { 0.0 } else { -(-r * x).exp_m1() })
}

pub fn qexp(q: f64, r: f64) -> Res {
    Ok(-(-from_zero(q)?).ln_1p() / positive(r)?)
}

fn between(a: f64, b: f64) -> Result<(), Domain> {
    if a < b && a.is_finite() && b.is_finite() { Ok(()) } else { Err(Domain("a < b")) }
}

pub fn dunif(x: f64, a: f64, b: f64) -> Res {
    between(a, b)?;
    Ok(if (a..=b).contains(&real(x)?) { 1.0 / (b - a) } else { 0.0 })
}

pub fn punif(x: f64, a: f64, b: f64) -> Res {
    between(a, b)?;
    Ok(((real(x)? - a) / (b - a)).clamp(0.0, 1.0))
}

pub fn qunif(q: f64, a: f64, b: f64) -> Res {
    between(a, b)?;
    if (0.0..=1.0).contains(&q) { Ok(a + q * (b - a)) } else { Err(Domain("0 ≤ q ≤ 1")) }
}

// ---------------------------------------------------------------- geometric, negative binomial

fn chance(p: f64) -> Result<f64, Domain> {
    if p > 0.0 && p <= 1.0 { Ok(p) } else { Err(Domain("0 < p ≤ 1")) }
}

/// `k` failures before the first success.
pub fn dgeom(k: f64, p: f64) -> Res {
    let (k, p) = (real(k)?, chance(p)?);
    Ok(crate::whole(k).map_or(0.0, |k| if k == 0.0 { p } else { p * (k * (-p).ln_1p()).exp() }))
}

pub fn pgeom(k: f64, p: f64) -> Res {
    let (k, p) = (real(k)?, chance(p)?);
    let k = crate::whole(k).unwrap_or(k.floor());
    Ok(if k < 0.0 { 0.0 } else { -((k + 1.0) * (-p).ln_1p()).exp_m1() })
}

pub fn qgeom(q: f64, p: f64) -> Res {
    let p = chance(p)?;
    if !(0.0..1.0).contains(&q) {
        return Err(Domain("0 ≤ q < 1"));
    }
    if p == 1.0 {
        return Ok(0.0);
    }
    // Rounding may be one off either way.
    let mut k = ((-q).ln_1p() / (-p).ln_1p() - 1.0).ceil().max(0.0);
    while k > 0.0 && pgeom(k - 1.0, p)? >= q {
        k -= 1.0;
    }
    while pgeom(k, p)? < q {
        k += 1.0;
    }
    Ok(k)
}

/// `k` failures before the `n`-th success.
pub fn dnbinom(k: f64, n: f64, p: f64) -> Res {
    let (k, n, p) = (real(k)?, positive(n)?, chance(p)?);
    let Some(k) = crate::whole(k) else { return Ok(0.0) };
    // n/(n + k) of the chance for `n` successes in `n + k`.
    Ok(n / (n + k) * crate::dbinom(n, n + k, p)?)
}

pub fn pnbinom(k: f64, n: f64, p: f64) -> Res {
    let (k, n, p) = (real(k)?, positive(n)?, chance(p)?);
    let k = crate::whole(k).unwrap_or(k.floor());
    Ok(if k < 0.0 { 0.0 } else { beta_pq(n, k + 1.0, p, 1.0 - p).0 })
}

pub fn qnbinom(q: f64, n: f64, p: f64) -> Res {
    let (n, p) = (positive(n)?, chance(p)?);
    if !(0.0..1.0).contains(&q) {
        return Err(Domain("0 ≤ q < 1"));
    }
    let (mut lo, mut hi) = (-1.0, 1.0);
    while pnbinom(hi, n, p)? < q {
        (lo, hi) = (hi, hi * 2.0);
        if hi > 1e15 {
            return Err(Domain("q zu nahe bei 1"));
        }
    }
    while hi - lo > 1.0 {
        let mid = ((lo + hi) / 2.0).floor();
        if pnbinom(mid, n, p)? < q { lo = mid } else { hi = mid }
    }
    Ok(hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(got: Res, want: f64) {
        let got = got.unwrap();
        assert!((got - want).abs() <= 1e-7 * want.abs(), "{got} instead of {want}");
    }

    /// Recordings, set 35.
    #[test]
    fn as_mathcad_gives_them() {
        near(dt(0.5, 7.0), 0.33457325);
        near(pt(1.3, 7.0), 0.88261608);
        near(pt(-2.0, 1.0), 0.14758362);
        near(qt(0.975, 7.0), 2.3646243);
        near(qt(0.975, 2.5), 3.5746548);
        near(qt(0.1, 12.0), -1.3562173);
        near(dchisq(3.0, 5.0), 0.15418033);
        near(pchisq(3.0, 5.0), 0.30001416);
        near(qchisq(0.95, 5.0), 11.070498);
        near(pF(2.0, 3.0, 8.0), 0.80734257);
        near(qF(0.95, 3.0, 8.0), 4.0661806);
        near(dexp(0.7, 2.0), 0.49319393);
        near(pexp(0.7, 2.0), 0.75340304);
        near(qexp(0.9, 2.0), 1.1512925);
        near(dgeom(3.0, 0.2), 0.1024);
        near(pgeom(3.0, 0.2), 0.5904);
        near(dnbinom(3.0, 2.0, 0.4), 0.13824);
        assert_eq!(qgeom(0.8, 0.2), Ok(7.0));
        assert_eq!((dgeom(2.5, 0.2), pexp(-1.0, 2.0)), (Ok(0.0), Ok(0.0)));
        assert_eq!((dunif(1.0, 0.0, 4.0), punif(9.0, 0.0, 4.0)), (Ok(0.25), Ok(1.0)));
        near(qunif(0.3, 1.0, 4.0), 1.9);
        for r in [qt(1.2, 5.0), qt(0.5, 0.0), pexp(1.0, -2.0)] {
            assert!(r.is_err());
        }
    }

    /// Values with a formula of their own.
    #[test]
    fn many_digits_where_there_is_a_formula() {
        let close = |got: Res, want: f64| {
            let got = got.unwrap();
            assert!((got - want).abs() <= 2e-14 * want.abs(), "{got:e} instead of {want:e}");
        };
        let pi = std::f64::consts::PI;
        for x in [0.01, 0.3, 1.0, 2.5, 40.0, 1e6] {
            close(pt(-x, 1.0), (1.0 / x).atan() / pi);
            close(pt(-x, 2.0), 1.0 / ((2.0 + x * x).sqrt() * ((2.0 + x * x).sqrt() + x)));
            close(pchisq(x, 2.0), -(-x / 2.0).exp_m1());
            close(pF(x, 2.0, 4.0), -(-2.0 * (x / 2.0).ln_1p()).exp_m1());
        }
        for x in [0.3, 1.0, 4.0] {
            close(pchisq(x, 1.0), crate::erf((x / 2.0).sqrt()));
        }
        // Student's t with very many degrees is the normal distribution.
        assert!((pt(1.0, 1e9).unwrap() - crate::pnorm(1.0, 0.0, 1.0).unwrap()).abs() < 1e-9);
    }

    /// The densities add up to the probabilities, and the quantiles lead back.
    #[test]
    fn the_three_of_each_fit_together() {
        type F = fn(f64, f64) -> Res;
        let all: [(F, F, F); 3] = [(dt, pt, qt), (dchisq, pchisq, qchisq), (dexp, pexp, qexp)];
        for (d, p, q) in all {
            for n in [0.7, 1.0, 3.0, 12.5, 200.0] {
                for u in [1e-6, 0.025, 0.3, 0.5, 0.9, 0.999] {
                    let x = q(u, n).unwrap();
                    assert!((p(x, n).unwrap() - u).abs() < 1e-13 * u.max(0.01), "{u} {n}");
                    let h = 1e-4 * if x == 0.0 { 1.0 } else { x.abs() };
                    let slope = (p(x + h, n).unwrap() - p(x - h, n).unwrap()) / (2.0 * h);
                    let dens = d(x, n).unwrap();
                    assert!((slope - dens).abs() < 1e-3 * dens + 1e-9, "{u} {n}: {slope} {dens}");
                }
            }
        }
        for (a, b) in [(1.0, 3.0), (4.0, 9.0), (30.0, 2.5)] {
            for u in [0.01, 0.4, 0.95] {
                let x = qF(u, a, b).unwrap();
                assert!((pF(x, a, b).unwrap() - u).abs() < 1e-13);
                let h = 1e-5 * x;
                let slope = (pF(x + h, a, b).unwrap() - pF(x - h, a, b).unwrap()) / (2.0 * h);
                assert!((slope / dF(x, a, b).unwrap() - 1.0).abs() < 1e-5);
            }
        }
        for (n, p) in [(1.0, 0.2), (4.0, 0.35), (2.5, 0.9)] {
            let mut sum = 0.0;
            for k in 0..40 {
                let k = f64::from(k);
                sum += dnbinom(k, n, p).unwrap_or(f64::NAN);
                if n.fract() == 0.0 {
                    assert!((pnbinom(k, n, p).unwrap() - sum).abs() < 1e-13, "{k} {n} {p}");
                }
                if n == 1.0 {
                    assert!((pgeom(k, p).unwrap() - sum).abs() < 1e-13);
                    assert_eq!(qgeom(pgeom(k, p).unwrap() - 1e-12, p), Ok(k));
                    assert_eq!(qnbinom(pnbinom(k, n, p).unwrap() - 1e-12, n, p), Ok(k));
                }
            }
        }
    }
}
