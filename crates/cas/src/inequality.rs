//! Inequalities: `solve, x` of `x² < 4` is `−2 < x < 2`, and in a system they choose among the solutions,
//! as recorded from Mathcad (recordings, solve.txt).

use crate::roots::real;
use crate::simplest::put_in;
use crate::system::mentions;
use crate::{DIGITS, Fricas, Names, Task, input, plain};
use hypatia_model::{Expr, Ident, Label, Op};

/// Where the inequalities hold: from one point to another; the flag is whether the point belongs to it.
#[derive(Debug, Clone, PartialEq)]
struct Interval {
    from: Option<(Expr, bool)>,
    to: Option<(Expr, bool)>,
}

/// A point at which one of the inequalities may change.
struct Point {
    at: f64,
    expr: Expr,
    /// The inequalities with equal sides there.
    equal: Vec<usize>,
}

pub(crate) fn is_inequality(e: &Expr) -> bool {
    matches!(
        e,
        Expr::Apply { op: Op::Less | Op::LessOrEqual | Op::Greater | Op::GreaterOrEqual, args }
            if args.len() == 2
    )
}

/// An inequality, or what `solve` makes of one: `x < 1 ∨ x > 2`, `x ∈ ℝ`.
pub(crate) fn is_solution(e: &Expr) -> bool {
    is_inequality(e)
        || match e {
            Expr::Apply { op: Op::Or, args } => args.iter().all(is_solution),
            Expr::Apply { op, .. } => *op == Op::ElementOf,
            _ => false,
        }
}

/// `x > 0` from an `assume` line.
pub(crate) fn condition(name: Ident, op: Op, limit: Expr) -> Expr {
    Expr::apply(op, [Expr::Id { name, label: None, contextual: false }, limit])
}

fn sides(e: &Expr) -> Option<(Op, &Expr, &Expr)> {
    match e {
        Expr::Apply { op, args } if is_inequality(e) => Some((*op, &args[0], &args[1])),
        _ => None,
    }
}

fn compare(op: Op, a: f64, b: f64) -> bool {
    match op {
        Op::Less => a < b,
        Op::LessOrEqual => a <= b,
        Op::Greater => a > b,
        _ => a >= b,
    }
}

fn id(v: &Ident) -> Expr {
    Expr::Id { name: v.clone(), label: None, contextual: false }
}

/// Whether `e` holds with `x` for `v`; not if a side is no real number there.
fn holds(e: &Expr, v: &Ident, x: f64) -> bool {
    let Some((op, a, b)) = sides(e) else { return false };
    let size = Expr::Real(format!("{:?}", x.abs()));
    let x = if x < 0.0 { Expr::Parens(Box::new(Expr::apply(Op::Neg, [size]))) } else { size };
    let pair = [(id(v), x)];
    match (real(&put_in(a, &pair)), real(&put_in(b, &pair))) {
        (Some(a), Some(b)) => compare(op, a, b),
        _ => false,
    }
}

/// Functions that come back to the same value: not every solution would be found.
fn periodic(e: &Expr) -> bool {
    match e {
        Expr::Call { func, args } => {
            matches!(func.as_ref(), Expr::Id { name, .. } if matches!(name.base.as_str(), "sin" | "cos" | "tan"))
                || args.iter().any(periodic)
        }
        Expr::Apply { args, .. } => args.iter().any(periodic),
        Expr::Parens(a) => periodic(a),
        _ => false,
    }
}

const CANNOT: &str = "solve: Diese Ungleichung geht hier nicht.";
const NONE: &str = "Keine Lösung gefunden.";

