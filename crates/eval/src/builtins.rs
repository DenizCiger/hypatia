use crate::Error;
use hypatia_stats as st;
use hypatia_stats::{Domain, Res};

pub struct Builtin {
    pub name: &'static str,
    min: usize,
    max: usize,
    run: fn(&[f64]) -> Result<f64, Error>,
}

impl std::fmt::Debug for Builtin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl PartialEq for Builtin {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Builtin {
    /// Whether it takes `n` arguments.
    pub fn takes(&self, n: usize) -> bool {
        (self.min..=self.max).contains(&n)
    }

    /// Whether the result for these arguments is too big for a number.
    pub fn too_big(&self, args: &[crate::Value]) -> bool {
        let reals: Result<Vec<f64>, _> = args.iter().map(crate::Value::real).collect();
        reals.is_ok_and(|v| self.call(&v) == Err(Error::Overflow))
    }

    pub fn call(&self, args: &[f64]) -> Result<f64, Error> {
        if args.len() < self.min || args.len() > self.max {
            return Err(Error::ArgCount { name: self.name.to_owned(), got: args.len() });
        }
        let v = (self.run)(args)?;
        if v.is_finite() { Ok(v) } else { Err(Error::Overflow) }
    }
}

fn dom(name: &str, r: Res) -> Result<f64, Error> {
    r.map_err(|Domain(rule)| Error::Domain { name: name.to_owned(), rule: rule.to_owned() })
}

fn rule(name: &str, ok: bool, rule: &str) -> Result<(), Error> {
    if ok { Ok(()) } else { Err(Error::Domain { name: name.to_owned(), rule: rule.to_owned() }) }
}

macro_rules! stats {
    ($($n:literal => $f:ident($($i:literal),+);)*) => {
        &[$(Builtin {
            name: $n,
            min: [$($i),+].len(),
            max: [$($i),+].len(),
            run: |a| dom($n, st::$f($(a[$i]),+)),
        }),*]
    };
}

static STATS: &[Builtin] = stats! {
    "dbinom" => dbinom(0, 1, 2);
    "pbinom" => pbinom(0, 1, 2);
    "qbinom" => qbinom(0, 1, 2);
    "dhypergeom" => dhypergeom(0, 1, 2, 3);
    "phypergeom" => phypergeom(0, 1, 2, 3);
    "qhypergeom" => qhypergeom(0, 1, 2, 3);
    "dpois" => dpois(0, 1);
    "ppois" => ppois(0, 1);
    "qpois" => qpois(0, 1);
    "dnorm" => dnorm(0, 1, 2);
    "pnorm" => pnorm(0, 1, 2);
    "qnorm" => qnorm(0, 1, 2);
    "dt" => dt(0, 1);
    "pt" => pt(0, 1);
    "qt" => qt(0, 1);
    "dchisq" => dchisq(0, 1);
    "pchisq" => pchisq(0, 1);
    "qchisq" => qchisq(0, 1);
    "dF" => dF(0, 1, 2);
    "pF" => pF(0, 1, 2);
    "qF" => qF(0, 1, 2);
    "dexp" => dexp(0, 1);
    "pexp" => pexp(0, 1);
    "qexp" => qexp(0, 1);
    "dunif" => dunif(0, 1, 2);
    "punif" => punif(0, 1, 2);
    "qunif" => qunif(0, 1, 2);
    "dgeom" => dgeom(0, 1);
    "pgeom" => pgeom(0, 1);
    "qgeom" => qgeom(0, 1);
    "dnbinom" => dnbinom(0, 1, 2);
    "pnbinom" => pnbinom(0, 1, 2);
    "qnbinom" => qnbinom(0, 1, 2);
    "combin" => combin(0, 1);
    "permut" => permut(0, 1);
};

const ANY: usize = usize::MAX;

macro_rules! plain {
    ($($n:literal, $min:expr, $max:expr, $f:expr;)*) => {
        &[$(Builtin { name: $n, min: $min, max: $max, run: $f }),*]
    };
}

/// Mathcad's naming: lower case divides by n, upper case by n-1.
static OTHER: &[Builtin] = plain! {
    "mean", 1, ANY, |a| dom("mean", st::mean(a));
    "median", 1, ANY, |a| dom("median", st::median(a));
    "var", 1, ANY, |a| dom("var", st::var_pop(a));
    "Var", 1, ANY, |a| dom("Var", st::var_sample(a));
    "stdev", 1, ANY, |a| dom("stdev", st::stdev_pop(a));
    "Stdev", 1, ANY, |a| dom("Stdev", st::stdev_sample(a));
    "min", 1, ANY, |a| Ok(a.iter().copied().fold(f64::INFINITY, f64::min));
    "max", 1, ANY, |a| Ok(a.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    "abs", 1, 1, |a| Ok(a[0].abs());
    "sin", 1, 1, |a| Ok(a[0].sin());
    "cos", 1, 1, |a| Ok(a[0].cos());
    "tan", 1, 1, |a| Ok(a[0].tan());
    "asin", 1, 1, |a| if a[0].abs() > 1.0 { Err(Error::Complex) } else { Ok(a[0].asin()) };
    "acos", 1, 1, |a| if a[0].abs() > 1.0 { Err(Error::Complex) } else { Ok(a[0].acos()) };
    "atan", 1, 1, |a| Ok(a[0].atan());
    "sinh", 1, 1, |a| Ok(a[0].sinh());
    "cosh", 1, 1, |a| Ok(a[0].cosh());
    "tanh", 1, 1, |a| Ok(a[0].tanh());
    "exp", 1, 1, |a| Ok(a[0].exp());
    "ln", 1, 1, |a| log("ln", a[0], f64::ln);
    "log", 1, 2, |a| match a {
        [x, b] => {
            rule("log", *b > 0.0 && *b != 1.0, "Basis > 0 und ≠ 1")?;
            log("log", *x, |x| x.ln() / b.ln())
        }
        _ => log("log", a[0], f64::log10),
    };
    "sec", 1, 1, |a| Ok(1.0 / a[0].cos());
    "csc", 1, 1, |a| if a[0] == 0.0 { Err(Error::DivisionByZero) } else { Ok(1.0 / a[0].sin()) };
    "acot", 1, 1, |a| Ok(std::f64::consts::FRAC_PI_2 - a[0].atan());
    "asinh", 1, 1, |a| Ok(a[0].asinh());
    "acosh", 1, 1, |a| if a[0] < 1.0 { Err(Error::Complex) } else { Ok(a[0].acosh()) };
    "atanh", 1, 1, |a| {
        rule("atanh", a[0].abs() != 1.0, "nicht 1, -1")?;
        if a[0].abs() > 1.0 { Err(Error::Complex) } else { Ok(a[0].atanh()) }
    };
    "sign", 1, 1, |a| Ok(if a[0] == 0.0 { 0.0 } else { a[0].signum() });
    "gcd", 1, ANY, |a| whole_numbers("gcd", a)?.into_iter().reduce(gcd).ok_or(Error::NotANumber);
    "lcm", 1, ANY, |a| {
        let all = whole_numbers("lcm", a)?;
        Ok(all.into_iter().fold(1.0, |m, n| if n == 0.0 { 0.0 } else { m / gcd(m, n) * n }))
    };
    // The sums of `→` have these two.
    "cot", 1, 1, |a| if a[0] == 0.0 { Err(Error::DivisionByZero) } else { Ok(1.0 / a[0].tan()) };
    "Γ", 1, 1, |a| {
        rule("Γ", a[0] > 0.0 || a[0].fract() != 0.0, "nicht 0, -1, -2, …")?;
        Ok(gamma(a[0]))
    };
    // The step, Kronecker's delta and the error function: `→` gives them, too.
    "Φ", 1, 1, |a| Ok(if a[0] == 0.0 { 0.5 } else { f64::from(u8::from(a[0] > 0.0)) });
    "δ", 2, 2, |a| {
        rule("δ", a[0].fract() == 0.0 && a[1].fract() == 0.0, "ganze Zahlen")?;
        Ok(f64::from(u8::from(a[0] == a[1])))
    };
    "erf", 1, 1, |a| Ok(st::erf(a[0]));
    "erfc", 1, 1, |a| Ok(st::erfc(a[0]));
    "Re", 1, 1, |a| Ok(a[0]);
    "Im", 1, 1, |_| Ok(0.0);
    "arg", 1, 1, |a| Ok(if a[0] < 0.0 { std::f64::consts::PI } else { 0.0 });
    "conj", 1, 1, |a| Ok(a[0]);
    "floor", 1, 1, |a| Ok(a[0].floor());
    "ceil", 1, 1, |a| Ok(a[0].ceil());
    "trunc", 1, 1, |a| Ok(a[0].trunc());
    "round", 1, 2, |a| round(a[0], a.get(1).copied().unwrap_or(0.0));
    "mod", 2, 2, |a| if a[1] == 0.0 { Err(Error::DivisionByZero) } else { Ok(a[0] % a[1]) };
};

fn whole_numbers(name: &str, a: &[f64]) -> Result<Vec<f64>, Error> {
    let fits = |v: &f64| v.fract() == 0.0 && v.abs() <= 9e15;
    rule(name, a.iter().all(fits), "ganze Zahlen")?;
    Ok(a.iter().map(|v| v.abs()).collect())
}

fn gcd(a: f64, b: f64) -> f64 {
    if b == 0.0 { a } else { gcd(b, a % b) }
}

/// By Stirling's series, moved far enough up for it; whole numbers are exact as long as they can be.
fn gamma(x: f64) -> f64 {
    if x < 0.5 {
        let pi = std::f64::consts::PI;
        return pi / ((pi * x).sin() * gamma(1.0 - x));
    }
    if x.fract() == 0.0 && x <= 171.0 {
        return (1..x as u32).map(f64::from).product();
    }
    if x > 171.7 {
        return f64::INFINITY;
    }
    let (mut z, mut below) = (x, 1.0);
    while z < 15.0 {
        below *= z;
        z += 1.0;
    }
    let y = 1.0 / (z * z);
    let series = (1.0 / 12.0 - y * (1.0 / 360.0 - y * (1.0 / 1260.0 - y / 1680.0))) / z;
    // Half the power twice: `z^z` is too large sooner than the result.
    let half = z.powf((z - 0.5) / 2.0);
    half * (series - z).exp() * half * (2.0 * std::f64::consts::PI).sqrt() / below
}

fn log(name: &str, x: f64, f: impl Fn(f64) -> f64) -> Result<f64, Error> {
    rule(name, x != 0.0, "Argument ≠ 0")?;
    if x < 0.0 { Err(Error::Complex) } else { Ok(f(x)) }
}

fn round(x: f64, places: f64) -> Result<f64, Error> {
    rule("round", places.fract() == 0.0 && places.abs() <= 300.0, "ganzzahlige Stellen")?;
    let scale = 10f64.powi(places as i32);
    let r = (x * scale).round() / scale;
    Ok(if r.is_finite() { r } else { x })
}

pub fn find(name: &str) -> Option<&'static Builtin> {
    STATS.iter().chain(OTHER).find(|b| b.name == name)
}

/// Whether Mathcad knows this name as a function without a definition: shown upright, while the
/// sheet's own functions are italic like variables.
pub fn is_builtin(name: &str) -> bool {
    find(name).is_some() || crate::matrix::NAMES.contains(&name)
}

/// The names of all functions Hypatia has; some are there twice.
pub fn function_names() -> Vec<&'static str> {
    let plain = STATS.iter().chain(OTHER).map(|b| b.name);
    plain.chain(crate::matrix::NAMES.iter().copied()).collect()
}

