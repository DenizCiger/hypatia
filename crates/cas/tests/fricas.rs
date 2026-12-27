//! Against a real FriCAS; skipped (with a note) where it is not installed.
use hypatia_cas::{Fricas, Kind, Task};
use hypatia_eval::Entry;
use hypatia_model::{Expr, Ident, Op};

fn fricas() -> Option<Fricas> {
    let found = std::process::Command::new("fricas").arg("--version").output().is_ok();
    if !found {
        eprintln!("FriCAS not installed: skipped");
    }
    found.then(Fricas::new)
}

fn n(v: &str) -> Expr {
    Expr::real(v)
}
fn id(v: &str) -> Expr {
    Expr::id(v)
}
fn op(o: Op, a: Expr, b: Expr) -> Expr {
    Expr::apply(o, [a, b])
}
fn solve(v: &str) -> Task {
    Task::Solve(Some(Ident::new(v)))
}

/// Mathcad's results in `examples/kaffee.mcdx`, with its value of `qnorm(2%, 0, 1)`.
#[test]
fn reproduces_the_digits_mathcad_stored() {
    let Some(mut f) = fricas() else { return };
    let z = |mean: Expr, deviation: Expr| {
        let from_mean = op(Op::Minus, n("500"), mean);
        op(Op::Equal, n("-2.0537489106318252"), op(Op::Div, from_mean, deviation))
    };
    let deviation = f.evaluate(&z(n("505"), id("σ")), &solve("σ")).unwrap();
    assert_eq!(deviation, n("2.4345721982449042098"));
    let mean = f.evaluate(&z(id("μ"), n("1.5")), &solve("μ")).unwrap();
    assert_eq!(mean, n("503.0806233659477378"));
}

#[test]
fn exact_radical_numeric_and_failing() {
    let Some(mut f) = fricas() else { return };
    let x = || id("x");
    // x^2 - 5x + 6 = 0: exact, two solutions.
    let quad =
        op(Op::Plus, op(Op::Minus, op(Op::Pow, x(), n("2")), op(Op::Mult, n("5"), x())), n("6"));
    assert_eq!(f.evaluate(&quad, &solve("x")).unwrap().to_string(), "3, 2");
    // x^2 - x - 1 = 0: radicals.
    let golden = op(Op::Minus, op(Op::Minus, op(Op::Pow, x(), n("2")), x()), n("1"));
    assert!(f.evaluate(&golden, &solve("x")).unwrap().to_string().contains('√'));
    // 1 - (1 - p)^5 = 0.9: only numerically (and a decimal anyway).
    let p = || id("p");
    let inner = Expr::Parens(Box::new(op(Op::Minus, n("1"), p())));
    let rev = op(Op::Equal, op(Op::Minus, n("1"), op(Op::Pow, inner, n("5"))), n("0.9"));
    let got = f.evaluate(&rev, &solve("p")).unwrap();
    assert!(got.to_string().starts_with("0.36904265551980675"), "{got}");
    // No solution, and something FriCAS cannot do.
    assert!(f.evaluate(&op(Op::Equal, op(Op::Plus, x(), n("1")), x()), &solve("x")).is_err());
    let call = Expr::call(id("qnorm"), [x()]);
    assert!(f.evaluate(&op(Op::Equal, call, n("1")), &solve("x")).is_err());
}

#[test]
fn simplify_expand_float() {
    let Some(mut f) = fricas() else { return };
    let third = op(Op::Plus, op(Op::Div, n("1"), n("3")), op(Op::Div, n("1"), n("6")));
    assert_eq!(f.evaluate(&third, &Task::Simplify).unwrap().to_string(), "1/2");
    assert_eq!(f.evaluate(&third, &Task::Float(None)).unwrap(), n("0.5"));
    let sq = op(Op::Pow, Expr::Parens(Box::new(op(Op::Plus, id("a"), id("b")))), n("2"));
    let e = f.evaluate(&sq, &Task::Expand).unwrap().to_string();
    assert!(e.contains("a^2") && e.contains("b^2"), "{e}");
}

