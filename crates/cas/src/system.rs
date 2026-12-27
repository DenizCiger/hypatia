//! Several equations, `solve, x, y`: one row per solution, one column per name, as recorded from Mathcad
//! (recordings, systems.txt).

use crate::output::{self, root_taken_off, solution_order};
use crate::pairs;
use crate::plain::{self, Rat, Sum, polynomial_with, rat, with_number};
use crate::radicals;
use crate::roots::{number, real};
use crate::simplest::{has_name, put_in};
use crate::transcend::exact;
use crate::{DIGITS, Fricas, Names, Task, in_order, tidy_roots};
use hypatia_model::{Expr, Ident, Op};
use std::cmp::Ordering;

/// Values for the names, in their order.
type Row = Vec<Expr>;

fn name_of(v: &Ident) -> Expr {
    Expr::Id { name: v.clone(), label: None, contextual: false }
}

pub(crate) fn mentions(e: &Expr, v: &Ident) -> bool {
    match e {
        Expr::Id { name, .. } => name == v,
        Expr::Parens(a) => mentions(a, v),
        Expr::Apply { args, .. } => args.iter().any(|a| mentions(a, v)),
        Expr::Call { func, args } => mentions(func, v) || args.iter().any(|a| mentions(a, v)),
        _ => false,
    }
}

/// FriCAS's free choices `%A`, `%B`, … as 0, which is what Mathcad takes for them. True if there were any.
fn without_choices(s: &str) -> (String, bool) {
    let mut out = String::new();
    let mut found = false;
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        let (before, from) = rest.split_at(i);
        out.push_str(before);
        let letters = from[1..].chars().take_while(char::is_ascii_uppercase).count();
        if letters == 0 {
            out.push('%');
        } else {
            out.push('0');
            found = true;
        }
        rest = &from[1 + letters..];
    }
    out.push_str(rest);
    (out, found)
}

/// Whether `v` is in `e` with another power than 0.
fn appears(e: &Expr, v: &Ident) -> bool {
    mentions(&without_powers(e), v)
}

/// `x^0` as 1 and `x^1` as `x`.
fn without_powers(e: &Expr) -> Expr {
    let all = |v: &[Expr]| v.iter().map(without_powers).collect::<Vec<_>>();
    match e {
        Expr::Apply { op: Op::Pow, args } if args.len() == 2 => match &args[1] {
            Expr::Real(k) if k == "0" => Expr::real("1"),
            Expr::Real(k) if k == "1" => without_powers(&args[0]),
            k => Expr::apply(Op::Pow, [without_powers(&args[0]), without_powers(k)]),
        },
        Expr::Parens(a) => Expr::Parens(Box::new(without_powers(a))),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
        e => e.clone(),
    }
}

/// Whether the unknown `v` is in an exponent, or in a function.
fn above(e: &Expr, v: &Ident) -> bool {
    match e {
        Expr::Parens(a) => above(a, v),
        Expr::Call { args, .. } => args.iter().any(|a| mentions(a, v)),
        Expr::Apply { op: Op::Pow, args } if args.len() == 2 => {
            mentions(&args[1], v) || above(&args[0], v)
        }
        Expr::Apply { args, .. } => args.iter().any(|a| above(a, v)),
        _ => false,
    }
}

/// Whether the values fit into the equations; not known counts as yes.
fn fits(eqs: &[Expr], vars: &[Ident], row: &Row) -> bool {
    // `e^(ln(−1) + 1)` is a real number, without the rest of the working out.
    let value = |x: &Expr| {
        let x = match real(x) {
            Some(r) if r < 0.0 => Expr::apply(Op::Neg, [Expr::Real(format!("{:?}", -r))]),
            Some(r) => Expr::Real(format!("{r:?}")),
            None => x.clone(),
        };
        Expr::Parens(Box::new(x))
    };
    let pairs: Vec<(Expr, Expr)> = vars.iter().map(name_of).zip(row.iter().map(value)).collect();
    eqs.iter().all(|e| {
        let Expr::Apply { op: Op::Equal, args } = e else { return true };
        let [a, b] = args.as_slice() else { return true };
        let (Some(a), Some(b)) = (number(&put_in(a, &pairs)), number(&put_in(b, &pairs))) else {
            return true;
        };
        let size = a.re.abs().max(a.im.abs()).max(b.re.abs()).max(b.im.abs()).max(1.0);
        (a.re - b.re).abs().max((a.im - b.im).abs()) <= 1e-6 * size
    })
}

