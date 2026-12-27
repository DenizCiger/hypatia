//! `simplify` with sines, cosines and their quotients (recordings, set 29): a few ways to
//! write a formula, of which the one with the fewest operations is shown. `sin(x)·cos(x)` is
//! `sin(2·x)/2`, `1 − sin(x)²` is `cos(x)²`, `sin(x) + cos(x)` is `√2·sin(3·π/4 − x)`.

use crate::field::{self, Frac, Kernel, Mono, Poly};
use crate::plain::{Atom, Factors, Rat, Sum, rat};
use crate::rows;
use crate::simplest::{FIRST, Hidden, LAST, Writer, has_name, keep, put_back};
use crate::{Fricas, Names, angles, output};
use hypatia_model::{Expr, Op};

/// More products than this are not looked at.
const LONGEST: usize = 60;
/// What a function counts, in operations.
const FUNCTION: u32 = 4;

/// The functions this is about; the second one of a pair is the square root of 1 minus the first one's
/// square, or for the hyperbolic ones plus.
const WAVES: [&str; 7] = ["sin", "cos", "tan", "cot", "sinh", "cosh", "tanh"];

type Try<T> = Result<Option<T>, String>;

fn kernel(f: &'static str, a: &Frac) -> Frac {
    Frac::call(f, vec![a.clone()])
}

fn int(n: i128) -> Frac {
    Frac::int(n)
}

fn is_wave(k: &Kernel) -> Option<(&'static str, &Frac)> {
    match k {
        Kernel::Fun(f, a) if WAVES.contains(f) => Some((f, &a[0])),
        _ => None,
    }
}

/// `sin`, `cos` and so on with an angle that begins with a plus; whole and half turns are gone.
pub(crate) fn wave(f: &'static str, a: &Frac) -> Option<Frac> {
    if a.is_zero() {
        return match f {
            "cos" | "cosh" => Some(int(1)),
            "cot" => None,
            _ => Some(int(0)),
        };
    }
    let mut a = a.clone();
    let mut f = f;
    let mut sign = 1;
    if matches!(f, "sin" | "cos" | "tan" | "cot")
        && let Some(d) = field::as_number(&a.d)
    {
        let pi = Mono::from([(Kernel::Name("π".into()), 1)]);
        let r = a.n.get(&pi).map_or(Some((0, 1)), |r| field::by(*r, field::turned(d)?))?;
        // Half turns: how many are in it.
        let halves = (2 * r.0).div_euclid(r.1);
        if halves != 0 && (2 * r.0).rem_euclid(r.1) == 0 {
            a = a.sub(&Frac::pi().times((halves, 2))?)?;
            for _ in 0..halves.rem_euclid(4) {
                (f, sign) = match f {
                    "sin" => ("cos", sign),
                    "cos" => ("sin", -sign),
                    "tan" => ("cot", -sign),
                    _ => ("tan", -sign),
                };
            }
            if a.is_zero() {
                return wave(f, &a)?.times((sign, 1));
            }
        }
    }
    if field::leading(&a.n)?.1.0 < 0 {
        a = a.neg();
        if !matches!(f, "cos" | "cosh") {
            sign = -sign;
        }
    }
    kernel(f, &a).times((sign, 1))
}

/// A sum of waves, each with what it is multiplied with; `None` for no wave.
type Mixed = Vec<(Frac, Option<(&'static str, Frac)>)>;

/// Products of waves as sums: `sin(x)·cos(x)` is `sin(2·x)/2`.
fn mixed(p: &Poly) -> Option<Frac> {
    let mut out = int(0);
    for (m, r) in p {
        let mut all: Mixed = vec![(Frac::number(*r), None)];
        for (k, e) in m {
            let wave = is_wave(k).filter(|(f, _)| matches!(*f, "sin" | "cos" | "sinh" | "cosh"));
            let Some((f, a)) = wave else {
                let c = Frac::kernel(k.clone()).pow(*e)?;
                for (n, _) in &mut all {
                    *n = n.mul(&c)?;
                }
                continue;
            };
            if *e > 8 || *e < 0 {
                return None;
            }
            for _ in 0..*e {
                let mut new: Mixed = vec![];
                for (c, w) in &all {
                    let Some((g, b)) = w else {
                        new.push((c.clone(), Some((f, a.clone()))));
                        continue;
                    };
                    let half = c.times((1, 2))?;
                    let (sum, less) = (b.add(a)?, b.sub(a)?);
                    let (x, y) = match (*g, f) {
                        ("sin", "sin") => ((-1, "cos"), (1, "cos")),
                        ("cos", "cos") => ((1, "cos"), (1, "cos")),
                        ("sin", "cos") => ((1, "sin"), (1, "sin")),
                        ("cos", "sin") => ((1, "sin"), (-1, "sin")),
                        ("sinh", "sinh") => ((1, "cosh"), (-1, "cosh")),
                        ("cosh", "cosh") => ((1, "cosh"), (1, "cosh")),
                        ("sinh", "cosh") => ((1, "sinh"), (1, "sinh")),
                        ("cosh", "sinh") => ((1, "sinh"), (-1, "sinh")),
                        _ => return None,
                    };
                    new.push((half.times((x.0, 1))?, Some((x.1, sum))));
                    new.push((half.times((y.0, 1))?, Some((y.1, less))));
                }
                all = new;
                if all.len() > 4 * LONGEST {
                    return None;
                }
            }
        }
        for (c, w) in all {
            out = out.add(&match w {
                Some((f, a)) => c.mul(&wave(f, &a)?)?,
                None => c,
            })?;
        }
    }
    Some(out)
}

/// `f` with every wave replaced by what `new` gives for it.
fn replaced(f: &Frac, new: &dyn Fn(&'static str, &Frac) -> Option<Frac>) -> Option<Frac> {
    f.map(&|k, e| match is_wave(k).and_then(|(g, a)| new(g, a)) {
        Some(x) => x.pow(e),
        None => Frac::kernel(k.clone()).pow(e),
    })
}

/// `tan` and `cot` as quotients.
fn quotients(f: &Frac) -> Option<Frac> {
    replaced(f, &|g, a| match g {
        "tan" => kernel("sin", a).div(&kernel("cos", a)),
        "cot" => kernel("cos", a).div(&kernel("sin", a)),
        "tanh" => kernel("sinh", a).div(&kernel("cosh", a)),
        _ => None,
    })
}

/// The number that is in all of an angle: 2 in `2·x + 2`, 3/2 in `3·x/2`.
fn content(a: &Frac) -> Option<Rat> {
    field::turned(field::whole(&[&a.n])?)
}

fn twos(a: &Frac) -> i128 {
    content(a).filter(|r| r.1 == 1).map_or(0, |r| i128::from(r.0.trailing_zeros()))
}

/// Whether a letter is in an angle.
fn of_names(a: &Frac) -> bool {
    a.has(&|k| matches!(k, Kernel::Name(n) if n != "π"))
}

/// All angles of `sin`, `cos` and so on.
fn all_angles(f: &Frac) -> Vec<Frac> {
    let mut all: Vec<Frac> = vec![];
    for k in f.n.keys().chain(f.d.keys()).flat_map(|m| m.keys()) {
        if let Some((_, a)) = is_wave(k)
            && !all.contains(a)
        {
            all.push(a.clone());
        }
    }
    all
}

/// `sinh(x) + cosh(x)` is `e^x`, `e^x + e^(−x)` is `2·cosh(x)`.
fn exponentials(p: &Poly) -> Option<Frac> {
    let f = Frac { n: p.clone(), d: field::number((1, 1)) };
    let exp = |a: &Frac| Frac::call("exp", vec![a.clone()]);
    let p = mixed(p)?;
    let hyperbolic = p.has(&|k| matches!(k, Kernel::Fun("sinh" | "cosh", _)));
    let new = if hyperbolic {
        replaced(&p, &|g, a| match g {
            "sinh" => exp(a).sub(&exp(&a.neg()))?.times((1, 2)),
            "cosh" => exp(a).add(&exp(&a.neg()))?.times((1, 2)),
            _ => None,
        })?
    } else {
        // Every power has its partner.
        let all: Vec<&Frac> =
            f.n.keys()
                .flat_map(|m| m.keys())
                .filter_map(|k| if let Kernel::Fun("exp", a) = k { Some(&a[0]) } else { None })
                .collect();
        if all.is_empty() || !all.iter().all(|a| all.contains(&&a.neg())) {
            return None;
        }
        f.map(&|k, e| match k {
            Kernel::Fun("exp", a) => {
                let (c, s) = (wave("cosh", &a[0])?, wave("sinh", &a[0])?);
                c.add(&s)?.pow(e)
            }
            k => Frac::kernel(k.clone()).pow(e),
        })?
    };
    (new.n.len() < f.n.len()).then_some(new)
}

/// Everything in the smallest angle that is half, a quarter and so on of the others.
fn halved(f: &Frac) -> Option<Frac> {
    let mut out = f.clone();
    for _ in 0..4 {
        let all = all_angles(&out);
        let divides = |a: &Frac| -> bool {
            if !of_names(a) {
                return false;
            }
            twos(a) > 0
                || a.times((1, 2)).is_some_and(|h| all.contains(&h))
                || a.times((1, 4)).is_some_and(|h| all.contains(&h))
        };
        if !all.iter().any(divides) {
            break;
        }
        out = replaced(&out, &|g, a| {
            if !divides(a) {
                return None;
            }
            let h = a.times((1, 2))?;
            let (s, c) = (kernel("sin", &h), kernel("cos", &h));
            let (sh, ch) = (kernel("sinh", &h), kernel("cosh", &h));
            match g {
                "sin" => s.mul(&c)?.times((2, 1)),
                "cos" => c.mul(&c)?.times((2, 1))?.sub(&int(1)),
                "sinh" => sh.mul(&ch)?.times((2, 1)),
                "cosh" => ch.mul(&ch)?.times((2, 1))?.sub(&int(1)),
                _ => None,
            }
        })?;
    }
    Some(out)
}

/// The squares of `sin` as those of `cos`, or the other way around.
fn squares(f: &Frac, cosines: bool) -> Option<Frac> {
    let side = |p: &Poly| -> Option<Frac> {
        let mut out = int(0);
        for (m, r) in p {
            let mut part = Frac::number(*r);
            for (k, e) in m {
                let x = Frac::kernel(k.clone());
                let square = match is_wave(k) {
                    Some(("sin", a)) if cosines => int(1).sub(&kernel("cos", a).pow(2)?)?,
                    Some(("cos", a)) if !cosines => int(1).sub(&kernel("sin", a).pow(2)?)?,
                    Some(("sinh", a)) if cosines => kernel("cosh", a).pow(2)?.sub(&int(1))?,
                    Some(("cosh", a)) if !cosines => kernel("sinh", a).pow(2)?.add(&int(1))?,
                    _ => {
                        part = part.mul(&x.pow(*e)?)?;
                        continue;
                    }
                };
                part = part.mul(&square.pow(e / 2)?)?.mul(&x.pow(e % 2)?)?;
            }
            out = out.add(&part)?;
        }
        Some(out)
    };
    side(&f.n)?.div(&side(&f.d)?)
}

/// `cos(2·x)` alone as the square of a cosine or a sine; everything else stays.
fn cosines_as_squares(f: &Frac, cosines: bool) -> Option<Frac> {
    replaced(f, &|g, a| {
        if g != "cos" || twos(a) == 0 || !of_names(a) {
            return None;
        }
        let h = a.times((1, 2))?;
        if cosines {
            kernel("cos", &h).pow(2)?.times((2, 1))?.sub(&int(1))
        } else {
            int(1).sub(&kernel("sin", &h).pow(2)?.times((2, 1))?)
        }
    })
}

/// `sin(x + y)` taken apart.
fn sums_apart(f: &Frac) -> Option<Frac> {
    replaced(f, &|g, a| (a.n.len() > 1).then(|| angles::called(g, a)).flatten())
}

/// How many operations a formula is; a minus counts in a sum in brackets, `(−cos(a) + 2)·sin(a)`.
fn cost(e: &Expr) -> u32 {
    match e {
        Expr::Parens(a) if starts_with_minus(a) => 1 + cost(a),
        Expr::Parens(a) => cost(a),
        Expr::Apply { op: Op::Neg, args } => cost(&args[0]),
        Expr::Apply { op: Op::Pow, args } => {
            let k = match &args[1] {
                Expr::Real(k) => k.parse::<u32>().ok().filter(|k| *k > 0),
                _ => None,
            };
            cost(&args[0])
                + k.map_or_else(|| 1 + cost(&args[1]), |k| k.ilog2() + k.count_ones() - 1)
        }
        Expr::Apply { args, .. } => {
            args.iter().map(cost).sum::<u32>() + (args.len() as u32).saturating_sub(1).max(1)
        }
        Expr::Call { args, .. } => FUNCTION + args.iter().map(cost).sum::<u32>(),
        Expr::Matrix { items, .. } => items.iter().map(cost).sum(),
        _ => 0,
    }
}

/// `−p`
fn is_minus(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Neg, .. })
}

/// `−p + q`
fn starts_with_minus(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Plus | Op::Minus, args }
        if args.len() == 2 && (is_minus(&args[0]) || starts_with_minus(&args[0])))
}

