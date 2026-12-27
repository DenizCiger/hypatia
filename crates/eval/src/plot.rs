//! Points of the traces of an x-y plot, and the scale of its axes. The rules are recorded from
//! Mathcad (recordings, sets 15 and 16).
use crate::expr::{Scope, eval};
use crate::locate::{Path, check};
use crate::{Error, Value};
use hypatia_model::{
    Axis, AxisName, AxisScale, Expr, Ident, Label, Op, Plot, PlotSlot, TraceData, TraceKind,
};

/// The least "Anzahl der Punkte" Mathcad takes, whatever the file says; a trace over limits has one
/// point less.
const LEAST_POINTS: u32 = 100;
/// Without limits a free variable runs over this, and an axis without data shows it.
const DEFAULT: (f64, f64) = (-10.0, 10.0);
/// What Mathcad calculates with for `∞`.
const INFINITY: f64 = 1e307;
/// How far from a sample the slope of the curve is looked at, as a part of the way to the next.
const SLOPE_STEP: f64 = 1e-3;

/// What calculating a plot gave.
#[derive(Debug, Clone, PartialEq)]
pub struct PlotOutcome {
    pub traces: Vec<Result<TraceData, Error>>,
    pub x_scale: AxisScale,
    pub y_scale: AxisScale,
    pub x_limits: Limits,
    pub y_limits: Limits,
    /// The values of the markers of both axes; `None` if there is none.
    pub x_markers: Vec<Option<f64>>,
    pub y_markers: Vec<Option<f64>>,
    /// The names and empty places in the fields that make a curve impossible.
    pub at: Vec<(PlotSlot, Path)>,
    /// The plot as a whole could not be calculated.
    pub failed: bool,
}

/// The typed limits of an axis as numbers, and whether they are wrong: no real number, or the
/// lower one not below the upper one. The axis then shows them as typed, marked.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Limits {
    pub start: Option<f64>,
    /// The second mark, which sets the step.
    pub second: Option<f64>,
    pub end: Option<f64>,
    pub bad_start: bool,
    pub bad_second: bool,
    pub bad_end: bool,
}

impl Limits {
    fn of(a: &Axis, scope: &Scope) -> Self {
        let value = |e: &Option<Expr>| e.as_ref().map(|e| limit(e, scope));
        let (start, second, end) = (value(&a.start), value(&a.second), value(&a.end));
        Self {
            start: start.flatten(),
            second: second.flatten(),
            end: end.flatten(),
            bad_start: start == Some(None),
            bad_second: second == Some(None),
            bad_end: end == Some(None),
        }
    }

    /// The scale for data between `data`. Notes limits that contradict each other or the data.
    fn scale(&mut self, data: Option<(f64, f64)>, horizontal: bool, log: bool) -> AxisScale {
        let (default, auto) = if log {
            (AxisScale::DEFAULT_LOG, AxisScale::logarithmic as fn(f64, f64) -> AxisScale)
        } else {
            (AxisScale::DEFAULT, AxisScale::auto as fn(f64, f64) -> AxisScale)
        };
        // Recorded like this: a wrong upper limit gives up the whole scale, unless the horizontal
        // axis has a lower one; a wrong lower limit is as good as none.
        if self.bad_end && !(horizontal && self.start.is_some()) {
            return default;
        }
        let (lo, hi) = data.unwrap_or(if log { (1.0, 10.0) } else { DEFAULT });
        let (lo, hi) = (self.start.unwrap_or(lo), self.end.unwrap_or(hi));
        let both = self.start.is_some() && self.end.is_some();
        if lo > hi || (lo == hi && both) {
            self.bad_start |= self.start.is_some();
            self.bad_end |= self.end.is_some();
        }
        if lo > hi {
            return default;
        }
        if log {
            self.bad_end |= self.end.is_some_and(|v| v <= 0.0);
            // (a typed second mark does nothing there)
            return auto(lo, hi);
        }
        let stepped = self.second.and_then(|m| AxisScale::stepped(lo, hi, m));
        self.bad_second |= self.second.is_some() && stepped.is_none();
        stepped.unwrap_or_else(|| auto(lo, hi))
    }
}

fn limit(e: &Expr, scope: &Scope) -> Option<f64> {
    match e {
        Expr::Id { name, .. } if name.is_infinity() => Some(INFINITY),
        Expr::Parens(a) => limit(a, scope),
        Expr::Apply { op: Op::Neg | Op::Minus, args } if args.len() == 1 => {
            limit(&args[0], scope).map(|v| -v)
        }
        _ => eval(e, scope, 0).ok()?.real().ok(),
    }
}

