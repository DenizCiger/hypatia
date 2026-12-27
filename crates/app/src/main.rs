//! The window of Hypatia, and what it can do without one.
// Without a black window beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod files;
mod flow;
mod keys;
mod paper;
mod pdf;
mod sheet;
mod window;

use std::path::PathBuf;

const USAGE: &str = "hypatia [Datei.mcdx]\nhypatia --png Bild.png [Faktor] Datei.mcdx
hypatia --pdf Ausgabe.pdf Datei.mcdx\nhypatia --print Datei.mcdx\nhypatia --version";
/// For the program's own words. The same as in the PKGBUILD and CHANGELOG.md, see the test below.
pub const VERSION: &str = concat!("Hypatia ", env!("CARGO_PKG_VERSION"));

/// What a report of a fault needs: this program, FriCAS, the system.
fn versions() -> String {
    let fricas = hypatia_cas::version().unwrap_or("FriCAS fehlt oder startet nicht".into());
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="));
    let system = name.unwrap_or(std::env::consts::OS).trim_matches(['"', '\'']);
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    format!("{VERSION}\n{fricas}\n{system} {session}").trim_end().to_owned()
}

/// What was typed is no call of this program.
fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["--png", out, rest @ ..] => {
            let (scale, file) = match rest {
                [file] => (1.0, file),
                [scale, file] => (scale.parse::<f32>()?, file),
                _ => usage(),
            };
            let s = sheet::Sheet::open(file.as_ref())?;
            for p in &s.parts {
                if let Some(e) = &p.error {
                    eprintln!("Fehler bei ({:.0}, {:.0}): {e}", p.x, p.y);
                }
            }
            sheet::image(&s, scale).ok_or("Bild zu groß")?.save_png(out)?;
        }
        ["--pdf", out, file] => {
            let s = sheet::Sheet::open(file.as_ref())?;
            files::write_atomic(out.as_ref(), &pdf::export(&s)?)?;
        }
        ["--print", file] => {
            let s = sheet::Sheet::open(file.as_ref())?;
            println!("{}", pdf::print(&pdf::export(&s)?, &s.file().name)?);
        }
        ["-h" | "--help"] => println!("{USAGE}"),
        ["-V" | "--version"] => println!("{}", versions()),
        [] => window::run(None)?,
        // Not an option of a later version, or one that was mistyped.
        [file] if !file.starts_with('-') => window::run(Some(PathBuf::from(file)))?,
        _ => usage(),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_version_is_the_same_everywhere() {
        let version = env!("CARGO_PKG_VERSION");
        let package = include_str!("../../../packaging/PKGBUILD");
        assert!(package.lines().any(|l| l == format!("pkgver={version}")), "PKGBUILD");
        // The newest one that is described, below what is not published yet.
        let described = include_str!("../../../CHANGELOG.md")
            .lines()
            .filter_map(|l| l.strip_prefix("## "))
            .find(|l| !l.starts_with("Noch nicht"));
        let described = described.and_then(|l| l.split_whitespace().next());
        assert_eq!(described, Some(version), "CHANGELOG.md");
        assert!(super::versions().starts_with(&format!("Hypatia {version}\n")));
    }
}
