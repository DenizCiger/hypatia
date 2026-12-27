//! FriCAS's `InputForm` back to expressions.
use crate::Names;
use hypatia_model::{Expr, Ident, Label, Op, imag_literal};

pub fn is_decimal(s: &str) -> bool {
    let s = decimal(s);
    !s.is_empty() && s.parse::<f64>().is_ok_and(f64::is_finite)
}

/// `503.0806233659_477378` → `503.0806233659477378`; `0.12345E-10` → `1.2345e-11`.
pub fn decimal(s: &str) -> String {
    let s: String = s.chars().filter(|c| *c != '_' && !c.is_whitespace()).collect();
    match s.split_once('E') {
        Some((m, e)) => format!("{m}e{e}"),
        None => s,
    }
}

/// `s` with `n` significant digits, without zeros at the end.
pub fn rounded(s: &str, n: usize) -> String {
    let (number, exp) = s.split_once('e').map_or((s, None), |(m, e)| (m, Some(e)));
    let (sign, number) = number.strip_prefix('-').map_or(("", number), |m| ("-", m));
    let point = number.find('.').unwrap_or(number.len());
    let mut digits: Vec<u8> = number.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    let mut whole = point;
    let first = digits.iter().position(|d| *d != 0).unwrap_or(digits.len());
    let end = first + n;
    if digits.len() > end {
        let up = digits[end] >= 5;
        digits.truncate(end.max(whole));
        digits.iter_mut().skip(end).for_each(|d| *d = 0);
        let mut i = end;
        // 9s become 0 up to the first digit that can take the one carried over.
        while up && i > 0 && digits[i - 1] == 9 {
            i -= 1;
            digits[i] = 0;
        }
        if up && i > 0 {
            digits[i - 1] += 1;
        } else if up {
            digits.insert(0, 1);
            whole += 1;
        }
    }
    let text = |d: &[u8]| d.iter().map(|d| char::from(b'0' + d)).collect::<String>();
    let behind = text(&digits[whole.min(digits.len())..]);
    let behind = behind.trim_end_matches('0');
    let mut out = format!("{sign}{}", text(&digits[..whole.min(digits.len())]));
    if !behind.is_empty() {
        out.push('.');
        out.push_str(behind);
    } else if number.contains('.') && number.ends_with('0') {
        out.push_str(".0");
    }
    if let Some(e) = exp {
        out.push('e');
        out.push_str(e);
    }
    out
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
    names: &'a Names,
}

pub fn parse(s: &str, names: &Names) -> Result<Expr, String> {
    let mut p = Parser { s: s.as_bytes(), at: 0, names };
    let e = p.sum()?;
    if p.at != p.s.len() {
        return Err(complaint(s));
    }
    Ok(tidy(e))
}

/// FriCAS printed something that is not an answer: usually an error message.
fn complaint(s: &str) -> String {
    let short: String = s.chars().take(160).collect();
    format!("FriCAS: {short}")
}

