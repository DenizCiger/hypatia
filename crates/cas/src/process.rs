use crate::background::Stop;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const BEGIN: &str = "@@HYPATIA-BEGIN@@";
const END: &str = "@@HYPATIA-END@@";

pub struct Process {
    child: Child,
    #[cfg(windows)]
    _leash: Option<Leash>,
    /// What is to be written to it. A thread does that: FriCAS may be stuck and take nothing.
    input: Sender<String>,
    lines: Receiver<String>,
    /// The last of what it said about itself, for the message when it has crashed.
    words: Arc<Mutex<VecDeque<String>>>,
    /// Set from outside to give up what is being worked out.
    stop: Stop,
}

/// How long it may take until a stop is noticed.
const LOOK: Duration = Duration::from_millis(20);
/// Counts as a timeout for the callers (`Zeit`): nothing that follows from it is kept.
const STOPPED: &str = "FriCAS: vor der Zeit abgebrochen.";
pub const CRASHED: &str = "FriCAS ist abgestürzt.";
const NOT_STARTED: &str = "FriCAS startet nicht";
const ABSENT: &str = "FriCAS fehlt: ";

/// Whether FriCAS has ended by itself; the message may go on with its last words.
pub fn crashed(message: &str) -> bool {
    message.starts_with(CRASHED)
}

/// Whether there is no answer because of FriCAS and not because of the formula.
pub fn is_failure(message: &str) -> bool {
    crashed(message) || message.starts_with(NOT_STARTED) || message.starts_with(ABSENT)
}

/// What to do when FriCAS is not installed, or `None` if it is.
pub fn missing() -> Option<String> {
    (bundled().is_none() && found("fricas").is_none()).then(absent)
}

/// The folder with the FriCAS that comes with Hypatia under Windows and macOS: `fricas` beside the program, in a
/// macOS app beside its other files. `HYPATIA_FRICAS` is another place.
fn bundled() -> Option<PathBuf> {
    let other = std::env::var_os("HYPATIA_FRICAS").map(PathBuf::from);
    let beside = || {
        let program = std::env::current_exe().ok()?;
        let dir = program.parent()?;
        Some([dir.join("fricas"), dir.join("../Resources/fricas")])
    };
    let mut all = other.into_iter().chain(beside().into_iter().flatten());
    all.find(|d| program_in(d).is_file())
}

fn program_in(folder: &Path) -> PathBuf {
    folder.join("bin").join(format!("FRICASsys{}", std::env::consts::EXE_SUFFIX))
}

/// Its name and version, `FriCAS 1.3.12`, or `None` if it does not start.
pub fn version() -> Option<String> {
    if bundled().is_some() {
        // Only the script that starts it elsewhere knows `--version`. Without input it greets and ends.
        let mut c = command(None);
        let said = c.arg("-nosman").stdin(Stdio::null()).output().ok()?.stdout;
        let said = String::from_utf8_lossy(&said);
        let line = said.lines().find_map(|l| l.split_once("Version: "))?.1;
        let words: Vec<&str> = line.split_whitespace().take(2).collect();
        return Some(words.join(" "));
    }
    let said = Command::new(found("fricas")?).arg("--version").output().ok()?.stdout;
    let said = String::from_utf8_lossy(&said);
    said.lines().find(|l| l.starts_with("FriCAS")).map(|l| l.trim().to_owned())
}

fn absent() -> String {
    if cfg!(any(windows, target_os = "macos")) {
        return format!(
            "{ABSENT}Es gehört in den Ordner „fricas“ neben dem Programm.\nBitte Hypatia noch einmal herunterladen und ganz entpacken."
        );
    }
    let system = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    format!(
        "{ABSENT}{}\nEs rechnet für →. Nach dem Installieren F5 drücken.",
        how_to_install(&system)
    )
}

/// The command for this distribution, from the text of `/etc/os-release`.
fn how_to_install(system: &str) -> &'static str {
    let ids = system.lines().filter_map(|l| l.strip_prefix("ID=").or(l.strip_prefix("ID_LIKE=")));
    for id in ids.flat_map(|v| v.trim_matches(['"', '\'']).split_whitespace()) {
        match id {
            "arch" => return "sudo pacman -S fricas",
            "debian" | "ubuntu" => return "sudo apt install fricas",
            "fedora" => return "sudo dnf install fricas",
            _ => {}
        }
    }
    "bitte das Paket „fricas“ installieren"
}

