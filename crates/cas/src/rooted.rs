//! Derivatives with roots in them as Mathcad writes them (recordings, roots.txt): `∛x/(3·x)`,
//! `1/(2·√x)`, `(2·x + 1)^(−1/2)`, `−1/(2·x^(3/2))`. The result falls apart by the roots in it, each with a
//! fraction without roots. A square root goes below the line where that shortens the fraction, others
//! stay where the formula had them.

use crate::plain::{
    self, Atom, Factors, Sum, mul, name, polynomial, polynomial_with, show, show_product,
};
use crate::simplest::{
    Hidden, LAST, gcd, has_name, is_one, is_sum, joined_terms, keep, paren, put_back, strip,
    whole_numbers,
};
use crate::{Fricas, Names, Task, frac, input, is_unknown_call};
use hypatia_model::{Expr, Ident, Op};
use std::collections::BTreeMap;

/// Names that stand for a root start with it; it sorts behind all others.
const MARK: char = '\u{f8f5}';

struct Root {
    /// `None` for a square root.
    index: Option<Expr>,
    /// Under it, with names for the roots inside.
    inside: Expr,
}

/// A number under a square root that comes out of it: `√(4·x + 2)` is `√2·√(2·x + 1)`. As `n/d`.
fn content(e: &Expr) -> Option<((i128, i128), Expr)> {
    let s = polynomial_with(e, true)?;
    let one = Sum::from([(Factors::new(), (1, 1))]);
    let (top, below) = whole_numbers(&s, &one)?;
    let below = below.get(&Factors::new())?.0;
    let common = top.values().fold(0, |g, r| gcd(g, r.0));
    let rest = plain::times(&top, &Factors::new(), plain::rat(1, common)?)?;
    Some(((common, below), show(&rest)?))
}

/// `e` with a name for each root of names; square ones only with `squares`.
fn hide(e: &Expr, squares: bool, roots: &mut Vec<Root>) -> Expr {
    let two = |n: &Expr| *n == Expr::Placeholder || *n == Expr::real("2");
    let (index, inside) = match e {
        Expr::Apply { op: Op::Sqrt, args } if squares && has_name(&args[0]) => (None, &args[0]),
        Expr::Apply { op: Op::NthRoot, args }
            if args.len() == 2 && has_name(&args[1]) && (squares || !two(&args[0])) =>
        {
            (Some(&args[0]).filter(|n| !two(n)), &args[1])
        }
        Expr::Apply { op, args } => {
            return Expr::apply(
                *op,
                args.iter().map(|a| hide(a, squares, roots)).collect::<Vec<_>>(),
            );
        }
        Expr::Call { func, args } => {
            let args = args.iter().map(|a| hide(a, squares, roots)).collect();
            return Expr::Call { func: func.clone(), args };
        }
        Expr::Parens(a) => return paren(hide(a, squares, roots)),
        e => return e.clone(),
    };
    let mut inside = strip(&hide(inside, squares, roots)).clone();
    let mut front = None;
    if index.is_none()
        && let Some(((n, d), rest)) = content(&inside)
    {
        inside = rest;
        if (n, d) != (1, 1) {
            let root = Expr::apply(Op::Sqrt, [Expr::real((n * d).to_string())]);
            front = Some(Expr::apply(Op::Div, [root, Expr::real(d.to_string())]));
        }
    }
    // `∛(x/2)` is `2^(2/3)·∛x/2`.
    if let Some(Expr::Real(n)) = index
        && let Some(n) = n.parse::<u32>().ok().filter(|n| *n > 2)
        && let Some(((c, d), rest)) = content(&inside)
        && d != 1
    {
        let whole = polynomial(&rest).and_then(|s| plain::times(&s, &Factors::new(), (c, 1)));
        if let Some(whole) = whole.and_then(|s| show(&s)) {
            let real = |n: u32| Expr::real(n.to_string());
            let k = paren(Expr::apply(Op::Div, [real(n - 1), real(n)]));
            let below = || Expr::real(d.to_string());
            inside = whole;
            front = Some(Expr::apply(Op::Div, [Expr::apply(Op::Pow, [below(), k]), below()]));
        }
    }
    let same = |r: &Root| r.index.as_ref() == index && r.inside == inside;
    let at = roots.iter().position(same).unwrap_or_else(|| {
        roots.push(Root { index: index.cloned(), inside });
        roots.len() - 1
    });
    let root = Expr::id(letter(at));
    match front {
        Some(f) => paren(Expr::apply(Op::Mult, [f, root])),
        None => root,
    }
}