impl Fricas {
    /// The solutions of all `rels` together for `v`, written as inequalities.
    pub(crate) fn inequalities(&mut self, rels: &[Expr], v: &Ident) -> Result<Expr, String> {
        if let [one] = rels
            && let Some(e) = self.with_letters(one, v)?
        {
            return Ok(e);
        }
        let found = self.intervals(rels, v)?;
        let x = id(v);
        let mut out: Option<Expr> = None;
        for i in found {
            let less = |with: bool| if with { Op::LessOrEqual } else { Op::Less };
            let greater = |with: bool| if with { Op::GreaterOrEqual } else { Op::Greater };
            let one = match (i.from, i.to) {
                (None, None) => {
                    let reals = Expr::Id {
                        name: Ident::new("ℝ"),
                        label: Some(Label::Constant),
                        contextual: false,
                    };
                    let x = Expr::Id {
                        name: v.clone(),
                        label: Some(Label::Variable),
                        contextual: false,
                    };
                    Expr::apply(Op::ElementOf, [x, reals])
                }
                (Some((a, w)), None) => Expr::apply(greater(w), [x.clone(), a]),
                (None, Some((b, w))) => Expr::apply(less(w), [x.clone(), b]),
                (Some((a, _)), Some((b, _))) if a == b => Expr::apply(Op::Equal, [x.clone(), a]),
                (Some((a, w)), Some((b, u))) => {
                    Expr::apply(less(u), [Expr::apply(less(w), [a, x.clone()]), b])
                }
            };
            out = Some(match out {
                Some(o) => Expr::apply(Op::Or, [o, one]),
                None => one,
            });
        }
        out.ok_or_else(|| NONE.to_owned())
    }

    /// Another keyword than `solve` for an inequality or a solution: it works on both sides. What always
    /// holds is 1, except for `float`.
    pub(crate) fn each_side(&mut self, e: &Expr, task: &Task) -> Result<Expr, String> {
        let float = matches!(task, Task::Float(_));
        match e {
            Expr::Apply { op: Op::ElementOf, .. } => {
                Ok(if float { e.clone() } else { Expr::real("1") })
            }
            Expr::Apply { op, args } if is_solution(e) => {
                let mut names = Names::default();
                if !float && is_inequality(e) && !args.iter().any(is_inequality) {
                    let _ = args.iter().try_for_each(|a| names.translate(a).map(drop));
                    if let Some(v) = names.single_unknown()
                        && let Ok(Expr::Apply { op: Op::ElementOf, .. }) =
                            self.inequalities(std::slice::from_ref(e), &v)
                    {
                        return Ok(Expr::real("1"));
                    }
                }
                let mut new = vec![];
                for a in args {
                    new.push(match a {
                        a if is_solution(a) => self.each_side(a, task)?,
                        Expr::Id { .. } => a.clone(),
                        a => self.evaluate(a, task)?,
                    });
                }
                Ok(Expr::apply(*op, new))
            }
            e => self.evaluate(e, task),
        }
    }

    /// `x + a > 1`: with other letters only where `v` has a number in front.
    fn with_letters(&mut self, e: &Expr, v: &Ident) -> Result<Option<Expr>, String> {
        let Some((op, a, b)) = sides(e) else { return Ok(None) };
        let mut names = Names::default();
        let _ = (names.translate(a)?, names.translate(b)?);
        names.name(v);
        if !names.several() {
            return Ok(None);
        }
        let of = |e: &Expr| plain::polynomial_with(e, true);
        let all = of(a).zip(of(b)).and_then(|(a, b)| plain::add(&a, &b, -1)).ok_or(CANNOT)?;
        let x = of(&id(v)).and_then(|s| s.keys().next().cloned()).ok_or(CANNOT)?;
        let letter = x.keys().next().ok_or(CANNOT)?;
        if all.keys().any(|f| *f != x && f.contains_key(letter)) {
            return Err(CANNOT.into());
        }
        let mut rest = all.clone();
        let by = rest.remove(&x).ok_or(CANNOT)?;
        let by = plain::rat(-by.1, by.0).ok_or(CANNOT)?;
        let value = plain::times(&rest, &plain::Factors::new(), by).ok_or(CANNOT)?;
        let value = self.evaluate(&plain::show(&value).ok_or(CANNOT)?, &Task::Simplify)?;
        // Divided by a negative number it turns round.
        let op = match (op, by.0 > 0) {
            (Op::Less, true) => Op::Greater,
            (Op::LessOrEqual, true) => Op::GreaterOrEqual,
            (Op::Greater, true) => Op::Less,
            (Op::GreaterOrEqual, true) => Op::LessOrEqual,
            (op, _) => op,
        };
        Ok(Some(Expr::apply(op, [id(v), value])))
    }

