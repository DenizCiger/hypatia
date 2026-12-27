//! `collect` and `coeffs`: polynomials with whole-number coefficients, ordered and bracketed
//! the way Mathcad shows them (recorded from Mathcad in collect.txt).
//!
//! The formula is first expanded by FriCAS; here the monomials are grouped by powers of one
//! variable. Without a preferred variable the largest name is the main one, as in FriCAS's own
//! display: `(d + c)·y + (b + a)·x`.

use crate::plain::{self, Rat, rat};
use crate::simplest::Writer;
use hypatia_model::{Expr, Ident, Op};
use std::collections::BTreeMap;

/// Variable name, as sortable text.
type Var = String;
/// A monomial: variables and their powers.
type Mono = BTreeMap<Var, u32>;
/// Whole numbers and fractions as coefficients.
type Terms = Vec<(Rat, Mono)>;

pub struct Poly {
    terms: Terms,
    idents: BTreeMap<Var, Ident>,
    /// Numbers are written as decimals.
    decimal: bool,
}

fn plus(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.1)?.checked_add(b.0.checked_mul(a.1)?)?, a.1.checked_mul(b.1)?)
}

fn times(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.0)?, a.1.checked_mul(b.1)?)
}

fn key(i: &Ident) -> Var {
    match &i.sub {
        Some(s) => format!("{}_{s}", i.base),
        None => i.base.clone(),
    }
}

impl Poly {
    /// The polynomial in `e`, if it is one.
    pub fn parse(e: &Expr, decimal: bool) -> Result<Self, String> {
        let mut idents = BTreeMap::new();
        let terms = go(e, &mut idents)?;
        let mut p = Poly { terms: Vec::new(), idents, decimal };
        for (c, m) in terms {
            p.add(c, m).ok_or_else(bad)?;
        }
        Ok(p)
    }

    fn add(&mut self, c: Rat, m: Mono) -> Option<()> {
        match self.terms.iter_mut().find(|(_, n)| *n == m) {
            Some((d, _)) => *d = plus(*d, c)?,
            None => self.terms.push((c, m)),
        }
        self.terms.retain(|(c, _)| c.0 != 0);
        Some(())
    }

    /// `n` without its sign.
    fn number(&self, n: Rat) -> Expr {
        let n = (n.0.abs(), n.1);
        let e = Writer { decimal: self.decimal }.term(&plain::Factors::new(), n);
        e.unwrap_or_else(|| Expr::real(n.0.to_string()))
    }

    /// `collect, v`: the powers of `v` gathered.
    pub fn collect(&self, v: &Ident) -> Expr {
        let v = key(v);
        let has = |later: bool| {
            self.terms.iter().any(|(_, m)| m.keys().any(|k| if later { *k > v } else { *k == v }))
        };
        let wave = |k: &Var| k.starts_with('\u{f900}');
        if has(false) && !wave(&v) && self.terms.iter().any(|(_, m)| m.keys().any(wave)) {
            return self.among_waves(&v);
        }
        if has(false) && !self.has_fractions(&self.terms) {
            return join(self.gathered(&self.terms, std::slice::from_ref(&v), true));
        }
        if has(false) && has(true) {
            return self
                .among_later(&v)
                .unwrap_or_else(|| join(self.terms_of(&self.terms, Some(&v))));
        }
        join(self.terms_of(&self.terms, None))
    }

