//! `Σ` and `Π` to a name or to `∞` for the `→`: whole powers, geometric and telescoping sums, the ones that
//! need `Psi`, `Zeta` or `e^x`, and products of factors with the variable (recordings, set 28).
//! What has no such form stays as it is, like in Mathcad.

use crate::assume::Assumed;
use crate::field::{self, BRACKET, Frac, Kernel, Mono, POWER, paren};
use crate::plain::{self, Rat, rat};
use crate::rows::{self, Row, Writer};
use crate::simplest;
use hypatia_model::{Expr, Ident, Op};

/// What a sum or product comes to.
enum Total {
    Row(Row),
    /// `∞` or `−∞`
    Endless(bool),
    Undefined,
    /// Only if this is between −1 and 1,
    Below(Expr),
    /// or for one sign of it.
    Sign(Expr),
}

fn int(n: i128) -> Frac {
    Frac::int(n)
}

fn row(f: &Frac) -> Option<Row> {
    rows::div(&f.n, &f.d)
}

/// A row as a fraction without brackets.
fn open(p: &Row) -> Option<Frac> {
    rows::inside(p)?.open()
}

fn shown(p: &Row) -> Option<Expr> {
    Writer::new(false).show(p, false)
}

/// How many operations it takes to work it out: Mathcad takes the form with fewer.
fn cost(e: &Expr) -> usize {
    match e {
        Expr::Apply { args, .. } | Expr::Call { args, .. } => {
            1 + args.iter().map(cost).sum::<usize>()
        }
        Expr::Parens(a) => cost(a),
        _ => 0,
    }
}

/// `f(z)` with `(2·m + 1)/2` in one piece.
fn function_of(f: &'static str, args: &[Frac]) -> Option<Frac> {
    let args: Vec<Row> = args.iter().map(row).collect::<Option<_>>()?;
    rows::inside(&rows::call(f, &args)?)
}

/// The first of the cheapest.
pub(crate) fn cheapest(all: Vec<Row>) -> Option<Row> {
    let mut best: Option<(usize, Row)> = None;
    for p in all {
        let c = cost(&shown(&p)?);
        if best.as_ref().is_none_or(|(b, _)| c < *b) {
            best = Some((c, p));
        }
    }
    best.map(|(_, p)| p)
}

/// Polynomials in the variable, the constant coefficient first.
type Coeffs = Vec<Frac>;

fn trimmed(mut p: Coeffs) -> Coeffs {
    while p.last().is_some_and(Frac::is_zero) {
        p.pop();
    }
    p
}

fn at(p: &[Frac], x: &Frac) -> Option<Frac> {
    p.iter().rev().try_fold(int(0), |s, c| s.mul(x)?.add(c))
}

/// `p(n + by)`
fn moved(p: &[Frac], by: &Frac) -> Option<Coeffs> {
    let mut out: Coeffs = vec![];
    for c in p.iter().rev() {
        let mut next = vec![int(0); out.len() + 1];
        for (i, a) in out.iter().enumerate() {
            next[i + 1] = next[i + 1].add(a)?;
            next[i] = next[i].add(&a.mul(by)?)?;
        }
        next[0] = next[0].add(c)?;
        out = next;
    }
    Some(trimmed(out))
}

fn product(a: &[Frac], b: &[Frac]) -> Option<Coeffs> {
    let mut out = vec![int(0); (a.len() + b.len()).saturating_sub(1)];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] = out[i + j].add(&x.mul(y)?)?;
        }
    }
    Some(trimmed(out))
}

/// Quotient and rest.
fn split(a: &[Frac], b: &[Frac]) -> Option<(Coeffs, Coeffs)> {
    let mut rest = trimmed(a.to_vec());
    let mut out = vec![int(0); (rest.len() + 1).saturating_sub(b.len())];
    while rest.len() >= b.len() {
        let (k, q) = (rest.len() - b.len(), rest.last()?.div(b.last()?)?);
        for (i, c) in b.iter().enumerate() {
            rest[i + k] = rest[i + k].sub(&c.mul(&q)?)?;
        }
        out[k] = q;
        rest = trimmed(rest);
    }
    Some((trimmed(out), rest))
}

/// `1^k + 2^k + … + n^k` for every `k` up to `top`.
fn power_sums(top: usize) -> Option<Vec<Vec<Rat>>> {
    let mut all: Vec<Vec<Rat>> = vec![];
    for k in 0..=top {
        // ((n + 1)^(k+1) − 1 − Σ (k+1 over j)·S_j)/(k + 1), the ones being the binomials.
        let mut binomials: Vec<i128> = vec![1];
        for i in 0..=k as i128 {
            binomials.push(binomials.last()? * (k as i128 + 1 - i) / (i + 1));
        }
        let mut s: Vec<Rat> = binomials.iter().map(|b| (*b, 1)).collect();
        s[0] = (0, 1);
        for (j, lower) in all.iter().enumerate() {
            for (i, r) in lower.iter().enumerate() {
                s[i] = field::plus(s[i], field::by(*r, (-binomials[j], 1))?)?;
            }
        }
        for r in &mut s {
            *r = field::by(*r, rat(1, k as i128 + 1)?)?;
        }
        all.push(s);
    }
    Some(all)
}

/// The rational roots of a polynomial with their multiplicities, and what is in front of them; one with
/// names only if it is a power of `n + a`, perhaps times a power of `n`.
fn roots(p: &[Frac]) -> Option<(Frac, Vec<(Frac, usize)>)> {
    let mut p = trimmed(p.to_vec());
    let front = p.last()?.clone();
    let mut out: Vec<(Frac, usize)> = vec![];
    let zeros = p.iter().take_while(|c| c.is_zero()).count();
    if zeros > 0 {
        p.drain(..zeros);
        out.push((int(0), zeros));
    }
    if p.len() == 1 {
        return Some((front, out));
    }
    if let Some(numbers) = p.iter().map(Frac::as_number).collect::<Option<Vec<Rat>>>() {
        let below =
            numbers.iter().try_fold(1i128, |l, r| l.checked_mul(r.1 / field::gcd_of(l, r.1)))?;
        let whole: Vec<i128> =
            numbers.iter().map(|r| r.0.checked_mul(below / r.1)).collect::<Option<_>>()?;
        let divisors = |n: i128| {
            let n = n.abs();
            (1..=n.min(2000)).filter(move |d| n % d == 0).collect::<Vec<_>>()
        };
        let (above, under) = (divisors(whole[0]), divisors(*whole.last()?));
        for q in &under {
            for a in &above {
                for x in [*a, -*a] {
                    if p.len() < 2 || field::gcd_of(*a, *q) != 1 {
                        continue;
                    }
                    let x = Frac::number(rat(x, *q)?);
                    let mut count = 0;
                    while p.len() > 1 && at(&p, &x)?.is_zero() {
                        p = split(&p, &[x.neg(), int(1)])?.0;
                        count += 1;
                    }
                    if count > 0 {
                        out.push((x, count));
                    }
                }
            }
        }
        return (p.len() == 1).then_some((front, out));
    }
    let k = p.len() - 1;
    let x = p[k - 1].div(&p[k])?.times(rat(-1, k as i128)?)?;
    let one = [x.neg(), int(1)];
    let power = (0..k).try_fold(vec![front.clone()], |a, _| product(&a, &one))?;
    if power != p {
        return None;
    }
    out.push((x, k));
    Some((front, out))
}

fn is_whole(f: &Frac) -> Option<i128> {
    f.as_number().filter(|r| r.1 == 1).map(|r| r.0)
}

/// `b^x`, a number if it is one.
fn raised(b: &Row, x: &Frac) -> Option<Row> {
    match is_whole(x) {
        Some(k) => rows::power(b, i32::try_from(k).ok()?),
        None => rows::to_the(b, &rows::outside(x)?),
    }
}

