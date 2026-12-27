//! Damaged and strange input: no crash, no hang, and what could be opened can be saved and opened again.
//!
//! The tests run some rounds of it. For more: `~/.local/bin/heavy cargo test --release -p hypatia strange
//! -- --nocapture --test-threads=1` with `ROUNDS=20000`, `SEED=5` and `SHEETS=folder` with worksheets to
//! damage. What is being tried is written to `/tmp/hypatia-strange-*/` first, so it is there after a crash.
use super::*;
use crate::sheet::GRID;
use hypatia_model::{Content, Expr, Op, Region};
use std::io::{Cursor as Bytes, Read, Write};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

/// Random numbers that are the same every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// From 0 to below `n`.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

/// An engine that is quick and knows nothing: it gives back what it is asked.
struct Echo;

impl hypatia_eval::Symbolic for Echo {
    fn symbolic(&mut self, e: &Expr, _: Option<&Expr>) -> Result<Expr, String> {
        // FriCAS makes formulas shorter: without that, solving a matrix makes them longer and longer.
        fn parts(e: &Expr) -> usize {
            1 + e.parts().map(parts).sum::<usize>()
        }
        if parts(e) > 2000 { Err("zu lang".into()) } else { Ok(e.clone()) }
    }
}

fn quick() -> Background {
    // `FRICAS=1`: with the real one.
    if std::env::var_os("FRICAS").is_some() {
        return Background::new(Duration::from_millis(20), || {});
    }
    Background::with(Box::new(|_| Box::new(Echo)), Some(Duration::from_millis(20)), || {})
}

/// How long a step may take. Without optimization, beside all other tests, everything is slow.
const STEP: Duration = Duration::from_secs(if cfg!(debug_assertions) { 30 } else { 2 });

/// The stack a program's first thread has; without optimization everything needs more of it.
const STACK: usize = if cfg!(debug_assertions) { 64 << 20 } else { 8 << 20 };

/// Every panic, also in other threads, and also one that is caught.
static PANICS: Mutex<Vec<String>> = Mutex::new(vec![]);

fn note_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |p| {
            // Those of other tests, which run beside these, have a name.
            let name = std::thread::current().name().map(str::to_owned);
            if name.is_none_or(|n| n.contains("strange")) {
                PANICS.lock().unwrap().push(p.to_string());
            }
            // With many rounds only those of the tests themselves.
            let own = std::thread::current().name().is_some_and(|n| n.contains("strange"));
            if own || std::env::var_os("ROUNDS").is_none() {
                usual(p);
            }
        }));
    });
}

/// `f` with the stack of a program's first thread. What it took too long for, or its panic.
fn tried(limit: Duration, f: impl FnOnce() + Send + 'static) -> Result<(), String> {
    PANICS.lock().unwrap().clear();
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = std::thread::Builder::new().stack_size(STACK).spawn(move || {
        f();
        let _ = tx.send(());
    });
    let thread = thread.unwrap();
    match rx.recv_timeout(limit) {
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            return Err(format!("takes over {limit:?}"));
        }
        _ => drop(thread.join()),
    }
    let panics = PANICS.lock().unwrap();
    if panics.is_empty() { Ok(()) } else { Err(panics.join("\n")) }
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual)
}

fn folder(name: &str) -> PathBuf {
    // Windows allows less in a name.
    let sign = |c: char| match c {
        c if c.is_alphanumeric() => c.to_string(),
        c => format!("-{:x}", u32::from(c)),
    };
    let name: String = name.chars().map(sign).collect();
    let d = std::env::temp_dir().join(format!("hypatia-strange-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn renderer() -> Renderer {
    use iced::advanced::renderer::Headless;
    let new =
        <Renderer as Headless>::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"));
    iced::futures::executor::block_on(new).expect("a renderer without a window")
}

fn draw(a: &App, r: &Renderer) {
    let all = Rectangle::with_size(Size::new(a.view.width, a.view.height));
    let at = mouse::Cursor::Available(a.pointer);
    let _ = canvas::Program::draw(a, &Mouse::default(), r, &colours(), all, at);
    let _ = a.view();
}

fn wait(a: &mut App, limit: Duration) {
    let start = Instant::now();
    while a.sheet.waiting() && start.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(1));
        let _ = a.update(Msg::Calculated);
    }
}

/// Opens `file` as the window does, looks at it, changes and saves it, and opens it again.
fn use_file(file: &std::path::Path) {
    let dir = file.parent().unwrap();
    let mut a = App::with_engine(Some(&file.to_path_buf()), dir.join("recovery.mcdx"), &quick).0;
    if a.message.is_some() {
        return;
    }
    let r = renderer();
    let _ = a.update(Msg::Resized(Size::new(1300.0, 1000.0)));
    draw(&a, &r);
    wait(&mut a, Duration::from_millis(500));
    for n in [Named::PageDown, Named::End, Named::Home] {
        let mods = if n == Named::PageDown {
            keyboard::Modifiers::empty()
        } else {
            keyboard::Modifiers::CTRL
        };
        a.named(n, mods);
        a.clamp();
        draw(&a, &r);
    }
    let count = a.sheet.worksheet.regions.len();
    // Into each region and out again.
    for i in 0..count.min(12) {
        let Some((x, y, w, h)) = a.sheet.part_of(i).map(|p| p.bounds()) else { continue };
        let y = a.sheet.paper().show(y + h / 2.0) - a.scroll.1;
        let p = Point::new(a.page_left() + (x + w / 2.0) * a.zoom, y * a.zoom);
        for m in [
            Msg::Press(p, keyboard::Modifiers::empty()),
            Msg::Release(p, keyboard::Modifiers::empty()),
        ] {
            let _ = a.update(m);
        }
        for n in [Named::ArrowRight, Named::ArrowUp, Named::Tab, Named::Escape] {
            a.named(n, keyboard::Modifiers::empty());
        }
        draw(&a, &r);
    }
    a.finish();
    let before = a.sheet.worksheet.regions.len();
    let bytes = a.sheet.to_bytes().expect("cannot be saved");
    std::fs::write(dir.join("again.mcdx"), &bytes).unwrap();
    let again = Sheet::from_bytes_with(bytes, quick());
    let again = again.unwrap_or_else(|e| panic!("saved, but cannot be opened: {e}"));
    assert_eq!(again.worksheet.regions.len(), before, "regions are lost");
    let kinds = |s: &Sheet| s.worksheet.regions.iter().map(|r| kind(r)).collect::<Vec<_>>();
    assert_eq!(kinds(&again), kinds(&a.sheet));
}

fn kind(r: &Region) -> &'static str {
    match &r.content {
        Content::Math(_) => "math",
        Content::Text(_) => "text",
        Content::Picture(_) => "picture",
        Content::Plot(_) => "plot",
        Content::Auto(_) => "auto",
        Content::Raw(_) => "raw",
        Content::Damaged(_) => "damaged",
    }
}

type Parts = Vec<(String, Vec<u8>)>;

