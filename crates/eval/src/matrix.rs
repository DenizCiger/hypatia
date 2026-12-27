//! Real matrices and vectors: arithmetic and the functions of the Matrices menu.
use crate::Error;
use crate::expr::Value;
use crate::kept::given_up_now;

/// Entries run down the columns, as in the file. A vector is a matrix with one column.
#[derive(Debug, Clone, PartialEq)]
pub struct Matrix {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

impl Matrix {
    pub fn new(rows: usize, cols: usize, data: Vec<f64>) -> Matrix {
        debug_assert_eq!(rows * cols, data.len());
        Matrix { rows, cols, data }
    }

    pub fn identity(n: usize) -> Matrix {
        let mut m = Matrix::new(n, n, vec![0.0; n * n]);
        (0..n).for_each(|i| m.data[i * n + i] = 1.0);
        m
    }

    pub fn at(&self, r: usize, c: usize) -> f64 {
        self.data[c * self.rows + r]
    }

    fn set(&mut self, r: usize, c: usize, v: f64) {
        self.data[c * self.rows + r] = v;
    }

    fn map(&self, f: impl Fn(f64) -> f64) -> Matrix {
        Matrix::new(self.rows, self.cols, self.data.iter().map(|v| f(*v)).collect())
    }

    fn zip(&self, o: &Matrix, f: impl Fn(f64, f64) -> f64) -> Result<Matrix, Error> {
        if (self.rows, self.cols) != (o.rows, o.cols) {
            return Err(Error::Dimension);
        }
        let data = self.data.iter().zip(&o.data).map(|(a, b)| f(*a, *b)).collect();
        Ok(Matrix::new(self.rows, self.cols, data))
    }

    fn mul(&self, o: &Matrix) -> Result<Matrix, Error> {
        if self.cols != o.rows {
            return Err(Error::Dimension);
        }
        let mut out = Matrix::new(self.rows, o.cols, vec![0.0; self.rows * o.cols]);
        for r in 0..self.rows {
            if given_up_now() {
                break;
            }
            for c in 0..o.cols {
                out.set(r, c, (0..self.cols).map(|k| self.at(r, k) * o.at(k, c)).sum());
            }
        }
        Ok(out)
    }

    pub fn transpose(&self) -> Matrix {
        let mut out = Matrix::new(self.cols, self.rows, vec![0.0; self.data.len()]);
        for r in 0..self.rows {
            for c in 0..self.cols {
                out.set(c, r, self.at(r, c));
            }
        }
        out
    }

    /// LU decomposition with partial pivoting: the factors packed in one matrix, the row order
    /// and the sign of the permutation. `None` if singular.
    ///
    /// Multiplying and subtracting is rounded once, as in Mathcad: `R⁻¹·R` has the same zeros.
    fn lu(&self) -> Option<(Matrix, Vec<usize>, f64)> {
        let n = self.rows;
        let mut a = self.clone();
        let mut perm: Vec<usize> = (0..n).collect();
        let mut sign = 1.0;
        for k in 0..n {
            if given_up_now() {
                return None;
            }
            let p = (k..n).max_by(|i, j| a.at(*i, k).abs().total_cmp(&a.at(*j, k).abs()))?;
            if a.at(p, k) == 0.0 {
                return None;
            }
            if p != k {
                for c in 0..n {
                    let t = a.at(k, c);
                    a.set(k, c, a.at(p, c));
                    a.set(p, c, t);
                }
                perm.swap(k, p);
                sign = -sign;
            }
            for i in k + 1..n {
                let f = a.at(i, k) / a.at(k, k);
                a.set(i, k, f);
                for c in k + 1..n {
                    a.set(i, c, (-f).mul_add(a.at(k, c), a.at(i, c)));
                }
            }
        }
        Some((a, perm, sign))
    }

    pub fn det(&self) -> Result<f64, Error> {
        if self.rows != self.cols {
            return Err(Error::Dimension);
        }
        Ok(match self.lu() {
            Some((lu, _, sign)) => (0..self.rows).map(|i| lu.at(i, i)).product::<f64>() * sign,
            None => 0.0,
        })
    }

    /// Solve `self · x = b` for every column of `b`.
    pub fn solve(&self, b: &Matrix) -> Result<Matrix, Error> {
        if b.rows != self.rows {
            return Err(Error::Dimension);
        }
        if self.rows != self.cols {
            return self.least_squares(b);
        }
        let n = self.rows;
        let (lu, perm, _) = self.lu().ok_or(Error::Singular)?;
        // A matrix this close to singular gives no sensible answer.
        let big = self.data.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        if (0..n).any(|i| lu.at(i, i).abs() <= big * 1e-15 * n as f64) {
            return Err(Error::Singular);
        }
        let mut out = Matrix::new(n, b.cols, vec![0.0; n * b.cols]);
        for c in (0..b.cols).take_while(|_| !given_up_now()) {
            let mut x: Vec<f64> = perm.iter().map(|p| b.at(*p, c)).collect();
            for i in 0..n {
                for j in 0..i {
                    x[i] = (-lu.at(i, j)).mul_add(x[j], x[i]);
                }
            }
            for i in (0..n).rev() {
                for j in i + 1..n {
                    x[i] = (-lu.at(i, j)).mul_add(x[j], x[i]);
                }
                x[i] /= lu.at(i, i);
            }
            (0..n).for_each(|i| out.set(i, c, x[i]));
        }
        Ok(out)
    }

    /// The shortest `x` with the smallest `|A·x − b|`, which is what Mathcad's `lsolve` gives for a
    /// matrix that is not square. From the singular values: columns are turned (Jacobi) until they
    /// are perpendicular.
    fn least_squares(&self, b: &Matrix) -> Result<Matrix, Error> {
        let wide = self.cols > self.rows;
        let mut u = if wide { self.transpose() } else { self.clone() };
        let n = u.cols;
        let mut v = Matrix::identity(n);
        let dot = |m: &Matrix, p: usize, q: usize| -> f64 {
            (0..m.rows).map(|r| m.at(r, p) * m.at(r, q)).sum()
        };
        for _ in 0..60 {
            let mut turned = false;
            for p in (0..n).take_while(|_| !given_up_now()) {
                for q in p + 1..n {
                    let (a, c, d) = (dot(&u, p, p), dot(&u, q, q), dot(&u, p, q));
                    if d.abs() <= 1e-16 * (a * c).sqrt() || d == 0.0 {
                        continue;
                    }
                    turned = true;
                    let z = (c - a) / (2.0 * d);
                    let t = z.signum() / (z.abs() + z.hypot(1.0));
                    let cos = 1.0 / t.hypot(1.0);
                    let sin = cos * t;
                    for m in [&mut u, &mut v] {
                        for r in 0..m.rows {
                            let (x, y) = (m.at(r, p), m.at(r, q));
                            m.set(r, p, cos * x - sin * y);
                            m.set(r, q, sin * x + cos * y);
                        }
                    }
                }
            }
            if !turned {
                break;
            }
        }
        // `A = u·vᵀ`, with the squares of the singular values as lengths of `u`'s columns.
        let sizes: Vec<f64> = (0..n).map(|p| dot(&u, p, p)).collect();
        let big = sizes.iter().copied().fold(0.0, f64::max);
        let (left, right) = if wide { (&u, &v) } else { (&v, &u) };
        let mut out = Matrix::new(self.cols, b.cols, vec![0.0; self.cols * b.cols]);
        for c in 0..b.cols {
            for (p, size) in sizes.iter().enumerate().filter(|(_, s)| **s > big * 1e-26) {
                let along: f64 = (0..b.rows).map(|r| right.at(r, p) * b.at(r, c)).sum();
                for r in 0..self.cols {
                    out.set(r, c, out.at(r, c) + left.at(r, p) * along / size);
                }
            }
        }
        Ok(out)
    }

