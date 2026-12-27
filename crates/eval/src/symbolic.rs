//! Preparing `→` for a symbolic engine: what is known is put in as numbers.
use crate::builtins;
use crate::expr::{Func, Scope, eval};
use crate::{Error, Value};
use hypatia_model::{Expr, Ident, Op};
use std::collections::{HashMap, HashSet};

/// How something worked out with matrices is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// An entry like any other formula: `b·y + (a·x + 1)`.
    Plain,
    /// No entry, but a formula made from entries (`tr`): `b·y + a·x + 1`.
    Alone,
    /// Multiplied out (`det`).
    Expanded,
    /// As one fraction in lowest terms, as the inverse of a matrix has them.
    Joined,
    /// Multiplied out, as the power of a matrix has it: `b·c·d + (2·a·b·c + a³)`.
    Nested,
    /// A power of a matrix, its entries are finished: `(2·a + 1)·b`.
    Power,
    /// A product of matrices: `c·(b·d + a·b) + a·(b·c + a²)`.
    Product,
    /// What is worked out with such fractions: every product of a sum has its own.
    Apart,
    /// The same with decimals of so many digits.
    Decimal(u32),
}

/// A symbolic engine: works out `expr →` with the keywords in `command`.
pub trait Symbolic {
    fn symbolic(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String>;

    /// An entry of a matrix, or something worked out from its entries.
    fn entry(&mut self, expr: &Expr, how: Entry) -> Result<Expr, String> {
        let _ = how;
        self.symbolic(expr, None)
    }

    /// The keywords for an entry worked out with the inverse of a matrix.
    fn fraction(&mut self, expr: &Expr, command: Option<&Expr>) -> Result<Expr, String> {
        self.symbolic(expr, command)
    }

    /// `expr` as it stays without a keyword, if it is made of functions of whole numbers with no
    /// simpler exact form: `sin(5) + 1`.
    fn exact(&self, expr: &Expr) -> Option<Expr> {
        let _ = expr;
        None
    }

    /// Whether an answer since the last call was only "not known yet". It is then no error, and the
    /// formula waits.
    fn missing(&mut self) -> bool {
        false
    }
}

/// A number as Mathcad puts it into symbolic evaluation: whole numbers exactly, everything else with 15
/// digits if they say which number it is (`0.7`), else with 17 (`0.33333333333333331`).
pub fn literal(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return format!("{v:.0}");
    }
    let short = format!("{v:.14e}");
    let sci = if short.parse() == Ok(v) { short } else { format!("{v:.16e}") };
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let (sign, mantissa) = mantissa.strip_prefix('-').map_or(("", mantissa), |m| ("-", m));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    // `digits` holds d.ddd… with the point after the first digit; move it by `exp`.
    let point = 1 + exp;
    if point <= 0 {
        return format!("{sign}0.{}{digits}", "0".repeat(point.unsigned_abs() as usize));
    }
    let point = point as usize;
    if point >= digits.len() {
        return format!("{sign}{digits}{}.0", "0".repeat(point - digits.len()));
    }
    format!("{sign}{}.{}", &digits[..point], &digits[point..])
}

/// A value as a formula, if it is a number.
fn value_as_formula(v: &Value) -> Option<Expr> {
    match v {
        Value::Real(v) => Some(Expr::Real(literal(*v))),
        Value::Complex(z) => {
            let im = Expr::Real(format!("{}i", literal(z.im.abs())));
            let op = if z.im < 0.0 { Op::Minus } else { Op::Plus };
            Some(Expr::apply(op, [Expr::Real(literal(z.re)), im]))
        }
        _ => None,
    }
}

/// What names stand for before `→`. Mathcad puts in the formula of a definition, not its value:
/// after `p := 3/10` and `q := 1 − p` it is `7/10`, after `z := qnorm(0.9, 0, 1)` that call, and after
/// `f := x + 1` it is `x + 1`, though `f` has no value. The names in it are those of the place of the
/// definition: what is defined further down does not change it. Only a definition that is worked out
/// (`q := 1 − p =`) stands for its number.
#[derive(Debug, Clone, Default)]
pub struct Exact {
    names: HashMap<Ident, Expr>,
    functions: HashMap<Ident, (Vec<Ident>, Expr)>,
    /// Worked out with `=`, but without a result.
    failed: HashSet<Ident>,
    /// Range variables: `0..2`, as it is shown where one stays together.
    ranges: HashMap<Ident, Expr>,
    /// What `explicit` puts in: definitions as written, of a function with the names of its arguments.
    written: HashMap<Ident, (Option<Vec<Ident>>, Expr)>,
}

impl Exact {
    pub fn forget(&mut self, name: &Ident) {
        self.names.remove(name);
        self.functions.remove(name);
        self.failed.remove(name);
        self.ranges.remove(name);
        self.written.remove(name);
    }

    /// Take in `lhs := rhs` (with its `→` worked out), whose evaluation gave `value`.
    /// `scope` is what is known below it.
    pub fn define(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        value: &Result<Option<Value>, Error>,
        scope: &Scope,
    ) {
        // A formula with names that have no value, or `∫ x² dx`, which only `→` can work out.
        let undefined = matches!(value, Err(Error::Undefined(_)))
            || matches!(value, Err(Error::Placeholder)) && only_without_limits(rhs);
        let usable = value.is_ok() || undefined;
        self.define_value(lhs, rhs, value, scope);
        let id = |e: &Expr| if let Expr::Id { name, .. } = e { Some(name.clone()) } else { None };
        let defined = if let Expr::Call { func, .. } = lhs { id(func) } else { id(lhs) };
        if let Some(name) = &defined {
            self.written.remove(name);
        }
        if !usable {
            return;
        }
        let written = match rhs {
            // Worked out: its number.
            Expr::Eval { .. } => {
                value.as_ref().ok().and_then(Option::as_ref).and_then(value_as_formula)
            }
            Expr::SymEval { result, .. } => result.as_deref().cloned(),
            r => Some(r.clone()),
        };
        let (Some(name), Some(written)) = (defined, written) else { return };
        if let Expr::Call { args, .. } = lhs {
            if let Some(params) = args.iter().map(id).collect() {
                self.written.insert(name, (Some(params), written));
            }
        } else {
            self.written.insert(name, (None, written));
        }
    }

    /// `0..n` with its numbers, also of another range variable.
    fn range(&self, e: &Expr, scope: &Scope) -> Option<Expr> {
        match e {
            Expr::Id { name, .. } => self.ranges.get(name).cloned(),
            Expr::Parens(a) => self.range(a, scope),
            Expr::SymEval { result: Some(r), .. } => self.range(r, scope),
            Expr::Apply { op: Op::Range, args } => {
                let known = |a: &Expr| settle(a, scope, self, &[]);
                let from = match &args[0] {
                    Expr::Sequence(all) => {
                        Expr::Sequence(all.iter().map(known).collect::<Result<_, _>>().ok()?)
                    }
                    a => known(a).ok()?,
                };
                Some(Expr::apply(Op::Range, [from, known(args.get(1)?).ok()?]))
            }
            _ => None,
        }
    }

    fn define_value(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        value: &Result<Option<Value>, Error>,
        scope: &Scope,
    ) {
        // A formula with names that have no value, or `∫ x² dx`, which only `→` can work out.
        let undefined = matches!(value, Err(Error::Undefined(_)))
            || matches!(value, Err(Error::Placeholder)) && only_without_limits(rhs);
        let usable = value.is_ok() || undefined;
        match lhs {
            Expr::Id { name, .. } => {
                let known = value.as_ref().ok().and_then(Option::as_ref).and_then(value_as_formula);
                let formula = match rhs {
                    Expr::Eval { .. } => known,
                    Expr::SymEval { result, .. } => result
                        .as_deref()
                        .filter(|r| {
                            !matches!(
                                r,
                                Expr::Sequence(_)
                                    | Expr::Matrix { .. }
                                    | Expr::Apply { op: Op::Range, .. }
                            )
                        })
                        .cloned(),
                    _ if usable && (undefined || known.is_some()) && plain_formula(rhs, scope) => {
                        settle(rhs, scope, self, &[]).ok()
                    }
                    _ => known,
                };
                let range = match scope.get(name) {
                    Some(Value::Range(_)) if value.is_ok() => self.range(rhs, scope),
                    _ => None,
                };
                self.forget(name);
                self.ranges.extend(range.map(|r| (name.clone(), r)));
                let failed = match rhs {
                    Expr::Eval { .. } => value.is_err(),
                    // `y := 2·i`
                    _ => {
                        matches!(value, Err(Error::Ranges(_)))
                            || value.is_err() && !ranges_left(rhs, scope).is_empty()
                    }
                };
                if formula.is_none() && failed {
                    self.failed.insert(name.clone());
                }
                self.names.extend(formula.map(|f| (name.clone(), f)));
            }
            Expr::Call { func, args } => {
                let Expr::Id { name, .. } = func.as_ref() else { return };
                let params: Option<Vec<Ident>> = args
                    .iter()
                    .map(|a| if let Expr::Id { name, .. } = a { Some(name.clone()) } else { None })
                    .collect();
                let body = match rhs {
                    Expr::SymEval { result: Some(r), .. } => Some((**r).clone()),
                    _ => params.as_ref().and_then(|p| settle(rhs, scope, self, p).ok()),
                };
                self.forget(name);
                if matches!(value, Err(Error::Ranges(_))) {
                    self.failed.insert(name.clone());
                }
                if let (Some(p), Some(b), true) = (params, body, usable) {
                    self.functions.insert(name.clone(), (p, b));
                }
            }
            _ => {}
        }
    }
}

