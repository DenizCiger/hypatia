//! `factor`: numbers as their primes, polynomials in names, functions and roots as products, as recorded
//! from Mathcad (recordings, factor.txt).

use crate::plain::{self, Atom, Factors, Rat, Sum, by_letters, polynomial, rat, show};
use crate::simplest::{Hidden, POWER, Product, keep, put_back, put_in, whole_numbers};
use crate::{Fricas, Names, calculus};
use hypatia_model::{Expr, Op};

fn whole(n: i128) -> Expr {
    Expr::real(n.to_string())
}

fn power(base: Expr, k: i64) -> Expr {
    match k {
        1 => base,
        k => Expr::apply(Op::Pow, [base, Expr::Real(k.to_string())]),
    }
}

fn product(items: Vec<Expr>) -> Option<Expr> {
    items.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b]))
}

/// The primes of `n` with their exponents; `None` if that would take too long.
fn primes(mut n: i128) -> Option<Vec<(i128, i64)>> {
    let mut out = vec![];
    let mut p = 2;
    while p * p <= n {
        if p > 10_000_000 {
            return None;
        }
        let mut k = 0;
        while n % p == 0 {
            n /= p;
            k += 1;
        }
        if k > 0 {
            out.push((p, k));
        }
        p += if p == 2 { 1 } else { 2 };
    }
    if n > 1 {
        out.push((n, 1));
    }
    Some(out)
}

/// `360` as `2³·3²·5`, `18/35` as `2·3²·5⁻¹·7⁻¹`.
pub(crate) fn number(r: Rat) -> Option<Expr> {
    let n = r.0.checked_abs()?;
    if n <= 1 && r.1 == 1 {
        return Some(whole(r.0));
    }
    let mut items: Vec<Expr> = primes(n)?.into_iter().map(|(p, k)| power(whole(p), k)).collect();
    items.extend(primes(r.1)?.into_iter().map(|(p, k)| power(whole(p), -k)));
    let several = items.len() > 1;
    let e = product(items)?;
    Some(match (r.0 < 0, several) {
        (false, _) => e,
        (true, true) => Expr::apply(Op::Neg, [Expr::Parens(Box::new(e))]),
        (true, false) => Expr::apply(Op::Neg, [e]),
    })
}

/// Which of two factors comes first: by the last letter in them, then by their number.
fn order(a: &Sum, b: &Sum) -> std::cmp::Ordering {
    fn main(s: &Sum) -> Option<&Atom> {
        s.keys().filter_map(|f| f.keys().last()).max()
    }
    let constant = |s: &Sum| {
        let r = s.get(&Factors::new()).copied().unwrap_or((0, 1));
        r.0 as f64 / r.1 as f64
    };
    let minus = |s: &Sum| !s.values().any(|r| r.0 < 0);
    main(a)
        .cmp(&main(b))
        .then(constant(a).total_cmp(&constant(b)))
        .then((a.len() > 1).cmp(&(b.len() > 1)))
        .then_with(|| a.len().cmp(&b.len()))
        .then(minus(a).cmp(&minus(b)))
}

/// A factor: fractions first, `−2/3 + x`, `x·3/2 + (x² + 2)`; behind a minus `x − 1/2`.
fn factor(s: &Sum, negative: bool) -> Option<Expr> {
    let divided = |r: Rat| Expr::apply(Op::Div, [whole(r.0.abs()), whole(r.1)]);
    let (mut rest, constant) = (s.clone(), Factors::new());
    let number = rest.remove(&constant);
    let Some(c) = number.filter(|c| c.1 != 1) else {
        rest = s.clone();
        let broken: Vec<_> =
            rest.iter().filter(|(_, r)| r.1 != 1).map(|(f, r)| (f.clone(), *r)).collect();
        let [(f, r)] = broken.as_slice() else { return show(s) };
        rest.remove(f);
        let first = Expr::apply(Op::Mult, [plain::show_product(f, (1, 1))?, divided(*r)]);
        let first = if r.0 < 0 { plain::negated(first) } else { first };
        return Some(Expr::apply(Op::Plus, [first, show(&rest)?]));
    };
    if negative {
        let op = if c.0 < 0 { Op::Minus } else { Op::Plus };
        return Some(Expr::apply(op, [show(&rest)?, divided(c)]));
    }
    let size = divided(c);
    let size = if c.0 < 0 { Expr::apply(Op::Neg, [size]) } else { size };
    Some(match show(&rest)? {
        Expr::Apply { op: Op::Neg, mut args } => Expr::apply(Op::Minus, [size, args.remove(0)]),
        e => Expr::apply(Op::Plus, [size, e]),
    })
}

