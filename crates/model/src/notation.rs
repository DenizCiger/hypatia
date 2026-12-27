//! Formulas as plain text, the way Mathcad puts them on the clipboard: `(+ 2 (@NEG x))` is `2 + −x`.
//! It reads this back from any text, so formulas can go from one program to the other
//! (recordings, set 33).

use crate::{Expr, Ident, Label, NO_RESULT, Op, RawXml, Side, imag_literal, is_index};

/// Deeper brackets are not read.
const MAX_DEPTH: usize = 100;
/// Nor longer texts.
const MAX_LENGTH: usize = 20_000;

/// Operators written with their operands in the order the cursor visits them.
const OPS: [(Op, &str, usize); 36] = [
    (Op::Plus, "+", 2),
    (Op::Minus, "-", 2),
    (Op::Neg, "@NEG", 1),
    (Op::Mult, "*", 2),
    (Op::Scale, "@SCALE", 2),
    (Op::Div, "/", 2),
    (Op::InlineDiv, "÷", 2),
    (Op::Pow, "^", 2),
    (Op::Equal, "@EQ", 2),
    (Op::NotEqual, "@NEQ", 2),
    (Op::Less, "<", 2),
    (Op::LessOrEqual, "@LEQ", 2),
    (Op::Greater, ">", 2),
    (Op::GreaterOrEqual, "@GEQ", 2),
    (Op::ElementOf, "@ELEMENT_OF", 2),
    (Op::And, "@AND", 2),
    (Op::Or, "@OR", 2),
    (Op::Xor, "@XOR", 2),
    (Op::Not, "@NOT", 1),
    (Op::NthRoot, "@NTHROOT", 2),
    (Op::Factorial, "!", 1),
    (Op::Percent, "%", 1),
    (Op::Abs, "@ABS", 1),
    (Op::Norm, "@DET", 1),
    (Op::FunctionDerivative, "@PRIME", 1),
    (Op::Derivative, "@DERIV", 3),
    (Op::PartDerivative, "@PART_DERIV", 3),
    (Op::Integral, "@INTEGRAL", 4),
    (Op::Summation, "@SUM", 3),
    (Op::Product, "@PRODUCT", 3),
    (Op::Transpose, "@TRANSPOSE", 1),
    (Op::Column, "@COL", 2),
    (Op::Row, "@ROW", 2),
    (Op::Vectorize, "@VECTORIZE", 1),
    (Op::Conjugate, "@CONJUGATE", 1),
    (Op::Range, "@RANGE", 2),
];
const SIDES: [(Side, &str); 3] =
    [(Side::Both, "@TWO_SIDED"), (Side::Left, "@LEFT_HAND"), (Side::Right, "@RIGHT_HAND")];
const LABELS: [(Label, &str); 5] = [
    (Label::Variable, "VARIABLE"),
    (Label::Function, "FUNCTION"),
    (Label::Keyword, "KEYWORD"),
    (Label::Constant, "CONSTANT"),
    (Label::Unit, "UNIT"),
];
const EMPTY: &str = "@PLACEHOLDER";

/// `e` in this notation.
pub fn notation(e: &Expr) -> String {
    let mut out = String::new();
    write(e, &mut out);
    out
}

/// What stands behind `=` is not known here, unless the editor has put it into the place of the unit: the
/// result times the unit, or alone in a `Stack` where the unit is not selected.
fn write_eval(expr: &Expr, unit: Option<&Expr>, out: &mut String) {
    out.push_str("(= ");
    write(expr, out);
    out.push(' ');
    let unknown = Expr::Raw(RawXml(NO_RESULT.into()));
    let (result, unit) = match unit {
        Some(Expr::Stack(alone)) => {
            write(alone.first().unwrap_or(&unknown), out);
            return out.push(')');
        }
        Some(Expr::Apply { op: Op::Scale, args }) if args.len() == 2 => (&args[0], Some(&args[1])),
        unit => (&unknown, unit),
    };
    out.push_str("(@RSCALE ");
    write(result, out);
    out.push(' ');
    match unit {
        None | Some(Expr::Placeholder) => out.push_str("@RPLACEHOLDER"),
        Some(u) => write(u, out),
    }
    out.push_str("))");
}