/// The names an expression takes its values from. Not among them: names of functions, vectors with
/// an index, and the variables of integrals, sums and limits. With `formula`, for the ranges a formula
/// runs through, also not the limits of sums and names that are a whole place of a matrix.
pub(crate) fn names(e: &Expr, bound: &mut Vec<Ident>, out: &mut Vec<Ident>, formula: bool) {
    let mut within = |vars: &[&Expr], inside: &[&Expr], outside: &[&Expr]| {
        outside.iter().for_each(|a| names(a, bound, out, formula));
        let before = bound.len();
        bound.extend(vars.iter().filter_map(|v| match v {
            Expr::Id { name, .. } => Some(name.clone()),
            _ => None,
        }));
        inside.iter().for_each(|a| names(a, bound, out, formula));
        bound.truncate(before);
    };
    match e {
        Expr::Id { name, .. } => {
            if !bound.contains(name) && !out.contains(name) && !name.is_infinity() {
                out.push(name.clone());
            }
        }
        Expr::Apply { op: Op::Integral, args } if args.len() == 4 => {
            within(&[&args[3]], &[&args[2]], &[&args[0], &args[1]]);
        }
        Expr::Apply { op: Op::Summation | Op::Product, args } if args.len() == 3 => {
            match &args[0] {
                Expr::Apply { op: Op::Equal, args: from } if formula && from.len() == 2 => {
                    within(&[&from[0]], &[&args[2]], &[]);
                }
                var if formula => within(&[var], &[&args[2]], &[]),
                Expr::Apply { op: Op::Equal, args: from } if from.len() == 2 => {
                    within(&[&from[0]], &[&args[2]], &[&from[1], &args[1]]);
                }
                var => within(&[var], &[&args[2]], &[&args[1]]),
            }
        }
        Expr::Apply { op: Op::Limit(_), args } if args.len() == 3 => {
            within(&[&args[0]], &[&args[2]], &[&args[1]]);
        }
        Expr::Parens(a) | Expr::Eval { expr: a, .. } => names(a, bound, out, formula),
        Expr::Matrix { items, .. } if formula => items
            .iter()
            .filter(|a| !matches!(a, Expr::Id { .. }))
            .for_each(|a| names(a, bound, out, formula)),
        Expr::Apply { args, .. }
        | Expr::Call { args, .. }
        | Expr::Sequence(args)
        | Expr::Matrix { items: args, .. } => {
            args.iter().for_each(|a| names(a, bound, out, formula))
        }
        _ => {}
    }
}

/// The value of one expression at one place; NaN where it has no real one.
fn value(e: &Expr, scope: &Scope) -> Result<f64, Error> {
    match eval(e, scope, 0) {
        Ok(Value::Real(v)) if v.is_finite() => Ok(v),
        Ok(Value::Real(_) | Value::Complex(_)) => Ok(f64::NAN),
        Ok(_) => Err(Error::NotANumber),
        Err(
            e @ (Error::Undefined(_)
            | Error::Placeholder
            | Error::NotAFunction(_)
            | Error::ArgCount { .. }
            | Error::Dimension
            | Error::TooDeep
            | Error::Unsupported(_)),
        ) => Err(e),
        Err(_) => Ok(f64::NAN),
    }
}

/// Whether the curve through the samples `v` jumps over a pole between `i - 1` and `i`: its sign
/// changes, while the two steps before and after go the other way, and so does the curve `f` itself
/// right beside both samples.
fn pole(v: &[f64], i: usize, f: impl Fn(f64) -> f64, (a, b): (f64, f64)) -> bool {
    if i < 3 || i + 2 >= v.len() || v[i - 1] * v[i] >= 0.0 {
        return false;
    }
    let jump = v[i] - v[i - 1];
    let against = |step: f64| step * jump < 0.0;
    let d = (b - a) * SLOPE_STEP;
    [i - 2, i - 1, i + 1, i + 2].iter().all(|j| against(v[*j] - v[*j - 1]))
        && against(f(a + d) - v[i - 1])
        && against(v[i] - f(b - d))
}

/// What one trace draws: its expressions, and what their values are divided by.
struct Curve<'a> {
    x: &'a Expr,
    y: &'a Expr,
    units: (f64, f64),
}

/// The value of a unit field: a number of its own, without the variable of the curve. Names typed
/// there are units, which Hypatia does not have.
fn unit(e: &Expr, scope: &Scope) -> Result<f64, Error> {
    fn name(e: &Expr) -> Option<&Ident> {
        match e {
            Expr::Id { name, label: Some(Label::Unit), .. } => Some(name),
            Expr::Parens(a) => name(a),
            Expr::Apply { args, .. }
            | Expr::Call { args, .. }
            | Expr::Sequence(args)
            | Expr::Matrix { items: args, .. } => args.iter().find_map(name),
            _ => None,
        }
    }
    if *e == Expr::Placeholder {
        return Ok(1.0);
    }
    if let Some(n) = name(e) {
        return Err(Error::Undefined(n.clone()));
    }
    match eval(e, scope, 0)?.real()? {
        0.0 => Err(Error::DivisionByZero),
        v => Ok(v),
    }
}