/// The function and argument of a letter that stands for a wave.
fn called(e: &Expr) -> Option<(&'static str, &Expr)> {
    let Expr::Call { func, args } = e else { return None };
    let (Expr::Id { name, .. }, [a]) = (func.as_ref(), args.as_slice()) else { return None };
    let f = WAVES.iter().find(|f| name.sub.is_none() && **f == name.base)?;
    Some((f, a))
}

/// `√3` as 3.
fn under_root(e: &Expr) -> Option<i128> {
    match e {
        Expr::Apply { op: Op::Sqrt, args } => match args.as_slice() {
            [Expr::Real(n)] => n.parse().ok(),
            _ => None,
        },
        Expr::Apply { op: Op::NthRoot, args } => match args.as_slice() {
            [Expr::Placeholder, Expr::Real(n)] => n.parse().ok(),
            _ => None,
        },
        _ => None,
    }
}

/// `A·sin(u) + B·cos(u)` as one sine.
struct Harmonic {
    /// `R` with everything the two have in common.
    front: Frac,
    angle: Frac,
    /// The angle in front of `u`, in parts of `π`, and the sign of `u`.
    turn: Rat,
    plus: bool,
    /// `cos(atan(turn) − u)` instead.
    atan: bool,
}

impl Harmonic {
    /// `5·cos(atan(3/4) − u)` for `3·sin(u) + 4·cos(u)`.
    fn with_atan(a: &Frac, b: &Frac, u: &Frac) -> Option<Self> {
        let ratio = a.div(b)?.as_number()?;
        let size = Frac::number(ratio).pow(2)?.add(&int(1))?.root(false)?;
        let front = b.mul(&size)?;
        let turn = (ratio.0.abs(), ratio.1);
        Some(Harmonic { front, angle: u.clone(), turn, plus: ratio.0 < 0, atan: true })
    }

    /// `alone` is the way of integrals: `π/4` instead of `3·π/4`.
    fn of(a: &Frac, b: &Frac, u: &Frac, alone: bool) -> Option<Self> {
        let ratio = b.div(a)?;
        let square = ratio.pow(2)?.as_number()?;
        let sign = field::leading(&ratio.n)?.1.0.signum();
        // tan(φ) = |B/A|
        let (turn, size) = match square {
            (1, 1) => ((1, 4), Frac::kernel(Kernel::Root(2))),
            (3, 1) => ((1, 3), int(2)),
            (1, 3) => ((1, 6), Frac::kernel(Kernel::Root(3)).times((2, 3))?),
            _ => return None,
        };
        // What is common, with the sign of the cosine.
        let front = a.mul(&size)?.times((sign, 1))?;
        Some(if alone {
            Harmonic { front, angle: u.clone(), turn, plus: sign > 0, atan: false }
        } else {
            let turn = rat(turn.1 - turn.0, turn.1)?;
            Harmonic { front, angle: u.clone(), turn, plus: sign < 0, atan: false }
        })
    }
}

/// What a formula is while its forms are compared.
struct Letters<'a> {
    seen: &'a mut Hidden,
    /// The letter of a kernel.
    known: Vec<(Kernel, String)>,
    decimal: bool,
}

impl Fricas {
    /// `n/d` in the shortest form if there are waves in it.
    pub(crate) fn shortest_waves(&mut self, n: &Sum, d: &Sum, seen: &mut Hidden) -> Try<Expr> {
        let alone = matches!(self.sines, Sines::Integral | Sines::IntegralWord);
        let mut letters = Letters { seen, known: vec![], decimal: false };
        let Some(typed) = letters.fraction(n, d) else { return Ok(None) };
        let power = |k: &Kernel| matches!(k, Kernel::Fun("exp", _));
        if all_angles(&typed).is_empty() && !typed.has(&power)
            || typed.n.len() + typed.d.len() > LONGEST
        {
            return Ok(None);
        }
        if let Some(e) = self.three_sines(&typed, &mut letters)? {
            return Ok(Some(e));
        }
        if self.sines == Sines::Integral
            && let Some(e) = self.as_one_sine(&typed, &mut letters, true, true)?
        {
            return Ok(Some(finished(e, alone)));
        }
        // `e^x − e^(−x)` is `2·sinh(x)`, however long.
        let below = Frac { n: field::number((1, 1)), d: typed.d.clone() };
        if !below_waves(&typed)
            && let Some(f) = exponentials(&typed.n).and_then(|f| f.mul(&below))
            && let Some(e) = self.shown(&f, &mut letters)?
        {
            return Ok(Some(finished(e, alone)));
        }
        let Some(all) = forms(&typed, alone) else { return Ok(None) };
        let mut best: Option<(u32, Frac, Expr)> = None;
        let mut left: Option<(Frac, Expr)> = None;
        for f in all {
            let Some(e) = self.shown(&f, &mut letters)? else { continue };
            let constant = |f: &Frac| f.n.contains_key(&Mono::new());
            if alone && constant(&f) && !constant(&typed) {
                continue;
            }
            // `(2 − cos(a))·sin(a)`, `cos(b)·sin(b) − cos(a)·sin(a)` do not come up by themselves.
            if alone && f != typed && sum_above(&e) && two_waves(&f, &typed) {
                continue;
            }
            if (f != typed || !alone) && unwanted(&e, alone) {
                left.get_or_insert((f, e));
                continue;
            }
            let cost = cost(&finished(e.clone(), alone));
            let better = match &best {
                // `−((cos(a) − 1)·(cos(a) + 2))` rather than `sin(a)² + (1 − cos(a))`.
                Some((old, first, x))
                    if alone && cost == *old && *first != typed && !names(&typed) =>
                {
                    !crate::simplest::is_sum(&e) && crate::simplest::is_sum(x)
                }
                None => true,
                // `c·sin(a)² + (b − b·cos(a))`
                Some((old, _, x)) if alone && cost == *old && names(&typed) && sum_above(&e) => {
                    !sum_above(x)
                }
                // `cos(a)²/2` rather than `cos(2·a)/4` beside a `cos(a)`.
                Some((old, first, _))
                    if alone
                        && cost == *old
                        && *first == typed
                        && cosine_beside(&typed)
                        && crate::simplest::is_sum(&e) =>
                {
                    f.n.keys().any(|m| m.iter().any(|(k, e)| *e == 2 && is_wave(k).is_some()))
                }
                Some((old, first, x)) => wins((cost, &e, &f), (*old, x, first), &typed),
            };
            if better {
                best = Some((cost, f, e));
            }
        }
        let Some((f, e)) = best.map(|(_, f, e)| (f, e)).or(left) else { return Ok(None) };
        let one = match self.sines {
            Sines::Apart => None,
            way => self.as_one_sine(&f, &mut letters, alone, way == Sines::Integral)?,
        };
        Ok(Some(finished(one.unwrap_or(e), alone)))
    }