/// Complex solutions, in the forms and order Mathcad shows (recordings, set 5).
#[test]
fn complex_solutions_as_in_mathcad() {
    let Some(mut f) = fricas() else { return };
    let x = || id("x");
    let sq = || op(Op::Pow, x(), n("2"));
    let show = |f: &mut Fricas, e: Expr| f.evaluate(&e, &solve("x")).unwrap().to_string();
    assert_eq!(show(&mut f, op(Op::Plus, sq(), n("1"))), "1i, -1i");
    assert_eq!(show(&mut f, op(Op::Plus, sq(), n("4"))), "2i, -2i");
    let q = |c: &str| op(Op::Plus, op(Op::Plus, sq(), op(Op::Mult, n(c), x())), n("5"));
    assert_eq!(show(&mut f, q("2")), "-1 + 2i, -2i - 1");
    let q = op(Op::Plus, op(Op::Minus, sq(), op(Op::Mult, n("2"), x())), n("5"));
    assert_eq!(show(&mut f, q), "1 + 2i, -2i + 1");
}

#[test]
fn keyword_lines_work_one_after_the_other() {
    let Some(mut f) = fricas() else { return };
    let e = op(Op::Minus, op(Op::Pow, id("x"), n("2")), n("4"));
    let task = Task::Then(vec![solve("x"), Task::Float(Some(4))]);
    assert_eq!(f.evaluate(&e, &task).unwrap(), Expr::Sequence(vec![n("2.0"), n("-2.0")]));
    // Unknowns stay, whole numbers become decimals.
    let got = f.evaluate(&e, &Task::Float(Some(3))).unwrap();
    assert_eq!(got, op(Op::Minus, op(Op::Pow, id("x"), n("2")), n("4.0")));
}

#[test]
fn assume_filters_solutions() {
    let Some(mut f) = fricas() else { return };
    let e = op(Op::Minus, op(Op::Pow, id("x"), n("2")), n("4"));
    let cond = |o, r: &str| Task::Assume(vec![(Ident::new("x"), o, n(r))]);
    let t = Task::Then(vec![solve("x"), cond(Op::Greater, "0")]);
    assert_eq!(f.evaluate(&e, &t).unwrap(), n("2"));
    let t = Task::Then(vec![cond(Op::Less, "0"), solve("x")]);
    assert_eq!(f.evaluate(&e, &t).unwrap(), Expr::apply(Op::Neg, [n("2")]));
    let t = Task::Then(vec![solve("x"), cond(Op::Greater, "2")]);
    assert!(f.evaluate(&e, &t).is_err());
    let t = Task::Then(vec![solve("x"), Task::Assume(vec![])]);
    assert_eq!(
        f.evaluate(&e, &t).unwrap(),
        Expr::Sequence(vec![n("2"), Expr::apply(Op::Neg, [n("2")])])
    );
}

#[test]
fn series_and_partial_fractions() {
    let Some(mut f) = fricas() else { return };
    let x = || id("x");
    let sin = Expr::call(id("sin"), [x()]);
    let got = f.evaluate(&sin, &Task::Series(Ident::new("x"), None, None));
    eprintln!("series: {got:?}");
    assert_eq!(got.unwrap().to_string(), "x - 1/6*x^3 + 1/120*x^5");
    let den = Expr::Parens(Box::new(op(
        Op::Mult,
        x(),
        Expr::Parens(Box::new(op(Op::Plus, x(), n("1")))),
    )));
    let got = f.evaluate(&op(Op::Div, n("1"), den), &Task::Parfrac(Ident::new("x")));
    eprintln!("parfrac: {got:?}");
    assert!(got.is_ok());
}

#[test]
fn series_ln() {
    let Some(mut f) = fricas() else { return };
    let e = Expr::call(id("ln"), [Expr::Parens(Box::new(op(Op::Plus, n("1"), id("x"))))]);
    for k in [None, Some(4), Some(2), Some(4)] {
        let t = std::time::Instant::now();
        let got = f.evaluate(&e, &Task::Series(Ident::new("x"), None, k));
        eprintln!("ln {k:?}: {:?} {:?}", got.as_ref().map(|e| e.to_string()), t.elapsed());
    }
    let got = f.evaluate(&e, &Task::Series(Ident::new("x"), None, Some(4)));
    assert!(got.is_ok());
}

