//! `solve` for an unknown inside several logarithms or in the exponents of several numbers, as recorded from
//! Mathcad (recordings, logs.txt).

use crate::plain::{Rat, polynomial_with, rat, with_number};
use crate::radicals::coefficients;
use crate::simplest::put_in;
use crate::transcend::{as_number, function_of, gcd, id, mul, over, paren, quotient, strip, whole};
use crate::{Fricas, output, roots, system};
use hypatia_model::{Expr, Ident, Op};

/// More digits than any whole solution here needs.
const LARGEST: i128 = 1_000_000_000_000;

fn ln(e: Expr) -> Expr {
    Expr::call(output::function("ln"), [e])
}

fn e_to(e: Expr) -> Expr {
    Expr::apply(Op::Pow, [Expr::id("e"), e])
}

fn half(k: i128, e: Expr) -> Expr {
    if k == 1 { e } else { Expr::apply(Op::Div, [e, whole(k)]) }
}

/// `r^k`, if it is not too long.
fn to_the(r: Rat, k: i128) -> Option<Rat> {
    let n = u32::try_from(k.abs()).ok()?;
    let (a, b) = (r.0.checked_pow(n)?, r.1.checked_pow(n)?);
    let short = a.abs() < LARGEST && b.abs() < LARGEST;
    if k < 0 { rat(b, a) } else { rat(a, b) }.filter(|_| short)
}

fn mentions(e: &Expr, v: &Ident) -> bool {
    system::mentions(e, v)
}

/// The left and the right side; a formula alone is 0.
fn sides(e: &Expr) -> (Expr, Expr) {
    match e {
        Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
            (args[0].clone(), args[1].clone())
        }
        e => (e.clone(), whole(0)),
    }
}

/// An equation of logarithms: `Σ k·ln(p(x)) = number + ln(constant)`.
#[derive(Default)]
struct Logs {
    /// `ln` or `log`, one of them only.
    name: Option<String>,
    /// `k·ln(p)` with the unknown in `p`, as if all were on the left.
    of_unknown: Vec<(i128, Expr)>,
    /// The number on the right.
    number: Option<Rat>,
    /// `ln(3)`: its product on the right.
    constant: Option<Rat>,
    /// `ln(a)` or `b` on the right.
    letter: Option<(Expr, bool)>,
}

impl Logs {
    /// Take in `k·e`, which stands on the left.
    fn take(&mut self, e: &Expr, k: Rat, v: &Ident) -> Option<()> {
        match e {
            Expr::Parens(a) => return self.take(a, k, v),
            Expr::Apply { op: Op::Plus, args } => {
                return args.iter().try_for_each(|a| self.take(a, k, v));
            }
            Expr::Apply { op: Op::Minus, args } if args.len() == 2 => {
                self.take(&args[0], k, v)?;
                return self.take(&args[1], (-k.0, k.1), v);
            }
            Expr::Apply { op: Op::Neg, args } => return self.take(&args[0], (-k.0, k.1), v),
            Expr::Apply { op: Op::Mult | Op::Scale, args } if args.len() == 2 => {
                let (n, rest) = match (with_number(&args[0]), with_number(&args[1])) {
                    (Some(_), Some(_)) | (None, None) => return None,
                    (Some(n), None) => (n, &args[1]),
                    (None, Some(n)) => (n, &args[0]),
                };
                return self.take(rest, mul(k, n)?, v);
            }
            Expr::Call { func, args } if args.len() == 1 => {
                let name = match func.as_ref() {
                    Expr::Id { name, .. } if name.sub.is_none() => name.base.as_str(),
                    _ => return None,
                };
                if !matches!(name, "ln" | "log") || self.name.as_deref().is_some_and(|n| n != name)
                {
                    return None;
                }
                self.name = Some(name.to_owned());
                if k.1 != 1 || k.0.abs() > 6 {
                    return None;
                }
                if mentions(&args[0], v) {
                    polynomial_with(&args[0], true).filter(|s| coefficients(s, v).is_some())?;
                    self.of_unknown.push((k.0, args[0].clone()));
                    return Some(());
                }
                if let Some(c) = with_number(&args[0]).filter(|c| c.0 > 0) {
                    self.constant = Some(mul(self.constant.unwrap_or((1, 1)), to_the(c, -k.0)?)?);
                    return Some(());
                }
                let name = matches!(strip(&args[0]), Expr::Id { .. });
                if !name || self.letter.is_some() || k.0 != -1 {
                    return None;
                }
                self.letter = Some((strip(&args[0]).clone(), true));
                return Some(());
            }
            _ => {}
        }
        if let Some(n) = with_number(e) {
            let n = mul(n, (-k.0, k.1))?;
            let (a, b) = self.number.unwrap_or((0, 1));
            self.number = Some(
                rat(a.checked_mul(n.1)?.checked_add(n.0.checked_mul(b)?)?, b.checked_mul(n.1)?)
                    .or(Some((0, 1)))?,
            );
            return Some(());
        }
        let name = matches!(e, Expr::Id { name, .. } if name != v);
        if !name || self.letter.is_some() || k != (-1, 1) {
            return None;
        }
        self.letter = Some((e.clone(), false));
        Some(())
    }
}