    /// Gathered by `v` though there are names behind it. The powers are in the order of what they are
    /// multiplied with, the one first that is more by something without a minus (set 27):
    /// `a·d − c·b`, `(b + a²) + a`, `a·b² + (a²·b − 1)`.
    fn among_later(&self, v: &Var) -> Option<Expr> {
        let mut groups: BTreeMap<u32, Terms> = BTreeMap::new();
        for (c, m) in &self.terms {
            let mut m = m.clone();
            let k = m.remove(v).unwrap_or(0);
            groups.entry(k).or_default().push((*c, m));
        }
        if let Some(e) = self.one_product(v, &groups) {
            return Some(e);
        }
        let mut groups: Vec<(u32, Terms)> = groups.into_iter().rev().collect();
        // Not known: more than fits.
        for (_, a) in &groups {
            for (_, b) in &groups {
                sign_of_difference(a, b)?;
            }
        }
        groups.sort_by(|(_, a), (_, b)| sign_of_difference(b, a).unwrap_or(0).cmp(&0));
        let mut items: Vec<(bool, Expr)> = vec![];
        for (k, part) in groups {
            let inner = self.terms_of(&part, None);
            if k == 0 {
                let first = items.is_empty();
                let less = inner.iter().filter(|(neg, _)| *neg).count();
                if first || less == 0 {
                    items.extend(inner);
                } else {
                    let all = less == inner.len();
                    let several = inner.len() > 1;
                    let e = if all {
                        join(inner.into_iter().map(|(_, e)| (false, e)).collect())
                    } else {
                        join(inner)
                    };
                    items.push((all, if several { Expr::Parens(Box::new(e)) } else { e }));
                }
                continue;
            }
            // Without a minus before all of it: `c − (a + 1)·b`.
            let less = part.iter().all(|(c, _)| c.0 < 0);
            let signed = if less {
                part.iter().map(|(c, m)| ((-c.0, c.1), m.clone())).collect()
            } else {
                part.clone()
            };
            let power = self.power(v, k);
            let times = |a: Expr, b: Expr| Expr::apply(Op::Mult, [a, b]);
            // The smaller factor first: `(b + a)·x`, `b·(a·c + 1)`, `(a − c)·b`, `−c·b`.
            let one = Mono::from([(v.clone(), k)]);
            let before = sign_of_difference(&part, &[((1, 1), one)])? < 0;
            let e = match signed.as_slice() {
                [((1, 1), m)] if m.is_empty() => power,
                [_] => {
                    let (_, c) = self.terms_of(&signed, None).pop()?;
                    // `(a·2)·b`
                    if before { times(c, power) } else { in_front(power, c) }
                }
                _ if self.has_fractions(&signed) => {
                    let c = self.coefficient(&signed);
                    if before { times(c, power) } else { times(power, c) }
                }
                _ => {
                    let mut all = self.terms_of(&signed, None);
                    // `1 − a`
                    let c = if signed.iter().any(|(c, _)| c.0 < 0) {
                        let first = all.iter().position(|(neg, _)| !neg).unwrap_or(0);
                        let first = all.remove(first);
                        all.insert(0, first);
                        join(all)
                    } else {
                        self.nested(&signed)
                    };
                    let c = Expr::Parens(Box::new(c));
                    if before { times(c, power) } else { times(power, c) }
                }
            };
            items.push((less, e));
        }
        // `x + (y − 1)`
        let start = items.iter().skip(1).position(|(neg, _)| !neg).map(|i| i + 1);
        if let Some(i) = start
            && items[i..].iter().any(|(neg, _)| *neg)
        {
            let rest = Expr::Parens(Box::new(join(items.split_off(i))));
            items.push((false, rest));
        }
        Some(join(items))
    }

    /// `(x + 1)·(sin(a) + 1)`, `(x + 1)·(y + 1)/3`: every power has the same factor.
    fn one_product(&self, v: &Var, groups: &BTreeMap<u32, Terms>) -> Option<Expr> {
        let part = groups.values().next()?;
        let same = |p: &Terms| sign_of_difference(p, part) == Some(0);
        if groups.len() < 2 || part.len() < 2 || !groups.values().all(same) {
            return None;
        }
        let ones = groups.keys().rev().map(|k| match k {
            0 => (false, self.number((1, 1))),
            k => (false, self.power(v, *k)),
        });
        let c = if self.has_fractions(part) {
            self.coefficient(part)
        } else {
            Expr::Parens(Box::new(tail(self.terms_of(part, None))))
        };
        let sum = Expr::Parens(Box::new(join(ones.collect())));
        Some(Expr::apply(Op::Mult, [sum, c]))
    }

