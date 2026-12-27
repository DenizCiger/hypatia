use hypatia_model::{Expr, Ident, Op};

pub const PLUS_INFINITY: &str = "%plusInfinity";
pub const MINUS_INFINITY: &str = "%minusInfinity";

/// `∞` or `−∞` as FriCAS writes it, for the point of a limit and the limits of an integral.
pub fn infinity(e: &Expr) -> Option<&'static str> {
    match e {
        Expr::Id { name, .. } if name.is_infinity() => Some(PLUS_INFINITY),
        Expr::Parens(a) => infinity(a),
        Expr::Apply { op: Op::Neg | Op::Minus, args } if args.len() == 1 => {
            match infinity(&args[0])? {
                PLUS_INFINITY => Some(MINUS_INFINITY),
                _ => Some(PLUS_INFINITY),
            }
        }
        _ => None,
    }
}

/// Names in FriCAS (`v1`, `v2`, …) for the worksheet's names, which may be Greek or subscripted.
#[derive(Debug, Default, Clone)]
pub struct Names {
    idents: Vec<Ident>,
}

impl Names {
    pub fn name(&mut self, id: &Ident) -> String {
        let i = match self.idents.iter().position(|x| x == id) {
            Some(i) => i,
            None => {
                self.idents.push(id.clone());
                self.idents.len() - 1
            }
        };
        format!("v{}", i + 1)
    }

    pub fn ident_of(&self, name: &str) -> Option<Ident> {
        let i: usize = name.strip_prefix('v')?.parse().ok()?;
        self.idents.get(i.checked_sub(1)?).cloned()
    }

    /// Whether any name was seen.
    pub fn any(&self) -> bool {
        !self.idents.is_empty()
    }

    /// Whether there is more than one name.
    pub fn several(&self) -> bool {
        self.idents.len() > 1
    }

    pub fn count(&self) -> usize {
        self.idents.len()
    }

    /// The only name seen so far, if there is exactly one.
    pub fn single_unknown(&self) -> Option<Ident> {
        match self.idents.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        }
    }

    /// `d/dx body` or `d²/dx² body`: the order is empty (once) or a whole number.
    fn derivative(&mut self, args: &[Expr]) -> Result<String, String> {
        let [Expr::Id { name, .. }, order, body] = args else {
            return Err("Hier fehlt noch etwas (leerer Platzhalter).".into());
        };
        let order = match order {
            Expr::Placeholder => 1,
            Expr::Real(s) => s
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=20).contains(n))
                .ok_or("Ordnung der Ableitung: nur ganze Zahlen.")?,
            _ => return Err("Ordnung der Ableitung: nur ganze Zahlen.".into()),
        };
        let v = self.name(name);
        let body = self.translate(body)?;
        Ok(format!("D({body}, {v}, {order})"))
    }

    /// `∫ body dx` from `a` to `b`, or without bounds.
    fn integral(&mut self, args: &[Expr]) -> Result<String, String> {
        let [lower, upper, body, Expr::Id { name, .. }] = args else {
            return Err("Hier fehlt noch etwas (leerer Platzhalter).".into());
        };
        let v = self.name(name);
        let body = self.translate(body)?;
        Ok(match (lower, upper) {
            (Expr::Placeholder, Expr::Placeholder) => format!("integrate({body}, {v})"),
            (Expr::Placeholder, _) | (_, Expr::Placeholder) => {
                return Err("Hier fehlt noch etwas (leerer Platzhalter).".into());
            }
            // Worked out as F(b) − F(a): FriCAS's own definite integral gives forms like
            // `tan(1)²` where Mathcad gives `−cos(2) + 1`.
            (a, b) => {
                let (a, b) = (self.translate(a)?, self.translate(b)?);
                format!(
                    "(eval(integrate({body}, {v}), {v} = {b}) - eval(integrate({body}, {v}), {v} = {a}))"
                )
            }
        })
    }

    pub fn translate(&mut self, e: &Expr) -> Result<String, String> {
        let t = |s: &mut Self, e: &Expr| s.translate(e);
        Ok(match e {
            Expr::Real(s) => match hypatia_model::imag_literal(s) {
                Some((digits, _)) => format!("({}*%i)", rational(digits)?),
                None => rational(s)?,
            },
            Expr::Id { name, .. } if name.sub.is_none() && name.base == "π" => "%pi".into(),
            Expr::Id { name, .. } if name.sub.is_none() && name.base == "e" => "%e".into(),
            Expr::Id { name, .. } => self.name(name),
            Expr::Parens(a) => format!("({})", t(self, a)?),
            Expr::Apply { op: Op::Derivative | Op::PartDerivative, args } => {
                return self.derivative(args);
            }
            Expr::Apply { op: Op::Integral, args } => return self.integral(args),
            Expr::Apply { op: Op::Limit(_), .. } => {
                return Err("→: Ein Grenzwert muss allein stehen.".into());
            }
            Expr::Apply { op, args } => {
                let a: Vec<String> = args.iter().map(|x| t(self, x)).collect::<Result<_, _>>()?;
                match (op, a.as_slice()) {
                    (Op::Plus, [x, y]) => format!("({x}+{y})"),
                    (Op::Minus, [x, y]) => format!("({x}-{y})"),
                    (Op::Minus | Op::Neg, [x]) => format!("(-{x})"),
                    (Op::Mult | Op::Scale, [x, y]) => format!("({x}*{y})"),
                    (Op::Percent, [x]) => format!("(({x})/100)"),
                    (Op::NthRoot, [n, x]) => format!("nthRoot({x},{n})"),
                    (Op::Div, [x, y]) => format!("(({x})/({y}))"),
                    (Op::Pow, [x, y]) => format!("(({x})^({y}))"),
                    (Op::Sqrt, [x]) => format!("sqrt({x})"),
                    (Op::Abs, [x]) => format!("abs({x})"),
                    (Op::Factorial, [x]) => format!("factorial({x})"),
                    (Op::Equal, [x, y]) => format!("{x} = {y}"),
                    _ => {
                        return Err("→: Ungleichungen und Logik gehen nicht.".into());
                    }
                }
            }
            Expr::Call { func, args } => {
                let Expr::Id { name, .. } = func.as_ref() else {
                    return Err("Aufruf eines Ausdrucks: nicht symbolisch.".into());
                };
                let a: Vec<String> = args.iter().map(|x| t(self, x)).collect::<Result<_, _>>()?;
                let f = name.base.as_str();
                match (f, a.as_slice()) {
                    ("ln", [x]) => format!("log({x})"),
                    ("LambertW", [x]) => format!("lambertW({x})"),
                    ("combin", [n, k]) => format!("binomial({n},{k})"),
                    ("permut", [n, k]) => format!("(factorial({n})/factorial(({n})-({k})))"),
                    ("log", [x]) => format!("(log({x})/log(10))"),
                    ("log", [x, b]) => format!("(log({x})/log({b}))"),
                    (
                        "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh"
                        | "asinh" | "acosh" | "exp" | "sqrt" | "abs",
                        [x],
                    ) => format!("{f}({x})"),
                    _ => return Err(format!("→: {f} kann Hypatia nicht.")),
                }
            }
            Expr::Str(_) => return Err("→: Mit Text geht das nicht.".into()),
            Expr::Placeholder => return Err("Hier fehlt noch etwas (leerer Platzhalter).".into()),
            _ => return Err("→: Mit diesem Ausdruck geht das nicht.".into()),
        })
    }
}

