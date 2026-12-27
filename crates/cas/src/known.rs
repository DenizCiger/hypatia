//! What Mathcad works out around a formula (recorded in known.txt): relations between
//! numbers are 1 or 0, a double solution stands twice, and `√(2·x)` is `√2·√x`.
use crate::plain::{self, Atom, Factors, Rat, Sum, rat};
use crate::simplest::{gcd, has_name};
use crate::{Fricas, Task, inequality, radicals};
use hypatia_model::{Expr, Ident, Op};
use std::cmp::Ordering;
use std::collections::BTreeMap;

impl Fricas {
    /// `2 > 1` is 1, `x + 1 = 2` stays an equation. `None` if this is no relation, or one that
    /// others know more about.
    pub(crate) fn relation(&mut self, e: &Expr, task: &Task) -> Option<Result<Expr, String>> {
        let Expr::Apply { op, args } = e else { return None };
        let [a, b] = args.as_slice() else { return None };
        let one_or_zero = match task {
            Task::Simplify | Task::SimplifyWord => ["0", "1"],
            Task::Float(_) => ["0.0", "1.0"],
            _ => return None,
        };
        let simple = matches!(op, Op::Equal | Op::NotEqual) || inequality::is_inequality(e);
        if !simple || args.iter().any(inequality::is_solution) {
            return None;
        }
        // `(1.5 − m)/s = 2.0`
        let before = self.decimals;
        self.decimals |= crate::input::has_decimal(e);
        let mut side = |e: &Expr| {
            let got = self.evaluate(e, &Task::Simplify).map(without_brackets)?;
            Ok(match self.integrals_in_short(e, &got, false) {
                Ok(Some(e)) => e,
                _ => got,
            })
        };
        let both = (side(a), side(b));
        self.decimals = before;
        let (a, b) = match both {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => return Some(Err(e)),
        };
        if let Some(yes) = self.holds(*op, &a, &b) {
            return Some(Ok(Expr::real(one_or_zero[usize::from(yes)])));
        }
        (*op == Op::Equal && matches!(task, Task::Simplify))
            .then(|| Ok(Expr::apply(Op::Equal, [a, b])))
    }

    /// Whether `a op b`, if that can be told.
    fn holds(&mut self, op: Op, a: &Expr, b: &Expr) -> Option<bool> {
        let order = if a == b {
            Ordering::Equal
        } else if let (Some(a), Some(b)) = (plain::with_number(a), plain::with_number(b)) {
            a.0.checked_mul(b.1)?.cmp(&b.0.checked_mul(a.1)?)
        } else if has_name(a) || has_name(b) {
            return None;
        } else {
            let (a, b) = (self.value(a).ok()??, self.value(b).ok()??);
            if (a - b).abs() <= 1e-14 * a.abs().max(b.abs()) {
                Ordering::Equal
            } else {
                a.partial_cmp(&b)?
            }
        };
        Some(match op {
            Op::Equal => order.is_eq(),
            Op::NotEqual => order.is_ne(),
            Op::Less => order.is_lt(),
            Op::LessOrEqual => order.is_le(),
            Op::Greater => order.is_gt(),
            Op::GreaterOrEqual => order.is_ge(),
            _ => return None,
        })
    }

    /// All solutions of `e` for `v` if there are double ones, which stand there twice.
    pub(crate) fn repeated(&mut self, e: &Expr, v: &Ident) -> Option<Vec<Expr>> {
        if crate::input::has_decimal(e) {
            return None;
        }
        let s = radicals::as_zero(e)?;
        if radicals::coefficients(&s, v)?.len() < 3 {
            return None;
        }
        let one = Sum::from([(Factors::new(), (1, 1))]);
        let (whole, _) = crate::simplest::whole_numbers(&s, &one)?;
        let factors = self.factors(&whole).ok()??.factors;
        let with_v = |f: &Sum| radicals::coefficients(f, v).is_some_and(|c| c.len() > 1);
        let factors: Vec<(Sum, i32)> = factors.into_iter().filter(|(f, _)| with_v(f)).collect();
        if factors.iter().all(|(_, k)| *k < 2) {
            return None;
        }
        let task = Task::Solve(Some(v.clone()));
        let list = |e| if let Expr::Sequence(all) = e { all } else { vec![e] };
        let mut groups = vec![];
        for (f, k) in factors {
            let all = list(self.evaluate(&plain::show(&f)?, &task).ok()?);
            groups.push((all, usize::try_from(k).ok()?));
        }
        // They may be there already, in the order they are written in.
        let count: usize = groups.iter().map(|(all, k)| all.len() * k).sum();
        let numbers = |all: &[Expr]| all.iter().all(|e| plain::with_number(e).is_some());
        if let Ok(all) = self.run(e, &task).map(list)
            && all.len() >= count
            && numbers(&all)
        {
            return Some(all);
        }
        groups.sort_by_cached_key(|(all, _)| all.first().map(crate::kind_of_solution));
        Some(groups.into_iter().flat_map(|(all, k)| vec![all; k].concat()).collect())
    }
}