/// `k·ln(b)`: a prime keeps its factor, `4^(2·x)` gives `ln(16)`.
fn weighted(b: i128, k: i128) -> Option<Expr> {
    let prime = (2..).take_while(|d| d * d <= b).all(|d| b % d != 0);
    Some(match k {
        1 => ln(whole(b)),
        k if prime => Expr::apply(Op::Mult, [whole(k), ln(whole(b))]),
        k => ln(whole(to_the((b, 1), k)?.0)),
    })
}

/// `ln(q)` in pieces, the larger one first: `ln(5) − ln(3)`, `−ln(5) + ln(3)`.
fn ln_of(q: Rat) -> Expr {
    let (n, d) = (ln(whole(q.0)), ln(whole(q.1)));
    match q {
        (_, 1) => n,
        (1, _) => Expr::apply(Op::Neg, [d]),
        _ if q.0 > q.1 => Expr::apply(Op::Minus, [n, d]),
        _ => Expr::apply(Op::Plus, [Expr::apply(Op::Neg, [d]), n]),
    }
}

/// Both sides as one product: `Π b^(m·x) · number · letter`, the right side below the line.
#[derive(Default)]
struct Powers {
    bases: Vec<(i128, i128)>,
    number: Option<Rat>,
    letter: Option<(Expr, i128)>,
}

impl Powers {
    fn take(&mut self, e: &Expr, k: i128, v: &Ident) -> Option<()> {
        if let Some(n) = with_number(e) {
            self.number =
                Some(mul(self.number.unwrap_or((1, 1)), to_the(n, k).filter(|n| n.0 > 0)?)?);
            return Some(());
        }
        match e {
            Expr::Parens(a) => self.take(a, k, v),
            Expr::Apply { op: Op::Mult | Op::Scale, args } => {
                args.iter().try_for_each(|a| self.take(a, k, v))
            }
            Expr::Apply { op: Op::Div, args } if args.len() == 2 => {
                self.take(&args[0], k, v)?;
                self.take(&args[1], -k, v)
            }
            Expr::Apply { op: Op::Pow, args } if args.len() == 2 && mentions(&args[1], v) => {
                let b = with_number(&args[0]).filter(|b| b.1 == 1 && b.0 > 1)?.0;
                let c =
                    coefficients(&polynomial_with(&args[1], true)?, v).filter(|c| c.len() == 2)?;
                let (n, m) = (as_number(&c[0])?, as_number(&c[1])?);
                if n.1 != 1 || m.1 != 1 || m.0.abs() > 12 {
                    return None;
                }
                self.number = Some(mul(self.number.unwrap_or((1, 1)), to_the((b, 1), k * n.0)?)?);
                match self.bases.iter_mut().find(|(a, _)| *a == b) {
                    Some((_, sum)) => *sum += k * m.0,
                    None => self.bases.push((b, k * m.0)),
                }
                Some(())
            }
            Expr::Id { name, .. } if name != v && self.letter.is_none() && name.base != "e" => {
                self.letter = Some((e.clone(), k));
                Some(())
            }
            _ => None,
        }
    }
}

impl Fricas {
    pub(crate) fn logs_and_products(
        &mut self,
        e: &Expr,
        v: &Ident,
    ) -> Option<Result<Expr, String>> {
        let all = match Self::solve_products(e, v) {
            Some(all) => Ok(Some(all)),
            None if has_logs(e, v) => self.solve_logs(e, v),
            None => return None,
        };
        all.map(|all| all.map(crate::just)).transpose()
    }

