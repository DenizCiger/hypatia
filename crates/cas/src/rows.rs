//! Sums of products as plain `→` leaves them: nothing is multiplied out, a sum that is a factor stays in
//! its brackets, and what is below a fraction line stays with its product. Mathcad only puts all that
//! in an order (recordings, set 28).

use crate::field::{
    self, BRACKET, EXP_BELOW, Frac, Kernel, Mono, POWER, Pen, Poly, append, is, minus,
    one_in_front, paren,
};
use crate::plain::{self, Rat};
use crate::{Fricas, complex, transform};
use hypatia_model::{Expr, Ident, Op};
use std::cmp::Ordering;

/// Products with their numbers; an exponent below 0 is below the line.
pub(crate) type Row = Poly;

pub(crate) fn number(r: Rat) -> Row {
    field::number(r)
}

pub(crate) fn kernel(k: Kernel) -> Row {
    Row::from([(Mono::from([(k, 1)]), (1, 1))])
}

pub(crate) fn as_number(p: &Row) -> Option<Rat> {
    field::as_number(p)
}

fn has(p: &Row, wanted: &dyn Fn(&Kernel) -> bool) -> bool {
    inside(p).is_some_and(|f| f.has(wanted))
}

/// `p` as the argument of a function.
pub(crate) fn inside(p: &Row) -> Option<Frac> {
    Frac::new(p.clone(), number((1, 1)))
}

/// What [`inside`] was given.
pub(crate) fn outside(f: &Frac) -> Option<Row> {
    let r = field::as_number(&f.d)?;
    field::scale(&f.n, field::turned(r)?)
}

pub(crate) fn call(f: &'static str, args: &[Row]) -> Option<Row> {
    Some(kernel(Kernel::Fun(f, args.iter().map(inside).collect::<Option<_>>()?)))
}

fn bracket(p: &Row) -> Option<Kernel> {
    Some(Kernel::Fun(BRACKET, vec![inside(p)?]))
}

fn in_bracket(k: &Kernel) -> Option<Row> {
    match k {
        Kernel::Fun(BRACKET, a) => outside(&a[0]),
        _ => None,
    }
}

pub(crate) fn add(a: &Row, b: &Row) -> Option<Row> {
    field::add(a, b)
}

pub(crate) fn sub(a: &Row, b: &Row) -> Option<Row> {
    field::add(a, &field::negated(b))
}

/// `r·p`: into a sum, but `(a + b)/2` stays.
pub(crate) fn scaled(p: &Row, r: Rat) -> Option<Row> {
    if p.len() > 1 && r.1 != 1 {
        // `(x/2 − 3)/3` is `x/6 − 1`.
        let new = field::scale(p, r)?;
        if p.iter().any(|(_, c)| c.1 != 1) && p.iter().all(|(m, c)| c.1 != 1 || new[m].1 == 1) {
            return Some(new);
        }
        // `(2·x + 4)/2` is `x + 2`.
        if p.values().all(|c| c.1 == 1) {
            let g = p.values().fold(0, |g, c| field::gcd_of(g, c.0));
            if field::gcd_of(g, r.1) > 1 {
                return scaled(&field::scale(p, (1, g))?, field::by(r, (g, 1))?);
            }
        }
        return Some(Row::from([(Mono::from([(bracket(p)?, 1)]), r)]));
    }
    settled(field::scale(p, r)?)
}

/// `a + b`: `(x + 1) + 1/2` is `(2·x + 3)/2`, `(a + b)/2 − (a − b)/2` is `b`, but `(a + 1) + x/2`
/// stays.
fn together(a: &Row, b: &Row) -> Option<Row> {
    let sum = add(a, b)?;
    let below = |p: &Row| match p.iter().next() {
        Some((m, r)) if p.len() == 1 && !has_line(m) => Some((m.clone(), *r)),
        _ => None,
    };
    let over_number = |p: &Row| {
        below(p).is_some_and(|(m, r)| {
            r.1 != 1 && m.len() == 1 && m.iter().all(|(k, e)| *e == 1 && in_bracket(k).is_some())
        })
    };
    let one = |p: &Row, other: &Row| {
        below(p).is_some_and(|(m, r)| {
            r.1 != 1 && other.len() > 1 && other.get(&m).is_some_and(|s| s.1 == 1)
        })
    };
    let whole =
        |p: &Row| if over_number(p) { outside(&inside(p)?.open()?) } else { Some(p.clone()) };
    let mut gathered = one(a, b) || one(b, a);
    if over_number(a) || over_number(b) {
        let (a, b) = (whole(a)?, whole(b)?);
        gathered = a.keys().any(|m| b.contains_key(m));
    }
    if gathered {
        let all = add(&whole(a)?, &whole(b)?)?;
        let d =
            all.values().try_fold(1i128, |d, r| (d / field::gcd_of(d, r.1)).checked_mul(r.1))?;
        return scaled(&field::scale(&all, (d, 1))?, (1, d));
    }
    // `1/(x + 1) + 1/(x − 1)` is `2·x/(x² − 1)`.
    let deep = |p: &Row| p.keys().any(|m| has_line(m) && m.keys().any(|k| in_bracket(k).is_some()));
    // `a/(x + 1) + b/(x + 1)` stays.
    let lines = |p: &Row| -> std::collections::BTreeSet<Mono> {
        p.keys()
            .map(|m| m.iter().filter(|(_, e)| **e < 0).map(|(k, e)| (k.clone(), *e)).collect())
            .collect()
    };
    if (deep(a) || deep(b))
        && a.len() + b.len() <= 4
        && lines(a) != lines(b)
        && functions(&sum) == 0
    {
        let f = inside(&sum)?.open()?;
        let new = div(&f.n, &f.d)?;
        let long = |p: &Row| Some(size(&Writer::new(false).show(p, false)?));
        if new.len() == 1 && long(&new)? < long(&sum)? {
            return Some(new);
        }
    }
    Some(sum)
}

/// One product: its brackets reduced against each other and against what is below the line; a sum with
/// nothing but a whole number in front is no factor any more.
fn settled(p: Row) -> Option<Row> {
    if p.len() != 1 {
        return Some(p);
    }
    let (mut m, mut r) = p.into_iter().next()?;
    let mut again = true;
    while std::mem::take(&mut again) {
        let sums: Vec<(Kernel, i32, Row)> =
            m.iter().filter_map(|(k, e)| Some((k.clone(), *e, in_bracket(k)?))).collect();
        for (k, e, s) in &sums {
            // `(x·sin(x) + x)/x`
            let mut taken = Mono::new();
            for (other, f) in
                m.iter().filter(|(o, f)| in_bracket(o).is_none() && (**f < 0) == (*e > 0))
            {
                let least = s.keys().map(|t| t.get(other).copied().unwrap_or(0)).min()?;
                let n = least.min(f.abs() / e.abs());
                if n > 0 {
                    taken.insert(other.clone(), n);
                }
            }
            if !taken.is_empty() {
                let less: Mono = taken.iter().map(|(k, n)| (k.clone(), -n)).collect();
                let new = field::mul(s, &Row::from([(less, (1, 1))]))?;
                m.remove(k);
                for (o, n) in taken {
                    push(&mut m, o, n * e);
                }
                r = push_sum(&mut m, r, &new, *e)?;
                again = true;
                break;
            }
            // `(a² − b²)/(a − b)`
            for (l, f, t) in sums.iter().filter(|(_, f, _)| *e > 0 && *f < 0) {
                let whole = |p: &Row| p.keys().all(|m| m.values().all(|e| *e > 0));
                if !whole(s) || !whole(t) || s.len() * t.len() > 100 {
                    continue;
                }
                let g = field::common(s, t)?;
                if as_number(&g).is_some() {
                    continue;
                }
                let n = (*e).min(-f);
                push(&mut m, k.clone(), -n);
                push(&mut m, l.clone(), n);
                r = push_sum(&mut m, r, &field::divided(s, &g)??, n)?;
                r = push_sum(&mut m, r, &field::divided(t, &g)??, -n)?;
                again = true;
                break;
            }
            if again {
                break;
            }
        }
    }
    halves(&mut m, &mut r)?;
    if let Some(p) = numbers_reduced(&m, r)? {
        return settled(p);
    }
    if m.len() == 1
        && r.1 == 1
        && let Some((k, 1)) = m.iter().next()
        && let Some(s) = in_bracket(k)
    {
        return field::scale(&s, r);
    }
    field::reduced(&Row::from([(m, r)]))
}

/// `x/√x` is `√x`, `x/√2` is `√2·x/2`.
fn halves(m: &mut Mono, r: &mut Rat) -> Option<()> {
    let surds: Vec<(Kernel, i32)> =
        m.iter().filter(|(k, _)| under(k).is_some()).map(|(k, e)| (k.clone(), *e)).collect();
    for (k, e) in surds {
        let name = under(&k)?.clone();
        let Some(f) = m.get(&name).copied().filter(|f| (*f < 0) != (e < 0)) else { continue };
        let all = 2 * f + e;
        m.remove(&k);
        m.remove(&name);
        push(m, name, all / 2);
        push(m, k, all % 2);
    }
    if m.values().any(|e| *e > 0) {
        let roots: Vec<i128> = m
            .iter()
            .filter_map(|(k, e)| match k {
                Kernel::Root(n) if *e == -1 && *n > 1 => Some(*n),
                _ => None,
            })
            .collect();
        for n in roots {
            m.insert(Kernel::Root(n), 1);
            *r = field::by(*r, (1, n))?;
        }
    }
    Some(())
}