fn list(head: &str, args: &[&Expr], out: &mut String) {
    out.push('(');
    out.push_str(head);
    for a in args {
        out.push(' ');
        write(a, out);
    }
    out.push(')');
}

fn write_name(name: &Ident, label: Option<&str>, out: &mut String) {
    let plain = match &name.sub {
        Some(sub) => format!("(@ID {} (@SUB {sub}))", name.base),
        None => name.base.clone(),
    };
    match label {
        Some(l) => out.push_str(&format!("(@LABEL {l} {plain})")),
        None => out.push_str(&plain),
    }
}

/// Arguments and indices: `(@SEP (@SEP x y) z)`.
fn separated(items: &[Expr], out: &mut String) {
    match items {
        [] => out.push_str(EMPTY),
        [one] => write(one, out),
        [first @ .., last] => {
            out.push_str("(@SEP ");
            separated(first, out);
            out.push(' ');
            write(last, out);
            out.push(')');
        }
    }
}

/// The left side of a definition: its names are variables.
fn write_defined(e: &Expr, out: &mut String) {
    let variable = |e: &Expr, out: &mut String| match e {
        Expr::Id { name, .. } => write_name(name, Some("VARIABLE"), out),
        e => write(e, out),
    };
    match e {
        Expr::Call { func, args } if !is_index(func) => {
            out.push_str("(@FUNCTION ");
            variable(func, out);
            out.push_str(" (@ARGS ");
            let mut names = args.iter();
            out.push_str(&"(@SEP ".repeat(args.len().saturating_sub(1)));
            match names.next() {
                Some(a) => variable(a, out),
                None => out.push_str(EMPTY),
            }
            for a in names {
                out.push(' ');
                variable(a, out);
                out.push(')');
            }
            out.push_str("))");
        }
        e => variable(e, out),
    }
}

fn write(e: &Expr, out: &mut String) {
    match e {
        Expr::Real(s) => out.push_str(s),
        Expr::Str(s) => out.push_str(&format!("\"{}\"", s.replace('"', "\\\""))),
        Expr::Id { name, label, contextual } => {
            let label = label.as_ref().filter(|_| !contextual).map(|l| match l {
                Label::Other(s) => s.as_str(),
                l => LABELS.iter().find(|(k, _)| k == l).map_or("VARIABLE", |(_, s)| s),
            });
            write_name(name, label, out);
        }
        Expr::Parens(a) => list("@PARENS", &[a], out),
        Expr::Apply { op, args } => write_apply(*op, args, out),
        Expr::Call { func, args } => match &**func {
            Expr::Apply { op: Op::Index, args: of } => {
                out.push_str("(@INDEX ");
                write(of.first().unwrap_or(&Expr::Placeholder), out);
                out.push(' ');
                separated(args, out);
                out.push(')');
            }
            func => {
                out.push_str("(@APPLY ");
                write(func, out);
                out.push_str(" (@ARGS ");
                separated(args, out);
                out.push_str("))");
            }
        },
        Expr::Define { lhs, rhs, global } => {
            out.push_str(if *global { "(@GLOBAL_DEF " } else { "(:= " });
            write_defined(lhs, out);
            out.push(' ');
            write(rhs, out);
            out.push(')');
        }
        Expr::Eval { expr, unit } => write_eval(expr, unit.as_deref(), out),
        Expr::SymEval { expr, command, result } => {
            out.push_str("(@SYM_EVAL ");
            write(expr, out);
            out.push_str(" (@KW_STACK");
            let lines = match command.as_deref() {
                Some(Expr::Stack(lines)) => lines.as_slice(),
                Some(one) => std::slice::from_ref(one),
                None => &[Expr::Placeholder],
            };
            for l in lines {
                out.push(' ');
                write(l, out);
            }
            out.push_str(") ");
            match result {
                Some(r) => write(r, out),
                None => out.push_str("@RESULT"),
            }
            out.push(')');
        }
        Expr::Sequence(items) | Expr::Stack(items) => separated(items, out),
        Expr::Matrix { rows, cols, items } => {
            out.push_str(&format!("(@MATRIX {rows} {cols}"));
            for at in (0..*rows).flat_map(|r| (0..*cols).map(move |c| c * rows + r)) {
                out.push(' ');
                write(items.get(at).unwrap_or(&Expr::Placeholder), out);
            }
            out.push(')');
        }
        Expr::Raw(RawXml(s)) if s == NO_RESULT => out.push_str("@RESULT"),
        // A matrix in a matrix shows its size.
        Expr::Raw(RawXml(s)) if s.starts_with('[') => {
            out.push_str(&format!("(@COLLAPSED_MATRIX \"{s}\")"));
        }
        Expr::Placeholder | Expr::Raw(_) => out.push_str(EMPTY),
    }
}

