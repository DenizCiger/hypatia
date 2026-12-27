//! One-line text form, for tests, logs and debugging.
use crate::{Expr, Ident, Op, is_index};
use std::fmt::{Display, Formatter, Result};

impl Display for Ident {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        f.write_str(&self.base)?;
        match &self.sub {
            Some(s) => write!(f, "_{s}"),
            None => Ok(()),
        }
    }
}

pub type Strength = u8;

/// Binding strength; a child that binds weaker than its place needs brackets.
pub fn strength(e: &Expr) -> Strength {
    match e {
        Expr::Define { .. } | Expr::Eval { .. } | Expr::SymEval { .. } => 0,
        Expr::Sequence(_) | Expr::Stack(_) => 1,
        Expr::Apply { op, args } => match op {
            Op::Or | Op::Xor | Op::Range => 2,
            Op::And => 3,
            Op::Equal
            | Op::NotEqual
            | Op::Less
            | Op::LessOrEqual
            | Op::Greater
            | Op::GreaterOrEqual
            | Op::ElementOf => 4,
            Op::Plus => 5,
            Op::Minus if args.len() > 1 => 5,
            Op::Mult | Op::Scale | Op::Div | Op::InlineDiv => 6,
            Op::Minus | Op::Neg | Op::Not => 7,
            Op::Pow => 8,
            Op::Factorial | Op::Percent => 9,
            Op::Sqrt
            | Op::NthRoot
            | Op::Abs
            | Op::Norm
            | Op::Vectorize
            | Op::Conjugate
            | Op::FunctionDerivative
            | Op::Index
            | Op::Transpose
            | Op::Column
            | Op::Row
            | Op::Derivative
            | Op::PartDerivative
            | Op::Integral
            | Op::Summation
            | Op::Product
            | Op::Limit(_) => 10,
        },
        _ => 10,
    }
}

fn child(e: &Expr, min: u8, f: &mut Formatter<'_>) -> Result {
    if strength(e) < min { write!(f, "({e})") } else { write!(f, "{e}") }
}

fn list(items: &[Expr], f: &mut Formatter<'_>) -> Result {
    for (i, e) in items.iter().enumerate() {
        if i > 0 {
            f.write_str(", ")?;
        }
        child(e, 2, f)?;
    }
    Ok(())
}

fn apply(op: Op, args: &[Expr], whole: &Expr, f: &mut Formatter<'_>) -> Result {
    let sign = match op {
        Op::Plus => " + ",
        Op::Minus => " - ",
        Op::Mult => "*",
        Op::Div => "/",
        Op::InlineDiv => " ÷ ",
        Op::Pow => "^",
        Op::Equal => " = ",
        Op::NotEqual => " ≠ ",
        Op::Less => " < ",
        Op::LessOrEqual => " ≤ ",
        Op::Greater => " > ",
        Op::GreaterOrEqual => " ≥ ",
        Op::ElementOf => " ∈ ",
        Op::And => " ∧ ",
        Op::Or => " ∨ ",
        Op::Xor => " ⊕ ",
        Op::Range => "..",
        Op::Scale => "",
        Op::Neg
        | Op::Not
        | Op::Sqrt
        | Op::NthRoot
        | Op::Factorial
        | Op::Percent
        | Op::Abs
        | Op::Norm
        | Op::Vectorize
        | Op::Conjugate
        | Op::FunctionDerivative
        | Op::Index
        | Op::Transpose
        | Op::Column
        | Op::Row
        | Op::Derivative
        | Op::PartDerivative
        | Op::Integral
        | Op::Summation
        | Op::Product
        | Op::Limit(_) => "",
    };
    let s = strength(whole);
    match (op, args) {
        (Op::Minus | Op::Neg, [a]) => {
            f.write_str("-")?;
            child(a, s + 1, f)
        }
        (Op::Not, [a]) => {
            f.write_str("¬")?;
            child(a, s + 1, f)
        }
        (Op::Factorial, [a]) => {
            child(a, s + 1, f)?;
            f.write_str("!")
        }
        (Op::FunctionDerivative, [a]) => {
            child(a, 10, f)?;
            f.write_str("′")
        }
        (Op::Transpose, [a]) => {
            child(a, 10, f)?;
            f.write_str("ᵀ")
        }
        (Op::Column, [a, n]) => {
            child(a, 10, f)?;
            write!(f, "⟨{n}⟩")
        }
        (Op::Row, [a, n]) => {
            child(a, 10, f)?;
            write!(f, "⟨{n},⟩")
        }
        (Op::Index, [a]) => child(a, 10, f),
        (Op::Percent, [a]) => {
            child(a, s + 1, f)?;
            f.write_str("%")
        }
        (Op::Scale, [a, b]) => {
            child(a, s, f)?;
            child(b, s + 1, f)
        }
        (Op::Sqrt, [a]) => write!(f, "√({a})"),
        (Op::NthRoot, [n, a]) => write!(f, "root({n}, {a})"),
        (Op::Abs, [a]) => write!(f, "|{a}|"),
        (Op::Norm, [a]) => write!(f, "‖{a}‖"),
        (Op::Conjugate, [a]) => write!(f, "conj({a})"),
        (Op::Vectorize, [a]) => write!(f, "vec({a})"),
        (_, [a, b]) if !sign.is_empty() => {
            // Power groups to the right, everything else to the left.
            let (l, r) = if op == Op::Pow { (s + 1, s) } else { (s, s + 1) };
            child(a, l, f)?;
            f.write_str(sign)?;
            child(b, r, f)
        }
        _ => {
            write!(f, "{op:?}(")?;
            list(args, f)?;
            f.write_str(")")
        }
    }
}

