//! `solve` where the unknown is inside functions: sines and the like, powers with the unknown in the exponent,
//! `LambertW`, and a number where there is no formula; as recorded from Mathcad (recordings, trig.txt,
//! recordings, exponential.txt).

use crate::plain::{self, Atom, Factors, Rat, Sum, polynomial_with, rat, with_number};
use crate::radicals::{as_zero, coefficients};
use crate::simplest::{Hidden, has_name, put_back, put_in, whole_numbers};
use crate::{DIGITS, Fricas, Names, Task, output, roots, system};
use hypatia_model::{Expr, Ident, Op};

/// In front of the name of an inverse function or `LambertW`: first in a sum, behind letters in a product.
const LAST: char = '\u{f900}';
/// The unknown function in a polynomial.
const FUNCTION: &str = "\u{f8f0}";

pub(crate) fn paren(e: Expr) -> Expr {
    Expr::Parens(Box::new(e))
}

pub(crate) fn strip(e: &Expr) -> &Expr {
    if let Expr::Parens(a) = e { strip(a) } else { e }
}

pub(crate) fn whole(n: i128) -> Expr {
    Expr::real(n.to_string())
}

pub(crate) fn id(v: &Ident) -> Expr {
    Expr::Id { name: v.clone(), label: None, contextual: false }
}

fn one_sum() -> Sum {
    Sum::from([(Factors::new(), (1, 1))])
}

fn named(name: &str, r: Rat) -> Sum {
    if r.0 == 0 {
        Sum::new()
    } else {
        Sum::from([(Factors::from([(Atom::Name(name.to_owned()), 1)]), r)])
    }
}

fn scaled(s: &Sum, by: Rat) -> Option<Sum> {
    if by.0 == 0 { Some(Sum::new()) } else { plain::times(s, &Factors::new(), by) }
}

pub(crate) fn mul(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.0)?, a.1.checked_mul(b.1)?)
}

pub(crate) fn over(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.1)?, a.1.checked_mul(b.0)?)
}

/// The number a sum is, if it is one.
pub(crate) fn as_number(s: &Sum) -> Option<Rat> {
    match s.len() {
        0 => Some((0, 1)),
        1 => s.get(&Factors::new()).copied(),
        _ => None,
    }
}

/// `−W − 3·ln(2)`, `−asin(a) + (π − 1)`: right of a plus a difference has brackets.
fn written(s: &Sum) -> Option<Expr> {
    let mut all: Vec<(&Factors, &Rat)> = s.iter().collect();
    all.sort_by(|a, b| plain::by_letters(a.0, b.0));
    let items = all
        .into_iter()
        .map(|(f, r)| Some((r.0 < 0, plain::show_product(f, (r.0.checked_abs()?, r.1))?)))
        .collect::<Option<Vec<_>>>()?;
    fn go(items: &[(bool, Expr)]) -> Option<Expr> {
        let ((minus, first), rest) = items.split_first()?;
        let first = if *minus { plain::negated(first.clone()) } else { first.clone() };
        Some(match rest {
            [] => first,
            [(true, e)] => Expr::apply(Op::Minus, [first, e.clone()]),
            [(false, e)] => Expr::apply(Op::Plus, [first, e.clone()]),
            rest if rest.iter().any(|(m, _)| *m) => {
                Expr::apply(Op::Plus, [first, paren(go(rest)?)])
            }
            rest => Expr::apply(Op::Plus, [first, go(rest)?]),
        })
    }
    if items.is_empty() { Some(whole(0)) } else { go(&items) }
}

/// `n/d` in one piece, a minus over the line except in front of a mere number.
fn fraction(n: &Sum, d: &Sum) -> Option<Expr> {
    let (n, d) = whole_numbers(n, d)?;
    if n.is_empty() {
        return Some(whole(0));
    }
    if crate::simplest::is_one(&d) {
        return written(&n);
    }
    let below = plain::show(&d)?;
    if let Some(r) = as_number(&n).filter(|r| r.0 < 0) {
        return Some(plain::negated(Expr::apply(Op::Div, [whole(-r.0), below])));
    }
    Some(Expr::apply(Op::Div, [written(&n)?, below]))
}

/// The function names of one argument with the unknown in it.
pub(crate) fn function_of<'a>(e: &'a Expr, v: &Ident) -> Option<(&'a str, &'a Expr)> {
    match e {
        Expr::Call { func, args } if args.len() == 1 && system::mentions(&args[0], v) => {
            match func.as_ref() {
                Expr::Id { name, .. } if name.sub.is_none() => Some((name.base.as_str(), &args[0])),
                _ => None,
            }
        }
        _ => None,
    }
}

/// An angle or another solution `sum/(factor)`, repeated every `period·π`.
#[derive(Debug, Clone)]
pub(crate) struct Family {
    sum: Sum,
    below: Sum,
    /// In parts of `π`; 0 for no other solutions.
    period: Rat,
    hidden: Hidden,
}

impl Family {
    fn shown(&self) -> Option<Expr> {
        self.shifted(0)
    }

    fn shifted(&self, k: i128) -> Option<Expr> {
        let by = named("π", mul(self.period, (k, 1))?);
        let sum = plain::add(&self.sum, &by, 1)?;
        // `π/(6·b)`, and `1/6` for `(π/6)/π`.
        let (mut n, mut d) = (sum, self.below.clone());
        if d.len() == 1
            && d.keys().all(|f| f.contains_key(&Atom::Name("π".into())))
            && n.keys().all(|f| f.contains_key(&Atom::Name("π".into())))
        {
            let less = Factors::from([(Atom::Name("π".into()), -1)]);
            (n, d) = (plain::times(&n, &less, (1, 1))?, plain::times(&d, &less, (1, 1))?);
        }
        Some(put_back(fraction(&n, &d)?, &self.hidden, false))
    }
}

/// An angle `±f(w) + π·part`.
#[derive(Clone)]
struct Angle {
    part: Rat,
    other: Option<(bool, Expr)>,
    /// How often `f(w)` is taken.
    times: i128,
    period: Rat,
}

impl Angle {
    /// Twice the angle, which repeats twice as far.
    fn doubled(self) -> Option<Self> {
        let two = |r| mul(r, (2, 1));
        Some(Self { part: two(self.part)?, times: 2, period: two(self.period)?, ..self })
    }

    fn nice(part: Rat, period: i128) -> Self {
        Self { part, other: None, times: 1, period: (period, 1) }
    }
}

/// `v` without its minus.
fn size(v: &Expr) -> Expr {
    match v {
        Expr::Parens(a) => size(a),
        Expr::Real(s) => Expr::real(s.trim_start_matches('-')),
        Expr::Apply { op: Op::Neg, args } => strip(&args[0]).clone(),
        Expr::Apply { op: Op::Div, args } => {
            Expr::apply(Op::Div, [size(&args[0]), args[1].clone()])
        }
        e => e.clone(),
    }
}

impl Fricas {
    /// The angles whose sine, cosine or tangent is `value`.
    fn angles(&mut self, f: &str, value: &Expr) -> Result<Option<Vec<Angle>>, String> {
        let x = if has_name(value) { None } else { self.value(value)? };
        let turn = |a: Rat, by: i128| rat(a.0 * by, a.1);
        if let Some(x) = x {
            let angle = match f {
                "sin" => x.asin(),
                "cos" => x.acos(),
                _ => x.atan(),
            } / std::f64::consts::PI;
            let twelfths = (angle * 12.0).round();
            if (angle * 12.0 - twelfths).abs() < 1e-11 && twelfths as i128 % 2 == 0
                || (angle * 4.0 - (angle * 4.0).round()).abs() < 1e-11
            {
                let Some(r) = rat(twelfths as i128, 12) else { return Ok(None) };
                let two =
                    |a: Rat, b: Option<Rat>| b.map(|b| vec![Angle::nice(a, 2), Angle::nice(b, 2)]);
                return Ok(match (f, r) {
                    ("sin", (0, _)) => Some(vec![Angle::nice(r, 1)]),
                    ("cos", (1, 2)) => Some(vec![Angle::nice(r, 1)]),
                    ("sin", (_, 2)) | ("cos", (0 | 1, 1)) => Some(vec![Angle::nice(r, 2)]),
                    ("sin", (n, d)) => two(r, rat(d - n, d)),
                    ("cos", _) => two(r, turn(r, -1)),
                    _ => Some(vec![Angle::nice(r, 1)]),
                });
            }
        }
        let minus = x.is_some_and(|x| x < 0.0);
        let inverse = Expr::call(
            output::function(&format!("a{f}")),
            [if minus { size(value) } else { strip(value).clone() }],
        );
        let one = |minus: bool, part: i128, period: i128| Angle {
            part: (part, 1),
            other: Some((minus, inverse.clone())),
            times: 1,
            period: (period, 1),
        };
        Ok(Some(match (f, minus) {
            ("sin", m) => vec![one(m, 0, 2), one(!m, 1, 2)],
            ("cos", false) => vec![one(false, 0, 2), one(true, 0, 2)],
            ("cos", true) => vec![one(true, 1, 2), one(false, -1, 2)],
            (_, m) => vec![one(m, 0, 1)],
        }))
    }

