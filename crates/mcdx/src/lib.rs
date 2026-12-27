//! Reads `.mcdx` files into the model.
//!
//! An `.mcdx` is a zip package. Reading is defensive: every zip entry is capped at
//! [`MAX_ENTRY_BYTES`] uncompressed, expression nesting at [`MAX_EXPR_DEPTH`], and malformed
//! input gives an [`Error`], never a panic. XML we do not understand is kept as
//! [`hypatia_model::Expr::Raw`] / [`hypatia_model::Content::Raw`]. What is damaged in a part of the file
//! does not keep the rest from being opened, see [`Problem`]; it stays in the file as it is.
mod error;
mod expr;
mod format;
mod package;
mod settings;
mod worksheet;
mod write;

pub use error::Error;
pub use expr::MAX_DEPTH as MAX_EXPR_DEPTH;
pub use format::{axis_format, result_format};
pub use package::MAX_ENTRY_BYTES;

use hypatia_model::{Content, Settings, Worksheet, Zone};
use package::Package;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// Read the file at `path`.
pub fn read(path: &Path) -> Result<Worksheet, Error> {
    read_bytes(&std::fs::read(path)?)
}

/// Read an `.mcdx` already in memory.
pub fn read_bytes(bytes: &[u8]) -> Result<Worksheet, Error> {
    Ok(Document::from_bytes(bytes.to_vec())?.worksheet)
}

/// Something in a file that cannot be read. The rest can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// So many regions; each is a [`hypatia_model::Content::Damaged`].
    Regions(usize),
    /// The header or the footer.
    Zone(Zone),
    /// The usual settings count.
    Settings,
}

/// The settings of a file, and whether all of them could be read.
fn settings(pkg: &mut Package) -> (Settings, bool) {
    type Apply = fn(&str, &mut Settings) -> Result<(), Error>;
    let parts: [(&str, Apply); 2] = [
        ("mathcad/settings/calculation.xml", settings::apply_calculation),
        ("mathcad/settings/presentation.xml", settings::apply_presentation),
    ];
    let (mut s, mut good) = (Settings::default(), true);
    for (part, apply) in parts {
        let mut new = s.clone();
        match pkg.read_xml_opt(part).and_then(|xml| xml.map_or(Ok(()), |x| apply(&x, &mut new))) {
            Ok(()) => s = new,
            Err(_) => good = false,
        }
    }
    (s, good)
}

/// A worksheet together with the package it came from.
#[derive(Debug, Clone, Default)]
pub struct Document {
    pub worksheet: Worksheet,
    /// Empty for a new worksheet.
    package: Vec<u8>,
    /// Content elements of regions as read, by region id.
    originals: HashMap<u32, String>,
    /// Stored results as read, by their number in the file.
    results: HashMap<String, String>,
    /// Pictures put in since, by part name.
    added: BTreeMap<String, Vec<u8>>,
    /// Above the ids of all regions the file had.
    next_id: u32,
    /// What stands beside the regions of a zone.
    rest: HashMap<Zone, String>,
    problems: Vec<Problem>,
}

impl Document {
    pub fn open(path: &Path) -> Result<Self, Error> {
        Self::from_bytes(std::fs::read(path)?)
    }

    pub fn from_bytes(package: Vec<u8>) -> Result<Self, Error> {
        // Mathcad opens an empty file as an empty worksheet, too.
        if package.is_empty() {
            return Ok(Self::default());
        }
        let mut pkg = Package::open(&package)?;
        let (zones, bad) = worksheet::zones(&mut pkg)?;
        // All of them are worked out again: without them only what Hypatia does not know has none.
        let xml = pkg.read_xml_opt(worksheet::RESULT_PART).ok().flatten();
        let values = worksheet::parse_results(xml.as_deref()).unwrap_or_default();
        let results = xml.and_then(|x| worksheet::result_contents(&x).ok()).unwrap_or_default();
        let mut ids = worksheet::Ids::of(&zones);
        let mut doc = Self { results, ..Self::default() };
        let mut damaged = 0;
        for z in &zones {
            let found = worksheet::parse_regions(z, &values, &mut pkg, &mut ids)?;
            doc.worksheet.regions.extend(found.regions);
            doc.originals.extend(found.originals);
            doc.rest.insert(z.zone, found.rest);
            damaged += found.damaged;
        }
        doc.next_id = ids.next();
        let (settings, good) = settings(&mut pkg);
        doc.worksheet.settings = settings;
        doc.problems.extend((damaged > 0).then_some(Problem::Regions(damaged)));
        doc.problems.extend(bad.into_iter().map(Problem::Zone));
        doc.problems.extend((!good).then_some(Problem::Settings));
        drop(pkg);
        doc.package = package;
        Ok(doc)
    }