/// One point per value of the variable `var`; a pole between two of them gets an empty one.
fn run(t: &Curve, var: &Ident, at: &[f64], scope: &Scope) -> Result<(Vec<f64>, Vec<f64>), Error> {
    let mut local = scope.clone();
    let mut all = |e: &Expr| {
        let mut one = |v: &f64| {
            local.insert(var.clone(), Value::Real(*v));
            value(e, &local)
        };
        at.iter().map(&mut one).collect::<Result<Vec<_>, _>>()
    };
    let (x, y) = (all(t.x)?, all(t.y)?);
    let single = |e: &Expr, v: f64| {
        let mut local = scope.clone();
        local.insert(var.clone(), Value::Real(v));
        value(e, &local).unwrap_or(f64::NAN)
    };
    let (mut px, mut py) = (Vec::with_capacity(at.len()), Vec::with_capacity(at.len()));
    for i in 0..at.len() {
        if i > 0 {
            let way = (at[i - 1], at[i]);
            if pole(&y, i, |v| single(t.y, v), way) || pole(&x, i, |v| single(t.x, v), way) {
                px.push(f64::NAN);
                py.push(f64::NAN);
            }
        }
        px.push(x[i]);
        py.push(y[i]);
    }
    Ok((px, py))
}

/// Vectors, entry by entry, or two plain numbers.
fn vectors(t: &Curve, used: &[Ident], scope: &Scope) -> Result<(Vec<f64>, Vec<f64>), Error> {
    let columns: Vec<_> = used
        .iter()
        .filter_map(|n| match scope.get(n) {
            Some(Value::Matrix(m)) => Some((n, m.data.as_slice())),
            _ => None,
        })
        .collect();
    let mut local = scope.clone();
    let (mut x, mut y) = (vec![], vec![]);
    for i in 0..columns.iter().map(|(_, d)| d.len()).min().unwrap_or(1) {
        for (n, d) in &columns {
            local.insert((*n).clone(), Value::Real(d[i]));
        }
        x.push(value(t.x, &local)?);
        y.push(value(t.y, &local)?);
    }
    Ok((x, y))
}

const ONLY_NAN: Error = Error::Plot("Die Spur hat nirgends einen reellen Wert.");
const REVERSED: Error = Error::Plot("x-Achse: Die untere Grenze ist zu groß.");

fn trace(
    (x, y): (&AxisName, &AxisName),
    (lo, hi): (f64, f64),
    points: u32,
    scope: &Scope,
) -> Result<TraceData, Error> {
    // Both fields still empty: nothing to draw, and nothing wrong either. One alone is missing.
    match (&x.expr, &y.expr) {
        (Expr::Placeholder, Expr::Placeholder) => {
            return Ok(TraceData { kind: TraceKind::Parametric, x: vec![], y: vec![] });
        }
        (Expr::Placeholder, _) | (_, Expr::Placeholder) => return Err(Error::Placeholder),
        _ => {}
    }
    let units = (unit(&x.unit, scope)?, unit(&y.unit, scope)?);
    let t = &Curve { x: &x.expr, y: &y.expr, units };
    let mut used = vec![];
    names(t.x, &mut vec![], &mut used, false);
    names(t.y, &mut vec![], &mut used, false);
    let mut free = used
        .iter()
        .filter(|n| !scope.contains_key(*n))
        .filter(|n| crate::builtins::constant(&n.base).is_none() || n.sub.is_some());
    let mut range = used.iter().filter(|n| matches!(scope.get(*n), Some(Value::Range(_))));
    let (kind, (x, y)) = match (range.next(), range.next(), free.next(), free.next()) {
        (_, _, Some(_), Some(other)) => return Err(Error::Undefined(other.clone())),
        (_, Some(_), _, _) => return Err(Error::TooManyRanges),
        (Some(_), None, Some(_), None) => {
            return Err(Error::Plot("Bereichs- und freie Variable in einer Spur."));
        }
        (Some(var), None, None, _) => match scope.get(var) {
            Some(Value::Range(v)) => (TraceKind::Range, run(t, var, v, scope)?),
            _ => return Err(Error::Undefined(var.clone())),
        },
        (None, _, Some(var), None) => {
            if lo >= hi {
                return Err(REVERSED);
            }
            // The limits are those of the axis, which shows the values divided by the unit.
            let (lo, hi) = (lo * t.units.0, hi * t.units.0);
            let steps = points.max(LEAST_POINTS) as usize - 2;
            let at: Vec<_> = (0..=steps)
                .map(|i| match (hi - lo) * i as f64 {
                    _ if i == steps => hi,
                    way if way.is_finite() => lo + way / steps as f64,
                    _ => lo + (hi - lo) * (i as f64 / steps as f64),
                })
                .collect();
            (TraceKind::Parametric, run(t, var, &at, scope)?)
        }
        (None, _, None, _) => (TraceKind::Vector, vectors(t, &used, scope)?),
    };
    let by = |v: Vec<f64>, unit: f64| -> Vec<f64> {
        if unit == 1.0 { v } else { v.into_iter().map(|v| v / unit).collect() }
    };
    let (x, y) = (by(x, t.units.0), by(y, t.units.1));
    if !x.iter().zip(&y).any(|(x, y)| !x.is_nan() && !y.is_nan()) {
        return Err(ONLY_NAN);
    }
    Ok(TraceData { kind, x, y })
}