    fn intervals(&mut self, rels: &[Expr], v: &Ident) -> Result<Vec<Interval>, String> {
        let decimal = self.decimals || rels.iter().any(input::has_decimal);
        let mut points: Vec<Point> = vec![];
        let mut poles: Vec<f64> = vec![];
        for (i, e) in rels.iter().enumerate() {
            let (_, a, b) = sides(e).ok_or(CANNOT)?;
            if periodic(e) {
                return Err(CANNOT.into());
            }
            let mut names = Names::default();
            let text = format!("({}) - ({})", names.translate(a)?, names.translate(b)?);
            let vn = names.name(v);
            if names.several() {
                return Err(CANNOT.into());
            }
            let below = self.ask(&format!("denom(({text})::Expression(Integer))"), &names)?;
            if mentions(&below, v) {
                let below = names.translate(&below)?;
                poles.extend(self.real_zeros(&below, &vn, &names)?.iter().map(|(x, _)| *x));
            }
            for (at, expr) in self.real_zeros(&text, &vn, &names)? {
                if poles.iter().any(|p| (p - at).abs() < 1e-12) {
                    continue;
                }
                match points.iter_mut().find(|p| (p.at - at).abs() <= 1e-12 * at.abs().max(1.0)) {
                    Some(p) => p.equal.push(i),
                    None => points.push(Point { at, expr, equal: vec![i] }),
                }
            }
        }
        for at in poles {
            if !points.iter().any(|p| (p.at - at).abs() < 1e-12) {
                let expr = if at == at.round() {
                    let size = Expr::real(format!("{}", at.abs()));
                    if at < 0.0 { Expr::apply(Op::Neg, [size]) } else { size }
                } else {
                    return Err(CANNOT.into());
                };
                points.push(Point { at, expr, equal: vec![] });
            }
        }
        points.sort_by(|a, b| a.at.total_cmp(&b.at));
        if decimal {
            for p in &mut points {
                p.expr = self.decimal(&p.expr, &mut Names::default(), DIGITS)?;
            }
        }
        let inside = |x: f64| rels.iter().all(|e| holds(e, v, x));
        let on = |p: &Point| {
            !p.equal.is_empty()
                && rels.iter().enumerate().all(|(i, e)| match sides(e) {
                    Some((op, ..)) if p.equal.contains(&i) => {
                        matches!(op, Op::LessOrEqual | Op::GreaterOrEqual)
                    }
                    _ => holds(e, v, p.at),
                })
        };
        let mut out: Vec<Interval> = vec![];
        let mut open: Option<Interval> = None;
        for (i, p) in points.iter().enumerate() {
            let before = if i == 0 { p.at - 1.0 } else { f64::midpoint(points[i - 1].at, p.at) };
            if i == 0 && inside(before) {
                open = Some(Interval { from: None, to: None });
            }
            let after = points.get(i + 1).map_or(p.at + 1.0, |q| f64::midpoint(p.at, q.at));
            let (on, after) = (on(p), inside(after));
            match open.take() {
                Some(one) if on && after => open = Some(one),
                Some(mut one) => {
                    one.to = Some((p.expr.clone(), on));
                    out.push(one);
                    if after {
                        open = Some(Interval { from: Some((p.expr.clone(), false)), to: None });
                    }
                }
                None if after => {
                    open = Some(Interval { from: Some((p.expr.clone(), on)), to: None });
                }
                None if on => {
                    let end = Some((p.expr.clone(), true));
                    out.push(Interval { from: end.clone(), to: end });
                }
                None => {}
            }
        }
        if points.is_empty() && inside(0.5) {
            open = Some(Interval { from: None, to: None });
        }
        out.extend(open);
        Ok(out)
    }

    /// The real solutions of `text = 0`.
    fn real_zeros(
        &mut self,
        text: &str,
        v: &str,
        names: &Names,
    ) -> Result<Vec<(f64, Expr)>, String> {
        let all = match self.solve(text, v, names) {
            Ok((Expr::Sequence(all), _)) => all,
            Ok((one, _)) => vec![one],
            Err(e) if e == NONE => vec![],
            Err(e) => return Err(e),
        };
        Ok(all.into_iter().filter_map(|e| Some((real(&e)?, e))).collect())
    }

