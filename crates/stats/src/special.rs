//! Numerical building blocks: error-free transforms, double-double products,
//! Loader's Stirling-error and deviance terms, and the exact (p, q) pair.

pub(crate) const FRAC_1_SQRT_2PI: f64 = 0.398_942_280_401_432_7;
pub(crate) const SQRT_2PI: f64 = 2.506_628_274_631_000_7;

/// `a + b` as an unevaluated sum `(s, e)` with `s + e == a + b` exactly.
pub(crate) fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    (s, (a - (s - bb)) + (b - bb))
}

/// Same as [`two_sum`] but requires `|a| >= |b|`.
pub(crate) fn fast_two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    (s, b - (s - a))
}

/// Double-double `(h, l)` times an exactly represented `m`.
pub(crate) fn dd_mul(h: f64, l: f64, m: f64) -> (f64, f64) {
    let p = h * m;
    let e = h.mul_add(m, -p);
    fast_two_sum(p, l * m + e)
}

/// Double-double `(h, l)` divided by an exactly represented `m`.
pub(crate) fn dd_div(h: f64, l: f64, m: f64) -> (f64, f64) {
    let q = h / m;
    let r = (-q).mul_add(m, h) + l;
    fast_two_sum(q, r / m)
}

/// Neumaier compensated accumulator.
#[derive(Clone, Copy, Default)]
pub(crate) struct Sum {
    s: f64,
    c: f64,
}

impl Sum {
    pub(crate) fn add(&mut self, x: f64) {
        let t = self.s + x;
        if self.s.abs() >= x.abs() {
            self.c += (self.s - t) + x;
        } else {
            self.c += (x - t) + self.s;
        }
        self.s = t;
    }

    pub(crate) fn value(&self) -> f64 {
        self.s + self.c
    }
}

const STIRLERR_TABLE: [f64; 21] = [
    0.0,
    0.08106146679532726,
    0.0413406959554093,
    0.02767792568499834,
    0.020790672103765093,
    0.016644691189821193,
    0.013876128823070748,
    0.01189670994589177,
    0.010411265261972096,
    0.009255462182712733,
    0.00833056343336287,
    0.007573675487951841,
    0.00694284010720953,
    0.006408994188004207,
    0.0059513701127588475,
    0.005554733551962801,
    0.0052076559196096404,
    0.004901395948434738,
    0.004629153749334028,
    0.004385560249232324,
    0.004166319691996922,
];

/// Loader's `stirlerr(n) = ln n! - ((n + 1/2) ln n - n + 1/2 ln 2 pi)` for integer `n >= 0`.
pub(crate) fn stirlerr(n: f64) -> f64 {
    if n <= 20.0 {
        return STIRLERR_TABLE[n as usize];
    }
    let r = 1.0 / n;
    let r2 = r * r;
    r * (1.0 / 12.0
        - r2 * (1.0 / 360.0
            - r2 * (1.0 / 1260.0
                - r2 * (1.0 / 1680.0
                    - r2 * (1.0 / 1188.0
                        - r2 * (691.0 / 360_360.0
                            - r2 * (1.0 / 156.0 - r2 * (3617.0 / 122_400.0))))))))
}

/// Loader's deviance `bd0(x, np) = x ln(x/np) + np - x` for `x, np > 0`.
/// `np` is passed as `np + np_lo` and `d = x - np` exactly rounded, so that
/// the cancellation in `x - np` never costs digits.
pub(crate) fn bd0(x: f64, np: f64, np_lo: f64, d: f64) -> f64 {
    // With `w = d / (x + np)` the logarithm is `2 artanh w`, and what is left of the sum is
    // `d w + 2 x (w^3/3 + w^5/5 + ...)`, where nothing cancels.
    let w = d / (x + np);
    if w.abs() < 0.5 { near(x, d, w) } else { x * ((x / np).ln() - np_lo / np) - d }
}