impl Exact {
    /// `e` with what is known put in, for one place of a matrix. A name without a value keeps none,
    /// whatever is defined further down.
    pub(crate) fn place(&self, e: &Expr, scope: &Scope) -> Option<Expr> {
        fn without_value(e: &Expr, scope: &Scope) -> Expr {
            let all = |v: &[Expr]| v.iter().map(|a| without_value(a, scope)).collect();
            match e {
                Expr::Id { name, label, contextual }
                    if !scope.contains_key(name)
                        && !symbolic_constant(name, scope)
                        && !name.is_infinity() =>
                {
                    let mut name = name.clone();
                    name.base.insert(0, WITHOUT_VALUE);
                    Expr::Id { name, label: label.clone(), contextual: *contextual }
                }
                Expr::Parens(a) => Expr::Parens(Box::new(without_value(a, scope))),
                Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
                Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
                e => e.clone(),
            }
        }
        settle(e, scope, self, &[]).ok().map(|e| without_value(&e, scope))
    }
}

/// In front of a name that has no value where it is used, though it may get one later.
const WITHOUT_VALUE: char = '\u{f8fb}';

/// The names as they are written again.
fn names_again(e: Expr) -> Expr {
    let all = |v: Vec<Expr>| v.into_iter().map(names_again).collect();
    match e {
        Expr::Id { mut name, label, contextual } => {
            if name.base.starts_with(WITHOUT_VALUE) {
                name.base.remove(0);
            }
            Expr::Id { name, label, contextual }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(names_again(*a))),
        Expr::Apply { op, args } => Expr::Apply { op, args: all(args) },
        Expr::Call { func, args } => {
            Expr::Call { func: Box::new(names_again(*func)), args: all(args) }
        }
        Expr::Sequence(v) => Expr::Sequence(all(v)),
        Expr::Matrix { rows, cols, items } => Expr::Matrix { rows, cols, items: all(items) },
        e => e,
    }
}

/// Whether `e` has nothing in it that is more than a number: matrices, ranges, text.
fn plain_formula(e: &Expr, scope: &Scope) -> bool {
    let all = |v: &[Expr]| v.iter().all(|a| plain_formula(a, scope));
    match e {
        Expr::Real(_) => true,
        Expr::Id { name, .. } => {
            matches!(scope.get(name), None | Some(Value::Real(_) | Value::Complex(_)))
        }
        Expr::Parens(a) => plain_formula(a, scope),
        Expr::Apply { op, args } => !matches!(op, Op::Range) && all(args),
        Expr::Call { args, .. } => all(args),
        // An empty order of a derivative or limits of an integral.
        Expr::Placeholder => true,
        _ => false,
    }
}

/// What names were defined as, written out: `explicit, a` puts this in, whatever it is.
pub type Defs = HashMap<Ident, Expr>;

/// The names after `explicit` in a keyword line, if it is one.
fn explicit_names(line: &Expr) -> Option<Vec<&Ident>> {
    let is = |e: &Expr| matches!(e, Expr::Id { name, .. } if name.base == "explicit" && name.sub.is_none());
    match line {
        l if is(l) => Some(Vec::new()),
        Expr::Sequence(items) if items.first().is_some_and(is) => Some(
            items[1..]
                .iter()
                .filter_map(|e| match e {
                    Expr::Id { name, .. } => Some(name),
                    _ => None,
                })
                .collect(),
        ),
        _ => None,
    }
}

/// A `clear, a` keyword line.
fn is_clear(line: &Expr) -> bool {
    matches!(line, Expr::Sequence(items)
        if matches!(items.first(), Some(Expr::Id { name, .. }) if name.base == "clear" && name.sub.is_none()))
}

/// `e` with the definitions of `names` put in as written, then bracketed and grouped as Mathcad
/// does: `x + a` with `a := 2 + 1` is `x + 2 + 1`, but `x · a` is `x · (2 + 1)`.
///
/// The variable of a derivative stays: `d/dx x²` with 3 for `x` gets the 3 as a fourth part, the place
/// (see [`at_places`]).
fn put_in(e: &Expr, names: &[&Ident], defs: &Defs) -> Expr {
    if let Expr::Id { name, .. } = e
        && names.contains(&name)
        && let Some(d) = defs.get(name)
    {
        return d.clone();
    }
    if let Some(var) = own_variable(e)
        && names.iter().any(|n| defs.get(n).is_some_and(|d| *n == var || mentions(d, var)))
    {
        return put_in_around(e, var, names, defs);
    }
    let f = |x: &Expr| put_in(x, names, defs);
    match e {
        Expr::Parens(a) => Expr::Parens(Box::new(f(a))),
        Expr::Apply { op, args } => join(*op, args.iter().map(f).collect()),
        Expr::Call { func, args } => {
            Expr::Call { func: func.clone(), args: args.iter().map(f).collect() }
        }
        other => other.clone(),
    }
}

/// The variable of `e` that means nothing outside of it, also of a sum.
fn own_variable(e: &Expr) -> Option<&Ident> {
    match e {
        Expr::Apply { op: Op::Summation | Op::Product, args } => {
            let first = match args.first()? {
                Expr::Apply { op: Op::Equal, args } => args.first()?,
                e => e,
            };
            if let Expr::Id { name, .. } = first { Some(name) } else { None }
        }
        e => bound_var(e),
    }
}

/// Whether the name is anywhere in `e`.
fn mentions(e: &Expr, name: &Ident) -> bool {
    match e {
        Expr::Id { name: n, .. } => n == name,
        Expr::Parens(a) => mentions(a, name),
        Expr::Apply { args, .. } => args.iter().any(|a| mentions(a, name)),
        Expr::Call { func, args } => mentions(func, name) || args.iter().any(|a| mentions(a, name)),
        Expr::Matrix { items, .. } | Expr::Sequence(items) => {
            items.iter().any(|a| mentions(a, name))
        }
        _ => false,
    }
}

/// [`put_in`] for a derivative, integral, limit or sum by `var`, which is another variable than the one
/// with this name around it.
fn put_in_around(e: &Expr, var: &Ident, names: &[&Ident], defs: &Defs) -> Expr {
    let Expr::Apply { op, args } = e else { return e.clone() };
    let id = |name: &Ident| Expr::Id { name: name.clone(), label: None, contextual: false };
    let place = names.contains(&var).then(|| defs.get(var)).flatten();
    let others: Vec<&Ident> = names.iter().copied().filter(|n| *n != var).collect();
    // What the variable is worked out by itself in, before the place is put in for it.
    let derivative = matches!(op, Op::Derivative | Op::PartDerivative) && args.len() == 3
        || is_indefinite(e) && args.len() == 4;
    // `d/dx f(x)` with another name for `x` is the same with that name.
    let renamed = match place {
        Some(Expr::Id { name, .. })
            if derivative
                && !matches!(name.base.as_str(), "π" | "e" | "∞")
                && !mentions(e, name)
                && !others.iter().any(|n| defs.get(n).is_some_and(|d| mentions(d, name))) =>
        {
            Some(name.clone())
        }
        _ => None,
    };
    // Something put in has the variable's name for something else.
    let hidden =
        others.iter().any(|n| mentions(e, n) && defs.get(n).is_some_and(|d| mentions(d, var)));
    let own = match &renamed {
        Some(name) => name.clone(),
        None if hidden => {
            let free = |n: &Ident| !mentions(e, n) && !defs.values().any(|d| mentions(d, n));
            ["ξ", "η", "ζ", "θ", "ω"]
                .map(Ident::new)
                .into_iter()
                .find(free)
                .unwrap_or_else(|| var.clone())
        }
        None => var.clone(),
    };
    let mut inside: Defs =
        others.iter().filter_map(|n| Some(((*n).clone(), defs.get(n)?.clone()))).collect();
    let mut all = others.clone();
    if own != *var {
        inside.insert(var.clone(), id(&own));
        all.push(var);
    }
    let within = |x: &Expr| if all.is_empty() { x.clone() } else { put_in(x, &all, &inside) };
    let around = |x: &Expr| put_in(x, names, defs);
    let mut new: Vec<Expr> = args
        .iter()
        .enumerate()
        .map(|(i, a)| match (op, i) {
            (Op::Integral, 0 | 1) | (Op::Limit(_) | Op::Summation | Op::Product, 1) => around(a),
            (Op::Derivative | Op::PartDerivative, 3) | (Op::Integral, 4) => around(a),
            (Op::Summation | Op::Product, 0) => match a {
                Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
                    Expr::apply(Op::Equal, [within(&args[0]), around(&args[1])])
                }
                a => within(a),
            },
            _ => within(a),
        })
        .collect();
    if let Some(place) = place
        && derivative
        && renamed.is_none()
        && *place != id(var)
    {
        new.push(place.clone());
    }
    Expr::Apply { op: *op, args: new }
}

/// `∫ x² dx` without limits, a function of its variable.
fn is_indefinite(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Integral, args }
        if args.len() >= 4 && args[..2].iter().all(|a| *a == Expr::Placeholder))
}

/// Whether there are indefinite integrals in `e`, and no other empty places.
fn only_without_limits(e: &Expr) -> bool {
    fn places(e: &Expr) -> usize {
        match e {
            Expr::Placeholder => 1,
            Expr::Parens(a) => places(a),
            Expr::Apply { op: Op::Derivative | Op::PartDerivative, args } => {
                args.iter().enumerate().filter(|(i, _)| *i != 1).map(|(_, a)| places(a)).sum()
            }
            Expr::Apply { args, .. } if is_indefinite(e) => args[2..].iter().map(places).sum(),
            Expr::Apply { args, .. } => args.iter().map(places).sum(),
            Expr::Call { func, args } => places(func) + args.iter().map(places).sum::<usize>(),
            Expr::Matrix { items, .. } => items.iter().map(places).sum(),
            _ => 0,
        }
    }
    fn some(e: &Expr) -> bool {
        match e {
            e if is_indefinite(e) => true,
            Expr::Parens(a) => some(a),
            Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(some),
            _ => false,
        }
    }
    some(e) && places(e) == 0
}

