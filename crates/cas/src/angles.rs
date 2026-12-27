//! `expand` for functions of several angles: `sin(2·x)` is `2·cos(x)·sin(x)`, `cos(x + 1)` is
//! `−(sin(1)·sin(x)) + cos(1)·cos(x)`; also `sinh`, `tan`, `ln(2·x)` and powers of `e`
//! (recordings, set 29).

use crate::field::{self, BRACKET, Frac, Kernel, Mono, Poly, is, minus, paren};
use crate::plain::{self, Rat, rat};
use crate::rows::{self, Row, Writer};
use hypatia_model::{Expr, Op};

/// More angles than this stay as they are.
const MOST: i128 = 40;
/// Products a result may have.
const LONGEST: usize = 400;

fn one() -> Frac {
    Frac::int(1)
}

/// The products of `f`, the first one first, each over what is left of the denominator.
fn split(f: &Frac) -> Option<Vec<Frac>> {
    let mut all: Vec<(&Mono, &Rat)> = f.n.iter().collect();
    all.sort_by(|a, b| field::first(b.0, a.0));
    all.into_iter().map(|(m, r)| Frac::new(Poly::from([(m.clone(), *r)]), f.d.clone())).collect()
}

/// `f` as a row, a sum below the line in brackets.
pub(crate) fn row(f: &Frac) -> Option<Row> {
    if let Some(r) = field::as_number(&f.d) {
        return field::scale(&f.n, field::turned(r)?);
    }
    let below = if f.d.len() == 1 {
        let (m, r) = f.d.iter().next()?;
        Row::from([(m.iter().map(|(k, e)| (k.clone(), -e)).collect(), field::turned(*r)?)])
    } else {
        let d = Frac::new(f.d.clone(), field::number((1, 1)))?;
        Row::from([(Mono::from([(Kernel::Fun(BRACKET, vec![d]), -1)]), (1, 1))])
    };
    field::mul(&f.n, &below)
}

/// A function that is not taken apart: only the sign of its argument is looked at.
fn whole(f: &'static str, a: &Frac) -> Option<Frac> {
    let odd = matches!(f, "sin" | "tan" | "cot" | "sinh" | "tanh" | "asin" | "atan" | "asinh");
    let even = matches!(f, "cos" | "cosh" | "absval");
    if a.is_zero() {
        return match f {
            _ if odd && f != "cot" => Some(Frac::int(0)),
            "cos" | "cosh" => Some(one()),
            _ => None,
        };
    }
    // `acos(1 − x)` is `π − acos(x − 1)`.
    if f == "acos" && field::leading(&a.n)?.1.0 < 0 {
        let pi = Frac {
            n: Row::from([(Mono::from([(Kernel::Name("π".into()), 1)]), (1, 1))]),
            d: field::number((1, 1)),
        };
        return pi.sub(&Frac::call(f, vec![a.neg()]));
    }
    let turn = (odd || even) && field::leading(&a.n)?.1.0 < 0;
    let e = Frac::call(f, vec![if turn { a.neg() } else { a.clone() }]);
    Some(if turn && odd { e.neg() } else { e })
}

/// The parts of an angle: how often which one.
struct Angle {
    parts: Vec<(i128, Frac)>,
    /// `π·r` beside them, `r` between 0 and 2.
    turn: Option<Rat>,
}

