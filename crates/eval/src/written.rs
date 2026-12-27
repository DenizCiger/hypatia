//! Two operators that are only written differently: `a ÷ b` is the fraction, `‖x‖` is `|x|` (recorded,
//! recordings, set 36). Nothing that calculates needs to know them.
use hypatia_model::{Content, Expr, Op, Region, Worksheet};

/// The sheet with the usual operators, if it has one of the others.
pub fn usual(ws: &Worksheet) -> Option<Worksheet> {
    if !ws.regions.iter().any(has) {
        return None;
    }
    let mut ws = ws.clone();
    ws.regions.iter_mut().for_each(change);
    Some(ws)
}

/// `done` is `e` in the usual operators with its results: the results in `e` as it was written.
pub fn as_written(e: &Expr, done: &Expr) -> Expr {
    let both = |a: &Expr, b: &Expr| Box::new(as_written(a, b));
    match (e, done) {
        (Expr::Define { lhs, rhs, global }, Expr::Define { rhs: b, .. }) => {
            Expr::Define { lhs: lhs.clone(), rhs: both(rhs, b), global: *global }
        }
        (Expr::Eval { expr, unit }, Expr::Eval { expr: b, .. }) => {
            Expr::Eval { expr: both(expr, b), unit: unit.clone() }
        }
        (Expr::SymEval { expr, command, .. }, Expr::SymEval { expr: b, result, .. }) => {
            Expr::SymEval { expr: both(expr, b), command: command.clone(), result: result.clone() }
        }
        _ => e.clone(),
    }
}

fn has(r: &Region) -> bool {
    match &r.content {
        Content::Math(m) => special(&m.expr),
        Content::Text(t) => t.formulas.iter().any(has),
        Content::Plot(p) => [&p.x, &p.y].into_iter().any(|a| {
            let names = a.names.iter().flat_map(|n| [&n.expr, &n.unit]);
            let markers = a.markers.iter().filter_map(|m| m.expr.as_ref());
            names.chain(&a.start).chain(&a.second).chain(&a.end).chain(markers).any(special)
        }),
        _ => false,
    }
}

fn change(r: &mut Region) {
    match &mut r.content {
        Content::Math(m) => usual_in(&mut m.expr),
        Content::Text(t) => t.formulas.iter_mut().for_each(change),
        Content::Plot(p) => {
            for a in [&mut p.x, &mut p.y] {
                a.names.iter_mut().flat_map(|n| [&mut n.expr, &mut n.unit]).for_each(usual_in);
                let ends = [&mut a.start, &mut a.second, &mut a.end].into_iter().flatten();
                ends.for_each(usual_in);
                a.markers.iter_mut().filter_map(|m| m.expr.as_mut()).for_each(usual_in);
            }
        }
        _ => {}
    }
}

fn special(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::InlineDiv | Op::Norm, .. } => true,
        Expr::Apply { args, .. } => args.iter().any(special),
        Expr::Parens(a) => special(a),
        Expr::Call { func, args } => special(func) || args.iter().any(special),
        Expr::Define { lhs, rhs, .. } => special(lhs) || special(rhs),
        Expr::Eval { expr, unit } => special(expr) || unit.as_deref().is_some_and(special),
        Expr::SymEval { expr, command, .. } => {
            special(expr) || command.as_deref().is_some_and(special)
        }
        Expr::Sequence(all) | Expr::Stack(all) | Expr::Matrix { items: all, .. } => {
            all.iter().any(special)
        }
        Expr::Real(_) | Expr::Str(_) | Expr::Id { .. } | Expr::Placeholder | Expr::Raw(_) => false,
    }
}

fn usual_in(e: &mut Expr) {
    match e {
        Expr::Apply { op, args } => {
            match op {
                Op::InlineDiv => *op = Op::Div,
                Op::Norm => *op = Op::Abs,
                _ => {}
            }
            args.iter_mut().for_each(usual_in);
        }
        Expr::Parens(a) => usual_in(a),
        Expr::Call { func, args } => {
            usual_in(func);
            args.iter_mut().for_each(usual_in);
        }
        Expr::Define { lhs, rhs, .. } => {
            usual_in(lhs);
            usual_in(rhs);
        }
        Expr::Eval { expr, unit } => {
            usual_in(expr);
            unit.iter_mut().for_each(|u| usual_in(u));
        }
        Expr::SymEval { expr, command, result } => {
            usual_in(expr);
            command.iter_mut().for_each(|c| usual_in(c));
            result.iter_mut().for_each(|r| usual_in(r));
        }
        Expr::Sequence(all) | Expr::Stack(all) | Expr::Matrix { items: all, .. } => {
            all.iter_mut().for_each(usual_in);
        }
        Expr::Real(_) | Expr::Str(_) | Expr::Id { .. } | Expr::Placeholder | Expr::Raw(_) => {}
    }
}