/// `base^(step·n + rest)`
#[derive(Clone, PartialEq)]
struct Power {
    base: Row,
    step: i32,
    rest: Frac,
}

/// `rat·base^(…)·other`
struct Part {
    rat: Frac,
    power: Option<Power>,
    other: Vec<(Kernel, i32)>,
}

pub(crate) struct Series<'a> {
    name: &'a Ident,
    n: Kernel,
    /// From here,
    from: Frac,
    /// to here; `None` is `∞`.
    to: Option<Row>,
    known: &'a Assumed,
    decimal: bool,
}

impl Series<'_> {
    fn mentions(&self, f: &Frac) -> bool {
        f.has(&|k| *k == self.n)
    }

    fn first(&self) -> Option<i128> {
        is_whole(&self.from)
    }

    fn free(&self, k: &Kernel) -> bool {
        !self.mentions(&Frac::kernel(k.clone()))
    }

    /// Slope and rest of `slope·n + rest`.
    fn line(&self, f: &Frac) -> Option<(Frac, Frac)> {
        let c = f.coefficients(self.name).filter(|c| c.len() == 2)?;
        Some((c[1].clone(), c[0].clone()))
    }

    fn coefficients(&self, f: &Frac) -> Option<Coeffs> {
        f.coefficients(self.name).map(trimmed)
    }

    /// Above and below the line as polynomials.
    fn quotient(&self, f: &Frac) -> Option<(Coeffs, Coeffs)> {
        let one = field::number((1, 1));
        let side = |p: &Row| self.coefficients(&Frac::new(p.clone(), one.clone())?);
        Some((side(&f.n)?, side(&f.d)?))
    }

    /// The products of the formula, those with the same functions of the variable together.
    fn parts(&self, f: &Frac) -> Option<Vec<Part>> {
        // Functions of the variable below the line only as factors.
        let odd = |k: &Kernel| *k != self.n && !self.free(k);
        let mut below = Mono::new();
        let mut d = f.d.clone();
        if d.keys().any(|m| m.keys().any(odd)) {
            // `(n + 1)·3^n`: the same ones in every product.
            let mut rest = Row::new();
            for (i, (m, r)) in d.iter().enumerate() {
                let (functions, others): (Mono, Mono) =
                    m.clone().into_iter().partition(|(k, _)| odd(k));
                if i == 0 {
                    below = functions;
                } else if below != functions {
                    return None;
                }
                rest.insert(others, *r);
            }
            d = rest;
        }
        let mut out: Vec<Part> = vec![];
        for (m, r) in &f.n {
            let (functions, rest): (Mono, Mono) = m.clone().into_iter().partition(|(k, _)| odd(k));
            let mut rat = Frac::new(Row::from([(rest, *r)]), d.clone())?;
            let mut powers: Vec<Power> = vec![];
            let mut other = vec![];
            let all = functions.into_iter().chain(below.iter().map(|(k, e)| (k.clone(), -e)));
            for (k, e) in all {
                let of = |base: Row, x: &Frac| -> Option<Power> {
                    let (step, rest) = self.line(&x.times((i128::from(e), 1))?)?;
                    Some(Power { base, step: i32::try_from(is_whole(&step)?).ok()?, rest })
                };
                let power = match &k {
                    Kernel::Fun(POWER, a) if !self.mentions(&a[0]) => {
                        of(rows::outside(&a[0])?, &a[1])
                    }
                    Kernel::Fun("exp", a) => {
                        let e_itself = rows::exponential(&rows::number((1, 1)))?;
                        of(e_itself, &a[0]).or_else(|| {
                            // `e^(−n·x)`, only to `∞`.
                            let (step, rest) = self.line(&a[0].times((i128::from(e), 1))?)?;
                            let base = rows::exponential(&rows::outside(&step)?)?;
                            (self.to.is_none() && rest.is_zero()).then_some(Power {
                                base,
                                step: 1,
                                rest,
                            })
                        })
                    }
                    _ => None,
                };
                match power {
                    Some(p) => powers.push(p),
                    None => other.push((k, e)),
                }
            }
            if powers.len() > 1 {
                let mut base = int(1);
                for p in &powers {
                    base = base.mul(&open(&p.base)?.pow(p.step)?)?;
                    rat = rat.mul(&open(&raised(&p.base, &p.rest)?)?)?;
                }
                powers = vec![Power { base: row(&base)?, step: 1, rest: int(0) }];
            }
            let power = powers.pop();
            match out.iter_mut().find(|p| p.power == power && p.other == other) {
                Some(p) => p.rat = p.rat.add(&rat)?,
                None => out.push(Part { rat, power, other }),
            }
        }
        Some(out)
    }

    fn sum(&self, f: &Frac) -> Option<Total> {
        let mut total = Row::new();
        let mut endless = None;
        for part in self.parts(f)? {
            match self.part(&part)? {
                Total::Row(p) => total = rows::add(&total, &p)?,
                Total::Endless(minus) if endless.is_none_or(|e| e == minus) => {
                    endless = Some(minus);
                }
                Total::Endless(_) => return None,
                other => return Some(other),
            }
        }
        Some(endless.map_or(Total::Row(total), Total::Endless))
    }

    fn part(&self, part: &Part) -> Option<Total> {
        let Some(to) = &self.to else { return self.to_infinity(part) };
        let to = rows::inside(to)?;
        let rat = &part.rat;
        Some(Total::Row(match (&part.power, part.other.as_slice()) {
            (None, []) => match self.coefficients(rat) {
                Some(p) => self.whole_powers(&p, &to)?,
                None => self.fractions(rat, &to)?,
            },
            (Some(power), []) => self.geometric(&self.coefficients(rat)?, power, &to)?,
            (None, [(Kernel::Fun(f @ ("sin" | "cos"), a), 1)]) if !self.mentions(rat) => {
                self.waves(rat, *f == "sin", &a[0])?
            }
            (None, [(Kernel::Fun("ln", a), 1)])
                if a[0] == Frac::kernel(self.n.clone())
                    && !self.mentions(rat)
                    && matches!(self.first(), Some(1 | 2)) =>
            {
                rows::mul(
                    &row(rat)?,
                    &rows::function("ln", &rows::factorial(&rows::outside(&to)?)?)?,
                )?
            }
            // `Σ m!/(k!·(m − k)!)`, the limit as it is
            (None, [(Kernel::Fun("fact", a), -1), (Kernel::Fun("fact", b), -1)]) => {
                let all = a[0].add(&b[0])?;
                let limit = self.limit()?;
                let c = rat.div(&rows::inside(&rows::factorial(&rows::outside(&limit)?)?)?)?;
                let one = [&a[0], &b[0]].into_iter().any(|x| *x == Frac::kernel(self.n.clone()));
                if all != limit || self.mentions(&c) || !one || self.first() != Some(0) {
                    return None;
                }
                rows::mul(
                    &row(&c)?,
                    &rows::to_the(&rows::number((2, 1)), &rows::outside(&limit)?)?,
                )?
            }
            // `Σ n·n!`
            (None, [(Kernel::Fun("fact", a), 1)])
                if a[0] == Frac::kernel(self.n.clone()) && matches!(self.first(), Some(0 | 1)) =>
            {
                let c = rat.div(&Frac::kernel(self.n.clone()))?;
                if self.mentions(&c) {
                    return None;
                }
                let f = rows::factorial(&rows::outside(&to)?)?;
                let f = field::mul(&to.add(&int(1))?.n, &f)?;
                rows::mul(&row(&c)?, &rows::sub(&f, &rows::number((1, 1)))?)?
            }
            _ => return None,
        }))
    }

    /// Powers of the variable: `(n² + n)/2`, or `n³/3 + n²/2 + n/6`, whatever takes fewer operations.
    fn whole_powers(&self, p: &[Frac], to: &Frac) -> Option<Row> {
        if p.len() > 16 {
            return None;
        }
        let before = self.from.sub(&int(1))?;
        let sums = power_sums(p.len().max(1) - 1)?;
        let (mut all, mut constant) = (int(0), int(0));
        let mut apart = Row::new();
        for (c, s) in p.iter().zip(&sums) {
            let s: Coeffs = s.iter().map(|r| Frac::number(*r)).collect();
            let (upper, lower) = (c.mul(&at(&s, to)?)?, c.mul(&at(&s, &before)?)?);
            all = all.add(&upper)?;
            constant = constant.sub(&lower)?;
            let best =
                cheapest([rows::outside(&upper), row(&upper)].into_iter().flatten().collect())?;
            apart = rows::sub(&rows::add(&apart, &best)?, &row(&lower)?)?;
        }
        // From a name on it is one fraction.
        let Some(_) = self.from.as_number() else { return row(&all.add(&constant)?) };
        let (inside, behind) = if constant.as_number().is_some() {
            (all, constant)
        } else {
            (all.add(&constant)?, int(0))
        };
        let behind = row(&behind)?;
        let mut forms = vec![];
        for p in [rows::outside(&inside), row(&inside)].into_iter().flatten() {
            forms.push(rows::add(&p, &behind)?);
        }
        forms.insert(0, apart);
        cheapest(forms)
    }

    /// `Σ p(n)·b^(s·n + t)` is `q(m)·b^(s·m + t)` and a constant.
    fn geometric(&self, p: &[Frac], power: &Power, to: &Frac) -> Option<Row> {
        let first = self.first()?;
        let Power { base, step, rest } = power;
        let r = open(base)?.pow(*step)?;
        let (q, constant) = self.anti(p, power)?;
        let exponent = |x: &Frac| x.times((i128::from(*step), 1))?.add(rest);
        let e = rows::exponential(&rows::number((1, 1)))?;
        let number = rows::as_number(base);
        let name =
            base.len() == 1 && base.iter().all(|(m, r)| *r == (1, 1) && m.len() == 1) && *base != e;
        let one = p.first().filter(|_| p.len() == 1);
        // `(a·q^(m + 1) − a)/(q − 1)`
        if let Some(c) = one
            && *step > 0
            && (name || number.is_some_and(|r| r.0 > 1 && r.1 == 1))
            && field::whole(&[&c.n]).is_some_and(|r| r.0.abs() == 1 && r.1 == 1)
        {
            let top = raised(base, &exponent(&to.add(&int(1))?)?)?;
            let bottom = open(&raised(base, &exponent(&int(first))?)?)?;
            let above = field::mul(
                &c.n,
                &rows::outside(&Frac::new(
                    rows::sub(&top, &row(&bottom)?)?,
                    field::number((1, 1)),
                )?)?,
            )?;
            let d = r.sub(&int(1))?.mul(&Frac::new(c.d.clone(), field::number((1, 1)))?)?;
            return rows::div(&above, &d.n);
        }
        let upper = at(&q, to)?;
        // `−(e^(−m) − 1)/(e − 1) + 1`
        if *base == e && *step == -1 && rest.is_zero() && one.is_some() && matches!(first, 0 | 1) {
            let c = row(one?)?;
            let above = rows::sub(&raised(base, &to.neg())?, &rows::number((1, 1)))?;
            let all =
                rows::scaled(&rows::div(&above, &rows::sub(&e, &rows::number((1, 1)))?)?, (-1, 1))?;
            let all = if first == 0 { rows::add(&all, &rows::number((1, 1)))? } else { all };
            return rows::mul(&c, &all);
        }
        // `1/x^m` stays below, each part by itself.
        if *step < 0 && number.is_none() && *base != e {
            let below = raised(base, &exponent(to)?.neg())?;
            let part = rows::div(&row(&upper)?, &below)?;
            return rows::add(&part, &row(&constant)?);
        }
        let high = if number.is_some() && *step < 0 || number == Some((1, 2)) {
            let r = r.as_number()?;
            // `2^(−m)`
            if r == (1, 2) && first == 0 && rest.is_zero() && !self.decimal {
                rows::to_the(&rows::number((2, 1)), &rows::outside(&to.neg())?)?
            } else {
                rows::mul(
                    &rows::to_the(&rows::number(r), &rows::outside(to)?)?,
                    &raised(base, rest)?,
                )?
            }
        } else {
            raised(base, &exponent(to)?)?
        };
        let high = rows::inside(&high)?;
        row(&upper.mul(&high)?.add(&constant)?)
    }

    /// `q` with `q(n)·r^n − q(n − 1)·r^(n − 1) = p(n)·r^n`, and `−q(from − 1)·b^(…)`.
    fn anti(&self, p: &[Frac], power: &Power) -> Option<(Coeffs, Frac)> {
        let r = open(&power.base)?.pow(power.step)?;
        let back = int(1).div(&r)?;
        let lead = int(1).sub(&back)?;
        // `(1 + p)^500` is not to be multiplied out.
        let far = self.first()?.abs() > 12 && r.n.len() + r.d.len() > 2;
        if lead.is_zero() || p.len() > 10 || far {
            return None;
        }
        let mut q: Coeffs = vec![int(0); p.len()];
        let mut left = p.to_vec();
        for k in (0..p.len()).rev() {
            q[k] = left[k].div(&lead)?;
            // q_k·(n^k − (n − 1)^k/r)
            let mut one = vec![int(0); k + 1];
            one[k] = q[k].clone();
            let lower = moved(&one, &int(-1))?;
            left[k] = left[k].sub(&q[k])?;
            for (i, c) in lower.iter().enumerate() {
                left[i] = left[i].add(&c.mul(&back)?)?;
            }
        }
        let before = i32::try_from(self.first()? - 1).ok()?;
        let constant = at(&q, &int(before.into()))?
            .mul(&r.pow(before)?)?
            .mul(&open(&raised(&power.base, &power.rest)?)?)?;
        Some((q, constant.neg()))
    }

    /// Partial fractions: the polynomial and `a/(n − root)^k` for every root, `k` counting from 1.
    #[allow(clippy::type_complexity)]
    fn partial(&self, f: &Frac) -> Option<(Coeffs, Vec<(Frac, Vec<Frac>)>)> {
        let (n, d) = self.quotient(f)?;
        let (whole, n) = split(&n, &d)?;
        let (_, roots) = roots(&d)?;
        if roots.iter().any(|(_, times)| *times > 20) {
            return None;
        }
        let mut out = vec![];
        for (x, times) in roots {
            let mut others = d.clone();
            for _ in 0..times {
                others = split(&others, &[x.neg(), int(1)])?.0;
            }
            // As a series around the root.
            let (above, below) = (moved(&n, &x)?, moved(&others, &x)?);
            let mut series: Vec<Frac> = vec![];
            for i in 0..times {
                let mut c = above.get(i).cloned().unwrap_or_else(|| int(0));
                for (j, s) in series.iter().enumerate() {
                    if let Some(b) = below.get(i - j) {
                        c = c.sub(&s.mul(b)?)?;
                    }
                }
                series.push(c.div(&below[0])?);
            }
            series.reverse();
            out.push((x, series));
        }
        Some((whole, out))
    }

    /// `Σ` of a fraction to a name: what is left of a telescope, or `Psi`.
    fn fractions(&self, f: &Frac, to: &Frac) -> Option<Row> {
        let first = int(self.first()?);
        let (whole, parts) = self.partial(f)?;
        let next = to.add(&int(1))?;
        // The rational part, the functions, and their constants.
        let (mut plain, mut open_end, mut start) = (int(0), int(0), int(0));
        for (class, residue) in classes(&parts)? {
            let base = class.iter().map(|(x, _)| x).try_fold(None::<Frac>, |a, x| {
                Some(match a {
                    Some(a) if is_whole(&x.sub(&a)?)? < 0 => Some(a),
                    _ => Some(x.clone()),
                })
            })??;
            for (x, a) in &class {
                // 1/(n − x) with x = base − j
                let j = is_whole(&base.sub(x)?)?;
                if j > 12 {
                    return None;
                }
                for i in 1..=j {
                    let i = int(i);
                    plain = plain.add(&a.div(&to.sub(&base)?.add(&i)?)?)?;
                    start = start.sub(&a.div(&first.sub(&base)?.add(&i)?.sub(&int(1))?)?)?;
                }
            }
            if !residue.is_zero() {
                let psi = function_of("Psi", &[next.sub(&base)?])?;
                open_end = open_end.add(&residue.mul(&psi)?)?;
                start = start.sub(&residue.mul(&digamma(&first.sub(&base)?)?)?)?;
            }
        }
        for (x, all) in &parts {
            if is_whole(&first.sub(x)?).is_some_and(|k| k < 1) {
                return None;
            }
            for (i, a) in all.iter().enumerate().skip(1).filter(|(_, a)| !a.is_zero()) {
                let k = i as i128 + 1;
                // Σ 1/z^k = ±(Psi(k − 1, m + 1) − Psi(k − 1, 1))/(k − 1)!
                let psi = function_of("Psi", &[int(k - 1), next.sub(x)?])?;
                let factor = rat(if k % 2 == 0 { -1 } else { 1 }, (1..k).product())?;
                open_end = open_end.add(&a.mul(&psi)?.times(factor)?)?;
                start = start.add(&a.mul(&zeta(k, &first.sub(x)?)?)?)?;
            }
        }
        let ends = if open_end.is_zero() {
            // `m/(m + 1)` or `−1/m + 1`
            let apart = rows::add(&row(&plain)?, &row(&start)?)?;
            cheapest(vec![apart, row(&plain.add(&start)?)?])?
        } else {
            // A number stays behind.
            let number = start.n.get(&Mono::new()).copied();
            let number = match (number, field::as_number(&start.d)) {
                (Some(r), Some(d)) => field::by(r, field::turned(d)?)?,
                _ => (0, 1),
            };
            let rest = start.sub(&Frac::number(number))?;
            let all = row(&open_end.add(&rest)?.add(&plain)?)?;
            rows::add(&all, &rows::number(number))?
        };
        if whole.is_empty() {
            Some(ends)
        } else {
            rows::add(&self.whole_powers(&whole, to)?, &ends)
        }
    }

    /// The upper limit without its `floor`.
    fn limit(&self) -> Option<Frac> {
        let to = self.to.as_ref()?;
        match to.keys().next()?.keys().next() {
            Some(Kernel::Fun("floor", a)) if to.len() == 1 => Some(a[0].clone()),
            _ => rows::inside(to),
        }
    }

    /// `Σ sin(n·x)`; here Mathcad takes the upper limit as it is.
    fn waves(&self, c: &Frac, sine: bool, arg: &Frac) -> Option<Row> {
        let (slope, rest) = self.line(arg)?;
        let first = self.first()?;
        if !rest.is_zero() {
            return None;
        }
        let half = slope.times((1, 2))?;
        let to = self.limit()?;
        let high = to.times((2, 1))?.add(&int(1))?;
        let half_row = row(&half)?;
        let high = rows::mul(&row(&high)?, &half_row)?;
        let below = rows::function("sin", &half_row)?;
        let above = if sine {
            let start = if matches!(first, 0 | 1) {
                rows::mul(&rows::function("cot", &half_row)?, &below)?
            } else {
                rows::function("cos", &row(&half.times((2 * first - 1, 1))?)?)?
            };
            rows::sub(&start, &rows::function("cos", &high)?)?
        } else {
            let start = rows::function("sin", &row(&half.times((2 * first - 1, 1))?)?)?;
            rows::sub(&rows::function("sin", &high)?, &start)?
        };
        let above = field::mul(&c.n, &above)?;
        let below = field::mul(&field::scale(&c.d, (2, 1))?, &below)?;
        rows::div(&above, &below)
    }

    /// Whether it is above 0, if that is known.
    fn sign(&self, f: &Frac) -> Option<bool> {
        match f.as_number() {
            Some(r) => Some(r.0 > 0),
            None => self.known.is_above(&shown(&row(f)?)?),
        }
    }

    fn endless(&self, lead: &Frac) -> Option<Total> {
        match self.sign(lead) {
            Some(plus) => Some(Total::Endless(!plus)),
            None => Some(Total::Sign(shown(&row(lead)?)?)),
        }
    }

    fn to_infinity(&self, part: &Part) -> Option<Total> {
        let first = self.first()?;
        let rat = &part.rat;
        let done = |f: &Frac| Some(Total::Row(row(f)?));
        match (&part.power, part.other.as_slice()) {
            (None, []) => {
                if let Some(p) = self.coefficients(rat) {
                    return match p.last() {
                        None => done(&int(0)),
                        Some(lead) => self.endless(lead),
                    };
                }
                let (whole, parts) = self.partial(rat)?;
                if let Some(lead) = whole.last() {
                    return self.endless(lead);
                }
                let mut total = int(0);
                let mut residues = int(0);
                for (x, all) in &parts {
                    if is_whole(&int(first).sub(x)?).is_some_and(|k| k < 1) {
                        return Some(Total::Undefined);
                    }
                    residues = residues.add(&all[0])?;
                    for (i, a) in all.iter().enumerate().skip(1) {
                        total = total.add(&a.mul(&zeta(i as i128 + 1, &int(first).sub(x)?)?)?)?;
                    }
                }
                if !residues.is_zero() {
                    return self.endless(&residues);
                }
                for (x, all) in &parts {
                    if !all[0].is_zero() {
                        total = total.sub(&all[0].mul(&digamma(&int(first).sub(x)?)?)?)?;
                    }
                }
                done(&total)
            }
            (Some(power), []) => self.geometric_to_infinity(rat, power),
            // `Σ x^n/n!`
            (power, [(Kernel::Fun("fact", a), -1)]) => {
                self.exponentials(rat, power.as_ref(), &a[0])
            }
            // `Σ 1/√n`
            (None, [(Kernel::Surd(q), e)]) if **q == Frac::kernel(self.n.clone()) && first == 1 => {
                let mut n = 0;
                let mut c = rat.clone();
                while self.mentions(&c) && n < 20 {
                    n += 1;
                    c = c.mul(&Frac::kernel(self.n.clone()))?;
                }
                if self.mentions(&c) {
                    return None;
                }
                let p = rat_sum(n, -*e)?;
                if p.0 <= p.1 {
                    return self.endless(&c);
                }
                done(&c.mul(&Frac::call("Zeta", vec![Frac::number(p)]))?)
            }
            (None, [(Kernel::Fun("sin" | "cos", a), 1)])
                if !self.mentions(rat) && self.line(&a[0])?.0.as_number().is_some() =>
            {
                Some(Total::Undefined)
            }
            _ => None,
        }
    }

    fn geometric_to_infinity(&self, rat: &Frac, power: &Power) -> Option<Total> {
        let first = self.first()?;
        let r = open(&power.base)?.pow(power.step)?;
        let polynomial = self.coefficients(rat);
        match value(&r) {
            Some(x) if x.abs() < 1.0 || x == -1.0 && polynomial.is_none() => {}
            Some(x) if x <= -1.0 => return Some(Total::Undefined),
            Some(_) => {
                let (n, _) = self.quotient(rat)?;
                return self.endless(n.last()?);
            }
            None if self.known.is_below_one(&shown(&row(&r)?)?) => {}
            None => return Some(Total::Below(shown(&row(&r)?)?)),
        }
        if let Some(p) = polynomial {
            return Some(Total::Row(row(&self.anti(&p, power)?.1)?));
        }
        // `Σ x^n/(n + k)`, `Σ (−1)^n/n²`
        let (whole, parts) = self.partial(rat)?;
        if !whole.is_empty() {
            return None;
        }
        let start = open(&raised(&power.base, &power.rest)?)?;
        let mut total = int(0);
        for (x, all) in &parts {
            let x = i32::try_from(is_whole(x)?).ok()?;
            let from = first - i128::from(x);
            if !(1..=50).contains(&from) {
                return None;
            }
            for (i, a) in all.iter().enumerate().filter(|(_, a)| !a.is_zero()) {
                let k = i as i128 + 1;
                let mut s = if k == 1 {
                    // `ln(2)` for `−ln(1/2)`
                    let of = int(1).sub(&r)?;
                    let small = of.as_number().is_some_and(|r| r.0 < r.1);
                    let of = if small { int(1).div(&of)? } else { of };
                    let ln = rows::inside(&rows::function("ln", &row(&of)?)?)?;
                    if small { ln } else { ln.neg() }
                } else if r.as_number() == Some((-1, 1)) {
                    let half = 2i128.checked_pow(u32::try_from(k).ok()? - 1)?;
                    zeta(k, &int(1))?.times(plain::rat(1 - half, half)?)?
                } else {
                    return None;
                };
                for j in 1..from {
                    let early =
                        r.pow(i32::try_from(j).ok()?)?.div(&int(j).pow(i32::try_from(k).ok()?)?)?;
                    s = s.sub(&early)?;
                }
                total = total.add(&s.mul(a)?.mul(&r.pow(x)?)?)?;
            }
        }
        Some(Total::Row(row(&total.mul(&start)?)?))
    }

    /// `Σ p(n)·x^n/n!` and `Σ x^(2·n)/(2·n)!`
    fn exponentials(&self, rat: &Frac, power: Option<&Power>, below: &Frac) -> Option<Total> {
        let first = self.first()?;
        let p = self.coefficients(rat)?;
        let (r, start) = match power {
            Some(p) => (open(&p.base)?.pow(p.step)?, open(&raised(&p.base, &p.rest)?)?),
            None => (int(1), int(1)),
        };
        let (step, by) = self.line(below)?;
        let (step, by) = (is_whole(&step)?, is_whole(&by)?);
        if first * step + by < 0 || !(0..=30).contains(&first) {
            return None;
        }
        let from_zero = match step {
            1 => {
                // Over the number below: n = j − by.
                let p = moved(&p, &int(-by))?;
                // As j·(j − 1)·…, each of which moves the series on.
                let mut left = p;
                let mut all = int(0);
                let mut k = 0;
                while !left.is_empty() {
                    let (q, rest) = split(&left, &[int(-k), int(1)])?;
                    let c = rest.first().cloned().unwrap_or_else(|| int(0));
                    all = all.add(&c.mul(&r.pow(i32::try_from(k).ok()?)?)?)?;
                    left = q;
                    k += 1;
                }
                let e = rows::exponential(&row(&r)?)?;
                let factor = r.pow(i32::try_from(-by).ok()?)?.mul(&start)?;
                // The numbers below `by` are too many.
                let mut early = int(0);
                for j in 0..by {
                    early = early.add(
                        &at(&self.coefficients(rat)?, &int(j - by))?
                            .mul(&r.pow(i32::try_from(j - by).ok()?)?)?
                            .times(rat_of_factorial(j)?)?,
                    )?;
                }
                all.mul(&rows::inside(&e)?)?.mul(&factor)?.sub(&early.mul(&start)?)?
            }
            2 if p.len() == 1 && matches!(by, 0 | 1) => {
                let turns = r.n.values().next().is_some_and(|x| x.0 < 0);
                let square = if turns { r.neg() } else { r.clone() };
                let w = match square.as_number() {
                    Some(_) => row(&square.root(false)?)?,
                    None => rows::kernel(Kernel::Surd(Box::new(square))),
                };
                let f = match (turns, by) {
                    (true, 0) => "cos",
                    (true, _) => "sin",
                    (false, 0) => "cosh",
                    (false, _) => "sinh",
                };
                let mut all = rows::function(f, &w)?;
                if by == 1 {
                    all = rows::div(&all, &w)?;
                }
                all = rows::mul(&row(&p[0].mul(&start)?)?, &all)?;
                rows::inside(&all)?
            }
            _ => return None,
        };
        let mut early = int(0);
        for j in 0..first {
            early = early.add(
                &at(&p, &int(j))?
                    .mul(&r.pow(i32::try_from(j).ok()?)?)?
                    .times(rat_of_factorial(j * step + by)?)?,
            )?;
        }
        let all = from_zero.sub(&early.mul(&start)?)?;
        Some(Total::Row(rows::div(&all.n, &all.d)?))
    }

    /// `Π`: numbers and names to a power, factorials for `n + k`, `Γ` for `n + 1/2`.
    fn product(&self, f: &Frac) -> Option<Total> {
        let first = self.first()?;
        if f.is_zero() {
            return Some(Total::Row(Row::new()));
        }
        let mut front = int(1);
        let mut lines: Vec<(Frac, i32)> = vec![];
        let mut out = rows::number((1, 1));
        let mut powers = false;
        for (side, sign) in [(&f.n, 1), (&f.d, -1)] {
            if let Some(p) =
                Frac::new(side.clone(), field::number((1, 1))).and_then(|f| self.coefficients(&f))
            {
                let (lead, all) = roots(&p)?;
                front = front.mul(&lead.pow(sign)?)?;
                lines.extend(all.into_iter().map(|(x, k)| (x, sign * k as i32)));
                continue;
            }
            // `a·2^n`
            let (m, r) = side.iter().next().filter(|_| side.len() == 1)?;
            front = front.mul(&Frac::number(*r).pow(sign)?)?;
            for (k, e) in m {
                match k {
                    k if *k == self.n => lines.push((int(0), sign * e)),
                    k if self.free(k) => {
                        front = front.mul(&Frac::kernel(k.clone()).pow(sign * e)?)?
                    }
                    Kernel::Fun(POWER, a) if !self.mentions(&a[0]) => {
                        powers = true;
                        let p = self.coefficients(&a[1].times((i128::from(sign * e), 1))?)?;
                        let to = rows::inside(self.to.as_ref()?)?;
                        let x = self.whole_powers(&p, &to)?;
                        out = rows::mul(&out, &rows::to_the(&rows::outside(&a[0])?, &x)?)?;
                    }
                    _ => return None,
                }
            }
        }
        let Some(to) = &self.to else {
            if powers {
                return None;
            }
            return self.product_to_infinity(&front, &lines);
        };
        if front.as_number() != Some((1, 1)) {
            let count = rows::outside(&rows::inside(to)?.sub(&int(first - 1))?)?;
            for (p, sign) in [(&front.n, 1), (&front.d, -1)] {
                let mut all: Vec<Row> = vec![];
                match p.iter().next().filter(|_| p.len() == 1) {
                    Some((m, r)) => {
                        if *r != (1, 1) {
                            all.push(rows::number(*r));
                        }
                        for (k, e) in m {
                            all.push(rows::power(&rows::kernel(k.clone()), *e)?);
                        }
                    }
                    None => all.push(p.clone()),
                }
                for b in all {
                    out = rows::mul(&out, &rows::power(&rows::to_the(&b, &count)?, sign)?)?;
                }
            }
        }
        let to = rows::inside(to)?;
        for (x, e) in lines {
            let start = int(first).sub(&x)?;
            let end = to.sub(&x)?;
            let (above, below) = match is_whole(&start) {
                Some(k) if k <= 0 && e > 0 => return Some(Total::Row(Row::new())),
                Some(k) if k <= 0 => return Some(Total::Undefined),
                Some(k) => (
                    rows::factorial(&rows::outside(&end)?)?,
                    rows::factorial(&rows::number((k - 1, 1)))?,
                ),
                None => (rows::call("Γ", &[row(&end.add(&int(1))?)?])?, gamma(&start)?),
            };
            out = rows::mul(&out, &rows::power(&rows::div(&above, &below)?, e)?)?;
        }
        Some(Total::Row(out))
    }

    fn product_to_infinity(&self, front: &Frac, lines: &[(Frac, i32)]) -> Option<Total> {
        let first = self.first()?;
        if lines.iter().any(|(x, e)| is_whole(x).is_some_and(|x| x >= first) && *e > 0) {
            return Some(Total::Row(Row::new()));
        }
        let zero = Some(Total::Row(Row::new()));
        let degree: i32 = lines.iter().map(|(_, e)| e).sum();
        match degree {
            0 => {}
            d if d < 0 => return zero,
            _ => return self.endless(front),
        }
        match value(front) {
            Some(1.0) => {}
            Some(x) if x.abs() < 1.0 => return zero,
            Some(x) if x > 1.0 => return Some(Total::Endless(false)),
            Some(_) => return Some(Total::Undefined),
            None if self.known.is_below_one(&shown(&row(front)?)?) => return zero,
            None => return Some(Total::Below(shown(&row(front)?)?)),
        }
        // Π (1 + c/n + …) is ∞ for c > 0 and 0 for c < 0.
        let mut drift = int(0);
        for (x, e) in lines {
            drift = drift.sub(&x.times((i128::from(*e), 1))?)?;
        }
        if !drift.is_zero() {
            return if self.sign(&drift)? { Some(Total::Endless(false)) } else { zero };
        }
        let mut out = rows::number((1, 1));
        for (x, e) in lines {
            out = rows::mul(&out, &rows::power(&gamma(&int(first).sub(x)?)?, -e)?)?;
        }
        Some(Total::Row(out))
    }
}