fn angle(a: &Frac) -> Option<Angle> {
    let pi = Mono::from([(Kernel::Name("π".into()), 1)]);
    let below = field::as_number(&a.d);
    let mut rest = a.clone();
    let mut turn = None;
    if let (Some(d), Some(r)) = (below, a.n.get(&pi)) {
        let r = field::by(*r, field::turned(d)?)?;
        rest.n.remove(&pi);
        rest = Frac::new(rest.n, rest.d)?;
        turn = Some(rat(r.0.rem_euclid(2 * r.1), r.1).unwrap_or((0, 1))).filter(|r| r.0 != 0);
    }
    let all = split(&rest)?;
    let alone = all.len() == 1;
    // `sin(2·x + π/3)` is only taken apart at the plus.
    let turned = turn.is_some_and(|r| r.1 != 1);
    // Nor `sin(2·x + y/2)`.
    let broken = |p: &Frac| {
        field::as_number(&p.d).is_some_and(|d| d != (1, 1)) && !p.n.contains_key(&Mono::new())
    };
    let turned = turned || !alone && all.iter().any(broken);
    let mut parts = vec![];
    for p in all {
        let (m, r) = p.n.iter().next().filter(|_| p.n.len() == 1)?;
        let number = m.is_empty() && field::as_number(&p.d).is_some();
        let d = field::as_number(&p.d).map_or(1, |d| d.0);
        let mut n = r.0.abs();
        if number || turned {
            n = 1;
        } else if d != 1 {
            // `sin(6·x/5)` is that of twice `3·x/5`.
            n = if alone { 1 << n.trailing_zeros() } else { 1 };
        }
        if n > MOST {
            n = 1;
        }
        let part = p.times((1, n))?;
        parts.push((n, part));
    }
    Some(Angle { parts, turn })
}

/// `(T, U)` with `cos(n·x) = T(cos(x))` and `sin(n·x) = sin(x)·U(cos(x))`.
fn multiples(n: i128, c: &Frac) -> Option<(Frac, Frac)> {
    let two = c.times((2, 1))?;
    let (mut t, mut u) = ((one(), c.clone()), (Frac::int(0), one()));
    for _ in 1..n {
        t = (t.1.clone(), two.mul(&t.1)?.sub(&t.0)?);
        u = (u.1.clone(), two.mul(&u.1)?.sub(&u.0)?);
    }
    Some((t.1, u.1))
}

/// Cosine and sine of an angle, or the hyperbolic ones.
fn both(a: &Angle, hyperbolic: bool) -> Option<(Frac, Frac)> {
    let (cos, sin) = if hyperbolic { ("cosh", "sinh") } else { ("cos", "sin") };
    let (mut c, mut s) = (one(), Frac::int(0));
    let add = |c: &Frac, s: &Frac, d: &Frac, t: &Frac| -> Option<(Frac, Frac)> {
        let ss = s.mul(t)?;
        let ss = if hyperbolic { ss } else { ss.neg() };
        Some((c.mul(d)?.add(&ss)?, s.mul(d)?.add(&c.mul(t)?)?))
    };
    for (n, part) in &a.parts {
        let (d, t) = (whole(cos, part)?, whole(sin, part)?);
        let (many, front) = multiples(*n, &d)?;
        (c, s) = add(&c, &s, &many, &t.mul(&front)?)?;
        if c.n.len() + s.n.len() > LONGEST {
            return None;
        }
    }
    if let Some(r) = a.turn {
        (c, s) = add(&c, &s, &field::cos_pi(r)?, &field::sin_pi(r)?)?;
    }
    Some((c, s))
}

fn tangent(a: &Angle) -> Option<Frac> {
    let add = |x: &Frac, y: &Frac| x.add(y)?.div(&one().sub(&x.mul(y)?)?);
    let mut all = Frac::int(0);
    for (n, part) in &a.parts {
        let t = whole("tan", part)?;
        for _ in 0..*n {
            all = add(&all, &t)?;
        }
    }
    match a.turn {
        None | Some((_, 1)) => Some(all),
        // `−1/tan(x)`
        Some((_, 2)) => one().div(&all).map(|f| f.neg()),
        Some(r) => add(&all, &field::sin_pi(r)?.div(&field::cos_pi(r)?)?),
    }
}

