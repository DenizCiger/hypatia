use hypatia_model::{NumberStyle, ResultFormat, Settings};

/// A number ready to show: `mantissa`, or `mantissa · 10^exponent`; a complex number has the
/// imaginary part after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formatted {
    pub mantissa: String,
    pub exponent: Option<i32>,
    pub tail: Option<Tail>,
}

/// `+ 1.477i·10^6` after the real part. The mantissa carries the `i`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tail {
    pub minus: bool,
    pub mantissa: String,
    pub exponent: Option<i32>,
}

impl std::fmt::Display for Formatted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.exponent {
            None => f.write_str(&self.mantissa)?,
            Some(e) => write!(f, "{}·10^{e}", self.mantissa)?,
        }
        if let Some(t) = &self.tail {
            write!(f, " {} {}", if t.minus { "−" } else { "+" }, t.mantissa)?;
            if let Some(e) = t.exponent {
                write!(f, "·10^{e}")?;
            }
        }
        Ok(())
    }
}

impl Formatted {
    fn plain(mantissa: String, exponent: Option<i32>) -> Self {
        Self { mantissa, exponent, tail: None }
    }
}

/// The "general" result format. Recorded in Mathcad with the default threshold 3: powers of
/// ten from 1000 up and below 0.01 (`0.00999 = 9.99·10^-3`, `0.01 = 0.01`).
pub fn format_real(v: f64, s: &Settings) -> Formatted {
    let places = s.result_precision.min(17) as usize;
    let a = v.abs();
    if a < pow10(-i64::from(s.zero_threshold)) {
        return Formatted::plain("0".to_owned(), None);
    }
    let limit = i64::from(s.exponential_threshold);
    if a < pow10(limit) && a >= pow10(1 - limit) {
        return Formatted::plain(trim(rounded(v, places), s.trailing_zeros), None);
    }
    scientific(v, places, s.trailing_zeros)
}

fn scientific(v: f64, places: usize, zeros: bool) -> Formatted {
    let text = format!("{v:.14e}");
    let (m, e) = text.split_once('e').unwrap_or((&text, "0"));
    let mut e: i32 = e.parse().unwrap_or(0);
    let mut m = rounded(m.parse().unwrap_or(v), places);
    // 9.9996 is 1 with the next exponent.
    if m.trim_start_matches('-').starts_with("10") {
        e += 1;
        m = rounded(if v < 0.0 { -1.0 } else { 1.0 }, places);
    }
    Formatted::plain(trim(m, zeros), Some(e).filter(|e| *e != 0))
}

/// `v` with so many places. As in Mathcad the 15 digits a number has in decimal are rounded, 5 up:
/// `1.2345` is `1.235`, though the number stored is a little smaller than that.
fn rounded(v: f64, places: usize) -> String {
    let text = format!("{:.14e}", v.abs());
    let (m, e) = text.split_once('e').unwrap_or((&text, "0"));
    let digits: u64 = m.replace('.', "").parse().unwrap_or(0);
    let kept = e.parse::<i64>().unwrap_or(0) + 1 + places as i64;
    if !(0..15).contains(&kept) || !v.is_finite() {
        return format!("{v:.places$}");
    }
    let unit = 10u64.pow((15 - kept) as u32);
    let n = format!("{:0>w$}", (digits + unit / 2) / unit, w = places + 1);
    let (whole, part) = n.split_at(n.len() - places);
    let sign = if v < 0.0 { "-" } else { "" };
    if part.is_empty() { format!("{sign}{whole}") } else { format!("{sign}{whole}.{part}") }
}

/// One to three digits before the point, and a power of 1000.
fn engineering(v: f64, places: usize, zeros: bool) -> Formatted {
    let text = format!("{v:e}");
    let (digits, e) = text.split_once('e').unwrap_or((&text, "0"));
    let e: i32 = e.parse().unwrap_or(0);
    // The digits are moved in the text: dividing by a power of ten would change the last ones.
    let shown = |to: i32| {
        let m: f64 = format!("{digits}e{}", e - to).parse().unwrap_or(0.0);
        rounded(m, places)
    };
    let mut three = e.div_euclid(3) * 3;
    let mut m = shown(three);
    if m.parse::<f64>().is_ok_and(|m| m.abs() >= 1000.0) {
        three += 3;
        m = shown(three);
    }
    Formatted::plain(trim(m, zeros), Some(three).filter(|e| *e != 0))
}

/// A result in its region's own format, or the worksheet's if it has none.
/// `decimal` never switches to powers of ten; `percent` shows the value times 100 with `%`.
pub fn format_result(v: f64, s: &Settings, f: Option<&ResultFormat>) -> Formatted {
    let own;
    let (style, s) = match f {
        None => (s.result_style, s),
        Some(f) => {
            own = Settings {
                result_precision: f.precision.unwrap_or(s.result_precision),
                exponential_threshold: f.exponential_threshold.unwrap_or(s.exponential_threshold),
                zero_threshold: f.zero_threshold.unwrap_or(s.zero_threshold),
                trailing_zeros: f.trailing_zeros,
                ..s.clone()
            };
            (f.style, &own)
        }
    };
    let (places, zeros) = (s.result_precision.min(17) as usize, s.trailing_zeros);
    let fixed = |v: f64| {
        if v.abs() < pow10(-i64::from(s.zero_threshold)) {
            "0".to_owned()
        } else {
            trim(rounded(v, places), zeros)
        }
    };
    match style {
        NumberStyle::General | NumberStyle::Other => format_real(v, s),
        NumberStyle::Decimal => Formatted::plain(fixed(v), None),
        NumberStyle::Percent => Formatted::plain(format!("{}%", fixed(v * 100.0)), None),
        _ if v == 0.0 => Formatted::plain("0".to_owned(), None),
        NumberStyle::Scientific => scientific(v, places, zeros),
        NumberStyle::Engineering => engineering(v, places, zeros),
    }
}