fn write_apply(op: Op, args: &[Expr], out: &mut String) {
    let all: Vec<&Expr> = args.iter().collect();
    match (op, args) {
        (Op::Minus, [a]) => list("@NEG", &[a], out),
        (Op::Sqrt, [a]) => list("@NTHROOT", &[&Expr::Placeholder, a], out),
        (Op::Range, [Expr::Sequence(from), end]) if from.len() == 2 => {
            list("@STEPRANGE", &[&from[0], &from[1], end], out);
        }
        (Op::Limit(side), [variable, point, body]) => {
            let side = SIDES.iter().find(|(s, _)| *s == side).map_or("", |(_, w)| w);
            out.push_str("(@LIMIT ");
            write(variable, out);
            out.push(' ');
            write(point, out);
            out.push_str(&format!(" {side} "));
            write(body, out);
            out.push(')');
        }
        // `k = 1` below a sum.
        (Op::Summation | Op::Product, [Expr::Apply { op: Op::Equal, args: from }, end, body]) => {
            out.push_str(if op == Op::Summation { "(@SUM " } else { "(@PRODUCT " });
            list("@IS", &from.iter().collect::<Vec<_>>(), out);
            for a in [end, body] {
                out.push(' ');
                write(a, out);
            }
            out.push(')');
        }
        _ => match OPS.iter().find(|(o, ..)| *o == op) {
            Some((_, head, _)) => list(head, &all, out),
            None => out.push_str(EMPTY),
        },
    }
}

/// A formula from any text, as Mathcad makes one of what is pasted into a formula: this notation, else a
/// number, a name, or with a space in it a string. `None`: nothing is pasted.
pub fn formula_from_text(s: &str) -> Option<Expr> {
    let s = s.trim();
    if s.is_empty() || s.len() > MAX_LENGTH {
        return None;
    }
    if s.starts_with(['(', '"']) {
        let mut tokens = tokens(s)?.into_iter().peekable();
        match read(&mut tokens, 0).filter(|_| tokens.peek().is_none()) {
            Some(Ok(e)) => return Some(e),
            Some(Err(Known)) => return None,
            None => {}
        }
    }
    if s.contains('\n') {
        return None;
    }
    if s.contains(char::is_whitespace) {
        return Some(Expr::Str(s.to_owned()));
    }
    atom(&s.replace(['(', ')'], ""))
}

fn is_number(s: &str) -> bool {
    let digits = imag_literal(s).map_or(s, |(digits, _)| digits);
    let one = |c| s.matches(c).count();
    digits.contains(|c: char| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && one('.') <= 1
}

fn atom(s: &str) -> Option<Expr> {
    if is_number(s) {
        return Some(Expr::real(s));
    }
    // `7a`, `1,5` and `2%` are nothing.
    let bad = s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit() || c == '.');
    (!bad).then(|| Expr::id(s))
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Open,
    Close,
    Str(String),
    Word(String),
}

fn tokens(s: &str) -> Option<Vec<Token>> {
    let mut out = vec![];
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        rest = match c {
            '(' | ')' => {
                out.push(if c == '(' { Token::Open } else { Token::Close });
                after
            }
            '"' => {
                // A quotation mark in a text is written `\"`.
                let mut from = 0;
                let end = loop {
                    let at = from + after.get(from..)?.find('"')?;
                    if !after[..at].ends_with('\\') {
                        break at;
                    }
                    from = at + 1;
                };
                out.push(Token::Str(after[..end].replace("\\\"", "\"")));
                &after[end + 1..]
            }
            c if c.is_whitespace() => after,
            _ => {
                let end = rest.find(|c: char| c.is_whitespace() || "()\"".contains(c));
                let (word, after) = rest.split_at(end.unwrap_or(rest.len()));
                out.push(Token::Word(word.to_owned()));
                after
            }
        };
    }
    Some(out)
}

