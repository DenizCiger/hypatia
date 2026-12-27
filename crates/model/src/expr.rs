/// XML we do not understand, kept as written so that saving does not lose it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RawXml(pub String);

/// Stands for the result of an `=` or `→` that has none: the `?` in its place. Only in what is shown, never in a file.
pub const NO_RESULT: &str = "?";

/// A name, with an optional literal subscript (`x_unten`). Two names are the same variable only if
/// both parts are equal.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ident {
    pub base: String,
    pub sub: Option<String>,
}

impl Ident {
    pub fn new(base: impl Into<String>) -> Self {
        Self { base: base.into(), sub: None }
    }

    pub fn with_sub(base: impl Into<String>, sub: impl Into<String>) -> Self {
        Self { base: base.into(), sub: Some(sub.into()) }
    }

    pub fn is_infinity(&self) -> bool {
        self.base == "∞" && self.sub.is_none()
    }
}

/// What kind of name this is; decides its style.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Label {
    Variable,
    Function,
    Keyword,
    Constant,
    Unit,
    Other(String),
}

/// Built-in operators. The variant is the meaning; layout and keys are decided elsewhere.
/// From where a limit goes to its point: `x → 0⁺` is from the right, from larger numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Side {
    #[default]
    Both,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    Plus,
    /// Subtraction with two operands, negation with one.
    Minus,
    Neg,
    Mult,
    /// Implied multiplication, written without a dot: `3λ` (file tag `scale`).
    Scale,
    Div,
    /// `12 ÷ 4` in the line (`Strg+#`): file tag `div` with `inline="true"`. Binds like a product.
    InlineDiv,
    Pow,
    /// Bold equals: a comparison, never an assignment.
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    /// `x ∈ ℝ`, what `solve` gives for an inequality that always holds (file tag `elementOf`).
    ElementOf,
    And,
    Or,
    Not,
    Xor,
    Sqrt,
    /// `[index, radicand]`. A square root is [`Op::Sqrt`], also where the file has an empty index.
    NthRoot,
    Factorial,
    /// Postfix `%`: the operand divided by 100.
    Percent,
    Abs,
    /// `‖x‖` (`Strg+Umschalt+^`), file tag `determinant`; its value is that of [`Op::Abs`].
    Norm,
    /// Postfix prime on a function, `f′` (`Strg+Ä`): its derivative, a function again. `[function]`; `f′(3)` is a call of it.
    FunctionDerivative,
    /// `[variable, degree, body]`, as `d^n/dx^n body`. Arguments are in the order the cursor visits
    /// the places, which is not the order of the file.
    Derivative,
    /// The same, with a curly d.
    PartDerivative,
    /// `[lower, upper, body, variable]`.
    Integral,
    /// `[lower, upper, body]`; the lower place holds the variable `i`, or `i = 1`.
    Summation,
    Product,
    /// `[variable, point, body]`, in the order of the cursor's places (the sign stops between them hold
    /// nothing). The file's `limit` has the variable and body in a lambda.
    Limit(Side),
    /// Marks the function of an index, `v[i]`: `Call { func: Apply(Index, [v]), args: [i, ...] }`, so that editing
    /// treats the indices like the arguments of a call (file tag `indexer`).
    Index,
    /// Postfix `ᵀ` (`Strg+Umschalt+T`), file tag `transpose`.
    Transpose,
    /// `[matrix, n]`, the n-th column `A⟨n⟩` (`Strg+Umschalt+C`), file tag `matcol`.
    Column,
    /// `[matrix, n]`, the n-th row (`Strg+Umschalt+R`), file tag `matrow`.
    Row,
    /// Vectorize `Strg+Umschalt+6`: the arrow over its argument, file tag `vectorize`; operators inside work element by element.
    Vectorize,
    /// The bar of the complex conjugate over its argument (`Strg+Umschalt+9`), file tag `conjugate`.
    Conjugate,
    /// `[start, end]` or `[Sequence([start, next]), end]`: `0..5`, `1,3..9` (file tag `range`).
    Range,
}

