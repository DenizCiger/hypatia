//! The cursor in the results behind `=` and `→`, as recorded from Mathcad (recordings, set 34).
use hypatia_edit::{Command, Editor, Results};
use hypatia_model::{Expr, NO_RESULT, Op, RawXml, notation};

use Command::{
    Backspace, Char, Delete, End, Expand, Home, Left, Right, SelectAll, SelectLeft, SelectRight,
    Symbolic, Undo,
};

fn power(m: &str, e: &str) -> Expr {
    Expr::apply(Op::Mult, [Expr::real(m), Expr::apply(Op::Pow, [Expr::real("10"), Expr::real(e)])])
}

/// `typed` with `=` and this result behind it.
fn equal(typed: &str, result: Expr) -> Editor {
    let mut ed = Editor::new(Expr::Placeholder);
    typed.chars().chain(['=']).for_each(|c| {
        ed.run(&Char(c));
    });
    ed.set_results(Results { equal: Some(result), arrow: None, ..Results::default() });
    ed
}

/// `x + 2·x → 3·x`, with the cursor where it is after typing the arrow.
fn arrow() -> Editor {
    let mut ed = Editor::new(Expr::Placeholder);
    "x+2*x".chars().for_each(|c| {
        ed.run(&Char(c));
    });
    ed.run(&Symbolic);
    ed.set_results(Results { equal: None, arrow: Some(three_x()), ..Results::default() });
    ed
}

fn three_x() -> Expr {
    Expr::apply(Op::Mult, [Expr::real("3"), Expr::id("x")])
}

fn run(ed: &mut Editor, all: &[Command]) {
    all.iter().for_each(|c| {
        ed.run(c);
    });
}

fn times(n: usize, c: Command) -> Vec<Command> {
    vec![c; n]
}

/// What is selected, as it is copied.
fn copied(ed: &Editor) -> String {
    ed.selection_shown().map_or(String::new(), |e| notation(&e))
}

/// How often Left moves the cursor from the end until it is in front of the `=` or `→`.
fn stops(ed: &mut Editor) -> usize {
    run(ed, &[End]);
    let mut n = 0;
    while ed.behind_formula() {
        ed.run(&Left);
        n += 1;
        assert!(n < 200);
    }
    n
}

#[test]
fn every_kind_of_result_has_its_stops() {
    let neg = |e| Expr::apply(Op::Neg, [e]);
    let raw = |s: &str| Expr::Raw(RawXml(s.into()));
    let row = |items: Vec<Expr>| Expr::Matrix { rows: 1, cols: items.len(), items };
    let two = || Expr::real("2");
    // The place for the unit, the product in front of it and the `=` are three more.
    for (result, n) in [
        (Expr::real("6"), 2),
        (Expr::real("12.75"), 6),
        (neg(two()), 4),
        (power("2", "9"), 10),
        (Expr::apply(Op::Plus, [Expr::real("1"), Expr::real("2i")]), 6),
        (Expr::apply(Op::Percent, [Expr::real("25")]), 5),
        (row(vec![Expr::real("3"), Expr::real("6")]), 8),
        (row(vec![raw("[1 × 2]"), two()]), 7),
        (raw(NO_RESULT), 1),
    ] {
        let name = format!("{result:?}");
        assert_eq!(stops(&mut equal("2*3", result)), n + 3, "{name}");
    }
    // `3·x`: the product, two for each factor; and the arrow.
    assert_eq!(stops(&mut arrow()), 6);
}

#[test]
fn right_goes_through_the_result_to_its_unit() {
    let mut ed = equal("2*3", Expr::real("6"));
    let end = ed.cursor().clone();
    run(&mut ed, &times(5, Left));
    assert!(!ed.behind_formula());
    run(&mut ed, &times(5, Right));
    assert_eq!(*ed.cursor(), end);
    run(&mut ed, &[Right]);
    assert_eq!(*ed.cursor(), end);
    // Also from inside of it.
    run(&mut ed, &[Left, Left, End]);
    assert_eq!(*ed.cursor(), end);
    run(&mut ed, &[Home]);
    assert!(!ed.behind_formula());
    run(&mut ed, &[End]);
    assert_eq!(*ed.cursor(), end);
}

