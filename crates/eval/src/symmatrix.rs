//! Symbolic `→` over matrices: sums, products, scalar multiples, powers, the inverse and the transpose of
//! matrices whose entries are exact numbers or names. Each entry is built as a formula and then simplified
//! one by one by the symbolic engine, as Mathcad shows the result entry by entry (as recorded:
//! `matrix-sym*.txt`). Also the functions of matrices (`det`, `rows`, `augment`, `lsolve`, ...), whose result
//! may be a number or formula that the rest is then worked out with, as in `det(A − x·identity(2))`
//! (`symmatrix-*.txt`).

use crate::Value;
use crate::error::Error;
use crate::expr::Scope;
use crate::symbolic::{Defs, Entry, join};
use hypatia_model::{Expr, Ident, Op};

/// A matrix of formulas, entries down the columns.
#[derive(Clone)]
pub struct Mat {
    pub rows: usize,
    pub cols: usize,
    pub items: Vec<Expr>,
}

enum V {
    Scalar(Expr),
    Mat(Mat),
    /// Finished as it is, like `max(a, b)` of names; nothing can be calculated with it.
    Done(Expr),
    /// The polynomial whose zeros are the eigenvalues of a matrix, in [`UNKNOWN`].
    Eigenvalues(Expr),
}

/// A name no sheet has.
pub const UNKNOWN: &str = "λλ";

/// What a formula with matrices comes to.
pub enum Outcome {
    /// No matrix in it.
    None,
    /// A formula without matrices, still to be worked out; whether it has fractions of an inverse in it.
    Scalar(Expr, bool),
    /// The entries simplified one by one, down the columns; whether they come from an inverse.
    Matrix(Expr, bool),
    Done(Expr),
    /// See [`V::Eigenvalues`].
    Eigenvalues(Expr),
}

/// What was found in a formula.
#[derive(Default)]
struct Seen {
    matrix: bool,
    /// An inverse or the like with names in it: its entries are fractions.
    fractions: bool,
    /// How the entries of the last matrix worked out are written.
    last: Option<Entry>,
}

/// Worked out for good: with names one fraction in lowest terms, else a number.
fn settled(e: &Expr, simplify: Simplify) -> Result<Expr, Error> {
    simplify(e, if has_name(e) { Entry::Joined } else { Entry::Expanded })
}

/// Whether there is a name below a fraction line.
fn has_name_below(e: &Expr) -> bool {
    match e {
        Expr::Parens(a) => has_name_below(a),
        Expr::Apply { op: Op::Div, args } => {
            args.get(1).is_some_and(has_name) || args.iter().any(has_name_below)
        }
        Expr::Apply { args, .. } => args.iter().any(has_name_below),
        _ => false,
    }
}

type Simplify<'a> = &'a mut dyn FnMut(&Expr, Entry) -> Result<Expr, Error>;

fn at(m: &Mat, r: usize, c: usize) -> &Expr {
    &m.items[c * m.rows + r]
}

fn from_fn(rows: usize, cols: usize, mut f: impl FnMut(usize, usize) -> Expr) -> Mat {
    let mut items = Vec::with_capacity(rows * cols);
    for c in 0..cols {
        for r in 0..rows {
            items.push(f(r, c));
        }
    }
    Mat { rows, cols, items }
}

fn group(e: Expr) -> Expr {
    match e {
        Expr::Real(_) | Expr::Id { .. } | Expr::Parens(_) => e,
        other => Expr::Parens(Box::new(other)),
    }
}

fn add(a: Expr, b: Expr) -> Expr {
    Expr::apply(Op::Plus, [a, b])
}

fn sub(a: Expr, b: Expr) -> Expr {
    Expr::apply(Op::Minus, [a, group(b)])
}

fn mul(a: Expr, b: Expr) -> Expr {
    Expr::apply(Op::Mult, [group(a), group(b)])
}

fn div(a: Expr, b: Expr) -> Expr {
    Expr::apply(Op::Div, [group(a), group(b)])
}

fn sum(mut terms: Vec<Expr>) -> Expr {
    let mut acc = terms.remove(0);
    for t in terms {
        acc = add(acc, t);
    }
    acc
}

fn product(a: &Mat, b: &Mat) -> Result<Mat, Error> {
    if a.cols != b.rows {
        return Err(Error::Dimension);
    }
    Ok(from_fn(a.rows, b.cols, |r, c| {
        sum((0..a.cols).map(|k| mul(at(a, r, k).clone(), at(b, k, c).clone())).collect())
    }))
}

fn transpose(a: &Mat) -> Mat {
    from_fn(a.cols, a.rows, |r, c| at(a, c, r).clone())
}

fn identity(n: usize) -> Mat {
    from_fn(n, n, |r, c| Expr::real(if r == c { "1" } else { "0" }))
}

/// Determinant by cofactors along the first row (small matrices only).
fn det(a: &Mat) -> Expr {
    match a.rows {
        1 => at(a, 0, 0).clone(),
        n => {
            let mut terms = Vec::new();
            for c in 0..n {
                let minor = from_fn(n - 1, n - 1, |r, k| {
                    at(a, r + 1, if k < c { k } else { k + 1 }).clone()
                });
                let t = mul(at(a, 0, c).clone(), det(&minor));
                terms.push(if c % 2 == 0 { t } else { Expr::apply(Op::Neg, [group(t)]) });
            }
            sum(terms)
        }
    }
}

