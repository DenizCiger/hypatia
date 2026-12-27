//! Two polynomial equations with two unknowns, written as Mathcad writes them (recordings, set 22): the
//! last unknown is solved for as in a single equation, and the first one follows from it.
use crate::plain::{self, Rat, rat};
use crate::radicals::{self, gcd, taken_out, whole};
use hypatia_model::{Expr, Ident, Op};
use std::collections::BTreeMap;

type Row = Vec<Expr>;
/// Numbers in front of `x^i·y^j`.
type Poly = BTreeMap<(i32, i32), Rat>;

fn mul(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.0)?, a.1.checked_mul(b.1)?)
}
fn add(a: Rat, b: Rat) -> Option<Rat> {
    rat(a.0.checked_mul(b.1)?.checked_add(b.0.checked_mul(a.1)?)?, a.1.checked_mul(b.1)?)
}
fn over(a: Rat, b: Rat) -> Option<Rat> {
    if b.0 == 0 { None } else { rat(a.0.checked_mul(b.1)?, a.1.checked_mul(b.0)?) }
}

// How the formulas are put together: brackets only where they are needed.

fn sqrt(e: Expr) -> Expr {
    Expr::apply(Op::Sqrt, [e])
}
fn is_sum(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Plus | Op::Minus, args } if args.len() == 2)
}
fn is_difference(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Minus, args } if args.len() == 2)
}
fn paren(e: Expr) -> Expr {
    Expr::Parens(Box::new(e))
}
/// A product; ones are left out, sums get brackets beside something else.
fn product(items: impl IntoIterator<Item = Expr>) -> Expr {
    let one = whole(1);
    let mut items: Vec<Expr> = items.into_iter().filter(|e| *e != one).collect();
    if items.len() == 1 {
        return items.remove(0);
    }
    items
        .into_iter()
        .map(|e| if is_sum(&e) { paren(e) } else { e })
        .reduce(|a, b| Expr::apply(Op::Mult, [a, b]))
        .unwrap_or(one)
}
fn plus(a: Expr, b: Expr) -> Expr {
    let b = if is_difference(&b) { paren(b) } else { b };
    Expr::apply(Op::Plus, [a, b])
}
fn minus(a: Expr, b: Expr) -> Expr {
    let b = if is_sum(&b) { paren(b) } else { b };
    Expr::apply(Op::Minus, [a, b])
}
fn div(a: Expr, b: Expr) -> Expr {
    if b == whole(1) { a } else { Expr::apply(Op::Div, [a, b]) }
}
fn power(b: Expr, n: i128, d: i128) -> Expr {
    let Some((n, d)) = rat(n, d) else { return b };
    match (n, d) {
        (0, _) => whole(1),
        (1, 1) => b,
        (n, 1) => Expr::apply(Op::Pow, [b, whole(n)]),
        (n, d) => Expr::apply(Op::Pow, [b, Expr::apply(Op::Div, [whole(n), whole(d)])]),
    }
}
/// `base^(n/3)`, with nothing for 1.
fn third(base: i128, n: i128) -> Expr {
    if base == 1 { whole(1) } else { power(whole(base), n, 3) }
}
/// A summand and whether it is taken off.
type Part = (bool, Expr);
/// `a + b`, the one that is added first.
fn two(a: Part, b: Part) -> Part {
    match (a.0, b.0) {
        (false, false) => (false, plus(a.1, b.1)),
        (true, true) => (true, plus(a.1, b.1)),
        (false, true) => (false, minus(a.1, b.1)),
        (true, false) => (false, minus(b.1, a.1)),
    }
}
/// `a + b` as it stands.
fn along(a: Part, b: Part) -> Expr {
    let first = if a.0 { plain::negated(a.1) } else { a.1 };
    if b.0 { minus(first, b.1) } else { plus(first, b.1) }
}
fn part(k: i128, rest: impl IntoIterator<Item = Expr>) -> Part {
    (k < 0, product([whole(k.abs())].into_iter().chain(rest)))
}

/// `√3·i`
fn w() -> Expr {
    Expr::apply(Op::Mult, [sqrt(whole(3)), Expr::real("1i")])
}

/// `a·√3·i + b`, times `unit`.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Lin(i128, i128);

