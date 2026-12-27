//! The system's clipboard with any format, not only text, and files dropped on the window.
//!
//! Under Wayland this is the connection the window has (`vendor/smithay-clipboard`), under X11 one of its own.
//! Reading waits for the other program, but not for long.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use smithay_clipboard::shared;
pub use smithay_clipboard::shared::{Contents, Dropped, files, on_drop};
pub use x11::Names;

mod x11;

/// How long another program may take to answer.
const WAIT: Duration = Duration::from_secs(3);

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

/// What the desktop says about the keyboard.
pub enum Keyboard {
    /// Wayland: the whole keymap, and a number that is another one after each change.
    Keymap(Arc<str>, u64),
    /// X11: what it was set with.
    Names(Names),
}

#[derive(Default)]
pub struct Clipboard {
    x11: Option<x11::Connection>,
    offered: Option<Offered>,
}

enum Offered {
    Wayland(shared::Offer),
    X11(Arc<AtomicBool>),
}

impl Clipboard {
    /// Connected when it is first used.
    fn x11(&mut self) -> Option<&x11::Connection> {
        if self.x11.is_none() {
            self.x11 = x11::Connection::new().inspect_err(|e| eprintln!("no clipboard: {e}")).ok();
        }
        self.x11.as_ref()
    }

    /// The user's keyboard, and which of its layouts is switched on.
    pub fn keyboard(&mut self) -> Option<(Keyboard, u32)> {
        if shared::connected() {
            return shared::keyboard().map(|k| (Keyboard::Keymap(k.keymap, k.version), k.group));
        }
        self.x11().and_then(|x| x.keyboard()).map(|(names, group)| (Keyboard::Names(names), group))
    }

    /// Put this on the clipboard. Returns whether it worked.
    pub fn offer(&mut self, contents: Contents) -> bool {
        self.offered = if shared::connected() {
            shared::offer(contents).map(Offered::Wayland)
        } else {
            self.x11().and_then(|x| x.offer(contents).ok()).map(Offered::X11)
        };
        self.offered.is_some()
    }

    /// Whether what was offered last is still there: nobody has copied anything since.
    pub fn is_ours(&self) -> bool {
        match &self.offered {
            Some(Offered::Wayland(o)) => o.is_current(),
            Some(Offered::X11(current)) => current.load(Ordering::SeqCst),
            None => false,
        }
    }

    /// The formats another program offers.
    pub fn kinds(&mut self) -> Vec<String> {
        if shared::connected() {
            return shared::kinds(WAIT);
        }
        self.x11().and_then(|x| x.kinds(WAIT)).unwrap_or_default()
    }

    /// The contents in one format; `None` also if they are longer than `limit`.
    pub fn read(&mut self, kind: &str, limit: usize) -> Option<Vec<u8>> {
        if shared::connected() {
            return shared::read(kind, limit, WAIT);
        }
        self.x11()?.read(kind, limit, WAIT)
    }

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

    /// Where the pointer is in its window, in device pixels. Only under X11, where a drop comes
    /// without its place.
    pub fn pointer(&mut self) -> Option<(f32, f32)> {
        if shared::connected() {
            return None;
        }
        self.x11()?.pointer()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn files_are_read_from_their_addresses() {
        let list = "# a comment\r\nfile:///home/a/Bild%201.png\r\nhttps://example.org/x.png\r\n\
                    file://localhost/tmp/%C3%BC%25.mcdx\r\nfile:///tmp/100%\r\n";
        let want = ["/home/a/Bild 1.png", "/tmp/ü%.mcdx", "/tmp/100%"].map(PathBuf::from);
        assert_eq!(files(list), want);
        assert!(files("file://").is_empty());
    }

    /// Only on a display of the lab, never on the user's: `HYPATIA_LAB_DISPLAY=:98 cargo test`.
    #[test]
    fn another_program_reads_what_is_offered() {
        let Some(display) = std::env::var_os("HYPATIA_LAB_DISPLAY") else { return };
        let connect = || x11::Connection::to(display.to_str()).unwrap();
        let (a, b) = (connect(), connect());
        // The second one is sent in pieces.
        let large: Vec<u8> = (0..3_000_001u32).map(|i| (i % 251) as u8).collect();
        let mut contents = text("größer");
        contents.push(("image/png".into(), large.clone().into()));
        contents.push(("empty".into(), Vec::new().into()));
        let ours = a.offer(contents).unwrap();
        assert!(b.kinds(WAIT).unwrap().contains(&"image/png".to_owned()));
        assert_eq!(b.read(TEXT[1], 100, WAIT).as_deref(), Some("größer".as_bytes()));
        assert_eq!(b.read("image/png", 1 << 24, WAIT), Some(large));
        assert_eq!(b.read("image/png", 1 << 20, WAIT), None);
        assert_eq!(b.read("empty", 100, WAIT), Some(vec![]));
        assert_eq!(b.read("image/gif", 100, WAIT), None);
        // After what was refused, too.
        assert_eq!(b.read(TEXT[0], 100, WAIT).as_deref(), Some("größer".as_bytes()));
        assert!(ours.load(Ordering::SeqCst));
        let theirs = b.offer(text("neu")).unwrap();
        assert_eq!(a.read(TEXT[1], 100, WAIT).as_deref(), Some("neu".as_bytes()));
        assert!(!ours.load(Ordering::SeqCst) && theirs.load(Ordering::SeqCst));
    }
}
