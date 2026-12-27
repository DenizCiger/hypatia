//! `∫` over a place where the function has no value (recordings, set 30). The difference of
//! an integral at its limits says nothing there: `∫ 1/x²` from −1 to 1 is not −2 but `∞`. Mathcad gives a
//! program with conditions if a name decides about it; here a message says which condition is missing.
//! Everything is worked out with numbers: names are tried with many values that fit the conditions.

use crate::output::function;
use crate::series;
use crate::simplest::has_name;
use crate::system::mentions;
use crate::{Fricas, Task, input};
use hypatia_model::{Expr, Ident, Op};
use std::f64::consts::PI;

pub(crate) type Condition = (Ident, Op, Expr);
type Values = Vec<(Ident, f64)>;

/// What an integral comes to for some values of its names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Outcome {
    /// There is a value.
    Value,
    /// `∞`, or `−∞` if true.
    Endless(bool),
    /// `∞ − ∞`
    Undefined,
}

/// A place without a value, and the sign of the function beside it where the integral has no end.
#[derive(Clone, Copy, Debug)]
struct Pole {
    at: f64,
    left: i8,
    right: i8,
}

/// The value of a formula. `None` if there is something in it that is not known here, NaN outside of the
/// real numbers.
pub(crate) fn number(e: &Expr, values: &Values) -> Option<f64> {
    let go = |e: &Expr| number(e, values);
    Some(match e {
        Expr::Real(s) => s.parse().ok()?,
        Expr::Parens(a) => go(a)?,
        Expr::Id { name, .. } => match values.iter().find(|(n, _)| n == name) {
            Some((_, x)) => *x,
            None if name.sub.is_some() => return None,
            None => match name.base.as_str() {
                "π" => PI,
                "e" => std::f64::consts::E,
                _ => return None,
            },
        },
        Expr::Apply { op, args } => match (op, args.as_slice()) {
            (Op::Plus, [a, b]) => go(a)? + go(b)?,
            (Op::Minus, [a, b]) => go(a)? - go(b)?,
            (Op::Minus | Op::Neg, [a]) => -go(a)?,
            (Op::Mult | Op::Scale, [a, b]) => go(a)? * go(b)?,
            (Op::Div, [a, b]) => go(a)? / go(b)?,
            (Op::Pow, [a, b]) => go(a)?.powf(go(b)?),
            (Op::Sqrt, [a]) => go(a)?.sqrt(),
            (Op::NthRoot, [Expr::Placeholder, a]) => go(a)?.sqrt(),
            (Op::NthRoot, [n, a]) => go(a)?.powf(1.0 / go(n)?),
            (Op::Abs, [a]) => go(a)?.abs(),
            _ => return None,
        },
        Expr::Call { func, args } => {
            let (Expr::Id { name, .. }, [a]) = (func.as_ref(), args.as_slice()) else {
                return None;
            };
            let x = go(a)?;
            match name.base.as_str() {
                _ if name.sub.is_some() => return None,
                "sin" => x.sin(),
                "cos" => x.cos(),
                "tan" => x.tan(),
                "cot" => x.cos() / x.sin(),
                "asin" => x.asin(),
                "acos" => x.acos(),
                "atan" => x.atan(),
                "sinh" => x.sinh(),
                "cosh" => x.cosh(),
                "tanh" => x.tanh(),
                "exp" => x.exp(),
                "ln" => x.ln(),
                "log" => x.log10(),
                "sqrt" => x.sqrt(),
                "abs" => x.abs(),
                _ => return None,
            }
        }
        _ => return None,
    })
}

fn bare(e: &Expr) -> &Expr {
    if let Expr::Parens(a) = e { bare(a) } else { e }
}

/// The formulas whose zeros are places without a value of `e`.
fn below(e: &Expr, v: &Ident, out: &mut Vec<Expr>) {
    match e {
        Expr::Parens(a) => below(a, v, out),
        Expr::Apply { op, args } => {
            match (op, args.as_slice()) {
                (Op::Div, [_, d]) => zeros_of(d, v, out),
                (Op::Pow, [b, k]) if number(k, &vec![]).is_some_and(|k| k < 0.0) => {
                    zeros_of(b, v, out);
                }
                _ => {}
            }
            args.iter().for_each(|a| below(a, v, out));
        }
        Expr::Call { func, args } => {
            if let (Expr::Id { name, .. }, [a]) = (func.as_ref(), args.as_slice()) {
                match name.base.as_str() {
                    "tan" => zeros_of(&Expr::call(function("cos"), [a.clone()]), v, out),
                    "cot" => zeros_of(&Expr::call(function("sin"), [a.clone()]), v, out),
                    _ => {}
                }
            }
            args.iter().for_each(|a| below(a, v, out));
        }
        _ => {}
    }
}

/// `g = 0`, factor by factor.
fn zeros_of(g: &Expr, v: &Ident, out: &mut Vec<Expr>) {
    let g = bare(g);
    if !mentions(g, v) {
        return;
    }
    match g {
        Expr::Apply { op: Op::Mult | Op::Scale, args } => {
            args.iter().for_each(|a| zeros_of(a, v, out));
        }
        Expr::Apply { op: Op::Neg | Op::Sqrt, args } => zeros_of(&args[0], v, out),
        Expr::Apply { op: Op::NthRoot, args } => zeros_of(&args[1], v, out),
        // `1/(1/x)` has none.
        Expr::Apply { op: Op::Div, args } => zeros_of(&args[0], v, out),
        Expr::Apply { op: Op::Pow, args } => match number(&args[1], &vec![]) {
            Some(k) if k <= 0.0 => {}
            _ => zeros_of(&args[0], v, out),
        },
        Expr::Call { func, args } => match (func.as_ref(), args.as_slice()) {
            (Expr::Id { name, .. }, [a]) if name.base == "tan" => {
                out.push(Expr::call(function("sin"), [a.clone()]));
            }
            (Expr::Id { name, .. }, [a]) if name.base == "cot" => {
                out.push(Expr::call(function("cos"), [a.clone()]));
            }
            (Expr::Id { name, .. }, _) if matches!(name.base.as_str(), "exp" | "cosh") => {}
            _ => out.push(g.clone()),
        },
        g if !out.contains(g) => out.push(g.clone()),
        _ => {}
    }
}

/// How fast the sines and cosines in `e` turn, the slowest and the fastest.
fn speeds(e: &Expr, v: &Ident, values: &Values, out: &mut Vec<f64>) {
    let all = |v2: &[Expr], out: &mut Vec<f64>| v2.iter().for_each(|a| speeds(a, v, values, out));
    match e {
        Expr::Parens(a) => speeds(a, v, values, out),
        Expr::Apply { args, .. } => all(args, out),
        Expr::Call { func, args } => {
            if let (Expr::Id { name, .. }, [a]) = (func.as_ref(), args.as_slice())
                && matches!(name.base.as_str(), "sin" | "cos" | "tan" | "cot")
                && mentions(a, v)
            {
                let at = |x: f64| {
                    let mut all = values.clone();
                    all.push((v.clone(), x));
                    number(a, &all)
                };
                if let (Some(x), Some(y)) = (at(1.0), at(2.0)) {
                    out.push((y - x).abs());
                }
            }
            all(args, out);
        }
        _ => {}
    }
}

