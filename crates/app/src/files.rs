//! Saving safely, and keeping a recovery copy of unsaved work.
use crate::sheet::FileInfo;
use hypatia_model::Day;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Write `bytes` to `path` so that a crash or a full disk leaves either the old file or the new one, never
/// half. The folder has to be there. In words why not.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write(path, bytes).map_err(|e| in_words(&e))
}

fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    // A link stays one, and what it points to is written.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let old = std::fs::metadata(path).ok();
    if old.is_some() {
        // Putting a new file in its place would work with one that is read-only, too.
        std::fs::OpenOptions::new().write(true).open(path)?;
    }
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    // Short, as the name itself can be as long as names can get.
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".hypatia-{}-{n}.tmp", std::process::id()));
    let new = || {
        let mut f = std::fs::File::create(&tmp)?;
        if let Some(old) = &old {
            // Not every disk knows permissions.
            let _ = f.set_permissions(old.permissions());
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        rename(&tmp, path)
    };
    new().inspect_err(|_| {
        // Half a file would only take the room that is missing.
        let _ = std::fs::remove_file(&tmp);
    })?;
    // The new name is on the disk, too. Not everywhere possible.
    let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
    Ok(())
}

/// Under Windows a virus scanner or OneDrive has a new file open for a moment, and nobody else may move it then.
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = if cfg!(windows) { 20 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Err(e) if tries > 0 && e.kind() == std::io::ErrorKind::PermissionDenied => {
                tries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

/// What went wrong with a file.
pub fn in_words(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        StorageFull => "Auf dem Datenträger ist kein Platz mehr.".into(),
        QuotaExceeded => "Der Platz für diesen Benutzer ist aufgebraucht.".into(),
        PermissionDenied => "Hier darf nicht geschrieben werden.".into(),
        ReadOnlyFilesystem => "Der Datenträger ist schreibgeschützt.".into(),
        FileTooLarge => "Die Datei ist zu groß für diesen Datenträger.".into(),
        InvalidFilename => "Dieser Name geht nicht, vielleicht ist er zu lang.".into(),
        NotFound | NotADirectory => "Den Ordner gibt es nicht (mehr).".into(),
        IsADirectory => "Das ist ein Ordner.".into(),
        _ => e.to_string(),
    }
}

/// Before Hypatia first overwrites a file it did not write, keep the original as `name.bak`
/// (once; an existing backup is never replaced). Returns the backup's path if one was made.
pub fn backup_once(path: &Path) -> Result<Option<PathBuf>, String> {
    let bak = beside(path, ".bak");
    if !path.exists() || bak.exists() {
        return Ok(None);
    }
    copy(path, bak).map(Some)
}

/// Keep what is in `path` now, beside older backups.
pub fn backup_again(path: &Path) -> Result<PathBuf, String> {
    let name = |i: usize| beside(path, &if i == 1 { ".bak".into() } else { format!(".{i}.bak") });
    let free = (1..1000).map(name).find(|p| !p.exists());
    copy(path, free.ok_or("Es gibt schon zu viele Sicherungen.")?)
}

/// Never half of it: that would be taken for the original later.
fn copy(from: &Path, to: PathBuf) -> Result<PathBuf, String> {
    let bytes = read_at_most(from, MOST).map_err(|e| in_words(&e))?;
    write_atomic(&to, &bytes)?;
    Ok(to)
}

/// The path with something more at the end of its name, which is cut if it gets too long.
fn beside(path: &Path, more: &str) -> PathBuf {
    let name = path.file_name().unwrap_or_default();
    if name.len() + more.len() <= 255 {
        let mut name = name.to_os_string();
        name.push(more);
        return path.with_file_name(name);
    }
    path.with_file_name(cut(&name.to_string_lossy(), 255 - more.len()).to_owned() + more)
}

/// At most so many bytes of `s`.
fn cut(s: &str, most: usize) -> &str {
    let end = (0..=most.min(s.len())).rev().find(|i| s.is_char_boundary(*i));
    &s[..end.unwrap_or(0)]
}

/// Tells one content of a file from another.
pub fn checksum(bytes: &[u8]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// What is in the file now: `None` if there is none.
pub fn checksum_of(path: &Path) -> Option<u64> {
    match read_at_most(path, MOST) {
        Ok(b) => Some(checksum(&b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        // There is something, but not what Hypatia knows.
        Err(_) => Some(0),
    }
}

/// What headers and footers show of a file: the day it was last written, as Mathcad does. A worksheet
/// that was not saved yet is from today.
pub fn file_info(path: Option<&Path>) -> FileInfo {
    let written = path.and_then(|p| std::fs::metadata(p).ok()?.modified().ok());
    let full = path.map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()));
    let name = path.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    FileInfo {
        name: name.unwrap_or_else(|| "Unbenannt".into()),
        path: full.map_or_else(|| "Unbenannt".into(), |p| p.to_string_lossy().into_owned()),
        saved: day(written.unwrap_or_else(std::time::SystemTime::now)),
    }
}

/// The day of a time, here and not in Greenwich.
pub fn day(time: std::time::SystemTime) -> Day {
    use chrono::Datelike;
    let t = chrono::DateTime::<chrono::Local>::from(time);
    Day {
        year: t.year(),
        month: t.month(),
        day: t.day(),
        weekday: t.weekday().num_days_from_monday(),
    }
}

/// `%LOCALAPPDATA%\\Hypatia`, `~/Library/Application Support/Hypatia`.
#[cfg(not(target_os = "linux"))]
fn state_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::home_dir().map(|h| h.join("Library/Application Support"));
    base.unwrap_or_else(std::env::temp_dir).join("Hypatia").join("recovery")
}

#[cfg(target_os = "linux")]
fn state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".local/state")
    });
    base.join("hypatia/recovery")
}

