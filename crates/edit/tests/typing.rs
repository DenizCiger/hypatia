//! Typing as a student does, through the Austrian keymap and physical key codes.
use hypatia_edit::{Command, Editor};
use hypatia_keymap::{Keyboard, Mods, Press, commands, position};
use hypatia_model::{Content, Expr, Op};

/// Characters are typed by their Austrian key; `<C-x>` is Strg+x, `<CS-x>` Strg+Umschalt+x;
/// `<right> <left> <bs> <del> <home> <end>` are named keys. A space expands the selection.
fn keys(script: &str) -> Editor {
    let mut ed = Editor::new(Expr::Placeholder);
    type_into(&mut ed, script);
    ed
}

fn type_into(ed: &mut Editor, script: &str) {
    let mut k = Keyboard::austrian().expect("xkb layout 'at'");
    let mut rest = script;
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(end) = rest[1..].find('>').filter(|&e| e > 0)
        {
            let token = &rest[1..=end];
            rest = &rest[end + 2..];
            let named = match token {
                "right" => Some(Command::Right),
                "left" => Some(Command::Left),
                "bs" => Some(Command::Backspace),
                "del" => Some(Command::Delete),
                "home" => Some(Command::Home),
                "end" => Some(Command::End),
                "sleft" => Some(Command::SelectLeft),
                "sright" => Some(Command::SelectRight),
                "shome" => Some(Command::LeafStart),
                "send" => Some(Command::LeafEnd),
                "nl" => Some(Command::NewLine),
                "col" => Some(Command::NewColumn),
                "tab" => Some(Command::Tab),
                "lt" => None,
                _ => None,
            };
            if let Some(cmd) = named {
                ed.run(&cmd);
                continue;
            }
            if token == "lt" {
                press(ed, &mut k, '<', Mods::default());
                continue;
            }
            let (mods, key) = token.split_once('-').expect("modifier token");
            let m = Mods { ctrl: mods.contains('C'), shift: mods.contains('S'), ..Mods::default() };
            press(ed, &mut k, key.chars().next().expect("key"), m);
            continue;
        }
        rest = &rest[c.len_utf8()..];
        let (code, m) = position(c).unwrap_or_else(|| panic!("no key types {c}"));
        run(ed, k.press(code, m));
        // An accent key needs a space to type the accent itself.
        if matches!(c, '^' | '´' | '`') {
            run(ed, k.press(57, Mods::default()));
        }
    }
}

fn press(ed: &mut Editor, k: &mut Keyboard, base: char, m: Mods) {
    let (code, _) = position(base).unwrap_or_else(|| panic!("no key for {base}"));
    run(ed, k.press(code, m));
}

fn run(ed: &mut Editor, p: Press) {
    for c in commands(&p) {
        ed.run(&c);
    }
}

fn show(script: &str) -> String {
    keys(script).expr().to_string()
}

#[test]
fn precedence_follows_the_typing() {
    assert_eq!(show("1+2*3"), "1 + 2*3");
    assert_eq!(show("2*3+1"), "2*3 + 1");
    assert_eq!(show("1-2-3"), "1 - 2 - 3");
    assert_eq!(show("a*b+c*d"), "a*b + c*d");
    assert_eq!(show("1+2<left><left><left>*5"), "1*5 + 2");
    assert_eq!(show("-5+3"), "-5 + 3");
    assert_eq!(show("a<lt>=b"), "a ≤ b");
    assert_eq!(show("a<lt>>b"), "a ≠ b");
    assert_eq!(show("a>=b"), "a ≥ b");
}

#[test]
fn fractions_and_powers_keep_the_cursor_inside() {
    assert_eq!(show("a/b+c"), "a/(b + c)");
    assert_eq!(show("a/b<right>+c"), "a/b + c");
    assert_eq!(show("a/b  +c"), "a/b + c");
    assert_eq!(show("2^3+1"), "2^(3 + 1)");
    assert_eq!(show("2^3<right>+1"), "2^3 + 1");
    assert_eq!(show("(x-m)/s"), "(x - m)/s");
    // Typed brackets stay; a selected numerator has none.
    assert!(matches!(keys("(x-m)/s").expr(), Expr::Apply { op: Op::Div, args }
        if matches!(args[0], Expr::Parens(_))));
    assert!(matches!(keys("x-m  /s").expr(), Expr::Apply { op: Op::Div, args }
        if matches!(args[0], Expr::Apply { op: Op::Minus, .. })));
    assert_eq!(show("(5/6<right>)^4"), "(5/6)^4");
    assert_eq!(show("1-(5/6<right>)^4"), "1 - (5/6)^4");
}

#[test]
fn names_calls_and_subscripts() {
    assert_eq!(show("qnorm(0.2,0,1)"), "qnorm(0.2, 0, 1)");
    assert_eq!(show("x<C-->unten:3"), "x_unten := 3");
    assert_eq!(show("s<C-g>"), "σ");
    assert_eq!(show("s<C-g><C-g>"), "s");
    assert_eq!(show("2x"), "2x");
    assert_eq!(show("1-3l<C-g>^2"), "1 - 3λ^2");
    assert!(matches!(keys("(a)b").expr(), Expr::Apply { op: Op::Scale, .. }));
    assert!(matches!(keys("(a)(b)").expr(), Expr::Apply { op: Op::Scale, .. }));
    assert_eq!(show("20%"), "20%");
    assert_eq!(show("1-88%^x"), "1 - 88%^x");
    assert_eq!(show("(1-p)%"), "(1 - p)%");
    assert_eq!(show("ab<left>+c"), "a + cb");
}

/// Recorded from Mathcad Prime 11 on 2026-12-20 (recordings).
#[test]
fn the_cursor_stops_on_operators() {
    assert_eq!(show("1+2<left>*5"), "1 + 5*2");
    assert_eq!(show("1+2<left><left>*"), "1*2");
    assert_eq!(show("1+2<left><left>*5"), "1*2");
    assert_eq!(show("1+2<left><left>5"), "1 + 2");
    assert_eq!(show("a+b<left><left>-c"), "a - b");
    assert_eq!(show("12+34<left><left><left>*5"), "12*34");
    assert_eq!(show("1+2<left><left><left><right>*"), "1*2");
    assert_eq!(show("1+2<left><left><left><left>-"), show("-1+2"));
    assert_eq!(show("1+2*3<left><left>+"), "1 + 2 + 3");
    assert_eq!(show("1+2*3<left><left><left><left>*"), "1 + □*2*3");
    assert_eq!(show("1+2<left><left>/"), "1/2");
    assert_eq!(show("1+2<left><left>^"), "1^2");
    assert_eq!(show("1+2<left><left><bs>"), "12");
    assert_eq!(show("1+2<left><left><del>"), "12");
    assert_eq!(show("a+b<left><left><bs>"), "ab");
    assert_eq!(show("a+2<left><left><bs>"), "a2");
    for s in ["2+a<left><left><bs>", "(a)+b<left><left><bs>"] {
        assert!(matches!(keys(s).expr(), Expr::Apply { op: Op::Scale, .. }), "{s}");
    }
}