#[test]
fn deleting_marks_the_result_first() {
    for lefts in 0..5 {
        for key in [Backspace, Delete] {
            let mut ed = equal("2*3", Expr::real("6"));
            run(&mut ed, &times(lefts, Left));
            // At once on the `=`, and with Backspace at the start of the result.
            let direct = lefts == 4 || lefts == 3 && key == Backspace;
            assert_eq!(ed.run(&key), direct, "{lefts} {key:?}");
            assert_eq!(ed.marked().is_some(), !direct);
            if !direct {
                assert!(ed.run(&key));
            }
            assert_eq!(ed.expr().to_string(), "2*3");
            // The cursor is behind the 3.
            run(&mut ed, &[Char('5')]);
            assert_eq!(ed.expr().to_string(), "2*35");
        }
    }
}

#[test]
fn what_is_typed_on_a_marked_result_takes_its_place() {
    for (typed, out) in [('5', "2*35"), ('+', "2*3 + □"), ('/', "2*(3/□)"), ('!', "2*3!")] {
        let mut ed = equal("2*3", Expr::real("6"));
        run(&mut ed, &[Backspace, Char(typed)]);
        assert_eq!(ed.expr().to_string(), out);
        // One step.
        run(&mut ed, &[Undo]);
        assert_eq!(ed.expr().to_string(), "2*3 =");
    }
    // The arrows only take the mark away; `=` leaves it.
    let mut ed = equal("2*3", Expr::real("6"));
    let end = ed.cursor().clone();
    for key in [Left, Right, Home, Expand, SelectLeft, SelectAll] {
        run(&mut ed, &[Backspace, key]);
        assert_eq!((ed.marked(), ed.cursor()), (None, &end));
        assert!(ed.selection().is_none());
    }
    run(&mut ed, &[Backspace, Char('='), Symbolic]);
    assert!(ed.marked().is_some());
}

#[test]
fn nothing_can_be_typed_in_a_result() {
    for lefts in 0..5 {
        for select in 0..3 {
            for c in "7+*/^(!|)\\=:,x".chars().map(Char).chain([Symbolic]) {
                let mut ed = equal("2*3", Expr::real("6"));
                run(&mut ed, &times(lefts, Left));
                run(&mut ed, &times(select, SelectLeft));
                let at = ed.cursor().clone();
                if !ed.behind_formula() {
                    continue;
                }
                assert!(!ed.run(&c), "{lefts} {select} {c:?}");
                assert_eq!(*ed.cursor(), at);
            }
        }
    }
}

#[test]
fn selecting_goes_on_over_the_equals_sign() {
    let mut ed = equal("12*3", Expr::real("36"));
    let mut seen = vec![];
    for _ in 0..4 {
        ed.run(&SelectLeft);
        seen.push(copied(&ed));
    }
    let all = "(= (* 12 3) (@RSCALE 36 @RPLACEHOLDER))";
    assert_eq!(seen, ["(@SCALE 36 @PLACEHOLDER)", "(= 3 (@RSCALE 36 @RPLACEHOLDER))", all, all]);
    // From behind the 36, without the place for the unit.
    let mut ed = equal("12*3", Expr::real("36"));
    run(&mut ed, &[Left, Left]);
    let mut seen = vec![];
    for _ in 0..4 {
        ed.run(&SelectLeft);
        seen.push(copied(&ed));
    }
    assert_eq!(seen, ["36", "(= 3 36)", "(= (* 12 3) 36)", "(= (* 12 3) 36)"]);
    // Only the result alone can be pasted into a formula.
    assert_eq!(ed.selection(), None);
    let mut ed = equal("12*3", Expr::real("36"));
    run(&mut ed, &times(4, Left));
    ed.run(&SelectRight);
    assert_eq!(ed.selection(), Some(Expr::real("36")));
    // Deleting and typing do nothing.
    assert!(!ed.run(&Delete) && !ed.run(&Backspace) && !ed.run(&Char('7')));
    assert_eq!(copied(&ed), "36");
}

#[test]
fn a_power_of_ten_keeps_its_grouping() {
    let mut ed = equal("2*3", power("2", "9"));
    let mut seen = vec![];
    for _ in 0..4 {
        ed.run(&SelectLeft);
        seen.push(copied(&ed));
    }
    let result = "(@RSCALE (* 2 (^ 10 9)) @RPLACEHOLDER)";
    assert_eq!(seen[0], "(@SCALE (^ 10 9) @PLACEHOLDER)");
    assert_eq!(seen[1], "(@SCALE (* 2 (^ 10 9)) @PLACEHOLDER)");
    assert_eq!(seen[2..], [format!("(= 3 {result})"), format!("(= (* 2 3) {result})")]);
}