/// The function to integrate with values for its names.
struct Body<'a> {
    f: &'a Expr,
    v: &'a Ident,
    below: &'a [Expr],
    values: Values,
    edges: bool,
}

impl Body<'_> {
    fn at(&mut self, e: &Expr, x: f64) -> f64 {
        if let Some(last) = self.values.last_mut() {
            last.1 = x;
        }
        number(e, &self.values).unwrap_or(f64::NAN)
    }

    /// The places without a value from `lo` to `hi`, looked for at `places`.
    fn poles(&mut self, places: &[f64]) -> Vec<Pole> {
        let below = self.below;
        let mut found: Vec<f64> = vec![];
        for g in below {
            let all: Vec<f64> = places.iter().map(|x| self.at(g, *x)).collect();
            let size = all.iter().filter(|y| y.is_finite()).fold(0.0f64, |m, y| m.max(y.abs()));
            let tiny = 1e-13 * size.clamp(1e-3, 1e3);
            for i in 0..places.len() {
                let (x, y) = (places[i], all[i]);
                if y.abs() <= tiny {
                    found.push(x);
                    continue;
                }
                let Some((&x2, &y2)) = places.get(i + 1).zip(all.get(i + 1)) else { continue };
                if y * y2 < 0.0 {
                    let (mut a, mut b) = (x, x2);
                    for _ in 0..80 {
                        let m = f64::midpoint(a, b);
                        if (self.at(g, m) < 0.0) == (y < 0.0) { a = m } else { b = m }
                    }
                    found.push(f64::midpoint(a, b));
                    continue;
                }
                // `1 + sin(x)` only touches 0.
                if i > 0 && y.abs() <= all[i - 1].abs() && y.abs() <= y2.abs() {
                    let (mut a, mut b) = (places[i - 1], x2);
                    for _ in 0..100 {
                        let (p, q) = (a + (b - a) * 0.382, a + (b - a) * 0.618);
                        if self.at(g, p).abs() < self.at(g, q).abs() { b = q } else { a = p }
                    }
                    let p = f64::midpoint(a, b);
                    let p = exact(p).map_or(p, |(_, p)| p);
                    if self.at(g, p).abs() <= 1e-12 * size.clamp(1.0, 1e3) {
                        found.push(p);
                    }
                }
            }
        }
        found.sort_by(f64::total_cmp);
        found.dedup_by(|a, b| (*a - *b).abs() <= 1e-7 * a.abs().max(1.0));
        let all = found.into_iter().map(|p| {
            let at = exact(p).map_or(p, |(_, p)| p);
            Pole { at, left: self.side(at, -1.0), right: self.side(at, 1.0) }
        });
        all.filter(|p| p.left != 0 || p.right != 0).collect()
    }

    /// The sign of the function beside `p` if it grows there at least like `1/x`, else 0: `1/√x` and
    /// `sin(x)/x` have an integral.
    fn side(&mut self, p: f64, way: f64) -> i8 {
        if self.edges {
            return way as i8;
        }
        let size = if p == 0.0 || p.abs() > 1.0 { p.abs().max(1.0) } else { p.abs() };
        let f = self.f;
        let (near, far) = (self.at(f, p + way * size * 1e-6), self.at(f, p + way * size * 1e-4));
        if !near.is_finite() || !far.is_finite() || near == 0.0 || far == 0.0 {
            return 0;
        }
        if (near / far).abs().log(100.0) < 0.9 { 0 } else { near.signum() as i8 }
    }
}

/// The fraction with a small number below that `x` is.
fn fraction(x: f64) -> Option<(i64, i64)> {
    if x.abs() > 1e9 {
        return None;
    }
    (1..=60).map(|d| ((x * d as f64).round() as i64, d)).find(|(n, d)| {
        let y = *n as f64 / *d as f64;
        (x - y).abs() <= 3e-8 * x.abs().max(1.0)
    })
}

/// `x` as Mathcad writes such a place: `3/2`, `−π/2`, `π − 1`, `ln(2)`, `√3`.
fn exact(x: f64) -> Option<(Expr, f64)> {
    let whole = |n: i64| Expr::Real(n.to_string());
    let over = |top: Expr, d: i64| {
        if d == 1 { top } else { Expr::apply(Op::Div, [top, whole(d)]) }
    };
    let turned = |e: Expr, minus: bool| if minus { Expr::apply(Op::Neg, [e]) } else { e };
    let times = |n: i64, d: i64| {
        let pi = Expr::id("π");
        let top = if n.abs() == 1 { pi } else { Expr::apply(Op::Mult, [whole(n.abs()), pi]) };
        turned(over(top, d), n < 0)
    };
    if let Some((n, d)) = fraction(x) {
        return Some((turned(over(whole(n.abs()), d), n < 0), n as f64 / d as f64));
    }
    if let Some((n, d)) = fraction(x / PI) {
        return Some((times(n, d), n as f64 * PI / d as f64));
    }
    for k in (1..=9i64).flat_map(|k| [k, -k]) {
        if let Some((n, d)) = fraction((x + k as f64) / PI).filter(|(n, d)| *n != 0 && *d <= 12) {
            let op = if k > 0 { Op::Minus } else { Op::Plus };
            let e = Expr::apply(op, [times(n, d), whole(k.abs())]);
            return Some((e, n as f64 * PI / d as f64 - k as f64));
        }
    }
    let e = fraction(x.exp()).filter(|(n, _)| (2..100_000).contains(n));
    if let Some((n, d)) = e {
        return Some((Expr::call(function("ln"), [over(whole(n), d)]), (n as f64 / d as f64).ln()));
    }
    if let Some((n, 1)) = fraction(x * x) {
        let e = Expr::apply(Op::Sqrt, [whole(n)]);
        return Some((turned(e, x < 0.0), (n as f64).sqrt().copysign(x)));
    }
    None
}

/// `x` for a condition: exactly, or shortened towards the side `up` says.
fn shown(x: f64, up: bool) -> Expr {
    if let Some((e, _)) = exact(x) {
        return e;
    }
    let y = x * 1e4;
    let y = (if up { y.ceil() } else { y.floor() }) / 1e4;
    let e = Expr::Real(y.abs().to_string());
    if y < 0.0 { Expr::apply(Op::Neg, [e]) } else { e }
}

/// A place or condition in a message.
fn typed(e: &Expr) -> String {
    let e = match e {
        Expr::Apply { op: Op::Neg, args }
            if matches!(&args[0], Expr::Apply { op: Op::Div, .. }) =>
        {
            return format!("−{}", typed(&args[0]));
        }
        e => e.to_string(),
    };
    e.replace('*', "·").replace('-', "−")
}

