//! Every result Mathcad stored in the worksheets in `examples/`, worked out again:
//! `cargo test -p hypatia-eval --test sheets -- --nocapture`.
//! Only regions that show a result (`=`) are compared: Mathcad keeps stale results for plain
//! definitions. The results of `→` are those in the file; `crates/cas/tests/sheets.rs` works out
//! these too. Mathcad's own values are off by up to about 1e-12 relative in a few places where
//! Hypatia's are exact, hence 1e-11.
use hypatia_eval::{Value, evaluate};
use hypatia_model::{Content, Expr, Op};
use std::path::Path;

fn shows_result(e: &Expr) -> bool {
    match e {
        Expr::Eval { .. } => true,
        Expr::Define { rhs, .. } => shows_result(rhs),
        _ => false,
    }
}

/// The numbers of a stored result, a matrix down its columns.
fn numbers(e: &Expr) -> Option<Vec<f64>> {
    match e {
        Expr::Real(s) => s.parse().ok().map(|v| vec![v]),
        Expr::Apply { op: Op::Neg, args } => {
            Some(args.first().and_then(numbers)?.into_iter().map(|v| -v).collect())
        }
        Expr::Matrix { items, .. } => {
            let all: Option<Vec<_>> = items.iter().map(numbers).collect();
            all.map(|v| v.concat())
        }
        _ => None,
    }
}

#[test]
fn recomputes_the_examples() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let (mut failures, mut all) = (Vec::new(), 0);
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "mcdx") {
            continue;
        }
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let ws = hypatia_mcdx::read(&path).expect("reads");
        let (mut compared, mut bitwise, mut errors) = (0, 0, 0);
        for o in evaluate(&ws).expect("evaluates") {
            let region = ws.regions.iter().find(|r| r.id == o.region).expect("region");
            let Content::Math(m) = &region.content else { continue };
            if !shows_result(&m.expr) {
                continue;
            }
            let Some(want) = m.result.value.as_ref().and_then(numbers) else {
                // Nothing stored: an error in Mathcad (a division by zero), so one here too.
                if o.value.is_ok() || m.result.value.is_some() {
                    failures.push(format!("{file} region {}: {:?}", o.region, o.value));
                }
                errors += 1;
                continue;
            };
            let got = match o.value {
                Ok(Some(Value::Real(v))) => vec![v],
                Ok(Some(Value::Matrix(m))) => m.data,
                other => {
                    failures.push(format!("{file} region {}: {other:?}, want {want:?}", o.region));
                    continue;
                }
            };
            // What is 0 but for rounding is compared with the largest number beside it, or with 1.
            let size = want.iter().fold(0.0_f64, |a, v| a.max(v.abs()));
            let size = if size < 1e-12 { 1.0 } else { size };
            let same = |(a, b): (&f64, &f64)| (a - b).abs() <= 1e-11 * size;
            if got.len() != want.len() || !got.iter().zip(&want).all(same) {
                failures.push(format!("{file} region {}: {got:?} instead of {want:?}", o.region));
            }
            compared += 1;
            bitwise += usize::from(got == want);
        }
        println!("{file}: {compared} results compared, {bitwise} to the last bit; {errors} errors");
        all += compared;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(all > 60, "{all} results");
}