fn inverse(a: &Mat, simplify: Simplify) -> Result<Mat, Error> {
    if a.rows != a.cols {
        return Err(Error::Dimension);
    }
    let n = a.rows;
    if n > 4 {
        // Cofactors of a big one would take forever.
        let both = augment(&[a, &identity(n)])?;
        let done = eliminate(&both, n, true, simplify)?;
        if done.pivots.len() < n {
            return Err(Error::Singular);
        }
        return Ok(from_fn(n, n, |r, c| at(&done.m, r, n + c).clone()));
    }
    // What the names stand for, so that a number is known as one.
    let mut a = a.clone();
    for x in &mut a.items {
        *x = settled(x, simplify)?;
    }
    let named = a.items.iter().any(has_name);
    let d = settled(&det(&a), simplify)?;
    if is_zero(&d) {
        return Err(Error::Singular);
    }
    let mut out = from_fn(n, n, |r, c| {
        if n == 1 {
            return div(Expr::real("1"), d.clone());
        }
        // Entry (r, c) is the cofactor of (c, r) over the determinant.
        let minor = from_fn(n - 1, n - 1, |i, j| {
            at(&a, if i < c { i } else { i + 1 }, if j < r { j } else { j + 1 }).clone()
        });
        let cof = det(&minor);
        let cof = if (r + c) % 2 == 0 { cof } else { Expr::apply(Op::Neg, [group(cof)]) };
        div(cof, d.clone())
    });
    if named {
        for x in &mut out.items {
            *x = simplify(x, Entry::Joined)?;
        }
    }
    Ok(out)
}

fn whole(e: &Expr) -> Option<i64> {
    match e {
        Expr::Real(s) => s.parse().ok(),
        Expr::Parens(a) => whole(a),
        Expr::Apply { op: Op::Neg, args } => match args.as_slice() {
            [a] => whole(a).map(|v| -v),
            _ => None,
        },
        _ => None,
    }
}

/// Mathcad writes a negative fraction as a minus in front, `−1/2`, but over a letter it
/// is `(−q)/a`.
fn tidy(e: Expr) -> Expr {
    let e = order(e);
    if let Expr::Apply { op: Op::Neg, args } = &e
        && let [Expr::Apply { op: Op::Div, args }] = args.as_slice()
        && has_name(&args[0])
        && has_name(&args[1])
    {
        let n = Expr::apply(Op::Neg, [group(args[0].clone())]);
        return Expr::apply(Op::Div, [n, args[1].clone()]);
    }
    if let Expr::Apply { op: Op::Div, args } = &e
        && let [n, d] = args.as_slice()
        && !has_name(n)
        && !has_name(d)
    {
        let positive = match n {
            Expr::Real(s) => s.strip_prefix(['-', '−']).map(Expr::real),
            Expr::Apply { op: Op::Neg, args } => args.first().cloned(),
            _ => None,
        };
        if let Some(p) = positive {
            return Expr::apply(Op::Neg, [Expr::apply(Op::Div, [p, d.clone()])]);
        }
    }
    e
}

/// Mathcad puts the names of a product in alphabetical order (`a·c`, where FriCAS has `c·a`).
fn order(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: Op::Mult, args } if args.len() == 2 => {
            let mut args: Vec<Expr> = args.into_iter().map(order).collect();
            if let [Expr::Id { name: a, .. }, Expr::Id { name: b, .. }] = args.as_slice()
                && b.base < a.base
            {
                args.swap(0, 1);
            }
            Expr::Apply { op: Op::Mult, args }
        }
        Expr::Apply { op, args } => Expr::Apply { op, args: args.into_iter().map(order).collect() },
        Expr::Parens(a) => Expr::Parens(Box::new(order(*a))),
        other => other,
    }
}

fn has_name(e: &Expr) -> bool {
    match e {
        Expr::Id { .. } => true,
        Expr::Parens(a) => has_name(a),
        Expr::Apply { args, .. } => args.iter().any(has_name),
        Expr::Call { .. } => true,
        _ => false,
    }
}

fn has_unknown(e: &Expr, scope: &Scope) -> bool {
    match e {
        Expr::Id { name, .. } => !scope.contains_key(name),
        Expr::Parens(a) => has_unknown(a, scope),
        Expr::Apply { args, .. } => args.iter().any(|a| has_unknown(a, scope)),
        _ => false,
    }
}

/// `e` with every matrix it names written out, if there is one: `A·x` below `A := [1; 2]`.
pub(crate) fn with_matrices(e: &Expr, defs: &Defs, scope: &Scope) -> Option<Expr> {
    fn go(e: &Expr, sheet: &Sheet, found: &mut bool) -> Expr {
        let mut all =
            |v: &[Expr]| v.iter().map(|a| go(a, sheet, &mut *found)).collect::<Vec<Expr>>();
        match e {
            Expr::Id { name, .. } => {
                let formula = || sheet.defs.get(name).filter(|_| !sheet.scope.contains_key(name));
                let matrix = |m: Mat| Expr::Matrix { rows: m.rows, cols: m.cols, items: m.items };
                let known = sheet.matrix(name).map(matrix).or_else(|| formula().cloned());
                *found |= known.is_some();
                known.map_or_else(
                    || e.clone(),
                    |k| match k {
                        k @ (Expr::Matrix { .. } | Expr::Parens(_)) => k,
                        k => Expr::Parens(Box::new(k)),
                    },
                )
            }
            Expr::Parens(a) => Expr::Parens(Box::new(go(a, sheet, found))),
            Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
            Expr::Call { func, args } => {
                let args = all(args);
                let func = match func.as_ref() {
                    Expr::Id { .. } => func.clone(),
                    f => Box::new(go(f, sheet, found)),
                };
                Expr::Call { func, args }
            }
            e => e.clone(),
        }
    }
    let mut found = false;
    let new = go(e, &Sheet { defs, scope }, &mut found);
    found.then_some(new)
}

struct Sheet<'a> {
    defs: &'a Defs,
    scope: &'a Scope,
}