/// A derivative or indefinite integral with the place its variable stands for as its last part.
fn at_a_place(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Derivative | Op::PartDerivative, args } => args.len() == 4,
        Expr::Apply { op: Op::Integral, args } => args.len() == 5,
        _ => false,
    }
}

/// Whether there is one of those in `e`.
fn has_places(e: &Expr) -> bool {
    match e {
        e if at_a_place(e) => true,
        Expr::Apply { args, .. } => args.iter().any(has_places),
        Expr::Parens(a) => has_places(a),
        Expr::Call { args, .. } => args.iter().any(has_places),
        Expr::Matrix { items, .. } => items.iter().any(has_places),
        _ => false,
    }
}

/// `e` with the derivatives at a place worked out: `f1(2)` with `f1(x) := d/dx x³` is `3·2²`. They are only
/// found once the functions are written out, which is done where there is one.
fn at_places(
    e: &Expr,
    scope: &Scope,
    exact: &Exact,
    keep: &[Ident],
    sym: &mut (dyn Symbolic + Send),
) -> Result<Expr, Error> {
    fn worked_out(e: &Expr, sym: &mut (dyn Symbolic + Send)) -> Result<Expr, Error> {
        if !has_places(e) {
            return Ok(e.clone());
        }
        let mut all =
            |v: &[Expr]| v.iter().map(|a| worked_out(a, sym)).collect::<Result<Vec<_>, _>>();
        Ok(match e {
            Expr::Apply { op, args } if at_a_place(e) => {
                let mut args = all(args)?;
                let place = args.pop().unwrap_or(Expr::Placeholder);
                let whole = Expr::Apply { op: *op, args };
                let Some(name) = bound_var(&whole) else { return Err(Error::Dimension) };
                let r = sym.symbolic(&whole, None).map_err(Error::Symbolic)?;
                if has_derivative(&r) || has_integral(&r) {
                    return Err(Error::Unsupported(
                        "Ableitung oder Integral ohne Ergebnis an einer Stelle",
                    ));
                }
                let sum = binding(&place) == 1;
                let r = tidy_e(put_in(&r, &[name], &Defs::from([(name.clone(), place)])));
                // `f1(u + 1)` is multiplied out, like the derivative of any polynomial.
                let derivative = !matches!(op, Op::Integral);
                in_brackets(if derivative && sum && !has_calls_or_e(&r) {
                    sym.symbolic(&r, Some(&Expr::id("expand"))).map_err(Error::Symbolic)?
                } else {
                    r
                })
            }
            Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args)? },
            Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args)? },
            Expr::Parens(a) => Expr::Parens(Box::new(worked_out(a, sym)?)),
            Expr::Matrix { rows, cols, items } => {
                Expr::Matrix { rows: *rows, cols: *cols, items: all(items)? }
            }
            other => other.clone(),
        })
    }
    let known = match e {
        Expr::Id { name, .. } => exact.names.get(name).is_some_and(has_places),
        Expr::Call { func, .. } => {
            matches!(func.as_ref(), Expr::Id { name, .. } if exact.functions.contains_key(name))
        }
        _ => false,
    };
    if known {
        // What is wrong with it is said where it is worked out.
        return match settle(e, scope, exact, keep) {
            Ok(written) if has_places(&written) => Ok(in_brackets(worked_out(&written, sym)?)),
            _ => Ok(e.clone()),
        };
    }
    let mut inside = keep.to_vec();
    inside.extend(own_variable(e).cloned());
    let mut all = |v: &[Expr]| {
        v.iter().map(|a| at_places(a, scope, exact, &inside, sym)).collect::<Result<Vec<_>, _>>()
    };
    Ok(match e {
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args)? },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args)? },
        Expr::Parens(a) => Expr::Parens(Box::new(at_places(a, scope, exact, keep, sym)?)),
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: all(items)? }
        }
        other => other.clone(),
    })
}

/// `e` with the definitions of `names` as written, and the names of the list in those too: `f(a)` for
/// `f(x) := x² + a` and `a := 2 + 1` is `a² + a` with `f`, `(2 + 1)² + 2 + 1` with both.
///
/// With `apart` a sum behind a number stays together: `0 + (2 + 1)`, as Mathcad has it for ranges.
fn put_in_written(e: &Expr, names: &[&Ident], exact: &Exact, apart: bool) -> Expr {
    let f = |x: &Expr| put_in_written(x, names, exact, apart);
    let without = |gone: &[Ident], own: &Ident| -> Vec<&Ident> {
        names.iter().copied().filter(|n| *n != own && !gone.contains(n)).collect()
    };
    match e {
        Expr::Id { name, .. } if names.contains(&name) => match exact.written.get(name) {
            Some((None, d)) => put_in_written(d, &without(&[], name), exact, apart),
            _ => e.clone(),
        },
        Expr::Parens(a) => Expr::Parens(Box::new(f(a))),
        Expr::Apply { op, args } => {
            let args: Vec<Expr> = args.iter().map(f).collect();
            if apart
                && *op == Op::Plus
                && let [Expr::Real(_), Expr::Apply { op: Op::Plus, .. }] = args.as_slice()
            {
                return Expr::apply(Op::Plus, args);
            }
            join(*op, args)
        }
        Expr::Call { func, args } => {
            let args: Vec<Expr> = args.iter().map(f).collect();
            if let Expr::Id { name, .. } = func.as_ref()
                && names.contains(&name)
                && let Some((Some(params), body)) = exact.written.get(name)
                && params.len() == args.len()
            {
                let body = put_in_written(body, &without(params, name), exact, apart);
                let own: Vec<&Ident> = params.iter().collect();
                return put_in(&body, &own, &params.iter().cloned().zip(args).collect());
            }
            Expr::Call { func: func.clone(), args }
        }
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: items.iter().map(f).collect() }
        }
        other => other.clone(),
    }
}

/// `e` with one value of a range for its name; `1·x` is `x`.
fn at_value(e: &Expr, name: &Ident, value: &Expr) -> Expr {
    let f = |x: &Expr| at_value(x, name, value);
    let is = |x: &Expr| matches!(x, Expr::Id { name: n, .. } if n == name);
    let one = matches!(value, Expr::Real(s) if s == "1");
    match e {
        e if is(e) => value.clone(),
        Expr::Parens(a) => Expr::Parens(Box::new(f(a))),
        Expr::Apply { op: Op::Mult | Op::Scale, args }
            if one && args.len() == 2 && is(&args[0]) =>
        {
            f(&args[1])
        }
        Expr::Apply { op: Op::Mult | Op::Scale, args }
            if one && args.len() == 2 && is(&args[1]) =>
        {
            f(&args[0])
        }
        Expr::Apply { op, args } => join(*op, args.iter().map(f).collect()),
        Expr::Call { func, args } => {
            Expr::Call { func: func.clone(), args: args.iter().map(f).collect() }
        }
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: items.iter().map(f).collect() }
        }
        other => other.clone(),
    }
}

/// How tightly an operator binds, for deciding where brackets are needed.
fn binding(e: &Expr) -> u8 {
    match e {
        // A negative number is one thing.
        Expr::Apply { op: Op::Neg, args } if matches!(args.as_slice(), [Expr::Real(_)]) => 9,
        Expr::Apply { op, .. } => match op {
            Op::Range => 0,
            Op::Plus | Op::Minus => 1,
            Op::Mult | Op::Scale => 2,
            Op::Neg => 3,
            Op::Pow => 5,
            _ => 9,
        },
        _ => 9,
    }
}

fn bracketed(e: Expr) -> Expr {
    Expr::Parens(Box::new(e))
}

/// An operator over operands that may have come from a definition: brackets where binding needs
/// them, and a sum or product on the right is grouped to the left.
pub(crate) fn join(op: Op, mut args: Vec<Expr>) -> Expr {
    let own = match op {
        Op::Plus | Op::Minus => 1,
        Op::Mult | Op::Scale => 2,
        Op::Neg => 3,
        Op::Pow => 5,
        _ => return Expr::Apply { op, args },
    };
    match (op, args.len()) {
        (Op::Plus | Op::Minus | Op::Mult | Op::Scale, 2) => {
            let r = args.pop().expect("two operands");
            let mut l = args.pop().expect("two operands");
            if binding(&l) < own {
                l = bracketed(l);
            }
            // `l + (a + b)` is `l + a + b`, and the same for products.
            if let Expr::Apply { op: rop, args: rargs } = &r
                && *rop == op
                && matches!(op, Op::Plus | Op::Mult)
                && rargs.len() == 2
            {
                return Expr::Apply {
                    op,
                    args: vec![join(op, vec![l, rargs[0].clone()]), rargs[1].clone()],
                };
            }
            if binding(&r) == own {
                return Expr::Apply { op, args: vec![l, bracketed(r)] };
            }
            let r = if binding(&r) < own { bracketed(r) } else { r };
            Expr::Apply { op, args: vec![l, r] }
        }
        (Op::Neg, 1) => {
            let a = args.pop().expect("one operand");
            Expr::Apply { op, args: vec![if binding(&a) < own { bracketed(a) } else { a }] }
        }
        (Op::Pow, 2) => {
            let r = args.pop().expect("two operands");
            let l = args.pop().expect("two operands");
            let l = if binding(&l) <= own || matches!(&l, Expr::Apply { op: Op::Div | Op::Neg, .. })
            {
                bracketed(l)
            } else {
                l
            };
            Expr::Apply { op, args: vec![l, r] }
        }
        _ => Expr::Apply { op, args },
    }
}

/// The words of a keyword line, if it is `word, …`.
fn after<'a>(line: &'a Expr, word: &str) -> Option<&'a [Expr]> {
    match line {
        Expr::Sequence(items) => match items.split_first()? {
            (Expr::Id { name, .. }, rest) if name.base == word && name.sub.is_none() => Some(rest),
            _ => None,
        },
        _ => None,
    }
}

