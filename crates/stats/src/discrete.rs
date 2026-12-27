//! Binomial, hypergeometric and Poisson distributions.
//!
//! Masses use Loader's saddle-point formula (see `special`). Cumulative
//! probabilities sum masses outward from the starting point along the tail
//! that does not contain the mode, using the exact term ratio and re-anchoring
//! with the direct formula every few steps so rounding cannot accumulate.

use crate::normal::std_quantile;
use crate::special::{Pq, Sum, binom_pmf, pois_pmf};
use crate::{Domain, Res};

const MAX_STEPS: u64 = 50_000_000;
const ANCHOR: u64 = 16;

/// Largest count accepted: beyond 2^53, `k + 1 == k` and the searches would never end.
const MAX_COUNT: f64 = 9_007_199_254_740_992.0;

fn count(v: f64, msg: &'static str) -> Result<f64, Domain> {
    if v > MAX_COUNT {
        return Err(Domain("count is too large"));
    }
    crate::whole(v).ok_or(Domain(msg))
}

fn unit(v: f64, msg: &'static str) -> Result<f64, Domain> {
    if (0.0..=1.0).contains(&v) { Ok(v) } else { Err(Domain(msg)) }
}

/// Sum `pmf(i)` for `i = start, start + step, ...` up to `last` (inclusive)
/// or until the rest of the monotonically decaying tail is negligible.
/// `ratio(i)` is `pmf(i + step) / pmf(i)`.
fn walk_sum(
    start: f64,
    last: f64,
    step: f64,
    pmf: &dyn Fn(f64) -> f64,
    ratio: &dyn Fn(f64) -> f64,
) -> Result<f64, Domain> {
    let mut sum = Sum::default();
    let mut i = start;
    let mut t = pmf(i);
    let mut steps = 0_u64;
    loop {
        sum.add(t);
        if i == last || t == 0.0 {
            break;
        }
        let r = ratio(i);
        if r < 1.0 && t * r <= (1.0 - r) * sum.value() * 1e-17 {
            break;
        }
        t *= r;
        i += step;
        steps += 1;
        if steps > MAX_STEPS {
            return Err(Domain("argument too large for cumulative summation"));
        }
        if steps.is_multiple_of(ANCHOR) {
            t = pmf(i);
        }
    }
    Ok(sum.value())
}

/// `P(X <= k)` for a distribution on `lo..=hi` with the given mode, pmf and
/// term ratios (`up(i) = pmf(i+1)/pmf(i)`, `down(i) = pmf(i-1)/pmf(i)`).
fn cdf_by_walk(
    k: f64,
    lo: f64,
    hi: f64,
    mode: f64,
    pmf: &dyn Fn(f64) -> f64,
    up: &dyn Fn(f64) -> f64,
    down: &dyn Fn(f64) -> f64,
) -> Res {
    if k < lo {
        return Ok(0.0);
    }
    if k >= hi {
        return Ok(1.0);
    }
    if k < mode {
        Ok(walk_sum(k, lo, -1.0, pmf, down)?.min(1.0))
    } else {
        Ok((1.0 - walk_sum(k + 1.0, hi, 1.0, pmf, up)?).max(0.0))
    }
}

/// Smallest integer `k` in `lo..=hi` with `cdf(k) >= q`, searched outward from `guess`.
fn quantile_search(
    q: f64,
    lo: f64,
    hi: f64,
    guess: f64,
    step0: f64,
    cdf: &dyn Fn(f64) -> Res,
) -> Res {
    let ok = |k: f64| -> Result<bool, Domain> { Ok(cdf(k)? >= q) };
    let g = if guess.is_nan() { lo } else { guess.round().max(lo).min(hi) };
    let mut step = step0.ceil().max(1.0);
    let mut fail;
    let mut pass;
    if ok(g)? {
        pass = g;
        let mut guard = 0;
        loop {
            if pass <= lo {
                return Ok(lo);
            }
            let x = (pass - step).max(lo);
            if ok(x)? {
                pass = x;
                step *= 2.0;
            } else {
                fail = x;
                break;
            }
            guard += 1;
            if guard > 2000 {
                return Err(Domain("quantile search did not converge"));
            }
        }
    } else {
        fail = g;
        let mut guard = 0;
        loop {
            let x = (fail + step).min(hi);
            if ok(x)? {
                pass = x;
                break;
            }
            if x >= hi {
                return Ok(hi);
            }
            fail = x;
            step *= 2.0;
            guard += 1;
            if guard > 2000 {
                return Err(Domain("quantile search did not converge"));
            }
        }
    }
    while pass - fail > 1.0 {
        let mid = ((fail + pass) / 2.0).floor();
        if ok(mid)? {
            pass = mid;
        } else {
            fail = mid;
        }
    }
    Ok(pass)
}