fn names_of(e: &Expr, out: &mut Vec<Ident>) {
    match e {
        Expr::Id { name, .. } if has_name(e) => {
            if !out.contains(name) {
                out.push(name.clone());
            }
        }
        Expr::Parens(a) => names_of(a, out),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => {
            args.iter().for_each(|a| names_of(a, out));
        }
        _ => {}
    }
}

/// Places from `lo` to `hi`, close enough for everything that turns.
fn places(lo: f64, hi: f64, fastest: f64, least: usize) -> Vec<f64> {
    let steps = (hi - lo) * fastest / (PI / 12.0);
    let n = least.max(steps.min(40_000.0) as usize);
    let mut all: Vec<f64> = (0..=n).map(|i| lo + (hi - lo) * i as f64 / n as f64).collect();
    // A little beside the middle, so that nothing falls between two equal places.
    if hi - lo > 200.0 && fastest == 0.0 {
        let near = |t: f64| t.sinh();
        let (a, b) = (lo.asinh(), hi.asinh());
        all.extend((0..=4000).map(|i| near(a + (b - a) * f64::from(i) / 4000.0)));
        all.sort_by(f64::total_cmp);
        all.dedup();
    }
    all
}

/// What the integral from `lo` to `hi` comes to.
fn outcome(poles: &[Pole], lo: f64, hi: f64) -> Outcome {
    let (from, to, turned) = if lo <= hi { (lo, hi, false) } else { (hi, lo, true) };
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(1.0);
    let mut signs = vec![];
    for p in poles {
        let (at_start, at_end) = (same(p.at, from), same(p.at, to));
        if !at_start && !at_end && (p.at < from || p.at > to) {
            continue;
        }
        if !at_start {
            signs.push(p.left);
        }
        if !at_end {
            signs.push(p.right);
        }
    }
    signs.retain(|s| *s != 0);
    match signs.first() {
        None => Outcome::Value,
        Some(s) if signs.iter().all(|t| t == s) => Outcome::Endless((*s < 0) != turned),
        Some(_) => Outcome::Undefined,
    }
}

fn holds(conditions: &[Condition], values: &Values) -> bool {
    conditions.iter().all(|(name, op, limit)| {
        let x = values.iter().find(|(n, _)| n == name).map(|(_, x)| *x);
        let (Some(x), Some(y)) = (x, number(limit, values)) else { return true };
        match op {
            Op::Less | Op::LessOrEqual => x < y,
            Op::Greater | Op::GreaterOrEqual => x > y,
            _ => true,
        }
    })
}

/// `f(−x) = −f(x)`
fn is_odd(f: &Expr, v: &Ident, names: &[Ident]) -> bool {
    [0.37, 0.91, 1.33].iter().all(|x| {
        let at = |x: f64| {
            let mut all: Values =
                names.iter().enumerate().map(|(i, n)| (n.clone(), 1.7 + i as f64 * 0.61)).collect();
            all.push((v.clone(), x));
            number(f, &all)
        };
        matches!((at(*x), at(-x)), (Some(a), Some(b)) if (a + b).abs() <= 1e-9 * a.abs().max(1.0))
    })
}

/// An integral over places without a value.
struct Over<'a> {
    lo: &'a Expr,
    hi: &'a Expr,
    f: &'a Expr,
    v: &'a Ident,
    below: Vec<Expr>,
    /// The names in the limits, then those in the function.
    names: Vec<Ident>,
    /// Names that say nothing about where the poles are, `k` in `k·tan(x)`.
    loose: Vec<Ident>,
    /// Whether there are names in what is below the line.
    in_function: bool,
    /// `below` are not poles but the places where the antiderivative ends to hold.
    edges: bool,
}

/// Values for the names with what the integral comes to.
type Tries = Vec<(Values, Outcome)>;

impl<'a> Over<'a> {
    fn new(args: &'a [Expr]) -> Option<Self> {
        let [_, _, f, Expr::Id { name: v, .. }] = args else { return None };
        let mut below_line = vec![];
        below(f, v, &mut below_line);
        Self::with(args, below_line, false)
    }

    fn with(args: &'a [Expr], below_line: Vec<Expr>, edges: bool) -> Option<Self> {
        let [lo, hi, f, Expr::Id { name: v, .. }] = args else { return None };
        if [lo, hi]
            .iter()
            .any(|e| matches!(bare(e), Expr::Placeholder) || input::infinity(e).is_some())
            || below_line.is_empty()
        {
            return None;
        }
        let mut names = vec![];
        names_of(lo, &mut names);
        names_of(hi, &mut names);
        let mut inside = vec![];
        names_of(f, &mut inside);
        inside.retain(|n| n != v);
        let mut deciding = vec![];
        below_line.iter().for_each(|g| names_of(g, &mut deciding));
        let (inside, loose): (Vec<Ident>, Vec<Ident>) =
            inside.into_iter().partition(|n| deciding.contains(n) || names.contains(n));
        let in_function = inside.iter().any(|n| deciding.contains(n));
        for n in inside {
            if !names.contains(&n) {
                names.push(n);
            }
        }
        // Everything has to be known here; a letter may stand for a whole formula.
        let mut all: Values = names.iter().chain(&loose).map(|n| (n.clone(), 1.234)).collect();
        all.push((v.clone(), 0.567));
        number(f, &all)?;
        number(lo, &all)?;
        number(hi, &all)?;
        let letter = |n: &Ident| n.base.chars().next().is_none_or(|c| !c.is_alphabetic());
        if names.iter().chain(&loose).any(letter) || names.len() > 4 {
            return None;
        }
        Some(Self { lo, hi, f, v, below: below_line, names, loose, in_function, edges })
    }