/// A keyword line with what is known put in: `substitute, x = a` or
/// `assume, x > a` with the value of `a`. A name with
/// a value on the left stands for that value, as in Mathcad.
fn known_in(line: &Expr, scope: &Scope, exact: &Exact) -> Result<Expr, Error> {
    let Some((word, rest)) =
        ["substitute", "assume"].into_iter().find_map(|w| Some((w, after(line, w)?)))
    else {
        return Ok(line.clone());
    };
    let side = |e: &Expr| -> Result<Expr, Error> {
        Ok(match settle(e, scope, exact, &[])? {
            Expr::Parens(a) => *a,
            e => e,
        })
    };
    let mut items = vec![Expr::id(word)];
    for e in rest {
        items.push(match e {
            Expr::Apply { op, args } if *op == Op::Equal || word == "assume" => {
                Expr::apply(*op, args.iter().map(side).collect::<Result<Vec<_>, _>>()?)
            }
            e => e.clone(),
        });
    }
    Ok(Expr::Sequence(items))
}

/// The variable of a derivative or integral: it stays a name even if the sheet defines it.
fn bound_var(e: &Expr) -> Option<&Ident> {
    match e {
        Expr::Apply { op: Op::Derivative | Op::PartDerivative, args } => match args.first()? {
            Expr::Id { name, .. } => Some(name),
            _ => None,
        },
        Expr::Apply { op: Op::Integral, args } => match args.get(3)? {
            Expr::Id { name, .. } => Some(name),
            _ => None,
        },
        Expr::Apply { op: Op::Limit(_), args } => match args.first()? {
            Expr::Id { name, .. } => Some(name),
            _ => None,
        },
        _ => None,
    }
}

/// Names that stay names: π and e are exact in symbolic results.
fn symbolic_constant(n: &Ident, scope: &Scope) -> bool {
    n.sub.is_none() && matches!(n.base.as_str(), "π" | "e") && !scope.contains_key(n)
}

/// Functions that are worked out as soon as their arguments are numbers. The others stay for the engine
/// (`sin(5)`), or in the result (`qnorm(0.9, 0, 1)`, `mean(1, 2, 4)`).
const WORKED_OUT: [&str; 9] = ["round", "floor", "ceil", "trunc", "mod", "max", "min", "Re", "Im"];

/// The number that one of those functions gives for numbers without decimals, if it is a fraction.
/// `max(π, 3)` is `π`.
fn exactly(call: &Expr) -> Option<Expr> {
    let Expr::Call { func, args } = call else { return None };
    let number = |e: &Expr| eval(e, &Scope::new(), 0).ok()?.real().ok();
    let v = number(call)?;
    if matches!(func.as_ref(), Expr::Id { name, .. } if matches!(name.base.as_str(), "max" | "min"))
    {
        return args.iter().find(|a| number(a) == Some(v)).cloned();
    }
    // The fraction with the smallest denominator that is this very number.
    let (mut p, mut q) = ((1.0, v.abs().floor()), (0.0, 1.0));
    let mut rest = v.abs().fract();
    while p.1 / q.1 != v.abs() {
        if rest == 0.0 || q.1 > 1e7 {
            return None;
        }
        let next = 1.0 / rest;
        (p, q) = ((p.1, next.floor() * p.1 + p.0), (q.1, next.floor() * q.1 + q.0));
        rest = next.fract();
    }
    if q.1 > 1e7 || p.1 >= 1e15 {
        return None;
    }
    let whole = |v: f64| Expr::Real(format!("{v:.0}"));
    let e = if q.1 == 1.0 { whole(p.1) } else { Expr::apply(Op::Div, [whole(p.1), whole(q.1)]) };
    Some(if v < 0.0 { Expr::apply(Op::Neg, [e]) } else { e })
}

/// `Σ` and `Π` from one whole number to another, written out. The variable counts down if the first
/// number is the larger one.
fn written_out(
    op: Op,
    args: &[Expr],
    scope: &Scope,
    exact: &Exact,
    keep: &[Ident],
) -> Result<Option<Expr>, Error> {
    let [Expr::Apply { op: Op::Equal, args: from }, to, body] = args else { return Ok(None) };
    let [Expr::Id { name, .. }, from] = from.as_slice() else { return Ok(None) };
    let whole = |e: &Expr| -> Result<Option<i64>, Error> {
        let v = eval(&settle(e, scope, exact, keep)?, &Scope::new(), 0).ok();
        let v = v.and_then(|v| v.real().ok()).filter(|v| v.fract() == 0.0 && v.abs() < 1e9);
        Ok(v.map(|v| v as i64))
    };
    let (Some(from), Some(to)) = (whole(from)?, whole(to)?) else { return Ok(None) };
    if (from - to).abs() >= 1000 {
        return Err(Error::Unsupported("mehr als 1000 Summanden vor →"));
    }
    let mut keep = keep.to_vec();
    keep.push(name.clone());
    let body = settle(body, scope, exact, &keep)?;
    let mark = if joined(op, &body, name) {
        Some(if op == Op::Product { "∏" } else { "∑" })
    } else if op == Op::Product && has_below(&body, name) {
        // `Π (1 + x/n)` is only written in another order than the same product typed.
        Some("∐")
    } else {
        None
    };
    let op = if op == Op::Summation { Op::Plus } else { Op::Mult };
    let start = crate::expr::origin(scope) as i64;
    let one = |n: i64| {
        let e = at_value(&body, name, &in_brackets(Expr::Real(n.to_string())));
        let new = picked(&e, start);
        // An entry of a matrix may have names with a value.
        if new == e { e } else { settle(&new, scope, exact, &keep).unwrap_or(new) }
    };
    let all: Vec<i64> = (from.min(to)..=from.max(to)).collect();
    // The last one of a sum comes first: `x³ + x² + x`.
    let together = |a, b| join(op, vec![a, b]);
    let all = if op == Op::Plus {
        all.into_iter().rev().map(one).reduce(together)
    } else {
        all.into_iter().map(one).reduce(together)
    };
    Ok(all.map(|e| match mark {
        Some(mark) => Expr::call(Expr::id(mark), vec![e]),
        None => in_brackets(e),
    }))
}

/// Whether `name` is below a fraction line somewhere in `e`.
fn has_below(e: &Expr, name: &Ident) -> bool {
    fn mentions(e: &Expr, name: &Ident) -> bool {
        match e {
            Expr::Id { name: n, .. } => n == name,
            Expr::Apply { args, .. } | Expr::Call { args, .. } => {
                args.iter().any(|a| mentions(a, name))
            }
            Expr::Parens(a) => mentions(a, name),
            _ => false,
        }
    }
    match e {
        Expr::Apply { op: Op::Div, args } if args.get(1).is_some_and(|b| mentions(b, name)) => true,
        Expr::Apply { args, .. } => args.iter().any(|a| has_below(a, name)),
        Expr::Parens(a) => has_below(a, name),
        _ => false,
    }
}

/// Whether the engine is told that a sum or product was a `Σ` or `Π`: Mathcad makes one fraction of
/// `Σ 1/(n + x)`, though not of `1/(x + 1) + 1/(x + 2)`. Sums of functions of the variable, as
/// `Σ (sin(n·x)/n + x)` or `Σ sin(n·x)/a^n`, are written out like any other formula.
fn joined(op: Op, body: &Expr, name: &Ident) -> bool {
    fn mentions(e: &Expr, name: &Ident) -> bool {
        match e {
            Expr::Id { name: n, .. } => n == name,
            Expr::Apply { args, .. } => args.iter().any(|a| mentions(a, name)),
            Expr::Call { func, args } => {
                mentions(func, name) || args.iter().any(|a| mentions(a, name))
            }
            Expr::Parens(a) => mentions(a, name),
            _ => false,
        }
    }
    // Functions of the variable, and powers with it above.
    fn look(e: &Expr, name: &Ident, waves: &mut bool, powers: &mut bool) {
        match e {
            Expr::Call { args, .. } => *waves |= args.iter().any(|a| mentions(a, name)),
            Expr::Apply { op: Op::Sqrt | Op::Abs, args } => {
                let some = args.iter().any(|a| mentions(a, name));
                (*waves, *powers) = (*waves || some, *powers || some);
            }
            Expr::Apply { op, args } => {
                if let (Op::Pow, [a, b]) = (op, args.as_slice()) {
                    let e = matches!(bare(a), Expr::Id { name, .. } if name.base == "e");
                    *powers |= mentions(b, name) && has_any_name(a);
                    *waves |= mentions(b, name) && e;
                }
                args.iter().for_each(|a| look(a, name, waves, powers));
            }
            Expr::Parens(a) => look(a, name, waves, powers),
            _ => {}
        }
    }
    fn bare(e: &Expr) -> &Expr {
        if let Expr::Parens(a) = e { bare(a) } else { e }
    }
    fn has_any_name(e: &Expr) -> bool {
        match e {
            Expr::Id { .. } => true,
            Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(has_any_name),
            Expr::Parens(a) => has_any_name(a),
            _ => false,
        }
    }
    let top = match bare(body) {
        Expr::Apply { op, args } if args.len() == 2 => Some(*op),
        _ => None,
    };
    if op == Op::Product {
        return top == Some(Op::Div);
    }
    let (mut waves, mut powers) = (false, false);
    look(body, name, &mut waves, &mut powers);
    !waves || !powers && !matches!(top, Some(Op::Plus | Op::Minus))
}