    /// Gathered by `v` with functions in what it is multiplied with (set 29): `a·(sin(x) + cos(x))`,
    /// `x·(−sin(a) − cos(a))`. The powers are in the order of what they are multiplied with; what is
    /// without `v` stays in one place.
    fn among_waves(&self, v: &Var) -> Expr {
        let mut groups: BTreeMap<u32, Terms> = BTreeMap::new();
        for (c, m) in &self.terms {
            let mut m = m.clone();
            let k = m.remove(v).unwrap_or(0);
            groups.entry(k).or_default().push((*c, m));
        }
        if let Some(e) = self.one_product(v, &groups) {
            return e;
        }
        let size = |p: &Terms| -> Terms {
            let turn = sign_of_difference(p, &[]).unwrap_or(1) < 0;
            p.iter().map(|(c, m)| (if turn { (-c.0, c.1) } else { *c }, m.clone())).collect()
        };
        let mut groups: Vec<(u32, Terms)> = groups.into_iter().rev().collect();
        groups
            .sort_by(|(_, a), (_, b)| sign_of_difference(&size(b), &size(a)).unwrap_or(0).cmp(&0));
        let mut items: Vec<(bool, Expr)> = vec![];
        for (k, part) in groups {
            if k == 0 {
                items.extend(self.terms_of(&part, None));
                continue;
            }
            let power = self.power(v, k);
            items.push(match part.as_slice() {
                [(c, m)] if *c == (1, 1) && m.is_empty() => (false, power),
                [(c, _)] => {
                    let mut one = self.terms_of(&[((c.0.abs(), c.1), part[0].1.clone())], None);
                    let e = one.pop().map_or(Expr::real("1"), |(_, e)| e);
                    (
                        c.0 < 0,
                        if part[0].1.is_empty() {
                            Expr::apply(Op::Mult, [e, power])
                        } else {
                            in_front(power, e)
                        },
                    )
                }
                // `(b + a)·x`
                _ if !part.iter().any(|(_, m)| m.keys().any(|k| k.starts_with('\u{f900}'))) => {
                    let c = self.coefficient(&part);
                    let c = if self.has_fractions(&part) { c } else { Expr::Parens(Box::new(c)) };
                    (false, Expr::apply(Op::Mult, [c, power]))
                }
                _ if self.has_fractions(&part) => {
                    (false, Expr::apply(Op::Mult, [power, self.coefficient(&part)]))
                }
                _ => {
                    let c = Expr::Parens(Box::new(tail(self.terms_of(&part, None))));
                    (false, Expr::apply(Op::Mult, [power, c]))
                }
            });
        }
        if items[0].0
            && let Some(i) = items.iter().position(|(less, _)| !less)
        {
            let first = items.remove(i);
            items.insert(0, first);
        }
        join(items)
    }

    /// `collect, x, y`: by the powers of `x`, what they are multiplied with by those of `y`. The
    /// names stand in the order given, before the others the first one, behind them the rest:
    /// `(d + b)·y + (c + a)·x`, `x·((b + a)·y + c)`.
    pub fn collect_by(&self, all: &[Ident]) -> Expr {
        let vars: Vec<Var> = all
            .iter()
            .map(key)
            .filter(|v| self.terms.iter().any(|(_, m)| m.contains_key(v)))
            .collect();
        if vars.len() < 2 {
            let one = all.iter().find(|v| vars.first() == Some(&key(v)));
            return one.or(all.first()).map_or(Expr::Placeholder, |v| self.collect(v));
        }
        join(self.gathered(&self.terms, &vars, true))
    }