/// A complex number, each part in the same format. A part far smaller than the other (by the
/// worksheet's complex threshold) is not shown: `exp(iπ) = −1`, not `−1 + 1.225·10^-16 i`.
pub fn format_complex(re: f64, im: f64, s: &Settings, f: Option<&ResultFormat>) -> Formatted {
    let limit = pow10(-i64::from(s.complex_threshold));
    let (show_re, show_im) = (re.abs() >= limit * im.abs(), im.abs() >= limit * re.abs());
    let unit = s.imaginary_value;
    let imag = |v: f64| {
        let mut p = format_result(v, s, f);
        p.mantissa.push(unit);
        p
    };
    match (show_re, show_im) {
        (true, true) => {
            let mut head = format_result(re, s, f);
            let t = imag(im.abs());
            head.tail = Some(Tail { minus: im < 0.0, mantissa: t.mantissa, exponent: t.exponent });
            head
        }
        (false, true) => imag(im),
        _ => format_result(re, s, f),
    }
}

fn pow10(e: i64) -> f64 {
    10f64.powi(e.clamp(-400, 400) as i32)
}

fn trim(s: String, zeros: bool) -> String {
    let nothing = s.chars().all(|c| matches!(c, '-' | '0' | '.'));
    if nothing {
        return s.trim_start_matches('-').split('.').next().unwrap_or("0").to_owned();
    }
    let t =
        if s.contains('.') && !zeros { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    t.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(v: f64) -> String {
        format_real(v, &Settings::default()).to_string()
    }

    fn styled(v: f64, style: NumberStyle, precision: u32) -> String {
        let f = ResultFormat {
            style,
            precision: Some(precision),
            exponential_threshold: None,
            zero_threshold: None,
            trailing_zeros: false,
            xml: hypatia_model::RawXml(String::new()),
        };
        format_result(v, &Settings::default(), Some(&f)).to_string()
    }

    #[test]
    fn region_formats() {
        assert_eq!(styled(0.999992, NumberStyle::Percent, 4), "99.9992%");
        assert_eq!(styled(8e-6, NumberStyle::Percent, 4), "0.0008%");
        assert_eq!(styled(0.2, NumberStyle::Percent, 3), "20%");
        assert_eq!(styled(13983816.0, NumberStyle::Decimal, 3), "13983816");
        assert_eq!(styled(0.0000481, NumberStyle::Decimal, 4), "0");
        assert_eq!(styled(1.23456, NumberStyle::General, 2), "1.23");
    }

    /// As shown in Mathcad (recordings, set 20).
    #[test]
    fn powers_of_ten_and_trailing_zeros() {
        use NumberStyle::{Engineering, General, Scientific};
        for (v, sci, eng) in [
            (12345.678, "1.235·10^4", "12.346·10^3"),
            (0.00012345, "1.235·10^-4", "123.45·10^-6"),
            (50.0, "5·10^1", "50"),
            (0.5, "5·10^-1", "500·10^-3"),
            (0.05, "5·10^-2", "50·10^-3"),
            (500.0, "5·10^2", "500"),
            (5000.0, "5·10^3", "5·10^3"),
            (5.0, "5", "5"),
            (0.0, "0", "0"),
            (-999_999.9, "-1·10^6", "-1·10^6"),
        ] {
            assert_eq!(styled(v, Scientific, 3), sci);
            assert_eq!(styled(v, Engineering, 3), eng);
        }
        let zeros = |v: f64, style| {
            let s = Settings { result_style: style, trailing_zeros: true, ..Settings::default() };
            format_result(v, &s, None).to_string()
        };
        assert_eq!(zeros(0.25, General), "0.250");
        assert_eq!(zeros(5.0, Scientific), "5.000");
    }

    #[test]
    fn general_format() {
        assert_eq!(show(503.08062336594776), "503.081");
        assert_eq!(show(40.0), "40");
        assert_eq!(show(-0.5), "-0.5");
        assert_eq!(show(0.0), "0");
        assert_eq!(show(-1e-17), "0");
        assert_eq!(show(13983816.0), "1.398·10^7");
        assert_eq!(show(0.0000481), "4.81·10^-5");
        assert_eq!(show(9999.99), "1·10^4");
        assert_eq!(show(999.9999), "1000");
        assert_eq!(show(1.2345), "1.235");
        assert_eq!(show(-1.0005), "-1.001");
        assert_eq!(show(0.1 + 0.2), "0.3");
    }

    fn complex(re: f64, im: f64) -> String {
        format_complex(re, im, &Settings::default(), None).to_string()
    }

    /// As shown in Mathcad (recordings, set 5).
    #[test]
    fn complex_format() {
        assert_eq!(complex(3.0, 4.0), "3 + 4i");
        assert_eq!(complex(1.0, -2.0), "1 − 2i");
        assert_eq!(complex(0.0, 2.0), "2i");
        assert_eq!(complex(0.0, -0.5), "-0.5i");
        assert_eq!(complex(std::f64::consts::LN_2, std::f64::consts::PI), "0.693 + 3.142i");
        assert_eq!(complex(-9652980.0, -1477000.0), "-9.653·10^6 − 1.477i·10^6");
        assert_eq!(complex(0.001, 1000.0), "1·10^-3 + 1i·10^3");
        // the tiny part is not shown
        assert_eq!(complex(-1.0, 1.2246063538223773e-16), "-1");
        assert_eq!(complex(6.123e-17, 1.0), "1i");
    }
}
