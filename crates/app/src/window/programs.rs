//! Between Hypatia and other programs: the system's clipboard, files dropped on the window, the printer.
//!
//! What was copied here is kept as it is. Other programs get it as text or as a picture, another window of
//! Hypatia as regions. As in Mathcad (recordings, set 33) a part of a formula is a text in its
//! notation, which can be pasted into a formula again, and regions are a picture.

use super::{App, Clip, Focus, Msg, short};
use crate::files;
use hypatia_clipboard as system;
use hypatia_keymap::{Mods, Press, Typed};
use hypatia_model::{Content, Expr, FORMULA, Region, Text, Zone, notation};
use hypatia_render as render;
use iced::keyboard::key::{Code, Physical};
use iced::keyboard::{Event, Key, Modifiers};
use iced::{Point, Task};
use std::path::{Path, PathBuf};

/// Hypatia's own format: a byte for what it is, then a worksheet with the regions.
const OWN: &str = "application/x-hypatia";
const REGIONS: u8 = 0;
const TEXT: u8 = 1;
const TEXT_WITH_END: u8 = 2;
/// Pixels per unit of a copied picture: twice as many as a screen has, for printing.
const FINE: f32 = 2.0;
/// The longest text that is pasted.
const MOST_TEXT: usize = 1 << 20;
const MOST: usize = hypatia_mcdx::MAX_ENTRY_BYTES as usize;

