//! The word `simplify`, which is also what `substitute` ends with: the shorter one of a polynomial multiplied
//! out and as a product (`x·(x + 1)`, but `x² − 1`), and of a fraction in one piece and taken apart
//! (`1/(x + 1) + 1`, but `x/(x + 1)`), as recorded from Mathcad (recordings, simplify.txt).
//!
//! Functions, roots and powers with a letter in the exponent count as letters. What is not covered gives
//! `None`; the caller then leaves it to FriCAS alone.

use crate::plain::{
    self, Atom, Factors, Rat, Sum, add, by_letters, in_line, negated, polynomial, rat, show,
    show_product, times,
};
use crate::{Fricas, Names, Task, input, output};
use hypatia_model::{Expr, Op};
use std::collections::BTreeMap;

/// In front of the name of a root of a number: before the letters of a product.
pub(crate) const FIRST: char = '\u{1}';
/// In front of the name of a function: behind them, and so in front in a sum.
pub(crate) const LAST: char = '\u{f900}';
/// In front of a power with a letter in its exponent: behind the functions.
pub(crate) const POWER: char = '\u{f901}';

/// The functions and roots that stand for letters, by name.
pub(crate) type Hidden = Vec<(String, Expr)>;

pub(crate) fn paren(e: Expr) -> Expr {
    Expr::Parens(Box::new(e))
}

pub(crate) fn strip(e: &Expr) -> &Expr {
    if let Expr::Parens(a) = e { strip(a) } else { e }
}

pub(crate) fn is_sum(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Plus | Op::Minus, args } if args.len() == 2)
}

/// Whether a letter is in it (`e` and `π` are numbers).
pub(crate) fn has_name(e: &Expr) -> bool {
    match e {
        Expr::Id { name, .. } => name.sub.is_some() || !matches!(name.base.as_str(), "e" | "π"),
        Expr::Parens(a) => has_name(a),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(has_name),
        _ => false,
    }
}

fn is_e(e: &Expr) -> bool {
    matches!(strip(e), Expr::Id { name, .. } if name.sub.is_none() && name.base == "e")
}

/// `−3` and `3` as whole numbers.
fn whole_number(e: &Expr) -> Option<i32> {
    match strip(e) {
        Expr::Real(s) => s.parse().ok(),
        Expr::Apply { op: Op::Neg | Op::Minus, args } if args.len() == 1 => {
            whole_number(&args[0]).map(|v| -v)
        }
        _ => None,
    }
}

pub(crate) fn keep(seen: &mut Hidden, mark: char, e: Expr) -> Expr {
    let name = format!("{mark}{e}");
    if !seen.iter().any(|(n, _)| *n == name) {
        seen.push((name.clone(), e));
    }
    Expr::id(name)
}

/// The letters put back; `inside` is whether brackets are needed around a power or a fraction.
pub(crate) fn put_back(e: Expr, seen: &Hidden, inside: bool) -> Expr {
    let all = |v: Vec<Expr>, inside: bool| -> Vec<Expr> {
        v.into_iter().map(|x| put_back(x, seen, inside)).collect()
    };
    match e {
        Expr::Id { ref name, .. } => match seen.iter().find(|(n, _)| *n == name.base) {
            Some((_, k)) if inside && matches!(k, Expr::Apply { op: Op::Pow, .. }) => {
                paren(k.clone())
            }
            Some((_, k)) => k.clone(),
            None => e,
        },
        Expr::Parens(a) => paren(put_back(*a, seen, false)),
        Expr::Apply { op: Op::Pow, args } => Expr::Apply { op: Op::Pow, args: all(args, true) },
        Expr::Apply { op, args } => Expr::Apply { op, args: all(args, false) },
        e => e,
    }
}

/// How many multiplications a power is.
fn power_cost(k: i32) -> u32 {
    let k = k.unsigned_abs().max(1);
    k.ilog2() + k.count_ones() - 1
}

/// Operations in one product: a number that is not 1 is a factor, a denominator a division.
fn term_cost(f: &Factors, r: Rat) -> u32 {
    let number = u32::from(r.0.abs() != 1 || f.is_empty());
    let powers: u32 = f.values().map(|k| power_cost(*k)).sum();
    (number + f.len() as u32).saturating_sub(1) + powers + u32::from(r.1 != 1)
}

fn sum_cost(s: &Sum) -> u32 {
    s.iter().map(|(f, r)| term_cost(f, *r) + 1).sum::<u32>().saturating_sub(1)
}

fn leading(s: &Sum) -> Option<(&Factors, Rat)> {
    s.iter().min_by(|a, b| by_letters(a.0, b.0)).map(|(f, r)| (f, *r))
}

fn quotient(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.1)?, a.1.checked_mul(b.0)?)
}

fn is_sum_atom(a: &Atom) -> bool {
    matches!(a, Atom::Sum(_))
}

/// `-1.5·x` without its minus: `1.5·x`.
fn without_minus(e: Expr) -> Expr {
    match e {
        Expr::Real(s) => Expr::Real(s.trim_start_matches('-').to_owned()),
        Expr::Apply { op: op @ (Op::Mult | Op::Div), mut args } if args.len() == 2 => {
            let b = args.remove(1);
            Expr::apply(op, [without_minus(args.remove(0)), b])
        }
        e => e,
    }
}

fn scaled(s: &Sum, by: Rat) -> Option<Sum> {
    times(s, &Factors::new(), by)
}

/// A number times factors, each beginning with a plus.
#[derive(Clone)]
pub(crate) struct Product {
    pub(crate) number: Rat,
    pub(crate) factors: Vec<(Sum, i32)>,
}

impl Product {
    fn cost(&self) -> u32 {
        let number = u32::from(self.number.0.abs() != 1 || self.factors.is_empty());
        let each = |(s, k): &(Sum, i32)| sum_cost(s) + power_cost(*k);
        (number + self.factors.len() as u32).saturating_sub(1)
            + self.factors.iter().map(each).sum::<u32>()
            + u32::from(self.number.1 != 1)
    }

    /// Whether it says more than the sum it comes from.
    fn splits(&self) -> bool {
        self.factors.iter().map(|(_, k)| *k).sum::<i32>() > 1
    }
}

/// A polynomial in the way chosen.
#[derive(Clone)]
pub(crate) enum Form {
    Sum(Sum),
    Product(Product),
}

impl Form {
    fn cost(&self) -> u32 {
        match self {
            Form::Sum(s) => sum_cost(s),
            Form::Product(p) => p.cost(),
        }
    }
}

/// The rational roots of `c[0] + c[1]·x + …`, the largest first, which are divided out of it. The
/// first number must not be 0 and the last one is 1. `None` if the numbers are too large to try.
fn rational_roots(c: &mut Vec<Rat>) -> Option<Vec<Rat>> {
    use crate::transcend::{gcd, mul};
    let bottom = c.iter().try_fold(1_i128, |m, r| (m / gcd(m, r.1)).checked_mul(r.1))?;
    let last = c.first()?.0.checked_mul(bottom / c.first()?.1)?.abs();
    if last == 0 || last > 10_000_000 || bottom > 10_000_000 {
        return None;
    }
    let divisors = |n: i128| -> Vec<i128> {
        let small = (1..).take_while(|d| d * d <= n).filter(|d| n % d == 0);
        small.flat_map(|d| [d, n / d]).collect()
    };
    let mut tries: Vec<Rat> = vec![];
    for p in divisors(last) {
        for q in divisors(bottom) {
            tries.extend([plain::rat(p, q)?, plain::rat(-p, q)?]);
        }
    }
    tries.sort_by(|a, b| (b.0 * a.1).cmp(&(a.0 * b.1)));
    tries.dedup();
    let mut found = vec![];
    for r in tries {
        while c.len() > 1 {
            // By Horner's rule: what is left at the end is the value there.
            let mut parts = vec![*c.last()?];
            for k in c.iter().rev().skip(1) {
                let m = mul(*parts.last()?, r)?;
                parts.push(plain::rat(
                    m.0.checked_mul(k.1)?.checked_add(k.0.checked_mul(m.1)?)?,
                    m.1.checked_mul(k.1)?,
                )?);
            }
            if parts.pop()?.0 != 0 {
                break;
            }
            parts.reverse();
            *c = parts;
            found.push(r);
        }
    }
    Some(found)
}