    fn body(&self, values: &Values) -> Body<'_> {
        let mut values = values.clone();
        for n in self.loose.iter().chain(&self.names) {
            if !values.iter().any(|(m, _)| m == n) {
                values.push((n.clone(), 1.234));
            }
        }
        values.push((self.v.clone(), 0.0));
        Body { f: self.f, v: self.v, below: &self.below, values, edges: self.edges }
    }

    fn poles(&self, values: &Values, lo: f64, hi: f64, least: usize) -> Vec<Pole> {
        let mut speed = vec![];
        self.below.iter().for_each(|g| speeds(g, self.v, values, &mut speed));
        let fastest = speed.into_iter().fold(0.0, f64::max);
        let mut body = self.body(values);
        debug_assert_eq!(body.values.last().map(|(n, _)| n), Some(body.v));
        body.poles(&places(lo, hi, fastest, least))
    }

    /// Everything where the function has no value, if there is no name in it.
    fn all_poles(&self) -> (Vec<Pole>, f64) {
        let mut speed = vec![];
        self.below.iter().for_each(|g| speeds(g, self.v, &vec![], &mut speed));
        let slowest = speed.iter().copied().filter(|s| *s > 1e-9).fold(f64::INFINITY, f64::min);
        let far = if speed.is_empty() { 1e6 } else { (6.0 * PI / slowest).max(60.0) };
        (self.poles(&vec![], -far, far, 6000), far)
    }

    /// The values of a name at which a limit is at a pole.
    fn turns(&self, name: &Ident, poles: &[Pole]) -> Vec<f64> {
        let mut all = vec![];
        for limit in [self.lo, self.hi] {
            let at = |x: f64| number(limit, &vec![(name.clone(), x)]);
            let (Some(a), Some(b), Some(c)) = (at(0.0), at(1.0), at(3.0)) else { continue };
            let slope = b - a;
            if slope == 0.0 || (c - a - 3.0 * slope).abs() > 1e-9 {
                continue;
            }
            all.extend(poles.iter().map(|p| (p.at - a) / slope));
        }
        all.sort_by(|a, b| a.abs().total_cmp(&b.abs()).then(b.total_cmp(a)));
        all.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
        all.truncate(12);
        all
    }

    /// Values for all names that fit the conditions. Mathcad takes for granted that the lower limit is
    /// the lower one.
    fn tries(&self, conditions: &[Condition], poles: &[Pole], far: f64) -> Tries {
        let mut each: Vec<Vec<f64>> = vec![];
        for n in &self.names {
            let mut all: Vec<f64> = [0.3, 1.1, 2.6, 5.3, 11.7, 40.3].into();
            if self.in_function && self.names.len() > 1 {
                all.truncate(5);
            }
            all.extend(all.clone().iter().map(|x| -x - 0.07));
            let mut at: Vec<f64> = self.turns(n, poles);
            for (name, _, limit) in conditions {
                let x = if name == n { number(limit, &vec![]) } else { None };
                at.extend(x);
            }
            for x in at {
                let step = 1e-3 * x.abs().max(1.0);
                all.extend([x - step, x + step]);
            }
            each.push(all);
        }
        let count: usize = each.iter().map(Vec::len).product();
        let most = if self.in_function { 900 } else { 6000 };
        let mut seed = 7u64;
        let mut next = move |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
            (seed >> 33) as usize % n
        };
        let mut forward: Tries = vec![];
        let mut turned: Tries = vec![];
        for i in 0..count.min(most) {
            let mut rest = i;
            let values: Values = self
                .names
                .iter()
                .zip(&each)
                .map(|(n, all)| {
                    let k = if count > most { next(all.len()) } else { rest % all.len() };
                    rest /= all.len();
                    (n.clone(), all[k])
                })
                .collect();
            if !holds(conditions, &values) {
                continue;
            }
            let (Some(lo), Some(hi)) = (number(self.lo, &values), number(self.hi, &values)) else {
                continue;
            };
            if !lo.is_finite() || !hi.is_finite() || (lo - hi).abs() < 1e-9 {
                continue;
            }
            let own;
            let poles = if self.in_function {
                own = self.poles(&values, lo.min(hi), lo.max(hi), 240);
                &own
            } else if lo.abs().max(hi.abs()) > far {
                continue;
            } else {
                poles
            };
            let o = if self.edges {
                self.within(poles, lo, hi, &values)
            } else {
                outcome(poles, lo, hi)
            };
            if lo < hi { forward.push((values, o)) } else { turned.push((values, o)) }
        }
        if forward.is_empty() { turned } else { forward }
    }

    /// Whether the antiderivative holds from `lo` to `hi`: with an edge between them it does not, and
    /// beyond the end of a root there is no value at all.
    fn within(&self, poles: &[Pole], lo: f64, hi: f64, values: &Values) -> Outcome {
        let there = |x: f64| self.body(values).at(self.f, x).is_finite();
        match outcome(poles, lo, hi) {
            Outcome::Undefined => Outcome::Undefined,
            _ if there(f64::midpoint(lo, hi)) => Outcome::Value,
            _ => Outcome::Undefined,
        }
    }

    /// Conditions that may be what is missing, the likely ones first.
    fn proposals(&self, poles: &[Pole]) -> Vec<Vec<Condition>> {
        let mut out: Vec<Vec<Condition>> = vec![];
        let one = |n: &Ident, op: Op, e: Expr| (n.clone(), op, e);
        let zero = || Expr::real("0");
        let mut limits = vec![];
        names_of(self.lo, &mut limits);
        names_of(self.hi, &mut limits);
        let inside: Vec<&Ident> = self.names.iter().filter(|n| !limits.contains(n)).collect();
        let mut turns: Vec<(f64, &Ident)> = vec![];
        // With one name on each side only the poles next to 0 are worth a try.
        let most = if limits.len() > 1 { 2 } else { 12 };
        for n in &limits {
            turns.extend(self.turns(n, poles).into_iter().take(most).map(|x| (x, n)));
        }
        turns.sort_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
        let (less, more) = (Op::Less, Op::Greater);
        for (x, n) in &turns {
            let ops = if *x > 0.0 { [less, more] } else { [more, less] };
            out.extend(ops.map(|op| vec![one(n, op, shown(*x, op == more))]));
        }
        let mut lower = vec![];
        let mut upper = vec![];
        names_of(self.lo, &mut lower);
        names_of(self.hi, &mut upper);
        // `a > −π/2, b < π/2`
        if let ([a], [b]) = (lower.as_slice(), upper.as_slice())
            && a != b
        {
            let mut at = self.turns(a, poles);
            at.sort_by(f64::total_cmp);
            let mut gaps: Vec<(f64, f64)> = at.windows(2).map(|w| (w[0], w[1])).collect();
            gaps.sort_by(|x, y| {
                (x.0 + x.1).abs().total_cmp(&(y.0 + y.1).abs()).then(y.0.total_cmp(&x.0))
            });
            for (x, y) in gaps {
                out.push(vec![one(a, more, shown(x, true)), one(b, less, shown(y, false))]);
            }
        }
        for n in &inside {
            for op in [more, less] {
                out.push(vec![one(n, op, zero())]);
            }
        }
        for k in &inside {
            let k = Expr::Id { name: (*k).clone(), label: None, contextual: false };
            for b in &upper {
                out.push(vec![one(b, less, k.clone())]);
                for a in &lower {
                    out.push(vec![one(a, more, zero()), one(b, less, k.clone())]);
                }
            }
        }
        // `r > 0, a < r`
        for k in inside.iter().filter(|_| self.edges) {
            let name = Expr::Id { name: (*k).clone(), label: None, contextual: false };
            for b in &upper {
                out.push(vec![one(k, more, zero()), one(b, less, name.clone())]);
                for a in &lower {
                    let least = Expr::apply(Op::Neg, [name.clone()]);
                    out.push(vec![one(a, more, least), one(b, less, name.clone())]);
                }
            }
        }
        // `k > 0, a < π/(2·k)`
        if let ([k], [a]) = (inside.as_slice(), upper.as_slice()) {
            let with_one: Values = vec![((*k).clone(), 1.0)];
            let of = Expr::Id { name: (*k).clone(), label: None, contextual: false };
            for p in self.poles(&with_one, 1e-3, 20.0, 600).into_iter().take(1) {
                let e = match shown(p.at, false) {
                    Expr::Apply { op: Op::Div, mut args } => {
                        let d = Expr::apply(Op::Mult, [args.remove(1), of.clone()]);
                        Expr::apply(Op::Div, [args.remove(0), Expr::Parens(Box::new(d))])
                    }
                    e => Expr::apply(Op::Div, [e, of.clone()]),
                };
                out.push(vec![one(k, more, zero()), one(a, less, e)]);
            }
        }
        out.push(self.names.iter().map(|n| one(n, more, zero())).collect());
        out
    }

    fn message(&self, known: &[Condition], tries: &Tries, poles: &[Pole]) -> String {
        let sign = |op: Op| match op {
            Op::Less => "<",
            Op::LessOrEqual => "≤",
            Op::Greater => ">",
            _ => "≥",
        };
        let place = tries.iter().filter(|(_, o)| *o != Outcome::Value).find_map(|(values, _)| {
            let (lo, hi) = (number(self.lo, values)?, number(self.hi, values)?);
            let p = poles.iter().find(|p| p.at > lo.min(hi) && p.at < lo.max(hi))?;
            Some(shown(p.at, false))
        });
        let place = place.filter(|_| !self.in_function);
        let place = place.map_or(String::new(), |p| format!(" ({} = {})", self.v, typed(&p)));
        let fits = |new: &Vec<Condition>| {
            let mut left = tries.iter().filter(|(values, _)| holds(new, values));
            let first = left.next().map(|(_, o)| *o);
            first.is_some_and(|f| f != Outcome::Undefined && left.all(|(_, o)| *o == f))
        };
        let new = self.proposals(poles).into_iter().find(fits);
        let how = new.map_or(String::new(), |new| {
            let known = known.iter().filter(|(n, op, _)| {
                *op != Op::Equal && !new.iter().any(|(m, o, _)| m == n && o == op)
            });
            let all: Vec<String> = known
                .chain(&new)
                .map(|(n, op, e)| format!("{n} {} {}", sign(*op), typed(e)))
                .collect();
            format!("\nMit einer Bedingung geht es: assume, {}", all.join(", "))
        });
        let what = if !self.edges {
            "Zwischen den Grenzen des Integrals kann eine Polstelle liegen"
        } else if self.below.iter().any(|g| matches!(g, Expr::Call { .. })) {
            "Zwischen den Grenzen des Integrals kann die Stammfunktion einen Sprung haben"
        } else {
            "Zwischen den Grenzen des Integrals kann unter der Wurzel etwas Negatives stehen"
        };
        format!("→: {what}{place}.{how}")
    }

    /// `None` if there is a value.
    fn decided(&self, conditions: &[Condition]) -> Result<Option<Expr>, String> {
        let result = |o: Outcome| match o {
            Outcome::Value => None,
            // `∫ k/x` from 0 to 1: `∞` or `−∞`.
            Outcome::Endless(_) if !self.loose.is_empty() => None,
            Outcome::Endless(minus) => Some(series::infinity(minus)),
            Outcome::Undefined => Some(Expr::id("undefined")),
        };
        if self.names.is_empty() {
            let none = vec![];
            let (Some(lo), Some(hi)) = (number(self.lo, &none), number(self.hi, &none)) else {
                return Ok(None);
            };
            if !lo.is_finite() || !hi.is_finite() || lo == hi {
                return Ok(None);
            }
            let poles = self.poles(&none, lo.min(hi), lo.max(hi), 8000);
            return Ok(result(outcome(&poles, lo, hi)));
        }
        // `∫ tan(x)` from `−a` to `a` is 0, as in Mathcad.
        let mirrored = Expr::apply(Op::Plus, [self.lo.clone(), self.hi.clone()]);
        let all: Vec<Ident> = self.names.iter().chain(&self.loose).cloned().collect();
        let values: Values = all.iter().map(|n| (n.clone(), 0.731)).collect();
        if number(&mirrored, &values).is_some_and(|x| x.abs() < 1e-12)
            && is_odd(self.f, self.v, &all)
        {
            return Ok(None);
        }
        let (poles, far) = if self.in_function { (vec![], 0.0) } else { self.all_poles() };
        if !self.in_function && poles.is_empty() {
            return Ok(None);
        }
        let tries = self.tries(conditions, &poles, far);
        let Some((_, first)) = tries.first() else { return Ok(None) };
        if tries.iter().all(|(_, o)| o == first) {
            return Ok(result(*first));
        }
        Err(self.message(conditions, &tries, &poles))
    }
}

