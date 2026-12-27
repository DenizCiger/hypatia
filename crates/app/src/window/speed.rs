//! How long things take, in milliseconds: `~/.local/bin/heavy cargo test --release -p hypatia speed --
//! --ignored --nocapture --test-threads=1` (with `SHEETS=folder` it only writes the sheets). The numbers are in recordings, set 38.
use super::*;
use hypatia_model::{
    Content, Expr, Frame as Place, Math, MathResult, Op, Plot, Region, Text as Words, Worksheet,
};
use std::time::{Duration, Instant};

const NONE: keyboard::Modifiers = keyboard::Modifiers::empty();

fn op(o: Op, a: Expr, b: Expr) -> Expr {
    Expr::apply(o, [a, b])
}
fn n(v: impl ToString) -> Expr {
    Expr::real(v.to_string())
}
fn id(s: impl Into<String>) -> Expr {
    Expr::id(s)
}
fn call(f: impl Into<String>, a: Expr) -> Expr {
    Expr::call(Expr::id(f), [a])
}
fn define(a: Expr, b: Expr) -> Expr {
    Expr::define(a, b)
}
fn math(e: Expr) -> Content {
    Content::Math(Math { expr: e, result: MathResult::default(), format: None, kept: None })
}
fn integral(a: Expr, b: Expr, body: Expr, var: &str) -> Expr {
    Expr::apply(Op::Integral, [a, b, body, id(var)])
}

/// One region below the other, `rows` grid cells apart.
fn sheet(all: Vec<(f64, Content)>) -> Worksheet {
    let mut ws = Worksheet::default();
    let grid = ws.settings.page.grid;
    let mut row = 2.0;
    for (i, (rows, content)) in all.into_iter().enumerate() {
        let frame = Place { left: grid, top: row * grid, ..Place::default() };
        ws.regions.push(Region { id: i as u32 + 1, frame, content });
        row += rows;
    }
    ws
}

/// `a := 2`, then definitions, functions, results and texts that all need `a`.
fn formulas(count: usize) -> Worksheet {
    let mut all = vec![(2.0, math(define(id("a"), n(2))))];
    for k in 1..count {
        let name = |s: &str, k: usize| format!("{s}{}", k - k % 5);
        let before = if k < 5 { id("a") } else { id(name("b", k - 5)) };
        all.push((
            3.0,
            match k % 5 {
                0 => {
                    math(define(id(name("b", k)), op(Op::Plus, id("a"), op(Op::Div, before, n(2)))))
                }
                1 => {
                    let square = op(Op::Pow, id("x"), n(2));
                    math(define(call(name("f", k), id("x")), op(Op::Mult, square, id("a"))))
                }
                2 => math(Expr::eval(call(name("f", k), op(Op::Plus, id("a"), n(k))))),
                3 => math(Expr::eval(Expr::apply(Op::Sqrt, [op(Op::Plus, before, n(k))]))),
                _ => Content::Text(Words {
                    paragraphs: vec![format!("Schritt {k}: Daraus folgt das Ergebnis.")],
                    ..Words::default()
                }),
            },
        ));
    }
    sheet(all)
}

fn plots(count: usize) -> Worksheet {
    let mut all = vec![(2.0, math(define(id("a"), n(2))))];
    let wave =
        op(Op::Plus, call("sin", op(Op::Mult, id("a"), id("x"))), op(Op::Div, id("x"), n(3)));
    all.push((2.0, math(define(call("f", id("x")), wave))));
    for k in 0..count {
        let mut p = Plot::of(id("x"), call("f", op(Op::Plus, id("x"), n(k))));
        p.traces.iter_mut().for_each(|t| t.points = 1000);
        all.push((14.0, Content::Plot(Box::new(p))));
    }
    sheet(all)
}

/// Double integrals, each taking its time.
fn integrals(count: usize) -> Worksheet {
    let mut all = vec![(2.0, math(define(id("a"), n(2))))];
    for k in 0..count {
        let e = call(
            "exp",
            Expr::apply(Op::Neg, [op(Op::Mult, id("a"), op(Op::Mult, id("x"), id("y")))]),
        );
        let root = Expr::apply(Op::Sqrt, [Expr::apply(Op::Abs, [op(Op::Minus, id("x"), id("y"))])]);
        let inner = integral(n(0), id("x"), op(Op::Mult, e, root), "y");
        all.push((4.0, math(Expr::eval(integral(n(0), n(k + 1), inner, "x")))));
    }
    sheet(all)
}