/// How numbers are written: as fractions, or with 20 digits if a decimal was in the formula.
#[derive(Clone, Copy)]
pub(crate) struct Writer {
    pub(crate) decimal: bool,
}

/// `r` with 20 significant digits, at least one of them behind the point.
pub(crate) fn decimal_text((n, d): Rat) -> Option<String> {
    let (mut rest, d) = (n.unsigned_abs(), d.unsigned_abs());
    let mut digits: Vec<u8> = (rest / d).to_string().bytes().map(|b| b - b'0').collect();
    let mut point = digits.len() as i32;
    if digits == [0] {
        digits.clear();
        point = 0;
    }
    rest %= d;
    while digits.len() <= 20 && rest != 0 {
        rest = rest.checked_mul(10)?;
        let digit = u8::try_from(rest / d).ok()?;
        rest %= d;
        if digits.is_empty() && digit == 0 {
            point -= 1;
        } else {
            digits.push(digit);
        }
    }
    if digits.len() > 20 {
        let up = digits[20] >= 5;
        digits.truncate(20);
        if up {
            let mut i = 20;
            loop {
                if i == 0 {
                    digits.insert(0, 1);
                    point += 1;
                    break;
                }
                i -= 1;
                if digits[i] < 9 {
                    digits[i] += 1;
                    break;
                }
                digits[i] = 0;
            }
        }
    }
    while digits.last() == Some(&0) {
        digits.pop();
    }
    let at = |i: i32| usize::try_from(i).ok().and_then(|i| digits.get(i)).copied().unwrap_or(0);
    let before: String = (0..point).map(|i| char::from(b'0' + at(i))).collect();
    let behind: String = (point..digits.len() as i32)
        .map(|i| char::from(b'0' + if i < 0 { 0 } else { at(i) }))
        .collect();
    let or_zero = |s: String| if s.is_empty() { "0".to_owned() } else { s };
    Some(format!("{}.{}", or_zero(before), or_zero(behind)))
}

impl Writer {
    /// `r·f`. With decimals a minus belongs to the number (`-1.0·y`).
    pub(crate) fn term(self, f: &Factors, r: Rat) -> Option<Expr> {
        if !self.decimal {
            let e = show_product(f, (r.0.checked_abs()?, r.1))?;
            return Some(if r.0 < 0 { negated(e) } else { e });
        }
        let mut number = r;
        let mut above: Vec<(&Atom, i32)> = vec![];
        let mut below: Vec<(Atom, i32)> = vec![];
        for (a, k) in f {
            match a {
                // No number in front of the highest power below the line.
                Atom::Sum(s) if *k < 0 => {
                    let (_, first) = leading(s)?;
                    for _ in 0..-k {
                        number = quotient(number, first)?;
                    }
                    below.push((Atom::Sum(scaled(s, rat(first.1, first.0)?)?), -k));
                }
                a if *k < 0 => below.push((a.clone(), -k)),
                a => above.push((a, *k)),
            }
        }
        let below: Vec<(&Atom, i32)> = below.iter().map(|(a, k)| (a, *k)).collect();
        let mut text = decimal_text((number.0.checked_abs()?, number.1))?;
        if number.0 < 0 {
            text.insert(0, '-');
        }
        let shown = number != (1, 1) || above.is_empty();
        let top = self.atoms(above, shown.then_some(Expr::Real(text)), !below.is_empty())?;
        if below.is_empty() {
            return Some(top);
        }
        Some(Expr::apply(Op::Div, [top, self.atoms(below, None, true)?]))
    }

    /// Factors one after the other: letters, functions, then sums by their number.
    fn atoms(
        self,
        mut atoms: Vec<(&Atom, i32)>,
        number: Option<Expr>,
        fraction: bool,
    ) -> Option<Expr> {
        let order = |a: &Atom| match a {
            Atom::Name(_) => (0, 0.0),
            Atom::Call(..) => (1, 0.0),
            Atom::Sum(s) => {
                let r = s.get(&Factors::new()).copied().unwrap_or((0, 1));
                (2, r.0 as f64 / r.1 as f64)
            }
        };
        atoms.sort_by(|(a, _), (b, _)| {
            let ((p, x), (q, y)) = (order(a), order(b));
            p.cmp(&q).then(x.total_cmp(&y)).then(a.cmp(b))
        });
        // Alone over or under a fraction line a sum needs no brackets.
        let alone = fraction && number.is_none() && atoms.len() == 1;
        let mut out = number;
        for (a, k) in atoms {
            let base = match a {
                Atom::Sum(s) if alone && k == 1 => self.sum(s)?,
                Atom::Sum(s) => paren(self.sum(s)?),
                Atom::Call(f, s) if f != "exp" => Expr::call(output::function(f), [self.sum(s)?]),
                a => show_product(&Factors::from([(a.clone(), 1)]), (1, 1))?,
            };
            let e =
                if k == 1 { base } else { Expr::apply(Op::Pow, [base, Expr::Real(k.to_string())]) };
            out = Some(match out {
                Some(o) => Expr::apply(Op::Mult, [o, e]),
                None => e,
            });
        }
        out
    }

    /// A product after others: whether it is taken off, and it without its minus.
    fn signed(self, f: &Factors, r: Rat, first: bool) -> Option<(bool, Expr)> {
        let e = self.term(f, r)?;
        Some(if r.0 < 0 && !first { (true, without_minus(e)) } else { (false, e) })
    }

    fn sum(self, s: &Sum) -> Option<Expr> {
        if !self.decimal {
            return show(s);
        }
        if s.is_empty() {
            return Some(Expr::real("0.0"));
        }
        let polynomial = s.keys().all(|f| f.values().all(|k| *k > 0) && !f.keys().any(is_sum_atom));
        let last = s.keys().filter_map(|f| f.keys().last()).max();
        let mut parts: Vec<(bool, Expr)> = vec![];
        let Some(last) = last.filter(|_| polynomial) else {
            for (i, (f, r)) in in_line(s).into_iter().enumerate() {
                parts.push(self.signed(f, r, i == 0)?);
            }
            return joined_terms(parts).into();
        };
        // By the powers of the last letter; what is without it comes as a group of its own if a minus is in it.
        let mut by_power: BTreeMap<i32, Sum> = BTreeMap::new();
        for (f, r) in s {
            let mut f = f.clone();
            let k = f.remove(last).unwrap_or(0);
            by_power.entry(k).or_default().insert(f, *r);
        }
        let rest = by_power.remove(&0).unwrap_or_default();
        for (i, (k, part)) in by_power.iter().rev().enumerate() {
            let power = Factors::from([(last.clone(), *k)]);
            if part.len() == 1 {
                let whole = times(part, &power, (1, 1))?;
                let (f, r) = whole.iter().next()?;
                parts.push(self.signed(f, *r, i == 0)?);
            } else {
                let sum = paren(self.sum(part)?);
                let e = Expr::apply(Op::Mult, [sum, self.term(&power, (1, 1))?]);
                parts.push((false, e));
            }
        }
        if rest.len() < 2 || rest.values().all(|r| r.0 > 0) {
            let first = parts.is_empty();
            let mut terms: Vec<(&Factors, Rat)> = rest.iter().map(|(f, r)| (f, *r)).collect();
            terms.sort_by(|a, b| by_letters(a.0, b.0));
            for (i, (f, r)) in terms.into_iter().enumerate() {
                parts.push(self.signed(f, r, first && i == 0)?);
            }
            return joined_terms(parts).into();
        }
        let group = match (rest.len(), leading(&rest)?) {
            // `3.0 − 0.5·x` after something else.
            (2, (f, r)) if r.0 < 0 => {
                let (g, q) = rest.iter().find(|(g, _)| *g != f)?;
                let taken = without_minus(self.term(f, r)?);
                Expr::apply(Op::Minus, [self.term(g, *q)?, taken])
            }
            _ => self.sum(&rest)?,
        };
        parts.push((false, group));
        joined_terms(parts).into()
    }