/// Complex numbers that go together, `y = 2·x`: of these Mathcad has the one with the minus first, but
/// not if one of them has no real part.
fn together(row: &Row) -> bool {
    fn is_sum(e: &Expr) -> bool {
        match e {
            Expr::Parens(a) => is_sum(a),
            Expr::Apply { op: Op::Div, args } => args.first().is_some_and(is_sum),
            Expr::Apply { op: Op::Plus | Op::Minus, args } => args.len() == 2,
            _ => false,
        }
    }
    let mut complex = row.iter().filter(|x| solution_order(x) != 0);
    let Some(first) = complex.next() else { return false };
    let order = solution_order(first);
    row.len() > 1 && is_sum(first) && complex.all(|x| solution_order(x) == order && is_sum(x))
}

/// Every way to take one of each.
fn combined(columns: &[Vec<Expr>]) -> Vec<Row> {
    columns.iter().fold(vec![vec![]], |rows: Vec<Row>, column| {
        let longer = |row: &Row| {
            let row = row.clone();
            column.iter().map(move |x| row.iter().cloned().chain([x.clone()]).collect())
        };
        rows.iter().flat_map(longer).collect()
    })
}

fn as_matrix(rows: &[Row], cols: usize) -> Expr {
    let items = (0..cols).flat_map(|c| rows.iter().map(move |r| r[c].clone())).collect();
    Expr::Matrix { rows: rows.len(), cols, items }
}

/// `x` as a fraction with a small denominator, if it is one.
fn small_fraction(x: f64) -> Option<Rat> {
    (1..=5000i128).find_map(|d| {
        let n = x * d as f64;
        ((n - n.round()).abs() < 1e-9 * n.abs().max(1.0)).then(|| rat(n.round() as i128, d))?
    })
}

/// Where a solution that is a number goes in a system with decimals: by the factor of the polynomial it
/// comes from, those of a higher degree and with larger coefficients first.
fn place_of(all: &[hypatia_eval::Cx], i: usize) -> Option<(i32, [f64; 3], f64)> {
    let x = all[i];
    if x.im.abs() < 1e-14
        && let Some((n, d)) = small_fraction(x.re)
    {
        return Some((-1, [-(d as f64), n as f64, 0.0], 0.0));
    }
    // The other root of `x² − s·x + p`.
    let (s, p) = all.iter().enumerate().find_map(|(j, y)| {
        let im = x.im + y.im;
        if i == j || im.abs() > 1e-12 {
            return None;
        }
        Some((small_fraction(x.re + y.re)?, small_fraction(x.re * y.re - x.im * y.im)?))
    })?;
    let lead = s.1 / crate::simplest::gcd(s.1, p.1) * p.1;
    let (b, c) = (-(s.0 * lead / s.1), p.0 * lead / p.1);
    let key = [-(lead as f64), -(b as f64), -(c as f64)];
    // With a 2 in front of the square the larger one is first; of complex ones that with the minus.
    let own = if x.im != 0.0 {
        x.im
    } else if lead == 2 {
        -x.re
    } else {
        x.re
    };
    Some((-2, key, own))
}

/// Two real solutions that are no fractions: by `1/y` of the last unknown, the larger one first.
fn by_the_last(rows: &[Row]) -> Option<Vec<usize>> {
    let [a, b] = rows else { return None };
    let of = |r: &Row| -> Option<f64> {
        let x = number(r.last()?)?;
        (x.im.abs() < 1e-14 && x.re != 0.0 && small_fraction(x.re).is_none()).then_some(1.0 / x.re)
    };
    let (a, b) = (of(a)?, of(b)?);
    (a != b).then(|| if a > b { vec![0, 1] } else { vec![1, 0] })
}

/// A cubic with one solution that is a fraction, in two unknowns: that one, then those with the minus and the plus.
fn fraction_first<'a>(rows: impl Iterator<Item = &'a Row>) -> Option<Vec<usize>> {
    let rows: Vec<&Row> = rows.collect();
    if rows.len() != 3 || rows[0].len() != 2 {
        return None;
    }
    let mut all = vec![];
    for (i, row) in rows.iter().enumerate() {
        let x = number(&row[1])?;
        let fraction = with_number(&row[1]).is_some();
        // `√3·i` alone goes before `−√3·i`.
        let im = if x.re.abs() < 1e-14 { -x.im } else { x.im };
        all.push((!fraction, im, x.re, i));
    }
    all.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let one = !all[0].0 && all[1].0 && all[2].0;
    one.then(|| all.into_iter().map(|x| x.3).collect())
}