fn q_arg(q: f64) -> Result<f64, Domain> {
    unit(q, "q must be in [0, 1]")
}

/// `k` of a probability mass: `None` where the mass is 0, as Mathcad gives for a negative or
/// fractional `k` (`dbinom(2.5, 5, 0.5) = 0`).
fn mass_k(k: f64, msg: &'static str) -> Result<Option<f64>, Domain> {
    if k.is_finite() && crate::whole(k).is_none() { Ok(None) } else { count(k, msg).map(Some) }
}

/// `k` of a cumulative probability, rounded down as in Mathcad (`pbinom(2.5, 5, 0.5) = 0.5`);
/// `None` below 0, where the probability is 0.
fn cdf_k(k: f64, msg: &'static str) -> Result<Option<f64>, Domain> {
    let k = if k.is_finite() && crate::whole(k).is_none() { k.floor() } else { k };
    if k.is_finite() && k <= -1.0 { Ok(None) } else { count(k, msg).map(Some) }
}

// ---------------------------------------------------------------- binomial

pub fn dbinom(k: f64, n: f64, p: f64) -> Res {
    let k = mass_k(k, "dbinom: k must be a finite number")?;
    let n = count(n, "dbinom: n must be a non-negative integer")?;
    let p = unit(p, "dbinom: p must be in [0, 1]")?;
    let Some(k) = k.filter(|k| *k <= n) else { return Ok(0.0) };
    Ok(binom_pmf(k, n, &Pq::from_p(p)))
}

pub fn pbinom(k: f64, n: f64, p: f64) -> Res {
    let k = cdf_k(k, "pbinom: k must be a finite number")?;
    let n = count(n, "pbinom: n must be a non-negative integer")?;
    let p = unit(p, "pbinom: p must be in [0, 1]")?;
    let Some(k) = k else { return Ok(0.0) };
    if k >= n || p == 0.0 {
        return Ok(1.0);
    }
    if p == 1.0 {
        return Ok(0.0);
    }
    let pq = Pq::from_p(p);
    let (ph, qh) = (pq.p(), pq.q());
    let mode = ((n + 1.0) * p).floor().min(n);
    cdf_by_walk(
        k,
        0.0,
        n,
        mode,
        &|i| binom_pmf(i, n, &pq),
        &|i| (n - i) * ph / ((i + 1.0) * qh),
        &|i| i * qh / ((n - i + 1.0) * ph),
    )
}

pub fn qbinom(q: f64, n: f64, p: f64) -> Res {
    let q = q_arg(q)?;
    let n = count(n, "qbinom: n must be a non-negative integer")?;
    let p = unit(p, "qbinom: p must be in [0, 1]")?;
    if q == 1.0 {
        return Ok(if p == 0.0 { 0.0 } else { n });
    }
    if q == 0.0 || n == 0.0 || p == 0.0 {
        return Ok(0.0);
    }
    let mean = n * p;
    let sd = (mean * (1.0 - p)).sqrt();
    let guess = mean + sd * std_quantile(q);
    quantile_search(q, 0.0, n, guess, sd * 0.25, &|k| pbinom(k, n, p))
}

// --------------------------------------------------------------- Poisson

pub fn dpois(k: f64, lambda: f64) -> Res {
    let k = mass_k(k, "dpois: k must be a finite number")?;
    let lambda = lambda_arg(lambda)?;
    Ok(k.map_or(0.0, |k| pois_pmf(k, lambda)))
}

fn lambda_arg(lambda: f64) -> Result<f64, Domain> {
    if lambda > MAX_COUNT {
        Err(Domain("lambda is too large"))
    } else if lambda >= 0.0 {
        Ok(lambda)
    } else {
        Err(Domain("lambda must be finite and non-negative"))
    }
}

