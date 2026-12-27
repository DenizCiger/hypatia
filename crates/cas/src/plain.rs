//! Plain `→` without a keyword. Mathcad only tidies up there: it collects like terms and multiplies a
//! number into a sum, but leaves `(x + 1)²`, `x·(x + 1)` and `sin(x) + 1` as they are, and has its own
//! order of terms (recorded in plain-sym*.txt). FriCAS would multiply out and
//! turn `sin(x)` into half-angle tangents. Whatever is not surely covered here goes to FriCAS.

use hypatia_model::{Expr, Ident, Op};
use std::collections::BTreeMap;

/// A rational number, denominator positive, in lowest terms.
pub(crate) type Rat = (i128, i128);

pub(crate) fn rat(n: i128, d: i128) -> Option<Rat> {
    let (mut a, mut b) = (n.unsigned_abs(), d.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let g = i128::try_from(a).ok().filter(|g| *g != 0)?;
    let s = if d < 0 { -1 } else { 1 };
    (d != 0).then_some((s * n / g, s * d / g))
}

/// What a product is made of, apart from its number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Atom {
    Name(String),
    /// `sin(…)`, by its name and argument.
    Call(String, Sum),
    Sum(Sum),
}

/// Atoms with their exponents (negative: in the denominator).
pub(crate) type Factors = BTreeMap<Atom, i32>;
/// Products with their numbers.
pub(crate) type Sum = BTreeMap<Factors, Rat>;

fn number(r: Rat) -> Sum {
    if r.0 == 0 { Sum::new() } else { Sum::from([(Factors::new(), r)]) }
}

fn atom(a: Atom) -> Sum {
    Sum::from([(Factors::from([(a, 1)]), (1, 1))])
}

pub(crate) fn add(a: &Sum, b: &Sum, sign: i128) -> Option<Sum> {
    let mut out = a.clone();
    for (f, (n, d)) in b {
        let (m, e) = out.get(f).copied().unwrap_or((0, 1));
        let top = m.checked_mul(*d)?.checked_add(sign.checked_mul(*n)?.checked_mul(e)?)?;
        let r = rat(top, e.checked_mul(*d)?)?;
        if r.0 == 0 {
            out.remove(f);
        } else {
            out.insert(f.clone(), r);
        }
    }
    Some(out)
}

/// `s` times one product.
pub(crate) fn times(s: &Sum, f: &Factors, (n, d): Rat) -> Option<Sum> {
    let mut out = Sum::new();
    for (g, (m, e)) in s {
        let mut all = g.clone();
        for (a, k) in f {
            let sum = all.get(a).copied().unwrap_or(0).checked_add(*k)?;
            if sum == 0 {
                all.remove(a);
            } else {
                all.insert(a.clone(), sum);
            }
        }
        out.insert(all, rat(n.checked_mul(*m)?, d.checked_mul(*e)?)?);
    }
    Some(out)
}

/// A sum as one factor; its power is `k`.
pub(crate) fn whole(s: &Sum, k: i32) -> (Factors, Rat) {
    match s.iter().next() {
        Some((f, r)) if s.len() == 1 && k == 1 => (f.clone(), *r),
        _ => (Factors::from([(Atom::Sum(s.clone()), k)]), (1, 1)),
    }
}

pub(crate) fn mul(a: &Sum, b: &Sum) -> Option<Sum> {
    let plain = |s: &Sum| s.len() == 1 && s.keys().all(Factors::is_empty);
    if a.is_empty() || b.is_empty() {
        return Some(Sum::new());
    }
    // Only a number is multiplied into a sum.
    if plain(a) || plain(b) || (a.len() == 1 && b.len() == 1) {
        let (one, other) = if a.len() == 1 { (a, b) } else { (b, a) };
        let (f, r) = one.iter().next()?;
        return times(other, f, *r);
    }
    let ((f, r), (g, q)) = (whole(a, 1), whole(b, 1));
    let one = Sum::from([(f, r)]);
    times(&one, &g, q)
}

pub(crate) fn power(a: &Sum, k: i32) -> Option<Sum> {
    if a.is_empty() && k > 0 {
        return Some(Sum::new());
    }
    if a.len() != 1 {
        let (f, r) = whole(a, k);
        return Some(Sum::from([(f, r)]));
    }
    let (f, (n, d)) = a.iter().next()?;
    let e = k.unsigned_abs();
    let (n, d) = (n.checked_pow(e)?, d.checked_pow(e)?);
    let r = if k < 0 { rat(d, n)? } else { rat(n, d)? };
    let f =
        f.iter().map(|(a, m)| Some((a.clone(), m.checked_mul(k)?))).collect::<Option<Factors>>()?;
    Some(Sum::from([(f, r)]))
}

fn div(a: &Sum, b: &Sum) -> Option<Sum> {
    // A sum over a sum may have a common factor: FriCAS knows.
    if b.is_empty() || (a.len() > 1 && b.len() > 1) {
        return None;
    }
    let below = power(b, -1)?;
    let (f, r) = below.iter().next()?;
    if a.len() > 1 {
        let each = times(a, f, *r)?;
        // `(x² + x)/x` is `x + 1`, but `((x + 3)² − 9)/x` stays a fraction.
        if !each.keys().any(|f| f.values().any(|k| *k < 0)) {
            return Some(each);
        }
        let (g, q) = whole(a, 1);
        return times(&Sum::from([(g, q)]), f, *r);
    }
    times(a, f, *r)
}