impl Lin {
    const ONE: Lin = Lin(0, 1);
    fn times(self, o: Lin) -> Option<Lin> {
        let m = |a: i128, b: i128| a.checked_mul(b);
        Some(Lin(
            m(self.0, o.1)?.checked_add(m(self.1, o.0)?)?,
            m(self.1, o.1)?.checked_sub(m(3, m(self.0, o.0)?)?)?,
        ))
    }
    /// With the minus of both taken out; `−√3·i + 1` with the root first, or as `1 − √3·i`.
    fn show(self, unit: Option<&Expr>, root_first: bool, take_out: bool) -> Part {
        let unit = || unit.cloned().unwrap_or(whole(1));
        let root = part(self.0, [unit(), w()]);
        let number = part(self.1, [unit()]);
        match self {
            Lin(_, 0) => root,
            Lin(0, _) => number,
            Lin(a, b) if a < 0 && b < 0 && take_out => (true, plus(root.1, number.1)),
            Lin(a, b) if a < 0 && b > 0 && !root_first => (false, minus(number.1, root.1)),
            _ => (false, along(root, number)),
        }
    }
}

/// The equation as a polynomial of `x` and `y`.
fn polynomial(e: &Expr, vars: &[Ident]) -> Option<Poly> {
    let s = radicals::as_zero(e)?;
    let mut out = Poly::new();
    for (i, by_x) in radicals::coefficients(&s, &vars[0])?.iter().enumerate() {
        if by_x.is_empty() {
            continue;
        }
        let by_y = radicals::coefficients(by_x, &vars[1])?;
        for (j, r) in radicals::numbers(&by_y)?.into_iter().enumerate() {
            if r.0 != 0 {
                out.insert((i as i32, j as i32), r);
            }
        }
    }
    Some(out)
}

/// Polynomials in `y`, the number first.
fn times(a: &[Rat], b: &[Rat]) -> Option<Vec<Rat>> {
    let mut out = vec![(0, 1); a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] = add(out[i + j], mul(*x, *y)?)?;
        }
    }
    Some(out)
}

/// What `p` is with `x = f(y)`; with `inverse` `x = c/y`, times a power of `y`.
fn put_in(p: &Poly, f: &[Rat], inverse: bool) -> Option<Vec<Rat>> {
    let most = p.keys().map(|k| k.0).max()?;
    let mut out: Vec<Rat> = vec![];
    for ((i, j), r) in p {
        let mut term = vec![*r];
        for _ in 0..*i {
            term = times(&term, f)?;
        }
        let shift = if inverse { most - i + j } else { *j };
        let mut all = vec![(0, 1); usize::try_from(shift).ok()?];
        all.extend(term);
        out.resize(out.len().max(all.len()), (0, 1));
        for (o, t) in out.iter_mut().zip(all) {
            *o = add(*o, t)?;
        }
    }
    while out.last().is_some_and(|r| r.0 == 0) {
        out.pop();
    }
    let lead = *out.last()?;
    out.iter().map(|r| over(*r, lead)).collect()
}

/// `T` below the roots of the cubic `y³ + a·y² + b·y + c`: `s³ = T/(cube³·n)`, `y = s − a/3 − p/(3·s)`.
struct Cubic {
    /// `T = k·root + number`
    k: i128,
    number: i128,
    /// `√s·√m`
    s: i128,
    m: i128,
    /// `T` is a complex number.
    complex: bool,
    cube: i128,
    n: i128,
    p: Rat,
    shift: Rat,
}

impl Cubic {
    fn new(a: Rat, b: Rat, c: Rat) -> Option<Self> {
        let shift = mul(a, (-1, 3))?;
        let p = add(b, mul(mul(a, a)?, (-1, 3))?)?;
        let q = add(add(mul(mul(mul(a, a)?, a)?, (2, 27))?, mul(mul(a, b)?, (-1, 3))?)?, c)?;
        let half = mul(q, (-1, 2))?;
        let inside = add(mul(half, half)?, mul(mul(mul(p, p)?, p)?, (1, 27))?)?;
        if p.0 == 0 || half.0 == 0 || inside.0 == 0 || has_rational_root(a, b, c)? {
            return None;
        }
        let complex = inside.0 < 0;
        let ((up, m), (down, s)) = (taken_out(inside.0.checked_abs()?, 2), taken_out(inside.1, 2));
        // What has another form in a single equation, and is not recorded here.
        let plain = complex && m * s == 3;
        if !plain && (m == 1 || complex && s == 1) {
            return None;
        }
        let below = down.checked_mul(s)?;
        let n = below / gcd(below, half.1) * half.1;
        let (k, number) = (up.checked_mul(n / below)?, half.0.checked_mul(n / half.1)?);
        let g = gcd(gcd(k, number), n);
        let (cube, rest) = taken_out(n / g, 3);
        Some(Cubic { k: k / g, number: number / g, s, m, complex, cube, n: rest, p, shift })
    }

    /// `T` is `a·√3·i + b`.
    fn is_plain(&self) -> bool {
        self.complex && self.m * self.s == 3
    }

    /// `√229·i`, what stands in front of the other factors.
    fn unit(&self) -> Option<Expr> {
        self.complex.then(|| product([sqrt(whole(self.m)), Expr::real("1i")]))
    }