/// `(2·x + 4)/(2·a)` is `(x + 2)/a`, `2/(3·(x − a))` is `2/(3·x − 3·a)`.
fn numbers_reduced(m: &Mono, r: Rat) -> Option<Option<Row>> {
    if !has_line(m) {
        return Some(None);
    }
    let sums = |below: bool| {
        let mut all = m.iter().filter_map(move |(k, e)| Some((k, *e, in_bracket(k)?)));
        let one = all.find(|(_, e, _)| (*e < 0) == below);
        let alone = !all.any(|(_, e, _)| (e < 0) == below);
        one.filter(|(_, e, _)| e.abs() == 1 && alone)
    };
    let content = |s: &Row| {
        if s.values().any(|c| c.1 != 1) {
            return 1;
        }
        s.values().fold(0, |g, c| field::gcd_of(g, c.0))
    };
    let (above, below) = (sums(false), sums(true));
    let a = above.as_ref().map_or(1, |(_, _, s)| content(s));
    let b = below.as_ref().map_or(1, |(_, _, s)| content(s));
    // What is taken out of the sums: all that goes away, no more.
    let top = field::gcd_of(a, r.1.checked_mul(b)?);
    let low = field::gcd_of(b, r.0.checked_mul(a)?);
    let (top, low) = if top > 1 || low > 1 { (top, low) } else { (1, 1) };
    let new = field::by(r, plain::rat(top, low)?)?;
    // A number below goes into the only sum there.
    let only = m.values().filter(|e| **e < 0).count() == 1 && below.is_some();
    let into = if only { new.1 } else { 1 };
    if (top, low, into) == (1, 1, 1) {
        return Some(None);
    }
    let mut out = m.clone();
    let mut r = field::by(new, (into, 1))?;
    if let Some((k, _, s)) = above.filter(|_| top > 1) {
        out.remove(k);
        r = push_sum(&mut out, r, &field::scale(&s, (1, top))?, 1)?;
    }
    if let Some((k, _, s)) = below.filter(|_| low > 1 || into > 1) {
        out.remove(k);
        r = push_sum(&mut out, r, &field::scale(&s, plain::rat(into, low)?)?, -1)?;
    }
    Some((out != *m).then(|| Row::from([(out, r)])))
}

fn push(m: &mut Mono, k: Kernel, e: i32) {
    let sum = m.remove(&k).unwrap_or(0) + e;
    if sum != 0 {
        m.insert(k, sum);
    }
}

/// `m·s^e`, and its number.
fn push_sum(m: &mut Mono, r: Rat, s: &Row, e: i32) -> Option<Rat> {
    if s.len() == 1 {
        let (t, q) = s.iter().next()?;
        for (k, f) in t {
            push(m, k.clone(), f * e);
        }
        let q = if e < 0 { field::turned(*q)? } else { *q };
        return (0..e.abs()).try_fold(r, |r, _| field::by(r, q));
    }
    push(m, bracket(s)?, e);
    Some(r)
}

pub(crate) fn mul(a: &Row, b: &Row) -> Option<Row> {
    if a.is_empty() || b.is_empty() {
        return Some(Row::new());
    }
    match (as_number(a), as_number(b)) {
        (Some(r), _) => return scaled(b, r),
        (_, Some(r)) => return scaled(a, r),
        _ => {}
    }
    // `(x + 1)·2i`
    let complex = |p: &Row| {
        p.iter().all(|(m, r)| r.1 == 1 && m.iter().all(|(k, e)| *k == Kernel::I && *e == 1))
    };
    if complex(a) && (complex(b) || b.len() > 1) || complex(b) && a.len() > 1 {
        return field::reduced(&field::mul(a, b)?);
    }
    let mut m = Mono::new();
    let r = push_sum(&mut m, (1, 1), a, 1)?;
    let r = push_sum(&mut m, r, b, 1)?;
    settled(Row::from([(m, r)]))
}

pub(crate) fn power(a: &Row, k: i32) -> Option<Row> {
    if a.is_empty() {
        return (k > 0).then(Row::new);
    }
    if k == 0 {
        return Some(number((1, 1)));
    }
    if a.len() > 1 && k < 0 && largest(a).is_some_and(|r| r.0 < 0) {
        let p = power(&field::negated(a), k)?;
        return if k % 2 == 0 { Some(p) } else { Some(field::negated(&p)) };
    }
    let mut m = Mono::new();
    let r = push_sum(&mut m, (1, 1), a, k)?;
    settled(Row::from([(m, r)]))
}

pub(crate) fn div(a: &Row, b: &Row) -> Option<Row> {
    if let Some(r) = as_number(b) {
        return scaled(a, field::turned(r)?);
    }
    // `(a − b)/(b − a)`: both signs at once.
    if a.len() > 1 && b.len() > 1 && [a, b].iter().all(|p| largest(p).is_some_and(|r| r.0 < 0)) {
        return div(&field::negated(a), &field::negated(b));
    }
    mul(a, &power(b, -1)?)
}

/// The number of the product that comes first.
pub(crate) fn largest(p: &Row) -> Option<Rat> {
    let first = fractions_first(p);
    p.iter()
        .filter(|(m, r)| !first || is_fraction(m, **r))
        .max_by(|a, b| in_front(a.0, b.0))
        .map(|(_, r)| *r)
}

/// Letters of a function as [`Kernel::Fun`] has them.
fn known(name: &str) -> Option<&'static str> {
    const ALL: [&str; 16] = [
        "sin", "cos", "tan", "cot", "asin", "acos", "atan", "sinh", "cosh", "tanh", "ln", "floor",
        "Psi", "Zeta", "Γ", "erf",
    ];
    ALL.into_iter().find(|f| *f == name)
}

/// A function of `a` as Mathcad has it: no minus at the beginning, no `π` too much.
pub(crate) fn function(f: &'static str, a: &Row) -> Option<Row> {
    let pi = Mono::from([(Kernel::Name("π".into()), 1)]);
    let mut a = a.clone();
    let mut sign = 1;
    if matches!(f, "sin" | "cos" | "tan")
        && let Some(r) = a.get(&pi).copied()
    {
        if a.len() == 1 {
            let exact = match f {
                "sin" => field::sin_pi(r),
                "cos" => field::cos_pi(r),
                _ => field::sin_pi(r).zip(field::cos_pi(r)).and_then(|(s, c)| s.div(&c)),
            };
            // `sin(π/7)` stays.
            if let Some(exact) = exact {
                return outside(&exact);
            }
        } else if r.1 == 1 {
            a.remove(&pi);
            sign = if f == "tan" || r.0 % 2 == 0 { 1 } else { -1 };
        }
    }
    if f == "floor"
        && let Some(r) = as_number(&a)
    {
        return Some(number((r.0.div_euclid(r.1), 1)));
    }
    if a.is_empty() {
        return match f {
            "sin" | "tan" | "asin" | "atan" | "sinh" | "tanh" => Some(Row::new()),
            "cos" | "cosh" => Some(number((sign, 1))),
            _ => None,
        };
    }
    // `|1i·x|`
    if f == "absval" && a.len() == 1 && a.keys().any(|m| m.contains_key(&Kernel::I)) {
        a = a.into_iter().map(|(mut m, r)| (m.remove(&Kernel::I), (m, r)).1).collect();
    }
    match f {
        "ln" if as_number(&a) == Some((1, 1)) => return Some(Row::new()),
        // `ln(e^x)` is known elsewhere.
        "ln" if has(&a, &|k| matches!(k, Kernel::Fun("exp", _))) => return None,
        "absval" if let Some(r) = as_number(&a) => return Some(number((r.0.abs(), r.1))),
        _ => {}
    }
    let parity = match f {
        "sin" | "tan" | "asin" | "atan" | "sinh" | "tanh" | "cot" => -1,
        "cos" | "cosh" | "absval" => 1,
        _ => 0,
    };
    if parity != 0 && largest(&a)?.0 < 0 {
        a = field::negated(&a);
        sign *= parity;
    }
    // `|2·x|`
    if f == "absval"
        && a.len() == 1
        && let Some((m, r)) = a.iter().next()
        && r.1 == 1
        && r.0 > 1
    {
        return field::scale(&call(f, &[Row::from([(m.clone(), (1, 1))])])?, *r);
    }
    field::scale(&call(f, &[a])?, (sign, 1))
}

fn without_parens(e: &Expr) -> &Expr {
    if let Expr::Parens(a) = e { without_parens(a) } else { e }
}

/// `e` as plain `→` has it, `None` if there is something in it that is not known here.
pub(crate) fn read(e: &Expr) -> Option<Row> {
    let leaf = |e: &Expr| -> Option<Row> {
        let f = transform::frac(e)?;
        div(&f.n, &f.d)
    };
    Some(match e {
        Expr::Real(s) if s.ends_with('i') => return None,
        Expr::Id { name, .. }
            if !name.is_infinity() && (name.sub.is_some() || name.base != "e") =>
        {
            if name.sub.is_none() && name.base == complex::UNIT {
                kernel(Kernel::I)
            } else {
                kernel(Kernel::Name(plain::sortable(name)))
            }
        }
        Expr::Real(_) | Expr::Id { .. } => leaf(e)?,
        Expr::Parens(a) => read(a)?,
        Expr::Apply { op, args } => match (op, args.as_slice()) {
            (Op::Plus, [a, b]) => together(&read(a)?, &read(b)?)?,
            (Op::Minus, [a, b]) => together(&read(a)?, &field::negated(&read(b)?))?,
            (Op::Minus | Op::Neg, [a]) => scaled(&read(a)?, (-1, 1))?,
            (Op::Mult | Op::Scale, [a, b]) => mul(&read(a)?, &read(b)?)?,
            (Op::Div, [a, b]) => {
                let below = read(b)?;
                // `2·(x/3 + 1)/a`: the number stays in front.
                if as_number(&below).is_none()
                    && let Expr::Apply { op: Op::Mult, args } = without_parens(a)
                    && let [n, rest] = args.as_slice()
                    && let Some(n) = as_number(&read(n)?)
                {
                    return scaled(&div(&read(rest)?, &below)?, n);
                }
                div(&read(a)?, &below)?
            }
            (Op::Pow, [a, b]) => to_the(&read(a)?, &read(b)?)?,
            (Op::Sqrt, [a]) => root(&read(a)?)?,
            (Op::Abs, [a]) => function("absval", &read(a)?)?,
            (Op::Factorial, [a]) => factorial(&read(a)?)?,
            _ => return None,
        },
        Expr::Call { func, args } => {
            if let (Some(mark), [a]) = (is_mark(func), args.as_slice()) {
                return if mark == Mark::Order {
                    read(a)
                } else {
                    joined(a, mark == Mark::Product)
                };
            }
            let Expr::Id { name, .. } = func.as_ref() else { return None };
            if name.sub.is_some() {
                return None;
            }
            match (name.base.as_str(), args.as_slice()) {
                ("exp", [a]) => exponential(&read(a)?)?,
                ("sqrt", [a]) => root(&read(a)?)?,
                ("abs", [a]) => function("absval", &read(a)?)?,
                (EXP_BELOW, [a]) => call(EXP_BELOW, &[read(a)?])?,
                (f, [a]) => function(known(f)?, &read(a)?)?,
                ("Psi", all) => call("Psi", &all.iter().map(read).collect::<Option<Vec<_>>>()?)?,
                _ => return None,
            }
        }
        _ => return None,
    })
}