/// A name as text that sorts where Mathcad has it: `γ` and the other small Greek letters first, then
/// names with a subscript, then the rest with `Δ` and `π` last.
pub(crate) fn sortable(id: &Ident) -> String {
    let greek = |c: char| ('α'..='ω').contains(&c) && c != 'π' || c == 'Σ';
    let base = match id.base.chars().next() {
        Some('γ') => format!("\u{3}\u{3}{}", id.base),
        Some(c) if greek(c) => format!("\u{3}{}", id.base),
        _ => id.base.clone(),
    };
    match &id.sub {
        Some(s) => format!("\u{4}{base}\u{5}{s}"),
        None => base,
    }
}

/// `√2` as a letter in front of all others, `√3` behind it.
pub(crate) const ROOT: char = '\u{2}';

/// The root of a whole number, if it has no square in it.
fn root(e: &Expr) -> Option<Sum> {
    let Expr::Real(s) = e else { return None };
    let n: u32 = s.parse().ok().filter(|n| *n > 1)?;
    let square = (2..).take_while(|k| k * k <= n).any(|k| n.is_multiple_of(k * k));
    (!square).then(|| atom(Atom::Name(format!("{ROOT}{n:010}"))))
}

/// Whether roots are multiplied, or stand below a fraction line: FriCAS knows what comes out.
fn joined_roots(s: &Sum) -> bool {
    let is_root = |a: &Atom| matches!(a, Atom::Name(n) if n.starts_with(ROOT));
    s.keys().any(|f| {
        let roots: Vec<i32> = f.iter().filter(|(a, _)| is_root(a)).map(|(_, k)| *k).collect();
        !matches!(roots.as_slice(), [] | [1])
            || !roots.is_empty() && f.keys().any(|a| matches!(a, Atom::Sum(_)))
            || f.keys().any(|a| match a {
                Atom::Name(_) => false,
                Atom::Call(_, i) | Atom::Sum(i) => {
                    joined_roots(i) || i.keys().flat_map(Factors::keys).any(is_root)
                }
            })
    })
}

/// The name again.
pub(crate) fn name(sortable: &str) -> Expr {
    if let Some(n) = sortable.strip_prefix(ROOT) {
        return Expr::apply(Op::Sqrt, [Expr::real(n.trim_start_matches('0'))]);
    }
    let text = sortable.trim_start_matches(['\u{3}', '\u{4}']);
    let id = match text.split_once('\u{5}') {
        Some((b, s)) => Ident::with_sub(b, s),
        None => Ident::new(text),
    };
    Expr::Id { name: id, label: None, contextual: false }
}

/// A formula of numbers alone.
pub(crate) fn with_number(e: &Expr) -> Option<Rat> {
    let s = read(e)?;
    match s.iter().next() {
        None => Some((0, 1)),
        Some((f, r)) if s.len() == 1 && f.is_empty() => Some(*r),
        _ => None,
    }
}

/// `0.025` as a fraction.
pub(crate) fn decimal(s: &str) -> Option<Rat> {
    let (whole, part) = s.split_once('.').unwrap_or((s, ""));
    let digits = format!("{whole}{part}");
    let below = 10i128.checked_pow(part.len().try_into().ok()?)?;
    rat(digits.parse().ok()?, below)
}

pub(crate) fn read(e: &Expr) -> Option<Sum> {
    match e {
        Expr::Real(s) => number(decimal(s)?).into(),
        Expr::Id { name, .. } if name.sub.is_some() || !matches!(name.base.as_str(), "e" | "∞") => {
            Some(atom(Atom::Name(sortable(name))))
        }
        Expr::Parens(a) => read(a),
        Expr::Call { func, args } => match (func.as_ref(), args.as_slice()) {
            (Expr::Id { name, .. }, [a])
                if matches!(name.base.as_str(), "sin" | "cos" | "tan" | "ln") =>
            {
                if let Some(c) = constant(e) {
                    return Some(c);
                }
                let inner = read(a)?;
                let unknown = inner.keys().any(|f| !f.is_empty());
                // `cos(π/3)` is a number.
                if has_pi(&inner) {
                    return None;
                }
                // `sin(−x)` and the like have rules of their own.
                let positive = inner.values().all(|r| r.0 > 0);
                (unknown && positive).then(|| atom(Atom::Call(name.base.clone(), inner)))
            }
            _ => constant(e),
        },
        Expr::Apply { op, args } => match (op, args.as_slice()) {
            (Op::Plus, [a, b]) => add(&read(a)?, &read(b)?, 1),
            (Op::Minus, [a, b]) => add(&read(a)?, &read(b)?, -1),
            (Op::Minus | Op::Neg, [a]) => mul(&number((-1, 1)), &read(a)?),
            (Op::Mult | Op::Scale, [a, b]) => mul(&read(a)?, &read(b)?),
            (Op::Div, [a, b]) => div(&read(a)?, &read(b)?),
            (Op::Sqrt, [a]) => root(a),
            (Op::Pow, [a, Expr::Real(k)]) => {
                power(&read(a)?, k.parse().ok().filter(|k| (1..=99).contains(k))?)
            }
            _ => None,
        },
        _ => None,
    }
}