    /// `(angle − b)/a` for `f(a·x + b)`.
    fn family(angle: &Angle, a: &Sum, b: &Sum) -> Option<Family> {
        let mut hidden = Hidden::new();
        let mut sum = named("π", angle.part);
        if let Some((minus, e)) = &angle.other {
            let name = format!("{LAST}{e}");
            hidden.push((name.clone(), e.clone()));
            sum = plain::add(&sum, &named(&name, (angle.times, 1)), if *minus { -1 } else { 1 })?;
        }
        sum = plain::add(&sum, b, -1)?;
        // `sin(x − π/3) = 1/2` has solutions from −π to π.
        let pi = Factors::from([(Atom::Name("π".into()), 1)]);
        if !b.is_empty() && b.len() == 1 && b.contains_key(&pi) && crate::simplest::is_one(a) {
            let r = sum.get(&pi).copied().unwrap_or((0, 1));
            if r.0 > r.1 {
                sum = plain::add(&sum, &named("π", angle.period), -1)?;
            }
        }
        Some(Family { sum, below: a.clone(), period: angle.period, hidden })
    }

    /// `solve` for an unknown inside sines, cosines or tangents; `None` if that is not all there is.
    pub(crate) fn solve_angles(
        &mut self,
        e: &Expr,
        v: &Ident,
    ) -> Result<Option<Vec<Family>>, String> {
        let mut calls: Vec<(String, Expr)> = vec![];
        fn gather(e: &Expr, v: &Ident, out: &mut Vec<(String, Expr)>) {
            if let Some((f, a)) = function_of(e, v) {
                let call = (f.to_owned(), strip(a).clone());
                if !out.contains(&call) {
                    out.push(call);
                }
                return;
            }
            match e {
                Expr::Parens(a) => gather(a, v, out),
                Expr::Apply { args, .. } => args.iter().for_each(|a| gather(a, v, out)),
                _ => {}
            }
        }
        gather(e, v, &mut calls);
        let known = |f: &str| matches!(f, "sin" | "cos" | "tan");
        if calls.is_empty() || !calls.iter().all(|(f, _)| known(f)) {
            return Ok(None);
        }
        // The insides: `a·x + b`, all the same but for twice as much.
        let mut lines = vec![];
        for (_, a) in &calls {
            let Some(c) = polynomial_with(a, true).and_then(|s| coefficients(&s, v)) else {
                return Ok(None);
            };
            let [b, a] = c.as_slice() else { return Ok(None) };
            if a.len() != 1 {
                return Ok(None);
            }
            lines.push((a.clone(), b.clone()));
        }
        let first = lines.iter().find(|l| {
            lines.iter().all(|m| {
                m == *l
                    || m.1.is_empty() && l.1.is_empty() && scaled(&l.0, (2, 1)) == Some(m.0.clone())
            })
        });
        let Some((a, b)) = first.cloned() else { return Ok(None) };
        let name = |f: &str| Expr::id(format!("{FUNCTION}{f}"));
        let (s, c, t) = (name("s"), name("c"), name("t"));
        let mul2 = |a: Expr, b: Expr| Expr::apply(Op::Mult, [a, b]);
        let sq = |a: Expr| Expr::apply(Op::Pow, [a, whole(2)]);
        let has = |f: &str| calls.iter().any(|(g, _)| f == g);
        let twice = lines.iter().any(|l| l.0 != a);
        if has("tan") && twice {
            return Ok(None);
        }
        let mut pairs = vec![];
        let both = has("tan") && calls.len() > 1;
        for ((f, inner), l) in calls.iter().zip(&lines) {
            let call = |f: &str| Expr::call(output::function(f), [inner.clone()]);
            let new = match (f.as_str(), l.0 == a) {
                ("sin", true) => s.clone(),
                ("cos", true) => c.clone(),
                ("sin", false) => mul2(mul2(whole(2), s.clone()), c.clone()),
                ("cos", false) if has("sin") && !has("cos") => {
                    Expr::apply(Op::Minus, [whole(1), mul2(whole(2), sq(s.clone()))])
                }
                ("cos", false) => Expr::apply(Op::Minus, [mul2(whole(2), sq(c.clone())), whole(1)]),
                _ if both => Expr::apply(Op::Div, [s.clone(), c.clone()]),
                _ => t.clone(),
            };
            pairs.push((call(f), new));
        }
        let body = replace_calls(e, &pairs);
        if system::mentions(&body, v) {
            return Ok(None);
        }
        let zero = match &body {
            Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
                Expr::apply(Op::Minus, [paren(args[0].clone()), paren(args[1].clone())])
            }
            e => e.clone(),
        };
        let mut out: Vec<Angle> = vec![];
        let both_names = {
            let mentions =
                |x: &Expr| matches!(x, Expr::Id { name, .. } if system::mentions(&body, name));
            (mentions(&s), mentions(&c), mentions(&t))
        };
        match both_names {
            (true, false, false) | (false, true, false) | (false, false, true) => {
                let (f, letter) = match both_names {
                    (true, ..) => ("sin", &s),
                    (_, true, _) => ("cos", &c),
                    _ => ("tan", &t),
                };
                let Some(all) = self.of_one_function(f, letter, &zero, &a, &b)? else {
                    return Ok(None);
                };
                out = all;
            }
            (true, true, false) => {
                let Some(all) = self.of_sine_and_cosine(&zero, &s, &c)? else { return Ok(None) };
                match all {
                    // `sin(x)·cos(x) = 1/4` is about `sin(2·x)`.
                    Both::Angles(all) => out = all,
                    Both::Doubled(all) => {
                        let Some(a2) = scaled(&a, (2, 1)) else { return Ok(None) };
                        let Some(b2) = scaled(&b, (2, 1)) else { return Ok(None) };
                        return Ok(all.iter().map(|x| Self::family(x, &a2, &b2)).collect());
                    }
                }
            }
            _ => return Ok(None),
        }
        // The same angle twice is one solution.
        let mut only: Vec<Angle> = vec![];
        for x in out {
            if x.other.is_some() || !only.iter().any(|y| y.other.is_none() && y.part == x.part) {
                only.push(x);
            }
        }
        Ok(only.iter().map(|x| Self::family(x, &a, &b)).collect())
    }

    /// The values of the letter for which `zero` is 0, in the order of `solve`.
    pub(crate) fn values(&mut self, zero: &Expr, letter: &Expr) -> Result<Vec<Expr>, String> {
        let Expr::Id { name, .. } = letter else { return Ok(vec![]) };
        let before = std::mem::replace(&mut self.decimals, false);
        let got = self.evaluate(&exact(zero), &Task::Solve(Some(name.clone())));
        self.decimals = before;
        Ok(match got? {
            Expr::Sequence(all) => all,
            one => vec![one],
        })
    }

    fn of_one_function(
        &mut self,
        f: &str,
        letter: &Expr,
        zero: &Expr,
        a: &Sum,
        b: &Sum,
    ) -> Result<Option<Vec<Angle>>, String> {
        let all = self.values(zero, letter)?;
        let square = all.len() == 2 && {
            let (x, y) = (self.value_of(&all[0])?, self.value_of(&all[1])?);
            matches!((x, y), (Some(x), Some(y)) if (x + y).abs() < 1e-12)
                .then(|| x.map(|x| x * x))
                .flatten()
                .is_some_and(|q| f != "tan" && (q - 0.5).abs() < 1e-12)
        };
        if square {
            return Ok(Some(vec![Angle { period: (1, 2), ..Angle::nice((1, 4), 1) }]));
        }
        // `sin² = 3/4` comes from `cos(2·x) = −1/2`.
        if f == "sin" && all.len() == 2 {
            let x = self.value_of(&all[0])?.unwrap_or(0.0);
            let y = self.value_of(&all[1])?.unwrap_or(0.0);
            if (x + y).abs() < 1e-12 && (x * x - 0.75).abs() < 1e-12 {
                let angle = |n| Angle::nice((n, 3), 2);
                return Ok(Some(vec![angle(2), angle(-2), angle(1), angle(-1)]));
            }
        }
        let mut out = vec![];
        for x in &all {
            let Some(angles) = self.angles(f, x)? else { return Ok(None) };
            // `cos(2·x) = 1/3` goes by `cos(x)² = 2/3`.
            let two = scaled(a, (1, 2)).filter(|_| {
                f == "cos" && b.is_empty() && as_number(a) == Some((2, 1)) && all.len() == 1
            });
            if let (Some(_), true) = (two, angles.iter().any(|x| x.other.is_some()) && !has_name(x))
            {
                let half = Expr::apply(
                    Op::Div,
                    [Expr::apply(Op::Plus, [whole(1), paren(x.clone())]), whole(2)],
                );
                let e = Expr::apply(
                    Op::Equal,
                    [Expr::apply(Op::Pow, [letter.clone(), whole(2)]), half],
                );
                for x in self.values(&e, letter)? {
                    let Some(angles) = self.angles(f, &x)? else { return Ok(None) };
                    // `x` is divided by 2 later.
                    out.extend(angles.into_iter().filter_map(Angle::doubled));
                }
                return Ok(Some(out));
            }
            out.extend(angles);
        }
        Ok(Some(out))
    }

    /// A number as `f64`, `None` for letters.
    fn value_of(&mut self, e: &Expr) -> Result<Option<f64>, String> {
        if has_name(e) { Ok(None) } else { self.value(e) }
    }

    fn of_sine_and_cosine(
        &mut self,
        zero: &Expr,
        s: &Expr,
        c: &Expr,
    ) -> Result<Option<Both>, String> {
        let names = (Atom::Name(text(s)), Atom::Name(text(c)));
        let hidden_roots = |e: &Expr| polynomial_with(e, true);
        // `sin(x) = tan(x)`: below the line there is a cosine.
        let zero = &without_cosine_below(&exact(zero), c);
        let Some(p) = hidden_roots(zero) else { return self.linear_with_root(zero, s, c) };
        let of = |a: i32, b: i32| {
            let mut f = Factors::new();
            for (n, k) in [(&names.0, a), (&names.1, b)] {
                if k > 0 {
                    f.insert(n.clone(), k);
                }
            }
            p.get(&f).copied().unwrap_or((0, 1))
        };
        let known = p.keys().all(|f| f.keys().all(|a| *a == names.0 || *a == names.1));
        if !known {
            return Ok(None);
        }
        let most = p.keys().map(|f| f.values().sum::<i32>()).max().unwrap_or(0);
        // `A·sin + B·cos = C`
        if most == 1 {
            return self.linear(of(1, 0), of(0, 1), of(0, 0));
        }
        // `sin·cos = c`
        if p.len() == 2 && of(1, 1).0 != 0 && of(0, 0).0 != 0 {
            let Some(r) = over(of(0, 0), of(1, 1)).and_then(|r| mul(r, (-2, 1))) else {
                return Ok(None);
            };
            return Ok(self.angles("sin", &quotient(r))?.map(Both::Doubled));
        }
        let mut out = vec![];
        let Some((whole_, _)) = whole_numbers(&p, &one_sum()) else { return Ok(None) };
        let Some(product) = self.factors(&whole_)? else { return Ok(None) };
        let mut factors: Vec<&Sum> = product.factors.iter().map(|(f, _)| f).collect();
        // A lone cosine, a lone sine, then sums.
        factors.sort_by_key(|f| (f.len(), f.keys().any(|k| k.contains_key(&names.0))));
        for f in &factors {
            let only = |n: &Atom| f.keys().all(|k| k.keys().all(|a| a == n));
            let even = |n: &Atom| f.keys().all(|k| k.get(n).copied().unwrap_or(0) % 2 == 0);
            let (name, letter, sum) = if only(&names.0) {
                ("sin", s, (*f).clone())
            } else if only(&names.1) {
                ("cos", c, (*f).clone())
            } else if even(&names.0) {
                match other_way(f, &names.0, &names.1) {
                    Some(x) => ("cos", c, x),
                    None => return Ok(None),
                }
            } else if even(&names.1) {
                match other_way(f, &names.1, &names.0) {
                    Some(x) => ("sin", s, x),
                    None => return Ok(None),
                }
            } else {
                return Ok(None);
            };
            let Some(e) = plain::show(&sum) else { return Ok(None) };
            for x in self.values(&e, letter)? {
                // Not a sine or cosine.
                if self.value_of(&x)?.is_some_and(|x| x.abs() > 1.0 + 1e-12) && factors.len() > 1 {
                    continue;
                }
                match self.angles(name, &x)? {
                    Some(all) => out.extend(all),
                    None => return Ok(None),
                }
            }
        }
        Ok(Some(Both::Angles(out)))
    }

    /// `sin(x) + cos(x) = √2`: the largest value there is, once.
    fn linear_with_root(
        &mut self,
        zero: &Expr,
        s: &Expr,
        c: &Expr,
    ) -> Result<Option<Both>, String> {
        let at =
            |x: Rat, y: Rat| put_in(zero, &[(s.clone(), quotient(x)), (c.clone(), quotient(y))]);
        let (o, i, z) = ((0, 1), (1, 1), (-1, 1));
        let points = [at(o, o), at(i, o), at(o, i), at(z, o), at(i, i)];
        let mut n = vec![];
        for p in &points {
            match self.value_of(p)? {
                Some(x) => n.push(x),
                None => return Ok(None),
            }
        }
        let near = |a: f64, b: f64| (a - b).abs() < 1e-10;
        let (a, b, c0) = (n[1] - n[0], n[2] - n[0], n[0]);
        // Only where it is linear and touches the largest value.
        if !near(n[3], c0 - a) || !near(n[4], a + b + c0) || !near(a.hypot(b), c0.abs()) {
            return Ok(None);
        }
        let turn = (-c0 * a).atan2(-c0 * b) / std::f64::consts::PI * 12.0;
        if !near(turn, turn.round()) {
            return Ok(None);
        }
        Ok(rat(turn.round() as i128, 12).map(|r| Both::Angles(vec![Angle::nice(r, 2)])))
    }

    /// `A·sin + B·cos + C = 0` by the tangent of half the angle.
    fn linear(&mut self, a: Rat, b: Rat, c: Rat) -> Result<Option<Both>, String> {
        let add = |x: Rat, y: Rat| rat(x.0 * y.1 + y.0 * x.1, x.1 * y.1);
        if c.0 == 0 {
            let Some(r) = over(b, a).and_then(|r| mul(r, (-1, 1))) else { return Ok(None) };
            return Ok(Some(Both::Angles(match r {
                (1, 1) => vec![Angle::nice((-3, 4), 1)],
                (-1, 1) => vec![Angle::nice((3, 4), 1)],
                r => match self.angles("tan", &quotient(r))? {
                    Some(all) => all,
                    None => return Ok(None),
                },
            })));
        }
        // `(C − B)·t² + 2·A·t + (B + C) = 0`
        let made = || {
            let (p, q, r) = (add(c, mul(b, (-1, 1))?)?, mul(a, (2, 1))?, add(b, c)?);
            if p.0 == 0 {
                return Some((true, vec![mul(over(r, q)?, (-1, 1))?]));
            }
            let d = add(mul(q, q)?, mul(mul(p, r)?, (-4, 1))?)?;
            let root = |n: i128| {
                let k = (n as f64).sqrt().round() as i128;
                (n >= 0 && k * k == n).then_some(k)
            };
            let d = (root(d.0)?, root(d.1)?);
            let at = |k: i128| over(add(mul(q, (-1, 1))?, mul(d, (k, 1))?)?, mul(p, (2, 1))?);
            let mut all = vec![at(1)?, at(-1)?];
            all.sort_by(|x, y| (y.0 * x.1).cmp(&(x.0 * y.1)));
            all.dedup();
            Some((false, all))
        };
        let Some((infinite, all)) = made() else { return Ok(None) };
        let mut out = vec![];
        if infinite {
            out.push(Angle::nice((-1, 1), 2));
        }
        for t in all {
            let Some(half) = self.angles("tan", &quotient(t))? else { return Ok(None) };
            out.extend(half.into_iter().filter_map(Angle::doubled));
        }
        Ok(Some(Both::Angles(out)))
    }

    /// `solve` for an unknown in exponents.
    pub(crate) fn solve_exponents(
        &mut self,
        e: &Expr,
        v: &Ident,
    ) -> Result<Option<Vec<Expr>>, String> {
        let mut powers = vec![];
        gather_powers(e, v, &mut powers);
        if powers.is_empty() {
            return Ok(None);
        }
        // `b^(m·x)`, each `b` a power of the smallest.
        let (mut lines, mut factors) = (vec![], vec![]);
        for p in &powers {
            let Expr::Apply { args, .. } = p else { return Ok(None) };
            let base = match strip(&args[0]) {
                Expr::Id { name, .. } if name.base == "e" => None,
                b => match with_number(b) {
                    Some(r) if r.1 == 1 && r.0 > 1 => Some(r.0),
                    _ => return Ok(None),
                },
            };
            let c = polynomial_with(&args[1], true).and_then(|s| coefficients(&s, v));
            let Some(c) = c.filter(|c| c.len() == 2) else { return Ok(None) };
            let (Some(n), Some(m)) = (as_number(&c[0]), as_number(&c[1])) else { return Ok(None) };
            // `2^(x + 1)` is `2·2^x`.
            let factor = match (n, base) {
                ((0, _), _) => whole(1),
                ((n, 1), Some(b)) if n.abs() <= 12 => {
                    let Some(p) = b.checked_pow(n.unsigned_abs() as u32) else { return Ok(None) };
                    quotient(if n < 0 { (1, p) } else { (p, 1) })
                }
                ((n, 1), None) if powers.len() > 1 => {
                    // `1/e` is a letter of its own: nothing below a line.
                    let name = if n < 0 { ONE_OVER_E } else { E };
                    Expr::apply(Op::Pow, [Expr::id(name), whole(n.abs())])
                }
                _ => return Ok(None),
            };
            factors.push(factor);
            lines.push((base, m));
        }
        let shifted = factors.iter().any(|f| *f != whole(1));
        let base = lines.iter().filter_map(|l| l.0).min();
        if lines.iter().any(|l| l.0.is_none()) != base.is_none() {
            return Ok(None);
        }
        for (b, m) in &mut lines {
            let (Some(own), Some(small)) = (*b, base) else { continue };
            let mut k = 1;
            let mut n = small;
            while n < own {
                n = n.saturating_mul(small);
                k += 1;
            }
            if n != own {
                return Ok(None);
            }
            (*b, *m) = (base, (m.0 * k, m.1));
        }
        // The unit all exponents are multiples of.
        let below = lines.iter().fold(1, |d, (_, m)| d / gcd(d, m.1) * m.1);
        let above = lines.iter().fold(0, |g, (_, m)| gcd(g, m.0 * (below / m.1)));
        let Some(unit) = rat(above, below) else { return Ok(None) };
        let unit = if lines.iter().all(|(_, m)| m.0 < 0) { (-unit.0, unit.1) } else { unit };
        let steps: Vec<i128> =
            lines.iter().filter_map(|(_, m)| over(*m, unit)).map(|r| r.0).collect();
        let letter = Expr::id(FUNCTION);
        let Expr::Id { name, .. } = &letter else { return Ok(None) };
        let pairs: Vec<(Expr, Expr)> = powers
            .iter()
            .zip(&steps)
            .zip(&factors)
            .map(|((p, k), f)| {
                let size = Expr::apply(Op::Pow, [letter.clone(), whole(k.abs())]);
                let size = if k.abs() == 1 { letter.clone() } else { size };
                let new = if *k < 0 { Expr::apply(Op::Div, [whole(1), size]) } else { size };
                let new = if *f == whole(1) {
                    new
                } else {
                    paren(Expr::apply(Op::Mult, [paren(f.clone()), new]))
                };
                (p.clone(), new)
            })
            .collect();
        let body = put_in(
            &exact(e),
            &pairs.iter().map(|(p, n)| (exact(p), n.clone())).collect::<Vec<_>>(),
        );
        // The number `e` alone under a name of its own.
        let body = put_in(&body, &[(Expr::id("e"), Expr::id(E))]);
        let has_unknown = system::mentions(&body, v);
        let lowest = steps.iter().copied().min().unwrap_or(0).min(0);
        if has_unknown {
            if lines.len() > 1 || shifted {
                return Ok(None);
            }
            return self.lambert(&body, v, name, base, unit);
        }
        let zero = times_letter(&body, &letter, -lowest);
        let Some(s) = as_zero(&zero) else { return Ok(None) };
        let Some(c) = coefficients(&s, name) else { return Ok(None) };
        let numbers: Option<Vec<Rat>> = c.iter().map(as_number).collect();
        // `e^x + e^(−x) = 3`
        if let Some([p, q, r]) = numbers.as_deref()
            && lowest < 0
            && base.is_none()
            && p.0.abs() == r.0.abs()
            && p.1 == r.1
            && q.0 != 0
            && unit == (1, 1)
        {
            let f = if p == r { "acosh" } else { "asinh" };
            let half = over(*q, *r).and_then(|x| mul(x, (-1, 2)));
            let Some(half) = half else { return Ok(None) };
            return Ok(Some(vec![Expr::call(output::function(f), [quotient(half)])]));
        }
        // `e^x = 0`
        if c.len() == 2 && c[0].is_empty() {
            return Ok(Some(vec![Expr::apply(Op::Neg, [Expr::id("∞")])]));
        }
        if c.len() < 3 && !shifted {
            return Ok(None);
        }
        if lowest < 0
            && base.is_none()
            && unit.1 == 1
            && let Some(c) = numbers.as_deref()
            && let Some(all) = of_two_powers(c, unit.0)
        {
            return Ok(Some(all));
        }
        let mut all = self.values(&zero, &letter)?;
        if c.len() == 3 && all.len() == 1 && !c[0].is_empty() {
            all.push(all[0].clone());
        }
        let ln = |e: Expr| Expr::call(output::function("ln"), [e]);
        let mut out = vec![];
        for u in all {
            let r = with_number(&u);
            if r == Some((0, 1)) {
                continue;
            }
            let own = base.map(|b| (b, 1));
            let x = match r {
                Some((1, 1)) => whole(0),
                Some(r) if Some(r) == own => quotient(rat(unit.1, unit.0).unwrap_or((1, 1))),
                None if base.is_none() && shifted => {
                    // `ln(3·e)` is `ln(3) + 1`.
                    let Some(x) = number_and_e(&u).filter(|_| unit == (1, 1)) else {
                        return Ok(None);
                    };
                    x
                }
                r => {
                    let top = match r {
                        Some((-1, 1)) => Expr::apply(Op::Mult, [Expr::id("π"), Expr::real("1i")]),
                        _ => ln(u),
                    };
                    let below = match (base, unit) {
                        (None, (1, 1)) => None,
                        (None, (k, 1)) if k > 1 => Some(whole(k)),
                        (Some(b), (1, 1)) => Some(ln(whole(b))),
                        (Some(b), (k, 1)) if k > 1 => {
                            Some(Expr::apply(Op::Mult, [whole(k), ln(whole(b))]))
                        }
                        _ => return Ok(None),
                    };
                    match below {
                        Some(b) => Expr::apply(Op::Div, [top, b]),
                        None => top,
                    }
                }
            };
            out.push(x);
        }
        Ok((!out.is_empty()).then_some(out))
    }

    /// `|x − 1| = 2` and `log(x) = 2`.
    pub(crate) fn solve_inside(
        &mut self,
        e: &Expr,
        v: &Ident,
    ) -> Result<Option<Vec<Expr>>, String> {
        fn find<'a>(e: &'a Expr, v: &Ident) -> Option<(&'a str, &'a Expr, &'a Expr)> {
            match e {
                Expr::Apply { op: Op::Abs, args } if system::mentions(&args[0], v) => {
                    Some(("abs", &args[0], e))
                }
                Expr::Call { .. } => function_of(e, v)
                    .filter(|(f, _)| matches!(*f, "abs" | "log"))
                    .map(|(f, a)| (f, a, e)),
                Expr::Parens(a) => find(a, v),
                Expr::Apply { args, .. } => args.iter().find_map(|a| find(a, v)),
                _ => None,
            }
        }
        let Some((f, inner, call)) = find(e, v) else { return Ok(None) };
        let letter = Expr::id(FUNCTION);
        let body = put_in(e, &[(call.clone(), letter.clone())]);
        if system::mentions(&body, v) {
            return Ok(None);
        }
        let mut out = vec![];
        for t in self.values(&body, &letter)? {
            let Some(r) = with_number(&t) else { return Ok(None) };
            let sides = match f {
                "abs" if r.0 > 0 => vec![quotient(r), quotient((-r.0, r.1))],
                "abs" if r.0 == 0 => vec![whole(0)],
                "abs" => continue,
                _ if r.1 != 1 || r.0.abs() > 30 => return Ok(None),
                _ => {
                    let p = 10i128.pow(r.0.unsigned_abs() as u32);
                    vec![quotient(if r.0 < 0 { (1, p) } else { (p, 1) })]
                }
            };
            for side in sides {
                let equation = Expr::apply(Op::Equal, [inner.clone(), side]);
                match self.evaluate(&equation, &Task::Solve(Some(v.clone())))? {
                    Expr::Sequence(all) => out.extend(all),
                    one => out.push(one),
                }
            }
        }
        Ok((!out.is_empty()).then_some(out))
    }

    /// What of `all` solves an equation with roots of the unknown: squaring adds solutions.
    pub(crate) fn that_solve(&mut self, e: &Expr, v: &Ident, all: Vec<Expr>) -> Vec<Expr> {
        fn has_root(e: &Expr, v: &Ident) -> bool {
            match e {
                Expr::Apply { op: Op::Sqrt | Op::NthRoot, .. } => system::mentions(e, v),
                Expr::Apply { op: Op::Pow, args } => {
                    system::mentions(&args[0], v) && with_number(&args[1]).is_some_and(|k| k.1 != 1)
                        || has_root(&args[0], v)
                }
                Expr::Parens(a) => has_root(a, v),
                Expr::Apply { args, .. } => args.iter().any(|a| has_root(a, v)),
                _ => false,
            }
        }
        if !has_root(e, v) || all.len() < 2 {
            return all;
        }
        let zero = match e {
            Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
                Expr::apply(Op::Minus, [paren(args[0].clone()), paren(args[1].clone())])
            }
            e => e.clone(),
        };
        let solves = |x: &Expr| {
            let y = roots::number(&put_in(&zero, &[(id(v), x.clone())]));
            y.is_none_or(|y| y.re.hypot(y.im) < 1e-9)
        };
        let kept: Vec<Expr> = all.iter().filter(|x| solves(x)).cloned().collect();
        if kept.is_empty() { all } else { kept }
    }

    /// `LambertW` of a number as a number.
    pub(crate) fn without_lambert(&mut self, e: &Expr) -> Result<Expr, String> {
        Ok(match e {
            Expr::Call { func, args } if matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "LambertW") =>
            {
                let inner = self.without_lambert(&args[0])?;
                let mut names = Names::default();
                let text = names.translate(&inner)?;
                if names.any() {
                    return Ok(e.clone());
                }
                match self.raw(&format!(
                    "(digits(45); output(convert(lambertW(numeric({text})))@String))"
                )) {
                    Ok(s) if output::is_decimal(&s) => {
                        Expr::Real(output::rounded(&output::decimal(&s), 36))
                    }
                    _ => e.clone(),
                }
            }
            Expr::Parens(a) => paren(self.without_lambert(a)?),
            Expr::Apply { op, args } => {
                let args =
                    args.iter().map(|a| self.without_lambert(a)).collect::<Result<_, _>>()?;
                Expr::Apply { op: *op, args }
            }
            e => e.clone(),
        })
    }

    /// `A·b^(k·x) + s·x + t = 0`, `x·e^x = c` and `x^n = B·b^x`, the power under the name `power`.
    fn lambert(
        &mut self,
        body: &Expr,
        v: &Ident,
        power: &Ident,
        base: Option<i128>,
        k: Rat,
    ) -> Result<Option<Vec<Expr>>, String> {
        let made = || {
            let s = as_zero(body)?;
            let c = coefficients(&s, power).filter(|c| c.len() == 2)?;
            let (free, with) = (coefficients(&c[0], v), coefficients(&c[1], v)?);
            let free = free.unwrap_or_default();
            let w = |arg: Expr| {
                let e = Expr::call(output::function("LambertW"), [arg]);
                (format!("{LAST}{e}"), e)
            };
            // `x·e^x = c`
            if with.len() == 2 {
                if !with[0].is_empty() || free.len() > 1 || base.is_some() || k != (1, 1) {
                    return None;
                }
                let front = as_number(&with[1]).filter(|r| *r == (1, 1) || *r == (-1, 1))?;
                let c = scaled(free.first().unwrap_or(&Sum::new()), (-front.0, 1))?;
                if c.is_empty() {
                    return Some(vec![whole(0)]);
                }
                let e = Factors::from([(Atom::Name(E.into()), 1)]);
                if c.len() == 1 && c.get(&e) == Some(&(1, 1)) {
                    return Some(vec![whole(1)]);
                }
                return Some(vec![w(back_to_e(fraction(&c, &one_sum())?)).1]);
            }
            let front = with.first().filter(|_| with.len() == 1)?.clone();
            let ln = |b: i128| Expr::call(output::function("ln"), [whole(b)]);
            let log = "\u{f8f8}ln";
            let powers = |n: &str| Factors::from([(Atom::Name(n.into()), 1)]);
            // `x^n = B·b^(k·x)`
            if free.len() > 2 {
                let n = free.len() - 1;
                if free[..n].iter().any(|s| !s.is_empty()) || n > 4 {
                    return None;
                }
                let (lead, a) = (as_number(&free[n])?, as_number(&front)?);
                let b = mul(over(a, lead)?, (-1, 1))?;
                return power_and_exponent(n, b, k, base, lead.0 < 0);
            }
            let [t, s] = free.as_slice() else { return None };
            if s.len() != 1 {
                return None;
            }
            // One product each: `s` goes below.
            let (sf, sr) = s.iter().next()?;
            let under: Factors = sf.iter().map(|(a, k)| (a.clone(), -k)).collect();
            let by = |x: &Sum, r: Rat| plain::times(x, &under, over(r, *sr)?);
            let shift = by(t, (-1, 1))?;
            let mut hidden = Hidden::new();
            if let Some(b) = base {
                hidden.push((log.into(), ln(b)));
            }
            // `(A·k/s)·e^(k·shift)`
            let mut arg = by(&front, k)?;
            let mut exponent = scaled(&shift, k)?;
            if base.is_some() {
                arg = plain::times(&arg, &powers(log), (1, 1))?;
                exponent = plain::times(&exponent, &powers(log), (1, 1))?;
            }
            if !exponent.is_empty() {
                let below = exponent.values().all(|r| r.0 < 0);
                let size = if below { scaled(&exponent, (-1, 1))? } else { exponent };
                let shown = put_back(fraction(&size, &one_sum())?, &hidden, false);
                let e = if shown == whole(1) {
                    Expr::id("e")
                } else {
                    Expr::apply(Op::Pow, [Expr::id("e"), shown])
                };
                let name = "\u{f8f9}e";
                hidden.push((name.into(), e));
                let f = Factors::from([(Atom::Name(name.into()), if below { -1 } else { 1 })]);
                arg = plain::times(&arg, &f, (1, 1))?;
            }
            let (name, call) = w(put_back(one_product(&arg)?, &hidden, false));
            hidden.push((name.clone(), call));
            // `(shift·ln(b)·k − W)/(k·ln(b))`
            let mut above = shift;
            let mut under = one_sum();
            if base.is_some() {
                above = plain::times(&above, &powers(log), (1, 1))?;
                under = plain::times(&under, &powers(log), (1, 1))?;
            }
            let w = named(&name, over((-1, 1), k)?);
            above = plain::add(&above, &w, 1)?;
            Some(vec![put_back(fraction(&above, &under)?, &hidden, false)])
        };
        Ok(made())
    }

    /// A root of an equation in one unknown that no formula gives: 0 if it is one, else what Newton's
    /// method finds.
    pub(crate) fn number_that_solves(
        &mut self,
        e: &Expr,
        v: &Ident,
        near: Option<f64>,
    ) -> Result<Option<Expr>, String> {
        let zero = match e {
            Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
                Expr::apply(Op::Minus, [paren(args[0].clone()), paren(args[1].clone())])
            }
            e => e.clone(),
        };
        let x = id(v);
        let f = |at: f64| {
            let n = Expr::real(format!("{:.17}", at.abs()));
            let n = if at < 0.0 { paren(Expr::apply(Op::Neg, [n])) } else { n };
            roots::real(&put_in(&zero, &[(x.clone(), n)])).filter(|y| y.is_finite())
        };
        if near.is_none() && f(0.0).is_some_and(|y| y.abs() < 1e-14) {
            return Ok(Some(whole(0)));
        }
        let newton = |start: f64| -> Option<f64> {
            let mut at = start;
            for _ in 0..200 {
                let y = f(at)?;
                let h = 1e-6 * at.abs().max(1.0);
                let slope = (f(at + h)? - f(at - h)?) / (2.0 * h);
                let next = at - y / slope;
                if !next.is_finite() || next.abs() > 1e6 {
                    return None;
                }
                if (next - at).abs() <= 1e-9 * next.abs().max(1e-3) {
                    return Some(next);
                }
                at = next;
            }
            None
        };
        let starts: Vec<f64> = match near {
            Some(x) => vec![x],
            None => vec![0.65, 1.0, 2.0, 0.3, -0.65, 5.0, -2.0, 10.0, 30.0, -10.0, 100.0],
        };
        let Some(at) = starts.into_iter().find_map(newton) else { return Ok(None) };
        self.refined(&zero, v, at).map(Some)
    }

    /// The same for what is left of two equations, with the other unknown, which is `formula`. Here
    /// Newton's method may leave the real numbers, if not `real_only`.
    pub(crate) fn pair_that_solves(
        &mut self,
        e: &Expr,
        v: &Ident,
        formula: &Expr,
        real_only: bool,
    ) -> Result<Option<(Expr, Expr)>, String> {
        let zero = match e {
            Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
                Expr::apply(Op::Minus, [paren(args[0].clone()), paren(args[1].clone())])
            }
            e => e.clone(),
        };
        let x = id(v);
        type C = (f64, f64);
        let f = |(re, im): C| -> Option<C> {
            let n = |v: f64, i: &str| {
                let n = Expr::real(format!("{:.17}{i}", v.abs()));
                if v < 0.0 { paren(Expr::apply(Op::Neg, [n])) } else { n }
            };
            let at = match im {
                0.0 => n(re, ""),
                _ => paren(Expr::apply(Op::Plus, [n(re, ""), n(im, "i")])),
            };
            let y = roots::number(&put_in(&zero, &[(x.clone(), at)]))?;
            (y.re.is_finite() && y.im.is_finite()).then_some((y.re, y.im))
        };
        let div = |(a, b): C, (c, d): C| {
            let m = c * c + d * d;
            ((a * c + b * d) / m, (b * c - a * d) / m)
        };
        let newton = |start: C| -> Option<C> {
            let mut at = start;
            for _ in 0..100 {
                let y = f(at).filter(|y| !real_only || y.1 == 0.0)?;
                if y == (0.0, 0.0) {
                    return Some(at);
                }
                let h = 1e-6 * at.0.hypot(at.1).max(1.0);
                let (p, m) = (f((at.0 + h, at.1))?, f((at.0 - h, at.1))?);
                let slope = ((p.0 - m.0) / (2.0 * h), (p.1 - m.1) / (2.0 * h));
                let step = div(y, slope);
                let next = (at.0 - step.0, at.1 - step.1);
                if !(next.0.is_finite() && next.1.is_finite()) || next.0.hypot(next.1) > 1e6 {
                    return None;
                }
                if step.0.hypot(step.1) <= 1e-9 * next.0.hypot(next.1).max(1e-3) {
                    return Some(next);
                }
                at = next;
            }
            None
        };
        // The complex ones as recorded: without a real solution, and where a logarithm leads away.
        let starts = [
            (0.65, 0.0),
            (1.0, 0.0),
            (2.0, 0.0),
            (0.3, 0.0),
            (-0.65, 0.0),
            (5.0, 0.0),
            (0.95, 0.1),
        ];
        let zero_fits = f((0.0, 0.0)).is_some_and(|y| y.0.hypot(y.1) < 1e-14).then_some((0.0, 0.0));
        let Some(mut at) = zero_fits.or_else(|| starts.into_iter().find_map(newton)) else {
            return Ok(None);
        };
        if at.1.abs() < 1e-9 * at.0.abs().max(1e-3) {
            at.1 = 0.0;
        }
        let near = at.0.round();
        if at.1 == 0.0
            && (at.0 - near).abs() < 1e-8
            && f((near, 0.0)).is_some_and(|y| y.0.abs() < 1e-14)
        {
            at.0 = near;
        }
        let mut names = Names::default();
        let text = names.translate(&zero)?;
        let x = names.name(v);
        let other = names.translate(formula)?;
        let part = |v: f64, i: &str| {
            let n = Expr::Real(format!("{:.15}{i}", v.abs()));
            if v < 0.0 { paren(Expr::apply(Op::Neg, [n])) } else { n }
        };
        let mut now = match at.1 {
            0.0 => part(at.0, ""),
            im => Expr::apply(Op::Plus, [part(at.0, ""), part(im, "i")]),
        };
        // Worked out with floating numbers: roots of long fractions take FriCAS too long.
        let floating = |s: &str| {
            [(x.as_str(), "xx"), ("%e", "ee"), ("%pi", "pp"), ("%i", "ii")]
                .iter()
                .fold(s.to_owned(), |s, (old, new)| s.replace(old, new))
        };
        let slope = self
            .raw(&format!("output(unparse((D(({text})::Expression(Integer), {x}))::InputForm))"))?;
        let next = format!("xx - ({})/({})", floating(&text), floating(slope.trim_matches('"')));
        let mut worked_out = |now: &Expr, of: &str| -> Result<(String, String), String> {
            let now = floating(&Names::default().translate(now)?);
            let got = self.raw(&format!(
                "(digits(45); ii := complex(0, 1)::Complex(Float); ee := exp(1)::Complex(Float); \
                 pp := %pi::Complex(Float); xx := ({now})::Complex(Float); \
                 zz := ({of})::Complex(Float); \
                 output(concat([convert(real zz)@String, \",\", convert(imag zz)@String])))"
            ))?;
            let (re, im) = got.trim_matches('"').split_once(',').ok_or("FriCAS: keine Zahl")?;
            Ok((output::decimal(re), output::decimal(im)))
        };
        let complex = |(re, im): (String, String), digits: usize| -> Expr {
            let size = |s: &str| s.parse::<f64>().unwrap_or(0.0).abs();
            let least = 1e-25 * size(&re).hypot(size(&im)).max(1e-3);
            let part = |s: &str, i: &str| {
                let n = output::rounded(s.trim_start_matches('-'), digits);
                let n = if n.contains('.') || i == "i" { n } else { format!("{n}.0") };
                Expr::Real(format!("{n}{i}"))
            };
            let below = |s: &str| s.starts_with('-');
            let first =
                if below(&re) { Expr::apply(Op::Neg, [part(&re, "")]) } else { part(&re, "") };
            match (size(&re) > least, size(&im) > least) {
                (false, false) => Expr::real("0.0"),
                (true, false) => first,
                (false, true) if below(&im) => Expr::apply(Op::Neg, [part(&im, "i")]),
                (false, true) => part(&im, "i"),
                _ => Expr::apply(
                    if below(&im) { Op::Minus } else { Op::Plus },
                    [first, part(&im, "i")],
                ),
            }
        };
        for _ in 0..2 {
            now = complex(worked_out(&now, &next)?, 38);
        }
        let b = worked_out(&now, &floating(&other))?;
        let a = worked_out(&now, "xx")?;
        Ok(Some((complex(a, DIGITS as usize), complex(b, DIGITS as usize))))
    }

    /// The root next to `at` with all digits.
    fn refined(&mut self, zero: &Expr, v: &Ident, at: f64) -> Result<Expr, String> {
        let mut names = Names::default();
        let text = names.translate(&with_exponentials(zero, v))?;
        let x = names.name(v);
        let mut now = format!("{at:.12}");
        for _ in 0..2 {
            let got = self.raw(&format!(
                "(digits(40); xx := {}; f0 := ({text})::Expression(Integer); \
                 ff := numeric(eval(f0, {x} = xx::Expression(Integer))); \
                 gg := numeric(eval(D(f0, {x}), {x} = xx::Expression(Integer))); \
                 output(convert(xx::Float - ff/gg)@String))",
                crate::input::rational(&now)?
            ))?;
            if !output::is_decimal(&got) {
                return Err("Keine Lösung gefunden.".into());
            }
            now = output::rounded(&output::decimal(&got), 30);
        }
        let n = output::rounded(&now, DIGITS as usize);
        Ok(Expr::Real(if n.contains('.') { n } else { format!("{n}.0") }))
    }
}

