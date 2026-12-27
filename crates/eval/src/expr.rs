use crate::Error;
use crate::builtins::{self, Builtin};
use crate::complex::{self, Cx};
use hypatia_model::{Expr, Ident, Op, imag_literal};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Real(f64),
    /// Never with an imaginary part of exactly 0: that is a `Real` (see [`Value::complex`]).
    Complex(Cx),
    Str(String),
    Func(Func),
    Matrix(crate::matrix::Matrix),
    /// A matrix with entries that are not all real numbers: matrices of their own, or complex.
    Nested(Nested),
    /// `0..5`: a formula with such a name is worked out for one value after the other, see
    /// [`each`]. No operator takes the range itself.
    Range(Vec<f64>),
}

/// See [`Value::Nested`].
#[derive(Debug, Clone, PartialEq)]
pub struct Nested {
    pub rows: usize,
    pub cols: usize,
    /// Down the columns.
    pub items: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Func {
    Builtin(&'static Builtin),
    User(Arc<UserFn>),
}

#[derive(Debug, PartialEq)]
pub struct UserFn {
    pub name: Ident,
    pub params: Vec<Ident>,
    pub body: Expr,
    /// The names in the body as they were at the definition.
    pub scope: Scope,
    pub stamp: crate::kept::Stamp,
}

pub type Scope = HashMap<Ident, Value>;

/// Nesting of expressions and calls together. `sheet::STACK_BYTES` must be enough for it.
const MAX_DEPTH: usize = 1000;

impl Value {
    /// As Mathcad stores it: no imaginary part, no complex number.
    pub fn complex(z: Cx) -> Value {
        if z.im == 0.0 { Value::Real(z.re) } else { Value::Complex(z) }
    }

    /// The matrix with these entries, down the columns; a range among them is a column.
    pub(crate) fn of_items(rows: usize, cols: usize, items: Vec<Value>) -> Value {
        match all_real(&items) {
            Some(data) => Value::Matrix(crate::matrix::Matrix::new(rows, cols, data)),
            None => {
                let items = items.into_iter().map(Value::listed).collect();
                Value::Nested(Nested { rows, cols, items })
            }
        }
    }

    /// A range as the column of its values, as it is shown; anything else as it is.
    pub(crate) fn listed(self) -> Value {
        match self {
            Value::Range(v) => Value::Matrix(crate::matrix::Matrix::new(v.len(), 1, v)),
            v => v,
        }
    }

    pub(crate) fn cx(&self) -> Result<Cx, Error> {
        match self {
            Value::Real(v) => Ok(Cx::real(*v)),
            Value::Complex(z) => Ok(*z),
            _ => Err(Error::NotANumber),
        }
    }

    pub fn real(&self) -> Result<f64, Error> {
        match self {
            Value::Real(v) => Ok(*v),
            _ => Err(Error::NotANumber),
        }
    }
}

fn finite(v: f64) -> Result<Value, Error> {
    if v.is_finite() { Ok(Value::Real(v)) } else { Err(Error::Overflow) }
}

pub fn eval(e: &Expr, scope: &Scope, depth: usize) -> Result<Value, Error> {
    if depth > MAX_DEPTH {
        return Err(Error::TooDeep);
    }
    if crate::kept::given_up() {
        return Err(Error::Stopped);
    }
    match e {
        Expr::Real(s) => match imag_literal(s) {
            Some((digits, _)) => {
                let v: f64 = digits.parse().map_err(|_| Error::NotANumber)?;
                finite(v).map(|_| Value::complex(Cx::new(0.0, v)))
            }
            None => finite(s.parse().map_err(|_| Error::NotANumber)?),
        },
        Expr::Str(s) => Ok(Value::Str(s.clone())),
        Expr::Id { name, .. } => lookup(name, scope),
        Expr::Placeholder => Err(Error::Placeholder),
        Expr::Parens(e) | Expr::Eval { expr: e, .. } => eval(e, scope, depth + 1),
        Expr::Apply {
            op:
                op @ (Op::Derivative | Op::PartDerivative | Op::Integral | Op::Summation | Op::Product),
            args,
        } => crate::calculus::template(*op, args, scope, depth),
        Expr::Apply { op: Op::Range, args } => range(args, scope, depth),
        // `h := f′`
        Expr::Apply { op: Op::FunctionDerivative, .. } => {
            let (f, order) = crate::calculus::primed(e).ok_or(Error::Placeholder)?;
            let f = crate::calculus::derived(f, order, scope, depth)?;
            Ok(Value::Func(Func::User(Arc::new(f))))
        }
        Expr::Apply { op: Op::Vectorize, args } => match args.as_slice() {
            [a] => eval_vec(a, scope, depth + 1),
            _ => Err(Error::Placeholder),
        },
        Expr::Apply { op: Op::Conjugate, args } => match args.as_slice() {
            [a] => conjugate(eval(a, scope, depth + 1)?),
            _ => Err(Error::Placeholder),
        },
        Expr::Apply { op, args } => {
            let vals = values(args, scope, depth)?;
            if vals.iter().any(|v| matches!(v, Value::Matrix(_))) {
                let mut vals = vals;
                if matches!(op, Op::Column | Op::Row)
                    && let Some(Value::Real(n)) = vals.get_mut(1)
                {
                    *n -= origin(scope);
                }
                return crate::matrix::apply(*op, &vals);
            }
            if let Some(reals) = all_real(&vals) {
                match apply(*op, &reals) {
                    // The true result is complex.
                    Err(Error::Complex) => {}
                    r => return finite(r?),
                }
            }
            let z = apply_complex(*op, &vals)?;
            if z.is_finite() { Ok(Value::complex(z)) } else { Err(Error::Overflow) }
        }
        Expr::Call { func, args } => call(func, args, scope, depth),
        // Solved by the symbolic engine where there is one; else the file's result is used.
        Expr::SymEval { result: Some(r), .. } => eval(r, scope, depth + 1),
        Expr::SymEval { result: None, .. } => Err(Error::Unsupported("symbolische Auswertung")),
        Expr::Define { .. } => Err(Error::Unsupported("Definition in einem Ausdruck")),
        Expr::Matrix { rows, cols, items } => {
            let items = values(items, scope, depth)?;
            if items.iter().any(|v| matches!(v, Value::Str(_) | Value::Func(_))) {
                return Err(Error::NotANumber);
            }
            Ok(Value::of_items(*rows, *cols, items))
        }
        Expr::Sequence(_) | Expr::Stack(_) => Err(Error::Unsupported("Liste")),
        Expr::Raw(_) => Err(Error::Unsupported("unbekannter Ausdruck")),
    }
}

/// `a..b` or `a, a2..b`: all its values, the step being 1, -1 or `a2 - a`.
fn range(args: &[Expr], scope: &Scope, depth: usize) -> Result<Value, Error> {
    let real = |e: &Expr| eval(e, scope, depth + 1)?.real();
    let (a, step, b) = match args {
        [Expr::Sequence(l), end] => match l.as_slice() {
            [a, n] => {
                let (a, n) = (real(a)?, real(n)?);
                (a, n - a, real(end)?)
            }
            _ => return Err(Error::Placeholder),
        },
        [a, end] => {
            let (a, b) = (real(a)?, real(end)?);
            (a, if b >= a { 1.0 } else { -1.0 }, b)
        }
        _ => return Err(Error::Placeholder),
    };
    if step == 0.0 {
        return Err(Error::Dimension);
    }
    let n = ((b - a) / step * (1.0 + 1e-12)).floor();
    if !(0.0..1e6).contains(&n) {
        return Err(Error::Dimension);
    }
    Ok(Value::Range((0..=n as usize).map(|k| a + step * k as f64).collect()))
}

/// The names in `e` that are ranges and that it is worked out for one by one, in the order they
/// appear. In the limits of a sum a range is an error, and one that is a whole place of a matrix stays
/// together there (as recorded).
pub fn range_names(e: &Expr, scope: &Scope) -> Vec<Ident> {
    let mut out = vec![];
    crate::plot::names(e, &mut vec![], &mut out, true);
    out.retain(|n| matches!(scope.get(n), Some(Value::Range(_))));
    out
}

/// More steps than this are refused; Mathcad would run for minutes.
const MAX_STEPS: usize = 1_000_000;

/// Do `f` for all combinations of the values of the ranges `names`, the last name running fastest.
pub fn each(
    names: &[Ident],
    scope: &mut Scope,
    f: &mut dyn FnMut(&mut Scope) -> Result<(), Error>,
) -> Result<(), Error> {
    let ranges: Vec<Vec<f64>> = names
        .iter()
        .map(|n| match scope.get(n) {
            Some(Value::Range(v)) => Ok(v.clone()),
            _ => Err(Error::Undefined(n.clone())),
        })
        .collect::<Result<_, _>>()?;
    let steps = ranges.iter().try_fold(1usize, |n, v| n.checked_mul(v.len()));
    let Some(steps) = steps.filter(|n| *n <= MAX_STEPS) else { return Err(Error::Dimension) };
    let mut run = || {
        for k in 0..steps {
            let mut rest = k;
            for (n, v) in names.iter().zip(&ranges).rev() {
                scope.insert(n.clone(), Value::Real(v[rest % v.len()]));
                rest /= v.len();
            }
            f(scope)?;
        }
        Ok(())
    };
    let done = run();
    for (n, v) in names.iter().zip(ranges) {
        scope.insert(n.clone(), Value::Range(v));
    }
    done
}

/// The value of a whole formula: with ranges in it, a column with one entry for each value.
pub fn eval_each(e: &Expr, scope: &Scope) -> Result<Value, Error> {
    let names = range_names(e, scope);
    if names.is_empty() {
        return eval(e, scope, 0).map(Value::listed);
    }
    let mut items = vec![];
    each(&names, &mut scope.clone(), &mut |s| {
        items.push(eval(e, s, 0)?);
        Ok(())
    })?;
    Ok(Value::of_items(items.len(), 1, items))
}

/// The argument of a vectorize arrow: operators work on the places of matrices one by one,
/// a number joins every place.
fn eval_vec(e: &Expr, scope: &Scope, depth: usize) -> Result<Value, Error> {
    if depth > MAX_DEPTH {
        return Err(Error::TooDeep);
    }
    match e {
        Expr::Parens(inner) => eval_vec(inner, scope, depth + 1),
        Expr::Apply { op, args }
            if !matches!(
                op,
                Op::Derivative | Op::PartDerivative | Op::Integral | Op::Summation | Op::Product
            ) =>
        {
            let vals = args
                .iter()
                .map(|a| eval_vec(a, scope, depth + 1))
                .collect::<Result<Vec<_>, _>>()?;
            let Some(shape) = vals.iter().find_map(|v| match v {
                Value::Matrix(m) => Some((m.rows, m.cols)),
                _ => None,
            }) else {
                return eval(e, scope, depth);
            };
            if vals.iter().any(|v| matches!(v, Value::Matrix(m) if (m.rows, m.cols) != shape)) {
                return Err(Error::Dimension);
            }
            let mut data = Vec::with_capacity(shape.0 * shape.1);
            for i in 0..shape.0 * shape.1 {
                let reals = vals
                    .iter()
                    .map(|v| match v {
                        Value::Matrix(m) => Ok(m.data[i]),
                        v => v.real(),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                data.push(apply(*op, &reals)?);
            }
            if data.iter().any(|x| !x.is_finite()) {
                return Err(Error::Overflow);
            }
            Ok(Value::Matrix(crate::matrix::Matrix::new(shape.0, shape.1, data)))
        }
        _ => eval(e, scope, depth),
    }
}

/// The conjugate of a number, of a matrix entry by entry.
fn conjugate(v: Value) -> Result<Value, Error> {
    Ok(match v {
        Value::Complex(z) => Value::Complex(z.conj()),
        Value::Nested(m) => {
            let items = m.items.into_iter().map(conjugate).collect::<Result<_, _>>()?;
            Value::Nested(Nested { items, ..m })
        }
        v @ (Value::Real(_) | Value::Matrix(_)) => v,
        _ => return Err(Error::NotANumber),
    })
}

fn values(args: &[Expr], scope: &Scope, depth: usize) -> Result<Vec<Value>, Error> {
    args.iter().map(|a| eval(a, scope, depth + 1)).collect()
}

/// The numbers, if none of the values is complex; an error if one is no number at all.
fn all_real(vals: &[Value]) -> Option<Vec<f64>> {
    vals.iter().map(|v| if let Value::Real(r) = v { Some(*r) } else { None }).collect()
}

fn apply_complex(op: Op, vals: &[Value]) -> Result<Cx, Error> {
    let z = vals.iter().map(Value::cx).collect::<Result<Vec<_>, _>>()?;
    Ok(match (op, z.as_slice()) {
        (Op::Plus, [a, b]) => a.add(*b),
        (Op::Minus, [a, b]) => a.sub(*b),
        (Op::Minus | Op::Neg, [a]) => a.neg(),
        (Op::Mult | Op::Scale, [a, b]) => a.mul(*b),
        (Op::Percent, [a]) => a.mul(Cx::real(0.01)),
        (Op::Div, [a, b]) => a.div(*b)?,
        (Op::Pow, [a, b]) => a.pow(*b)?,
        (Op::Sqrt, [a]) => a.sqrt(),
        (Op::NthRoot, [n, a]) if *n == Cx::real(2.0) => a.sqrt(),
        (Op::NthRoot, [n, a]) => a.pow(Cx::real(1.0).div(*n)?)?,
        (Op::Abs, [a]) => Cx::real(a.abs()),
        // Equal and unequal also work for complex numbers; order does not.
        (Op::Equal, [a, b]) => Cx::real(f64::from(u8::from(a == b))),
        (Op::NotEqual, [a, b]) => Cx::real(f64::from(u8::from(a != b))),
        _ => return Err(Error::Unsupported("komplexe Zahlen in diesem Operator")),
    })
}

/// Mathcad's `ORIGIN`: the number the first index has (0 unless the sheet sets it).
pub(crate) fn origin(scope: &Scope) -> f64 {
    let id = Ident { base: "ORIGIN".into(), sub: None };
    match scope.get(&id) {
        Some(Value::Real(n)) if n.fract() == 0.0 => *n,
        _ => 0.0,
    }
}

fn lookup(name: &Ident, scope: &Scope) -> Result<Value, Error> {
    if let Some(v) = scope.get(name) {
        return Ok(v.clone());
    }
    if name.sub.is_none() {
        if let Some(v) = builtins::constant(&name.base).or(builtins::setting(&name.base)) {
            return Ok(Value::Real(v));
        }
        if let Some(b) = builtins::find(&name.base) {
            return Ok(Value::Func(Func::Builtin(b)));
        }
    }
    Err(Error::Undefined(name.clone()))
}

fn call(func: &Expr, args: &[Expr], scope: &Scope, depth: usize) -> Result<Value, Error> {
    if let Expr::Apply { op: Op::Index, args: base } = func
        && let [base] = base.as_slice()
    {
        let a = eval(base, scope, depth + 1)?;
        let mut idx = values(args, scope, depth)?;
        for i in &mut idx {
            if let Value::Real(n) = i {
                *n -= origin(scope);
            }
        }
        return crate::matrix::element(&a, &idx);
    }
    if let Expr::Id { name, .. } = func
        && name.sub.is_none()
        && !scope.contains_key(name)
        && crate::matrix::NAMES.contains(&name.base.as_str())
    {
        let mut vals = values(args, scope, depth)?;
        // Index arguments count from ORIGIN.
        let first = match name.base.as_str() {
            "csort" | "rsort" => 1,
            "submatrix" => 1,
            _ => vals.len(),
        };
        for v in vals.iter_mut().skip(first) {
            if let Value::Real(n) = v {
                *n -= origin(scope);
            }
        }
        if crate::matrix::is_matrix_function(&name.base, &vals) {
            let r = crate::matrix::call(&name.base, &vals)?;
            return Ok(match r {
                Value::Real(n) if name.base == "last" => Value::Real(n + origin(scope)),
                r => r,
            });
        }
    }
    if let Some((f, order)) = crate::calculus::primed(func) {
        return crate::calculus::prime_call(f, order, args, scope, depth);
    }
    let f = match eval(func, scope, depth + 1)? {
        Value::Func(f) => f,
        _ => {
            return Err(match func {
                Expr::Id { name, .. } => Error::NotAFunction(name.clone()),
                _ => Error::Unsupported("Aufruf eines Ausdrucks"),
            });
        }
    };
    match f {
        Func::Builtin(b) => {
            let vals = values(args, scope, depth)?;
            if let Some(i) = vals.iter().position(|v| matches!(v, Value::Matrix(_))) {
                // As in Mathcad: a scalar function maps over a column vector only; wider matrices and
                // `conj` are errors there (`Re`, `Im` take any matrix).
                let Value::Matrix(m) = &vals[i] else { unreachable!() };
                if (m.cols != 1 && !matches!(b.name, "Re" | "Im")) || b.name == "conj" {
                    return Err(Error::Dimension);
                }
                let mut rest = Vec::new();
                for (j, v) in vals.iter().enumerate() {
                    match v {
                        Value::Real(x) if j != i => rest.push(*x),
                        _ if j == i => rest.push(0.0),
                        _ => return Err(Error::Unsupported("Matrix in dieser Funktion")),
                    }
                }
                let mut data = Vec::with_capacity(m.data.len());
                for x in &m.data {
                    rest[i] = *x;
                    data.push(b.call(&rest)?);
                }
                return Ok(Value::Matrix(crate::matrix::Matrix::new(m.rows, m.cols, data)));
            }
            if let Some(reals) = all_real(&vals) {
                match b.call(&reals) {
                    // `ln(-2)`, `asin(2)`: the result is complex.
                    Err(Error::Complex) => {}
                    r => return Ok(Value::Real(r?)),
                }
            }
            let z = vals.iter().map(Value::cx).collect::<Result<Vec<_>, _>>()?;
            match complex::call(b.name, &z) {
                Some(r) => {
                    let r = r?;
                    if r.is_finite() { Ok(Value::complex(r)) } else { Err(Error::Overflow) }
                }
                None => Err(Error::Unsupported("komplexe Zahlen in dieser Funktion")),
            }
        }
        Func::User(u) => {
            if args.len() != u.params.len() {
                return Err(Error::ArgCount { name: u.name.to_string(), got: args.len() });
            }
            let mut inner = u.scope.clone();
            inner.insert(u.name.clone(), Value::Func(Func::User(u.clone())));
            for (p, a) in u.params.iter().zip(args) {
                inner.insert(p.clone(), eval(a, scope, depth + 1)?);
            }
            eval(&u.body, &inner, depth + 1)
        }
    }
}

fn truth(b: bool) -> f64 {
    f64::from(u8::from(b))
}

fn apply(op: Op, args: &[f64]) -> Result<f64, Error> {
    Ok(match (op, args) {
        (Op::Plus, [a, b]) => a + b,
        (Op::Minus, [a, b]) => a - b,
        (Op::Minus | Op::Neg, [a]) => -a,
        (Op::Mult | Op::Scale, [a, b]) => a * b,
        // Times 0.01, not divided by 100: `1 − 70%` is 0.29999999999999993 in Mathcad's files.
        (Op::Conjugate, [a]) => *a,
        (Op::Percent, [a]) => a * 0.01,
        (Op::Div, [_, b]) if *b == 0.0 => return Err(Error::DivisionByZero),
        (Op::Div, [a, b]) => a / b,
        (Op::Pow, [a, b]) if *a == 0.0 && *b < 0.0 => return Err(Error::DivisionByZero),
        (Op::Pow, [a, b]) if *a < 0.0 && b.fract() != 0.0 => return Err(Error::Complex),
        (Op::Pow, [a, b]) => a.powf(*b),
        (Op::Sqrt, [a]) if *a < 0.0 => return Err(Error::Complex),
        (Op::Sqrt, [a]) => a.sqrt(),
        (Op::NthRoot, [n, _]) if *n == 0.0 => return Err(Error::DivisionByZero),
        // An odd root of a negative number is real, as in Mathcad.
        (Op::NthRoot, [n, a]) if *a < 0.0 && n.fract() == 0.0 && n.rem_euclid(2.0) == 1.0 => {
            -(-a).powf(1.0 / n)
        }
        (Op::NthRoot, [_, a]) if *a < 0.0 => return Err(Error::Complex),
        (Op::NthRoot, [n, a]) => a.powf(1.0 / n),
        (Op::Abs, [a]) => a.abs(),
        (Op::Factorial, [a]) => hypatia_stats::factorial(*a)
            .map_err(|d| Error::Domain { name: "!".to_owned(), rule: d.0.to_owned() })?,
        (Op::Equal, [a, b]) => truth(a == b),
        (Op::NotEqual, [a, b]) => truth(a != b),
        (Op::Less, [a, b]) => truth(a < b),
        (Op::LessOrEqual, [a, b]) => truth(a <= b),
        (Op::Greater, [a, b]) => truth(a > b),
        (Op::GreaterOrEqual, [a, b]) => truth(a >= b),
        (Op::And, [a, b]) => truth(*a != 0.0 && *b != 0.0),
        (Op::Or, [a, b]) => truth(*a != 0.0 || *b != 0.0),
        (Op::Xor, [a, b]) => truth((*a != 0.0) != (*b != 0.0)),
        (Op::Not, [a]) => truth(*a == 0.0),
        _ => return Err(Error::Unsupported("Operator mit dieser Anzahl von Operanden")),
    })
}