fn has_pi(s: &Sum) -> bool {
    s.keys().flat_map(Factors::keys).any(|a| match a {
        Atom::Name(n) => n == "π",
        Atom::Call(_, i) | Atom::Sum(i) => has_pi(i),
    })
}

/// `sin(5)`, `ln(8)`, `exp(2)`: a function of a number with no simpler exact form, as one thing;
/// `sin(−5)` is `−sin(5)`, `log(5)` is `ln(5)/ln(10)`.
fn constant(e: &Expr) -> Option<Sum> {
    let Expr::Call { func, args } = e else { return None };
    let (Expr::Id { name, .. }, [a]) = (func.as_ref(), args.as_slice()) else { return None };
    if name.sub.is_some() {
        return None;
    }
    let inner = read(a)?;
    let mut only = inner.iter();
    let (Some((f, r)), None) = (only.next(), only.next()) else { return None };
    if !f.is_empty() {
        return None;
    }
    let call = |f: &str, r: Rat| atom(Atom::Call(f.to_owned(), number(r)));
    let whole = r.1 == 1;
    match name.base.as_str() {
        "sin" | "tan" if r.0 < 0 => {
            add(&Sum::new(), &call(&name.base, (r.0.checked_neg()?, r.1)), -1)
        }
        "cos" => Some(call("cos", (r.0.checked_abs()?, r.1))),
        "sin" | "tan" => Some(call(&name.base, *r)),
        "ln" if whole && r.0 > 1 => Some(call("ln", *r)),
        "exp" if whole && r.0 > 0 => Some(call("exp", *r)),
        "log"
            if whole && r.0 > 1 && {
                let mut n = r.0;
                while n % 10 == 0 {
                    n /= 10;
                }
                n != 1
            } =>
        {
            div(&call("ln", *r), &call("ln", (10, 1)))
        }
        _ => None,
    }
}

/// Functions of numbers under a name of their own, which the engine leaves alone: it would write
/// `sin(5)` with tangents of half the angle. The names sort where Mathcad has them, `sin(5)`
/// behind the letters and `pnorm(1, 0, 1)` among them.
pub fn hide(e: &Expr, hidden: &mut Vec<(String, Expr)>) -> Expr {
    let numbers = |args: &[Expr]| {
        args.iter()
            .all(|a| read(a).is_some_and(|s| !s.is_empty() && s.keys().all(Factors::is_empty)))
    };
    let mut f = |x: &Expr| hide(x, hidden);
    match e {
        // `e^ln(3)` is 3.
        Expr::Apply { op: Op::Pow, args }
            if matches!(args.as_slice(), [Expr::Id { name, .. }, _] if name.base == "e")
                && logarithm(&args[1]).is_some() =>
        {
            f(logarithm(&args[1]).unwrap_or(e))
        }
        Expr::Call { func, args } => {
            let own = constant(e).and_then(|s| show(&s));
            let own = match own {
                Some(c @ (Expr::Call { .. } | Expr::Apply { .. })) if c != *e => return f(&c),
                Some(_) => Some("\u{f8ff}"),
                None => {
                    let named = matches!(func.as_ref(), Expr::Id { name, .. }
                        if ["norm", "binom", "pois", "hypergeom"].iter().any(|d| name.base.len() > 1 && name.base.ends_with(d)));
                    (named && numbers(args)).then_some("")
                }
            };
            if let Some(mark) = own {
                let name = format!("{mark}{e}");
                if !hidden.iter().any(|(n, _)| *n == name) {
                    hidden.push((name.clone(), e.clone()));
                }
                return Expr::id(name);
            }
            Expr::Call { func: func.clone(), args: args.iter().map(f).collect() }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(f(a))),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: args.iter().map(f).collect() },
        other => other.clone(),
    }
}

/// What `e` is the natural logarithm of.
fn logarithm(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::Parens(a) => logarithm(a),
        Expr::Call { func, args } => match (func.as_ref(), args.as_slice()) {
            (Expr::Id { name, .. }, [a]) if name.base == "ln" && name.sub.is_none() => Some(a),
            _ => None,
        },
        _ => None,
    }
}

/// The other way round.
pub fn unhide(e: Expr, hidden: &[(String, Expr)]) -> Expr {
    let f = |x: Vec<Expr>| x.into_iter().map(|x| unhide(x, hidden)).collect();
    match e {
        Expr::Id { ref name, .. } => match hidden.iter().find(|(n, _)| *n == name.base) {
            Some((_, call)) => call.clone(),
            None => e,
        },
        Expr::Call { func, args } => Expr::Call { func, args: f(args) },
        Expr::Parens(a) => Expr::Parens(Box::new(unhide(*a, hidden))),
        Expr::Apply { op, args } => Expr::Apply { op, args: f(args) },
        Expr::Sequence(items) => Expr::Sequence(f(items)),
        Expr::Matrix { rows, cols, items } => Expr::Matrix { rows, cols, items: f(items) },
        e => e,
    }
}