    /// `√3·√26`, without the unit.
    fn roots(&self) -> Vec<Expr> {
        let root = |n: i128| (n != 1).then(|| sqrt(whole(n)));
        let m = if self.complex { None } else { root(self.m) };
        root(self.s).into_iter().chain(m).collect()
    }

    fn t(&self, thirds: i128) -> Expr {
        let e = if self.is_plain() {
            Lin(self.k, self.number).show(None, true, false).1
        } else {
            let root = part(self.k, self.unit().into_iter().chain(self.roots()));
            along(root, part(self.number, []))
        };
        power(paren(e), thirds, 3)
    }

    /// `α·y + β` for the solutions with `+√3·i` and `−√3·i`, and the real one.
    fn linear(&self, alpha: Rat, beta: Rat) -> Option<Vec<Expr>> {
        let cube = (self.cube, 1);
        let all = whole_numbers([
            alpha,
            mul(add(mul(alpha, self.shift)?, beta)?, cube)?,
            mul(mul(mul(alpha, self.p)?, (-1, 3))?, mul(cube, cube)?)?,
            cube,
        ])?;
        let ways = [
            [Lin(-1, 1), Lin(1, 1), Lin(0, -2), Lin(1, 1)],
            [Lin(-1, -1), Lin(1, -1), Lin(0, 2), Lin(1, -1)],
            [Lin::ONE; 4],
        ];
        let one = |way: [Lin; 4]| -> Option<Expr> {
            let mut c = way;
            for (l, k) in c.iter_mut().zip(all) {
                *l = Lin(l.0.checked_mul(k)?, l.1.checked_mul(k)?);
            }
            let [square, linear, last, below] = reduced(c);
            let (n1, n2) = (third(self.n, 1), third(self.n, 2));
            let of =
                |(less, e): Part, rest: Vec<Expr>| (less, product([e].into_iter().chain(rest)));
            let top = of(square.show(None, true, false), vec![self.t(2)]);
            let last = of(last.show(None, true, false), vec![n2]);
            let behind = if linear == Lin(0, 0) {
                last
            } else {
                two(of(linear.show(None, false, true), vec![n1.clone(), self.t(1)]), last)
            };
            let below = of(below.show(None, true, false), vec![n1, self.t(1)]).1;
            Some(div(along(top, behind), below))
        };
        ways.into_iter().map(one).collect()
    }

    /// `κ·y² + λ·y + μ`, which is `[G·N^(2/3)·T^(2/3) + E·T^(1/3) + F·N^(1/3)]/(D·N^(2/3)·T^(2/3))`.
    fn quadratic(&self, kappa: Rat, lambda: Rat, mu: Rat) -> Option<Vec<Expr>> {
        let (h, u) = (self.shift, mul(self.p, (-1, 3))?);
        let front = add(mul(mul(h, kappa)?, (2, 1))?, lambda)?;
        let g = [mul(kappa, add(mul(h, h)?, mul(u, (2, 1))?)?)?, mul(lambda, h)?, mu];
        let g = add(add(g[0], g[1])?, g[2])?;
        // `s³ = z1·root + z0`
        let below = self.cube.checked_pow(3)?.checked_mul(self.n)?;
        let (z1, z0) = (rat(self.k, below)?, rat(self.number, below)?);
        let cn = (self.cube.checked_mul(self.n)?, 1);
        let ccn = mul(cn, (self.cube, 1))?;
        let all = whole_numbers([
            g,
            mul(cn, mul(kappa, z1)?)?,
            mul(cn, add(mul(front, u)?, mul(kappa, z0)?)?)?,
            mul(ccn, mul(front, z1)?)?,
            mul(ccn, add(mul(front, z0)?, mul(kappa, mul(u, u)?)?)?)?,
            (1, 1),
        ])?;
        let [g, e1, e0, f1, f0, d] = all;
        let ways = if g == 0 {
            [
                [Lin(0, 0), Lin(1, -1), Lin(-1, -1), Lin(0, 2)],
                [Lin(0, 0), Lin(-1, -1), Lin(1, -1), Lin(0, 2)],
                [Lin::ONE; 4],
            ]
        } else {
            [
                [Lin(1, -1), Lin(-1, -1), Lin(0, 2), Lin(1, -1)],
                [Lin(1, 1), Lin(-1, 1), Lin(0, -2), Lin(1, 1)],
                [Lin::ONE; 4],
            ]
        };
        let (n1, n2) = (third(self.n, 1), third(self.n, 2));
        let one = |[by_g, by_e, by_f, by_d]: [Lin; 4]| -> Option<Expr> {
            let times = |l: Lin, k: i128| l.times(Lin(0, k));
            let mut c = [
                times(by_g, g)?,
                times(by_e, e1)?,
                times(by_e, e0)?,
                times(by_f, f1)?,
                times(by_f, f0)?,
                times(by_d, d)?,
            ];
            if self.is_plain() {
                // The root is `√3·i` itself.
                c[2] = by_e.times(Lin(e1, e0))?;
                c[4] = by_f.times(Lin(f1, f0))?;
                (c[1], c[3]) = (Lin(0, 0), Lin(0, 0));
            }
            let [g, e1, e0, f1, f0, d] = reduced(c);
            let unit = self.unit();
            let of =
                |(less, e): Part, rest: Vec<Expr>| (less, product([e].into_iter().chain(rest)));
            let taken = g != Lin(0, 0);
            let e = if self.is_plain() {
                e0.show(None, !taken, taken)
            } else if taken {
                two(
                    of(e1.show(unit.as_ref(), false, true), self.roots()),
                    e0.show(None, false, true),
                )
            } else {
                let root = of(e1.show(unit.as_ref(), true, false), self.roots());
                (false, along(root, e0.show(None, true, true)))
            };
            let e = of(e, vec![self.t(1)]);
            let number = of(f0.show(None, false, true), vec![n1.clone()]);
            let f = if f1 == Lin(0, 0) {
                number
            } else {
                let mut behind = vec![n1.clone()];
                behind.extend(self.roots());
                two(of(f1.show(unit.as_ref(), false, true), behind), number)
            };
            let below = of(d.show(None, true, false), vec![n2.clone(), self.t(2)]).1;
            let above = if taken {
                along(of(g.show(None, true, false), vec![n2.clone(), self.t(2)]), two(e, f))
            } else {
                along(e, f)
            };
            Some(div(above, below))
        };
        ways.into_iter().map(one).collect()
    }
}