#[test]
fn the_cursor_moves_in_a_matrix_result_as_in_a_typed_one() {
    let items = ["1", "0", "0", "2"].map(Expr::real).to_vec();
    let mut ed = equal("2*3", Expr::Matrix { rows: 2, cols: 2, items });
    // Behind the last number.
    run(&mut ed, &times(4, Left));
    let place = |ed: &Editor| ed.cursor().path.last().copied();
    assert_eq!(place(&ed), Some(3));
    assert!(ed.move_cell(false));
    assert_eq!(place(&ed), Some(2));
    assert!(!ed.move_cell(false));
    assert!(ed.previous_cell());
    assert_eq!(place(&ed), Some(0));
    assert!(!ed.previous_cell());
    run(&mut ed, &[Command::Tab, Command::Tab]);
    assert_eq!(place(&ed), Some(1));
    assert!(!ed.run(&Command::NewLine) && !ed.run(&Command::NewColumn));
    assert_eq!(place(&ed), Some(1));
}

#[test]
fn space_selects_more_of_a_result() {
    let mut ed = equal("2*3", power("2", "9"));
    let end = ed.cursor().clone();
    run(&mut ed, &times(5, Left));
    let mut seen = vec![];
    for _ in 0..4 {
        ed.run(&Expand);
        seen.push(copied(&ed));
    }
    let all = "(= (* 2 3) (@RSCALE (* 2 (^ 10 9)) @RPLACEHOLDER))";
    let ten = "(* 2 (^ 10 9))";
    assert_eq!(seen, ["(^ 10 9)", ten, "(@SCALE (* 2 (^ 10 9)) @PLACEHOLDER)", all]);
    // From the unit: the whole result, everything, and back.
    run(&mut ed, &[End, Expand]);
    assert_eq!(copied(&ed), "(@SCALE (* 2 (^ 10 9)) @PLACEHOLDER)");
    run(&mut ed, &[Expand]);
    assert_eq!(copied(&ed), all);
    run(&mut ed, &[Expand]);
    assert_eq!(*ed.cursor(), end);
}

#[test]
fn the_same_behind_an_arrow() {
    let mut ed = arrow();
    // Behind the keyword the arrow itself, then the result.
    run(&mut ed, &[Right]);
    assert!(ed.behind_formula());
    run(&mut ed, &[Backspace]);
    assert_eq!(ed.expr().to_string(), "x + 2*x");
    let mut ed = arrow();
    run(&mut ed, &[End, SelectLeft]);
    assert_eq!(copied(&ed), "x");
    run(&mut ed, &[SelectLeft]);
    assert_eq!(copied(&ed), "(* 3 x)");
    assert_eq!(ed.selection(), Some(three_x()));
    run(&mut ed, &[SelectLeft]);
    assert_eq!(copied(&ed), "(@SYM_EVAL x (@KW_STACK @PLACEHOLDER) (* 3 x))");
    let mut ed = arrow();
    run(&mut ed, &[SelectLeft]);
    assert_eq!(copied(&ed), "(@SYM_EVAL x (@KW_STACK @PLACEHOLDER) 3)");
    run(&mut ed, &[SelectLeft]);
    assert_eq!(copied(&ed), "(@SYM_EVAL (* 2 x) (@KW_STACK @PLACEHOLDER) 3)");
    // `=` goes around all of it, wherever the cursor is.
    for rights in 1..4 {
        let mut ed = arrow();
        run(&mut ed, &times(rights, Right));
        assert!(ed.run(&Char('=')));
        assert!(matches!(ed.expr(), Expr::Eval { .. }));
    }
    let mut ed = arrow();
    run(&mut ed, &[End, Backspace]);
    assert!(ed.marked().is_some());
    run(&mut ed, &[Backspace]);
    assert_eq!(ed.expr().to_string(), "x + 2*x");
    // A keyword on the arrow goes over it.
    let mut ed = arrow();
    run(&mut ed, &[Right, Command::Keyword("solve")]);
    assert_eq!(ed.expr().to_string(), "x + 2*x →[solve]");
}