    pub fn inverse(&self) -> Result<Matrix, Error> {
        if self.rows != self.cols {
            return Err(Error::Dimension);
        }
        self.solve(&Matrix::identity(self.rows))
    }

    fn power(&self, n: i64) -> Result<Matrix, Error> {
        if self.rows != self.cols {
            return Err(Error::Dimension);
        }
        let mut base = if n < 0 { self.inverse()? } else { self.clone() };
        let mut out = Matrix::identity(self.rows);
        let mut k = n.unsigned_abs();
        while k > 0 {
            if k & 1 == 1 {
                out = out.mul(&base)?;
            }
            k >>= 1;
            if k > 0 {
                base = base.mul(&base)?;
            }
        }
        Ok(out)
    }

    /// Reduced row echelon form by Gauss-Jordan with partial pivoting; entries below a
    /// relative tolerance count as zero.
    pub fn rref(&self) -> Matrix {
        let mut a = self.clone();
        let scale = a.data.iter().fold(0.0_f64, |x, v| x.max(v.abs())).max(1e-300);
        let tol = scale * 1e-12 * self.rows.max(self.cols) as f64;
        let mut row = 0;
        for col in 0..a.cols {
            if row >= a.rows || given_up_now() {
                break;
            }
            let Some(p) = (row..a.rows)
                .max_by(|&x, &y| a.at(x, col).abs().total_cmp(&a.at(y, col).abs()))
                .filter(|&p| a.at(p, col).abs() > tol)
            else {
                (row..a.rows).for_each(|r| a.set(r, col, 0.0));
                continue;
            };
            for c in 0..a.cols {
                let t = a.at(row, c);
                a.set(row, c, a.at(p, c));
                a.set(p, c, t);
            }
            let d = a.at(row, col);
            (0..a.cols).for_each(|c| a.set(row, c, a.at(row, c) / d));
            for r in 0..a.rows {
                if r != row {
                    let f = a.at(r, col);
                    (0..a.cols).for_each(|c| a.set(r, c, a.at(r, c) - f * a.at(row, c)));
                    a.set(r, col, 0.0);
                }
            }
            row += 1;
        }
        a
    }

    pub fn rank(&self) -> usize {
        let r = self.rref();
        (0..r.rows).filter(|&i| (0..r.cols).any(|j| r.at(i, j) != 0.0)).count()
    }

    /// Spectral norm: the square root of the largest eigenvalue of AᵀA (cyclic Jacobi).
    pub fn norm2(&self) -> f64 {
        let n = self.cols;
        let mut s = self.transpose().mul(self).expect("AᵀA");
        for _ in 0..100 {
            let off: f64 = (0..n)
                .flat_map(|i| (0..n).filter(move |&j| j != i).map(move |j| (i, j)))
                .map(|(i, j)| s.at(i, j).powi(2))
                .sum();
            if off < 1e-30 || given_up_now() {
                break;
            }
            for p in (0..n).take_while(|_| !given_up_now()) {
                for q in p + 1..n {
                    let apq = s.at(p, q);
                    if apq.abs() < 1e-300 {
                        continue;
                    }
                    let theta = (s.at(q, q) - s.at(p, p)) / (2.0 * apq);
                    let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                    let t = if theta == 0.0 { 1.0 } else { t };
                    let c = 1.0 / (t * t + 1.0).sqrt();
                    let sn = t * c;
                    for k in 0..n {
                        let (x, y) = (s.at(k, p), s.at(k, q));
                        s.set(k, p, c * x - sn * y);
                        s.set(k, q, sn * x + c * y);
                    }
                    for k in 0..n {
                        let (x, y) = (s.at(p, k), s.at(q, k));
                        s.set(p, k, c * x - sn * y);
                        s.set(q, k, sn * x + c * y);
                    }
                }
            }
        }
        (0..n).map(|i| s.at(i, i)).fold(0.0, f64::max).sqrt()
    }

    /// Real eigenvalues, largest first (Mathcad's order in every recorded case). Shifted QR with
    /// deflation; a complex pair gives `None` (matrices hold reals only).
    pub fn eigenvals(&self) -> Option<Vec<f64>> {
        let n = self.rows;
        let mut a: Vec<Vec<f64>> =
            (0..n).map(|r| (0..n).map(|c| self.at(r, c)).collect()).collect();
        let scale = self.data.iter().fold(0.0f64, |x, y| x.max(y.abs())).max(1e-300);
        let mut out = Vec::new();
        let mut k = n;
        let mut iters = 0;
        while k > 0 {
            if k == 1 {
                out.push(a[0][0]);
                break;
            }
            let small = |a: &Vec<Vec<f64>>, i: usize, k: usize| {
                (0..i).all(|j| a[i][j].abs() <= 1e-15 * scale) && i < k
            };
            if small(&a, k - 1, k) {
                out.push(a[k - 1][k - 1]);
                k -= 1;
                iters = 0;
                continue;
            }
            if k == 2 || small(&a, k - 2, k) {
                let (p, q, r, t) =
                    (a[k - 2][k - 2], a[k - 2][k - 1], a[k - 1][k - 2], a[k - 1][k - 1]);
                let half = (p + t) / 2.0;
                let disc = ((p - t) / 2.0).powi(2) + q * r;
                if disc < 0.0 {
                    return None;
                }
                out.push(half + disc.sqrt());
                out.push(half - disc.sqrt());
                k -= 2;
                iters = 0;
                continue;
            }
            iters += 1;
            if iters > 1000 {
                return None;
            }
            // Wilkinson shift from the trailing 2×2 block (an exceptional one now and then).
            let (p, q, r, t) = (a[k - 2][k - 2], a[k - 2][k - 1], a[k - 1][k - 2], a[k - 1][k - 1]);
            let half = (p + t) / 2.0;
            let disc = ((p - t) / 2.0).powi(2) + q * r;
            let mut mu = if disc >= 0.0 {
                let (e1, e2) = (half + disc.sqrt(), half - disc.sqrt());
                if (e1 - t).abs() < (e2 - t).abs() { e1 } else { e2 }
            } else {
                t
            };
            if iters % 11 == 10 {
                mu += scale * 0.1;
            }
            // QR step on the leading k×k block by Gram–Schmidt: A − μI = QR, A ← RQ + μI.
            let mut qm = vec![vec![0.0; k]; k]; // columns stored as qm[col][row]
            let mut rm = vec![vec![0.0; k]; k];
            for c in 0..k {
                if given_up_now() {
                    return None;
                }
                let mut v: Vec<f64> =
                    (0..k).map(|i| a[i][c] - if i == c { mu } else { 0.0 }).collect();
                for _ in 0..2 {
                    for j in 0..c {
                        let d: f64 = (0..k).map(|i| qm[j][i] * v[i]).sum();
                        rm[j][c] += d;
                        (0..k).for_each(|i| v[i] -= d * qm[j][i]);
                    }
                }
                let nv = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                rm[c][c] = nv;
                if nv < 1e-300 {
                    v = vec![0.0; k];
                    v[c] = 1.0;
                } else {
                    v.iter_mut().for_each(|x| *x /= nv);
                }
                qm[c] = v;
            }
            for i in 0..k {
                for j in 0..k {
                    a[i][j] = (0..k).map(|l| rm[i][l] * qm[j][l]).sum::<f64>()
                        + if i == j { mu } else { 0.0 };
                }
            }
        }
        out.sort_by(|x, y| y.total_cmp(x));
        Some(out)
    }