/// The same numbers times one so that all are whole.
fn whole_numbers<const N: usize>(all: [Rat; N]) -> Option<[i128; N]> {
    let mut below = 1i128;
    for r in all {
        below = below.checked_mul(r.1 / gcd(below, r.1))?;
    }
    let mut out = [0; N];
    for (o, r) in out.iter_mut().zip(all) {
        *o = r.0.checked_mul(below / r.1)?;
    }
    Some(out)
}

fn reduced<const N: usize>(mut all: [Lin; N]) -> [Lin; N] {
    let g = all.iter().fold(0, |g, l| gcd(gcd(g, l.0), l.1)).max(1);
    all.iter_mut().for_each(|l| *l = Lin(l.0 / g, l.1 / g));
    all
}

fn has_rational_root(a: Rat, b: Rat, c: Rat) -> Option<bool> {
    // `y = t/l` makes all numbers whole; then `t` divides the last one.
    let l = whole_numbers([a, b, c, (1, 1)])?[3];
    let k = [mul(a, (l, 1))?, mul(b, (l * l, 1))?, mul(c, (l.checked_pow(3)?, 1))?];
    let [a, b, c] = k.map(|r| r.0);
    if c == 0 {
        return Some(true);
    }
    let zero = |t: i128| -> Option<bool> {
        let v = t.checked_add(a)?.checked_mul(t)?.checked_add(b)?.checked_mul(t)?;
        Some(v.checked_add(c)? == 0)
    };
    let mut d = 1;
    while d <= c.checked_abs()? / d {
        if d > 1_000_000 {
            return None;
        }
        if c % d == 0 {
            for t in [d, -d, c / d, -c / d] {
                if zero(t)? {
                    return Some(true);
                }
            }
        }
        d += 1;
    }
    Some(false)
}

/// `(±k·√m + b)/d`
fn with_root(less: bool, k: i128, m: i128, b: i128) -> Expr {
    let root = (less, product([whole(k), sqrt(whole(m))]));
    if b == 0 {
        return if less { plain::negated(root.1) } else { root.1 };
    }
    along(root, part(b, []))
}