/// `n − k/2` for roots: a power of `n` and one of `√n`.
fn rat_sum(n: i32, halves: i32) -> Option<Rat> {
    rat(i128::from(2 * n + halves), 2)
}

fn rat_of_factorial(n: i128) -> Option<Rat> {
    rat(1, (1..=n).try_fold(1i128, i128::checked_mul)?)
}

/// The number, if there are no names in it but `π` and `e`.
fn value(f: &Frac) -> Option<f64> {
    let side = |p: &Row| -> Option<f64> {
        p.iter().try_fold(0.0, |s, (m, r)| {
            let mut one = r.0 as f64 / r.1 as f64;
            for (k, e) in m {
                let x = match k {
                    Kernel::Name(n) if n == "π" => std::f64::consts::PI,
                    Kernel::Fun("exp", a) => value(&a[0])?.exp(),
                    Kernel::Fun(f @ ("sin" | "cos" | "ln"), a) => {
                        let x = value(&a[0])?;
                        match *f {
                            "sin" => x.sin(),
                            "cos" => x.cos(),
                            _ => x.ln(),
                        }
                    }
                    Kernel::Root(n) if *n > 0 => (*n as f64).sqrt(),
                    _ => return None,
                };
                one *= x.powi(*e);
            }
            Some(s + one)
        })
    };
    Some(side(&f.n)? / side(&f.d)?)
}