#[test]
fn laplace_pairs() {
    let Some(mut f) = fricas() else { return };
    let t = Ident::new("t");
    let s = Ident::new("s");
    let sq = op(Op::Pow, id("t"), n("2"));
    assert_eq!(
        f.evaluate(&sq, &Task::Transform(Kind::Laplace, t.clone(), s.clone())).unwrap().to_string(),
        "2/s^3"
    );
    let den = Expr::Parens(Box::new(op(Op::Plus, id("s"), n("2"))));
    let got =
        f.evaluate(&op(Op::Div, n("1"), den), &Task::Transform(Kind::InvLaplace, s, t.clone()));
    eprintln!("inv: {got:?}");
    let got = f.evaluate(
        &op(Op::Div, n("1"), id("s")),
        &Task::Transform(Kind::InvLaplace, Ident::new("s"), t),
    );
    eprintln!("inv: {got:?}");
}

#[test]
fn ztrans_pairs() {
    let Some(mut f) = fricas() else { return };
    let e = op(Op::Pow, n("2"), id("n"));
    assert_eq!(
        f.evaluate(&e, &Task::Transform(Kind::Z, Ident::new("n"), Ident::new("z")))
            .unwrap()
            .to_string(),
        "z/(z - 2)"
    );
    let e = op(
        Op::Div,
        id("z"),
        op(Op::Pow, Expr::Parens(Box::new(op(Op::Minus, id("z"), n("2")))), n("2")),
    );
    let got =
        f.evaluate(&e, &Task::Transform(Kind::InvZ, Ident::new("z"), Ident::new("n"))).unwrap();
    assert_eq!(got.to_string(), "n*2^n/2");
}

#[test]
fn fourier_of_sine_is_quick() {
    let mut f = Fricas::new();
    let t = Expr::call(Expr::id("sin"), [Expr::id("t")]);
    let task = Task::Transform(Kind::Fourier, Ident::new("t"), Ident::new("ω"));
    let got = f.evaluate(&t, &task).unwrap();
    assert!(got.to_string().contains('Δ'));
}

#[test]
fn fourier_by_keyword() {
    use hypatia_eval::Symbolic;
    let mut f = Fricas::new();
    for fun in ["sin", "cos"] {
        let e = Expr::call(Expr::id(fun), [Expr::id("t")]);
        let cmd = Expr::Sequence(vec![Expr::id("fourier"), Expr::id("t")]);
        let got = f.symbolic(&e, Some(&cmd));
        eprintln!("{fun}: {got:?}");
        assert!(got.is_ok());
    }
}

/// Derivatives and integrals, as recorded from Mathcad (recordings, set 7).
#[test]
fn derivatives_and_integrals_as_mathcad_shows_them() {
    let Some(mut f) = fricas() else { return };
    let d = |body: Expr| Expr::apply(Op::Derivative, [id("x"), Expr::Placeholder, body]);
    let int = |a: &str, b: &str, body: Expr| Expr::apply(Op::Integral, [n(a), n(b), body, id("x")]);
    let sym = |f: &mut Fricas, e: &Expr| f.evaluate(e, &Task::Simplify).unwrap().to_string();
    let x3 = op(Op::Pow, id("x"), n("3"));
    assert_eq!(sym(&mut f, &d(x3.clone())), "3*x^2");
    assert_eq!(sym(&mut f, &d(op(Op::Div, n("1"), id("x")))), "-(1/x^2)");
    assert_eq!(sym(&mut f, &int("1", "2", x3)), "15/4");
    let sin = Expr::call(id("sin"), [id("x")]);
    assert_eq!(sym(&mut f, &int("0", "2", sin)), "-cos(2) + 1");
}