pub(crate) fn called(f: &'static str, a: &Frac) -> Option<Frac> {
    let taken =
        |a: &Angle| a.parts.len() > 1 || a.turn.is_some() || a.parts.iter().any(|p| p.0 > 1);
    Some(match f {
        "sin" | "cos" | "tan" | "cot" => {
            let parts = angle(a)?;
            if f == "cot" && !taken(&parts) && !parts.parts.is_empty() {
                return one().div(&whole("tan", a)?);
            }
            if parts.parts.is_empty() || !taken(&parts) {
                // `sin(π/7)` stays.
                let exact = parts.parts.is_empty() && !a.is_zero();
                match exact.then(|| both(&parts, false)).flatten() {
                    Some((c, s)) => match f {
                        "sin" => s,
                        "cos" => c,
                        "tan" => s.div(&c)?,
                        _ => c.div(&s)?,
                    },
                    None => whole(f, a)?,
                }
            } else {
                match f {
                    "sin" => both(&parts, false)?.1,
                    "cos" => both(&parts, false)?.0,
                    "tan" => tangent(&parts)?,
                    _ => one().div(&tangent(&parts)?)?,
                }
            }
        }
        "sinh" | "cosh" | "tanh" => {
            let parts = Angle { turn: None, ..angle_of_numbers(a)? };
            if !taken(&parts) && f != "tanh" {
                return whole(f, a);
            }
            let (c, s) = both(&parts, true)?;
            match f {
                "sinh" => s,
                "cosh" => c,
                _ => s.div(&c)?,
            }
        }
        "ln" => {
            // `ln(2·x)` is `ln(x) + ln(2)`.
            let of = |p: &Poly| p.values().next().filter(|_| p.len() == 1).copied();
            let (Some(n), Some(d)) = (of(&a.n), of(&a.d)) else { return whole(f, a) };
            let r = field::by(n, field::turned(d)?)?;
            if a.as_number() == Some((1, 1)) {
                return Some(Frac::int(0));
            }
            if a.as_number().is_some() || r.0 < 0 || r == (1, 1) {
                return whole(f, a);
            }
            let mut sum = whole(f, &a.times(field::turned(r)?)?)?;
            for (n, sign) in [(r.0, 1), (r.1, -1)] {
                if n != 1 {
                    sum = sum.add(&whole(f, &Frac::int(n))?.times((sign, 1))?)?;
                }
            }
            sum
        }
        f => whole(f, a)?,
    })
}

/// `π` is a name like any other for the hyperbolic functions.
fn angle_of_numbers(a: &Frac) -> Option<Angle> {
    let all = split(a)?;
    let alone = all.len() == 1;
    let mut parts = vec![];
    for p in all {
        let (m, r) = p.n.iter().next().filter(|_| p.n.len() == 1)?;
        let d = field::as_number(&p.d).map_or(1, |d| d.0);
        let n = match r.0.abs() {
            _ if m.is_empty() => 1,
            n if d == 1 => n,
            n if alone => 1 << n.trailing_zeros(),
            _ => 1,
        };
        let n = if n > MOST { 1 } else { n };
        parts.push((n, p.times((1, n))?));
    }
    Some(Angle { parts, turn: None })
}

/// `e^(x + 1)` is `e·e^x`; `(e^x)²` and `e^(2·x)` are two things.
fn exponential(a: &Frac) -> Option<Frac> {
    let mut out = one();
    for p in split(a)? {
        out = out.mul(&match p.as_number() {
            Some((k, 1)) if k.abs() <= 60 => {
                Frac::kernel(Kernel::Fun("exp", vec![one()])).pow(k as i32)?
            }
            _ => Frac::kernel(Kernel::Fun("exp", vec![p])),
        })?;
    }
    Some(out)
}

/// What a formula is made of before its functions are taken apart: a function is a letter then.
struct Reader {
    /// Each function as it was, and what it is taken apart.
    seen: Vec<(Frac, Frac)>,
}

impl Reader {
    /// The place of a function among the letters is its own.
    fn letter(&mut self, plain: Frac, value: Frac) -> Frac {
        if plain != value && !self.seen.iter().any(|(p, _)| *p == plain) {
            self.seen.push((plain.clone(), value));
        }
        plain
    }