/// `a·e^(−m·x) + b·e^(n·x) = 0`: `(ln(−a) − ln(b))/(m + n)`, but the roots one by one where they are
/// fractions (`c` is by powers of `e^(unit·x)`).
fn of_two_powers(c: &[Rat], unit: i128) -> Option<Vec<Expr>> {
    let n = c.len() - 1;
    if (1..n).any(|k| c[k].0 != 0) || c[0].1 != 1 || c[n].1 != 1 {
        return None;
    }
    let ln = |k: i128| Expr::call(output::function("ln"), [whole(k)]);
    let (a, b) = (c[0].0.checked_neg()?, c[n].0);
    let r = rat(a, b)?;
    let square = |n: i128| (1..=n).take_while(|k| k * k <= n).find(|k| k * k == n);
    if n == 2 && r.0 > 0 && r != (1, 1) {
        if let (Some(1), Some(q)) = (square(r.0), square(r.1)) {
            let over_unit = |e: Expr| {
                let e = Expr::apply(Op::Neg, [e]);
                if unit == 1 { e } else { Expr::apply(Op::Div, [e, whole(unit)]) }
            };
            return Some(vec![over_unit(ln(q)), over_unit(ln(-q))]);
        }
        if square(r.0).is_some() && square(r.1).is_some() {
            return None;
        }
    }
    if r == (1, 1) {
        return None;
    }
    // `ln(1)` is nothing, `ln(−1)` is `π·i`.
    let part = |k: i128| match k {
        1 => None,
        -1 => Some(Expr::apply(Op::Mult, [Expr::id("π"), Expr::real("1i")])),
        k => Some(ln(k)),
    };
    let above = match (part(a), part(b)) {
        (Some(a), None) => a,
        (None, Some(b)) => crate::plain::negated(b),
        (Some(a), Some(i)) if b == -1 => Expr::apply(Op::Plus, [crate::plain::negated(i), a]),
        (Some(a), Some(b)) => Expr::apply(Op::Minus, [a, b]),
        (None, None) => return None,
    };
    let below = i128::try_from(n).ok()?.checked_mul(unit)?;
    Some(vec![Expr::apply(Op::Div, [above, whole(below)])])
}