/// The name of a built-in function.
pub fn function(n: &str) -> Expr {
    Expr::Id { name: Ident::new(n), label: Some(Label::Function), contextual: false }
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn fail<T>(&self) -> Result<T, String> {
        Err(complaint(&String::from_utf8_lossy(self.s)))
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut e = self.product()?;
        loop {
            if self.eat(b'+') {
                e = plus(e, self.product()?);
            } else if self.eat(b'-') {
                e = Expr::apply(Op::Minus, [e, self.product()?]);
            } else {
                return Ok(e);
            }
        }
    }

    fn product(&mut self) -> Result<Expr, String> {
        let mut e = self.power()?;
        loop {
            if self.eat(b'*') {
                e = times(e, self.power()?);
            } else if self.eat(b'/') {
                e = Expr::apply(Op::Div, [e, self.power()?]);
            } else {
                return Ok(e);
            }
        }
    }

    fn power(&mut self) -> Result<Expr, String> {
        let base = self.unary()?;
        if !self.eat(b'^') {
            return Ok(base);
        }
        let exp = self.power()?;
        let half = Expr::apply(Op::Div, [Expr::real("1"), Expr::real("2")]);
        Ok(if exp == half {
            Expr::apply(Op::Sqrt, [base])
        } else {
            Expr::apply(Op::Pow, [base, exp])
        })
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat(b'-') {
            return Ok(Expr::apply(Op::Neg, [self.unary()?]));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(b'(') => {
                self.at += 1;
                let e = self.sum()?;
                if !self.eat(b')') {
                    return self.fail();
                }
                Ok(e)
            }
            Some(b'[') => {
                self.at += 1;
                let items = if self.eat(b']') { vec![] } else { self.list(b']')? };
                Ok(Expr::Sequence(items))
            }
            Some(c) if c.is_ascii_digit() => {
                let start = self.at;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == b'.') {
                    self.at += 1;
                }
                let n = String::from_utf8_lossy(&self.s[start..self.at]).into_owned();
                Ok(Expr::Real(n))
            }
            Some(c) if c.is_ascii_alphabetic() || c == b'%' => {
                let start = self.at;
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'%' || c == b'_')
                {
                    self.at += 1;
                }
                let name = String::from_utf8_lossy(&self.s[start..self.at]).into_owned();
                if self.eat(b'(') {
                    let args = if self.eat(b')') { vec![] } else { self.list(b')')? };
                    return self.call(&name, args);
                }
                self.name(&name)
            }
            _ => self.fail(),
        }
    }

    fn list(&mut self, close: u8) -> Result<Vec<Expr>, String> {
        let mut items = vec![self.sum()?];
        while self.eat(b',') {
            items.push(self.sum()?);
        }
        if !self.eat(close) {
            return self.fail();
        }
        Ok(items)
    }

    fn name(&self, name: &str) -> Result<Expr, String> {
        Ok(match name {
            "%pi" => Expr::id("π"),
            "%e" => Expr::id("e"),
            "%i" => Expr::real("1i"),
            n => match self.names.ident_of(n) {
                Some(id) => Expr::Id { name: id, label: None, contextual: false },
                None => return Err(format!("Unbekannter Name von FriCAS: {n}")),
            },
        })
    }

    fn call(&self, name: &str, mut args: Vec<Expr>) -> Result<Expr, String> {
        let func = function;
        Ok(match (name, args.len()) {
            ("equation", 2) => Expr::apply(Op::Equal, args),
            ("pi", 0) => Expr::id("π"),
            ("sqrt", 1) => Expr::apply(Op::Sqrt, args),
            ("log", 1) => Expr::call(func("ln"), args),
            ("lambertW", 1) => Expr::call(func("LambertW"), args),
            ("float", 3) => float(&args)?,
            ("complex", 2) => {
                let (im, re) = (args.remove(1), args.remove(0));
                let zero = Expr::real("0");
                if im == zero {
                    return Ok(re);
                }
                let (minus, im) = match im {
                    Expr::Apply { op: Op::Neg, mut args } if args.len() == 1 => {
                        (true, args.remove(0))
                    }
                    im => (false, im),
                };
                let i = Expr::apply(Op::Mult, [im, Expr::real("1i")]);
                match (re == zero, minus) {
                    (true, false) => i,
                    (true, true) => Expr::apply(Op::Neg, [i]),
                    (false, true) => Expr::apply(Op::Minus, [re, i]),
                    (false, false) => Expr::apply(Op::Plus, [re, i]),
                }
            }
            ("exp", 1) if args[0] == Expr::real("1") => Expr::id("e"),
            ("exp", 1) => Expr::apply(Op::Pow, [Expr::id("e"), args.remove(0)]),
            (
                "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh"
                | "asinh" | "acosh" | "abs",
                1,
            ) => Expr::call(func(name), args),
            ("factorial", 1) => Expr::apply(Op::Factorial, args),
            (other, _) => {
                return Err(format!("Antwort von FriCAS mit {other}(…): unbekannt."));
            }
        })
    }
}

/// A positive imaginary literal like `2i`.
fn imaginary(e: &Expr) -> bool {
    matches!(e, Expr::Real(s) if imag_literal(s).is_some())
}

fn plain_real(e: &Expr) -> bool {
    matches!(e, Expr::Real(s) if imag_literal(s).is_none())
}