    fn call(&mut self, f: &'static str, a: &Expr) -> Option<Frac> {
        let typed = Reader { seen: vec![] }.read(a)?;
        let a = value(a)?;
        // `ln(sin(2·x))` is not split, `ln(2·x)` is.
        let of = if f == "ln" && typed != a { whole(f, &a)? } else { called(f, &a)? };
        let plain = match f {
            "exp" => return exponential(&a),
            _ => whole(f, &a)?,
        };
        // `−sin(2·x)`: the minus is not part of the letter.
        let minus = plain.n.values().next().is_some_and(|r| r.0 < 0) && plain.n.len() == 1;
        if minus {
            let e = self.letter(plain.neg(), of.neg());
            return Some(e.neg());
        }
        if plain.as_number().is_some() {
            return Some(of);
        }
        // Known from the start: `sin(x + π)` is `−sin(x)`.
        if a.n.iter().any(|(m, r)| {
            m.len() == 1
                && m.get(&Kernel::Name("π".into())) == Some(&1)
                && a.n.len() > 1
                && r.0 != 0
        }) && let Some(r) = angle(&a).and_then(|a| a.turn.filter(|_| a.parts.len() > 1))
            && r.1 != 1
            && matches!(f, "sin" | "cos")
        {
            // `sin(x + y + π/4)`: `sin(x + y)` and `cos(x + y)` one after the other.
            let turn = Frac::pi().times(r)?;
            let rest = a.sub(&turn)?;
            let (c, s) = (field::cos_pi(r)?, field::sin_pi(r)?);
            let sin = self.letter(whole("sin", &rest)?, called("sin", &rest)?);
            let cos = self.letter(whole("cos", &rest)?, called("cos", &rest)?);
            return if f == "sin" {
                sin.mul(&c)?.add(&cos.mul(&s)?)
            } else {
                cos.mul(&c)?.sub(&sin.mul(&s)?)
            };
        }
        Some(self.letter(plain, of))
    }

    fn read(&mut self, e: &Expr) -> Option<Frac> {
        Some(match e {
            Expr::Real(s) if s.ends_with('i') || s.contains('.') => return None,
            Expr::Real(s) => Frac::number(plain::decimal(s)?),
            Expr::Id { name, .. } if name.is_infinity() => return None,
            Expr::Id { name, .. } if name.sub.is_none() && name.base == "e" => exponential(&one())?,
            Expr::Id { name, .. } => Frac::kernel(Kernel::Name(plain::sortable(name))),
            Expr::Parens(a) => self.read(a)?,
            Expr::Apply { op, args } => match (op, args.as_slice()) {
                (Op::Plus, [a, b]) => self.read(a)?.add(&self.read(b)?)?,
                (Op::Minus, [a, b]) => self.read(a)?.sub(&self.read(b)?)?,
                (Op::Minus | Op::Neg, [a]) => self.read(a)?.neg(),
                (Op::Mult | Op::Scale, [a, b]) => self.read(a)?.mul(&self.read(b)?)?,
                (Op::Div, [a, b]) => self.read(a)?.div(&self.read(b)?)?,
                (Op::Sqrt, [a]) => root(&value(a)?)?,
                (Op::Abs, [a]) => absolute(&value(a)?)?,
                (Op::Pow, [a, b]) => {
                    let k = value(b)?;
                    match k.as_number() {
                        Some((k, 1)) if k.abs() <= 20 => {
                            let f = self.read(a)?;
                            if f.n.len().max(f.d.len()) > 1 && k.abs() > 12 {
                                return None;
                            }
                            f.pow(k as i32)?
                        }
                        Some((k, 2)) if k.abs() <= 20 => root(&value(a)?)?.pow(k as i32)?,
                        _ if self.read(a)? == exponential(&one())? => exponential(&k)?,
                        _ => return None,
                    }
                }
                _ => return None,
            },
            Expr::Call { func, args } => {
                let Expr::Id { name, .. } = func.as_ref() else { return None };
                let ([a], None) = (args.as_slice(), &name.sub) else { return None };
                match name.base.as_str() {
                    "sqrt" => root(&value(a)?)?,
                    "abs" => absolute(&value(a)?)?,
                    field::EXP_BELOW => self.call(field::EXP_BELOW, a)?,
                    f => self.call(known(f)?, a)?,
                }
            }
            _ => return None,
        })
        .filter(|f: &Frac| f.n.len() + f.d.len() <= LONGEST)
    }

    /// `f` with every function taken apart.
    fn apart(&self, f: &Frac) -> Option<Frac> {
        f.map(&|k, e| {
            let plain = Frac::kernel(k.clone());
            match self.seen.iter().find(|(p, _)| *p == plain) {
                Some((_, of)) => of.pow(e),
                None => plain.pow(e),
            }
        })
    }
}

/// The functions this is about.
fn known(name: &str) -> Option<&'static str> {
    const ALL: [&str; 13] = [
        "sin", "cos", "tan", "cot", "sinh", "cosh", "tanh", "ln", "exp", "asin", "acos", "atan",
        "erf",
    ];
    ALL.into_iter().find(|f| *f == name)
}

