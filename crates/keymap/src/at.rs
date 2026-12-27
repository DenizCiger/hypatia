use xkbcommon::xkb;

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

pub struct Keyboard {
    keymap: xkb::Keymap,
    /// Which of its layouts is switched on.
    group: u32,
    pending: Option<char>,
}

fn context() -> xkb::Context {
    xkb::Context::new(xkb::CONTEXT_NO_FLAGS)
}

/// The digits of the number pad and its decimal sign; with Num Lock they are the second level.
fn on_number_pad(evdev: u32) -> bool {
    matches!(evdev, 71..=73 | 75..=77 | 79..=83)
}

impl Keyboard {
    /// `None` if the system has no Austrian layout installed.
    pub fn austrian() -> Option<Self> {
        Self::named("evdev", "pc105", "at", "", "")
    }

    /// The keyboard of an X server, by the names it was set with. Several layouts stand with commas.
    pub fn named(
        rules: &str,
        model: &str,
        layout: &str,
        variant: &str,
        options: &str,
    ) -> Option<Self> {
        let flags = xkb::KEYMAP_COMPILE_NO_FLAGS;
        let options = Some(options.to_owned());
        let of =
            |ctx| xkb::Keymap::new_from_names(ctx, rules, model, layout, variant, options, flags);
        Some(Self { keymap: of(&context())?, group: 0, pending: None })
    }

    /// The keyboard as a Wayland compositor describes it.
    pub fn described(keymap: &str) -> Option<Self> {
        let (format, flags) = (xkb::KEYMAP_FORMAT_TEXT_V1, xkb::KEYMAP_COMPILE_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_string(&context(), keymap.to_owned(), format, flags)?;
        Some(Self { keymap, group: 0, pending: None })
    }

    /// Switch to another of its layouts.
    pub fn switch(&mut self, group: u32) {
        self.group = group;
    }

    fn sym(&self, evdev: u32, level: u32) -> Option<xkb::Keysym> {
        let key = xkb::Keycode::new(evdev + 8);
        // Some keys are the same in all layouts and have only one.
        let group = self.group % self.keymap.num_layouts_for_key(key).max(1);
        self.keymap.key_get_syms_by_level(key, group, level).first().copied()
    }

    /// What the key types at this level, also an accent alone.
    fn sign(&self, evdev: u32, level: u32) -> Option<char> {
        self.sym(evdev, level).and_then(|s| dead(s).or_else(|| printable(s)))
    }

    /// The shortcut of the German table for Ctrl and this key. What counts is what the key types: `+` with
    /// Shift is `Strg++` where `+` needs Shift. A shifted letter or digit is always that with Shift, unless
    /// what it types is a shortcut itself.
    fn shortcut(&self, evdev: u32, shift: bool) -> Option<Shortcut> {
        let base = self.sign(evdev, 0)?;
        if shift && let Some(typed) = self.sign(evdev, 1).filter(|c| !c.is_alphabetic()) {
            let all = [(typed, false), (base, true), (typed, true)];
            let known = all
                .map(|(base, shift)| Shortcut { base, shift })
                .into_iter()
                .find(|s| crate::command(s).is_some());
            return Some(known.unwrap_or(Shortcut { base, shift }));
        }
        Some(Shortcut { base, shift })
    }

    /// `evdev` is the kernel's key code (30 is the key right of caps lock).
    pub fn press(&mut self, evdev: u32, m: Mods) -> Press {
        // Windows treats Ctrl+Alt as AltGr, and Mathcad's documentation relies on it.
        let level3 = m.altgr || (m.ctrl && m.alt);
        if m.ctrl && !level3 {
            self.pending = None;
            return self.shortcut(evdev, m.shift).map_or(Press::Nothing, Press::Shortcut);
        }
        let level =
            if on_number_pad(evdev) { 1 } else { u32::from(m.shift) + 2 * u32::from(level3) };
        let Some(sym) = self.sym(evdev, level) else { return Press::Nothing };
        if let Some(d) = dead(sym) {
            // Twice types the bare accent.
            if self.pending.take() == Some(d) {
                return Press::Text(d.to_string());
            }
            self.pending = Some(d);
            return Press::Dead(d);
        }
        let Some(c) = printable(sym) else { return Press::Nothing };
        Press::Text(match self.pending.take() {
            Some(d) => combine(d, c),
            None => c.to_string(),
        })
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

fn printable(s: xkb::Keysym) -> Option<char> {
    xkb::keysym_to_utf8(s).chars().next().filter(|c| !c.is_control())
}

fn dead(s: xkb::Keysym) -> Option<char> {
    match xkb::keysym_get_name(s).as_str() {
        "dead_circumflex" => Some('^'),
        "dead_acute" => Some('´'),
        "dead_grave" => Some('`'),
        "dead_tilde" => Some('~'),
        "dead_diaeresis" => Some('¨'),
        _ => None,
    }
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
    let k = Keyboard::austrian()?;
    for level in 0..4 {
        for evdev in (2..=13).chain(16..=27).chain(30..=41).chain(43..=53).chain([57, 86]) {
            let Some(s) = k.sym(evdev, level) else { continue };
            if dead(s).or_else(|| printable(s)) == Some(c) {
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
        let mut k = Keyboard::austrian().unwrap();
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

    fn us() -> Keyboard {
        Keyboard::named("evdev", "pc105", "us", "", "").unwrap()
    }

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
        let mut k = Keyboard::austrian().unwrap();
        for evdev in (2..=13).chain(16..=27).chain(30..=41).chain(43..=53) {
            for shift in [false, true] {
                let base = k.sign(evdev, 0).unwrap();
                assert_eq!(k.press(evdev, Mods { shift, ..CTRL }), sc(base, shift));
            }
        }
    }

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
        let sent = k.keymap.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
        let mut k = Keyboard::described(&sent).unwrap();
        k.switch(1);
        assert_eq!(k.press(27, NONE), text("+"));
        assert!(Keyboard::described("nonsense").is_none());
    }

    #[test]
    fn the_number_pad_types_digits() {
        let mut k = Keyboard::austrian().unwrap();
        let typed: Vec<_> = [82, 79, 71, 83, 78, 98].map(|key| k.press(key, NONE)).into();
        assert_eq!(typed, ["0", "1", "7", ",", "+", "/"].map(text));
        assert_eq!(us().press(83, NONE), text("."));
    }

    #[test]
    fn altgr_and_the_iso_key() {
        let mut k = Keyboard::austrian().unwrap();
        let altgr = Mods { altgr: true, ..NONE };
        assert_eq!(k.press(12, altgr), text("\\"));
        assert_eq!(k.press(12, Mods { alt: true, ..CTRL }), text("\\"));
        assert_eq!(k.press(86, altgr), text("|"));
        assert_eq!(k.press(86, NONE), text("<"));
        assert_eq!(k.press(86, Mods { shift: true, ..NONE }), text(">"));
    }

    #[test]
    fn dead_keys() {
        let mut k = Keyboard::austrian().unwrap();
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