    /// The summands of `terms` by the powers of the first name of `vars`, what these are multiplied
    /// with by the next ones (set 30). A part that outranks the name itself stands in front:
    /// `2·y + 2 + x·(y + 1)`; parts with the same factor are one product: `(x + 1)·(y + 1)`.
    /// `first`: nothing is printed before; only there a bracket may begin with a minus:
    /// `(−d + c)·y + (a − b)·x`.
    fn gathered(&self, terms: &[(Rat, Mono)], vars: &[Var], first: bool) -> Vec<(bool, Expr)> {
        let Some((v, rest)) = vars.split_first() else {
            let items = in_place(self.terms_of(terms, None), first);
            let turned = |e: Expr| if first { e } else { bracket_turned(e) };
            return items.into_iter().map(|(less, e)| (less, turned(e))).collect();
        };
        if !terms.iter().any(|(_, m)| m.contains_key(v)) {
            return self.gathered(terms, rest, first);
        }
        let several = !rest.is_empty();
        let rank = |k: &Var| rest.iter().position(|r| r == k).map_or(0, |i| i + 1);
        let mut groups: BTreeMap<u32, Terms> = BTreeMap::new();
        for (c, m) in terms {
            let mut m = m.clone();
            let k = m.remove(v).unwrap_or(0);
            groups.entry(k).or_default().push((*c, m));
        }
        let itself = [((1, 1), Mono::from([(v.clone(), 1)]))];
        let above = |part: &Terms| {
            let part = if several { positive(part, &rank) } else { part.clone() };
            leading_of_difference(&part, &itself, &rank).is_some_and(|c| c > 0)
        };
        // The powers with the same factor together.
        let mut parts: Vec<(Vec<u32>, Terms, bool)> = vec![];
        for (k, part) in groups.into_iter().rev() {
            let front = above(&part);
            let number = part.iter().all(|(_, m)| m.is_empty());
            let same = parts.iter_mut().find(|(_, p, _)| {
                front && !number && leading_of_difference(p, &part, &rank) == Some(0)
            });
            match same {
                Some((powers, _, _)) => powers.push(k),
                None => parts.push((vec![k], part, front)),
            }
        }
        let any_front = parts.iter().any(|(_, _, front)| *front);
        parts.sort_by(|(_, a, a_front), (_, b, b_front)| {
            let by_name = if several && (*a_front || *b_front) {
                leading_monomial(b, &rank).cmp(&leading_monomial(a, &rank))
            } else {
                b_front.cmp(a_front)
            };
            by_name.then_with(|| {
                if !(*a_front || *b_front) {
                    return std::cmp::Ordering::Equal;
                }
                leading_of_difference(b, a, &rank).unwrap_or(0).cmp(&0)
            })
        });
        let mut items: Vec<(bool, Expr)> = vec![];
        // How many summands the part in front has: these stay together.
        let mut in_front_of_all = 1;
        for (i, (powers, part, front)) in parts.into_iter().enumerate() {
            if i == 1 {
                in_front_of_all = items.len();
            }
            let first = first && items.is_empty();
            let nested = |first| self.gathered(&part, rest, first);
            if powers == [0] {
                let inner = nested(first);
                let less = inner.iter().filter(|(neg, _)| *neg).count();
                if first || less == 0 || inner.len() == 1 {
                    items.extend(inner);
                } else {
                    let all = less == inner.len();
                    let inner = if all {
                        inner.into_iter().map(|(_, e)| (false, e)).collect()
                    } else {
                        in_place(inner, false)
                    };
                    items.push((all, Expr::Parens(Box::new(join(inner)))));
                }
                continue;
            }
            let ones = powers.iter().map(|k| match k {
                0 => (false, self.number((1, 1))),
                k => (false, self.power(v, *k)),
            });
            let base = join(ones.collect());
            let base = if powers.len() > 1 { Expr::Parens(Box::new(base)) } else { base };
            // `y + 1 − x·(y + 1)`
            let less = part.iter().all(|(c, _)| c.0 < 0)
                && (part.len() == 1 || (!first && powers.len() == 1));
            let part: Terms = if less {
                part.iter().map(|(c, m)| ((-c.0, c.1), m.clone())).collect()
            } else {
                part.clone()
            };
            if let [((1, 1), m)] = part.as_slice()
                && m.is_empty()
            {
                items.push((less, base));
                continue;
            }
            let mut inner = self.gathered(&part, rest, first);
            let sum = inner.len() > 1;
            let c = if sum && front {
                Expr::Parens(Box::new(tail(inner)))
            } else if sum {
                Expr::Parens(Box::new(join(inner)))
            } else {
                inner.pop().map_or(Expr::real("1"), |(_, e)| e)
            };
            let times = |a: Expr, b: Expr| Expr::apply(Op::Mult, [a, b]);
            items.push((
                less,
                match (front, sum) {
                    (true, true) => times(base, c),
                    // `x·(2·y)`
                    (true, false) if several && starts_with_number(&c) => times(base, c),
                    (true, false) => in_front(base, c),
                    _ => times(c, base),
                },
            ));
        }
        let mut items = in_place(items, first && (several || !any_front));
        // `a·b² + (a²·b − 1)`, `y² + (x² − x·(2·y))`, but `x² + (1 − y)·x − y`
        let start = if several {
            Some(in_front_of_all).filter(|i| items.iter().skip(*i).any(|(neg, _)| !neg))
        } else {
            items.iter().skip(1).position(|(neg, _)| !neg).map(|i| i + 1)
        };
        if let Some(i) = start
            && any_front
            && items[i..].iter().any(|(neg, _)| *neg)
        {
            let rest = in_place(items.split_off(i), false);
            items.push((false, Expr::Parens(Box::new(join(rest)))));
        }
        items
    }

