//! Factorials, combinatorics and descriptive statistics.

use crate::special::{Sum, dd_div, dd_mul};
use crate::{Domain, Res};

fn count(v: f64, msg: &'static str) -> Result<f64, Domain> {
    crate::whole(v).ok_or(Domain(msg))
}

const OVERFLOW: Domain = Domain("result overflows");

pub fn factorial(n: f64) -> Res {
    let n = count(n, "factorial: n must be a non-negative integer")?;
    if n > 170.0 {
        return Err(OVERFLOW);
    }
    let (mut h, mut l) = (1.0, 0.0);
    let mut i = 2.0;
    while i <= n {
        (h, l) = dd_mul(h, l, i);
        i += 1.0;
    }
    Ok(h)
}

pub fn combin(n: f64, k: f64) -> Res {
    let n = count(n, "combin: n must be a non-negative integer")?;
    let k = count(k, "combin: k must be a non-negative integer")?;
    if k > n {
        return Err(Domain("combin: k must not exceed n"));
    }
    let k = k.min(n - k);
    let (mut h, mut l) = (1.0, 0.0);
    let mut i = 1.0;
    while i <= k {
        (h, l) = dd_mul(h, l, n - k + i);
        if !h.is_finite() {
            return Err(OVERFLOW);
        }
        (h, l) = dd_div(h, l, i);
        i += 1.0;
    }
    Ok(h)
}

pub fn permut(n: f64, k: f64) -> Res {
    let n = count(n, "permut: n must be a non-negative integer")?;
    let k = count(k, "permut: k must be a non-negative integer")?;
    if k > n {
        return Err(Domain("permut: k must not exceed n"));
    }
    let (mut h, mut l) = (1.0, 0.0);
    let mut i = 0.0;
    while i < k {
        (h, l) = dd_mul(h, l, n - i);
        if !h.is_finite() {
            return Err(OVERFLOW);
        }
        i += 1.0;
    }
    Ok(h)
}

fn check(v: &[f64]) -> Result<(), Domain> {
    if v.is_empty() {
        return Err(Domain("empty data"));
    }
    if v.iter().any(|x| !x.is_finite()) {
        return Err(Domain("data must be finite"));
    }
    Ok(())
}

fn finite(x: f64) -> Res {
    if x.is_finite() { Ok(x) } else { Err(OVERFLOW) }
}

pub fn mean(v: &[f64]) -> Res {
    check(v)?;
    let mut s = Sum::default();
    for &x in v {
        s.add(x);
    }
    finite(s.value() / v.len() as f64)
}

pub fn median(v: &[f64]) -> Res {
    check(v)?;
    let mut w = v.to_vec();
    w.sort_by(f64::total_cmp);
    let n = w.len();
    if n % 2 == 1 {
        return Ok(w[n / 2]);
    }
    let (a, b) = (w[n / 2 - 1], w[n / 2]);
    let m = (a + b) / 2.0;
    Ok(if m.is_finite() { m } else { a / 2.0 + b / 2.0 })
}

/// Corrected two-pass sum of squared deviations from the mean.
fn sum_sq_dev(v: &[f64]) -> Res {
    let m = mean(v)?;
    let (mut s1, mut s2) = (Sum::default(), Sum::default());
    for &x in v {
        let d = x - m;
        s1.add(d);
        s2.add(d * d);
    }
    let s1 = s1.value();
    finite((s2.value() - s1 * s1 / v.len() as f64).max(0.0))
}

pub fn var_pop(v: &[f64]) -> Res {
    finite(sum_sq_dev(v)? / v.len() as f64)
}

pub fn var_sample(v: &[f64]) -> Res {
    check(v)?;
    // One value alone gives 0, as in Mathcad.
    finite(sum_sq_dev(v)? / (v.len() - 1).max(1) as f64)
}

pub fn stdev_pop(v: &[f64]) -> Res {
    Ok(var_pop(v)?.sqrt())
}

pub fn stdev_sample(v: &[f64]) -> Res {
    Ok(var_sample(v)?.sqrt())
}