    fn product(self, p: &Product) -> Option<Expr> {
        let mut number = p.number;
        let mut all = Factors::new();
        for (s, k) in &p.factors {
            let mut s = s.clone();
            if self.decimal {
                // The number in front of the highest power goes out of every factor.
                let (_, r) = leading(&s)?;
                s = scaled(&s, rat(r.1, r.0)?)?;
                for _ in 0..*k {
                    number = rat(number.0.checked_mul(r.0)?, number.1.checked_mul(r.1)?)?;
                }
            }
            let mut only = s.iter();
            match (only.next(), only.next()) {
                (Some((f, (1, 1))), None) => {
                    for (a, m) in f {
                        *all.entry(a.clone()).or_insert(0) += m * k;
                    }
                }
                _ => {
                    all.insert(Atom::Sum(s.clone()), *k);
                }
            }
        }
        self.term(&all, number)
    }

    pub(crate) fn form(self, f: &Form) -> Option<Expr> {
        match f {
            Form::Sum(s) => self.sum(s),
            Form::Product(p) => self.product(p),
        }
    }

    /// `n/d` without its minus, which comes back as `true`.
    fn fraction(self, n: &Form, d: &Form) -> Option<(bool, Expr)> {
        let (minus, n) = match n {
            Form::Sum(s) if s.len() == 1 && s.values().all(|r| r.0 < 0) => {
                (true, Form::Sum(scaled(s, (-1, 1))?))
            }
            Form::Product(p) if p.number.0 < 0 => {
                let number = (-p.number.0, p.number.1);
                (true, Form::Product(Product { number, factors: p.factors.clone() }))
            }
            n => (false, n.clone()),
        };
        let top = self.form(&n)?;
        Some((minus, Expr::apply(Op::Div, [top, self.form(d)?])))
    }
}

/// The different factors of a product, by their degree, then by their numbers.
pub(crate) fn by_degree(f: &Form) -> Option<Vec<Sum>> {
    let Form::Product(p) = f else { return None };
    let degree = |s: &Sum| s.keys().map(|f| f.values().sum::<i32>()).max().unwrap_or(0);
    let mut all: Vec<Sum> = p.factors.iter().map(|(s, _)| s.clone()).collect();
    // `x² − x − 1` before `x² + x − 1`.
    let numbers = |s: &Sum| {
        let mut terms: Vec<(&Factors, &Rat)> = s.iter().collect();
        terms.sort_by(|a, b| by_letters(a.0, b.0));
        let x = |k: i32| {
            let of = terms.iter().find(|(f, _)| f.values().sum::<i32>() == k);
            of.map_or(0, |(_, r)| r.0)
        };
        (x(1), x(0))
    };
    all.sort_by_key(|s| (degree(s), numbers(s)));
    Some(all)
}

pub(crate) fn is_one(s: &Sum) -> bool {
    s.len() == 1 && s.get(&Factors::new()) == Some(&(1, 1))
}

fn is_number(s: &Sum) -> bool {
    s.keys().all(Factors::is_empty)
}

pub(crate) fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// Whole numbers everywhere, without a common factor in `n` and `d`; `d` begins with a plus.
pub(crate) fn whole_numbers(n: &Sum, d: &Sum) -> Option<(Sum, Sum)> {
    let all = || n.values().chain(d.values());
    let mut below = 1i128;
    for r in all() {
        below = below.checked_mul(r.1 / gcd(below, r.1))?;
    }
    let mut common = 0i128;
    for r in all() {
        common = gcd(common, r.0.checked_mul(below / r.1)?);
    }
    let sign = if leading(d)?.1.0 < 0 { -1 } else { 1 };
    let by = rat(below.checked_mul(sign)?, common)?;
    Some((scaled(n, by)?, scaled(d, by)?))
}

/// `n / d` for polynomials in one and the same letter: quotient and rest.
fn divided(n: &Sum, d: &Sum) -> Option<(Sum, Sum)> {
    let mut letters: Vec<&Atom> = n.keys().chain(d.keys()).flat_map(Factors::keys).collect();
    letters.sort();
    letters.dedup();
    let [x] = letters.as_slice() else { return None };
    let degree = |f: &Factors| f.get(*x).copied().unwrap_or(0);
    let (df, dr) = leading(d)?;
    let (mut rest, mut q) = (n.clone(), Sum::new());
    for _ in 0..100 {
        let Some((f, r)) = leading(&rest).filter(|(f, _)| degree(f) >= degree(df)) else {
            return Some((q, rest));
        };
        let k = degree(f) - degree(df);
        let power = if k == 0 { Factors::new() } else { Factors::from([((*x).clone(), k)]) };
        let by = rat(r.0.checked_mul(dr.1)?, r.1.checked_mul(dr.0)?)?;
        rest = add(&rest, &times(d, &power, by)?, -1)?;
        q.insert(power, by);
    }
    None
}

/// `n/d` with the number of `d` taken into the decimals of `n`: `(b + a)/(3·c)` with 3 digits is
/// `(0.333·b + 0.333·a)/c`. None if `n` is no plain sum of products or `d` has no such number.
pub(crate) fn over_number(n: &Expr, d: &Expr, digits: u32) -> Option<Expr> {
    fn has_brackets(e: &Expr) -> bool {
        match e {
            Expr::Parens(_) => true,
            Expr::Apply { args, .. } => args.iter().any(has_brackets),
            _ => false,
        }
    }
    fn round(e: Expr, digits: usize) -> Expr {
        match e {
            Expr::Real(s) if s.contains('.') => Expr::Real(output::rounded(&s, digits)),
            Expr::Apply { op: Op::Pow, args } => {
                let mut args = args.into_iter();
                let base = args.next().map(|a| round(a, digits));
                Expr::apply(Op::Pow, base.into_iter().chain(args).collect::<Vec<_>>())
            }
            Expr::Apply { op, args } => {
                Expr::Apply { op, args: args.into_iter().map(|a| round(a, digits)).collect() }
            }
            e => e,
        }
    }
    let (n, d) = (strip(n), strip(d));
    if has_brackets(n) || !has_name(n) {
        return None;
    }
    let (n, d) = (polynomial(n)?, polynomial(d)?);
    let (below, by) = d.iter().next().filter(|_| d.len() == 1)?;
    if *by == (1, 1) {
        return None;
    }
    let write = Writer { decimal: true };
    let top = round(write.sum(&scaled(&n, rat(by.1, by.0)?)?)?, digits as usize);
    if below.is_empty() {
        return Some(top);
    }
    Some(Expr::apply(Op::Div, [top, write.term(below, (1, 1))?]))
}