/// `x^x` and `2^x` as `e^(x·ln(x))`: at a fraction with many digits FriCAS works out the root such a
/// power is with too few digits.
fn with_exponentials(e: &Expr, v: &Ident) -> Expr {
    match e {
        Expr::Apply { op: Op::Pow, args } if args.len() == 2 && system::mentions(&args[1], v) => {
            let base = with_exponentials(&args[0], v);
            let exponent = paren(with_exponentials(&args[1], v));
            if matches!(strip(&base), Expr::Id { name, .. } if name.base == "e") {
                return Expr::apply(Op::Pow, [base, exponent]);
            }
            let ln = Expr::call(output::function("ln"), [strip(&base).clone()]);
            let exponent = paren(Expr::apply(Op::Mult, [exponent, ln]));
            Expr::apply(Op::Pow, [Expr::id("e"), exponent])
        }
        Expr::Apply { op, args } => {
            Expr::apply(*op, args.iter().map(|a| with_exponentials(a, v)).collect::<Vec<_>>())
        }
        Expr::Parens(a) => paren(with_exponentials(a, v)),
        e => e.clone(),
    }
}

/// What sine and cosine together come to.
enum Both {
    Angles(Vec<Angle>),
    Doubled(Vec<Angle>),
}

/// How the letter `e` is called in a polynomial, where it is a number.
const E: &str = "\u{f8fa}e";
const ONE_OVER_E: &str = "\u{f8fa}o";

