//! Roots as decimals, the complex ones too, and the order Mathcad lists solutions in (recorded:
//! recordings, solve.txt).

use crate::{Fricas, Names, input, output, plain};
use hypatia_eval::{Cx, Value};
use hypatia_model::{Content, Expr, Frame, Math, MathResult, Op, Region, Worksheet};

/// Digits kept while working.
const EXACT: usize = 30;

/// A root with its parts as text.
#[derive(Debug, Clone)]
struct Root {
    re: f64,
    im: f64,
    text: (String, String),
}

/// `e` as an ordinary number, if it is one.
pub(crate) fn number(e: &Expr) -> Option<Cx> {
    let expr = Expr::Eval { expr: Box::new(e.clone()), unit: None };
    let content =
        Content::Math(Math { expr, result: MathResult::default(), format: None, kept: None });
    let mut ws = Worksheet::default();
    ws.regions.push(Region { id: 0, frame: Frame::default(), content });
    match hypatia_eval::evaluate(&ws).ok()?.pop()?.value.ok()?? {
        Value::Real(re) => Some(Cx { re, im: 0.0 }),
        Value::Complex(c) => Some(c),
        _ => None,
    }
}

/// `e` as a real number.
pub(crate) fn real(e: &Expr) -> Option<f64> {
    number(e).filter(|c| c.im.abs() <= 1e-12 * c.re.abs().max(1.0)).map(|c| c.re)
}

impl Root {
    fn shown(&self, digits: usize) -> Expr {
        let part = |s: &str| output::rounded(&output::decimal(s), digits);
        let re = Expr::Real(part(&self.text.0));
        if self.im == 0.0 {
            return re;
        }
        let im = Expr::Real(format!("{}i", part(self.text.1.trim_start_matches('-'))));
        if self.re == 0.0 {
            return if self.im < 0.0 { Expr::apply(Op::Neg, [im]) } else { im };
        }
        Expr::apply(if self.im < 0.0 { Op::Minus } else { Op::Plus }, [re, im])
    }
}

/// Roots with a `√` in them, of an equation with decimals: those of each factor `x² − c` together, the
/// largest `c` first, real ones upwards, of a pair with `i` the positive one first. Two roots of any
/// factor go upwards. The rest stays as it is.
pub(crate) fn by_factors(all: Vec<Expr>) -> Vec<Expr> {
    let Some(values) = all.iter().map(number).collect::<Option<Vec<Cx>>>() else { return all };
    if let [a, b] = values[..]
        && a.im == 0.0
        && b.im == 0.0
    {
        return if a.re > b.re { all.into_iter().rev().collect() } else { all };
    }
    let small_fraction = |x: f64| (1..=1000).any(|d| (x * f64::from(d)).fract().abs() < 1e-10);
    let near = |x: f64| small_fraction(x) || small_fraction(x + 1e-13);
    // `c` of the factor each one belongs to
    let square = |z: &Cx| match (z.re, z.im) {
        (re, im) if im.abs() < 1e-12 => Some(re * re),
        (re, im) if re.abs() < 1e-12 => Some(-im * im),
        _ => None,
    };
    let Some(squares) = values.iter().map(square).collect::<Option<Vec<f64>>>() else {
        return all;
    };
    if !squares.iter().all(|c| near(c.abs())) {
        return all;
    }
    let mut order: Vec<usize> = (0..all.len()).collect();
    order.sort_by(|i, j| {
        let (a, b) = (&values[*i], &values[*j]);
        let same = (squares[*i] - squares[*j]).abs() < 1e-10;
        if same {
            (a.re, b.im).partial_cmp(&(b.re, a.im)).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            squares[*j].total_cmp(&squares[*i])
        }
    });
    order.into_iter().map(|i| all[i].clone()).collect()
}