#[test]
fn a_new_result_does_not_lose_the_cursor() {
    let mut ed = equal("2*3", Expr::real("123.45"));
    run(&mut ed, &times(3, Left));
    ed.set_results(Results { equal: Some(Expr::real("6")), arrow: None, ..Results::default() });
    // Where it was is no more: it goes to the end.
    let mut other = ed.clone();
    other.run(&End);
    assert_eq!(ed.cursor(), other.cursor());
    let mut ed = arrow();
    ed.set_results(Results::default());
    run(&mut ed, &[End]);
    ed.set_results(Results { equal: None, arrow: Some(three_x()), ..Results::default() });
    run(&mut ed, &[SelectLeft]);
    assert_eq!(copied(&ed), "x");
}

#[test]
fn a_selection_grows_over_a_power_step_by_step() {
    let mut ed = Editor::new(Expr::Placeholder);
    "a+x^2".chars().for_each(|c| {
        ed.run(&Char(c));
    });
    run(&mut ed, &[Right, Char('+'), Char('1')]);
    let mut seen: Vec<String> = vec![];
    for _ in 0..8 {
        ed.run(&SelectLeft);
        let now = copied(&ed);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    assert_eq!(seen, ["1", "(+ (^ x 2) 1)", "(+ (+ a (^ x 2)) 1)"]);
}

#[test]
fn deleting_in_front_of_the_sign_and_over_the_arrow() {
    // Delete in front of the sign takes it away at once.
    let mut ed = equal("2*3", Expr::real("6"));
    run(&mut ed, &times(5, Left));
    run(&mut ed, &[Delete, Char('+')]);
    assert_eq!(ed.expr().to_string(), "2*3 + □");
    let mut ed = arrow();
    run(&mut ed, &[Left, Delete]);
    assert_eq!(ed.expr().to_string(), "x + 2*x");
    // In the empty place over the arrow Backspace does nothing, Delete takes the arrow away.
    let mut ed = arrow();
    let start = ed.cursor().clone();
    assert!(!ed.run(&Backspace));
    assert_eq!((ed.cursor(), ed.marked()), (&start, None));
    assert!(ed.run(&Delete));
    assert_eq!(ed.expr().to_string(), "x + 2*x");
    // Behind a keyword Delete marks first; in front of it Backspace does nothing.
    for (keys, out) in [
        (vec![Delete, Delete], "x + 2*x"),
        (vec![Delete, Backspace], "x + 2*x"),
        (vec![Delete, Char('5')], "x + 2*x5"),
        (vec![Delete, Char('=')], "x + 2*x ="),
    ] {
        let mut ed = arrow();
        run(&mut ed, &[Char('a')]);
        run(&mut ed, &keys);
        assert_eq!(ed.expr().to_string(), out, "{keys:?}");
    }
    let mut ed = arrow();
    run(&mut ed, &[Char('a'), Delete]);
    assert!(ed.marked().is_some());
    run(&mut ed, &[Left]);
    assert!(ed.marked().is_none());
    let mut ed = arrow();
    run(&mut ed, &[Char('a'), Left]);
    assert!(!ed.run(&Backspace));
}

/// Only a damaged file has a statement inside of brackets: selecting and deleting work there too.
#[test]
fn a_statement_in_brackets_can_be_selected() {
    let brackets = |e: Expr| Expr::Parens(Box::new(Expr::Parens(Box::new(e))));
    let one = || Box::new(Expr::real("1"));
    let keywords = Expr::Sequence(vec![Expr::id("ztrans"), Expr::id("n")]);
    let arrow = Expr::SymEval { expr: one(), command: Some(Box::new(keywords)), result: None };
    for e in [brackets(arrow), brackets(Expr::Eval { expr: one(), unit: None })] {
        let mut place = Editor::new(e);
        place.run(&Home);
        for _ in 0..12 {
            for (wider, select) in (0..4).flat_map(|n| [(n, SelectLeft), (n, SelectRight)]) {
                let mut ed = place.clone();
                run(&mut ed, &times(wider, Expand));
                run(&mut ed, &times(6, select));
                ed.run(&Backspace);
            }
            place.run(&Right);
        }
    }
}
