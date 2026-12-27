//! Windows. A picture is there as "PNG", as many programs know it, and as a DIB, which all know: a BMP file
//! without its first 14 bytes.

use crate::{Contents, FILES, PICTURES, TEXT};
use clipboard_win::{formats, raw};
use std::num::NonZeroU32;
use std::path::PathBuf;

/// Another program may hold the clipboard for a moment.
const TRIES: usize = 10;

#[derive(Default)]
pub struct Clipboard {
    /// The number of the clipboard's contents after our last offer.
    ours: Option<NonZeroU32>,
}

/// The format's number here. Those that are no standard have a name.
fn number(kind: &str) -> Option<u32> {
    match kind {
        k if TEXT.contains(&k) => Some(formats::CF_UNICODETEXT),
        FILES => Some(formats::CF_HDROP),
        "image/bmp" => Some(formats::CF_DIB),
        "image/png" => raw::register_format("PNG").map(NonZeroU32::get),
        "image/jpeg" => raw::register_format("JFIF").map(NonZeroU32::get),
        "image/gif" => raw::register_format("GIF").map(NonZeroU32::get),
        k => raw::register_format(k).map(NonZeroU32::get),
    }
}

/// A BMP file from what is on the clipboard: how large its header and table of colours are is only written in it.
fn bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let at = |i: usize| Some(u32::from_le_bytes(dib.get(i..i + 4)?.try_into().ok()?));
    let (header, bits, masks, colours) =
        (at(0)?, at(12)? >> 16, u32::from(at(16)? == 3 && at(0)? == 40), at(32)?);
    let table = if colours == 0 && bits <= 8 { 1u32.checked_shl(bits)? } else { colours };
    let start = 14u32.checked_add(header)?.checked_add(masks * 12)?;
    let start = start.checked_add(table.checked_mul(4)?)?;
    let size = u32::try_from(dib.len()).ok()?.checked_add(14)?;
    let mut file = b"BM".to_vec();
    file.extend(size.to_le_bytes());
    file.extend([0; 4]);
    file.extend(start.to_le_bytes());
    file.extend(dib);
    Some(file)
}

/// `f` while the clipboard is ours to read or write.
fn with<R>(mut f: impl FnMut() -> R) -> Option<R> {
    let mut out = None;
    clipboard_win::with_clipboard_attempts(TRIES, || out = Some(f())).ok()?;
    out
}

impl Clipboard {
    /// Put this on the clipboard. Returns whether it worked.
    pub fn offer(&mut self, contents: Contents) -> bool {
        self.ours = None;
        let put = |(kind, bytes): &(String, std::sync::Arc<[u8]>)| {
            let Some(n) = number(kind) else { return false };
            match kind.as_str() {
                // One name is enough. Lines end as Windows wants it.
                k if k == TEXT[0] => {
                    let text = String::from_utf8_lossy(bytes).replace('\n', "\r\n");
                    raw::set_string_with(&text, clipboard_win::options::NoClear).is_ok()
                }
                k if TEXT.contains(&k) => true,
                "image/bmp" => {
                    bytes.get(14..).is_some_and(|b| raw::set_without_clear(n, b).is_ok())
                }
                _ => raw::set_without_clear(n, bytes).is_ok(),
            }
        };
        // Every one, also after one that did not work.
        let all = with(|| raw::empty().is_ok() && contents.iter().filter(|c| !put(c)).count() == 0);
        if all == Some(true) {
            self.ours = raw::seq_num();
        }
        all == Some(true)
    }

    /// Whether what was offered last is still there: nobody has copied anything since.
    pub fn is_ours(&self) -> bool {
        self.ours.is_some() && self.ours == raw::seq_num()
    }

    /// The formats another program offers.
    pub fn kinds(&mut self) -> Vec<String> {
        let known = [TEXT[0], FILES, "application/x-hypatia"].into_iter().chain(PICTURES);
        let there = |k: &&str| number(k).is_some_and(raw::is_format_avail);
        let mut all: Vec<String> = known.filter(there).map(str::to_owned).collect();
        // Something else, so that it is not taken for empty.
        if all.is_empty() && raw::count_formats().is_some_and(|n| n > 0) {
            all.push("?".into());
        }
        all
    }

    /// The contents in one format; `None` also if they are longer than `limit`.
    pub fn read(&mut self, kind: &str, limit: usize) -> Option<Vec<u8>> {
        let n = number(kind)?;
        let read = || {
            let mut out = vec![];
            if n == formats::CF_UNICODETEXT {
                raw::get_string(&mut out).ok()?;
            } else if raw::size(n)?.get() <= limit {
                raw::get_vec(n, &mut out).ok()?;
            } else {
                return None;
            }
            Some(out)
        };
        let out = with(read)??;
        let out = if n == formats::CF_DIB { bmp(&out)? } else { out };
        (out.len() <= limit).then_some(out)
    }

    /// The files another program has copied.
    pub fn files(&mut self, _: &[String], _: usize) -> Vec<PathBuf> {
        let read = || {
            let mut out = vec![];
            raw::get_file_list_path(&mut out).ok().map(|_| out)
        };
        with(read).flatten().unwrap_or_default()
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
        // 2 × 1 pixels with 24 bits.
        let mut dib = vec![40, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 24, 0];
        dib.resize(40, 0);
        dib.extend([1, 2, 3, 4, 5, 6, 0, 0]);
        let file = bmp(&dib).unwrap();
        assert_eq!((file.len(), file[10]), (62, 54));
        contents.push(("image/bmp".into(), file.clone().into()));
        assert!(a.offer(contents));
        assert!(a.is_ours() && !b.is_ours());
        let kinds = b.kinds();
        assert!(
            [TEXT[0], "image/png", "image/bmp", own].iter().all(|k| kinds.iter().any(|h| h == k))
        );
        let said = String::from_utf8(b.read(TEXT[0], 100).unwrap()).unwrap();
        assert_eq!(said.trim_end_matches('\0'), "größer\r\nals");
        assert_eq!(b.read("image/png", 1 << 24).unwrap()[..large.len()], large);
        assert_eq!(b.read("image/png", 1 << 20), None);
        assert_eq!(b.read(own, 100).unwrap()[..3], [1, 0, 2]);
        assert_eq!(b.read("image/bmp", 100).unwrap()[..file.len()], file);
        assert_eq!(b.read("image/gif", 100), None);
        assert!(b.offer(text("neu")));
        assert!(!a.is_ours() && b.is_ours());
        assert_eq!(a.kinds(), [TEXT[0]]);
        assert!(a.files(&[], 100).is_empty());
    }

    #[test]
    fn what_is_no_picture_is_refused() {
        assert_eq!(bmp(&[]), None);
        assert_eq!(bmp(&[255; 40]), None);
    }
}