pub(crate) fn without_brackets(e: Expr) -> Expr {
    match e {
        Expr::Parens(a) => without_brackets(*a),
        e => e,
    }
}

/// A finished result: no brackets around it, and `1 + 1i` with the real part first.
pub(crate) fn finished(e: Expr) -> Expr {
    let imaginary =
        |e: &Expr| matches!(e, Expr::Real(s) if hypatia_model::imag_literal(s).is_some());
    match without_brackets(e) {
        Expr::Apply { op: Op::Plus, mut args } if matches!(args.as_slice(), [i, r @ Expr::Real(_)] if imaginary(i) && !imaginary(r)) =>
        {
            args.swap(0, 1);
            Expr::Apply { op: Op::Plus, args }
        }
        // `−(33/100)`
        Expr::Apply { op: Op::Div, args }
            if matches!(args.as_slice(), [_, Expr::Real(_)])
                && let Some(n) = negative(&args[0]) =>
        {
            Expr::apply(Op::Neg, [Expr::apply(Op::Div, [n, args[1].clone()])])
        }
        Expr::Apply { op: Op::Div, args } => {
            Expr::Apply { op: Op::Div, args: args.into_iter().map(finished_part).collect() }
        }
        e => e,
    }
}

/// The number that `e` is with a minus in front.
fn negative(e: &Expr) -> Option<Expr> {
    match e {
        Expr::Real(s) => s.strip_prefix('-').filter(|s| !s.ends_with('i')).map(Expr::real),
        Expr::Apply { op: Op::Neg, args } if matches!(args.as_slice(), [Expr::Real(s)] if !s.ends_with('i')) => {
            args.first().cloned()
        }
        _ => None,
    }
}

fn finished_part(e: Expr) -> Expr {
    if matches!(e, Expr::Apply { op: Op::Plus, .. }) { finished(e) } else { e }
}

/// `x·1`, `x/1` and `x + 0` are `x` before `float` writes the numbers out.
pub(crate) fn without_ones(e: &Expr) -> Expr {
    let is = |e: &Expr, n: &str| matches!(e, Expr::Real(s) if s == n);
    match e {
        Expr::Parens(a) => match without_ones(a) {
            a @ (Expr::Id { .. } | Expr::Parens(_)) => a,
            a => Expr::Parens(Box::new(a)),
        },
        Expr::Apply { op, args } => {
            let mut args: Vec<Expr> = args.iter().map(without_ones).collect();
            match (op, args.as_slice()) {
                (Op::Mult | Op::Scale | Op::Div, [_, b]) if is(b, "1") => args.swap_remove(0),
                (Op::Pow, [_, b]) if is(b, "1") => args.swap_remove(0),
                (Op::Plus | Op::Minus, [_, b]) if is(b, "0") => args.swap_remove(0),
                (Op::Mult | Op::Scale, [a, _]) if is(a, "1") => args.swap_remove(1),
                (Op::Plus, [a, _]) if is(a, "0") => args.swap_remove(1),
                _ => Expr::Apply { op: *op, args },
            }
        }
        e => e.clone(),
    }
}

/// What stands under a root, or is multiplied with one.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Base {
    Name(String),
    /// Not a single name: `√(x + 1)` has it once. A square of it is not worked out.
    Whole(Sum),
}

/// A product with roots: roots of numbers (`√2·√3`), and how many halves each name has as its power.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Product {
    roots: Vec<i128>,
    halves: BTreeMap<Base, i32>,
}

type Rooted = BTreeMap<Product, Rat>;

fn times(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.0)?, a.1.checked_mul(b.1)?)
}

/// `n` as `k²·m`.
fn squares(mut n: i128) -> Option<(i128, i128)> {
    let (mut k, mut d) = (1, 2);
    while d * d <= n {
        while n % (d * d) == 0 {
            n /= d * d;
            k *= d;
        }
        d += 1;
        if d > 100_000 {
            return None;
        }
    }
    Some((k, n))
}

impl Product {
    fn times(&self, other: &Product, mut r: Rat) -> Option<(Product, Rat)> {
        let mut out = self.clone();
        for m in &other.roots {
            let mut m = *m;
            while let Some(i) = out.roots.iter().position(|n| gcd(*n, m) > 1) {
                let n = out.roots.remove(i);
                let g = gcd(n, m);
                r = times(r, (g, 1))?;
                m = (n / g).checked_mul(m / g)?;
            }
            if m != 1 {
                out.roots.push(m);
            }
        }
        out.roots.sort_unstable();
        for (b, k) in &other.halves {
            let sum = out.halves.remove(b).unwrap_or(0).checked_add(*k)?;
            if matches!(b, Base::Whole(_)) && sum.abs() > 1 {
                return None;
            }
            if sum != 0 {
                out.halves.insert(b.clone(), sum);
            }
        }
        Some((out, r))
    }

