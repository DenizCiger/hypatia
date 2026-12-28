#[cfg(target_os = "linux")]
use crate::system::System;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Right Alt, to be tracked from its own key events.
    pub altgr: bool,
}

/// A Ctrl shortcut as the German table names it: `#` without Shift is `Strg+#`. On another keyboard it is the
/// key that types this sign there, so on a US one Ctrl+Shift+3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub base: char,
    pub shift: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    Shortcut(Shortcut),
    Text(String),
    /// A dead key waiting for the next one.
    Dead(char),
    Nothing,
}

/// What a key types; `dead`: an accent that waits for the next key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sign {
    pub c: char,
    pub dead: bool,
}

/// What the window says about a key, for systems that work this out by themselves (Windows, macOS).
#[derive(Debug, Clone, Copy, Default)]
pub struct Typed<'a> {
    /// The sign without any of Shift, Ctrl and Alt, and the one with Shift. `None` for an accent.
    pub base: Option<char>,
    pub shifted: Option<char>,
    /// What came out of it, an accent before it included.
    pub text: Option<&'a str>,
}

#[derive(Default)]
pub struct Keyboard {
    /// The user's, where the system describes it; else the Austrian one below.
    #[cfg(target_os = "linux")]
    system: Option<System>,
    pending: Option<char>,
}

/// An accent only the system knows.
const SOME_ACCENT: char = '◌';

/// The digits of the number pad and its decimal sign; with Num Lock they are the second level.
fn on_number_pad(evdev: u32) -> bool {
    matches!(evdev, 71..=73 | 75..=77 | 79..=83)
}

impl Keyboard {
    pub fn austrian() -> Self {
        Self::default()
    }

    /// The keyboard of an X server, by the names it was set with. Several layouts stand with commas.
    #[cfg(target_os = "linux")]
    pub fn named(
        rules: &str,
        model: &str,
        layout: &str,
        variant: &str,
        options: &str,
    ) -> Option<Self> {
        let system = Some(System::named(rules, model, layout, variant, options)?);
        Some(Self { system, pending: None })
    }

    /// The keyboard as a Wayland compositor describes it.
    #[cfg(target_os = "linux")]
    pub fn described(keymap: &str) -> Option<Self> {
        Some(Self { system: Some(System::described(keymap)?), pending: None })
    }

    /// Switch to another of its layouts.
    #[cfg(target_os = "linux")]
    pub fn switch(&mut self, group: u32) {
        if let Some(s) = &mut self.system {
            s.group = group;
        }
    }

    fn sign(&self, evdev: u32, level: u32) -> Option<Sign> {
        #[cfg(target_os = "linux")]
        if let Some(s) = &self.system {
            return s.sign(evdev, level);
        }
        austrian(evdev, level)
    }

    /// The shortcut of the German table for Ctrl and this key. What counts is what the key types: `+` with
    /// Shift is `Strg++` where `+` needs Shift. A shifted letter or digit is always that with Shift, unless
    /// what it types is a shortcut itself.
    fn shortcut(base: Option<char>, shifted: Option<char>, shift: bool) -> Press {
        let Some(base) = base else { return Press::Nothing };
        if shift && let Some(typed) = shifted.filter(|c| !c.is_alphabetic()) {
            let all = [(typed, false), (base, true), (typed, true)];
            let known = all
                .map(|(base, shift)| Shortcut { base, shift })
                .into_iter()
                .find(|s| crate::command(s).is_some());
            return Press::Shortcut(known.unwrap_or(Shortcut { base, shift }));
        }
        Press::Shortcut(Shortcut { base, shift })
    }

    /// `evdev` is the kernel's key code (30 is the key right of caps lock).
    pub fn press(&mut self, evdev: u32, m: Mods) -> Press {
        // Windows treats Ctrl+Alt as AltGr, and Mathcad's documentation relies on it.
        let level3 = m.altgr || (m.ctrl && m.alt);
        if m.ctrl && !level3 {
            self.pending = None;
            let sign = |level| self.sign(evdev, level).map(|s| s.c);
            return Self::shortcut(sign(0), sign(1), m.shift);
        }
        let level =
            if on_number_pad(evdev) { 1 } else { u32::from(m.shift) + 2 * u32::from(level3) };
        let Some(Sign { c, dead }) = self.sign(evdev, level) else { return Press::Nothing };
        if dead {
            let d = c;
            // Twice types the bare accent.
            if self.pending.take() == Some(d) {
                return Press::Text(d.to_string());
            }
            self.pending = Some(d);
            return Press::Dead(d);
        }
        Press::Text(match self.pending.take() {
            Some(d) => combine(d, c),
            None => c.to_string(),
        })
    }