impl Sheet<'_> {
    /// The formulas of a matrix with that name: as it was written, or the whole numbers in it.
    fn matrix(&self, name: &Ident) -> Option<Mat> {
        if let Some(Expr::Matrix { rows, cols, items }) = self.defs.get(name) {
            return Some(Mat { rows: *rows, cols: *cols, items: items.clone() });
        }
        match self.scope.get(name) {
            Some(Value::Matrix(m)) if m.data.iter().all(|v| v.fract() == 0.0 && v.abs() < 1e15) => {
                let items = m.data.iter().map(|v| Expr::Real(crate::literal(*v))).collect();
                Some(Mat { rows: m.rows, cols: m.cols, items })
            }
            _ => None,
        }
    }

    /// A number of a row or column, counted from 0.
    fn index(&self, e: &Expr, simplify: Simplify) -> Result<usize, Error> {
        let n = whole(&simplify(e, Entry::Expanded)?).ok_or(Error::NotANumber)?;
        usize::try_from(n - crate::expr::origin(self.scope) as i64).map_err(|_| Error::Dimension)
    }
}

fn value(e: &Expr, sheet: &Sheet, simplify: Simplify, seen: &mut Seen) -> Result<V, Error> {
    let mut all = |args: &[Expr], seen: &mut Seen| {
        args.iter().map(|a| value(a, sheet, simplify, seen)).collect::<Result<Vec<_>, _>>()
    };
    Ok(match e {
        Expr::Id { name, .. } => match sheet.matrix(name) {
            Some(m) => {
                seen.matrix = true;
                V::Mat(m)
            }
            // `k := A·x` without a value for `x`.
            None if !sheet.scope.contains_key(name)
                && let Some(formula) = sheet.defs.get(name) =>
            {
                value(formula, sheet, simplify, seen)?
            }
            None => V::Scalar(e.clone()),
        },
        Expr::Matrix { rows, cols, items } => {
            seen.matrix = true;
            V::Mat(Mat { rows: *rows, cols: *cols, items: items.clone() })
        }
        Expr::Parens(a) => match value(a, sheet, simplify, seen)? {
            V::Scalar(s) if s == **a => V::Scalar(e.clone()),
            v => v,
        },
        Expr::Apply { op: Op::Vectorize, args } if args.len() == 1 => {
            match by_places(&args[0], sheet, simplify, seen)? {
                V::Scalar(_) => V::Scalar(e.clone()),
                v => v,
            }
        }
        // `Σ` and the like have variables of their own.
        Expr::Apply { op, .. } if hypatia_model::has_variable(*op) => V::Scalar(e.clone()),
        Expr::Apply { op: op @ (Op::Column | Op::Row), args } if args.len() == 2 => {
            let V::Mat(m) = value(&args[0], sheet, simplify, seen)? else {
                return Ok(V::Scalar(e.clone()));
            };
            let n = sheet.index(&args[1], simplify)?;
            if n >= if *op == Op::Column { m.cols } else { m.rows } {
                return Err(Error::Dimension);
            }
            V::Mat(match op {
                Op::Column => from_fn(m.rows, 1, |r, _| at(&m, r, n).clone()),
                _ => from_fn(1, m.cols, |_, c| at(&m, n, c).clone()),
            })
        }
        Expr::Apply { op, args } => {
            let vs = all(args, seen)?;
            if vs.iter().any(|v| matches!(v, V::Done(_) | V::Eigenvalues(_))) {
                return Err(Error::Unsupported("Rechnen mit dieser Matrixfunktion vor →"));
            }
            // A number or name with a `ᵀ` keeps it.
            if let (Op::Transpose, [V::Scalar(a)]) = (op, vs.as_slice()) {
                seen.matrix = true;
                return Ok(V::Done(Expr::apply(*op, [simplify(a, Entry::Plain)?])));
            }
            if vs.iter().any(|v| matches!(v, V::Mat(_))) {
                let last = match op {
                    Op::Mult | Op::Scale if vs.iter().all(|v| matches!(v, V::Mat(_))) => {
                        Some(Entry::Product)
                    }
                    Op::Pow => Some(Entry::Power),
                    _ => None,
                };
                let v = apply(*op, vs, seen, simplify);
                seen.last = last;
                return v;
            }
            let new = scalars(vs);
            V::Scalar(if new == *args { e.clone() } else { join(*op, new) })
        }
        Expr::Call { func, args } => {
            if let Expr::Apply { op: Op::Index, args: base } = func.as_ref()
                && let [base] = base.as_slice()
            {
                let V::Mat(m) = value(base, sheet, simplify, seen)? else {
                    return Ok(V::Scalar(e.clone()));
                };
                let written = |m: Mat| {
                    let m = Expr::Matrix { rows: m.rows, cols: m.cols, items: m.items };
                    let func = Box::new(Expr::apply(Op::Index, [m]));
                    Ok(V::Done(Expr::Call { func, args: args.clone() }))
                };
                // `v[n]` with a name nobody knows.
                if args.iter().any(|i| has_unknown(i, sheet.scope)) {
                    return written(m);
                }
                let (r, c) = match args.as_slice() {
                    [i] if m.cols == 1 => (sheet.index(i, simplify)?, 0),
                    [i, j] => (sheet.index(i, simplify)?, sheet.index(j, simplify)?),
                    _ => return Err(Error::Dimension),
                };
                if r >= m.rows || c >= m.cols {
                    return Err(Error::Dimension);
                }
                return Ok(V::Scalar(group(at(&m, r, c).clone())));
            }
            let vs = all(args, seen)?;
            let matrix = vs.iter().any(|v| matches!(v, V::Mat(_)));
            match func.as_ref() {
                Expr::Id { name, .. }
                    if name.sub.is_none()
                        && !sheet.scope.contains_key(name)
                        && (matrix || name.base == "identity") =>
                {
                    seen.matrix = true;
                    let v = function(&name.base, func, vs, sheet, simplify)?;
                    if let V::Mat(m) = &v
                        && matches!(name.base.as_str(), "lsolve" | "rref" | "lu")
                    {
                        seen.fractions |= m.items.iter().any(has_name_below);
                    }
                    v
                }
                _ if matrix => {
                    return Err(Error::Unsupported("Matrix in dieser Funktion vor →"));
                }
                // Only a vector has a length.
                Expr::Id { name, .. }
                    if name.sub.is_none()
                        && !sheet.scope.contains_key(name)
                        && matches!(name.base.as_str(), "length" | "last")
                        && matches!(args.as_slice(), [a] if !has_unknown(a, sheet.scope)) =>
                {
                    return Err(Error::Unsupported("Länge von etwas, das kein Vektor ist"));
                }
                // A matrix nobody knows, as recorded (symmatrix16.txt, symmatrix17.txt).
                Expr::Id { name, .. }
                    if name.sub.is_none()
                        && !sheet.scope.contains_key(name)
                        && (crate::matrix::NAMES.contains(&name.base.as_str())
                            || matches!(name.base.as_str(), "max" | "min"))
                        && matches!(args.as_slice(), [Expr::Id { name, .. }]
                            if !sheet.scope.contains_key(name)) =>
                {
                    seen.matrix = true;
                    V::Done(match name.base.as_str() {
                        "det" | "rref" | "tr" | "rank" | "last" | "diag" | "sort" | "reverse" => {
                            e.clone()
                        }
                        "rows" | "cols" => Expr::real("0"),
                        "max" | "min" => args[0].clone(),
                        _ => return Err(Error::Unsupported("Matrixfunktion eines Namens vor →")),
                    })
                }
                _ if vs.iter().any(|v| matches!(v, V::Done(_) | V::Eigenvalues(_))) => {
                    return Err(Error::Unsupported("Rechnen mit dieser Matrixfunktion vor →"));
                }
                _ => V::Scalar(Expr::Call { func: func.clone(), args: scalars(vs) }),
            }
        }
        other => V::Scalar(other.clone()),
    })
}