/// `at([a, b], 1)` is `b`.
fn picked(e: &Expr, start: i64) -> Expr {
    fn bare(e: &Expr) -> &Expr {
        if let Expr::Parens(a) = e { bare(a) } else { e }
    }
    let all = |v: &[Expr]| v.iter().map(|a| picked(a, start)).collect::<Vec<_>>();
    match e {
        Expr::Call { func, args } => {
            if let Expr::Apply { op: Op::Index, args: of } = func.as_ref()
                && let [of] = of.as_slice()
                && let Expr::Matrix { cols: 1, items, .. } = bare(of)
                && let [at] = args.as_slice()
                && let Expr::Real(n) = bare(at)
                && let Some(x) = n
                    .parse::<i64>()
                    .ok()
                    .and_then(|n| usize::try_from(n - start).ok())
                    .and_then(|n| items.get(n))
            {
                return in_brackets(x.clone());
            }
            Expr::Call { func: func.clone(), args: all(args) }
        }
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Parens(a) => Expr::Parens(Box::new(picked(a, start))),
        e => e.clone(),
    }
}

/// Put in what is known (see [`Exact`]): names, and functions of the sheet with their arguments.
/// Names in `keep` stay (the variable of an integral, the arguments of a function).
fn settle(e: &Expr, scope: &Scope, exact: &Exact, keep: &[Ident]) -> Result<Expr, Error> {
    let f = |x: &Expr| settle(x, scope, exact, keep);
    let all = |v: &[Expr]| v.iter().map(f).collect::<Result<Vec<_>, _>>();
    // What the engine cannot do goes in as its number.
    let number = |e: &Expr| -> Option<Expr> {
        crate::kept::value(e, scope).as_ref().and_then(value_as_formula).map(in_brackets)
    };
    Ok(match e {
        Expr::Id { name, .. } if keep.contains(name) || symbolic_constant(name, scope) => e.clone(),
        Expr::Id { name, .. } => {
            if exact.failed.contains(name) {
                return Err(Error::Undefined(name.clone()));
            }
            match (exact.names.get(name), scope.get(name)) {
                (Some(x), _) => in_brackets(x.clone()),
                (None, Some(v)) => value_as_formula(v).map_or_else(|| e.clone(), in_brackets),
                _ => e.clone(),
            }
        }
        Expr::Call { func, args } => {
            let Expr::Id { name, .. } = func.as_ref() else {
                return Ok(match number(e) {
                    Some(n) => n,
                    None => Expr::Call { func: func.clone(), args: all(args)? },
                });
            };
            if exact.failed.contains(name) {
                return Err(Error::Undefined(name.clone()));
            }
            let args = all(args)?;
            if let Some((params, body)) = exact.functions.get(name) {
                if args.len() != params.len() {
                    return Err(Error::ArgCount { name: name.to_string(), got: args.len() });
                }
                let names: Vec<&Ident> = params.iter().collect();
                let defs: Defs = params.iter().cloned().zip(args).collect();
                // Brackets are put by whoever takes it in.
                return Ok(put_in(body, &names, &defs));
            }
            let builtin = name.sub.is_none().then(|| builtins::find(&name.base)).flatten();
            let builtin = builtin.filter(|_| !scope.contains_key(name));
            if builtin.is_some_and(|b| !b.takes(args.len())) {
                return Err(Error::ArgCount { name: name.to_string(), got: args.len() });
            }
            // A formula is no function: `f(3)` after `f := x + 1`.
            if exact.names.contains_key(name) {
                return Err(Error::NotAFunction(name.clone()));
            }
            let call = Expr::Call { func: func.clone(), args };
            // Without a decimal in it the result is exact: `round(1/3, 2)` is `33/100`.
            if builtin.is_some()
                && WORKED_OUT.contains(&name.base.as_str())
                && !decimal(&call)
                && let Some(x) = exactly(&call)
            {
                return Ok(in_brackets(x));
            }
            if builtin.is_some()
                && WORKED_OUT.contains(&name.base.as_str())
                && let Ok(v) = eval(&call, &Scope::new(), 0)
                && let Some(v) = value_as_formula(&v)
            {
                return Ok(in_brackets(v));
            }
            call
        }
        Expr::Parens(a) => match f(a)? {
            a @ Expr::Parens(_) => a,
            a => bracketed(a),
        },
        // Without a decimal it is exact: `Σ sin(n)` is `sin(3) + sin(2) + sin(1)`.
        Expr::Apply { op: op @ (Op::Summation | Op::Product), args }
            if number(e).is_some_and(|n| decimal(&n))
                && let Some(all) = written_out(*op, args, scope, exact, keep)? =>
        {
            all
        }
        Expr::Apply {
            op: Op::Summation | Op::Product | Op::Index | Op::Column | Op::Row, ..
        } if number(e).is_some() => number(e).unwrap_or_else(|| e.clone()),
        Expr::Apply { op: op @ (Op::Summation | Op::Product), args }
            if let Some(all) = written_out(*op, args, scope, exact, keep)? =>
        {
            all
        }
        Expr::Apply { op, args } => {
            let mut inside = keep.to_vec();
            inside.extend(bound_var(e).cloned());
            // The limits of an integral are not inside.
            // Nor is the place of a derivative.
            let outside = |i: usize| match op {
                Op::Integral => i < 2 || i == 4,
                Op::Derivative | Op::PartDerivative => i == 3,
                _ => false,
            };
            let new: Vec<Expr> = args
                .iter()
                .enumerate()
                .map(|(i, a)| settle(a, scope, exact, if outside(i) { keep } else { &inside }))
                .collect::<Result<_, _>>()?;
            if new == *args { e.clone() } else { join(*op, new) }
        }
        other => other.clone(),
    })
}

/// Something put in for a name: only numbers, names and calls stand without brackets.
fn in_brackets(e: Expr) -> Expr {
    match &e {
        Expr::Real(s) if !s.starts_with('-') => e,
        Expr::Id { .. } | Expr::Call { .. } | Expr::Parens(_) => e,
        _ => bracketed(e),
    }
}

/// `e` with every call of a primed function (`f′(a)`) replaced by the derivative of `f`'s body with `a`
/// put in for its variable.
fn unprime(
    e: &Expr,
    scope: &Scope,
    exact: &Exact,
    sym: &mut (dyn Symbolic + Send),
    worked: &mut bool,
) -> Result<Expr, Error> {
    match e {
        Expr::Call { func, args } => {
            let (f, order) = crate::calculus::primed(func).unwrap_or((func, 0));
            // `h(x)` after `h := g′` is a derivative as well.
            let u = match f {
                Expr::Id { name, .. } => match scope.get(name) {
                    Some(Value::Func(Func::User(u))) if u.name.base.ends_with('′') => Some(u),
                    _ => None,
                },
                _ => None,
            };
            if (order > 0 || u.is_some())
                && let [arg] = args.as_slice()
            {
                let d = match crate::calculus::derived(f, order, scope, 0) {
                    Ok(d) => d,
                    // `q′(x)` of a name nobody knows is `d/dx q(x)`.
                    Err(Error::Undefined(_)) if matches!(arg, Expr::Id { .. }) => {
                        let n = Expr::real(order.to_string());
                        let degree = if order == 1 { Expr::Placeholder } else { n };
                        let call = Expr::call(f.clone(), [arg.clone()]);
                        return Ok(Expr::apply(Op::Derivative, [arg.clone(), degree, call]));
                    }
                    Err(e) => return Err(e),
                };
                let (Expr::Apply { args: parts, .. }, [param]) = (&d.body, d.params.as_slice())
                else {
                    return Ok(e.clone());
                };
                let [var, degree, body] = parts.as_slice() else { return Ok(e.clone()) };
                let arg = unprime(arg, scope, exact, sym, worked)?;
                let one = *degree == Expr::real("1");
                let degree = if one { Expr::Placeholder } else { degree.clone() };
                // Called by its own name it is known as it was when it was defined.
                let known = match f {
                    Expr::Id { name, .. } if u.is_none() => {
                        exact.functions.get(name).map(|(_, b)| b.clone())
                    }
                    _ => None,
                };
                let body = match known {
                    Some(b) => b,
                    None => settle(body, &d.scope, exact, &d.params)?,
                };
                let d = Expr::apply(Op::Derivative, [var.clone(), degree, body]);
                // Worked out together with what is around it.
                *worked = false;
                if matches!(&arg, Expr::Id { name, .. } if name == param) {
                    return Ok(d);
                }
                let r = sym.symbolic(&d, None).map_err(Error::Symbolic)?;
                let mut defs = Defs::new();
                defs.insert(param.clone(), arg);
                return Ok(put_in(&r, &[param], &defs));
            }
            let args = args
                .iter()
                .map(|a| unprime(a, scope, exact, sym, worked))
                .collect::<Result<_, _>>()?;
            Ok(Expr::Call { func: func.clone(), args })
        }
        Expr::Parens(a) => Ok(Expr::Parens(Box::new(unprime(a, scope, exact, sym, worked)?))),
        Expr::Apply { op, args } => Ok(Expr::Apply {
            op: *op,
            args: args
                .iter()
                .map(|a| unprime(a, scope, exact, sym, worked))
                .collect::<Result<_, _>>()?,
        }),
        other => Ok(other.clone()),
    }
}

/// Whether there is a function in `e`, or a power of `e`.
fn has_calls_or_e(e: &Expr) -> bool {
    match e {
        Expr::Call { .. } => true,
        Expr::Id { name, .. } => name.base == "e",
        Expr::Parens(a) => has_calls_or_e(a),
        Expr::Apply { args, .. } => args.iter().any(has_calls_or_e),
        _ => false,
    }
}

fn has_integral(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Integral, .. } => true,
        Expr::Parens(a) => has_integral(a),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(has_integral),
        _ => false,
    }
}

fn has_derivative(e: &Expr) -> bool {
    match e {
        Expr::Apply { op: Op::Derivative | Op::PartDerivative, .. } => true,
        Expr::Parens(a) => has_derivative(a),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(has_derivative),
        _ => false,
    }
}