/// The factors one after the other; `alone` if they stand by themselves over or under a line.
fn shown(p: &Product, number: Option<Expr>, alone: bool, negative: bool) -> Option<Expr> {
    let mut factors: Vec<&(Sum, i32)> = p.factors.iter().collect();
    factors.sort_by(|a, b| order(&a.0, &b.0));
    let single = alone && number.is_none() && factors.len() == 1 && factors[0].1 == 1;
    let mut items: Vec<Expr> = number.into_iter().collect();
    for (s, k) in factors {
        let e = factor(s, negative)?;
        let sum = matches!(&e, Expr::Apply { op: Op::Plus | Op::Minus, args } if args.len() == 2);
        items
            .push(power(if sum && !single { Expr::Parens(Box::new(e)) } else { e }, i64::from(*k)));
    }
    product(items)
}

/// `x^(y + 1)` is `x·x^y`.
fn whole_exponents(body: Expr, seen: &mut Hidden) -> Expr {
    let mut pairs = vec![];
    for (name, e) in seen.clone() {
        let Expr::Apply { op: Op::Pow, args } = &e else { continue };
        let Some(mut k) = plain::polynomial_with(&args[1], true) else { continue };
        let Some(n) = k.remove(&Factors::new()).filter(|n| n.1 == 1 && n.0 > 0) else { continue };
        let Some(rest) = show(&k).filter(|_| !k.is_empty()) else { continue };
        let letter = keep(seen, POWER, Expr::apply(Op::Pow, [args[0].clone(), rest]));
        let front = Expr::apply(Op::Pow, [args[0].clone(), whole(n.0)]);
        pairs.push((Expr::id(name), Expr::apply(Op::Mult, [front, letter])));
    }
    if pairs.is_empty() { body } else { put_in(&body, &pairs) }
}

/// `e^(2·x)` beside `e^x` is its square.
fn squares_of_powers(body: Expr, seen: &Hidden) -> Expr {
    let exponent = |e: &Expr| match e {
        Expr::Apply { op: Op::Pow, args } => {
            let of_e = matches!(&args[0], Expr::Id { name, .. } if name.base == "e");
            of_e.then_some((args[0].clone(), plain::polynomial_with(&args[1], true)?))
        }
        _ => None,
    };
    let all: Vec<(&String, Expr, Sum)> =
        seen.iter().filter_map(|(n, e)| exponent(e).map(|(b, k)| (n, b, k))).collect();
    let mut pairs = vec![];
    for (n, b, k) in &all {
        let times = all.iter().filter(|(_, c, _)| c == b).find_map(|(m, _, j)| {
            let ((f, r), (g, q)) = (k.iter().next()?, j.iter().next()?);
            let by = rat(r.0.checked_mul(q.1)?, r.1.checked_mul(q.0)?)?;
            let same = f == g && plain::times(j, &Factors::new(), by)? == *k;
            (same && by.1 == 1 && by.0 > 1).then_some((m, by.0))
        });
        if let Some((m, by)) = times {
            let p = Expr::apply(Op::Pow, [Expr::id((*m).clone()), whole(by)]);
            pairs.push((Expr::id((*n).clone()), p));
        }
    }
    if pairs.is_empty() { body } else { put_in(&body, &pairs) }
}