/// Two definitions for each `→`.
fn arrows(count: usize) -> Worksheet {
    let mut all = vec![(2.0, math(define(id("a"), n(2))))];
    for k in 0..count {
        let (p, f) = (format!("p{k}"), format!("g{k}"));
        let body = op(Op::Plus, op(Op::Pow, id("x"), n(2)), op(Op::Mult, id(&p), id("x")));
        all.push((3.0, math(define(id(&p), op(Op::Div, n(k + 1), op(Op::Plus, id("a"), n(5)))))));
        all.push((3.0, math(define(call(&f, id("x")), body))));
        let arrow = |expr| Expr::SymEval { expr: Box::new(expr), command: None, result: None };
        all.push((3.0, math(arrow(call(&f, op(Op::Plus, id("b"), n(k)))))));
    }
    sheet(all)
}

fn matrices(size: usize) -> Worksheet {
    let items = (0..size * size).map(|i| n((i * 7919) % 101)).collect();
    let m = Expr::Matrix { rows: size, cols: size, items };
    let mut all =
        vec![(2.0, math(define(id("a"), n(2)))), (size as f64 * 1.3, math(define(id("M"), m)))];
    for k in 0..20 {
        all.push((
            3.0,
            math(define(id(format!("N{k}")), op(Op::Mult, id("M"), op(Op::Mult, n(k), id("M"))))),
        ));
        all.push((3.0, math(Expr::eval(call("rank", id(format!("N{k}")))))));
    }
    sheet(all)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// The pictures of what is in view.
fn picture(a: &App) {
    let (top, low) = (a.to_page(Point::ORIGIN).1, a.to_page(Point::new(0.0, a.view.height)).1);
    for p in a.sheet.parts.iter().filter(|p| p.y < low && p.y + p.height > top) {
        a.raster(p, a.zoom * a.dpi);
    }
}

fn wait(a: &mut App) -> Duration {
    let start = Instant::now();
    while a.sheet.waiting() && start.elapsed().as_secs() < 300 {
        std::thread::sleep(Duration::from_millis(2));
        let _ = a.update(Msg::Calculated);
    }
    start.elapsed()
}

struct Times(Vec<f64>);

impl Times {
    fn show(mut self, what: &str) {
        self.0.sort_by(f64::total_cmp);
        let at = |q: f64| self.0[((self.0.len() - 1) as f64 * q) as usize];
        println!("  {what:<34} middle {:>8.2}  worst {:>8.2}", at(0.5), at(1.0));
    }
}

fn measure(name: &str, ws: &Worksheet) {
    let dir = std::env::temp_dir().join(format!("hypatia-speed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("speed.mcdx");
    std::fs::write(&file, hypatia_mcdx::Document::default().save(ws).unwrap()).unwrap();
    let engine = || Background::new(PATIENCE, || {});
    if let Some(to) = std::env::var_os("SHEETS") {
        // For lab/mathcad/speed. Written by the window: Mathcad ends without a word at a plot without
        // a size.
        let mut a = App::with_engine(Some(&file), dir.join("recovery.mcdx"), &engine).0;
        wait(&mut a);
        a.save_to(std::path::Path::new(&to).join(format!("{}.mcdx", name.replace(' ', "-"))));
        let _ = std::fs::remove_dir_all(dir);
        return;
    }
    println!("{name}: {} regions", ws.regions.len());
    let start = Instant::now();
    let mut a = App::with_engine(Some(&file), dir.join("recovery.mcdx"), &engine).0;
    let _ = a.update(Msg::Resized(Size::new(1600.0, 1000.0)));
    picture(&a);
    println!("  opening until it is seen {:.1}", ms(start.elapsed()));
    println!("  until all results are there {:.1}", ms(start.elapsed() + wait(&mut a)));
    let grid = crate::sheet::GRID;
    let keys = |a: &mut App, what: &str, keys: &str| {
        let mut t = Times(vec![]);
        for c in keys.chars() {
            let start = Instant::now();
            a.edit(vec![Command::Char(c)]);
            let _ = a.update(Msg::Dpi(0.0));
            picture(a);
            t.0.push(ms(start.elapsed()));
        }
        t.show(what);
    };
    // Far from everything, where nothing depends on it.
    a.crosshair = Some((20.0 * grid, 2.0 * grid));
    keys(&mut a, "a key in a new formula", "3+4*5-2=");
    a.finish();
    let _ = a.named(Named::Escape, NONE);
    // What everything depends on.
    a.edit_field_of(0);
    keys(&mut a, "a key in what all depends on", "1234");
    println!("  then all results after {:.1}", ms(wait(&mut a)));
    // In the largest formula: the matrix.
    let size = |e: &Expr| format!("{e:?}").len();
    let formulas = 0..a.sheet.worksheet.regions.len();
    let largest = formulas.filter(|i| a.sheet.expr(*i).is_some());
    let largest = largest.max_by_key(|i| a.sheet.expr(*i).map(size)).unwrap();
    a.edit_field_of(largest);
    keys(&mut a, "a key in the largest formula", "+123");
    wait(&mut a);
    let mut t = Times(vec![]);
    for _ in 0..4 {
        let start = Instant::now();
        a.undo();
        let _ = a.update(Msg::Dpi(0.0));
        picture(&a);
        t.0.push(ms(start.elapsed()));
    }
    t.show("Strg+Z");
    wait(&mut a);
    a.finish();
    let mut t = Times(vec![]);
    for _ in 0..40 {
        let start = Instant::now();
        let _ = a.update(Msg::Wheel(
            ScrollDelta::Lines { x: 0.0, y: -3.0 },
            Some(Point::new(500.0, 400.0)),
        ));
        picture(&a);
        t.0.push(ms(start.elapsed()));
    }
    t.show("scrolling by one step");
    let start = Instant::now();
    a.sheet.rebuild();
    println!("  all once more {:.1}", ms(start.elapsed() + wait(&mut a)));
    a.changed = true;
    a.generation.set(a.generation.get() + 1);
    let start = Instant::now();
    a.copy_for_recovery();
    println!("  the recovery copy {:.1}", ms(start.elapsed()));
    a.copied(true);
    let start = Instant::now();
    a.save();
    println!("  saving {:.1}", ms(start.elapsed()));
    let _ = std::fs::remove_dir_all(dir);
}

impl App {
    /// The cursor goes to the end of this formula.
    fn edit_field_of(&mut self, region: usize) {
        let e = self.sheet.expr(region).unwrap().clone();
        self.finish();
        self.focus(Focus::Field {
            region,
            field: Field::Own,
            cursor: hypatia_edit::stops(&e).pop().unwrap(),
        });
    }
}

#[test]
#[ignore = "measures"]
fn speed() {
    let all: [(&str, &dyn Fn() -> Worksheet); 7] = [
        ("small sheet", &|| formulas(12)),
        ("large sheet", &|| formulas(500)),
        ("very large sheet", &|| formulas(2000)),
        ("plots", &|| plots(10)),
        ("slow integrals", &|| integrals(5)),
        ("matrices", &|| matrices(40)),
        ("with FriCAS", &|| arrows(60)),
    ];
    // Only those with this in their name.
    let only = std::env::var("ONLY").unwrap_or_default();
    all.iter().filter(|(name, _)| name.contains(&only)).for_each(|(name, ws)| measure(name, &ws()));
}

/// The window as it is used, with this sheet in a file.
fn window(name: &str, ws: &Worksheet) -> (App, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("hypatia-slow-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sheet.mcdx");
    std::fs::write(&file, hypatia_mcdx::Document::default().save(ws).unwrap()).unwrap();
    let engine = || Background::new(PATIENCE, || {});
    (App::with_engine(Some(&file), dir.join("recovery.mcdx"), &engine).0, dir)
}

#[test]
fn typing_and_saving_go_on_beside_slow_integrals() {
    let (mut a, dir) = window("integrals", &integrals(2));
    let results = |file: &[u8]| {
        let all = hypatia_mcdx::Document::from_bytes(file.to_vec()).unwrap().worksheet.regions;
        let there = all.iter().map(|r| match &r.content {
            Content::Math(m) => (m.result.status.clone().unwrap(), m.result.value.is_some()),
            _ => panic!(),
        });
        there.collect::<Vec<_>>()
    };
    let last = a.sheet.worksheet.regions.len() - 1;
    // Opened, and the integral is not there yet: it is grey and a clock is beside it.
    assert!(a.sheet.waiting());
    let waits = |a: &App, i: usize| a.sheet.part_of(i).unwrap().waiting;
    assert!(waits(&a, last) && a.sheet.parts.iter().any(|p| p.clock.is_some()));
    let grid = crate::sheet::GRID;
    a.crosshair = Some((20.0 * grid, 2.0 * grid));
    for c in "3+4=".chars() {
        a.edit(vec![Command::Char(c)]);
        assert!(a.sheet.waiting(), "a key waited for the integral");
    }
    let new = a.editing.as_ref().unwrap().region;
    assert!(!waits(&a, new), "3+4 waits");
    assert!(a.sheet.part_of(new).unwrap().error.is_none());
    a.finish();
    // Saved without them, and once more when they are there.
    a.save();
    assert!(a.sheet.waiting() && a.status.contains("Ergebnisse folgen"), "{}", a.status);
    let early = std::fs::read(dir.join("sheet.mcdx")).unwrap();
    wait(&mut a);
    assert!(!waits(&a, last));
    let late = std::fs::read(dir.join("sheet.mcdx")).unwrap();
    let of = |s: &str, there| (s.to_owned(), there);
    let (open, there) = (of("Pending", false), of("Synchronized", true));
    assert_eq!(results(&early), [there.clone(), open.clone(), open, there.clone()]);
    assert_eq!(results(&late), vec![there; 4]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_slow_plot_comes_later_and_typing_goes_on() {
    // Its curve is an integral at each point.
    let mut ws = plots(1);
    let root = Expr::apply(Op::Sqrt, [Expr::apply(Op::Abs, [op(Op::Minus, id("x"), id("y"))])]);
    let slow = integral(n(0), n(1), root, "y");
    ws.regions[1].content = math(define(call("f", id("x")), slow));
    if let Content::Plot(p) = &mut ws.regions[2].content {
        p.traces.iter_mut().for_each(|t| t.points = 100);
    }
    let (mut a, dir) = window("plot", &ws);
    let curve = |a: &App| {
        a.sheet.worksheet.regions.iter().any(
            |r| matches!(&r.content, Content::Plot(p) if p.traces.iter().any(|t| t.data.is_some())),
        )
    };
    assert!(a.sheet.waiting() && !curve(&a));
    let grid = crate::sheet::GRID;
    a.crosshair = Some((20.0 * grid, 2.0 * grid));
    a.edit("1+1=".chars().map(Command::Char).collect());
    assert!(a.sheet.waiting(), "a key waited for the plot");
    a.save();
    let keep = |name: &str| {
        // For the lab.
        if let Some(to) = std::env::var_os("SHEETS") {
            std::fs::copy(dir.join("sheet.mcdx"), std::path::Path::new(&to).join(name)).unwrap();
        }
    };
    keep("plot-early.mcdx");
    wait(&mut a);
    keep("plot-late.mcdx");
    assert!(curve(&a));
    let _ = std::fs::remove_dir_all(dir);
}

/// What the program needs now, in MB.
fn memory() -> f64 {
    let all = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    all.split(' ').nth(1).and_then(|n| n.parse::<f64>().ok()).unwrap_or_default() * 4096.0 / 1e6
}

/// A long session: again and again a formula is typed, changed, taken back and made again.
#[test]
#[ignore = "measures"]
fn memory_over_a_long_session() {
    let only = std::env::var("ONLY").unwrap_or_default();
    for (name, ws, rounds) in [
        ("small sheet", formulas(12), 1600),
        ("very large sheet", formulas(2000), 160),
        ("plots", plots(10), 400),
    ] {
        if !name.contains(&only) {
            continue;
        }
        let dir = std::env::temp_dir().join(format!("hypatia-memory-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sheet.mcdx");
        std::fs::write(&file, hypatia_mcdx::Document::default().save(&ws).unwrap()).unwrap();
        let empty = memory();
        let mut a = App::with_engine(Some(&file), dir.join("recovery.mcdx"), &|| {
            Background::new(PATIENCE, || {})
        })
        .0;
        wait(&mut a);
        picture(&a);
        println!("{name}: opened {:.0} MB", memory() - empty);
        let grid = crate::sheet::GRID;
        for n in 1..=rounds {
            a.finish();
            a.crosshair = Some((20.0 * grid, 2.0 * grid));
            let formula = format!("{n}*x{n}+1/{n}=");
            a.edit(formula.chars().map(Command::Char).collect());
            a.finish();
            let _ = a.named(Named::Escape, NONE);
            // Also what the others depend on.
            a.edit_field_of(0);
            a.edit(vec![Command::Char(char::from(b'0' + (n % 10) as u8))]);
            let _ = a.update(Msg::Tick);
            picture(&a);
            if n % 8 == 0 {
                (0..6).for_each(|_| a.undo());
                (0..2).for_each(|_| a.redo());
            }
            wait(&mut a);
            if n % (rounds / 4) == 0 {
                println!(
                    "  after {n} rounds, {} steps: {:.0} MB",
                    a.history.len(),
                    memory() - empty
                );
            }
        }
        a.copied(true);
        let _ = std::fs::remove_dir_all(dir);
    }
}