fn span(v: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    v.filter(|x| !x.is_nan())
        .fold(None, |a, x| Some(a.map_or((x, x), |(lo, hi): (f64, f64)| (lo.min(x), hi.max(x)))))
}

/// 15 significant digits, as Mathcad hands the limits to the free variable.
fn digits15(v: f64) -> f64 {
    format!("{v:.14e}").parse().unwrap_or(v)
}

/// The first undefined name or empty place in the fields of a curve that has failed. Its one free variable
/// is the first name without a value, that of the horizontal axis if there is one.
fn blame(p: &Plot, i: usize, scope: &Scope) -> Option<(PlotSlot, Path)> {
    let (x, y) = p.names_of(i)?;
    let field = |x_axis: bool, unit: bool| {
        let i = i.min(p.axis(x_axis).names.len().saturating_sub(1));
        match (x_axis, unit) {
            (true, false) => PlotSlot::X(i),
            (true, true) => PlotSlot::XUnit(i),
            (false, false) => PlotSlot::Y(i),
            (false, true) => PlotSlot::YUnit(i),
        }
    };
    let mut used = vec![];
    names(&x.expr, &mut vec![], &mut used, false);
    names(&y.expr, &mut vec![], &mut used, false);
    let free = used.into_iter().find(|n| {
        !scope.contains_key(n) && (n.sub.is_some() || crate::builtins::constant(&n.base).is_none())
    });
    let mut bound: Vec<Ident> = free.into_iter().collect();
    [(&y.expr, field(false, false)), (&x.expr, field(true, false))]
        .into_iter()
        .find_map(|(e, slot)| Some((slot, check(e, scope, &mut bound)?.1)))
        .or_else(|| {
            [(&y.unit, field(false, true)), (&x.unit, field(true, true))]
                .into_iter()
                .filter(|(e, _)| **e != Expr::Placeholder)
                .find_map(|(e, slot)| Some((slot, check(e, scope, &mut vec![])?.1)))
        })
}

