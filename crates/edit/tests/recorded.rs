//! What Mathcad makes of typed keys, one formula a line in `lab/recorded/edit/typing.txt`: the keys,
//! `==>`, and the formula it saved. A `!` marks a known difference. The recordings are not published
//! (CONTRIBUTING.md); without the folder `lab` the test is skipped.
use hypatia_edit::{Command, Editor};
use hypatia_keymap::{Keyboard, Mods, commands};
use hypatia_mcdx::Document;
use hypatia_model::{Content, Expr, Frame, Math, MathResult, Op, Region, Worksheet};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

/// The key that types a character. Kept, as finding it loads the keyboard's layout each time.
fn position(c: char) -> Option<(u32, Mods)> {
    thread_local!(static KEYS: RefCell<HashMap<char, Option<(u32, Mods)>>> = RefCell::default());
    KEYS.with_borrow_mut(|k| *k.entry(c).or_insert_with(|| hypatia_keymap::position(c)))
}

/// The kernel's key codes of keys xdotool is told by number (minus 8), under Wine by US position.
fn key(name: &str) -> Option<(u32, Mods)> {
    let mut m = Mods::default();
    let parts: Vec<&str> = name.split('+').collect();
    let (last, held) = parts.split_last()?;
    for h in held {
        match *h {
            "ctrl" => m.ctrl = true,
            "shift" => m.shift = true,
            "108" => m.altgr = true,
            _ => return None,
        }
    }
    let code = match *last {
        // Mathcad under Wine matches Strg shortcuts by US position: `Strg+Ä` is code 48.
        n if n.len() > 1 && n.parse::<u32>().is_ok() => n.parse::<u32>().ok()? - 8,
        "minus" => position('-')?.0,
        "period" => position('.')?.0,
        "adiaeresis" => position('ä')?.0,
        "numbersign" => position('#')?.0,
        "equal" => {
            m.shift = true;
            position('0')?.0
        }
        "dead_circumflex" => 41,
        c => position(c.chars().next().filter(|_| c.chars().count() == 1)?)?.0,
    };
    Some((code, m))
}

/// The formula after the keys; `None` with a key this test does not know. As in the window: a space
/// expands, unless it ends an accent, and an arrow at the end of a formula leaves it.
fn typed(k: &mut Keyboard, line: &str) -> Option<Expr> {
    let mut ed = Editor::new(Expr::Placeholder);
    k.reset();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let token = rest.strip_prefix('{').and_then(|r| r.split_once('}')).filter(|_| c == '{');
        let Some((name, after)) = token else {
            rest = &rest[c.len_utf8()..];
            if c == ' ' && !k.waiting() {
                ed.run(&Command::Expand);
                continue;
            }
            let (code, m) = position(c)?;
            commands(&k.press(code, m)).iter().for_each(|c| {
                ed.run(c);
            });
            continue;
        };
        rest = after;
        let named = match name {
            "Left" => Command::Left,
            "Right" => Command::Right,
            "Home" => Command::Home,
            "End" => Command::End,
            "BackSpace" => Command::Backspace,
            "Delete" => Command::Delete,
            "ctrl+Left" => Command::OperandLeft,
            "ctrl+Right" => Command::OperandRight,
            "shift+Left" => Command::SelectLeft,
            "shift+Right" => Command::SelectRight,
            "shift+Home" => Command::LeafStart,
            "shift+End" => Command::LeafEnd,
            "shift+Return" | "shift+return" => Command::NewLine,
            "shift+space" => Command::NewColumn,
            "Tab" => Command::Tab,
            // The buttons of the menu "Operatoren".
            "!op:inline" => Command::Infix(Op::InlineDiv),
            "!op:norm" => Command::Norm,
            "!op:global" => Command::Global,
            "!op:not" => Command::Not,
            "!op:index" => Command::Index,
            "!op:comma" => Command::Comma,
            "!op:step" => Command::Char(','),
            "space" if !k.waiting() => Command::Expand,
            "space" => {
                commands(&k.press(57, Mods::default())).iter().for_each(|c| {
                    ed.run(c);
                });
                continue;
            }
            _ => {
                let (code, m) = key(name)?;
                commands(&k.press(code, m)).iter().for_each(|c| {
                    ed.run(c);
                });
                continue;
            }
        };
        // An accent still waiting for its letter takes the key with it.
        if k.drop_accent() {
            continue;
        }
        let (before, selecting) = (ed.cursor().clone(), ed.selecting() || ed.marked().is_some());
        ed.run(&named);
        if matches!(named, Command::Left | Command::Right) && !selecting && *ed.cursor() == before {
            break;
        }
    }
    Some(ed.expr().clone())
}