    /// `coeffs, v`: the coefficients from the constant one up, in a column.
    pub fn coeffs(&self, v: &Ident) -> Expr {
        let v = key(v);
        let degree = self.terms.iter().filter_map(|(_, m)| m.get(&v)).max().copied().unwrap_or(0);
        let column = (0..=degree)
            .map(|k| {
                let part: Terms = self
                    .terms
                    .iter()
                    .filter(|(_, m)| m.get(&v).copied().unwrap_or(0) == k)
                    .map(|(c, m)| {
                        let mut m = m.clone();
                        m.remove(&v);
                        (*c, m)
                    })
                    .collect();
                if part.is_empty() { Expr::real("0") } else { self.coefficient(&part) }
            })
            .collect::<Vec<_>>();
        Expr::Sequence(column)
    }

    fn ident(&self, v: &Var) -> Expr {
        Expr::Id { name: self.idents[v].clone(), label: None, contextual: false }
    }

    fn power(&self, v: &Var, k: u32) -> Expr {
        let id = self.ident(v);
        if k == 1 { id } else { Expr::apply(Op::Pow, [id, Expr::real(k.to_string())]) }
    }

    /// The signed summands of `terms` collected on `main` (default: the largest variable).
    fn terms_of(&self, terms: &[(Rat, Mono)], main: Option<&Var>) -> Vec<(bool, Expr)> {
        let main = match main {
            Some(m) => Some(m.clone()),
            None => terms.iter().flat_map(|(_, m)| m.keys()).max().cloned(),
        };
        let Some(main) = main else {
            // Only a number: equal products were added up.
            let n = terms.first().map_or((0, 1), |(c, _)| *c);
            return vec![(n.0 < 0, self.number(n))];
        };
        let top = terms.iter().filter_map(|(_, m)| m.get(&main)).max().copied().unwrap_or(0);
        // Coefficients that are sums over a number: those products come first.
        let mut out = Vec::new();
        let mut rest = Vec::new();
        for k in (0..=top).rev() {
            let part: Terms = terms
                .iter()
                .filter(|(_, m)| m.get(&main).copied().unwrap_or(0) == k)
                .map(|(c, m)| {
                    let mut m = m.clone();
                    m.remove(&main);
                    (*c, m)
                })
                .collect();
            if part.is_empty() {
                continue;
            }
            let named = part.iter().all(|(_, m)| !m.is_empty());
            // `(a/3)·x + b/3`
            if part.len() == 1 && named && self.has_fractions(&part) {
                let ((n, d), m) = part[0].clone();
                let c = self.coefficient(&[((n.abs(), d), m)]);
                rest.push((
                    n < 0,
                    if k == 0 { c } else { Expr::apply(Op::Mult, [c, self.power(&main, k)]) },
                ));
                continue;
            }
            let over = k > 0 && self.has_fractions(&part) && part.len() > 1;
            let inner = if over {
                vec![(false, self.coefficient(&part))]
            } else {
                self.terms_of(&part, None)
            };
            if k == 0 {
                rest.extend(inner);
                continue;
            }
            let power = self.power(&main, k);
            // A single summand of 1 is just the power; a sum is bracketed.
            let (neg, coefficient) = match inner.as_slice() {
                [(neg, Expr::Real(one))] if matches!(one.as_str(), "1" | "1.0") => (*neg, None),
                [(neg, e)] => (*neg, Some((e.clone(), false))),
                many => (false, Some((join(many.to_vec()), true))),
            };
            let term = match coefficient {
                None => power,
                Some((c, sum)) => {
                    let c = if sum { Expr::Parens(Box::new(c)) } else { c };
                    // Numbers and smaller names first.
                    let first = match &c {
                        Expr::Real(_) => true,
                        _ => lowest(&c) < main,
                    };
                    if first {
                        Expr::apply(Op::Mult, [c, power])
                    } else {
                        Expr::apply(Op::Mult, [power, c])
                    }
                }
            };
            if over { &mut out } else { &mut rest }.push((neg, term));
        }
        out.extend(rest);
        out
    }