/// Whether `a` is a function of a number, see [`constant`].
fn is_constant(a: &Atom) -> bool {
    matches!(a, Atom::Call(_, n) if n.keys().all(Factors::is_empty))
}

/// Everything named in it: variables, and functions of them.
fn named(s: &Sum, names: &mut Vec<String>, calls: &mut usize) {
    for f in s.keys() {
        for a in f.keys() {
            match a {
                Atom::Name(n) => {
                    if !names.contains(n) {
                        names.push(n.clone());
                    }
                }
                a if is_constant(a) => {}
                Atom::Call(_, inner) => {
                    *calls += 1;
                    named(inner, names, calls);
                }
                Atom::Sum(inner) => named(inner, names, calls),
            }
        }
    }
}

fn integer(v: i128) -> Expr {
    Expr::Real(v.to_string())
}

fn product(items: Vec<Expr>) -> Option<Expr> {
    items.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b]))
}

/// One product with a positive number.
pub(crate) fn show_product(f: &Factors, (n, d): Rat) -> Option<Expr> {
    let mut atoms: Vec<(&Atom, i32)> = f.iter().map(|(a, k)| (a, *k)).collect();
    // `(x + 1)·(x + 2)`: names first, then sums, the one with the smaller number first.
    let constant = |a: &Atom| match a {
        Atom::Sum(s) => s.get(&Factors::new()).copied().unwrap_or((0, 1)),
        _ => (0, 1),
    };
    let rank = |a: &Atom| match a {
        Atom::Name(_) => 0,
        Atom::Call(..) => 1,
        Atom::Sum(_) => 2,
    };
    atoms.sort_by(|(a, _), (b, _)| {
        let (p, q) = (constant(a), constant(b));
        rank(a).cmp(&rank(b)).then((p.0 * q.1).cmp(&(q.0 * p.1))).then(a.cmp(b))
    });
    let (above, below): (Vec<_>, Vec<_>) = atoms.into_iter().partition(|(_, k)| *k > 0);
    // Alone over or under a fraction line a sum needs no brackets.
    let one = |a: &Atom, k: i32, alone: bool| -> Option<Expr> {
        let base = match a {
            Atom::Name(n) => name(n),
            Atom::Call(n, s) if n == "exp" => {
                let n = show(s)?;
                let one = matches!(&n, Expr::Real(r) if r == "1");
                if one { Expr::id("e") } else { Expr::apply(Op::Pow, [Expr::id("e"), n]) }
            }
            Atom::Call(n, s) => Expr::call(
                Expr::Id {
                    name: hypatia_model::Ident::new(n.clone()),
                    label: Some(hypatia_model::Label::Function),
                    contextual: true,
                },
                [show(s)?],
            ),
            Atom::Sum(s) if alone && k == 1 => show(s)?,
            Atom::Sum(s) => Expr::Parens(Box::new(show(s)?)),
        };
        Some(if k == 1 { base } else { Expr::apply(Op::Pow, [base, integer(k.into())]) })
    };
    let side = |atoms: &[(&Atom, i32)], n: i128, fraction: bool| -> Option<Vec<Expr>> {
        let alone = fraction && n == 1 && atoms.len() == 1;
        let mut out: Vec<Expr> = if n == 1 { vec![] } else { vec![integer(n)] };
        for (a, k) in atoms {
            out.push(one(a, k.abs(), alone)?);
        }
        Some(out)
    };
    let fraction = !below.is_empty() || d != 1;
    let top = product(side(&above, n, fraction)?).unwrap_or_else(|| integer(1));
    Some(match product(side(&below, d, true)?) {
        Some(bottom) => Expr::apply(Op::Div, [top, bottom]),
        None => top,
    })
}

