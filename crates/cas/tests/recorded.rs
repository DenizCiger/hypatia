//! Formulas Mathcad Prime 11 worked out (recordings, set 19), against a real FriCAS; skipped (with a note)
//! where it is not installed, or without the recordings. One block of lines is one sheet:
//! `x**2 + x -> substitute, x==3; float, 4  ==>  12.0`, `None` for no result, `[a | b; c | d]` for a matrix.
use hypatia_cas::Fricas;
use hypatia_eval::{Value, evaluate, evaluate_with};
use hypatia_model::{
    Content, Expr, Frame, Ident, Label, Math, MathResult, Op, Region, Side, Worksheet,
};

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn eat(&mut self, t: &str) -> bool {
        while self.s.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
        let found = self.s[self.at..].starts_with(t.as_bytes());
        if found {
            self.at += t.len();
        }
        found
    }

    fn list(&mut self, close: &str) -> Vec<Expr> {
        let mut all = vec![self.relation()];
        while self.eat(",") {
            all.push(self.relation());
        }
        assert!(self.eat(close), "{} at {}", String::from_utf8_lossy(self.s), self.at);
        all
    }

    fn relation(&mut self) -> Expr {
        let a = self.sum();
        let ops = [
            ("==", Op::Equal),
            ("<=", Op::LessOrEqual),
            (">=", Op::GreaterOrEqual),
            ("<", Op::Less),
            (">", Op::Greater),
        ];
        for (t, op) in ops {
            if self.eat(t) {
                return Expr::apply(op, [a, self.sum()]);
            }
        }
        a
    }

    fn sum(&mut self) -> Expr {
        let mut a = self.product();
        loop {
            let op = if self.eat("+") {
                Op::Plus
            } else if self.eat("-") {
                Op::Minus
            } else {
                return a;
            };
            a = Expr::apply(op, [a, self.product()]);
        }
    }

    fn product(&mut self) -> Expr {
        let mut a = self.sign();
        loop {
            let op = if self.eat("*") {
                Op::Mult
            } else if self.eat("/") {
                Op::Div
            } else {
                return a;
            };
            // Above and below a fraction line there are no brackets.
            let bare = |e: Expr| match e {
                Expr::Parens(e) if op == Op::Div => *e,
                e => e,
            };
            let b = self.sign();
            a = Expr::apply(op, [bare(a), bare(b)]);
        }
    }

    fn sign(&mut self) -> Expr {
        if self.eat("-") { Expr::apply(Op::Neg, [self.sign()]) } else { self.power() }
    }

    fn power(&mut self) -> Expr {
        let a = self.primary();
        if self.eat("**") { Expr::apply(Op::Pow, [a, self.sign()]) } else { a }
    }

    fn primary(&mut self) -> Expr {
        if self.eat("(") {
            let e = self.relation();
            assert!(self.eat(")"));
            return Expr::Parens(Box::new(e));
        }
        if self.eat("[") {
            let rows = self.list("]");
            let cols = match &rows[0] {
                Expr::Matrix { rows, .. } => *rows,
                _ => return Expr::Matrix { rows: rows.len(), cols: 1, items: rows },
            };
            let at = |r: &Expr, c: usize| match r {
                Expr::Matrix { items, .. } => items[c].clone(),
                e => e.clone(),
            };
            let items = (0..cols).flat_map(|c| rows.iter().map(move |r| at(r, c))).collect();
            return Expr::Matrix { rows: rows.len(), cols, items };
        }
        let start = self.at;
        let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'.' || *b == b'_' || *b >= 128;
        while self.s.get(self.at).is_some_and(word) {
            self.at += 1;
        }
        let w = std::str::from_utf8(&self.s[start..self.at]).unwrap();
        assert!(!w.is_empty(), "{} at {start}", String::from_utf8_lossy(self.s));
        if w.as_bytes()[0].is_ascii_digit() || (w.starts_with('.') && w.len() > 1) {
            return Expr::real(w);
        }
        if w == "_" {
            return Expr::Placeholder;
        }
        let name = match w.split_once("__") {
            Some((b, s)) => Ident::with_sub(b, s),
            None => Ident::new(w),
        };
        if self.eat("(") {
            let mut args = self.list(")");
            // `D(x, f)`, `D(x, 2, f)` and `I(a, b, f, x)`.
            if w == "D" {
                if args.len() == 2 {
                    args.insert(1, Expr::Placeholder);
                }
                return Expr::apply(Op::Derivative, args);
            }
            if w == "I" {
                return Expr::apply(Op::Integral, args);
            }
            // `limr(x, 0, f)`: from the right, `liml` from the left.
            if let Some(side) = match w {
                "lim" => Some(Side::Both),
                "limr" => Some(Side::Right),
                "liml" => Some(Side::Left),
                _ => None,
            } {
                return Expr::apply(Op::Limit(side), args);
            }
            // `prime(f)`, `prime(f, x)` is `f′(x)`.
            if w == "prime" {
                let f = Expr::apply(Op::FunctionDerivative, [args.remove(0)]);
                return if args.is_empty() { f } else { Expr::call(f, args) };
            }
            if w == "root" {
                return Expr::apply(Op::NthRoot, args);
            }
            if w == "fact" {
                return Expr::apply(Op::Factorial, args);
            }
            // `at(v, i)` is an index, `sum(i, 0, 3, body)` a sum.
            let op = match w {
                "sqrt" => Some(Op::Sqrt),
                "absv" => Some(Op::Abs),
                "transp" => Some(Op::Transpose),
                "vect" => Some(Op::Vectorize),
                "col" => Some(Op::Column),
                "row" => Some(Op::Row),
                "sum" => Some(Op::Summation),
                "prod" => Some(Op::Product),
                _ => None,
            };
            if w == "at" {
                let base = args.remove(0);
                return Expr::call(Expr::apply(Op::Index, [base]), args);
            }
            if let Some(op @ (Op::Summation | Op::Product)) = op {
                let (var, from) = (args.remove(0), args.remove(0));
                args.insert(0, Expr::apply(Op::Equal, [var, from]));
                return Expr::apply(op, args);
            }
            if let Some(op) = op {
                return Expr::apply(op, args);
            }
            let label = (w.len() > 1).then_some(Label::Function);
            return Expr::call(Expr::Id { name, label, contextual: false }, args);
        }
        Expr::Id { name, label: None, contextual: false }
    }
}

fn read(s: &str) -> Vec<Expr> {
    let mut r = Reader { s: s.trim().as_bytes(), at: 0 };
    let mut all = vec![r.relation()];
    while r.eat(",") {
        all.push(r.relation());
    }
    assert_eq!(r.at, r.s.len(), "{s}");
    all
}

/// A formula, `0..3` or `1, 3..7`.
fn formula(s: &str) -> Expr {
    let Some((from, to)) = s.split_once("..") else { return read(s).remove(0) };
    let mut from = read(from);
    let from = if from.len() == 1 { from.remove(0) } else { Expr::Sequence(from) };
    Expr::apply(Op::Range, [from, read(to).remove(0)])
}