#[test]
fn factors_polynomials() {
    let Some(mut f) = fricas() else { return };
    let p = op(
        Op::Minus,
        op(Op::Mult, n("3"), op(Op::Pow, id("x"), n("2"))),
        op(Op::Mult, n("3"), id("x")),
    );
    assert_eq!(f.evaluate(&p, &Task::Factor).unwrap().to_string(), "3*(x - 1)*x");
    let q = op(Op::Plus, op(Op::Pow, id("x"), n("3")), op(Op::Pow, id("x"), n("2")));
    assert_eq!(f.evaluate(&q, &Task::Factor).unwrap().to_string(), "x^2*(x + 1)");
    // After a derivative, `simplify` factors too, the factors that are no sums first.
    let d = Expr::apply(Op::Derivative, [id("x"), Expr::Placeholder, op(Op::Pow, id("x"), n("3"))]);
    let e = op(Op::Minus, d, op(Op::Mult, n("3"), id("x")));
    assert_eq!(f.evaluate(&e, &Task::SimplifyWord).unwrap().to_string(), "3*x*(x - 1)");
}

#[test]
fn factor_of_a_non_polynomial_is_not_the_one_before() {
    let Some(mut f) = fricas() else { return };
    let p = op(
        Op::Minus,
        op(Op::Mult, n("3"), op(Op::Pow, id("x"), n("2"))),
        op(Op::Mult, n("3"), id("x")),
    );
    let _ = f.evaluate(&p, &Task::Factor).unwrap();
    let s = Expr::call(id("sin"), [id("x")]);
    assert_eq!(f.evaluate(&s, &Task::Factor).unwrap().to_string(), "sin(x)");
}

#[test]
fn limits_from_both_sides() {
    let Some(mut f) = fricas() else { return };
    let lim =
        |body: Expr| Expr::apply(Op::Limit(hypatia_model::Side::Both), [id("x"), n("0"), body]);
    let abs_over_x = lim(op(Op::Div, Expr::apply(Op::Abs, [id("x")]), id("x")));
    assert_eq!(f.evaluate(&abs_over_x, &Task::Simplify), Ok(id("undefined")));
    let plus = op(Op::Plus, lim(id("x")), n("2"));
    assert_eq!(f.evaluate(&plus, &Task::Simplify), Ok(n("2")));
}

#[test]
fn limits_at_infinity_and_improper_integrals() {
    let Some(mut f) = fricas() else { return };
    let neg = |e: Expr| Expr::apply(Op::Neg, [e]);
    let exp = |e: Expr| Expr::call(id("exp"), [e]);
    let mut shown = |e: Expr| f.evaluate(&e, &Task::Simplify).unwrap().to_string();
    let lim = |to: Expr, body: Expr| {
        Expr::apply(Op::Limit(hypatia_model::Side::Both), [id("x"), to, body])
    };
    let one_less = op(Op::Minus, n("1"), op(Op::Div, n("1"), id("x")));
    assert_eq!(shown(lim(id("∞"), op(Op::Pow, one_less, id("x")))), "1/e");
    assert_eq!(shown(lim(neg(id("∞")), op(Op::Pow, id("x"), n("3")))), "-∞");
    let int = |a: Expr, b: Expr, body: Expr| Expr::apply(Op::Integral, [a, b, body, id("x")]);
    assert_eq!(shown(int(n("0"), id("∞"), exp(neg(id("x"))))), "1");
    assert_eq!(shown(int(id("∞"), n("0"), exp(neg(id("x"))))), "-1");
    assert_eq!(shown(int(n("1"), id("∞"), op(Op::Div, n("1"), id("x")))), "∞");
    // Inside a bigger formula too.
    let sum = op(Op::Plus, int(n("0"), id("∞"), exp(neg(id("x")))), n("2"));
    assert_eq!(shown(sum), "3");
}