/// `y² + p·y + q = 0` with `y = κ·x² + h`.
fn squares(p: Rat, q: Rat, kappa: Rat, h: Rat) -> Option<Vec<Row>> {
    if kappa.1 != 1 || kappa.0 < 1 || p.1 != 1 || q.1 != 1 || h.1 != 1 {
        return None;
    }
    let (p, q, kappa, h) = (p.0, q.0, kappa.0, h.0);
    let inside = p.checked_mul(p)?.checked_sub(q.checked_mul(4)?)?;
    if inside <= 0 {
        return None;
    }
    let (k, m) = taken_out(inside, 2);
    let mut rows = vec![];
    if m == 1 {
        if kappa != 1 {
            return None;
        }
        // Whole numbers: what is a square itself comes last, with the plus first.
        let mut all = vec![];
        for y in [(k - p) / 2, (-k - p) / 2] {
            let (a, r) = taken_out((y - h).checked_abs()?, 2);
            if y == h {
                return None;
            }
            all.push((y > h && r == 1, y, a, r));
        }
        all.sort_by_key(|x| x.0);
        for (square, y, a, r) in all {
            let x = if y > h {
                product([whole(a), if r == 1 { whole(1) } else { sqrt(whole(r)) }])
            } else if r == 1 {
                Expr::real(format!("{a}i"))
            } else {
                product([whole(a), product([sqrt(whole(r)), Expr::real("1i")])])
            };
            let less = plain::negated(x.clone());
            let both = if square { [x, less] } else { [less, x] };
            rows.extend(both.map(|x| vec![x, whole(y)]));
        }
        return Some(rows);
    }
    // `y = (±k·√m − p)/2`
    let (k, b, d) = if k % 2 == 0 && p % 2 == 0 { (k / 2, -p / 2, 1) } else { (k, -p, 2) };
    let below = d * kappa;
    let rest = b - h * d;
    if taken_out(below, 2).0 != 1 || below == 1 && rest == 0 && k != 1 || kappa > 1 && rest != 0 {
        return None;
    }
    for less in if p == 0 { [true, false] } else { [false, true] } {
        let y = div(with_root(less, k, m, b), whole(d));
        let x = if below == 1 && rest == 0 && !less {
            power(whole(m), 1, 4)
        } else {
            let front = if below == 1 { whole(1) } else { sqrt(whole(below)) };
            product([front, sqrt(with_root(less, k, m, rest))])
        };
        for x in [plain::negated(x.clone()), x] {
            rows.push(vec![div(x, whole(below)), y.clone()]);
        }
    }
    Some(rows)
}

/// `y = k·x + h` with `x³ = c`.
fn beside_a_cube(c: Rat, k: Rat, h: Rat) -> Option<Vec<Row>> {
    if k.1 != 1 || h.1 != 1 || h.0 == 0 || k.0 == 0 {
        return None;
    }
    let (k, h) = (k.0, h.0);
    let ((a, r), (b, q)) = (taken_out(c.0.checked_abs()?, 3), taken_out(c.1, 3));
    if r == 1 && q == 1 {
        return None;
    }
    let ways = [Lin(-1, -1), Lin(1, -1)];
    if q != 1 || b != 1 {
        if (k, a, b) != (1, 1, 1) || c.0 < 0 || h < 0 || taken_out(q, 2).0 != 1 {
            return None;
        }
        let (r1, q1) = (third(r, 1), third(q, 1));
        let mut rows = vec![];
        for way in ways {
            let below = || product([whole(2), q1.clone()]);
            let (_, e) = way.show(None, true, false);
            let x = product([e, r1.clone()]);
            let (less, e) = way.show(None, true, true);
            let e = product([e, r1.clone()]);
            let above = along(part(2 * h, [q1.clone()]), (less, e));
            rows.push(vec![div(x, below()), div(above, below())]);
        }
        let real = plus(product([whole(h), q1.clone()]), r1.clone());
        rows.push(vec![div(product([r1, third(q, 2)]), whole(q)), div(real, q1)]);
        return Some(rows);
    }
    // With a minus before `x` everything has `(−c)^(1/3)` in it.
    let less = k < 0;
    if (k, c) == (-1, (3, 1)) {
        // `√3·i·(−3)^(1/3)` is one power.
        let of = |n| power(paren(whole(-3)), n, 6);
        let side = |minus: bool| {
            let x = along((minus, of(5)), (false, of(2)));
            let y = along((!minus, of(5)), two((true, of(2)), part(2 * h, [])));
            vec![div(x, whole(2)), div(y, whole(2))]
        };
        let real = vec![plain::negated(of(2)), along((false, of(2)), part(h, []))];
        return Some(vec![side(false), side(true), real]);
    }
    if less && (c.0 < 0 || r % 3 == 0) {
        return None;
    }
    let root = if less != (c.0 < 0) { power(paren(whole(-r)), 1, 3) } else { third(r, 1) };
    let formula = |l: Lin, h: i128, below: i128| -> Expr {
        let g = gcd(gcd(l.0, l.1), gcd(h, below)).max(1);
        let (minus, e) = Lin(l.0 / g, l.1 / g).show(None, true, false);
        let front = (minus, product([e, root.clone()]));
        let above = if h == 0 {
            if minus { plain::negated(front.1) } else { front.1 }
        } else {
            along(front, part(h / g, []))
        };
        div(above, whole(below / g))
    };
    let side = if less { -a } else { a };
    let size = k.checked_abs()?.checked_mul(a)?;
    let mut rows = vec![];
    for way in ways {
        let by = |n: i128| way.times(Lin(0, n));
        rows.push(vec![formula(by(side)?, 0, 2), formula(by(size)?, 2 * h, 2)]);
    }
    rows.push(vec![formula(Lin(0, side), 0, 1), formula(Lin(0, size), h, 1)]);
    Some(rows)
}