    /// `1/√2` is `√2/2`.
    fn inverse(&self, r: Rat) -> Option<(Product, Rat)> {
        let mut r = rat(r.1, r.0)?;
        for m in &self.roots {
            r = times(r, (1, *m))?;
        }
        let halves = self.halves.iter().map(|(b, k)| (b.clone(), -k)).collect();
        Some((Product { roots: self.roots.clone(), halves }, r))
    }

    fn has_root(&self) -> bool {
        self.halves.values().any(|k| k % 2 != 0)
    }

    fn show(&self, (n, d): Rat) -> Option<Expr> {
        let number = |n: i128| Expr::real(n.to_string());
        let root = |e| Expr::apply(Op::Sqrt, [e]);
        let one = |b: &Base, k: i32| -> Option<Expr> {
            let base = match b {
                Base::Name(n) => plain::name(n),
                Base::Whole(s) => return Some(root(plain::under_root_of(s)?)),
            };
            Some(match k {
                1 => root(base),
                2 => base,
                k if k % 2 == 0 => Expr::apply(Op::Pow, [base, number((k / 2).into())]),
                k => {
                    let k = Expr::apply(Op::Div, [number(k.into()), number(2)]);
                    Expr::apply(Op::Pow, [base, k])
                }
            })
        };
        let side = |n: i128, roots: &[i128], above: bool| -> Option<Option<Expr>> {
            let mut all: Vec<Expr> = if n == 1 { vec![] } else { vec![number(n)] };
            all.extend(roots.iter().map(|m| root(number(*m))));
            for (b, k) in self.halves.iter().filter(|(_, k)| (**k > 0) == above) {
                all.push(one(b, k.abs())?);
            }
            Some(all.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b])))
        };
        let top = side(n, &self.roots, true)?.unwrap_or_else(|| number(1));
        Some(match side(d, &[], false)? {
            Some(below) => Expr::apply(Op::Div, [top, below]),
            None => top,
        })
    }
}

fn single(p: Product, r: Rat) -> Rooted {
    if r.0 == 0 { Rooted::new() } else { Rooted::from([(p, r)]) }
}

/// `split` says whether there is a root of a name with a number in it.
fn read(e: &Expr, split: &mut bool) -> Option<Rooted> {
    let the_one = |r: Rooted| if r.len() == 1 { r.into_iter().next() } else { None };
    Some(match e {
        Expr::Real(_) => single(Product::default(), plain::with_number(e)?),
        Expr::Id { name, .. } if !name.is_infinity() => {
            let halves = BTreeMap::from([(Base::Name(plain::sortable(name)), 2)]);
            single(Product { halves, ..Product::default() }, (1, 1))
        }
        Expr::Parens(a) => read(a, split)?,
        Expr::Apply { op, args } => match (op, args.as_slice()) {
            (Op::Plus | Op::Minus, [a, b]) => {
                let mut all = read(a, split)?;
                for (p, r) in read(b, split)? {
                    let r = if *op == Op::Minus { (-r.0, r.1) } else { r };
                    let old = all.remove(&p).unwrap_or((0, 1));
                    let n = old.0.checked_mul(r.1)?.checked_add(r.0.checked_mul(old.1)?)?;
                    let sum = rat(n, old.1.checked_mul(r.1)?)?;
                    if sum.0 != 0 {
                        all.insert(p, sum);
                    }
                }
                all
            }
            (Op::Neg | Op::Minus, [a]) => {
                read(a, split)?.into_iter().map(|(p, r)| (p, (-r.0, r.1))).collect()
            }
            (Op::Mult | Op::Scale, [a, b]) => {
                let ((p, r), (q, s)) = (the_one(read(a, split)?)?, the_one(read(b, split)?)?);
                let (p, r) = p.times(&q, times(r, s)?)?;
                single(p, r)
            }
            (Op::Div, [a, b]) => {
                let ((p, r), (q, s)) = (the_one(read(a, split)?)?, the_one(read(b, split)?)?);
                let (q, s) = q.inverse(s)?;
                let (p, r) = p.times(&q, times(r, s)?)?;
                single(p, r)
            }
            (Op::Pow, [a, Expr::Real(k)]) => {
                let k: u32 = k.parse().ok().filter(|k| (1..=9).contains(k))?;
                let (base, r) = the_one(read(a, split)?)?;
                let (mut p, mut all) = (base.clone(), r);
                for _ in 1..k {
                    (p, all) = p.times(&base, times(all, r)?)?;
                }
                single(p, all)
            }
            (Op::Sqrt, [a]) => {
                let s = plain::read(a)?;
                let names = |f: &Factors| f.keys().all(|a| matches!(a, Atom::Name(_)));
                if s.is_empty() || !s.keys().all(names) {
                    return None;
                }
                let above = s.values().fold(0, |g, r| gcd(g, r.0));
                let below = s.values().try_fold(1i128, |l, r| l.checked_mul(r.1 / gcd(l, r.1)))?;
                let rest = plain::times(&s, &Factors::new(), rat(below, above)?)?;
                let ((k, m), (_, q)) = (squares(above)?, squares(below)?);
                // √(n/d) is √n·√d/d.
                let (j, _) = squares(below)?;
                let mut p = Product::default();
                let mut r = rat(k.checked_mul(j)?, below)?;
                for n in [m, q] {
                    if n != 1 {
                        let one = Product { roots: vec![n], ..Product::default() };
                        (p, r) = p.times(&one, r)?;
                    }
                }
                if rest.len() == 1 && rest.get(&Factors::new()) == Some(&(1, 1)) {
                    return Some(single(p, r));
                }
                // `√(−2)` is another matter.
                if rest.keys().all(Factors::is_empty) {
                    return None;
                }
                *split |= above != 1 || below != 1;
                let base = match rest.iter().next() {
                    Some((f, (1, 1))) if rest.len() == 1 && f.len() == 1 => match f.iter().next() {
                        Some((Atom::Name(n), 1)) => Base::Name(n.clone()),
                        _ => Base::Whole(rest),
                    },
                    _ => Base::Whole(rest),
                };
                p.halves.insert(base, 1);
                single(p, r)
            }
            _ => return None,
        },
        _ => return None,
    })
}