/// FriCAS writes `i` as `(-1)^(1/2)`: bring complex numbers into the form Mathcad shows them in
/// (recordings, set 5): `2i`, `√3 · 1i`, `1 + 2i`, `−2i − 1`.
fn tidy(e: Expr) -> Expr {
    let t = |a: Vec<Expr>| a.into_iter().map(tidy).collect::<Vec<_>>();
    match e {
        Expr::Sequence(items) => Expr::Sequence(t(items)),
        Expr::Parens(a) => Expr::Parens(Box::new(tidy(*a))),
        // `abs(x)` is `|x|`.
        Expr::Call { func, args }
            if args.len() == 1
                && matches!(func.as_ref(), Expr::Id { name, .. } if name.base == "abs") =>
        {
            Expr::apply(Op::Abs, t(args))
        }
        Expr::Call { func, args } => Expr::Call { func, args: t(args) },
        Expr::Apply { op: Op::Sqrt, args } => match args.as_slice() {
            [Expr::Apply { op: Op::Neg, args: inner }] => match inner.as_slice() {
                [Expr::Real(n)] if n.chars().all(|c| c.is_ascii_digit()) => imaginary_root(n),
                _ => Expr::apply(Op::Sqrt, t(args)),
            },
            _ => Expr::apply(Op::Sqrt, t(args)),
        },
        Expr::Apply { op, args } => {
            let mut a = t(args);
            let one = |e: &Expr| *e == Expr::real("1");
            match (op, a.as_mut_slice()) {
                // From `complex(1,0)*x` and `…/complex(1,0)`.
                (Op::Mult, [x, _]) if one(x) => a.remove(1),
                (Op::Div, [_, y]) if one(y) => a.remove(0),
                (Op::Plus, [_, Expr::Apply { op: Op::Neg, args }]) if matches!(args.as_slice(), [i] if imaginary(i)) =>
                {
                    let i = args.remove(0);
                    Expr::apply(Op::Minus, [a.remove(0), i])
                }
                // A complex number added to something has brackets.
                (Op::Plus, [_, Expr::Apply { op: Op::Plus | Op::Minus, args }]) if matches!(args.as_slice(), [r, i] if plain_real(r) && imaginary(i)) =>
                {
                    let z = Expr::Parens(Box::new(a.remove(1)));
                    Expr::apply(Op::Plus, [a.remove(0), z])
                }
                (Op::Mult, [x, y]) if imaginary(x) && !imaginary(y) => {
                    std::mem::swap(x, y);
                    tidy_product(op, a)
                }
                (Op::Mult, _) => tidy_product(op, a),
                // Mathcad writes the brackets: `−(√3·1i)`.
                (Op::Neg, [Expr::Apply { op: Op::Mult, .. }]) => {
                    Expr::apply(Op::Neg, [Expr::Parens(Box::new(a.remove(0)))])
                }
                // `2i − 1` is written `−1 + 2i`, as Mathcad has it.
                (Op::Plus, [x, y])
                    if imaginary(x) && plain_real(y) && *x != Expr::real("1i")
                        || plain_real(x) && *y == Expr::real("1i") =>
                {
                    std::mem::swap(x, y);
                    Expr::apply(op, a)
                }
                (Op::Minus, [x, y]) if imaginary(x) && plain_real(y) => {
                    let (im, re) = (a.remove(0), a.remove(0));
                    Expr::apply(Op::Plus, [Expr::apply(Op::Neg, [re]), im])
                }
                _ => Expr::apply(op, a),
            }
        }
        other => other,
    }
}

/// Where a solution goes in the list: real ones first, then those with a positive imaginary part
/// before the conjugates (Mathcad: `[-1 + 2i; -2i - 1]`, `[1; (√3·1i - 1)/2; …]`).
pub fn solution_order(e: &Expr) -> u8 {
    match imag_sign(e) {
        0 => 0,
        1.. => 1,
        _ => 2,
    }
}

/// Whether a real solution has a minus before its root: `(√33 + 5)/2` comes before `(−√33 + 5)/2`.
pub fn root_taken_off(e: &Expr) -> bool {
    let root = |e: &Expr| {
        let mut e = e;
        loop {
            match e {
                Expr::Parens(a) => e = a,
                Expr::Apply { op: Op::Mult | Op::Div, args } => match args.as_slice() {
                    [Expr::Real(_), b] | [b, Expr::Real(_)] => e = b,
                    _ => return false,
                },
                _ => return matches!(e, Expr::Apply { op: Op::Sqrt, .. }),
            }
        }
    };
    match e {
        Expr::Parens(a) => root_taken_off(a),
        Expr::Apply { op: Op::Neg, args } => args.first().is_some_and(root),
        Expr::Apply { op: Op::Minus, args } => match args.as_slice() {
            [a, b] => root(b) || root_taken_off(a),
            _ => false,
        },
        Expr::Apply { op: Op::Plus | Op::Div, args } => args.iter().any(root_taken_off),
        _ => false,
    }
}