    fn has_fractions(&self, part: &[(Rat, Mono)]) -> bool {
        !self.decimal && part.iter().any(|(c, _)| c.1 != 1)
    }

    /// A coefficient alone: `(3·y + 1)/3` for a sum with fractions.
    fn coefficient(&self, part: &[(Rat, Mono)]) -> Expr {
        let below = part.iter().try_fold(1i128, |l, (c, _)| {
            let g = rat(l, c.1)?.1;
            l.checked_mul(g)
        });
        if self.has_fractions(part)
            && let Some(below) = below
            && let Some(whole) = part
                .iter()
                .map(|(c, m)| Some((times(*c, (below, 1))?, m.clone())))
                .collect::<Option<Terms>>()
        {
            let above = join(self.terms_of(&whole, None));
            return Expr::apply(Op::Div, [above, self.number((below, 1))]);
        }
        self.nested(part)
    }

    /// `z + (y + 1)`, `c + (b + a)`: what is without the main name is a sum of its own.
    fn nested(&self, part: &[(Rat, Mono)]) -> Expr {
        let main = part.iter().flat_map(|(_, m)| m.keys()).max();
        let (with, without): (Terms, Terms) =
            part.iter().cloned().partition(|(_, m)| main.is_some_and(|main| m.contains_key(main)));
        if with.is_empty() || without.len() < 2 || part.iter().any(|(c, _)| c.0 < 0) {
            return join(self.terms_of(part, None));
        }
        Expr::apply(Op::Plus, [join(self.terms_of(&with, None)), self.nested(&without)])
    }
}

fn in_front(a: Expr, product: Expr) -> Expr {
    match product {
        Expr::Apply { op: Op::Mult, args } => match <[Expr; 2]>::try_from(args) {
            Ok([b, c]) => Expr::apply(Op::Mult, [in_front(a, b), c]),
            Err(args) => Expr::apply(Op::Mult, [a, Expr::Apply { op: Op::Mult, args }]),
        },
        e => Expr::apply(Op::Mult, [a, e]),
    }
}

/// `sin(a) + (cos(a) + 1)`, `sin(x) + (x − 1)`, `−sin(a) + cos(a)`.
fn tail(mut items: Vec<(bool, Expr)>) -> Expr {
    if items.len() < 3 || items[1].0 {
        return join(items);
    }
    let rest = items.split_off(1);
    let several = rest.iter().any(|(less, _)| *less);
    let rest = tail(rest);
    let rest = if several { Expr::Parens(Box::new(rest)) } else { rest };
    Expr::apply(Op::Plus, [join(items), rest])
}

/// The summands with one without a minus in front, unless they are the first thing printed.
fn in_place(mut items: Vec<(bool, Expr)>, first: bool) -> Vec<(bool, Expr)> {
    if !first
        && items.first().is_some_and(|(less, _)| *less)
        && let Some(i) = items.iter().position(|(less, _)| !less)
    {
        let one = items.remove(i);
        items.insert(0, one);
    }
    items
}

/// `2·y`
fn starts_with_number(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Mult, args } if matches!(args.first(), Some(Expr::Real(_))))
}

/// `(−d + c)·y` as `(c − d)·y`.
fn bracket_turned(e: Expr) -> Expr {
    let Expr::Apply { op: Op::Mult, args } = &e else { return e };
    let [Expr::Parens(sum), power] = args.as_slice() else { return e };
    let mut items = vec![];
    let mut left = sum.as_ref();
    loop {
        match left {
            Expr::Apply { op: op @ (Op::Plus | Op::Minus), args } if args.len() == 2 => {
                items.insert(0, (*op == Op::Minus, args[1].clone()));
                left = &args[0];
            }
            Expr::Apply { op: Op::Neg, args } if args.len() == 1 => {
                items.insert(0, (true, args[0].clone()));
                break;
            }
            _ => return e,
        }
    }
    let sum = Expr::Parens(Box::new(join(in_place(items, false))));
    Expr::apply(Op::Mult, [sum, power.clone()])
}