/// The words are known, but it makes no formula.
struct Known;
type Tokens = std::iter::Peekable<std::vec::IntoIter<Token>>;

/// The next expression. `None` if it is not this notation.
fn read(t: &mut Tokens, depth: usize) -> Option<Result<Expr, Known>> {
    if depth > MAX_DEPTH {
        return None;
    }
    match t.next()? {
        Token::Close => None,
        Token::Str(s) => Some(Ok(Expr::Str(s))),
        Token::Word(w) if matches!(w.as_str(), EMPTY | "@RPLACEHOLDER" | "@RESULT") => {
            Some(Ok(Expr::Placeholder))
        }
        Token::Word(w) if w.starts_with('@') && w.len() > 1 => None,
        Token::Word(w) => Some(atom(&w).ok_or(Known)),
        Token::Open => {
            let Token::Word(head) = t.next()? else { return None };
            // The words of these are no expressions.
            let word = |t: &mut Tokens| match t.next() {
                Some(Token::Word(w)) => Some(w),
                _ => None,
            };
            let close = |t: &mut Tokens| (t.next() == Some(Token::Close)).then_some(());
            match head.as_str() {
                "@LABEL" => {
                    let kind = word(t)?;
                    let label = LABELS.iter().find(|(_, w)| *w == kind).map(|(l, _)| l.clone());
                    let inner = read(t, depth + 1)?;
                    close(t)?;
                    let Ok(Expr::Id { name, .. }) = inner else { return Some(Err(Known)) };
                    // Mathcad finds out by itself that a name is a variable.
                    let label =
                        label.unwrap_or(Label::Other(kind)).into_other_than(&Label::Variable);
                    return Some(Ok(Expr::Id { name, label, contextual: false }));
                }
                "@ID" => {
                    let base = word(t)?;
                    let sub = match (t.next()?, t.next()?) {
                        (Token::Open, Token::Word(w)) if w == "@SUB" => word(t)?,
                        _ => return None,
                    };
                    close(t)?;
                    close(t)?;
                    let name = Ident::with_sub(base, sub);
                    return Some(Ok(Expr::Id { name, label: None, contextual: false }));
                }
                "@LIMIT" => {
                    let (variable, point) = (read(t, depth + 1)?, read(t, depth + 1)?);
                    let side = word(t)?;
                    let body = read(t, depth + 1)?;
                    close(t)?;
                    let side = SIDES.iter().find(|(_, w)| *w == side).map(|(s, _)| *s);
                    return Some(match (side, variable, point, body) {
                        (Some(s), Ok(v), Ok(p), Ok(b)) => {
                            Ok(Expr::apply(Op::Limit(s), vec![v, p, b]))
                        }
                        _ => Err(Known),
                    });
                }
                _ => {}
            }
            let (mut args, mut bad) = (vec![], false);
            while *t.peek()? != Token::Close {
                match read(t, depth + 1)? {
                    Ok(e) => args.push(e),
                    Err(Known) => bad = true,
                }
            }
            t.next();
            let made = build(&head, args)?;
            Some(if bad { Err(Known) } else { made })
        }
    }
}

impl Label {
    fn into_other_than(self, usual: &Label) -> Option<Label> {
        (self != *usual).then_some(self)
    }
}