    /// Unit eigenvector of a real eigenvalue by inverse iteration; the last nonzero entry is
    /// positive (the sign Mathcad gave in every recorded case).
    fn eigenvector(&self, lambda: f64) -> Option<Vec<f64>> {
        let n = self.rows;
        let scale = self.data.iter().fold(0.0f64, |x, y| x.max(y.abs())).max(1e-300);
        let mut shifted = self.clone();
        let eps = scale * 1e-10;
        (0..n).for_each(|i| shifted.set(i, i, self.at(i, i) - lambda - eps));
        let mut x = Matrix::new(n, 1, (0..n).map(|i| 1.0 + 0.37 * i as f64).collect());
        for _ in 0..6 {
            x = shifted.solve(&x).ok()?;
            let nv = x.data.iter().map(|v| v * v).sum::<f64>().sqrt();
            if !nv.is_finite() || nv == 0.0 {
                return None;
            }
            x.data.iter_mut().for_each(|v| *v /= nv);
        }
        let last = x.data.iter().rev().find(|v| v.abs() > 1e-12).copied().unwrap_or(1.0);
        if last < 0.0 {
            x.data.iter_mut().for_each(|v| *v = -*v);
        }
        Some(x.data.iter().map(|v| if v.abs() < 1e-15 { 0.0 } else { *v }).collect())
    }

    /// `lu(A)`: the matrices P, L, U side by side with P·A = L·U.
    fn plu(&self) -> Option<Matrix> {
        let n = self.rows;
        let (f, perm, _) = self.lu()?;
        let mut out = Matrix::new(n, 3 * n, vec![0.0; 3 * n * n]);
        for (i, &p) in perm.iter().enumerate() {
            out.set(i, p, 1.0);
            for j in 0..n {
                if j < i {
                    out.set(i, n + j, f.at(i, j));
                } else {
                    out.set(i, 2 * n + j, f.at(i, j));
                }
            }
            out.set(i, n + i, 1.0);
        }
        Some(out)
    }

    fn is_vector(&self) -> bool {
        self.cols == 1
    }