/// The roots of one factor of degree `n` as Mathcad lists them.
fn in_mathcads_order(n: usize, mut all: Vec<Root>) -> Vec<Root> {
    // Upwards by the real part, a pair with the minus first.
    if n > 4 {
        all.sort_by(|a, b| {
            let same = (a.re - b.re).abs() < 1e-12;
            if same { a.im.total_cmp(&b.im) } else { a.re.total_cmp(&b.re) }
        });
        return all;
    }
    let (mut real, mut other): (Vec<Root>, Vec<Root>) = all.into_iter().partition(|r| r.im == 0.0);
    real.sort_by(|a, b| b.re.total_cmp(&a.re));
    other.sort_by(|a, b| {
        let same = (a.re - b.re).abs() < 1e-12;
        if same { b.im.total_cmp(&a.im) } else { b.re.total_cmp(&a.re) }
    });
    // Three real roots of a cubic: the largest, the smallest, the one between.
    if n == 3 && real.len() == 3 {
        real.swap(1, 2);
    }
    // `±a, ±b`
    if n == 4 && real.len() == 4 && (real[0].re + real[3].re).abs() < 1e-12 {
        real.swap(1, 3);
        real.swap(2, 3);
    }
    // `(x + 1)⁴ = 1.5`: around −1, the smaller real one last.
    if let ([a, b], [c, _]) = (real.as_slice(), other.as_slice())
        && n == 4
        && c.re != 0.0
        && ((a.re + b.re) / 2.0 - c.re).abs() < 1e-12
    {
        other.extend(real.pop());
    }
    real.extend(other);
    real
}

impl Fricas {
    /// A complex number as `−0.5 + 0.866i`.
    pub(crate) fn complex_decimal(
        &mut self,
        text: &str,
        digits: u32,
    ) -> Result<Option<Expr>, String> {
        let got = self.raw(&format!(
            "(digits({0}); z := complexNumeric({text}, {0}); output(concat([\
             convert(real z)@String, \",\", convert(imag z)@String])))",
            digits as usize + 10
        ))?;
        let Some((re, im)) = got.trim_matches('"').split_once(',') else { return Ok(None) };
        let value = |s: &str| output::decimal(s).parse::<f64>().ok();
        let (Some(x), Some(y)) = (value(re), value(im)) else { return Ok(None) };
        // What is left of a part that cancels out.
        let least = 1e-20_f64.max(10f64.powi(-(digits as i32) - 4)) * x.hypot(y);
        let tidy = |v: f64| if v.abs() <= least { 0.0 } else { v };
        let root = Root { re: tidy(x), im: tidy(y), text: (re.to_owned(), im.to_owned()) };
        Ok(Some(root.shown(digits as usize)))
    }

    /// All roots of a polynomial in the one unknown `v` as decimals; `None` if it is none, or if no
    /// factor has one of the `degrees`.
    pub(crate) fn all_roots(
        &mut self,
        equation: &str,
        v: &str,
        digits: usize,
        degrees: std::ops::RangeInclusive<usize>,
    ) -> Result<Option<Vec<Expr>>, String> {
        let zero = if equation.contains('=') {
            format!("(lhs({equation}) - rhs({equation}))")
        } else {
            equation.to_owned()
        };
        for line in [
            format!("PRO := numer(({zero})::Fraction(Polynomial(Integer)))"),
            "FAC := [f.factor for f in factors(factor(PRO))]".to_owned(),
        ] {
            match self.raw(&line) {
                Err(e) if e.contains("keine Antwort") => {}
                Err(e) if e.contains("Zeit") => return Err(e),
                _ => return Ok(None),
            }
        }
        let part = |p: &str| format!("convert(numeric({p}(rhs(x)), {EXACT}))@String");
        let answer = self.raw(&format!(
            "output(concat([concat([string(degree(f, '{v})), \"|\", concat([concat([{}, \",\", {}, \
             \";\"]) for x in complexSolve(f::Fraction(Polynomial(Integer)), 1/10^40)]), \"#\"]) \
             for f in FAC]))",
            part("real"),
            part("imag")
        ))?;
        let mut found = vec![];
        for f in answer.split('#').filter(|f| !f.is_empty()) {
            let Some((n, roots)) = f.split_once('|') else { return Ok(None) };
            let Ok(n) = n.trim_matches('"').parse::<usize>() else { return Ok(None) };
            let mut all = vec![];
            for r in roots.split(';').filter(|r| !r.trim_matches('"').is_empty()) {
                let Some((re, im)) = r.split_once(',') else { return Ok(None) };
                let value = |s: &str| output::decimal(s).parse::<f64>().ok();
                let (Some(x), Some(y)) = (value(re), value(im)) else { return Ok(None) };
                all.push(Root { re: x, im: y, text: (re.to_owned(), im.to_owned()) });
            }
            found.push((n, in_mathcads_order(n, all)));
        }
        if !found.iter().any(|(n, _)| degrees.contains(n)) {
            return Ok(None);
        }
        found.sort_by(|(n, a), (m, b)| {
            n.cmp(m).then_with(|| match (a.first(), b.first()) {
                (Some(a), Some(b)) => b.re.total_cmp(&a.re),
                _ => std::cmp::Ordering::Equal,
            })
        });
        Ok(Some(found.iter().flat_map(|(_, all)| all.iter().map(|r| r.shown(digits))).collect()))
    }