fn letter(i: usize) -> String {
    format!("{MARK}{i}")
}

/// Whether there is a derivative of something with a root of its variable in `e`, and nothing that is
/// not covered here.
fn asked_for(e: &Expr) -> bool {
    fn root_of(e: &Expr, v: &Ident) -> bool {
        match e {
            Expr::Apply { op: Op::Sqrt | Op::NthRoot, args } => {
                args.last().is_some_and(|a| crate::system::mentions(a, v))
            }
            Expr::Apply { args, .. } | Expr::Call { args, .. } => {
                args.iter().any(|a| root_of(a, v))
            }
            Expr::Parens(a) => root_of(a, v),
            _ => false,
        }
    }
    fn found(e: &Expr) -> bool {
        match e {
            Expr::Apply { op: Op::Derivative | Op::PartDerivative, args } => {
                matches!(args.as_slice(), [Expr::Id { name, .. }, _, body] if root_of(body, name))
            }
            Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(found),
            Expr::Parens(a) => found(a),
            _ => false,
        }
    }
    found(e) && covered(e) && !input::has_decimal(e) && !frac::calls(e, "abs")
}

/// Made of what is worked with here.
fn covered(e: &Expr) -> bool {
    match e {
        Expr::Apply { op, args } => {
            let plain = matches!(
                op,
                Op::Plus
                    | Op::Minus
                    | Op::Neg
                    | Op::Mult
                    | Op::Scale
                    | Op::Div
                    | Op::Pow
                    | Op::Sqrt
                    | Op::NthRoot
            );
            match op {
                Op::Derivative | Op::PartDerivative => {
                    !input::has_template(&args[2]) && covered(&args[2])
                }
                _ => plain && args.iter().all(covered),
            }
        }
        Expr::Call { args, .. } => !is_unknown_call(e) && args.iter().all(covered),
        Expr::Parens(a) => covered(a),
        Expr::Real(s) => hypatia_model::imag_literal(s).is_none(),
        Expr::Id { .. } | Expr::Placeholder => true,
        _ => false,
    }
}

/// Whether there is a root of names in `e` that is no square root.
pub(crate) fn has_higher(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::NthRoot, args }
            if args.len() == 2
                && has_name(&args[1])
                && args[0] != Expr::Placeholder
                && args[0] != Expr::real("2") =>
        {
            true
        }
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(has_higher),
        Expr::Parens(a) => has_higher(a),
        _ => false,
    }
}

fn is_mark(a: &Atom) -> Option<usize> {
    match a {
        Atom::Name(n) => n.trim_start_matches(['\u{3}', '\u{4}']).strip_prefix(MARK)?.parse().ok(),
        _ => None,
    }
}

/// The roots of a product with their exponents, and the rest.
fn split(f: &Factors) -> (BTreeMap<usize, i32>, Factors) {
    let (mut roots, mut rest) = (BTreeMap::new(), Factors::new());
    for (a, k) in f {
        match is_mark(a) {
            Some(i) => {
                roots.insert(i, *k);
            }
            None => {
                rest.insert(a.clone(), *k);
            }
        }
    }
    (roots, rest)
}

fn mentions_root(e: &Expr) -> bool {
    match e {
        Expr::Id { name, .. } => name.base.starts_with(MARK),
        Expr::Parens(a) => mentions_root(a),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(mentions_root),
        _ => false,
    }
}

fn product(factors: Vec<Expr>) -> Expr {
    let alone = factors.len() == 1;
    let one = |e: Expr| if is_sum(&e) && !alone { paren(e) } else { e };
    let all = factors.into_iter().map(one).reduce(|a, b| Expr::apply(Op::Mult, [a, b]));
    all.unwrap_or_else(|| Expr::real("1"))
}

fn function(name: &str) -> Expr {
    Expr::Id {
        name: Ident::new(name),
        label: Some(hypatia_model::Label::Function),
        contextual: true,
    }
}