    /// What of the file could not be read.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// `ws` as an `.mcdx` package. Parts this crate does not write are copied unchanged from the
    /// file the document was opened from. Results are taken from each math region's result, unless they
    /// make the file too large to be opened again: they are worked out again then.
    pub fn save(&self, ws: &Worksheet) -> Result<Vec<u8>, Error> {
        match write::package(self, ws) {
            Err(Error::TooLarge { .. }) => {
                let mut ws = ws.clone();
                ws.regions.iter_mut().for_each(hypatia_model::Region::forget_results);
                write::package(self, &ws)
            }
            done => done,
        }
    }

    /// Region `to` is a copy of the text or picture region `from`: it is saved with the same
    /// contents. Use a new id ([`Document::free_id`]), since undo can bring old regions back.
    pub fn copy_original(&mut self, from: u32, to: u32) {
        if let Some(xml) = self.originals.get(&from).cloned() {
            self.originals.insert(to, xml);
        }
    }

    /// An id above every region the file had, copied or deleted ones and formulas in texts included.
    pub fn free_id(&self) -> u32 {
        self.originals.keys().max().map_or(0, |id| id + 1).max(self.next_id)
    }

    /// Take in a picture file of type `kind` (`png`, `jpg`, `bmp` or `gif`). Returns the name of its
    /// part; it is saved if a region shows it.
    pub fn add_picture(&mut self, bytes: Vec<u8>, kind: &str) -> Result<String, Error> {
        if bytes.len() as u64 > MAX_ENTRY_BYTES {
            return Err(Error::TooLarge { part: "Bild".to_owned(), limit: MAX_ENTRY_BYTES });
        }
        // The number alone is unique, since the relationship is named after it.
        let taken = self.taken()?;
        let stem = (0..).map(|n| format!("HypatiaImage{n}")).find(|s| !taken.contains(s));
        let name = format!("mathcad/media/{}.{kind}", stem.unwrap_or_default());
        self.added.insert(name.clone(), bytes);
        Ok(name)
    }

    /// Which of the names `HypatiaText0`, `HypatiaImage0`, … are taken: there is such a part, or something
    /// damaged refers to one, which must not find another one there.
    fn taken(&self) -> Result<HashSet<String>, Error> {
        let mut all: Vec<String> = self.added.keys().cloned().collect();
        if !self.package.is_empty() {
            let mut package = Package::open(&self.package)?;
            all.extend(package.names());
            all.extend(
                Zone::ALL.iter().filter_map(|z| package.read_somehow(worksheet::parts(*z).1)),
            );
        }
        all.extend(self.worksheet.regions.iter().filter_map(|r| match &r.content {
            Content::Damaged(x) | Content::Raw(x) => Some(x.0.clone()),
            _ => None,
        }));
        let ours = all.iter().flat_map(|s| s.match_indices("Hypatia").map(|(i, _)| &s[i..]));
        let name = |s: &str| s.chars().take_while(char::is_ascii_alphanumeric).collect::<String>();
        Ok(ours.map(name).collect())
    }

    /// The contents of a part, such as the picture named by [`hypatia_model::Picture::part`].
    pub fn part(&self, name: &str) -> Result<Vec<u8>, Error> {
        if let Some(bytes) = self.added.get(name) {
            return Ok(bytes.clone());
        }
        Package::open(&self.package)?.read(name)
    }
}

#[cfg(test)]
mod tests;
