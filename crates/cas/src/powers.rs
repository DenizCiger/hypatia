//! Powers whose exponent is no whole number, `x^(2·y)`, `x^(3/2)`, `2^(x + 1)`: letters for the rest of the
//! engine, joined and taken apart as recorded from Mathcad (recordings, powers.txt).

use crate::plain::{self, Factors, Rat, Sum, polynomial_with, rat, show, with_number};
use crate::simplest::{Hidden, POWER, has_name, keep, put_back};
use crate::{Fricas, Task};
use hypatia_model::{Expr, Op};

fn strip(e: &Expr) -> &Expr {
    if let Expr::Parens(a) = e { strip(a) } else { e }
}

fn whole(e: &Expr) -> bool {
    with_number(e).is_some_and(|r| r.1 == 1)
}

/// `x^y`, `x^(1/3)`, but not `x²` or `2^(1/3)`.
fn is_open(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Pow, args } if args.len() == 2 && has_name(e) && !whole(&args[1]))
}

/// Whether such a power is in it, outside of functions.
pub(crate) fn has_open_power(e: &Expr) -> bool {
    is_open(e)
        || match e {
            Expr::Parens(a) => has_open_power(a),
            Expr::Apply {
                op: Op::Plus | Op::Minus | Op::Neg | Op::Mult | Op::Scale | Op::Div | Op::Pow,
                args,
            } => args.iter().any(has_open_power),
            _ => false,
        }
}

fn in_brackets(e: Expr) -> Expr {
    match e {
        Expr::Id { .. } | Expr::Parens(_) | Expr::Call { .. } => e,
        Expr::Real(ref s) if !s.starts_with('-') => e,
        e => Expr::Parens(Box::new(e)),
    }
}

fn power(base: &Expr, k: Expr) -> Expr {
    Expr::apply(Op::Pow, [in_brackets(base.clone()), k])
}

/// `r` as an exponent: `3/2`, `−(1/2)`.
fn exponent(r: Rat) -> Expr {
    let size = Expr::real(r.0.unsigned_abs().to_string());
    let e = if r.1 == 1 { size } else { Expr::apply(Op::Div, [size, Expr::real(r.1.to_string())]) };
    if r.0 < 0 { Expr::apply(Op::Neg, [e]) } else { e }
}

/// A name with its exponent, if that is a number.
fn of_name(e: &Expr) -> Option<(&Expr, Rat)> {
    match e {
        Expr::Id { .. } if has_name(e) => Some((e, (1, 1))),
        Expr::Apply { op: Op::Sqrt, args } if matches!(args[0], Expr::Id { .. }) => {
            Some((&args[0], (1, 2)))
        }
        Expr::Apply { op: Op::Pow, args } if matches!(args[0], Expr::Id { .. }) => {
            Some((&args[0], with_number(&args[1])?))
        }
        _ => None,
    }
}

/// `(x^y)²` is `x^(2·y)`, `√x·x` is `x^(3/2)`.
pub(crate) fn joined(e: Expr) -> Expr {
    match e {
        Expr::Apply { op, args } => {
            let args: Vec<Expr> = args.into_iter().map(joined).collect();
            if op == Op::Pow
                && let [a, k] = args.as_slice()
                && let Expr::Apply { op: Op::Pow, args: inner } = strip(a)
                && let (Some(j), Some(r)) = (polynomial_with(&inner[1], true), with_number(k))
                && r.1 == 1
                && r.0 > 0
                && !whole(&inner[1])
                && let Some(new) = plain::times(&j, &Factors::new(), r).and_then(|s| show(&s))
            {
                return Expr::apply(Op::Pow, [inner[0].clone(), new]);
            }
            if op == Op::Mult {
                return product(Expr::Apply { op, args });
            }
            Expr::Apply { op, args }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(joined(*a))),
        e => e,
    }
}

fn product(e: Expr) -> Expr {
    fn flat(e: &Expr, out: &mut Vec<Expr>) {
        match e {
            Expr::Apply { op: Op::Mult, args } => args.iter().for_each(|a| flat(a, out)),
            e => out.push(e.clone()),
        }
    }
    let mut all = vec![];
    flat(&e, &mut all);
    let mut out: Vec<Expr> = vec![];
    let mut changed = false;
    for f in all {
        let place = of_name(&f).and_then(|(b, k)| {
            out.iter()
                .position(|o| of_name(o).is_some_and(|(c, j)| c == b && (j.1 != 1 || k.1 != 1)))
        });
        let both = place.and_then(|i| Some((i, of_name(&out[i])?.1, of_name(&f)?)));
        let sum = both.and_then(|(i, j, (b, k))| {
            Some((i, rat(j.0 * k.1 + k.0 * j.1, j.1.checked_mul(k.1)?)?, b.clone()))
        });
        match sum {
            Some((i, (1, 1), b)) => out[i] = b,
            Some((i, r, b)) => out[i] = power(&b, exponent(r)),
            None => {
                out.push(f);
                continue;
            }
        }
        changed = true;
    }
    if !changed {
        return e;
    }
    out.into_iter().reduce(|a, b| Expr::apply(Op::Mult, [a, b])).unwrap_or(e)
}