#[derive(Debug, Clone, PartialEq, Hash)]
pub enum Expr {
    /// The literal as typed (`0.80` stays `0.80`). A trailing `i` or `j` makes it an imaginary
    /// number (`4i`, file tag `imag`): see [`imag_literal`].
    Real(String),
    Str(String),
    /// `contextual` mirrors the file attribute `label-is-contextual`.
    Id {
        name: Ident,
        label: Option<Label>,
        contextual: bool,
    },
    Placeholder,
    Parens(Box<Expr>),
    Apply {
        op: Op,
        args: Vec<Expr>,
    },
    Call {
        func: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `lhs := rhs`
    Define {
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        /// Written `≡` (`Strg+Umschalt+Ö`, file tag `globalDefine`): holds for the whole sheet.
        global: bool,
    },
    /// `expr =`; `unit` is the unit placeholder after the result.
    Eval {
        expr: Box<Expr>,
        unit: Option<Box<Expr>>,
    },
    /// `expr → result`, with the keyword part above the arrow (`solve, μ`). The result is as stored.
    SymEval {
        expr: Box<Expr>,
        command: Option<Box<Expr>>,
        result: Option<Box<Expr>>,
    },
    Sequence(Vec<Expr>),
    /// Several keyword lines one above the other over one arrow (`solve, x` over `float, 4`); each
    /// is a `command` in the file. Only ever the command of a [`Expr::SymEval`].
    Stack(Vec<Expr>),
    /// A matrix or vector; `items` run down the columns, as in the file.
    Matrix {
        rows: usize,
        cols: usize,
        items: Vec<Expr>,
    },
    Raw(RawXml),
}

/// How deep a formula can be. Mathcad opens a sum of 200 numbers, which is as deep, and calls one of 210
/// damaged. Everything that walks through formulas needs a stack for it.
pub const MAX_DEPTH: usize = 200;

/// Whether `e` is the function part of an index, see [`Op::Index`].
pub fn is_index(e: &Expr) -> bool {
    matches!(e, Expr::Apply { op: Op::Index, .. })
}

impl Expr {
    pub fn real(v: impl Into<String>) -> Self {
        Self::Real(v.into())
    }

    pub fn id(name: impl Into<String>) -> Self {
        Self::Id { name: Ident::new(name), label: None, contextual: false }
    }

    pub fn apply(op: Op, args: impl Into<Vec<Expr>>) -> Self {
        Self::Apply { op, args: args.into() }
    }

    pub fn call(func: Expr, args: impl Into<Vec<Expr>>) -> Self {
        let mut args = args.into();
        // The only argument cannot be a list: written down it is several arguments.
        if let [Self::Sequence(all)] = args.as_mut_slice()
            && !all.is_empty()
        {
            args = std::mem::take(all);
        }
        Self::Call { func: Box::new(func), args }
    }

    pub fn define(lhs: Expr, rhs: Expr) -> Self {
        Self::Define { lhs: Box::new(lhs), rhs: Box::new(rhs), global: false }
    }

    pub fn eval(expr: Expr) -> Self {
        Self::Eval { expr: Box::new(expr), unit: None }
    }

    /// The parts it is directly made of.
    pub fn parts(&self) -> impl Iterator<Item = &Expr> {
        let (one, two, three, all): (Option<&Expr>, Option<&Expr>, Option<&Expr>, &[Expr]) =
            match self {
                Self::Real(_)
                | Self::Str(_)
                | Self::Id { .. }
                | Self::Placeholder
                | Self::Raw(_) => (None, None, None, &[]),
                Self::Parens(a) => (Some(a), None, None, &[]),
                Self::Call { func, args } => (Some(func), None, None, args),
                Self::Define { lhs, rhs, .. } => (Some(lhs), Some(rhs), None, &[]),
                Self::Eval { expr, unit } => (Some(expr), unit.as_deref(), None, &[]),
                Self::SymEval { expr, command, result } => {
                    (Some(expr), command.as_deref(), result.as_deref(), &[])
                }
                Self::Apply { args: all, .. }
                | Self::Sequence(all)
                | Self::Stack(all)
                | Self::Matrix { items: all, .. } => (None, None, None, all),
            };
        [one, two, three].into_iter().flatten().chain(all)
    }