fn unpack(bytes: &[u8]) -> Parts {
    let mut z = zip::ZipArchive::new(Bytes::new(bytes)).unwrap();
    (0..z.len())
        .filter_map(|i| {
            let mut f = z.by_index(i).ok()?;
            let mut b = vec![];
            // As much as there is: it may be damaged already.
            let _ = f.read_to_end(&mut b);
            Some((f.name().ok()?.into_owned(), b))
        })
        .collect()
}

fn pack(parts: &Parts) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Bytes::new(vec![]));
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in parts {
        // Two of the same name are not written.
        if z.start_file(name.as_str(), options).is_ok() {
            z.write_all(bytes).unwrap();
        }
    }
    z.finish().unwrap().into_inner()
}

/// Values that are hard to deal with.
const VALUES: [&str; 40] = [
    "",
    " ",
    "0",
    "-0",
    "-1",
    "1",
    "2",
    "1e308",
    "-1e308",
    "1e-320",
    "NaN",
    "inf",
    "-inf",
    "1e999",
    "4294967295",
    "4294967296",
    "18446744073709551615",
    "-9223372036854775808",
    "99999999999999999999999999",
    "1e9",
    "1e15",
    "0x10",
    "1,5",
    "1.5.5",
    "٣",
    "true",
    "false",
    "x",
    "&#xFFFD;",
    "&#0;",
    "&amp;",
    "&lt;",
    "ä€😀",
    "e\u{301}",
    "\u{200f}abc",
    "../../x",
    "/",
    "100000",
    "65536",
    "0.1",
];

/// One change in the text of an XML part.
fn damage_xml(d: &mut Dice, xml: &str) -> String {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return xml.to_owned() };
    let all: Vec<_> = doc.descendants().filter(|n| n.is_element()).collect();
    let n = *d.one(&all);
    let other = *d.one(&all);
    let (r, o) = (n.range(), other.range());
    let with = |new: &str| format!("{}{new}{}", &xml[..r.start], &xml[r.end..]);
    let old = &xml[r.clone()];
    let attribute = |d: &mut Dice| {
        let a: Vec<_> = n.attributes().collect();
        (!a.is_empty()).then(|| d.one(&a).range_value())
    };
    let put = |at: std::ops::Range<usize>, new: &str| {
        format!("{}{new}{}", &xml[..at.start], &xml[at.end..])
    };
    match d.below(12) {
        0 => with(""),
        1 => with(&old.repeat(2 + d.below(3))),
        2 => with(&xml[o]),
        3 => {
            let times = [1, 2, 10, 300][d.below(4)];
            let name = old[1..].split([' ', '>', '/']).next().unwrap_or("a");
            let (open, close) = (format!("<{name}>"), format!("</{name}>"));
            with(&format!("{}{old}{}", open.repeat(times), close.repeat(times)))
        }
        4..=7 => match attribute(d) {
            Some(at) => put(at, d.one::<&str>(&VALUES)),
            None => with(""),
        },
        8 => match attribute(d) {
            // Without the attribute.
            Some(at) => {
                let start = xml[..at.start].rfind(' ').unwrap_or(at.start);
                put(start..at.end + 1, "")
            }
            None => with(""),
        },
        9 | 10 => {
            let texts: Vec<_> = doc.descendants().filter(|n| n.is_text()).collect();
            if texts.is_empty() {
                with("")
            } else {
                put(d.one(&texts).range(), d.one::<&str>(&VALUES))
            }
        }
        _ => {
            // Another name.
            let name = old[1..].split([' ', '>', '/']).next().unwrap_or("a").to_owned();
            let new = other.tag_name().name();
            let new = match name.split_once(':') {
                Some((p, _)) => format!("{p}:{new}"),
                None => new.to_owned(),
            };
            let renamed = old.replacen(&format!("<{name}"), &format!("<{new}"), 1);
            match renamed.rfind(&format!("</{name}>")) {
                Some(i) if renamed.ends_with(&format!("</{name}>")) => {
                    with(&format!("{}</{new}>", &renamed[..i]))
                }
                _ => with(&renamed),
            }
        }
    }
}

fn damage_bytes(d: &mut Dice, b: &mut Vec<u8>) {
    if b.is_empty() {
        return;
    }
    let at = d.below(b.len());
    let long = d.below(64).min(b.len() - at);
    match d.below(6) {
        0 => b.truncate(at),
        1 => b[at] ^= 1 << d.below(8),
        2 => (0..8).for_each(|_| {
            let i = d.below(b.len());
            b[i] = d.next() as u8;
        }),
        3 => b[at..at + long].fill([0, 0xFF][d.below(2)]),
        4 => drop(b.drain(at..at + long)),
        _ => {
            let piece = b[at..at + long].to_vec();
            b.splice(at..at, piece);
        }
    }
}

/// A worksheet with some things wrong in it.
fn damaged(d: &mut Dice, sheet: &[u8]) -> Vec<u8> {
    if d.below(6) == 0 {
        let mut b = sheet.to_vec();
        (0..=d.below(3)).for_each(|_| damage_bytes(d, &mut b));
        return b;
    }
    let mut parts = unpack(sheet);
    for _ in 0..=d.below(4) {
        let i = d.below(parts.len());
        // Mostly in what matters most.
        let main = parts.iter().position(|(n, _)| n == "mathcad/worksheet.xml");
        let i = main.filter(|_| d.below(2) == 0).unwrap_or(i);
        let j = d.below(parts.len());
        match d.below(20) {
            0 => drop(parts.remove(i)),
            1 => parts[i].1.clear(),
            2 => parts[i].1 = parts[j].1.clone(),
            3 => damage_bytes(d, &mut parts[i].1),
            4 => {
                let more = parts[i].1.repeat(2);
                parts[i].1 = more;
            }
            _ => {
                let (name, bytes) = &mut parts[i];
                if name.ends_with(".XamlPackage") && !bytes.is_empty() {
                    if let Ok(z) = zip::ZipArchive::new(Bytes::new(&bytes[..])) {
                        drop(z);
                        let mut inner = unpack(bytes);
                        if let Some(p) = inner.iter_mut().find(|(n, _)| n.ends_with(".xaml"))
                            && let Ok(xml) = std::str::from_utf8(&p.1)
                        {
                            p.1 = damage_xml(d, xml.trim_start_matches('\u{feff}')).into_bytes();
                        }
                        *bytes = pack(&inner);
                    }
                } else if let Ok(xml) = std::str::from_utf8(bytes) {
                    *bytes = damage_xml(d, xml.trim_start_matches('\u{feff}')).into_bytes();
                }
            }
        }
        if parts.is_empty() {
            break;
        }
    }
    pack(&parts)
}

fn typed(s: &str) -> Vec<Command> {
    let command = |c| if c == '√' { Command::Char('\\') } else { Command::Char(c) };
    s.chars().map(command).collect()
}