    /// One row or one column.
    fn is_line(&self) -> bool {
        self.rows == 1 || self.cols == 1
    }
}

fn m(v: Matrix) -> Result<Value, Error> {
    if v.data.iter().all(|x| x.is_finite()) { Ok(Value::Matrix(v)) } else { Err(Error::Overflow) }
}

fn num(v: f64) -> Result<Value, Error> {
    if v.is_finite() { Ok(Value::Real(v)) } else { Err(Error::Overflow) }
}

/// Operators with a matrix among the operands.
pub fn apply(op: hypatia_model::Op, vals: &[Value]) -> Result<Value, Error> {
    use Value::{Matrix as M, Real as R};
    use hypatia_model::Op;
    match (op, vals) {
        (Op::Plus, [M(a), M(b)]) => m(a.zip(b, |x, y| x + y)?),
        (Op::Minus, [M(a), M(b)]) => m(a.zip(b, |x, y| x - y)?),
        (Op::Plus, [M(a), R(s)]) | (Op::Plus, [R(s), M(a)]) => m(a.map(|x| x + s)),
        (Op::Minus, [M(a), R(s)]) => m(a.map(|x| x - s)),
        (Op::Minus, [R(s), M(a)]) => m(a.map(|x| s - x)),
        (Op::Minus | Op::Neg, [M(a)]) => m(a.map(|x| -x)),
        (Op::Mult | Op::Scale, [M(a), M(b)]) => {
            // Two column vectors of one size: the dot product (as Mathcad does); a 1x1 product is a number.
            let p = if a.cols == 1 && b.cols == 1 && a.rows == b.rows && a.rows > 1 {
                a.transpose().mul(b)?
            } else {
                a.mul(b)?
            };
            if p.data.len() == 1 { num(p.data[0]) } else { m(p) }
        }
        (Op::Mult | Op::Scale, [M(a), R(s)]) | (Op::Mult | Op::Scale, [R(s), M(a)]) => {
            m(a.map(|x| x * s))
        }
        (Op::Div, [M(a), R(s)]) if *s == 0.0 => {
            let _ = a;
            Err(Error::DivisionByZero)
        }
        (Op::Div, [M(a), R(s)]) => m(a.map(|x| x / s)),
        // By a vector place by place, by a matrix times its inverse (set 27).
        (Op::Div, [_, M(b)]) if b.is_line() && b.data.contains(&0.0) => Err(Error::DivisionByZero),
        (Op::Div, [R(s), M(b)]) if b.is_line() => m(b.map(|x| s / x)),
        (Op::Div, [M(a), M(b)]) if b.is_line() => m(a.zip(b, |x, y| x / y)?),
        (Op::Div, [R(s), M(b)]) => m(b.inverse()?.map(|x| s * x)),
        (Op::Div, [M(a), M(b)]) => m(a.mul(&b.inverse()?)?),
        // A vector entry by entry, as recorded (set 18).
        (Op::Pow, [M(a), R(p)]) if a.is_vector() && a.rows > 1 => {
            if *p < 0.0 && a.data.contains(&0.0) {
                return Err(Error::DivisionByZero);
            }
            if p.fract() != 0.0 && a.data.iter().any(|x| *x < 0.0) {
                return Err(Error::Unsupported("komplexe Zahlen in diesem Operator"));
            }
            m(a.map(|x| x.powf(*p)))
        }
        (Op::Pow, [M(a), R(p)]) if p.fract() == 0.0 && p.abs() < 1e6 => m(a.power(*p as i64)?),
        (Op::Abs, [M(a)]) if a.is_vector() => num(a.data.iter().map(|x| x * x).sum::<f64>().sqrt()),
        (Op::Abs, [M(a)]) => num(a.det()?),
        (Op::Percent, [M(a)]) => m(a.map(|x| x * 0.01)),
        (Op::Transpose, [M(a)]) => m(a.transpose()),
        (Op::Column, [M(a), R(n)]) => {
            let c = index(*n, a.cols)?;
            m(Matrix::new(a.rows, 1, (0..a.rows).map(|r| a.at(r, c)).collect()))
        }
        (Op::Row, [M(a), R(n)]) => {
            let r = index(*n, a.rows)?;
            m(Matrix::new(1, a.cols, (0..a.cols).map(|c| a.at(r, c)).collect()))
        }
        _ => Err(Error::Unsupported("Matrix in diesem Operator")),
    }
}

/// A zero-based index (Mathcad's `ORIGIN` is 0) inside `len`.
fn index(n: f64, len: usize) -> Result<usize, Error> {
    if n.fract() != 0.0 || n < 0.0 || n >= len as f64 {
        return Err(Error::Dimension);
    }
    Ok(n as usize)
}

/// `v[i]` and `A[i, j]`.
pub fn element(a: &Value, idx: &[Value]) -> Result<Value, Error> {
    let n = Value::real;
    if let Value::Nested(a) = a {
        let (i, j) = match idx {
            [i] if a.rows == 1 || a.cols == 1 => (index(n(i)?, a.rows)?, 0),
            [i, j] => (index(n(i)?, a.rows)?, index(n(j)?, a.cols)?),
            _ => return Err(Error::Dimension),
        };
        return Ok(a.items[j * a.rows + i].clone());
    }
    let Value::Matrix(a) = a else { return Err(Error::NotANumber) };
    match idx {
        [i] if a.is_vector() => num(a.at(index(n(i)?, a.rows)?, 0)),
        [i, j] => num(a.at(index(n(i)?, a.rows)?, index(n(j)?, a.cols)?)),
        _ => Err(Error::Dimension),
    }
}

/// Where a definition writes into a matrix, counted from 0.
pub enum Place {
    /// `v[i]` or `A[i, j]`.
    Element(Vec<f64>),
    Column(f64),
    Row(f64),
}

/// `v[i] := x`, `A[i, j] := x`, and a whole column or row: the matrix grows (new places are 0) when the
/// place lies beyond it, and a name that is not a matrix yet becomes one. A plain number written to a
/// column or row is its first entry (as recorded).
pub fn assign(old: Option<Value>, place: &Place, x: Value) -> Result<Value, Error> {
    let at = |n: f64| {
        let ok = n.fract() == 0.0 && (0.0..1e6).contains(&n);
        if ok { Ok(n as usize) } else { Err(Error::Dimension) }
    };
    if matches!(x, Value::Str(_) | Value::Func(_)) {
        return Err(Error::NotANumber);
    }
    let (mut rows, mut cols, mut old) = match old {
        None => (0, 0, None),
        Some(Value::Matrix(m)) => (m.rows, m.cols, Some(Value::Matrix(m))),
        Some(Value::Nested(n)) => (n.rows, n.cols, Some(Value::Nested(n))),
        Some(_) => return Err(Error::Dimension),
    };
    // What goes where.
    let new: Vec<(usize, usize, Value)> = match (place, x) {
        (Place::Element(idx), x) => match idx.as_slice() {
            [i] if old.is_none() || rows == 1 || cols == 1 => vec![(at(*i)?, 0, x.listed())],
            [i, j] => vec![(at(*i)?, at(*j)?, x.listed())],
            _ => return Err(Error::Dimension),
        },
        (Place::Column(n), x @ Value::Real(_)) => vec![(0, at(*n)?, x)],
        (Place::Row(n), x @ Value::Real(_)) => vec![(at(*n)?, 0, x)],
        (Place::Column(n), Value::Matrix(m)) if m.cols == 1 => {
            let c = at(*n)?;
            m.data.iter().enumerate().map(|(r, v)| (r, c, Value::Real(*v))).collect()
        }
        (Place::Row(n), Value::Matrix(m)) if m.rows == 1 => {
            let r = at(*n)?;
            m.data.iter().enumerate().map(|(c, v)| (r, c, Value::Real(*v))).collect()
        }
        _ => return Err(Error::Dimension),
    };
    for (r, c, v) in new {
        // The usual case without copying: filling a vector or matrix of numbers one by one.
        if let (Some(Value::Matrix(m)), Value::Real(x)) = (&mut old, &v) {
            if r < rows && c < cols {
                m.set(r, c, *x);
                continue;
            }
            if c == 0 && cols == 1 && r == rows {
                m.data.push(*x);
                (m.rows, rows) = (rows + 1, rows + 1);
                continue;
            }
        }
        let (h, w) = (rows.max(r + 1), cols.max(c + 1));
        if h.saturating_mul(w) > 10_000_000 {
            return Err(Error::Dimension);
        }
        let mut items = vec![Value::Real(0.0); h * w];
        let before: Vec<Value> = match old.take() {
            Some(Value::Matrix(m)) => m.data.into_iter().map(Value::Real).collect(),
            Some(Value::Nested(n)) => n.items,
            _ => vec![],
        };
        for (k, v) in before.into_iter().enumerate() {
            items[k / rows * h + k % rows] = v;
        }
        items[c * h + r] = v;
        (rows, cols) = (h, w);
        old = Some(Value::of_items(h, w, items));
    }
    old.ok_or(Error::Dimension)
}

pub const NAMES: &[&str] = &[
    "rows",
    "cols",
    "length",
    "last",
    "det",
    "identity",
    "lsolve",
    "augment",
    "stack",
    "rank",
    "norme",
    "norm1",
    "normi",
    "norm2",
    "eigenvals",
    "eigenvecs",
    "eigenvec",
    "tr",
    "lu",
    "cond1",
    "cond2",
    "conde",
    "condi",
    "rref",
    "diag",
    "reverse",
    "sort",
    "csort",
    "rsort",
    "submatrix",
    "max",
    "min",
    "mean",
    "median",
    "var",
    "Var",
    "stdev",
    "Stdev",
    "gmean",
    "hmean",
    "corr",
    "cvar",
    "slope",
    "intercept",
    "gcd",
    "lcm",
];

/// How many arguments a function of matrices takes; `None` if any number, or if it is no such function.
pub fn arity(name: &str) -> Option<usize> {
    match name {
        "max" | "min" | "mean" | "median" | "var" | "Var" | "stdev" | "Stdev" | "gmean"
        | "hmean" | "gcd" | "lcm" => None,
        "augment" | "stack" => None,
        "eigenvec" | "csort" | "rsort" | "lsolve" | "corr" | "cvar" | "slope" | "intercept" => {
            Some(2)
        }
        "submatrix" => Some(5),
        n => NAMES.contains(&n).then_some(1),
    }
}

pub fn is_matrix_function(name: &str, vals: &[Value]) -> bool {
    NAMES.contains(&name)
        && (!matches!(
            name,
            "max" | "min" | "mean" | "median" | "var" | "Var" | "stdev" | "Stdev" | "gcd" | "lcm"
        ) || vals.iter().any(|v| matches!(v, Value::Matrix(_))))
}

fn arg_matrix(v: &Value) -> Result<&Matrix, Error> {
    match v {
        Value::Matrix(a) => Ok(a),
        _ => Err(Error::NotANumber),
    }
}

pub fn call(name: &str, vals: &[Value]) -> Result<Value, Error> {
    let count = |n: usize| {
        if vals.len() == n {
            Ok(())
        } else {
            Err(Error::ArgCount { name: name.to_owned(), got: vals.len() })
        }
    };
    match name {
        "eigenvec" => {
            count(2)?;
            let a = arg_matrix(&vals[0])?;
            if a.rows != a.cols {
                return Err(Error::Dimension);
            }
            let v = a.eigenvector(vals[1].real()?).ok_or(Error::Unsupported("Eigenvektor"))?;
            m(Matrix::new(a.rows, 1, v))
        }
        "identity" => {
            count(1)?;
            let n = vals[0].real()?;
            if n < 1.0 || n.fract() != 0.0 || n > 10_000.0 {
                return Err(Error::Domain { name: name.into(), rule: "Ganzzahl ab 1".into() });
            }
            m(Matrix::identity(n as usize))
        }
        "rows" | "cols" | "length" | "last" | "det" | "rank" | "norme" | "norm1" | "norm2"
        | "normi" | "reverse" | "rref" | "diag" | "eigenvals" | "eigenvecs" | "tr" | "lu"
        | "cond1" | "cond2" | "conde" | "condi" => {
            count(1)?;
            let a = arg_matrix(&vals[0])?;
            match name {
                "rows" => num(a.rows as f64),
                "cols" => num(a.cols as f64),
                "length" => num((a.rows * a.cols) as f64),
                "last" => num((a.rows * a.cols) as f64 - 1.0),
                "det" => num(a.det()?),
                "rank" => num(a.rank() as f64),
                "rref" => m(a.rref()),
                // A vector gives the diagonal matrix, a matrix its diagonal as a column.
                "diag" => {
                    if a.cols == 1 {
                        let mut out = Matrix::new(a.rows, a.rows, vec![0.0; a.rows * a.rows]);
                        (0..a.rows).for_each(|i| out.set(i, i, a.data[i]));
                        m(out)
                    } else {
                        let n = a.rows.min(a.cols);
                        m(Matrix::new(n, 1, (0..n).map(|i| a.at(i, i)).collect()))
                    }
                }
                "norm2" => num(a.norm2()),
                "tr" => {
                    if a.rows != a.cols {
                        return Err(Error::Dimension);
                    }
                    num((0..a.rows).map(|i| a.at(i, i)).sum())
                }
                "lu" => {
                    if a.rows != a.cols {
                        return Err(Error::Dimension);
                    }
                    m(a.plu().ok_or(Error::Singular)?)
                }
                "eigenvecs" => {
                    if a.rows != a.cols {
                        return Err(Error::Dimension);
                    }
                    let ev = a.eigenvals().ok_or(Error::Unsupported("komplexe Eigenwerte"))?;
                    let mut data = Vec::new();
                    for l in ev {
                        data.extend(a.eigenvector(l).ok_or(Error::Unsupported("Eigenvektor"))?);
                    }
                    m(Matrix::new(a.rows, a.rows, data))
                }
                "eigenvals" => {
                    if a.rows != a.cols {
                        return Err(Error::Dimension);
                    }
                    let ev = a.eigenvals().ok_or(Error::Unsupported("komplexe Eigenwerte"))?;
                    m(Matrix::new(ev.len(), 1, ev))
                }
                // Condition number: norm(A) · norm(A⁻¹); a singular matrix is an error.
                "cond1" | "cond2" | "conde" | "condi" => {
                    let inv = a.inverse()?;
                    let nm = |x: &Matrix| match name {
                        "cond1" => (0..x.cols)
                            .map(|c| (0..x.rows).map(|r| x.at(r, c).abs()).sum::<f64>())
                            .fold(0.0, f64::max),
                        "condi" => (0..x.rows)
                            .map(|r| (0..x.cols).map(|c| x.at(r, c).abs()).sum::<f64>())
                            .fold(0.0, f64::max),
                        "conde" => x.data.iter().map(|v| v * v).sum::<f64>().sqrt(),
                        _ => x.norm2(),
                    };
                    num(nm(a) * nm(&inv))
                }
                "norme" => num(a.data.iter().map(|x| x * x).sum::<f64>().sqrt()),
                "norm1" => num((0..a.cols)
                    .map(|c| (0..a.rows).map(|r| a.at(r, c).abs()).sum::<f64>())
                    .fold(0.0, f64::max)),
                "normi" => num((0..a.rows)
                    .map(|r| (0..a.cols).map(|c| a.at(r, c).abs()).sum::<f64>())
                    .fold(0.0, f64::max)),
                "reverse" => {
                    // Mathcad: the rows come in reverse order (a row vector stays as it is).
                    let mut out = a.clone();
                    for c in 0..a.cols {
                        (0..a.rows).for_each(|r| out.set(r, c, a.at(a.rows - 1 - r, c)));
                    }
                    m(out)
                }
                _ => Err(Error::Unsupported("diese Matrixfunktion")),
            }
        }
        "sort" => {
            count(1)?;
            let a = arg_matrix(&vals[0])?;
            if a.cols != 1 {
                return Err(Error::Dimension);
            }
            let mut out = a.clone();
            out.data.sort_by(f64::total_cmp);
            m(out)
        }
        "csort" | "rsort" => {
            count(2)?;
            let a = arg_matrix(&vals[0])?;
            let k = vals[1].real()?;
            let by_col = name == "csort";
            let limit = if by_col { a.cols } else { a.rows };
            if k < 0.0 || k.fract() != 0.0 || k as usize >= limit {
                return Err(Error::Dimension);
            }
            let k = k as usize;
            let key = |i: usize| if by_col { a.at(i, k) } else { a.at(k, i) };
            let n = if by_col { a.rows } else { a.cols };
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by(|&x, &y| key(x).total_cmp(&key(y)));
            let mut out = a.clone();
            for (new, &old) in order.iter().enumerate() {
                if by_col {
                    (0..a.cols).for_each(|c| out.set(new, c, a.at(old, c)));
                } else {
                    (0..a.rows).for_each(|r| out.set(r, new, a.at(r, old)));
                }
            }
            m(out)
        }
        "submatrix" => {
            count(5)?;
            let a = arg_matrix(&vals[0])?;
            let mut ix = [0usize; 4];
            for (i, v) in vals[1..].iter().enumerate() {
                let x = v.real()?;
                if x < 0.0 || x.fract() != 0.0 {
                    return Err(Error::Dimension);
                }
                ix[i] = x as usize;
            }
            let [ir, jr, ic, jc] = ix;
            if ir > jr || ic > jc || jr >= a.rows || jc >= a.cols {
                return Err(Error::Dimension);
            }
            let (nr, nc) = (jr - ir + 1, jc - ic + 1);
            let mut out = Matrix::new(nr, nc, vec![0.0; nr * nc]);
            for c in 0..nc {
                (0..nr).for_each(|r| out.set(r, c, a.at(ir + r, ic + c)));
            }
            m(out)
        }
        "lsolve" => {
            count(2)?;
            m(arg_matrix(&vals[0])?.solve(arg_matrix(&vals[1])?)?)
        }
        // One after another, any number of them.
        "augment" | "stack" if vals.len() > 2 => {
            let first = call(name, &vals[..2])?;
            call(name, &[&[first], &vals[2..]].concat())
        }
        "augment" | "stack" if vals.len() == 1 => m(arg_matrix(&vals[0])?.clone()),
        "augment" | "stack" => {
            count(2)?;
            let (a, b) = (arg_matrix(&vals[0])?, arg_matrix(&vals[1])?);
            if name == "augment" {
                if a.rows != b.rows {
                    return Err(Error::Dimension);
                }
                m(Matrix::new(a.rows, a.cols + b.cols, [a.data.clone(), b.data.clone()].concat()))
            } else {
                if a.cols != b.cols {
                    return Err(Error::Dimension);
                }
                let mut out =
                    Matrix::new(a.rows + b.rows, a.cols, vec![0.0; (a.rows + b.rows) * a.cols]);
                for c in 0..a.cols {
                    (0..a.rows).for_each(|r| out.set(r, c, a.at(r, c)));
                    (0..b.rows).for_each(|r| out.set(a.rows + r, c, b.at(r, c)));
                }
                m(out)
            }
        }
        "gmean" | "hmean" => {
            let mut all = vec![];
            for v in vals {
                match v {
                    Value::Matrix(a) => all.extend(&a.data),
                    Value::Real(x) => all.push(*x),
                    _ => return Err(Error::NotANumber),
                }
            }
            if all.is_empty() || all.iter().any(|x| *x <= 0.0) {
                return Err(Error::Domain { name: name.into(), rule: "Werte über 0".into() });
            }
            let n = all.len() as f64;
            num(if name == "gmean" {
                (all.iter().map(|x| x.ln()).sum::<f64>() / n).exp()
            } else {
                n / all.iter().map(|x| 1.0 / x).sum::<f64>()
            })
        }
        "corr" | "cvar" | "slope" | "intercept" => {
            count(2)?;
            let (a, b) = (arg_matrix(&vals[0])?, arg_matrix(&vals[1])?);
            // As in Mathcad: `corr`, `cvar` need equal shapes; `slope`, `intercept` two column vectors.
            let ok = if matches!(name, "corr" | "cvar") {
                (a.rows, a.cols) == (b.rows, b.cols)
            } else {
                a.cols == 1 && b.cols == 1 && a.rows == b.rows
            };
            if !ok {
                return Err(Error::Dimension);
            }
            let n = a.data.len() as f64;
            let (ma, mb) = (a.data.iter().sum::<f64>() / n, b.data.iter().sum::<f64>() / n);
            let cov = a.data.iter().zip(&b.data).map(|(x, y)| (x - ma) * (y - mb)).sum::<f64>() / n;
            let va = a.data.iter().map(|x| (x - ma) * (x - ma)).sum::<f64>() / n;
            let vb = b.data.iter().map(|y| (y - mb) * (y - mb)).sum::<f64>() / n;
            let r = match name {
                "cvar" => cov,
                "corr" => cov / (va * vb).sqrt(),
                "slope" => cov / va,
                _ => mb - cov / va * ma,
            };
            if !r.is_finite() {
                return Err(Error::Domain { name: name.into(), rule: "Streuung über 0".into() });
            }
            num(r)
        }
        "max" | "min" | "mean" | "median" | "var" | "Var" | "stdev" | "Stdev" | "gcd" | "lcm" => {
            let mut all = vec![];
            for v in vals {
                match v {
                    Value::Matrix(a) => all.extend(&a.data),
                    Value::Real(x) => all.push(*x),
                    _ => return Err(Error::NotANumber),
                }
            }
            if all.is_empty() {
                return Err(Error::ArgCount { name: name.to_owned(), got: 0 });
            }
            num(match name {
                "max" => all.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                "min" => all.iter().copied().fold(f64::INFINITY, f64::min),
                "mean" => all.iter().sum::<f64>() / all.len() as f64,
                // The other statistics are the scalar functions of all entries.
                _ => match crate::builtins::find(name) {
                    Some(b) => b.call(&all)?,
                    None => return Err(Error::Unsupported("diese Matrixfunktion")),
                },
            })
        }
        _ => Err(Error::Unsupported("diese Matrixfunktion")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hypatia_model::Op;

    fn mat(rows: usize, cols: usize, data: &[f64]) -> Matrix {
        Matrix::new(rows, cols, data.to_vec())
    }

    #[test]
    fn sorting_reversing_and_submatrix_as_recorded_in_mathcad() {
        let v = Value::Matrix(mat(3, 1, &[3.0, 1.0, 2.0]));
        let w = Value::Matrix(mat(1, 3, &[3.0, 1.0, 2.0]));
        let r = |x: f64| Value::Real(x);
        let get = |v: Result<Value, Error>| match v.unwrap() {
            Value::Matrix(a) => a,
            _ => panic!(),
        };
        assert_eq!(get(call("sort", std::slice::from_ref(&v))).data, [1.0, 2.0, 3.0]);
        assert_eq!(get(call("reverse", std::slice::from_ref(&v))).data, [2.0, 1.0, 3.0]);
        assert!(call("sort", std::slice::from_ref(&w)).is_err());
        assert_eq!(get(call("reverse", std::slice::from_ref(&w))).data, [3.0, 1.0, 2.0]);
        assert_eq!(get(call("rsort", &[w.clone(), r(0.0)])).data, [1.0, 2.0, 3.0]);
        let three = [v.clone(), v.clone(), v.clone()];
        assert_eq!(get(call("augment", &three)).cols, 3);
        assert_eq!(get(call("augment", &three[..1])).cols, 1);
        assert_eq!(get(call("stack", &three)).rows, 9);
        // [1 2 3; 9 8 7; 4 6 5] stored down the columns.
        let m3 = Value::Matrix(mat(3, 3, &[1.0, 9.0, 4.0, 2.0, 8.0, 6.0, 3.0, 7.0, 5.0]));
        let c = get(call("csort", &[m3.clone(), r(0.0)]));
        assert_eq!(c.data, [1.0, 4.0, 9.0, 2.0, 6.0, 8.0, 3.0, 5.0, 7.0]);
        let s = get(call("submatrix", &[m3, r(0.0), r(1.0), r(1.0), r(2.0)]));
        assert_eq!((s.rows, s.cols, s.data), (2, 2, vec![2.0, 8.0, 3.0, 7.0]));
    }

    #[test]
    fn gmean_hmean_corr_slope_as_recorded_in_mathcad() {
        let col = |d: &[f64]| Value::Matrix(mat(d.len(), 1, d));
        let (x, y) = (col(&[1.0, 2.0, 4.0, 8.0]), col(&[2.0, 7.0, 5.0, 9.0]));
        let g = |n: &str, a: &[Value]| match call(n, a).unwrap() {
            Value::Real(v) => v,
            _ => panic!(),
        };
        assert!((g("gmean", std::slice::from_ref(&x)) - 2.828427125).abs() < 1e-9);
        assert!((g("hmean", &[Value::Real(1.0), Value::Real(4.0)]) - 1.6).abs() < 1e-12);
        assert!((g("corr", &[x.clone(), y.clone()]) - 0.7842931892).abs() < 1e-9);
        assert!((g("cvar", &[x.clone(), y.clone()]) - 5.4375).abs() < 1e-12);
        assert!((g("slope", &[x.clone(), y.clone()]) - 0.7565217391).abs() < 1e-9);
        assert!((g("intercept", &[x.clone(), y]) - 2.913043478).abs() < 1e-9);
        assert!(call("gmean", &[col(&[1.0, 0.0])]).is_err());
        assert!(call("slope", &[x, Value::Matrix(mat(1, 4, &[1.0; 4]))]).is_err());
    }

    #[test]
    fn statistics_of_all_entries_as_recorded_in_mathcad() {
        let v = Value::Matrix(mat(4, 1, &[4.0, 1.0, 3.0, 2.0]));
        let g = |n: &str| match call(n, std::slice::from_ref(&v)).unwrap() {
            Value::Real(x) => x,
            _ => panic!(),
        };
        assert_eq!(g("median"), 2.5);
        assert_eq!(g("var"), 1.25);
        assert!((g("Var") - 5.0 / 3.0).abs() < 1e-12);
        assert!((g("stdev") - 1.118033989).abs() < 1e-9);
        assert!((g("Stdev") - 1.290994449).abs() < 1e-9);
    }

    #[test]
    fn division_by_matrices_as_recorded_in_mathcad() {
        let real = Value::Real;
        let of = |rows, cols, data: &[f64]| Value::Matrix(mat(rows, cols, data));
        let (n, k) = (of(2, 2, &[1.0, 3.0, 2.0, 4.0]), of(2, 2, &[2.0, 1.0, 1.0, 1.0]));
        let (v, w) = (of(2, 1, &[1.0, 2.0]), of(2, 1, &[5.0, 7.0]));
        let divide = |a: &Value, b: &Value| apply(hypatia_model::Op::Div, &[a.clone(), b.clone()]);
        let check = |a: &Value, b: &Value, want: &[f64]| match divide(a, b).unwrap() {
            Value::Matrix(m) => {
                assert_eq!(m.data.len(), want.len());
                assert!(m.data.iter().zip(want).all(|(x, y)| (x - y).abs() < 1e-12), "{m:?}");
            }
            v => panic!("{v:?}"),
        };
        check(&real(1.0), &n, &[-2.0, 1.5, 1.0, -0.5]);
        check(&real(2.0), &n, &[-4.0, 3.0, 2.0, -1.0]);
        check(&k, &n, &[-2.5, -0.5, 1.5, 0.5]);
        check(&n, &k, &[-1.0, -1.0, 3.0, 5.0]);
        check(&n, &n, &[1.0, 0.0, 0.0, 1.0]);
        check(&real(1.0), &v, &[1.0, 0.5]);
        check(&v, &w, &[0.2, 2.0 / 7.0]);
        assert_eq!(divide(&v, &n), Err(Error::Dimension));
        assert_eq!(divide(&n, &v), Err(Error::Dimension));
        assert_eq!(divide(&real(1.0), &of(2, 2, &[1.0, 2.0, 2.0, 4.0])), Err(Error::Singular));
    }

    #[test]
    fn least_squares_as_recorded_in_mathcad() {
        let m = |rows, cols, data: &[f64]| Matrix::new(rows, cols, data.to_vec());
        let close = |a: Matrix, want: &[f64]| {
            assert_eq!(a.data.len(), want.len());
            assert!(a.data.iter().zip(want).all(|(x, y)| (x - y).abs() < 1e-9), "{a:?}");
        };
        // lsolve-least-num.scene, lsolve-least2-num.scene; the entries go down the columns.
        let a = m(3, 2, &[1.0, 1.0, 1.0, 1.0, 2.0, 3.0]);
        close(a.solve(&m(3, 1, &[1.0, 2.0, 2.0])).unwrap(), &[0.6666666667, 0.5]);
        let b = m(2, 3, &[1.0, 4.0, 2.0, 5.0, 3.0, 6.0]);
        close(
            b.solve(&m(2, 1, &[1.0, 2.0])).unwrap(),
            &[-0.05555555556, 0.1111111111, 0.2777777778],
        );
        let c = m(3, 2, &[1.0, 2.0, 3.0, 2.0, 4.0, 6.0]);
        close(c.solve(&m(3, 1, &[1.0, 3.0, 4.0])).unwrap(), &[0.2714285714, 0.5428571429]);
        assert!(m(2, 2, &[1.0, 2.0, 2.0, 4.0]).solve(&m(2, 1, &[1.0, 2.0])).is_err());
    }

    #[test]
    fn inverse_determinant_and_solving_as_recorded_in_mathcad() {
        // [1 2; 3 4] stored down the columns, as in the lab's `D^-1` and `det(G)`.
        let a = mat(2, 2, &[1.0, 3.0, 2.0, 4.0]);
        assert_eq!(a.det().unwrap(), -2.0);
        let inv = a.inverse().unwrap();
        for (got, want) in inv.data.iter().zip([-2.0, 1.5, 1.0, -0.5]) {
            assert!((got - want).abs() < 1e-12, "{got} {want}");
        }
        let singular = mat(2, 2, &[1.0, 2.0, 2.0, 4.0]);
        assert_eq!(singular.inverse(), Err(Error::Singular));
    }

    /// Recorded in `task-matrices-num.scene`: the rounding noise stays below 1e-15, which is shown as 0.
    #[test]
    fn inverse_and_solution_give_the_zeros_of_mathcad() {
        let r = mat(3, 3, &[4.0, 20.0, 1.0, 6.0, 32.0, 2.0, 3.0, 12.0, 1.0]);
        let v = mat(3, 1, &[426.0, 2184.0, 132.0]);
        let two = |op, a: Matrix, b: Matrix| match apply(op, &[Value::Matrix(a), Value::Matrix(b)])
        {
            Ok(Value::Matrix(m)) => m,
            other => panic!("{other:?}"),
        };
        let one = mat(3, 3, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
        let noise = two(Op::Minus, two(Op::Mult, r.inverse().unwrap(), r.clone()), one);
        assert!(noise.data.iter().all(|e| e.abs() < 1e-15), "{noise:?}");
        let Ok(Value::Matrix(x)) =
            call("lsolve", &[Value::Matrix(r.clone()), Value::Matrix(v.clone())])
        else {
            panic!()
        };
        let noise = two(Op::Minus, two(Op::Mult, r, x), v);
        assert!(noise.data.iter().all(|e| e.abs() < 1e-15), "{noise:?}");
    }

    #[test]
    fn rank_rref_and_spectral_norm_as_recorded_in_mathcad() {
        let c = mat(3, 3, &[1.0, 4.0, 7.0, 2.0, 5.0, 8.0, 3.0, 6.0, 9.0]);
        assert_eq!(c.rank(), 2);
        for (g, w) in c.rref().data.iter().zip([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 2.0, 0.0]) {
            assert!((g - w).abs() < 1e-12, "{g} {w}");
        }
        let b = mat(2, 2, &[1.0, 2.0, 2.0, 4.0]);
        assert_eq!(b.rank(), 1);
        assert_eq!(b.rref().data, [1.0, 0.0, 2.0, 0.0]);
        let a = mat(2, 2, &[1.0, 3.0, 2.0, 4.0]);
        assert!((a.norm2() - 5.464985704).abs() < 1e-9);
    }

    #[test]
    fn eigenvalues_and_condition_numbers_as_recorded_in_mathcad() {
        let ev = |a: &Matrix| a.eigenvals().unwrap();
        let a = mat(2, 2, &[2.0, 1.0, 1.0, 3.0]);
        for (g, w) in ev(&a).iter().zip([3.618033989, 1.381966011]) {
            assert!((g - w).abs() < 1e-9, "{g} {w}");
        }
        assert_eq!(ev(&mat(2, 2, &[2.0, 2.0, 1.0, 1.0])).len(), 2);
        let d = ev(&mat(2, 2, &[2.0, 0.0, 0.0, 5.0]));
        assert!((d[0] - 5.0).abs() < 1e-12 && (d[1] - 2.0).abs() < 1e-12);
        assert!(mat(2, 2, &[0.0, -1.0, 1.0, 0.0]).eigenvals().is_none());
        let g = |n: &str| match call(n, &[Value::Matrix(a.clone())]).unwrap() {
            Value::Real(x) => x,
            _ => panic!(),
        };
        assert!((g("cond1") - 3.2).abs() < 1e-12);
        assert!((g("cond2") - 2.618033989).abs() < 1e-9);
        assert!((g("conde") - 3.0).abs() < 1e-12);
        assert!(call("cond1", &[Value::Matrix(mat(2, 2, &[1.0, 2.0, 2.0, 4.0]))]).is_err());
    }

    #[test]
    fn eigenvectors_trace_and_lu_as_recorded_in_mathcad() {
        let b = mat(2, 2, &[2.0, 1.0, 1.0, 3.0]);
        let Value::Matrix(v) = call("eigenvecs", &[Value::Matrix(b.clone())]).unwrap() else {
            panic!()
        };
        for (x, y) in v.data.iter().zip([0.5257311121, 0.8506508084, -0.8506508084, 0.5257311121]) {
            assert!((x - y).abs() < 1e-9);
        }
        let n = mat(2, 2, &[2.0, 0.0, 1.0, 3.0]);
        let Value::Matrix(v) = call("eigenvecs", &[Value::Matrix(n)]).unwrap() else { panic!() };
        for (x, y) in v.data.iter().zip([
            std::f64::consts::FRAC_1_SQRT_2,
            std::f64::consts::FRAC_1_SQRT_2,
            1.0,
            0.0,
        ]) {
            assert!((x - y).abs() < 1e-9);
        }
        let lu = mat(2, 2, &[1.0, 3.0, 2.0, 4.0]).plu().unwrap();
        assert_eq!((lu.rows, lu.cols), (2, 6));
        assert!((lu.at(1, 2) - 1.0 / 3.0).abs() < 1e-12 && lu.at(0, 1) == 1.0);
        assert!(matches!(call("tr", &[Value::Matrix(b)]).unwrap(), Value::Real(x) if x == 5.0));
    }

    #[test]
    fn products_need_matching_sizes() {
        let a = Value::Matrix(mat(2, 2, &[1.0, 3.0, 2.0, 4.0]));
        let v = Value::Matrix(mat(2, 1, &[5.0, 6.0]));
        assert_eq!(
            apply(Op::Mult, &[a.clone(), v.clone()]),
            Ok(Value::Matrix(mat(2, 1, &[17.0, 39.0])))
        );
        assert_eq!(apply(Op::Mult, &[v.clone(), a.clone()]), Err(Error::Dimension));
        assert_eq!(apply(Op::Plus, &[a, v]), Err(Error::Dimension));
    }
}

#[cfg(test)]
mod assign_tests {
    use super::*;

    #[test]
    fn element_assignment_grows_like_mathcad() {
        let put = |old: Option<Value>, idx: &[f64], x: f64| {
            assign(old, &Place::Element(idx.to_vec()), Value::Real(x))
        };
        let w = put(None, &[2.0], 4.0).unwrap();
        assert_eq!(w, Value::Matrix(Matrix::new(3, 1, vec![0.0, 0.0, 4.0])));
        let w = put(Some(w), &[0.0], 5.0).unwrap();
        let w = put(Some(w), &[3.0], 6.0).unwrap();
        assert_eq!(w, Value::Matrix(Matrix::new(4, 1, vec![5.0, 0.0, 4.0, 6.0])));
        let a = || Some(Value::Matrix(Matrix::new(2, 2, vec![1.0, 3.0, 2.0, 4.0])));
        let of = |r, c, v: &[f64]| Ok(Value::Matrix(Matrix::new(r, c, v.to_vec())));
        assert_eq!(put(a(), &[0.0, 1.0], 9.0), of(2, 2, &[1.0, 3.0, 9.0, 4.0]));
        assert!(put(a(), &[1.0], 0.0).is_err());
        // Whole columns and rows; a number is only the first entry.
        let col = Value::Matrix(Matrix::new(2, 1, vec![5.0, 7.0]));
        let r = assign(a(), &Place::Column(2.0), col.clone());
        assert_eq!(r, of(2, 3, &[1.0, 3.0, 2.0, 4.0, 5.0, 7.0]));
        assert_eq!(
            assign(a(), &Place::Row(1.0), Value::Real(9.0)),
            of(2, 2, &[1.0, 9.0, 2.0, 4.0])
        );
        assert!(assign(a(), &Place::Row(0.0), col).is_err());
    }
}