    pub fn parts_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        type One<'a> = Option<&'a mut Expr>;
        let (one, two, three, all): (One, One, One, &mut [Expr]) = match self {
            Self::Real(_) | Self::Str(_) | Self::Id { .. } | Self::Placeholder | Self::Raw(_) => {
                (None, None, None, &mut [])
            }
            Self::Parens(a) => (Some(a), None, None, &mut []),
            Self::Call { func, args } => (Some(func), None, None, args),
            Self::Define { lhs, rhs, .. } => (Some(lhs), Some(rhs), None, &mut []),
            Self::Eval { expr, unit } => (Some(expr), unit.as_deref_mut(), None, &mut []),
            Self::SymEval { expr, command, result } => {
                (Some(expr), command.as_deref_mut(), result.as_deref_mut(), &mut [])
            }
            Self::Apply { args: all, .. }
            | Self::Sequence(all)
            | Self::Stack(all)
            | Self::Matrix { items: all, .. } => (None, None, None, all),
        };
        [one, two, three].into_iter().flatten().chain(all)
    }

    /// Whether more than `limit` of them are inside each other.
    pub fn deeper_than(&self, limit: usize) -> bool {
        limit == 0 || self.parts().any(|p| p.deeper_than(limit - 1))
    }

    /// What Mathcad makes of names and numbers that are not finished when the formula is left: an empty
    /// subscript goes, a point alone is a name (as recorded). Returns whether there was one.
    pub fn tidy(&mut self) -> bool {
        match self {
            Self::Id { name, .. } if name.sub.as_deref() == Some("") => {
                name.sub = None;
                true
            }
            Self::Real(s) if s == "." || s.starts_with('.') && s[1..].ends_with('.') => {
                *self = Self::id(s.as_str());
                true
            }
            Self::Real(s) if s.ends_with('.') && s.matches('.').count() == 2 => {
                let number = Self::real(&s[..s.len() - 1]);
                *self = Self::apply(Op::Scale, [number, Self::id(".")]);
                true
            }
            Self::Real(s) if s.contains(['e', 'E']) && !is_number(s) => {
                *self = number_or_name(s);
                true
            }
            // An empty index of a root is none.
            Self::Apply { op: op @ Op::NthRoot, args }
                if args.len() == 2 && args[0] == Self::Placeholder =>
            {
                *op = Op::Sqrt;
                args.remove(0);
                self.tidy();
                true
            }
            _ => {
                let mut any = false;
                for p in self.parts_mut() {
                    any |= p.tidy();
                }
                any
            }
        }
    }

    /// Take the results behind the `→` of a formula away.
    pub fn forget_results(&mut self) {
        match self {
            // Several arrows in one formula are one in the other.
            Self::SymEval { expr, result, .. } => {
                *result = None;
                expr.forget_results();
            }
            Self::Define { rhs: a, .. } | Self::Eval { expr: a, .. } => a.forget_results(),
            _ => {}
        }
    }
}

/// Whether an operator has a variable of its own, like the `k` of a sum.
pub fn has_variable(op: Op) -> bool {
    matches!(
        op,
        Op::Derivative
            | Op::PartDerivative
            | Op::Integral
            | Op::Summation
            | Op::Product
            | Op::Limit(_)
    )
}

/// Whether an integral's `args` have a limit at `∞` or `−∞`.
pub fn improper(args: &[Expr]) -> bool {
    fn infinite(e: &Expr) -> bool {
        match e {
            Expr::Id { name, .. } => name.is_infinity(),
            Expr::Parens(a) => infinite(a),
            Expr::Apply { op: Op::Neg | Op::Minus, args } if args.len() == 1 => infinite(&args[0]),
            _ => false,
        }
    }
    args.iter().take(2).any(infinite)
}

/// `4i`, `2.5j` or `1e-9i`: the digits and the symbol, if `s` is an imaginary literal.
pub fn imag_literal(s: &str) -> Option<(&str, char)> {
    let symbol = s.chars().last().filter(|c| matches!(c, 'i' | 'j'))?;
    let digits = &s[..s.len() - 1];
    // `-3i`: the minus is part of the number in answers of Mathcad.
    let size = digits.strip_prefix('-').unwrap_or(digits);
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.');
    let good = match size.split_once(['e', 'E']) {
        Some((a, b)) => {
            plain(a) && plain(b.strip_prefix(['+', '-']).unwrap_or(b)) && !b.contains('.')
        }
        None => plain(size),
    };
    good.then_some((digits, symbol))
}

