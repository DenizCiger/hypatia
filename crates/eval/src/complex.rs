//! Complex arithmetic, as far as Mathcad's results were recorded (recordings, set 5).
use crate::Error;
use std::f64::consts::{FRAC_PI_2, LN_10};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cx {
    pub re: f64,
    pub im: f64,
}

pub const I: Cx = Cx { re: 0.0, im: 1.0 };

// Plain methods, as `div` can fail: the operator traits would not fit all four.
#[allow(clippy::should_implement_trait)]
impl Cx {
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub fn real(re: f64) -> Self {
        Self { re, im: 0.0 }
    }

    pub fn neg(self) -> Self {
        Self::new(-self.re, -self.im)
    }

    pub fn add(self, o: Self) -> Self {
        Self::new(self.re + o.re, self.im + o.im)
    }

    pub fn sub(self, o: Self) -> Self {
        Self::new(self.re - o.re, self.im - o.im)
    }

    pub fn mul(self, o: Self) -> Self {
        Self::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }

    /// Smith's algorithm, which is what reproduces Mathcad's last digits
    /// (`1/(3+4i)` = 0.12000000000000002 − 0.16i).
    pub fn div(self, o: Self) -> Result<Self, Error> {
        let (a, b, c, d) = (self.re, self.im, o.re, o.im);
        if c == 0.0 && d == 0.0 {
            return Err(Error::DivisionByZero);
        }
        Ok(if c != 0.0 {
            let r = d / c;
            let den = c + d * r;
            Self::new((a + b * r) / den, (b - a * r) / den)
        } else {
            let r = c / d;
            let den = c * r + d;
            Self::new((a * r + b) / den, (b * r - a) / den)
        })
    }

    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }

    pub fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }

    pub fn exp(self) -> Self {
        let m = self.re.exp();
        Self::new(m * self.im.cos(), m * self.im.sin())
    }

    pub fn ln(self) -> Result<Self, Error> {
        if self.re == 0.0 && self.im == 0.0 {
            return Err(Error::Domain { name: "ln".to_owned(), rule: "Argument ≠ 0".to_owned() });
        }
        Ok(Self::new(self.abs().ln(), self.arg()))
    }

    /// Principal root: `√(-4)` is `2i`.
    pub fn sqrt(self) -> Self {
        let m = self.abs();
        Self::new(((m + self.re) / 2.0).sqrt(), ((m - self.re) / 2.0).sqrt().copysign(self.im))
    }

    pub fn pow(self, e: Self) -> Result<Self, Error> {
        if self.re == 0.0 && self.im == 0.0 {
            return if e.im == 0.0 && e.re > 0.0 {
                Ok(Self::real(0.0))
            } else {
                Err(Error::DivisionByZero)
            };
        }
        if e.im == 0.0 && e.re.fract() == 0.0 && e.re.abs() <= 4096.0 {
            let mut n = e.re.abs() as u32;
            let (mut base, mut out) = (self, Self::real(1.0));
            while n > 0 {
                if n & 1 == 1 {
                    out = out.mul(base);
                }
                base = base.mul(base);
                n >>= 1;
            }
            return if e.re < 0.0 { Self::real(1.0).div(out) } else { Ok(out) };
        }
        // Recorded: a negative number to the power 0.5 is -i·√|x| (but `√(-4)` is +2i).
        if self.im == 0.0 && self.re < 0.0 && e.im == 0.0 && e.re == 0.5 {
            return Ok(Self::new(0.0, -(-self.re).sqrt()));
        }
        Ok(e.mul(self.ln()?).exp())
    }

    pub fn is_finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }

    fn sin(self) -> Self {
        Self::new(self.re.sin() * self.im.cosh(), self.re.cos() * self.im.sinh())
    }

    fn cos(self) -> Self {
        Self::new(self.re.cos() * self.im.cosh(), -self.re.sin() * self.im.sinh())
    }

    fn sinh(self) -> Self {
        Self::new(self.re.sinh() * self.im.cos(), self.re.cosh() * self.im.sin())
    }

    fn cosh(self) -> Self {
        Self::new(self.re.cosh() * self.im.cos(), self.re.sinh() * self.im.sin())
    }

    fn asin(self) -> Result<Self, Error> {
        let root = Self::real(1.0).sub(self.mul(self)).sqrt();
        let l = I.mul(self).add(root).ln()?;
        Ok(Self::new(l.im, -l.re))
    }

    fn atan(self) -> Result<Self, Error> {
        let iz = I.mul(self);
        let d = Self::real(1.0).sub(iz).ln()?.sub(Self::real(1.0).add(iz).ln()?);
        Ok(I.mul(d).mul(Self::real(0.5)))
    }
}