/// `e` with `∞` and `undefined` for integrals over places without a value. An error says which
/// condition is missing.
pub(crate) fn decided(e: &Expr, conditions: &[Condition]) -> Result<Expr, String> {
    let is_undefined = |e: &Expr| matches!(e, Expr::Id { name, .. } if name.base == "undefined");
    let all = |v: &[Expr]| v.iter().map(|a| decided(a, conditions)).collect::<Result<Vec<_>, _>>();
    Ok(match e {
        Expr::Apply { op: Op::Integral, args } => match Over::new(args) {
            Some(over) => over.decided(conditions)?.unwrap_or_else(|| e.clone()),
            None => e.clone(),
        },
        // `d/da ∫ …` is the function again.
        Expr::Apply { op: Op::Derivative | Op::PartDerivative | Op::Limit(_), .. } => e.clone(),
        Expr::Apply { op, args } => {
            let new = all(args)?;
            match new.iter().zip(args).find(|(a, b)| a != b && is_undefined(bare(a))) {
                Some(_) => Expr::id("undefined"),
                None => Expr::Apply { op: *op, args: new },
            }
        }
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args)? },
        Expr::Parens(a) => match decided(a, conditions)? {
            a if is_undefined(&a) => a,
            a => Expr::Parens(Box::new(a)),
        },
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: all(items)? }
        }
        e => e.clone(),
    })
}

/// The values of the names for which the antiderivative of the integral `e` holds from one limit to the
/// other, if `edges` are where it ends to. An error says which condition is missing.
fn held(e: &Expr, conditions: &[Condition], edges: &[Expr]) -> Result<Option<Vec<Values>>, String> {
    let Expr::Apply { op: Op::Integral, args } = e else { return Ok(None) };
    let mut args = args.clone();
    // What is twice the integral from 0.
    let mirrored = Expr::apply(Op::Plus, [args[0].clone(), args[1].clone()]);
    let mut names = vec![];
    names_of(&mirrored, &mut names);
    let values: Values = names.iter().map(|n| (n.clone(), 0.731)).collect();
    if !names.is_empty() && number(&mirrored, &values).is_some_and(|x| x.abs() < 1e-12) {
        args[0] = Expr::real("0");
    }
    let Some(over) = Over::with(&args, edges.to_vec(), true).filter(|o| !o.names.is_empty()) else {
        return Ok(None);
    };
    let (poles, far) = if over.in_function { (vec![], 0.0) } else { over.all_poles() };
    let tries = over.tries(conditions, &poles, far);
    if tries.iter().any(|(_, o)| *o != Outcome::Value) {
        return Err(over.message(conditions, &tries, &poles));
    }
    let with_loose = |mut v: Values| {
        v.extend(over.loose.iter().map(|n| (n.clone(), 1.234)));
        v
    };
    Ok(Some(tries.into_iter().map(|(v, _)| with_loose(v)).collect()))
}

