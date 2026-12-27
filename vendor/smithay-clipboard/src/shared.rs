//! Added for Hypatia. The clipboard belongs to the GUI library, which only knows text. This gives the
//! rest of the program the same clipboard with any format, and the files dropped on the window: a
//! compositor may tell only the first data device of a program about those, and that is the one here.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sctk::reexports::calloop::channel::Sender;

use crate::worker::Command;

/// The keyboard as the compositor describes it, a number that is another one after each change, and which of
/// its layouts is switched on.
#[derive(Debug, Clone)]
pub struct Keyboard {
    pub keymap: Arc<str>,
    pub version: u64,
    pub group: u32,
}

static KEYBOARD: Mutex<Option<Keyboard>> = Mutex::new(None);

/// `None` until the compositor has told it.
pub fn keyboard() -> Option<Keyboard> {
    lock(&KEYBOARD).clone()
}

/// `size` bytes with a zero at the end. The file belongs to all windows, so its position is left alone.
pub(crate) fn keymap(file: std::os::fd::OwnedFd, size: u32) {
    use std::os::unix::fs::FileExt;
    let mut bytes = vec![0; size as usize];
    if std::fs::File::from(file).read_exact_at(&mut bytes, 0).is_err() {
        return;
    }
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[..end]);
    let mut now = lock(&KEYBOARD);
    let (version, group) = now.as_ref().map_or((1, 0), |k| (k.version + 1, k.group));
    if now.as_ref().is_none_or(|k| *k.keymap != *text) {
        *now = Some(Keyboard { keymap: text.into(), version, group });
    }
}

pub(crate) fn group(group: u32) {
    if let Some(k) = &mut *lock(&KEYBOARD) {
        k.group = group;
    }
}

/// Contents in several formats, each with its MIME type.
pub type Contents = Vec<(String, Arc<[u8]>)>;
type Listener = Box<dyn Fn(Dropped) + Send>;

static SENDER: Mutex<Option<Sender<Command>>> = Mutex::new(None);
static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);

/// What was dropped on the window, and where in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Dropped {
    /// The text of `text/uri-list`.
    pub uris: String,
    pub x: f64,
    pub y: f64,
}

/// Something offered to other programs.
#[derive(Clone)]
pub struct Offer {
    pub(crate) contents: Arc<Contents>,
    /// Until another program, or a text field of this one, copies something.
    pub(crate) current: Arc<AtomicBool>,
}

impl PartialEq for Offer {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.contents, &other.contents)
    }
}
impl Eq for Offer {}

impl Offer {
    pub fn is_current(&self) -> bool {
        self.current.load(Ordering::SeqCst)
    }
}

/// Where an answer goes; two of them are never the same.
pub struct Reply<T>(pub(crate) SyncSender<T>);
impl<T> PartialEq for Reply<T> {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}
impl<T> Eq for Reply<T> {}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn connect(sender: Option<Sender<Command>>) {
    *lock(&SENDER) = sender;
}

/// Whether the program has a Wayland window with a clipboard.
pub fn connected() -> bool {
    lock(&SENDER).is_some()
}

fn send(c: Command) -> Option<()> {
    lock(&SENDER).as_ref()?.send(c).ok()
}

/// Put this on the clipboard. The window must have the keyboard.
pub fn offer(contents: Contents) -> Option<Offer> {
    let offer = Offer { contents: Arc::new(contents), current: Arc::new(AtomicBool::new(true)) };
    send(Command::Offer(offer.clone()))?;
    Some(offer)
}

/// The formats on the clipboard; empty if there is nothing.
pub fn kinds(wait: Duration) -> Vec<String> {
    let (tx, rx) = sync_channel(1);
    send(Command::Kinds(Reply(tx))).and_then(|()| rx.recv_timeout(wait).ok()).unwrap_or_default()
}

/// The contents in one of the formats, if no longer than `limit` and there in time.
pub fn read(kind: &str, limit: usize, wait: Duration) -> Option<Vec<u8>> {
    let (tx, rx) = sync_channel(1);
    send(Command::Read(kind.to_owned(), limit, Reply(tx)))?;
    rx.recv_timeout(wait).ok()?
}

/// From now on `f` is told about files dropped on the window, from another thread.
pub fn on_drop(f: impl Fn(Dropped) + Send + 'static) {
    *lock(&LISTENER) = Some(Box::new(f));
}

pub(crate) fn listens() -> bool {
    lock(&LISTENER).is_some()
}

pub(crate) fn dropped(d: Dropped) {
    if let Some(f) = &*lock(&LISTENER) {
        f(d);
    }
}

/// The files of a `text/uri-list`; other addresses are left out.
pub fn files(uris: &str) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let path = |line: &str| {
        let rest = line.trim().strip_prefix("file://")?;
        // `file:///home` or `file://host/home`.
        let bytes = &rest.as_bytes()[rest.find('/')?..];
        let (mut out, mut i) = (vec![], 0);
        while i < bytes.len() {
            let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
            match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
                (b'%', Some(b)) => {
                    out.push(b);
                    i += 3;
                },
                (b, _) => {
                    out.push(b);
                    i += 1;
                },
            }
        }
        Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
    };
    uris.lines().filter(|l| !l.starts_with('#')).filter_map(path).collect()
}