/// What is under a vectorize arrow: worked out place by place, a number or name with every place.
fn by_places(e: &Expr, sheet: &Sheet, simplify: Simplify, seen: &mut Seen) -> Result<V, Error> {
    let args = match e {
        Expr::Parens(a) => return by_places(a, sheet, simplify, seen),
        Expr::Apply { op, args } if !hypatia_model::has_variable(*op) => args,
        Expr::Call { func, args } if !hypatia_model::is_index(func) => args,
        e => return value(e, sheet, simplify, seen),
    };
    let vs =
        args.iter().map(|a| by_places(a, sheet, simplify, seen)).collect::<Result<Vec<_>, _>>()?;
    let mut shapes = vs.iter().filter_map(|v| match v {
        V::Mat(m) => Some((m.rows, m.cols)),
        _ => None,
    });
    let Some(shape) = shapes.next() else { return value(e, sheet, simplify, seen) };
    if shapes.any(|s| s != shape) {
        return Err(Error::Dimension);
    }
    // The entries of a product are single products here.
    seen.last = None;
    let place = |r, c| {
        let args: Vec<Expr> = vs
            .iter()
            .map(|v| match v {
                V::Mat(m) => at(m, r, c).clone(),
                V::Scalar(s) | V::Done(s) | V::Eigenvalues(s) => s.clone(),
            })
            .collect();
        match (e, args.as_slice()) {
            (Expr::Call { func, .. }, _) => Expr::Call { func: func.clone(), args },
            (Expr::Apply { op: Op::Mult | Op::Scale, .. }, [a, b]) => mul(a.clone(), b.clone()),
            (Expr::Apply { op: Op::Div, .. }, [a, b]) => div(a.clone(), b.clone()),
            (Expr::Apply { op: Op::Plus, .. }, [a, b]) => add(a.clone(), b.clone()),
            (Expr::Apply { op: Op::Minus, .. }, [a, b]) => sub(a.clone(), b.clone()),
            (Expr::Apply { op, .. }, _) => {
                Expr::apply(*op, args.into_iter().map(group).collect::<Vec<_>>())
            }
            _ => e.clone(),
        }
    };
    Ok(V::Mat(from_fn(shape.0, shape.1, place)))
}

fn scalars(vs: Vec<V>) -> Vec<Expr> {
    vs.into_iter().filter_map(|v| if let V::Scalar(s) = v { Some(s) } else { None }).collect()
}

/// The value of an entry that is a number, for choosing the largest and for sorting.
fn number(e: &Expr) -> Option<f64> {
    match crate::expr::eval(e, &Scope::new(), 0) {
        Ok(Value::Real(v)) if !has_name(e) => Some(v),
        _ => None,
    }
}

fn is_zero(e: &Expr) -> bool {
    number(e) == Some(0.0)
}

fn call(f: &str, args: Vec<Expr>) -> Expr {
    let label = Some(hypatia_model::Label::Function);
    Expr::call(Expr::Id { name: Ident::new(f), label, contextual: true }, args)
}

fn abs(e: Expr) -> Expr {
    Expr::apply(Op::Abs, [e])
}

fn square(e: &Expr) -> Expr {
    Expr::apply(Op::Pow, [group(e.clone()), Expr::real("2")])
}

/// Largest or smallest of the entries, or the function of all of them if some are names.
fn extreme(max: bool, entries: Vec<Expr>) -> V {
    let numbers: Option<Vec<f64>> = entries.iter().map(number).collect();
    match numbers {
        Some(v) => {
            let by = |a: &usize, b: &usize| v[*a].total_cmp(&v[*b]);
            let all = 0..v.len();
            let best = if max { all.max_by(by) } else { all.min_by(by) };
            V::Scalar(entries[best.unwrap_or(0)].clone())
        }
        None => V::Done(call(if max { "max" } else { "min" }, entries)),
    }
}