/// Roots a whole number apart, with the numbers above them and the sum of those.
#[allow(clippy::type_complexity)]
fn classes(parts: &[(Frac, Vec<Frac>)]) -> Option<Vec<(Vec<(Frac, Frac)>, Frac)>> {
    let mut out: Vec<(Vec<(Frac, Frac)>, Frac)> = vec![];
    for (x, all) in parts.iter().filter(|(_, a)| !a[0].is_zero()) {
        let a = all[0].clone();
        let same = |c: &&mut (Vec<(Frac, Frac)>, Frac)| {
            x.sub(&c.0[0].0).is_some_and(|d| is_whole(&d).is_some())
        };
        match out.iter_mut().find(same) {
            Some((class, sum)) => {
                *sum = sum.add(&a)?;
                class.push((x.clone(), a));
            }
            None => out.push((vec![(x.clone(), a.clone())], a)),
        }
    }
    Some(out)
}

fn euler() -> Frac {
    Frac::name(&Ident::new("γ"))
}

/// `Psi(z)`, for whole numbers and halves without it.
pub(crate) fn digamma(z: &Frac) -> Option<Frac> {
    let step = |from: Rat, to: Rat| -> Option<Rat> {
        let (mut s, mut x) = ((0, 1), from);
        while x != to {
            s = field::plus(s, field::turned(x)?)?;
            x = field::plus(x, (1, 1))?;
        }
        Some(s)
    };
    match z.as_number() {
        Some((n, 1)) if (1..=40).contains(&n) => Frac::number(step((1, 1), (n, 1))?).sub(&euler()),
        Some((n, 2)) if (1..=40).contains(&n) => {
            let two = Frac::call("ln", vec![int(2)]).times((2, 1))?;
            Frac::number(step((1, 2), (n, 2))?).sub(&euler())?.sub(&two)
        }
        Some((n, 1)) if n < 1 => None,
        _ => function_of("Psi", std::slice::from_ref(z)),
    }
}