pub(crate) fn root(a: &Row) -> Option<Row> {
    // `√(e²)`
    let constant = |k: &Kernel| matches!(k, Kernel::Fun("exp", a) if a[0].as_number().is_some());
    if a.len() == 1 && has(a, &constant) {
        return None;
    }
    // `√(p²/4 − q)`
    if a.len() > 1 && a.iter().any(|(m, r)| is_fraction(m, *r)) {
        return Some(kernel(Kernel::Surd(Box::new(inside(a)?))));
    }
    outside(&inside(a)?.root(false)?)
}

pub(crate) fn factorial(a: &Row) -> Option<Row> {
    match as_number(a) {
        Some((n, 1)) if (0..=30).contains(&n) => Some(number(((1..=n).product(), 1))),
        Some(_) => None,
        None => call("fact", std::slice::from_ref(a)),
    }
}

pub(crate) fn exponential(a: &Row) -> Option<Row> {
    let e = inside(a)?.exp()?;
    div(&e.n, &e.d)
}

/// `a^b`
pub(crate) fn to_the(a: &Row, b: &Row) -> Option<Row> {
    if let Some(r) = as_number(b) {
        return match r {
            (k, 1) if k.abs() <= 60 => power(a, k as i32),
            (k, 2) if k.abs() <= 60 => power(&root(a)?, k as i32),
            _ => None,
        };
    }
    if *a == exponential(&number((1, 1)))? {
        return exponential(b);
    }
    call(POWER, &[a.clone(), b.clone()])
}

/// The place of a factor in a row: a function below the line is as deep as one more function around it,
/// and those run the other way.
type Place<'a> = (u8, &'a str);

fn place(k: &Kernel, e: i32) -> (Place<'_>, bool) {
    let (depth, name) = k.rank();
    if e < 0 && matches!(k, Kernel::Fun(..)) {
        ((depth + 1, ""), true)
    } else {
        ((depth, name), false)
    }
}

fn compare_factors(a: (&Kernel, i32), b: (&Kernel, i32)) -> Ordering {
    let ((p, x), (q, y)) = (place(a.0, a.1), place(b.0, b.1));
    p.cmp(&q).then(y.cmp(&x)).then_with(|| if x && y { b.0.cmp(a.0) } else { a.0.cmp(b.0) })
}

/// The factors, the one that decides first.
fn by_place(m: &Mono) -> Vec<(&Kernel, i32)> {
    let mut all: Vec<_> =
        m.iter().filter(|(k, _)| !complex::is_number(k)).map(|(k, e)| (k, *e)).collect();
    all.sort_by(|a, b| compare_factors(*b, *a));
    all
}

/// Which product comes first: the greater one.
pub(crate) fn in_front(a: &Mono, b: &Mono) -> Ordering {
    let (x, y) = (by_place(a), by_place(b));
    // `1/x + 1/(x + 1)`
    let one = |m: &Mono| !m.is_empty() && m.values().all(|e| *e < 0);
    if one(a) && one(b) {
        let last = |m: &Mono| m.keys().next_back().cloned();
        let o = last(b).cmp(&last(a)).then(b.len().cmp(&a.len()));
        if o.is_ne() {
            return o;
        }
    }
    for (a, b) in x.iter().zip(&y) {
        let o = compare_factors(*a, *b).then(a.1.cmp(&b.1));
        if o.is_ne() {
            return o;
        }
    }
    x.len().cmp(&y.len())
}

/// The name under a root.
fn under(k: &Kernel) -> Option<&Kernel> {
    let Kernel::Surd(q) = k else { return None };
    let (m, r) = q.n.iter().next().filter(|_| q.n.len() == 1 && field::is_one(&q.d))?;
    m.keys()
        .next()
        .filter(|n| m.len() == 1 && m[*n] == 1 && *r == (1, 1) && matches!(n, Kernel::Name(_)))
}

fn has_line(m: &Mono) -> bool {
    m.values().any(|e| *e < 0)
}

fn times(all: Vec<Expr>) -> Option<Expr> {
    all.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b]))
}

fn over(n: Expr, d: Expr) -> Expr {
    Expr::apply(Op::Div, [n, d])
}

/// Writes rows down.
#[derive(Clone, Copy)]
pub(crate) struct Writer {
    pub pen: Pen,
    /// `(e^x)²`, as `Σ` leaves it.
    pub apart: bool,
    /// A formula as it was typed, not the result of `Σ` or the like.
    pub typed: bool,
    /// Every product by itself, as `expand` has it.
    pub flat: bool,
    /// With `i` as a number: `2i·x`, `(1 + 2i)·x` ([`complex`]).
    pub complex: bool,
    /// `1i·(b + a)`, `x·(1i + x)`, as `factor` has it.
    pub factored: bool,
}

impl Writer {
    pub fn new(decimal: bool) -> Self {
        Writer {
            pen: if decimal { Pen::DECIMAL } else { Pen::EXACT },
            apart: false,
            typed: false,
            flat: false,
            complex: false,
            factored: false,
        }
    }

    /// For `expand`.
    pub fn flat() -> Self {
        Writer { apart: true, flat: true, ..Self::new(false) }
    }

    /// The only product of `p` without its minus, and whether it has one.
    pub fn one(self, p: &Row) -> Option<(bool, Expr)> {
        let p = self.powers_of_e(p)?;
        let (m, r) = p.iter().next().filter(|_| p.len() == 1)?;
        self.product(m, *r, true, true)
    }

    fn flat_sum(self, p: &Row) -> Option<Expr> {
        let mut all: Vec<(&Mono, &Rat)> = p.iter().collect();
        let mut number = Row::new();
        if self.complex {
            let bare = |m: &Mono| -> Mono {
                m.iter()
                    .filter(|(k, _)| **k != Kernel::I && !complex::is_number(k))
                    .map(|(k, e)| (k.clone(), *e))
                    .collect()
            };
            all.sort_by_cached_key(|(m, _)| std::cmp::Reverse(Placed(bare(m))));
            // `(1 + 2i)·x + (−2 + 1i)`
            if all.iter().filter(|(m, _)| bare(m).is_empty()).count() == 2 {
                number = all
                    .split_off(all.len() - 2)
                    .into_iter()
                    .map(|(m, r)| (m.clone(), *r))
                    .collect();
            }
        } else {
            all.sort_by(|a, b| first_apart(b.0, a.0));
        }
        let mut out: Option<Expr> = None;
        for (m, r) in all {
            let (negative, e) = self.product(m, *r, true, true)?;
            out = Some(match out {
                None if negative => self.pen.leading_minus(e),
                None => e,
                Some(o) => Expr::apply(if negative { Op::Minus } else { Op::Plus }, [o, e]),
            });
        }
        if !number.is_empty() {
            let e = complex::number_shown(self, &number)?;
            return Some(match out {
                Some(o) => Expr::apply(Op::Plus, [o, paren(e)]),
                None => e,
            });
        }
        Some(out.unwrap_or_else(|| Expr::real("0")))
    }

    /// The whole of a formula, or of what is inside of something (`nested`).
    pub fn show(self, p: &Row, nested: bool) -> Option<Expr> {
        let p = self.prepared(p)?;
        if p.len() == 1 {
            let (m, r) = p.iter().next()?;
            if !m.is_empty() && (has_line(m) || r.1 != 1 && !self.pen.decimal) {
                // `x^(−1/2)`
                if m.len() == 1
                    && *r == (1, 1)
                    && let Some((k @ Kernel::Surd(q), -1)) = m.iter().next()
                    && (q.n.len() > 1 || under(k).is_some())
                {
                    let half = minus(over(Expr::real("1"), Expr::real("2")));
                    let base = self.show(&outside(q)?, true)?;
                    let bare = matches!(base, Expr::Id { .. });
                    return Some(Expr::apply(
                        Op::Pow,
                        [if bare { base } else { paren(base) }, half],
                    ));
                }
                return self.alone(m, *r);
            }
        }
        if !nested && !self.typed && !self.flat && !self.pen.decimal && broken_first(&p) {
            let (a, b): (Row, Row) = p.into_iter().partition(|(_, r)| r.1 != 1);
            return Some(append(self.sum(&a, true, false)?, self.sum(&b, true, false)?));
        }
        self.sum(&p, true, nested)
    }

    fn prepared(self, p: &Row) -> Option<Row> {
        let p = self.powers_of_e(p)?;
        if self.complex { complex::prepared(&p, self.factored, self.pen.decimal) } else { Some(p) }
    }