/// `d/dx x²` where `x` has a value: worked out with the name, then the value put in.
fn at_their_values(
    e: &Expr,
    scope: &Scope,
    exact: &Exact,
    sym: &mut (dyn Symbolic + Send),
) -> Result<Expr, Error> {
    let mut all = |v: &[Expr]| {
        v.iter().map(|a| at_their_values(a, scope, exact, sym)).collect::<Result<Vec<_>, _>>()
    };
    Ok(match e {
        Expr::Apply { op: Op::Derivative | Op::PartDerivative, .. } => {
            let Some(name) = bound_var(e) else { return Ok(e.clone()) };
            let var = Expr::Id { name: name.clone(), label: None, contextual: false };
            let value = settle(&var, scope, exact, &[])?;
            if value == var {
                return Ok(e.clone());
            }
            let r = sym.symbolic(&settle(e, scope, exact, &[])?, None).map_err(Error::Symbolic)?;
            if has_derivative(&r) {
                return Ok(e.clone());
            }
            in_brackets(put_in(&r, &[name], &Defs::from([(name.clone(), value)])))
        }
        Expr::Apply { op, .. } if hypatia_model::has_variable(*op) => e.clone(),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args)? },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args)? },
        Expr::Parens(a) => Expr::Parens(Box::new(at_their_values(a, scope, exact, sym)?)),
        other => other.clone(),
    })
}

/// Whether a decimal number is written in `e`.
fn decimal(e: &Expr) -> bool {
    match e {
        Expr::Real(s) => s.contains('.'),
        Expr::Parens(a) => decimal(a),
        Expr::Apply { args, .. } | Expr::Call { args, .. } => args.iter().any(decimal),
        _ => false,
    }
}

/// Whether nothing in `e` is left to work out: Mathcad shows `(x + 1)²` or `x³ − 3·x` as they are,
/// but works out `2² + z` or `2·(x + 1)`.
fn finished(e: &Expr) -> bool {
    fn number(e: &Expr) -> bool {
        match e {
            Expr::Real(_) => true,
            Expr::Parens(a) => number(a),
            Expr::Apply { args, .. } => args.iter().all(number),
            _ => false,
        }
    }
    let is = |e: &Expr, v: &str| matches!(e, Expr::Real(s) if s == v);
    let sum = |e: &Expr| {
        let e = if let Expr::Parens(a) = e { a } else { e };
        matches!(e, Expr::Apply { op: Op::Plus | Op::Minus, .. })
    };
    match e {
        Expr::Real(_) | Expr::Id { .. } => true,
        Expr::Parens(a) => finished(a),
        Expr::Apply { op, args } => {
            args.iter().all(finished)
                && match (op, args.as_slice()) {
                    (Op::Neg, [a]) => matches!(a, Expr::Real(_)) || !number(a),
                    (Op::Plus | Op::Minus, [a, b]) => {
                        a != b && !(number(a) || number(b)) || {
                            let (n, o) = if number(a) { (a, b) } else { (b, a) };
                            matches!(n, Expr::Real(_)) && !is(n, "0") && !number(o) && !sum(o)
                        }
                    }
                    (Op::Mult, [a, b]) => {
                        !number(b)
                            && a != b
                            && !(sum(a) || sum(b))
                            && (!number(a)
                                || matches!(a, Expr::Real(_)) && !is(a, "0") && !is(a, "1"))
                    }
                    (Op::Pow, [a, b]) => {
                        !number(a) && matches!(b, Expr::Real(_)) && !is(b, "0") && !is(b, "1")
                    }
                    _ => false,
                }
        }
        _ => false,
    }
}

/// `(e^1)^2` as `e^2`, which is what a derivative put in at a point comes back as.
fn tidy_e(e: Expr) -> Expr {
    let is_e =
        |x: &Expr| matches!(x, Expr::Id { name, .. } if name.base == "e" && name.sub.is_none());
    match e {
        Expr::Apply { op: Op::Pow, args } if args.len() == 2 => {
            let mut args: Vec<Expr> = args.into_iter().map(tidy_e).collect();
            let one = matches!(&args[0], Expr::Apply { op: Op::Pow, args: i }
                if i.len() == 2 && is_e(&i[0]) && matches!(&i[1], Expr::Real(r) if r == "1"));
            if one {
                args[0] = Expr::id("e");
            }
            if is_e(&args[0]) && matches!(&args[1], Expr::Real(r) if r == "1") {
                return args.remove(0);
            }
            Expr::Apply { op: Op::Pow, args }
        }
        Expr::Apply { op, args } => {
            Expr::Apply { op, args: args.into_iter().map(tidy_e).collect() }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(tidy_e(*a))),
        Expr::Call { func, args } => {
            Expr::Call { func, args: args.into_iter().map(tidy_e).collect() }
        }
        other => other,
    }
}

fn keywords(lines: &[&Expr]) -> Option<Expr> {
    match lines {
        [] => None,
        [one] => Some((*one).clone()),
        many => Some(Expr::Stack(many.iter().map(|l| (*l).clone()).collect())),
    }
}

/// The digits of `float`, if that is the only keyword.
fn only_float(lines: &[&Expr]) -> Option<u32> {
    let [line] = lines else { return None };
    if matches!(line, Expr::Id { name, .. } if name.base == "float" && name.sub.is_none()) {
        return Some(20);
    }
    match after(line, "float")? {
        [] => Some(20),
        [Expr::Real(n)] => n.parse().ok(),
        _ => None,
    }
}

/// `e` without conjugates: `i` gets the other sign under one, and names without a value count as real,
/// as in Mathcad (`x̄ →` is `x`).
fn unconjugate(e: &Expr, under: bool, scope: &Scope, defs: &Defs) -> Expr {
    let f = |x: &Expr| unconjugate(x, under, scope, defs);
    let all = |v: &[Expr]| v.iter().map(f).collect::<Vec<_>>();
    match e {
        Expr::Apply { op: Op::Conjugate, args } if args.len() == 1 => {
            let e = unconjugate(&args[0], !under, scope, defs);
            if binding(&e) < 9 { bracketed(e) } else { e }
        }
        Expr::Real(s) if under && hypatia_model::imag_literal(s).is_some() => {
            bracketed(Expr::apply(Op::Neg, [e.clone()]))
        }
        Expr::Id { name, .. }
            if under && matches!(scope.get(name), Some(Value::Complex(_) | Value::Nested(_))) =>
        {
            defs.get(name).map_or_else(|| e.clone(), |d| bracketed(f(d)))
        }
        Expr::Parens(a) => Expr::Parens(Box::new(f(a))),
        Expr::Eval { expr, .. } if under => f(expr),
        // `3 + 4i` as `3 − 4i`.
        Expr::Apply { op: op @ (Op::Plus | Op::Minus), args }
            if under
                && matches!(args.as_slice(), [_, Expr::Real(s)]
                    if hypatia_model::imag_literal(s).is_some()) =>
        {
            let op = if *op == Op::Plus { Op::Minus } else { Op::Plus };
            Expr::apply(op, [f(&args[0]), args[1].clone()])
        }
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: all(items) }
        }
        other => other.clone(),
    }
}

/// The range variables in `e`, also where a formula does not run through them: in the limits of a sum.
/// Those that are a whole place of a matrix stay together there.
fn ranges_left(e: &Expr, scope: &Scope) -> Vec<Ident> {
    let mut out = vec![];
    crate::plot::names(e, &mut vec![], &mut out, false);
    out.retain(|n| matches!(scope.get(n), Some(Value::Range(_))));
    if out.is_empty() {
        return out;
    }
    // Without the places of matrices.
    fn without(e: &Expr) -> Expr {
        let all = |v: &[Expr]| v.iter().map(without).collect::<Vec<_>>();
        match e {
            Expr::Matrix { rows, cols, items } => {
                let place = |a: &Expr| match a {
                    Expr::Id { .. } => Expr::Placeholder,
                    a => without(a),
                };
                Expr::Matrix { rows: *rows, cols: *cols, items: items.iter().map(place).collect() }
            }
            Expr::Parens(a) => without(a),
            Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
            Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
            e => e.clone(),
        }
    }
    let mut left = vec![];
    crate::plot::names(&without(e), &mut vec![], &mut left, false);
    out.retain(|n| left.contains(n));
    out
}

/// Whether the range variable is a whole place of a matrix in `e`, where it stays together.
fn in_a_place(e: &Expr, range: &Ident) -> bool {
    let is = |e: &Expr| matches!(e, Expr::Id { name, .. } if name == range);
    match e {
        Expr::Matrix { items, .. } => items.iter().any(|a| is(a) || in_a_place(a, range)),
        Expr::Parens(a) => in_a_place(a, range),
        Expr::Apply { args, .. } => args.iter().any(|a| in_a_place(a, range)),
        Expr::Call { func, args } => {
            in_a_place(func, range) || args.iter().any(|a| in_a_place(a, range))
        }
        _ => false,
    }
}

/// The longest column before `→`. Mathcad has nothing after a minute and a half for 2000 values.
const MOST_VALUES: usize = 10_000;

fn not_too_many(values: &[f64]) -> Result<(), Error> {
    if values.len() <= MOST_VALUES {
        return Ok(());
    }
    let n = values.len();
    Err(Error::Symbolic(format!("Zu viele Werte vor →: {n}, höchstens {MOST_VALUES}.")))
}

/// `expr →` for every value of its range variable: a column. A value has 15 digits.
fn run_through(
    range: &Ident,
    expr: &Expr,
    command: &Option<Box<Expr>>,
    (scope, exact, defs): (&Scope, &Exact, &Defs),
    sym: &mut (dyn Symbolic + Send),
) -> Result<Expr, Error> {
    let Some(Value::Range(values)) = scope.get(range) else {
        return Err(Error::Undefined(range.clone()));
    };
    not_too_many(values)?;
    let values = values.clone();
    let mut scope = scope.clone();
    let mut items = vec![];
    for v in values {
        let v = format!("{v:.14e}").parse().unwrap_or(v);
        scope.insert(range.clone(), Value::Real(v));
        let one =
            Expr::SymEval { expr: Box::new(expr.clone()), command: command.clone(), result: None };
        let Expr::SymEval { result: Some(r), .. } = fill(&one, &scope, exact, defs, sym)? else {
            return Err(Error::Dimension);
        };
        // Several solutions are a column of their own.
        items.push(as_column(*r));
    }
    Ok(Expr::Matrix { rows: items.len(), cols: 1, items })
}