    /// `f` as it is shown.
    fn shown(&mut self, f: &Frac, letters: &mut Letters) -> Try<Expr> {
        if let Some(r) = f.as_number() {
            return Ok(Writer { decimal: letters.decimal }.term(&Factors::new(), r));
        }
        let f = tangents(f).unwrap_or_else(|| f.clone());
        let (Some(n), Some(d)) = (self.sum(&f.n, letters)?, self.sum(&f.d, letters)?) else {
            return Ok(None);
        };
        let write = Writer { decimal: letters.decimal };
        let whole = matches!(self.sines, Sines::Integral | Sines::IntegralWord);
        let e = if whole && f.d.len() == 1 && f.n.len() > 1 && of_names(&f) {
            self.split_or_whole(&f, (&n, &d), letters)?
        } else {
            self.shortest(&n, &d, write)?
        };
        Ok(e.map(|e| put_back(e, letters.seen, false)))
    }

    /// `sin(x) + sin(2·x)/2 + sin(3·x)/3` is `(3·sin(2·x) + (8·cos(x)² + 4)·sin(x))/6`.
    fn three_sines(&mut self, f: &Frac, letters: &mut Letters) -> Try<Expr> {
        let made = || -> Option<(Frac, Frac, Rat)> {
            let below = field::as_number(&f.d).filter(|d| d.0 > 1)?;
            let mut all = vec![];
            for (m, r) in &f.n {
                let (k, _) = m.iter().next().filter(|(_, e)| m.len() == 1 && **e == 1)?;
                let (_, a) = is_wave(k).filter(|(g, _)| *g == "sin")?;
                all.push((a.clone(), *r));
            }
            let [(a, x), (b, y), (c, z)] = all.as_slice() else { return None };
            if *b != a.times((2, 1))? || *c != a.times((3, 1))? {
                return None;
            }
            let sin = kernel("sin", a);
            let front = kernel("cos", a).pow(2)?.times((4 * z.0, 1))?.add(&int(x.0 - z.0))?;
            Some((kernel("sin", b).times(*y)?, front.mul(&sin)?, below))
        };
        let Some((first, second, below)) = made() else { return Ok(None) };
        let Some(top) = second.n.len().eq(&2).then_some(()) else { return Ok(None) };
        let () = top;
        // `(8·cos(x)² + 4)·sin(x)`
        let mut parts = vec![];
        for f in [first, second] {
            let less = field::leading(&f.n).is_some_and(|(_, r)| r.0 < 0);
            let sine =
                f.n.keys().next().and_then(|m| {
                    m.keys().find(|k| matches!(is_wave(k), Some(("sin", _)))).cloned()
                });
            let Some(sine) = sine else { return Ok(None) };
            let front: Poly =
                f.n.iter()
                    .map(|(m, r)| {
                        let mut m = m.clone();
                        m.remove(&sine);
                        (m, (if less { -r.0 } else { r.0 }, r.1))
                    })
                    .collect();
            let (Some(front), Some(name)) =
                (self.sum(&front, letters)?, self.letter(&sine, letters)?)
            else {
                return Ok(None);
            };
            let write = Writer { decimal: letters.decimal };
            let form = crate::simplest::Form::Sum(front);
            let Some(front) = write.form(&form) else { return Ok(None) };
            let sine = Expr::id(name);
            let e = match front {
                Expr::Real(n) if n == "1" => sine,
                front => Expr::apply(Op::Mult, [paren(front), sine]),
            };
            parts.push((less, put_back(e, letters.seen, false)));
        }
        let top = crate::simplest::joined_terms(parts);
        Ok(Some(Expr::apply(Op::Div, [top, Expr::Real(below.0.to_string())])))
    }

    /// Everything over one denominator, or every product by itself: `(−cos(3·a) + 1)/3`,
    /// `−cos(3·a)/3 + (4/3 − cos(a))`.
    fn split_or_whole(
        &mut self,
        of: &Frac,
        (n, d): (&Sum, &Sum),
        letters: &mut Letters,
    ) -> Try<Expr> {
        use crate::simplest::Form;
        let write = Writer { decimal: letters.decimal };
        let number = d.keys().all(|f| f.is_empty());
        let top = if number && d.values().any(|r| *r != (1, 1)) {
            Form::Sum(n.clone())
        } else {
            self.polynomial_form(n)?
        };
        let Some(top) = write.form(&top) else { return Ok(None) };
        if d.keys().all(|f| f.is_empty()) && d.values().all(|r| *r == (1, 1)) {
            return Ok(Some(top));
        }
        let Some(below) = write.form(&Form::Sum(d.clone())) else { return Ok(None) };
        let whole = Expr::apply(Op::Div, [top, below]);
        let mut parts = vec![];
        for (m, r) in &of.n {
            let one = Poly::from([(m.clone(), (r.0.abs(), r.1))]);
            let Some(one) = Frac::new(one, of.d.clone()) else { return Ok(None) };
            let (Some(n), Some(d)) = (self.sum(&one.n, letters)?, self.sum(&one.d, letters)?)
            else {
                return Ok(None);
            };
            let Some(e) = self.shortest(&n, &d, write)? else { return Ok(None) };
            parts.push((r.0 < 0, e));
        }
        // `(−cos(3·x) − 3·cos(x))/6`
        let taken = parts.iter().all(|(less, _)| *less);
        // `−sin(2·ω·a)/(4·ω) + a/2`: a name below that not every product needs.
        let below_all =
            |e: &Expr| matches!(e, Expr::Apply { op: Op::Div, args } if has_name(&args[1]));
        let free = d.keys().any(|f| !f.is_empty()) && !parts.iter().all(|(_, e)| below_all(e));
        let split = crate::simplest::joined_terms(parts);
        let (a, b) = (cost(&split), cost(&whole));
        Ok(Some(if a < b || a == b && !taken || free { split } else { whole }))
    }

    fn sum(&mut self, p: &Poly, letters: &mut Letters) -> Try<Sum> {
        let mut out = Sum::new();
        for (m, r) in p {
            let mut f = Factors::new();
            for (k, e) in m {
                let Some(name) = self.letter(k, letters)? else { return Ok(None) };
                f.insert(Atom::Name(name), *e);
            }
            out.insert(f, *r);
        }
        Ok(Some(out))
    }

    fn letter(&mut self, k: &Kernel, letters: &mut Letters) -> Try<String> {
        if let Some((_, name)) = letters.known.iter().find(|(x, _)| x == k) {
            return Ok(Some(name.clone()));
        }
        let e = match k {
            Kernel::Name(n) => return Ok(Some(n.clone())),
            Kernel::Root(n) => Expr::apply(Op::Sqrt, [Expr::Real(n.to_string())]),
            Kernel::Fun("exp", a) => {
                let Some(a) = self.angle(&a[0], letters)? else { return Ok(None) };
                Expr::apply(Op::Pow, [Expr::id("e"), a])
            }
            Kernel::Fun(f, a) => {
                let Some(a) = self.angle(&a[0], letters)? else { return Ok(None) };
                Expr::call(output::function(f), [a])
            }
            _ => return Ok(None),
        };
        let mark = match k {
            Kernel::Fun("exp", _) => crate::simplest::POWER,
            _ if has_name(&e) => LAST,
            _ => FIRST,
        };
        let Expr::Id { name, .. } = keep(letters.seen, mark, e) else { return Ok(None) };
        letters.known.push((k.clone(), name.base.clone()));
        Ok(Some(name.base))
    }

    /// The argument of a function.
    fn angle(&mut self, a: &Frac, letters: &mut Letters) -> Try<Expr> {
        let (Some(n), Some(d)) = (self.sum(&a.n, letters)?, self.sum(&a.d, letters)?) else {
            return Ok(None);
        };
        if let Some(r) = a.as_number() {
            return Ok(Writer { decimal: letters.decimal }.term(&Factors::new(), r));
        }
        let e = self.shortest(&n, &d, Writer { decimal: letters.decimal })?;
        Ok(e.map(|e| put_back(e, letters.seen, false)))
    }