/// Something of another program that is to be pasted.
pub(super) enum Foreign {
    Clip(Clip),
    /// A picture file.
    Picture(Vec<u8>),
    /// Why there is nothing.
    Nothing(&'static str),
}

/// Where the layout of the keyboard comes from.
#[cfg(target_os = "linux")]
#[derive(PartialEq)]
pub(super) enum Layout {
    Version(u64),
    Names(system::Names),
}

/// A text as other programs get it: formulas in their notation.
fn plain(t: &Text, end: bool) -> String {
    let mut formulas = t.formulas.iter();
    let mut out = String::new();
    for c in t.paragraphs.join("\n").chars() {
        match c {
            FORMULA => {
                if let Some(Region { content: Content::Math(m), .. }) = formulas.next() {
                    out.push_str(&notation(&m.expr));
                }
            }
            c => out.push(c),
        }
    }
    if end {
        out.push('\n');
    }
    out
}

/// A text of another program: only what can stand in a text here.
pub(super) fn text_from(s: &str) -> Text {
    let s = s.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n");
    let keep = |c: &char| !c.is_control() && *c != FORMULA && *c != '\u{FEFF}';
    let line = |l: &str| l.chars().filter(|c| *c == '\t' || keep(c)).collect();
    Text { paragraphs: s.split('\n').map(line).collect(), ..Text::default() }
}

fn is_worksheet(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mcdx"))
}

fn is_picture(path: &Path) -> bool {
    let kinds = ["png", "jpg", "jpeg", "bmp", "gif"];
    path.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Open a worksheet in a window of its own; Mathcad opens another tab.
/// `None`: a new worksheet.
fn open_window(path: Option<&Path>) -> std::io::Result<()> {
    // There it would be the tests once more.
    if cfg!(test) {
        return Err(std::io::Error::other("nicht im Test"));
    }
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .args(path)
        .stdin(std::process::Stdio::null())
        .spawn()?;
    // Only so that nothing is left of it when it is closed.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Files dropped under Wayland, where the window itself does not hear of it.
#[cfg(target_os = "linux")]
pub(super) fn drops() -> Task<Msg> {
    let (tx, drops) = iced::futures::channel::mpsc::unbounded();
    system::on_drop(move |d| {
        let _ = tx.unbounded_send(d);
    });
    Task::run(drops, |d| Msg::Dropped(system::files(&d.uris), Point::new(d.x as f32, d.y as f32)))
}

#[cfg(not(target_os = "linux"))]
pub(super) fn drops() -> Task<Msg> {
    Task::none()
}

/// On a Mac Cmd does what Strg does elsewhere; Ctrl does it, too.
pub(super) fn mods_as_elsewhere(mut m: Modifiers) -> Modifiers {
    if cfg!(target_os = "macos") && m.logo() {
        m.remove(Modifiers::LOGO);
        m.insert(Modifiers::CTRL);
    }
    m
}

/// The same for whole events. Besides, a Mac has the names of two keys the other way round: the one left of 1 and
/// the one left of Y.
pub(super) fn as_elsewhere(mut e: Event) -> Event {
    if !cfg!(target_os = "macos") {
        return e;
    }
    match &mut e {
        Event::ModifiersChanged(m) => *m = mods_as_elsewhere(*m),
        Event::KeyPressed { modifiers, physical_key, .. } => {
            *modifiers = mods_as_elsewhere(*modifiers);
            *physical_key = match *physical_key {
                Physical::Code(Code::IntlBackslash) => Physical::Code(Code::Backquote),
                Physical::Code(Code::Backquote) => Physical::Code(Code::IntlBackslash),
                other => other,
            };
        }
        Event::KeyReleased { modifiers, .. } => *modifiers = mods_as_elsewhere(*modifiers),
    }
    e
}

fn sign(k: &Key) -> Option<char> {
    match k {
        Key::Character(c) => c.chars().next(),
        _ => None,
    }
}

impl App {
    /// What a key means: `evdev` is its place, and (without Shift, with it, text) what the window says about it.
    pub(super) fn meaning(
        &mut self,
        evdev: u32,
        mods: Mods,
        (key, shifted, text): (&Key, &Key, Option<&str>),
    ) -> Press {
        // Tests press places on the Austrian keyboard.
        if cfg!(target_os = "linux") || self.system.is_none() {
            self.look_at_keyboard();
            return self.keyboard.press(evdev, mods);
        }
        self.keyboard.typed(evdev, Typed { base: sign(key), shifted: sign(shifted), text }, mods)
    }

    #[cfg(not(target_os = "linux"))]
    fn look_at_keyboard(&mut self) {}

    /// Before each key: the user may have switched to another layout or keyboard.
    #[cfg(target_os = "linux")]
    fn look_at_keyboard(&mut self) {
        use hypatia_keymap::Keyboard;
        let Some((is, group)) = self.system.as_mut().and_then(system::Clipboard::keyboard) else {
            return;
        };
        let from = match &is {
            system::Keyboard::Keymap(_, version) => Layout::Version(*version),
            system::Keyboard::Names(names) => Layout::Names(names.clone()),
        };
        if self.layout.as_ref() != Some(&from) {
            let new = match &is {
                system::Keyboard::Keymap(text, _) => Keyboard::described(text),
                system::Keyboard::Names([rules, model, layout, variant, options]) => {
                    Keyboard::named(rules, model, layout, variant, options)
                }
            };
            // Also if it cannot be read, else every key would try again.
            self.layout = Some(from);
            if let Some(new) = new {
                self.keyboard = new;
            }
        }
        self.keyboard.switch(group);
    }

    /// Strg+N, a window of its own.
    pub(super) fn new_window(&mut self) {
        self.status = match open_window(None) {
            Ok(()) => "Neues Arbeitsblatt in einem neuen Fenster.".into(),
            Err(e) => format!("Kein neues Fenster: {e}"),
        };
    }

    /// The worksheet chosen with Strg+O, in a window of its own.
    pub(super) fn open_other(&mut self, path: &Path) {
        self.status = match open_window(Some(path)) {
            Ok(()) => format!("Geöffnet: {}", super::short(path)),
            Err(e) => format!("Nicht geöffnet: {e}"),
        };
    }

    /// What other programs get of `clip`. Before anything is cut: the picture shows it in its place.
    pub(super) fn for_programs(&self, clip: &Clip) -> system::Contents {
        let own = |kind: u8, regions: Vec<Region>| {
            let file = self.sheet.file_of(regions)?;
            Some((OWN.to_owned(), [&[kind][..], &file].concat().into()))
        };
        match clip {
            Clip::Expr(_, text) => system::text(text),
            Clip::Text(t, end) => {
                let mut region = self.sheet.new_formula();
                region.content = Content::Text(Text { part: None, ..t.clone() });
                let mut all = system::text(&plain(t, *end));
                all.extend(own(if *end { TEXT_WITH_END } else { TEXT }, vec![region]));
                all
            }
            Clip::Regions(regions) => {
                let texts: Option<Vec<_>> = regions
                    .iter()
                    .map(|r| match &r.content {
                        Content::Text(t) => Some(plain(t, false)),
                        _ => None,
                    })
                    .collect();
                let mut all: system::Contents = own(REGIONS, regions.clone()).into_iter().collect();
                if let Some(texts) = texts {
                    all.extend(system::text(&texts.join("\n")));
                } else if let Some((pix, scale)) = self.sheet.picture_of(&self.selected, FINE) {
                    let per_inch = 96.0 * scale;
                    let png = render::png(&pix, per_inch);
                    all.extend(png.map(|b| (system::PICTURES[0].to_owned(), b.into())));
                    let bmp = render::bmp(&pix, per_inch);
                    all.push((system::PICTURES[1].to_owned(), bmp.into()));
                }
                all
            }
        }
    }

    /// Keep `clip` for pasting it here, and give it to the system's clipboard.
    pub(super) fn put_on_clipboard(&mut self, clip: Clip) {
        if self.system.is_some() {
            let contents = self.for_programs(&clip);
            let worked = self.system.as_mut().is_some_and(|s| s.offer(contents));
            self.only_here = !worked;
            if !worked {
                self.status =
                    "Nur in Hypatia kopiert.\nDie Zwischenablage ist nicht erreichbar.".into();
            }
        }
        self.clipboard = Some(clip);
    }

    /// What another program has copied since; `None` if what was copied here is still the last.
    pub(super) fn copied_elsewhere(&mut self) -> Option<Foreign> {
        let system = self.system.as_mut()?;
        if self.only_here || system.is_ours() {
            return None;
        }
        let kinds = system.kinds();
        if kinds.iter().any(|k| k == OWN)
            && let Some(clip) = system.read(OWN, MOST).and_then(|b| self.clip_from(b))
        {
            return Some(Foreign::Clip(clip));
        }
        let system = self.system.as_mut()?;
        // A picture copied in a file manager, which also offers its name as a text.
        if kinds.iter().any(|k| k == system::FILES)
            && let [path] = system.files(&kinds, MOST_TEXT).as_slice()
            && is_picture(path)
            && let Ok(bytes) = files::read_at_most(path, hypatia_mcdx::MAX_ENTRY_BYTES)
        {
            return Some(Foreign::Picture(bytes));
        }
        // Text first if there is both, as in Mathcad.
        if let Some(bytes) = system.read_first(&system::TEXT, &kinds, MOST_TEXT) {
            return Some(self.foreign_text(&String::from_utf8_lossy(&bytes)));
        }
        if let Some(bytes) = system.read_first(&system::PICTURES, &kinds, MOST) {
            return Some(Foreign::Picture(bytes));
        }
        Some(Foreign::Nothing(if kinds.is_empty() {
            "Die Zwischenablage ist leer."
        } else {
            "Das kann Hypatia nicht einfügen.\nEs gehen Texte bis 1 MB und Bilder (PNG, JPEG, BMP, GIF)."
        }))
    }

    pub(super) fn foreign_text(&self, s: &str) -> Foreign {
        let s = s.trim_end_matches('\0');
        // The end of the last line makes no line of its own on paper (as recorded).
        let end = if s.ends_with("\r\n") { 2 } else { usize::from(s.ends_with('\n')) };
        match &s[..s.len() - if self.writing.is_none() { end } else { 0 }] {
            "" => Foreign::Nothing("Die Zwischenablage ist leer."),
            s => Foreign::Clip(Clip::Text(text_from(s), false)),
        }
    }

    /// From another window of Hypatia.
    pub(super) fn clip_from(&mut self, mut bytes: Vec<u8>) -> Option<Clip> {
        let kind = *bytes.first()?;
        let mut regions = self.sheet.regions_from(bytes.split_off(1))?;
        match kind {
            REGIONS if !regions.is_empty() => Some(Clip::Regions(regions)),
            TEXT | TEXT_WITH_END => match regions.pop()?.content {
                Content::Text(t) => Some(Clip::Text(t, kind == TEXT_WITH_END)),
                _ => None,
            },
            _ => None,
        }
    }

    /// A picture of another program goes to the crosshair and is selected, as in Mathcad.
    pub(super) fn paste_picture(&mut self, bytes: Vec<u8>) {
        if self.writing.is_some() {
            self.status = "Hier gehen nur Text und Formeln.".into();
        } else if self.editing.is_some() {
            self.status = "In eine Formel passt kein Bild.".into();
        } else if let Some(at) = self.crosshair
            && let Some(region) = self.put_picture(at, Ok(render::without_bmp(bytes)))
        {
            self.framed = None;
            self.selected = vec![region];
            self.placed = true;
        }
    }

    /// A new picture with its upper left corner at `at`. Returns its region, or says why not.
    pub(super) fn put_picture(
        &mut self,
        at: (f32, f32),
        file: Result<Vec<u8>, String>,
    ) -> Option<usize> {
        let regions = self.sheet.regions();
        match file.and_then(|bytes| self.sheet.add_picture(at.0, at.1, bytes)) {
            Ok(region) => {
                self.push_step(regions, Focus::Crosshair(at), None);
                self.frame_picture(region);
                self.changed = true;
                self.status.clear();
                self.prune();
                Some(region)
            }
            Err(e) => {
                self.status = format!("Bild nicht eingefügt: {e}");
                None
            }
        }
    }

    /// Files dropped at a point of the window: worksheets open in windows of their own, pictures are put
    /// where they were dropped, one below the other (Mathcad takes only worksheets).
    pub(super) fn dropped(&mut self, paths: &[PathBuf], at: Point) {
        let mut said = vec![];
        for path in paths.iter().filter(|p| is_worksheet(p)) {
            said.push(match open_window(Some(path)) {
                Ok(()) => format!("Neues Fenster: {}", short(path)),
                Err(e) => format!("Nicht geöffnet: {e}\n{}", path.display()),
            });
        }
        let mut pictures = paths.iter().filter(|p| is_picture(p)).peekable();
        if pictures.peek().is_some() {
            self.finish();
            self.selected.clear();
            self.go_to_zone((Zone::Sheet, 0));
            let (x, y) = self.to_page(Point::new(at.x, (at.y - self.top()).max(0.0)));
            let mut place = self.sheet.paper().snap(x, y);
            self.placed = true;
            for path in pictures {
                let file = files::read_at_most(path, hypatia_mcdx::MAX_ENTRY_BYTES);
                match self.put_picture(place, file.map_err(|e| e.to_string())) {
                    Some(region) => {
                        if let Some(p) = self.sheet.part_of(region) {
                            let paper = self.sheet.paper();
                            place.1 = paper.line_after(p.y + p.height - paper.top);
                        }
                    }
                    None => said.push(std::mem::take(&mut self.status)),
                }
            }
        }
        if let Some(path) = paths.iter().find(|p| !is_worksheet(p) && !is_picture(p)) {
            said.push(format!(
                "Nur Arbeitsblätter und Bilder gehen.\n{} ist keines davon.",
                path.display()
            ));
        }
        // The last one says what went wrong, if something did.
        if let Some(s) = said.pop() {
            self.status = s;
        }
    }

    /// Print in the background: the printer's program may take its time.
    pub(super) fn send_to_printer(&mut self, pdf: Vec<u8>) {
        let (tx, rx) = iced::futures::channel::oneshot::channel();
        let title = self.name.clone();
        std::thread::spawn(move || tx.send(crate::pdf::print(&pdf, &title)));
        self.status = "Wird zum Drucker geschickt …".into();
        self.later = Some(Task::perform(rx, |answer| {
            Msg::Printed(answer.unwrap_or_else(|_| Err("abgebrochen".into())))
        }));
    }
}

/// The formula Mathcad makes of a text that is pasted into a formula.
pub(super) fn formula_of(t: &Text) -> Option<Expr> {
    if let ([one], [f]) = (t.paragraphs.as_slice(), t.formulas.as_slice())
        && one.trim() == "\u{FFFC}"
        && let Content::Math(m) = &f.content
    {
        return Some(m.expr.clone());
    }
    hypatia_model::formula_from_text(&plain(t, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::GRID;
    use hypatia_edit::Command;
    use iced::keyboard::{Modifiers, key::Named};

    const NONE: Modifiers = Modifiers::empty();

    /// None of these windows has the system's clipboard.
    fn app(name: &str) -> App {
        let dir =
            std::env::temp_dir().join(format!("hypatia-programs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = App::with_recovery(None, dir.join("recovery.mcdx")).0;
        assert!(a.system.is_none());
        a
    }

    fn at(a: &mut App, line: f32) {
        a.finish();
        a.selected.clear();
        a.crosshair = Some((GRID, line * GRID));
    }

    fn typ(a: &mut App, s: &str) {
        a.edit(s.chars().map(Command::Char).collect());
    }

    /// The formulas and texts of the sheet.
    fn all(a: &App) -> Vec<String> {
        let show = |r: &Region| match &r.content {
            Content::Math(m) => m.expr.to_string(),
            Content::Text(t) => {
                format!("{}{:?}", if t.block { "block " } else { "" }, t.paragraphs)
            }
            Content::Picture(p) => {
                format!("{} {:.0}x{:.0}", p.part, p.display_width, p.display_height)
            }
            _ => "?".into(),
        };
        a.sheet.worksheet.regions.iter().map(show).collect()
    }

    fn format<'a>(c: &'a system::Contents, kind: &str) -> Option<&'a [u8]> {
        c.iter().find(|(k, _)| k == kind).map(|(_, b)| &b[..])
    }

    fn plain_of(c: &system::Contents) -> Option<String> {
        format(c, system::TEXT[0]).map(|b| String::from_utf8(b.to_vec()).unwrap())
    }

    fn paste_text(a: &mut App, s: &str) {
        let foreign = a.foreign_text(s);
        a.paste_from(Some(foreign));
    }

    #[test]
    fn other_programs_get_formulas_with_their_results() {
        let mut a = app("results");
        for (i, (typed, want)) in [
            ("a+1", "(+ a 1)"),
            ("2*3=", "(= (* 2 3) (@RSCALE 6 @RPLACEHOLDER))"),
            ("1-3=", "(= (- 1 3) (@RSCALE (@NEG 2) @RPLACEHOLDER))"),
            ("-10^20=", "(= (@NEG (^ 10 20)) (@RSCALE (* (@NEG 1) (^ 10 20)) @RPLACEHOLDER))"),
            ("1+2i=", "(= (+ 1 2i) (@RSCALE (+ 1 2i) @RPLACEHOLDER))"),
            ("2/0=", "(= (/ 2 0) (@RSCALE @RESULT @RPLACEHOLDER))"),
        ]
        .into_iter()
        .enumerate()
        {
            at(&mut a, 3.0 + 3.0 * i as f32);
            typ(&mut a, typed);
            a.edit(vec![Command::SelectAll]);
            a.copy(false);
            let clip = a.clipboard.take().unwrap();
            assert_eq!(plain_of(&a.for_programs(&clip)).as_deref(), Some(want), "{typed}");
        }
    }

    #[test]
    fn regions_go_to_another_window_with_their_pictures() {
        let (mut a, mut b) = (app("from"), app("to"));
        at(&mut a, 3.0);
        typ(&mut a, "x+1");
        a.finish();
        let png = render::png(&render::page(100, 60).unwrap(), 96.0).unwrap();
        a.put_picture((GRID, 6.0 * GRID), Ok(png.clone())).unwrap();
        a.finish();
        a.selected = vec![0, 1];
        a.copy(false);
        let clip = a.clipboard.take().unwrap();
        let given = a.for_programs(&clip);
        // For the others a picture, no text.
        assert_eq!(plain_of(&given), None);
        for kind in &system::PICTURES[..2] {
            let (x, _) = render::resolution(format(&given, kind).unwrap());
            assert!((x - 192.0).abs() < 0.1, "{kind} {x}");
        }
        let clip = b.clip_from(format(&given, OWN).unwrap().to_vec()).unwrap();
        at(&mut b, 3.0);
        b.paste_from(Some(Foreign::Clip(clip)));
        let there = all(&b);
        assert_eq!((there.len(), there[0].as_str()), (2, "x + 1"));
        assert!(there[1].ends_with(".png 100x60"), "{}", there[1]);
        b.undo_regions();
        assert!(all(&b).is_empty());
        for broken in [vec![], vec![0], vec![7, 1, 2], b"\0PK\x03\x04 nothing".to_vec()] {
            assert!(b.clip_from(broken).is_none());
        }
    }

    #[test]
    fn texts_of_other_programs_go_on_paper_into_texts_and_formulas() {
        let mut a = app("texts");
        at(&mut a, 3.0);
        paste_text(&mut a, "eine Zeile\r\n\0");
        at(&mut a, 6.0);
        paste_text(&mut a, "eins\r\nzw\u{7}ei\u{FFFC}\n\ndrei");
        assert_eq!(
            all(&a),
            [r#"["eine Zeile"]"#, r#"block ["eins", "zwei", "", "drei"]"#],
            "control characters are left out"
        );
        // In a text the end of the line counts.
        a.write_whole(&text_from("!"), false);
        paste_text(&mut a, "vier\n");
        assert_eq!(all(&a)[1], r#"block ["eins", "zwei", "", "drei!vier", ""]"#);
        at(&mut a, 20.0);
        typ(&mut a, "q+");
        paste_text(&mut a, "(* 2 (@NEG x))\n");
        assert_eq!(all(&a)[2], "q + 2*-x");
        // Nothing to paste changes nothing.
        at(&mut a, 25.0);
        paste_text(&mut a, "\n");
        assert_eq!((all(&a).len(), a.status.is_empty()), (3, false));
    }

    #[test]
    fn a_foreign_picture_is_pasted_as_png_and_undone() {
        let mut a = app("picture");
        let page = render::page(100, 60).unwrap();
        at(&mut a, 3.0);
        a.paste_from(Some(Foreign::Picture(render::bmp(&page, 192.0))));
        assert_eq!(a.selected, [0]);
        let there = all(&a);
        assert!(there[0].ends_with(".png 50x30"), "{}", there[0]);
        a.undo_regions();
        assert!(all(&a).is_empty());
        // Broken files and places where no picture fits.
        at(&mut a, 3.0);
        a.paste_from(Some(Foreign::Picture(b"BM nothing".to_vec())));
        assert!(all(&a).is_empty() && a.status.starts_with("Bild nicht eingefügt"));
        typ(&mut a, "x");
        a.paste_from(Some(Foreign::Picture(render::bmp(&page, 96.0))));
        assert_eq!(all(&a), ["x"]);
    }

    #[test]
    fn dropped_pictures_go_below_each_other_and_other_files_are_refused() {
        let mut a = app("dropped");
        let dir = std::env::temp_dir().join(format!("hypatia-dropped-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = render::png(&render::page(100, 60).unwrap(), 96.0).unwrap();
        let paths = ["a.png", "b.PNG", "c.txt"].map(|n| dir.join(n));
        paths.iter().for_each(|p| std::fs::write(p, &png).unwrap());
        a.dropped(&paths, Point::new(300.0, 300.0));
        let tops: Vec<f64> = a.sheet.worksheet.regions.iter().map(|r| r.frame.top).collect();
        assert!(tops.len() == 2 && tops[1] >= tops[0] + 60.0, "{tops:?}");
        assert!(a.status.contains("c.txt"), "{}", a.status);
        a.undo_regions();
        a.undo_regions();
        assert!(all(&a).is_empty());
        a.dropped(&[dir.join("missing.png")], Point::new(300.0, 300.0));
        assert!(all(&a).is_empty() && a.status.starts_with("Bild nicht eingefügt"));
    }

    #[test]
    fn a_selection_in_a_text_is_left_from_its_near_end() {
        for (key, want) in [
            (Named::Home, r#"["abc", "qdefg", "hij"]"#),
            (Named::End, r#"["abc", "defg", "hijq"]"#),
            (Named::ArrowUp, r#"["aqbc", "defg", "hij"]"#),
        ] {
            for forwards in [true, false] {
                let mut a = app("ends");
                at(&mut a, 3.0);
                paste_text(&mut a, "abc\ndefg\nhij");
                // From behind the `d` to behind the `h`.
                let (from, to) = if forwards { (5, 10) } else { (10, 5) };
                let w = a.writing.as_mut().unwrap();
                w.editor.go(from, false);
                w.editor.go(to, true);
                a.named(key, NONE);
                a.write_whole(&text_from("q"), false);
                assert_eq!(all(&a), [format!("block {want}")], "{key:?} {forwards}");
            }
        }
    }
}
