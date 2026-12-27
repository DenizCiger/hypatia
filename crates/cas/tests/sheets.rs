//! The worksheets in `examples/`, worked out again with FriCAS:
//! `cargo test -p hypatia-cas --test sheets -- --nocapture`. Skipped (with a note) without FriCAS.
//! Every `→` must give Mathcad's result: the same form, or at least the same value.
use hypatia_cas::Fricas;
use hypatia_eval::{Value, evaluate, evaluate_with};
use hypatia_model::{Content, Expr, Frame, Math, MathResult, Region, Worksheet};
use std::path::Path;

fn stored_symbolic(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::SymEval { result, .. } => result.as_deref(),
        Expr::Define { rhs, .. } => stored_symbolic(rhs),
        Expr::Eval { expr, .. } => stored_symbolic(expr),
        _ => None,
    }
}

/// The value of a closed expression such as `-ln(20)/ln(22/25)`, or those of a matrix.
fn value_of(e: &Expr) -> Option<Vec<f64>> {
    let ws = Worksheet {
        regions: vec![Region {
            id: 0,
            frame: Frame::default(),
            content: Content::Math(Math {
                expr: Expr::eval(e.clone()),
                result: MathResult::default(),
                format: None,
                kept: None,
            }),
        }],
        ..Worksheet::default()
    };
    match evaluate(&ws).ok()?.pop()?.value {
        Ok(Some(Value::Real(v))) => Some(vec![v]),
        Ok(Some(Value::Matrix(m))) => Some(m.data),
        _ => None,
    }
}

#[test]
fn recalculates_the_examples_with_fricas() {
    if std::process::Command::new("fricas").arg("--version").output().is_err() {
        eprintln!("FriCAS not installed: skipped");
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let (mut failures, mut all) = (Vec::new(), 0);
    let mut fricas = Fricas::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "mcdx") {
            continue;
        }
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let ws = hypatia_mcdx::read(&path).expect("reads");
        let (mut symbolic, mut same_form) = (0, 0);
        for o in evaluate_with(&ws, Some(&mut fricas)).expect("evaluates") {
            let region = ws.regions.iter().find(|r| r.id == o.region).unwrap();
            let Content::Math(m) = &region.content else { continue };
            assert!(!o.uses_stored_symbolic, "{file} {} used the file's result", o.region);
            let Some(theirs) = stored_symbolic(&m.expr) else { continue };
            symbolic += 1;
            let Some(ours) = o.filled.as_ref().and_then(stored_symbolic) else {
                failures.push(format!("{file} {}: {:?} instead of {theirs}", o.region, o.value));
                continue;
            };
            // Several solutions are a list until they are saved, then a column as in Mathcad.
            let ours = &match ours {
                Expr::Sequence(items) => {
                    Expr::Matrix { rows: items.len(), cols: 1, items: items.clone() }
                }
                other => other.clone(),
            };
            if ours.to_string() == theirs.to_string() {
                same_form += 1;
                continue;
            }
            // Mathcad's qnorm differs from the true value in the last bits, and so does ours: what is
            // solved with it agrees to about 15 digits.
            println!("{file} {:>3} Mathcad {theirs}  Hypatia {ours}", o.region);
            match (value_of(ours), value_of(theirs)) {
                (Some(a), Some(b))
                    if a.len() == b.len()
                        && a.iter().zip(&b).all(|(a, b)| ((a - b) / b).abs() < 1e-13) => {}
                _ => failures.push(format!("{file} {}: {ours} instead of {theirs}", o.region)),
            }
        }
        println!("{file}: {symbolic} symbolic results, {same_form} in Mathcad's form");
        all += symbolic;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(all > 40, "{all} results");
}