/// The order of a polynomial's products: by the power of the last letter, then of the one before it
/// (`a·d − b·c`, `d² + b·c`, `b·c + a²`), as recorded in symmatrix-*.txt.
pub(crate) fn by_letters(f: &Factors, g: &Factors) -> std::cmp::Ordering {
    let mut letters: Vec<&Atom> = f.keys().chain(g.keys()).collect();
    letters.sort();
    let power = |f: &Factors, a: &Atom| f.get(a).copied().unwrap_or(0);
    letters
        .into_iter()
        .rev()
        .map(|a| power(g, a).cmp(&power(f, a)))
        .find(|o| o.is_ne())
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// Whether `s` is made of names and numbers alone, with nothing below a fraction line.
fn is_polynomial(s: &Sum) -> bool {
    s.iter().all(|(f, r)| {
        r.1 == 1 && f.iter().all(|(a, k)| *k > 0 && (matches!(a, Atom::Name(_)) || is_constant(a)))
    })
}

/// A polynomial in several names is gathered by the last one: `(x + 1)·y + x`.
pub(crate) fn show(s: &Sum) -> Option<Expr> {
    // `sin(5) + (x − √2)`: beside roots, functions of numbers stand by themselves in front.
    let calls = |f: &Factors| f.keys().any(is_constant);
    let roots = |f: &Factors| f.keys().any(|a| matches!(a, Atom::Name(n) if n.starts_with(ROOT)));
    if is_polynomial(s) && s.keys().any(calls) && s.keys().any(roots) {
        let part = |c: bool| -> Sum {
            s.iter().filter(|(f, _)| calls(f) == c).map(|(f, r)| (f.clone(), *r)).collect()
        };
        let (front, rest) = (show_terms(&part(true))?, part(false));
        if rest.values().any(|r| r.0 < 0) {
            let rest = Expr::Parens(Box::new(show(&rest)?));
            return Some(Expr::apply(Op::Plus, [front, rest]));
        }
        fn after(front: Expr, e: Expr) -> Expr {
            match e {
                Expr::Apply { op: Op::Plus, mut args } if args.len() == 2 => {
                    let last = args.remove(1);
                    Expr::apply(Op::Plus, [after(front, args.remove(0)), last])
                }
                e => Expr::apply(Op::Plus, [front, e]),
            }
        }
        return Some(after(front, show(&rest)?));
    }
    let last = s.keys().filter_map(|f| f.keys().last()).max();
    let Some(last) = last.filter(|_| is_polynomial(s)) else { return show_terms(s) };
    let mut by_power: BTreeMap<i32, Sum> = BTreeMap::new();
    for (f, r) in s {
        let mut f = f.clone();
        let k = f.remove(last).unwrap_or(0);
        by_power.entry(k).or_default().insert(f, *r);
    }
    if by_power.iter().all(|(k, part)| *k == 0 || part.len() == 1) {
        return show_terms(s);
    }
    let mut out: Option<Expr> = None;
    for (k, part) in by_power.iter().rev() {
        let power = Factors::from([(last.clone(), *k)]);
        let mut items: Vec<(bool, Expr)> = vec![];
        if *k == 0 || part.len() == 1 {
            let mut terms: Vec<_> = part.iter().collect();
            terms.sort_by(|a, b| by_letters(a.0, b.0));
            for (f, r) in terms {
                let one = if *k == 0 { f.clone() } else { times_one(f, last, *k) };
                items.push((r.0 < 0, show_product(&one, (r.0.checked_abs()?, r.1))?));
            }
        } else {
            let sum = Expr::Parens(Box::new(show(part)?));
            // Names before the last letter go in front of it, as in `collect`.
            items.push((false, Expr::apply(Op::Mult, [sum, show_product(&power, (1, 1))?])));
        }
        for (negative, term) in items {
            out = Some(match out {
                None if negative => negated(term),
                None => term,
                Some(o) => Expr::apply(if negative { Op::Minus } else { Op::Plus }, [o, term]),
            });
        }
    }
    out
}

fn times_one(f: &Factors, a: &Atom, k: i32) -> Factors {
    let mut f = f.clone();
    f.insert(a.clone(), k);
    f
}

/// A minus in front of the first product: `−x`, `−(a·b)`.
pub(crate) fn negated(e: Expr) -> Expr {
    let product = matches!(e, Expr::Apply { op: Op::Mult, .. });
    Expr::apply(Op::Neg, [if product { Expr::Parens(Box::new(e)) } else { e }])
}

/// What is under a root keeps every product by itself, grouped to the right:
/// `√(d² + (c² + (b² + a²)))`.
pub fn under_root(e: &Expr) -> Option<Expr> {
    let s = polynomial(e)?;
    if s.keys().all(Factors::is_empty) { None } else { under_root_of(&s) }
}

/// The same for what is read already.
pub(crate) fn under_root_of(s: &Sum) -> Option<Expr> {
    let mut terms: Vec<(&Factors, &Rat)> = s.iter().collect();
    terms.sort_by(|a, b| by_letters(a.0, b.0));
    fn go(terms: &[(&Factors, &Rat)]) -> Option<Expr> {
        let ((f, r), rest) = terms.split_first()?;
        // The products with the same last letter, and those with a minus, are written along.
        let mut out = show_product(f, (r.0.checked_abs()?, r.1))?;
        if r.0 < 0 {
            out = negated(out);
        }
        let mut rest = rest;
        while let Some(((g, q), more)) = rest.split_first()
            && q.0 < 0
        {
            out = Expr::apply(Op::Minus, [out, show_product(g, (q.0.checked_abs()?, q.1))?]);
            rest = more;
        }
        Some(if rest.is_empty() { out } else { Expr::apply(Op::Plus, [out, go(rest)?]) })
    }
    go(&terms)
}

/// The products of a sum in the order they are written in.
pub(crate) fn in_line(s: &Sum) -> Vec<(&Factors, Rat)> {
    // Powers of sums, then fractions (`1/x + 1/2`, `1/2 + x`), functions, then powers downwards and names
    // backwards (`x + b + a`), the whole number last.
    let key = |f: &Factors, r: Rat| {
        let class = if f.keys().any(|a| matches!(a, Atom::Sum(_))) {
            0
        } else if f.values().any(|k| *k < 0) {
            1
        } else if f.is_empty() {
            if r.1 == 1 { 5 } else { 2 }
        } else if f.keys().any(|a| matches!(a, Atom::Call(..))) {
            3
        } else {
            4
        };
        (class, -f.values().sum::<i32>())
    };
    let mut terms: Vec<(&Factors, Rat)> = s.iter().map(|(f, r)| (f, *r)).collect();
    if is_polynomial(s) {
        terms.sort_by(|(f, _), (g, _)| by_letters(f, g));
    } else {
        terms.sort_by(|(f, r), (g, q)| key(f, *r).cmp(&key(g, *q)).then_with(|| g.cmp(f)));
    }
    terms
}

pub(crate) fn show_terms(s: &Sum) -> Option<Expr> {
    let mut out: Option<Expr> = None;
    for (f, (n, d)) in in_line(s) {
        let term = show_product(f, (n.checked_abs()?, d))?;
        out = Some(match out {
            None if n < 0 => negated(term),
            None => term,
            Some(o) => Expr::apply(if n < 0 { Op::Minus } else { Op::Plus }, [o, term]),
        });
    }
    Some(out.unwrap_or_else(|| integer(0)))
}

/// Whether no two different functions of the same number are in it: `sin(5)·cos(5)` may have an
/// identity.
fn independent(s: &Sum) -> bool {
    fn all<'a>(s: &'a Sum, out: &mut Vec<(&'a str, &'a Sum)>) {
        for a in s.keys().flat_map(Factors::keys) {
            match a {
                Atom::Name(_) => {}
                Atom::Call(f, n) if is_constant(a) => out.push((f, n)),
                Atom::Call(_, i) | Atom::Sum(i) => all(i, out),
            }
        }
    }
    let mut found = vec![];
    all(s, &mut found);
    // Sums of them stay as they are; only what is multiplied or squared can be joined.
    let linear = s.keys().all(|f| {
        f.iter().filter(|(a, _)| is_constant(a)).map(|(_, k)| k.abs()).sum::<i32>() <= 1
            && !f.keys().any(|a| matches!(a, Atom::Sum(_)))
    });
    linear || found.iter().all(|(f, n)| found.iter().all(|(g, m)| f == g || n != m))
}