/// A formula with a root like `√(2·x)`, which Mathcad writes as `√2·√x`. With the word `simplify` over
/// the arrow only roots of single names: it has more to say about others.
pub(crate) fn rooted(e: &Expr, word: bool) -> Option<Expr> {
    if crate::input::has_decimal(e)
        || crate::input::has_template(e)
        || crate::rows::has_root_of_fractions(e)
    {
        return None;
    }
    if let Expr::Call { func, args } = e
        && let [a] = args.as_slice()
        && matches!(func.as_ref(), Expr::Id { name, .. }
            if name.sub.is_none() && matches!(name.base.as_str(), "sin" | "cos" | "tan"))
    {
        return Some(Expr::Call { func: func.clone(), args: vec![rooted(a, word)?] });
    }
    // `e` is a name like any other here, but not with a power.
    const E: &str = "e\u{f8fd}";
    let mut powers = false;
    let hidden = hide_e(e, E, &mut powers);
    if powers {
        return None;
    }
    let mut split = false;
    let all = read(&hidden, &mut split)?;
    let whole = |p: &Product| p.halves.keys().any(|b| matches!(b, Base::Whole(_)));
    if !split || word && all.keys().any(whole) {
        return None;
    }
    // Terms with roots, then the others, a number last. Which of two of the same kind comes first is
    // not recorded.
    let kind = |p: &Product| match () {
        () if p.has_root() => 0,
        () if !p.halves.is_empty() => 1,
        () => 2,
    };
    let mut terms: Vec<(&Product, &Rat)> = all.iter().collect();
    terms.sort_by_key(|(p, _)| kind(p));
    if terms.windows(2).any(|w| kind(w[0].0) == kind(w[1].0)) {
        return None;
    }
    let mut out: Option<Expr> = None;
    for (p, r) in terms {
        let term = p.show((r.0.checked_abs()?, r.1))?;
        out = Some(match out {
            None if r.0 < 0 => plain::negated(term),
            None => term,
            Some(o) => Expr::apply(if r.0 < 0 { Op::Minus } else { Op::Plus }, [o, term]),
        });
    }
    let out = out.unwrap_or_else(|| Expr::real("0"));
    Some(plain::unhide(out, &[(E.into(), Expr::id("e"))]))
}

fn hide_e(e: &Expr, letter: &str, powers: &mut bool) -> Expr {
    let is_e =
        |e: &Expr| matches!(e, Expr::Id { name, .. } if name.base == "e" && name.sub.is_none());
    match e {
        e if is_e(e) => Expr::id(letter),
        Expr::Parens(a) => Expr::Parens(Box::new(hide_e(a, letter, powers))),
        Expr::Apply { op, args } => {
            *powers |= *op == Op::Pow && args.first().is_some_and(is_e);
            Expr::Apply { op: *op, args: args.iter().map(|a| hide_e(a, letter, powers)).collect() }
        }
        e => e.clone(),
    }
}