    /// Equations and inequalities together.
    pub(crate) fn system_with_inequalities(
        &mut self,
        all: &[Expr],
        vars: &[Ident],
    ) -> Result<Expr, String> {
        let (rels, eqs): (Vec<Expr>, Vec<Expr>) = all.iter().cloned().partition(is_inequality);
        let row = |values: Vec<Expr>| match values.as_slice() {
            [one] => one.clone(),
            _ => Expr::Matrix { rows: 1, cols: values.len(), items: values },
        };
        if eqs.is_empty() {
            let mut values = vec![];
            for v in vars {
                let own: Vec<Expr> = rels.iter().filter(|e| mentions(e, v)).cloned().collect();
                if own.is_empty()
                    || own.iter().any(|e| vars.iter().any(|w| w != v && mentions(e, w)))
                {
                    return Err(CANNOT.into());
                }
                values.push(self.inequalities(&own, v)?);
            }
            return Ok(row(values));
        }
        let of = |rows: usize, items: Vec<Expr>| Expr::Matrix { rows, cols: 1, items };
        if let Some((free, others)) = vars.split_last().filter(|(_, o)| o.len() == eqs.len()) {
            // One name is free: a value for the last one that suits the inequalities.
            let solved = self.solve_all(&of(eqs.len(), eqs), others)?;
            for values in rows_of(solved, others.len()) {
                let pairs: Vec<(Expr, Expr)> = others.iter().map(id).zip(values.clone()).collect();
                let left: Vec<Expr> = rels.iter().map(|e| put_in(e, &pairs)).collect();
                let Some(chosen) = self.intervals(&left, free)?.into_iter().next() else {
                    continue;
                };
                let one = || Expr::real("1");
                let e = match (chosen.from, chosen.to) {
                    (Some((a, _)), Some((b, _))) => {
                        let sum = Expr::Parens(Box::new(Expr::apply(Op::Plus, [a, b])));
                        Expr::apply(Op::Div, [sum, Expr::real("2")])
                    }
                    (Some((a, _)), None) => Expr::apply(Op::Plus, [a, one()]),
                    (None, Some((b, _))) => Expr::apply(Op::Minus, [b, one()]),
                    (None, None) => Expr::real("0"),
                };
                let value = self.evaluate(&e, &Task::Simplify)?;
                let pair = [(id(free), Expr::Parens(Box::new(value.clone())))];
                let mut out = vec![];
                for x in values {
                    let x = self.evaluate(&put_in(&x, &pair), &Task::Simplify)?;
                    out.push(crate::minus_in_front(x));
                }
                out.push(crate::minus_in_front(value));
                return Ok(row(out));
            }
            return Err(NONE.into());
        }
        let solved = self.solve_all(&of(eqs.len(), eqs), vars)?;
        let suits = |values: &Vec<Expr>| {
            let pairs: Vec<(Expr, Expr)> =
                vars.iter().map(id).zip(values.iter().cloned()).collect();
            rels.iter().all(|e| {
                let Some((op, a, b)) = sides(e) else { return false };
                match (real(&put_in(a, &pairs)), real(&put_in(b, &pairs))) {
                    (Some(a), Some(b)) => {
                        let same = (a - b).abs() <= 1e-12 * a.abs().max(b.abs());
                        if same {
                            matches!(op, Op::LessOrEqual | Op::GreaterOrEqual)
                        } else {
                            compare(op, a, b)
                        }
                    }
                    _ => false,
                }
            })
        };
        let kept: Vec<Vec<Expr>> = rows_of(solved, vars.len()).into_iter().filter(suits).collect();
        match (kept.as_slice(), vars) {
            ([], _) => Err(NONE.into()),
            ([one], [_]) => Ok(one[0].clone()),
            (many, _) => {
                let items = (0..vars.len()).flat_map(|c| many.iter().map(move |r| r[c].clone()));
                Ok(Expr::Matrix { rows: many.len(), cols: vars.len(), items: items.collect() })
            }
        }
    }
}

/// The rows of what `solve_all` gives.
fn rows_of(e: Expr, cols: usize) -> Vec<Vec<Expr>> {
    match e {
        Expr::Matrix { rows, items, .. } => {
            (0..rows).map(|r| (0..cols).map(|c| items[c * rows + r].clone()).collect()).collect()
        }
        Expr::Sequence(all) => all.into_iter().map(|e| vec![e]).collect(),
        one => vec![vec![one]],
    }
}