pub fn ppois(k: f64, lambda: f64) -> Res {
    let k = cdf_k(k, "ppois: k must be a finite number")?;
    let lambda = lambda_arg(lambda)?;
    let Some(k) = k else { return Ok(0.0) };
    if lambda == 0.0 {
        return Ok(1.0);
    }
    cdf_by_walk(
        k,
        0.0,
        f64::INFINITY,
        lambda.floor(),
        &|i| pois_pmf(i, lambda),
        &|i| lambda / (i + 1.0),
        &|i| i / lambda,
    )
}

pub fn qpois(q: f64, lambda: f64) -> Res {
    let q = q_arg(q)?;
    let lambda = lambda_arg(lambda)?;
    if lambda == 0.0 || q == 0.0 {
        return Ok(0.0);
    }
    if q == 1.0 {
        return Ok(f64::INFINITY);
    }
    let sd = lambda.sqrt();
    let guess = lambda + sd * std_quantile(q);
    quantile_search(q, 0.0, f64::INFINITY, guess, sd * 0.25, &|k| ppois(k, lambda))
}

// ----------------------------------------------------------- hypergeometric

/// Sample of size `n` from `a` successes and `b` failures.
struct Hyper {
    a: f64,
    b: f64,
    n: f64,
    lo: f64,
    hi: f64,
}

impl Hyper {
    fn new(a: f64, b: f64, n: f64) -> Result<Hyper, Domain> {
        let msg = "hypergeom: a, b and n must be non-negative integers";
        let a = count(a, msg)?;
        let b = count(b, msg)?;
        let n = count(n, msg)?;
        if n > a + b {
            return Err(Domain("hypergeom: sample size n exceeds the population a + b"));
        }
        Ok(Hyper { a, b, n, lo: (n - b).max(0.0), hi: n.min(a) })
    }

    fn pmf(&self, k: f64) -> f64 {
        if k < self.lo || k > self.hi {
            return 0.0;
        }
        if self.n == 0.0 {
            return 1.0;
        }
        let pop = self.a + self.b;
        let pq = Pq::from_ratio(self.n, pop);
        let (l1, f1) = crate::special::binom_parts(k, self.a, &pq);
        let (l2, f2) = crate::special::binom_parts(self.n - k, self.b, &pq);
        let (l3, f3) = crate::special::binom_parts(self.n, pop, &pq);
        (l1 + l2 - l3).exp() * (f1 * f2 / f3)
    }

    fn cdf(&self, k: f64) -> Res {
        let (a, b, n) = (self.a, self.b, self.n);
        let mode = ((n + 1.0) * (a + 1.0) / (a + b + 2.0)).floor();
        cdf_by_walk(
            k,
            self.lo,
            self.hi,
            mode.clamp(self.lo, self.hi),
            &|i| self.pmf(i),
            &|i| (a - i) * (n - i) / ((i + 1.0) * (b - n + i + 1.0)),
            &|i| i * (b - n + i) / ((a - i + 1.0) * (n - i + 1.0)),
        )
    }
}

pub fn dhypergeom(k: f64, a: f64, b: f64, n: f64) -> Res {
    let k = mass_k(k, "dhypergeom: k must be a finite number")?;
    let h = Hyper::new(a, b, n)?;
    Ok(k.map_or(0.0, |k| h.pmf(k)))
}

pub fn phypergeom(k: f64, a: f64, b: f64, n: f64) -> Res {
    let k = cdf_k(k, "phypergeom: k must be a finite number")?;
    let h = Hyper::new(a, b, n)?;
    k.map_or(Ok(0.0), |k| h.cdf(k))
}

pub fn qhypergeom(q: f64, a: f64, b: f64, n: f64) -> Res {
    let q = q_arg(q)?;
    let h = Hyper::new(a, b, n)?;
    if q == 0.0 {
        return Ok(h.lo);
    }
    if q == 1.0 {
        return Ok(h.hi);
    }
    let pop = h.a + h.b;
    let mean = h.n * h.a / pop;
    let var = mean * (h.b / pop) * (pop - h.n) / (pop - 1.0).max(1.0);
    let sd = var.max(0.0).sqrt();
    let guess = mean + sd * std_quantile(q);
    quantile_search(q, h.lo, h.hi, guess, sd * 0.25, &|k| h.cdf(k))
}