/// `0.025` as `(25/10^3)`: exact, unlike a binary float.
pub(crate) fn rational(s: &str) -> Result<String, String> {
    let bad = || format!("Keine Zahl: {s}");
    let (mantissa, exp) = match s.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().map_err(|_| bad())?),
        None => (s, 0),
    };
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(m) => ("-", m),
        None => ("", mantissa),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{int}{frac}");
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return Err(bad());
    }
    let digits = digits.trim_start_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let scale = exp - frac.len() as i32;
    Ok(match scale {
        0 => format!("({sign}{digits})"),
        s if s > 0 => format!("({sign}{digits}*10^{s})"),
        s => format!("({sign}{digits}/10^{})", -s),
    })
}

/// Whether `e` holds a derivative or an integral.
pub fn has_template(e: &Expr) -> bool {
    match e {
        Expr::Apply {
            op: Op::Derivative | Op::PartDerivative | Op::Integral | Op::Limit(_),
            ..
        } => true,
        Expr::Parens(a) => has_template(a),
        Expr::Apply { args, .. } | Expr::Sequence(args) => args.iter().any(has_template),
        Expr::Call { func, args } => has_template(func) || args.iter().any(has_template),
        _ => false,
    }
}

pub fn has_decimal(e: &Expr) -> bool {
    match e {
        Expr::Real(s) => s.contains(['.', 'e', 'E']),
        Expr::Parens(a) => has_decimal(a),
        Expr::Apply { args, .. } | Expr::Sequence(args) | Expr::Matrix { items: args, .. } => {
            args.iter().any(has_decimal)
        }
        Expr::Call { func, args } => has_decimal(func) || args.iter().any(has_decimal),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_become_exact_fractions() {
        assert_eq!(rational("0.025").unwrap(), "(25/10^3)");
        assert_eq!(rational("-0.84162123357291441").unwrap(), "(-84162123357291441/10^17)");
        assert_eq!(rational("200").unwrap(), "(200)");
        assert_eq!(rational("2.5e3").unwrap(), "(25*10^2)");
        assert_eq!(rational("1e-5").unwrap(), "(1/10^5)");
        assert!(rational("1.2.3").is_err());
    }

    /// FriCAS can start programs and write files: a worksheet of somebody else must not get to say anything to it.
    #[test]
    fn nothing_from_a_file_reaches_fricas_as_it_is() {
        let bad = ")system touch x\n";
        let mut names = Names::default();
        let id = Expr::id(bad);
        let sub = Expr::Id { name: Ident::with_sub("a", bad), label: None, contextual: false };
        for (e, text) in
            [(id.clone(), "v1"), (sub, "v2"), (Expr::apply(Op::Sqrt, [id.clone()]), "sqrt(v1)")]
        {
            assert_eq!(names.translate(&e).unwrap(), text);
        }
        for e in [
            Expr::real(bad),
            Expr::real("1)system"),
            Expr::real("1e2)system"),
            Expr::Str(bad.into()),
            Expr::call(id.clone(), [Expr::real("1")]),
            Expr::apply(Op::Derivative, [id.clone(), Expr::real(bad), id]),
        ] {
            assert!(names.translate(&e).is_err(), "{e:?}");
        }
    }

    #[test]
    fn names_are_replaced() {
        let mut n = Names::default();
        let e = Expr::apply(Op::Equal, [Expr::id("μ"), Expr::id("π")]);
        assert_eq!(n.translate(&e).unwrap(), "v1 = %pi");
        assert_eq!(n.ident_of("v1"), Some(Ident::new("μ")));
    }
}
