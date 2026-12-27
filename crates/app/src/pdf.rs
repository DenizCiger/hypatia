//! PDF export: every page of the sheet as a picture (JPEG) on a PDF page of the paper's size.
//! Written by hand, no PDF library: a worksheet is shown as it looks, which is all a hand-in
//! needs (whoever gets it only has to see the steps).

use hypatia_render::Pixmap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::sheet::{Sheet, page_image};

/// Device pixels per page unit: 96 units are an inch, so this is 240 dpi.
const SCALE: f32 = 2.5;

/// The most pages: the window waits for them. A region can have got lost far below.
pub const MOST_PAGES: usize = 300;

/// The sheet as a PDF file, with header and footer on every page.
pub fn export(sheet: &Sheet) -> Result<Vec<u8>, String> {
    let paper = sheet.body();
    let pages = sheet.page_count();
    if pages > MOST_PAGES {
        return Err(format!(
            "{pages} Seiten sind zu viele. Strg+Ende zeigt, was ganz unten steht."
        ));
    }
    // Each page takes a moment, and none needs another one.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let next = AtomicUsize::new(0);
    let work = || {
        let mine = std::iter::from_fn(|| Some(next.fetch_add(1, Relaxed)).filter(|i| *i < pages));
        let page = |i| jpeg(&page_image(sheet, i, pages, SCALE).ok_or("Bild zu groß")?);
        mine.map(|i| Ok((i, page(i)?))).collect::<Result<Vec<_>, String>>()
    };
    let mut done = std::thread::scope(|s| {
        let all: Vec<_> = (0..threads.min(pages)).map(|_| s.spawn(work)).collect();
        let of = |t: std::thread::ScopedJoinHandle<_>| t.join().unwrap_or(Err("Absturz".into()));
        all.into_iter().map(of).collect::<Result<Vec<_>, String>>()
    })?
    .concat();
    done.sort_unstable_by_key(|(i, _)| *i);
    let jpegs: Vec<_> = done.into_iter().map(|(_, j)| j).collect();
    Ok(assemble(&jpegs, paper.width * 0.75, paper.height * 0.75))
}

fn jpeg(page: &Pixmap) -> Result<(Vec<u8>, u32, u32), String> {
    let (width, height) = (page.width(), page.height());
    let rgb: Vec<u8> = page
        .pixels()
        .iter()
        .flat_map(|c| {
            let c = c.demultiply();
            [c.red(), c.green(), c.blue()]
        })
        .collect();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok((out, width, height))
}

/// How each of ours begins, and hardly another one.
const HEAD: &[u8] =
    b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
2 0 obj\n<< /Type /Pages /Kids [3 0 R";

/// Whether Hypatia wrote this PDF.
pub fn is_own(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut start = vec![];
    let file = std::fs::File::open(path).map(|f| f.take(HEAD.len() as u64).read_to_end(&mut start));
    file.is_ok() && start == HEAD
}

/// Objects: 1 catalog, 2 page tree, then per page: page, content, image.
fn assemble(jpegs: &[(Vec<u8>, u32, u32)], width: f32, height: f32) -> Vec<u8> {
    let mut pdf = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut at = Vec::new();
    let mut object = |pdf: &mut Vec<u8>, body: &[u8]| {
        at.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n", at.len()).bytes());
        pdf.extend(body);
        pdf.extend(b"\nendobj\n");
    };
    object(&mut pdf, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..jpegs.len()).map(|i| format!("{} 0 R", 3 + 3 * i)).collect();
    object(
        &mut pdf,
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), jpegs.len()).as_bytes(),
    );
    for (i, (data, px, py)) in jpegs.iter().enumerate() {
        let first = 3 + 3 * i;
        object(
            &mut pdf,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] \
                 /Resources << /XObject << /Im {} 0 R >> >> /Contents {} 0 R >>",
                first + 2,
                first + 1
            )
            .as_bytes(),
        );
        let draw = format!("q {width:.2} 0 0 {height:.2} 0 0 cm /Im Do Q");
        object(
            &mut pdf,
            format!("<< /Length {} >>\nstream\n{draw}\nendstream", draw.len()).as_bytes(),
        );
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {px} /Height {py} /ColorSpace /DeviceRGB \
             /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            data.len()
        )
        .into_bytes();
        body.extend(data);
        body.extend(b"\nendstream");
        object(&mut pdf, &body);
    }
    let table = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for offset in &at {
        pdf.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    pdf.extend(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", at.len() + 1)
            .bytes(),
    );
    pdf
}