/// Row by row elimination: the row to swap in is the first one that is not zero, or with `largest` the
/// one with the largest number. Returns the matrix and where each row came from.
struct Elimination {
    m: Mat,
    /// The factors taken off below the diagonal, for `lu`.
    lower: Mat,
    order: Vec<usize>,
    pivots: Vec<usize>,
}

fn eliminate(a: &Mat, cols: usize, reduce: bool, simplify: Simplify) -> Result<Elimination, Error> {
    let mut m = a.clone();
    for x in &mut m.items {
        *x = settled(x, simplify)?;
    }
    let zero = |_, _| Expr::real("0");
    let mut lower = from_fn(m.rows, m.rows, zero);
    let mut order: Vec<usize> = (0..m.rows).collect();
    let mut pivots = vec![];
    let mut row = 0;
    for c in 0..cols {
        let size = |r: usize| match number(at(&m, r, c)) {
            Some(v) => v.abs(),
            None => 1.0,
        };
        let mut best = row;
        for r in row..m.rows {
            if size(r) > size(best) {
                best = r;
            }
        }
        if row >= m.rows || is_zero(at(&m, best, c)) {
            continue;
        }
        for k in 0..m.cols {
            m.items.swap(k * m.rows + row, k * m.rows + best);
        }
        for k in 0..m.rows {
            lower.items.swap(k * m.rows + row, k * m.rows + best);
        }
        order.swap(row, best);
        let pivot = at(&m, row, c).clone();
        for r in (0..m.rows).filter(|r| if reduce { *r != row } else { *r > row }) {
            if is_zero(at(&m, r, c)) {
                continue;
            }
            let f = settled(&div(at(&m, r, c).clone(), pivot.clone()), simplify)?;
            for k in 0..m.cols {
                let x = sub(at(&m, r, k).clone(), mul(f.clone(), at(&m, row, k).clone()));
                m.items[k * m.rows + r] = settled(&x, simplify)?;
            }
            lower.items[row * m.rows + r] = f;
        }
        if reduce {
            for k in 0..m.cols {
                m.items[k * m.rows + row] =
                    settled(&div(at(&m, row, k).clone(), pivot.clone()), simplify)?;
            }
        }
        pivots.push(c);
        row += 1;
    }
    Ok(Elimination { m, lower, order, pivots })
}