/// Recorded from Mathcad Prime 11 on 2026-12-20, as are the next three.
#[test]
fn brackets_and_seams_are_deleted_like_characters() {
    for (script, left) in [
        ("(a+b)<left>*", "(a + b)*□"),
        ("(a+b)<left><left>*", "(a + b*□)"),
        ("(a+b)<left>c", "(a + b)"),
        ("(a+b)<left>/c", "(a + b)/c"),
        ("(a+b)<left>^2", "(a + b)^2"),
        ("(a+b)<left>)*c", "(a + b)*c"),
        ("(a+b)<home><right>*", "□*(a + b)"),
        ("2+f(1,3)<left>*", "2 + f(1, 3)*□"),
        ("f(1,3)<left><left>*", "f(1, 3*□)"),
        ("2+f(1,3)<left><sleft><del>", "2 + □"),
        ("2+f(1,3)<left><sleft><sleft><del>", "□"),
        ("(a+b)<bs>", "a + b"),
        ("(a+b)<left><bs>*c", "a + b*c"),
        ("(a+b)<left><del>", "a + b"),
        ("(a+b)<home><del>", "a + b"),
        ("(a)<home><right><bs>", "a"),
        ("2*(a+b)<left><bs>", "2*a + b"),
        ("(a+b)*c<home><right><bs>", "a + b*c"),
        ("a+(b)<left><left><left><bs>", "a + b"),
        ("f(1,2)<left><bs>", "f(1, 2)"),
        ("f(1,2)<left><del>", "f(1, 2)"),
        ("\\9<left><bs>", "9"),
        ("1+2+3<home><right><del>", "12 + 3"),
        ("a+b<left><bs>", "ab"),
        ("a/b<left><bs>", "ab"),
        ("a/b<home><right><right><del>", "ab"),
        ("a+b   /c<left><bs>", "a + bc"),
        ("x^2<left><bs>", "x2"),
        ("x^2<home><right><del>", "x2"),
        ("x:1<home><right><del>", "x1"),
        ("x:1=<home><right><del>", "x1 ="),
        ("f(1,2)<left><left><left><bs>", "f(12)"),
        ("f(1,2)<home><right><right><right><del>", "f(□, 2)"),
    ] {
        assert_eq!(show(script), left, "{script}");
    }
}

#[test]
fn shift_selects_whole_operands_along_the_line() {
    for (script, left) in [
        ("1+2+3<sleft><del>", "1 + 2 + □"),
        ("1+2+3<sleft><sleft><del>", "1 + □"),
        ("1+2+3<sleft><sleft><bs>", "1 + □"),
        ("1+2+3<sleft><sleft><sleft><del>", "□"),
        ("123<sleft><del>", "□"),
        ("a*b+c<sleft><sleft><del>", "a*□"),
        ("a+b*c*d<sleft><sleft><del>", "a + b*□"),
        ("a-b-c<sleft><sleft><del>", "a - □"),
        ("1/2<sleft><del>", "1/□"),
        ("1/2<sleft><sleft><del>", "□"),
        ("2+a/b<sleft><sleft><del>", "2 + □"),
        ("2+(a+b)<sleft><del>", "2 + □"),
        ("x:1+2<sleft><sleft><sleft><del>", "□"),
        ("a+b<home><sright><del>", "□ + b"),
        ("a+b<home><sright><sright><del>", "□"),
        ("1+2+3<left><sleft><del>", "1 + □"),
        ("1+2+3<left><sright><del>", "1 + 2 + □"),
        ("5+123<left><sleft><del>", "5 + □"),
        ("1+2<left><left><sleft><del>", "□"),
        ("1+2+3<home><right><sright><del>", "□ + 3"),
        ("1+2+3<home><right><right><sright><del>", "□ + 3"),
        ("1+2+3<sleft><sleft><sright><del>", "1 + 2 + □"),
        ("1+2+3<home><sright><sright><sleft><sleft><sleft><del>", "□ + 2 + 3"),
        ("1+2+3<sleft><sleft> <del>", "□"),
        ("1+2=<sleft><del>", "1 + 2 ="),
        ("12+34<shome><del>", "12 + 4"),
        ("1+2+3<home><send><del>", "12 + 3"),
        ("12+34<send>7", "12 + 347"),
    ] {
        assert_eq!(show(script), left, "{script}");
    }
}

#[test]
fn typing_over_neighbours_and_leaving_the_selection() {
    for (script, left) in [
        ("1+2+3<sleft><sleft>7", "1 + 7"),
        ("1+2+3<sleft><sleft>/", "1 + (2 + 3)/□"),
        ("1+2+3<sleft><sleft>*", "1 + (2 + 3)*□"),
        ("1+2+3<sleft><sleft>-", "1 + 2 + 3 - □"),
        ("1+2+3<sleft><sleft>^4", "1 + (2 + 3)^4"),
        ("1+2+3<sleft><sleft>(", "1 + (2 + 3)"),
        ("1+2+3<sleft><sleft>)", "1 + (2 + 3)"),
        ("1+2+3<sleft><sleft>!", "1 + (2 + 3)!"),
        ("1+2+3<sleft><sleft>%", "1 + (2 + 3)%"),
        ("1+2+3<sleft><sleft>|", "1 + |2 + 3|"),
        ("1+2+3<sleft><sleft>\\", "1 + root(2 + 3, □)"),
        ("1+2+3<sleft><sleft>=", "1 + 2 + 3 ="),
        ("1+2+3<sleft><sleft>:", "1 + 2 + 3"),
        ("1+2+3<sleft><sleft><C-->", "1 + 2 + 3"),
        ("a*b+c<sleft><sleft>/", "a*((b + c)/□)"),
        // Without Umschalt the cursor goes back to where it was.
        ("1+2+3<sleft><sleft><left>*", "1 + 2 + 3*□"),
        ("1+2+3<sleft><sleft><right>*", "1 + 2 + 3*□"),
        ("1+2+3<home><sright><sright><right>*", "□*1 + 2 + 3"),
        ("1+2+3  <left>*", "1 + 2 + 3*□"),
        // A space takes one term after the other; the fourth is back at the start.
        ("1+2+3  *", "1 + (2 + 3)*□"),
        ("1+2+3   *", "(1 + 2 + 3)*□"),
        ("1+2+3    *", "1 + 2 + 3*□"),
        ("1+2+3    <left>*", "1 + 2 + 3*□"),
        ("1+2+3    <left><left>*", "1 + 2 + □*3"),
        // A space in an empty place selects what the place is in (space-empty.txt).
        ("x+ c", "c"),
        ("ab: +c", "c"),
        ("2* +1", "2*□ + 1"),
    ] {
        assert_eq!(show(script), left, "{script}");
    }
    let mut ed = keys("1+2+3<sleft><sleft><del>");
    ed.run(&Command::Undo);
    ed.run(&Command::Delete);
    assert_eq!(ed.expr().to_string(), "1 + □", "undo brings the selection back");
}