/// Whether `got` is the value of the integral `e`, whose antiderivative holds up to `edges`.
pub(crate) fn holds_up_to(
    e: &Expr,
    conditions: &[Condition],
    edges: &[Expr],
    got: &Expr,
) -> Result<bool, String> {
    Ok(match held(e, conditions, edges)? {
        Some(tries) => fits(e, tries, got),
        None => holds_for(e, conditions, got),
    })
}

/// The conditions in what is written over the arrow.
pub(crate) fn conditions(task: &Task) -> Vec<Condition> {
    match task {
        Task::Assume(all) => all.clone(),
        Task::Then(tasks) => tasks.iter().flat_map(conditions).collect(),
        _ => vec![],
    }
}

/// The name that is solved for.
fn solved_for(task: &Task) -> Option<&Ident> {
    match task {
        Task::Solve(v) => v.as_ref(),
        Task::Then(tasks) => tasks.iter().find_map(solved_for),
        _ => None,
    }
}

pub(crate) fn has_solve(task: &Task) -> bool {
    match task {
        Task::Solve(_) | Task::SolveAll(_) => true,
        Task::Then(tasks) => tasks.iter().any(has_solve),
        _ => false,
    }
}

pub(crate) fn has_integral(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Integral, .. } => true,
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(has_integral),
        Expr::Matrix { items, .. } | Expr::Sequence(items) => items.iter().any(has_integral),
        Expr::Parens(a) => has_integral(a),
        _ => false,
    }
}

impl Fricas {
    /// What there is to say about a formula with integrals before it is worked out: another formula, or
    /// already the answer.
    pub(crate) fn before_integrals(
        &mut self,
        e: &Expr,
        task: &Task,
    ) -> Result<Option<Expr>, String> {
        if !has_integral(e) || has_solve(task) {
            return Ok(None);
        }
        let new = decided(e, &conditions(task))?;
        Ok((new != *e).then_some(new))
    }

    /// The solutions of an equation with an integral up to the unknown, without those behind a pole.
    pub(crate) fn before_a_pole(
        &mut self,
        e: &Expr,
        task: &Task,
        found: Expr,
    ) -> Result<Expr, String> {
        let Some(v) = solved_for(task).filter(|_| has_integral(e)) else { return Ok(found) };
        let v = Expr::Id { name: v.clone(), label: None, contextual: false };
        let fits = |x: &Expr| {
            has_name(x) || {
                let put = crate::simplest::put_in(e, &[(v.clone(), x.clone())]);
                decided(&put, &[]).is_ok_and(|new| new == put)
            }
        };
        let left: Vec<Expr> = match found {
            Expr::Sequence(all) => all.into_iter().filter(fits).collect(),
            one => std::iter::once(one).filter(fits).collect(),
        };
        if left.is_empty() {
            return Err("solve: keine Lösung vor der Polstelle des Integrals.".into());
        }
        Ok(crate::just(left))
    }
}

/// Whether nothing is left to be worked out: `∞`, `−∞`, `undefined`.
pub(crate) fn is_answer(e: &Expr) -> bool {
    match e {
        Expr::Id { name, .. } => name.is_infinity() || name.base == "undefined",
        Expr::Apply { op: Op::Neg, args } => is_answer(&args[0]),
        _ => false,
    }
}

/// An integral with a name in its limits.
pub(crate) fn up_to_a_name(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Integral, args }
        if args.len() == 4 && args[..2].iter().any(|a| has_name(a) && input::infinity(a).is_none()))
}

/// `cot(x)` as `1/tan(x)`, which the engine can integrate.
pub(crate) fn without_cot(e: &Expr, quotient: bool) -> Expr {
    let all = |v: &[Expr]| v.iter().map(|e| without_cot(e, quotient)).collect::<Vec<_>>();
    match e {
        Expr::Call { func, args }
            if matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "cot" && name.sub.is_none())
                && args.len() == 1 =>
        {
            let wave = |f| Expr::call(function(f), all(args));
            let (a, b) =
                if quotient { (wave("cos"), wave("sin")) } else { (Expr::real("1"), wave("tan")) };
            Expr::Parens(Box::new(Expr::apply(Op::Div, [a, b])))
        }
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Parens(a) => Expr::Parens(Box::new(without_cot(a, quotient))),
        e => e.clone(),
    }
}

/// `a` in `ln(a)`.
fn inside_ln(e: &Expr) -> Option<&Expr> {
    let Expr::Call { func, args } = e else { return None };
    match (func.as_ref(), args.as_slice()) {
        (Expr::Id { name, .. }, [a]) if name.base == "ln" && name.sub.is_none() => Some(a),
        _ => None,
    }
}

fn ln(a: Expr) -> Expr {
    Expr::call(function("ln"), [a])
}

/// `tan(u)² + 1`, which is `1/cos(u)²`: `u`.
fn one_and_tan(e: &Expr) -> Option<&Expr> {
    let Expr::Apply { op: Op::Plus, args } = bare(e) else { return None };
    let u = tan_squared(&args[0])?;
    matches!(&args[1], Expr::Real(n) if n == "1").then_some(u)
}

fn tan_squared(e: &Expr) -> Option<&Expr> {
    let Expr::Apply { op: Op::Pow, args } = bare(e) else { return None };
    let ([Expr::Call { func, args: u }, Expr::Real(k)], [_, _]) =
        (args.as_slice(), args.as_slice())
    else {
        return None;
    };
    let tan = matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "tan");
    (tan && k == "2").then(|| &u[0])
}

/// `ln(tan(1)² + 1)` is `−ln(cos(1)²)`, so with a minus.
fn waves_in_ln(e: &Expr) -> Option<(bool, Expr)> {
    let a = bare(inside_ln(e)?);
    let square = |f: &str, u: &Expr| {
        ln(Expr::apply(Op::Pow, [Expr::call(function(f), [u.clone()]), Expr::real("2")]))
    };
    if let Some(u) = one_and_tan(a) {
        return Some((true, square("cos", u)));
    }
    let Expr::Apply { op: Op::Div, args } = a else { return None };
    let u = one_and_tan(&args[1])?;
    match bare(&args[0]) {
        Expr::Real(n) if n == "1" => Some((false, square("cos", u))),
        n if tan_squared(n) == Some(u) => Some((false, square("sin", u))),
        _ => None,
    }
}