fn back_to_e(e: Expr) -> Expr {
    put_in(&e, &[(Expr::id(E), Expr::id("e"))])
}

/// `ln(r·e^k)` in pieces.
fn number_and_e(u: &Expr) -> Option<Expr> {
    // `3/e` and `3·e` as they come out with either letter.
    let (top, below) = match strip(u) {
        Expr::Apply { op: Op::Div, args } if args.len() == 2 => (&args[0], Some(&args[1])),
        u => (u, None),
    };
    let part = |e: &Expr| -> Option<(Rat, i128)> {
        let s = polynomial_with(e, true).filter(|s| s.len() == 1)?;
        let (f, r) = s.iter().next()?;
        let k = match f.iter().next() {
            None => 0,
            Some((Atom::Name(n), k)) if f.len() == 1 && n == E => i128::from(*k),
            Some((Atom::Name(n), k)) if f.len() == 1 && n == ONE_OVER_E => -i128::from(*k),
            _ => return None,
        };
        Some((*r, k))
    };
    let (mut r, mut k) = part(top)?;
    if let Some(below) = below {
        let (below, j) = part(below)?;
        (r, k) = (over(r, below)?, k - j);
    }
    if r.0 <= 0 || k == 0 {
        return None;
    }
    if r == (1, 1) {
        return Some(quotient((k, 1)));
    }
    let ln = Expr::call(output::function("ln"), [quotient(r)]);
    Some(Expr::apply(if k < 0 { Op::Minus } else { Op::Plus }, [ln, whole(k.abs())]))
}