/// How two values of the same name are ordered: larger numbers first, then complex ones, those with a
/// positive imaginary part before the others.
#[derive(Debug, PartialEq, PartialOrd)]
enum Rank {
    Real(f64),
    Other(u8, bool),
}

const NONE: &str = "Keine Lösung gefunden.";

/// `√(−3/2)`, also with a minus before it: `3/2` under a root.
fn square_root_of_minus(e: &Expr) -> Option<Expr> {
    match e {
        Expr::Parens(a) => square_root_of_minus(a),
        Expr::Apply { op: Op::Neg, args } => square_root_of_minus(&args[0]),
        Expr::Apply { op: Op::Sqrt, args } => {
            let (n, d) = with_number(&args[0]).filter(|r| r.0 < 0)?;
            let below =
                Expr::apply(Op::Div, [Expr::real((-n).to_string()), Expr::real(d.to_string())]);
            Some(Expr::apply(Op::Sqrt, [below]))
        }
        _ => None,
    }
}

fn plain_decimal((n, d): Rat) -> Option<Expr> {
    (d == 1).then(|| {
        let size = Expr::real(format!("{}.0", n.unsigned_abs()));
        if n < 0 { Expr::apply(Op::Neg, [size]) } else { size }
    })
}

/// `c·a^p = A` with `c·a^q = B`, and `y = k·x` with `x^n = c`: everything comes from one `n`-th root.
fn by_power(eqs: &[Expr], vars: &[Ident]) -> Option<Vec<Row>> {
    /// A product of the unknowns with its number.
    type Product = (Vec<i32>, Rat);
    let ids: Vec<Expr> = vars.iter().map(name_of).collect();
    let mut known: Vec<Option<Rat>> = vec![None; vars.len()];
    let mut left: Vec<Expr> = eqs.iter().map(without_powers).collect();
    let quotient = |a: Rat, b: Rat| rat(a.0.checked_mul(b.1)?, a.1.checked_mul(b.0)?);
    // What two terms of an equation say: a product of powers is a number.
    let says = |e: &Expr| -> Option<Product> {
        let s: Sum = radicals::as_zero(e)?;
        let atoms: Vec<_> = ids
            .iter()
            .map(|x| polynomial_with(x, true)?.keys().next()?.keys().next().cloned())
            .collect::<Option<_>>()?;
        let mut terms = s.iter();
        let ((f, a), (g, b), None) = (terms.next()?, terms.next()?, terms.next()) else {
            return None;
        };
        if f.keys().chain(g.keys()).any(|x| !atoms.contains(x)) {
            return None;
        }
        let powers: Vec<i32> = atoms
            .iter()
            .map(|x| f.get(x).copied().unwrap_or(0) - g.get(x).copied().unwrap_or(0))
            .collect();
        let (powers, r): (Vec<i32>, _) = (powers, quotient((-b.0, b.1), *a)?);
        Some(if powers.iter().sum::<i32>() < 0 {
            (powers.iter().map(|p| -p).collect(), quotient((1, 1), r)?)
        } else {
            (powers, r)
        })
    };
    // Numbers first: `c = 100`.
    for _ in 0..vars.len() {
        let mut open = vec![];
        for e in left {
            let (powers, r) = says(&e)?;
            let used: Vec<usize> = (0..vars.len()).filter(|i| powers[*i] != 0).collect();
            match used.as_slice() {
                [i] if powers[*i].abs() == 1 && known[*i].is_none() => {
                    known[*i] = Some(if powers[*i] > 0 { r } else { quotient((1, 1), r)? });
                }
                _ => open.push(e),
            }
        }
        let pairs: Vec<(Expr, Expr)> = ids
            .iter()
            .zip(&known)
            .filter_map(|(x, r)| {
                Some((x.clone(), plain::show(&Sum::from([(plain::Factors::new(), (*r)?)]))?))
            })
            .collect();
        left = open.iter().map(|e| put_in(e, &pairs)).collect();
    }
    let says: Vec<Product> = left.iter().map(says).collect::<Option<_>>()?;
    let open: Vec<usize> = (0..vars.len()).filter(|i| known[*i].is_none()).collect();
    // The unknown that is a root, its power and that power's value; the other one as `k·x^m`.
    let (root, n, c, other) = match (open.as_slice(), says.as_slice()) {
        ([i], [(p, r)]) => (*i, p[*i], *r, None),
        ([i, j], [a, b]) => {
            // The last unknown is the cube root, the other one follows: `x = k·y^m`.
            let to = |r: Rat, k: i32| -> Option<Rat> {
                let r = if k < 0 { quotient((1, 1), r)? } else { r };
                rat(r.0.checked_pow(k.unsigned_abs())?, r.1.checked_pow(k.unsigned_abs())?)
            };
            // `x^u·y^v` from the two equations to these powers.
            let joined = |p: i32, q: i32| -> Option<Product> {
                let powers = [*i, *j].map(|x| a.0[x] * p + b.0[x] * q).to_vec();
                let r = quotient(to(a.1, p)?, to(b.1, -q)?)?;
                Some((powers, r))
            };
            let cube = || -> Option<(Rat, Rat, i32)> {
                let (y, c) = joined(-b.0[*i], a.0[*i])?;
                let c = match y[1] {
                    3 => c,
                    -3 => quotient((1, 1), c)?,
                    _ => return None,
                };
                let pairs = (-3..=3).flat_map(|p| (-3..=3).map(move |q| (p, q)));
                let (x, k) = pairs.filter_map(|(p, q)| joined(p, q)).find(|(x, _)| x[0] == 1)?;
                Some((c, k, -x[1]))
            };
            if let Some((c, k, m)) = cube()
                && let Some(first) = radicals::of_a_cube(c, k, m)
                && let Some(second) = radicals::of_a_cube(c, (1, 1), 1)
            {
                let number = |r: Rat| plain::show(&Sum::from([(plain::Factors::new(), r)]));
                let row = |n: usize| -> Option<Row> {
                    (0..vars.len())
                        .map(|v| match known[v] {
                            Some(r) => number(r),
                            None if v == *i => first.get(n).cloned(),
                            None => second.get(n).cloned(),
                        })
                        .collect()
                };
                return (0..3).map(row).collect();
            }
            let higher = || -> Option<Vec<[Expr; 2]>> {
                let (y, c) = joined(-b.0[*i], a.0[*i])?;
                let c = if y[1] < 0 { quotient((1, 1), c)? } else { c };
                let pairs = (-3..=3).flat_map(|p| (-3..=3).map(move |q| (p, q)));
                let (x, k) = pairs.filter_map(|(p, q)| joined(p, q)).find(|(x, _)| x[0] == 1)?;
                pairs::of_a_power(y[1].abs(), c, k, -x[1])
            };
            if vars.len() == 2
                && let Some(rows) = higher()
            {
                return Some(rows.into_iter().map(Vec::from).collect());
            }
            let alone = |(p, _): &Product| match (p[*i], p[*j]) {
                (k, 0) => Some((*i, *j, k)),
                (0, k) => Some((*j, *i, k)),
                _ => None,
            };
            if let Some(((x, y, n), one, two)) =
                alone(a).map(|w| (w, a, b)).or_else(|| alone(b).map(|w| (w, b, a)))
            {
                // `y^s·x^m = r`
                let (s, m) = (two.0[y], two.0[x]);
                let k = if s == 1 { two.1 } else { quotient((1, 1), two.1)? };
                if s.abs() != 1 {
                    return None;
                }
                (x, n, one.1, Some((y, k, -m * s)))
            } else {
                // `c·a^p = A`, `c·a^q = B`
                let (y, x) = if a.0[*i] == 1 && b.0[*i] == 1 {
                    (*i, *j)
                } else if a.0[*j] == 1 && b.0[*j] == 1 {
                    (*j, *i)
                } else {
                    return None;
                };
                let (low, high) = if a.0[x] < b.0[x] { (a, b) } else { (b, a) };
                (x, high.0[x] - low.0[x], quotient(high.1, low.1)?, Some((y, low.1, -low.0[x])))
            }
        }
        _ => return None,
    };
    let (n, c) = if n < 0 { (-n, quotient((1, 1), c)?) } else { (n, c) };
    let n = u32::try_from(n).ok().filter(|n| *n > 2)?;
    let mut columns: Vec<Option<Vec<Expr>>> = vec![None; vars.len()];
    columns[root] = Some(radicals::in_a_system(n, c, (1, 1), false)?);
    if let Some((y, k, m)) = other {
        columns[y] = Some(match m {
            1 | -1 => radicals::in_a_system(n, c, k, m < 0)?,
            _ => return None,
        });
    }
    let row = |i: usize| -> Option<Row> {
        let one = |(all, r): (&Option<Vec<Expr>>, &Option<Rat>)| match all {
            Some(all) => all.get(i).cloned(),
            None => plain::show(&Sum::from([(plain::Factors::new(), (*r)?)])),
        };
        columns.iter().zip(&known).map(one).collect()
    };
    (0..n as usize).map(row).collect()
}