fn root(a: &Frac) -> Option<Frac> {
    // `√(a²)` has rules of its own.
    let square = |p: &Poly| p.len() == 1 && p.keys().all(|m| m.values().any(|e| *e > 1));
    let plain = |k: &Kernel| matches!(k, Kernel::Name(_) | Kernel::Surd(_));
    if a.as_number().is_none() && square(&a.n) && !a.has(&|k| !plain(k)) {
        return None;
    }
    a.root(false)
}

/// `|2·x|` is `2·|x|`.
fn absolute(a: &Frac) -> Option<Frac> {
    match (a.n.values().next(), field::as_number(&a.d)) {
        (Some(r), Some((1, 1))) if a.n.len() == 1 && a.as_number().is_none() && r.0.abs() > 1 => {
            let n = r.0.abs();
            whole("absval", &a.times((1, n))?)?.times((n, 1))
        }
        _ if a.as_number().is_some() => None,
        _ => whole("absval", a),
    }
}

/// The value of `e`, everything taken apart and multiplied out.
fn value(e: &Expr) -> Option<Frac> {
    let mut reader = Reader { seen: vec![] };
    let f = reader.read(e)?;
    reader.apart(&f)
}

/// The value of a formula without functions.
pub(crate) fn plain_value(e: &Expr) -> Option<Frac> {
    if has_function(e) { None } else { value(e) }
}

/// A formula with `sin`, `cos` and so on as they were typed.
pub(crate) fn plain_waves(e: &Expr) -> Option<Frac> {
    Reader { seen: vec![] }.read(e)
}

/// Whether there is a function in it that this is about.
fn has_function(e: &Expr) -> bool {
    let any = |v: &[Expr]| v.iter().any(has_function);
    match e {
        // A function nobody knows, see `letters_for_calls`.
        Expr::Id { name, .. } => name.base.starts_with('\u{f900}'),
        Expr::Call { func, args } => {
            matches!(func.as_ref(), Expr::Id { name, .. }
                if name.sub.is_none() && known(&name.base).is_some())
                || any(args)
        }
        Expr::Apply { op: Op::Pow, args } => {
            matches!(&args[0], Expr::Id { name, .. } if name.sub.is_none() && name.base == "e")
                && crate::simplest::has_name(&args[1])
                || any(args)
        }
        Expr::Apply { args, .. } => any(args),
        Expr::Parens(a) => has_function(a),
        _ => false,
    }
}

/// `t − t³` for the products of a fraction: from the last one on, a minus never first if there is
/// a product without one.
fn folded(all: &[Frac]) -> Option<Expr> {
    let write = Writer::flat();
    let mut out: Option<Expr> = None;
    // Whether all so far had a minus; it is not in `out` then.
    let mut turned = false;
    let bracket = |e: Expr| if is(&e, Op::Plus) || is(&e, Op::Minus) { paren(e) } else { e };
    for f in all.iter().rev() {
        let (negative, e) = write.one(&row(f)?)?;
        out = Some(match out {
            None => {
                turned = negative;
                e
            }
            Some(Expr::Apply { op: Op::Minus, mut args })
                if negative && !turned && args.len() == 2 =>
            {
                // `−p + (q − r)` is `q − (p + r)`.
                let r = args.remove(1);
                let r = if let Expr::Parens(r) = r { *r } else { r };
                Expr::apply(Op::Minus, [args.remove(0), paren(Expr::apply(Op::Plus, [e, r]))])
            }
            Some(o) => match (negative, turned) {
                (true, true) => Expr::apply(Op::Plus, [o, e]),
                (true, false) => Expr::apply(Op::Minus, [o, bracket(e)]),
                (false, true) => {
                    turned = false;
                    Expr::apply(Op::Minus, [e, bracket(o)])
                }
                (false, false) if is(&o, Op::Minus) => Expr::apply(Op::Plus, [e, paren(o)]),
                (false, false) => field::append(e, o),
            },
        });
    }
    let out = out?;
    if !turned {
        // `−x + 1/2`
        let number = |f: &Frac| f.as_number().is_some_and(|r| r.0 > 0);
        return Some(match out {
            Expr::Apply { op: Op::Minus, mut args } if all.len() == 2 && number(&all[1]) => {
                let p = args.remove(1);
                Expr::apply(Op::Plus, [write_minus(p), args.remove(0)])
            }
            out => out,
        });
    }
    // `−1/D − t/D`
    fn minuses(e: Expr) -> Expr {
        match e {
            Expr::Apply { op: Op::Plus, mut args } if args.len() == 2 => {
                let last = args.remove(1);
                Expr::apply(Op::Minus, [minuses(args.remove(0)), last])
            }
            e => write_minus(e),
        }
    }
    Some(minuses(out))
}