    /// `√2·sin(3·π/4 − x)` for `sin(x) + cos(x)`, if every wave has its partner.
    fn as_one_sine(
        &mut self,
        f: &Frac,
        letters: &mut Letters,
        alone: bool,
        quarter: bool,
    ) -> Try<Expr> {
        let below = field::as_number(&f.d).is_none();
        let (d, more) = if below { one_sines(&f.d, alone, quarter) } else { None }
            .unwrap_or_else(|| (f.d.clone(), vec![]));
        let (n, mut all) = one_sines(&f.n, alone, quarter).unwrap_or_else(|| (f.n.clone(), vec![]));
        if all.is_empty() && more.is_empty() {
            return Ok(None);
        }
        // `(sin(2·x) + (cos(2·x) + 1))/2`
        if !alone && !below && field::as_number(&f.d) != Some((1, 1)) && n.len() > 1 {
            return Ok(None);
        }
        all.extend(more);
        let all_powers = all
            .iter()
            .all(|(_, h)| !h.atan && h.front.has(&|k| matches!(k, Kernel::Fun("exp", _))));
        for (k, h) in all {
            if letters.known.iter().any(|(x, _)| *x == k) {
                continue;
            }
            let Some(u) = self.angle(&h.angle, letters)? else { return Ok(None) };
            let number = |n: i128| Expr::Real(n.to_string());
            let pi = Expr::id("π");
            let above = match h.turn.0 {
                1 => pi,
                n => Expr::apply(Op::Mult, [Expr::Real(n.to_string()), pi]),
            };
            let turn = match h.turn {
                (n, 1) if h.atan => number(n),
                (n, d) if h.atan => Expr::apply(Op::Div, [number(n), number(d)]),
                (_, d) => Expr::apply(Op::Div, [above, number(d)]),
            };
            let turn = if h.atan { Expr::call(output::function("atan"), [turn]) } else { turn };
            let u = if crate::simplest::is_sum(&u) { Expr::Parens(Box::new(u)) } else { u };
            let a = Expr::apply(if h.plus { Op::Plus } else { Op::Minus }, [turn, u]);
            let e = Expr::call(output::function(if h.atan { "cos" } else { "sin" }), [a]);
            let mark = if has_name(&e) { LAST } else { FIRST };
            let Expr::Id { name, .. } = keep(letters.seen, mark, e) else { return Ok(None) };
            letters.known.push((k, name.base));
        }
        let powers = all_powers && n.len() > 1;
        if alone && n.len() > 1 && (powers || below || field::as_number(&d).is_none()) {
            // `−(√2·e^a·sin(3·π/4 + a))/2 + 1/2`
            let mut parts = vec![];
            for (m, r) in &n {
                let one = Poly::from([(m.clone(), (r.0.abs(), r.1))]);
                let Some(one) = Frac::new(one, d.clone()) else { return Ok(None) };
                let Some(e) = self.shown(&one, letters)? else { return Ok(None) };
                parts.push((r.0 < 0, e));
            }
            return Ok(Some(crate::simplest::joined_terms(parts)));
        }
        let Some(f) = Frac::new(n, d) else { return Ok(None) };
        self.shown(&f, letters)
    }
}

/// `cos(x)·(sin(x) + 1)` and `−(sin(x)·(cos(x) − 1))` do not come up by themselves.
fn unwanted(e: &Expr, alone: bool) -> bool {
    let both = |e: &Expr| {
        let text = e.to_string();
        text.contains("sin(") && text.contains("cos(")
    };
    let product = |e: &Expr| field::is(e, Op::Mult) && has_sum(e) && (!alone || both(e));
    match e {
        Expr::Apply { op: Op::Neg, args } => match &args[0] {
            Expr::Parens(a) => product(a),
            a => product(a),
        },
        e if !alone && product(e) => {
            let mut all = vec![];
            let mut e = e;
            while let Expr::Apply { op: Op::Mult, args } = e {
                all.push(&args[1]);
                e = &args[0];
            }
            all.push(e);
            let name = |e: &Expr| called(e).map(|(f, _)| f);
            all.iter().any(|e| name(e) == Some("cos"))
                && all
                    .iter()
                    .any(|e| matches!(e, Expr::Parens(a) if a.to_string().contains("sin(")))
        }
        _ => false,
    }
}

/// A formula in Mathcad's order.
fn finished(e: Expr, alone: bool) -> Expr {
    let e = rows::ordered(products_in_order(e));
    let e = if alone { by_functions(e) } else { e };
    let e = minus_above(turned_sum(written(e, false)));
    if alone { number_first(e) } else { e }
}

/// `(2 − a²)·cos(a)`
fn number_first(e: Expr) -> Expr {
    match e {
        Expr::Parens(a) => match *a {
            Expr::Apply { op: Op::Plus, args }
                if args.len() == 2
                    && matches!(args[1], Expr::Real(_))
                    && !has_waves_in(&args[0])
                    && is_minus(&args[0]) =>
            {
                let Expr::Apply { args: less, .. } = &args[0] else { return Expr::Placeholder };
                let sum = Expr::apply(Op::Minus, [args[1].clone(), less[0].clone()]);
                Expr::Parens(Box::new(sum))
            }
            a => Expr::Parens(Box::new(number_first(a))),
        },
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(number_first).collect() }
        }
        e => e,
    }
}

/// `sin(π/4 − a)` is `−sin(a − π/4)` with decimals.
pub(crate) fn sines_turned(e: &Expr) -> Expr {
    let all = |v: &[Expr]| v.iter().map(sines_turned).collect::<Vec<_>>();
    match e {
        Expr::Parens(a) => Expr::Parens(Box::new(sines_turned(a))),
        Expr::Apply { op: Op::Neg, args } => match sines_turned(&args[0]) {
            Expr::Apply { op: Op::Neg, mut args } => args.remove(0),
            Expr::Parens(a) if is_minus(&a) => match *a {
                Expr::Apply { mut args, .. } => match args.remove(0) {
                    Expr::Parens(a) => *a,
                    a => a,
                },
                a => a,
            },
            a => Expr::apply(Op::Neg, [a]),
        },
        Expr::Apply { op: Op::Mult, args } => {
            let args = all(args);
            match &args[1] {
                Expr::Apply { op: Op::Neg, args: b } => {
                    let product = Expr::apply(Op::Mult, [args[0].clone(), b[0].clone()]);
                    Expr::apply(Op::Neg, [Expr::Parens(Box::new(product))])
                }
                _ => Expr::Apply { op: Op::Mult, args },
            }
        }
        Expr::Call { func, args } if called(e).is_some_and(|(f, _)| f == "sin") => {
            match args.as_slice() {
                [Expr::Apply { op: Op::Minus, args }]
                    if args.len() == 2 && !has_name(&args[0]) && has_name(&args[1]) =>
                {
                    let a = Expr::apply(Op::Minus, [args[1].clone(), args[0].clone()]);
                    Expr::apply(Op::Neg, [Expr::Call { func: func.clone(), args: vec![a] }])
                }
                _ => e.clone(),
            }
        }
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        e => e.clone(),
    }
}

/// The products of a sum by their functions: `cos(3·a)`, `cos(a)²`, `cos(a)`, then letters. `−a² + 2`
/// is `2 − a²` in brackets.
fn by_functions(e: Expr) -> Expr {
    match e {
        e if crate::simplest::is_sum(&e) => {
            let mut all = vec![];
            products_of(e, false, &mut all);
            let place = |e: &Expr| -> Option<Mono> {
                let f = angles::plain_waves(e)?;
                field::leading(&f.n).map(|(m, _)| m.clone())
            };
            let mut all: Vec<(Option<Mono>, bool, Expr)> =
                all.into_iter().map(|(less, e)| (place(&e), less, e)).collect();
            if all.iter().all(|(m, ..)| m.is_some()) {
                all.sort_by(|a, b| match (&a.0, &b.0) {
                    (Some(a), Some(b)) => field::first(b, a),
                    _ => std::cmp::Ordering::Equal,
                });
            }
            let all = all.into_iter().map(|(_, less, e)| (less, by_functions(e))).collect();
            crate::simplest::joined_terms(all)
        }
        Expr::Parens(a) => Expr::Parens(Box::new(by_functions(*a))),
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(by_functions).collect() }
        }
        e => e,
    }
}

/// Whether a form is shown rather than the best one so far.
fn wins(new: (u32, &Expr, &Frac), old: (u32, &Expr, &Frac), typed: &Frac) -> bool {
    let tangent = |k: &Kernel| matches!(k, Kernel::Fun("tan" | "cot", _));
    if below_waves(typed) || typed.has(&tangent) {
        // `sin(x)²/cos(x)²` stays, and so `1/cos(x)² − 1` becomes it.
        match (has_sum(new.1), has_sum(old.1)) {
            (true, false) => return false,
            (false, true) if !typed.has(&tangent) => return true,
            _ => {}
        }
    }
    if new.0 != old.0 {
        return new.0 < old.0;
    }
    // `(sin(x) + 1)/cos(x)` rather than `tan(x) + 1/cos(x)`
    if below_waves(typed) && typed.has(&tangent) && old.2 == typed {
        return true;
    }
    // `2·cos(x)²` rather than `cos(2·x) + 1`, `cos(x)² + 1` than `−sin(x)² + 2`.
    let turned = |f: &Frac| field::leading(&f.n).is_some_and(|(_, r)| r.0 < 0);
    let squares = |e: &Expr| e.to_string().contains('^');
    has_sum(old.1) && !has_sum(new.1) && small_angles(new.2) && !typed.has(&tangent)
        || turned(old.2) && !turned(new.2) && squares(old.1)
}

fn below_waves(f: &Frac) -> bool {
    f.d.keys().any(|m| m.keys().any(|k| is_wave(k).is_some()))
}

/// Whether there is a sum outside of the functions.
fn has_sum(e: &Expr) -> bool {
    crate::simplest::is_sum(e)
        || match e {
            Expr::Parens(a) => has_sum(a),
            Expr::Apply { args, .. } => args.iter().any(has_sum),
            _ => false,
        }
}