/// A function of the matrices menu, as recorded (`symmatrix-*.txt`).
fn function(
    name: &str,
    func: &Expr,
    vs: Vec<V>,
    sheet: &Sheet,
    simplify: Simplify,
) -> Result<V, Error> {
    use V::{Mat as M, Scalar as S};
    let whole_number = |n: usize| S(Expr::real(n.to_string()));
    let square_only = |a: &Mat| if a.rows == a.cols { Ok(()) } else { Err(Error::Dimension) };
    let rows_of =
        |a: &Mat, order: &[usize]| from_fn(order.len(), a.cols, |r, c| at(a, order[r], c).clone());
    let cols_of =
        |a: &Mat, order: &[usize]| from_fn(a.rows, order.len(), |r, c| at(a, r, order[c]).clone());
    // The numbers of entries in the order of their size.
    let sorted = |entries: Vec<&Expr>| -> Result<Vec<usize>, Error> {
        let v: Vec<f64> =
            entries.into_iter().map(number).collect::<Option<_>>().ok_or(Error::NotANumber)?;
        let mut order: Vec<usize> = (0..v.len()).collect();
        order.sort_by(|a, b| v[*a].total_cmp(&v[*b]));
        Ok(order)
    };
    let sums = |a: &Mat, by_col: bool| {
        let (n, k) = if by_col { (a.cols, a.rows) } else { (a.rows, a.cols) };
        (0..n)
            .map(|i| {
                sum((0..k)
                    .map(|j| abs(if by_col { at(a, j, i) } else { at(a, i, j) }.clone()))
                    .collect())
            })
            .collect::<Vec<_>>()
    };
    Ok(match (name, vs.as_slice()) {
        ("identity", [S(n)]) => match whole(&simplify(n, Entry::Expanded)?) {
            Some(n @ 1..=100) => M(identity(n as usize)),
            _ => return Err(Error::Dimension),
        },
        ("rows", [M(a)]) => whole_number(a.rows),
        ("cols", [M(a)]) => whole_number(a.cols),
        ("length", [M(a)]) if a.cols == 1 => whole_number(a.rows),
        ("last", [M(a)]) if a.cols == 1 => {
            let last = a.rows as i64 - 1 + crate::expr::origin(sheet.scope) as i64;
            S(Expr::real(last.to_string()))
        }
        ("tr", [M(a)]) => {
            square_only(a)?;
            let all = sum((0..a.rows).map(|i| at(a, i, i).clone()).collect());
            S(if has_name_below(&all) { simplify(&all, Entry::Joined)? } else { all })
        }
        ("eigenvals", [M(a)]) => {
            square_only(a)?;
            let shifted = from_fn(a.rows, a.rows, |r, c| {
                let x = at(a, r, c).clone();
                if r == c { sub(x, Expr::id(UNKNOWN)) } else { x }
            });
            V::Eigenvalues(determinant(&shifted, simplify)?)
        }
        ("det", [M(a)]) => {
            let d = determinant(a, simplify)?;
            S(settled(&d, simplify)?)
        }
        ("max" | "min", _) => {
            let mut all = vec![];
            for v in &vs {
                match v {
                    M(a) => all.extend(transpose(a).items),
                    S(e) => all.push(e.clone()),
                    _ => return Err(Error::NotANumber),
                }
            }
            let all =
                all.iter().map(|e| simplify(e, Entry::Expanded)).collect::<Result<Vec<_>, _>>()?;
            extreme(name == "max", all)
        }
        ("norm1" | "normi", [M(a)]) => {
            let all = sums(a, name == "norm1");
            extreme(
                true,
                all.iter().map(|e| simplify(e, Entry::Expanded)).collect::<Result<_, _>>()?,
            )
        }
        ("norme", [M(a)]) => S(Expr::apply(Op::Sqrt, [sum(a.items.iter().map(square).collect())])),
        ("rank", [M(a)]) => whole_number(eliminate(a, a.cols, false, simplify)?.pivots.len()),
        ("rref", [M(a)]) => M(eliminate(a, a.cols, true, simplify)?.m),
        ("lsolve", [M(a), M(b)]) => {
            // Mathcad has no result for several right sides at once.
            if a.rows != b.rows || b.cols != 1 {
                return Err(Error::Dimension);
            }
            let both = augment(&[a, b])?;
            let Elimination { m, pivots, .. } = eliminate(&both, a.cols, true, simplify)?;
            // Equations that contradict each other.
            if (pivots.len()..a.rows).any(|r| !is_zero(at(&m, r, a.cols))) {
                return Err(Error::Singular);
            }
            // All solutions: one with 0 for the unknowns that are free, then a column for each of
            // these to add any number of times (`lsolve-least-sym.scene`).
            let free: Vec<usize> = (0..a.cols).filter(|c| !pivots.contains(c)).collect();
            let mut x = from_fn(a.cols, 1 + free.len(), |r, k| {
                let row = pivots.iter().position(|p| *p == r);
                match (row, k.checked_sub(1).map(|k| free[k])) {
                    (Some(row), None) => at(&m, row, a.cols).clone(),
                    (Some(row), Some(c)) => Expr::apply(Op::Neg, [group(at(&m, row, c).clone())]),
                    (None, c) => Expr::real(if c == Some(r) { "1" } else { "0" }),
                }
            });
            for e in &mut x.items {
                *e = settled(e, simplify)?;
            }
            M(x)
        }
        ("lu", [M(a)]) => {
            square_only(a)?;
            let done = eliminate(a, a.cols, false, simplify)?;
            let n = a.rows;
            let one = |yes| Expr::real(if yes { "1" } else { "0" });
            let p = from_fn(n, n, |r, c| one(done.order[r] == c));
            let l = from_fn(
                n,
                n,
                |r, c| {
                    if r > c { at(&done.lower, r, c).clone() } else { one(r == c) }
                },
            );
            M(augment(&[&p, &l, &done.m])?)
        }
        ("diag", [M(a)]) if a.cols == 1 => {
            M(from_fn(
                a.rows,
                a.rows,
                |r, c| {
                    if r == c { at(a, r, 0).clone() } else { Expr::real("0") }
                },
            ))
        }
        ("diag", [M(a)]) => {
            square_only(a)?;
            M(from_fn(a.rows, 1, |r, _| at(a, r, r).clone()))
        }
        ("reverse", [M(a)]) => M(rows_of(a, &(0..a.rows).rev().collect::<Vec<_>>())),
        ("sort", [M(a)]) if a.cols == 1 => M(rows_of(a, &sorted(a.items.iter().collect())?)),
        ("csort", [M(a), S(k)]) => {
            let k = sheet.index(k, simplify)?;
            if k >= a.cols {
                return Err(Error::Dimension);
            }
            M(rows_of(a, &sorted((0..a.rows).map(|r| at(a, r, k)).collect())?))
        }
        ("rsort", [M(a), S(k)]) => {
            let k = sheet.index(k, simplify)?;
            if k >= a.rows {
                return Err(Error::Dimension);
            }
            M(cols_of(a, &sorted((0..a.cols).map(|c| at(a, k, c)).collect())?))
        }
        ("submatrix", [M(a), S(r0), S(r1), S(c0), S(c1)]) => {
            let mut n = |e| sheet.index(e, simplify);
            let (r0, r1, c0, c1) = (n(r0)?, n(r1)?, n(c0)?, n(c1)?);
            if r0 > r1 || c0 > c1 || r1 >= a.rows || c1 >= a.cols {
                return Err(Error::Dimension);
            }
            M(from_fn(r1 - r0 + 1, c1 - c0 + 1, |r, c| at(a, r0 + r, c0 + c).clone()))
        }
        ("augment" | "stack", _) => {
            let parts: Option<Vec<Mat>> = vs
                .into_iter()
                .map(|v| match v {
                    M(a) => Some(a),
                    S(e) => Some(Mat { rows: 1, cols: 1, items: vec![e] }),
                    _ => None,
                })
                .collect();
            let parts = parts.ok_or(Error::NotANumber)?;
            if name == "augment" {
                M(augment(&parts.iter().collect::<Vec<_>>())?)
            } else {
                let turned: Vec<Mat> = parts.iter().map(transpose).collect();
                M(transpose(&augment(&turned.iter().collect::<Vec<_>>())?))
            }
        }
        // Written out again with the matrices in it, but not worked out.
        (
            "mean" | "median" | "var" | "Var" | "stdev" | "Stdev" | "gmean" | "hmean" | "corr"
            | "cvar" | "slope" | "intercept",
            _,
        ) => {
            let args = vs
                .into_iter()
                .map(|v| match v {
                    M(Mat { rows, cols, items }) => Expr::Matrix { rows, cols, items },
                    S(e) | V::Done(e) | V::Eigenvalues(e) => e,
                })
                .collect::<Vec<_>>();
            V::Done(Expr::Call { func: Box::new(func.clone()), args })
        }
        // A function of a number works on the entries of a vector.
        (_, [M(a)])
            if a.cols == 1 && crate::is_builtin(name) && !crate::matrix::NAMES.contains(&name) =>
        {
            M(from_fn(a.rows, 1, |r, _| Expr::Call {
                func: Box::new(func.clone()),
                args: vec![at(a, r, 0).clone()],
            }))
        }
        _ => return Err(Error::Unsupported("diese Matrixfunktion vor →")),
    })
}