/// Whether a sum in `e` has more than one number in it.
pub(crate) fn several_numbers(e: &Expr) -> bool {
    fn numbers(e: &Expr) -> usize {
        match e {
            Expr::Parens(a) => numbers(a),
            Expr::Apply { op: Op::Plus | Op::Minus, args } if args.len() == 2 => {
                args.iter().map(numbers).sum()
            }
            e => usize::from(with_number(e).is_some()),
        }
    }
    match e {
        Expr::Parens(a) => several_numbers(a),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => {
            numbers(e) > 1 && with_number(e).is_none() || args.iter().any(several_numbers)
        }
        _ => false,
    }
}

/// `e` as Mathcad's plain `→` shows it, if that is one of the recorded kinds.
pub fn tidy(e: &Expr) -> Option<Expr> {
    if crate::input::has_decimal(e) {
        return None;
    }
    let s = read(e)?;
    let (mut names, mut calls) = (vec![], 0);
    named(&s, &mut names, &mut calls);
    // Several functions may have an identity (`sin² + cos²`); a number is FriCAS's business.
    if names.is_empty() || calls > 1 {
        return None;
    }
    if !independent(&s) || joined_roots(&s) {
        return None;
    }
    let several = names.len() > 1;
    let inside = |s: &Sum| {
        s.iter().all(|(f, r)| {
            // Not recorded: other orders in several names, and numbers like 3/2 before a name.
            (s.len() == 1
                || !several
                || is_polynomial(s)
                || f.values().map(|k| k.abs()).sum::<i32>() <= 1
                || f.keys().any(|a| matches!(a, Atom::Sum(_))))
                && (f.is_empty() || r.1 == 1)
        })
    };
    fn every(s: &Sum, ok: &dyn Fn(&Sum) -> bool) -> bool {
        ok(s)
            && s.keys().flat_map(Factors::keys).all(|a| match a {
                Atom::Name(_) => true,
                Atom::Call(_, i) | Atom::Sum(i) => every(i, ok),
            })
    }
    if !every(&s, &inside) {
        return None;
    }
    show(&s)
}

/// A formula with decimals in the same way, still to be written down. `None` if it is a number, or has
/// functions that may belong together.
pub(crate) fn with_decimals(e: &Expr) -> Option<Sum> {
    let s = read(e)?;
    let (mut names, mut calls) = (vec![], 0);
    named(&s, &mut names, &mut calls);
    fn constants(s: &Sum) -> bool {
        s.keys().flat_map(Factors::keys).any(|a| match a {
            Atom::Name(_) => false,
            a if is_constant(a) => true,
            Atom::Call(_, i) | Atom::Sum(i) => constants(i),
        })
    }
    let roots = names.iter().any(|n| n.starts_with(ROOT));
    (!names.is_empty() && calls <= 1 && !constants(&s) && !roots).then_some(s)
}

