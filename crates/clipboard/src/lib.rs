//! The system's clipboard with any format, not only text, and files dropped on the window.
//!
//! Under Wayland this is the connection the window has (`vendor/smithay-clipboard`), under X11 one of its own; under
//! Windows the system's functions. Reading waits for the other program, but not for long.

use std::sync::Arc;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Clipboard, Dropped, Keyboard, Names, files, on_drop};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Clipboard;
#[cfg(not(any(target_os = "linux", windows)))]
mod other;
#[cfg(not(any(target_os = "linux", windows)))]
pub use other::Clipboard;

/// Contents in several formats, each with its MIME type.
pub type Contents = Vec<(String, Arc<[u8]>)>;

/// Names under which programs look for text, the best first.
pub const TEXT: [&str; 4] =
    ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain;charset=UTF-8", "text/plain"];
/// Files copied in a file manager.
pub const FILES: &str = "text/uri-list";
/// Kinds of pictures Hypatia can read, the best first.
pub const PICTURES: [&str; 4] = ["image/png", "image/bmp", "image/jpeg", "image/gif"];

/// The same text under all its names.
pub fn text(s: &str) -> Contents {
    let bytes: Arc<[u8]> = s.as_bytes().into();
    TEXT.iter().map(|k| ((*k).to_owned(), bytes.clone())).collect()
}

impl Clipboard {
    /// The first of `wanted` that is among `offered`.
    pub fn read_first(
        &mut self,
        wanted: &[&str],
        offered: &[String],
        limit: usize,
    ) -> Option<Vec<u8>> {
        let kind = wanted.iter().find(|w| offered.iter().any(|o| o == *w))?;
        self.read(kind, limit)
    }
}