/// The formula as saved, in the short notation of the recordings.
fn saved(all: &[Expr]) -> Vec<String> {
    let region = |(i, e): (usize, &Expr)| Region {
        id: i as u32,
        frame: Frame { left: 18.9, top: 40.0 * i as f64, ..Frame::default() },
        content: Content::Math(Math {
            expr: e.clone(),
            result: MathResult::default(),
            format: None,
            kept: None,
        }),
    };
    let ws =
        Worksheet { regions: all.iter().enumerate().map(region).collect(), ..Worksheet::default() };
    let file = Document::default().save(&ws).expect("saves");
    let xml =
        Document::from_bytes(file).expect("opens").part("mathcad/worksheet.xml").expect("part");
    let xml = String::from_utf8(xml).expect("utf-8");
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).expect("xml");
    let mut out = BTreeMap::new();
    for r in doc.descendants().filter(|n| n.tag_name().name() == "region") {
        let id: usize = r.attribute("region-id").and_then(|i| i.parse().ok()).expect("id");
        let math = r.children().find(|n| n.tag_name().name() == "math").expect("math");
        let of =
            math.children().filter(|n| n.is_element() && n.tag_name().name() != "resultFormat");
        out.insert(id, of.map(tree).collect::<Vec<_>>().join(" "));
    }
    out.into_values().collect()
}

fn tree(n: roxmltree::Node) -> String {
    let tag = n.tag_name().name();
    let inner: Vec<String> = n
        .children()
        // The method of an integral and the place for a unit come with `=`.
        .filter(|c| c.is_element() && !matches!(c.tag_name().name(), "algorithm" | "unitOverride"))
        .map(tree)
        .collect();
    let text = n.text().map(str::trim).filter(|t| !t.is_empty()).unwrap_or_default();
    let inner = if inner.is_empty() { String::new() } else { format!("({})", inner.join(" ")) };
    match tag {
        "placeholder" => "□".into(),
        "apply" => inner,
        "real" | "id" if !text.is_empty() => format!("{text}{inner}"),
        "real" | "id" => format!("{tag}{inner}"),
        _ if text.is_empty() => {
            // The side a limit comes from, and `÷`.
            let more = ["direction", "inline"];
            let more = more.iter().find_map(|a| Some(format!("[{a}={}]", n.attribute(*a)?)));
            format!("{tag}{}{inner}", more.unwrap_or_default())
        }
        _ => format!("{tag}:{text}{inner}"),
    }
}

#[test]
fn as_mathcad_makes_it() {
    let lab = concat!(env!("CARGO_MANIFEST_DIR"), "/../../lab");
    if !std::path::Path::new(lab).exists() {
        eprintln!("no recordings: skipped");
        return;
    }
    let recorded = std::fs::read_to_string(format!("{lab}/recorded/edit/typing.txt")).unwrap();
    let lines: Vec<(bool, &str, &str)> = recorded
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let known = l.starts_with('!');
            let (q, a) = l.trim_start_matches('!').split_once("  ==>  ")?;
            Some((known, q, a))
        })
        .collect();
    let mut k = Keyboard::austrian().expect("xkb layout 'at'");
    let typed: Vec<Option<Expr>> = lines.iter().map(|(_, q, _)| typed(&mut k, q)).collect();
    let answers =
        saved(&typed.iter().map(|e| e.clone().unwrap_or(Expr::Placeholder)).collect::<Vec<_>>());
    let (mut wrong, mut fine) = (vec![], vec![]);
    for (((known, q, a), e), got) in lines.iter().zip(&typed).zip(&answers) {
        let same = e.is_some() && got == a;
        match (same, known) {
            (false, false) => wrong.push(format!("{q}\n   M {a}\n   H {got}")),
            (true, true) => fine.push(*q),
            _ => {}
        }
    }
    assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), lines.len(), wrong.join("\n"));
    assert!(fine.is_empty(), "marked with ! but right: {fine:#?}");
}