/// The logarithms in the value of an integral as Mathcad has them: `ln(−3)` is `π·1i + ln(3)`,
/// `ln(tan(1)² + 1)` is `−ln(cos(1)²)`, `ln(2·a) − ln(a)` is `ln(2)`.
fn logarithms(e: Expr, sign: i32) -> Expr {
    fn minus(e: &Expr) -> Option<Expr> {
        let a = match bare(inside_ln(e)?) {
            Expr::Apply { op: Op::Neg, args } if !has_name(&args[0]) => bare(&args[0]).clone(),
            Expr::Real(s) => Expr::Real(s.strip_prefix('-')?.to_owned()),
            _ => return None,
        };
        number(&a, &vec![]).filter(|x| *x > 0.0).map(|_| a)
    }
    fn has(e: &Expr) -> bool {
        inside_ln(e).is_some()
            || match e {
                Expr::Parens(a) => has(a),
                Expr::Apply { args, .. } => args.iter().any(has),
                _ => false,
            }
    }
    /// `−X` as `X`.
    fn turned(e: &Expr) -> Option<Expr> {
        match bare(inside_ln(e)?) {
            Expr::Apply { op: Op::Neg, args } if has_name(&args[0]) => Some(bare(&args[0]).clone()),
            _ => None,
        }
    }
    let half_turn = || Expr::apply(Op::Mult, [Expr::id("π"), Expr::Real("1i".into())]);
    match e {
        e if !has(&e) => e,
        e if crate::simplest::is_sum(&e) => {
            let mut parts = vec![];
            crate::waves::products_of(e.clone(), false, &mut parts);
            let before = parts.clone();
            // How often `π·1i` is in it.
            let mut turns = 0;
            for (less, e) in &mut parts {
                if let Some((m, new)) = waves_in_ln(e) {
                    (*less, *e) = (*less != m, new);
                }
                if let Some(a) = minus(e) {
                    turns += if *less { -sign } else { sign };
                    *e = if matches!(&a, Expr::Real(s) if s == "1") {
                        Expr::real("0")
                    } else {
                        ln(a)
                    };
                }
            }
            // `−ln(−cos(a)) + π·1i` is `−ln(cos(a))`.
            for (less, e) in &mut parts {
                if turns == if *less { 1 } else { -1 }
                    && let Some(a) = turned(e)
                {
                    *e = ln(a);
                    turns = 0;
                }
            }
            // Those that go against each other.
            let mut i = 0;
            while i < parts.len() {
                let ratio = |a: &Expr, b: &Expr| {
                    let f = |e: &Expr| crate::angles::plain_value(e);
                    f(a)?.div(&f(b)?)?.as_number().filter(|r| r.0 > 0)
                };
                let found = (i + 1..parts.len()).find_map(|j| {
                    let ((x, a), (y, b)) = (&parts[i], &parts[j]);
                    let (a, b) = (inside_ln(a)?, inside_ln(b)?);
                    (x != y && (a == b || has_name(a))).then_some(())?;
                    let r = if a == b { (1, 1) } else { ratio(a, b)? };
                    Some((j, if *x { (r.1, r.0) } else { r }))
                });
                match found {
                    Some((j, r)) => {
                        parts.remove(j);
                        let n = Expr::Real(r.0.to_string());
                        parts[i] = (
                            false,
                            match r {
                                (1, 1) => Expr::real("0"),
                                (_, 1) => ln(n),
                                (_, d) => ln(Expr::apply(Op::Div, [n, Expr::Real(d.to_string())])),
                            },
                        );
                    }
                    None => i += 1,
                }
            }
            if parts == before {
                return e;
            }
            parts.retain(|(_, e)| !matches!(e, Expr::Real(n) if n == "0"));
            if turns != 0 {
                let i = parts.iter().position(|(_, e)| !has_name(e)).unwrap_or(parts.len());
                let e = match i32::abs(turns) {
                    1 => half_turn(),
                    n => Expr::apply(Op::Mult, [Expr::Real(n.to_string()), half_turn()]),
                };
                parts.insert(i, (turns < 0, e));
            }
            if parts.is_empty() {
                return Expr::real("0");
            }
            // `−ln(cos(a)²) + ln(cos(1)²)`
            if parts.iter().all(|(_, e)| inside_ln(e).is_some_and(crate::waves::has_waves_in)) {
                let all = parts.into_iter().map(|(less, e)| {
                    (less, if less { Expr::apply(Op::Neg, [e.clone()]) } else { e.clone() }, e)
                });
                let joined = all.reduce(|(_, a, _), (less, _, e)| {
                    let op = if less { Op::Minus } else { Op::Plus };
                    (false, Expr::apply(op, [a, e.clone()]), e)
                });
                return joined.map_or_else(|| Expr::real("0"), |(_, e, _)| e);
            }
            crate::waves::sum_from_behind(parts, false)
        }
        e => match (minus(&e), waves_in_ln(&e), e) {
            (Some(a), ..) if matches!(&a, Expr::Real(s) if s == "1") => half_turn(),
            (Some(a), ..) => Expr::apply(Op::Plus, [half_turn(), ln(a)]),
            (_, Some((true, a)), _) => Expr::apply(Op::Neg, [a]),
            (_, Some((false, a)), _) => a,
            (_, _, Expr::Apply { op: Op::Div, args }) => {
                let mut args: Vec<Expr> = args.into_iter().map(|a| logarithms(a, sign)).collect();
                // `ln(cos(1)²)/2` is `ln(cos(1))`.
                let (d, n) = (args.remove(1), args.remove(0));
                let (less, x) = match &n {
                    Expr::Apply { op: Op::Neg, args } => (true, &args[0]),
                    n => (false, n),
                };
                if matches!(&d, Expr::Real(d) if d == "2")
                    && let Some(Expr::Apply { op: Op::Pow, args: p }) = inside_ln(x).map(bare)
                    && matches!(&p[1], Expr::Real(k) if k == "2")
                    && number(&p[0], &vec![]).is_some_and(|x| x > 0.0)
                {
                    let e = ln(p[0].clone());
                    return if less { Expr::apply(Op::Neg, [e]) } else { e };
                }
                Expr::apply(Op::Div, [n, d])
            }
            (_, _, Expr::Apply { op: Op::Neg, mut args }) => {
                match logarithms(args.remove(0), sign) {
                    Expr::Apply { op: Op::Neg, mut args } => args.remove(0),
                    // `−(ln(cos(a)²)/2)` has its minus above the line.
                    Expr::Apply { op: Op::Div, mut args } if inside_ln(&args[0]).is_some() => {
                        let d = args.remove(1);
                        Expr::apply(Op::Div, [Expr::apply(Op::Neg, [args.remove(0)]), d])
                    }
                    a => Expr::apply(Op::Neg, [a]),
                }
            }
            (_, _, Expr::Apply { op, args }) => {
                Expr::Apply { op, args: args.into_iter().map(|a| logarithms(a, sign)).collect() }
            }
            (_, _, Expr::Parens(a)) => Expr::Parens(Box::new(logarithms(*a, sign))),
            (_, _, e) => e,
        },
    }
}