    /// The same where the system says what was typed.
    pub fn typed(&mut self, evdev: u32, typed: Typed, m: Mods) -> Press {
        self.typed_on(cfg!(target_os = "macos"), evdev, typed, m)
    }

    /// `alone`: the window tells an accent and the letter after it one by one (macOS), so they are put together
    /// here, as far as the accent is where the Austrian keyboard has it.
    fn typed_on(&mut self, alone: bool, evdev: u32, typed: Typed, m: Mods) -> Press {
        if m.ctrl && !m.altgr && !m.alt {
            self.pending = None;
            // An accent alone is told without its sign.
            let sign = |level| self.sign(evdev, level).filter(|s| s.dead).map(|s| s.c);
            let base = typed.base.or_else(|| sign(0));
            return Self::shortcut(base, typed.shifted.or_else(|| sign(1)), m.shift);
        }
        match typed.text.map(|t| t.replace(char::is_control, "")).filter(|t| !t.is_empty()) {
            Some(t) => {
                let accent = self.pending.take().filter(|d| alone && *d != SOME_ACCENT);
                let mut signs = t.chars();
                Press::Text(match (accent, signs.next(), signs.next()) {
                    (Some(d), Some(c), None) => combine(d, c),
                    _ => t,
                })
            }
            None if typed.shifted.is_none() => {
                // Without Shift a Mac says what the key has on it. With it, only its place tells.
                let own = typed.base.filter(|c| "^´`~¨".contains(*c) && !m.shift && !m.altgr);
                let place = || self.sign(evdev, u32::from(m.shift)).filter(|s| s.dead).map(|s| s.c);
                let d = own.or_else(place).filter(|_| alone).unwrap_or(SOME_ACCENT);
                // Twice types the bare accent.
                if self.pending.take() == Some(d) && d != SOME_ACCENT {
                    return Press::Text(d.to_string());
                }
                self.pending = Some(d);
                Press::Dead(d)
            }
            None => Press::Nothing,
        }
    }

    /// An accent key was pressed and waits for the next one: `^` and a space is the sign itself.
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// Forget a half-typed accent. Returns whether there was one: a key such as Backspace or an arrow
    /// then does nothing else (recorded).
    pub fn drop_accent(&mut self) -> bool {
        self.pending.take().is_some()
    }

    pub fn reset(&mut self) {
        self.pending = None;
    }
}

