//! macOS.

use crate::{Contents, FILES, PICTURES, TEXT};
use clipboard_rs::{Clipboard as _, ClipboardContent, ClipboardContext};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Goes with every offer of ours and says which one it is: the system tells programs of its own language how often
/// the clipboard has changed, but not this library.
const WHICH: &str = "io.github.denizciger.hypatia.offer";

#[derive(Default)]
pub struct Clipboard {
    ours: Option<Vec<u8>>,
}

/// The format's name here.
fn name(kind: &str) -> &str {
    match kind {
        "image/png" => "public.png",
        "image/bmp" => "com.microsoft.bmp",
        "image/jpeg" => "public.jpeg",
        "image/gif" => "com.compuserve.gif",
        "application/x-hypatia" => "io.github.denizciger.hypatia.sheet",
        FILES => "public.file-url",
        k if TEXT.contains(&k) => "public.utf8-plain-text",
        k => k,
    }
}

fn system() -> Option<ClipboardContext> {
    ClipboardContext::new().ok()
}

fn number() -> Vec<u8> {
    static OFFERS: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let offer = OFFERS.fetch_add(1, Ordering::Relaxed);
    format!("{} {offer} {time}", std::process::id()).into_bytes()
}

impl Clipboard {
    /// Put this on the clipboard. Returns whether it worked.
    pub fn offer(&mut self, contents: Contents) -> bool {
        let which = number();
        let mut all = vec![ClipboardContent::Other(WHICH.into(), which.clone())];
        for (kind, bytes) in contents {
            if kind == TEXT[0] {
                all.push(ClipboardContent::Text(String::from_utf8_lossy(&bytes).into_owned()));
            } else if !TEXT.contains(&kind.as_str()) {
                all.push(ClipboardContent::Other(name(&kind).into(), bytes.to_vec()));
            }
        }
        let done = system().is_some_and(|s| s.set(all).is_ok());
        self.ours = done.then_some(which);
        done
    }

    /// Whether what was offered last is still there: nobody has copied anything since.
    pub fn is_ours(&self) -> bool {
        let there = || system()?.get_buffer(WHICH).ok();
        self.ours.is_some() && self.ours == there()
    }

    /// The formats another program offers.
    pub fn kinds(&mut self) -> Vec<String> {
        let there = system().and_then(|s| s.available_formats().ok()).unwrap_or_default();
        let known = [TEXT[0], FILES, "application/x-hypatia"].into_iter().chain(PICTURES);
        let offered = |k: &&str| there.iter().any(|t| t == name(k));
        let mut all: Vec<String> = known.filter(offered).map(str::to_owned).collect();
        // Something else, so that it is not taken for empty.
        if all.is_empty() && !there.is_empty() {
            all.push("?".into());
        }
        all
    }

    /// The contents in one format; `None` also if they are longer than `limit`.
    pub fn read(&mut self, kind: &str, limit: usize) -> Option<Vec<u8>> {
        system()?.get_buffer(name(kind)).ok().filter(|b| b.len() <= limit)
    }

    /// The files another program has copied.
    pub fn files(&mut self, _: &[String], _: usize) -> Vec<PathBuf> {
        let files = system().and_then(|s| s.get_files().ok()).unwrap_or_default();
        files.into_iter().map(PathBuf::from).collect()
    }

    /// Not told with a drop.
    pub fn pointer(&mut self) -> Option<(f32, f32)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text;

    /// One test, as there is only one clipboard.
    #[test]
    fn another_program_reads_what_is_offered() {
        let (mut a, mut b) = (Clipboard::default(), Clipboard::default());
        let own = "application/x-hypatia";
        let large: Vec<u8> = (0..3_000_001u32).map(|i| (i % 251) as u8).collect();
        let mut contents = text("größer\nals");
        contents.push(("image/png".into(), large.clone().into()));
        contents.push((own.into(), vec![1, 0, 2].into()));
        assert!(a.offer(contents));
        assert!(a.is_ours() && !b.is_ours());
        let kinds = b.kinds();
        assert!(
            [TEXT[0], "image/png", own].iter().all(|k| kinds.iter().any(|h| h == k)),
            "{kinds:?}"
        );
        assert_eq!(b.read(TEXT[0], 100).unwrap(), "größer\nals".as_bytes());
        assert!(b.read("image/png", 1 << 24).unwrap() == large);
        assert_eq!(b.read("image/png", 1 << 20), None);
        assert_eq!(b.read(own, 100).unwrap(), [1, 0, 2]);
        assert_eq!(b.read("image/gif", 100), None);
        assert!(b.offer(text("neu")));
        assert!(!a.is_ours() && b.is_ours());
        assert_eq!(a.kinds(), [TEXT[0]]);
        assert!(a.files(&[], 100).is_empty());
    }
}