/// A sheet with everything in it.
fn everything() -> Vec<u8> {
    let dir = folder("everything");
    let mut a = App::with_engine(None, dir.join("recovery.mcdx"), &quick).0;
    let grid = crate::sheet::GRID;
    let mut row = 2.0;
    let mut formula = |a: &mut App, cmds: Vec<Command>| {
        a.crosshair = Some((grid, row * grid));
        a.edit(cmds);
        a.finish();
        row += 4.0;
    };
    for s in
        ["a:2", "x:0,0.5..3", "f(x):x^2 +a", "f(3)=", "1/0=", "√a+|0-3|=", "\"abc\"=", "2+3i*4="]
    {
        formula(&mut a, typed(s));
    }
    let with =
        |before: &str, c: Command, after: &str| [typed(before), vec![c], typed(after)].concat();
    formula(&mut a, with("M:", Command::MatrixOf(2, 2), "4"));
    formula(&mut a, with("v:", Command::MatrixOf(3, 1), "4"));
    formula(&mut a, with("f(b)", Command::Symbolic, ""));
    formula(&mut a, with("x+1", Command::Symbolic, "solve,x"));
    for op in [Op::Integral, Op::Derivative, Op::Summation, Op::Limit(hypatia_model::Side::Both)] {
        formula(&mut a, with("", Command::Template(op), "1"));
    }
    a.crosshair = Some((grid, 80.0 * grid));
    a.new_text(false);
    a.write("Ein Text mit ä & <Zeichen>\nund einer zweiten Zeile, dann ");
    a.insert_formula();
    a.edit(typed("a+1="));
    a.finish();
    a.crosshair = Some((grid, 90.0 * grid));
    a.new_text(true);
    a.write("Eine Liste");
    a.writing.as_mut().unwrap().editor.toggle_list("Disc");
    a.written();
    a.finish();
    a.crosshair = Some((grid, 100.0 * grid));
    a.insert_plot();
    a.edit(typed("f(x)"));
    a.finish();
    let picture = include_bytes!("../../tests/pictures/klein.png").to_vec();
    a.put_picture((20.0 * grid, 3.0 * grid), Ok(picture)).unwrap();
    a.switch_zone(Zone::Header);
    a.tool(Tool::Auto(hypatia_model::AutoKind::PageNumber(1)));
    a.leave_zone();
    a.switch_zone(Zone::Footer);
    a.new_text(false);
    a.write("Fuß");
    a.finish();
    a.leave_zone();
    wait(&mut a, Duration::from_secs(10));
    let bytes = a.sheet.to_bytes().unwrap();
    let _ = std::fs::remove_dir_all(dir);
    bytes
}

/// The sheets to damage.
fn sheets() -> Vec<Vec<u8>> {
    let mut all = vec![everything()];
    if let Some(dir) = std::env::var_os("SHEETS") {
        let mut files: Vec<_> =
            std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).collect();
        files.retain(|f| f.extension().is_some_and(|e| e == "mcdx"));
        files.sort();
        all.extend(files.iter().map(|f| std::fs::read(f).unwrap()));
    }
    all
}

#[test]
fn damaged_files_are_opened_or_refused() {
    note_panics();
    let dir = folder("files");
    let sheets = sheets();
    let (seed, rounds) = (number("SEED", 1), number("ROUNDS", 60));
    let (mut opened, mut bad) = (0, vec![]);
    for round in 0..rounds {
        let mut d = Dice(seed << 32 | round);
        let sheet = d.one(&sheets).clone();
        let file = dir.join("case.mcdx");
        std::fs::write(&file, damaged(&mut d, &sheet)).unwrap();
        let _ = std::fs::remove_file(dir.join("again.mcdx"));
        let f = file.clone();
        let start = Instant::now();
        let done = tried(Duration::from_secs(20), move || use_file(&f));
        opened += u64::from(dir.join("again.mcdx").exists());
        if let Err(e) = done {
            let keep = dir.join(format!("bad-{round}.mcdx"));
            std::fs::copy(&file, &keep).unwrap();
            println!("{}: {e}", keep.display());
            bad.push(round);
        } else if start.elapsed() > Duration::from_secs(3) {
            println!("round {round} took {:?}", start.elapsed());
        }
    }
    println!("{opened} of {rounds} opened");
    assert!(bad.is_empty(), "{bad:?}, see {}", dir.display());
    let _ = std::fs::remove_dir_all(dir);
}