fn text(e: &Expr) -> String {
    if let Expr::Id { name, .. } = e { name.base.clone() } else { String::new() }
}

pub(crate) fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

pub(crate) fn quotient(r: Rat) -> Expr {
    let size = whole(r.0.abs());
    let e = if r.1 == 1 { size } else { Expr::apply(Op::Div, [size, whole(r.1)]) };
    if r.0 < 0 { Expr::apply(Op::Neg, [e]) } else { e }
}

/// One product over another; the minus goes over the line if something but a number is there.
fn one_product(s: &Sum) -> Option<Expr> {
    let (f, r) = s.iter().next().filter(|_| s.len() == 1)?;
    let e = plain::show_product(f, (r.0.checked_abs()?, r.1))?;
    if r.0 > 0 {
        return Some(e);
    }
    Some(match e {
        Expr::Apply { op: Op::Div, args } if f.values().any(|k| *k > 0) => {
            Expr::apply(Op::Div, [plain::negated(args[0].clone()), args[1].clone()])
        }
        e => plain::negated(e),
    })
}

/// `x^n = B·b^(k·x)`: `−(n·W(−ω·B^(1/n)·k·ln(b)/n))/(k·ln(b))` for every `n`-th root of 1.
fn power_and_exponent(
    n: usize,
    b: Rat,
    k: Rat,
    base: Option<i128>,
    turned: bool,
) -> Option<Vec<Expr>> {
    let count = n as i128;
    if k.0.abs() != 1 || k.1 != 1 || b.0 <= 0 {
        return None;
    }
    let ln = |b: i128| Expr::call(output::function("ln"), [whole(b)]);
    let args: Vec<Expr> = if let Some(base) = base {
        if n != 2 || b != (1, 1) {
            return None;
        }
        let half = |minus: bool| {
            let l = if minus { Expr::apply(Op::Neg, [ln(base)]) } else { ln(base) };
            Expr::apply(Op::Div, [l, whole(2)])
        };
        vec![half(k.0 > 0), half(k.0 < 0)]
    } else {
        crate::radicals::roots_over(count.try_into().ok()?, b, k.0 > 0)?
    };
    let args = if turned { args.into_iter().rev().collect() } else { args };
    let shown = args.into_iter().map(|a| {
        let w = Expr::call(output::function("LambertW"), [a]);
        let e = Expr::apply(Op::Mult, [whole(count), w]);
        let e = if k.0 > 0 { plain::negated(e) } else { e };
        match base {
            Some(b) => Expr::apply(Op::Div, [e, ln(b)]),
            None => e,
        }
    });
    Some(shown.collect())
}