impl Fricas {
    pub(crate) fn solve_all(&mut self, expr: &Expr, vars: &[Ident]) -> Result<Expr, String> {
        let equations = match expr {
            Expr::Matrix { items, .. } => items.clone(),
            e => vec![e.clone()],
        };
        for e in &equations {
            if matches!(e, Expr::Placeholder) {
                return Err("Hier fehlt noch etwas (leerer Platzhalter).".into());
            }
            if matches!(e, Expr::Apply { op: Op::NotEqual, .. }) {
                return Err("solve: ≠ geht in Gleichungssystemen nicht.".into());
            }
        }
        if equations.iter().any(crate::inequality::is_inequality) {
            return self.system_with_inequalities(&equations, vars);
        }
        let decimal = equations.iter().any(|e| self.has_decimal(e));
        if vars.len() > 1 {
            if let Some(e) = self.one_unknown_each(&equations, vars, decimal)? {
                return Ok(e);
            }
            if !decimal {
                let rows = by_power(&equations, vars).or_else(|| pairs::solve(&equations, vars));
                if let Some(rows) = rows {
                    return Ok(as_matrix(&rows, vars.len()));
                }
            } else if let Some(rows) = self.powers_with_decimals(&equations, vars)? {
                return Ok(as_matrix(&rows, vars.len()));
            }
        }
        // Both names in each equation, one of them in an exponent or a function: nothing for FriCAS's own
        // solver, which may take very long.
        let functions = vars.len() == 2
            && equations.iter().all(|e| vars.iter().all(|v| appears(e, v)))
            && equations.iter().any(|e| vars.iter().any(|v| above(e, v)));
        let mut angles = false;
        for e in &equations {
            let mut own = vars.iter().filter(|v| mentions(e, v));
            if let (Some(v), None) = (own.next(), own.next()) {
                angles |= self.solve_angles(e, v)?.is_some();
            }
        }
        if angles && !decimal {
            let rows = self.one_by_one(&equations, vars, 0)?;
            if !rows.is_empty() {
                return Ok(as_matrix(&rows, vars.len()));
            }
        }
        let mut rows = None;
        let mut slow = None;
        for how in ["solve", "radicalSolve"] {
            if functions {
                break;
            }
            match self.system(how, &equations, vars) {
                Ok(r) if !r.is_empty() => {
                    rows = Some(r);
                    break;
                }
                Err(e) if e.contains("Zeit") => slow = Some(e),
                _ => {}
            }
        }
        let mut rows = match (rows, slow) {
            (Some(r), _) => r,
            (None, Some(e)) => return Err(e),
            // FriCAS says nothing about `ln(x) = y`: one equation after the other.
            (None, None) if functions => self.one_by_one(&equations, vars, 0).unwrap_or_default(),
            (None, None) => self.one_by_one(&equations, vars, 0)?,
        };
        rows.retain(|row| !functions || fits(&equations, vars, row));
        if rows.is_empty() {
            return match self.numbers_that_solve(&equations, vars)? {
                Some(row) => Ok(as_matrix(&[row], vars.len())),
                None => Err("Keine Lösung gefunden.".into()),
            };
        }
        // FriCAS takes `ln(x) + ln(y) = 2` for `ln(x·y) = 2`: what does not fit is none.
        rows.retain(|row| fits(&equations, vars, row));
        // `x·e^k = 1, x·e^(2·k) = 3`: no equation has one unknown alone, or without a power.
        let is_coupled = |e: &Expr| {
            vars.iter().filter(|v| mentions(e, v)).count() > 1 && vars.iter().any(|v| above(e, v))
        };
        let mut coupled = equations.iter().all(is_coupled);
        if coupled {
            // `c·e^(k·0) = 100` is one about `c` alone.
            for e in &equations {
                coupled &= self.evaluate(e, &Task::SimplifyWord).is_ok_and(|e| is_coupled(&e));
            }
        }
        if coupled {
            rows.retain(|row| row.iter().all(|x| has_name(x) || real(x).is_some()));
        }
        if rows.is_empty() {
            return Err("Keine Lösung gefunden.".into());
        }
        let by_factors = if decimal && !coupled { self.places(&rows) } else { None };
        let by_last = if decimal && !coupled { by_the_last(&rows) } else { None };
        let decimal = coupled || decimal;
        let mut ranked: Vec<(Vec<Rank>, Row)> = vec![];
        for row in &mut rows {
            let mut ranks = vec![];
            let minus_first = together(row);
            for v in row.iter_mut() {
                ranks.push(match self.value(v)? {
                    Some(x) => Rank::Real(-x),
                    None => {
                        let order = match solution_order(v) {
                            1 if minus_first => 2,
                            2 if minus_first => 1,
                            n => n,
                        };
                        Rank::Other(order, root_taken_off(v))
                    }
                });
                if decimal && let Some(x) = square_root_of_minus(v) {
                    let shown = self.decimal(&x, &mut Names::default(), DIGITS)?;
                    let Expr::Real(size) = shown else { return Err(NONE.into()) };
                    let i = Expr::Real(format!("{size}i"));
                    let minus = matches!(v, Expr::Apply { op: Op::Neg, .. });
                    *v = if minus { Expr::apply(Op::Neg, [i]) } else { i };
                } else if decimal {
                    *v = match self.decimal(v, &mut Names::default(), crate::DIGITS)? {
                        Expr::Real(s) => Expr::Real(s),
                        v => self.evaluate(&v, &Task::Simplify)?,
                    };
                }
            }
            ranked.push((ranks, std::mem::take(row)));
        }
        if let Some(order) = by_last {
            ranked = order.into_iter().map(|i| std::mem::take(&mut ranked[i])).collect();
        } else if let Some(places) = by_factors {
            let mut all: Vec<_> = places.into_iter().zip(ranked).collect();
            all.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
            ranked = all.into_iter().map(|(_, r)| r).collect();
        } else {
            ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
        }
        if !decimal && let Some(order) = fraction_first(ranked.iter().map(|r| &r.1)) {
            ranked = order.into_iter().map(|i| std::mem::take(&mut ranked[i])).collect();
        }
        ranked.dedup_by(|a, b| a.1 == b.1);
        if let ([(_, row)], [_]) = (ranked.as_mut_slice(), vars) {
            return row.pop().ok_or_else(|| "Keine Lösung gefunden.".into());
        }
        let rows: Vec<Row> = ranked.into_iter().map(|(_, r)| r).collect();
        Ok(as_matrix(&rows, vars.len()))
    }