/// A built-in function of complex arguments; `None` if it has no complex form.
pub fn call(name: &str, a: &[Cx]) -> Option<Result<Cx, Error>> {
    let [z] = *a else {
        return match (name, a) {
            ("log", [x, b]) => Some(x.ln().and_then(|x| x.div(b.ln()?))),
            _ => None,
        };
    };
    Some(match name {
        "abs" => Ok(Cx::real(z.abs())),
        "Re" => Ok(Cx::real(z.re)),
        "Im" => Ok(Cx::real(z.im)),
        "arg" => Ok(Cx::real(z.arg())),
        "conj" => Ok(z.conj()),
        "exp" => Ok(z.exp()),
        "ln" => z.ln(),
        "log" => z.ln().map(|l| Cx::new(l.re / LN_10, l.im / LN_10)),
        "sin" => Ok(z.sin()),
        "cos" => Ok(z.cos()),
        "tan" => z.sin().div(z.cos()),
        "sinh" => Ok(z.sinh()),
        "cosh" => Ok(z.cosh()),
        "tanh" => z.sinh().div(z.cosh()),
        "asin" => z.asin(),
        "acos" => z.asin().map(|s| Cx::new(FRAC_PI_2 - s.re, -s.im)),
        "atan" => z.atan(),
        "sec" => Cx::real(1.0).div(z.cos()),
        "csc" => Cx::real(1.0).div(z.sin()),
        "acot" => z.atan().map(|a| Cx::new(FRAC_PI_2 - a.re, -a.im)),
        "asinh" => z.mul(z).add(Cx::real(1.0)).sqrt().add(z).ln(),
        // On the unit circle: no real part at all.
        "acosh" if z.im == 0.0 && z.re.abs() <= 1.0 => Ok(Cx::new(0.0, z.re.acos())),
        "acosh" => {
            let roots = z.add(Cx::real(1.0)).sqrt().mul(z.sub(Cx::real(1.0)).sqrt());
            z.add(roots).ln()
        }
        // ½·(ln(1 + z) − ln(1 − z))
        "atanh" => Cx::real(1.0).add(z).ln().and_then(|a| {
            let d = a.sub(Cx::real(1.0).sub(z).ln()?);
            Ok(d.mul(Cx::real(0.5)))
        }),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(z: Cx, re: f64, im: f64) -> bool {
        (z.re - re).abs() < 1e-14 && (z.im - im).abs() < 1e-14
    }

    #[test]
    fn recorded_in_mathcad() {
        let z = Cx::new(1.0, 2.0);
        assert_eq!(z.pow(Cx::real(2.0)).unwrap(), Cx::new(-3.0, 4.0));
        let q = Cx::real(1.0).div(Cx::new(3.0, 4.0)).unwrap();
        assert_eq!(q, Cx::new(0.12000000000000002, -0.16));
        assert_eq!(Cx::real(-4.0).sqrt(), Cx::new(0.0, 2.0));
        assert_eq!(Cx::real(-4.0).pow(Cx::real(0.5)).unwrap(), Cx::new(0.0, -2.0));
        assert!(near(Cx::new(3.0, 4.0).pow(Cx::real(0.5)).unwrap(), 2.0, 1.0));
        assert!(near(
            call("asin", &[Cx::real(2.0)]).unwrap().unwrap(),
            FRAC_PI_2,
            -1.3169578969248166
        ));
        assert!(near(
            call("atan", &[Cx::new(0.0, 2.0)]).unwrap().unwrap(),
            FRAC_PI_2,
            0.5493061443340549
        ));
        assert_eq!(Cx::real(-2.0).ln().unwrap(), Cx::new(2f64.ln(), std::f64::consts::PI));
        assert!(near(
            call("sin", &[z]).unwrap().unwrap(),
            3.165_778_513_216_168,
            1.959_601_041_421_606_3
        ));
    }
}