/// Functions of whole numbers that have no simpler exact form (`sin(7) + sin(5)`, `2·ln(5)`): `None`
/// if `e` is anything else.
pub fn exact(e: &Expr) -> Option<Expr> {
    fn go(e: &Expr) -> Option<Sum> {
        Some(match e {
            Expr::Real(s) if s.contains('.') => return None,
            Expr::Real(_) => read(e)?,
            Expr::Parens(a) => go(a)?,
            // `sin(−5)` is `−sin(5)`.
            Expr::Call { func, args } if matches!(args.as_slice(), [Expr::Apply { op: Op::Neg | Op::Minus, args }] if args.len() == 1) =>
            {
                let Some(Expr::Apply { args: inner, .. }) = args.first() else { return None };
                let sign = match func.as_ref() {
                    Expr::Id { name, .. } if name.base == "cos" => 1,
                    Expr::Id { name, .. } if matches!(name.base.as_str(), "sin" | "tan") => -1,
                    _ => return None,
                };
                let positive = Expr::Call { func: func.clone(), args: inner.clone() };
                add(&Sum::new(), &go(&positive)?, sign)?
            }
            Expr::Call { func, args } => match (func.as_ref(), args.as_slice()) {
                (Expr::Id { name, .. }, [Expr::Real(n)])
                    if name.sub.is_none()
                        && matches!(name.base.as_str(), "sin" | "cos" | "tan" | "ln" | "exp") =>
                {
                    let n: i128 = n.parse().ok()?;
                    let least = if name.base == "ln" { 2 } else { 1 };
                    (n >= least).then(|| atom(Atom::Call(name.base.clone(), number((n, 1)))))?
                }
                _ => return None,
            },
            Expr::Apply { op, args } => match (op, args.as_slice()) {
                (Op::Plus, [a, b]) => add(&go(a)?, &go(b)?, 1)?,
                (Op::Minus, [a, b]) => add(&go(a)?, &go(b)?, -1)?,
                (Op::Minus | Op::Neg, [a]) => add(&Sum::new(), &go(a)?, -1)?,
                (Op::Div, [a, Expr::Real(d)]) => {
                    let a = go(a)?;
                    if a.len() != 1 {
                        return None;
                    }
                    div(&a, &number((d.parse().ok()?, 1)))?
                }
                (Op::Mult, [a, b]) => {
                    let (a, b) = (go(a)?, go(b)?);
                    // Functions of the same number may have an identity (`sin(5)·cos(5)`).
                    let numbers = |s: &Sum| -> Vec<Sum> {
                        let atoms = s.keys().flat_map(Factors::keys);
                        atoms
                            .filter_map(|a| {
                                if let Atom::Call(_, n) = a { Some(n.clone()) } else { None }
                            })
                            .collect()
                    };
                    let of_a = numbers(&a);
                    if a.len() > 1 && b.len() > 1 || numbers(&b).iter().any(|n| of_a.contains(n)) {
                        return None;
                    }
                    mul(&a, &b)?
                }
                _ => return None,
            },
            _ => return None,
        })
    }
    let s = go(e)?;
    if s.keys().all(Factors::is_empty) { None } else { show(&s) }
}

/// A polynomial with whole numbers multiplied out, as Mathcad shows determinants and the like:
/// `x² − 5·x − 2`, `a·d − b·c`.
pub fn expand(e: &Expr) -> Option<Expr> {
    let s = polynomial(e)?;
    // A number alone is the engine's business.
    if s.keys().all(Factors::is_empty) {
        return s.is_empty().then(|| integer(0));
    }
    show(&s)
}

/// `n/d` of polynomials with the first product of `d` positive and both in Mathcad's order.
pub fn fraction(n: &Expr, d: &Expr) -> Option<Expr> {
    let (mut n, mut d) = (polynomial(n)?, polynomial(d)?);
    if d.iter().min_by(|a, b| by_letters(a.0, b.0))?.1.0 < 0 {
        n = add(&Sum::new(), &n, -1)?;
        d = add(&Sum::new(), &d, -1)?;
    }
    // `−b/a` is written with the minus in front.
    let negative = n.len() == 1 && n.values().all(|r| r.0 < 0);
    if negative {
        n = add(&Sum::new(), &n, -1)?;
    }
    let f = Expr::apply(Op::Div, [show(&n)?, show(&d)?]);
    Some(if negative { Expr::apply(Op::Neg, [f]) } else { f })
}

pub(crate) fn polynomial(e: &Expr) -> Option<Sum> {
    polynomial_with(e, false)
}