/// `y = x + h` with `x⁴ = c`: `(±√(2·√c·i) ± √(−2·√c·i))/2`.
fn beside_a_fourth_power(c: Rat, k: Rat, h: Rat) -> Option<Vec<Row>> {
    if k != (1, 1) || h.1 != 1 || h.0 <= 0 || c.1 != 1 || c.0 <= 0 {
        return None;
    }
    let (f, m) = taken_out(c.0, 2);
    if m == 1 {
        return None;
    }
    let inner = product([whole(2 * f), product([sqrt(whole(m)), Expr::real("1i")])]);
    let (a, b) = (sqrt(inner.clone()), sqrt(plain::negated(inner)));
    let rows =
        [(false, true), (false, false), (true, true), (true, false)].map(|(first, second)| {
            let x = along((first, a.clone()), (second, b.clone()));
            let y = along((first, a.clone()), two((second, b.clone()), (false, whole(2 * h.0))));
            vec![div(x, whole(2)), div(y, whole(2))]
        });
    Some(rows.into())
}

/// `x = k·y^m` with `y^n = c`, `n` 4 or 5 and `m` more than 1.
pub(crate) fn of_a_power(n: i32, c: Rat, k: Rat, m: i32) -> Option<Vec<[Expr; 2]>> {
    // `y^m` with `m` below `n`.
    let mut k = k;
    for _ in 0..m.div_euclid(n).abs() {
        k = if m > 0 { mul(k, c)? } else { over(k, c)? };
    }
    let m = i128::from(m.rem_euclid(n));
    if c.1 != 1 || c.0 <= 1 || k.0 <= 0 || m < 2 {
        return None;
    }
    let c = c.0;
    let i = || Expr::real("1i");
    let signed = |(less, e): Part| if less { plain::negated(e) } else { e };
    if n == 4 && m == 3 {
        let (f, rest) = taken_out(c, 2);
        if taken_out(c, 4).0 != 1 && rest != 1 {
            return None;
        }
        let (x, y): (Vec<Expr>, Vec<Expr>) = if rest == 1 {
            // `y⁴ = 64` is `y² = 8` and `y² = −8`.
            let (a, r) = taken_out(f, 2);
            if r == 1 {
                return None;
            }
            let by = rat(k.0.checked_mul(f)?.checked_mul(a)?, k.1)?;
            let of = |a: i128, below: i128, with_i: bool| {
                let root = sqrt(whole(r));
                let root = if with_i { product([root, i()]) } else { root };
                (product([whole(a), root]), below)
            };
            let all = |a: i128, below: i128, turned: bool| -> Vec<Expr> {
                [(false, false), (true, false), (turned, true), (!turned, true)]
                    .map(|(less, with_i)| {
                        let (e, below) = of(a, below, with_i);
                        div(signed((less, e)), whole(below))
                    })
                    .into()
            };
            (all(by.0, by.1, true), all(a, 1, false))
        } else {
            let all = |k: Rat, m: i128, turned: bool| -> Vec<Expr> {
                [(false, false), (turned, true), (true, false), (!turned, true)]
                    .map(|(less, with_i)| {
                        let mut items = vec![whole(k.0), power(whole(c), m, 4)];
                        items.extend(with_i.then(i));
                        div(signed((less, product(items))), whole(k.1))
                    })
                    .into()
            };
            (all(k, 3, true), all((1, 1), 1, false))
        };
        return Some(x.into_iter().zip(y).map(|(x, y)| [x, y]).collect());
    }
    if n != 5 || taken_out(c, 5).0 != 1 {
        return None;
    }
    let root = |m: i128| power(whole(c), m, 5);
    let of = |k: i128, binomial: i128| product([whole(k * binomial), root(m)]);
    let mut out = vec![[div(of(k.0, 1), whole(k.1)), root(1)]];
    for j in 1..5 {
        let angle = div(product([whole(2 * j), Expr::id("π")]), whole(5));
        let f = |name: &str| Expr::call(crate::output::function(name), [angle.clone()]);
        // `(i·sin + cos)^m`, the highest power of the sine first.
        let mut binomial = 1;
        let mut x: Option<Expr> = None;
        for s in (0..=m).rev() {
            let mut items = vec![of(k.0, binomial)];
            items.extend((s % 2 == 1).then(i));
            items.extend((s < m).then(|| power(f("cos"), m - s, 1)));
            items.extend((s > 0).then(|| power(f("sin"), s, 1)));
            let term = (s % 4 > 1, product(items));
            x = Some(match x {
                None => signed(term),
                Some(x) => along((false, x), term),
            });
            binomial = binomial * s / (m - s + 1);
        }
        let y = plus(product([root(1), i(), f("sin")]), product([root(1), f("cos")]));
        out.push([div(x?, whole(k.1)), y]);
    }
    Some(out)
}