    /// `e^(−a)` squared is `e^(−2·a)`; below the line only `e` itself stays.
    fn powers_of_e(self, p: &Row) -> Option<Row> {
        if self.flat {
            return Some(p.clone());
        }
        let mut out = Row::new();
        for (m, r) in p {
            let mut new = Mono::new();
            for (k, e) in m {
                match k {
                    Kernel::Fun("exp", a)
                        if *e != 1 && !(self.apart && *e > 0) && a[0].as_number().is_none() =>
                    {
                        let a = a[0].times((i128::from(*e), 1))?;
                        push(&mut new, Kernel::Fun("exp", vec![a]), 1);
                    }
                    // `(x^y)²`
                    Kernel::Fun(POWER, a) if *e > 1 => {
                        let a = vec![a[0].clone(), a[1].times((i128::from(*e), 1))?];
                        push(&mut new, Kernel::Fun(POWER, a), 1);
                    }
                    k => push(&mut new, k.clone(), *e),
                }
            }
            out = add(&out, &Row::from([(new, *r)]))?;
        }
        Some(out)
    }

    /// A product with a fraction line that is all there is: the minus goes above the line.
    fn alone(self, m: &Mono, r: Rat) -> Option<Expr> {
        let above: Vec<&Kernel> = m.iter().filter(|(_, e)| **e > 0).map(|(k, _)| k).collect();
        if let [k] = above.as_slice()
            && m[*k] == 1
            && let Some(s) = in_bracket(k)
        {
            let s = field::scale(&s, (r.0, 1))?;
            let mut rest = m.clone();
            rest.remove(*k);
            return Some(over(
                self.show(&s, self.typed || !broken_first(&s))?,
                self.below(&rest, r.1)?,
            ));
        }
        let (negative, e) = self.product(m, r, true, false)?;
        if !negative {
            return Some(e);
        }
        Some(match e {
            Expr::Apply { op: Op::Div, mut args } if !above.is_empty() => {
                let d = args.pop()?;
                over(self.pen.leading_minus(args.pop()?), d)
            }
            e => self.pen.leading_minus(e),
        })
    }

    fn below(self, m: &Mono, d: i128) -> Option<Expr> {
        let mut all = if d == 1 { vec![] } else { vec![Expr::real(d.to_string())] };
        let count = m.values().filter(|e| **e < 0).count();
        for (k, e) in m.iter().filter(|(_, e)| **e < 0) {
            if let Some(s) = in_bracket(k)
                && *e == -1
                && count == 1
                && d == 1
            {
                // `1/(1/2 + x)`
                return self.show(&s, true);
            }
            all.push(self.with_power(k, -e, true)?);
        }
        times(all)
    }

    fn base(self, k: &Kernel, leads: bool) -> Option<Expr> {
        let inner = |f: &Frac| self.show(&outside(f).or_else(|| crate::angles::row(f))?, true);
        Some(match k {
            Kernel::Fun(BRACKET, a) => {
                let e = self.sum(&self.prepared(&outside(&a[0])?)?, leads, true)?;
                if is(&e, Op::Mult) { e } else { paren(e) }
            }
            Kernel::Fun(POWER, a) => {
                let (b, e) = (outside(&a[0])?, outside(&a[1])?);
                let bare = as_number(&b).is_some_and(|r| r.0 > 0 && r.1 == 1)
                    || as_number(&b).is_some() && self.pen.decimal
                    || b.len() == 1
                        && b.iter().all(|(m, r)| {
                            *r == (1, 1)
                                && m.len() == 1
                                && m.iter().all(|(k, e)| *e == 1 && matches!(k, Kernel::Name(_)))
                        });
                let b = if as_number(&b).is_some() && !bare {
                    self.sum(&b, true, true)?
                } else {
                    self.show(&b, true)?
                };
                Expr::apply(Op::Pow, [if bare { b } else { paren(b) }, self.show(&e, true)?])
            }
            Kernel::Fun("exp" | EXP_BELOW, a) if a[0].as_number().is_none() => {
                Expr::apply(Op::Pow, [field::constant("e"), inner(&a[0])?])
            }
            Kernel::Fun("fact", a) => {
                let e = inner(&a[0])?;
                let bare = matches!(e, Expr::Id { .. } | Expr::Call { .. });
                Expr::apply(Op::Factorial, [if bare { e } else { paren(e) }])
            }
            Kernel::Fun("absval", a) => transform::absolute(inner(&a[0])?),
            Kernel::Fun(f, a) if *f != "exp" => {
                field::function(f, a.iter().map(inner).collect::<Option<_>>()?)
            }
            Kernel::Surd(q) => Expr::apply(
                Op::Sqrt,
                [match outside(q).or_else(|| crate::angles::row(q).filter(|_| self.flat)) {
                    Some(q) => self.show(&q, true)?,
                    None => return self.pen.base(k),
                }],
            ),
            k => self.pen.base(k)?,
        })
    }

    fn with_power(self, k: &Kernel, e: i32, leads: bool) -> Option<Expr> {
        if e == 1 {
            return self.base(k, leads);
        }
        let base = self.base(k, true)?;
        let base = if is(&base, Op::Pow) || is(&base, Op::Mult) { paren(base) } else { base };
        Some(Expr::apply(Op::Pow, [base, Expr::real(e.to_string())]))
    }

    /// One product without its minus, and whether it has one. `beside` others the number stays in front
    /// of the fractions of a sum: `2·(sin(3·x)/3) + 2·sin(x)`.
    fn product(self, m: &Mono, r: Rat, leads: bool, beside: bool) -> Option<(bool, Expr)> {
        let mut negative = r.0 < 0;
        let leads = leads && !negative;
        let r = (r.0.checked_abs()?, r.1);
        let (n, d) = if self.pen.decimal { (r, 1) } else { ((r.0, 1), r.1) };
        let line = has_line(m) || d != 1;
        // `x^(−3/2)`
        if r == (1, 1)
            && m.len() == 2
            && let Some((k, -1)) = m.iter().find(|(k, _)| under(k).is_some())
            && let Some(f) = m.get(under(k)?).filter(|f| **f < 0)
        {
            let half = over(Expr::real((1 - 2 * f).to_string()), Expr::real("2"));
            let base = self.base(under(k)?, true)?;
            return Some((negative, Expr::apply(Op::Pow, [base, minus(half)])));
        }
        let mut above: Vec<(&Kernel, i32)> =
            m.iter().filter(|(_, e)| **e > 0).map(|(k, e)| (k, *e)).collect();
        let mut unit = None;
        let mut front = None;
        if self.complex {
            for (k, _) in &above {
                match k {
                    Kernel::I => unit = Some("i"),
                    Kernel::Fun(complex::NUMBER, a) if a[0] == Frac::i() => unit = Some("i"),
                    Kernel::Fun(complex::NUMBER, a) => front = Some(outside(&a[0])?),
                    _ => {}
                }
            }
            above.retain(|(k, _)| **k != Kernel::I && !complex::is_number(k));
            // `(x + 1i)·(x + 2)`
            above.sort_by_key(|(k, _)| in_bracket(k).map(|p| !has(&p, &|k| *k == Kernel::I)));
        }
        if self.flat {
            // `2i·x`, `sin(x)·atan(x − 1)`
            above.sort_by_key(|(k, _)| (**k != Kernel::I, of_a_sum(k)));
        }
        if !self.typed {
            // `Π (1 + x/n)`
            let at: Vec<usize> =
                (0..above.len()).filter(|i| in_bracket(above[*i].0).is_some()).collect();
            let mut sums: Vec<_> = at.iter().map(|i| above[*i]).collect();
            sums.sort_by(|a, b| match (a.0, b.0) {
                (Kernel::Fun(_, a), Kernel::Fun(_, b)) => a[0].compare(&b[0]),
                _ => Ordering::Equal,
            });
            at.into_iter().zip(sums).for_each(|(i, one)| above[i] = one);
        }
        if line
            && unit.is_none()
            && front.is_none()
            && let [(k, 1)] = above.as_slice()
            && let Some(mut s) = in_bracket(k)
        {
            if negative {
                s = field::negated(&s);
            }
            negative = largest(&s).is_some_and(|r| r.0 < 0);
            if negative {
                s = field::negated(&s);
            }
            let top = if n == (1, 1) || self.pen.decimal || !beside {
                self.show(&field::scale(&s, n)?, true)?
            } else {
                Lazy { writer: self, by: n.0 }.sum(&s)?
            };
            return Some((negative, over(top, self.below(m, d)?)));
        }
        let mut all = vec![];
        if n != (1, 1) || unit.is_some() {
            all.push(Expr::Real(self.pen.number(n)? + unit.unwrap_or_default()));
        }
        if let Some(p) = front {
            all.push(paren(complex::number_shown(self, &p)?));
        }
        for (k, e) in above.iter().copied() {
            // `x·√x` is `x^(3/2)`.
            if let Some((root, f)) = above.iter().find(|(r, f)| *f == 1 && under(r) == Some(k)) {
                let half = over(Expr::real((2 * e + f).to_string()), Expr::real("2"));
                all.push(Expr::apply(
                    Op::Pow,
                    [self.base(root, true).and(self.base(k, true))?, half],
                ));
                continue;
            }
            if above.iter().any(|(n, _)| under(k) == Some(*n)) {
                continue;
            }
            if e == 1
                && !leads
                && let Some(s) = in_bracket(k)
                && s.values().all(|r| r.0 < 0)
            {
                // `−(c·(b + a))` for `c·(−b − a)`
                negative = !negative;
                let e = self.show(&field::negated(&s), true)?;
                all.push(if is(&e, Op::Mult) { e } else { paren(e) });
                continue;
            }
            all.push(self.with_power(k, e, leads)?);
        }
        let top = match times(all) {
            Some(e) => e,
            None => Expr::Real(self.pen.number((1, 1))?),
        };
        // `((a − b) + b)·c`: brackets alone in a coefficient.
        let top = match top {
            Expr::Parens(a) if !line => *a,
            e => e,
        };
        Some((negative, if line { over(top, self.below(m, d)?) } else { top }))
    }