/// Both solutions of a quadratic equation with a decimal and other letters: `(b²/4 − a·c)^0.5/a − b/(2·a)`,
/// as recorded (recordings, decimals.txt).
pub(crate) fn quadratic_with_decimals(e: &Expr, v: &hypatia_model::Ident) -> Option<Expr> {
    let of = |e: &Expr| plain::polynomial_with(e, true);
    let s = match e {
        Expr::Apply { op: Op::Equal, args } => match args.as_slice() {
            [a, b] => add(&of(a)?, &of(b)?, -1)?,
            _ => return None,
        },
        e => of(e)?,
    };
    let x = of(&Expr::Id { name: v.clone(), label: None, contextual: false })?;
    let x = x.keys().next()?.keys().next()?.clone();
    let mut c = [Sum::new(), Sum::new(), Sum::new()];
    for (f, r) in &s {
        let mut f = f.clone();
        let k = usize::try_from(f.remove(&x).unwrap_or(0)).ok()?;
        c.get_mut(k)?.insert(f, *r);
    }
    let [c, b, a] = c;
    let product = |a: &Sum, b: &Sum| {
        b.iter().try_fold(Sum::new(), |all, (f, r)| add(&all, &times(a, f, *r)?, 1))
    };
    let half = scaled(&b, (1, 2))?;
    let inside = add(&product(&half, &half)?, &product(&a, &c)?, -1)?;
    if a.is_empty() || is_number(&inside) {
        return None;
    }
    let write = Writer { decimal: true };
    let root = Expr::apply(Op::Pow, [paren(write.sum(&inside)?), Expr::real("0.5")]);
    // A number in front of `x²` is divided by; letters go below a fraction line.
    let by = if is_number(&a) { *a.values().next()? } else { (1, 1) };
    let front = rat(by.1, by.0)?;
    let half = scaled(&half, front)?;
    let solution = |sign: i128| {
        let k = (front.0 * sign, front.1);
        let root = match k {
            (1, 1) => root.clone(),
            k => Expr::apply(Op::Mult, [write.term(&Factors::new(), k)?, root.clone()]),
        };
        let mut out = root;
        let shown = write.sum(&scaled(&half, (-1, 1))?)?;
        if !half.is_empty() {
            out = if half.len() == 1 && half.values().all(|r| r.0 > 0) {
                let (f, r) = half.iter().next()?;
                let mut taken = without_minus(write.term(f, *r)?);
                if *r == (1, 1) && !f.is_empty() {
                    taken = Expr::apply(Op::Mult, [Expr::real("1.0"), taken]);
                }
                Expr::apply(Op::Minus, [out, taken])
            } else {
                Expr::apply(Op::Plus, [out, shown])
            };
        }
        Some(if is_number(&a) { out } else { Expr::apply(Op::Div, [out, write.sum(&a)?]) })
    };
    Some(Expr::Sequence(vec![solution(1)?, solution(-1)?]))
}

impl Fricas {
    /// `e` as `simplify` shows it.
    pub(crate) fn simplest(&mut self, e: &Expr) -> Result<Option<Expr>, String> {
        self.simplest_with(e, self.has_decimal(e), true)
    }

    fn simplest_with(
        &mut self,
        e: &Expr,
        decimal: bool,
        identities: bool,
    ) -> Result<Option<Expr>, String> {
        let mut seen = Hidden::new();
        let Some(body) = self.letters(e, decimal, &mut seen)? else { return Ok(None) };
        let mut names = Names::default();
        let text = names.translate(&body)?;
        if !names.any() {
            let r = plain::with_number(&body);
            return Ok(r.and_then(|r| Writer { decimal }.term(&Factors::new(), r)));
        }
        let f = format!("(({text})::Expression(Integer))");
        let got = self.ask(
            &format!("[numer{f}::Expression(Integer), denom{f}::Expression(Integer)]"),
            &names,
        )?;
        let Expr::Sequence(parts) = got else { return Ok(None) };
        let [n, d] = parts.as_slice() else { return Ok(None) };
        let (Some(n), Some(d)) = (polynomial(n), polynomial(d)) else { return Ok(None) };
        let apart = self.sines == crate::waves::Sines::Apart;
        if identities
            && !decimal
            && crate::waves::has_waves(&seen)
            && (!apart || joined(&seen, &n, &d))
            && let Some(e) = self.shortest_waves(&n, &d, &mut seen)?
        {
            return Ok(Some(crate::powers::joined(quotient_of_powers(e))));
        }
        if identities && joined(&seen, &n, &d) {
            // `sin² + cos²` and the like: FriCAS knows them.
            let mut names = Names::default();
            let text = names.translate(e)?;
            let got = self.ask(&format!("simplify(({text})::Expression(Integer))"), &names)?;
            return if has_name(&got) {
                self.simplest_with(&got, decimal, false)
            } else {
                Ok(Some(got))
            };
        }
        let write = Writer { decimal };
        if n.is_empty() {
            return Ok(Some(Expr::real(if decimal { "0.0" } else { "0" })));
        }
        if let (true, true) = (is_number(&n), is_number(&d)) {
            // Every letter fell out.
            let one = |s: &Sum| s.values().next().copied().unwrap_or((1, 1));
            let (a, b) = (one(&n), one(&d));
            let r = a.0.checked_mul(b.1).zip(a.1.checked_mul(b.0)).and_then(|(n, d)| rat(n, d));
            let shown = r.and_then(|r| write.term(&Factors::new(), r));
            return Ok(shown);
        }
        let shown = self.shortest(&n, &d, write)?;
        Ok(shown.map(|x| {
            crate::powers::joined(quotient_of_powers(quotient_of_sines(put_back(x, &seen, false))))
        }))
    }