#[test]
fn pasting_continues_the_line_or_adds_brackets() {
    let copy = |script: &str| keys(script).selection().expect("something selected");
    let pasted = |into: &str, part: &str| {
        let mut ed = keys(into);
        ed.run(&Command::Paste(Box::new(copy(part))));
        ed.expr().clone()
    };
    let sum = "1+2+3<sleft><sleft>";
    for (into, part, result) in [
        ("4*", sum, "4*(2 + 3)"),
        ("4+", sum, "4 + 2 + 3"),
        ("5-", sum, "5 - (2 + 3)"),
        ("", sum, "2 + 3"),
        ("x^", sum, "x^(2 + 3)"),
        ("f(", sum, "f(2 + 3)"),
        ("x:", sum, "x := 2 + 3"),
        ("a+b+c<sleft><sleft>", sum, "a + 2 + 3"),
        ("2*", "b*c*d<sleft><sleft>", "2*c*d"),
        ("a-", "b*c*d<sleft><sleft>", "a - c*d"),
        ("a+", "b-c  ", "a + b - c"),
        // Nothing selected, no empty place: nothing happens.
        ("2", sum, "2"),
        ("34<left>", sum, "34"),
        ("7+8<left><left>", sum, "7 + 8"),
        // A statement does not fit into a formula.
        ("2+", "a:1<sleft><sleft>", "2 + □"),
    ] {
        assert_eq!(pasted(into, part).to_string(), result, "{into} <- {part}");
    }
    // The line is grouped as if typed, and an exponent has no visible brackets.
    assert_eq!(pasted("4+", sum), *keys("4+2+3").expr());
    assert_eq!(pasted("2*", "b*c*d<sleft><sleft>"), *keys("2*c*d").expr());
    assert_eq!(pasted("x^", sum), *keys("x^2+3").expr());
    assert!(keys("8+9").selection().is_none());
}

#[test]
fn a_root_takes_what_is_before_it_as_index() {
    assert_eq!(show("\\9"), "√(9)");
    assert_eq!(show("x\\"), "root(x, □)");
    assert_eq!(show("2\\9"), "root(2, 9)");
    assert_eq!(show("a+x\\9"), "a + root(x, 9)");
}

#[test]
fn statements() {
    assert_eq!(show("a:2"), "a := 2");
    assert_eq!(show("a:2+3="), "a := 2 + 3 =");
    assert_eq!(show("2+3="), "2 + 3 =");
    assert_eq!(show("2+3=x"), "2 + 3 =");
    assert_eq!(show("m<C-g><C-+>?"), "μ = ?");
    assert_eq!(show("x<C-+>2<C-.>solve,x"), "x = 2 →[solve, x]");
    assert_eq!(show("<CS-z>"), "∞");
    // `|` closes the pair it is in, on purpose unlike Mathcad.
    assert_eq!(show("|1-a|+2"), "|1 - a| + 2");
    assert_eq!(show("x|1-a|"), "x|1 - a|");
}

#[test]
fn deleting() {
    assert_eq!(show("12<bs>"), "1");
    assert_eq!(show("1+<bs>"), "1");
    assert_eq!(show("1+2<bs><bs>"), "1");
    assert_eq!(show("x:<bs>"), "x");
    assert_eq!(show("f(<bs>"), "f");
    assert_eq!(show("(<bs>"), "□");
    // The result is marked first (recorded).
    assert_eq!(show("2+3=<bs>"), "2 + 3 =");
    assert_eq!(show("2+3=<bs><bs>"), "2 + 3");
    assert_eq!(show("a/b<right><bs>"), "a/b");
    assert_eq!(show("a/b<right><bs><bs>"), "□");
    assert_eq!(show("a+b<home><del>"), "□ + b");
    // The empty place is already the end of the name (recorded).
    assert_eq!(show("ab<C-->1<bs><bs>"), "a");
    assert_eq!(show("f(1,2<bs><bs>"), "f(1)");
}

#[test]
fn selection_typing_and_undo() {
    assert_eq!(show("a+b  *c"), "(a + b)*c");
    assert_eq!(show("a+b  3"), "3");
    let mut ed = keys("1+2");
    ed.run(&Command::Undo);
    assert_eq!(ed.expr().to_string(), "1 + □");
    ed.run(&Command::Undo);
    ed.run(&Command::Redo);
    assert_eq!(ed.expr().to_string(), "1 + □");
    assert!(!ed.run(&Command::Right) || ed.expr().to_string() == "1 + □");
}

#[test]
fn every_stop_is_reachable_and_nothing_panics() {
    // Arbitrary key soup must never panic and the cursor must always be valid.
    let soup = "a+(b/c^2)!-x<C-->1:q(1,2)=<bs><left><left><left>*|5|\\9<bs><del><home>/ ,<C-.>";
    let select = [Command::SelectLeft, Command::SelectRight, Command::SelectLeft];
    let mut ed = Editor::new(Expr::Placeholder);
    for (i, _) in soup.char_indices() {
        type_into(&mut ed, &soup[i..soup[i..].chars().next().map_or(i, |c| i + c.len_utf8())]);
        // Every selection from here, typed over in every way, stays valid too.
        for n in 1..6 {
            for c in "7+*/^(!|)\\=:,".chars().map(Command::Char).chain([Command::Delete]) {
                let mut other = ed.clone();
                for k in 0..n {
                    other.run(&select[(k / 2 + i) % 3]);
                    assert!(hypatia_edit::valid(&other.view(), other.cursor()));
                }
                let part = other.selection().unwrap_or(Expr::Placeholder);
                other.run(&c);
                assert!(hypatia_edit::valid(&other.view(), other.cursor()), "{}", other.expr());
                other.run(&Command::Paste(Box::new(part)));
                assert!(hypatia_edit::valid(&other.view(), other.cursor()), "{}", other.expr());
            }
        }
        assert!(
            hypatia_edit::valid(&ed.view(), ed.cursor()),
            "cursor {:?} not valid in {}",
            ed.cursor(),
            ed.expr()
        );
    }
}