    /// `c·k^e` for a sum `c` of numbers and products.
    fn gathered(self, c: &Row, k: &Kernel, e: i32, leads: bool) -> Option<(bool, Expr)> {
        if c.len() == 1 {
            let (m, r) = c.iter().next()?;
            let mut m = m.clone();
            push(&mut m, k.clone(), e);
            return self.product(&m, *r, leads, true);
        }
        // `(x + 1)·a·sin(x)`: what all have in common stays outside, if it is the last letter.
        let last = c
            .keys()
            .flat_map(|m| m.keys())
            .filter(|k| !self.complex || !complex::is_number(k))
            .max();
        let powers = last.map(|k| field::by_power(c, k)).unwrap_or_default();
        if let Some(last) = last.filter(|k| !matches!(k, Kernel::Fun(BRACKET, _)))
            && powers.len() == 1
        {
            let (f, rest) = powers.into_iter().next()?;
            let (negative, front) = self.gathered(&rest, last, f, leads)?;
            return Some((negative, Expr::apply(Op::Mult, [front, self.with_power(k, e, leads)?])));
        }
        let turn = !leads && c.values().all(|r| r.0 < 0);
        let c = if turn { field::negated(c) } else { c.clone() };
        let sum = paren(self.sum(&c, leads || turn, true)?);
        Some((turn, Expr::apply(Op::Mult, [sum, self.with_power(k, e, leads)?])))
    }

    /// `leads` is whether a minus may come first.
    pub fn sum(self, p: &Row, leads: bool, nested: bool) -> Option<Expr> {
        if self.flat {
            return self.flat_sum(p);
        }
        if self.typed && fractions_first(p) {
            let first = |a: &&(&Mono, &Rat), b: &&(&Mono, &Rat)| in_front(a.0, b.0);
            let fractions: Vec<(&Mono, &Rat)> =
                p.iter().filter(|(m, r)| is_fraction(m, **r)).collect();
            let top = fractions.iter().filter(|(_, r)| leads || r.0 > 0).max_by(first);
            let (a, b): (Row, Row) = match top {
                Some((top, _)) => {
                    p.iter().map(|(m, r)| (m.clone(), *r)).partition(|(m, _)| m == *top)
                }
                // `√x + (x² − 1/2)`
                None => {
                    p.iter().map(|(m, r)| (m.clone(), *r)).partition(|(m, r)| !is_fraction(m, *r))
                }
            };
            return self.beside(self.sum(&a, leads, nested)?, &b, nested);
        }
        let number =
            |m: &Mono| m.keys().all(|k| self.complex && (*k == Kernel::I || complex::is_number(k)));
        if self.complex && (self.factored || p.keys().all(number)) {
            let (a, b): (Row, Row) =
                p.iter().map(|(m, r)| (m.clone(), *r)).partition(|(m, _)| number(m));
            if b.is_empty() {
                return complex::number_shown(self, &a);
            }
            // `1i + x`
            if a.keys().any(|m| !m.is_empty()) {
                return self.beside(complex::number_shown(self, &a)?, &b, nested);
            }
        }
        let Some(top) = p.keys().filter(|m| !number(m)).max_by(|a, b| in_front(a, b)) else {
            let r = as_number(p)?;
            let mut e = Expr::Real(self.pen.number(r)?);
            if !self.pen.decimal && r.1 != 1 {
                e = over(e, Expr::real(r.1.to_string()));
            }
            return Some(if r.0 < 0 { minus(e) } else { e });
        };
        let (k, e) = by_place(top)[0];
        let below = place(k, e).1;
        // The products with the same first factor.
        let here =
            |m: &Mono| by_place(m).first().is_some_and(|(l, f)| *l == k && place(l, *f).1 == below);
        let (group, rest): (Vec<_>, Vec<_>) = p.iter().partition(|(m, _)| here(m));
        let rest: Row = rest.into_iter().map(|(m, r)| (m.clone(), *r)).collect();
        // Fractions by themselves, the others by the power of the first factor.
        let mut parts: Vec<(i32, Row, bool)> = vec![];
        for (m, r) in group {
            let mut c = m.clone();
            let e = c.remove(k)?;
            let line = has_line(m) || r.1 != 1 && !self.pen.decimal;
            let one = Row::from([(c, *r)]);
            match parts.iter_mut().find(|(f, _, l)| *f == e && !*l && !line) {
                Some((_, s, _)) => *s = add(s, &one)?,
                None => parts.push((e, one, line)),
            }
        }
        parts.sort_by(|a, b| {
            let first = |(e, p, _): &(i32, Row, bool)| {
                let mut m = p.keys().max_by(|a, b| in_front(a, b)).cloned().unwrap_or_default();
                push(&mut m, k.clone(), *e);
                m
            };
            b.0.cmp(&a.0).then(b.2.cmp(&a.2)).then_with(|| in_front(&first(b), &first(a)))
        });
        // Between fractions every product is by itself.
        let mut rest = rest;
        if parts.len() > 1 && parts.iter().any(|(_, _, line)| *line) {
            for (e, c, _) in parts.split_off(1) {
                let power = Row::from([(Mono::from([(k.clone(), e)]), (1, 1))]);
                rest = add(&rest, &field::mul(&c, &power)?)?;
            }
        }
        let mut items = vec![];
        for (i, (e, c, _)) in parts.iter().enumerate() {
            items.push(self.gathered(c, k, *e, i == 0 && leads)?);
        }
        // `3 − x` and `2·x − x²` rather than `−x + 3` and `−x² + 2·x`
        if items.first()?.0 && !leads && !all_minus(p) {
            match items.iter().position(|(negative, _)| !negative) {
                Some(i) => {
                    let first = items.remove(i);
                    items.insert(0, first);
                }
                None => {
                    let group = sub(p, &rest)?;
                    let e = self.sum(&field::negated(&group), false, true)?;
                    let several = is(&e, Op::Plus) || is(&e, Op::Minus);
                    if rest.is_empty() {
                        return Some(self.pen.leading_minus(if several { paren(e) } else { e }));
                    }
                    let e = if several { paren(e) } else { e };
                    return Some(Expr::apply(Op::Minus, [self.sum(&rest, false, nested)?, e]));
                }
            }
        }
        let mut out: Option<Expr> = None;
        for (negative, e) in items {
            out = Some(match out {
                None if negative => self.pen.leading_minus(e),
                None => e,
                Some(o) => Expr::apply(if negative { Op::Minus } else { Op::Plus }, [o, e]),
            });
        }
        let out = out?;
        if rest.is_empty() {
            return Some(out);
        }
        self.beside(out, &rest, nested)
    }

    /// `out + rest`
    fn beside(self, out: Expr, rest: &Row, nested: bool) -> Option<Expr> {
        if all_minus(rest) {
            let e = self.sum(&field::negated(rest), false, true)?;
            let e = match rest.iter().next() {
                // `a − 1.0·b`
                Some((m, (-1, 1))) if self.pen.decimal && rest.len() == 1 && !m.is_empty() => {
                    one_in_front(e)
                }
                _ => e,
            };
            let several = is(&e, Op::Plus) || is(&e, Op::Minus);
            return Some(Expr::apply(Op::Minus, [out, if several { paren(e) } else { e }]));
        }
        let e = self.sum(rest, false, nested)?;
        Some(if is(&e, Op::Minus) {
            Expr::apply(Op::Plus, [out, paren(e)])
        } else if nested {
            Expr::apply(Op::Plus, [out, e])
        } else {
            append(out, e)
        })
    }
}

/// Whether every product has a minus, the one of `c·(−b − a)` too.
fn all_minus(p: &Row) -> bool {
    p.iter().all(|(m, r)| (r.0 < 0) != turns(m))
}

/// `(a − 1)·(1 − b) + (1 − a)·(1 − b)` is 0.
pub(crate) fn without_zeros(p: Row) -> Option<Row> {
    let mut out = p.clone();
    let brackets: std::collections::BTreeSet<&Kernel> =
        p.keys().flat_map(|m| m.keys()).filter(|k| in_bracket(k).is_some()).collect();
    for k in brackets {
        let with: Row = out
            .iter()
            .filter(|(m, _)| m.get(k) == Some(&1))
            .map(|(m, r)| (m.clone(), *r))
            .collect();
        if with.len() > 1 && inside(&with)?.open()?.is_zero() {
            out = sub(&out, &with)?;
        }
    }
    Some(out)
}

/// `x²/3 + 2/3 + x` out of `Σ`: names with a fraction in front come before those without.
fn broken_first(p: &Row) -> bool {
    p.values().all(|r| r.0 > 0)
        && p.values().any(|r| r.1 != 1)
        && p.iter().any(|(m, r)| r.1 == 1 && !m.is_empty())
        && p.keys().flatten().all(|(k, e)| *e > 0 && matches!(k, Kernel::Name(n) if n != "π"))
}

/// `x²/3 + 2/3 + x`, `1/x + x²`: without functions the fractions come first.
fn fractions_first(p: &Row) -> bool {
    let simple = |m: &Mono| {
        m.keys().all(|k| match k {
            Kernel::Name(_) | Kernel::Root(_) => true,
            k if complex::is_number(k) => true,
            // `−(1/x) + √x`, but `√x + (x² − 1/2)`
            Kernel::Surd(_) => {
                m.len() == 1 && under(k).is_some() && p.iter().all(|(m, r)| r.1 == 1 || has_line(m))
            }
            _ => false,
        })
    };
    p.iter().any(|(m, r)| is_fraction(m, *r))
        && p.iter().any(|(m, r)| !is_fraction(m, *r))
        && p.keys().all(simple)
}

fn is_fraction(m: &Mono, r: Rat) -> bool {
    r.1 != 1 || has_line(m)
}