fn paren(e: Expr) -> Expr {
    if crate::simplest::is_sum(&e) { Expr::Parens(Box::new(e)) } else { e }
}

/// `−(2·cos(x))/3` has its minus above the line.
fn minus_above(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Neg, args } => match args.into_iter().next() {
            Some(Expr::Parens(a)) if field::is(&a, Op::Div) => {
                minus_above(Expr::apply(Op::Neg, [*a]))
            }
            Some(Expr::Apply { op: Op::Div, mut args }) if !matches!(args[0], Expr::Real(_)) => {
                let d = args.remove(1);
                Expr::apply(Op::Div, [field::minus(args.remove(0)), d])
            }
            Some(e) => Expr::apply(Op::Neg, [e]),
            None => Expr::Placeholder,
        },
        e => e,
    }
}

/// The products of a sum, each with whether it is taken off.
pub(crate) fn products_of(e: Expr, less: bool, out: &mut Vec<(bool, Expr)>) {
    match e {
        Expr::Apply { op: op @ (Op::Plus | Op::Minus), mut args } if args.len() == 2 => {
            let b = args.remove(1);
            products_of(args.remove(0), less, out);
            products_of(b, less != (op == Op::Minus), out);
        }
        Expr::Parens(a) if crate::simplest::is_sum(&a) => products_of(*a, less, out),
        Expr::Apply { op: Op::Neg, mut args } => {
            let a = match args.remove(0) {
                Expr::Parens(a) => *a,
                a => a,
            };
            products_of(a, !less, out);
        }
        Expr::Real(n) if n.starts_with('-') => out.push((!less, Expr::Real(n[1..].to_owned()))),
        e => out.push((less, e)),
    }
}

/// A formula with waves, its sums from their last product on: `sin(2·x)/2 + (1 − cos(x))`, and above a fraction line always so:
/// `(sin(2·x) + (cos(2·x) + 1))/2`.
fn written(e: Expr, above: bool) -> Expr {
    match e {
        Expr::Parens(a) => Expr::Parens(Box::new(written(*a, false))),
        e if crate::simplest::is_sum(&e) => {
            let mut all = vec![];
            products_of(e, false, &mut all);
            // What has functions, then letters, then numbers.
            all.sort_by_key(|(_, e)| {
                if !has_name(e) { 2 } else { u8::from(!(has_waves_in(e) || has_call(e))) }
            });
            let all: Vec<(bool, Expr)> = all
                .into_iter()
                .map(|(less, e)| (less, atan_first(sum_before_wave(written(e, false)))))
                .collect();
            sum_from_behind(all, above)
        }
        Expr::Apply { op: Op::Div, mut args } if args.len() == 2 => {
            let d = written(args.remove(1), false);
            Expr::apply(Op::Div, [written(args.remove(0), true), d])
        }
        // `(cos(b) − cos(a))·(cos(b) + (cos(a) + 1))`
        Expr::Apply { op: Op::Mult, args } => {
            let factor = |a: Expr| match a {
                Expr::Parens(a) => Expr::Parens(Box::new(written(*a, true))),
                a => written(a, false),
            };
            Expr::Apply { op: Op::Mult, args: args.into_iter().map(factor).collect() }
        }
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(|a| written(a, false)).collect() }
        }
        e => e,
    }
}

/// `sin(a)·(cos(a) + 1)` is `(cos(a) + 1)·sin(a)` in a sum.
fn sum_before_wave(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Mult, mut args }
            if matches!(&args[1], Expr::Parens(_)) && called(&args[0]).is_some() =>
        {
            args.swap(0, 1);
            Expr::Apply { op: Op::Mult, args }
        }
        e => e,
    }
}

/// `√5·cos(atan(2) + a)·e^(2·a)`: the power behind.
fn atan_first(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Mult, mut args } => {
            let atan = args[1].to_string().starts_with("cos(atan(");
            if atan && let Expr::Apply { op: Op::Mult, args: mut inner } = args[0].clone() {
                std::mem::swap(&mut inner[1], &mut args[1]);
                args[0] = Expr::Apply { op: Op::Mult, args: inner };
            }
            Expr::Apply { op: Op::Mult, args }
        }
        e => e,
    }
}

/// `−(√2·(−p + q))` is `√2·(p − q)`.
fn turned_sum(e: Expr) -> Expr {
    let made = || {
        let Expr::Apply { op: Op::Neg, args } = &e else { return None };
        let Expr::Parens(p) = &args[0] else { return None };
        let Expr::Apply { op: Op::Mult, args } = p.as_ref() else { return None };
        let [front, Expr::Parens(sum)] = args.as_slice() else { return None };
        if has_sum(front) {
            return None;
        }
        let sum = match sum.as_ref() {
            Expr::Apply { op: Op::Plus, args } => match &args[0] {
                Expr::Apply { op: Op::Neg, args: p } => [p[0].clone(), args[1].clone()],
                _ => return None,
            },
            // `√2·(sin(π/4 − 1) − sin(π/4 − 2))`
            Expr::Apply { op: Op::Minus, args } if args.len() == 2 => {
                if !args.iter().all(has_waves_in) || args.iter().any(has_sum) {
                    return None;
                }
                [args[1].clone(), args[0].clone()]
            }
            _ => return None,
        };
        let sum = Expr::apply(Op::Minus, sum);
        Some(Expr::apply(Op::Mult, [front.clone(), Expr::Parens(Box::new(sum))]))
    };
    made().unwrap_or(e)
}

pub(crate) fn sum_from_behind(all: Vec<(bool, Expr)>, above: bool) -> Expr {
    let mut out: Option<Expr> = None;
    // Whether all so far are taken off; the minus is not in `out` then.
    let mut turned = false;
    let count = all.len();
    for (i, (less, e)) in all.into_iter().enumerate().rev() {
        let leads = i == 0 && count > 1;
        out = Some(match out {
            None => {
                turned = less;
                e
            }
            Some(o) if less && turned => Expr::apply(Op::Plus, [e, o]),
            Some(o) if turned => {
                turned = false;
                Expr::apply(Op::Minus, [e, paren(o)])
            }
            Some(o) if less && leads => behind(field::minus(e), o, above),
            Some(o) if less => Expr::apply(Op::Minus, [o, paren(e)]),
            Some(o) => behind(e, o, above),
        });
    }
    let out = out.unwrap_or_else(|| Expr::real("0"));
    if !turned {
        return out;
    }
    fn taken(e: Expr) -> Expr {
        match e {
            Expr::Apply { op: Op::Plus, mut args } if args.len() == 2 => {
                let b = args.remove(1);
                Expr::apply(Op::Minus, [field::minus(args.remove(0)), b])
            }
            e => field::minus(e),
        }
    }
    taken(out)
}

/// `a + b`, where `b` is a sum.
fn behind(a: Expr, b: Expr, above: bool) -> Expr {
    if field::is(&b, Op::Minus) {
        Expr::apply(Op::Plus, [a, Expr::Parens(Box::new(b))])
    } else if above {
        Expr::apply(Op::Plus, [a, b])
    } else {
        // `a + (b + (c − d))`
        field::append(a, b)
    }
}

/// `cos(2·x)`, `e^x`, `sin(x)`, `sin(2·x)` in a product.
fn products_in_order(e: Expr) -> Expr {
    match e {
        Expr::Parens(a) => Expr::Parens(Box::new(products_in_order(*a))),
        Expr::Apply { op: Op::Mult, .. } => product_in_order(e),
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(products_in_order).collect() }
        }
        e => e,
    }
}

fn product_in_order(e: Expr) -> Expr {
    fn factors(e: Expr, out: &mut Vec<Expr>) {
        match e {
            Expr::Apply { op: Op::Mult, mut args } if args.len() == 2 => {
                let b = args.remove(1);
                factors(args.remove(0), out);
                out.push(products_in_order(b));
            }
            e => out.push(products_in_order(e)),
        }
    }
    let mut all = vec![];
    factors(e, &mut all);
    // The name of a function, and its angle.
    let place = |e: &Expr| -> (u8, String, Option<Frac>) {
        let base = match e {
            Expr::Apply { op: Op::Pow, args } => match &args[0] {
                Expr::Id { name, .. } if name.base == "e" && has_name(&args[1]) => {
                    return (3, "exp".into(), None);
                }
                a => a,
            },
            e => e,
        };
        match base {
            Expr::Call { .. } if !has_name(base) => (1, String::new(), None),
            Expr::Id { .. } if has_name(base) => (2, String::new(), None),
            Expr::Call { func, args } => match func.as_ref() {
                Expr::Id { name, .. } => {
                    (3, name.base.clone(), args.first().and_then(angles::plain_value))
                }
                _ => (3, String::new(), None),
            },
            Expr::Parens(_) if has_waves_in(base) => (4, String::new(), None),
            Expr::Parens(_) => (2, String::new(), None),
            _ => (0, String::new(), None),
        }
    };
    all.sort_by(|a, b| {
        let ((p, f, x), (q, g, y)) = (place(a), place(b));
        p.cmp(&q).then(f.cmp(&g)).then_with(|| match (x, y) {
            (Some(x), Some(y)) => x.compare(&y),
            _ => std::cmp::Ordering::Equal,
        })
    });
    all.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b])).unwrap_or(Expr::Placeholder)
}

/// Whether there is any function or a power of `e`.
fn has_call(e: &Expr) -> bool {
    match e {
        Expr::Call { .. } => true,
        Expr::Apply { op: Op::Abs, .. } => true,
        Expr::Apply { op: Op::Pow, args } if has_name(&args[1]) => true,
        Expr::Apply { args, .. } => args.iter().any(has_call),
        Expr::Parens(a) => has_call(a),
        _ => false,
    }
}