/// The sign of the imaginary part: 0 for a real number.
fn imag_sign(e: &Expr) -> i8 {
    match e {
        Expr::Real(s) if imag_literal(s).is_some() => 1,
        Expr::Parens(a) => imag_sign(a),
        Expr::Apply { op: Op::Neg, args } => args.first().map_or(0, |a| -imag_sign(a)),
        Expr::Apply { op: Op::Plus, args } => {
            args.iter().map(imag_sign).find(|s| *s != 0).unwrap_or(0)
        }
        Expr::Apply { op: Op::Minus, args } => match args.as_slice() {
            [a, b] => Some(imag_sign(a)).filter(|s| *s != 0).unwrap_or(-imag_sign(b)),
            [a] => -imag_sign(a),
            _ => 0,
        },
        Expr::Apply { op: Op::Mult | Op::Scale, args } => {
            let signs: Vec<i8> = args.iter().map(imag_sign).filter(|s| *s != 0).collect();
            if signs.is_empty() { 0 } else { signs.iter().product() }
        }
        Expr::Apply { op: Op::Div, args } => args.first().map_or(0, imag_sign),
        _ => 0,
    }
}

/// `−(√3·1i)` for `−1i·√3`, `−(2·(√3·1i))` for `−2·(√3·1i)`.
pub fn minus_outside(e: Expr) -> Expr {
    match e {
        Expr::Apply { op: op @ (Op::Plus | Op::Minus | Op::Div), args } => {
            Expr::Apply { op, args: args.into_iter().map(minus_outside).collect() }
        }
        Expr::Apply { op: Op::Mult, args } if args.len() == 2 => {
            let without = |e: &Expr| match e {
                Expr::Real(s) => s.strip_prefix('-').map(Expr::real),
                Expr::Apply { op: Op::Neg, args } => {
                    args.first().filter(|a| matches!(a, Expr::Real(_))).cloned()
                }
                _ => None,
            };
            match without(&args[0]) {
                Some(n) if n == Expr::real("1i") => {
                    let e = Expr::apply(Op::Mult, [args[1].clone(), n]);
                    Expr::apply(Op::Neg, [Expr::Parens(Box::new(e))])
                }
                Some(n) if imag_sign(&args[1]) != 0 => {
                    let e = Expr::apply(Op::Mult, [n, args[1].clone()]);
                    Expr::apply(Op::Neg, [Expr::Parens(Box::new(e))])
                }
                _ => Expr::Apply { op: Op::Mult, args },
            }
        }
        e => e,
    }
}

/// `√(-n)`: `ki` if n = k², else `√n · 1i`.
fn imaginary_root(n: &str) -> Expr {
    let Ok(v) = n.parse::<u64>() else { return Expr::apply(Op::Sqrt, [Expr::real(n)]) };
    let r = (v as f64).sqrt().round() as u64;
    if r * r == v {
        Expr::Real(format!("{r}i"))
    } else {
        Expr::apply(Op::Mult, [Expr::apply(Op::Sqrt, [Expr::real(n)]), Expr::real("1i")])
    }
}

/// `2 · 1i` is `2i`.
fn tidy_product(op: Op, a: Vec<Expr>) -> Expr {
    match a.as_slice() {
        [Expr::Real(n), Expr::Real(i)] if imag_literal(n).is_none() && i == "1i" => {
            Expr::Real(format!("{n}i"))
        }
        [Expr::Apply { op: Op::Neg, args }, Expr::Real(i)] if i == "1i" => match args.as_slice() {
            [Expr::Real(n)] if imag_literal(n).is_none() => {
                Expr::apply(Op::Neg, [Expr::Real(format!("{n}i"))])
            }
            _ => Expr::apply(op, a),
        },
        _ => Expr::apply(op, a),
    }
}

/// `(-1)*x` → `-x`.
fn times(a: Expr, b: Expr) -> Expr {
    let minus_one = Expr::apply(Op::Neg, [Expr::real("1")]);
    if a == minus_one { Expr::apply(Op::Neg, [b]) } else { Expr::apply(Op::Mult, [a, b]) }
}