fn statement(line: &str) -> Expr {
    if let Some((a, b)) = line.split_once(":=") {
        let b = if b.contains("->") || b.trim().ends_with('=') { statement(b) } else { formula(b) };
        return Expr::define(read(a).remove(0), b);
    }
    if let Some(b) = line.trim().strip_suffix('=') {
        return Expr::eval(read(b).remove(0));
    }
    let (body, words) = line.rsplit_once("->").unwrap();
    let mut lines: Vec<Expr> = words
        .split(';')
        .filter(|w| !w.trim().is_empty())
        .map(|w| {
            let mut all = read(w);
            if all.len() == 1 { all.remove(0) } else { Expr::Sequence(all) }
        })
        .collect();
    let command = match lines.len() {
        0 => None,
        1 => Some(Box::new(lines.remove(0))),
        _ => Some(Box::new(Expr::Stack(lines))),
    };
    let expr = if body.contains("->") { statement(body) } else { formula(body) };
    Expr::SymEval { expr: Box::new(expr), command, result: None }
}

/// The results of all arrows from the first to the last.
fn show_all(e: &Expr) -> Option<String> {
    let Expr::SymEval { expr, result, .. } = e else { return None };
    let own = result.as_ref().map_or("None".into(), |r| show(r));
    Some(match show_all(expr) {
        Some(before) => format!("{before} > {own}"),
        None => own,
    })
}

/// As the recording was written down: every operation in braces, brackets of the formula as `(…)`.
fn show(e: &Expr) -> String {
    let list = |v: &[Expr]| v.iter().map(show).collect::<Vec<_>>();
    match e {
        Expr::Real(s) => s.clone(),
        Expr::Id { name, .. } => format!("{}{}", name.base, name.sub.as_deref().unwrap_or("")),
        Expr::Parens(a) => format!("({})", show(a)),
        Expr::Placeholder => "_".into(),
        Expr::Call { func, args } if matches!(func.as_ref(), Expr::Apply { op: Op::Index, .. }) => {
            let Expr::Apply { args: base, .. } = func.as_ref() else { return String::new() };
            let base = match &base[0] {
                Expr::Id { name, .. } if name.sub.is_some() => {
                    format!("{}__{}", name.base, name.sub.as_deref().unwrap_or(""))
                }
                e => show(e),
            };
            format!("indexer{{{base}, {}}}", list(args).join(", "))
        }
        Expr::Call { func, args } => format!("{}<{}>", show(func), list(args).join(", ")),
        // A column.
        Expr::Sequence(v) => format!("[{}]", list(v).join("; ")),
        Expr::Matrix { rows, cols, items } => {
            let row = |r: usize| {
                (0..*cols).map(|c| show(&items[c * rows + r])).collect::<Vec<_>>().join(" | ")
            };
            format!("[{}]", (0..*rows).map(row).collect::<Vec<_>>().join("; "))
        }
        Expr::Apply { op, args } => {
            let a = list(args);
            match (op, a.as_slice()) {
                (Op::Plus, [a, b]) => format!("{{{a} + {b}}}"),
                (Op::Minus, [a, b]) => format!("{{{a} - {b}}}"),
                (Op::Mult, [a, b]) => format!("{{{a} * {b}}}"),
                (Op::Div, [a, b]) => format!("{{{a}/{b}}}"),
                (Op::Pow, [a, b]) => format!("{{{a}^{b}}}"),
                (Op::Equal, [a, b]) => format!("{{{a} == {b}}}"),
                (Op::Less, [a, b]) => format!("lessThan{{{a}, {b}}}"),
                (Op::LessOrEqual, [a, b]) => format!("lessOrEqual{{{a}, {b}}}"),
                (Op::Greater, [a, b]) => format!("greaterThan{{{a}, {b}}}"),
                (Op::GreaterOrEqual, [a, b]) => format!("greaterOrEqual{{{a}, {b}}}"),
                (Op::ElementOf, [a, b]) => format!("elementOf{{{a}, {b}}}"),
                (Op::Or, [a, b]) => format!("or{{{a}, {b}}}"),
                // Written as one number in the file.
                (Op::Neg, [a]) if matches!(args[0], Expr::Real(_)) => format!("-{a}"),
                (Op::Neg, [a]) => format!("neg{{{a}}}"),
                (Op::Range, [_, b]) => match &args[0] {
                    Expr::Sequence(v) => format!("range({} {b})", list(v).join(", ")),
                    a => format!("range({} {b})", show(a)),
                },
                (Op::Sqrt, [a]) => format!("nthRoot{{_, {a}}}"),
                (Op::NthRoot, [n, a]) => format!("nthRoot{{{n}, {a}}}"),
                (Op::Factorial, [a]) => format!("factorial{{{a}}}"),
                (Op::Integral, [from, to, body, v]) => format!(
                    "integral{{lambda(boundVars({v}) {body}), lowerBound({from}), upperBound({to})}}"
                ),
                (Op::Summation | Op::Product, [_, to, body]) => {
                    let word = if *op == Op::Product { "product" } else { "summation" };
                    let Expr::Apply { args: from, .. } = &args[0] else { return format!("{a:?}") };
                    format!(
                        "{word}{{lambda(boundVars({}) {body}), lowerBound({}), upperBound({to})}}",
                        show(&from[0]),
                        show(&from[1])
                    )
                }
                (Op::Abs, [a]) => format!("absval{{{a}}}"),
                (Op::Transpose, [a]) => format!("transpose{{{a}}}"),
                (Op::FunctionDerivative, [a]) => format!("{a}′"),
                _ => format!("{op:?}{a:?}"),
            }
        }
        e => format!("{e:?}"),
    }
}

fn asks_for_a_condition<E: ToString>(value: &Result<Option<Value>, E>) -> bool {
    matches!(value, Err(e) if e.to_string().contains("Mit einer Bedingung geht es"))
}

/// The maintainer's recordings are not published (CONTRIBUTING.md): without the folder `lab` there is
/// nothing to compare with. With it, a missing file is a fault.
fn recorded(name: &str) -> Option<String> {
    let lab = concat!(env!("CARGO_MANIFEST_DIR"), "/../../lab");
    if !std::path::Path::new(lab).exists() {
        eprintln!("no recordings: skipped");
        return None;
    }
    let file = format!("{lab}/recorded/cas/{name}.txt");
    Some(std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}")))
}

fn compare_all(name: &str) {
    if let Some(recorded) = recorded(name) {
        compare(&recorded);
    }
}