fn determinant(a: &Mat, simplify: Simplify) -> Result<Expr, Error> {
    if a.rows != a.cols {
        return Err(Error::Dimension);
    }
    if a.rows <= 4 {
        return Ok(det(a));
    }
    // Cofactors of a big one would take forever.
    let done = eliminate(a, a.cols, false, simplify)?;
    if done.pivots.len() < a.rows {
        return Ok(Expr::real("0"));
    }
    let mut odd = false;
    let mut order = done.order;
    for i in 0..order.len() {
        while order[i] != i {
            let k = order[i];
            order.swap(i, k);
            odd = !odd;
        }
    }
    let product =
        (1..a.rows).fold(at(&done.m, 0, 0).clone(), |p, i| mul(p, at(&done.m, i, i).clone()));
    Ok(if odd { Expr::apply(Op::Neg, [group(product)]) } else { product })
}

fn augment(parts: &[&Mat]) -> Result<Mat, Error> {
    let rows = parts.first().map_or(0, |a| a.rows);
    if parts.iter().any(|a| a.rows != rows) {
        return Err(Error::Dimension);
    }
    let items: Vec<Expr> = parts.iter().flat_map(|a| a.items.iter().cloned()).collect();
    Ok(Mat { rows, cols: parts.iter().map(|a| a.cols).sum(), items })
}

fn apply(op: Op, mut vs: Vec<V>, seen: &mut Seen, simplify: Simplify) -> Result<V, Error> {
    use V::{Mat as M, Scalar as S};
    let (first, second) = match vs.len() {
        1 => (vs.pop(), None),
        _ => {
            let second = vs.pop();
            (vs.pop(), second)
        }
    };
    Ok(match (op, first, second) {
        (Op::Transpose, Some(M(a)), None) => M(transpose(&a)),
        (Op::Neg, Some(M(a)), None) => {
            M(from_fn(a.rows, a.cols, |r, c| Expr::apply(Op::Neg, [group(at(&a, r, c).clone())])))
        }
        (Op::Plus | Op::Minus, Some(M(a)), Some(M(b))) => {
            if (a.rows, a.cols) != (b.rows, b.cols) {
                return Err(Error::Dimension);
            }
            M(from_fn(a.rows, a.cols, |r, c| {
                let (x, y) = (at(&a, r, c).clone(), at(&b, r, c).clone());
                if op == Op::Plus { add(x, y) } else { sub(x, y) }
            }))
        }
        // A number is added to every entry.
        (Op::Plus | Op::Minus, Some(M(a)), Some(S(s))) => M(from_fn(a.rows, a.cols, |r, c| {
            let x = at(&a, r, c).clone();
            if op == Op::Plus { add(x, s.clone()) } else { sub(x, s.clone()) }
        })),
        (Op::Plus | Op::Minus, Some(S(s)), Some(M(a))) => M(from_fn(a.rows, a.cols, |r, c| {
            let x = at(&a, r, c).clone();
            if op == Op::Plus { add(s.clone(), x) } else { sub(s.clone(), x) }
        })),
        (Op::Abs, Some(M(a)), None) if a.cols == 1 => {
            S(Expr::apply(Op::Sqrt, [sum(a.items.iter().map(square).collect())]))
        }
        (Op::Abs, Some(M(a)), None) => {
            let d = determinant(&a, simplify)?;
            S(group(settled(&d, simplify)?))
        }
        (Op::Mult | Op::Scale, Some(M(a)), Some(M(b))) => {
            // Two vectors: the dot product. A product of one place is a number.
            let dot = a.cols == 1 && b.cols == 1 && a.rows == b.rows;
            let (a, b) = (one_fraction(a, simplify)?, one_fraction(b, simplify)?);
            let p = product(&if dot { transpose(&a) } else { a }, &b)?;
            let mut p = p;
            if seen.fractions {
                for x in p.items.iter_mut().filter(|x| has_name_below(x)) {
                    *x = simplify(x, Entry::Apart)?;
                }
            }
            if p.items.len() == 1 { S(group(p.items[0].clone())) } else { M(p) }
        }
        (Op::Mult | Op::Scale, Some(S(s)), Some(M(a))) => {
            M(from_fn(a.rows, a.cols, |r, c| mul(s.clone(), at(&a, r, c).clone())))
        }
        (Op::Mult | Op::Scale, Some(M(a)), Some(S(s))) => {
            M(from_fn(a.rows, a.cols, |r, c| mul(at(&a, r, c).clone(), s.clone())))
        }
        (Op::Div, Some(M(a)), Some(S(s))) => {
            M(from_fn(a.rows, a.cols, |r, c| div(at(&a, r, c).clone(), s.clone())))
        }
        // Over a vector place by place.
        (Op::Div, Some(S(s)), Some(M(b))) if b.rows == 1 || b.cols == 1 => {
            M(from_fn(b.rows, b.cols, |r, c| div(s.clone(), at(&b, r, c).clone())))
        }
        (Op::Div, Some(M(a)), Some(M(b))) if b.rows == 1 || b.cols == 1 => {
            if (a.rows, a.cols) != (b.rows, b.cols) {
                return Err(Error::Dimension);
            }
            M(from_fn(b.rows, b.cols, |r, c| div(at(&a, r, c).clone(), at(&b, r, c).clone())))
        }
        // Something over a matrix is that times its inverse, for two matrices as one fraction.
        (Op::Div, Some(S(s)), Some(M(a))) => {
            let a = inverse(&a, simplify)?;
            seen.fractions |= a.items.iter().any(has_name_below);
            M(from_fn(a.rows, a.cols, |r, c| mul(s.clone(), at(&a, r, c).clone())))
        }
        (Op::Div, Some(M(a)), Some(M(b))) => {
            let b = inverse(&b, simplify)?;
            seen.fractions |= b.items.iter().any(has_name_below);
            let mut p = product(&a, &b)?;
            for x in &mut p.items {
                *x = settled(x, simplify)?;
            }
            M(p)
        }
        (Op::Pow, Some(M(a)), Some(S(p))) => {
            let n = match whole(&p) {
                Some(n) => n,
                None => {
                    let p = simplify(&p, Entry::Plain)?;
                    match whole(&p) {
                        Some(n) => n,
                        // `A^n` with a name nobody knows stays.
                        None if has_name(&p) => {
                            let m = Expr::Matrix { rows: a.rows, cols: a.cols, items: a.items };
                            return Ok(V::Done(Expr::apply(Op::Pow, [m, p])));
                        }
                        None => return Err(Error::Unsupported("matrix to a non-integer power")),
                    }
                }
            };
            if a.rows != a.cols {
                return Err(Error::Dimension);
            }
            let base = if n < 0 { inverse(&a, simplify)? } else { a };
            seen.fractions |= n < 0 && base.items.iter().any(has_name);
            let mut acc = if n.unsigned_abs() == 1 { base.clone() } else { identity(base.rows) };
            for _ in 0..if n.unsigned_abs() == 1 { 0 } else { n.unsigned_abs() } {
                acc = product(&acc, &base)?;
                // Keep the formulas short between steps.
                for x in &mut acc.items {
                    *x = if n < 0 { settled(x, simplify)? } else { simplify(x, Entry::Nested)? };
                }
            }
            M(acc)
        }
        _ => return Err(Error::Unsupported("this operation on a symbolic matrix")),
    })
}