    /// `3·2^x = 5·7^x`: a product with the unknown in the exponents of different numbers on each side.
    fn solve_products(e: &Expr, v: &Ident) -> Option<Vec<Expr>> {
        let (left, right) = sides(e);
        let mut all = Powers::default();
        all.take(&left, 1, v)?;
        all.take(&right, -1, v)?;
        let [(a, m), (b, n)] = *all.bases.as_slice() else { return None };
        if m == 0 || n == 0 {
            return None;
        }
        // `whole^x = q`
        let ratio = mul(to_the((a, 1), m)?, to_the((b, 1), n)?)?;
        let q = over((1, 1), all.number.unwrap_or((1, 1)))?;
        if ratio == (1, 1) {
            return None;
        }
        if all.letter.is_none() {
            let fits = |p: i128, d: i128| matches!((to_the(ratio, p), to_the(q, d)), (Some(l), Some(r)) if l == r);
            let found = (1..=6).find_map(|d| (-12..=12).find(|p| fits(*p, d)).map(|p| (p, d)));
            if let Some((p, d)) = found {
                return Some(vec![if p == 0 { whole(0) } else { quotient(rat(p, d)?) }]);
            }
        }
        if (m > 0) == (n > 0) {
            return None;
        }
        // The larger power stands in front, below as well as above.
        let ((a, m), (b, n)) = if m > 0 { ((a, m), (b, -n)) } else { ((b, n), (a, -m)) };
        let turned = to_the((a, 1), m)?.0 < to_the((b, 1), n)?.0;
        let swapped = turned != (all.bases[0].1 < 0);
        let ((a, m), (b, n)) = if turned { ((b, n), (a, m)) } else { ((a, m), (b, n)) };
        let q = if swapped { over((1, 1), q)? } else { q };
        let below = Expr::apply(Op::Minus, [weighted(a, m)?, weighted(b, n)?]);
        let above = match all.letter {
            None => ln_of(q),
            Some((name, k)) if q == (1, 1) && k.abs() == 1 => {
                // On the left it is `1/a` on the right.
                let minus = (k > 0) != swapped;
                if minus { Expr::apply(Op::Neg, [ln(name)]) } else { ln(name) }
            }
            _ => return None,
        };
        Some(vec![Expr::apply(Op::Div, [above, below])])
    }

    /// `ln(x) + ln(x − 3) = ln(10)`, `2·ln(x) − ln(x − 2) = ln(9)`, `ln(2·x) + ln(x) = 4`.
    fn solve_logs(&mut self, e: &Expr, v: &Ident) -> Result<Option<Vec<Expr>>, String> {
        let (left, right) = sides(e);
        let mut logs = Logs::default();
        if logs.take(&left, (1, 1), v).and_then(|()| logs.take(&right, (-1, 1), v)).is_none() {
            return Ok(None);
        }
        let ten = logs.name.as_deref() == Some("log");
        let mut number = logs.number.unwrap_or((0, 1));
        let mut constant = logs.constant;
        if ten && number.0 != 0 {
            // `log(…) = 2` is a product again.
            let Some(p) = Some(number).filter(|n| n.1 == 1).and_then(|n| to_the((10, 1), n.0))
            else {
                return Ok(None);
            };
            (number, constant) = ((0, 1), mul(constant.unwrap_or((1, 1)), p));
        }
        let terms = &logs.of_unknown;
        let one = terms.len() == 1;
        if terms.is_empty() || one && constant.is_none() && terms[0].0.abs() == 1 || ten && one {
            return Ok(None);
        }
        let c = constant.unwrap_or((1, 1));
        if let Some(found) = of_one_logarithm(&logs, number, c, v) {
            return Ok(found);
        }
        // `Π p^k` on both sides.
        let mut parts: [Vec<Expr>; 2] = [vec![], vec![]];
        for (k, p) in terms {
            let p = paren(p.clone());
            let power = if k.abs() == 1 { p } else { Expr::apply(Op::Pow, [p, whole(k.abs())]) };
            parts[usize::from(*k < 0)].push(power);
        }
        let quotients = !parts[1].is_empty();
        if (number.0 != 0 || logs.letter.is_some()) && quotients {
            return Ok(None);
        }
        parts[0].push(whole(c.1));
        parts[1].push(whole(c.0));
        match &logs.letter {
            _ if number.0 != 0 && logs.letter.is_some() => return Ok(None),
            Some((a, true)) => parts[1].push(a.clone()),
            Some((b, false)) => parts[1].push(e_to(b.clone())),
            None if number.0 != 0 => parts[1].push(e_to(quotient(number))),
            None => {}
        }
        let product = |all: &[Expr]| {
            all.iter().cloned().reduce(|a, b| Expr::apply(Op::Mult, [a, b])).unwrap_or(whole(1))
        };
        let [above, below] = &parts;
        let equation = Expr::apply(Op::Equal, [product(above), product(below)]);
        let mut all = self.values(&equation, &id(v))?;
        // One logarithm alone keeps the usual order.
        if !(one && terms[0].0 == 1) {
            all.reverse();
        }
        let differences = [with_quotient(&left), with_quotient(&right)];
        let zero =
            Expr::apply(Op::Minus, [paren(differences[0].clone()), paren(differences[1].clone())]);
        let solves = |x: &Expr| {
            let y = roots::number(&put_in(&zero, &[(id(v), paren(x.clone()))]));
            y.is_some_and(|y| y.re.hypot(y.im) < 1e-9)
        };
        if logs.letter.is_none() {
            all.retain(solves);
        }
        if all.is_empty() {
            return Err("Keine Lösung gefunden.".into());
        }
        // Mathcad gives fractions as decimals here.
        let shown = all.into_iter().map(|x| match with_number(&x) {
            Some(r) if r.1 != 1 && constant.is_some() => self.as_decimal(&x),
            _ => Ok(x),
        });
        shown.collect::<Result<_, _>>().map(Some)
    }
}

