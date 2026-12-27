//! Keys to text and commands, by what the user's keyboard types with them.
//! See docs/KEYMAP.md for the shortcut table.

mod at;
mod shortcuts;
#[cfg(target_os = "linux")]
mod system;

pub use at::{Keyboard, Mods, Press, Shortcut, Typed, position};
pub use shortcuts::command;

use hypatia_edit::Command;

/// The commands a key press means while editing math.
pub fn commands(press: &Press) -> Vec<Command> {
    match press {
        Press::Text(t) => {
            t.chars().map(|c| if c == ' ' { Command::Expand } else { Command::Char(c) }).collect()
        }
        Press::Shortcut(s) => command(s).into_iter().collect(),
        Press::Dead(_) | Press::Nothing => vec![],
    }
}