/// Whether an odd number of its brackets have nothing but minuses in them.
fn turns(m: &Mono) -> bool {
    let all = m
        .iter()
        .filter(|(k, e)| **e == 1 && in_bracket(k).is_some_and(|s| s.values().all(|r| r.0 < 0)));
    all.count() % 2 == 1
}

/// `2·(sin(3·x)/3) + 2·sin(x)`: a number in front of every product, not worked out with fractions.
struct Lazy {
    writer: Writer,
    by: i128,
}

impl Lazy {
    fn sum(&self, s: &Row) -> Option<Expr> {
        // Letters for the fractions, in the same place.
        let mut all: Vec<(Mono, Rat)> = s.iter().map(|(m, r)| (m.clone(), *r)).collect();
        all.sort_by(|a, b| in_front(&b.0, &a.0));
        self.go(&all, true)
    }

    fn one(&self, m: &Mono, r: Rat) -> Option<Expr> {
        let (n, d) = (r.0.checked_abs()?, r.1);
        if d == 1 {
            let one = Row::from([(m.clone(), (n.checked_mul(self.by)?, 1))]);
            return self.writer.sum(&one, true, true);
        }
        let e = self.writer.sum(&Row::from([(m.clone(), (n, d))]), true, true)?;
        Some(Expr::apply(Op::Mult, [Expr::real(self.by.to_string()), e]))
    }

    fn go(&self, all: &[(Mono, Rat)], leads: bool) -> Option<Expr> {
        let ((m, r), rest) = all.split_first()?;
        let first = self.one(m, *r)?;
        if r.0 < 0 && !leads && rest.iter().any(|(_, r)| r.0 > 0) {
            return Some(Expr::apply(Op::Minus, [self.go(rest, false)?, first]));
        }
        let first = if r.0 < 0 { minus(first) } else { first };
        if rest.is_empty() {
            return Some(first);
        }
        if rest.iter().all(|(_, r)| r.0 < 0) {
            let turned: Vec<_> = rest.iter().map(|(m, r)| (m.clone(), (-r.0, r.1))).collect();
            let e = self.go(&turned, true)?;
            let several = is(&e, Op::Plus) || is(&e, Op::Minus);
            return Some(Expr::apply(Op::Minus, [first, if several { paren(e) } else { e }]));
        }
        let e = self.go(rest, false)?;
        Some(Expr::apply(Op::Plus, [first, if is(&e, Op::Minus) { paren(e) } else { e }]))
    }
}

fn size(e: &Expr) -> usize {
    match e {
        Expr::Apply { args, .. } | Expr::Call { args, .. } => {
            1 + args.iter().map(size).sum::<usize>()
        }
        Expr::Parens(a) => size(a),
        _ => 1,
    }
}

/// What `Σ` or `Π` between two numbers gives: `e` as one fraction, with what is no fraction in it behind.
/// The letters below the line decide what that is: `(5·x + 6)/(x² + 3·x + 2) + (2·x − 3)`.
fn joined(e: &Expr, product: bool) -> Option<Row> {
    let f = inside(&read(e)?)?.open()?;
    // `Σ (1 − 1/x)^n` is worked out product by product.
    let apart = power_of_fractions(e);
    if product {
        return div(&f.n, &f.d);
    }
    if as_number(&f.d).is_some() {
        // `(3·m² + 3·m)/2` out of `Σ (m² + m)·k/2`
        if f.has(&|k| matches!(k, Kernel::Fun("floor", _))) {
            return crate::series::cheapest(vec![outside(&f)?, div(&f.n, &f.d)?]);
        }
        return outside(&f);
    }
    let (whole, rest) = if f.d.len() == 1 {
        // `3·x/2 + 3/(2·x)`
        let (m, r) = f.d.iter().next()?;
        let (whole, rest): (Row, Row) =
            f.n.iter().map(|(n, s)| (n.clone(), *s)).partition(|(n, _)| {
                apart || m.iter().all(|(k, e)| n.get(k).is_some_and(|f| f >= e))
            });
        let below = m.iter().map(|(k, e)| (k.clone(), -e)).collect();
        (field::mul(&whole, &Row::from([(below, field::turned(*r)?)]))?, rest)
    } else {
        let k = field::main(&f.d)?.clone();
        let (e, lead) = field::by_power(&f.d, &k).pop_last()?;
        let mut whole = Row::new();
        let mut rest = f.n.clone();
        if let Some(r) = as_number(&lead) {
            while let Some((g, c)) = field::by_power(&rest, &k).pop_last().filter(|(g, _)| *g >= e)
            {
                let q = field::scale(&c, field::turned(r)?)?;
                let q = if g > e {
                    mul_out(&q, &Row::from([(Mono::from([(k.clone(), g - e)]), (1, 1))]))?
                } else {
                    q
                };
                rest = sub(&rest, &mul_out(&q, &f.d)?)?;
                whole = add(&whole, &q)?;
            }
        }
        // `3·a·x²/(2·x² + 1)` stays.
        if whole.values().all(|r| r.1 == 1) { (whole, rest) } else { (Row::new(), f.n.clone()) }
    };
    let rest = Frac::new(rest, f.d.clone())?;
    let rest = if rest.is_zero() { Row::new() } else { div(&rest.n, &rest.d)? };
    add(&rest, &whole)
}

fn power_of_fractions(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Pow, args } => {
            matches!(without_parens(&args[0]), Expr::Apply { op: Op::Plus | Op::Minus, .. })
                && crate::quotient::has_name_below(&args[0])
        }
        Expr::Apply { args, .. } => args.iter().any(power_of_fractions),
        Expr::Parens(a) => power_of_fractions(a),
        _ => false,
    }
}

fn mul_out(a: &Row, b: &Row) -> Option<Row> {
    field::reduced(&field::mul(a, b)?)
}

/// Whether there is a `Σ` or `Π` in it that was written out ([`without_marks`]).
pub(crate) fn has_marks(e: &Expr) -> bool {
    match e {
        Expr::Call { func, args } => is_mark(func).is_some() || args.iter().any(has_marks),
        Expr::Apply { args, .. } | Expr::Sequence(args) | Expr::Matrix { items: args, .. } => {
            args.iter().any(has_marks)
        }
        Expr::Parens(a) => has_marks(a),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Sum,
    Product,
    /// A product that is only written in another order: `Π (1 + x/n)`.
    Order,
}

fn is_mark(f: &Expr) -> Option<Mark> {
    match f {
        Expr::Id { name, .. } if name.sub.is_none() => match name.base.as_str() {
            "∑" => Some(Mark::Sum),
            "∏" => Some(Mark::Product),
            "∐" => Some(Mark::Order),
            _ => None,
        },
        _ => None,
    }
}

/// The marks replaced by what the sums and products are.
pub(crate) fn without_marks(e: &Expr) -> Expr {
    let all = |v: &[Expr]| v.iter().map(without_marks).collect::<Vec<_>>();
    match e {
        Expr::Call { func, args } => match (is_mark(func), args.as_slice()) {
            (Some(Mark::Order), [a]) => paren(without_marks(a)),
            (Some(mark), [a]) => {
                let a = without_marks(a);
                let decimal = crate::input::has_decimal(&a);
                let shown = Some(&a)
                    .filter(|a| size(a) <= 2000 && crate::simplest::has_name(a))
                    .and_then(|a| joined(a, mark == Mark::Product))
                    .and_then(|p| {
                        if decimal {
                            Pen::DECIMAL.show(&inside(&p)?.open()?, field::Look::Top)
                        } else {
                            Writer::new(false).show(&p, false)
                        }
                    });
                paren(shown.unwrap_or(a))
            }
            _ => Expr::Call { func: func.clone(), args: all(args) },
        },
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Sequence(v) => Expr::Sequence(all(v)),
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: all(items) }
        }
        Expr::Parens(a) => paren(without_marks(a)),
        e => e.clone(),
    }
}

/// How many functions there are in the products, and in the brackets there.
fn functions(p: &Row) -> usize {
    let mut all: Vec<&Kernel> = p.keys().flat_map(|m| m.keys()).collect();
    all.sort();
    all.dedup();
    let brackets: usize = all.iter().filter_map(|k| in_bracket(k)).map(|p| functions(&p)).sum();
    let own = all.iter().filter(|k| matches!(k, Kernel::Fun(f, _) if *f != BRACKET)).count();
    own + brackets
}

/// What a keyword gave, with its sums of several functions in the order of the plain `→`; the factors of
/// a product stay where they are.
pub(crate) fn ordered(e: Expr) -> Expr {
    match e {
        Expr::Parens(a) => paren(ordered(*a)),
        Expr::Apply { op: op @ (Op::Plus | Op::Minus), args } if args.len() == 2 => {
            let e = Expr::Apply { op, args };
            match read(&e) {
                Some(p) if functions(&p) > 1 && !crate::input::has_decimal(&e) => {
                    plain(&e, false).unwrap_or(e)
                }
                _ => e,
            }
        }
        Expr::Apply { op: op @ (Op::Mult | Op::Div | Op::Neg | Op::Equal), args } => {
            Expr::Apply { op, args: args.into_iter().map(ordered).collect() }
        }
        e => e,
    }
}

/// `∫ (sin(x) + cos(3·x)) dx`, each product by itself; `None` if there is anything else in the sum.
pub(crate) fn integral_of_waves(e: &Expr, v: &Ident) -> Option<Expr> {
    let p = read(e)?;
    let name = Kernel::Name(plain::sortable(v));
    let mut out = Row::new();
    for (m, r) in &p {
        let mut m = m.clone();
        let with = |k: &Kernel| has(&kernel(k.clone()), &|x| *x == name);
        let mut waves: Vec<Kernel> = m.keys().filter(|k| with(k)).cloned().collect();
        let k = waves.pop().filter(|k| waves.is_empty() && m[k] == 1)?;
        let Kernel::Fun(f @ ("sin" | "cos"), a) = &k else { return None };
        let slope = a[0].coefficients(v).filter(|c| c.len() == 2)?.pop()?;
        m.remove(&k);
        let (g, sign) = if *f == "sin" { ("cos", -1) } else { ("sin", 1) };
        let one = Row::from([(m, *r)]);
        let one = mul(&one, &kernel(Kernel::Fun(g, a.clone())))?;
        let one = scaled(&div(&one, &outside(&slope)?)?, (sign, 1))?;
        out = add(&out, &one)?;
    }
    (functions(&out) > 1).then(|| Writer::new(false).show(&out, false))?
}