/// A polynomial, if `fractions` also with numbers below a fraction line.
pub(crate) fn polynomial_with(e: &Expr, fractions: bool) -> Option<Sum> {
    let of = |e: &Expr| polynomial_with(e, fractions);
    let product = |a: &Sum, b: &Sum| {
        b.iter().try_fold(Sum::new(), |all, (f, r)| add(&all, &times(a, f, *r)?, 1))
    };
    Some(match e {
        Expr::Real(_) | Expr::Id { .. } => read(e)?,
        Expr::Call { .. } => constant(e)?,
        Expr::Parens(a) => of(a)?,
        Expr::Apply { op, args } => match (op, args.as_slice()) {
            (Op::Plus, [a, b]) => add(&of(a)?, &of(b)?, 1)?,
            (Op::Minus, [a, b]) => add(&of(a)?, &of(b)?, -1)?,
            (Op::Minus | Op::Neg, [a]) => add(&Sum::new(), &of(a)?, -1)?,
            (Op::Mult | Op::Scale, [a, b]) => product(&of(a)?, &of(b)?)?,
            (Op::Div, [a, b]) if fractions => {
                let r = with_number(b).filter(|r| r.0 != 0)?;
                times(&of(a)?, &Factors::new(), rat(r.1, r.0)?)?
            }
            (Op::Pow, [a, Expr::Real(k)]) => {
                let a = of(a)?;
                let k = k.parse::<u32>().ok().filter(|k| (1..=20).contains(k))?;
                (1..k).try_fold(a.clone(), |all, _| product(&all, &a))?
            }
            _ => return None,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Expr {
        Expr::real(s)
    }
    fn op(o: Op, a: Expr, b: Expr) -> Expr {
        Expr::apply(o, [a, b])
    }
    fn x() -> Expr {
        Expr::id("x")
    }
    fn plus(a: Expr, b: Expr) -> Expr {
        op(Op::Plus, a, b)
    }
    fn in_brackets(e: Expr) -> Expr {
        Expr::Parens(Box::new(e))
    }
    fn shown(e: &Expr) -> String {
        tidy(e).map_or("-".into(), |e| e.to_string())
    }

    // plain-sym4.txt, plain-sym5.txt, symmatrix*.txt
    #[test]
    fn several_names_in_the_order_recorded() {
        let id = |v: &str| Expr::id(v);
        let mul = |a, b| op(Op::Mult, a, b);
        let minus = |a, b| op(Op::Minus, a, b);
        let det = minus(mul(id("a"), id("d")), mul(id("b"), id("c")));
        assert_eq!(shown(&det), "a*d - b*c");
        assert_eq!(shown(&mul(in_brackets(det), x())), "x*(a*d - b*c)");
        assert_eq!(shown(&minus(n("1"), mul(id("a"), id("b")))), "-(a*b) + 1");
        assert_eq!(shown(&plus(plus(mul(x(), id("y")), x()), id("y"))), "(x + 1)*y + x");
        // Determinants come multiplied out.
        let f = |k: &str| in_brackets(minus(n(k), x()));
        let e = minus(mul(f("1"), f("4")), n("6"));
        assert_eq!(expand(&e).unwrap().to_string(), "x^2 - 5*x - 2");
        // The first product below the line has a plus.
        let below = minus(mul(id("b"), id("c")), mul(id("a"), id("d")));
        assert_eq!(fraction(&id("c"), &below).unwrap().to_string(), "-(c/(a*d - b*c))");
    }

    // exact-functions.txt
    #[test]
    fn functions_of_numbers_stay() {
        let f = |name: &str, v: &str| Expr::call(Expr::id(name), [n(v)]);
        let shown = |e: &Expr| exact(e).map_or("-".into(), |e| e.to_string());
        assert_eq!(shown(&f("sin", "5")), "sin(5)");
        assert_eq!(shown(&plus(f("sin", "5"), f("sin", "7"))), "sin(7) + sin(5)");
        assert_eq!(shown(&f("exp", "2")), "e^2");
        assert_eq!(shown(&f("sin", "0")), "-");
        assert_eq!(shown(&op(Op::Mult, f("sin", "5"), f("cos", "5"))), "-");
        assert_eq!(shown(&n("5")), "-");
    }

    #[test]
    fn as_recorded_from_mathcad() {
        let p = |k: &str| in_brackets(plus(x(), n(k)));
        assert_eq!(shown(&op(Op::Pow, p("1"), n("2"))), "(x + 1)^2");
        assert_eq!(shown(&op(Op::Mult, p("2"), p("1"))), "(x + 1)*(x + 2)");
        assert_eq!(shown(&op(Op::Mult, p("1"), x())), "x*(x + 1)");
        assert_eq!(shown(&op(Op::Mult, n("2"), p("1"))), "2*x + 2");
        assert_eq!(shown(&plus(plus(x(), Expr::id("a")), x())), "2*x + a");
        assert_eq!(shown(&plus(x(), op(Op::Div, n("1"), n("2")))), "1/2 + x");
        assert_eq!(shown(&op(Op::Div, plus(op(Op::Pow, x(), n("2")), x()), x())), "x + 1");
        let sin = Expr::call(Expr::id("sin"), [x()]);
        assert_eq!(shown(&plus(n("1"), sin.clone())), "sin(x) + 1");
        // ((3 + z)² − 9)/z is not multiplied out.
        let z = Expr::id("z");
        let q = op(Op::Pow, in_brackets(plus(n("3"), z.clone())), n("2"));
        let e = op(Op::Div, in_brackets(op(Op::Minus, q, n("9"))), z);
        assert_eq!(shown(&e), "((z + 3)^2 - 9)/z");
        // Left to FriCAS: identities, common factors, numbers.
        let cos = Expr::call(Expr::id("cos"), [x()]);
        let sq = |e| op(Op::Pow, e, n("2"));
        assert_eq!(shown(&plus(sq(sin), sq(cos))), "-");
        assert_eq!(shown(&op(Op::Div, p("1"), p("2"))), "-");
        assert_eq!(shown(&plus(n("1"), n("2"))), "-");
    }
}
