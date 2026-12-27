//! Normal distribution. Tails use the Mills-ratio continued fraction with a
//! split exponential, so `pnorm(-30)` is accurate to rounding error.

use crate::continuous::continued;
use crate::special::{FRAC_1_SQRT_2PI, two_sum};
use crate::{Domain, Res};

/// `exp(-(t + tl)^2 / 2)` for `t >= 0` and a tiny correction `tl`, with the
/// square evaluated without rounding by splitting `t` into 1/16 multiples.
fn exp_neg_half_sq(t: f64, tl: f64) -> f64 {
    if t > 1.0e7 {
        return 0.0;
    }
    let th = (t * 16.0).trunc() / 16.0;
    let del = (t - th + tl) * (t + th);
    (-0.5 * th * th).exp() * (-0.5 * del).exp()
}

fn pdf_std(t: f64, tl: f64) -> f64 {
    FRAC_1_SQRT_2PI * exp_neg_half_sq(t, tl)
}

/// `(x - mu) / sigma` as a double-double `(z, z_lo)`.
fn standardize(x: f64, mu: f64, sigma: f64) -> (f64, f64) {
    let (d, e) = two_sum(x, -mu);
    if !d.is_finite() {
        return (d / sigma, 0.0);
    }
    let z = d / sigma;
    let r = (-z).mul_add(sigma, d) + e;
    (z, r / sigma)
}

/// `sum_{n>=0} t^(2n+1) / (2n+1)!!`, so that `Phi(t) = 1/2 + phi(t) * series(t)`.
fn series(t: f64) -> f64 {
    let t2 = t * t;
    let mut term = t;
    let mut sum = t;
    let mut k = 1.0;
    while term > 1e-18 * sum {
        term *= t2 / (2.0 * k + 1.0);
        sum += term;
        k += 1.0;
    }
    sum
}

/// `Phi(-t) / phi(t)` for `t >= 1`: `1/(t + 1/(t + 2/(t + ...)))`.
fn mills(t: f64) -> f64 {
    1.0 / continued(t, |j| (j, t))
}

/// `Phi(-(t + tl))` for `t >= 0`.
fn upper_tail(t: f64, tl: f64) -> f64 {
    if t.is_infinite() {
        return 0.0;
    }
    if t < 1.0 {
        let phi = pdf_std(t, tl);
        0.5 - phi * series(t) - phi * tl
    } else {
        pdf_std(t, tl) * mills(t)
    }
}

/// Standard normal CDF at `z + zl`.
fn cdf_std(z: f64, zl: f64) -> f64 {
    if z <= 0.0 { upper_tail(-z, -zl) } else { 1.0 - upper_tail(z, zl) }
}

/// `√2·x` as a double-double, for `x >= 0`.
fn times_sqrt_2(x: f64) -> (f64, f64) {
    const LOW: f64 = -9.667_293_313_452_913e-17;
    let t = x * std::f64::consts::SQRT_2;
    (t, x.mul_add(std::f64::consts::SQRT_2, -t) + x * LOW)
}

/// The error function, `2/√π·∫₀ˣ e^(−u²) du`.
pub fn erf(x: f64) -> f64 {
    let (t, tl) = times_sqrt_2(x.abs());
    let size = if t < 1.0 {
        let phi = pdf_std(t, tl);
        2.0 * phi * (series(t) + tl)
    } else {
        1.0 - 2.0 * upper_tail(t, tl)
    };
    size.copysign(x)
}

/// `1 − erf(x)`, with all its digits where that is small.
pub fn erfc(x: f64) -> f64 {
    if x < 0.0 {
        return 1.0 + erf(-x);
    }
    let (t, tl) = times_sqrt_2(x);
    2.0 * upper_tail(t, tl)
}

fn check_params(mu: f64, sigma: f64) -> Result<(), Domain> {
    if !mu.is_finite() {
        return Err(Domain("mu must be finite"));
    }
    if !(sigma > 0.0 && sigma.is_finite()) {
        return Err(Domain("sigma must be positive and finite"));
    }
    Ok(())
}

pub fn dnorm(x: f64, mu: f64, sigma: f64) -> Res {
    check_params(mu, sigma)?;
    if !x.is_finite() {
        return Err(Domain("x must be finite"));
    }
    let (z, zl) = standardize(x, mu, sigma);
    let sgn = if z < 0.0 { -1.0 } else { 1.0 };
    let t = z.abs();
    Ok(pdf_std(t, zl * sgn) / sigma)
}

pub fn pnorm(x: f64, mu: f64, sigma: f64) -> Res {
    check_params(mu, sigma)?;
    if x.is_nan() {
        return Err(Domain("x must not be NaN"));
    }
    if x == f64::INFINITY {
        return Ok(1.0);
    }
    if x == f64::NEG_INFINITY {
        return Ok(0.0);
    }
    let (z, zl) = standardize(x, mu, sigma);
    Ok(cdf_std(z, zl))
}

/// Quantile of the standard normal for `0 < q < 1`.
pub(crate) fn std_quantile(q: f64) -> f64 {
    let c = (q - 0.5).abs();
    if c == 0.0 {
        return 0.0;
    }
    let mut x;
    let central = c <= 0.2;
    // Solve f(x) = 0 with Halley's method; f' = phi, f'' = -x phi.
    // Central region: f = phi(x) series(x) - c (exact c = q - 1/2, no cancellation).
    // Tails: f = Phi(-x) - p for the smaller tail probability p.
    let p = q.min(1.0 - q);
    if central {
        x = c * (1.0 / FRAC_1_SQRT_2PI);
    } else {
        // Good to three digits: Abramowitz and Stegun, 26.2.23.
        let t = (-2.0 * p.ln()).sqrt();
        x = t
            - (2.515_517 + t * (0.802_853 + t * 0.010_328))
                / (1.0 + t * (1.432_788 + t * (0.189_269 + t * 0.001_308)));
    }
    // here x >= 0 is the magnitude of the answer
    for _ in 0..10 {
        let dens = pdf_std(x, 0.0);
        let f = if central { dens * series(x) - c } else { upper_tail(x, 0.0) - p };
        // r = f / f' with f' = phi (central) or -phi (tail); in both cases
        // f'' / f' = -x, so Halley's step is r / (1 + x r / 2).
        let r = if central { f / dens } else { -f / dens };
        let dx = r / (1.0 + 0.5 * x * r);
        x -= dx;
        if dx.abs() <= 4e-16 * x.abs() {
            break;
        }
    }
    if q < 0.5 { -x } else { x }
}

pub fn qnorm(q: f64, mu: f64, sigma: f64) -> Res {
    check_params(mu, sigma)?;
    if !(q > 0.0 && q < 1.0) {
        return Err(Domain("q must satisfy 0 < q < 1"));
    }
    Ok(mu + sigma * std_quantile(q))
}