/// A product by its names, the one that counts most first.
type Ranked = Vec<((usize, Var), u32)>;

fn ranked(m: &Mono, rank: &dyn Fn(&Var) -> usize) -> Ranked {
    let mut all: Ranked = m.iter().map(|(v, k)| ((rank(v), v.clone()), *k)).collect();
    all.sort_by(|a, b| b.cmp(a));
    all
}

fn leading_monomial(terms: &[(Rat, Mono)], rank: &dyn Fn(&Var) -> usize) -> Ranked {
    terms.iter().map(|(_, m)| ranked(m, rank)).max().unwrap_or_default()
}

/// `terms`, or all of them with the other sign if the leading one has a minus.
fn positive(terms: &[(Rat, Mono)], rank: &dyn Fn(&Var) -> usize) -> Terms {
    let less = leading_of_difference(terms, &[], rank).is_some_and(|c| c < 0);
    terms.iter().map(|(c, m)| (if less { (-c.0, c.1) } else { *c }, m.clone())).collect()
}

/// The first number of `a − b`, by the powers of the name that counts most, then of the one before.
fn leading_of_difference(
    a: &[(Rat, Mono)],
    b: &[(Rat, Mono)],
    rank: &dyn Fn(&Var) -> usize,
) -> Option<i128> {
    let mut left: BTreeMap<Ranked, Rat> = BTreeMap::new();
    for (all, sign) in [(a, 1), (b, -1)] {
        for (c, m) in all {
            let m = ranked(m, rank);
            let old = left.remove(&m).unwrap_or((0, 1));
            left.insert(m, plus(old, (c.0 * sign, c.1))?);
        }
    }
    left.retain(|_, c| c.0 != 0);
    Some(left.last_key_value().map_or(0, |(_, c)| c.0))
}

/// The same by the names alone.
fn sign_of_difference(a: &[(Rat, Mono)], b: &[(Rat, Mono)]) -> Option<i128> {
    leading_of_difference(a, b, &|_| 0)
}

/// The smallest variable name in `e`.
fn lowest(e: &Expr) -> Var {
    let mut found: Vec<Var> = Vec::new();
    fn walk(e: &Expr, found: &mut Vec<Var>) {
        match e {
            Expr::Id { name, .. } => found.push(key(name)),
            Expr::Parens(a) => walk(a, found),
            Expr::Apply { args, .. } => args.iter().for_each(|a| walk(a, found)),
            _ => {}
        }
    }
    walk(e, &mut found);
    found.into_iter().min().unwrap_or_default()
}

/// `a + b − c` from signed summands (the first one keeps its minus as a negation).
pub(crate) fn join(items: Vec<(bool, Expr)>) -> Expr {
    let mut it = items.into_iter();
    let Some((neg, first)) = it.next() else { return Expr::real("0") };
    let mut acc = if neg {
        match first {
            Expr::Real(n) => Expr::real(format!("-{n}")),
            other => plain::negated(other),
        }
    } else {
        first
    };
    for (neg, e) in it {
        acc = Expr::apply(if neg { Op::Minus } else { Op::Plus }, [acc, e]);
    }
    acc
}

fn bad() -> String {
    "collect: nur Polynome.".to_owned()
}