/// The same tree up to what typing cannot know: labels, stored results, the empty unit.
fn plain(e: &Expr) -> Expr {
    let b = |e: &Expr| Box::new(plain(e));
    match e {
        Expr::Id { name, .. } => Expr::Id { name: name.clone(), label: None, contextual: false },
        Expr::Parens(a) => Expr::Parens(b(a)),
        Expr::Apply { op, args } => Expr::Apply { op: *op, args: args.iter().map(plain).collect() },
        Expr::Call { func, args } => {
            Expr::Call { func: b(func), args: args.iter().map(plain).collect() }
        }
        Expr::Define { lhs, rhs, global } => {
            Expr::Define { lhs: b(lhs), rhs: b(rhs), global: *global }
        }
        Expr::Eval { expr, .. } => Expr::Eval { expr: b(expr), unit: None },
        Expr::SymEval { expr, command, .. } => {
            Expr::SymEval { expr: b(expr), command: command.as_deref().map(b), result: None }
        }
        Expr::Sequence(items) => Expr::Sequence(items.iter().map(plain).collect()),
        other => other.clone(),
    }
}

/// A whole sheet typed as in Mathcad, which saved these trees.
#[test]
fn types_the_coffee_sheet_with_german_keys() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/kaffee.mcdx");
    let ws = hypatia_mcdx::read(&path).expect("reads");
    let scripts = [
        (2, "m<C-g>:505"),
        (3, "x<C-->min:500"),
        (4, "P(X<lt>x<C-->min<C-->)<C-+>2%"),
        (5, "z:qnorm(2%,0,1)="),
        (6, "s<C-g>:z<C-+>x<C-->min<C-->-m<C-g>  /s<C-g><C-.>solve,s<C-g>="),
        (8, "pnorm(x<C-->min<C-->,m<C-g>,s<C-g>)="),
        (9, "A:pnorm(510,m<C-g>,s<C-g>)-pnorm(x<C-->min<C-->,m<C-g>,s<C-g>)="),
        (12, "clear(m<C-g>,s<C-g>)"),
        (13, "s<C-g>:1.5"),
        (14, "m<C-->neu<C-->:z<C-+>x<C-->min<C-->-m<C-g>  /s<C-g><C-.>solve,m<C-g>="),
        (15, "d:505-m<C-->neu"),
        (17, "n:12000"),
        (18, "n*d/1000="),
        (20, "k:qbinom(0.99,24,2%)="),
        (21, "pbinom(k,24,2%)="),
    ];
    for (id, script) in scripts {
        let region = ws.regions.iter().find(|r| r.id == id).expect("region");
        let Content::Math(m) = &region.content else { panic!("region {id} is not math") };
        let typed = keys(script);
        assert_eq!(plain(typed.expr()), plain(&m.expr), "region {id}: {script}");
    }
}

/// Recorded from Mathcad Prime 11 on 2026-12-20 (recordings, set 5).
#[test]
fn imaginary_numbers_are_typed_as_a_number_and_i() {
    assert!(matches!(keys("3+4i").expr(), Expr::Apply { op: Op::Plus, args }
        if args[1] == Expr::real("4i")));
    assert_eq!(keys("2.5j").expr(), &Expr::real("2.5j"));
    // A lone `i` is a name; after an `i` only a name goes on, a digit is dropped.
    assert_eq!(keys("i").expr(), &Expr::id("i"));
    assert_eq!(keys("4i5").expr(), &Expr::real("4i"));
    assert!(matches!(keys("4ix").expr(), Expr::Apply { op: Op::Scale, args }
        if args == &[Expr::real("4"), Expr::id("ix")]));
    assert_eq!(keys("4i<bs>").expr(), &Expr::real("4"));
    assert_eq!(keys("4i<bs>5").expr(), &Expr::real("45"));
}

#[test]
fn keyword_lines_stack_with_shift_enter() {
    let ed = keys("x<C-.>solve,x<nl>float,4<nl>expand");
    let Expr::SymEval { command: Some(c), .. } = ed.expr() else { panic!("{}", ed.expr()) };
    let Expr::Stack(lines) = c.as_ref() else { panic!("{c}") };
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], Expr::Sequence(vec![Expr::id("solve"), Expr::id("x")]));
    assert_eq!(lines[2], Expr::id("expand"));
    // Backspace in an empty new line takes it away again.
    let ed = keys("x<C-.>solve,x<nl><bs>");
    let Expr::SymEval { command: Some(c), .. } = ed.expr() else { panic!() };
    assert_eq!(**c, Expr::Sequence(vec![Expr::id("solve"), Expr::id("x")]));
}

#[test]
fn templates_take_the_places_in_the_order_recorded_from_mathcad() {
    let n = Expr::real;
    let id = Expr::id;
    // Strg+Umschalt+D: variable, order, body; the order stays empty if skipped.
    let ed = keys("<CS-d>x<right><right>x");
    assert_eq!(ed.expr(), &Expr::apply(Op::Derivative, [id("x"), Expr::Placeholder, id("x")]));
    // Strg+Umschalt+I: lower, (sign), upper, body, (d), variable.
    let ed = keys("<CS-i>1<right><right>2<right>x<right><right>x");
    assert_eq!(ed.expr(), &Expr::apply(Op::Integral, [n("1"), n("2"), id("x"), id("x")]));
    // What is typed on the sign is lost.
    let ed = keys("<CS-i>1<right>q<right>2");
    assert_eq!(
        ed.expr(),
        &Expr::apply(Op::Integral, [n("1"), n("2"), Expr::Placeholder, Expr::Placeholder])
    );
    // A sum: `=` in the first place gives the start value.
    let ed = keys("<CS-4>k=1<right><right>n<right>k");
    let start = Expr::apply(Op::Equal, [id("k"), n("1")]);
    assert_eq!(ed.expr(), &Expr::apply(Op::Summation, [start, id("n"), id("k")]));
}

#[test]
fn a_sum_in_the_body_of_a_sum_or_derivative_goes_around_it() {
    let ed = keys("<CS-4>k<right><right>n<right>2*k+1");
    let Expr::Apply { op: Op::Plus, args } = ed.expr() else { panic!("{}", ed.expr()) };
    assert!(matches!(&args[0], Expr::Apply { op: Op::Summation, .. }));
    assert_eq!(args[1], Expr::real("1"));
    // An integral keeps it in its body.
    let ed = keys("<CS-i>0<right><right>1<right>x+1");
    let Expr::Apply { op: Op::Integral, args } = ed.expr() else { panic!("{}", ed.expr()) };
    assert!(matches!(&args[2], Expr::Apply { op: Op::Plus, .. }));
}