/// `x`, if `s` is a letter for `sin(x)`.
fn sine_of(s: &Sum, seen: &Hidden) -> Option<Vec<Expr>> {
    let Atom::Name(letter) = only_letter(s)? else { return None };
    match seen.iter().find(|(n, _)| letter.ends_with(n.as_str()))? {
        (_, Expr::Call { func, args }) if is_function(func, "sin") => Some(args.clone()),
        _ => None,
    }
}

fn is_function(e: &Expr, word: &str) -> bool {
    matches!(e, Expr::Id { name, .. } if name.base == word && name.sub.is_none())
}

/// `x^(3/2)`
fn half_power(x: &Atom, k: i32) -> Option<Expr> {
    let Atom::Name(n) = x else { return None };
    let k = Expr::apply(Op::Div, [Expr::real((2 * k + 1).to_string()), Expr::real("2")]);
    Some(Expr::apply(Op::Pow, [name(n), k]))
}

/// The only letter `s` is made of.
fn only_letter(s: &Sum) -> Option<Atom> {
    let (f, r) = s.iter().next().filter(|_| s.len() == 1)?;
    let (a, k) = f.iter().next().filter(|_| f.len() == 1)?;
    (*r == (1, 1) && *k == 1 && matches!(a, Atom::Name(_))).then(|| a.clone())
}

/// One of the parts of the result: a fraction without roots, and the roots next to it.
struct Part {
    above: Sum,
    below: Sum,
    /// Above the line, or below it (`true`).
    roots: Vec<(usize, bool)>,
}

impl Fricas {
    /// Before a plain `→` a root of a higher order stays one piece: `(∛x)²`, `sin(∛x)`.
    pub(crate) fn with_roots_as_letters(
        &mut self,
        expr: &Expr,
        task: &Task,
    ) -> Result<Option<Expr>, String> {
        let mut roots = vec![];
        if !covered(expr) {
            return Ok(None);
        }
        let hidden = hide(expr, false, &mut roots);
        if roots.is_empty() {
            return Ok(None);
        }
        let shown = self.evaluate(&hidden, task)?;
        let mut back = vec![];
        for r in &roots {
            let under = self.evaluate(&r.inside, &Task::Simplify)?;
            let under = strip(&roots_back(under, &back)).clone();
            let n = r.index.clone().unwrap_or(Expr::Placeholder);
            back.push(Expr::apply(Op::NthRoot, [n, under]));
        }
        Ok(Some(powers_inside(roots_back(behind_square_roots(shown), &back))))
    }