/// Sums among the entries multiplied out, those of fractions as one fraction, as a matrix product takes
/// them.
fn one_fraction(mut a: Mat, simplify: Simplify) -> Result<Mat, Error> {
    for x in &mut a.items {
        let sum = matches!(x, Expr::Apply { op: Op::Plus | Op::Minus, .. });
        if sum && has_name_below(x) {
            *x = simplify(x, Entry::Joined)?;
        } else if sum && has_name(x) {
            *x = simplify(x, Entry::Nested)?;
        }
    }
    Ok(a)
}

/// What `e` stands for if it works on matrices of the sheet or written out, or makes one.
pub fn evaluate(
    e: &Expr,
    defs: &Defs,
    scope: &Scope,
    simplify: Simplify,
) -> Result<Outcome, Error> {
    let mut seen = Seen::default();
    let v = value(e, &Sheet { defs, scope }, simplify, &mut seen)?;
    if !seen.matrix {
        return Ok(Outcome::None);
    }
    Ok(match v {
        V::Mat(m) => {
            let mut one = |x: &Expr| {
                if seen.fractions && has_name_below(x) {
                    simplify(x, Entry::Apart)
                } else {
                    simplify(x, seen.last.unwrap_or(Entry::Plain)).map(tidy)
                }
            };
            let items = m.items.iter().map(&mut one).collect::<Result<_, _>>()?;
            Outcome::Matrix(Expr::Matrix { rows: m.rows, cols: m.cols, items }, seen.fractions)
        }
        V::Scalar(Expr::Parens(s)) => Outcome::Scalar(*s, seen.fractions),
        V::Scalar(s) => Outcome::Scalar(s, seen.fractions),
        V::Done(e) => Outcome::Done(e),
        V::Eigenvalues(e) => Outcome::Eigenvalues(e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(rows: usize, cols: usize, items: &[&str]) -> Expr {
        Expr::Matrix { rows, cols, items: items.iter().map(|s| Expr::real(*s)).collect() }
    }

    // Stands in for the engine: only arithmetic on whole numbers.
    fn calc(e: &Expr, _: Entry) -> Result<Expr, Error> {
        fn go(e: &Expr) -> i64 {
            match e {
                Expr::Real(s) => s.parse().unwrap(),
                Expr::Parens(a) => go(a),
                Expr::Apply { op: Op::Plus, args } => go(&args[0]) + go(&args[1]),
                Expr::Apply { op: Op::Mult, args } => go(&args[0]) * go(&args[1]),
                other => panic!("{other:?}"),
            }
        }
        Ok(Expr::real(go(e).to_string()))
    }

    #[test]
    fn product_and_transpose_of_defined_matrices() {
        let mut defs = Defs::new();
        defs.insert(hypatia_model::Ident::new("A"), m(2, 2, &["1", "3", "2", "4"]));
        let sq = Expr::apply(Op::Mult, [Expr::id("A"), Expr::id("A")]);
        let scope = Scope::new();
        let matrix = |e: &Expr| match evaluate(e, &defs, &scope, &mut calc).unwrap() {
            Outcome::Matrix(m, _) => m,
            _ => panic!("no matrix"),
        };
        let r = matrix(&sq);
        assert_eq!(r, m(2, 2, &["7", "15", "10", "22"]));
        let t = Expr::apply(Op::Transpose, [Expr::id("A")]);
        let r = matrix(&t);
        assert_eq!(r, m(2, 2, &["1", "2", "3", "4"]));
        // A matrix nobody knows.
        let unknown = Expr::call(Expr::id("det"), [Expr::id("Q")]);
        assert!(matches!(evaluate(&unknown, &defs, &scope, &mut calc),
            Ok(Outcome::Done(e)) if e == unknown));
        assert!(matches!(evaluate(&Expr::real("2"), &defs, &scope, &mut calc), Ok(Outcome::None)));
    }
}