/// Whether a sine or the like is in a formula.
pub(crate) fn has_waves_in(e: &Expr) -> bool {
    called(e).is_some()
        || match e {
            Expr::Parens(a) => has_waves_in(a),
            Expr::Apply { args, .. } => args.iter().any(has_waves_in),
            Expr::Matrix { items, .. } => items.iter().any(has_waves_in),
            _ => false,
        }
}

/// How sines and cosines of the same angle are shown.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(crate) enum Sines {
    /// `√2·sin(3·π/4 − x)`
    #[default]
    Word,
    /// The value of an integral: `√2·sin(π/4 − x)`.
    Integral,
    /// The same after the word `simplify`, with `3·π/4` again.
    IntegralWord,
    /// `sin(x) + cos(x)`
    Apart,
}

/// The forms that are compared, the typed one first.
fn forms(typed: &Frac, alone: bool) -> Option<Vec<Frac>> {
    let mut all: Vec<Frac> = vec![];
    let mut add = |f: Option<Frac>| {
        if let Some(f) = f
            && f.n.len() + f.d.len() <= LONGEST
            && !all.contains(&f)
        {
            all.push(f);
        }
    };
    add(Some(typed.clone()));
    let plain = quotients(typed)?;
    let has_waves = |p: &Poly| p.keys().any(|m| m.keys().any(|k| is_wave(k).is_some()));
    // `a·sin(x)² + b·cos(x)²` stays.
    let names = names(&plain);
    if !has_waves(&plain.d) {
        // A sum of waves, or a product.
        let over = Frac { n: field::number((1, 1)), d: plain.d.clone() };
        let top = Frac { n: plain.n.clone(), d: field::number((1, 1)) };
        let mut push = |f: Option<Frac>| add(f.and_then(|f| f.mul(&over)));
        push(mixed(&top.n));
        let only_cosines = alone && !names && cosine_beside(&top);
        let sums = mixed(&top.n).filter(|_| alone);
        for cosines in [true, false] {
            if cosines || !only_cosines {
                push(cosines_as_squares(&top, cosines));
                push(sums.as_ref().and_then(|f| cosines_as_squares(f, cosines)));
            }
        }
        push(exponentials(&top.n));
        for x in [Some(top.clone()), halved(&top)].into_iter().flatten() {
            for cosines in [true, false] {
                if !cosines && only_cosines {
                    continue;
                }
                let f = squares(&x, cosines);
                let short = |f: &Frac| f.n.len() == 1 || alone && f.n.len() < x.n.len();
                // `1 − cos(x)²` is `sin(x)²`, but `cos(x) − cos(x)³` stays.
                let sines =
                    |f: &Frac| f.n.len() == 1 && !f.has(&|k| matches!(k, Kernel::Fun("cos", _)));
                push(f.filter(|f| (!names || short(f)) && (cosines || alone || sines(f))));
            }
            if x.n.len() == 1 {
                push(Some(x));
            }
        }
        push(sums_apart(&top));
        return Some(all);
    }
    let small = halved(&plain)?;
    for x in [plain.clone(), small] {
        let parts = [Some(x.clone()), squares(&x, true)];
        for f in parts.into_iter().flatten() {
            let side = |p: &Poly| -> Vec<Frac> {
                let f = Frac { n: p.clone(), d: field::number((1, 1)) };
                let mut v = vec![f.clone()];
                let sines = squares(&f, false).filter(|f| f.n.len() == 1);
                v.extend([squares(&f, true), sines, mixed(p)].into_iter().flatten());
                v
            };
            for n in side(&f.n) {
                for d in side(&f.d) {
                    if let Some(x) = n.div(&d) {
                        add(Some(x));
                    }
                }
            }
        }
    }
    Some(all)
}

/// Whether it is a sum, or one over something.
fn sum_above(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Div, args } => sum_above(&args[0]),
        e => crate::simplest::is_sum(e),
    }
}

/// Whether products of a sine and a cosine came into `f`, one with a minus, or with two letters.
fn two_waves(f: &Frac, typed: &Frac) -> bool {
    let products = |f: &Frac| -> Vec<(i128, Frac)> {
        f.n.iter()
            .filter_map(|(m, r)| {
                let mut waves = m.keys().filter_map(is_wave);
                let (_, a) = waves.next()?;
                waves.next().map(|_| (r.0, a.clone()))
            })
            .collect()
    };
    let new = products(f);
    products(typed).is_empty()
        && !new.is_empty()
        && (new.iter().any(|(r, _)| *r < 0) || new.iter().any(|(_, a)| *a != new[0].1))
}

/// Whether there is `cos(a)` beside `cos(2·a)`.
fn cosine_beside(f: &Frac) -> bool {
    let has = |a: &Frac| f.has(&|k| is_wave(k) == Some(("cos", a)));
    all_angles(f).iter().any(|a| twos(a) > 0 && has(a) && a.times((1, 2)).is_some_and(|h| has(&h)))
}

/// Whether a wave is multiplied with a name.
fn names(f: &Frac) -> bool {
    f.n.keys().any(|m| {
        m.keys().any(|k| is_wave(k).is_some())
            && m.keys().any(|k| matches!(k, Kernel::Name(n) if !n.starts_with(FIRST)))
    })
}

/// Whether no angle is a multiple.
fn small_angles(f: &Frac) -> bool {
    all_angles(f).iter().all(|a| twos(a) == 0)
}

/// `sin(x)/cos(x)` is `tan(x)`, with names and numbers beside it.
fn tangents(f: &Frac) -> Option<Frac> {
    let one = |p: &Poly| -> Option<(Kernel, &'static str, Frac)> {
        let (m, _) = p.iter().next().filter(|_| p.len() == 1)?;
        let mut waves = m.iter().filter(|(k, _)| is_wave(k).is_some());
        let (k, e) = waves.next()?;
        let (g, a) = is_wave(k)?;
        (waves.next().is_none() && *e == 1).then(|| (k.clone(), g, a.clone()))
    };
    let ((k, g, a), (l, h, b)) = (one(&f.n)?, one(&f.d)?);
    let new = match (g, h) {
        ("sin", "cos") => "tan",
        ("cos", "sin") => "cot",
        ("sinh", "cosh") => "tanh",
        _ => return None,
    };
    if a != b {
        return None;
    }
    let without = |p: &Poly, k: &Kernel| -> Poly {
        p.iter()
            .map(|(m, r)| {
                let mut m = m.clone();
                m.remove(k);
                (m, *r)
            })
            .collect()
    };
    Frac::new(without(&f.n, &k), without(&f.d, &l))?.mul(&kernel(new, &a))
}

type Paired = (Poly, Vec<(Kernel, Harmonic)>);