    /// `e` with a name for everything that is no sum, product or fraction of letters and numbers.
    pub(crate) fn letters(
        &mut self,
        e: &Expr,
        decimal: bool,
        seen: &mut Hidden,
    ) -> Result<Option<Expr>, String> {
        // The parts of a function, by the same rule.
        macro_rules! part {
            ($e:expr) => {{
                let e = strip($e);
                match self.simplest_with(e, decimal || input::has_decimal(e), true)? {
                    Some(x) => x,
                    None if has_name(e) => return Ok(None),
                    None => self.evaluate(e, &Task::Simplify)?,
                }
            }};
        }
        macro_rules! sub {
            ($e:expr) => {
                match self.letters($e, decimal, seen)? {
                    Some(x) => x,
                    None => return Ok(None),
                }
            };
        }
        if let Expr::Apply { op: Op::Pow, args } = strip(e)
            && let [a, k] = args.as_slice()
            && is_e(a)
            && !(decimal && !has_name(k))
        {
            let k = match strip(k) {
                k if has_name(k) => part!(k),
                k => k.clone(),
            };
            return Ok(Some(match (&k, whole_number(&k)) {
                (_, Some(0)) => Expr::real("1"),
                (_, Some(1)) => keep(seen, FIRST, Expr::id("e")),
                (_, Some(n)) => {
                    let n = n.unsigned_abs().to_string();
                    let p = match n.as_str() {
                        "1" => Expr::id("e"),
                        _ => Expr::apply(Op::Pow, [Expr::id("e"), Expr::Real(n)]),
                    };
                    let p = keep(seen, FIRST, p);
                    if whole_number(&k) > Some(0) {
                        p
                    } else {
                        Expr::apply(Op::Div, [Expr::real("1"), p])
                    }
                }
                // `e^ln(3)` is 3.
                (Expr::Call { func, args }, _) if matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "ln") =>
                {
                    sub!(&args[0])
                }
                _ => keep(seen, POWER, Expr::apply(Op::Pow, [Expr::id("e"), k])),
            }));
        }
        // A number that is not rational: `√8` is `2·√2`, `cos(π/3)` is `1/2`; next to a decimal it is one.
        if !has_name(e) && !matches!(strip(e), Expr::Real(_)) && !rational(e) {
            if decimal {
                let v = self.decimal(e, &mut Names::default(), crate::DIGITS)?;
                return Ok(matches!(v, Expr::Real(_)).then_some(v));
            }
            return match strip(e) {
                Expr::Apply {
                    op: Op::Plus | Op::Minus | Op::Neg | Op::Mult | Op::Scale | Op::Div,
                    ..
                } => self.taken_apart(e, decimal, seen),
                // `π` under a name that the engine takes for a letter.
                Expr::Id { name, .. } => {
                    let text = format!("{}\u{6}", name.base);
                    if !seen.iter().any(|(n, _)| *n == text) {
                        seen.push((text.clone(), strip(e).clone()));
                    }
                    Ok(Some(Expr::id(text)))
                }
                e => {
                    let v = self.evaluate(e, &Task::Simplify)?;
                    if rational(&v) {
                        return Ok(Some(v));
                    }
                    let apart = matches!(
                        &v,
                        Expr::Apply { op: Op::Plus | Op::Minus | Op::Neg | Op::Mult | Op::Div, .. }
                    );
                    if apart && v != *e {
                        return self.taken_apart(&v, decimal, seen);
                    }
                    Ok(Some(keep(seen, FIRST, v)))
                }
            };
        }
        Ok(Some(match e {
            Expr::Parens(a) => sub!(a),
            Expr::Real(s) if hypatia_model::imag_literal(s).is_some() => return Ok(None),
            Expr::Real(_) => e.clone(),
            Expr::Id { .. } => e.clone(),
            Expr::Call { func, args } if matches!(func.as_ref(), Expr::Id { .. }) => {
                let mut new = vec![];
                for a in args {
                    new.push(part!(a));
                }
                if matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "abs" && name.sub.is_none())
                {
                    // `|−x|` is `|x|`.
                    if let [Expr::Apply { op: Op::Neg, args }] = new.as_slice() {
                        new = vec![strip(&args[0]).clone()];
                    }
                    return Ok(Some(keep(seen, LAST, Expr::apply(Op::Abs, new))));
                }
                // `ln(e^x)` is `x`.
                if matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "ln" && name.sub.is_none())
                    && let [Expr::Apply { op: Op::Pow, args }] = new.as_slice()
                    && is_e(&args[0])
                {
                    let k = args[1].clone();
                    return Ok(Some(sub!(&k)));
                }
                let call = Expr::Call { func: func.clone(), args: new };
                // `ln(sin(x)² + cos(x)²)` is `ln(1)`, and that 0.
                if !has_name(&call) && has_name(e) {
                    let v = self.evaluate(&call, &Task::Simplify)?;
                    return self.letters(&v, decimal, seen);
                }
                // `exp(x)` is shown as `e^x`.
                keep(seen, LAST, crate::frac::exp_calls(&call))
            }
            Expr::Apply { op, args } => match (op, args.as_slice()) {
                (Op::Mult | Op::Scale | Op::Div, [a, b]) if same_base(a, b).is_some() => {
                    let (base, p, q) = same_base(a, b).expect("checked by the guard");
                    let sign = if *op == Op::Div { Op::Minus } else { Op::Plus };
                    let power = Expr::apply(sign, [paren(p), paren(q)]);
                    let e = Expr::apply(Op::Pow, [base, part!(&power)]);
                    sub!(&e)
                }
                (
                    Op::Plus | Op::Minus | Op::Neg | Op::Mult | Op::Scale | Op::Div | Op::Percent,
                    _,
                ) => {
                    let mut new = vec![];
                    for a in args {
                        new.push(sub!(a));
                    }
                    Expr::Apply { op: *op, args: new }
                }
                (Op::Pow, [a, k]) if whole_number(k).is_some_and(|k| k.abs() <= 50) => {
                    let k = whole_number(k).unwrap_or(1);
                    let p =
                        Expr::apply(Op::Pow, [sub!(a), Expr::Real(k.unsigned_abs().to_string())]);
                    if k < 0 { Expr::apply(Op::Div, [Expr::real("1"), p]) } else { p }
                }
                (Op::Pow, [a, k]) => {
                    let (a, k) = (if is_e(a) { Expr::id("e") } else { part!(a) }, part!(k));
                    let (a, k) = crate::powers::number_into_base(&a, &k).unwrap_or((a, k));
                    if whole_number(&k).is_some() {
                        let e = Expr::apply(Op::Pow, [a, k]);
                        return self.letters(&e, decimal, seen);
                    }
                    let a = if matches!(a, Expr::Real(_) | Expr::Id { .. } | Expr::Call { .. }) {
                        a
                    } else {
                        paren(a)
                    };
                    keep(seen, POWER, Expr::apply(Op::Pow, [a, k]))
                }
                (Op::Sqrt | Op::Abs, [a]) => {
                    let mark = if *op == Op::Sqrt { FIRST } else { LAST };
                    let mut a = part!(a);
                    if !decimal && !has_name(&a) {
                        let v = self.evaluate(&Expr::apply(*op, [a]), &Task::Simplify)?;
                        return self.letters(&v, decimal, seen);
                    }
                    // `√(2 − 2·cos(x))` is `√2·√(1 − cos(x))`.
                    if *op == Op::Sqrt
                        && !decimal
                        && let Some((root, inside)) = crate::waves::number_out(&a)
                    {
                        let inside = part!(&inside);
                        let inside = keep(seen, LAST, Expr::apply(*op, [inside]));
                        return Ok(Some(Expr::apply(Op::Mult, [sub!(&root), inside])));
                    }
                    if *op == Op::Sqrt
                        && let Some(e) = crate::assume::root_of_square(&a)
                    {
                        return Ok(Some(sub!(&e)));
                    }
                    // `|−x|` is `|x|`.
                    if *op == Op::Abs
                        && let Expr::Apply { op: Op::Neg, args } = &a
                    {
                        a = strip(&args[0]).clone();
                    }
                    // Behind the letters, unlike `√2`.
                    let mark = if has_name(&a) { LAST } else { mark };
                    keep(seen, mark, Expr::apply(*op, [a]))
                }
                (Op::NthRoot, [n, a]) => {
                    let a = part!(a);
                    keep(seen, FIRST, Expr::apply(*op, [n.clone(), a]))
                }
                _ => return Ok(None),
            },
            _ => return Ok(None),
        }))
    }

    /// A sum or product of numbers, part by part.
    fn taken_apart(
        &mut self,
        e: &Expr,
        decimal: bool,
        seen: &mut Hidden,
    ) -> Result<Option<Expr>, String> {
        let Expr::Apply { op, args } = strip(e) else { return Ok(None) };
        let mut new = vec![];
        for a in args {
            match self.letters(a, decimal, seen)? {
                Some(x) => new.push(x),
                None => return Ok(None),
            }
        }
        Ok(Some(Expr::Apply { op: *op, args: new }))
    }

    /// The factors of a polynomial with whole numbers.
    pub(crate) fn factors(&mut self, s: &Sum) -> Result<Option<Product>, String> {
        let Some(e) = show(s) else { return Ok(None) };
        let mut names = Names::default();
        let text = names.translate(&e)?;
        let got = self.ask(
            &format!(
                "[[(x.factor)::Expression(Integer), (x.exponent)::Expression(Integer)] \
                 for x in factors(factor(({text})::Polynomial(Integer)))]"
            ),
            &names,
        )?;
        let Expr::Sequence(items) = got else { return Ok(None) };
        let mut factors = vec![];
        let mut first = (1i128, 1i128);
        for i in &items {
            let Expr::Sequence(pair) = i else { return Ok(None) };
            let [f, k] = pair.as_slice() else { return Ok(None) };
            let (Some(f), Some(k)) = (polynomial(f), whole_number(k)) else { return Ok(None) };
            if is_number(&f) {
                continue;
            }
            let Some((_, r)) = leading(&f) else { return Ok(None) };
            let f = if r.0 < 0 { scaled(&f, (-1, 1)) } else { Some(f.clone()) };
            let power = r.0.abs().checked_pow(k.unsigned_abs());
            let (Some(f), Some(n)) = (f, power.and_then(|p| first.0.checked_mul(p))) else {
                return Ok(None);
            };
            first.0 = n;
            factors.push((f, k));
        }
        let number = leading(s).and_then(|(_, r)| rat(r.0, r.1.checked_mul(first.0)?));
        Ok(number.map(|number| Product { number, factors }))
    }

    /// `x² + 1.5·x + 0.5` as `(x + 1.0)·(0.5 + x)`: the highest power has no number in front.
    pub(crate) fn factor_with_decimals(&mut self, e: &Expr) -> Result<Option<Expr>, String> {
        let one = Sum::from([(Factors::new(), (1, 1))]);
        let Some(s) = plain::polynomial_with(e, true).filter(|s| !is_number(s)) else {
            return Ok(None);
        };
        let Some((whole, below)) = whole_numbers(&s, &one) else { return Ok(None) };
        let Some(p) = self.factors(&whole)? else { return Ok(None) };
        let write = Writer { decimal: true };
        let made = || {
            let by = below.values().next().copied()?;
            let mut number = quotient(p.number, by)?;
            let main = s.keys().filter_map(|f| f.keys().last()).max()?;
            // What does not have the last letter comes first, then letters alone, whole numbers, fractions.
            let mut all = vec![];
            for (s, k) in &p.factors {
                let (_, r) = leading(s)?;
                for _ in 0..*k {
                    number = rat(number.0.checked_mul(r.0)?, number.1.checked_mul(r.1)?)?;
                }
                let s = scaled(s, rat(r.1, r.0)?)?;
                let c = s.get(&Factors::new()).copied().unwrap_or((0, 1));
                let has_main = s.keys().any(|f| f.contains_key(main));
                let value = (c.0 as f64 / c.1 as f64 * 1e9) as i64;
                all.push(((has_main, s.len() > 1, c.1 != 1, value), s, *k));
            }
            all.sort_by_key(|(key, ..)| *key);
            let mut out = match number {
                (1, 1) => None,
                n => Some(write.term(&Factors::new(), n)?),
            };
            for ((has_main, sum, ..), s, k) in all {
                let c = s.get(&Factors::new()).copied().filter(|c| has_main && c.1 != 1);
                let shown = match c {
                    // `0.5 + x`, `-1.0·0.5 + x`
                    Some(c) => {
                        let mut rest = s.clone();
                        rest.remove(&Factors::new());
                        let c = if c.0 < 0 {
                            let size = write.term(&Factors::new(), (-c.0, c.1))?;
                            Expr::apply(Op::Mult, [Expr::real("-1.0"), size])
                        } else {
                            write.term(&Factors::new(), c)?
                        };
                        Expr::apply(Op::Plus, [c, write.sum(&rest)?])
                    }
                    None => write.sum(&s)?,
                };
                let base = if sum { paren(shown) } else { shown };
                let e = if k == 1 {
                    base
                } else {
                    Expr::apply(Op::Pow, [base, Expr::Real(k.to_string())])
                };
                out = Some(match out {
                    Some(o) => Expr::apply(Op::Mult, [o, e]),
                    None => e,
                });
            }
            out
        };
        Ok(made())
    }

    /// A polynomial over a number `below`, in the shorter way.
    pub(crate) fn polynomial_form(&mut self, s: &Sum) -> Result<Form, String> {
        let sum = Form::Sum(s.clone());
        if s.len() < 2 {
            return Ok(sum);
        }
        let whole = whole_numbers(s, &Sum::from([(Factors::new(), (1, 1))]));
        let Some((whole, below)) = whole else { return Ok(sum) };
        let Some(mut p) = self.factors(&whole)?.filter(Product::splits) else { return Ok(sum) };
        let below = below.values().next().copied().unwrap_or((1, 1));
        let number = p
            .number
            .0
            .checked_mul(below.1)
            .zip(p.number.1.checked_mul(below.0))
            .and_then(|(n, d)| rat(n, d));
        let Some(number) = number else { return Ok(sum) };
        p.number = number;
        Ok(if product_wins(s, sum_cost(s), &p) { Form::Product(p) } else { sum })
    }

    pub(crate) fn shortest(
        &mut self,
        n: &Sum,
        d: &Sum,
        write: Writer,
    ) -> Result<Option<Expr>, String> {
        let Some((n, d)) = whole_numbers(n, d) else { return Ok(None) };
        let (n, d) = if write.decimal {
            // No number in front of the highest power below the line.
            let by = leading(&d).and_then(|(_, r)| rat(r.1, r.0));
            match by.and_then(|by| Some((scaled(&n, by)?, scaled(&d, by)?))) {
                Some(x) => x,
                None => return Ok(None),
            }
        } else {
            (n, d)
        };
        if is_one(&d) {
            let form = self.polynomial_form(&n)?;
            return Ok(write.form(&form));
        }
        let below = self.polynomial_form(&d)?;
        let above = self.polynomial_form(&n)?;
        let whole_cost = above.cost() + 1 + below.cost();
        let one_piece = || {
            let (minus, e) = write.fraction(&above, &below)?;
            Some(if minus { negated(e) } else { e })
        };
        if n.len() < 2 {
            return Ok(one_piece());
        }
        // `(u·(u + 1))/2` as against `u²/2 + u/2`.
        let product_above = matches!(above, Form::Product(_));
        if d.len() == 1 {
            let Some(groups) = by_denominator(&n, &d) else { return Ok(None) };
            let mut items = vec![];
            let mut cost = 0;
            for (n, d) in &groups {
                let above = self.polynomial_form(n)?;
                let below = Form::Sum(d.clone());
                cost += above.cost() + 1 + if is_one(d) { 0 } else { 1 + below.cost() };
                let shown = if is_one(d) {
                    let minus = n.values().any(|r| r.0 < 0);
                    let positive = if minus { scaled(n, (-1, 1)) } else { Some(n.clone()) };
                    positive.and_then(|p| write.sum(&p)).map(|e| (minus, e))
                } else {
                    write.fraction(&above, &below)
                };
                let Some(shown) = shown else { return Ok(None) };
                items.push(shown);
            }
            cost = cost.saturating_sub(1);
            // Over letters the multiplied-out numerator counts: `a/b + a²/b²`, not `a·(b + a)/b²`.
            let whole = if is_number(&d) { whole_cost } else { sum_cost(&n) + 1 + below.cost() };
            let split = groups.len() > 1
                && (cost < whole || cost == whole && !(product_above && is_number(&d)));
            return Ok(if split { Some(joined_terms(items)) } else { one_piece() });
        }
        let Some((q, rest)) = divided(&n, &d).filter(|(q, r)| !q.is_empty() && !r.is_empty())
        else {
            return Ok(one_piece());
        };
        let Some((rest, under)) =
            (if write.decimal { Some((rest, d.clone())) } else { whole_numbers(&rest, &d) })
        else {
            return Ok(None);
        };
        let under = if under == d { below.clone() } else { self.polynomial_form(&under)? };
        let above_rest = self.polynomial_form(&rest)?;
        let quotient = self.polynomial_form(&q)?;
        let cost = above_rest.cost() + 1 + under.cost() + 1 + quotient.cost();
        if cost > whole_cost {
            return Ok(one_piece());
        }
        let split = || {
            let (minus, e) = write.fraction(&above_rest, &under)?;
            let first = if minus { negated(e) } else { e };
            Some(if q.len() == 1 && q.values().all(|r| r.0 < 0) {
                Expr::apply(Op::Minus, [first, write.sum(&scaled(&q, (-1, 1))?)?])
            } else {
                let q = write.form(&quotient)?;
                Expr::apply(Op::Plus, [first, if is_sum(&q) { paren(q) } else { q }])
            })
        };
        Ok(split())
    }

    /// A decimal on one side makes the numbers of the other one decimals too.
    pub(crate) fn both_decimal(&mut self, a: Expr, b: Expr) -> Result<(Expr, Expr), String> {
        let mut to = |e: Expr, other: bool| -> Result<Expr, String> {
            if !other || input::has_decimal(&e) {
                return Ok(e);
            }
            Ok(self.simplest_with(&e, true, true)?.unwrap_or(e))
        };
        let (p, q) = (input::has_decimal(&a), input::has_decimal(&b));
        Ok((to(a, q)?, to(b, p)?))
    }

    /// `v` with decimals: a number, or a formula whose numbers are decimals; `expand` keeps it
    /// multiplied out.
    pub(crate) fn formula_with_decimals(
        &mut self,
        v: &Expr,
        names: &mut Names,
        digits: u32,
        expand: bool,
    ) -> Result<Expr, String> {
        let got = self.decimal(v, names, digits)?;
        if matches!(got, Expr::Real(_)) || !has_name(v) {
            return Ok(got);
        }
        if expand
            && let Some(e) =
                plain::polynomial_with(v, true).and_then(|s| Writer { decimal: true }.sum(&s))
        {
            return Ok(e);
        }
        Ok(self.simplest_with(v, true, true).ok().flatten().unwrap_or(got))
    }

    /// `∫ … dx` without limits of a polynomial with decimals: in factors, `0.25·x²·(x² − 3.0)` and
    /// `0.5·x·(x − 2.0)·(x − 1.0)` (recorded). `None` for anything else, and with `(x − c)·(x + c)`
    /// in it, which Mathcad leaves multiplied out.
    pub(crate) fn factored_integral(&self, v: &Expr, by: &hypatia_model::Ident) -> Option<Expr> {
        let s = plain::polynomial_with(v, true).filter(|s| s.len() > 1)?;
        let c = crate::radicals::coefficients(&s, by)?;
        let low = c.iter().position(|c| !c.is_empty()).filter(|k| *k > 0)?;
        let first = c.last().filter(|c| c.len() == 1)?.values().next().copied()?;
        let x = Atom::Name(by.base.clone());
        let power = |k: usize| match k {
            0 => Some(Factors::new()),
            k => Some(Factors::from([(x.clone(), i32::try_from(k).ok()?)])),
        };
        let w = Writer { decimal: true };
        let mut all = vec![w.sum(&Sum::from([(power(low)?, first)]))?];
        let paren = |e: Expr| Expr::Parens(Box::new(e));
        if s.keys().any(|f| f.keys().any(|a| *a != x)) {
            // With other names: the powers of the unknown from the highest down.
            let mut inside: Option<Expr> = None;
            for (k, c) in c.iter().enumerate().skip(low).rev() {
                for (f, r) in c {
                    let (r, mut f) = (crate::transcend::over(*r, first)?, f.clone());
                    f.extend(power(k - low)?);
                    let term = w.sum(&Sum::from([(f, (r.0.abs(), r.1))]))?;
                    inside = Some(match inside {
                        None => term,
                        Some(e) => {
                            Expr::apply(if r.0 < 0 { Op::Minus } else { Op::Plus }, [e, term])
                        }
                    });
                }
            }
            all.push(paren(inside?));
        } else {
            let number = |c: &Sum| crate::transcend::over(crate::transcend::as_number(c)?, first);
            let mut rest: Vec<Rat> = c[low..].iter().map(number).collect::<Option<_>>()?;
            let roots = rational_roots(&mut rest)?;
            if roots.iter().any(|r| roots.contains(&(-r.0, r.1))) {
                return None;
            }
            for (i, r) in roots.iter().enumerate() {
                if i > 0 && roots[i - 1] == *r {
                    continue;
                }
                let line = Sum::from([(power(1)?, (1, 1)), (power(0)?, (-r.0, r.1))]);
                let line = paren(w.sum(&line)?);
                all.push(match roots.iter().filter(|q| *q == r).count() {
                    1 => line,
                    n => Expr::apply(Op::Pow, [line, Expr::real(n.to_string())]),
                });
            }
            if rest.len() > 1 {
                let mut sum = Sum::new();
                for (k, r) in rest.iter().enumerate().filter(|(_, r)| r.0 != 0) {
                    sum.insert(power(k)?, *r);
                }
                all.push(paren(w.sum(&sum)?));
            }
        }
        all.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b]))
    }

    /// Plain `→` with a decimal in the formula: only tidied up, as without one.
    pub(crate) fn plain_with_decimals(&mut self, e: &Expr) -> Result<Option<Expr>, String> {
        if let Expr::Apply { op: Op::Equal, args } = e
            && let [a, b] = args.as_slice()
        {
            let mut side = |e: &Expr| -> Result<Expr, String> {
                if self.has_decimal(e) {
                    Ok(self.plain_with_decimals(e)?.unwrap_or_else(|| e.clone()))
                } else {
                    self.evaluate(e, &Task::Simplify)
                }
            };
            let (a, b) = (side(a)?, side(b)?);
            let (a, b) = self.both_decimal(a, b)?;
            return Ok(Some(Expr::apply(Op::Equal, [a, b])));
        }
        if !has_name(e) {
            return Ok(None);
        }
        if let Some(e) = plain::with_decimals(e).and_then(|s| Writer { decimal: true }.sum(&s)) {
            return Ok(Some(e));
        }
        if crate::rows::has_waves(e)
            && let Some(e) = self.row_with_decimals(e)
        {
            return Ok(Some(e));
        }
        self.simplest(e)
    }

    /// Both sides of an equation or inequality, and 1 or 0 for one that holds or not.
    pub(crate) fn simplest_relation(&mut self, op: Op, a: &Expr, b: &Expr) -> Result<Expr, String> {
        let a = self.evaluate(a, &Task::SimplifyWord)?;
        let b = self.evaluate(b, &Task::SimplifyWord)?;
        let (a, b) = self.both_decimal(a, b)?;
        let truth = |v: bool| Expr::real(if v { "1" } else { "0" });
        if a == b {
            return Ok(truth(matches!(op, Op::Equal | Op::LessOrEqual | Op::GreaterOrEqual)));
        }
        if !has_name(&a) && !has_name(&b) {
            let mut value = |e: &Expr| -> Option<f64> {
                match self.decimal(e, &mut Names::default(), 17) {
                    Ok(Expr::Real(s)) => s.parse().ok(),
                    _ => None,
                }
            };
            if let (Some(x), Some(y)) = (value(&a), value(&b)) {
                let same = (x - y).abs() <= 1e-15 * x.abs().max(y.abs());
                return Ok(truth(match op {
                    Op::Equal => same,
                    Op::NotEqual => !same,
                    Op::Less => !same && x < y,
                    Op::LessOrEqual => same || x < y,
                    Op::Greater => !same && x > y,
                    _ => same || x > y,
                }));
            }
        }
        Ok(Expr::apply(op, [a, b]))
    }
}

