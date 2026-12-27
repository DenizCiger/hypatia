//! Derivatives and integrals with several names as Mathcad writes them: `2·a·x + b`,
//! `a·x³/3 + b·x²/2`, `(a·x + 1)·e^(a·x)`, as recorded (recordings, calculus.txt).

use crate::plain::{self, Factors, Rat, Sum, polynomial, rat, show, show_product, times};
use crate::simplest::{Hidden, by_denominator, gcd, is_one, joined_terms, put_back, whole_numbers};
use crate::{Fricas, Names};
use hypatia_model::{Expr, Op};

/// Operations in one product, a power being one.
fn term_cost(f: &Factors, r: Rat) -> usize {
    let number = usize::from(r.0.abs() != 1 || f.is_empty());
    let powers = f.values().filter(|k| k.abs() != 1).count();
    (number + f.len()).saturating_sub(1) + powers + usize::from(r.1 != 1)
}

fn sum_cost(s: &Sum) -> usize {
    s.iter().map(|(f, r)| term_cost(f, *r) + 1).sum::<usize>().saturating_sub(1)
}

/// What all products of `s` have in common, with the number, and the rest.
fn common(s: &Sum) -> Option<(Factors, Rat, Sum)> {
    let (first, _) = s.iter().next()?;
    let mut all = first.clone();
    let mut number = 0i128;
    for (f, r) in s {
        all.retain(|a, k| {
            *k = (*k).min(f.get(a).copied().unwrap_or(0));
            *k > 0
        });
        number = gcd(number, r.0);
    }
    let below: Factors = all.iter().map(|(a, k)| (a.clone(), -k)).collect();
    let rest = times(s, &below, rat(1, number)?)?;
    Some((all, (number, 1), rest))
}

/// `n/d` without its minus, which goes in front of a number (`−(1/x²)`) but stays with a letter
/// (`(−a)/x²`).
fn fraction(n: Expr, minus: bool, number: bool, d: Option<Expr>) -> (bool, Expr) {
    let Some(d) = d else { return (minus, n) };
    if minus && !number {
        return (false, Expr::apply(Op::Div, [plain::negated(n), d]));
    }
    (minus, Expr::apply(Op::Div, [n, d]))
}

fn positive(s: &Sum) -> Option<(bool, Sum)> {
    let minus = s.len() == 1 && s.values().all(|r| r.0 < 0);
    Some((minus, if minus { times(s, &Factors::new(), (-1, 1))? } else { s.clone() }))
}

/// `n/d` in one piece.
fn one_piece(n: &Sum, d: &Sum) -> Option<Expr> {
    let (minus, n) = positive(n)?;
    let number = n.keys().all(Factors::is_empty);
    let below = if is_one(d) { None } else { Some(show(d)?) };
    let (minus, e) = fraction(show(&n)?, minus, number, below);
    Some(if minus { plain::negated(e) } else { e })
}

impl Fricas {
    /// The answer `got` to a derivative (or, with `integral`, an integral); `None` if it has a form not
    /// covered here.
    pub(crate) fn calculus_form(
        &mut self,
        got: &Expr,
        integral: bool,
    ) -> Result<Option<Expr>, String> {
        let mut seen = Hidden::new();
        let Some(body) = self.letters(got, false, &mut seen)? else { return Ok(None) };
        // `a·ln(2)`
        let body = later(body, &mut seen);
        let mut names = Names::default();
        let text = names.translate(&body)?;
        let f = format!("(({text})::Expression(Integer))");
        let parts = self.ask(
            &format!("[numer{f}::Expression(Integer), denom{f}::Expression(Integer)]"),
            &names,
        )?;
        let Expr::Sequence(parts) = parts else { return Ok(None) };
        let [n, d] = parts.as_slice() else { return Ok(None) };
        let (Some(n), Some(d)) = (polynomial(n), polynomial(d)) else { return Ok(None) };
        let Some((n, d)) = whole_numbers(&n, &d) else { return Ok(None) };
        let shown = if d.len() == 1 && n.len() > 1 {
            self.over_one_product(&n, &d, integral)?
        } else {
            one_piece(&n, &d)
        };
        Ok(shown.map(|e| exponents(put_back(e, &seen, false))))
    }