// Recorded from Mathcad (solve-roots*.txt, symmatrix*.txt).
#[test]
fn roots_in_solutions_and_entries_of_matrices() {
    use hypatia_eval::Symbolic;
    let Some(mut f) = fricas() else { return };
    let square = |k: &str| op(Op::Mult, n(k), op(Op::Pow, id("x"), n("2")));
    let mut roots = |e: Expr| match f.evaluate(&e, &solve("x")).unwrap() {
        Expr::Sequence(v) => v.iter().map(ToString::to_string).collect::<Vec<_>>(),
        e => panic!("{e}"),
    };
    let all = [("3", ["√6/2", "-√6/2"]), ("9", ["3*√2/2", "-(3*√2)/2"])];
    let root = |s: &str| s.replace('√', "sqrt");
    for (k, want) in all {
        let got = roots(op(Op::Minus, square("2"), n(k)));
        assert_eq!(got.len(), 2);
        assert!(!got[0].starts_with('-') && got[1].starts_with('-'), "{got:?} for {want:?}");
        assert!(got.iter().all(|s| s.ends_with("/2")), "{:?}", got.iter().map(|s| root(s)));
    }
    let below = op(Op::Minus, op(Op::Mult, id("b"), id("c")), op(Op::Mult, id("a"), id("d")));
    let e = op(
        Op::Div,
        op(Op::Minus, id("c"), op(Op::Mult, n("3"), id("a"))),
        Expr::Parens(Box::new(below)),
    );
    assert_eq!(f.entry(&e, Entry::Expanded).unwrap().to_string(), "(-c + 3*a)/(a*d - b*c)");
}

/// There and back again, for fractions Mathcad was never asked about: the difference is 0.
#[test]
fn transforms_and_back() {
    let Some(mut f) = fricas() else { return };
    let id = |n: &str| Ident::new(n);
    let num = |n: i64| Expr::real(n.to_string());
    let bin = |op, a: Expr, b: Expr| {
        Expr::apply(op, [Expr::Parens(Box::new(a)), Expr::Parens(Box::new(b))])
    };
    let mut check = |back: Kind, there: Kind, x: &str, y: &str, first: Expr| {
        let between = f.evaluate(&first, &Task::Transform(back, id(x), id(y))).unwrap();
        let again = f.evaluate(&between, &Task::Transform(there, id(y), id(x))).unwrap();
        // At 7/2 everything is a number.
        let at = Task::Substitute(vec![(Expr::id(x), bin(Op::Div, num(7), num(2)))]);
        let rest = f.evaluate(&bin(Op::Minus, first.clone(), again.clone()), &at).unwrap();
        let rest = f.evaluate(&rest, &Task::Simplify).unwrap();
        assert_eq!(rest, num(0), "{first:?}\n{between:?}\n{again:?}");
    };
    for (a, b, c) in
        [(1, 3, 2), (2, -5, 3), (1, 4, 13), (3, 2, 7), (1, -6, 9), (4, 0, 9), (1, 1, -1)]
    {
        for (p, q) in [(0, 1), (2, -3)] {
            for extra in [0, 1, 2] {
                // (p·x + q)/((a·x² + b·x + c)·(x + 4)^extra)
                let fraction = |x: &str| {
                    let x = || Expr::id(x);
                    let times = |n, e| bin(Op::Mult, num(n), e);
                    let square = Expr::apply(Op::Pow, [x(), num(2)]);
                    let mut d =
                        bin(Op::Plus, bin(Op::Plus, times(a, square), times(b, x())), num(c));
                    for _ in 0..extra {
                        d = bin(Op::Mult, d, bin(Op::Plus, x(), num(4)));
                    }
                    bin(Op::Div, bin(Op::Plus, times(p, x()), num(q)), d)
                };
                check(Kind::InvLaplace, Kind::Laplace, "s", "t", fraction("s"));
                check(Kind::InvZ, Kind::Z, "z", "n", fraction("z"));
            }
        }
    }
}

/// Each entry by itself.
#[test]
fn transform_of_a_column() {
    let Some(mut f) = fricas() else { return };
    let column = Expr::Matrix { rows: 2, cols: 1, items: vec![id("t"), n("1")] };
    let task = Task::Transform(Kind::Laplace, Ident::new("t"), Ident::new("s"));
    let Ok(Expr::Matrix { items, .. }) = f.evaluate(&column, &task) else { panic!("no matrix") };
    assert_eq!(items.iter().map(Expr::to_string).collect::<Vec<_>>(), ["1/s^2", "1/s"]);
}