/// `−(2·t)/D` has its minus above the line.
fn write_minus(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Div, mut args } if !matches!(args[0], Expr::Real(_)) => {
            let d = args.remove(1);
            Expr::apply(Op::Div, [minus(args.remove(0)), d])
        }
        e => minus(e),
    }
}

/// One group: a polynomial product by product, a fraction from its last product on.
fn group(f: &Frac) -> Option<Expr> {
    if field::is_one(&f.d) { Writer::flat().show(&f.n, false) } else { folded(&split(f)?) }
}

/// Whether [`expanded`] has a result.
pub(crate) fn is_for(e: &Expr) -> bool {
    expanded(e).is_some()
}

/// `e` as `expand` shows it.
pub(crate) fn expanded(e: &Expr) -> Option<Expr> {
    if crate::input::has_decimal(e) || !crate::simplest::has_name(e) {
        return None;
    }
    if let Expr::Apply {
        op: op @ (Op::Equal | Op::Less | Op::LessOrEqual | Op::Greater | Op::GreaterOrEqual),
        args,
    } = e
        && let [a, b] = args.as_slice()
    {
        let side = |e: &Expr| expanded(e).or_else(|| Writer::flat().show(&row(&value(e)?)?, false));
        return Some(Expr::apply(*op, [side(a)?, side(b)?]));
    }
    let mut reader = Reader { seen: vec![] };
    // `x/e^x`
    let f = reader.read(&rows::kept_below(e))?;
    if field::is_one(&f.d) {
        let f = reader.apart(&f)?;
        return if f.is_zero() { Some(Expr::real("0")) } else { group(&f) };
    }
    // With a fraction line every product is taken apart by itself.
    let mut sums: Vec<(bool, Expr)> = vec![];
    let mut single: Vec<(bool, Expr)> = vec![];
    let all = split(&f)?;
    if all.len() == 1 {
        let f = reader.apart(&f)?;
        return if f.is_zero() { Some(Expr::real("0")) } else { group(&f) };
    }
    for f in all {
        let negative = field::leading(&f.n)?.1.0 < 0;
        let g = reader.apart(&if negative { f.neg() } else { f })?;
        if g.is_zero() {
            continue;
        }
        if g.n.len() > 1 {
            sums.push((negative, group(&g)?));
        } else {
            let (turned, e) = Writer::flat().one(&row(&g)?)?;
            single.push((negative != turned, e));
        }
    }
    // `x/e^x + 1`
    let number = |e: &Expr| !crate::simplest::has_name(e);
    single.sort_by_key(|(_, e)| number(e));
    let several = |e: &Expr| is(e, Op::Plus) || is(e, Op::Minus);
    let mut out: Option<Expr> = None;
    for (negative, e) in sums.into_iter().chain(single) {
        out = Some(match out {
            None if negative && several(&e) => minus(paren(e)),
            // `−t/(t² − 1) + 1`, but `−(cos(x)·sin(x)/2) + x/2`
            None if negative => match &e {
                Expr::Apply { op: Op::Div, args } if matches!(args[1], Expr::Real(_)) => minus(e),
                _ => write_minus(e),
            },
            None => e,
            Some(o) if negative => {
                Expr::apply(Op::Minus, [o, if several(&e) { paren(e) } else { e }])
            }
            Some(o) if is(&e, Op::Minus) => Expr::apply(Op::Plus, [o, paren(e)]),
            Some(o) => field::append(o, e),
        });
    }
    Some(out.unwrap_or_else(|| Expr::real("0")))
}