/// `x^(2·y)` stands before `x^y`: letters that sort by the exponent without its number, then by it.
fn largest_powers_first(body: Expr, seen: &mut Hidden) -> Expr {
    let mut pairs = vec![];
    for (name, e) in seen.clone() {
        let Expr::Apply { op: Op::Pow, args } = &e else { continue };
        let Some(k) = plain::polynomial_with(&args[1], true).filter(|k| k.len() == 1) else {
            continue;
        };
        let Some((f, n)) = k.iter().next().filter(|(_, n)| n.0 > 1 && n.1 == 1) else { continue };
        let Some(one) = plain::show_product(f, (1, 1)) else { continue };
        let Some(mark) = u32::try_from(n.0).ok().and_then(|n| char::from_u32(0xe000 + n)) else {
            continue;
        };
        let base = Expr::apply(Op::Pow, [args[0].clone(), one]);
        let new = format!("{POWER}{base}{mark}");
        pairs.push((Expr::id(name), Expr::id(new.clone())));
        seen.push((new, e));
    }
    if pairs.is_empty() { body } else { put_in(&body, &pairs) }
}

fn names_in(s: &Sum) -> usize {
    let mut all: Vec<&Atom> = s.keys().flat_map(Factors::keys).collect();
    all.sort();
    all.dedup();
    all.len()
}

impl Fricas {
    /// `e` as a product; `None` if it has a form not covered here.
    pub(crate) fn as_product(&mut self, e: &Expr) -> Result<Option<Expr>, String> {
        if let Some(r) = plain::with_number(e) {
            return Ok(number(r));
        }
        let mut seen = Hidden::new();
        let Some(body) = self.letters(e, false, &mut seen)? else { return Ok(None) };
        let body = calculus::later(body, &mut seen);
        let body = squares_of_powers(whole_exponents(body, &mut seen), &seen);
        let body = largest_powers_first(body, &mut seen);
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
        if names_in(&n) == 0 && d.len() == 1 && names_in(&d) == 0 {
            return Ok(None);
        }
        let Some(above) = self.factors(&n)? else { return Ok(None) };
        let mut sign = above.number.0 < 0;
        let size = |r: Rat| (r != (1, 1)).then(|| whole(r.0));
        let positive = (above.number.0.abs(), above.number.1);
        let e = if let Some(below) = d.get(&Factors::new()).filter(|_| d.len() == 1) {
            if below.0 == 1 || names_in(&n) == 1 {
                let Some((p, r)) = monic(&above, positive) else { return Ok(None) };
                let front = rat(r.0, r.1.saturating_mul(below.0)).and_then(fraction);
                shown(&p, front, true, sign)
            } else if above.factors.iter().map(|(_, k)| *k).sum::<i32>() == 1 {
                // `(6·c + (3·b + 2·a))/6`
                let top = plain::under_root_of(&n);
                return Ok(
                    top.map(|t| put_back(Expr::apply(Op::Div, [t, whole(below.0)]), &seen, false))
                );
            } else {
                shown(&above, size(positive), true, false)
                    .map(|t| Expr::apply(Op::Div, [t, whole(below.0)]))
            }
        } else {
            let Some(under) = self.factors(&d)? else { return Ok(None) };
            let one_name = names_in(&d) == 1 && names_in(&n) <= 1;
            // `(x + 1)·1/x²`: from the square on it stands in front.
            let square = match under.factors.as_slice() {
                [(s, k)]
                    if *k > 1 && s.len() == 1 && above.factors.iter().any(|(s, _)| s.len() > 1) =>
                {
                    Some((s, *k))
                }
                _ => None,
            };
            let ((over, r), (below, q)) = if one_name {
                match (monic(&above, positive), monic(&under, under.number)) {
                    (Some(a), Some(b)) => (a, b),
                    _ => return Ok(None),
                }
            } else {
                ((above, positive), (under.clone(), under.number))
            };
            let Some(r) =
                r.0.checked_mul(q.1).zip(r.1.checked_mul(q.0)).and_then(|(a, b)| rat(a, b))
            else {
                return Ok(None);
            };
            if let Some((s, k)) = square {
                let Some(x) = show(s) else { return Ok(None) };
                let x = power(x, i64::from(k));
                let under = if r.1 == 1 { x } else { Expr::apply(Op::Mult, [whole(r.1), x]) };
                let mut over = over;
                // `2/x³·(1/2 − x)`
                let turned = sign
                    && matches!(over.factors.as_slice(), [(s, 1)] if s.values().any(|c| c.1 != 1));
                if turned {
                    let Some(s) = plain::times(&over.factors[0].0, &Factors::new(), (-1, 1)) else {
                        return Ok(None);
                    };
                    (sign, over.factors[0].0) = (false, s);
                }
                let front = Expr::apply(Op::Div, [whole(r.0), under]);
                shown(&over, Some(front), false, false)
            } else if one_name {
                let front = fraction(r);
                let top = if over.factors.is_empty() {
                    Some(front.unwrap_or_else(|| whole(1)))
                } else {
                    shown(&over, front, true, false)
                };
                top.zip(shown(&below, None, true, false)).map(|(t, u)| Expr::apply(Op::Div, [t, u]))
            } else {
                let top = if over.factors.is_empty() {
                    Some(whole(r.0))
                } else {
                    shown(&over, size((r.0, 1)), true, false)
                };
                top.zip(shown(&below, size((r.1, 1)), true, false))
                    .map(|(t, u)| Expr::apply(Op::Div, [t, u]))
            }
        };
        let several = !matches!(&e, Some(Expr::Id { .. }));
        let e = e.map(|e| match (sign, several) {
            (false, _) => e,
            (true, true) => Expr::apply(Op::Neg, [Expr::Parens(Box::new(e))]),
            (true, false) => Expr::apply(Op::Neg, [e]),
        });
        Ok(e.map(|e| put_back(e, &seen, false)))
    }