impl Display for Expr {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Expr::Real(v) => f.write_str(v),
            Expr::Str(s) => write!(f, "{s:?}"),
            Expr::Id { name, .. } => write!(f, "{name}"),
            Expr::Placeholder => f.write_str("□"),
            Expr::Parens(e) => write!(f, "({e})"),
            Expr::Apply { op, args } => apply(*op, args, self, f),
            Expr::Call { func, args } if is_index(func) => {
                child(func, 10, f)?;
                f.write_str("[")?;
                list(args, f)?;
                f.write_str("]")
            }
            Expr::Call { func, args } => {
                child(func, 10, f)?;
                f.write_str("(")?;
                list(args, f)?;
                f.write_str(")")
            }
            Expr::Define { lhs, rhs, global } => {
                child(lhs, 1, f)?;
                write!(f, " {} {rhs}", if *global { "≡" } else { ":=" })
            }
            Expr::Eval { expr, unit } => {
                child(expr, 0, f)?;
                f.write_str(" =")?;
                match unit.as_deref() {
                    None | Some(Expr::Placeholder) => Ok(()),
                    Some(u) => write!(f, " [{u}]"),
                }
            }
            Expr::SymEval { expr, command, result } => {
                child(expr, u8::from(!matches!(**expr, Expr::SymEval { .. })), f)?;
                f.write_str(" →")?;
                if let Some(c) = command {
                    write!(f, "[{c}]")?;
                }
                match result {
                    Some(r) => write!(f, " {r}"),
                    None => Ok(()),
                }
            }
            Expr::Sequence(items) => list(items, f),
            Expr::Stack(items) => {
                for (i, e) in items.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" ⏎ ")?;
                    }
                    write!(f, "{e}")?;
                }
                Ok(())
            }
            Expr::Matrix { rows, cols, items } => {
                f.write_str("[")?;
                for r in 0..*rows {
                    if r > 0 {
                        f.write_str("; ")?;
                    }
                    for c in 0..*cols {
                        if c > 0 {
                            f.write_str(" ")?;
                        }
                        match items.get(c * rows + r) {
                            Some(e) => child(e, 2, f)?,
                            None => f.write_str("□")?,
                        }
                    }
                }
                f.write_str("]")
            }
            Expr::Raw(x) => write!(f, "⟨{}⟩", x.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(op: Op, a: Expr, b: Expr) -> Expr {
        Expr::apply(op, [a, b])
    }
    fn n(v: &str) -> Expr {
        Expr::real(v)
    }

    #[test]
    fn brackets_only_where_the_tree_needs_them() {
        let z = op(Op::Div, op(Op::Minus, Expr::id("x"), Expr::id("μ")), Expr::id("σ"));
        assert_eq!(op(Op::Equal, Expr::id("z"), z).to_string(), "z = (x - μ)/σ");
        let a = op(Op::Minus, n("1"), op(Op::Pow, op(Op::Div, n("5"), n("6")), n("4")));
        assert_eq!(a.to_string(), "1 - (5/6)^4");
        let l = op(Op::Minus, op(Op::Minus, n("1"), n("2")), n("3"));
        assert_eq!(l.to_string(), "1 - 2 - 3");
        let r = op(Op::Minus, n("1"), op(Op::Minus, n("2"), n("3")));
        assert_eq!(r.to_string(), "1 - (2 - 3)");
        let neg = Expr::apply(Op::Neg, [op(Op::Plus, n("1"), n("2"))]);
        assert_eq!(neg.to_string(), "-(1 + 2)");
        let p = op(Op::Pow, Expr::apply(Op::Neg, [n("2")]), n("2"));
        assert_eq!(p.to_string(), "(-2)^2");
    }

    #[test]
    fn worksheet_statements() {
        let call = Expr::call(Expr::id("qnorm"), [n("0.2"), n("0"), n("1")]);
        let d = Expr::define(Expr::id("z"), Expr::eval(call));
        assert_eq!(d.to_string(), "z := qnorm(0.2, 0, 1) =");
        let sub = Expr::Id { name: Ident::with_sub("x", "unten"), label: None, contextual: false };
        let s = Expr::SymEval {
            expr: Box::new(op(Op::Equal, n("1"), Expr::id("x"))),
            command: Some(Box::new(Expr::Sequence(vec![Expr::id("solve"), Expr::id("x")]))),
            result: Some(Box::new(n("1"))),
        };
        assert_eq!(Expr::define(sub, s).to_string(), "x_unten := 1 = x →[solve, x] 1");
    }
}