fn near(x: f64, d: f64, w: f64) -> f64 {
    let mut total = d * w;
    if total.abs() < f64::MIN_POSITIVE {
        return total;
    }
    let mut power = 2.0 * x * w;
    for odd in (3..4000_i32).step_by(2) {
        power *= w * w;
        let before = total;
        total += power / f64::from(odd);
        if total == before {
            break;
        }
    }
    total
}

/// A probability `p` and its complement `q = 1 - p`, each carried as a
/// double-double so that deviances stay accurate for tiny `p` or `q`.
#[derive(Clone, Copy)]
pub(crate) struct Pq {
    ph: f64,
    pl: f64,
    qh: f64,
    ql: f64,
}

impl Pq {
    pub(crate) fn from_p(p: f64) -> Pq {
        let (qh, ql) = two_sum(1.0, -p);
        Pq { ph: p, pl: 0.0, qh, ql }
    }

    /// `p = num / den`, `q = (den - num) / den` for integers `0 <= num <= den`, `den > 0`.
    pub(crate) fn from_ratio(num: f64, den: f64) -> Pq {
        let rest = den - num;
        let ph = num / den;
        let qh = rest / den;
        Pq { ph, pl: (-ph).mul_add(den, num) / den, qh, ql: (-qh).mul_add(den, rest) / den }
    }

    pub(crate) fn p(&self) -> f64 {
        self.ph
    }

    pub(crate) fn q(&self) -> f64 {
        self.qh
    }

    fn ln_p(&self) -> f64 {
        if self.ph < 0.5 {
            self.ph.ln() + self.pl / self.ph
        } else {
            (-self.qh).ln_1p() - self.ql / self.ph
        }
    }

    fn ln_q(&self) -> f64 {
        if self.qh < 0.5 {
            self.qh.ln() + self.ql / self.qh
        } else {
            (-self.ph).ln_1p() - self.pl / self.qh
        }
    }
}

/// The binomial mass `C(n, x) p^x q^(n-x)` as `exp(log) * factor`, for
/// integers `0 <= x <= n`. Splitting keeps the exponent additive across the
/// three binomials of the hypergeometric formula.
pub(crate) fn binom_parts(x: f64, n: f64, pq: &Pq) -> (f64, f64) {
    if pq.ph == 0.0 {
        return (if x == 0.0 { 0.0 } else { f64::NEG_INFINITY }, 1.0);
    }
    if pq.qh == 0.0 {
        return (if x == n { 0.0 } else { f64::NEG_INFINITY }, 1.0);
    }
    if x == 0.0 {
        return (n * pq.ln_q(), 1.0);
    }
    if x == n {
        return (n * pq.ln_p(), 1.0);
    }
    let (nph, npl) = dd_mul(pq.ph, pq.pl, n);
    let (nqh, nql) = dd_mul(pq.qh, pq.ql, n);
    let d = (x - nph) - npl;
    let y = n - x;
    let lc = stirlerr(n) - stirlerr(x) - stirlerr(y) - bd0(x, nph, npl, d) - bd0(y, nqh, nql, -d);
    (lc, (n / x / (y * (2.0 * std::f64::consts::PI))).sqrt())
}

pub(crate) fn binom_pmf(x: f64, n: f64, pq: &Pq) -> f64 {
    let (lc, f) = binom_parts(x, n, pq);
    lc.exp() * f
}

/// Poisson mass `exp(-lambda) lambda^k / k!` for integer `k >= 0`, `lambda >= 0`.
pub(crate) fn pois_pmf(k: f64, lambda: f64) -> f64 {
    if lambda == 0.0 {
        return if k == 0.0 { 1.0 } else { 0.0 };
    }
    if k == 0.0 {
        return (-lambda).exp();
    }
    (-stirlerr(k) - bd0(k, lambda, 0.0, k - lambda)).exp() / (SQRT_2PI * k.sqrt())
}