/// Where unsaved changes to `file` (or to an unsaved new worksheet) are kept, if no other window does
/// so there: see `Unsaved`.
pub fn recovery_path(file: Option<&Path>) -> PathBuf {
    state_dir().join(recovery_name(file))
}

fn recovery_name(file: Option<&Path>) -> String {
    let Some(f) = file else { return "unbenannt.mcdx".to_owned() };
    // The same before the file is there and after.
    let full = std::fs::canonicalize(f).unwrap_or_else(|_| {
        let full = std::path::absolute(f).unwrap_or_else(|_| f.to_path_buf());
        let dir = full.parent().and_then(|d| std::fs::canonicalize(d).ok());
        dir.zip(full.file_name()).map(|(d, n)| d.join(n)).unwrap_or(full)
    });
    let mut h = std::hash::DefaultHasher::new();
    full.hash(&mut h);
    let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{}-{:016x}.mcdx", cut(&stem, 200), h.finish())
}

/// The place for the unsaved changes of one window. Several windows can show the same file, or a new
/// one: each has its own, and holds a lock on it for as long as it lives. One left by a crash goes to a window
/// that is opened after it.
///
/// Beside the copy is a small file with the lock; in it the checksum of the file that was changed, and whether
/// the copy is just being opened.
pub struct Unsaved {
    pub path: PathBuf,
    /// `None` if there cannot be one, as nothing can be written there.
    lock: Option<std::fs::File>,
}

/// What a window finds when it opens.
#[derive(Default)]
pub struct Found {
    /// Unsaved changes to the file as it is now.
    pub changes: Option<Vec<u8>>,
    /// Others, which do not go with it any more. They have to be put where the user finds them.
    pub others: Vec<Unsaved>,
    /// The file is open in another window.
    pub elsewhere: bool,
}

impl Unsaved {
    /// The places for one file.
    fn places(first: &Path) -> impl Iterator<Item = PathBuf> {
        if let Some(dir) = first.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let stem = first.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        (1..100).map(move |n| match n {
            1 => first.to_path_buf(),
            _ => first.with_file_name(format!("{stem}-{n}.mcdx")),
        })
    }