/// Opens the PDF in the program that shows such files, which has a window for printing. Returns what to tell
/// the user.
#[cfg(not(target_os = "linux"))]
pub fn print(pdf: &[u8], title: &str) -> Result<String, String> {
    // Tests open no windows.
    if cfg!(test) {
        return Err("nicht im Test".into());
    }
    let name = title.strip_suffix(".mcdx").unwrap_or(title);
    let name = name.replace(|c: char| c.is_control() || "<>:\"/\\|?*".contains(c), "_");
    let dir = std::env::temp_dir().join("Hypatia");
    std::fs::create_dir_all(&dir).map_err(|e| crate::files::in_words(&e))?;
    // One that is still open there cannot be written again.
    let place =
        |i: u32| dir.join(if i == 0 { format!("{name}.pdf") } else { format!("{name}-{i}.pdf") });
    let file = (0..100).map(place).find(|p| std::fs::write(p, pdf).is_ok());
    let file = file.ok_or("Die Datei dafür lässt sich nicht schreiben.")?;
    open::that_detached(&file).map_err(|e| format!("kein Programm für PDF-Dateien\n{e}"))?;
    Ok("Zum Drucken als PDF geöffnet.\nGedruckt wird in dem Programm, das jetzt aufgeht.".into())
}

/// Send a PDF to the default printer with `lp` (CUPS), else `lpr`; `title` is shown in the list of what is being
/// printed. Returns what to tell the user. This waits until the printer's program has taken it.
#[cfg(target_os = "linux")]
pub fn print(pdf: &[u8], title: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    // Tests waste no paper.
    if cfg!(test) {
        return Err("nicht im Test".into());
    }
    let mut last = String::from(
        "kein Drucker\nDas Paket „cups“ (lp) ist nicht installiert. Als PDF geht es mit Strg+P.",
    );
    for (cmd, option) in [("lp", "-t"), ("lpr", "-T")] {
        let child = Command::new(cmd)
            .args([option, title])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let Ok(mut child) = child else { continue };
        if let Some(mut stdin) = child.stdin.take() {
            // A closed pipe shows up in the exit status below.
            let _ = stdin.write_all(pdf);
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if out.status.success() {
            return Ok(format!("Zum Drucker geschickt ({cmd})"));
        }
        last = refusal(cmd, &String::from_utf8_lossy(&out.stderr));
    }
    Err(last)
}

#[cfg(target_os = "linux")]
/// Why nothing was printed: a few words, on the next line what the printer's program said.
fn refusal(cmd: &str, said: &str) -> String {
    let said = said.trim();
    // `lp` names itself.
    let said = said.strip_prefix(&format!("{cmd}: ")).unwrap_or(said);
    let why = ["No default destination", "no default destination"];
    if why.iter().any(|w| said.contains(w)) {
        format!("kein Standarddrucker\n{cmd}: {said}")
    } else {
        format!("{cmd} meldet einen Fehler\n{cmd}: {said}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "linux")]
    fn a_missing_printer_is_said_in_short() {
        let said = "lp: Error - No default destination available.\n";
        let want = "kein Standarddrucker\nlp: Error - No default destination available.";
        assert_eq!(refusal("lp", said), want);
        assert_eq!(refusal("lpr", "offline"), "lpr meldet einen Fehler\nlpr: offline");
    }

    #[test]
    fn an_empty_sheet_is_one_page() {
        let pdf = export(&Sheet::empty()).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Count 1"));
        assert!(text.contains("/MediaBox [0 0 595."));
    }
}