    /// The result of the derivatives in `expr`, if there is one with a root and it has a form that is
    /// covered here.
    pub(crate) fn derivatives_of_roots(&mut self, expr: &Expr) -> Result<Option<Expr>, String> {
        if !asked_for(expr) {
            return Ok(None);
        }
        let mut roots = vec![];
        let hidden = hide(expr, true, &mut roots);
        let mut inside = vec![];
        let mut seen = Hidden::new();
        for r in &roots {
            let Some(e) = self.letters(&r.inside, false, &mut seen)? else { return Ok(None) };
            let Some(s) = polynomial_with(&e, true) else { return Ok(None) };
            if let Some(sine) = sine_of(&s, &seen) {
                let cot = Expr::call(function("cot"), sine);
                keep(&mut seen, LAST, cot);
            }
            inside.push(s);
        }
        let Some(worked) = self.with_derivatives(&hidden, &roots)? else { return Ok(None) };
        let mut names = Names::default();
        let text = names.translate(&worked)?;
        let got = self.ask(&text, &names)?;
        let Some(body) = self.letters(&got, false, &mut seen)? else { return Ok(None) };
        let Some((n, d)) = self.over(&body)? else { return Ok(None) };
        let (Some(n), Some(d)) = (lowered(&n, &roots, &inside), lowered(&d, &roots, &inside))
        else {
            return Ok(None);
        };
        // The same roots in all of the denominator.
        let mut common = d.keys().map(|f| split(f).0);
        let first = common.next().unwrap_or_default();
        if common.any(|r| r != first) {
            return Ok(None);
        }
        let mut d: Sum = d.iter().map(|(f, r)| (split(f).1, *r)).collect();
        let mut groups: BTreeMap<Vec<(usize, i32)>, Sum> = BTreeMap::new();
        for (f, r) in &n {
            let (mut own, rest) = split(f);
            for (i, k) in &first {
                *own.entry(*i).or_default() -= k;
            }
            own.retain(|_, k| *k != 0);
            groups.entry(own.into_iter().collect()).or_default().insert(rest, *r);
        }
        let square = |i: usize| roots[i].index.is_none();
        // `1/√u` is `√u/u`.
        for i in first.keys().filter(|i| square(**i)) {
            let Some(more) = mul(&d, &inside[*i]) else { return Ok(None) };
            d = more;
        }
        let mut parts = vec![];
        for (own, n) in groups {
            let mut list = vec![];
            for (i, k) in own {
                if square(i) && first.contains_key(&i) {
                    // Above it was `√u⁰`, which is `u/u`, or `√u`, which is `√u·√u/u`.
                    if k == 0 {
                        return Ok(None);
                    }
                    list.push((i, false));
                } else if k.abs() == 1 {
                    list.push((i, k < 0));
                } else {
                    return Ok(None);
                }
            }
            let Some(part) = self.part(n, &d, list, &roots, &inside)? else { return Ok(None) };
            parts.push(part);
        }
        // Other roots first, then square ones, then what has none.
        parts.sort_by_key(|p| {
            p.roots.iter().map(|(i, _)| usize::from(square(*i))).min().unwrap_or(2)
        });
        let several = parts.len() > 1;
        let mut items = vec![];
        for p in &parts {
            let Some(one) = p.shown(&square, &inside, &seen, several) else { return Ok(None) };
            items.extend(one);
        }
        let shown = put_back(joined_terms(items), &seen, false);
        let mut back = vec![];
        for (i, r) in roots.iter().enumerate() {
            let under = show(&inside[i]).unwrap_or_else(|| r.inside.clone());
            let under = put_back(under, &seen, false);
            // Roots inside were seen before.
            let under = strip(&roots_back(under, &back)).clone();
            back.push(match &r.index {
                None => Expr::apply(Op::Sqrt, [under]),
                Some(n) => Expr::apply(Op::NthRoot, [n.clone(), under]),
            });
        }
        Ok(Some(roots_back(shown, &back)))
    }