    /// `None` if another window has it.
    fn take(path: PathBuf) -> Option<Self> {
        let mut open = std::fs::OpenOptions::new();
        open.read(true).write(true).create(true).truncate(false);
        let lock = open.open(path.with_extension("lock")).ok()?;
        // A program that was just being started can hold it a moment longer than its window.
        for _ in 0..5 {
            if lock.try_lock().is_ok() {
                return Some(Self { path, lock: Some(lock) });
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }

    /// A place where nothing is; what a crash left stays for the next window.
    pub fn unused(first: &Path) -> Self {
        let free = Self::places(first).filter(|p| !p.exists()).find_map(Self::take);
        free.unwrap_or_else(|| Self { path: first.to_path_buf(), lock: None })
    }

    /// An unused one for this file, beside this.
    pub fn for_file(&self, file: Option<&Path>) -> Self {
        Self::unused(&self.path.with_file_name(recovery_name(file)))
    }

    /// For a window that opens `file`, which has the checksum `now` (`None`: it is not there, or this is a
    /// new worksheet).
    pub fn open(first: &Path, file: Option<&Path>, now: Option<u64>) -> (Self, Found) {
        let mut found = Found::default();
        let mut left = Self::places(first).filter(|p| p.exists()).filter_map(Self::take);
        // New worksheets have nothing to do with each other: one for each window.
        let left: Vec<_> = left.by_ref().take(if file.is_some() { 100 } else { 1 }).collect();
        let mut own: Option<Self> = None;
        for u in left {
            let bytes = std::fs::read(&u.path).unwrap_or_default();
            if bytes.is_empty() {
                u.forget();
            } else if own.is_none() && u.goes_with(file, now) {
                found.changes = Some(bytes);
                own = Some(u);
            } else {
                found.others.push(u);
            }
        }
        let held = |p: &Path| p.with_extension("lock").exists() && Self::take(p.into()).is_none();
        let mine = own.as_ref().map(|u| &u.path).into_iter();
        let mut mine = mine.chain(found.others.iter().map(|u| &u.path));
        found.elsewhere = file.is_some() && !mine.any(|p| p == first) && held(first);
        let own = own.unwrap_or_else(|| Self::unused(first));
        (own, found)
    }

    /// Whether the copy is of changes to the file as it is now.
    fn goes_with(&self, file: Option<&Path>, now: Option<u64>) -> bool {
        let note = self.note();
        let mut words = note.split_whitespace();
        let (base, opening) = (words.next().unwrap_or_default(), words.next().is_some());
        let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        // Older: they were saved since.
        let newer = file.and_then(time).is_none_or(|t| time(&self.path).is_some_and(|c| c > t));
        // It is not known of copies made by an older version.
        let same = now.is_none() || base.is_empty() || base == Self::name_of(now);
        !opening && newer && same
    }

    fn name_of(sum: Option<u64>) -> String {
        sum.map_or("neu".into(), |s| format!("{s:016x}"))
    }

    fn note(&self) -> String {
        use std::io::{Read, Seek};
        let mut s = String::new();
        if let Some(mut f) = self.lock.as_ref() {
            let _ = f.rewind().and_then(|()| f.take(100).read_to_string(&mut s));
        }
        s
    }

    /// Note which content of the file is being changed. `opening`: a crash now is the fault of the copy, and
    /// the next window will not open it again.
    pub fn belongs_to(&self, sum: Option<u64>, opening: bool) {
        use std::io::{Seek, Write};
        let Some(mut f) = self.lock.as_ref() else { return };
        let note = Self::name_of(sum) + if opening { " opening" } else { "" };
        let _ = f.set_len(0).and_then(|()| f.rewind()).and_then(|()| f.write_all(note.as_bytes()));
    }

    /// They were saved, or are not wanted.
    pub fn forget(&self) {
        let _ = std::fs::remove_file(&self.path);
    }

    /// Put the copy to the user's worksheets, as `name (nicht gespeichert).mcdx`. Where that is not possible
    /// it stays where it is. Returns its place.
    pub fn hand_over(self, name: &str) -> PathBuf {
        let name = cut(name.strip_suffix(".mcdx").unwrap_or(name), 200);
        let to = free_name(&format!("{name} (nicht gespeichert)"), "");
        let _ = to.parent().map(std::fs::create_dir_all);
        match copy(&self.path, to) {
            Ok(to) => {
                self.forget();
                to
            }
            Err(_) => self.path,
        }
    }
}

/// A free name for a new worksheet in `~/Documents/Hypatia`.
pub fn new_file_name() -> PathBuf {
    free_name("Unbenannt", "-1")
}

fn documents() -> PathBuf {
    #[cfg(windows)]
    if let Some(dir) = known_folders::get_known_folder_path(known_folders::KnownFolder::Documents) {
        return dir;
    }
    std::env::home_dir().unwrap_or_default().join("Documents")
}

/// `name` there, else with a number. `one`: how the first ends.
fn free_name(name: &str, one: &str) -> PathBuf {
    // Tests leave nothing there.
    let temp = || std::env::temp_dir().join("hypatia-home/Documents");
    let dir = if cfg!(test) { temp() } else { documents() }.join("Hypatia");
    let first = std::iter::once(dir.join(format!("{name}{one}.mcdx")));
    let mut all = first.chain((2..).map(|i| dir.join(format!("{name}-{i}.mcdx"))));
    all.find(|p| !p.exists()).unwrap_or_else(|| dir.join(format!("{name}.mcdx")))
}

/// The largest worksheet that is opened.
const MOST: u64 = 1 << 30;

/// The bytes of a worksheet, or in words why there are none.
pub fn read_worksheet(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::ErrorKind;
    read_at_most(path, MOST).map_err(|e| match e.kind() {
        ErrorKind::NotFound => "Die Datei gibt es nicht.".into(),
        ErrorKind::PermissionDenied => "Die Datei darf nicht gelesen werden.".into(),
        _ => e.to_string(),
    })
}

/// Read a file the user chose, unless it is larger than `limit` bytes.
pub fn read_at_most(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    // A pipe or a device would never end, or never begin.
    if !std::fs::metadata(path)?.is_file() {
        return Err(std::io::Error::other("Das ist keine Datei."));
    }
    let mut bytes = vec![];
    std::fs::File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::other("Die Datei ist zu groß."));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hypatia-files-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let name = |e: std::io::Result<std::fs::DirEntry>| e.unwrap().file_name();
        let all = std::fs::read_dir(dir).unwrap().map(name);
        let mut all: Vec<_> = all.map(|n| n.to_string_lossy().into_owned()).collect();
        all.sort();
        all
    }