/// The right side of `lhs := expr →`, if there are range variables in it. A range itself can get a
/// second name; other than that only places of a matrix can be defined with one, and there the name stays.
fn defined_with_ranges(
    lhs: &Expr,
    rhs: &Expr,
    (scope, exact, defs): (&Scope, &Exact, &Defs),
    sym: &mut (dyn Symbolic + Send),
) -> Result<Option<Expr>, Error> {
    let Expr::SymEval { expr, command, .. } = rhs else { return Ok(None) };
    let params: &[Expr] = match lhs {
        Expr::Call { func, args } if matches!(func.as_ref(), Expr::Id { .. }) => args,
        _ => &[],
    };
    let is_param =
        |n: &Ident| params.iter().any(|p| matches!(p, Expr::Id { name, .. } if name == n));
    let mut left = ranges_left(expr, scope);
    if left.is_empty() {
        return Ok(None);
    }
    let bare = if let Expr::Parens(a) = expr.as_ref() { a } else { expr };
    let no_keyword = matches!(command.as_deref(), None | Some(Expr::Placeholder));
    if let (Expr::Id { .. }, Expr::Id { name, .. }, true) = (lhs, bare.as_ref(), no_keyword)
        && let Some(r) = exact.ranges.get(name)
    {
        return Ok(Some(Expr::SymEval {
            expr: expr.clone(),
            command: command.clone(),
            result: Some(Box::new(r.clone())),
        }));
    }
    let index = crate::sheet::index_ranges(lhs, scope);
    left.retain(|n| !index.contains(n) && !is_param(n));
    if !left.is_empty() {
        return Err(Error::Ranges(left));
    }
    let mut scope = scope.clone();
    scope.retain(|n, v| !(matches!(v, Value::Range(_)) && (index.contains(n) || is_param(n))));
    fill(rhs, &scope, exact, defs, sym).map(Some)
}

/// Several solutions are a column.
fn as_column(result: Expr) -> Expr {
    match result {
        Expr::Sequence(items) if !items.is_empty() => {
            Expr::Matrix { rows: items.len(), cols: 1, items }
        }
        r => r,
    }
}

/// The same for the right side of a definition, whose name stands for the column.
fn solutions_as_column(rhs: Expr) -> Expr {
    match rhs {
        Expr::SymEval { expr, command, result: Some(r) } => {
            Expr::SymEval { expr, command, result: Some(Box::new(as_column(*r))) }
        }
        rhs => rhs,
    }
}

