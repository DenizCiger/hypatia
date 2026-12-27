//! Probability and statistics on plain `f64`. Argument order follows Mathcad.
//!
//! Densities use Loader's saddle-point method (Stirling-error and deviance
//! terms, no `lgamma`), cumulative sums run along the tail away from the mode,
//! and the normal tails use a Mills-ratio continued fraction with an exactly
//! split exponential.

mod basic;
mod continuous;
mod discrete;
mod normal;
mod special;

pub use basic::{
    combin, factorial, mean, median, permut, stdev_pop, stdev_sample, var_pop, var_sample,
};
pub use continuous::{
    dF, dchisq, dexp, dgeom, dnbinom, dt, dunif, pF, pchisq, pexp, pgeom, pnbinom, pt, punif, qF,
    qchisq, qexp, qgeom, qnbinom, qt, qunif,
};
pub use discrete::{
    dbinom, dhypergeom, dpois, pbinom, phypergeom, ppois, qbinom, qhypergeom, qpois,
};
pub use normal::{dnorm, erf, erfc, pnorm, qnorm};

/// An argument outside the function's domain; the text says which rule was broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Domain(pub &'static str);

pub type Res = Result<f64, Domain>;

/// `v` as a count: a whole number `>= 0`. A value within rounding error of one counts as it, as
/// in Mathcad: with `p := 70%` and `n := 500`, `pbinom(p·n + 10, n, p)` has
/// k = 360.00000000000006 and Mathcad gives a result.
pub(crate) fn whole(v: f64) -> Option<f64> {
    let r = v.round();
    (v.is_finite() && r >= 0.0 && (v - r).abs() <= 1e-12 * r.max(1.0)).then_some(r)
}

#[cfg(test)]
mod whole_tests {
    #[test]
    fn near_whole_numbers_count() {
        assert_eq!(super::whole(360.00000000000006), Some(360.0));
        assert_eq!(super::whole(0.0), Some(0.0));
        assert_eq!(super::whole(-1e-17), Some(0.0));
        assert_eq!(super::whole(2.5), None);
        assert_eq!(super::whole(-1.0), None);
        assert_eq!(super::whole(f64::NAN), None);
    }
}