/// Every `sin(u)` in `p` together with its `cos(u)`; `None` if one has no partner, or if there is a
/// name in front of it.
fn one_sines(p: &Poly, alone: bool, quarter: bool) -> Option<Paired> {
    let mut rest = Poly::new();
    let mut waves: Vec<(&'static str, Frac, Mono, Rat)> = vec![];
    for (m, r) in p {
        let inside: Vec<(&Kernel, i32)> =
            m.iter().filter(|(k, _)| is_wave(k).is_some()).map(|(k, e)| (k, *e)).collect();
        match inside.as_slice() {
            [] => {
                rest.insert(m.clone(), *r);
            }
            [(k, 1)] => {
                let (f, a) = is_wave(k)?;
                if !matches!(f, "sin" | "cos") {
                    return None;
                }
                let mut m = m.clone();
                m.remove(*k);
                waves.push((f, a.clone(), m, *r));
            }
            _ => return None,
        }
    }
    if waves.is_empty() {
        return Some((rest, vec![]));
    }
    let mut out = Frac { n: rest, d: field::number((1, 1)) };
    let mut all = vec![];
    while let Some((f, a, m, r)) = waves.pop() {
        let mut take = |other: &str| {
            let i = waves.iter().position(|(g, b, l, _)| {
                let same = |m: &Mono| -> Mono {
                    m.iter()
                        .filter(|(k, _)| !matches!(k, Kernel::Root(_)))
                        .map(|(k, e)| (k.clone(), *e))
                        .collect()
                };
                *g == other && *b == a && same(l) == same(&m)
            })?;
            Some(waves.remove(i))
        };
        let Some((_, _, l, q)) = take(if f == "sin" { "cos" } else { "sin" }) else {
            // Beside an integral's `sin(2·a)/2` they are still one.
            if !alone {
                return None;
            }
            let k = kernel(f, &a).mul(&Frac::new(Poly::from([(m, r)]), field::number((1, 1)))?)?;
            out = out.add(&k)?;
            continue;
        };
        // Only numbers and powers of `e` may be in front.
        let free = |k: &Kernel| match k {
            Kernel::Name(n) => {
                n.starts_with(FIRST)
                    || n.starts_with(crate::simplest::POWER)
                    || n.ends_with('\u{6}')
            }
            Kernel::Fun("exp", _) | Kernel::Root(_) => true,
            _ => false,
        };
        if !m.keys().chain(l.keys()).all(free) {
            return None;
        }
        let powers = m.keys().any(|k| !matches!(k, Kernel::Root(_)));
        let front = |m: Mono, r: Rat| Frac::new(Poly::from([(m, r)]), field::number((1, 1)));
        let (x, y) = (front(m.clone(), r)?, front(l, q)?);
        let (sin, cos) = if f == "sin" { (x, y) } else { (y, x) };
        let h = match Harmonic::of(&sin, &cos, &a, quarter && !powers) {
            Some(h) => h,
            None if powers => {
                // `e^x·(2·sin(x) + cos(x))` has complex numbers in Mathcad.
                let other = m.keys().find_map(|k| match k {
                    Kernel::Fun("exp", v) => v[0].div(&a)?.as_number(),
                    _ => None,
                });
                if other.is_none_or(|r| r.0.abs() == r.1) {
                    return None;
                }
                Harmonic::with_atan(&sin, &cos, &a)?
            }
            None => return None,
        };
        let place = h.angle.times((if h.plus { 1 } else { -1 }, 1))?;
        let mark = match (h.atan, h.plus) {
            (false, true) => "wave+",
            (false, false) => "wave-",
            (true, true) => "atan+",
            (true, false) => "atan-",
        };
        let k = Kernel::Fun(mark, vec![place]);
        out = out.add(&Frac::kernel(k.clone()).mul(&h.front)?)?;
        all.push((k, h));
    }
    if all.is_empty() {
        return Some((p.clone(), vec![]));
    }
    // Numbers below the line stay with the caller.
    let number = field::as_number(&out.d)?;
    Some((field::scale(&out.n, field::turned(number)?)?, all))
}

impl Letters<'_> {
    /// The letters as functions again.
    fn fraction(&mut self, n: &Sum, d: &Sum) -> Option<Frac> {
        let mut side = |s: &Sum| -> Option<Frac> {
            let mut out = int(0);
            for (f, r) in s {
                let mut part = Frac::number(*r);
                for (a, e) in f {
                    let Atom::Name(n) = a else { return None };
                    part = part.mul(&self.value(n)?.pow(*e)?)?;
                }
                out = out.add(&part)?;
            }
            Some(out)
        };
        let (n, d) = (side(n)?, side(d)?);
        n.div(&d)
    }

    fn value(&mut self, n: &str) -> Option<Frac> {
        let name = || Frac::kernel(Kernel::Name(n.to_owned()));
        let Some((_, e)) = self.seen.iter().find(|(x, _)| x == n) else { return Some(name()) };
        if let Some(r) = under_root(e) {
            let k = Kernel::Root(r);
            self.known.push((k.clone(), n.to_owned()));
            return Some(Frac::kernel(k));
        }
        if let Expr::Apply { op: Op::Pow, args } = e
            && matches!(&args[0], Expr::Id { name, .. } if name.base == "e")
            && let Some(a) = angles::plain_value(&args[1])
        {
            let k = Kernel::Fun("exp", vec![a]);
            self.known.push((k.clone(), n.to_owned()));
            return Some(Frac::kernel(k));
        }
        if !has_name(e)
            && called(e).is_none()
            && has_waves_in(e)
            && let Some(f) = angles::plain_waves(e)
        {
            return Some(f);
        }
        let Some((f, a)) = called(e) else { return Some(name()) };
        let of = match angles::plain_value(a) {
            Some(a) => a,
            None => {
                // `sin(ln(x))`: the argument is a letter.
                let Expr::Id { name, .. } = keep(self.seen, LAST, a.clone()) else { return None };
                Frac::kernel(Kernel::Name(name.base))
            }
        };
        let w = wave(f, &of)?;
        if w == kernel(f, &of) {
            self.known.push((Kernel::Fun(f, vec![of]), n.to_owned()));
        }
        Some(w)
    }
}

/// Whether there is a wave among the letters.
pub(crate) fn has_waves(seen: &Hidden) -> bool {
    let power = |e: &Expr| -> Option<Frac> {
        match e {
            Expr::Apply { op: Op::Pow, args } if matches!(&args[0], Expr::Id { name, .. } if name.base == "e") => {
                angles::plain_value(&args[1])
            }
            _ => None,
        }
    };
    let powers: Vec<Frac> = seen.iter().filter_map(|(_, e)| power(e)).collect();
    seen.iter().any(|(_, e)| called(e).is_some() || !has_name(e) && has_waves_in(e))
        || powers.iter().any(|a| powers.contains(&a.neg()))
}

/// Whether `cot` is the only function in `e` that the engine does not know.
pub(crate) fn only_cot(e: &Expr) -> bool {
    match e {
        Expr::Call { args, .. } if crate::is_unknown_call(e) => {
            called(e).is_some_and(|(f, _)| f == "cot") && args.iter().all(only_cot)
        }
        Expr::Call { args, .. } | Expr::Apply { args, .. } => args.iter().all(only_cot),
        Expr::Parens(a) => only_cot(a),
        _ => true,
    }
}

/// `∫…/T` and `1/T·∫…`: the integral and `T`.
fn over_a_name(e: &Expr) -> Option<(&Expr, &Expr)> {
    let integral = |e: &Expr| matches!(e, Expr::Apply { op: Op::Integral, .. });
    let name = |e: &Expr| matches!(e, Expr::Id { .. }) && has_name(e);
    fn open(e: &Expr) -> &Expr {
        if let Expr::Parens(a) = e { open(a) } else { e }
    }
    let Expr::Apply { op, args } = e else { return None };
    let [a, b] = args.as_slice() else { return None };
    let (a, b) = (open(a), open(b));
    match (op, a) {
        (Op::Div, a) if integral(a) && name(b) => Some((a, b)),
        (Op::Mult, Expr::Apply { op: Op::Div, args }) if integral(b) => {
            let one = matches!(&args[0], Expr::Real(n) if n == "1");
            (one && name(open(&args[1]))).then(|| (b, open(&args[1])))
        }
        _ => None,
    }
}

fn has_integral(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Integral, .. } => true,
        Expr::Apply { args, .. } => args.iter().any(has_integral),
        Expr::Parens(a) => has_integral(a),
        _ => false,
    }
}

/// Whether what is to be worked out in a product or fraction are integrals.
fn only_integrals(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Integral, .. } => true,
        Expr::Apply { op: Op::Mult | Op::Div | Op::Scale | Op::Neg, args } => {
            args.iter().all(only_integrals)
        }
        Expr::Parens(a) => only_integrals(a),
        e => !crate::input::has_template(e),
    }
}

impl Fricas {
    /// The value of a formula with integrals in it, `got`, as Mathcad shows it: every integral by
    /// itself in its shortest form (`−(cos(a)² + cos(a) − 2)` as `−((cos(a) − 1)·(cos(a) + 2))`).
    pub(crate) fn integrals_in_short(&mut self, e: &Expr, got: &Expr, word: bool) -> Try<Expr> {
        let has = |e: &Expr| crate::input::has_template(e);
        if !has_integral(e) {
            return Ok(None);
        }
        match e {
            Expr::Parens(a) => return self.integrals_in_short(a, got, word),
            Expr::Apply { op: Op::Integral, .. } => {}
            Expr::Apply { op: op @ (Op::Plus | Op::Minus), args } if args.len() == 2 => {
                let mut new = vec![];
                for a in args {
                    let value = self.evaluate(a, &crate::Task::Simplify)?;
                    new.push(if has(a) {
                        self.integrals_in_short(a, &value, word)?.unwrap_or(value)
                    } else {
                        value
                    });
                }
                let b = paren(new.remove(1));
                return Ok(Some(Expr::apply(*op, [new.remove(0), b])));
            }
            Expr::Apply { op: Op::Mult | Op::Div | Op::Scale | Op::Neg, .. }
                if only_integrals(e) => {}
            _ => return Ok(None),
        }
        if let Some((integral, below)) = over_a_name(e) {
            let value = self.evaluate(integral, &crate::Task::Simplify)?;
            let Some(form) = self.integrals_in_short(integral, &value, word)? else {
                return Ok(None);
            };
            return Ok(Some(match form {
                Expr::Apply { op: Op::Div, mut args } => {
                    let d = Expr::apply(Op::Mult, [args.remove(1), below.clone()]);
                    Expr::apply(Op::Div, [args.remove(0), d])
                }
                form => minus_above(match form {
                    Expr::Apply { op: Op::Neg, mut args } => {
                        let a = match args.remove(0) {
                            Expr::Parens(a) => *a,
                            a => a,
                        };
                        Expr::apply(Op::Neg, [Expr::apply(Op::Div, [a, below.clone()])])
                    }
                    form => Expr::apply(Op::Div, [form, below.clone()]),
                }),
            }));
        }
        if has(got) || !has_waves_in(e) {
            return Ok(None);
        }
        let own = match e {
            Expr::Apply { op: Op::Integral, args } => product_by_product(args),
            _ => None,
        };
        let got = own.as_ref().unwrap_or(got);
        if !has_waves_in(got) {
            return Ok(None);
        }
        let way = if word { Sines::IntegralWord } else { Sines::Integral };
        let before = std::mem::replace(&mut self.sines, way);
        let r = self.simplest(got);
        self.sines = before;
        // `(2 − a²)·cos(a)`
        Ok(r?.map(number_first))
    }
}

