//! The keyboard Linux describes, read with xkbcommon.

use crate::at::Sign;
use xkbcommon::xkb;

pub struct System {
    keymap: xkb::Keymap,
    /// Which of its layouts is switched on.
    pub group: u32,
}

fn context() -> xkb::Context {
    xkb::Context::new(xkb::CONTEXT_NO_FLAGS)
}

impl System {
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
        Some(Self { keymap: of(&context())?, group: 0 })
    }

    pub fn described(keymap: &str) -> Option<Self> {
        let (format, flags) = (xkb::KEYMAP_FORMAT_TEXT_V1, xkb::KEYMAP_COMPILE_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_string(&context(), keymap.to_owned(), format, flags)?;
        Some(Self { keymap, group: 0 })
    }

    pub fn sign(&self, evdev: u32, level: u32) -> Option<Sign> {
        let key = xkb::Keycode::new(evdev + 8);
        // Some keys are the same in all layouts and have only one.
        let group = self.group % self.keymap.num_layouts_for_key(key).max(1);
        let sym = self.keymap.key_get_syms_by_level(key, group, level).first().copied()?;
        let accent = dead(sym).map(|c| Sign { c, dead: true });
        accent.or_else(|| printable(sym).map(|c| Sign { c, dead: false }))
    }

    /// As a compositor sends it.
    #[cfg(test)]
    pub fn text(&self) -> String {
        self.keymap.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1)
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