    /// `c·a⁰ = 100.0, c·a⁵ = 50`: numbers for the roots, in the order Mathcad has for each degree.
    fn powers_with_decimals(
        &mut self,
        eqs: &[Expr],
        vars: &[Ident],
    ) -> Result<Option<Vec<Row>>, String> {
        let exact: Vec<Expr> = eqs.iter().map(exact).collect();
        let Some(rows) = by_power(&exact, vars) else { return Ok(None) };
        // By the angle of the last unknown: 0, then once around.
        let mut all = vec![];
        for row in rows {
            let Some(x) = row.last().and_then(number) else { return Ok(None) };
            let turn = x.im.atan2(x.re) / std::f64::consts::TAU;
            all.push(((turn + 1.0 + 1e-9).fract(), x.re * x.re - x.im * x.im, row));
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        // `y⁴ = 64` is `y² = −8` and `y² = 8`.
        let square = all.len() == 4 && small_fraction(all[0].1).is_some();
        let rows: Vec<Row> = all.into_iter().map(|x| x.2).collect();
        let order: &[usize] = match rows.len() {
            4 if square => &[3, 1, 0, 2],
            3 => &[0, 2, 1],
            4 => &[0, 2, 3, 1],
            5 => &[0, 3, 4, 1, 2],
            6 => &[4, 5, 2, 1, 0, 3],
            7 => &[0, 4, 6, 5, 2, 1, 3],
            _ => return Ok(None),
        };
        let mut out = vec![];
        for i in order {
            let mut row = vec![];
            for x in &rows[*i] {
                let x = self.decimal(x, &mut Names::default(), DIGITS)?;
                row.push(with_number(&x).and_then(plain_decimal).unwrap_or(x));
            }
            out.push(row);
        }
        Ok(Some(out))
    }

    /// The places of the rows by the first name that differs in them.
    fn places(&mut self, rows: &[Row]) -> Option<Vec<(i32, [f64; 3], f64)>> {
        let column =
            (0..rows.first()?.len()).find(|c| rows.iter().any(|r| r[*c] != rows[0][*c]))?;
        let all: Vec<_> = rows.iter().map(|r| number(&r[column])).collect::<Option<_>>()?;
        (0..all.len()).map(|i| place_of(&all, i)).collect()
    }

    /// `x² = 4, y = 1`: every equation by itself, each solution with each.
    fn one_unknown_each(
        &mut self,
        eqs: &[Expr],
        vars: &[Ident],
        decimal: bool,
    ) -> Result<Option<Expr>, String> {
        if eqs.len() != vars.len() {
            return Ok(None);
        }
        let mut columns = vec![];
        for v in vars {
            let mut own = eqs.iter().filter(|e| mentions(e, v));
            let (Some(e), None) = (own.next(), own.next()) else { return Ok(None) };
            if vars.iter().any(|w| w != v && mentions(e, w)) {
                return Ok(None);
            }
            let e = if decimal { exact(e) } else { e.clone() };
            let mut all = match self.evaluate(&e, &Task::Solve(Some(v.clone())))? {
                Expr::Sequence(all) => all,
                one => vec![one],
            };
            if decimal {
                if all.len() == 2
                    && all.iter().all(|x| with_number(x).is_none() && real(x).is_some())
                {
                    all.reverse();
                }
                for x in &mut all {
                    *x = self.decimal(x, &mut Names::default(), DIGITS)?;
                    if let Some(r) = with_number(x) {
                        *x = plain_decimal(r).unwrap_or_else(|| x.clone());
                    }
                }
            }
            columns.push(all);
        }
        Ok(Some(as_matrix(&combined(&columns), vars.len())))
    }

    /// Two equations without a formula for their solutions: one name put into the other equation, and
    /// a number looked for there.
    fn numbers_that_solve(&mut self, eqs: &[Expr], vars: &[Ident]) -> Result<Option<Row>, String> {
        let ([_, _], [_, _]) = (eqs, vars) else { return Ok(None) };
        let others = |e: &Expr| {
            let mut names = Names::default();
            vars.iter().for_each(|v| drop(names.name(v)));
            names.translate(e).is_err() || names.count() > vars.len()
        };
        if eqs.iter().any(others) {
            return Ok(None);
        }
        let floats = eqs.iter().any(|e| self.has_decimal(e))
            || eqs.iter().all(|e| vars.iter().any(|v| above(e, v)));
        // Every way without complex numbers first.
        for (real_only, out) in [(true, 0), (true, 1), (false, 0), (false, 1)] {
            for i in [0, 1] {
                let (gone, left) = (&vars[out], &vars[1 - out]);
                if !mentions(&eqs[i], gone) || above(&eqs[i], gone) && !above(&eqs[1 - i], gone) {
                    continue;
                }
                let solved = match self.evaluate(&exact(&eqs[i]), &Task::Solve(Some(gone.clone())))
                {
                    Ok(Expr::Sequence(all)) => all.into_iter().next(),
                    Ok(one) => Some(one),
                    Err(e) if e.contains("Zeit") => return Err(e),
                    Err(_) => None,
                };
                let Some(formula) = solved.filter(|x| mentions(x, left)) else { continue };
                let rest = put_in(&exact(&eqs[1 - i]), &[(name_of(gone), formula.clone())]);
                let Some((a, b)) = self.pair_that_solves(&rest, left, &formula, real_only)? else {
                    continue;
                };
                let whole_ones = !floats
                    && [&a, &b].iter().all(|x| matches!(x, Expr::Real(s) if s.ends_with(".0")));
                let tidy = |e: Expr| match e {
                    Expr::Real(s) if floats && !s.contains('.') => Expr::Real(format!("{s}.0")),
                    Expr::Real(s) if whole_ones => Expr::real(s.trim_end_matches(".0")),
                    e => e,
                };
                let (a, b) = (tidy(a), tidy(b));
                return Ok(Some(if out == 1 { vec![a, b] } else { vec![b, a] }));
            }
        }
        Ok(None)
    }

    /// FriCAS's own solver for all equations together.
    fn system(&mut self, how: &str, eqs: &[Expr], vars: &[Ident]) -> Result<Vec<Row>, String> {
        let mut names = Names::default();
        let mut texts = vec![];
        for e in eqs {
            let t = names.translate(e)?;
            texts.push(if t.contains('=') { t } else { format!("{t} = 0") });
        }
        let wanted: Vec<String> = vars.iter().map(|v| names.name(v)).collect();
        let statement = format!(
            "output(unparse({how}([{}],[{}])::InputForm))",
            texts.join(","),
            wanted.join(",")
        );
        let (text, chosen) = without_choices(&self.raw(&statement)?);
        let bad = || "FriCAS konnte die Gleichungen nicht auflösen.".to_owned();
        let Expr::Sequence(solutions) = output::parse(&text, &names)? else { return Err(bad()) };
        let mut rows = vec![];
        for s in solutions {
            let Expr::Sequence(s) = s else { return Err(bad()) };
            let mut row: Vec<Option<Expr>> = vec![None; vars.len()];
            for e in s {
                let Expr::Apply { op: Op::Equal, mut args } = e else { return Err(bad()) };
                let (value, old) = (args.pop().ok_or_else(bad)?, args.pop().ok_or_else(bad)?);
                let i = vars.iter().position(|v| old == name_of(v)).ok_or_else(bad)?;
                row[i] = Some(value);
            }
            // What is not mentioned is free.
            let row = row.into_iter().map(|v| v.unwrap_or_else(|| Expr::real("0"))).collect();
            rows.push(self.finished(row, vars, chosen)?);
        }
        Ok(rows)
    }

    /// The values without each other's names (`y = e^x` beside `x = 1`), as Mathcad writes them.
    fn finished(&mut self, mut row: Row, vars: &[Ident], work_out: bool) -> Result<Row, String> {
        for _ in 0..vars.len() {
            let known: Vec<(Expr, Expr)> = vars
                .iter()
                .zip(&row)
                .filter(|(_, x)| !vars.iter().any(|w| mentions(x, w)))
                .map(|(v, x)| (name_of(v), x.clone()))
                .collect();
            for x in &mut row {
                if vars.iter().any(|w| mentions(x, w)) {
                    let e = put_in(x, &known);
                    *x = self.evaluate(&e, &Task::Simplify)?;
                }
            }
        }
        if row.iter().any(|x| vars.iter().any(|w| mentions(x, w))) {
            return Err("FriCAS konnte die Gleichungen nicht auflösen.".into());
        }
        row.into_iter()
            .map(|x| {
                let x = if work_out { self.evaluate(&x, &Task::Simplify)? } else { x };
                Ok(match self.simplest(&x) {
                    Ok(Some(e)) => output::minus_outside(tidy_roots(e)),
                    _ => output::minus_outside(tidy_roots(in_order(x))),
                })
            })
            .collect()
    }

    /// Solve one equation for one name, put it into the others, and so on.
    fn one_by_one(
        &mut self,
        eqs: &[Expr],
        vars: &[Ident],
        depth: usize,
    ) -> Result<Vec<Row>, String> {
        let open: Vec<&Ident> =
            vars.iter().filter(|v| eqs.iter().any(|e| mentions(e, v))).collect();
        if eqs.is_empty() || open.is_empty() || depth > 4 {
            for e in eqs {
                let holds = match e {
                    Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
                        self.simplest_relation(Op::Equal, &args[0], &args[1])? == Expr::real("1")
                    }
                    e => self.value(e)? == Some(0.0),
                };
                if !holds {
                    return Ok(vec![]);
                }
            }
            return Ok(vec![vec![Expr::real("0"); vars.len()]]);
        }
        for (i, e) in eqs.iter().enumerate() {
            for v in open.iter().filter(|v| mentions(e, v)) {
                let mut names = Names::default();
                let text = names.translate(e)?;
                let wanted = names.name(v);
                let families = if open.iter().filter(|w| mentions(e, w)).count() == 1 {
                    self.solve_angles(e, v)?.and_then(|f| crate::transcend::shown(&f))
                } else {
                    None
                };
                let solved = match families {
                    Some(all) => Ok((Expr::Sequence(all), false)),
                    None => self.solve(&text, &wanted, &names),
                };
                let found = match solved {
                    Ok((Expr::Sequence(all), _)) => all,
                    Ok((one, _)) => vec![one],
                    Err(e) if e.contains("Zeit") => return Err(e),
                    Err(_) => continue,
                };
                let mut rows = vec![];
                for x in found.iter().take(8) {
                    let pair = [(name_of(v), x.clone())];
                    let rest: Vec<Expr> = eqs
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, e)| put_in(e, &pair))
                        .collect();
                    for mut row in self.one_by_one(&rest, vars, depth + 1)? {
                        for (w, value) in vars.iter().zip(&mut row) {
                            if w == *v {
                                *value = x.clone();
                            }
                        }
                        rows.push(self.finished(row, vars, true)?);
                    }
                }
                if !rows.is_empty() {
                    return Ok(rows);
                }
            }
        }
        Ok(vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_choices_become_zero() {
        assert_eq!(without_choices("(-1)*%A+3"), ("(-1)*0+3".into(), true));
        assert_eq!(without_choices("%e^%pi"), ("%e^%pi".into(), false));
    }
}