    fn over_one_product(
        &mut self,
        n: &Sum,
        d: &Sum,
        integral: bool,
    ) -> Result<Option<Expr>, String> {
        let letters_below = d.keys().any(|f| !f.is_empty());
        let Some(mut groups) = by_denominator(n, d) else { return Ok(None) };
        if integral {
            groups = whole_ones_together(groups);
        }
        // `(−(b·x) − 2·a)/x³`, but `b + a/x`.
        let with_letters = groups.iter().filter(|(_, d)| d.keys().any(|f| !f.is_empty())).count();
        if letters_below && with_letters > 1 {
            return Ok(one_piece(n, d));
        }
        if !integral {
            if is_one(d) {
                return Ok(show(n));
            }
            return Ok(taken_apart_sum(&groups, false).map(|(_, e)| e));
        }
        let Some((cost, split)) = taken_apart_sum(&groups, true) else { return Ok(None) };
        let Some((f, number, rest)) = common(n) else { return Ok(Some(split)) };
        let below = usize::from(!is_one(d));
        // `(a·x²·(2·x + 3))/6` if that is shorter.
        if !f.is_empty() && rest.len() > 1 {
            let front = term_cost(&f, number);
            if front + 1 + sum_cost(&rest) + below < cost {
                let product = || {
                    let sum = Expr::Parens(Box::new(plain::under_root_of(&rest)?));
                    let e = Expr::apply(Op::Mult, [show_product(&f, number)?, sum]);
                    if is_one(d) { Some(e) } else { Some(Expr::apply(Op::Div, [e, show(d)?])) }
                };
                return Ok(product());
            }
        }
        Ok(Some(split))
    }
}

/// `b·d − a·d` beside fractions is `(b − a)·d`.
fn whole_ones_together(groups: Vec<(Sum, Sum)>) -> Vec<(Sum, Sum)> {
    let (whole, mut others): (Vec<_>, Vec<_>) =
        groups.iter().cloned().partition(|(_, d)| is_one(d));
    let all: Sum = whole.iter().flat_map(|(n, _)| n.clone()).collect();
    let share = all.len() > 1
        && !others.is_empty()
        && common(&all).is_some_and(|(f, _, rest)| {
            !f.is_empty() && rest.values().any(|r| r.0 < 0) && rest.values().any(|r| r.0 > 0)
        });
    match whole.into_iter().next() {
        Some((_, one)) if share => {
            others.push((all, one));
            others
        }
        _ => groups,
    }
}

/// Each denominator by itself, `a·x³/3 + b·x²/2`, and how many operations that is.
fn taken_apart_sum(groups: &[(Sum, Sum)], integral: bool) -> Option<(usize, Expr)> {
    let mut items = vec![];
    let mut products = vec![];
    let mut cost = 0;
    let mut nested = false;
    for (n, d) in groups {
        let (minus, n) = positive(n)?;
        cost += sum_cost(&n) + 1 + usize::from(!is_one(d));
        let number = !d.keys().any(|f| !f.is_empty()) || n.keys().all(Factors::is_empty);
        let below = || if is_one(d) { Some(None) } else { show(d).map(Some) };
        let taken = if integral && n.len() > 1 { common(&n) } else { None };
        match taken {
            // `((b² − a²)·c)/2 + (b − a)·d`
            Some((f, r, rest)) if !f.is_empty() => {
                let sum = Expr::Parens(Box::new(show(&rest)?));
                let last = |s: &Sum| s.keys().filter_map(|f| f.keys().last()).max().cloned();
                let first = last(&rest) < f.keys().last().cloned();
                let f = show_product(&f, r)?;
                let e = Expr::apply(Op::Mult, if first { [sum, f] } else { [f, sum] });
                let to = if is_one(d) { &mut products } else { &mut items };
                to.push(fraction(e, minus, number, below()?));
            }
            // `b³/3 + (b²/2 − (a³/3 + a²/2))`
            Some(_) if groups.len() > 1 => {
                nested = true;
                for (f, r) in &n {
                    let one = Sum::from([(f.clone(), *r)]);
                    let (minus, one) = positive(&one)?;
                    items.push(fraction(show(&one)?, minus, number, below()?));
                }
            }
            _ => items.push(fraction(show(&n)?, minus, number, below()?)),
        }
    }
    items.extend(products);
    let e = if nested { nest(&one_by_one(groups)?)? } else { joined_terms(items) };
    Some((cost.saturating_sub(1), e))
}

/// Every product over its own denominator, in Mathcad's order.
fn one_by_one(groups: &[(Sum, Sum)]) -> Option<Vec<(bool, Expr)>> {
    let mut all = Sum::new();
    for (n, d) in groups {
        let below = d.get(&Factors::new()).filter(|_| d.len() == 1)?;
        all = plain::add(&all, &times(n, &Factors::new(), rat(1, below.0)?)?, 1)?;
    }
    terms(&all)
}

/// The products of `s` one by one, with whether they are taken off.
fn terms(s: &Sum) -> Option<Vec<(bool, Expr)>> {
    let mut all: Vec<(&Factors, &Rat)> = s.iter().collect();
    all.sort_by(|a, b| plain::by_letters(a.0, b.0));
    all.into_iter()
        .map(|(f, r)| Some((r.0 < 0, show_product(f, (r.0.checked_abs()?, r.1))?)))
        .collect()
}