/// `1/z^k + 1/(z + 1)^k + …` for `k` above 1.
pub(crate) fn zeta(k: i128, z: &Frac) -> Option<Frac> {
    let e = i32::try_from(k).ok()?;
    let whole = || -> Option<Frac> {
        // `π^k·a/b` for even ones, by k·(k + 1/2)·ζ(k) = … of the smaller ones.
        if k % 2 == 0 && k <= 20 {
            let mut all: Vec<Rat> = vec![(1, 6)];
            for n in 2..=k / 2 {
                let mut s = (0, 1);
                for i in 1..n {
                    s = field::plus(s, field::by(all[i as usize - 1], all[(n - i) as usize - 1])?)?;
                }
                all.push(field::by(s, rat(2, 2 * n + 1)?)?);
            }
            let r = *all.last()?;
            return Frac::pi().pow(e)?.times(r);
        }
        Some(Frac::call("Zeta", vec![int(k)]))
    };
    match z.as_number() {
        Some((n, 1)) if (1..=40).contains(&n) => {
            (1..n).try_fold(whole()?, |s, i| s.sub(&int(1).div(&int(i).pow(e)?)?))
        }
        // The odd numbers.
        Some((n, 2)) if (1..=40).contains(&n) => {
            let all = whole()?.times((2i128.checked_pow(e as u32)? - 1, 1))?;
            (0..(n - 1) / 2).try_fold(all, |s, i| s.sub(&Frac::number(rat(2, 2 * i + 1)?).pow(e)?))
        }
        Some((n, 1)) if n < 1 => None,
        _ => {
            let factor = rat(if k % 2 == 0 { 1 } else { -1 }, (1..k).product())?;
            function_of("Psi", &[int(k - 1), z.clone()])?.times(factor)
        }
    }
}

