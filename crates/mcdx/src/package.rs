//! Zip access with a size cap per entry, and XML parsing with a BOM-tolerant front end.
use crate::Error;
use std::io::{Cursor, Read};
use zip::ZipArchive;
use zip::result::ZipError;

/// Largest uncompressed size accepted for any single zip entry.
pub const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

/// Most attributes one tag can have.
const MOST_ATTRIBUTES: usize = 5000;

/// Most that is unpacked of one file altogether: a small file can say that it holds any amount.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;

pub struct Package<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    /// How much of [`MAX_BYTES`] is left.
    left: u64,
}

impl<'a> Package<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, Error> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))?;
        for i in 0..archive.len() {
            // Mathcad knows none, and it could not be written again.
            if archive.by_index_raw(i)?.encrypted() {
                return Err(Error::Locked);
            }
        }
        Ok(Self { archive, left: MAX_BYTES })
    }

    /// One part of a package that is a package itself.
    pub fn read_inside(
        &mut self,
        name: &str,
        inner: &str,
    ) -> Result<(Vec<u8>, Vec<String>), Error> {
        let bytes = self.read(name)?;
        let mut package = Package { left: self.left, ..Package::open(&bytes)? };
        let found = package.read(inner)?;
        self.left = package.left;
        Ok((found, package.names()))
    }

    /// Copy an entry as it is, without unpacking it: also one that is damaged.
    pub fn copy(
        &mut self,
        name: &str,
        to: &mut zip::ZipWriter<Cursor<Vec<u8>>>,
    ) -> Result<(), Error> {
        if let Some(i) = self.archive.index_for_name(name) {
            to.raw_copy_file(self.archive.by_index_raw(i)?)?;
        }
        Ok(())
    }

    /// `Ok(None)` if the entry does not exist.
    pub fn read_opt(&mut self, name: &str) -> Result<Option<Vec<u8>>, Error> {
        let file = match self.archive.by_name(name) {
            Ok(f) => f,
            Err(ZipError::FileNotFound) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let limit = MAX_ENTRY_BYTES.min(self.left);
        let too_large = || Error::TooLarge { part: name.to_owned(), limit };
        if file.size() > limit {
            return Err(too_large());
        }
        let mut buf = Vec::new();
        file.take(limit + 1).read_to_end(&mut buf)?;
        if buf.len() as u64 > limit {
            return Err(too_large());
        }
        self.left -= buf.len() as u64;
        Ok(Some(buf))
    }

    /// Every entry, in the order of the file.
    pub fn names(&mut self) -> Vec<String> {
        (0..self.archive.len())
            .filter_map(|i| {
                let f = self.archive.by_index_raw(i).ok()?;
                f.name().ok().map(|n| n.into_owned())
            })
            .collect()
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, Error> {
        self.read_opt(name)?.ok_or_else(|| Error::MissingPart(name.to_owned()))
    }

    /// An XML part as a string without BOM.
    pub fn read_xml_opt(&mut self, name: &str) -> Result<Option<String>, Error> {
        self.read_opt(name)?.map(|b| decode(b, name)).transpose()
    }

    /// The text of a part, whatever is wrong with its letters.
    pub fn read_somehow(&mut self, name: &str) -> Option<String> {
        let bytes = self.read_opt(name).ok()??;
        Some(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_owned())
    }
}

/// UTF-8 bytes to text, dropping a leading BOM.
pub fn decode(bytes: Vec<u8>, part: &str) -> Result<String, Error> {
    let s = String::from_utf8(bytes).map_err(|_| Error::Utf8 { part: part.to_owned() })?;
    Ok(match s.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => s,
    })
}

pub fn parse_xml<'a>(text: &'a str, part: &str) -> Result<roxmltree::Document<'a>, Error> {
    // The parser compares each attribute of a tag with all others: with very many it would never end.
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        let end = if rest.starts_with("<!") || rest.starts_with("<?") { 1 } else { tag_end(rest) };
        let tag = &rest[..end.max(1)];
        if tag.len() > MOST_ATTRIBUTES && tag.matches('=').count() > MOST_ATTRIBUTES {
            return Err(Error::Structure(format!("{part} hat zu viele Attribute")));
        }
        rest = &rest[tag.len()..];
    }
    roxmltree::Document::parse(text).map_err(|source| Error::Xml { part: part.to_owned(), source })
}

/// The prefixes every part written here declares, and the default of worksheets.
const NAMES: [(Option<&str>, &str); 8] = [
    (Some("xsi"), "http://www.w3.org/2001/XMLSchema-instance"),
    (Some("ve"), "http://schemas.openxmlformats.org/markup-compatibility/2006"),
    (Some("r"), "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
    (Some("ws"), "http://schemas.mathsoft.com/worksheet50"),
    (Some("ml"), "http://schemas.mathsoft.com/math50"),
    (Some("u"), "http://schemas.mathsoft.com/units10"),
    (Some("p"), "http://schemas.mathsoft.com/provenance10"),
    (None, "http://schemas.mathsoft.com/worksheet50"),
];

/// Where the opening tag at the start of `xml` ends. A `>` can also stand in an attribute.
pub fn tag_end(xml: &str) -> usize {
    let mut quote = None;
    for (i, c) in xml.char_indices() {
        match (quote, c) {
            (Some(q), c) if q == c => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return i,
            _ => {}
        }
    }
    xml.len()
}

/// An element as written in the file. Names declared further up go along where they are not the ones
/// Hypatia declares, so that it means the same elsewhere.
pub fn written(n: roxmltree::Node, src: &str) -> String {
    let raw = &src[n.range()];
    let tag = &raw[..tag_end(raw)];
    let mut names = String::new();
    for ns in n.namespaces() {
        let ours = NAMES.contains(&(ns.name(), ns.uri()));
        let (here, used) = match ns.name() {
            Some("xml") => continue,
            Some(p) => (format!(" xmlns:{p}="), raw.contains(&format!("{p}:"))),
            None => (" xmlns=".to_owned(), true),
        };
        let declared = tag.split_whitespace().any(|w| w.starts_with(here.trim_start()));
        if !ours && used && !declared {
            names += &format!(
                "{here}\"{}\"",
                ns.uri().replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
            );
        }
    }
    if names.is_empty() {
        return raw.to_owned();
    }
    let at = tag.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(tag.len());
    format!("{}{names}{}", &raw[..at], &raw[at..])
}