/// Calculate all traces with the names as they are at the plot, and choose the scales.
pub fn eval_plot(p: &Plot, scope: &Scope) -> PlotOutcome {
    let mut x_limits = Limits::of(&p.x, scope);
    let mut y_limits = Limits::of(&p.y, scope);
    let run =
        (x_limits.start.map_or(DEFAULT.0, digits15), x_limits.end.map_or(DEFAULT.1, digits15));
    let curves: Vec<_> = (0..p.traces.len()).filter_map(|i| p.names_of(i)).collect();
    let traces: Vec<_> =
        curves.iter().zip(&p.traces).map(|(c, t)| trace(*c, run, t.points, scope)).collect();
    // Limits without any curve between them: the scales stay as they are without limits.
    let fallback: Vec<_> = curves
        .iter()
        .zip(&traces)
        .filter(|(_, r)| (**r == Err(REVERSED) && run.0 > run.1) || **r == Err(ONLY_NAN))
        .filter_map(|(c, _)| trace(*c, DEFAULT, LEAST_POINTS, scope).ok())
        .collect();
    let mut at: Vec<(PlotSlot, Path)> = vec![];
    let mut failed = false;
    for (i, _) in traces.iter().enumerate().filter(|(_, t)| t.is_err()) {
        match blame(p, i, scope) {
            Some(place) if at.contains(&place) => {}
            Some(place) => at.push(place),
            None => failed = true,
        }
    }
    let markers = |a: &Axis| {
        a.markers.iter().map(|m| m.expr.as_ref().map_or(m.value, |e| limit(e, scope))).collect()
    };
    let data = || traces.iter().filter_map(|t| t.as_ref().ok()).chain(&fallback);
    // On a logarithmic axis only what is above zero counts.
    let there = |log: bool| move |v: &f64| !log || *v > 0.0;
    PlotOutcome {
        x_scale: x_limits.scale(
            span(data().flat_map(|d| d.x.iter().copied()).filter(there(p.x.log))),
            true,
            p.x.log,
        ),
        y_scale: y_limits.scale(
            span(data().flat_map(|d| d.y.iter().copied()).filter(there(p.y.log))),
            false,
            p.y.log,
        ),
        x_markers: markers(&p.x),
        y_markers: markers(&p.y),
        traces,
        x_limits,
        y_limits,
        at,
        failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plot(x: Expr, y: Expr) -> Plot {
        Plot::of(x, y)
    }

    fn square() -> Expr {
        Expr::apply(Op::Pow, [Expr::id("x"), Expr::real("2")])
    }

    #[test]
    fn a_range_variable_gives_its_points() {
        let mut scope = Scope::new();
        scope.insert(Ident::new("x"), Value::Range(vec![-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0]));
        let o = eval_plot(&plot(Expr::id("x"), square()), &scope);
        let d = o.traces[0].as_ref().unwrap();
        assert_eq!(d.kind, TraceKind::Range);
        assert_eq!(d.y, [9.0, 4.0, 1.0, 0.0, 1.0, 4.0, 9.0]);
        assert_eq!((o.x_scale.lo, o.x_scale.hi, o.x_scale.marks()), (-3.0, 3.0, 11));
        assert_eq!((o.y_scale.lo, o.y_scale.hi), (0.0, 9.0));
    }

    #[test]
    fn a_free_variable_runs_over_the_limits() {
        let mut p = plot(Expr::id("x"), square());
        p.x.end = Some(Expr::real("5"));
        let o = eval_plot(&p, &Scope::new());
        let d = o.traces[0].as_ref().unwrap();
        assert_eq!(d.kind, TraceKind::Parametric);
        assert_eq!(d.x.len(), 499);
        assert_eq!((d.x[0], d.x[498], d.y[0]), (-10.0, 5.0, 100.0));
        assert_eq!((o.x_scale.lo, o.x_scale.hi), (-10.5, 6.0));
    }

    #[test]
    fn an_empty_field_is_no_error() {
        let o = eval_plot(&plot(Expr::Placeholder, Expr::Placeholder), &Scope::new());
        assert_eq!(o.traces[0].as_ref().unwrap().x.len(), 0);
        assert_eq!((o.y_scale.lo, o.y_scale.hi, o.y_scale.marks()), (-10.0, 10.0, 11));
    }

    #[test]
    fn one_empty_field_is_missing() {
        for (x, y, slot) in [("x", "", PlotSlot::Y(0)), ("", "x", PlotSlot::X(0))] {
            let e = |s: &str| if s.is_empty() { Expr::Placeholder } else { Expr::id(s) };
            let o = eval_plot(&plot(e(x), e(y)), &Scope::new());
            assert_eq!(o.traces[0], Err(Error::Placeholder));
            assert_eq!((o.at, o.failed), (vec![(slot, vec![])], false));
        }
    }

    #[test]
    fn nothing_to_plot_is_an_error() {
        let o = eval_plot(&plot(Expr::id("x"), Expr::id("nope")), &Scope::new());
        assert!(o.traces[0].is_err());
    }

    fn div(a: Expr, b: Expr) -> Expr {
        Expr::apply(Op::Div, [a, b])
    }

    fn call(f: &str, a: Expr) -> Expr {
        Expr::call(Expr::id(f), [a])
    }

    fn free(x: Expr, y: Expr) -> TraceData {
        let o = eval_plot(&plot(x, y), &Scope::new());
        o.traces[0].clone().unwrap()
    }

    fn column(v: &[f64]) -> Value {
        Value::Matrix(crate::Matrix::new(v.len(), 1, v.to_vec()))
    }

    fn gaps(v: &[f64]) -> Vec<usize> {
        (0..v.len()).filter(|i| v[*i].is_nan()).collect()
    }

    // The numbers of all tests from here on are Mathcad's (recordings, set 15).
    #[test]
    fn a_curve_has_gaps_where_it_is_undefined() {
        let d = free(Expr::id("x"), div(Expr::real("1"), Expr::id("x")));
        assert_eq!((d.x.len(), gaps(&d.x), gaps(&d.y)), (499, vec![], vec![249]));
        let d = free(Expr::id("x"), call("ln", Expr::id("x")));
        assert_eq!(gaps(&d.y), (0..=249).collect::<Vec<_>>());
        assert_eq!(d, d.clone(), "a gap equals itself");
        // Nothing real at all is an error.
        let nine =
            Expr::apply(Op::Minus, [Expr::real("-1"), Expr::apply(Op::Abs, [Expr::id("x")])]);
        let o = eval_plot(&plot(Expr::id("x"), call("ln", nine)), &Scope::new());
        assert_eq!(o.traces[0], Err(ONLY_NAN));
    }

    #[test]
    fn a_pole_between_two_samples_gets_a_gap() {
        let d = free(Expr::id("x"), call("tan", Expr::id("x")));
        assert_eq!((d.x.len(), gaps(&d.x)), (505, vec![54, 133, 212, 292, 371, 450]));
        assert_eq!(gaps(&d.y), gaps(&d.x));
        // Steep, but the curve itself runs through: sin(50x) between two samples, arctan(1000x).
        for (f, k) in [("sin", "50"), ("atan", "1000")] {
            let arg = Expr::apply(Op::Mult, [Expr::real(k), Expr::id("x")]);
            assert_eq!(free(Expr::id("x"), call(f, arg)).x.len(), 499, "{f}");
        }
        // The same for a range variable, and for a pole of the horizontal expression.
        let scope =
            Scope::from([(Ident::new("r"), Value::Range(vec![-3., -2., -1., 0., 1., 2., 3.]))]);
        let u = Expr::apply(Op::Minus, [Expr::id("r"), Expr::real("0.3")]);
        let y = div(Expr::real("1"), Expr::Parens(Box::new(u)));
        for (x, y) in [(Expr::id("r"), y.clone()), (y, Expr::id("r"))] {
            let o = eval_plot(&plot(x, y), &scope);
            assert_eq!(gaps(&o.traces[0].as_ref().unwrap().x), [4]);
        }
    }

    #[test]
    fn the_horizontal_expression_may_be_any() {
        let twice = || Expr::apply(Op::Mult, [Expr::real("2"), Expr::id("x")]);
        // The limits are those of the variable and of the axis.
        let mut p = plot(twice(), square());
        (p.x.start, p.x.end) = (Some(Expr::real("0")), Some(Expr::real("5")));
        let o = eval_plot(&p, &Scope::new());
        let d = o.traces[0].as_ref().unwrap();
        assert_eq!((d.x[498], d.y[498], o.x_scale.hi, o.y_scale.hi), (10.0, 25.0, 5.0, 25.0));
        // `cos` is no variable; a constant leaves the vertical expression its variable.
        let d = free(call("cos", Expr::id("t")), call("sin", Expr::id("t")));
        assert_eq!((d.x[249], d.y[249]), (1.0, 0.0));
        let d = free(Expr::real("5"), Expr::id("x"));
        assert_eq!((d.x[0], d.y[0], d.y[498]), (5.0, -10.0, 10.0));
        // Nor is the variable of an integral.
        let area = Expr::apply(
            Op::Integral,
            [Expr::real("0"), Expr::id("x"), Expr::id("t"), Expr::id("t")],
        );
        assert!((free(Expr::id("x"), area).y[498] - 50.0).abs() < 1e-9);
        // Two different free variables: the second one is not defined.
        let o = eval_plot(&plot(Expr::id("x"), Expr::id("t")), &Scope::new());
        assert_eq!(o.traces[0], Err(Error::Undefined(Ident::new("t"))));
    }

    #[test]
    fn two_range_variables_are_an_error_but_two_vectors_are_not() {
        let go = |ranges: &[&str], y: &str| {
            let value = |n: &str, v: Vec<f64>| {
                if ranges.contains(&n) { Value::Range(v) } else { column(&v) }
            };
            let scope = Scope::from([
                (Ident::new("a"), value("a", vec![1.0, 2.0, 5.0])),
                (Ident::new("b"), value("b", vec![3.0, 7.0, 4.0])),
            ]);
            eval_plot(&plot(Expr::id("a"), Expr::id(y)), &scope).traces[0].clone()
        };
        assert_eq!(go(&["a", "b"], "b"), Err(Error::TooManyRanges));
        assert_eq!(go(&["a"], "b"), Err(Error::NotANumber));
        assert!(matches!(go(&["a"], "x"), Err(Error::Plot(_))));
        let d = go(&[], "b").unwrap();
        assert_eq!((d.kind, d.y), (TraceKind::Vector, vec![3.0, 7.0, 4.0]));
    }

    /// The scales with limits, and which limits are marked as wrong.
    #[test]
    fn limits_are_expressions_and_wrong_ones_are_marked() {
        let scope = Scope::from([(Ident::new("a"), Value::Real(3.0))]);
        let e = |s: &str| match s {
            "" => None,
            "2a" => Some(Expr::apply(Op::Mult, [Expr::real("2"), Expr::id("a")])),
            s if s.parse::<f64>().is_ok() => Some(Expr::real(s)),
            s => Some(Expr::id(s)),
        };
        let go = |x: [&str; 2], y: [&str; 2]| {
            let mut p = plot(Expr::id("x"), square());
            (p.x.start, p.x.end, p.y.start, p.y.end) = (e(x[0]), e(x[1]), e(y[0]), e(y[1]));
            let o = eval_plot(&p, &scope);
            let bad = |l: Limits| (l.bad_start, l.bad_end);
            let s = (o.x_scale.lo, o.x_scale.hi, o.y_scale.lo, o.y_scale.hi);
            (s, bad(o.x_limits), bad(o.y_limits), o.traces[0].is_ok())
        };
        let fine = (false, false);
        assert_eq!(go(["", "a"], ["", ""]), ((-10.5, 3.0, 0.0, 100.0), fine, fine, true));
        assert_eq!(go(["", ""], ["a", "2a"]), ((-10.0, 10.0, 3.0, 6.0), fine, fine, true));
        let (end, both) = ((false, true), (true, true));
        assert_eq!(go(["", "nix"], ["", ""]), ((-10.0, 10.0, 0.0, 100.0), end, fine, true));
        let (scale, x_bad, _, _) = go(["2", "nix"], ["", ""]);
        assert_eq!((scale.0, scale.1, x_bad), (2.0, 10.0, end));
        assert_eq!(go(["", ""], ["5", "nix"]), ((-10.0, 10.0, -10.0, 10.0), fine, end, true));
        assert_eq!(
            go(["", ""], ["nix", "50"]),
            ((-10.0, 10.0, 0.0, 50.0), fine, (true, false), true)
        );
        // The wrong way round: the trace has no variable to run, the scales are as without limits.
        assert_eq!(go(["5", "1"], ["", ""]), ((-10.0, 10.0, 0.0, 100.0), both, fine, false));
        assert_eq!(go(["5", "5"], ["", ""]), ((0.0, 10.0, -10.0, 10.0), both, fine, false));
        assert_eq!(
            go(["12", ""], ["", ""]),
            ((-10.0, 10.0, 0.0, 100.0), (true, false), fine, false)
        );
        // On the vertical axis only the scale suffers.
        assert_eq!(go(["", ""], ["40", "10"]), ((-10.0, 10.0, -10.0, 10.0), fine, both, true));
        assert_eq!(go(["", ""], ["4", "4"]), ((-10.0, 10.0, 0.0, 8.0), fine, both, true));
    }

    // From here on set 16.
    #[test]
    fn units_divide_the_values_and_the_limits_are_those_of_the_axis() {
        let scope = Scope::from([
            (Ident::new("r"), Value::Range(vec![-3., -2., -1., 0., 1., 2., 3., 4.])),
            (Ident::new("a"), Value::Real(3.0)),
        ]);
        let go = |x: Expr, y: Expr, units: [&str; 2], limits: [&str; 2]| {
            let mut p = plot(x, y);
            let e = |s: &str| match s {
                "" => Expr::Placeholder,
                s => s.parse().map_or_else(|_| Expr::id(s), hypatia_model::number),
            };
            (p.x.names[0].unit, p.y.names[0].unit) = (e(units[0]), e(units[1]));
            p.set_slot(hypatia_model::PlotSlot::XStart, e(limits[0]));
            p.set_slot(hypatia_model::PlotSlot::XEnd, e(limits[1]));
            let o = eval_plot(&p, &scope);
            let ends = |v: &[f64]| (v[0], v[v.len() - 1]);
            o.traces[0].clone().map(|d| (ends(&d.x), ends(&d.y), o.x_scale.hi, o.y_scale.hi))
        };
        let x = || Expr::id("x");
        let wide = (-10.0, 10.0);
        assert_eq!(go(x(), x(), ["2", ""], ["", ""]), Ok((wide, (-20.0, 20.0), 10.0, 20.0)));
        assert_eq!(go(x(), square(), ["2", "4"], ["", ""]), Ok((wide, (100., 100.), 10.0, 100.0)));
        let narrow = Ok(((-4.0, 4.0), (-8.0, 8.0), 4.0, 9.0));
        assert_eq!(go(x(), x(), ["2", ""], ["-4", "4"]), narrow);
        assert_eq!(go(x(), x(), ["-2", ""], ["0", "5"]), Ok(((0., 5.), (0., -10.), 5.0, 0.0)));
        assert_eq!(go(x(), x(), ["a", ""], ["", ""]), Ok((wide, (-30.0, 30.0), 10.0, 30.0)));
        let r = || Expr::id("r");
        assert_eq!(go(r(), r(), ["2", "4"], ["", ""]), Ok(((-1.5, 2.), (-0.75, 1.), 2.0, 1.0)));
        assert_eq!(go(x(), x(), ["", "0"], ["", ""]), Err(Error::DivisionByZero));
        assert_eq!(go(x(), x(), ["", "x"], ["", ""]), Err(Error::Undefined(Ident::new("x"))));
        assert!(go(x(), x(), ["", "r"], ["", ""]).is_err());
        // A name typed there is a unit, also if a variable is called like that.
        let mut p = plot(x(), x());
        p.set_slot(hypatia_model::PlotSlot::YUnit(0), Expr::id("a"));
        let o = eval_plot(&p, &scope);
        assert_eq!(o.traces[0], Err(Error::Undefined(Ident::new("a"))));
    }

    #[test]
    fn traces_share_expressions_and_have_variables_of_their_own() {
        let e = |s: &str| if s.is_empty() { Expr::Placeholder } else { Expr::id(s) };
        let go = |xs: &[&str], ys: &[&str]| {
            let mut p = plot(e(xs[0]), e(ys[0]));
            for (on_x, names) in [(true, xs), (false, ys)] {
                for (i, n) in names.iter().enumerate().skip(1) {
                    p.add_name(on_x, i);
                    p.axis_mut(on_x).names[i].expr = e(n);
                }
            }
            let o = eval_plot(&p, &Scope::new());
            o.traces.iter().map(|t| t.as_ref().map(|d| d.x.len()).ok()).collect::<Vec<_>>()
        };
        assert_eq!(go(&["x"], &["x", "x", "x"]), [Some(499); 3]);
        assert_eq!(go(&["x", "y"], &["x", "y", "y"]), [Some(499); 3]);
        assert_eq!(go(&["x", "y"], &["x"]), [Some(499), None]);
        assert_eq!(go(&["x"], &["x", "u"]), [Some(499), None]);
        assert_eq!(go(&["x"], &["x", ""]), [Some(499), None]);
    }

    /// Recorded (set 31).
    #[test]
    fn logarithmic_axes_markers_and_numbers_of_points() {
        let n = |v: f64| Some(hypatia_model::number(v));
        let go = |y: Expr, log: [bool; 2], x: [Option<Expr>; 2]| {
            let mut p = plot(Expr::id("x"), y);
            (p.x.log, p.y.log) = (log[0], log[1]);
            [p.x.start, p.x.end] = x;
            let o = eval_plot(&p, &Scope::new());
            let s = |s: AxisScale| (s.lo, s.hi, s.marks());
            (s(o.x_scale), s(o.y_scale), o.x_limits.bad_end)
        };
        let x = || Expr::id("x");
        let two = Expr::apply(Op::Pow, [Expr::real("2"), x()]);
        let (wide, lin) = ((0.01, 10.0, 4), (-10.0, 10.0, 11));
        assert_eq!(go(two, [false, true], [None, None]), (lin, (0.0001, 10000.0, 9), false));
        assert_eq!(go(square(), [false, true], [None, None]).1, (0.001, 100.0, 6));
        assert_eq!(go(x(), [false, true], [None, None]).1, wide);
        assert_eq!(go(x(), [true, false], [None, None]), (wide, lin, false));
        assert_eq!(go(square(), [false, true], [n(-3.0), n(3.0)]).1, (0.0001, 10.0, 6));
        assert_eq!(go(x(), [true, true], [n(-3.0), n(5.0)]), (wide, (0.001, 10.0, 5), false));
        assert_eq!(go(x(), [true, false], [n(-7.0), n(-2.0)]).0, (1.0, 10.0, 2));
        assert!(go(x(), [true, false], [n(-7.0), n(-2.0)]).2);

        let mut p = plot(x(), x());
        assert_eq!(p.add_marker(true), PlotSlot::XMarker(0));
        assert_eq!(p.add_marker(false), PlotSlot::YMarker(0));
        p.set_slot(PlotSlot::YMarker(0), Expr::apply(Op::Mult, [Expr::real("2"), Expr::id("a")]));
        let scope = Scope::from([(Ident::new("a"), Value::Real(3.0))]);
        let o = eval_plot(&p, &scope);
        assert_eq!((o.x_markers, o.y_markers), (vec![Some(10.0)], vec![Some(6.0)]));
        assert_eq!(eval_plot(&p, &Scope::new()).y_markers, [None]);
        for (points, there) in [(100, 99), (20, 99), (3000, 2999)] {
            p.traces[0].points = points;
            assert_eq!(eval_plot(&p, &scope).traces[0].as_ref().unwrap().x.len(), there);
        }
    }

    #[test]
    fn a_second_mark_starts_from_the_data_as_it_is() {
        let go = |second: &str, end: &str| {
            let mut p = plot(Expr::id("x"), Expr::id("x"));
            let e = |s: &str| s.parse().map_or_else(|_| Expr::id(s), hypatia_model::number);
            p.x.second = Some(e(second));
            p.x.end = (!end.is_empty()).then(|| e(end));
            let o = eval_plot(&p, &Scope::new());
            (o.x_scale.lo, o.x_scale.hi, o.x_scale.marks(), o.x_limits.bad_second)
        };
        assert_eq!(go("-7", ""), (-10.0, 11.0, 8, false));
        assert_eq!(go("-7", "5"), (-10.0, 5.0, 6, false));
        assert_eq!(go("-12", ""), (-10.0, 10.0, 11, true));
        assert_eq!(go("-9.9", ""), (-10.0, 10.0, 11, true));
        assert_eq!(go("nix", ""), (-10.0, 10.0, 11, true));
    }
}