/// `Γ(z)`
fn gamma(z: &Frac) -> Option<Row> {
    match z.as_number() {
        Some((n, 1)) if n < 1 => None,
        Some((n, 1)) => rows::factorial(&rows::number((n - 1, 1))),
        Some((n, 2)) if (1..=30).contains(&n) => {
            let mut r = (1, 1);
            let mut x = 1;
            while x < n {
                r = field::by(r, (x, 2))?;
                x += 2;
            }
            rows::scaled(&rows::kernel(Kernel::Surd(Box::new(Frac::pi()))), r)
        }
        _ => rows::call("Γ", &[row(z)?]),
    }
}

/// `Σ` or `Π` with both limits there.
fn parts_of(e: &Expr) -> Option<(bool, &Ident, &Expr, &Expr, &Expr)> {
    let Expr::Apply { op: op @ (Op::Summation | Op::Product), args } = e else { return None };
    let [Expr::Apply { op: Op::Equal, args: from }, to, body] = args.as_slice() else {
        return None;
    };
    let [Expr::Id { name, .. }, from] = from.as_slice() else { return None };
    Some((*op == Op::Product, name, from, to, body))
}

/// Whether there is a `Σ` or `Π` in it.
pub(crate) fn has(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Summation | Op::Product, .. } => true,
        Expr::Apply { args, .. } | Expr::Sequence(args) | Expr::Matrix { items: args, .. } => {
            args.iter().any(has)
        }
        Expr::Call { func, args } => has(func) || args.iter().any(has),
        Expr::Parens(a) => has(a),
        _ => false,
    }
}