/// Names of the program a sheet may set, with the values they have until then.
pub fn setting(name: &str) -> Option<f64> {
    match name {
        "ORIGIN" => Some(0.0),
        "TOL" | "CTOL" => Some(1e-3),
        _ => None,
    }
}

pub fn constant(name: &str) -> Option<f64> {
    Some(match name {
        "π" => std::f64::consts::PI,
        "e" => std::f64::consts::E,
        "%" => 0.01,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::expr::{Scope, Value, eval};
    use hypatia_model::Expr;

    fn value(f: &str, args: &[Expr]) -> Option<Value> {
        eval(&Expr::call(Expr::id(f), args.to_vec()), &Scope::default(), 0).ok()
    }

    /// Recorded (recordings, set 35).
    #[test]
    fn functions_recorded_in_mathcad() {
        for (f, args, want) in [
            ("sec", &[1.0][..], 1.8508157),
            ("csc", &[1.0], 1.1883951),
            ("acot", &[2.0], 0.46364761),
            ("acot", &[-1.0], 2.3561945),
            ("asinh", &[1.0], 0.88137359),
            ("acosh", &[2.0], 1.3169579),
            ("atanh", &[0.5], 0.54930614),
            ("sign", &[-2.5], -1.0),
            ("sign", &[0.0], 0.0),
            ("gcd", &[12.0, -8.0], 4.0),
            ("gcd", &[0.0, 0.0], 0.0),
            ("lcm", &[4.0, 6.0, 10.0], 60.0),
            ("lcm", &[0.0, 3.0], 0.0),
            ("qF", &[0.5, 4.0, 6.0], 0.94191327),
            ("qchisq", &[0.0, 5.0], 0.0),
            ("pnbinom", &[4.0, 3.0, 0.3], 0.3529305),
            ("qnbinom", &[0.7, 3.0, 0.3], 9.0),
            ("dt", &[2.0, 1.5], 0.067154858),
        ] {
            let args: Vec<Expr> = args.iter().map(|x| Expr::real(x.to_string())).collect();
            let Some(Value::Real(got)) = value(f, &args) else { panic!("{f}{args:?}") };
            assert!((got - want).abs() < 1e-8 * want.abs().max(1.0), "{f}{args:?} = {got}");
        }
        for (f, args) in [
            ("gcd", &["2.5", "5"][..]),
            ("qt", &["0", "5"]),
            ("qt", &["1.2", "5"]),
            ("qchisq", &["1", "5"]),
            ("dF", &["1", "2", "-1"]),
            ("dunif", &["1", "4", "0"]),
            ("pexp", &["1", "-2"]),
        ] {
            let args: Vec<Expr> = args.iter().map(|x| Expr::real(*x)).collect();
            assert_eq!(value(f, &args), None, "{f}{args:?}");
        }
    }

    #[test]
    fn functions_with_complex_values() {
        for (f, x, re, im) in [
            ("acosh", 0.5, 0.0, std::f64::consts::FRAC_PI_3),
            ("acosh", -2.0, 1.3169579, std::f64::consts::PI),
            ("atanh", 2.0, 0.54930614, -std::f64::consts::FRAC_PI_2),
            ("atanh", -3.0, -0.34657359, std::f64::consts::FRAC_PI_2),
        ] {
            let Some(Value::Complex(z)) = value(f, &[Expr::real(x.to_string())]) else {
                panic!("{f}({x})")
            };
            assert!((z.re - re).abs() < 1e-8 && (z.im - im).abs() < 1e-7, "{f}({x}) = {z:?}");
            // Mathcad stores no real part of 0, so it must be one.
            assert!(re != 0.0 || z.re == 0.0, "{f}({x}) = {z:?}");
        }
    }

    #[test]
    fn whole_numbers_of_a_vector() {
        let column = |v: &[&str]| Expr::Matrix {
            rows: v.len(),
            cols: 1,
            items: v.iter().map(|x| Expr::real(*x)).collect(),
        };
        assert_eq!(value("gcd", &[column(&["12", "18", "30"])]), Some(Value::Real(6.0)));
        assert_eq!(value("gcd", &[column(&["12", "18"]), Expr::real("8")]), Some(Value::Real(2.0)));
        assert_eq!(value("lcm", &[column(&["4", "6", "10"])]), Some(Value::Real(60.0)));
    }
}