    /// `solve` with `float` right behind it: the roots of a cubic or more as decimals at once, not
    /// from their exact form.
    pub(crate) fn solve_and_float(
        &mut self,
        expr: &Expr,
        var: Option<&hypatia_model::Ident>,
        digits: u32,
    ) -> Result<Option<Expr>, String> {
        let mut names = Names::default();
        if input::has_template(expr) || crate::is_relation(expr) {
            return Ok(None);
        }
        let Ok(text) = names.translate(expr) else { return Ok(None) };
        if names.several() {
            return Ok(None);
        }
        let Some(var) = var.cloned().or_else(|| names.single_unknown()) else { return Ok(None) };
        let v = names.name(&var);
        // `x⁵ = 2` has an exact form.
        let two_terms = |e: &Expr| {
            let s = plain::polynomial_with(e, true);
            s.is_none_or(|s| s.len() <= 2 && s.keys().any(|f| f.values().any(|k| *k > 4)))
        };
        let short = match expr {
            Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
                two_terms(&Expr::apply(Op::Minus, [args[0].clone(), args[1].clone()]))
            }
            e => two_terms(e),
        };
        let most = if short { 4 } else { usize::MAX };
        Ok(self.all_roots(&text, &v, digits as usize, 3..=most)?.map(crate::just))
    }
}

/// The roots `p/q > 0` of factors written as `(x − p/q)`, which Mathcad lists before all others.
pub(crate) fn written_first(e: &Expr) -> Vec<plain::Rat> {
    fn go(e: &Expr, out: &mut Vec<plain::Rat>) {
        match e {
            Expr::Parens(a) => go(a, out),
            Expr::Apply { op: Op::Mult | Op::Scale, args } => {
                args.iter().for_each(|a| go(a, out));
            }
            Expr::Apply { op: Op::Pow, args } => {
                if let [a, Expr::Real(k)] = args.as_slice()
                    && let Ok(k) = k.parse::<usize>()
                    && k < 20
                {
                    let mut one = vec![];
                    go(a, &mut one);
                    (0..k).for_each(|_| out.extend(one.iter().copied()));
                }
            }
            Expr::Apply { op: Op::Minus, args } => {
                if let [Expr::Id { .. }, b] = args.as_slice()
                    && let Some(r) = plain::with_number(b)
                    && r.0 > 0
                    && r.1 != 1
                {
                    out.push(r);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    match e {
        Expr::Apply { op: Op::Equal, args } => match args.as_slice() {
            [a, b] if plain::with_number(b) == Some((0, 1)) => go(a, &mut out),
            _ => {}
        },
        e => go(e, &mut out),
    }
    out.sort_by(|a, b| (b.0 * a.1).cmp(&(a.0 * b.1)));
    out
}