#[test]
fn the_empty_first_place_of_a_sum_stays_but_not_of_a_derivative() {
    assert!(matches!(keys("<CS-4><bs>").expr(), Expr::Apply { op: Op::Summation, .. }));
    assert!(matches!(keys("<CS-i>a<bs><bs>").expr(), Expr::Apply { op: Op::Integral, .. }));
    assert_eq!(keys("<CS-d><bs>").expr(), &Expr::Placeholder);
}

/// Recorded (set 8): `Π k·2` is the product of `k` times 2, while a sum's body keeps the `·`.
#[test]
fn a_product_lets_go_of_a_times_but_a_sum_does_not() {
    let ed = keys("<CS-3>k=1<right><right>3<right>k*2");
    let Expr::Apply { op: Op::Mult, args } = ed.expr() else { panic!("{}", ed.expr()) };
    assert!(matches!(&args[0], Expr::Apply { op: Op::Product, .. }));
    assert_eq!(args[1], Expr::real("2"));
    let ed = keys("<CS-4>k=1<right><right>3<right>k*2");
    assert!(matches!(ed.expr(), Expr::Apply { op: Op::Summation, .. }), "{}", ed.expr());
    let ed = keys("<CS-3>k=1<right><right>3<right>k/2");
    assert!(matches!(ed.expr(), Expr::Apply { op: Op::Product, .. }), "{}", ed.expr());
}

/// Recorded from Mathcad Prime 11 on 2026-12-21 (recordings, set 9): `Strg+Ä` primes a function.
#[test]
fn prime_after_a_function_gives_its_derivative() {
    let show = |s: &str| keys(s).expr().to_string();
    assert_eq!(show("f<C-ä>(3)"), "f′(3)");
    assert_eq!(show("f<C-ä><C-ä>(3)"), "f′′(3)");
    assert_eq!(show("f<C-ä>x"), "f′x");
    assert_eq!(show("f<C-ä><bs>"), "f");
    assert_eq!(show("f<C-ä>+1"), "f′ + 1");
}

/// Recorded from Mathcad Prime 11 on 2026-12-21 (recordings, set 10): the matrix key, new
/// columns and rows, and moving between places with the arrow keys and Tab.
#[test]
fn matrices_grow_and_the_cursor_walks_them() {
    let show = |s: &str| keys(s).expr().to_string();
    assert_eq!(show("<C-m>1"), "[1]");
    assert_eq!(show("<C-m>1<col>2"), "[1 2]");
    assert_eq!(show("<C-m>1<col>2<nl>3"), "[1 2; □ 3]");
    // Tab goes on to the next place, a new row after the last.
    assert_eq!(show("<C-m>1<col>2<nl>3<tab>4"), "[1 2; □ 3; 4 □]");
    assert_eq!(show("<C-m>1<col>2<nl>3<tab>7<tab>8"), "[1 2; □ 3; 7 8]");
    // A column after the first, a row below the first.
    assert_eq!(show("<C-m>1<col>2<nl>3<left><left><col>7"), "[1 □ 2; □ 7 3]");
    assert_eq!(show("<C-m>1<col>2<nl>3<left><left><nl>7"), "[1 2; □ 3; 7 □]");
    // Left from the start of a place goes to the end of the one before it, in reading order.
    assert_eq!(show("<C-m>1<col>2<nl>3<left><left><left>9"), "[1 29; □ 3]");
    assert_eq!(show("<C-m>1<col>2<nl>3<left><left><left><left>9"), "[1 92; □ 3]");
    assert_eq!(show("<C-m>1<right>+2"), "[1] + 2");
    assert_eq!(show("<C-m>1<left><left>+2"), "2 + [1]");
    assert_eq!(show("<C-m>1<left>+2"), "[2 + 1]");
    // The brackets are a place to stand on: operators go outside.
    assert_eq!(show("<C-m>1<right><right>+2"), "[1] + 2");
    assert_eq!(show("A:<C-m>1<col>2<right><right>*2"), "A := [1 2]*2");
    // Beside something Strg+M gives a factor.
    assert_eq!(show("1<C-m>"), "1[□]");
}

#[test]
fn up_and_down_move_between_rows() {
    let mut ed = keys("<C-m>1<nl>2<nl>3");
    assert!(ed.move_cell(false));
    assert!(ed.move_cell(false));
    assert!(!ed.move_cell(false));
    type_into(&mut ed, "9");
    assert_eq!(ed.expr().to_string(), "[91; 2; 3]");
    assert!(ed.move_cell(true));
    type_into(&mut ed, "8");
    assert_eq!(ed.expr().to_string(), "[91; 82; 3]");
}

#[test]
fn index_transpose_and_column() {
    // As recorded from Mathcad (index.txt): `v[1+2` is one index, `Right` leaves it.
    let sum = Expr::apply(Op::Plus, [Expr::real("1"), Expr::real("2")]);
    let v = Expr::apply(Op::Index, [Expr::id("w")]);
    let e = keys("w[1+2<right>");
    assert_eq!(e.expr(), &Expr::call(v, [sum]));
    let e = keys("B<CS-t>");
    assert_eq!(e.expr(), &Expr::apply(Op::Transpose, [Expr::id("B")]));
    let e = keys("C<CS-c>1");
    assert_eq!(e.expr(), &Expr::apply(Op::Column, [Expr::id("C"), Expr::real("1")]));
}

#[test]
fn home_on_a_definition_name() {
    // Recorded from Mathcad (home-start.txt): at the start of the name nothing but name characters goes in.
    let e = keys("k:<home>7");
    assert_eq!(e.expr().to_string(), "k := □");
}

#[test]
fn typed_square_and_cube_are_powers() {
    assert_eq!(show("5²"), "5^2");
    assert_eq!(show("5³"), "5^3");
    assert_eq!(show("5²+1"), "5^2 + 1");
    assert_eq!(show("x²*y"), "x^2*y");
    assert_eq!(show("(a+b)²"), "(a + b)^2");
    assert_eq!(show("-5²"), "-5^2");
    assert_eq!(show("2*x³+1"), "2*x^3 + 1");
    assert_eq!(show("x²²"), "(x^2)^2");
    // Backspace works as after `^2` and Right.
    assert_eq!(show("x²<bs>"), show("x^2<right><bs>"));
    assert_eq!(show("x²<bs><bs>"), show("x^2<right><bs><bs>"));
}