/// Whether `p` is shown rather than the sum `s` it comes from. Equal ones are products, but
/// `−u² + u` and `−b² + a²` stay.
fn product_wins(s: &Sum, sum: u32, p: &Product) -> bool {
    let power_taken_off = leading(s).is_some_and(|(f, r)| {
        // `−u² − u + 2` is `−((u − 1)·(u + 2))`.
        let mut rest: Vec<(&Factors, &Rat)> = s.iter().filter(|(g, _)| *g != f).collect();
        rest.sort_by(|a, b| by_letters(a.0, b.0));
        r.0 < 0
            && f.len() == 1
            && f.values().all(|k| *k > 1)
            && rest.first().is_some_and(|(_, r)| r.0 > 0)
    });
    p.cost() < sum || p.cost() == sum && !power_taken_off
}

/// The products of `n` over the one product `d`, those with the same denominator together, in
/// Mathcad's order.
pub(crate) fn by_denominator(n: &Sum, d: &Sum) -> Option<Vec<(Sum, Sum)>> {
    let (df, dr) = d.iter().next()?;
    let mut groups: Vec<(Sum, Sum)> = vec![];
    for (f, r) in n {
        let (mut top, mut under) = (f.clone(), df.clone());
        for (a, k) in df {
            let common = top.get(a).copied().unwrap_or(0).min(*k);
            for side in [&mut top, &mut under] {
                if let Some(k) = side.get_mut(a) {
                    *k -= common;
                    if *k == 0 {
                        side.remove(a);
                    }
                }
            }
        }
        let c = rat(r.0.checked_mul(dr.1)?, r.1.checked_mul(dr.0)?)?;
        let under = Sum::from([(under, (c.1, 1))]);
        // Whole ones stay apart, for their order: `x + 1/x + 1`.
        match groups.iter_mut().find(|(_, d)| *d == under && !is_one(d)) {
            Some((g, _)) => {
                g.insert(top, (c.0, 1));
            }
            None => groups.push((Sum::from([(top, (c.0, 1))]), under)),
        }
    }
    let key = |(n, d): &(Sum, Sum)| -> Factors {
        let mut f = leading(n).map(|(f, _)| f.clone()).unwrap_or_default();
        for (a, k) in d.keys().flatten() {
            *f.entry(a.clone()).or_insert(0) -= k;
        }
        f
    };
    let constant = |g: &(Sum, Sum)| is_number(&g.0) && is_number(&g.1);
    groups.sort_by(|a, b| constant(a).cmp(&constant(b)).then(by_letters(&key(a), &key(b))));
    Some(groups)
}