/// An entry worked out from a product of matrices: `a·(b·c + a²) + (a − c·(b·d + a·b))`.
pub(crate) fn with_brackets(e: &Expr) -> Option<Expr> {
    let p = read(e).filter(|_| !crate::input::has_decimal(e) && size(e) <= 300)?;
    let some = p.keys().flat_map(|m| m.keys()).any(|k| in_bracket(k).is_some());
    if some { plain(e, true) } else { None }
}

/// `e^b`
fn power_of_e(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::Apply { op: Op::Pow, args } => match without_parens(&args[0]) {
            Expr::Id { name, .. } if name.sub.is_none() && name.base == "e" => Some(&args[1]),
            _ => None,
        },
        _ => None,
    }
}

fn powers_of_e(e: &Expr) -> usize {
    let own = usize::from(power_of_e(e).is_some());
    own + match e {
        Expr::Apply { args, .. } | Expr::Sequence(args) => args.iter().map(powers_of_e).sum(),
        Expr::Call { func, args } => {
            let own = matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "exp");
            usize::from(own) + args.iter().map(powers_of_e).sum::<usize>()
        }
        Expr::Parens(a) => powers_of_e(a),
        _ => 0,
    }
}

/// Whether there is a function in it that is no power, or no power either.
pub(crate) fn has_waves(e: &Expr) -> bool {
    let own = |k: &Kernel| matches!(k, Kernel::Fun(f, _) if !matches!(*f, "exp" | BRACKET | POWER));
    let power = |k: &Kernel| matches!(k, Kernel::Fun("exp" | POWER, _) | Kernel::Surd(_));
    read(e).is_some_and(|p| has(&p, &own) || !has(&p, &power))
}

/// `√(p²/4 − q)`, which stays together.
pub(crate) fn has_root_of_fractions(e: &Expr) -> bool {
    let broken = |k: &Kernel| match k {
        Kernel::Surd(q) => {
            outside(q).is_some_and(|p| p.len() > 1 && p.iter().any(|(m, r)| is_fraction(m, *r)))
        }
        _ => false,
    };
    crate::simplest::has_name(e) && read(e).is_some_and(|p| has(&p, &broken))
}

/// `x/e^x` with [`EXP_BELOW`]: nothing else in the formula could go together with it.
pub(crate) fn kept_below(e: &Expr) -> Expr {
    let all = |v: &[Expr]| v.iter().map(kept_below).collect::<Vec<_>>();
    match e {
        Expr::Apply { op: Op::Div, args }
            if let Some(b) = power_of_e(without_parens(&args[1]))
                && crate::simplest::has_name(b)
                && crate::simplest::has_name(&args[0]) =>
        {
            let func = Box::new(field::constant(EXP_BELOW));
            Expr::apply(Op::Div, [args[0].clone(), Expr::Call { func, args: vec![b.clone()] }])
        }
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
        Expr::Parens(a) => paren(kept_below(a)),
        e => e.clone(),
    }
}

/// As plain `→` has it when it was typed.
pub(crate) fn typed_row(p: &Row, nested: bool) -> Option<Expr> {
    Writer { typed: true, ..Writer::new(false) }.show(p, nested)
}

/// The same behind something, so with no minus in front if it can be.
pub(crate) fn typed_rest(p: &Row) -> Option<Expr> {
    Writer { typed: true, ..Writer::new(false) }.sum(p, false, true)
}

/// The products as they stand from left to right.
pub(crate) fn in_order(p: &Row) -> Vec<(Mono, Rat)> {
    let mut all: Vec<(Mono, Rat)> = p.iter().map(|(m, r)| (m.clone(), *r)).collect();
    all.sort_by(|a, b| in_front(&b.0, &a.0));
    all
}

/// Plain `→` for a formula with names.
pub(crate) fn plain_row(p: &Row) -> Option<Expr> {
    Writer::new(false).show(p, false)
}

pub(crate) fn plain(e: &Expr, nested: bool) -> Option<Expr> {
    if crate::input::has_decimal(e) {
        return None;
    }
    // A number is the business of others, and so is what no one has typed: an entry of an inverse.
    if !crate::simplest::has_name(e) || size(e) > 300 {
        return None;
    }
    let p = if powers_of_e(e) == 1 { read(&kept_below(e))? } else { read(e)? };
    let p = without_zeros(p)?;
    Writer { apart: has_marks(e), typed: !has_marks(e), ..Writer::new(false) }.show(&p, nested)
}

/// `atan(x − 1)`: `expand` has it behind all other factors (set 30).
fn of_a_sum(k: &Kernel) -> bool {
    match k {
        Kernel::Fun(f, a) => {
            !matches!(*f, "exp" | field::EXP_BELOW | POWER | BRACKET)
                && a.len() == 1
                && a[0].n.len() > 1
        }
        Kernel::Surd(q) => q.n.len() > 1,
        _ => false,
    }
}

/// [`field::first`] with those functions as the ones that count most.
fn first_apart(a: &Mono, b: &Mono) -> Ordering {
    let apart = |m: &Mono| -> (Mono, Mono) {
        // `−2·√2·x + 2·x²`
        let root = |k: &Kernel| matches!(k, Kernel::Root(n) if *n > 0);
        m.iter().map(|(k, e)| (k.clone(), *e)).partition(|(k, _)| of_a_sum(k) || root(k))
    };
    let ((a, a_rest), (b, b_rest)) = (apart(a), apart(b));
    field::first(&a, &b).then_with(|| field::first(&a_rest, &b_rest))
}

/// A product in the order of [`first_apart`].
#[derive(PartialEq, Eq)]
struct Placed(Mono);

impl Ord for Placed {
    fn cmp(&self, other: &Self) -> Ordering {
        first_apart(&self.0, &other.0)
    }
}

impl PartialOrd for Placed {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// `2.5·x` as `(5/2)·x`.
pub(crate) fn with_fractions(e: &Expr) -> Option<Expr> {
    let all = |v: &[Expr]| v.iter().map(with_fractions).collect::<Option<Vec<_>>>();
    Some(match e {
        Expr::Real(s) if s.contains('.') => {
            let r = plain::decimal(s)?;
            let n = Expr::real(r.0.to_string());
            if r.1 == 1 { n } else { paren(over(n, Expr::real(r.1.to_string()))) }
        }
        Expr::Parens(a) => paren(with_fractions(a)?),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args)? },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args)? },
        e => e.clone(),
    })
}

/// `2·(x − 1)` and `x − (x + 1)`, but no product of a sum with something that has a name.
fn only_numbers_before_brackets(e: &Expr) -> bool {
    match e {
        Expr::Parens(a) => only_numbers_before_brackets(a),
        Expr::Apply { op: Op::Mult, args } if args.len() == 2 && has_brackets(e) => {
            let number = |e: &Expr| !crate::simplest::has_name(e);
            (number(&args[0]) || number(&args[1])) && args.iter().all(only_numbers_before_brackets)
        }
        Expr::Apply { op: Op::Plus | Op::Minus | Op::Neg, args } => {
            args.iter().all(only_numbers_before_brackets)
        }
        e => !has_brackets(e),
    }
}

/// `√x` as `x^0.5`, `1/√x` as `x^(−0.5)`.
pub(crate) fn root_as_power(e: &Expr) -> Option<Expr> {
    let (root, text) = match e {
        Expr::Apply { op: Op::Div, args } if matches!(&args[0], Expr::Real(n) if n == "1" || n == "1.0") => {
            (&args[1], "-0.5")
        }
        e => (e, "0.5"),
    };
    let base = match root {
        Expr::Apply { op: Op::NthRoot, args } if args[0] == Expr::Placeholder => &args[1],
        Expr::Apply { op: Op::Sqrt, args } => &args[0],
        _ => return None,
    };
    if !crate::simplest::has_name(base) {
        return None;
    }
    let base = match without_parens(base) {
        b @ (Expr::Id { .. } | Expr::Call { .. }) => b.clone(),
        b => paren(b.clone()),
    };
    Some(Expr::apply(Op::Pow, [base, Expr::real(text)]))
}

/// `√(x/3)` as `√(1/3)·√x`
fn number_from_root(m: &Mono) -> Mono {
    let mut out = Mono::new();
    for (k, e) in m {
        let part = match k {
            Kernel::Surd(q) if q.d.len() == 1 && q.d.keys().all(Mono::is_empty) => only_name(&q.n)
                .zip(q.d.values().next())
                .map(|((n, r), d)| (n, field::by(r, (d.1, d.0)))),
            _ => None,
        };
        match part {
            Some((name, Some(r))) if r.0 > 0 && r != (1, 1) => {
                let root = |n: Row| Kernel::Surd(Box::new(Frac { n, d: number((1, 1)) }));
                push(&mut out, root(number(r)), *e);
                push(&mut out, root(kernel(name)), *e);
            }
            _ => push(&mut out, k.clone(), *e),
        }
    }
    out
}

/// `x/3` as `x` and its number.
fn only_name(p: &Row) -> Option<(Kernel, Rat)> {
    let (m, r) = p.iter().next().filter(|_| p.len() == 1)?;
    let (k, _) = m.iter().next().filter(|(_, e)| m.len() == 1 && **e == 1)?;
    matches!(k, Kernel::Name(n) if n != "π").then(|| (k.clone(), *r))
}