/// Every decimal as a fraction.
pub(crate) fn exact(e: &Expr) -> Expr {
    let all = |v: &[Expr]| v.iter().map(exact).collect::<Vec<_>>();
    match e {
        Expr::Real(s) if s.contains('.') => match plain::decimal(s) {
            Some(r) if r.1 == 1 => quotient(r),
            Some(r) => paren(quotient(r)),
            None => e.clone(),
        },
        Expr::Parens(a) => paren(exact(a)),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
        e => e.clone(),
    }
}

fn replace_calls(e: &Expr, pairs: &[(Expr, Expr)]) -> Expr {
    let same = |a: &Expr, b: &Expr| match (a, b) {
        (Expr::Call { func: f, args: a }, Expr::Call { func: g, args: b }) => {
            matches!((f.as_ref(), g.as_ref()), (Expr::Id { name: x, .. }, Expr::Id { name: y, .. }) if x == y)
                && a.iter().map(strip).eq(b.iter().map(strip))
        }
        _ => false,
    };
    if let Some((_, new)) = pairs.iter().find(|(old, _)| same(old, e)) {
        return match new {
            Expr::Id { .. } => new.clone(),
            e => paren(e.clone()),
        };
    }
    match e {
        Expr::Parens(a) => paren(replace_calls(a, pairs)),
        Expr::Apply { op, args } => {
            Expr::Apply { op: *op, args: args.iter().map(|a| replace_calls(a, pairs)).collect() }
        }
        e => e.clone(),
    }
}