pub(crate) fn joined_terms(items: Vec<(bool, Expr)>) -> Expr {
    let mut out: Option<Expr> = None;
    for (minus, e) in items {
        out = Some(match out {
            None if minus => negated(e),
            None => e,
            Some(o) => {
                let e = if is_sum(&e) { paren(e) } else { e };
                Expr::apply(if minus { Op::Minus } else { Op::Plus }, [o, e])
            }
        });
    }
    out.unwrap_or_else(|| Expr::real("0"))
}

/// Made of whole numbers and decimals with `+ − · /` and whole powers.
fn rational(e: &Expr) -> bool {
    match e {
        Expr::Real(s) => hypatia_model::imag_literal(s).is_none(),
        Expr::Parens(a) => rational(a),
        Expr::Apply {
            op: Op::Plus | Op::Minus | Op::Neg | Op::Mult | Op::Scale | Op::Div | Op::Percent,
            args,
        } => args.iter().all(rational),
        Expr::Apply { op: Op::Pow, args } => {
            rational(&args[0]) && args.get(1).is_some_and(|k| whole_number(k).is_some())
        }
        _ => false,
    }
}

/// `x^p · x^q` with a letter in one of the exponents: the base and both exponents.
fn same_base(a: &Expr, b: &Expr) -> Option<(Expr, Expr, Expr)> {
    let split = |e: &Expr| match strip(e) {
        Expr::Apply { op: Op::Pow, args } if args.len() == 2 => {
            (strip(&args[0]).clone(), args[1].clone())
        }
        e => (e.clone(), Expr::real("1")),
    };
    let ((x, p), (y, q)) = (split(a), split(b));
    let letter = has_name(&p) || has_name(&q);
    // `e²·e^y` stays, but `e^x·e²` does not.
    let stays = is_e(&x) && !has_name(&p);
    (letter && x == y && !stays).then_some((x, p, q))
}