/// `∫ cos(x)³ dx = sin(x)·(cos(x)² + 2)/3`, `∫ sin(x)²·cos(x) dx = sin(x)³/3`.
fn power_of_wave(f: &Frac, v: &hypatia_model::Ident, indefinite: bool) -> Option<Frac> {
    let (m, r) = f.n.iter().next().filter(|_| f.n.len() == 1)?;
    let waves: Vec<(&'static str, &Frac, i32)> =
        m.iter().filter_map(|(k, e)| is_wave(k).map(|(f, a)| (f, a, *e))).collect();
    let front = m.iter().filter(|(k, _)| is_wave(k).is_none());
    let front = Poly::from([(front.map(|(k, e)| (k.clone(), *e)).collect::<Mono>(), *r)]);
    let front = Frac::new(front, f.d.clone())?;
    let name = Kernel::Name(crate::plain::sortable(v));
    if front.has(&|k| *k == name) {
        return None;
    }
    let slope = waves[..].first()?.1.coefficients(v).filter(|c| c.len() == 2)?.pop()?;
    let out = match waves.as_slice() {
        [("cos", a, 3)] => {
            let c = kernel("cos", a).pow(2)?.add(&int(2))?;
            kernel("sin", a).mul(&c)?.times((1, 3))?
        }
        [(f, a, 1), (g, b, k)] | [(g, b, k), (f, a, 1)] if indefinite && a == b && *k > 1 => {
            let sign = if *f == "cos" { 1 } else { -1 };
            kernel(g, a).pow(k + 1)?.times((sign, i128::from(*k) + 1))?
        }
        _ => return None,
    };
    out.mul(&front)?.div(&slope)
}

/// `∫` of a sum of waves, powers of the variable and of `e`, each product by itself.
fn product_by_product(args: &[Expr]) -> Option<Expr> {
    let [lo, hi, f, Expr::Id { name, .. }] = args else { return None };
    let f = quotients(&angles::plain_waves(f)?)?;
    let v = Kernel::Name(crate::plain::sortable(name));
    let below = f.d.clone();
    let has_v = |p: &Poly| Frac { n: p.clone(), d: field::number((1, 1)) }.has(&|k| *k == v);
    if has_v(&below) {
        return None;
    }
    let indefinite = matches!((lo, hi), (Expr::Placeholder, Expr::Placeholder));
    let p = mixed(&f.n)?;
    let own = power_of_wave(&f, name, indefinite);
    let known = own.is_some();
    let mut out = own.unwrap_or_else(|| int(0));
    for (m, r) in p.n.iter().filter(|_| !known) {
        let mut c = Mono::new();
        let mut power = 0;
        let mut wave_or_power: Option<Kernel> = None;
        for (k, e) in m {
            if *k == v {
                power = *e;
            } else if Frac::kernel(k.clone()).has(&|x| *x == v) {
                if *e != 1 || wave_or_power.replace(k.clone()).is_some() {
                    return None;
                }
            } else {
                c.insert(k.clone(), *e);
            }
        }
        let c = Frac::new(Poly::from([(c, *r)]), field::number((1, 1)))?;
        let part = match wave_or_power {
            None => Frac::kernel(v.clone()).pow(power + 1)?.times((1, i128::from(power) + 1))?,
            Some(Kernel::Fun(g, a)) if power == 0 => {
                let slope = a[0].coefficients(name).filter(|c| c.len() == 2)?.pop()?;
                let (new, sign) = match g {
                    "sin" => ("cos", -1),
                    "cos" => ("sin", 1),
                    "exp" => ("exp", 1),
                    _ => return None,
                };
                kernel(new, &a[0]).times((sign, 1))?.div(&slope)?
            }
            _ => return None,
        };
        out = out.add(&c.mul(&part)?)?;
    }
    let out = if known {
        out
    } else {
        out.div(&Frac::new(field::mul(&below, &p.d)?, field::number((1, 1)))?)?
    };
    let at = |x: &Expr| -> Option<Frac> {
        let x = angles::plain_value(x)?;
        let put = |a: &Frac| {
            a.map(&|k, e| if *k == v { x.pow(e) } else { Frac::kernel(k.clone()).pow(e) })
        };
        out.map(&|k, e| match k {
            k if *k == v => x.pow(e),
            Kernel::Fun("exp", a) => {
                let a = put(&a[0])?;
                if a.is_zero() { Some(int(1)) } else { Frac::call("exp", vec![a]).pow(e) }
            }
            Kernel::Fun(g, a) => match exact(g, &put(&a[0])?) {
                Some(x) => x.pow(e),
                None => wave(g, &put(&a[0])?)?.pow(e),
            },
            k => Frac::kernel(k.clone()).pow(e),
        })
    };
    let value = match (lo, hi) {
        (Expr::Placeholder, Expr::Placeholder) => out,
        _ => at(hi)?.sub(&at(lo)?)?,
    };
    rows::Writer::new(false).show(&angles::row(&value)?, false)
}

/// `cos(π/4)` is `√2/2`.
fn exact(f: &str, a: &Frac) -> Option<Frac> {
    let r = a.div(&Frac::pi())?.as_number()?;
    match f {
        "sin" => field::sin_pi(r),
        "cos" => field::cos_pi(r),
        _ => None,
    }
}

/// The value of an integral with a name in its limits, for `float`.
pub(crate) fn value_of_integral(e: &Expr) -> Option<Expr> {
    let Expr::Apply { op: Op::Integral, args } = e else { return None };
    product_by_product(args).filter(|e| has_name(e) && has_waves_in(e))
}

impl Fricas {
    /// `float` of what `simplify` made of a sine and a cosine: `-1.414·sin(x − 2.356)`.
    pub(crate) fn one_sine_floated(&mut self, e: &Expr, digits: u32) -> Try<Expr> {
        fn turned(e: &Expr) -> bool {
            match e {
                Expr::Parens(a) => turned(a),
                Expr::Call { args, .. } => {
                    called(e).is_some_and(|(f, _)| f == "sin")
                        && matches!(args.as_slice(), [Expr::Apply { op: Op::Plus | Op::Minus, args }]
                            if args.len() == 2 && !has_name(&args[0]) && has_name(&args[1])
                                && args[0].to_string().contains('π'))
                }
                Expr::Apply { op: Op::Plus | Op::Minus | Op::Mult | Op::Neg | Op::Div, args } => {
                    args.iter().any(turned)
                }
                _ => false,
            }
        }
        if !turned(e) {
            return Ok(None);
        }
        let mut number = |e: &Expr| -> Try<String> {
            Ok(match self.decimal(e, &mut Names::default(), digits)? {
                Expr::Real(s) => Some(s),
                _ => None,
            })
        };
        let mut all = vec![];
        products_of(sines_turned(e), false, &mut all);
        let mut out = vec![];
        for (mut less, e) in all {
            let (above, below) = match e {
                Expr::Apply { op: Op::Div, mut args } if !has_name(&args[1]) => {
                    let d = args.remove(1);
                    (args.remove(0), Some(d))
                }
                e => (e, None),
            };
            let mut factors = vec![];
            let mut rest = above;
            while let Expr::Apply { op: Op::Mult, mut args } = rest {
                factors.insert(0, args.remove(1));
                rest = args.remove(0);
            }
            factors.insert(0, rest);
            let (numbers, letters): (Vec<Expr>, Vec<Expr>) =
                factors.into_iter().partition(|f| !has_name(f));
            let mut front = numbers
                .into_iter()
                .reduce(|a, b| Expr::apply(Op::Mult, [a, b]))
                .unwrap_or_else(|| Expr::real("1"));
            if let Some(d) = below {
                front = Expr::apply(Op::Div, [front, d]);
            }
            let Some(front) = number(&front)? else { return Ok(None) };
            let mut shown = vec![];
            for f in letters {
                let f = match f {
                    Expr::Call { func, args } if turned_argument(&args) => {
                        let [Expr::Apply { op, args }] = args.as_slice() else { return Ok(None) };
                        // `a − π/4` or `3·π/4 + a`
                        let (name, turn) = if has_name(&args[0]) {
                            (&args[0], &args[1])
                        } else {
                            (&args[1], &args[0])
                        };
                        let (Some(turn), true) = (number(turn)?, matches!(name, Expr::Id { .. }))
                        else {
                            return Ok(None);
                        };
                        let a = Expr::apply(*op, [name.clone(), Expr::Real(turn)]);
                        Expr::Call { func, args: vec![a] }
                    }
                    f if has_waves_in(&f) || !matches!(f, Expr::Id { .. }) => return Ok(None),
                    f => f,
                };
                shown.push(f);
            }
            let first = out.is_empty();
            let mut front = front;
            if less && first && !shown.is_empty() {
                front.insert(0, '-');
                less = false;
            }
            if front != "1.0" || shown.is_empty() {
                shown.insert(0, Expr::Real(front));
            }
            let Some(e) = shown.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b])) else {
                return Ok(None);
            };
            out.push((less, e));
        }
        Ok(Some(crate::simplest::joined_terms(out)))
    }
}

/// A name and a number with `π`.
fn turned_argument(args: &[Expr]) -> bool {
    matches!(args, [Expr::Apply { op: Op::Plus | Op::Minus, args }]
        if args.len() == 2 && has_name(&args[0]) != has_name(&args[1]))
}

/// `2 − 2·cos(x)` as `√2` and `1 − cos(x)`: the number that comes out of a root.
pub(crate) fn number_out(e: &Expr) -> Option<(Expr, Expr)> {
    if !has_waves_in(e) || crate::assume::root_of_square(e).is_some() {
        return None;
    }
    let f = angles::plain_waves(e)?;
    let q = field::by(content(&f)?, field::turned(field::as_number(&f.d)?)?)?;
    // `√(2·cos(x)²)` stays.
    if q == (1, 1) || f.n.len() == 1 && f.n.keys().any(|m| m.values().any(|e| *e > 1)) {
        return None;
    }
    let show = |f: &Frac| rows::Writer::new(false).show(&angles::row(f)?, false);
    let root = Frac::number(q).root(false)?;
    Some((show(&root)?, show(&f.times(field::turned(q)?)?)?))
}