fn go(e: &Expr, ids: &mut BTreeMap<Var, Ident>) -> Result<Terms, String> {
    match e {
        Expr::Real(s) => {
            let n = plain::decimal(s).ok_or_else(bad)?;
            Ok(vec![(n, Mono::new())])
        }
        Expr::Id { name, .. } => {
            ids.insert(key(name), name.clone());
            Ok(vec![((1, 1), Mono::from([(key(name), 1)]))])
        }
        Expr::Parens(a) => go(a, ids),
        Expr::Apply { op: Op::Plus, args } if args.len() == 2 => {
            let mut a = go(&args[0], ids)?;
            a.extend(go(&args[1], ids)?);
            Ok(a)
        }
        Expr::Apply { op: Op::Minus, args } if args.len() == 2 => {
            let mut a = go(&args[0], ids)?;
            a.extend(go(&args[1], ids)?.into_iter().map(|(c, m)| ((-c.0, c.1), m)));
            Ok(a)
        }
        Expr::Apply { op: Op::Neg, args } if args.len() == 1 => {
            Ok(go(&args[0], ids)?.into_iter().map(|(c, m)| ((-c.0, c.1), m)).collect())
        }
        Expr::Apply { op: Op::Mult | Op::Scale, args } if args.len() == 2 => {
            let (a, b) = (go(&args[0], ids)?, go(&args[1], ids)?);
            let mut out = Vec::new();
            for (c, m) in &a {
                for (d, n) in &b {
                    let mut r = m.clone();
                    for (v, k) in n {
                        *r.entry(v.clone()).or_insert(0) += k;
                    }
                    out.push((times(*c, *d).ok_or_else(bad)?, r));
                }
            }
            Ok(out)
        }
        Expr::Apply { op: Op::Div, args } if args.len() == 2 => {
            let by = plain::with_number(&args[1]).and_then(|r| rat(r.1, r.0)).ok_or_else(bad)?;
            let above = go(&args[0], ids)?.into_iter();
            above.map(|(c, m)| Ok((times(c, by).ok_or_else(bad)?, m))).collect()
        }
        Expr::Apply { op: Op::Pow, args } if args.len() == 2 => {
            let Expr::Real(n) = &args[1] else { return Err(bad()) };
            let n: u32 = n.parse().map_err(|_| bad())?;
            let base = go(&args[0], ids)?;
            let mut acc: Terms = vec![((1, 1), Mono::new())];
            for _ in 0..n {
                let mut next = Vec::new();
                for (c, m) in &acc {
                    for (d, k) in &base {
                        let mut r = m.clone();
                        for (v, p) in k {
                            *r.entry(v.clone()).or_insert(0) += p;
                        }
                        next.push((times(*c, *d).ok_or_else(bad)?, r));
                    }
                }
                acc = next;
            }
            Ok(acc)
        }
        _ => Err(bad()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> Expr {
        Expr::id(s)
    }
    fn n(s: &str) -> Expr {
        Expr::real(s)
    }
    fn mul(a: Expr, b: Expr) -> Expr {
        Expr::apply(Op::Mult, [a, b])
    }
    fn add(a: Expr, b: Expr) -> Expr {
        Expr::apply(Op::Plus, [a, b])
    }
    fn parens(a: Expr) -> Expr {
        Expr::Parens(Box::new(a))
    }

    #[test]
    fn collect_as_mathcad_shows_it() {
        // a·x + b·x + c → (b + a)·x + c
        let e = add(add(mul(id("a"), id("x")), mul(id("b"), id("x"))), id("c"));
        let got = Poly::parse(&e, false).unwrap().collect(&Ident::new("x"));
        assert_eq!(got, add(mul(parens(add(id("b"), id("a"))), id("x")), id("c")));
        // x·y + x + y collected on x → x·(y + 1) + y
        let e = add(add(mul(id("x"), id("y")), id("x")), id("y"));
        let got = Poly::parse(&e, false).unwrap().collect(&Ident::new("x"));
        assert_eq!(got, add(mul(id("x"), parens(add(id("y"), n("1")))), id("y")));
        // …and on y → (x + 1)·y + x
        let got = Poly::parse(&e, false).unwrap().collect(&Ident::new("y"));
        assert_eq!(got, add(mul(parens(add(id("x"), n("1"))), id("y")), id("x")));
    }

    #[test]
    fn coefficients_start_with_the_constant_one() {
        let e = add(mul(id("a"), id("x")), id("b"));
        let got = Poly::parse(&e, false).unwrap().coeffs(&Ident::new("x"));
        assert_eq!(got, Expr::Sequence(vec![id("b"), id("a")]));
        let e = Expr::apply(Op::Minus, [Expr::apply(Op::Pow, [id("x"), n("2")]), n("4")]);
        let got = Poly::parse(&e, false).unwrap().coeffs(&Ident::new("x"));
        assert_eq!(got, Expr::Sequence(vec![n("-4"), n("0"), n("1")]));
    }
}