/// The Austrian keyboard, which is the German one: what each key types alone, with Shift, with AltGr and with
/// both. `◌` marks an accent. The number pad is as with Shift, see `press`.
#[rustfmt::skip]
const AUSTRIAN: [(u32, [&str; 4]); 64] = [
    (2, ["1", "!", "¹", "¡"]),
    (3, ["2", "\"", "²", "⅛"]),
    (4, ["3", "§", "³", "£"]),
    (5, ["4", "$", "¼", "¤"]),
    (6, ["5", "%", "½", "⅜"]),
    (7, ["6", "&", "¬", "⅝"]),
    (8, ["7", "/", "{", "⅞"]),
    (9, ["8", "(", "[", "™"]),
    (10, ["9", ")", "]", "±"]),
    (11, ["0", "=", "}", "°"]),
    (12, ["ß", "?", "\\", "¿"]),
    (13, ["◌´", "◌`", "", ""]),
    (16, ["q", "Q", "@", "Ω"]),
    (17, ["w", "W", "ſ", "§"]),
    (18, ["e", "E", "€", "€"]),
    (19, ["r", "R", "¶", "®"]),
    (20, ["t", "T", "ŧ", "Ŧ"]),
    (21, ["z", "Z", "←", "¥"]),
    (22, ["u", "U", "↓", "↑"]),
    (23, ["i", "I", "→", "ı"]),
    (24, ["o", "O", "ø", "Ø"]),
    (25, ["p", "P", "þ", "Þ"]),
    (26, ["ü", "Ü", "◌¨", ""]),
    (27, ["+", "*", "~", "¯"]),
    (30, ["a", "A", "æ", "Æ"]),
    (31, ["s", "S", "ſ", "ẞ"]),
    (32, ["d", "D", "ð", "Ð"]),
    (33, ["f", "F", "đ", "ª"]),
    (34, ["g", "G", "ŋ", "Ŋ"]),
    (35, ["h", "H", "ħ", "Ħ"]),
    (36, ["j", "J", "", ""]),
    (37, ["k", "K", "ĸ", "&"]),
    (38, ["l", "L", "ł", "Ł"]),
    (39, ["ö", "Ö", "", ""]),
    (40, ["ä", "Ä", "◌^", ""]),
    (41, ["◌^", "°", "′", "″"]),
    (43, ["#", "'", "’", ""]),
    (44, ["y", "Y", "»", "›"]),
    (45, ["x", "X", "«", "‹"]),
    (46, ["c", "C", "¢", "©"]),
    (47, ["v", "V", "„", "‚"]),
    (48, ["b", "B", "“", "‘"]),
    (49, ["n", "N", "”", "’"]),
    (50, ["m", "M", "µ", "º"]),
    (51, [",", ";", "·", "×"]),
    (52, [".", ":", "…", "÷"]),
    (53, ["-", "_", "–", "—"]),
    (55, ["*", "*", "*", "*"]),
    (57, [" ", "", "", ""]),
    (71, ["", "7", "", ""]),
    (72, ["", "8", "", ""]),
    (73, ["", "9", "", ""]),
    (74, ["-", "-", "-", "-"]),
    (75, ["", "4", "", ""]),
    (76, ["", "5", "", ""]),
    (77, ["", "6", "", ""]),
    (78, ["+", "+", "+", "+"]),
    (79, ["", "1", "", ""]),
    (80, ["", "2", "", ""]),
    (81, ["", "3", "", ""]),
    (82, ["", "0", "", ""]),
    (83, ["", ",", "", ""]),
    (86, ["<", ">", "|", ""]),
    (98, ["/", "/", "/", "/"]),
];

fn austrian(evdev: u32, level: u32) -> Option<Sign> {
    let (_, levels) = AUSTRIAN.iter().find(|(key, _)| *key == evdev)?;
    let s = levels.get(level as usize)?;
    let accent = s.strip_prefix(SOME_ACCENT);
    Some(Sign { c: accent.unwrap_or(s).chars().next()?, dead: accent.is_some() })
}

/// As on Windows: accent and vowel combine, accent and space is the accent, else both are typed.
fn combine(d: char, c: char) -> String {
    const CIRCUMFLEX: (&str, &str) = ("aeiouAEIOU", "âêîôûÂÊÎÔÛ");
    const ACUTE: (&str, &str) = ("aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ");
    const GRAVE: (&str, &str) = ("aeiouAEIOU", "àèìòùÀÈÌÒÙ");
    const TILDE: (&str, &str) = ("anoANO", "ãñõÃÑÕ");
    const DIAERESIS: (&str, &str) = ("aeiouyAEIOU", "äëïöüÿÄËÏÖÜ");
    let (from, to) = match d {
        '^' => CIRCUMFLEX,
        '´' => ACUTE,
        '~' => TILDE,
        '¨' => DIAERESIS,
        _ => GRAVE,
    };
    if c == ' ' {
        return d.to_string();
    }
    match from.chars().position(|x| x == c).and_then(|i| to.chars().nth(i)) {
        Some(x) => x.to_string(),
        None => format!("{d}{c}"),
    }
}