/// What the brackets with this first word stand for. `None` for an unknown word.
fn build(head: &str, mut args: Vec<Expr>) -> Option<Result<Expr, Known>> {
    // Missing operands are empty, further ones are left out.
    let fill = |mut args: Vec<Expr>, n: usize| {
        args.resize(n, Expr::Placeholder);
        args
    };
    let two = |args: Vec<Expr>| {
        let mut a = fill(args, 2).into_iter();
        let mut next = || Box::new(a.next().unwrap_or(Expr::Placeholder));
        (next(), next())
    };
    let items = |e: Expr| if let Expr::Sequence(items) = e { items } else { vec![e] };
    Some(Ok(match head {
        "@PARENS" => Expr::Parens(two(args).0),
        ":=" | "@GLOBAL_DEF" => {
            let (lhs, rhs) = two(args);
            Expr::Define { lhs, rhs, global: head != ":=" }
        }
        "=" => {
            let (expr, unit) = two(args);
            Expr::Eval { expr, unit: Some(*unit).filter(|u| *u != Expr::Placeholder).map(Box::new) }
        }
        // In a result, for a matrix in a matrix.
        "@COLLAPSED_MATRIX" => Expr::Placeholder,
        // The result and its unit.
        "@RSCALE" => *two(args).1,
        "@SYM_EVAL" => {
            let (expr, command) = two(args);
            let command = Some(command).filter(|c| **c != Expr::Placeholder);
            Expr::SymEval { expr, command, result: None }
        }
        "@KW_STACK" => match args.len() {
            0 | 1 => *two(args).0,
            _ => Expr::Stack(args),
        },
        "@SEP" => Expr::Sequence(args.into_iter().flat_map(items).collect()),
        "@ARGS" => match args.pop() {
            Some(e) => Expr::Sequence(items(e)),
            None => Expr::Sequence(vec![Expr::Placeholder]),
        },
        "@APPLY" | "@FUNCTION" => {
            let (func, list) = two(args);
            Expr::Call { func, args: items(*list) }
        }
        "@INDEX" => {
            let (of, list) = two(args);
            Expr::call(Expr::apply(Op::Index, vec![*of]), items(*list))
        }
        "@IS" => Expr::apply(Op::Equal, fill(args, 2)),
        "@STEPRANGE" => {
            let mut a = fill(args, 3);
            let end = a.pop().unwrap_or(Expr::Placeholder);
            Expr::apply(Op::Range, vec![Expr::Sequence(a), end])
        }
        "@NTHROOT" => {
            let (index, of) = two(args);
            match *index {
                Expr::Placeholder => Expr::apply(Op::Sqrt, vec![*of]),
                index => Expr::apply(Op::NthRoot, vec![index, *of]),
            }
        }
        "@MATRIX" => {
            let size = |e: Option<&Expr>| match e {
                Some(Expr::Real(s)) => s.parse::<usize>().ok().filter(|n| (1..=100).contains(n)),
                _ => None,
            };
            let (Some(rows), Some(cols)) = (size(args.first()), size(args.get(1))) else {
                return Some(Err(Known));
            };
            let cells = fill(args.split_off(2), rows * cols);
            let at = (0..cols).flat_map(|c| (0..rows).map(move |r| r * cols + c));
            Expr::Matrix { rows, cols, items: at.map(|i| cells[i].clone()).collect() }
        }
        head => {
            let Some((op, _, n)) = OPS.iter().find(|(_, w, _)| *w == head) else {
                // `(abc)` is the name alone.
                return if args.is_empty() { atom(head).map(Ok) } else { None };
            };
            Expr::apply(*op, fill(args, *n))
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Mathcad gave for a formula, and that it reads back the same.
    #[test]
    fn notation_is_read_and_written_as_in_mathcad() {
        for s in [
            "(+ 2 1)",
            "(:= (@LABEL VARIABLE a) (/ b 2))",
            "(:= (@FUNCTION (@LABEL VARIABLE f) (@ARGS (@LABEL VARIABLE x))) (^ x 2))",
            "(:= (@LABEL VARIABLE (@ID a (@SUB b))) 5)",
            "(@APPLY sin (@ARGS (+ x 1)))",
            "(@APPLY f (@ARGS (@SEP (@SEP x y) z)))",
            "(@APPLY f (@ARGS @PLACEHOLDER))",
            "(@APPLY (@ID a (@SUB b)) (@ARGS x))",
            "(^ x (@NEG 2))",
            "(@SCALE 2 x)",
            "(@INDEX v (@SEP 1 2))",
            "(÷ 12 4)",
            "(+ (@DET ab) 1)",
            "(@GLOBAL_DEF (@LABEL VARIABLE gg) 7)",
            "(= x (@RSCALE @RESULT @RPLACEHOLDER))",
            "\"ab c\"",
            r#""ab\"""#,
            "(@NTHROOT @PLACEHOLDER x)",
            "(@NTHROOT 3 x)",
            "(- 3 (@ABS x))",
            "(@STEPRANGE a b c)",
            "(@RANGE 1 5)",
            "(+ (+ x a) 2)",
            "(@LABEL CONSTANT ∞)",
            "(@SYM_EVAL (+ x a) (@KW_STACK @PLACEHOLDER) @RESULT)",
            "(@INTEGRAL 0 1 (* 2 x) x)",
            "(@DERIV x 2 (@APPLY f (@ARGS x)))",
            "(@PART_DERIV x @PLACEHOLDER x)",
            "(@SUM (@IS k 1) 5 k)",
            "(@PRODUCT (@IS k 1) 5 k)",
            "(@SUM k @PLACEHOLDER @PLACEHOLDER)",
            "(@LIMIT x 0 @TWO_SIDED x)",
            "(@LIMIT x 0 @LEFT_HAND x)",
            "(* (@PARENS (+ a b)) c)",
            "(@MATRIX 2 2 1 2 @PLACEHOLDER 3)",
            "(@AND (@LEQ x 2) (@NOT (@EQ a b)))",
            "(% (! n))",
            "(@COL A 1)",
            "3i",
        ] {
            assert_eq!(formula_from_text(s).map(|e| notation(&e)).as_deref(), Some(s));
        }
        // The result is worked out anew.
        let e = formula_from_text(
            "(= m (@RSCALE (@MATRIX 1 2 (@COLLAPSED_MATRIX \"[1 × 2]\") (@NEG (% 2))) @RPLACEHOLDER))",
        );
        assert_eq!(
            e.map(|e| notation(&e)).as_deref(),
            Some("(= m (@RSCALE @RESULT @RPLACEHOLDER))")
        );
        let m = formula_from_text("(@MATRIX 2 2 1 2 3 4)");
        let items = ["1", "3", "2", "4"].map(Expr::real).to_vec();
        assert_eq!(m, Some(Expr::Matrix { rows: 2, cols: 2, items }));
    }

    #[test]
    fn any_text_is_read_as_mathcad_does() {
        let string = |s: &str| Some(Expr::Str(s.into()));
        let plus = |a: Expr, b: Expr| Some(Expr::apply(Op::Plus, vec![a, b]));
        for (s, want) in [
            ("abc", Some(Expr::id("abc"))),
            (" ab ", Some(Expr::id("ab"))),
            ("(abc)", Some(Expr::id("abc"))),
            ("x+y/2", Some(Expr::id("x+y/2"))),
            ("f(x)", Some(Expr::id("fx"))),
            ("-5", Some(Expr::id("-5"))),
            ("12.5", Some(Expr::real("12.5"))),
            (".5", Some(Expr::real(".5"))),
            ("hallo welt", string("hallo welt")),
            ("(a b)", string("(a b)")),
            ("(+ 1", string("(+ 1")),
            ("3 + 4", string("3 + 4")),
            ("(+ (foo 1) 2)", string("(+ (foo 1) 2)")),
            ("(@NE a b)", string("(@NE a b)")),
            ("( + 2\n1 )", plus(Expr::real("2"), Expr::real("1"))),
            ("(+ 1 2 3)", plus(Expr::real("1"), Expr::real("2"))),
            ("(+ 1)", plus(Expr::real("1"), Expr::Placeholder)),
            ("(@LIMIT x 0 @LEFT x)", None),
            ("3,5", None),
            ("1e5", None),
            ("7a", None),
            ("1.5.2", None),
            ("eins\nzwei", None),
            ("", None),
        ] {
            assert_eq!(formula_from_text(s), want, "{s}");
        }
        assert_eq!(formula_from_text(&"(+ ".repeat(5000)), string(("(+ ").repeat(5000).trim()));
    }
}
