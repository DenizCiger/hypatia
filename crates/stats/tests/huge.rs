//! Absurd arguments must give an answer or an error quickly, never hang.
use hypatia_stats::*;
use std::time::{Duration, Instant};

#[test]
fn huge_arguments_return_quickly() {
    let sizes = [1e6, 1e9, 1e12, 9e15, 1e16, 1e100, 1e308, f64::INFINITY, f64::NAN];
    for n in sizes {
        for (p, q) in [(0.5, 0.5), (1e-12, 0.01), (1e-300, 0.99), (1.0, 0.3), (0.0, 1.0)] {
            let calls: [(&str, &dyn Fn() -> Res); 15] = [
                ("dbinom", &|| dbinom((n * p).floor(), n, p)),
                ("pbinom", &|| pbinom((n * p).floor(), n, p)),
                ("pbinom 3", &|| pbinom(3.0, n, p)),
                ("qbinom", &|| qbinom(q, n, p)),
                ("dpois", &|| dpois(n, n)),
                ("ppois", &|| ppois(n, n)),
                ("ppois 0", &|| ppois(n, 0.5)),
                ("qpois", &|| qpois(q, n)),
                ("dhypergeom", &|| dhypergeom((n / 4.0).floor(), n, n, (n / 2.0).floor())),
                ("phypergeom", &|| phypergeom((n / 4.0).floor(), n, n, (n / 2.0).floor())),
                ("qhypergeom", &|| qhypergeom(q, n, n, (n / 2.0).floor())),
                ("combin", &|| combin(n, (n / 2.0).floor())),
                ("combin 1", &|| combin(n, n - 1.0)),
                ("permut", &|| permut(n, n)),
                ("factorial", &|| factorial(n)),
            ];
            for (name, f) in calls {
                let t = Instant::now();
                let r = f();
                assert!(t.elapsed() < Duration::from_secs(8), "{name} {n} {p} {q}: slow, {r:?}");
                if let Ok(v) = r {
                    assert!(!v.is_nan(), "{name} {n} {p} {q} is NaN");
                }
            }
        }
    }
}