/// Whether a sum in brackets is a factor or a power's base in `e`, outside of functions.
fn has_brackets(e: &Expr) -> bool {
    match e {
        Expr::Parens(_) => {
            let inner = without_parens(e);
            is(inner, Op::Plus) || is(inner, Op::Minus) || has_brackets(inner)
        }
        Expr::Apply { op: Op::Pow, args } => args.first().is_some_and(has_brackets),
        Expr::Apply { args, .. } => args.iter().any(has_brackets),
        _ => false,
    }
}

/// `√x` as `x^0.5` and `e^(−x)` as `e^(−1.0·x)` in a product.
fn with_decimal_powers(e: Expr) -> Expr {
    if let Some(e) = root_as_power(&e) {
        return e;
    }
    match e {
        Expr::Apply { op: Op::Pow, mut args } if args.len() == 2 => {
            if let Expr::Apply { op: Op::Neg, args: inner } = &mut args[1]
                && inner.len() == 1
            {
                args[1] = minus_number(one_in_front(inner.remove(0)));
            }
            Expr::Apply { op: Op::Pow, args }
        }
        Expr::Apply { op: op @ (Op::Mult | Op::Div), args } => {
            Expr::Apply { op, args: args.into_iter().map(with_decimal_powers).collect() }
        }
        e => e,
    }
}

/// `1.0·x` as `−1.0·x`: the minus belongs to the number.
fn minus_number(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Mult, mut args } if args.len() == 2 => {
            let last = args.remove(1);
            Expr::apply(Op::Mult, [minus_number(args.remove(0)), last])
        }
        e => minus(e),
    }
}

impl Fricas {
    /// The same with decimals, `π` and the like being numbers too.
    pub(crate) fn row_with_decimals(&mut self, e: &Expr) -> Option<Expr> {
        let p = self.row_of_decimals(e)?;
        Writer::new(true).show(&p, false)
    }

    fn row_of_decimals(&mut self, e: &Expr) -> Option<Row> {
        if !crate::simplest::has_name(e) || size(e) > 300 {
            return None;
        }
        let p = read(e)?;
        let p = self.rounded(&Frac { n: p, d: number((1, 1)) })?.n;
        // `1.5·(a + b)` is worked out, and so is `(a + b)/2`.
        let mut out = Row::new();
        for (m, r) in p {
            let whole = match m.iter().next() {
                Some((k, 1)) if m.len() == 1 => in_bracket(k),
                _ => None,
            };
            let part = match whole {
                Some(s) => field::scale(&s, r)?,
                None => Row::from([(m, r)]),
            };
            out = add(&out, &part)?;
        }
        Some(out)
    }

    /// `float` of a sum, a minus in front too (set 30): `−1.0·y + x`, `x² − 1.0·x`,
    /// `(x − 1.0)·y − 1.0·x`. After `expand` (`flat`) every product stays by itself.
    pub(crate) fn sum_floated(&mut self, e: &Expr, digits: u32, flat: bool) -> Option<Expr> {
        let decimal = crate::input::has_decimal(e);
        let e = if decimal { with_fractions(e)? } else { e.clone() };
        if !crate::simplest::has_name(&e)
            || matches!(e, Expr::Id { .. })
            || !only_numbers_before_brackets(&e)
            || size(&e) > 300
        {
            return None;
        }
        let mut p = Row::new();
        for (m, r) in read(&e)? {
            let whole = m.iter().next().filter(|(_, k)| m.len() == 1 && **k == 1);
            let part = match whole.and_then(|(k, _)| in_bracket(k)) {
                Some(s) => field::scale(&s, r)?,
                None => Row::from([(m, r)]),
            };
            p = add(&p, &part)?;
        }
        let plain_one = |m: &Mono| m.keys().all(|k| in_bracket(k).is_none());
        if p.is_empty() || !p.keys().all(plain_one) || p.keys().all(Mono::is_empty) {
            return None;
        }
        // `x + 3.142`
        let p = if flat {
            p
        } else {
            let (numbers, rest): (Row, Row) = p
                .into_iter()
                .map(|(m, r)| (number_from_root(&m), r))
                .partition(|(m, _)| m.keys().all(|k| matches!(k, Kernel::Name(n) if n == "π")));
            add(&self.rounded(&Frac { n: numbers, d: number((1, 1)) })?.n, &rest)?
        };
        let out = self.decimal_sum(&p, flat)?;
        Some(crate::quotient::rounded(out, digits as usize))
    }

    fn decimal_sum(&mut self, p: &Row, flat: bool) -> Option<Expr> {
        // `(4.0·cos(x)² − 1.0)·sin(x)`
        if !flat
            && !p.keys().any(has_line)
            && let Some(main) = field::main(p).cloned()
        {
            let powers = field::by_power(p, &main);
            if powers.iter().any(|(k, c)| *k > 0 && c.len() > 1) {
                let mut out: Option<Expr> = None;
                let mut add_one = |less: bool, e: Expr| {
                    out = Some(match out.take() {
                        None if less => minus_number(e),
                        None => e,
                        Some(o) => Expr::apply(if less { Op::Minus } else { Op::Plus }, [o, e]),
                    });
                };
                for (k, c) in powers.iter().rev() {
                    if *k > 0 && c.len() > 1 {
                        let c = paren(self.decimal_sum(c, false)?);
                        let power = Row::from([(Mono::from([(main.clone(), *k)]), (1, 1))]);
                        let (_, power) = self.decimal_product(power.iter().next()?, flat)?;
                        add_one(false, Expr::apply(Op::Mult, [c, power]));
                    } else if c.len() == 1 {
                        let (m, r) = c.iter().next()?;
                        let mut m = m.clone();
                        if *k > 0 {
                            push(&mut m, main.clone(), *k);
                        }
                        let (less, e) = self.decimal_product((&m, r), flat)?;
                        add_one(less, e);
                    } else if c.values().any(|r| r.0 < 0) {
                        // `cos(x)·sin(x) + (cos(x) − 1.0)`
                        let c = self.decimal_sum(c, false)?;
                        add_one(false, paren(c));
                    } else {
                        let c = self.decimal_sum(c, false)?;
                        let before = out.take()?;
                        out = Some(append(before, c));
                        // Nothing comes behind the power 0.
                        break;
                    }
                }
                return out;
            }
        }
        // `cos(x)·sin(x) + (cos(x) − 1.0)`
        if !flat
            && !p.keys().any(has_line)
            && let Some(main @ Kernel::Fun(..)) = field::main(p)
        {
            let (with, rest): (Row, Row) =
                p.iter().map(|(m, r)| (m.clone(), *r)).partition(|(m, _)| m.contains_key(main));
            let first = field::leading(&rest).is_some_and(|(_, r)| r.0 > 0);
            if first && with.len() == 1 && rest.values().any(|r| r.0 < 0) {
                let a = self.decimal_sum(&with, false)?;
                return Some(Expr::apply(Op::Plus, [a, paren(self.decimal_sum(&rest, false)?)]));
            }
        }
        // `0.333·sin(x) + sin(2.0·x)`, `1.0/x + x`
        let class = |(m, r): &(&Mono, &Rat)| (!m.is_empty() && r.1 != 1 && !flat, has_line(m));
        let mut all: Vec<(&Mono, &Rat)> = p.iter().collect();
        // `x² + 3.142·x`
        let bare = |m: &Mono| -> Mono {
            m.iter()
                .filter(|(k, _)| !matches!(k, Kernel::Name(n) if n == "π"))
                .map(|(k, e)| (k.clone(), *e))
                .collect()
        };
        all.sort_by(|a, b| {
            class(b)
                .cmp(&class(a))
                .then_with(
                    || if flat { Ordering::Equal } else { first_apart(&bare(b.0), &bare(a.0)) },
                )
                .then_with(|| first_apart(b.0, a.0))
        });
        let mut out: Option<Expr> = None;
        for one in all {
            let (less, e) = self.decimal_product(one, flat)?;
            out = Some(match out {
                None if less => minus_number(e),
                None => e,
                Some(o) => Expr::apply(if less { Op::Minus } else { Op::Plus }, [o, e]),
            });
        }
        out
    }

    /// `1.0·x` for `−x`, and that it has a minus.
    fn decimal_product(&mut self, (m, r): (&Mono, &Rat), flat: bool) -> Option<(bool, Expr)> {
        let one = Frac { n: Row::from([(m.clone(), *r)]), d: number((1, 1)) };
        let one = self.rounded(&one)?.n;
        let (m, r) = one.iter().next().filter(|_| one.len() == 1)?;
        let writer = Writer { flat: true, apart: flat, ..Writer::new(true) };
        // `(e^x)²` after `expand`, `e^(2.0·x)` else.
        let one = if flat {
            Row::from([(m.clone(), *r)])
        } else {
            Writer::new(true).powers_of_e(&one)?
        };
        let (m, r) = one.iter().next()?;
        let (less, e) = writer.product(m, *r, true, true)?;
        let e = with_decimal_powers(e);
        let alone = less && r.0.checked_abs()? == r.1 && !m.is_empty();
        Some((less, if alone { one_in_front(e) } else { e }))
    }

    /// `float, n`: products with a number in front come first, `0.333·sin(x) + sin(2.0·x)`.
    pub(crate) fn row_floated(&mut self, e: &Expr, digits: u32) -> Option<Expr> {
        if functions(&read(e)?) == 0 {
            return None;
        }
        let p = self.row_of_decimals(e)?;
        let writer = Writer::new(true);
        let (one, other): (Row, Row) =
            p.into_iter().partition(|(m, r)| *r == (1, 1) && !m.is_empty());
        let e = if one.is_empty() || other.is_empty() || !other.values().all(|r| r.0 > 0) {
            writer.show(&add(&one, &other)?, false)?
        } else {
            append(writer.show(&other, false)?, writer.show(&one, false)?)
        };
        Some(crate::quotient::rounded(e, digits as usize))
    }
}