pub(crate) fn is(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Summation | Op::Product, .. })
}

pub(crate) fn infinity(minus: bool) -> Expr {
    let e = Expr::id("∞");
    if minus { Expr::apply(Op::Neg, [e]) } else { e }
}

/// One `Σ` or `Π`: worked out, or as it was. `whole` are the names that are whole numbers.
pub(crate) fn worked_out(e: &Expr, known: &Assumed, whole: &[Ident]) -> Result<Expr, String> {
    let Some((is_product, name, from, to, body)) = parts_of(e) else {
        return Err("Hier fehlt noch etwas (leerer Platzhalter).".into());
    };
    let empty = |e: &Expr| matches!(e, Expr::Placeholder);
    if [from, to, body].into_iter().any(empty) {
        return Err("Hier fehlt noch etwas (leerer Platzhalter).".into());
    }
    let sum = if is_product { "Das Produkt" } else { "Die Summe" };
    match total(is_product, name, from, to, body, known, whole) {
        Some((Total::Row(p), decimal)) => {
            let shown = if decimal {
                // Opened, as decimals always are.
                open(&p).and_then(|f| {
                    if field::as_number(&f.d).is_some() {
                        Writer::new(true).show(&rows::outside(&f)?, false)
                    } else {
                        field::Pen::DECIMAL.show(&f, field::Look::Top)
                    }
                })
            } else {
                shown(&p)
            };
            let waves = matches!(rows::read(body).and_then(|b| rows::inside(&b)), Some(b)
                if b.has(&|k| matches!(k, Kernel::Fun("sin" | "cos", _))));
            let shown = if waves { shown.map(count_first) } else { shown };
            Ok(shown.unwrap_or_else(|| e.clone()))
        }
        Some((Total::Endless(minus), _)) => Ok(infinity(minus)),
        Some((Total::Undefined, _)) => Ok(Expr::id("undefined")),
        Some((Total::Below(on), _)) => {
            let how = match (&on, first_name(&on)) {
                (Expr::Id { .. }, _) => format!("assume, |{on}| < 1"),
                (_, Some(name)) => format!("assume, {name} > 0, {name} < 1"),
                _ => "assume".into(),
            };
            Err(format!(
                "→: {sum} bis ∞ hängt davon ab, ob |{on}| < 1 ist.\nMit einer Bedingung geht es: {how}"
            ))
        }
        Some((Total::Sign(on), _)) => Err(format!(
            "→: {sum} bis ∞ hängt vom Vorzeichen von {on} ab.\nMit einer Bedingung geht es: assume, {} > 0",
            first_name(&on).map_or_else(|| on.to_string(), |n| n.to_string())
        )),
        None => Ok(e.clone()),
    }
}

fn first_name(e: &Expr) -> Option<Ident> {
    match e {
        Expr::Id { name, .. } if simplest::has_name(e) => Some(name.clone()),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().find_map(first_name),
        Expr::Parens(a) => first_name(a),
        _ => None,
    }
}

/// `cos(((2·m + 1)·x)/2)`: the number of the last wave comes first.
fn count_first(e: Expr) -> Expr {
    let all = |v: Vec<Expr>| v.into_iter().map(count_first).collect::<Vec<_>>();
    match e {
        Expr::Apply { op: Op::Mult, args } if matches!(args.as_slice(), [a, Expr::Parens(_)] if !matches!(a, Expr::Parens(_))) => {
            Expr::Apply { op: Op::Mult, args: args.into_iter().rev().collect() }
        }
        Expr::Apply { op, args } => Expr::Apply { op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func, args: all(args) },
        e => e,
    }
}

fn total(
    is_product: bool,
    name: &Ident,
    from: &Expr,
    to: &Expr,
    body: &Expr,
    known: &Assumed,
    whole: &[Ident],
) -> Option<(Total, bool)> {
    let decimal = [from, to, body].into_iter().any(crate::input::has_decimal);
    // `Σ combin(m, k) = 2^m`
    if !is_product
        && let Expr::Call { func, args } = body
        && let [m, Expr::Id { name: k, .. }] = args.as_slice()
        && matches!(func.as_ref(), Expr::Id { name, .. } if name.sub.is_none() && name.base == "combin")
        && k == name
        && m == to
        && rows::as_number(&rows::read(from)?) == Some((0, 1))
    {
        return Some((Total::Row(rows::to_the(&rows::number((2, 1)), &rows::read(to)?)?), false));
    }
    let n = Kernel::Name(plain::sortable(name));
    // A name that is a whole number, or a sum of such.
    let whole_row = |p: &Row| {
        p.iter().all(|(m, r)| {
            r.1 == 1
                && m.iter().all(|(k, e)| {
                    *e > 0
                        && match k {
                            Kernel::Fun("floor", _) => true,
                            Kernel::Name(s) => {
                                whole.iter().any(|w| plain::sortable(w) == *s)
                                    || known.whole_names().any(|w| plain::sortable(w) == *s)
                            }
                            _ => false,
                        }
                })
        })
    };
    let floor = |p: &Row| if whole_row(p) { Some(p.clone()) } else { rows::function("floor", p) };
    let low = rows::read(from)?;
    let start = floor(&low)?;
    let shift = open(&low)?.sub(&open(&start)?)?;
    let end = match crate::input::infinity(to) {
        Some(crate::input::PLUS_INFINITY) => None,
        Some(_) => return None,
        None if is_product => Some(rows::read(to)?),
        None => {
            let to = rows::read(to)?;
            // From a name on it is counted from there.
            Some(if shift.is_zero() {
                floor(&to)?
            } else if rows::as_number(&low).is_some() {
                floor(&rows::sub(&to, &row(&shift)?)?)?
            } else {
                let way = rows::sub(&to, &low)?;
                rows::call("floor", &[rows::add(&start, &bracketed(&way)?)?])?
            })
        }
    };
    if let Some(end) = &end
        && rows::as_number(end).is_some()
        && rows::as_number(&start).is_some()
    {
        return None;
    }
    let mut f = open(&rows::read(body)?)?;
    let series = Series { name, n, from: rows::inside(&start)?, to: end, known, decimal };
    if !shift.is_zero() {
        if is_product {
            return None;
        }
        f = open(&rows::outside(&at(&series.coefficients(&f)?, &Frac::name(name).add(&shift)?)?)?)?;
    }
    let total = if is_product { series.product(&f)? } else { series.sum(&f)? };
    if let Total::Row(p) = &total
        && rows::inside(p)?.has(&|k| *k == series.n)
        && !crate::system::mentions(to, name)
    {
        return None;
    }
    Some((total, decimal))
}