/// Whether `sin` and `cos` of the same thing, or powers of `e` that cancel, are multiplied.
fn joined(seen: &Hidden, n: &Sum, d: &Sum) -> bool {
    let call = |e: &Expr| match e {
        Expr::Call { func, args } => match (func.as_ref(), args.as_slice()) {
            (Expr::Id { name, .. }, [a]) if matches!(name.base.as_str(), "sin" | "cos" | "tan") => {
                Some((name.base.clone(), a.clone()))
            }
            _ => None,
        },
        _ => None,
    };
    let of_e = |e: &Expr| matches!(e, Expr::Apply { op: Op::Pow, args } if is_e(&args[0]));
    let trig: Vec<(&String, (String, Expr))> =
        seen.iter().filter_map(|(n, e)| Some((n, call(e)?))).collect();
    let mixed: Vec<&String> = trig
        .iter()
        .filter(|(_, (f, a))| trig.iter().any(|(_, (g, b))| f != g && a == b))
        .map(|(n, _)| *n)
        .collect();
    let powers: Vec<&String> = seen.iter().filter(|(_, e)| of_e(e)).map(|(n, _)| n).collect();
    let degree = |f: &Factors, of: &[&String]| {
        f.iter()
            .filter(|(a, _)| matches!(a, Atom::Name(n) if of.contains(&n)))
            .map(|(_, k)| *k)
            .sum::<i32>()
    };
    let within = |s: &Sum, of: &[&String]| s.keys().map(|f| degree(f, of)).max().unwrap_or(0);
    within(n, &mixed) > 1
        || within(n, &mixed) > 0 && within(d, &mixed) > 0
        || within(d, &mixed) > 1
        || powers.len() > 1 && within(n, &powers) > 0 && within(d, &powers) > 0
}

/// `sin(x)/cos(x)` is `tan(x)`.
fn quotient_of_sines(e: Expr) -> Expr {
    let of = |e: &Expr, f: &str| match e {
        Expr::Call { func, args } if matches!(func.as_ref(), Expr::Id { name, .. } if name.base == f) => {
            Some(args.clone())
        }
        _ => None,
    };
    match &e {
        Expr::Apply { op: Op::Div, args } => match (of(&args[0], "sin"), of(&args[1], "cos")) {
            (Some(a), Some(b)) if a == b => Expr::call(output::function("tan"), a),
            _ => e,
        },
        _ => e,
    }
}

/// `a^x/b^x` is `a^x·b^(−x)`.
fn quotient_of_powers(e: Expr) -> Expr {
    let open = |e: &Expr| match e {
        Expr::Apply { op: Op::Pow, args }
            if matches!(args[1], Expr::Id { .. }) && has_name(&args[1]) =>
        {
            Some((args[0].clone(), args[1].clone()))
        }
        _ => None,
    };
    if let Expr::Apply { op: Op::Div, args } = &e
        && let (Some(_), Some((b, k))) = (open(&args[0]), open(&args[1]))
    {
        let below = Expr::apply(Op::Pow, [b, Expr::apply(Op::Neg, [k])]);
        return Expr::apply(Op::Mult, [args[0].clone(), below]);
    }
    e
}

/// `e` with everything that is the same as the left side of a pair replaced by its right side, all at
/// once.
pub(crate) fn put_in(e: &Expr, pairs: &[(Expr, Expr)]) -> Expr {
    if let Some((_, new)) = pairs.iter().find(|(old, _)| strip(old) == strip(e)) {
        let new = strip(new);
        return match new {
            Expr::Id { .. } | Expr::Call { .. } => new.clone(),
            Expr::Real(s) if !s.starts_with('-') => new.clone(),
            _ => paren(new.clone()),
        };
    }
    let all = |v: &[Expr]| v.iter().map(|x| put_in(x, pairs)).collect::<Vec<_>>();
    match e {
        Expr::Parens(a) => match put_in(a, pairs) {
            a @ Expr::Parens(_) => a,
            a => paren(a),
        },
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
        Expr::Sequence(v) => Expr::Sequence(all(v)),
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: all(items) }
        }
        e => e.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_have_twenty_digits() {
        let t = |n, d| decimal_text((n, d)).unwrap();
        assert_eq!(t(2, 3), "0.66666666666666666667");
        assert_eq!(t(4, 3), "1.3333333333333333333");
        assert_eq!(t(2, 5), "0.4");
        assert_eq!(t(12, 1), "12.0");
        assert_eq!(t(1, 400), "0.0025");
        assert_eq!(t(200, 1), "200.0");
        assert_eq!(t(0, 1), "0.0");
        assert_eq!(t(99_999_999_999_999_999_999_999, 100_000_000_000_000_000_000_000), "1.0");
    }
}
