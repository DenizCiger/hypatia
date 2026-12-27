//! The worksheets in `examples/`, saved by Mathcad: everything in them is understood.
use hypatia_model::{Content, Expr, Settings};
use std::path::{Path, PathBuf};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

fn has_raw(e: &Expr) -> bool {
    match e {
        Expr::Raw(_) => true,
        Expr::Real(_) | Expr::Str(_) | Expr::Id { .. } | Expr::Placeholder => false,
        Expr::Parens(a) => has_raw(a),
        Expr::Apply { args, .. } => args.iter().any(has_raw),
        Expr::Call { func, args } => has_raw(func) || args.iter().any(has_raw),
        Expr::Define { lhs, rhs, .. } => has_raw(lhs) || has_raw(rhs),
        Expr::Eval { expr, unit } => has_raw(expr) || unit.as_deref().is_some_and(has_raw),
        Expr::SymEval { expr, command, result } => {
            has_raw(expr)
                || command.as_deref().is_some_and(has_raw)
                || result.as_deref().is_some_and(has_raw)
        }
        Expr::Sequence(items) | Expr::Stack(items) | Expr::Matrix { items, .. } => {
            items.iter().any(has_raw)
        }
    }
}

#[test]
fn reads_every_example() {
    let mut sheets = 0;
    for entry in std::fs::read_dir(examples()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "mcdx") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let ws = hypatia_mcdx::read(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(ws.regions.len() > 10, "{name}: {} regions", ws.regions.len());
        for r in &ws.regions {
            match &r.content {
                Content::Math(m) => {
                    assert!(!has_raw(&m.expr), "{name} {}: {}", r.id, m.expr);
                    assert!(!m.expr.to_string().is_empty());
                    let result = m.result.value.as_ref();
                    assert!(!result.is_some_and(has_raw), "{name} {}: {result:?}", r.id);
                }
                Content::Text(t) => {
                    assert!(!t.paragraphs.is_empty() && !t.fixed, "{name} {}", r.id)
                }
                Content::Picture(_) | Content::Plot(_) => {}
                other => panic!("{name} {}: {other:?}", r.id),
            }
        }
        sheets += 1;
    }
    assert!(sheets >= 8, "{sheets} sheets");
}

#[test]
fn reads_the_coffee_sheet() {
    let ws = hypatia_mcdx::read(&examples().join("kaffee.mcdx")).unwrap();
    let count = |f: fn(&Content) -> bool| ws.regions.iter().filter(|r| f(&r.content)).count();
    let kinds = (
        count(|c| matches!(c, Content::Math(_))),
        count(|c| matches!(c, Content::Text(_))),
        count(|c| matches!(c, Content::Picture(_))),
    );
    assert_eq!((ws.regions.len(), kinds), (22, (15, 6, 1)));
    let region = |id| ws.regions.iter().find(|r| r.id == id).unwrap();
    // To the last digit as Mathcad wrote them.
    for (id, want) in [(8, 0.019999999999999907), (18, 23.0325196086269), (21, 0.9987659869017065)]
    {
        let Content::Math(m) = &region(id).content else { panic!("region {id} is not math") };
        let Some(Expr::Real(got)) = &m.result.value else { panic!("{id}: {:?}", m.result) };
        assert_eq!(got.parse::<f64>().unwrap(), want, "region {id}");
    }
    let Content::Math(m) = &region(6).content else { panic!() };
    let want = "σ := z = (x_min - μ)/σ →[solve, σ] 2.4345721982449042098 =";
    assert_eq!(m.expr.to_string(), want);

    let s = &ws.settings;
    assert_eq!(s.array_origin, 0);
    assert_eq!(s.convergence_tolerance, 0.001);
    assert_eq!(s.constraint_tolerance, 0.001);
    assert!(s.automatic_recalculation);
    assert_eq!((s.result_precision, s.exponential_threshold, s.zero_threshold), (3, 3, 15));
    assert_ne!(*s, Settings { result_precision: 0, ..Settings::default() });
}