/// The rows for two equations with two unknowns, if they are of a kind that is recorded.
pub(crate) fn solve(eqs: &[Expr], vars: &[Ident]) -> Option<Vec<Row>> {
    if let Some(rows) = in_this_order(eqs, vars) {
        return Some(rows);
    }
    // `x = y²`: the same from the other end, but not for whole numbers.
    let [x, y] = vars else { return None };
    let mut rows = squares_of(eqs, &[y.clone(), x.clone()])?;
    if rows.iter().any(|r| matches!(r[1], Expr::Real(_))) {
        return None;
    }
    rows.reverse();
    rows.iter_mut().for_each(|r| r.reverse());
    Some(rows)
}

fn in_this_order(eqs: &[Expr], vars: &[Ident]) -> Option<Vec<Row>> {
    let ([_, _], [_, _]) = (eqs, vars) else { return None };
    let all = [polynomial(&eqs[0], vars)?, polynomial(&eqs[1], vars)?];
    let zip = |x: Vec<Expr>, y: Vec<Expr>| x.into_iter().zip(y).map(|(x, y)| vec![x, y]).collect();
    for (one, other) in [(&all[0], &all[1]), (&all[1], &all[0])] {
        let get = |i: i32, j: i32| one.get(&(i, j)).copied().unwrap_or((0, 1));
        let only = |keys: &[(i32, i32)]| one.keys().all(|k| keys.contains(k));
        let negative = |r: Rat| (-r.0, r.1);
        if only(&[(1, 0), (0, 1), (0, 0)]) && get(1, 0).0 != 0 && get(0, 1).0 != 0 {
            // A line: `y = k·x + h` beside a power of `x`, else `x = α·y + β`.
            let (k, h) =
                (over(negative(get(1, 0)), get(0, 1))?, over(negative(get(0, 0)), get(0, 1))?);
            if let ([((0, 0), c), ((n, 0), a)], true) =
                (other.iter().map(|(k, r)| (*k, *r)).collect::<Vec<_>>().as_slice(), h.0 != 0)
            {
                let c = over(negative(*c), *a)?;
                return match n {
                    2 => {
                        let (a, r) = taken_out(c.0.checked_abs()?, 2);
                        if (k, c.1, a, h.1) != ((1, 1), 1, 1, 1) || c.0 < 2 || r == 1 {
                            return None;
                        }
                        let row = |less| vec![with_root(less, 1, r, 0), with_root(less, 1, r, h.0)];
                        Some(vec![row(true), row(false)])
                    }
                    3 => beside_a_cube(c, k, h),
                    4 => beside_a_fourth_power(c, k, h),
                    _ => None,
                };
            }
            let alpha = over(negative(get(0, 1)), get(1, 0))?;
            let beta = over(negative(get(0, 0)), get(1, 0))?;
            let [c, b, a, _] = put_in(other, &[beta, alpha], false)?.try_into().ok()?;
            let cubic = Cubic::new(a, b, c)?;
            return Some(zip(cubic.linear(alpha, beta)?, cubic.linear((1, 1), (0, 1))?));
        }
        if only(&[(0, 1), (0, 0)]) && get(0, 1).0 != 0 && other.keys().any(|k| k.0 > 0 && k.1 == 0)
        {
            // `y = 1` beside `y = x³ + x`; without `y` in the other one each is solved by itself.
            if other.keys().all(|k| k.1 == 0) {
                return None;
            }
            let r = over(negative(get(0, 0)), get(0, 1))?;
            let turned: Poly = other.iter().map(|((i, j), r)| ((*j, *i), *r)).collect();
            let [c, b, a, _] = put_in(&turned, &[r], false)?.try_into().ok()?;
            let mut x = Cubic::new(a, b, c)?.linear((1, 1), (0, 1))?;
            x.reverse();
            let y = div(whole(r.0), whole(r.1));
            return Some(x.into_iter().map(|x| vec![x, y.clone()]).collect());
        }
        if only(&[(1, 1), (0, 0)]) && one.len() == 2 {
            // `x·y = c`
            let c = over(negative(get(0, 0)), get(1, 1))?;
            let [d, b, a, _] = put_in(other, &[c], true)?.try_into().ok()?;
            let cubic = Cubic::new(a, b, d)?;
            // `1/y = −(y² + a·y + b)/d`
            let by = over(negative(c), d)?;
            let x = cubic.quadratic(by, mul(by, a)?, mul(by, b)?)?;
            return Some(zip(x, cubic.linear((1, 1), (0, 1))?));
        }
    }
    squares_of(eqs, vars)
}