/// Lines marked with `!` are known to differ.
pub fn compare(recorded: &str) {
    if std::process::Command::new("fricas").arg("--version").output().is_err() {
        eprintln!("FriCAS not installed: skipped");
        return;
    }
    let mut fricas = Fricas::new();
    let (mut wrong, mut count) = (vec![], 0);
    for sheet in recorded.split("\n\n").filter(|s| !s.trim().is_empty()) {
        let lines: Vec<(&str, Option<&str>)> = sheet
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| match l.split_once("  ==>  ") {
                Some((a, b)) => (a, Some(b)),
                None => (l, None),
            })
            .collect();
        let mut ws = Worksheet::default();
        for (i, (l, _)) in lines.iter().enumerate() {
            ws.regions.push(Region {
                id: i as u32,
                frame: Frame { top: 40.0 * i as f64, ..Frame::default() },
                content: Content::Math(Math {
                    expr: statement(l.trim_start_matches('!')),
                    result: MathResult::default(),
                    format: None,
                    kept: None,
                }),
            });
        }
        let outcomes = evaluate_with(&ws, Some(&mut fricas)).unwrap();
        for ((l, want), o) in lines.iter().zip(&outcomes) {
            let Some(want) = want else { continue };
            count += 1;
            let filled = match &o.filled {
                Some(Expr::Define { rhs, .. }) => Some(rhs.as_ref()),
                e => e.as_ref(),
            };
            let got = match filled {
                Some(e @ Expr::SymEval { expr, .. }) if matches!(**expr, Expr::SymEval { .. }) => {
                    show_all(e).unwrap_or_default()
                }
                None if want.contains(" > ") => {
                    want.split(" > ").map(|_| "None").collect::<Vec<_>>().join(" > ")
                }
                Some(Expr::SymEval { result: Some(r), .. }) => show(r),
                // `∫` up to a name behind a pole: a message for Mathcad's program with conditions.
                _ if want.starts_with("program(if(") && asks_for_a_condition(&o.value) => {
                    (*want).into()
                }
                _ => "None".into(),
            };
            // On the sheet an empty index would be a grey box.
            if let Some(Expr::SymEval { result: Some(r), .. }) = filled
                && !l.contains("NthRoot")
                && format!("{r:?}").contains("NthRoot, args: [Placeholder")
            {
                wrong.push(format!("{l}\n    a root with an empty index"));
            }
            if (got == *want) == l.starts_with('!') {
                wrong.push(format!("{l}\n    M {want}\n    H {got}   {:?}", o.value));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {count} differ:\n{}", wrong.len(), wrong.join("\n"));
}

/// For answers fresh from Mathcad, before they are among the tests:
/// `FILES="a b" cargo test --release -p hypatia-cas --test recorded -- --ignored files --nocapture`,
/// each file with an engine of its own.
#[test]
#[ignore = "needs FILES"]
fn files() {
    let names = std::env::var("FILES").unwrap();
    std::thread::scope(|all| {
        for name in names.split_whitespace() {
            all.spawn(move || {
                let recorded = std::fs::read_to_string(name).unwrap();
                let r = std::panic::catch_unwind(|| compare(&recorded));
                let said = r.err().and_then(|e| e.downcast::<String>().ok());
                println!("{name}: {}", said.map_or("same".into(), |s| *s));
            });
        }
    });
}

#[test]
fn simplify_and_substitute() {
    compare_all("simplify");
}

#[test]
fn systems_of_equations() {
    compare_all("systems");
}

#[test]
fn names_before_the_arrow() {
    compare_all("names");
}

#[test]
fn calls_before_the_arrow() {
    compare_all("calls");
}

#[test]
fn solve_before_the_arrow() {
    compare_all("solve");
}

#[test]
fn series_before_the_arrow() {
    compare_all("series");
}

#[test]
fn decimals_before_the_arrow() {
    compare_all("decimals");
}

#[test]
fn derivatives_and_integrals_with_several_names() {
    compare_all("calculus");
}

#[test]
fn derivatives_of_roots() {
    compare_all("roots");
}

#[test]
fn limits_from_one_side_vectorize_and_functions_by_name() {
    compare_all("sides");
}

#[test]
fn powers_with_a_name_in_the_exponent() {
    compare_all("powers");
}

#[test]
fn factors() {
    compare_all("factor");
}

#[test]
fn sines_and_the_like() {
    compare_all("trig");
}

#[test]
fn exponentials_and_numbers() {
    compare_all("exponential");
}

#[test]
fn several_arrows() {
    compare_all("arrows");
}

#[test]
fn derivatives_and_integrals_at_a_place() {
    compare_all("places");
}

#[test]
fn derivatives_and_integrals_with_fractions() {
    compare_all("polynomials");
}

#[test]
fn derivatives_and_integrals_with_decimals() {
    compare_all("calculus-decimals");
}

#[test]
fn equations_with_decimals_and_real_solutions() {
    compare_all("decimal-roots");
}

#[test]
fn logarithms_and_several_powers() {
    compare_all("logs");
}

#[test]
fn roots_of_polynomials() {
    compare_all("radicals");
}

#[test]
fn complex_solutions() {
    compare_all("complex");
}

#[test]
fn partial_fractions_and_coefficients() {
    compare_all("parfrac");
}

#[test]
fn assumptions() {
    compare_all("assume");
}

#[test]
fn explicit_and_clear() {
    compare_all("explicit");
}

#[test]
fn powers_decimals_and_numbers_in_systems() {
    compare_all("equations");
}

#[test]
fn inequalities() {
    compare_all("inequalities");
}

#[test]
fn laplace() {
    compare_all("laplace");
}

#[test]
fn laplace_backwards() {
    compare_all("invlaplace");
}

#[test]
fn z_transform() {
    compare_all("ztrans");
}

#[test]
fn z_transform_backwards() {
    compare_all("invztrans");
}

#[test]
fn fourier() {
    compare_all("fourier");
}

#[test]
fn fourier_backwards() {
    compare_all("invfourier");
}

#[test]
fn inverses_of_matrices_with_names() {
    compare_all("inverse");
}

#[test]
fn ranges_before_the_arrow() {
    compare_all("ranges");
}

/// Relations between numbers, derivatives at a value, places of a vector nobody knows, roots.
#[test]
fn what_is_known_is_worked_out() {
    compare_all("known");
}

/// `Σ` and `Π` up to a name or to `∞`.
#[test]
fn sums_to_a_name_or_to_infinity() {
    compare_all("sums");
}

/// Without a form a `Σ` stays, but nothing is worked out as if there were no names in it.
#[test]
fn sums_without_a_form() {
    compare(
        "D(x,sum(n,1,m,f(n*x))) ->  ==>  Derivative[\"x\", \"_\", \"summation{lambda(boundVars(n) f<{n * x}>), lowerBound(1), upperBound(m)}\"]
D(x,f(x)*x) ->  ==>  Derivative[\"x\", \"_\", \"{f<x> * x}\"]
D(x,f(a)*x) ->  ==>  f<a>
I(0,1,f(x),x) ->  ==>  integral{lambda(boundVars(x) f<x>), lowerBound(0), upperBound(1)}
2*sum(n,1,m,f(n)) ->  ==>  {2 * summation{lambda(boundVars(n) f<n>), lowerBound(1), upperBound(m)}}
sum(n,1,m,sqrt(n*a)) -> substitute,m==3  ==>  {{nthRoot{_, {3 * a}} + nthRoot{_, {2 * a}}} + nthRoot{_, a}}
sum(n,1,m,sqrt(n)) -> substitute,m==k  ==>  summation{lambda(boundVars(n) nthRoot{_, n}), lowerBound(1), upperBound(k)}
x+sum(n,1,m,f(n*x))==0 -> solve,x  ==>  None
x+sum(n,1,m,f(n))==0 -> solve,x  ==>  neg{summation{lambda(boundVars(n) f<n>), lowerBound(1), upperBound(m)}}",
    );
}

/// Several sines and cosines in one formula.
#[test]
fn sums_of_waves() {
    compare_all("waves");
}

/// `expand` and `collect` with functions of several angles.
#[test]
fn angles_expanded() {
    compare_all("angles-expand");
}

/// `collect` by one name and by several.
#[test]
fn collected_by_names() {
    compare_all("collect");
}

/// `expand` with several names, decimals and functions of a sum.
#[test]
fn expanded_sums() {
    compare_all("expand");
}

/// `float` of sums, also after `expand`.
#[test]
fn sums_with_decimals() {
    compare_all("float");
}

/// Integrals of sines and cosines between `−a` and `a`, 0 and `2·a`, 0 and `a`.
#[test]
fn integrals_over_a_span() {
    compare_all("spans");
}

/// Integrals over a pole: a value, `∞` or the condition that is missing.
#[test]
fn integrals_over_a_pole() {
    compare_all("poles");
}

/// Integrals up to a name with roots, `1/(p + q·cos(x))`, `tan(x)` and logarithms.
#[test]
fn integrals_up_to_a_name() {
    compare_all("ends");
}

/// Integrals of powers of `sin(x) + cos(x)`.
#[test]
fn integrals_of_powers_of_a_wave() {
    compare_all("cubes");
}

/// Formulas with `1i` and names.
#[test]
fn formulas_with_i_and_names() {
    compare_all("with-i");
}

/// The results of the three files above are the same number as the formula, for all values of the names
/// that the conditions allow (above 0: below it Mathcad's forms with `atan(…/sin(a))` are off by `π`).
#[test]
fn results_with_i_and_up_to_a_name_have_the_right_value() {
    if std::process::Command::new("fricas").arg("--version").output().is_err() {
        eprintln!("FriCAS not installed: skipped");
        return;
    }
    let Some(files) = ["ends", "cubes", "with-i"].map(recorded).into_iter().collect() else {
        return;
    };
    let files: Vec<String> = files;
    let lines = files.iter().flat_map(|f| f.lines()).filter_map(|l| l.split_once("  ==>  "));
    // Equations, other formulas and rounded numbers are not the same number.
    let lines: Vec<(&str, &str)> = lines
        .filter_map(|(l, _)| l.trim_start_matches('!').split_once("->"))
        .filter(|(f, w)| {
            let other = ["substitute", "float", "solve", "coeffs", "series", "explicit"];
            !f.contains("==") && !f.contains("I(_") && !other.iter().any(|o| w.contains(o))
        })
        .collect();
    let given = |a: f64| -> Vec<Expr> {
        let rest = "x:=0.83 y:=1.7 z:=0.4 k:=1.3 c:=0.9 r:=1.6 n:=2 t:=0.6 ω:=1.1 φ:=0.3 R:=2.2 L:=0.7 C:=1.9 X:=0.8 U:=1.2 s:=0.45 q:=1.15 p:=0.65 φ:=0.3 α:=0.52 β:=0.71";
        let mut all: Vec<Expr> = rest.split(' ').map(statement).collect();
        all.extend([statement(&format!("a:={a}")), statement(&format!("b:={}", a + 0.21))]);
        all
    };
    let check = |lines: &[(&str, &str)]| -> (Vec<String>, usize) {
        let mut fricas = Fricas::new();
        let (mut wrong, mut count) = (vec![], 0);
        for (f, words) in lines {
            let asked = sheet_of(vec![statement(&format!("{f}->{words}"))]);
            let o = evaluate_with(&asked, Some(&mut fricas)).unwrap().remove(0);
            let Some(Expr::SymEval { result: Some(r), .. }) = o.filled else { continue };
            let conditions: Vec<&str> = words
                .split(';')
                .filter_map(|w| w.trim().strip_prefix("assume,"))
                .flat_map(|w| w.split(','))
                .filter(|c| c.contains(['<', '>']))
                .collect();
            let mut found = false;
            for a in [0.31, 0.57, 1.23, 2.6, 3.4] {
                // Mathcad's forms are not right past a pole.
                let past = f.contains("I(1,a,tan(2*x),x)") && a < 0.79;
                if past || f.contains("I(a,0,tan(x),x)") && a > 1.57 {
                    continue;
                }
                let mut all = given(a);
                let before = all.len();
                all.extend(conditions.iter().map(|c| statement(&format!("{c}="))));
                all.push(statement(&format!("{f}=")));
                all.push(Expr::eval(r.as_ref().clone()));
                let mut o = evaluate(&sheet_of(all)).unwrap().split_off(before);
                let mut value = || match o.pop()?.value.ok().flatten()? {
                    v @ (Value::Real(_) | Value::Complex(_)) => Some(numbers(&v)),
                    _ => None,
                };
                let (got, want) = (value(), value());
                let holds =
                    o.iter().all(|o| matches!(&o.value, Ok(Some(Value::Real(v))) if *v == 1.0));
                let (Some(mut got), Some(mut want)) = (got, want) else { continue };
                if !holds {
                    continue;
                }
                found = true;
                got.resize(2, 0.0);
                want.resize(2, 0.0);
                let size = want.iter().fold(1.0f64, |m, w| m.max(w.abs()));
                if got.iter().zip(&want).any(|(g, w)| (g - w).abs() > 1e-6 * size) {
                    wrong.push(format!(
                        "{f}->{words} a = {a}\n   {}\n   {want:?} {got:?}",
                        show(&r)
                    ));
                }
            }
            count += usize::from(found);
        }
        (wrong, count)
    };
    let (wrong, count) = std::thread::scope(|s| {
        let parts: Vec<_> =
            lines.chunks(lines.len().div_ceil(4)).map(|l| s.spawn(|| check(l))).collect();
        parts.into_iter().map(|p| p.join().unwrap()).fold((vec![], 0), |(mut w, n), (v, m)| {
            w.extend(v);
            (w, n + m)
        })
    });
    assert!(count > 350, "only {count} of {} compared", lines.len());
    assert!(wrong.is_empty(), "{} of {count} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// The condition that the message proposes is enough: with it there is a value.
#[test]
fn the_proposed_condition_leads_to_a_value() {
    if std::process::Command::new("fricas").arg("--version").output().is_err() {
        eprintln!("FriCAS not installed: skipped");
        return;
    }
    let mut fricas = Fricas::new();
    let mut answer = |line: &str| {
        let mut ws = Worksheet::default();
        ws.regions.push(Region {
            id: 0,
            frame: Frame::default(),
            content: Content::Math(Math {
                expr: statement(line),
                result: MathResult::default(),
                format: None,
                kept: None,
            }),
        });
        let o = evaluate_with(&ws, Some(&mut fricas)).unwrap().remove(0);
        match (o.filled, o.value) {
            (Some(Expr::SymEval { result: Some(r), .. }), _) => Ok(show(&r)),
            (_, Err(e)) => Err(e.to_string()),
            _ => Err(String::new()),
        }
    };
    let (mut wrong, mut asked) = (vec![], 0);
    let Some(all) = ["poles", "ends"].map(recorded).into_iter().collect() else { return };
    let all: Vec<String> = all;
    let all = all.iter().flat_map(|f| f.lines()).filter(|l| !l.starts_with('#'));
    for line in all.filter_map(|l| l.trim_start_matches('!').split_once(" ->  ==>")) {
        let Err(message) = answer(&format!("{} ->", line.0)) else { continue };
        let Some((_, condition)) = message.split_once("assume, ") else { continue };
        asked += 1;
        let condition = condition.lines().next().unwrap_or_default();
        let typed =
            condition.replace('·', "*").replace('−', "-").replace('√', "sqrt").replace(", ", ",");
        match answer(&format!("{} -> assume,{typed}", line.0)) {
            Ok(value) if !value.contains("integral{") => {}
            other => wrong.push(format!("{} with {typed}: {other:?}", line.0)),
        }
    }
    assert!(asked > 40, "only {asked} messages");
    assert!(wrong.is_empty(), "{} of {asked}:\n{}", wrong.len(), wrong.join("\n"));
}

/// `simplify` with sines and cosines.
#[test]
fn angles_simplified() {
    compare_all("angles-simplify");
}

/// Integrals of sines and cosines.
#[test]
fn angles_integrated() {
    compare_all("angles-integral");
}

/// `Σ` and `Π` of fractions between numbers.
#[test]
fn sums_of_fractions() {
    compare_all("fractions");
}

/// Products of matrices with a minus in them.
#[test]
fn products_of_matrices() {
    compare_all("products");
}

/// Sums, products and fractions of names, roots and powers as they are typed.
#[test]
fn plain_formulas() {
    compare_all("plain");
}

/// Every number in a value.
fn numbers(v: &Value) -> Vec<f64> {
    match v {
        Value::Real(x) => vec![*x],
        Value::Complex(z) => vec![z.re, z.im],
        Value::Matrix(m) => m.data.clone(),
        Value::Nested(n) => n.items.iter().flat_map(numbers).collect(),
        v => panic!("no number: {v:?}"),
    }
}

fn sheet_of(all: Vec<Expr>) -> Worksheet {
    let mut ws = Worksheet::default();
    for (i, expr) in all.into_iter().enumerate() {
        ws.regions.push(Region {
            id: i as u32,
            frame: Frame { top: 40.0 * i as f64, ..Frame::default() },
            content: Content::Math(Math {
                expr,
                result: MathResult::default(),
                format: None,
                kept: None,
            }),
        });
    }
    ws
}

/// Formulas Mathcad was never asked about: numbers put into the result of `→` give what `=` gives when
/// the names have these numbers from the beginning.
#[test]
fn results_have_the_right_value() {
    if std::process::Command::new("fricas").arg("--version").output().is_err() {
        eprintln!("FriCAS not installed: skipped");
        return;
    }
    let mut fricas = Fricas::new();
    let matrices = [
        "[[a,b],[c,d]]",
        "[[a,b],[-b,2*a]]",
        "[[a+1,b],[b,a-1]]",
        "[[a/2,1/b],[c,3]]",
        "[[1/(a+b),a],[b,1]]",
        "[[a**2,a*b],[1,c]]",
        "[[-a,2*b],[3*c,-d]]",
        "[[a,1,0],[b,c,2],[0,1,d]]",
        "[[a,b,c],[b,c,a],[1,2,3]]",
        "[[a+b,1,1],[1,a,1],[c,1,b]]",
        "[[sqrt(2),a],[b,sqrt(3)]]",
        "[[0.5,a],[b,1.25]]",
        "[[a,-3],[1/4,b*c]]",
        "[[1/(a+1),b],[1,1]]",
        "[[1/a,b],[c,1]]",
        "[[a+b,1],[1,1]]",
    ];
    let with_matrix = [
        "M**-1",
        "M**-2",
        "M**-1+M",
        "M**-1-2*M",
        "x*M**-1",
        "M**-1*M*x",
        "M*M**-1*M",
        "M**-1/(a+1)",
        "transp(M**-1)*M",
        "det(M**-1)",
        "det(M)*M**-1",
        "tr(M**-1)",
        "(M+M**-1)**-1",
        "1/M",
        "M/x+1",
        "M**-1*M**-1",
        "M-x",
        "at(M**-1,0,1)*x",
        "(a+b)*M**-1",
        "M**-1/(-a-b)",
        "(a-b)*M**-1*(b-a)",
        "M**-1*M",
        "M*M*M",
        "(M+M)*M",
        "(M-x)*M*M",
        "M*M+M",
        "M*(M*M-M)*2",
        "M**3-M*M",
        "transp(M)*M*M",
        "det(M*M)*x",
        "M**2*M**-1",
    ];
    let words = ["", "simplify", "expand", "factor", "collect,a", "collect,b"];
    let alone = [
        "i+a",
        "i/2-a",
        "x**i",
        "a/(i+b)",
        "a*x**i/(b+i)",
        "sqrt(2*x)",
        "sqrt(8*x)*3",
        "sqrt(x/2)",
        "sqrt(3*x)*sqrt(6*x)",
        "1/sqrt(2*x)",
        "sqrt(4*x+8)",
        "sqrt(3*a*b)/sqrt(6*a)",
        "sqrt(2*x)+1",
        "a*sqrt(12*x)/5",
        "sqrt(x*3/4)-x",
        "sum(n,1,4,n*x**n)",
        "sum(n,3,1,a/n)",
        "prod(n,1,3,x+n)",
        "sum(n,0,3,(n+a)*x)",
        "(sqrt(2*x))**3",
        "sqrt(5*x)/sqrt(10*x)",
        "a*b**2+a**2*b-1+a*x",
        "(a*x+b)/(c*x+a)",
        "a**2*c-b*x*a+b/3-c",
        "a*b+c*b+b+d*a-x*b",
        "b*(1-a)+c-a*x",
        "b*(-a-1)+c-a/2",
        "a/2*b+b+c-a*c/3",
        "b*(a-c)-a**2*(x-c)-a**2",
        "x*sin(a)+b*a*x",
        "a/x+x/(a+b)",
        "round(1/3,2)*x",
        "max(1/3,1/4)*a",
        "[[a,i+1],[b,x*i]]**2",
        "[i*a,x]*2+i",
        "[[a,i],[b,c]]**-1*0+x*(i+1)",
    ];
    let mut asked: Vec<(String, String)> = vec![];
    for m in matrices {
        asked.extend(with_matrix.iter().map(|f| (m.to_string(), f.to_string())));
    }
    asked.extend(alone.iter().map(|f| ("[[1,2],[3,4]]".to_string(), f.to_string())));
    let given = ["a:=1.37", "b:=0.83", "c:=2.21", "d:=3.49", "x:=1.91"];
    let start = |m: &str| vec![statement("i:=0..2"), statement(&format!("M:={m}"))];
    let (mut wrong, mut count, mut none) = (vec![], 0, vec![]);
    for (k, (m, f)) in asked.iter().enumerate() {
        // Not every word with every formula: that takes minutes.
        for word in ["", words[1 + k % 5]].into_iter().filter(|w| k % 3 == 0 || w.is_empty()) {
            let mut all = start(m);
            all.push(statement(&format!("{f} -> {word}")));
            let outcomes = evaluate_with(&sheet_of(all), Some(&mut fricas)).unwrap();
            let Some(Expr::SymEval { result: Some(r), .. }) = &outcomes[2].filled else {
                none.push(format!("{m}  {f} -> {word}: {:?}", outcomes[2].value));
                continue;
            };
            let mut all: Vec<Expr> = given.iter().map(|g| statement(g)).collect();
            all.extend(start(m));
            all.push(statement(&format!("{f}=")));
            let r = if let Expr::Sequence(v) = r.as_ref() {
                Expr::Matrix { rows: v.len(), cols: 1, items: v.clone() }
            } else {
                r.as_ref().clone()
            };
            all.push(Expr::eval(r.clone()));
            let o = evaluate(&sheet_of(all)).unwrap();
            count += 1;
            let [want, got] = [&o[7].value, &o[8].value].map(|v| match v {
                Ok(Some(v)) => Ok(numbers(v)),
                e => Err(format!("{e:?}")),
            });
            let same = matches!((&want, &got), (Ok(a), Ok(b)) if a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1e-9 * a.abs().max(1.0)));
            if !same {
                wrong.push(format!("{m}  {f} -> {word}\n   {}\n   {want:?}\n   {got:?}", show(&r)));
            }
        }
    }
    eprintln!("{count} compared, no result: {}\n{}", none.len(), none.join("\n"));
    assert!(wrong.is_empty(), "{} of {count} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// Plain `→` of many formulas put together from small parts: the number is the same as before.
#[test]
fn plain_formulas_have_the_right_value() {
    if std::process::Command::new("fricas").arg("--version").output().is_err() {
        eprintln!("FriCAS not installed: skipped");
        return;
    }
    let parts = [
        "x",
        "a",
        "(x+1)",
        "(a-x)",
        "1/2",
        "(x+1/2)",
        "(2*x-4)",
        "x/2",
        "(x/2+1)",
        "3",
        "2/3*x",
        "1/x",
        "e**x",
        "sin(x)",
        "sqrt(x)",
        "(a+b)/2",
        "(a-b)/3",
        "x**2",
        "1/(x+1)",
        "a/(x-a)",
        "sqrt(x/2+a)",
        "x/e**x",
    ];
    let (n, ops) = (parts.len(), ["+", "-", "*", "/"]);
    let part = |k: usize, op: &str| {
        // Below the line as a whole.
        let p = parts[k % n];
        if matches!(op, "/" | "-") { format!("({p})") } else { p.to_string() }
    };
    let mut asked: Vec<String> = recorded("plain")
        .unwrap_or_default()
        .lines()
        .map(|l| l.split(" ->").next().unwrap())
        .map(|l| l.trim_start_matches('!').to_string())
        // `x` is no whole number here.
        .filter(|l| !l.contains("fact"))
        .collect();
    for k in (0..n * n * n * 16).step_by(31) {
        let (p, q) = (ops[k % 4], ops[k / 4 % 4]);
        let (a, b, c) = (k / 16 % n, k / 16 / n % n, k / 16 / n / n);
        let (a, b, c) = (part(a, ""), part(b, p), part(c, q));
        asked.push(if k % 3 == 0 {
            format!("{a}{p}({b}{q}{c})")
        } else {
            format!("({a}{p}{b}){q}{c}")
        });
    }
    let given: Vec<Expr> =
        "a b c d g h k l m n p q r s t u v w x y z A B C D E F I L P Q R S T U V α β ω τ φ λ K U1 U2 R1 R2"
            .split(' ')
            .enumerate()
            .map(|(i, name)| {
                statement(&format!(
                    "{name}:={}",
                    0.83 + 0.37 * ((i * 7) % 11) as f64 + 0.013 * i as f64
                ))
            })
            .collect();
    let count = asked.len();
    // Several engines at the same time.
    let wrong: Vec<String> = std::thread::scope(|s| {
        let parts: Vec<_> = asked
            .chunks(count.div_ceil(4))
            .map(|asked| s.spawn(|| wrong_values(asked, "", &given)))
            .collect();
        parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{} of {count} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// The formulas whose `→`, with a keyword or without, is not the same number as they are.
fn wrong_values(asked: &[String], word: &str, given: &[Expr]) -> Vec<String> {
    let mut fricas = Fricas::new();
    let results = asked.iter().map(|f| statement(&format!("{f} ->{word}"))).collect();
    let results = evaluate_with(&sheet_of(results), Some(&mut fricas)).unwrap();
    let mut all = given.to_vec();
    let mut kept = vec![];
    for (f, o) in asked.iter().zip(&results) {
        if let Some(Expr::SymEval { result: Some(r), .. }) = &o.filled {
            all.push(statement(&format!("{f}=")));
            all.push(Expr::eval(r.as_ref().clone()));
            kept.push((f, show(r)));
        } else {
            // `3/(x/2 − x/2)` is an error, and has to be one.
            let r = format!("{:?}", o.value);
            all.push(if r.contains("divisionbyzero") { statement("0=") } else { statement("1=") });
            all.push(statement("0="));
            kept.push((f, r));
        }
    }
    let values = evaluate(&sheet_of(all)).unwrap();
    let pairs = values[given.len()..].chunks(2).zip(kept);
    pairs
        .filter_map(|(v, (f, r))| {
            let v: Vec<_> =
                v.iter().map(|o| o.value.clone().ok().flatten().map(|v| numbers(&v))).collect();
            let same = match (&v[0], &v[1]) {
                (Some(a), Some(b)) => {
                    a.len() == b.len()
                        && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1e-9 * a.abs().max(1.0))
                }
                _ => false,
            };
            (!same).then(|| format!("{f}\n   {r}\n   {v:?}"))
        })
        .collect()
}

/// `simplify`, `expand` and the integrals of sines and cosines: another form, but the same number.
#[test]
fn angles_have_the_right_value() {
    if std::process::Command::new("fricas").arg("--version").output().is_err() {
        eprintln!("FriCAS not installed: skipped");
        return;
    }
    let parts = [
        "sin(x)",
        "cos(x)",
        "sin(2*x)",
        "cos(2*x)",
        "sin(x)**2",
        "cos(x)**2",
        "2*sin(x)",
        "3*cos(x)",
        "sin(x)*cos(x)",
        "tan(x)",
        "1/cos(x)",
        "1",
        "x",
        "a*sin(x)",
        "a*cos(x)",
        "sin(3*x)/3",
        "cos(3*x)",
        "sin(x+a)",
        "cos(x-a)",
        "sqrt(3)*sin(x)",
        "sin(a)",
        "cos(4*x)/2",
        "e**x*sin(x)",
        "e**x*cos(x)",
        "e**(-x)*cos(2*x)",
        "sinh(x)",
        "cosh(x)",
        "sin(x+π/2)",
        "cos(π/4-x)",
        "sin(1)",
        "1/2",
        "sin(a*x)",
        "cos(a*x)",
    ];
    let (n, ops) = (parts.len(), ["+", "-", "*", "/"]);
    let mut formulas = vec![];
    for k in (0..n * n * n * 16).step_by(3011) {
        let (p, q) = (ops[k % 4], ops[k / 4 % 4]);
        let (a, b, c) = (parts[k / 16 % n], parts[k / 16 / n % n], parts[k / 16 / n / n]);
        formulas.push(if k % 3 == 0 {
            format!("({a}){p}(({b}){q}({c}))")
        } else {
            format!("(({a}){p}({b})){q}({c})")
        });
    }
    // The first ones have an integral that Mathcad shows without a condition.
    let whole = [0, 1, 2, 3, 4, 5, 6, 7, 8, 11, 12, 13, 14, 15, 16, 17, 21, 22, 23, 24, 27, 30, 31];
    let (m, mut integrals) = (whole.len(), vec![]);
    for k in (0..m * m * 12).step_by(41) {
        let (a, b) = (parts[whole[k % m]], parts[whole[k / m % m]]);
        let op = ["+", "-", "*"][k / m / m % 3];
        let limits = ["0,b", "a,b", "0,2*a", "1,b"][k / m / m / 3];
        integrals.push(format!("I({limits},({a}){op}({b}),x)"));
    }
    let given: Vec<Expr> = ["x:=0.83", "a:=0.57", "b:=1.21"].iter().map(|v| statement(v)).collect();
    let wrong: Vec<String> = std::thread::scope(|s| {
        let half = formulas.len().div_ceil(2);
        let parts: Vec<_> = [
            (&formulas[..half], "simplify"),
            (&formulas[half..], "simplify"),
            (&formulas[..], "expand"),
            (&integrals[..], ""),
        ]
        .map(|(asked, word)| {
            s.spawn({
                let given = &given;
                move || (word, wrong_values(asked, word, given))
            })
        })
        .into_iter()
        .collect();
        let all = parts.into_iter().map(|p| p.join().unwrap());
        all.flat_map(|(word, w)| w.into_iter().map(move |w| format!("{word} {w}"))).collect()
    });
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// `Psi(x)`, `Psi(k, x)` and `Zeta(k)` as numbers: the engine has only what Mathcad has before `=`.
fn special(e: &Expr, scope: &[Expr]) -> Expr {
    let all = |v: &[Expr]| v.iter().map(|a| special(a, scope)).collect::<Vec<_>>();
    let number = |e: &Expr| {
        let mut sheet = scope.to_vec();
        sheet.push(Expr::eval(e.clone()));
        let o = evaluate(&sheet_of(sheet)).unwrap();
        match &o.last().unwrap().value {
            Ok(Some(v)) => numbers(v)[0],
            v => panic!("{e}: {v:?}"),
        }
    };
    // Far enough up the integral is good enough, with two terms more.
    let powers = |k: i32, x: f64| {
        let end = x + 4000.0;
        let sum: f64 = (0..4000).rev().map(|i| (x + f64::from(i)).powi(-k)).sum();
        sum + end.powi(1 - k) / f64::from(k - 1) + end.powi(-k) / 2.0
    };
    match e {
        Expr::Call { func, args } => {
            let args = all(args);
            let Expr::Id { name, .. } = func.as_ref() else { return e.clone() };
            let v: Vec<f64> = match name.base.as_str() {
                "Psi" | "Zeta" => args.iter().map(number).collect(),
                _ => vec![],
            };
            let x = match (name.base.as_str(), v.as_slice()) {
                ("Zeta", [k]) if k.fract() == 0.0 => powers(*k as i32, 1.0),
                // ζ(3/2)
                ("Zeta", _) => 2.612_375_348_685_488,
                ("Psi", [x]) => {
                    let end = x + 4000.0;
                    end.ln() - 0.5 / end - (0..4000).map(|i| 1.0 / (x + f64::from(i))).sum::<f64>()
                }
                ("Psi", [k, x]) => {
                    let k = *k as i32;
                    let sign = if k % 2 == 0 { -1.0 } else { 1.0 };
                    sign * (1..=k).map(f64::from).product::<f64>() * powers(k + 1, *x)
                }
                _ => return Expr::Call { func: func.clone(), args },
            };
            Expr::Parens(Box::new(Expr::real(format!("{x:.15}"))))
        }
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: all(args) },
        Expr::Parens(a) => Expr::Parens(Box::new(special(a, scope))),
        e => e.clone(),
    }
}

/// `Σ` and `Π` up to a name or to `∞`: with a number for the name the result is what adding up gives.
#[test]
fn sums_to_a_name_have_the_right_value() {
    if std::process::Command::new("fricas").arg("--version").output().is_err() {
        eprintln!("FriCAS not installed: skipped");
        return;
    }
    let mut fricas = Fricas::new();
    let to_m = [
        "n",
        "1",
        "n**2",
        "n**3-n",
        "n**4+a*n",
        "n**5",
        "n**7/3",
        "a*n**2+b*n+3",
        "(n+x)**3",
        "5-n",
        "0.5*n",
        "2**n",
        "3**n",
        "(1/2)**n",
        "(2/3)**n",
        "0.5**n",
        "1.05**n",
        "x**n",
        "a*x**n",
        "x**(2*n+1)",
        "1/x**n",
        "1/3**n",
        "4/2**n",
        "2**(-n)",
        "(-1)**n",
        "(-1)**(n+1)*n",
        "(-2)**n",
        "n*2**n",
        "n**2*x**n",
        "(1+a)**n",
        "a*(1-a)**(n-1)",
        "2**n*x**n",
        "2**n+n",
        "2**n/3**n",
        "e**n",
        "e**(-n)",
        "3*e**(-n)",
        "1/n",
        "2/n",
        "1/(2*n)",
        "1/(n+1)",
        "1/(n+3)",
        "1/(2*n-1)",
        "1/(2*n+3)",
        "1/(3*n+1)",
        "1/(n+x)",
        "a/(n+x)**2",
        "1/n**2",
        "1/n**3",
        "3/(n+2)**4",
        "1/(n*(n+1))",
        "1/(n*(n+2))",
        "1/(n+1)-1/(n+4)",
        "1/((2*n-1)*(2*n+1))",
        "(n+1)/n",
        "n**2/(n+1)",
        "1/(n**2*(n+1))",
        "ln(n)",
        "a*ln(n)",
        "n*fact(n)",
        "sin(n*x)",
        "a*sin(2*n*x)",
        "cos(n*x)",
        "cos(n)",
        "x*D(x,x**n)",
        "sum(k,0,n,k)",
        "sum(k,1,m,k*n)",
    ];
    let mut asked: Vec<(String, String)> = vec![];
    for (i, f) in to_m.iter().enumerate() {
        let limits =
            [("1", "m"), ("0", "m"), ("2", "m"), ("1", "m-1"), ("3", "2*m"), ("1", "m/2+4")];
        // The first and one more: `1/n` has none from 0.
        for (from, to) in [limits[0], limits[1 + i % 5]] {
            if from != "0" || !f.contains("/n") && !f.contains("ln") && !f.contains("/(n*") {
                let f = format!("sum(n,{from},{to},{f})");
                asked.push((f.clone(), f));
            }
        }
    }
    for f in [
        "n",
        "2",
        "a",
        "2*n",
        "n/3",
        "a/n",
        "n**2/2",
        "n+1",
        "n+3",
        "2*n-1",
        "2*n+1",
        "1/(3*n)",
        "n+x",
        "x**n",
        "a*2**n",
        "(n+1)/n",
        "1-1/(n+1)**2",
        "(n+1)/(n+3)",
        "a*x",
        "(-1)*n",
        "-a/2",
        "1/(n+a)",
        "(a+x)*n",
    ] {
        for (from, to) in [("1", "m"), ("2", "m"), ("1", "m-1"), ("3", "2*m")] {
            let f = format!("prod(n,{from},{to},{f})");
            asked.push((f.clone(), f));
        }
    }
    for f in [
        "sum(n,k,m,n)",
        "sum(n,k,m,n**2)",
        "sum(n,1.5,m,n)",
        "2*sum(n,1,m,n)-m",
        "sum(n,1,m,n)*sum(n,1,m,n**2)",
        "sum(n,1,m,n)/m+x",
        "sum(n,1,m,n)+sum(n,1,m,n**3)",
        "sum(k,0,m,fact(m)/(fact(k)*fact(m-k)))",
        "D(x,sum(n,0,m,x**n))",
        "sqrt(sum(n,1,m,n**3))",
    ] {
        asked.push((f.into(), f.into()));
    }
    for (f, many) in [
        ("1/n**2", 900),
        ("1/n**3", 900),
        ("1/(2*n-1)**2", 900),
        ("1/(n+2)**4", 900),
        ("(-1)**n/n**2", 900),
        ("(-1)**n/n**3", 900),
        ("1/(n*(n+1))", 900),
        ("1/(n*(n+3))", 900),
        ("1/(4*n**2-1)", 900),
        ("1/(n**2*(n+1))", 900),
        ("1/(n+x)**2", 900),
        ("1/2**n", 60),
        ("n/2**n", 90),
        ("n**2/3**n", 60),
        ("a*(3/4)**n", 200),
        ("(-1/2)**n", 60),
        ("0.9**n", 500),
        ("2**n/3**n", 200),
        ("1/2**n+1/3**n", 90),
        ("1/(n*2**n)", 60),
        ("1/((n+1)*3**n)", 60),
        ("e**(-n)", 60),
        ("n*e**(-n)", 60),
        ("1/fact(n)", 60),
        ("x**n/fact(n)", 60),
        ("n**2*x**n/fact(n)", 60),
        ("n/fact(n+1)", 60),
        ("x**n/fact(n+2)", 60),
        ("(-x)**n/fact(n)", 60),
        ("x**(2*n)/fact(2*n)", 40),
        ("(-1)**n*x**(2*n+1)/fact(2*n+1)", 40),
        ("x**(2*n+1)/fact(2*n+1)", 40),
        ("(-1)**n*x**(2*n)/fact(2*n)", 40),
        ("2**n*e**(-2)/fact(n)", 60),
    ] {
        for from in
            ["1", "2", "0"].iter().take(if many < 900 && !f.contains("/(n*") { 3 } else { 2 })
        {
            asked.push((format!("sum(n,{from},∞,{f})"), format!("sum(n,{from},{many},{f})")));
        }
    }
    for f in ["1-1/(n+1)**2", "(n*(n+3))/((n+1)*(n+2))"] {
        asked.push((format!("prod(n,1,∞,{f})"), format!("prod(n,1,900,{f})")));
    }
    let scope: Vec<Expr> =
        ["a:=1.37", "b:=0.83", "x:=1.91", "m:=5", "k:=2", "γ:=0.577215664901532861"]
            .iter()
            .map(|s| statement(s))
            .collect();
    let (mut wrong, mut none) = (vec![], vec![]);
    let mut count = 0;
    for (f, plain) in &asked {
        let o = evaluate_with(&sheet_of(vec![statement(&format!("{f} ->"))]), Some(&mut fricas))
            .unwrap();
        let Some(Expr::SymEval { result: Some(r), .. }) = &o[0].filled else {
            none.push(format!("{f}: {:?}", o[0].value));
            continue;
        };
        if show(r).contains("summation") || show(r).contains("product{") {
            none.push(format!("{f}: {}", show(r)));
            continue;
        }
        let mut all = scope.clone();
        all.push(statement(&format!("{plain}=")));
        all.push(Expr::eval(special(r, &scope)));
        let o = evaluate(&sheet_of(all)).unwrap();
        count += 1;
        let [want, got] = [&o[6].value, &o[7].value].map(|v| match v {
            Ok(Some(v)) => Ok(numbers(v)[0]),
            e => Err(format!("{e:?}")),
        });
        // Broken off, a sum of 1/n² lacks 1/900.
        let near = if plain.contains(",900,") { 3e-3 } else { 1e-7 };
        if !matches!((&want, &got), (Ok(a), Ok(b)) if (a - b).abs() <= near * a.abs().max(1.0)) {
            wrong.push(format!("{f}\n   {}\n   {want:?}\n   {got:?}", show(r)));
        }
    }
    eprintln!("{count} compared, no result: {}\n{}", none.len(), none.join("\n"));
    assert!(wrong.is_empty(), "{} of {count} wrong:\n{}", wrong.len(), wrong.join("\n"));
}