/// The products of `s` one after the other.
pub(crate) fn flat(s: &Sum) -> Option<Expr> {
    Some(joined_terms(terms(s)?))
}

/// `−(x²/2) + (m·x − m²/2)`, `b³/3 + (b²/2 − (a³/3 + a²/2))`: with a minus somewhere a sum is grouped
/// to the right.
fn nest(items: &[(bool, Expr)]) -> Option<Expr> {
    let ((minus, first), rest) = items.split_first()?;
    let front = if *minus { plain::negated(first.clone()) } else { first.clone() };
    let paren = |e: Expr, several: bool| if several { Expr::Parens(Box::new(e)) } else { e };
    if rest.is_empty() {
        return Some(front);
    }
    if rest.iter().all(|(m, _)| !m) && !*minus {
        return Some(joined_terms(items.to_vec()));
    }
    let several = rest.len() > 1;
    if rest.iter().all(|(m, _)| *m) {
        let taken: Vec<_> = rest.iter().map(|(_, e)| (false, e.clone())).collect();
        return Some(Expr::apply(Op::Minus, [front, paren(joined_terms(taken), several)]));
    }
    Some(Expr::apply(Op::Plus, [front, paren(nest(rest)?, several)]))
}

/// `a·x²/3 + b·x/2 + c`: a sum of several names whose fractions stay as they are.
pub(crate) fn plain_sum(e: &Expr) -> Option<Expr> {
    if !matches!(e, Expr::Apply { op: Op::Plus | Op::Minus, args } if args.len() == 2) {
        return None;
    }
    let s = plain::polynomial_with(e, true)?;
    let below: Vec<i128> = s.values().map(|r| r.1).collect();
    (below.iter().any(|d| *d != below[0])).then(|| Some(joined_terms(terms(&s)?)))?
}

/// `e^(−(x²/2) + (m·x − m²/2))`: with several names a square in an exponent is multiplied out.
fn exponents(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Pow, mut args }
            if matches!(args.as_slice(), [Expr::Id { name, .. }, k]
                if name.base == "e" && several_names(k)) =>
        {
            let k = args.pop().unwrap_or(Expr::Placeholder);
            let s = plain::polynomial_with(&k, true).filter(|s| s.len() > 2);
            let new = s.and_then(|s| nest(&terms(&s)?));
            args.push(new.unwrap_or(k));
            Expr::Apply { op: Op::Pow, args }
        }
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(exponents).collect() }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(exponents(*a))),
        e => e,
    }
}

/// The derivative or integral of a polynomial, as Mathcad writes the same sum when it is typed:
/// `3·x²/4 + (2 − 3·x)`. `None` for anything else, and for whole numbers in front of the powers.
pub(crate) fn like_typed(got: &Expr) -> Option<Expr> {
    let s = plain::polynomial_with(got, true)?;
    let common = s.values().all(|r| r.1 == s.values().next().map_or(1, |r| r.1));
    if several_names(got)
        || common && s.len() > 1
        || !s.iter().any(|(f, r)| r.1 != 1 && !f.is_empty())
    {
        return None;
    }
    crate::rows::plain(got, false).or_else(|| plain::tidy(got))
}

/// Functions of numbers, and roots with a letter in them, sort behind the letters here.
pub(crate) fn later(body: Expr, seen: &mut Hidden) -> Expr {
    let mut pairs = vec![];
    for (name, e) in seen.iter_mut() {
        let call = matches!(e, Expr::Call { .. });
        let root = matches!(e, Expr::Apply { op: Op::Sqrt, .. }) && crate::simplest::has_name(e);
        if (call || root) && !name.starts_with('\u{f900}') {
            let new = format!("\u{f900}{name}");
            pairs.push((Expr::id(name.clone()), Expr::id(new.clone())));
            *name = new;
        }
    }
    if pairs.is_empty() { body } else { crate::simplest::put_in(&body, &pairs) }
}

/// Whether there are two names in `e`, those that integrals and derivatives run over included.
pub(crate) fn several_names(e: &Expr) -> bool {
    fn go<'a>(e: &'a Expr, out: &mut Vec<&'a hypatia_model::Ident>) {
        match e {
            Expr::Id { name, .. } if crate::simplest::has_name(e) && !name.is_infinity() => {
                if !out.contains(&name) {
                    out.push(name);
                }
            }
            Expr::Parens(a) => go(a, out),
            Expr::Apply { args, .. } | Expr::Call { args, .. } => {
                args.iter().for_each(|a| go(a, out));
            }
            _ => {}
        }
    }
    let mut out = vec![];
    go(e, &mut out);
    out.len() > 1
}