/// `y = κ·x² + h` beside an equation with squares of `x` alone.
fn squares_of(eqs: &[Expr], vars: &[Ident]) -> Option<Vec<Row>> {
    let all = [polynomial(eqs.first()?, vars)?, polynomial(eqs.get(1)?, vars)?];
    let negative = |r: Rat| (-r.0, r.1);
    for (one, other) in [(&all[0], &all[1]), (&all[1], &all[0])] {
        let get = |i: i32, j: i32| one.get(&(i, j)).copied().unwrap_or((0, 1));
        let only = |keys: &[(i32, i32)]| one.keys().all(|k| keys.contains(k));
        if only(&[(2, 0), (0, 1), (0, 0)]) && get(2, 0).0 != 0 && get(0, 1).0 != 0 {
            // `y = κ·x² + h`, and only squares of `x` in the other one.
            if other.keys().any(|k| k.0 % 2 != 0) {
                continue;
            }
            let kappa = over(negative(get(2, 0)), get(0, 1))?;
            let h = over(negative(get(0, 0)), get(0, 1))?;
            let halved: Poly = other.iter().map(|((i, j), r)| ((i / 2, *j), *r)).collect();
            let square = [over(negative(h), kappa)?, over((1, 1), kappa)?];
            let rest = put_in(&halved, &square, false)?;
            let [q, p, _] = rest.as_slice() else { continue };
            return squares(*p, *q, kappa, h);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roots::number;

    /// Every solution put into both equations, over many numbers.
    #[test]
    fn solutions_fit() {
        let (x, y) = (Expr::id("x"), Expr::id("y"));
        let vars: Vec<Ident> = [&x, &y]
            .map(|e| match e {
                Expr::Id { name, .. } => name.clone(),
                _ => unreachable!(),
            })
            .into();
        let term = |k: i128, i: i128, j: i128| {
            let mut items = vec![whole(k)];
            items.extend((i > 0).then(|| power(x.clone(), i, 1)));
            items.extend((j > 0).then(|| power(y.clone(), j, 1)));
            items.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b])).unwrap()
        };
        let equation = |terms: &[(i128, i128, i128)], r: i128| {
            let left = terms.iter().map(|t| term(t.0, t.1, t.2));
            let left = left.reduce(|a, b| Expr::apply(Op::Plus, [a, b])).unwrap();
            Expr::apply(Op::Equal, [left, whole(r)])
        };
        let mut found = [0; 7];
        for a in -5..=5 {
            for b in -5..=5 {
                for k in [-3, -2, -1, 1, 2, 3] {
                    let line = equation(&[(k, 1, 0), (1, 0, 1)], b);
                    let systems = [
                        [equation(&[(1, 3, 0), (1, 0, 1)], a), line.clone()],
                        [equation(&[(1, 3, 0)], a), line.clone()],
                        [equation(&[(k, 2, 0), (1, 0, 1)], a), equation(&[(1, 1, 1)], b)],
                        [
                            equation(&[(k, 1, 0), (1, 0, 1), (1, 2, 0)], a),
                            equation(&[(1, 1, 1)], b),
                        ],
                        [
                            equation(&[(1, 2, 0), (1, 0, 2)], a),
                            equation(&[(k, 2, 0), (1, 0, 1)], b),
                        ],
                        [equation(&[(1, 4, 0)], a), line],
                        [
                            equation(&[(1, 3, 0), (k, 1, 0), (1, 0, 1)], a),
                            equation(&[(1, 0, 1)], b),
                        ],
                    ];
                    for (n, eqs) in systems.iter().enumerate() {
                        let Some(rows) = solve(eqs, &vars) else { continue };
                        found[n] += 1;
                        for row in rows {
                            let put = [
                                (x.clone(), paren(row[0].clone())),
                                (y.clone(), paren(row[1].clone())),
                            ];
                            for e in eqs {
                                let Expr::Apply { args, .. } = e else { unreachable!() };
                                let side = |e: &Expr| number(&crate::simplest::put_in(e, &put));
                                let (Some(l), Some(r)) = (side(&args[0]), side(&args[1])) else {
                                    panic!(
                                        "{n} {a} {b} {k}: {:?}",
                                        row.iter().map(number).collect::<Vec<_>>()
                                    )
                                };
                                let off = (l.re - r.re).abs() + (l.im - r.im).abs();
                                assert!(off < 1e-6, "{n} {a} {b} {k}: {l:?} {r:?}");
                            }
                        }
                    }
                }
            }
        }
        assert!(found.iter().all(|n| *n > 5), "{found:?}");
    }
}