    #[test]
    fn every_new_worksheet_has_its_own_recovery_copy() {
        let dir = temp("locks");
        let first = dir.join("unbenannt.mcdx");
        let open = || Unsaved::open(&first, None, None);
        let (a, b) = (open().0, open().0);
        assert_eq!((&a.path, &b.path), (&first, &dir.join("unbenannt-2.mcdx")));
        // Closed or crashed: the next one takes it over.
        drop(a);
        assert_eq!(open().0.path, first);
        std::fs::write(dir.join("unbenannt-3.mcdx"), b"x").unwrap();
        let (c, found) = open();
        assert_eq!(c.path, dir.join("unbenannt-3.mcdx"), "first what was left");
        assert_eq!(found.changes.as_deref(), Some(&b"x"[..]));
        drop(c);
        assert_eq!(b.for_file(None).path, first, "or not");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unsaved_changes_go_with_the_file_they_were_made_to() {
        let dir = temp("unsaved");
        let (file, first) = (dir.join("a.mcdx"), dir.join("rec.mcdx"));
        let open = || Unsaved::open(&first, Some(&file), checksum_of(&file));
        let set_time = |p: &Path, secs: u64| {
            let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
            std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
        };
        // A window that crashed after a change.
        let crash = |opening: bool| {
            let _ = std::fs::remove_file(&first);
            std::fs::write(&file, b"one").unwrap();
            let u = open().0;
            u.belongs_to(checksum_of(&file), opening);
            std::fs::write(&u.path, b"changes").unwrap();
            set_time(&file, 1000);
            set_time(&u.path, 2000);
        };
        crash(false);
        let (u, found) = open();
        assert_eq!(found.changes.as_deref(), Some(&b"changes"[..]));
        assert!(found.others.is_empty() && !found.elsewhere);
        // A second window has its own place, and says so.
        let (second, found) = open();
        assert!(found.elsewhere && found.changes.is_none() && found.others.is_empty());
        assert_ne!(second.path, u.path);
        drop((u, second));
        // The file is gone: they are all that is left.
        std::fs::remove_file(&file).unwrap();
        assert!(open().1.changes.is_some());
        // Somebody else changed the file, also if its time says something else; or it was saved since; or the
        // copy brought Hypatia down.
        let handed_over = |what: &str| {
            let (u, mut found) = open();
            assert!(found.changes.is_none() && found.others.len() == 1, "{what}");
            assert_ne!(u.path, first);
            let to = found.others.pop().unwrap().hand_over("ünsaved.mcdx");
            assert!(to.to_string_lossy().contains("ünsaved (nicht gespeichert)"), "{to:?}");
            assert_eq!(std::fs::read(&to).unwrap(), b"changes");
            std::fs::remove_file(to).unwrap();
            assert!(!first.exists());
        };
        crash(false);
        std::fs::write(&file, b"theirs").unwrap();
        set_time(&file, 1000);
        handed_over("changed");
        crash(false);
        set_time(&file, 3000);
        handed_over("older");
        crash(true);
        handed_over("crashed");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn links_permissions_and_long_names_survive_saving() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = temp("kinds");
        std::fs::create_dir(dir.join("in")).unwrap();
        let (file, link) = (dir.join("in/a.mcdx"), dir.join("link.mcdx"));
        std::fs::write(&file, b"one").unwrap();
        let mode = |m: u32| std::fs::set_permissions(&file, PermissionsExt::from_mode(m)).unwrap();
        mode(0o600);
        symlink("in/a.mcdx", &link).unwrap();
        write_atomic(&link, b"two").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        // As long as a name can be: 255 bytes.
        let long = dir.join("ü".repeat(125) + ".mcdx");
        write_atomic(&long, b"one").unwrap();
        let bak = backup_once(&long).unwrap().unwrap();
        assert_eq!(std::fs::read(bak).unwrap(), b"one");
        assert!(recovery_path(Some(&long)).file_name().unwrap().len() < 240);
        // The same place before the file is there and after.
        let new = dir.join("in/../in/neu.mcdx");
        let before = recovery_path(Some(&new));
        std::fs::write(&new, b"x").unwrap();
        assert_eq!(recovery_path(Some(&new)), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn what_cannot_be_written_leaves_everything_as_it_was() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("refused");
        let file = dir.join("a.mcdx");
        std::fs::write(&file, b"one").unwrap();
        let mode = |p: &Path, m| std::fs::set_permissions(p, PermissionsExt::from_mode(m)).unwrap();
        mode(&file, 0o444);
        // Root may do everything.
        let root = std::fs::OpenOptions::new().write(true).open(&file).is_ok();
        if !root {
            assert!(write_atomic(&file, b"two").unwrap_err().contains("nicht geschrieben"));
            mode(&file, 0o644);
            mode(&dir, 0o555);
            assert!(write_atomic(&file, b"two").unwrap_err().contains("nicht geschrieben"));
            assert!(backup_once(&file).is_err());
            mode(&dir, 0o755);
        }
        assert!(write_atomic(&dir.join("weg/a.mcdx"), b"x").unwrap_err().contains("Ordner"));
        assert!(write_atomic(&dir.join("x".repeat(300)), b"x").unwrap_err().contains("Name"));
        assert_eq!(std::fs::read(&file).unwrap(), b"one");
        assert_eq!(names(&dir), ["a.mcdx"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// On a disk of 64 kB, which a user may make for a process of their own. Where that is not allowed, nothing
    /// is tested.
    #[test]
    fn a_full_disk_leaves_everything_as_it_was() {
        const DISK: &str = "HYPATIA_FULL_DISK";
        if let Some(dir) = std::env::var_os(DISK).map(PathBuf::from) {
            let file = dir.join("a.mcdx");
            write_atomic(&file, &[1; 40_000]).unwrap();
            let full = write_atomic(&file, &[2; 50_000]).unwrap_err();
            assert!(full.contains("kein Platz"), "{full}");
            // Half a backup would be taken for the original later.
            assert!(backup_once(&file).unwrap_err().contains("kein Platz"));
            assert!(backup_again(&file).is_err());
            assert_eq!(names(&dir), ["a.mcdx"]);
            assert_eq!(std::fs::read(&file).unwrap(), [1; 40_000]);
            // There is room again.
            write_atomic(&file, &[3; 10_000]).unwrap();
            backup_once(&file).unwrap().unwrap();
            return;
        }
        let dir = temp("disk");
        let run = |script: &str| {
            let mut c = std::process::Command::new("unshare");
            c.args(["-rm", "sh", "-c", script, "sh"]).arg(&dir);
            c.arg(std::env::current_exe().unwrap()).env(DISK, &dir).output()
        };
        let mount = "mount -t tmpfs -o size=64k none \"$1\"";
        if run(mount).is_ok_and(|o| o.status.success()) {
            let test = "files::tests::a_full_disk_leaves_everything_as_it_was";
            let out = run(&format!("{mount} && exec \"$2\" --exact {test}")).unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && said.contains("1 passed"), "{said}");
        } else {
            eprintln!("no disk of its own: not tested");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn atomic_write_backup_and_recovery_names() {
        let dir = temp("names");
        let file = dir.join("a.mcdx");
        write_atomic(&file, b"one").unwrap();
        assert_eq!(backup_once(&file).unwrap(), Some(dir.join("a.mcdx.bak")));
        write_atomic(&file, b"two").unwrap();
        // The first backup stays the original.
        assert_eq!(backup_once(&file).unwrap(), None);
        assert_eq!(std::fs::read(dir.join("a.mcdx.bak")).unwrap(), b"one");
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        assert_eq!(backup_again(&file).unwrap(), dir.join("a.mcdx.2.bak"));
        assert_eq!(names(&dir), ["a.mcdx", "a.mcdx.2.bak", "a.mcdx.bak"]);
        let r = recovery_path(Some(&file));
        let place = r.to_string_lossy().replace('\\', "/").to_lowercase();
        assert!(place.contains("/hypatia/recovery/a-"), "{place}");
        assert_ne!(r, recovery_path(Some(&dir.join("b.mcdx"))));
        // Only files are read, and only as much as fits.
        assert_eq!(read_at_most(&file, 3).unwrap(), b"two");
        assert!(read_at_most(&file, 2).is_err() && read_worksheet(&dir).is_err());
        assert!(read_worksheet(Path::new("/dev/zero")).is_err());
        assert!(read_worksheet(&dir.join("c.mcdx")).unwrap_err().contains("gibt es nicht"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