    /// `e` with its derivatives worked out; the roots stay letters.
    fn with_derivatives(&mut self, e: &Expr, roots: &[Root]) -> Result<Option<Expr>, String> {
        let Expr::Apply { op, args } = e else {
            return Ok(match e {
                Expr::Parens(a) => self.with_derivatives(a, roots)?.map(paren),
                e => Some(e.clone()),
            });
        };
        if !matches!(op, Op::Derivative | Op::PartDerivative) {
            let mut new = vec![];
            for a in args {
                let Some(a) = self.with_derivatives(a, roots)? else { return Ok(None) };
                new.push(a);
            }
            return Ok(Some(Expr::apply(*op, new)));
        }
        let (Expr::Id { name: v, .. }, order) = (&args[0], &args[1]) else { return Ok(None) };
        let order = match order {
            Expr::Placeholder => 1,
            Expr::Real(s) => match s.parse::<u32>() {
                Ok(n @ 1..=8) => n,
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        // `R′` of `R = ⁿ√u` is `R·u′/(n·u)`.
        let mut own: Vec<Expr> = vec![];
        for r in roots {
            let inner = self.along(&r.inside, v, &own)?;
            let n = r.index.clone().unwrap_or_else(|| Expr::real("2"));
            let below = Expr::apply(Op::Mult, [paren(n), paren(r.inside.clone())]);
            own.push(paren(Expr::apply(Op::Div, [inner, below])));
        }
        let mut body = args[2].clone();
        for _ in 0..order {
            body = self.along(&body, v, &own)?;
        }
        Ok(Some(paren(body)))
    }

    /// The derivative of `e` by `v`, where the root `i` has `own[i]` times itself.
    fn along(&mut self, e: &Expr, v: &Ident, own: &[Expr]) -> Result<Expr, String> {
        let mut names = Names::default();
        let v = names.name(v);
        let body = names.translate(e)?;
        let mut text = format!("D({body}::Expression(Integer), {v})");
        for (i, by) in own.iter().enumerate() {
            let r = names.name(&Ident::new(letter(i)));
            let by = names.translate(by)?;
            text.push_str(&format!(" + D({body}::Expression(Integer), {r})*{r}*{by}"));
        }
        self.ask(&text, &names)
    }

    /// Numerator and denominator of `body`, in whole numbers.
    fn over(&mut self, body: &Expr) -> Result<Option<(Sum, Sum)>, String> {
        let mut names = Names::default();
        let f = format!("(({})::Expression(Integer))", names.translate(body)?);
        let text = format!("[numer{f}::Expression(Integer), denom{f}::Expression(Integer)]");
        let Expr::Sequence(parts) = self.ask(&text, &names)? else { return Ok(None) };
        let [n, d] = parts.as_slice() else { return Ok(None) };
        let (Some(n), Some(d)) = (polynomial(n), polynomial(d)) else { return Ok(None) };
        Ok(whole_numbers(&n, &d))
    }

    fn shortened(&mut self, n: &Sum, d: &Sum) -> Result<Option<(Sum, Sum)>, String> {
        let (Some(n), Some(d)) = (show(n), show(d)) else { return Ok(None) };
        self.over(&Expr::apply(Op::Div, [n, d]))
    }

    fn part(
        &mut self,
        n: Sum,
        d: &Sum,
        list: Vec<(usize, bool)>,
        roots: &[Root],
        inside: &[Sum],
    ) -> Result<Option<Part>, String> {
        let Some((mut above, mut below)) = self.shortened(&n, d)? else { return Ok(None) };
        let mut out = vec![];
        for (i, under) in list {
            if roots[i].index.is_some() || under {
                out.push((i, under));
                continue;
            }
            // `√u/(2·u)` is `1/(2·√u)`.
            let Some(more) = mul(&above, &inside[i]) else { return Ok(None) };
            let Some((n, d)) = self.shortened(&more, &below)? else { return Ok(None) };
            let shorter = degree(&d) < degree(&below);
            if shorter {
                (above, below) = (n, d);
            }
            out.push((i, shorter));
        }
        Ok(Some(Part { above, below, roots: out }))
    }
}

fn degree(s: &Sum) -> i32 {
    s.keys().map(|f| f.values().sum()).max().unwrap_or(0)
}

/// `e` with the roots for their letters.
fn roots_back(e: Expr, back: &[Expr]) -> Expr {
    let all = |v: Vec<Expr>| v.into_iter().map(|a| roots_back(a, back)).collect::<Vec<_>>();
    match e {
        Expr::Id { ref name, .. } => {
            let i = name.base.strip_prefix(MARK).and_then(|i| i.parse::<usize>().ok());
            i.and_then(|i| back.get(i)).cloned().unwrap_or(e)
        }
        Expr::Parens(a) => paren(roots_back(*a, back)),
        Expr::Apply { op, args } => Expr::Apply { op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func, args: all(args) },
        e => e,
    }
}

/// `√x·∛x`, `2^(2/3)·∛x`.
fn behind_square_roots(e: Expr) -> Expr {
    match e {
        Expr::Apply { op, args } => {
            let mut args: Vec<Expr> = args.into_iter().map(behind_square_roots).collect();
            let front = |e: &Expr| match e {
                Expr::Apply { op: Op::Sqrt, .. } => true,
                Expr::Apply { op: Op::Pow, args } => matches!(args[0], Expr::Real(_)),
                _ => false,
            };
            if op == Op::Mult && matches!(args[0], Expr::Id { .. }) && front(&args[1]) {
                let marked = mentions_root(&args[0]);
                if marked {
                    args.swap(0, 1);
                }
            }
            Expr::Apply { op, args }
        }
        Expr::Parens(a) => paren(behind_square_roots(*a)),
        e => e,
    }
}

/// `∛(x³)` is `x` for `simplify`.
pub(crate) fn taken(e: &Expr) -> Expr {
    let own = |e: &Expr| -> Option<Expr> {
        let Expr::Apply { op, args } = e else { return None };
        let [a, b] = args.as_slice() else { return None };
        let (n, power, inner) = match op {
            Op::NthRoot => (a, strip(b), Op::Pow),
            Op::Pow => (b, strip(a), Op::NthRoot),
            _ => return None,
        };
        let Expr::Apply { op, args } = power else { return None };
        let (base, k) =
            if inner == Op::Pow { (&args[0], &args[1]) } else { (args.get(1)?, &args[0]) };
        (*op == inner && k == n && matches!(n, Expr::Real(_))).then(|| base.clone())
    };
    match e {
        e if own(e).is_some() => own(e).map(|e| taken(&e)).unwrap_or(Expr::Placeholder),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: args.iter().map(taken).collect() },
        Expr::Call { func, args } => {
            Expr::Call { func: func.clone(), args: args.iter().map(taken).collect() }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(taken(a))),
        e => e.clone(),
    }
}

/// `(∛x)³` is `∛(x³)`.
fn powers_inside(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Pow, args } => match (strip(&args[0]), &args[1]) {
            (Expr::Apply { op: Op::NthRoot, args: root }, k) if *k == root[0] => {
                let base = match &root[1] {
                    a @ (Expr::Id { .. } | Expr::Call { .. }) => a.clone(),
                    a => paren(a.clone()),
                };
                let power = Expr::apply(Op::Pow, [base, k.clone()]);
                Expr::apply(Op::NthRoot, [root[0].clone(), power])
            }
            _ => Expr::Apply { op: Op::Pow, args: args.into_iter().map(powers_inside).collect() },
        },
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(powers_inside).collect() }
        }
        Expr::Call { func, args } => {
            Expr::Call { func, args: args.into_iter().map(powers_inside).collect() }
        }
        Expr::Parens(a) => paren(powers_inside(*a)),
        e => e,
    }
}