#[test]
fn typed_power_signs_match_the_caret() {
    for tail in ["", "+1", "<left>", "<home>"] {
        assert_eq!(show(&format!("5²{tail}")), show(&format!("5^2<right>{tail}")), "{tail}");
    }
}

#[test]
fn typed_power_signs_in_odd_places() {
    // Nothing in front: the exponent waits for its base.
    assert_eq!(show("²"), "□^2");
    assert_eq!(show("²5"), "5^2");
    assert_eq!(show("3+²x"), "3 + x^2");
    // Inside a number or name only the part before the cursor is the base.
    // An implied product is printed without a sign, so numbers are compared as trees.
    let square = Expr::apply(Op::Pow, [Expr::real('1'), Expr::real('2')]);
    let product = Expr::apply(Op::Scale, [square, Expr::real('2')]);
    assert_eq!(keys("12<left>²").expr(), &product);
    assert_eq!(show("xy<left>²"), "x^2y");
    assert_eq!(show("xy<left>²+1"), "x^2 + 1y");
    assert_eq!(show("a+xy<left>³"), "a + x^3y");
    // On an operator nothing happens.
    assert_eq!(show("1+2<left><left>²"), "1 + 2");
    // Over a selection.
    assert_eq!(show("a+b  ²"), "(a + b)^2");
    assert_eq!(show("a+b ²"), "a + b^2");
    // Behind a result.
    assert_eq!(show("5=²"), show("5="));
}

#[test]
fn typed_power_signs_undo_in_one_step() {
    for (before, sign) in [("5", "²"), ("", "²"), ("xy<left>", "³"), ("(a+b)", "²")] {
        let mut ed = keys(&format!("{before}{sign}"));
        ed.run(&Command::Undo);
        let was = keys(before);
        assert_eq!((ed.expr(), ed.cursor()), (was.expr(), was.cursor()), "{before}");
    }
}

#[test]
fn punctuation_in_names() {
    // Recorded: these are letters in Mathcad.
    for name in ["a;b", "a#b", "a&b", "a$b", "a~b", "a@b", "a€b", "a§b", ";"] {
        assert_eq!(show(name), name);
        assert!(matches!(keys(name).expr(), Expr::Id { .. }), "{name}");
    }
    assert!(matches!(keys("2;").expr(), Expr::Apply { op: Op::Scale, .. }));
}

#[test]
fn a_sign_goes_into_the_numerator() {
    // Recorded from Mathcad (minus-fraction*.txt): `-x/2` is (−x)/2, not −(x/2).
    let numerator = |script: &str| match keys(script).expr() {
        Expr::Apply { op: Op::Div, args } => args[0].to_string(),
        e => panic!("{script}: no fraction but {e:?}"),
    };
    assert_eq!(numerator("-1/2"), "-1");
    assert_eq!(numerator("-x!/2"), "-x!");
    assert_eq!(numerator("-(a+b)/2"), "-(a + b)");
    // Only the operand beside it, also in the middle of a line.
    let e = keys("a+-b/2").expr().clone();
    let Expr::Apply { op: Op::Plus, args } = &e else { panic!("{e:?}") };
    assert!(matches!(&args[1], Expr::Apply { op: Op::Div, .. }));
    // A selected x keeps the sign outside.
    assert!(matches!(keys("-x /2").expr(), Expr::Apply { op: Op::Neg, .. }));
}

#[test]
fn a_minus_typed_in_front_is_for_all_of_a_power_or_call() {
    for script in ["x^2<home>-", "x!<home>-", "f(x)<home>-", "1/2<home>-", "f(x)/2<home>-"] {
        let ed = keys(script);
        assert!(matches!(ed.expr(), Expr::Apply { op: Op::Neg, .. }), "{script}: {:?}", ed.expr());
    }
    assert_eq!(keys("a*b<home>-").expr().to_string(), "-a*b");
}

#[test]
fn the_step_of_a_range_may_be_a_sum_or_have_a_sign() {
    for (script, first, second) in
        [("x:-2,-1.9..2", "-2", "-1.9"), ("x:0,0+1..5", "0", "0 + 1"), ("x:1,2..5", "1", "2")]
    {
        let ed = keys(script);
        let Expr::Define { rhs: value, .. } = ed.expr() else {
            panic!("{script}: {:?}", ed.expr())
        };
        let Expr::Apply { op: Op::Range, args } = &**value else { panic!("{script}: {value:?}") };
        let start = format!("{:?}", args[0]);
        let of = |t: &str| format!("{:?}", keys(t).expr());
        assert!(start.contains(&of(first)) && start.contains(&of(second)), "{script}: {start}");
        assert_eq!(args.len(), 2);
    }
}

#[test]
fn two_dots_make_a_range_where_there_can_be_one() {
    // Recorded from Mathcad (range-typing*.txt).
    for (script, want) in [
        ("n:a..5", "n := a..5"),
        ("n:a2..5", "n := a2..5"),
        ("n:(a)..5", "n := (a)..5"),
        ("i:sin(1)..5", "i := sin(1)..5"),
        ("i:0..n-1", "i := 0..n - 1"),
        ("a.b", "a.b"),
        (".a", ".a"),
        ("n:a.5", "n := a.5"),
        // The dot is dropped among arguments and in the end of a range.
        ("f(1..5)", "f(1.5)"),
        ("i:0..5..7", "i := 0..5.7"),
    ] {
        assert_eq!(show(script), want, "{script}");
    }
}

#[test]
fn a_comma_begins_the_second_value_of_a_range() {
    let same = |a: &str, b: &str| assert_eq!(keys(a).expr(), keys(b).expr(), "{a}");
    let parts = |script: &str| match keys(script).expr() {
        Expr::Define { rhs, .. } => match &**rhs {
            Expr::Apply { op: Op::Range, args } => (args[0].clone(), args[1].to_string()),
            e => panic!("{script}: {e:?}"),
        },
        e => panic!("{script}: {e:?}"),
    };
    let list = |a: Expr, b: &str| Expr::Sequence(vec![a, Expr::real(b)]);
    assert_eq!(parts("i:0,1..5"), (list(Expr::real("0"), "1"), "5".into()));
    // In a denominator the range stays there.
    let Expr::Define { rhs, .. } = keys("i:1/2,1..2").expr().clone() else { panic!() };
    let Expr::Apply { op: Op::Div, args } = *rhs else { panic!() };
    let inner = Expr::apply(Op::Range, [list(Expr::real("2"), "1"), Expr::real("2")]);
    assert_eq!(args[1], inner);
    // A second comma, and one in brackets or in the end, does nothing.
    same("i:0,1,2..5", "i:0,12..5");
    same("i:2,3..4,5", "i:2,3..45");
    same("i:(2,3", "i:(23");
    // With nothing before the comma the first value is typed first.
    assert_eq!(parts("i:,3").0, Expr::Sequence(vec![Expr::real("3"), Expr::Placeholder]));
}