/// The part with `i` of a formula: that of logarithms of negative numbers. `None` if it is not that simple.
fn turned_part(e: &Expr, values: &Values) -> Option<f64> {
    let go = |e: &Expr| turned_part(e, values);
    let real = |e: &Expr| number(e, values).filter(|x| x.is_finite());
    Some(match e {
        Expr::Parens(a) => go(a)?,
        Expr::Real(s) if s == "1i" => 1.0,
        Expr::Apply { op, args } => match (op, args.as_slice()) {
            (Op::Plus, [a, b]) => go(a)? + go(b)?,
            (Op::Minus, [a, b]) => go(a)? - go(b)?,
            (Op::Neg | Op::Minus, [a]) => -go(a)?,
            (Op::Mult | Op::Scale, [a, b]) => match (go(a)?, go(b)?) {
                (0.0, 0.0) => 0.0,
                (x, 0.0) => x * real(b)?,
                (0.0, y) => real(a)? * y,
                _ => return None,
            },
            (Op::Div, [a, b]) if go(b)? == 0.0 => match go(a)? {
                0.0 => 0.0,
                x => x / real(b)?,
            },
            _ => real(e).map(|_| 0.0)?,
        },
        e => match inside_ln(e) {
            Some(a) if real(a)? < 0.0 => PI,
            _ => real(e).map(|_| 0.0)?,
        },
    })
}

/// The part without `i`.
fn plain_part(e: &Expr, values: &Values) -> Option<f64> {
    let go = |e: &Expr| plain_part(e, values);
    Some(match e {
        Expr::Parens(a) => go(a)?,
        Expr::Real(s) if s.ends_with('i') => 0.0,
        Expr::Apply { op, args } => match (op, args.as_slice()) {
            (Op::Plus, [a, b]) => go(a)? + go(b)?,
            (Op::Minus, [a, b]) => go(a)? - go(b)?,
            (Op::Neg | Op::Minus, [a]) => -go(a)?,
            // Only one of them has an `i`, see `turned_part`.
            (Op::Mult | Op::Scale, [a, b]) => go(a)? * go(b)?,
            (Op::Div, [a, b]) => go(a)? / go(b)?,
            _ => number(e, values)?,
        },
        e => match inside_ln(e) {
            Some(a) => number(a, values)?.abs().ln(),
            None => number(e, values)?,
        },
    })
}

/// `∫` with numbers. The places crowd towards the limits (the rule of Takahasi and Mori), so that `1/√x` and
/// `ln(x)` from 0 on are no trouble. `None` if two step sizes do not agree.
fn added_up(f: &Expr, v: &Ident, values: &Values, lo: f64, hi: f64) -> Option<f64> {
    let mut values = values.clone();
    values.push((v.clone(), 0.0));
    let last = values.len() - 1;
    let half = (hi - lo) / 2.0;
    let mut with = |step: f64| -> Option<f64> {
        let n = (3.4 / step) as i32;
        let mut sum = 0.0;
        for i in -n..=n {
            let t = f64::from(i) * step;
            let u = PI / 2.0 * t.sinh();
            // How far it is from the nearer limit.
            let gap = half * (-u.abs()).exp() / u.cosh();
            let x = if u < 0.0 { lo + gap } else { hi - gap };
            if x == lo || x == hi {
                continue;
            }
            values[last].1 = x;
            let y = number(f, &values)?;
            if !y.is_finite() {
                return None;
            }
            sum += y * PI / 2.0 * t.cosh() / u.cosh().powi(2);
        }
        Some(sum * step * half)
    };
    let (a, b) = (with(0.03)?, with(0.017)?);
    ((a - b).abs() <= 1e-6 * b.abs().max(1e-3)).then_some(b)
}

/// The value `got` of the integral `e` in its form, held against adding up: the difference of an integral at
/// its limits can be off by whole turns. `None` if it is wrong.
pub(crate) fn settled(e: &Expr, conditions: &[Condition], got: &Expr) -> Option<Expr> {
    let new = logarithms(got.clone(), 1);
    if has_integral(got) || holds_for(e, conditions, &new) {
        return Some(new);
    }
    let other = logarithms(got.clone(), -1);
    holds_for(e, conditions, &other).then_some(other)
}

/// Whether adding up says nothing against `got` as the value of the integral `e`.
pub(crate) fn holds_for(e: &Expr, conditions: &[Condition], got: &Expr) -> bool {
    let Expr::Apply { op: Op::Integral, args } = e else { return true };
    let [lo, hi, f, Expr::Id { name: v, .. }] = args.as_slice() else { return true };
    if [lo, hi].iter().any(|e| matches!(bare(e), Expr::Placeholder) || input::infinity(e).is_some())
    {
        return true;
    }
    let mut names = vec![];
    [lo, hi, f].iter().for_each(|e| names_of(e, &mut names));
    names.retain(|n| n != v);
    let tries: Vec<Values> = match Over::new(args) {
        Some(over) if !over.names.is_empty() => {
            let (poles, far) = if over.in_function { (vec![], 0.0) } else { over.all_poles() };
            let all = over.tries(conditions, &poles, far);
            let mut all: Vec<Values> =
                all.into_iter().filter(|(_, o)| *o == Outcome::Value).map(|(v, _)| v).collect();
            for values in &mut all {
                values.extend(over.loose.iter().map(|n| (n.clone(), 1.234)));
            }
            all
        }
        _ if names.len() > 4 => vec![],
        _ => [0.7, 1.9, 4.4, 7.3]
            .iter()
            .map(|x| {
                names.iter().enumerate().map(|(i, n)| (n.clone(), x + 0.37 * i as f64)).collect()
            })
            .filter(|v| holds(conditions, v))
            .collect(),
    };
    fits(e, tries, got)
}

/// Whether adding up says nothing against `got` with these values for the names.
fn fits(e: &Expr, tries: Vec<Values>, got: &Expr) -> bool {
    let Expr::Apply { op: Op::Integral, args } = e else { return true };
    let [lo, hi, f, Expr::Id { name: v, .. }] = args.as_slice() else { return true };
    let sums: Vec<(&Values, f64)> = tries
        .iter()
        .filter_map(|values| {
            let (a, b) = (number(lo, values)?, number(hi, values)?);
            if (a - b).abs() > 60.0 || (a - b).abs() < 1e-2 {
                return None;
            }
            Some((values, added_up(f, v, values, a, b)?))
        })
        .take(24)
        .collect();
    sums.iter().all(|(values, sum)| {
        let (Some(x), Some(y)) = (plain_part(got, values), turned_part(got, values)) else {
            return true;
        };
        if !x.is_finite() {
            return true;
        }
        (x - sum).abs() <= 1e-4 * sum.abs().max(0.1) && y.abs() < 1e-6
    })
}