    /// `expand` of what a derivative or integral came to: `c + b/2 + a/3`.
    pub(crate) fn expanded_sum(&mut self, e: &Expr) -> Option<Expr> {
        if !calculus::several_names(e) {
            return None;
        }
        let s = plain::polynomial_with(e, true)?;
        if s.values().all(|r| r.1 == 1) {
            return show(&s);
        }
        calculus::flat(&s)
    }
}

/// A number in front, if it is not 1.
fn fraction(r: Rat) -> Option<Expr> {
    match r {
        (1, 1) => None,
        (n, 1) => Some(whole(n)),
        (n, d) => Some(Expr::apply(Op::Div, [whole(n), whole(d)])),
    }
}

/// `x²/2 − x/3` is `1/2·(−2/3 + x)·x`: no number in front of the highest powers of factors in one name.
fn monic(p: &Product, mut number: Rat) -> Option<(Product, Rat)> {
    let mut factors = vec![];
    for (s, k) in &p.factors {
        // `(2·cos(x) + 1)·sin(x)`
        let wave = s
            .keys()
            .flat_map(|f| f.keys())
            .any(|a| matches!(a, crate::plain::Atom::Name(n) if n.starts_with('\u{f900}')));
        if names_in(s) > 1 || wave {
            factors.push((s.clone(), *k));
            continue;
        }
        let (_, r) = s.iter().min_by(|a, b| by_letters(a.0, b.0))?;
        for _ in 0..*k {
            number = rat(number.0.checked_mul(r.0)?, number.1.checked_mul(r.1)?)?;
        }
        factors.push((plain::times(s, &Factors::new(), rat(r.1, r.0)?)?, *k));
    }
    Some((Product { number, factors }, number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_their_primes() {
        let t = |n, d| number((n, d)).map(|e| e.to_string());
        assert_eq!(t(360, 1).unwrap(), "2^3*3^2*5");
        assert_eq!(t(7, 1).unwrap(), "7");
        assert_eq!(t(1, 1).unwrap(), "1");
        assert_eq!(t(0, 1).unwrap(), "0");
        // Too large to try every divisor.
        assert_eq!(t(1_000_000_007 * 1_000_000_009, 1), None);
    }
}