#[test]
fn backspace_takes_a_range_with_two_values_as_a_whole() {
    // Recorded from Mathcad (range-typing8.txt).
    assert_eq!(keys("i:0,1..5<bs><bs>").expr(), keys("i:0,1..").expr());
    assert_eq!(show("i:0,1..5<bs><bs><bs>"), "i := □");
    assert_eq!(show("i:0,1..5<bs><bs><bs><bs>"), "i");
    assert_eq!(keys("i:0,1..5<left><left><bs>").expr(), keys("i:0,1..5").expr());
}

#[test]
fn between_a_matrix_and_its_row_number_is_a_stop_like_on_an_operator() {
    // Recorded from Mathcad (matrix-row*.txt).
    let row = |a: Expr, k: &str| Expr::apply(Op::Row, [a, Expr::real(k)]);
    assert_eq!(keys("A<CS-r>1").expr(), &row(Expr::id("A"), "1"));
    assert_eq!(keys("A<CS-r>1<left><left>2").expr(), &row(Expr::id("A"), "1"));
    assert_eq!(keys("A<CS-r>1<left><left><left>2").expr(), &row(Expr::id("A2"), "1"));
    assert_eq!(show("A<CS-c>1<left><left><bs>"), "A1");
    assert_eq!(show("A<CS-c>1<left><left>+3"), "A + 1");
}

#[test]
fn an_index_after_a_transpose_row_or_power_brackets_it() {
    let base = |script: &str| match keys(script).expr() {
        Expr::Call { func, .. } => match &**func {
            Expr::Apply { op: Op::Index, args } => args[0].clone(),
            e => panic!("{script}: {e:?}"),
        },
        e => panic!("{script}: {e:?}"),
    };
    assert!(matches!(base("A<CS-t>[0"), Expr::Parens(_)));
    assert!(matches!(base("a^2<right>[1"), Expr::Parens(_)));
    assert!(matches!(base("f(x)[1"), Expr::Call { .. }));
    let Expr::Apply { op: Op::Column, args } = keys("A<CS-r>1<right><CS-c>0").expr().clone() else {
        panic!()
    };
    assert!(matches!(args[0], Expr::Parens(_)));
}

// Recorded from Mathcad (recordings, set 18).
#[test]
fn editing_as_recorded_in_set_18() {
    for (script, left) in [
        // A letter in front of a number makes a name of it.
        ("2<left>y", "y2"),
        ("12<home>y", "y12"),
        ("1.5<home>y", "y1.5"),
        ("4i<home>x", "x4i"),
        ("2<left>yz", "yz2"),
        ("2<home>y+1", "y + 12"),
        ("12<left>y", "12"),
        ("y12<home><del>", "12"),
        ("12<home>y<bs>", "12"),
        ("a2<left>(3", "a(32)"),
        ("ab<left>(3", "a(3b)"),
        // `)` stays inside a denominator, an exponent, a root.
        ("(a/b)/c", "(a/((b)/c))"),
        ("1/a!)", "1/(a!)"),
        ("1/)5", "1/(5)"),
        ("2)", "(2)"),
        ("a+b)", "a + (b)"),
        ("a+b<left><left>)", "(a + b)"),
        ("f(a/b,c)", "f(a/(bc))"),
        // On a closing bracket it does nothing, and the cursor stays.
        ("(5<right>)7", "(5)"),
        ("1/(5<right>)<right>7", "1/((5)7)"),
        ("(1/(0<right>)<right>)+1", "(1/(((0)) + 1))"),
        // So does a comma among arguments.
        ("round(i/3,2)", "round(i/(32))"),
        ("round(i/3<right>,2)", "round(i/3, 2)"),
        // On `:=`.
        ("a:2<home><right><right>5", "a := 2"),
        ("a:2<home><right><right>x", "a := 2"),
        ("a:2<home><right><right>+", "a + 2"),
        ("a:1+2<home><right><right>*", "a*(1 + 2)"),
        ("a:1-2<home><right><right>-", "a - 1 - 2"),
        ("a:1+2<home><right><right>/", "a/(1 + 2)"),
        ("a:2<home><right><right><del>", "a2"),
        ("a:2<home><right><right><bs>", "a2"),
        ("a:2<home><right><right>=", "a := 2 ="),
    ] {
        assert_eq!(show(script), left, "{script}");
    }
}

#[test]
fn the_conjugate_goes_over_a_selection_or_beside_the_cursor() {
    for (script, left) in [
        ("<CS-9>3+4i", "conj(3 + 4i)"),
        ("<CS-9>3+4i<right>*2", "conj(3 + 4i)*2"),
        ("z<CS-9>", "zconj(□)"),
        ("z<home><CS-9>", "conj(□)z"),
        ("z+1  <CS-9>", "conj(z + 1)"),
        ("<CS-9>z<right>^2", "conj(z)^2"),
        ("<CS-9><CS-9>z", "conj(conj(z))"),
        ("<CS-9>z<home><del>", "z"),
        ("a:2<home><right><right><CS-9>", "a := 2"),
    ] {
        assert_eq!(show(script), left, "{script}");
    }
}