/// `ln(a) − ln(b)` as `ln(a/b)`: with it Mathcad checks its solutions.
fn with_quotient(e: &Expr) -> Expr {
    fn inside(e: &Expr) -> Option<(&Expr, &Expr)> {
        match strip(e) {
            Expr::Call { func, args } if args.len() == 1 => Some((func.as_ref(), &args[0])),
            _ => None,
        }
    }
    if let Expr::Apply { op: Op::Minus, args } = strip(e)
        && let [a, b] = args.as_slice()
        && let (Some((f, a)), Some((g, b))) = (inside(a), inside(b))
        && f == g
    {
        return Expr::call(f.clone(), [Expr::apply(Op::Div, [a.clone(), b.clone()])]);
    }
    e.clone()
}

/// All logarithms of multiples of the unknown, or one alone: `Some(None)` where the usual way gives what
/// Mathcad does.
#[allow(clippy::option_option)]
fn of_one_logarithm(logs: &Logs, number: Rat, c: Rat, v: &Ident) -> Option<Option<Vec<Expr>>> {
    if logs.letter.is_some() {
        return (logs.of_unknown.len() == 1).then_some(None);
    }
    // `p = a·x + b` of each
    let linear = |p: &Expr| -> Option<(Rat, Rat)> {
        let c = coefficients(&polynomial_with(p, true)?, v).filter(|c| c.len() == 2)?;
        Some((as_number(&c[1])?, as_number(&c[0])?))
    };
    let all: Vec<(i128, Rat, Rat)> = logs
        .of_unknown
        .iter()
        .map(|(k, p)| linear(p).map(|(a, b)| (*k, a, b)))
        .collect::<Option<_>>()
        .unwrap_or_default();
    let k: i128 = all.iter().map(|t| t.0).sum();
    let times = all.iter().try_fold((1, 1), |r, t| mul(r, to_the(t.1, t.0)?))?;
    if let [(k, (1, 1), b)] = all[..]
        && k.abs() > 1
        && b.0 != 0
    {
        // `2·ln(x − 1) = ln(4)`
        let up = if number.0 == 0 { ln_of(to_the(c, k.signum())?) } else { quotient(number) };
        if number.0 != 0 && (c != (1, 1) || k < 0) {
            return Some(None);
        }
        let first = e_to(half(k.abs(), up));
        let sign = if b.0 < 0 { Op::Plus } else { Op::Minus };
        return Some(Some(vec![Expr::apply(sign, [first, quotient((b.0.abs(), b.1))])]));
    }
    if all.is_empty() || all.iter().any(|t| t.2.0 != 0) || k <= 0 || times.0 <= 0 {
        return None;
    }
    let one = all.len() == 1;
    if one && k > 1 && logs.constant.is_none() {
        return Some(None);
    }
    // `k·ln(x) = number + ln(c/times)`
    let c = over(c, times)?;
    if number.0 == 0 {
        // A plain product if there is one: `ln(x) + 2·ln(3) = ln(4)`.
        return if k == 1 {
            None
        } else if c == (1, 1) {
            Some(Some(vec![whole(1)]))
        } else {
            Some(Some(vec![e_to(half(k, ln_of(c)))]))
        };
    }
    if k == 1 {
        // `ln(x) − ln(3) = 2` is `e^(ln(3) + 2)`, `ln(x) + ln(2) = 3` is `e³/2`.
        return Some(
            (c.0 == 1 && c.1 != 1)
                .then(|| vec![Expr::apply(Op::Div, [e_to(quotient(number)), whole(c.1)])]),
        );
    }
    if c == (1, 1) {
        let g = gcd(number.0, number.1 * k).max(1);
        return Some(Some(vec![e_to(quotient((number.0 / g, number.1 * k / g)))]));
    }
    if number.0 > 0 && number.1 == 1 {
        let over = Expr::apply(Op::Minus, [ln_of(over((1, 1), c)?), whole(number.0)]);
        return Some(Some(vec![Expr::apply(Op::Div, [whole(1), e_to(half(k, over))])]));
    }
    Some(None)
}

fn has_logs(e: &Expr, v: &Ident) -> bool {
    match e {
        Expr::Call { .. } => function_of(e, v).is_some_and(|(f, _)| matches!(f, "ln" | "log")),
        Expr::Parens(a) => has_logs(a, v),
        Expr::Apply { args, .. } => args.iter().any(|a| has_logs(a, v)),
        _ => false,
    }
}