/// The key and modifiers that type `c` on an Austrian keyboard, for tests and key hints.
/// Accents need a following space.
pub fn position(c: char) -> Option<(u32, Mods)> {
    for level in 0..4 {
        for evdev in (2..=13).chain(16..=27).chain(30..=41).chain(43..=53).chain([57, 86]) {
            if austrian(evdev, level).is_some_and(|s| s.c == c) {
                let mods = Mods { shift: level % 2 == 1, altgr: level >= 2, ..Mods::default() };
                return Some((evdev, mods));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    const CTRL: Mods = Mods { ctrl: true, shift: false, alt: false, altgr: false };
    const NONE: Mods = Mods { ctrl: false, shift: false, alt: false, altgr: false };

    fn sc(base: char, shift: bool) -> Press {
        Press::Shortcut(Shortcut { base, shift })
    }
    fn text(s: &str) -> Press {
        Press::Text(s.into())
    }

    #[test]
    fn shortcuts_by_physical_key() {
        let mut k = Keyboard::austrian();
        let shift = Mods { shift: true, ..CTRL };
        // (evdev code, US keycap): ] = [ - \ / y
        assert_eq!(k.press(27, CTRL), sc('+', false));
        assert_eq!(k.press(13, CTRL), sc('´', false));
        assert_eq!(k.press(26, CTRL), sc('ü', false));
        assert_eq!(k.press(12, CTRL), sc('ß', false));
        assert_eq!(k.press(43, CTRL), sc('#', false));
        assert_eq!(k.press(53, CTRL), sc('-', false));
        assert_eq!(k.press(21, CTRL), sc('z', false));
        assert_eq!(k.press(9, shift), sc('8', true));
        assert_eq!(k.press(39, shift), sc('ö', true));
        assert_eq!(k.press(41, shift), sc('^', true));
    }

    #[cfg(target_os = "linux")]
    fn us() -> Keyboard {
        Keyboard::named("evdev", "pc105", "us", "", "").unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_shortcut_is_the_key_that_types_its_sign() {
        let mut k = us();
        let shift = Mods { shift: true, ..CTRL };
        // Strg+# is Ctrl+Shift+3, not the key where # is on a German keyboard.
        assert_eq!(k.press(4, shift), sc('#', false));
        assert_ne!(k.press(43, CTRL), sc('#', false));
        // Strg++, Strg+-, Strg+.
        assert_eq!(k.press(13, shift), sc('+', false));
        assert_eq!(k.press(12, CTRL), sc('-', false));
        assert_eq!(k.press(52, CTRL), sc('.', false));
        // Letters where they are printed: undo is the key Z, redo the key Y.
        assert_eq!(k.press(44, CTRL), sc('z', false));
        assert_eq!(k.press(21, CTRL), sc('y', false));
        assert_eq!(k.press(23, shift), sc('i', true));
        assert_eq!(k.press(5, shift), sc('4', true));
        // The French keyboard types digits with Shift.
        let mut k = Keyboard::named("evdev", "pc105", "fr", "", "").unwrap();
        assert_eq!(k.press(3, shift), sc('2', false));
        assert_eq!(k.press(5, shift), sc('4', true));
    }

    #[test]
    fn every_german_shortcut_stays_where_it_was() {
        let mut k = Keyboard::austrian();
        for evdev in (2..=13).chain(16..=27).chain(30..=41).chain(43..=53) {
            for shift in [false, true] {
                let base = k.sign(evdev, 0).unwrap().c;
                assert_eq!(k.press(evdev, Mods { shift, ..CTRL }), sc(base, shift));
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn text_is_what_is_printed_on_the_keys() {
        let mut k = us();
        let shift = Mods { shift: true, ..NONE };
        let typed: Vec<_> =
            [(39, shift), (13, NONE), (53, NONE), (9, shift), (7, shift), (44, NONE)]
                .into_iter()
                .map(|(key, m)| k.press(key, m))
                .collect();
        assert_eq!(typed, [":", "=", "/", "*", "^", "z"].map(text));
        // Two layouts, and the other one switched on.
        let mut k = Keyboard::named("evdev", "pc105", "us,at", "", "").unwrap();
        assert_eq!(k.press(44, NONE), text("z"));
        k.switch(1);
        assert_eq!(k.press(44, NONE), text("y"));
        assert_eq!(k.press(41, NONE), Press::Dead('^'));
        assert_eq!(k.press(3, NONE), text("^2"));
        // As a compositor sends it.
        let sent = k.system.unwrap().text();
        let mut k = Keyboard::described(&sent).unwrap();
        k.switch(1);
        assert_eq!(k.press(27, NONE), text("+"));
        assert!(Keyboard::described("nonsense").is_none());
    }

    #[test]
    fn the_number_pad_types_digits() {
        let mut k = Keyboard::austrian();
        let typed: Vec<_> = [82, 79, 71, 83, 78, 98].map(|key| k.press(key, NONE)).into();
        assert_eq!(typed, ["0", "1", "7", ",", "+", "/"].map(text));
        #[cfg(target_os = "linux")]
        assert_eq!(us().press(83, NONE), text("."));
    }

    #[test]
    fn altgr_and_the_iso_key() {
        let mut k = Keyboard::austrian();
        let altgr = Mods { altgr: true, ..NONE };
        assert_eq!(k.press(12, altgr), text("\\"));
        assert_eq!(k.press(12, Mods { alt: true, ..CTRL }), text("\\"));
        assert_eq!(k.press(86, altgr), text("|"));
        assert_eq!(k.press(86, NONE), text("<"));
        assert_eq!(k.press(86, Mods { shift: true, ..NONE }), text(">"));
    }

    /// The table is the keyboard Linux has under this name.
    #[test]
    #[cfg(target_os = "linux")]
    fn the_table_is_the_austrian_keyboard() {
        let system = Keyboard::named("evdev", "pc105", "at", "", "").unwrap();
        for (key, _) in AUSTRIAN {
            for level in 0..4 {
                assert_eq!(system.sign(key, level), austrian(key, level), "{key} {level}");
            }
        }
    }

    /// As Windows tells it.
    #[test]
    fn a_window_that_knows_what_was_typed() {
        let mut k = Keyboard::austrian();
        let key = |base, shifted, text| Typed { base, shifted, text };
        let shift = Mods { shift: true, ..CTRL };
        let altgr = Mods { altgr: true, ..NONE };
        // Ctrl+Shift+3 on a US keyboard, Ctrl+Shift+4, Strg+Ä
        assert_eq!(k.typed(4, key(Some('3'), Some('#'), None), shift), sc('#', false));
        assert_eq!(k.typed(5, key(Some('4'), Some('$'), None), shift), sc('4', true));
        assert_eq!(k.typed(40, key(Some('ä'), Some('ä'), Some("\u{1}")), CTRL), sc('ä', false));
        // An accent has no sign: Strg+Umschalt+^ is the norm.
        assert_eq!(k.typed(41, key(None, Some('°'), None), shift), sc('^', true));
        assert_eq!(k.typed(12, key(Some('ß'), Some('\\'), Some("\\")), altgr), text("\\"));
        assert_eq!(k.typed_on(false, 41, key(None, None, None), NONE), Press::Dead(SOME_ACCENT));
        assert!(k.waiting());
        assert_eq!(k.typed_on(false, 3, key(Some('2'), Some('2'), Some("^2")), NONE), text("^2"));
        assert!(!k.waiting());
        // A Mac tells both one by one.
        let accent = key(None, None, None);
        assert_eq!(k.typed_on(true, 41, accent, NONE), Press::Dead('^'));
        assert_eq!(k.typed_on(true, 3, key(Some('2'), Some('2'), Some("2")), NONE), text("^2"));
        assert_eq!(k.typed_on(true, 13, accent, NONE), Press::Dead('´'));
        assert_eq!(k.typed_on(true, 18, key(Some('e'), Some('e'), Some("e")), NONE), text("é"));
        assert_eq!(k.typed_on(true, 41, accent, NONE), Press::Dead('^'));
        assert_eq!(k.typed_on(true, 41, accent, NONE), text("^"));
        assert!(!k.waiting());
        // It says what is on the key, wherever that is.
        let accent = key(Some('^'), None, None);
        assert_eq!(k.typed_on(true, 86, accent, NONE), Press::Dead('^'));
        assert_eq!(k.typed_on(true, 3, key(Some('2'), Some('2'), Some("2")), NONE), text("^2"));
        let grave = key(Some('´'), None, None);
        assert_eq!(k.typed_on(true, 13, grave, Mods { shift: true, ..NONE }), Press::Dead('`'));
        assert_eq!(k.typed_on(true, 18, key(Some('e'), Some('e'), Some("e")), NONE), text("è"));
        assert_eq!(
            k.typed(14, key(Some('\u{8}'), Some('\u{8}'), Some("\u{8}")), NONE),
            Press::Nothing
        );
    }

    #[test]
    fn dead_keys() {
        let mut k = Keyboard::austrian();
        assert_eq!(k.press(41, NONE), Press::Dead('^'));
        assert!(k.waiting());
        assert_eq!(k.press(3, NONE), text("^2"));
        k.press(41, NONE);
        assert_eq!(k.press(57, NONE), text("^"));
        k.press(41, NONE);
        assert_eq!(k.press(41, NONE), text("^"));
        k.press(41, NONE);
        assert_eq!(k.press(30, NONE), text("â"));
        k.press(41, NONE);
        k.press(31, CTRL);
        assert_eq!(k.press(3, NONE), text("2"));
    }

    #[test]
    fn every_character_has_a_position() {
        for c in "abczyABZäöüÄÖÜß0129+-*/^()[]{}<>|\\=:;,.!?\"%&§$#'@~°_".chars() {
            assert!(position(c).is_some(), "{c}");
        }
    }
}