/// `s` with `√u²` as `u`.
fn lowered(s: &Sum, roots: &[Root], inside: &[Sum]) -> Option<Sum> {
    let mut out = Sum::new();
    for (f, r) in s {
        let mut one = Sum::from([(split(f).1, *r)]);
        for (i, k) in split(f).0 {
            let n = match &roots[i].index {
                None => 2,
                Some(Expr::Real(n)) => n.parse::<i32>().ok().filter(|n| *n > 0)?,
                // `ⁿ√u` only once.
                Some(_) => i32::MAX,
            };
            for _ in 0..k / n {
                one = mul(&one, &inside[i])?;
            }
            if k % n != 0 {
                let root =
                    Factors::from([(Atom::Name(plain::sortable(&Ident::new(letter(i)))), k % n)]);
                one = plain::times(&one, &root, (1, 1))?;
            }
        }
        out = plain::add(&out, &one, 1)?;
    }
    Some(out)
}

impl Part {
    /// The summands of it, each with whether it is taken off.
    fn shown(
        &self,
        square: &dyn Fn(usize) -> bool,
        inside: &[Sum],
        seen: &Hidden,
        several: bool,
    ) -> Option<Vec<(bool, Expr)>> {
        if self.roots.is_empty() && is_one(&self.below) {
            return self
                .above
                .iter()
                .rev()
                .map(|(f, r)| Some((r.0 < 0, show_product(f, (r.0.abs(), r.1))?)))
                .collect();
        }
        let minus = self.above.len() == 1 && self.above.values().all(|r| r.0 < 0);
        let sign = if minus { -1 } else { 1 };
        let mut n = plain::times(&self.above, &Factors::new(), (sign, 1))?;
        let mut d = self.below.clone();
        let mut roots = self.roots.clone();
        // `cot(x)·∛sin(x)/3`
        for (i, _) in roots.iter().filter(|(i, under)| !under && !square(*i)) {
            let Some(args) = sine_of(&inside[*i], seen) else { continue };
            let of = |word: &str| {
                let found = seen.iter().find(|(_, e)| {
                    matches!(e, Expr::Call { func, args: a } if is_function(func, word) && *a == args)
                });
                found.map(|(n, _)| Atom::Name(plain::sortable(&Ident::new(n.clone()))))
            };
            let (Some(sine), Some(cosine), Some(cot)) = (of("sin"), of("cos"), of("cot")) else {
                continue;
            };
            let has = |s: &Sum, a: &Atom| s.keys().all(|f| f.contains_key(a));
            if has(&n, &cosine) && has(&d, &sine) {
                n = plain::times(&n, &Factors::from([(cosine, -1), (cot, 1)]), (1, 1))?;
                d = plain::times(&d, &Factors::from([(sine, -1)]), (1, 1))?;
            }
        }
        let root = |i: usize| Expr::id(letter(i));
        if let ([(i, true)], true, true) = (roots.as_slice(), is_one(&n), is_one(&d))
            && square(*i)
            && (several || !minus)
        {
            let base = if only_letter(&inside[*i]).is_some() {
                show(&inside[*i])?
            } else {
                paren(show(&inside[*i])?)
            };
            let half = Expr::apply(Op::Div, [Expr::real("1"), Expr::real("2")]);
            let power = Expr::apply(Op::Pow, [base, Expr::apply(Op::Neg, [half])]);
            return Some(vec![(minus, power)]);
        }
        // `x·√x` is `x^(3/2)`.
        let mut bottom = None;
        let mut top_power = None;
        for at in (0..roots.len()).rev() {
            let (i, under) = roots[at];
            let Some(x) = only_letter(&inside[i]).filter(|_| square(i)) else { continue };
            let side = if under { &mut d } else { &mut n };
            let all = side.keys().all(|f| f.contains_key(&x));
            if !all || !under && side.len() > 1 {
                continue;
            }
            let mut terms: Vec<_> = side.iter().collect();
            terms.sort_by_key(|(f, _)| -f.get(&x).copied().unwrap_or(0));
            let mut shown = vec![];
            for (f, r) in terms {
                let mut f = f.clone();
                let power = half_power(&x, f.remove(&x)?)?;
                shown.push((f, *r, power));
            }
            if under {
                if bottom.is_some() {
                    continue;
                }
                let one = |(f, r, p): (Factors, (i128, i128), Expr)| -> Option<Expr> {
                    let front = (!(f.is_empty() && r == (1, 1))).then(|| show_product(&f, r));
                    Some(match front {
                        Some(front) => product(vec![front?, p]),
                        None => p,
                    })
                };
                let mut sum: Option<Expr> = None;
                for t in shown.into_iter().rev() {
                    let t = one(t)?;
                    sum = Some(match sum {
                        Some(s) => Expr::apply(Op::Plus, [t, s]),
                        None => t,
                    });
                }
                bottom = sum;
            } else {
                let (f, r, p) = shown.remove(0);
                n = Sum::from([(f, r)]);
                top_power = Some(p);
            }
            roots.remove(at);
        }
        let number = n.keys().all(Factors::is_empty);
        let mut top = vec![];
        let mut last = vec![];
        if n.len() == 1 {
            // `∛x·cos(∛x)`: functions of the root behind it.
            let (f, r) = n.iter().next()?;
            let (mut front, mut behind) = (f.clone(), Factors::new());
            for (a, k) in f {
                let Atom::Name(name) = a else { continue };
                let name = name.trim_start_matches(['\u{3}', '\u{4}']);
                if seen.iter().any(|(s, e)| s == name && mentions_root(e)) {
                    front.remove(a);
                    behind.insert(a.clone(), *k);
                }
            }
            if !(front.is_empty() && *r == (1, 1)) {
                top.push(show_product(&front, *r)?);
            }
            if !behind.is_empty() {
                last.push(show_product(&behind, (1, 1))?);
            }
        } else {
            // `(3·x + 1)·e^x`
            let mut common = n.keys().next()?.clone();
            common.retain(|a, _| {
                matches!(a, Atom::Name(m) if seen.iter().any(|(s, _)| m.ends_with(s.as_str())))
            });
            for f in n.keys() {
                common.retain(|a, k| f.get(a) == Some(k));
            }
            let less: Factors = common.iter().map(|(a, k)| (a.clone(), -k)).collect();
            top.push(show(&plain::times(&n, &less, (1, 1))?)?);
            if !common.is_empty() {
                top.push(show_product(&common, (1, 1))?);
            }
        }
        top.extend(top_power);
        top.extend(roots.iter().filter(|(_, under)| !under).map(|(i, _)| root(*i)));
        top.extend(last);
        let alone = number && roots.iter().all(|(_, under)| *under) && top.len() < 2;
        let mut low = vec![];
        match bottom {
            Some(b) => low.push(b),
            None if !is_one(&d) => low.push(show(&d)?),
            None => {}
        }
        low.extend(roots.iter().filter(|(_, under)| *under).map(|(i, _)| root(*i)));
        let top = product(top);
        if low.is_empty() {
            return Some(vec![(minus, top)]);
        }
        let low = product(low);
        // `(−a)/(2·√x)`, but `−(1/(2·√x))`.
        Some(vec![if minus && !alone {
            (false, Expr::apply(Op::Div, [plain::negated(top), low]))
        } else {
            (minus, Expr::apply(Op::Div, [top, low]))
        }])
    }
}