/// `s − s/c = 0` as `s·c − s = 0`.
fn without_cosine_below(e: &Expr, c: &Expr) -> Expr {
    fn has_below(e: &Expr, c: &Expr) -> bool {
        match e {
            Expr::Parens(a) => has_below(a, c),
            Expr::Apply { op: Op::Div, args } if strip(&args[1]) == c => true,
            Expr::Apply { args, .. } => args.iter().any(|a| has_below(a, c)),
            _ => false,
        }
    }
    fn times(e: &Expr, c: &Expr) -> Expr {
        match e {
            Expr::Parens(a) => paren(times(a, c)),
            Expr::Apply { op: op @ (Op::Plus | Op::Minus | Op::Neg), args } => {
                Expr::Apply { op: *op, args: args.iter().map(|a| times(a, c)).collect() }
            }
            Expr::Apply { op: Op::Div, args } if strip(&args[1]) == c => args[0].clone(),
            Expr::Apply { op: Op::Mult, args } if has_below(&args[1], c) => {
                Expr::apply(Op::Mult, [args[0].clone(), times(&args[1], c)])
            }
            Expr::Apply { op: Op::Mult, args } if has_below(&args[0], c) => {
                Expr::apply(Op::Mult, [times(&args[0], c), args[1].clone()])
            }
            e => Expr::apply(Op::Mult, [e.clone(), c.clone()]),
        }
    }
    if has_below(e, c) { times(e, c) } else { e.clone() }
}

/// With `1 − other²` for every square of `one`.
fn other_way(s: &Sum, one: &Atom, other: &Atom) -> Option<Sum> {
    let mut out = Sum::new();
    for (f, r) in s {
        let mut f = f.clone();
        let k = f.remove(one).unwrap_or(0) / 2;
        let mut part = Sum::from([(f, *r)]);
        for _ in 0..k {
            let square = plain::times(&part, &Factors::from([(other.clone(), 2)]), (1, 1))?;
            part = plain::add(&part, &square, -1)?;
        }
        out = plain::add(&out, &part, 1)?;
    }
    Some(out)
}

fn gather_powers(e: &Expr, v: &Ident, out: &mut Vec<Expr>) {
    match e {
        Expr::Apply { op: Op::Pow, args } if system::mentions(&args[1], v) => {
            if !out.contains(e) {
                out.push(e.clone());
            }
        }
        Expr::Parens(a) => gather_powers(a, v, out),
        Expr::Apply { args, .. } => args.iter().for_each(|a| gather_powers(a, v, out)),
        _ => {}
    }
}

/// Every product of `e` times `letter^k`, one below a fraction line cancelled.
fn times_letter(e: &Expr, letter: &Expr, k: i128) -> Expr {
    if k == 0 {
        return e.clone();
    }
    let go = |e: &Expr| times_letter(e, letter, k);
    match e {
        Expr::Parens(a) => paren(go(a)),
        Expr::Apply { op: op @ (Op::Plus | Op::Minus | Op::Neg | Op::Equal), args } => {
            Expr::Apply { op: *op, args: args.iter().map(go).collect() }
        }
        Expr::Apply { op: Op::Mult, args } if !matches!(strip(&args[1]), e if e == letter) => {
            // `3·(1/T)`
            let below = |e: &Expr| matches!(strip(e), Expr::Apply { op: Op::Div, args } if args[0] == whole(1));
            if below(&args[1]) {
                Expr::apply(Op::Mult, [args[0].clone(), go(&args[1])])
            } else {
                Expr::apply(Op::Mult, [e.clone(), power_of(letter, k)])
            }
        }
        Expr::Apply { op: Op::Div, args } if args[0] == whole(1) => {
            let j = match strip(&args[1]) {
                x if x == letter => 1,
                Expr::Apply { op: Op::Pow, args } if args[0] == *letter => {
                    with_number(&args[1]).map_or(0, |r| r.0)
                }
                _ => 0,
            };
            if j == k { whole(1) } else { power_of(letter, k - j) }
        }
        e => Expr::apply(Op::Mult, [e.clone(), power_of(letter, k)]),
    }
}

fn power_of(letter: &Expr, k: i128) -> Expr {
    if k == 1 { letter.clone() } else { Expr::apply(Op::Pow, [letter.clone(), whole(k)]) }
}

/// The solutions of families that fit `fits`, each moved by whole periods to the nearest one that does; of
/// two that a sine gives the second comes first.
pub(crate) fn fitting(
    all: &[Family],
    mut fits: impl FnMut(&Expr) -> Result<bool, String>,
) -> Result<Vec<Expr>, String> {
    let mut out = vec![];
    for f in all {
        let mut shifts = vec![0i128];
        if f.period.0 != 0 {
            shifts.extend((1..=40).flat_map(|k| [k, -k]));
        }
        for k in shifts {
            let Some(e) = f.shifted(k) else { continue };
            if fits(&e)? {
                out.push(e);
                break;
            }
        }
    }
    Ok(out)
}

/// As shown.
pub(crate) fn shown(all: &[Family]) -> Option<Vec<Expr>> {
    all.iter().map(Family::shown).collect()
}

/// Two families of a sine: `π/6` and `(5·π)/6`.
pub(crate) fn of_a_sine(all: &[Family]) -> bool {
    let pi = Factors::from([(Atom::Name("π".into()), 1)]);
    let [a, b] = all else { return false };
    let sum = plain::add(&a.sum, &b.sum, 1);
    sum.and_then(|s| s.get(&pi).copied()) == Some((1, 1))
}
