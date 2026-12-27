//! Accuracy against mpmath references (see `gen_reference.py`) and property tests.

mod reference;

use hypatia_stats::*;
use reference as r;

/// Required relative error for every reference case.
const TOL: f64 = 1e-13;

fn rel(got: f64, want: f64) -> f64 {
    if got == want { 0.0 } else { ((got - want) / want).abs() }
}

/// Run every case, print the worst relative error and fail on any case above `TOL`.
fn check<T: Copy>(name: &str, cases: &[T], f: impl Fn(T) -> (Res, f64, String)) {
    let mut worst = 0.0_f64;
    let mut worst_at = String::new();
    let mut bad = Vec::new();
    for &c in cases {
        let (got, want, label) = f(c);
        let got = got.unwrap_or_else(|e| panic!("{name}({label}): {e:?}"));
        let e = rel(got, want);
        if e > worst {
            worst = e;
            worst_at = label.clone();
        }
        if e > TOL {
            bad.push(format!("{name}({label}) = {got:e}, want {want:e}, rel {e:e}"));
        }
    }
    println!("{name:<12} cases {:>3}  worst rel err {worst:.2e} at ({worst_at})", cases.len());
    assert!(cases.len() >= 25, "{name}: fewer than 25 reference cases");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

fn lab(v: &[f64]) -> String {
    v.iter().map(|x| format!("{x:e}")).collect::<Vec<_>>().join(", ")
}

#[test]
fn binomial_against_mpmath() {
    check("dbinom", r::DBINOM, |(k, n, p, e)| (dbinom(k, n, p), e, lab(&[k, n, p])));
    check("pbinom", r::PBINOM, |(k, n, p, e)| (pbinom(k, n, p), e, lab(&[k, n, p])));
    check("qbinom", r::QBINOM, |(q, n, p, e)| (qbinom(q, n, p), e, lab(&[q, n, p])));
}

#[test]
fn hypergeometric_against_mpmath() {
    check("dhypergeom", r::DHYPERGEOM, |(k, a, b, n, e)| {
        (dhypergeom(k, a, b, n), e, lab(&[k, a, b, n]))
    });
    check("phypergeom", r::PHYPERGEOM, |(k, a, b, n, e)| {
        (phypergeom(k, a, b, n), e, lab(&[k, a, b, n]))
    });
    check("qhypergeom", r::QHYPERGEOM, |(q, a, b, n, e)| {
        (qhypergeom(q, a, b, n), e, lab(&[q, a, b, n]))
    });
}

#[test]
fn poisson_against_mpmath() {
    check("dpois", r::DPOIS, |(k, l, e)| (dpois(k, l), e, lab(&[k, l])));
    check("ppois", r::PPOIS, |(k, l, e)| (ppois(k, l), e, lab(&[k, l])));
    check("qpois", r::QPOIS, |(q, l, e)| (qpois(q, l), e, lab(&[q, l])));
}

#[test]
fn normal_against_mpmath() {
    check("dnorm", r::DNORM, |(x, m, s, e)| (dnorm(x, m, s), e, lab(&[x, m, s])));
    check("pnorm", r::PNORM, |(x, m, s, e)| (pnorm(x, m, s), e, lab(&[x, m, s])));
    check("qnorm", r::QNORM, |(q, m, s, e)| (qnorm(q, m, s), e, lab(&[q, m, s])));
}

#[test]
fn combinatorics_against_mpmath() {
    check("factorial", r::FACTORIAL, |(n, e)| (factorial(n), e, lab(&[n])));
    check("combin", r::COMBIN, |(n, k, e)| (combin(n, k), e, lab(&[n, k])));
    check("permut", r::PERMUT, |(n, k, e)| (permut(n, k), e, lab(&[n, k])));
}

#[test]
fn exact_integers_below_2_pow_53() {
    let lim = 9_007_199_254_740_992.0;
    for (n, e) in r::FACTORIAL {
        if *e < lim {
            assert_eq!(factorial(*n).unwrap(), *e, "factorial({n})");
        }
    }
    for (n, k, e) in r::COMBIN {
        if *e < lim {
            assert_eq!(combin(*n, *k).unwrap(), *e, "combin({n}, {k})");
        }
    }
    for (n, k, e) in r::PERMUT {
        if *e < lim {
            assert_eq!(permut(*n, *k).unwrap(), *e, "permut({n}, {k})");
        }
    }
    // every factorial and every central binomial coefficient that fits
    let mut f = 1.0_f64;
    for n in 1..=18 {
        f *= f64::from(n);
        assert_eq!(factorial(f64::from(n)).unwrap(), f);
    }
    for n in 0..=56_u64 {
        let mut row = vec![1_u64];
        for i in 1..=n as usize {
            let prev = row[i - 1] as u128 * (n as u128 + 1 - i as u128) / i as u128;
            row.push(prev as u64);
        }
        for (k, &c) in row.iter().enumerate() {
            if (c as f64) < lim {
                assert_eq!(combin(n as f64, k as f64).unwrap(), c as f64, "combin({n},{k})");
            }
        }
    }
}

#[test]
fn qnorm_fixed_points() {
    let a = qnorm(0.2, 0.0, 1.0).unwrap();
    assert!(rel(a, -0.841_621_233_572_914_4) <= 1e-14, "{a:e}");
    let b = qnorm(0.025, 0.0, 1.0).unwrap();
    assert!(rel(b, -1.9599639845400552) <= 1e-14, "{b:e}");
    assert_eq!(qnorm(0.5, 3.0, 2.0).unwrap(), 3.0);
}

#[test]
fn pnorm_deep_tail() {
    let v = pnorm(-30.0, 0.0, 1.0).unwrap();
    assert!(rel(v, 4.906713927148187e-198) <= 1e-13, "{v:e}");
}

// ------------------------------------------------------------- properties

#[test]
fn pbinom_differences_are_dbinom() {
    for &(n, p) in &[(5.0, 0.3), (40.0, 0.5), (200.0, 0.01), (500.0, 0.9), (3000.0, 0.45)] {
        let mut prev = 0.0;
        for k in 0..=(n as u32) {
            let k = f64::from(k);
            let c = pbinom(k, n, p).unwrap();
            let d = dbinom(k, n, p).unwrap();
            assert!((c - prev - d).abs() <= 2e-16 + 1e-13 * d, "n={n} p={p} k={k}");
            prev = c;
        }
        assert!((prev - 1.0).abs() < 1e-15);
    }
}

#[test]
fn ppois_and_phyper_differences_are_masses() {
    let mut prev = 0.0;
    for k in 0..400 {
        let k = f64::from(k);
        let c = ppois(k, 120.0).unwrap();
        let d = dpois(k, 120.0).unwrap();
        assert!((c - prev - d).abs() <= 2e-16 + 1e-13 * d, "k={k}");
        prev = c;
    }
    let (a, b, n) = (130.0, 270.0, 60.0);
    let mut prev = 0.0;
    for k in 0..=60 {
        let k = f64::from(k);
        let c = phypergeom(k, a, b, n).unwrap();
        let d = dhypergeom(k, a, b, n).unwrap();
        assert!((c - prev - d).abs() <= 2e-16 + 1e-13 * d, "k={k}");
        prev = c;
    }
}

#[test]
fn masses_sum_to_one() {
    let s: f64 = (0..=10_000).map(|k| dbinom(f64::from(k), 10_000.0, 0.37).unwrap()).sum();
    assert!((s - 1.0).abs() < 1e-12, "{s}");
    let s: f64 = (0..=5000).map(|k| dpois(f64::from(k), 1000.0).unwrap()).sum();
    assert!((s - 1.0).abs() < 1e-12, "{s}");
    let s: f64 =
        (0..=2000).map(|k| dhypergeom(f64::from(k), 300_000.0, 700_000.0, 2000.0).unwrap()).sum();
    assert!((s - 1.0).abs() < 1e-12, "{s}");
    // trapezoid rule over the density is spectrally accurate for a Gaussian
    let h = 0.01;
    let s: f64 = (-1200..=1200).map(|i| dnorm(f64::from(i) * h, 0.0, 1.0).unwrap() * h).sum();
    assert!((s - 1.0).abs() < 1e-13, "{s}");
}

#[test]
fn quantiles_invert_cdfs() {
    for &(n, p) in &[(10.0, 0.5), (50.0, 0.2), (500.0, 0.97), (20_000.0, 0.31)] {
        let mut k = 0.0;
        while k <= n {
            if dbinom(k, n, p).unwrap() > 1e-9 {
                let c = pbinom(k, n, p).unwrap();
                assert_eq!(qbinom(c, n, p).unwrap(), k, "qbinom n={n} p={p} k={k}");
            }
            k += if n > 1000.0 { 7.0 } else { 1.0 };
        }
    }
    for &l in &[0.3, 4.0, 90.0, 5000.0] {
        for k in 0..=(l * 1.6 + 30.0) as u32 {
            let k = f64::from(k);
            if dpois(k, l).unwrap() > 1e-9 {
                let c = ppois(k, l).unwrap();
                assert_eq!(qpois(c, l).unwrap(), k, "qpois l={l} k={k}");
            }
        }
    }
    for &(a, b, n) in &[(30.0, 70.0, 20.0), (500.0, 400.0, 100.0), (3e5, 7e5, 1500.0)] {
        for k in (0..=n as u32).step_by(if n > 1000.0 { 5 } else { 1 }) {
            let k = f64::from(k);
            if dhypergeom(k, a, b, n).unwrap() > 1e-9 {
                let c = phypergeom(k, a, b, n).unwrap();
                assert_eq!(qhypergeom(c, a, b, n).unwrap(), k, "qhypergeom {a} {b} {n} k={k}");
            }
        }
    }
    for i in 1..1000 {
        let q = f64::from(i) / 1000.0;
        let k = qbinom(q, 77.0, 0.41).unwrap();
        assert!(pbinom(k, 77.0, 0.41).unwrap() >= q);
        assert!(k == 0.0 || pbinom(k - 1.0, 77.0, 0.41).unwrap() < q);
        let k = qpois(q, 13.5).unwrap();
        assert!(ppois(k, 13.5).unwrap() >= q);
        assert!(k == 0.0 || ppois(k - 1.0, 13.5).unwrap() < q);
    }
}

#[test]
fn normal_symmetry_and_inversion() {
    let mut x = -9.0;
    while x < 9.0 {
        let s = pnorm(x, 0.0, 1.0).unwrap() + pnorm(-x, 0.0, 1.0).unwrap();
        assert!((s - 1.0).abs() <= 3e-16, "x={x}");
        assert_eq!(dnorm(x, 0.0, 1.0).unwrap(), dnorm(-x, 0.0, 1.0).unwrap());
        x += 0.0371;
    }
    for &q in &[1e-300, 1e-100, 1e-20, 1e-8, 0.001, 0.0999, 0.3, 0.5000001, 0.77, 0.999999] {
        let z = qnorm(q, 0.0, 1.0).unwrap();
        let back = pnorm(z, 0.0, 1.0).unwrap();
        // pnorm is conditioned like exp(-z^2/2): relative error z^2 * eps
        assert!(rel(back, q) <= 4e-16 * (1.0 + z * z), "q={q:e} z={z} back={back:e}");
    }
    assert_eq!(qnorm(0.75, 0.0, 1.0).unwrap(), -qnorm(0.25, 0.0, 1.0).unwrap());
    assert_eq!(pnorm(f64::INFINITY, 0.0, 1.0).unwrap(), 1.0);
    assert_eq!(pnorm(f64::NEG_INFINITY, 0.0, 1.0).unwrap(), 0.0);
}

#[test]
fn domain_and_saturation() {
    let nan = f64::NAN;
    let inf = f64::INFINITY;
    // Recorded from Mathcad Prime 11 (2026-12-20): an impossible k is no error.
    assert_eq!(dbinom(-1.0, 5.0, 0.5), Ok(0.0));
    assert_eq!(dbinom(2.5, 5.0, 0.5), Ok(0.0));
    assert_eq!(pbinom(-1.0, 5.0, 0.5), Ok(0.0));
    assert_eq!(pbinom(2.5, 5.0, 0.5), Ok(0.5));
    assert_eq!(dpois(2.5, 3.0), Ok(0.0));
    assert_eq!(dpois(-1.0, 3.0), Ok(0.0));
    assert_eq!(ppois(-1.0, 3.0), Ok(0.0));
    assert_eq!(ppois(2.5, 3.0), ppois(2.0, 3.0));
    assert_eq!(dhypergeom(1.5, 5.0, 5.0, 3.0), Ok(0.0));
    assert_eq!(phypergeom(1.5, 5.0, 5.0, 3.0), phypergeom(1.0, 5.0, 5.0, 3.0));
    assert!(pbinom(nan, 5.0, 0.5).is_err());
    assert!(dbinom(1.0, 5.5, 0.5).is_err());
    assert!(dbinom(1.0, 5.0, 1.5).is_err());
    assert!(dbinom(nan, 5.0, 0.5).is_err());
    assert!(dbinom(1.0, inf, 0.5).is_err());
    assert!(pbinom(1.0, 5.0, nan).is_err());
    assert!(qbinom(1.5, 5.0, 0.5).is_err());
    assert!(qbinom(nan, 5.0, 0.5).is_err());
    assert_eq!(dbinom(9.0, 5.0, 0.5).unwrap(), 0.0);
    assert_eq!(pbinom(9.0, 5.0, 0.5).unwrap(), 1.0);
    assert_eq!(dbinom(0.0, 0.0, 0.5).unwrap(), 1.0);
    assert_eq!(dbinom(0.0, 5.0, 0.0).unwrap(), 1.0);
    assert_eq!(dbinom(5.0, 5.0, 1.0).unwrap(), 1.0);
    assert_eq!(dbinom(3.0, 5.0, 1.0).unwrap(), 0.0);
    assert_eq!(pbinom(3.0, 5.0, 1.0).unwrap(), 0.0);
    assert_eq!(qbinom(1.0, 5.0, 0.5).unwrap(), 5.0);
    assert_eq!(qbinom(0.0, 5.0, 0.5).unwrap(), 0.0);
    assert!(dhypergeom(1.0, 3.0, 4.0, 8.0).is_err());
    assert_eq!(dhypergeom(4.0, 3.0, 4.0, 5.0).unwrap(), 0.0);
    assert_eq!(dhypergeom(0.0, 3.0, 4.0, 5.0).unwrap(), 0.0);
    assert_eq!(phypergeom(0.0, 3.0, 4.0, 5.0).unwrap(), 0.0);
    assert_eq!(phypergeom(9.0, 3.0, 4.0, 5.0).unwrap(), 1.0);
    assert_eq!(qhypergeom(0.0, 3.0, 4.0, 5.0).unwrap(), 1.0);
    assert!(dpois(1.0, -1.0).is_err());
    assert!(dpois(1.0, inf).is_err());
    assert_eq!(dpois(0.0, 0.0).unwrap(), 1.0);
    assert_eq!(ppois(5.0, 0.0).unwrap(), 1.0);
    assert_eq!(qpois(0.7, 0.0).unwrap(), 0.0);
    assert!(dnorm(0.0, 0.0, 0.0).is_err());
    assert!(dnorm(0.0, 0.0, -1.0).is_err());
    assert!(dnorm(inf, 0.0, 1.0).is_err());
    assert!(pnorm(nan, 0.0, 1.0).is_err());
    assert!(pnorm(0.0, nan, 1.0).is_err());
    assert!(qnorm(0.0, 0.0, 1.0).is_err());
    assert!(qnorm(1.0, 0.0, 1.0).is_err());
    assert!(factorial(171.0).is_err());
    assert!(factorial(-1.0).is_err());
    assert!(factorial(2.5).is_err());
    assert!(factorial(nan).is_err());
    assert_eq!(factorial(0.0).unwrap(), 1.0);
    assert!(combin(3.0, 4.0).is_err());
    assert!(permut(3.0, 4.0).is_err());
    assert!(combin(3.0, -1.0).is_err());
    assert!(combin(2000.0, 1000.0).is_err());
    let empty: [f64; 0] = [];
    assert!(mean(&empty).is_err());
    assert!(median(&empty).is_err());
    assert!(var_pop(&empty).is_err());
    assert_eq!(var_sample(&[1.0]), Ok(0.0));
    assert!(stdev_sample(&[1.0]) == Ok(0.0));
    assert!(mean(&[1.0, nan]).is_err());
}

#[test]
fn descriptive_statistics() {
    let v = [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0];
    assert_eq!(mean(&v).unwrap(), 5.0);
    assert_eq!(median(&v).unwrap(), 4.5);
    assert_eq!(median(&[3.0, 1.0, 2.0]).unwrap(), 2.0);
    assert_eq!(var_pop(&v).unwrap(), 4.0);
    assert_eq!(stdev_pop(&v).unwrap(), 2.0);
    assert!(rel(var_sample(&v).unwrap(), 32.0 / 7.0) < 1e-15);
    assert!(rel(stdev_sample(&v).unwrap(), (32.0_f64 / 7.0).sqrt()) < 1e-15);
    assert_eq!(var_pop(&[5.0]).unwrap(), 0.0);
    // a huge offset must not destroy the variance
    let w: Vec<f64> = v.iter().map(|x| x + 1e9).collect();
    assert!(rel(var_pop(&w).unwrap(), 4.0) < 1e-12);
    assert!(rel(mean(&[0.1; 10]).unwrap(), 0.1) <= 1e-16);
}

#[test]
fn speed_at_a_million() {
    use std::time::Instant;
    let t = Instant::now();
    let reps = 20;
    for i in 0..reps {
        let k = 499_000.0 + f64::from(i) * 100.0;
        pbinom(k, 1e6, 0.5).unwrap();
        ppois(1e6 + f64::from(i) * 100.0, 1e6).unwrap();
        phypergeom(150_000.0 + f64::from(i) * 50.0, 3e5, 7e5, 5e5).unwrap();
    }
    let per = t.elapsed().as_secs_f64() / f64::from(reps) / 3.0;
    println!("cumulative call at 1e6: {:.1} us", per * 1e6);
    assert!(per < 0.05, "{per} s per call");
}

#[test]
fn error_function() {
    // The first two as Mathcad shows them, the others from tables.
    let cases = [
        (1.0, 0.842_700_792_949_714_9),
        (-0.3, -0.328_626_759_459_127_4),
        (3.0, 0.999_977_909_503_001_4),
        (0.5, 0.520_499_877_813_046_5),
        (1e-10, 1.128_379_167_095_512_6e-10),
        (0.0, 0.0),
    ];
    for (x, want) in cases {
        assert!(rel(erf(x), want) < 1e-15, "erf({x}) = {:e}", erf(x));
    }
    for (x, want) in [
        (1.0, 0.157_299_207_050_285_13),
        (5.0, 1.537_459_794_428_035e-12),
        (-1.0, 1.842_700_792_949_715),
    ] {
        assert!(rel(erfc(x), want) < 1e-14, "erfc({x}) = {:e}", erfc(x));
    }
    // One rule takes over from the other at x = 1/√2.
    for i in 0..200 {
        let x = 0.6 + f64::from(i) * 0.001;
        assert!((erf(x) + erfc(x) - 1.0).abs() < 1e-15);
    }
}