/// Where a program is that is started by its name.
fn found(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// FriCAS, or `program`. Where there is `setpriv` it ends with us, also if we are killed: in the middle
/// of a long calculation it would not notice for hours that nobody is there any more.
fn command(program: Option<&Path>) -> Command {
    if program.is_none()
        && let Some(folder) = bundled()
    {
        let mut c = Command::new(program_in(&folder));
        c.env("FRICAS", folder);
        no_window(&mut c);
        return c;
    }
    let program = program.map(PathBuf::from).or_else(|| found("fricas"));
    match (program, found("setpriv")) {
        (Some(p), Some(guard)) if p.is_file() => {
            let mut c = Command::new(guard);
            c.args(["--pdeathsig", "KILL"]).arg(p);
            c
        }
        (p, _) => Command::new(p.unwrap_or_else(|| "fricas".into())),
    }
}

/// Windows would open a black window for it.
#[cfg(windows)]
fn no_window(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    c.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn no_window(_: &mut Command) {}

/// Ends FriCAS when this program is gone, also if it was killed. Elsewhere `setpriv` does this.
#[cfg(windows)]
struct Leash(#[expect(dead_code, reason = "held for as long as FriCAS shall live")] win32job::Job);

#[cfg(windows)]
impl Leash {
    fn on(child: &Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        let job = win32job::Job::create_with_limit_info(
            win32job::ExtendedLimitInfo::new().limit_kill_on_job_close(),
        )
        .ok()?;
        job.assign_process(child.as_raw_handle() as isize).ok()?;
        Some(Self(job))
    }
}

impl Process {
    /// That it has crashed, and why, as far as it or the system says so.
    fn last_words(&mut self) -> String {
        // Its output is closed already, the rest follows at once.
        let end = Instant::now() + Duration::from_millis(300);
        let mut status = None;
        while status.is_none() && Instant::now() < end {
            std::thread::sleep(LOOK);
            status = self.child.try_wait().ok().flatten();
        }
        let mut why = Vec::from(self.words.lock().unwrap_or_else(PoisonError::into_inner).clone());
        #[cfg(unix)]
        if let Some(s) = status.and_then(|s| std::os::unix::process::ExitStatusExt::signal(&s)) {
            why.push(format!("Signal {s}"));
        }
        why.insert(0, CRASHED.into());
        why.join("\n")
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Process {
    pub fn start(stop: Stop, program: Option<&Path>) -> Result<Self, String> {
        if stop.is_due() {
            return Err(STOPPED.into());
        }
        let mut child = command(program)
            .arg("-nosman")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => absent(),
                _ => format!("{NOT_STARTED}: {e}"),
            })?;
        let mut stdin = child.stdin.take().ok_or("FriCAS: keine Eingabe")?;
        let stdout = child.stdout.take().ok_or("FriCAS: keine Ausgabe")?;
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let words = Arc::<Mutex<VecDeque<String>>>::default();
        if let Some(errors) = child.stderr.take() {
            let words = words.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(errors).split(b'\n') {
                    let Ok(line) = line else { break };
                    let line: String =
                        String::from_utf8_lossy(&line).trim().chars().take(150).collect();
                    let mut words = words.lock().unwrap_or_else(PoisonError::into_inner);
                    if !line.is_empty() {
                        words.push_back(line);
                    }
                    if words.len() > 2 {
                        words.pop_front();
                    }
                }
            });
        }
        let (input, statements) = channel::<String>();
        std::thread::spawn(move || {
            for s in statements {
                if stdin.write_all(s.as_bytes()).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        let mut p = Self {
            #[cfg(windows)]
            _leash: Leash::on(&child),
            child,
            input,
            lines,
            words,
            stop,
        };
        p.send(
            ")set messages prompt none\n)set messages autoload off\n)set messages type off\n\
             )set output algebra off\n",
        );
        // Wait until it is ready.
        p.ask("output(\"ready\")", Duration::from_secs(30))?;
        Ok(p)
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// If it has ended, that is seen where the answer is read.
    fn send(&mut self, text: &str) {
        let _ = self.input.send(text.into());
    }

    /// Run one statement (a single line) and return what it printed, without line breaks and
    /// spaces: FriCAS wraps long output, and its input form needs no spaces.
    pub fn ask(&mut self, statement: &str, timeout: Duration) -> Result<String, String> {
        if statement.contains('\n') {
            return Err("FriCAS: Anweisung mit Zeilenumbruch".into());
        }
        // Forget anything left over from before.
        while self.lines.try_recv().is_ok() {}
        self.send(&format!("output(\"{BEGIN}\")\n{statement}\noutput(\"{END}\")\n"));
        let deadline = Instant::now() + timeout;
        let mut inside = false;
        let mut out = String::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if self.stop.is_due() {
                return Err(STOPPED.into());
            }
            match self.lines.recv_timeout(left.min(LOOK)) {
                Ok(line) if line.contains(BEGIN) => inside = true,
                Ok(line) if line.contains(END) => break,
                Ok(line) if inside => {
                    // A prompt may share the line: "(5) ->    x^2".
                    let line = match line.find("->") {
                        Some(i) if line.trim_start().starts_with('(') => &line[i + 2..],
                        _ => line.as_str(),
                    };
                    out.extend(line.chars().filter(|c| !c.is_whitespace()));
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) if left > LOOK => {}
                Err(RecvTimeoutError::Timeout) => {
                    return Err("FriCAS: Zeitüberschreitung (über 10 s).".into());
                }
                Err(RecvTimeoutError::Disconnected) => return Err(self.last_words()),
            }
        }
        if out.is_empty() {
            return Err("FriCAS: keine Antwort.".into());
        }
        Ok(out)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::Fricas;
    use hypatia_eval::Symbolic;
    use hypatia_model::{Expr, Op};
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A program that prints what is in `output("…")` like FriCAS, and `more` for other lines.
    fn stand_in(name: &str, more: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hypatia-fricas-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let file = d.join("fricas");
        let text = format!(
            "#!/bin/sh\nd=$(dirname \"$0\")\nwhile read -r l; do case $l in\n\
             'output(\"'*) l=${{l#*\\\"}}; echo \"${{l%%\\\"*}}\";;\n')'*) ;;\n*) {more};;\nesac; done\n"
        );
        std::fs::write(&file, text).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    fn with(program: PathBuf) -> Fricas {
        Fricas { program: Some(program), ..Fricas::default() }
    }

    /// `∫ x·sin(x) dx`: only FriCAS works that out.
    fn integral() -> Expr {
        let x = || Expr::id("x");
        let f = Expr::apply(Op::Mult, [x(), Expr::call(Expr::id("sin"), [x()])]);
        Expr::apply(Op::Integral, [Expr::Placeholder, Expr::Placeholder, f, x()])
    }

    #[test]
    fn without_fricas_the_message_says_what_to_do() {
        let e = with("/nowhere/fricas".into()).symbolic(&integral(), None).unwrap_err();
        let what = if cfg!(target_os = "macos") { "herunterladen" } else { "Installieren" };
        assert!(e.starts_with("FriCAS fehlt: ") && e.contains(what), "{e}");
        assert!(is_failure(&e));
        for (system, command) in [
            ("NAME=\"Arch Linux\"\nID=arch\n", "sudo pacman -S fricas"),
            ("ID=cachyos\nID_LIKE=arch\n", "sudo pacman -S fricas"),
            ("VERSION_ID=\"24.04\"\nID=ubuntu\nID_LIKE=debian\n", "sudo apt install fricas"),
            ("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n", "sudo apt install fricas"),
            ("ID=fedora\n", "sudo dnf install fricas"),
            ("ID=nixos\n", "bitte das Paket „fricas“ installieren"),
            ("", "bitte das Paket „fricas“ installieren"),
        ] {
            assert_eq!(how_to_install(system), command, "{system}");
        }
    }

    #[test]
    fn a_stuck_fricas_that_takes_no_input_is_given_up() {
        let file = stand_in("stuck", "exec sleep 60");
        let mut p = Process::start(Stop::default(), Some(&file)).unwrap();
        // More than fits into the pipe.
        let long = "1+".repeat(200_000) + "1";
        let begin = Instant::now();
        let e = p.ask(&long, Duration::from_millis(300)).unwrap_err();
        assert!(e.contains("Zeit"), "{e}");
        assert!(begin.elapsed() < Duration::from_secs(5));
        // And a stop is noticed.
        p.stop.set(Some(Instant::now()));
        assert_eq!(p.ask("1", Duration::from_secs(60)).unwrap_err(), STOPPED);
        drop(p);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn after_a_crash_the_formula_is_worked_out_with_a_new_fricas() {
        let real = match bundled() {
            Some(folder) => format!("env FRICAS='{0}' '{0}/bin/FRICASsys'", folder.display()),
            None => found("fricas").expect("needs FriCAS").display().to_string(),
        };
        // The first one ends in the middle, the second is a real one.
        let file = stand_in("once", "echo gone >\"$d/gone\"; exit 1");
        let text = std::fs::read_to_string(&file).unwrap();
        let first = format!("d=$(dirname \"$0\")\n[ -e \"$d/gone\" ] && exec {real} \"$@\"\n");
        std::fs::write(&file, text.replacen("d=$(dirname \"$0\")\n", &first, 1)).unwrap();
        let got = with(file.clone()).symbolic(&integral(), None);
        assert!(file.with_file_name("gone").exists());
        assert_eq!(got, Fricas::new().symbolic(&integral(), None));
        assert!(got.is_ok(), "{got:?}");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_formula_that_always_ends_fricas_says_so_and_the_next_one_works() {
        let file = stand_in("always", "echo x >>\"$d/ends\"; exit 1");
        let mut f = with(file.clone());
        assert_eq!(f.symbolic(&integral(), None), Err(CRASHED.into()));
        assert_eq!(
            std::fs::read_to_string(file.with_file_name("ends")).unwrap().lines().count(),
            2
        );
        // What it says itself is passed on.
        let talks = stand_in("talks", "echo 'failed to allocate' >&2; exit 1");
        f.program = Some(talks.clone());
        let e = f.symbolic(&integral(), None).unwrap_err();
        assert_eq!(e, format!("{CRASHED}\nfailed to allocate"));
        assert!(is_failure(&e));
        let _ = std::fs::remove_dir_all(talks.parent().unwrap());
        f.program = None;
        assert!(f.symbolic(&integral(), None).is_ok());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