/// What other programs and other windows give: sheets, pictures and formulas as text, with something wrong.
#[test]
fn damaged_things_from_the_clipboard_are_pasted_or_not() {
    note_panics();
    let (seed, rounds) = (number("SEED", 1), number("ROUNDS", 60));
    let dir = folder("clipboard");
    let start = dir.join("sheet.mcdx");
    std::fs::write(&start, everything()).unwrap();
    let mut a = App::with_engine(Some(&start), dir.join("recovery.mcdx"), &quick).0;
    a.finish();
    a.crosshair = Some((19.0, 38.0));
    a.select_all();
    a.copy(false);
    let clip = a.clipboard.take().unwrap();
    let regions = a.for_programs(&clip)[0].1.to_vec();
    let pictures: Vec<Vec<u8>> = ["klein.png", "hoch.bmp"]
        .iter()
        .map(|n| format!("{}/tests/pictures/{n}", env!("CARGO_MANIFEST_DIR")))
        .map(|p| std::fs::read(p).unwrap())
        .collect();
    let formula = |r: &Region| match &r.content {
        Content::Math(m) => Some(hypatia_model::notation(&m.expr)),
        _ => None,
    };
    let formulas: Vec<String> = a.sheet.worksheet.regions.iter().filter_map(formula).collect();
    let first = plain(&a);
    drop(a);
    let mut bad = vec![];
    for round in 0..rounds {
        let mut d = Dice((seed << 32 | round) ^ 0xAAAA);
        let (kind, mut bytes) = match d.below(3) {
            0 => (0, [&[d.below(4) as u8][..], &damaged(&mut d, &regions[1..])].concat()),
            1 => (1, d.one(&pictures).clone()),
            _ => (2, d.one(&formulas).clone().into_bytes()),
        };
        if kind > 0 {
            (0..=d.below(3)).for_each(|_| damage_bytes(&mut d, &mut bytes));
        }
        std::fs::write(dir.join("clip"), &bytes).unwrap();
        let (start, dir, first) = (start.clone(), dir.clone(), first.clone());
        let done = tried(Duration::from_secs(20), move || {
            let mut a = App::with_engine(Some(&start), dir.join("recovery.mcdx"), &quick).0;
            a.crosshair = Some((19.0, 380.0));
            let text = String::from_utf8_lossy(&bytes).into_owned();
            match kind {
                0 => match a.clip_from(bytes) {
                    Some(clip) => a.paste_from(Some(programs::Foreign::Clip(clip))),
                    None => return,
                },
                1 => a.paste_picture(bytes),
                _ => {
                    a.new_formula();
                    let foreign = a.foreign_text(&text);
                    a.paste_from(Some(foreign));
                }
            }
            draw(&a, &renderer());
            a.finish();
            saved_and_opened(&a);
            while !a.history.is_empty() {
                a.undo();
            }
            a.finish();
            same(&plain(&a), &first, "undone");
        });
        if let Err(e) = done {
            println!(
                "--- round {round}, kind {kind}\n{}",
                e.chars().take(1500).collect::<String>()
            );
            bad.push(round);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// `FILE=x.mcdx`: one file of these once more.
#[test]
#[ignore = "for looking at one file"]
fn one_file() {
    let dir = folder("one");
    let file = dir.join("case.mcdx");
    std::fs::copy(std::env::var_os("FILE").unwrap(), &file).unwrap();
    let start = Instant::now();
    let sheet = Sheet::from_bytes_with(std::fs::read(&file).unwrap(), quick());
    println!("{:?} to open: {:?}", start.elapsed(), sheet.as_ref().err().map(ToString::to_string));
    if let Ok(s) = sheet {
        let start = Instant::now();
        let bytes = s.to_bytes().unwrap();
        println!("{:?} to save {} bytes; {:?}", start.elapsed(), bytes.len(), s.problems());
    }
    let start = Instant::now();
    use_file(&file);
    println!("{:?} to use, saved: {}", start.elapsed(), dir.join("again.mcdx").exists());
}

/// What the user made: without results, and ids are given anew.
fn plain(a: &App) -> (Vec<Region>, hypatia_model::Settings) {
    let mut all = a.sheet.regions();
    for r in &mut all {
        r.forget_results();
        r.id = 0;
        if let Content::Text(t) = &mut r.content {
            t.formulas.iter_mut().for_each(|f| f.id = 0);
        }
    }
    (all, a.sheet.worksheet.settings.clone())
}

const NONE: keyboard::Modifiers = keyboard::Modifiers::empty();

fn press(key: Key, code: keyboard::key::Code, modifiers: keyboard::Modifiers) -> Msg {
    Msg::Key(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: Physical::Code(code),
        location: keyboard::Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    })
}

fn release(key: Key, code: keyboard::key::Code) -> Msg {
    Msg::Key(keyboard::Event::KeyReleased {
        modified_key: key.clone(),
        key,
        physical_key: Physical::Code(code),
        location: keyboard::Location::Standard,
        modifiers: NONE,
    })
}

/// The keys that type something.
fn keys() -> Vec<(keyboard::key::Code, char)> {
    use keyboard::key::Code::*;
    let letters = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyZ, KeyY,
    ];
    let digits = [Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    let more = [
        (Minus, 'ß'),
        (Equal, '´'),
        (BracketLeft, 'ü'),
        (BracketRight, '+'),
        (Semicolon, 'ö'),
        (Quote, 'ä'),
        (Backquote, '^'),
        (Backslash, '#'),
        (Comma, ','),
        (Period, '.'),
        (Slash, '-'),
        (Space, ' '),
        (IntlBackslash, '<'),
        (NumpadAdd, '+'),
        (NumpadMultiply, '*'),
        (NumpadDivide, '/'),
        (NumpadSubtract, '-'),
        (Numpad7, '7'),
        (NumpadDecimal, ','),
    ];
    letters
        .into_iter()
        .zip('a'..='z')
        .chain(digits.into_iter().zip('0'..='9'))
        .chain(more)
        .collect()
}

/// Something typed that makes sense, so that more than single letters come together.
const PIECES: [&str; 24] = [
    "a:2", "x^2+1", "f(x):x*2", "f(3)=", "a=", "1/0=", "sin(x)", "[1,2]", "M[1,2=", "x:1,2..9",
    "\"Text\"", "2+3i", "abc", "a<b", "|x|", "!", "'", "kg", "1e309=", "0/0", "√2", "((", "))",
    "x_1",
];

const NAMED: [Named; 24] = [
    Named::ArrowLeft,
    Named::ArrowRight,
    Named::ArrowUp,
    Named::ArrowDown,
    Named::ArrowLeft,
    Named::ArrowRight,
    Named::ArrowUp,
    Named::ArrowDown,
    Named::Home,
    Named::End,
    Named::PageUp,
    Named::PageDown,
    Named::Enter,
    Named::Enter,
    Named::Tab,
    Named::Backspace,
    Named::Backspace,
    Named::Delete,
    Named::Escape,
    Named::Space,
    Named::ContextMenu,
    Named::F10,
    Named::F2,
    Named::F5,
];

/// Something a user could do; the same for the same number and the same state.
fn anything(d: &mut Dice, a: &App) -> Vec<Msg> {
    use keyboard::Modifiers;
    use keyboard::key::Code;
    let size = a.view;
    let at = |d: &mut Dice| {
        // Mostly where something is.
        if d.below(4) > 0 && !a.sheet.parts.is_empty() {
            let p = d.one(&a.sheet.parts);
            let (x, y, w, h) = p.bounds();
            let x = x + w * (d.below(120) as f32 / 100.0 - 0.1);
            let y = y + h * (d.below(120) as f32 / 100.0 - 0.1);
            let y = a.sheet.paper().show(y) - a.scroll.1;
            return Point::new(a.page_left() + x * a.zoom, y * a.zoom);
        }
        let spot = |d: &mut Dice, v: f32| d.below(v as usize + 40) as f32 - 20.0;
        Point::new(spot(d, size.width), spot(d, size.height))
    };
    let mods = |d: &mut Dice| {
        let (c, s) = (Modifiers::CTRL, Modifiers::SHIFT);
        [NONE, NONE, NONE, NONE, s, s, c, c, c | s, Modifiers::ALT][d.below(10)]
    };
    match d.below(100) {
        0..=29 => {
            let all = keys();
            let (code, c) = *d.one(&all);
            let key = press(Key::Character(c.to_string().into()), code, mods(d));
            if d.below(8) > 0 {
                return vec![key];
            }
            let alt = Key::Named(Named::AltGraph);
            vec![press(alt.clone(), Code::AltRight, NONE), key, release(alt, Code::AltRight)]
        }
        30..=54 => vec![press(Key::Named(*d.one(&NAMED)), Code::Fn, mods(d)); 1 + d.below(3)],
        55..=59 => {
            let alt = Key::Named(Named::Alt);
            let mut all = vec![
                press(alt.clone(), Code::AltLeft, Modifiers::ALT),
                release(alt, Code::AltLeft),
            ];
            for _ in 0..d.below(4) {
                let c = (b'a' + d.below(26) as u8) as char;
                all.push(press(Key::Character(c.to_string().into()), Code::KeyA, NONE));
            }
            all
        }
        60..=77 => {
            let p = at(d);
            let mods = mods(d);
            let mut all = vec![Msg::Press(p, mods)];
            if d.below(3) == 0 {
                let q = at(d);
                all.extend([
                    Msg::Drag(Point::new((p.x + q.x) / 2.0, (p.y + q.y) / 2.0)),
                    Msg::Drag(q),
                    Msg::Pull,
                ]);
                all.push(Msg::Release(q, mods));
            } else {
                (0..d.below(3))
                    .for_each(|_| all.extend([Msg::Release(p, mods), Msg::Press(p, mods)]));
                all.push(Msg::Release(p, mods));
            }
            all
        }
        78..=89 => {
            let menu = *d.one(&menus::MENUS);
            let entries: Vec<_> = a.blocks(menu).into_iter().flat_map(|b| b.entries).collect();
            if entries.is_empty() {
                vec![]
            } else {
                vec![Msg::Menu(Some(menu)), d.one(&entries).msg.clone()]
            }
        }
        90 | 91 => vec![Msg::Context(at(d))],
        92 => vec![Msg::Tool(Tool::Zone(*d.one(&[Zone::Header, Zone::Footer, Zone::Sheet])))],
        93 => {
            vec![Msg::Tool(if d.below(2) == 0 { Tool::Undo } else { Tool::Redo }); 1 + d.below(6)]
        }
        94 => vec![Msg::Tool(d.one(&[Tool::Cut, Tool::Copy, Tool::Paste, Tool::Paste]).clone())],
        95 => {
            let word = ["a", "x", "Text", "", "1"][d.below(5)].to_owned();
            let other = ["b", "", "a+1", "((", "ein Wort"][d.below(5)].to_owned();
            vec![
                Msg::Find(word),
                Msg::Replacement(other),
                Msg::FindNext(d.below(2) == 0),
                Msg::Replace,
            ]
        }
        96 => vec![
            Msg::Zoom(d.below(9) as f32 - 4.0),
            Msg::Wheel(ScrollDelta::Lines { x: 0.0, y: d.below(80) as f32 - 40.0 }, None),
        ],
        97 => {
            let size = |d: &mut Dice| 1.0 + d.below(1600) as f32;
            vec![Msg::Resized(Size::new(size(d), size(d))), Msg::Dpi([1.0, 1.25, 2.0][d.below(3)])]
        }
        98 => {
            let picture = include_bytes!("../../tests/pictures/klein.png").to_vec();
            vec![Msg::Picture(Some(Ok(picture)))]
        }
        _ => vec![
            [Msg::Left, Msg::Tick, Msg::Picture(None), Msg::Groups(1), Msg::Tab(Tab::Plots)]
                [d.below(5)]
            .clone(),
        ],
    }
}

/// The steps with these numbers, one after the other, then everything back to the start and forth again.
/// What was done is written to `log`.
fn play(start: &std::path::Path, steps: &[u64], log: &std::path::Path) {
    let dir = log.parent().unwrap();
    let file = dir.join("sheet.mcdx");
    std::fs::copy(start, &file).unwrap();
    let mut log = std::fs::File::create(log).unwrap();
    let _ = std::fs::remove_file(dir.join("recovery.mcdx"));
    let mut a = App::with_engine(Some(&file), dir.join("recovery.mcdx"), &quick).0;
    if a.path.is_none() {
        // Not opened.
        return;
    }
    let _ = a.update(Msg::Resized(Size::new(1300.0, 1000.0)));
    let first = plain(&a);
    let r = renderer();
    for (i, n) in steps.iter().enumerate() {
        // Older ones are forgotten.
        if a.history.len() + 5 > MAX_HISTORY {
            break;
        }
        let mut d = Dice(*n);
        if d.below(12) == 0 {
            let piece = *d.one(&PIECES);
            let _ = writeln!(log, "{n}: types {piece}");
            let _ = if a.writing.is_some() {
                a.write(piece);
                true
            } else {
                a.edit(typed(piece))
            };
        }
        let now = Instant::now();
        for msg in anything(&mut d, &a) {
            let _ = writeln!(log, "{n}: {msg:?}");
            let _ = a.update(msg);
            if let (Some(e), true) = (&a.editing, std::env::var_os("LOG").is_some()) {
                println!("{} at {:?}", e.editor.expr(), e.editor.cursor());
            }
        }
        if i % 7 == 0 {
            draw(&a, &r);
        }
        // Printing takes its time for each page.
        let pages = a.sheet.page_count().min(crate::pdf::MOST_PAGES) as u32;
        let limit = STEP + Duration::from_millis(50) * pages;
        assert!(now.elapsed() < limit, "a step took {:?}", now.elapsed());
        if i % 20 == 19 {
            saved_and_opened(&a);
        }
    }
    let _ = writeln!(log, "done");
    a.finish();
    draw(&a, &r);
    saved_and_opened(&a);
    let (last, before) = (plain(&a), a.future.len());
    let mut count = 0;
    while !a.history.is_empty() {
        a.undo();
        count += 1;
        assert!(count < 5000, "undo does not end");
    }
    // The first step back can only leave a formula.
    a.finish();
    same(&plain(&a), &first, "undone");
    let _ = writeln!(log, "undone with {count}");
    // What was taken back before stays so.
    while a.future.len() > before {
        a.redo();
        count += 1;
        assert!(count < 10000, "redo does not end");
    }
    a.finish();
    same(&plain(&a), &last, "redone");
}

fn same(
    a: &(Vec<Region>, hypatia_model::Settings),
    b: &(Vec<Region>, hypatia_model::Settings),
    what: &str,
) {
    assert_eq!(a.0.len(), b.0.len(), "{what}: how many regions");
    for (x, y) in a.0.iter().zip(&b.0) {
        assert_eq!(x, y, "{what}");
    }
    assert_eq!(a.1, b.1, "{what}: settings");
}

/// As it is saved while it is typed.
fn tidy(e: &Expr) -> String {
    let mut e = e.clone();
    e.tidy();
    e.to_string()
}

/// Without the numbers that connect formulas to their results.
fn uncounted(s: &str) -> String {
    let mut pieces = s.split("resultRef=\"");
    let first = pieces.next().unwrap_or("").to_owned();
    pieces.fold(first, |all, p| {
        all + "resultRef=\"" + p.trim_start_matches(|c: char| c.is_ascii_digit())
    })
}

/// Everything is there again after saving and opening.
fn saved_and_opened(a: &App) {
    if std::env::var_os("LOG").is_some() {
        std::fs::write("/tmp/hypatia-strange-saved.mcdx", a.sheet.to_bytes().unwrap()).unwrap();
    }
    let new = opened_again(a);
    // The file has one zone after the other.
    let all = |s: &Sheet| -> Vec<_> {
        let of = |z: Zone| s.worksheet.regions.iter().filter(move |r| r.frame.zone == z);
        let all = Zone::ALL.into_iter().flat_map(of).cloned();
        all.map(|mut r| {
            r.forget_results();
            let what = match &r.content {
                Content::Math(m) => tidy(&m.expr),
                Content::Text(t) => {
                    t.formulas.iter().fold(t.paragraphs.join("\n"), |s, f| match &f.content {
                        Content::Math(m) => format!("{s}\n{}", tidy(&m.expr)),
                        _ => s,
                    })
                }
                _ => String::new(),
            };
            // (Nothing is further to the right than this, and what is only kept counts the results anew.)
            ((kind(&r), r.frame.zone, r.frame.left.min(1e5), uncounted(&what)), r.frame.top)
        })
        .collect()
    };
    let (new, old) = (all(&new), all(&a.sheet));
    assert_eq!(new.len(), old.len(), "saved and opened: how many regions");
    for ((x, new), (y, old)) in new.iter().zip(&old) {
        assert_eq!(x, y, "saved and opened");
        // Opening makes room under text blocks, as Mathcad does.
        // (And nothing is lower than 40000 pages.)
        let old = old.min(4e6);
        assert!(*new >= old, "saved and opened: {x:?} from {old} to {new}");
    }
}

/// Fewer steps with the same kind of failure.
fn fewer(steps: Vec<u64>, fails: impl Fn(&[u64]) -> bool) -> Vec<u64> {
    let start = Instant::now();
    let (mut steps, mut size) = (steps.clone(), steps.len() / 2);
    while size > 0 && start.elapsed() < Duration::from_secs(60) {
        let mut at = 0;
        while at < steps.len() {
            let mut less = steps.clone();
            less.drain(at..(at + size).min(steps.len()));
            if fails(&less) { steps = less } else { at += size }
        }
        size /= 2;
    }
    steps
}

/// Keys, clicks, menus and everything else in any order: no crash, and with undo everything is as it was.
/// `ROUNDS`, `SEED` and `STEPS` as above.
#[test]
fn anything_in_any_order_can_be_undone() {
    note_panics();
    let dir = folder("keys");
    let start = dir.join("start.mcdx");
    let sheets = sheets();
    let (seed, rounds, steps) = (number("SEED", 1), number("ROUNDS", 10), number("STEPS", 60));
    let (mut bad, mut changed) = (vec![], 0);
    for round in 0..rounds {
        let mut d = Dice((seed << 32 | round) ^ 0x5555);
        let steps: Vec<u64> = (0..steps).map(|_| d.next()).collect();
        // Every third time with something wrong in the sheet.
        let sheet = d.one(&sheets).clone();
        let sheet = if round % 3 == 2 { damaged(&mut d, &sheet) } else { sheet };
        std::fs::write(&start, sheet).unwrap();
        let run = |steps: &[u64], log: &str| {
            let (start, steps, log) = (start.clone(), steps.to_vec(), dir.join(log));
            tried(Duration::from_secs(30), move || play(&start, &steps, &log))
        };
        let result = run(&steps, "steps.txt");
        let log = std::fs::read_to_string(dir.join("steps.txt")).unwrap_or_default();
        let undone = log.lines().find_map(|l| l.strip_prefix("undone with ")?.parse::<u32>().ok());
        changed += undone.unwrap_or(0);
        if let Err(e) = result {
            let place = |e: &str| e.lines().take(2).collect::<String>();
            let first = place(&e);
            let less = fewer(steps, |s| run(s, "less.txt").is_err_and(|e| place(&e) == first));
            let _ = std::fs::copy(&start, dir.join(format!("bad-{round}.mcdx")));
            let again = run(&less, &format!("bad-{round}.txt")).err().unwrap_or(e);
            let log =
                std::fs::read_to_string(dir.join(format!("bad-{round}.txt"))).unwrap_or_default();
            let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
            println!("--- round {round}\n{}\n{}", cut(&again, 1500), cut(&log, 3000));
            bad.push(round);
        }
    }
    println!("{changed} steps taken back");
    assert!(bad.is_empty(), "{bad:?}, see {}", dir.display());
    let _ = std::fs::remove_dir_all(dir);
}

/// `FILE=bad-3.mcdx LOG=bad-3.txt`: the steps of that log once more, with the formula or text they are in.
#[test]
#[ignore = "for looking at one round"]
fn one_round() {
    let dir = folder("round");
    let log = std::fs::read_to_string(std::env::var_os("LOG").unwrap()).unwrap();
    let mut steps: Vec<u64> =
        log.lines().filter_map(|l| l.split_once(": ")?.0.parse().ok()).collect();
    steps.dedup();
    play(std::env::var_os("FILE").unwrap().as_ref(), &steps, &dir.join("steps.txt"));
}

/// A result that is a limit is copied without the empty place for its side, which is only drawn.
#[test]
fn a_limit_in_a_result_is_copied_as_it_is() {
    // (The real one would work it out.)
    let echo = || Background::with(Box::new(|_| Box::new(Echo)), None, || {});
    let (mut a, dir) = empty("limit", &echo);
    a.edit(vec![Command::Template(Op::Limit(hypatia_model::Side::Both))]);
    a.edit(typed("x"));
    a.edit(vec![Command::End, Command::Symbolic]);
    a.finish();
    wait(&mut a, Duration::from_secs(5));
    a.step_into(0);
    a.edit(vec![Command::End]);
    let e = a.editing.as_mut().unwrap();
    e.editor.set_cursor(hypatia_edit::Cursor { path: vec![2], at: hypatia_edit::At::Whole });
    let part = e.editor.selection().unwrap();
    assert!(matches!(&part, Expr::Apply { args, .. } if args.len() == 3), "{part}");
    let _ = std::fs::remove_dir_all(dir);
}

/// An app with nothing in it, the crosshair on the first line.
fn empty(name: &str, engine: &dyn Fn() -> Background) -> (App, PathBuf) {
    let dir = folder(name);
    let mut a = App::with_engine(None, dir.join("recovery.mcdx"), engine).0;
    a.crosshair = Some((19.0, 38.0));
    (a, dir)
}

fn opened_again(a: &App) -> Sheet {
    Sheet::from_bytes_with(a.sheet.to_bytes().unwrap(), quick()).unwrap()
}

/// What is typed can be saved and opened again, however long and deep it gets, and undone.
#[test]
fn deep_and_long_formulas_can_be_saved_and_opened() {
    note_panics();
    let n = number("N", 300) as usize;
    let cases: [(String, bool); 9] = [
        ("1+".repeat(n) + "1", true),
        ("(".repeat(n) + "1", true),
        ("1/".repeat(n) + "1", true),
        ("2^".repeat(n) + "1", true),
        ("√".repeat(n) + "1", true),
        ("-".repeat(n) + "1", true),
        ("f(".repeat(n) + "1", true),
        ("a".repeat(5 * n) + "=", false),
        ("7".repeat(5 * n) + "=", false),
    ];
    let all: Vec<_> = cases
        .into_iter()
        .map(|(text, deep)| {
            std::thread::Builder::new()
                .stack_size(STACK)
                .spawn(move || {
                    let what: String = text.chars().take(2).collect();
                    let (mut a, dir) = empty(&format!("deep-{}", what.replace('/', ":")), &quick);
                    let mut slowest = Duration::ZERO;
                    for c in text.chars() {
                        let start = Instant::now();
                        a.edit(typed(&c.to_string()));
                        slowest = slowest.max(start.elapsed());
                    }
                    println!(
                        "{what}: a key takes up to {slowest:?}, {:.40}",
                        a.sheet.expr(0).unwrap().to_string()
                    );
                    assert_eq!(a.status.contains("zu tief"), deep, "{what}: {}", a.status);
                    draw(&a, &renderer());
                    a.finish();
                    wait(&mut a, Duration::from_secs(5));
                    let new = opened_again(&a);
                    let formula = |s: &Sheet| s.expr(0).unwrap().to_string();
                    assert_eq!(formula(&new), formula(&a.sheet), "{what}");
                    while !a.history.is_empty() {
                        a.undo();
                    }
                    assert!(a.sheet.worksheet.regions.is_empty(), "{what}");
                    a.redo();
                    let _ = std::fs::remove_dir_all(dir);
                })
                .unwrap()
        })
        .collect();
    assert_eq!(all.into_iter().filter_map(|t| t.join().err()).count(), 0);
}

/// Answers with a sum of so many terms.
struct Long(usize);

impl hypatia_eval::Symbolic for Long {
    fn symbolic(&mut self, _: &Expr, _: Option<&Expr>) -> Result<Expr, String> {
        let term = |i: usize| Expr::id(format!("x{i}"));
        Ok((1..self.0).fold(term(0), |sum, i| Expr::apply(Op::Plus, [sum, term(i)])))
    }
}

/// A result that is too long for a file is left out of it, and nothing else.
#[test]
fn a_long_result_does_not_damage_the_file() {
    note_panics();
    let long = number("N", hypatia_cas::LONGEST as u64) as usize;
    let done = tried(Duration::from_secs(60), move || {
        let engine = || Background::with(Box::new(move |_| Box::new(Long(long))), None, || {});
        let (mut a, dir) = empty("result", &engine);
        a.edit(vec![Command::Char('x'), Command::Symbolic]);
        a.finish();
        wait(&mut a, Duration::from_secs(20));
        let result = |s: &Sheet| s.results(s.worksheet.regions[0].id).arrow;
        assert!(result(&a.sheet).is_some_and(|r| r.deeper_than(long - 1)));
        draw(&a, &renderer());
        let new = opened_again(&a);
        assert!(new.expr(0).is_some_and(|e| !e.deeper_than(9)));
        // Through the result with the cursor, as if it was a formula.
        a.step_into(0);
        for c in [Command::Left, Command::Left, Command::SelectAll, Command::Home] {
            a.edit(vec![c]);
        }
        a.copy(false);
        draw(&a, &renderer());
        a.undo();
        let _ = std::fs::remove_dir_all(dir);
    });
    done.unwrap();
}

/// A sheet of these regions in a file of its own.
fn sheet_file(name: &str, regions: &str) -> (PathBuf, PathBuf) {
    let dir = folder(name);
    let mut parts = unpack(&everything());
    let part = parts.iter_mut().find(|(n, _)| n.ends_with("worksheet.xml")).unwrap();
    let xml = String::from_utf8(part.1.clone()).unwrap();
    let (start, end) = (xml.find("<regions").unwrap(), xml.rfind("</worksheet>").unwrap());
    part.1 = format!("{}<regions>{regions}</regions>{}", &xml[..start], &xml[end..]).into_bytes();
    let file = dir.join("sheet.mcdx");
    std::fs::write(&file, pack(&parts)).unwrap();
    (dir, file)
}

#[test]
fn a_file_that_cannot_be_opened_is_not_overwritten() {
    let dir = folder("unopened");
    let good = everything();
    for (name, bytes) in
        [("cut.mcdx", &good[..good.len() / 2]), ("text.mcdx", b"kein Arbeitsblatt")]
    {
        let file = dir.join(name);
        std::fs::write(&file, bytes).unwrap();
        let a = App::with_engine(Some(&file), dir.join("recovery.mcdx"), &quick).0;
        assert!(a.path.is_none() && a.sheet.worksheet.regions.is_empty(), "{name}");
        assert!(a.title().contains("Unbenannt"), "{}", a.title());
        assert!(
            a.message.as_ref().is_some_and(|m| m.starts_with("Nicht geöffnet: ")),
            "{:?}",
            a.message
        );
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// What is damaged has its place on the sheet: it can be selected, moved and deleted like a picture.
#[test]
fn damaged_regions_are_shown_moved_and_deleted() {
    let regions = r#"<region region-id="1" actualWidth="60" actualHeight="40" top="96" left="96"><text item-idref="nowhere"/></region><region region-id="2" actualWidth="20" actualHeight="20" top="192" left="96"><math><real xmlns="http://schemas.mathsoft.com/math50">1</real></math></region>"#;
    let (dir, file) = sheet_file("shown", regions);
    let mut a = App::with_engine(Some(&file), dir.join("recovery.mcdx"), &quick).0;
    let _ = a.update(Msg::Resized(Size::new(1300.0, 1000.0)));
    assert!(
        a.path.is_some() && a.status.starts_with("Ein Bereich ist beschädigt."),
        "{}",
        a.status
    );
    assert!(a.sheet.is_unknown(0) && !a.sheet.is_unknown(1));
    let all = a.sheet.worksheet.regions.len();
    let place = |a: &App, dx: f32, dy: f32| {
        let p = a.sheet.part_of(0).unwrap();
        Point::new(a.page_left() + p.x + dx, p.y + dy - a.scroll.1)
    };
    let none = keyboard::Modifiers::empty();
    let middle = place(&a, 30.0, 20.0);
    let _ = a.update(Msg::Press(middle, none));
    let _ = a.update(Msg::Release(middle, none));
    assert_eq!(a.framed, Some(0));
    let edge = place(&a, 20.0, 1.0);
    let to = Point::new(edge.x + 2.0 * GRID, edge.y);
    let _ = a.update(Msg::Press(edge, none));
    let _ = a.update(Msg::Drag(to));
    let _ = a.update(Msg::Release(to, none));
    let left = |s: &Sheet| (s.worksheet.regions[0].frame.left as f32 - 96.0).round();
    assert_eq!((left(&a.sheet), a.selected.as_slice()), ((2.0 * GRID).round(), &[0][..]));
    draw(&a, &renderer());
    let new = opened_again(&a);
    assert_eq!((left(&new), new.is_unknown(0)), ((2.0 * GRID).round(), true));
    let _ = a.update(press(Key::Named(Named::Delete), keyboard::key::Code::Delete, none));
    assert!(a.sheet.worksheet.regions.len() == all - 1 && a.sheet.expr(0).is_some());
    assert_eq!(opened_again(&a).problems(), None);
    a.undo();
    a.undo();
    assert!(a.sheet.is_unknown(0) && left(&a.sheet) == 0.0);
    // What was not saved last time is there again, and it says both.
    std::fs::write(dir.join("recovery.mcdx"), a.sheet.to_bytes().unwrap()).unwrap();
    drop(a);
    let a = App::with_engine(Some(&file), dir.join("recovery.mcdx"), &quick).0;
    let both =
        a.status.contains("wiederhergestellt") && a.status.contains("Ein Bereich ist beschädigt.");
    assert!(both, "{}", a.status);
    let _ = std::fs::remove_dir_all(dir);
}

/// What is empty in the file already stays when the cursor has only been in it.
#[test]
fn an_empty_region_of_a_file_stays() {
    let regions = r#"<region region-id="1" actualWidth="20" actualHeight="20" top="96" left="96"><math><placeholder xmlns="http://schemas.mathsoft.com/math50"/></math></region>"#;
    let (dir, file) = sheet_file("empty-region", regions);
    let mut a = App::with_engine(Some(&file), dir.join("recovery.mcdx"), &quick).0;
    let _ = a.update(Msg::Resized(Size::new(1300.0, 1000.0)));
    let all = a.sheet.worksheet.regions.len();
    let p = a.sheet.part_of(0).unwrap();
    let place = Point::new(a.page_left() + p.x + p.width / 2.0, p.y + p.height / 2.0 - a.scroll.1);
    for leave in [App::undo as fn(&mut App), |a| {
        a.finish();
    }] {
        let _ = a.update(Msg::Press(place, NONE));
        let _ = a.update(Msg::Release(place, NONE));
        assert!(a.editing.is_some());
        leave(&mut a);
        a.finish();
        assert_eq!((a.sheet.worksheet.regions.len(), a.history.len(), a.changed), (all, 0, false));
    }
    // A new one goes, and does not come back.
    a.crosshair = Some((19.0, 38.0));
    a.edit(vec![Command::Char('5'), Command::Backspace]);
    a.finish();
    assert_eq!(a.sheet.worksheet.regions.len(), all);
    while !a.history.is_empty() {
        a.undo();
    }
    a.finish();
    assert_eq!(a.sheet.worksheet.regions.len(), all);
    let _ = std::fs::remove_dir_all(dir);
}

/// A region far below, or a picture as large as a hundred pages: printing neither hangs nor needs all memory.
#[test]
fn huge_sheets_are_printed_or_not() {
    let regions = r#"<region region-id="1" actualWidth="20" actualHeight="20" top="3900000" left="96"><math><real xmlns="http://schemas.mathsoft.com/math50">1</real></math></region>"#;
    let (dir, file) = sheet_file("far", regions);
    let start = Instant::now();
    let mut a = App::with_engine(Some(&file), dir.join("recovery.mcdx"), &quick).0;
    a.pdf_to(Some(dir.join("far.pdf")));
    assert!(a.status.contains("Seiten sind zu viele"), "{}", a.status);
    assert!(start.elapsed() < STEP, "{:?}", start.elapsed());
    let _ = std::fs::remove_dir_all(dir);
}

/// What Mathcad has and Hypatia not is still there after changing, moving, undoing, a crash and saving:
/// solve blocks, units, programs, other plots, and what is set for a formula. What is switched off defines nothing.
#[test]
fn what_hypatia_does_not_know_survives() {
    const ML: &str = r#"xmlns:ml="http://schemas.mathsoft.com/math50""#;
    let define = |name: &str, to: &str| {
        format!(
            "<ml:define><ml:id>{name}</ml:id><ml:eval>{to}<ml:unitOverride><ml:placeholder/></ml:unitOverride></ml:eval></ml:define>"
        )
    };
    let contents = [
        r#"<solveblock><regions><region region-id="21" actualWidth="41" actualHeight="25" top="19.2" left="19.2" solve-block-category="guess-value"><math><ml:real>4711</ml:real></math></region></regions></solveblock>"#.to_owned(),
        format!(r##"<math disable-calc="true">{}<formattingOverride BackgroundColor="#FFFFF200"/></math>"##, define("a", "<ml:real>7</ml:real>")),
        format!(r##"<math>{}<formattingOverride BackgroundColor="#FF00FF00"/></math>"##, define("b", "<ml:real>8</ml:real>")),
        format!("<math>{}</math>", define("c", "<ml:program><ml:real>815</ml:real></ml:program>")),
        r#"<plot disable-calc="true"><xyPlot><title/></xyPlot></plot>"#.to_owned(),
        r#"<chart kind="polar"><ml:real>1</ml:real></chart>"#.to_owned(),
        format!("<math>{}</math>", define("d", "<ml:apply><ml:plus/><ml:id>a</ml:id><ml:real>1</ml:real></ml:apply>")),
    ];
    let regions: String = contents.iter().enumerate().map(|(i, c)| {
        let top = 96 * (i + 1);
        format!(r#"<region region-id="{i}" {ML} actualWidth="60" actualHeight="40" top="{top}" left="96">{c}</region>"#)
    }).collect();
    let (dir, file) = sheet_file("unknown", &regions);
    let open = || App::with_engine(Some(&file), dir.join("recovery.mcdx"), &Background::patient).0;
    let whole = |file: &std::path::Path| {
        let parts = unpack(&std::fs::read(file).unwrap());
        let xml = &parts.iter().find(|(n, _)| n.ends_with("worksheet.xml")).unwrap().1;
        let xml = String::from_utf8(xml.clone()).unwrap();
        for (part, times) in [
            ("4711", 1),
            (r#"solve-block-category="guess-value""#, 1),
            (r#"disable-calc="true""#, 2),
            (r##"BackgroundColor="#FFFFF200""##, 1),
            (r##"BackgroundColor="#FF00FF00""##, 1),
            ("815", 1),
            (r#"kind="polar""#, 1),
        ] {
            assert_eq!(xml.matches(part).count(), times, "{part} in {xml}");
        }
    };
    let mut a = open();
    let at = |a: &App, id: u32| a.sheet.worksheet.regions.iter().position(|r| r.id == id).unwrap();
    let part = |a: &App, id: u32| {
        let p = a.sheet.part_of(at(a, id)).unwrap();
        (p.waiting, p.error.is_some())
    };
    assert_eq!(part(&a, 1), (true, false), "grey, no error");
    assert_eq!(part(&a, 2), (false, false));
    assert_eq!(part(&a, 6), (false, true), "a is not defined");
    let first = a.sheet.worksheet.regions.clone();
    // Changed beside it and in it, moved, deleted; then most of it taken back.
    a.crosshair = Some((19.0, 1000.0));
    a.edit(typed("5"));
    a.finish();
    a.selected = vec![0, 1, 3, 4, 5];
    a.move_selected(1.0, 1.0);
    a.delete_selected();
    for _ in 0..3 {
        a.undo();
        a.finish();
    }
    a.selected.clear();
    assert_eq!(a.sheet.worksheet.regions[..first.len()], first[..]);
    a.step_into(at(&a, 2));
    a.edit(vec![Command::Home, Command::Char('x')]);
    a.finish();
    let _ = a.update(Msg::Tick);
    a.copied(true);
    drop(a);
    let mut a = open();
    assert!(a.changed);
    a.save();
    assert!(a.asked.is_none(), "{}", a.status);
    whole(&file);
    drop(a);
    let mut a = open();
    a.save();
    whole(&file);
    let _ = std::fs::remove_dir_all(dir);
}