/// `4^x` for `2^(2·x)`: a whole base takes the number of the exponent.
pub(crate) fn number_into_base(a: &Expr, k: &Expr) -> Option<(Expr, Expr)> {
    let base = with_number(a).filter(|r| r.1 == 1 && r.0 > 1)?;
    let s = polynomial_with(k, true).filter(|s| s.len() == 1)?;
    let (f, r) = s.iter().next()?;
    if f.is_empty() || r.1 != 1 || r.0 < 2 {
        return None;
    }
    let n = base.0.checked_pow(r.0.try_into().ok()?)?;
    Some((Expr::real(n.to_string()), show(&Sum::from([(f.clone(), (1, 1))]))?))
}

impl Fricas {
    /// `e` with a letter for every open power. With `apart` those are taken apart first: `2·2^x` for
    /// `2^(x + 1)`.
    fn open_powers(
        &mut self,
        e: &Expr,
        apart: bool,
        seen: &mut Hidden,
    ) -> Result<Option<Expr>, String> {
        Ok(Some(match e {
            Expr::Apply { op: Op::Pow, args } if is_open(e) => {
                let how = if apart { Task::Expand } else { Task::Simplify };
                let of_e = matches!(strip(&args[0]), Expr::Id { name, .. } if name.base == "e");
                let a = if of_e {
                    strip(&args[0]).clone()
                } else {
                    self.evaluate(strip(&args[0]), &how)?
                };
                let k = self.evaluate(strip(&args[1]), &how)?;
                if with_number(&k) == Some((1, 2)) {
                    return Ok(Some(keep(seen, POWER, Expr::apply(Op::Sqrt, [a]))));
                }
                let k = with_number(&k).map_or(k, exponent);
                if !apart {
                    return Ok(Some(keep(seen, POWER, power(&a, k))));
                }
                let Some(s) = polynomial_with(&k, true) else { return Ok(None) };
                // `(2·x)^y` is `2^y·x^y`.
                let mut bases = vec![a.clone()];
                if let Some(p) = polynomial_with(&a, false).filter(|p| p.len() == 1)
                    && let Some((f, r)) = p.iter().next()
                    && r.0 > 1
                    && !f.is_empty()
                {
                    let Some(rest) = show(&Sum::from([(f.clone(), (1, 1))])) else {
                        return Ok(None);
                    };
                    bases = vec![Expr::real(r.0.to_string()), rest];
                }
                let mut out: Option<Expr> = None;
                for b in &bases {
                    for (f, r) in &s {
                        let below = f.is_empty() && r.0 < 0 && r.1 == 1;
                        let one = if f.is_empty() && r.1 == 1 {
                            let k = Expr::real(r.0.unsigned_abs().to_string());
                            let p = if r.0.abs() == 1 { b.clone() } else { power(b, k) };
                            if of_e { keep(seen, '\u{1}', p) } else { in_brackets(p) }
                        } else {
                            let Some(k) = show(&Sum::from([(f.clone(), *r)])) else {
                                return Ok(None);
                            };
                            keep(seen, POWER, power(b, k))
                        };
                        let op = if below { Op::Div } else { Op::Mult };
                        out = Some(match out {
                            None if below => Expr::apply(Op::Div, [Expr::real("1"), one]),
                            None => one,
                            Some(o) => Expr::apply(op, [o, one]),
                        });
                    }
                }
                return Ok(out);
            }
            Expr::Parens(a) => match self.open_powers(a, apart, seen)? {
                Some(a) => Expr::Parens(Box::new(a)),
                None => return Ok(None),
            },
            Expr::Apply {
                op: op @ (Op::Plus | Op::Minus | Op::Neg | Op::Mult | Op::Scale | Op::Div | Op::Pow),
                args,
            } => {
                let mut new = vec![];
                for a in args {
                    match self.open_powers(a, apart, seen)? {
                        Some(a) => new.push(a),
                        None => return Ok(None),
                    }
                }
                Expr::Apply { op: *op, args: new }
            }
            Expr::Apply { op: Op::Sqrt, args } if matches!(strip(&args[0]), Expr::Id { .. }) => {
                keep(seen, POWER, Expr::apply(Op::Sqrt, [strip(&args[0]).clone()]))
            }
            Expr::Id { .. } | Expr::Call { .. } => e.clone(),
            Expr::Real(s) if hypatia_model::imag_literal(s).is_none() => e.clone(),
            _ => return Ok(None),
        }))
    }

    /// Plain `→` (or `expand` with `apart`) of a formula with open powers.
    pub(crate) fn with_open_powers(
        &mut self,
        e: &Expr,
        apart: bool,
    ) -> Result<Option<Expr>, String> {
        let mut seen = Hidden::new();
        let Some(body) = self.open_powers(e, apart, &mut seen)? else { return Ok(None) };
        let done = if apart {
            polynomial_with(&body, true).and_then(|s| show(&s))
        } else {
            plain::tidy(&body)
        };
        Ok(done.map(|d| joined(put_back(d, &seen, false))))
    }
}