/// `e` with every `→` worked out by `sym`.
pub fn fill(
    e: &Expr,
    scope: &Scope,
    exact: &Exact,
    defs: &Defs,
    sym: &mut (dyn Symbolic + Send),
) -> Result<Expr, Error> {
    let mut f = |x: &Expr| fill(x, scope, exact, defs, sym);
    Ok(match e {
        // One arrow goes on with the result of the other.
        Expr::SymEval { expr, command, .. } if matches!(**expr, Expr::SymEval { .. }) => {
            let first = f(expr)?;
            let Expr::SymEval { result: Some(r), .. } = &first else {
                return Err(Error::Dimension);
            };
            let from = Box::new(as_column((**r).clone()));
            let next = Expr::SymEval { expr: from, command: command.clone(), result: None };
            let Expr::SymEval { result, .. } = f(&next)? else { return Err(Error::Dimension) };
            Expr::SymEval { expr: Box::new(first), command: command.clone(), result }
        }
        Expr::SymEval { expr, command, .. } => {
            // `explicit` is plain substitution, done here; the other lines go to the engine.
            let lines: Vec<&Expr> = match command.as_deref() {
                Some(Expr::Stack(l)) => l.iter().collect(),
                Some(c) => vec![c],
                None => Vec::new(),
            };
            // A function by its name alone; those of Mathcad itself and unknown ones stay.
            let (own, order) = crate::calculus::primed(expr).unwrap_or((expr, 0));
            if let Expr::Id { name, .. } = own
                && lines.iter().all(|l| {
                    let word = |w| matches!(l, Expr::Id { name, .. } if name.base == w);
                    **l == Expr::Placeholder
                        || ["simplify", "expand", "factor"].iter().any(|w| word(*w))
                })
            {
                let result = match scope.get(name) {
                    Some(Value::Func(_)) => Some(Expr::id("function")),
                    None if order > 0 => Some((**expr).clone()),
                    _ => None,
                };
                if let Some(result) = result {
                    return Ok(Expr::SymEval {
                        expr: expr.clone(),
                        command: command.clone(),
                        result: Some(Box::new(result)),
                    });
                }
            }
            // `explicit` goes through a range: a column with one entry for each of its values.
            if let Some(names) = lines.first().and_then(|l| explicit_names(l))
                && let [range] = crate::expr::range_names(expr, scope).as_slice()
                && let Some(Value::Range(values)) = scope.get(range)
            {
                not_too_many(values)?;
                let names: Vec<&Ident> = names.into_iter().filter(|n| *n != range).collect();
                let mut left = vec![Expr::id("explicit")];
                left.extend(lines[1..].iter().map(|l| (*l).clone()));
                let mut items = vec![];
                for v in values {
                    let v = value_as_formula(&Value::Real(*v)).ok_or(Error::Dimension)?;
                    let one = put_in_written(&at_value(expr, range, &v), &names, exact, true);
                    let command = Some(Box::new(Expr::Stack(left.clone())));
                    items.push(
                        match f(&Expr::SymEval { expr: Box::new(one), command, result: None })? {
                            Expr::SymEval { result: Some(r), .. } => *r,
                            other => other,
                        },
                    );
                }
                return Ok(Expr::SymEval {
                    expr: expr.clone(),
                    command: command.clone(),
                    result: Some(Box::new(Expr::Matrix { rows: items.len(), cols: 1, items })),
                });
            }
            match crate::expr::range_names(expr, scope).as_slice() {
                [] => {}
                [range] if in_a_place(expr, range) => {
                    return Err(Error::Ranges(vec![range.clone()]));
                }
                [range] => {
                    let r = run_through(range, expr, command, (scope, exact, defs), sym)?;
                    return Ok(Expr::SymEval {
                        expr: expr.clone(),
                        command: command.clone(),
                        result: Some(Box::new(r)),
                    });
                }
                _ if lines.first().is_some_and(|l| explicit_names(l).is_some()) => {}
                many => return Err(Error::Ranges(many.to_vec())),
            }
            // False once an argument other than the variable itself is put in.
            let mut done = true;
            let mut current = unprime(expr, scope, exact, sym, &mut done)?;
            let primed = current != **expr;
            current = unconjugate(&current, false, scope, defs);
            if !lines.first().is_some_and(|l| explicit_names(l).is_some()) {
                current = at_their_values(&current, scope, exact, sym)?;
                current = at_places(&current, scope, exact, &[], sym)?;
            }
            let mut rest: Vec<&Expr> = Vec::new();
            let mut explicit_done = false;
            let mut cleared = false;
            for l in lines {
                // After `explicit` there is nothing left for `clear` to do: Mathcad accepts it (as the
                // first keyword it is an error). Only the names that are left get their values then.
                if explicit_done && is_clear(l) {
                    cleared = true;
                    continue;
                }
                match explicit_names(l) {
                    Some(names) if rest.is_empty() => {
                        if !names.is_empty() {
                            current = put_in_written(&current, &names, exact, false);
                        }
                        explicit_done = true;
                    }
                    Some(_) => rest.push(l),
                    None => rest.push(l),
                }
            }
            // `expand; clear, a` is the same as no keyword.
            let word = |l: &Expr, w: &str| matches!(l, Expr::Id { name, .. } if name.base == w && name.sub.is_none());
            let plain = matches!(rest.as_slice(), [l, c]
                if (word(l, "expand") || word(l, "factor")) && is_clear(c));
            if plain {
                rest.clear();
            }
            let as_written = explicit_done && rest.is_empty();
            for l in &rest {
                // Mathcad puts the value in, and then there is nothing to solve for.
                let defined = after(l, "solve").unwrap_or_default().iter().find_map(|e| match e {
                    Expr::Id { name, .. } if scope.contains_key(name) => Some(name),
                    _ => None,
                });
                if let Some(name) = defined {
                    return Err(Error::Symbolic(format!(
                        "solve: „{name}“ hat schon einen Wert.\nVorher mit clear({name}) löschen."
                    )));
                }
            }
            let rest: Vec<Expr> =
                rest.into_iter().map(|l| known_in(l, scope, exact)).collect::<Result<_, _>>()?;
            let rest: Vec<&Expr> = rest.iter().collect();
            // Equations below one another are solved together, and stay equations otherwise.
            if let Expr::Matrix { rows, cols, items } = &current
                && !rest.iter().all(|l| matches!(l, Expr::Placeholder))
                && (rest.iter().any(|l| after(l, "solve").is_some())
                    || items.iter().any(|e| matches!(e, Expr::Apply { op: Op::Equal, .. })))
            {
                let mut known = vec![];
                for e in items {
                    known.push(settle(e, scope, exact, &[])?);
                }
                let input = Expr::Matrix { rows: *rows, cols: *cols, items: known };
                let result = sym.symbolic(&input, keywords(&rest).as_ref());
                return Ok(Expr::SymEval {
                    expr: expr.clone(),
                    command: command.clone(),
                    result: Some(Box::new(result.map_err(Error::Symbolic)?)),
                });
            }
            // In the limits of a sum, or from the body of a function.
            if !as_written {
                let left = ranges_left(&settle(&current, scope, exact, &[])?, scope);
                if !left.is_empty() {
                    return Err(Error::Ranges(left));
                }
            }
            let nothing_left = rest.iter().all(|l| matches!(l, Expr::Placeholder));
            // Matrices work entry by entry; what comes to a number goes on like any other formula.
            let mut matrix_result = None;
            let mut from_matrix = None;
            if !primed && !as_written {
                use crate::symmatrix::Outcome;
                let simplify = &mut |x: &Expr, how: Entry| {
                    if matches!(how, Entry::Plain | Entry::Expanded)
                        && let Some(x) = sym.exact(x)
                    {
                        return Ok(x);
                    }
                    // A range variable alone in a place stays together there.
                    if let Expr::Id { name, .. } = x
                        && let Some(Value::Range(_)) = scope.get(name)
                        && let Some(r) = exact.ranges.get(name)
                    {
                        return Ok(r.clone());
                    }
                    let input = names_again(settle(x, scope, exact, &[])?);
                    sym.entry(&input, how).map_err(Error::Symbolic)
                };
                match crate::symmatrix::evaluate(&current, defs, scope, simplify)? {
                    Outcome::None => {}
                    Outcome::Scalar(s, fractions) => {
                        current = s;
                        from_matrix = Some(if fractions { Entry::Apart } else { Entry::Alone });
                    }
                    Outcome::Matrix(Expr::Matrix { rows, cols, items }, fractions)
                        if !nothing_left =>
                    {
                        let cmd = keywords(&rest);
                        let float = only_float(&rest);
                        let items = items
                            .iter()
                            .map(|x| {
                                match float {
                                    Some(digits) if fractions => {
                                        sym.entry(x, Entry::Decimal(digits))
                                    }
                                    _ if fractions => sym.fraction(x, cmd.as_ref()),
                                    _ => sym.symbolic(x, cmd.as_ref()),
                                }
                                .map_err(Error::Symbolic)
                            })
                            .collect::<Result<_, _>>()?;
                        matrix_result = Some(Expr::Matrix { rows, cols, items });
                    }
                    Outcome::Eigenvalues(p) if nothing_left => {
                        let solve = vec![Expr::id("solve"), Expr::id(crate::symmatrix::UNKNOWN)];
                        let input = names_again(settle(&p, scope, exact, &[])?);
                        let found = sym.symbolic(&input, Some(&Expr::Sequence(solve)));
                        // The other way round than `solve` gives them (as recorded).
                        let mut items = match found.map_err(Error::Symbolic)? {
                            Expr::Sequence(all) => all,
                            one => vec![one],
                        };
                        items.reverse();
                        matrix_result = Some(Expr::Matrix { rows: items.len(), cols: 1, items });
                    }
                    Outcome::Eigenvalues(_) => {
                        return Err(Error::Unsupported("Schlüsselwort nach eigenvals"));
                    }
                    Outcome::Matrix(m, _) | Outcome::Done(m) => matrix_result = Some(m),
                }
            }
            // Mathcad works with them on (`det` of a matrix with `i` is `(0..2)·a − 1`), which means nothing.
            let mut left = vec![];
            for e in matrix_result.iter().chain(from_matrix.map(|_| &current)) {
                crate::plot::names(e, &mut vec![], &mut left, false);
            }
            left.retain(|n| matches!(scope.get(n), Some(Value::Range(_))));
            if !left.is_empty() {
                return Err(Error::Ranges(left));
            }
            let result = if let Some(m) = matrix_result {
                m
            } else if nothing_left && let Some(e) = sym.exact(&current) {
                e
            } else if (command.is_some() && rest.is_empty() && !plain)
                || (primed && done && nothing_left)
            {
                current
            } else {
                let called = matches!(&current, Expr::Call { .. });
                // Behind `explicit` the names that are not in its list stay names.
                let current = if explicit_done && !cleared {
                    current
                } else {
                    names_again(settle(&current, scope, exact, &[])?)
                };
                let input = match unconjugate(&current, false, scope, defs) {
                    Expr::Parens(a) => *a,
                    e => e,
                };
                if called && nothing_left && decimal(&input) && finished(&input) {
                    // Only the function's formula, with nothing to work out in it: the engine
                    // would write its decimals out.
                    return Ok(Expr::SymEval {
                        expr: expr.clone(),
                        command: command.clone(),
                        result: Some(Box::new(input)),
                    });
                }
                let cmd = keywords(&rest);
                let worked = if let Some(how) = from_matrix.filter(|_| nothing_left) {
                    sym.entry(&input, how)
                } else {
                    sym.symbolic(&input, cmd.as_ref())
                };
                let worked = worked.map_err(Error::Symbolic)?;
                if primed { tidy_e(worked) } else { worked }
            };
            Expr::SymEval {
                expr: expr.clone(),
                command: command.clone(),
                result: Some(Box::new(names_again(result))),
            }
        }
        Expr::Define { lhs, rhs, global } => {
            let rhs = match defined_with_ranges(lhs, rhs, (scope, exact, defs), sym)? {
                Some(r) => r,
                None => fill(rhs, scope, exact, defs, sym)?,
            };
            let rhs = Box::new(solutions_as_column(rhs));
            Expr::Define { lhs: lhs.clone(), rhs, global: *global }
        }
        Expr::Eval { expr, unit } => Expr::Eval { expr: Box::new(f(expr)?), unit: unit.clone() },
        other => other.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_puts_definitions_in_as_mathcad_does() {
        let n = |s: &str| Expr::Real(s.into());
        let sum = Expr::apply(Op::Plus, [n("2"), n("1")]);
        let a = Ident::new("a");
        let x = Expr::id("x");
        let a_id = Expr::id("a");
        let mut defs = Defs::new();
        defs.insert(a.clone(), sum.clone());
        let put = |e: &Expr| put_in(e, &[&a], &defs);
        // x + a: grouped to the left, no brackets.
        let got = put(&Expr::apply(Op::Plus, [x.clone(), a_id.clone()]));
        assert_eq!(
            got,
            Expr::apply(Op::Plus, [Expr::apply(Op::Plus, [x.clone(), n("2")]), n("1")])
        );
        // x · a: the sum keeps brackets.
        let got = put(&Expr::apply(Op::Mult, [x.clone(), a_id.clone()]));
        assert_eq!(got, Expr::apply(Op::Mult, [x.clone(), Expr::Parens(Box::new(sum.clone()))]));
        // x - a too.
        let got = put(&Expr::apply(Op::Minus, [x.clone(), a_id]));
        assert_eq!(got, Expr::apply(Op::Minus, [x, Expr::Parens(Box::new(sum))]));
    }

    #[test]
    fn names_stand_for_the_formulas_they_were_defined_with() {
        let n = |s: &str| Expr::Real(s.into());
        let id = Expr::id;
        let plus = |a, b| Expr::apply(Op::Plus, [a, b]);
        let (mut scope, mut exact) = (Scope::new(), Exact::default());
        let undefined = Err(Error::Undefined(Ident::new("x")));
        let real = |v| Ok(Some(Value::Real(v)));
        // f(x) := b·x² with b := 3, g(x) := f(x) + 1, then another b.
        exact.define(&id("b"), &n("3"), &real(3.0), &scope);
        let square = Expr::apply(Op::Pow, [id("x"), n("2")]);
        let f = Expr::apply(Op::Mult, [id("b"), square]);
        let call = |f: &str, a: Expr| Expr::call(Expr::id(f), [a]);
        exact.define(&call("f", id("x")), &f, &Ok(None), &scope);
        exact.define(&call("g", id("x")), &plus(call("f", id("x")), n("1")), &Ok(None), &scope);
        exact.define(&id("b"), &n("4"), &real(4.0), &scope);
        let out = |e: &Expr, scope: &Scope, exact: &Exact| {
            settle(e, scope, exact, &[]).map(|e| e.to_string())
        };
        let e = call("g", plus(id("a"), n("1")));
        assert_eq!(out(&e, &scope, &exact).unwrap(), "3*(a + 1)^2 + 1");
        let wrong = Expr::call(id("g"), [n("1"), n("2")]);
        assert!(matches!(out(&wrong, &scope, &exact), Err(Error::ArgCount { .. })));
        // h := x + 1 without a value for x; the x defined later is another one.
        exact.define(&id("h"), &plus(id("x"), n("1")), &undefined, &scope);
        scope.insert(Ident::new("x"), Value::Real(7.0));
        exact.define(&id("x"), &n("7"), &real(7.0), &scope);
        assert_eq!(out(&plus(id("h"), id("x")), &scope, &exact).unwrap(), "(x + 1) + 7");
        // Worked out: the number.
        let third = Expr::apply(Op::Div, [n("1"), n("3")]);
        exact.define(&id("t"), &Expr::eval(third.clone()), &real(1.0 / 3.0), &scope);
        assert_eq!(out(&id("t"), &scope, &exact).unwrap(), "0.33333333333333331");
        exact.define(&id("t"), &third, &real(1.0 / 3.0), &scope);
        assert_eq!(out(&id("t"), &scope, &exact).unwrap(), "(1/3)");
    }

    #[test]
    fn literals_as_mathcad_writes_them() {
        assert_eq!(literal(-0.8416212335729144), "-0.84162123357291441");
        assert_eq!(literal(503.08062336594776), "503.08062336594776");
        assert_eq!(literal(-1.9599639845400552), "-1.9599639845400552");
        assert_eq!(literal(40.0), "40");
        assert_eq!(literal(0.1), "0.1");
        assert_eq!(literal(1.5e-7), "0.00000015");
        assert_eq!(literal(1.0 / 70000.0), "0.000014285714285714285");
        assert_eq!(literal(2f64.powi(60)), "1152921504606847000.0");
        assert_eq!(literal(1e20), "100000000000000000000.0");
    }
}