/// Whether a file can hold `s` as a number: `2`, `.5`, `1e-9`, `4i`.
pub fn is_number(s: &str) -> bool {
    let size = imag_literal(s).map_or(s, |(digits, _)| digits);
    size.starts_with(|c: char| c.is_ascii_digit() || c == '.') && size.parse::<f64>().is_ok()
}

/// What `1e309` is after something in it was deleted: without its first digits a name, and without the
/// digits of its exponent a number that has none.
pub fn number_or_name(s: &str) -> Expr {
    let s = s.trim_start_matches(['+', '-']);
    match s.split_once(['e', 'E']) {
        _ if is_number(s) => Expr::real(s),
        Some(("", _)) => Expr::id(s.replace(['+', '-'], "")),
        Some((number, _)) => Expr::real(number),
        None => Expr::real(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_finished_is_tidied_as_in_mathcad() {
        let name = Ident { base: "a".into(), sub: Some(String::new()) };
        let empty = Expr::Id { name, label: None, contextual: false };
        let times = Expr::apply(Op::Scale, [Expr::real("0.5"), Expr::id(".")]);
        for (e, tidy) in [
            (empty, Expr::id("a")),
            (Expr::real("."), Expr::id(".")),
            (Expr::real(".5."), Expr::id(".5.")),
            (Expr::real("0.5."), times),
            (
                Expr::apply(Op::NthRoot, [Expr::Placeholder, Expr::real("4")]),
                Expr::apply(Op::Sqrt, [Expr::real("4")]),
            ),
        ] {
            let sum =
                |e: Expr| Expr::define(Expr::id("x"), Expr::apply(Op::Plus, [Expr::real("2"), e]));
            let mut all = sum(e);
            assert!(all.tidy());
            assert_eq!(all, sum(tidy));
            assert!(!all.tidy());
        }
        assert!(!Expr::real("1.").tidy() && !Expr::real("1.5").tidy());
        // From a damaged file: it stays as it is.
        let three = [Expr::Placeholder, Expr::real("4"), Expr::real("5")];
        assert!(!Expr::apply(Op::NthRoot, three).tidy());
    }

    /// Else the formula is a damaged region when the file is opened again.
    #[test]
    fn what_is_left_of_a_number_with_an_exponent() {
        for s in ["2", ".5", "1.", "1e309", "1e-9", "2.5E+3", "4i", "1e-9i"] {
            assert!(is_number(s), "{s}");
            assert!(!Expr::real(s).tidy(), "{s}");
        }
        for (s, left) in [
            ("e309", Expr::id("e309")),
            ("e-9", Expr::id("e9")),
            ("-9", Expr::real("9")),
            ("1e", Expr::real("1")),
            ("1e-", Expr::real("1")),
            ("2.5e3.1", Expr::real("2.5")),
        ] {
            assert_eq!(number_or_name(s), left, "{s}");
        }
        let mut sum = Expr::apply(Op::Plus, [Expr::real("e309"), Expr::real("1e")]);
        assert!(sum.tidy());
        assert_eq!(sum, Expr::apply(Op::Plus, [Expr::id("e309"), Expr::real("1")]));
    }

    #[test]
    fn several_arrows_forget_all_their_results() {
        let arrow = |e: Expr| Expr::SymEval {
            expr: Box::new(e),
            command: None,
            result: Some(Box::new(Expr::real("2"))),
        };
        let mut e = Expr::define(Expr::id("x"), arrow(arrow(Expr::id("b"))));
        e.forget_results();
        assert!(!format!("{e:?}").contains("Real"), "{e:?}");
    }

    #[test]
    fn a_list_in_a_call_is_its_arguments() {
        let two = [Expr::real("0"), Expr::real("0.5")];
        let list = Expr::call(Expr::id("f"), [Expr::Sequence(two.to_vec())]);
        assert_eq!(list, Expr::call(Expr::id("f"), two));
    }

    #[test]
    fn depth_is_counted() {
        let deep = |n: usize| (1..n).fold(Expr::real("1"), |e, _| Expr::Parens(Box::new(e)));
        assert!(deep(6).deeper_than(5) && !deep(5).deeper_than(5));
        let mut m = Expr::Matrix { rows: 1, cols: 2, items: vec![Expr::Placeholder, deep(5)] };
        assert!(m.deeper_than(5) && !m.deeper_than(6));
        assert_eq!((m.parts().count(), m.parts_mut().count()), (2, 2));
    }
}