/// `x + -y` → `x - y`.
fn plus(a: Expr, b: Expr) -> Expr {
    match b {
        Expr::Apply { op: Op::Neg, mut args } if args.len() == 1 => {
            Expr::apply(Op::Minus, [a, args.remove(0)])
        }
        b => Expr::apply(Op::Plus, [a, b]),
    }
}

/// FriCAS's `float(mantissa, exponent, 2)`.
fn float(args: &[Expr]) -> Result<Expr, String> {
    let num = |e: &Expr| -> Option<f64> {
        match e {
            Expr::Real(s) => s.parse().ok(),
            Expr::Apply { op: Op::Neg, args } => match args.as_slice() {
                [Expr::Real(s)] => s.parse::<f64>().ok().map(|v| -v),
                _ => None,
            },
            _ => None,
        }
    };
    match (num(&args[0]), num(&args[1]), num(&args[2])) {
        (Some(m), Some(e), Some(b)) => Ok(Expr::Real(format!("{:?}", m * b.powf(e)))),
        _ => Err("FriCAS: unlesbare Gleitkommazahl".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_to_significant_digits() {
        assert_eq!(rounded("1.6487212707001281468486", 20), "1.6487212707001281468");
        assert_eq!(rounded("0.00123456", 3), "0.00123");
        assert_eq!(rounded("0.99996", 4), "1");
        assert_eq!(rounded("12345.6", 3), "12300");
        assert_eq!(rounded("-2.5000001", 4), "-2.5");
        assert_eq!(rounded("2.0", 20), "2.0");
        assert_eq!(rounded("1.23456e-11", 3), "1.23e-11");
    }

    #[test]
    fn reads_fricas_answers() {
        let mut names = Names::default();
        let mu = names.name(&Ident::new("μ"));
        let x = names.name(&Ident::new("x"));
        let show = |s: &str| parse(s, &names).map(|e| e.to_string());
        assert_eq!(show(&format!("[equation({mu},3),equation({mu},2)]")).unwrap(), "μ = 3, μ = 2");
        assert!(show("(-1)*sigma").is_err());
        assert_eq!(show(&format!("(-1)*{x}+2")).unwrap(), "-x + 2");
        assert_eq!(show("((-1)*5^(1/2)+1)/2").unwrap(), "(-√(5) + 1)/2");
        assert_eq!(
            show("584162123357291441/2500000000000000").unwrap(),
            "584162123357291441/2500000000000000"
        );
        assert_eq!(show("pi()/4").unwrap(), "π/4");
        assert!(show("Cannotfindadefinition").is_err());
        assert_eq!(show("complex(1,2)").unwrap(), "1 + 2i");
        assert_eq!(show("complex(3,-4)/complex(1,0)").unwrap(), "3 - 4i");
        assert_eq!(show("complex(0,-4)").unwrap(), "-4i");
        let sum = "(complex(1,0)*v1+complex(1,-2))/complex(1,0)";
        assert_eq!(show(sum).unwrap(), "μ + (1 - 2i)");
        assert_eq!(show("complex(1,0)*v1+complex(0,-2)").unwrap(), "μ - 2i");
        // FriCAS's `(-1)^(1/2)` is `i`; shapes as Mathcad shows them.
        assert_eq!(show("[(-1)^(1/2),(-1)*(-1)^(1/2)]").unwrap(), "1i, -1i");
        assert_eq!(show("[(-2)*(-1)^(1/2)+(-1),2*(-1)^(1/2)+(-1)]").unwrap(), "-2i - 1, -1 + 2i");
        assert_eq!(show("(-5)^(1/2)").unwrap(), "√(5)*1i");
        assert_eq!(show("((-1)*(-3)^(1/2)+(-1))/2").unwrap(), "(-(√(3)*1i) - 1)/2");
        let order = |s: &str| solution_order(&parse(s, &names).unwrap());
        assert_eq!((order("3"), order("(-1)^(1/2)"), order("(-1)*(-1)^(1/2)")), (0, 1, 2));
        assert_eq!(order("(-2)*(-1)^(1/2)+(-1)"), 2);
        assert_eq!(order("((-3)^(1/2)+(-1))/2"), 1);
        assert_eq!(order("((-1)*(-3)^(1/2)+(-1))/2"), 2);
        assert_eq!(decimal("503.0806233659_477378"), "503.0806233659477378");
        assert!(is_decimal("0.3690426555_1980675056"));
        assert!(!is_decimal("x"));
    }
}