/// A sum in brackets of its own.
fn bracketed(p: &Row) -> Option<Row> {
    if p.len() < 2 {
        return Some(p.clone());
    }
    Some(rows::kernel(Kernel::Fun(BRACKET, vec![rows::inside(p)?])))
}

/// From one whole number to another, written out, the last one of a sum first.
pub(crate) fn written_out(e: &Expr) -> Option<Expr> {
    let (is_product, name, from, to, body) = parts_of(e)?;
    let decimal = [from, to].into_iter().any(crate::input::has_decimal);
    let number = |e: &Expr| rows::as_number(&rows::read(e)?);
    let (from, to) = (number(from)?, number(to)?);
    if from.1 != 1 {
        return None;
    }
    let (from, to) = (from.0, to.0.div_euclid(to.1));
    let (from, to) = (from.min(to), from.max(to));
    if to - from >= 1000 {
        return None;
    }
    let name = Expr::Id { name: name.clone(), label: None, contextual: false };
    let one = |k: i128| {
        let k = Expr::real(k.to_string());
        let k = if from < 0 { paren(k) } else { k };
        match crate::known::without_brackets(simplest::put_in(body, &[(name.clone(), k)])) {
            e @ (Expr::Real(_) | Expr::Id { .. } | Expr::Call { .. }) => e,
            e => paren(e),
        }
    };
    let op = if is_product { Op::Mult } else { Op::Plus };
    let join = |a, b| Expr::apply(op, [a, b]);
    if is_product {
        return (from..=to).map(one).reduce(join);
    }
    let all = (from..=to).rev().map(one).reduce(join)?;
    // With a decimal limit the numbers are decimals too.
    Some(if decimal { join(all, Expr::real("0.0")) } else { all })
}

fn each(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    if is(e) {
        f(e);
    }
    match e {
        Expr::Apply { args, .. } | Expr::Sequence(args) | Expr::Matrix { items: args, .. } => {
            args.iter().for_each(|a| each(a, f));
        }
        Expr::Call { func, args } => {
            each(func, f);
            args.iter().for_each(|a| each(a, f));
        }
        Expr::Parens(a) => each(a, f),
        _ => {}
    }
}

/// The variables of every `Σ` and `Π`.
pub(crate) fn variables(e: &Expr) -> Vec<Ident> {
    let mut all = vec![];
    each(e, &mut |e| all.extend(parts_of(e).map(|p| p.1.clone())));
    all
}

/// Every `Σ` and `Π` in it.
pub(crate) fn unsolved(e: &Expr) -> Vec<Expr> {
    let mut all = vec![];
    each(e, &mut |e| all.push(e.clone()));
    all
}

/// The name in the upper limit.
pub(crate) fn name_in_limit(e: &Expr) -> Option<Ident> {
    if let Some((_, _, _, to, _)) = parts_of(e) {
        return first_name(to);
    }
    match e {
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().find_map(name_in_limit),
        Expr::Parens(a) => name_in_limit(a),
        _ => None,
    }
}

/// The largest lower limit.
pub(crate) fn lowest(e: &Expr) -> i64 {
    let own = match parts_of(e) {
        Some((_, _, Expr::Real(s), _, _)) => s.parse().unwrap_or(1),
        _ => i64::MIN,
    };
    let args: &[Expr] = match e {
        Expr::Apply { args, .. } | Expr::Call { args, .. } | Expr::Sequence(args) => args,
        Expr::Parens(a) => std::slice::from_ref(a),
        _ => &[],
    };
    args.iter().map(lowest).max().unwrap_or(i64::MIN).max(own)
}

/// Several `Σ` added up: `m³/3 + m² + (2·m)/3` for `Σ n + Σ n²`, if that is shorter.
pub(crate) fn together(e: &Expr) -> Option<Expr> {
    if crate::input::has_decimal(e) {
        return None;
    }
    let p = rows::read(e)?;
    let f = open(&p)?;
    let mut all = vec![p];
    all.extend(rows::outside(&f));
    all.extend(row(&f));
    shown(&cheapest(all)?)
}

/// `expand`: `x·x^m/(x − 1) − x/(x − 1)`
pub(crate) fn expanded(e: &Expr) -> Option<Expr> {
    if crate::input::has_decimal(e) {
        return None;
    }
    let f = open(&rows::read(e)?)?;
    if field::as_number(&f.d).is_some() || !f.has(&|k| matches!(k, Kernel::Fun(POWER, _))) {
        return None;
    }
    // `x^(m + 1)` is `x·x^m`.
    let f = f.map(&|k, e| {
        let one = match k {
            Kernel::Fun(POWER, a) => {
                let by = a[1].n.get(&Mono::new()).copied().unwrap_or((0, 1));
                let by = field::by(by, field::turned(field::as_number(&a[1].d)?)?)?;
                let base = rows::outside(&a[0])?;
                let rest = rows::to_the(&base, &rows::outside(&a[1].sub(&Frac::number(by))?)?)?;
                rows::inside(&rest)?.mul(&open(&raised(&base, &Frac::number(by))?)?)?
            }
            k => Frac::kernel(k.clone()),
        };
        one.pow(e)
    })?;
    let mut out = Row::new();
    for (m, r) in &f.n {
        out = rows::add(&out, &rows::div(&Row::from([(m.clone(), *r)]), &f.d)?)?;
    }
    shown(&out)
}

/// Above and below the line, if there is only a number below.
pub(crate) fn over_number(e: &Expr) -> Option<(Expr, Expr)> {
    let f = open(&rows::read(e)?)?;
    let d = field::as_number(&f.d).filter(|d| *d != (1, 1) && !crate::input::has_decimal(e))?;
    Some((shown(&f.n)?, Expr::real(d.0.to_string())))
}

/// `floor(10)`, `Psi(11)`, `Psi(1, 3)` and `Zeta(2)` as what they are, once a number was put in.
pub(crate) fn numbers(e: &Expr) -> Expr {
    let all = |v: &[Expr]| v.iter().map(numbers).collect::<Vec<_>>();
    match e {
        Expr::Call { func, args } => {
            let args = all(args);
            let name = match func.as_ref() {
                Expr::Id { name, .. } if name.sub.is_none() => name.base.as_str(),
                _ => "",
            };
            let z: Vec<Option<Frac>> = args
                .iter()
                .map(|a| open(&rows::read(a)?).filter(|f| f.as_number().is_some()))
                .collect();
            let new = match (name, z.as_slice()) {
                ("floor", [Some(z)]) => z.as_number().map(|r| int(r.0.div_euclid(r.1))),
                ("Psi", [Some(z)]) => digamma(z),
                ("Psi", [Some(k), Some(z)]) => {
                    is_whole(k).filter(|k| (1..=8).contains(k)).and_then(|k| {
                        // The other way round: ζ(k + 1, z) = ±Psi(k, z)/k!
                        let factor = if k % 2 == 1 { 1 } else { -1 };
                        zeta(k + 1, z)?.times((factor * (1..=k).product::<i128>(), 1))
                    })
                }
                ("Zeta", [Some(k)]) => {
                    is_whole(k).filter(|k| (2..=20).contains(k)).and_then(|k| zeta(k, &int(1)))
                }
                _ => None,
            };
            match new.and_then(|f| shown(&row(&f)?)) {
                Some(e @ Expr::Real(_)) => e,
                Some(e) => paren(e),
                None => Expr::Call { func: func.clone(), args },
            }
        }
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Sequence(v) => Expr::Sequence(all(v)),
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: all(items) }
        }
        Expr::Parens(a) => paren(numbers(a)),
        e => e.clone(),
    }
}
