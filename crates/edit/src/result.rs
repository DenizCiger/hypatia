//! What stands behind `=` and `→`. The cursor goes through it and it can be selected, but nothing in it can be
//! changed (recordings, set 34).
//!
//! The formula itself does not know the result of an `=`. So moving and selecting work on a *view* of the
//! formula: there the second part of an `=` is the result as it is shown, times the empty place for a unit,
//! and every `→` has a result, if only the `?` for none.
use crate::tree::Path;
use hypatia_model::{Expr, NO_RESULT, Op, RawXml};

/// The results a formula shows. `None`: there is none (yet), it shows `?`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Results {
    pub equal: Option<Expr>,
    pub arrow: Option<Expr>,
    /// Those of the arrows in front of that one, from the last to the first.
    pub before: Vec<Option<Expr>>,
}

impl Results {
    /// What is left for the formula in front of the last arrow.
    fn in_front(&self) -> Results {
        let mut before = self.before.iter().cloned();
        Results { equal: None, arrow: before.next().flatten(), before: before.collect() }
    }
}

fn none() -> Expr {
    Expr::Raw(RawXml(NO_RESULT.into()))
}

/// The view of `e` with these results.
pub fn with_results(e: &Expr, r: &Results) -> Expr {
    match e {
        Expr::Define { lhs, rhs, global } => {
            let rhs = Box::new(with_results(rhs, r));
            Expr::Define { lhs: lhs.clone(), rhs, global: *global }
        }
        Expr::Eval { expr, .. } => {
            let shown = r.equal.clone().unwrap_or_else(none);
            let unit = Expr::apply(Op::Scale, [shown, Expr::Placeholder]);
            Expr::Eval { expr: Box::new(with_results(expr, r)), unit: Some(Box::new(unit)) }
        }
        Expr::SymEval { expr, command, result } => Expr::SymEval {
            expr: Box::new(with_results(expr, &r.in_front())),
            command: command.clone(),
            result: Some(
                r.arrow.clone().or(result.as_deref().cloned()).unwrap_or_else(none).into(),
            ),
        },
        e => e.clone(),
    }
}

/// Which child of an `=` or `→` is its result.
pub fn result_child(e: &Expr) -> Option<usize> {
    match e {
        Expr::Eval { .. } => Some(1),
        Expr::SymEval { .. } => Some(2),
        _ => None,
    }
}

/// The paths of all `=` and `→` of a formula, from the outside in.
pub fn statements(e: &Expr) -> Vec<Path> {
    let (mut at, mut path, mut out) = (e, vec![], vec![]);
    loop {
        match at {
            Expr::Define { rhs, .. } => {
                at = rhs;
                path.push(1);
            }
            Expr::Eval { expr, .. } | Expr::SymEval { expr, .. } => {
                out.push(path.clone());
                at = expr;
                path.push(0);
            }
            _ => return out,
        }
    }
}