/// What the ribbon's menus do, as recorded in Mathcad (recordings, set 20).
#[test]
fn menus_insert_as_in_mathcad() {
    use hypatia_edit::Cells;
    let then = |before: &str, cmds: &[Command], after: &str| {
        let mut ed = keys(before);
        for c in cmds {
            ed.run(c);
        }
        type_into(&mut ed, after);
        ed.expr().clone()
    };
    let one = |before: &str, c: Command, after: &str| then(before, &[c], after);
    let pnorm = Command::Function("pnorm", 3);
    // The places are there, the cursor is in the first.
    let same = |a: Expr, b: &str| assert_eq!(a, *keys(b).expr(), "{b}");
    same(one("", pnorm.clone(), "7<right><right>8<right><right>9"), "pnorm(7,8,9)");
    same(one("2+", pnorm.clone(), "7<right><right>8<right><right>9"), "2+pnorm(7,8,9)");
    let Expr::Apply { op: Op::Plus, args } = one("2+a", pnorm.clone(), "7") else { panic!() };
    let Expr::Apply { op: Op::Scale, args } = &args[1] else { panic!("{args:?}") };
    let Expr::Call { args, .. } = &args[1] else { panic!("{args:?}") };
    assert_eq!(*args, [Expr::real("7"), Expr::Placeholder, Expr::Placeholder]);
    // Not over a selection.
    same(one("2+a<sleft>", pnorm, "7"), "2+7");

    let solve = Command::Keyword("solve");
    same(one("x+1", solve.clone(), ",x"), "x+1<C-.>solve,x");
    same(one("x+1<C-.>", solve.clone(), ",x"), "x+1<C-.>solve,x");
    same(one("", solve.clone(), "7"), "7<C-.>solve");
    same(one("x+1<C-.>expand", Command::Keyword("float"), "7"), "x+1<C-.>expand<nl>float,7");
    same(one("x", Command::Keyword("assume"), "7"), "x<C-.>assume,7");
    let e = one("x", Command::Keyword("substitute"), "7").to_string();
    assert!(e.contains("substitute") && e.contains('7'), "{e}");
    same(one("x+1<C-.>solve<home>", solve.clone(), ",y"), "x+1<C-.>solve,y<nl>solve");
    same(one("x+1=", solve.clone(), ""), "x+1=");
    same(one("f:x+1", solve, ""), "f:x+1<C-.>solve");

    let matrix = |e: Expr| {
        let Expr::Matrix { rows, cols, items } = e else { panic!("{e:?}") };
        (rows, cols, items.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "))
    };
    let hole = Expr::Placeholder.to_string();
    let (r, c, m) = matrix(one("", Command::MatrixOf(2, 3), "1<tab>2"));
    assert_eq!((r, c, m), (2, 3, format!("1 {hole} 2 {hole} {hole} {hole}")));
    let m = then("x+1", &[Command::SelectAll, Command::MatrixOf(2, 3)], "1").to_string();
    assert!(m.contains("x + 1") && m.ends_with('1'), "{m}");

    // [1 2; 3 4], the cursor after the 4 unless keys move it; the entries run down the columns.
    let cells = |keys: &str, c: &[Cells]| {
        let mut all = vec![Command::MatrixOf(2, 2)];
        for k in ["1", "2", "3", "4"] {
            all.push(Command::Char(k.chars().next().unwrap()));
            all.push(Command::Tab);
        }
        all.pop();
        all.extend(keys.chars().map(|_| Command::Left));
        all.extend(c.iter().map(|c| Command::Cells(*c)));
        matrix(then("", &all, "7"))
    };
    let is = |a: (usize, usize, String), rows, cols, m: &str| {
        assert_eq!(a, (rows, cols, m.replace('_', &hole)));
    };
    is(cells("", &[Cells::RowAbove]), 3, 2, "1 _ 3 2 7 4");
    is(cells("", &[Cells::RowBelow]), 3, 2, "1 3 _ 2 4 7");
    is(cells("", &[Cells::ColumnLeft]), 2, 3, "1 3 _ 7 2 4");
    is(cells("", &[Cells::ColumnRight]), 2, 3, "1 3 2 4 _ 7");
    is(cells("", &[Cells::DeleteRow]), 1, 2, "1 72");
    is(cells("", &[Cells::DeleteColumn]), 2, 1, "1 73");
    is(cells("", &[Cells::Clear]), 2, 2, "1 3 2 7");
    is(cells("llll", &[Cells::RowAbove]), 3, 2, "_ 1 3 7 2 4");
    is(cells("llll", &[Cells::DeleteRow]), 1, 2, "3 74");
    is(cells("llll", &[Cells::DeleteColumn]), 2, 1, "71 3");
    is(cells("", &[Cells::DeleteRow, Cells::DeleteRow]), 1, 1, "7");
    is(cells("", &[Cells::DeleteRow, Cells::DeleteColumn, Cells::DeleteColumn]), 1, 1, "7");
    is(cells("ll", &[Cells::ColumnRight]), 2, 3, "1 3 _ 7 2 4");
}

/// Recorded from Mathcad Prime 11 on 2026-12-23 (number-in-front.txt): an operator behind the number
/// in front of a name takes the place of the product.
#[test]
fn an_operator_behind_a_number_typed_in_front() {
    let shown = |s: &str| keys(s).expr().to_string();
    assert_eq!(shown("x<home>5+"), "5 + x");
    assert_eq!(shown("x<home>5*"), "5*x");
    assert_eq!(shown("x<home>5+ u"), "5 + u");
    assert_eq!(keys("x<home>5+3").expr(), keys("5+3x").expr());
    assert_eq!(keys("x<home>5*3").expr(), keys("5*3x").expr());
    assert_eq!(shown("5x<left>+"), "5 + x");
    assert_eq!(shown("5x<left>*"), "5*x");
    // A factor without a dot belongs to the one before it, not to the whole product.
    let x3 = || Expr::apply(Op::Scale, [Expr::real("3"), Expr::id("x")]);
    for s in ["5*3x", "5*x<left>3", "x<home>5*3", "5x<left>*3"] {
        assert_eq!(*keys(s).expr(), Expr::apply(Op::Mult, [Expr::real("5"), x3()]), "{s}");
    }
    assert_eq!(shown("a*3x<left>+"), "a*3 + x");
    let sum = Expr::apply(Op::Plus, [keys("5*3x").expr().clone(), Expr::real("1")]);
    assert_eq!(*keys("5*3x+1").expr(), sum);
    assert_eq!(keys("5*3x*2").expr().to_string(), keys("5*3x").expr().to_string() + "*2");
    assert_eq!(keys("a/x<left>5+").expr(), keys("a/5+x").expr());
}

/// `1e9` comes from a name without its first letter, or from a file. What is left after deleting in it
/// can always be saved and opened again.
#[test]
fn a_number_with_an_exponent_never_becomes_one_no_file_can_hold() {
    let start = "x1e9<home><del>";
    for (more, want) in [
        ("", "1e9"),
        ("<del>", "e9"),
        ("<end><bs>", "1"),
        ("<right><del>", "19"),
        ("<right><right><del>", "1"),
        ("<end>.", "1e9"),
        ("<right><right>.", "1e9"),
        ("<right>.", "1.e9"),
        ("<end>5", "1e95"),
        ("<right>+", "1 + e9"),
        ("<right><right>+", "1 + 9"),
        ("<end>+2", "1e9 + 2"),
        ("<end><bs>+2", "1 + 2"),
    ] {
        let ed = keys(&format!("{start}{more}"));
        assert_eq!(ed.expr().to_string(), want, "{more}");
        let mut e = ed.expr().clone();
        assert!(!e.tidy(), "{more}: {e:?}");
    }
    assert!(matches!(keys("x1e9<home><del><del>").expr(), Expr::Id { .. }));
}
