//! Writing `.mcdx`: the parts with regions (worksheet, header, footer) and `result.xml` are written
//! afresh; every other part of the
//! original package is copied byte for byte. A new worksheet gets a minimal package.
use crate::format;
use crate::package::{MAX_ENTRY_BYTES, Package, parse_xml, tag_end};
use crate::worksheet::{document, parts, section_tag};
use crate::{Document, Error, Problem};
use hypatia_model::{
    AutoKind, AutoText, Axis, AxisName, Content, DATES, Expr, FORMULA, Label, LineStyle, MAX_DEPTH,
    Math, Op, Opens, PAGE_NUMBERS, Picture, Plot, Region, Side, Symbol, Text, TraceKind, Worksheet,
    Zone, imag_literal,
};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{Cursor, Write};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const WS_NS: &str = r#"xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:ve="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:ws="http://schemas.mathsoft.com/worksheet50" xmlns:ml="http://schemas.mathsoft.com/math50" xmlns:u="http://schemas.mathsoft.com/units10" xmlns:p="http://schemas.mathsoft.com/provenance10" xmlns="http://schemas.mathsoft.com/worksheet50""#;
const DECL: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>";
const SPAN: &str = r#"<Span xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:pw="clr-namespace:Ptc.Wpf;assembly=Ptc.Core">"#;

const TEXT_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/flowDocument";
const FLOW: &str = r##"<FlowDocument FontFamily="Tahoma" FontStyle="Normal" FontWeight="Normal" FontSize="14.6666666666667" Foreground="#FF000000" Background="#00FFFFFF" TextAlignment="Left" xml:lang="de-de" Typography.Variants="Normal" xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" />"##;
/// The font of a new text that fills itself in, as Mathcad writes it.
const AUTO: &str = r##" FontFamily="Tahoma" FontStyle="Normal" FontWeight="Normal" FontSize="14.6666666666667" Foreground="#FF000000" Background="#00FFFFFF" TextAlignment="Left" Typography.Variants="Normal""##;
const SECTION: &str = r##"<Section xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xml:space="preserve" TextAlignment="Left" LineHeight="Auto" IsHyphenationEnabled="False" xml:lang="de-de" FlowDirection="LeftToRight" FontFamily="Tahoma" FontStyle="Normal" FontWeight="Normal" FontStretch="Normal" FontSize="14.6666666666667" Foreground="#FF000000">"##;
const TEXT_PARTS: [(&str, &str); 2] = [
    (
        "_rels/.rels",
        r#"<?xml version="1.0" encoding="utf-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="http://schemas.microsoft.com/wpf/2005/10/xaml/entry" Target="/Xaml/Document.xaml" Id="Rdocument" /></Relationships>"#,
    ),
    (
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="utf-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xaml" ContentType="application/vnd.ms-wpf.xaml+xml" /><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml" /></Types>"#,
    ),
];

const CONTENT_TYPES: &str = "[Content_Types].xml";
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/vnd.openxmlformats-officedocument.mathprocessingml.mathcad.main+xml" /><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml" /><Default Extension="XamlPackage" ContentType="application/zip" /><Default Extension="png" ContentType="image/png" /><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml" /><Override PartName="/docProps/app.xml" ContentType="application/mathcad.extended-properties+xml" /><Override PartName="/mathcad/settings/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.mathprocessingml.mathcad.settings.presentation+xml" /><Override PartName="/mathcad/settings/calculation.xml" ContentType="application/vnd.openxmlformats-officedocument.mathprocessingml.mathcad.settings.calculation+xml" /><Override PartName="/mathcad/result.xml" ContentType="application/vnd.openxmlformats-officedocument.mathprocessingml.mathcad.result+xml" /><Override PartName="/mathcad/integration.xml" ContentType="application/vnd.openxmlformats-officedocument.mathprocessingml.mathcad.integration+xml" /></Types>"#;
const PRESENTATION: &str = "mathcad/settings/presentation.xml";
const IMAGE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

/// The pictures put in since the file was opened that a region shows: part names.
fn new_pictures<'a>(doc: &Document, ws: &'a Worksheet) -> Vec<&'a str> {
    let mut names: Vec<&str> = ws
        .regions
        .iter()
        .filter_map(|r| match &r.content {
            Content::Picture(p) if doc.added.contains_key(&p.part) => Some(p.part.as_str()),
            _ => None,
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The id and the ending of a picture Hypatia put in: `RHypatiaImage0`, `png`.
fn picture_rel(part: &str) -> (String, &str) {
    let name = part.rsplit('/').next().unwrap_or(part);
    let (stem, kind) = name.rsplit_once('.').unwrap_or((name, "png"));
    (format!("R{stem}"), kind)
}

/// A picture's element with its current size. `None` if its contents are not known.
fn picture(doc: &Document, id: u32, p: &Picture) -> Option<String> {
    if doc.added.contains_key(&p.part) {
        let (rel, kind) = picture_rel(&p.part);
        return Some(format!(
            r#"<picture><{kind} item-idref="{rel}" display-width="{}" display-height="{}" /></picture>"#,
            num(p.display_width),
            num(p.display_height)
        ));
    }
    let mut xml = doc.originals.get(&id)?.clone();
    for (name, value) in [("display-width", p.display_width), ("display-height", p.display_height)]
    {
        let start = format!(r#"{name}=""#);
        if let Some(from) = xml.find(&start).map(|i| i + start.len())
            && let Some(len) = xml[from..].find('"')
            && xml[from..from + len].trim().parse::<f64>() != Ok(value)
        {
            xml.replace_range(from..from + len, &num(value));
        }
    }
    Some(xml)
}

/// A text that was changed or is new, to be written as a part of its own.
struct NewText {
    part: String,
    rel: String,
    bytes: Vec<u8>,
    /// The region's `<text>` element up to the formulas in it.
    element: String,
    /// Where they are.
    places: Vec<usize>,
}

fn new_texts(doc: &Document, ws: &Worksheet) -> Result<HashMap<u32, NewText>, Error> {
    let taken = doc.taken()?;
    let read: HashMap<&str, &Text> = (doc.worksheet.regions.iter())
        .filter_map(|o| match &o.content {
            Content::Text(o) => Some((o.part.as_deref()?, o)),
            _ => None,
        })
        .collect();
    let mut out = HashMap::new();
    let mut n = 0;
    for r in &ws.regions {
        let Content::Text(t) = &r.content else { continue };
        let old = t.part.as_deref().and_then(|p| read.get(p).copied());
        let original = doc.originals.get(&r.id);
        // Results in a text are written with it.
        if t.fixed || original.is_some() && old == Some(t) && t.formulas.is_empty() {
            continue;
        }
        let part = loop {
            let stem = format!("HypatiaText{n}");
            n += 1;
            if !taken.contains(&stem) {
                break format!("mathcad/xaml/{stem}.XamlPackage");
            }
        };
        let rel = format!("RHypatiaText{}", n - 1);
        // The font and size of the whole text stay as they were.
        let section = match &t.part {
            Some(p) => section_tag(&document(&doc.part(p)?)?)?,
            None => SECTION.to_owned(),
        };
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        let (document, places) = xaml(&section, t);
        for (name, body) in
            [("Xaml/Document.xaml", document.as_str())].into_iter().chain(TEXT_PARTS)
        {
            z.start_file(name, options.compression_method(zip::CompressionMethod::Deflated))?;
            z.write_all(body.as_bytes())?;
        }
        let flow = original.and_then(|x| {
            let from = x.find("<FlowDocument")?;
            let tag = from + tag_end(&x[from..]) + 1;
            let end = "</FlowDocument>";
            let to = if x[..tag].ends_with("/>") { tag } else { x.find(end)? + end.len() };
            Some(&x[from..to])
        });
        let block = if t.block { r#"is-text-block="true" "# } else { "" };
        let element = format!(r#"<text {block}item-idref="{rel}">{}"#, flow.unwrap_or(FLOW));
        out.insert(r.id, NewText { part, rel, bytes: z.finish()?.into_inner(), element, places });
    }
    Ok(out)
}

/// XAML being written, with the place reached as `text-caret-position` counts: one for each tag
/// and one for each UTF-16 unit.
struct Flow {
    s: String,
    at: usize,
}

impl Flow {
    fn open(&mut self, tag: &str, attrs: &str) {
        let _ = write!(self.s, "<{tag}{attrs}>");
        self.at += 1;
    }

    fn close(&mut self, tag: &str) {
        let _ = write!(self.s, "</{tag}>");
        self.at += 1;
    }

    fn run(&mut self, attrs: &str, s: &str) {
        self.open("Run", attrs);
        self.s.push_str(&esc(s));
        self.at += s.encode_utf16().count();
        self.close("Run");
    }
}

/// The document of a text, and the places of its formulas in it.
fn xaml(section: &str, t: &Text) -> (String, Vec<usize>) {
    let mut f = Flow { s: section.to_owned(), at: 0 };
    let mut places = vec![];
    // The lists open now: what each list and item is.
    let mut open = 0;
    let shut = |f: &mut Flow, open: &mut usize, to: usize| {
        while *open > to {
            f.close("ListItem");
            f.close("List");
            *open -= 1;
        }
    };
    for (i, p) in t.paragraphs.iter().enumerate() {
        let format = t.formats.get(i);
        let lists = format.map_or(&[][..], |f| &f.lists);
        // How many lists go on, and whether the last of them does so with another item.
        let news = lists.iter().position(|l| l.opens != Opens::Nothing).unwrap_or(lists.len());
        if news < open && lists.get(news).is_some_and(|l| l.opens == Opens::Item) {
            shut(&mut f, &mut open, news + 1);
            f.close("ListItem");
            f.open("ListItem", &lists[news].item);
        } else {
            shut(&mut f, &mut open, news);
        }
        for l in &lists[open.min(lists.len())..] {
            f.open("List", &l.list);
            f.open("ListItem", &l.item);
            open += 1;
        }
        f.open("Paragraph", format.map_or("", |f| &f.attrs));
        let mut chars = p.chars();
        let runs = format.map_or(&[][..], |f| &f.runs);
        let rest = (usize::MAX, String::new());
        for (n, attrs) in runs.iter().chain([&rest]) {
            let run: Vec<char> = chars.by_ref().take(*n).collect();
            for piece in run.split_inclusive(|c| matches!(*c, '\n' | FORMULA)) {
                let end = piece.last().filter(|c| matches!(**c, '\n' | FORMULA));
                let text: String =
                    piece[..piece.len() - usize::from(end.is_some())].iter().collect();
                if !text.is_empty() {
                    f.run(attrs, &text);
                }
                match end {
                    Some('\n') => {
                        f.s.push_str("<LineBreak />");
                        f.at += 2;
                    }
                    Some(_) => {
                        places.push(f.at);
                        f.run("", " ");
                    }
                    None => {}
                }
            }
        }
        f.close("Paragraph");
    }
    shut(&mut f, &mut open, 0);
    f.s.push_str("</Section>");
    (f.s, places)
}

/// Each relationship as written, by its id.
fn by_id(xml: &str, part: &str) -> Result<Vec<(String, Relation)>, Error> {
    let parsed = parse_xml(xml, part)?;
    let all = parsed.descendants().filter(|n| n.tag_name().name() == "Relationship");
    let of = |r: roxmltree::Node| {
        let relation = Relation {
            xml: xml[r.range()].to_owned(),
            target: r.attribute("Target").unwrap_or("").trim_start_matches('/').to_owned(),
            shown: matches!(r.attribute("Type"), Some(TEXT_REL | IMAGE_REL)),
        };
        (r.attribute("Id").unwrap_or("").to_owned(), relation)
    };
    Ok(all.map(of).collect())
}

struct Relation {
    xml: String,
    target: String,
    /// A text or picture, which a region shows.
    shown: bool,
}

/// The relationships of a zone whose regions are now `regions`: those of the file that are still in
/// use, those of regions copied here from another zone (`all`), and those of new texts and pictures.
/// Also returns the parts they lead to.
fn relationships(
    own: &[(String, Relation)],
    all: &HashMap<&str, &Relation>,
    regions: &str,
    texts: &HashMap<u32, NewText>,
    pictures: &[&str],
) -> (String, Vec<String>) {
    let mut s = format!(
        r#"{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#
    );
    let mut kept = vec![];
    let mut have: HashSet<&str> = HashSet::new();
    let quoted: HashSet<&str> = regions.split(['"', '\'']).collect();
    let uses = |id: &str| quoted.contains(id);
    for (id, r) in own.iter().filter(|(id, r)| !r.shown || uses(id)) {
        s.push_str(&r.xml);
        kept.push(r.target.clone());
        have.insert(id);
    }
    let mut copied: Vec<_> =
        all.iter().filter(|(id, r)| r.shown && !have.contains(*id) && uses(id)).collect();
    copied.sort_by_key(|(id, _)| **id);
    for (_, r) in copied {
        s.push_str(&r.xml);
        kept.push(r.target.clone());
    }
    let mut texts: Vec<_> = texts.values().filter(|t| uses(&t.rel)).collect();
    texts.sort_by(|a, b| a.part.cmp(&b.part));
    for t in texts {
        let _ =
            write!(s, r#"<Relationship Type="{TEXT_REL}" Target="/{}" Id="{}" />"#, t.part, t.rel);
        kept.push(t.part.clone());
    }
    for part in pictures {
        let rel = picture_rel(part).0;
        if uses(&rel) {
            let _ = write!(s, r#"<Relationship Type="{IMAGE_REL}" Target="/{part}" Id="{rel}" />"#);
            kept.push((*part).to_owned());
        }
    }
    s.push_str("</Relationships>");
    (s, kept)
}

pub fn package(doc: &Document, ws: &Worksheet) -> Result<Vec<u8>, Error> {
    let texts = new_texts(doc, ws)?;
    let pictures = new_pictures(doc, ws);
    // The parts of the file, or of a new one, in their order.
    let blank = if doc.package.is_empty() { new_parts(ws) } else { vec![] };
    let mut file = match doc.package.is_empty() {
        true => None,
        false => Some(Package::open(&doc.package)?),
    };
    let old: Vec<String> = match &mut file {
        Some(f) => f.names(),
        None => blank.iter().map(|(n, _)| (*n).to_owned()).collect(),
    };
    // One that cannot be read must not keep the work from being saved.
    let mut text_of = |name: &str| -> Option<String> {
        let Some(f) = &mut file else {
            return blank.iter().find(|(n, _)| *n == name).map(|(_, text)| text.clone());
        };
        f.read_somehow(name)
    };
    // What is written afresh, by part name.
    let mut new: HashMap<&str, Vec<u8>> = HashMap::new();
    let mut own = vec![];
    for zone in Zone::ALL {
        let rels = parts(zone).1;
        own.push(text_of(rels).and_then(|xml| by_id(&xml, rels).ok()).unwrap_or_default());
    }
    let all: HashMap<&str, &Relation> =
        own.iter().flatten().map(|(id, r)| (id.as_str(), r)).collect();
    let (mut kept, mut result) = (HashSet::new(), 0);
    for (zone, own) in Zone::ALL.into_iter().zip(&own) {
        let (part, rels) = parts(zone);
        let mut regions = String::new();
        for r in in_zone(ws, zone) {
            region(&mut regions, doc, r, &texts, &mut result);
        }
        // A header that cannot be read stays as it is, as long as there is nothing new in it.
        if regions.is_empty() && doc.problems.contains(&Problem::Zone(zone)) {
            kept.extend(own.iter().map(|(_, r)| r.target.clone()));
            continue;
        }
        let (xml, targets) = relationships(own, &all, &regions, &texts, &pictures);
        // Empty ones are only written if they were there.
        if !targets.is_empty() || old.iter().any(|n| n == rels) {
            new.insert(rels, xml.into_bytes());
        }
        kept.extend(targets);
        // An empty header stays as it was.
        if zone == Zone::Sheet || !regions.is_empty() || in_zone(&doc.worksheet, zone).count() > 0 {
            let rest = doc.rest.get(&zone).map_or("", |r| r);
            new.insert(part, zone_xml(zone, &regions, rest).into_bytes());
        }
    }
    new.insert("mathcad/result.xml", results_xml(doc, ws, &texts).into_bytes());
    // Nobody could open it again.
    if let Some((part, _)) = new.iter().find(|(_, xml)| xml.len() as u64 > MAX_ENTRY_BYTES) {
        return Err(Error::TooLarge { part: (*part).to_owned(), limit: MAX_ENTRY_BYTES });
    }
    if !(texts.is_empty() && pictures.is_empty()) {
        let there = text_of(CONTENT_TYPES).filter(|xml| xml.contains("</Types>"));
        let mut xml = there.unwrap_or_else(|| format!("{DECL}{TYPES}"));
        if !texts.is_empty() {
            xml = with_type(&xml, "XamlPackage", "application/zip");
        }
        for kind in pictures.iter().map(|p| picture_rel(p).1) {
            // `image/jpg` is what Mathcad writes.
            xml = with_type(&xml, kind, &format!("image/{kind}"));
        }
        new.insert(CONTENT_TYPES, xml.into_bytes());
    }
    if !doc.package.is_empty()
        && format::differs(&ws.settings, &doc.worksheet.settings)
        && let Some(xml) = text_of(PRESENTATION)
    {
        new.insert(PRESENTATION, format::in_presentation(&xml, &ws.settings).into_bytes());
    }
    // The parts of texts and pictures that no region shows any more go, unless something else in
    // the package uses them.
    let ours = Zone::ALL.map(|z| parts(z).1);
    let shown = all.values().filter(|r| r.shown).map(|r| r.target.as_str());
    let mut gone: HashSet<&str> = shown.filter(|g| !kept.contains(*g)).collect();
    for name in old.iter().filter(|n| n.ends_with(".rels") && !ours.contains(&n.as_str())) {
        let xml = text_of(name).unwrap_or_default();
        gone.retain(|g| !xml.contains(g));
    }

    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let put = |out: &mut ZipWriter<_>, name: &str, bytes: &[u8]| -> Result<(), Error> {
        out.start_file(name, options)?;
        out.write_all(bytes)?;
        Ok(())
    };
    for name in old.iter().filter(|n| !gone.contains(n.as_str())) {
        if let Some(bytes) = new.remove(name.as_str()) {
            put(&mut out, name, &bytes)?;
        } else if let Some(f) = &mut file {
            f.copy(name, &mut out)?;
        } else if let Some((_, text)) = blank.iter().find(|(n, _)| n == name) {
            put(&mut out, name, text.as_bytes())?;
        }
    }
    let mut new: Vec<_> = new.into_iter().collect();
    new.sort_unstable();
    for (name, bytes) in new {
        put(&mut out, name, &bytes)?;
    }
    let mut texts: Vec<_> = texts.into_values().collect();
    texts.sort_by(|a, b| a.part.cmp(&b.part));
    for t in texts {
        put(&mut out, &t.part, &t.bytes)?;
    }
    for p in &pictures {
        put(&mut out, p, &doc.added[*p])?;
    }
    Ok(out.finish()?.into_inner())
}

/// The regions of a zone, in the order in which they are written.
fn in_zone(ws: &Worksheet, zone: Zone) -> impl Iterator<Item = &Region> {
    ws.regions.iter().filter(move |r| r.frame.zone == zone)
}

/// `rest` is what stands beside the regions in the file.
fn zone_xml(zone: Zone, regions: &str, rest: &str) -> String {
    let (name, attrs) = match zone {
        Zone::Sheet => ("worksheet", r#" msg-id="NoMessage""#),
        Zone::Header => ("header", ""),
        Zone::Footer => ("footer", ""),
    };
    format!("<{name}{attrs} {WS_NS}><regions>{regions}</regions>{rest}</{name}>")
}

/// A text that fills itself in, with what it shows now.
fn auto_text(a: &AutoText) -> String {
    let format = if a.format.is_empty() { AUTO } else { &a.format };
    let template = |name: &str, all: &[(&str, &str)], i: usize| {
        format!(r#"<{name} template="{}" />"#, all.get(i).unwrap_or(&all[0]).0)
    };
    let kind = match a.kind {
        AutoKind::PageNumber(i) => template("pageNumber", &PAGE_NUMBERS, i),
        AutoKind::DateSaved(i) => template("dateSaved", &DATES, i),
        AutoKind::FileName => "<fileName />".to_owned(),
        AutoKind::FilePath => "<filePath />".to_owned(),
    };
    format!(
        r#"<fieldText><text><FlowDocument{format} xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"><Paragraph>{}</Paragraph></FlowDocument></text>{kind}</fieldText>"#,
        esc(&a.shown)
    )
}

/// Declare the type of parts with this ending, if the file does not yet.
fn with_type(xml: &str, ending: &str, kind: &str) -> String {
    if xml.contains(&format!(r#"Extension="{ending}""#)) {
        return xml.to_owned();
    }
    let new = format!(r#"<Default Extension="{ending}" ContentType="{kind}" /></Types>"#);
    xml.replacen("</Types>", &new, 1)
}

pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Nothing else may stand in XML: with one of these the file could not be opened again.
            '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// The opening tag at the start of `xml` with this value for an attribute.
fn with_attribute(xml: &str, name: &str, value: &str) -> String {
    let mut at = xml.find(char::is_whitespace).unwrap_or(0);
    let end = tag_end(xml);
    // One attribute after the other: its name, `=` and the value in quotes.
    while let Some(eq) = xml.get(at..end).and_then(|s| s.find('=')).map(|i| at + i) {
        let Some(open) = xml[eq..end].find(['"', '\'']).map(|i| eq + i) else { break };
        let quote = &xml[open..=open];
        let Some(close) = xml[open + 1..].find(quote).map(|i| open + 1 + i) else { break };
        if xml[at..eq].trim() == name {
            return format!("{}{value}{}", &xml[..=open], &xml[close..]);
        }
        at = close + 1;
    }
    let first = xml[..end].find(|c: char| c.is_whitespace() || c == '/').unwrap_or(end);
    format!("{} {name}=\"{value}\"{}", &xml[..first], &xml[first..])
}

fn num(v: f64) -> String {
    // Shortest text that reads back as the same number.
    format!("{v:?}")
}

fn math(m: &Math, result: &mut usize) -> String {
    let kept = m.kept.as_deref();
    let more = kept.map_or("", |k| &k.attributes);
    let mut c = format!(r#"<math{more} resultRef="{result}">"#);
    *result += 1;
    // Mathcad notes the integral's method only where it calculated one, and not where it did so
    // for every value of a range.
    let one = |v: &Expr| !matches!(v, Expr::Matrix { .. });
    HAS_RESULT.with(|h| h.set(m.result.tried || m.result.value.as_ref().is_some_and(one)));
    let mut e = m.expr.clone();
    if e.deeper_than(MAX_DEPTH) {
        // A long result can be too much: neither Mathcad nor Hypatia could open it. It is worked out
        // again.
        e.forget_results();
    }
    // Saved while it is typed.
    e.tidy();
    expr(&mut c, &e);
    if let Some(f) = &m.format {
        c.push_str(&f.xml.0);
    }
    c.push_str(kept.map_or("", |k| &k.rest));
    c.push_str("</math>");
    c
}

/// The attribute that names a stored result.
const REF: &str = " resultRef=\"";

/// The results that XML kept as it was refers to, in order.
fn refs(xml: &str) -> impl Iterator<Item = &str> {
    xml.split(REF).skip(1).filter_map(|x| x.split('"').next())
}

/// XML kept as it was, its results numbered on like the others. [`results_xml`] goes the same way.
fn renumbered(xml: &str, result: &mut usize) -> String {
    let mut parts = xml.split(REF);
    let mut s = parts.next().unwrap_or("").to_owned();
    for p in parts {
        let _ = write!(s, "{REF}{result}{}", &p[p.find('"').unwrap_or(p.len())..]);
        *result += 1;
    }
    s
}

fn region(
    s: &mut String,
    doc: &Document,
    r: &Region,
    texts: &HashMap<u32, NewText>,
    result: &mut usize,
) {
    let content = match &r.content {
        Content::Math(m) => math(m, result),
        Content::Plot(p) => {
            let mut c = String::new();
            plot(&mut c, p, result);
            c
        }
        Content::Text(t) if texts.contains_key(&r.id) => {
            let new = &texts[&r.id];
            let mut c = new.element.clone();
            for (i, (f, at)) in t.formulas.iter().zip(&new.places).enumerate() {
                let Content::Math(m) = &f.content else { continue };
                let _ = write!(
                    c,
                    r#"{}<region region-id="{}" actualWidth="{}" actualHeight="{}" text-caret-position="{at}">{}</region>"#,
                    if i == 0 { "<regions>" } else { "" },
                    f.id,
                    num(f.frame.actual_width),
                    num(f.frame.actual_height),
                    math(m, result)
                );
            }
            if !t.formulas.is_empty() {
                c.push_str("</regions>");
            }
            c + "</text>"
        }
        Content::Picture(p) => match picture(doc, r.id, p) {
            Some(xml) => xml,
            None => return,
        },
        // Unchanged texts are written as they were read.
        Content::Text(_) => match doc.originals.get(&r.id) {
            Some(xml) => renumbered(xml, result),
            None => return,
        },
        Content::Auto(a) => auto_text(a),
        Content::Damaged(x) => {
            let mut xml = renumbered(&x.0, result);
            // It can have been moved, or copied; not everything that is damaged is a region.
            let f = &r.frame;
            if xml[1..].starts_with("region") && !xml.starts_with("<regions") {
                xml = with_attribute(&xml, "region-id", &r.id.to_string());
            }
            for (name, value) in [("top", f.top), ("left", f.left)] {
                // (0 is where it is without one)
                if value != 0.0 || xml[..tag_end(&xml)].contains(name) {
                    xml = with_attribute(&xml, name, &num(value));
                }
            }
            s.push_str(&xml);
            return;
        }
        Content::Raw(x) => renumbered(&x.0, result),
    };
    let f = &r.frame;
    let _ = write!(s, r#"<region region-id="{}""#, r.id);
    if let Some(w) = f.width {
        let _ = write!(s, r#" width="{}""#, num(w));
    }
    if let Some(h) = f.height {
        let _ = write!(s, r#" height="{}""#, num(h));
    }
    let _ = write!(
        s,
        r#" actualWidth="{}" actualHeight="{}" top="{}" left="{}">{content}</region>"#,
        num(f.actual_width),
        num(f.actual_height),
        num(f.top),
        num(f.left)
    );
}

fn limit(s: &mut String, tag: &str, e: &Option<Expr>, result: &mut usize) {
    match e {
        Some(e) => {
            let _ = write!(s, r#"<{tag} resultRef="{result}">"#);
            *result += 1;
            expr(s, e);
        }
        None => {
            let _ = write!(s, "<{tag}><ml:placeholder />");
        }
    }
    let _ = write!(s, "</{tag}>");
}

/// The numbers typed at an axis, with their tags and values, in the order of the file: each has a
/// result after those of the traces, first those of the horizontal axis.
fn limits(a: &Axis) -> [(&'static str, &Option<Expr>, Option<f64>); 3] {
    [
        ("startValue", &a.start, a.start_value),
        ("secondTickValue", &a.second, a.second_value),
        ("endValue", &a.end, a.end_value),
    ]
}

/// The line markers of an axis. A typed value has a result, before those of the limits.
fn markers(s: &mut String, a: &Axis, result: &mut usize) {
    if a.markers.is_empty() {
        return s.push_str("<markers />");
    }
    s.push_str("<markers>");
    for m in &a.markers {
        s.push_str("<marker");
        if m.expr.is_some() {
            let _ = write!(s, r#" resultRef="{result}""#);
            *result += 1;
        }
        let _ = write!(s, r#" display="true" color="{}""#, esc(&m.color));
        if m.line != LineStyle::Solid {
            let line = LineStyle::ALL.iter().find(|(l, _)| *l == m.line).map_or("Solid", |l| l.1);
            let _ = write!(s, r#" line-style="{line}""#);
        }
        if m.weight != 1.0 {
            let _ = write!(s, r#" line-weight="{}""#, m.weight);
        }
        let _ = write!(s, r#" value="{}""#, marker_value(m.value.unwrap_or(0.0)));
        match &m.expr {
            Some(e) => {
                s.push('>');
                expr(s, e);
                s.push_str("</marker>");
            }
            None => s.push_str(" />"),
        }
    }
    s.push_str("</markers>");
}

fn plot(s: &mut String, p: &Plot, result: &mut usize) {
    let _ = write!(
        s,
        r#"<plot origin-positioning="{}"{}{}><xyPlot><title /><legend /><traces>"#,
        p.x.crosses.is_none() && p.y.crosses.is_none(),
        if p.no_names { r#" show-axis-expressions="false""# } else { "" },
        p.attributes
    );
    for t in &p.traces {
        let _ = write!(
            s,
            r##"<trace{} resultRef="{result}"><traceStyle color="{}" symbol="{}" line-weight="{}" line-style="{}">lines</traceStyle></trace>"##,
            // (as in Mathcad, only for a curve over a free variable)
            if t.data.as_ref().is_some_and(|d| d.kind == TraceKind::Parametric && !d.x.is_empty()) {
                format!(r#" num-of-points="{}""#, t.points)
            } else {
                String::new()
            },
            esc(&t.style.color),
            Symbol::ALL.iter().find(|(s, _)| *s == t.style.symbol).map_or("none", |s| s.1),
            t.style.weight,
            LineStyle::ALL.iter().find(|(l, _)| *l == t.style.line).map_or("Solid", |l| l.1),
        );
        *result += 1;
    }
    let _ = write!(
        s,
        r#"</traces><graph-size width="{}" height="{}" /><axes>"#,
        num(p.graph_width),
        num(p.graph_height)
    );
    // Where an axis crosses the other: the number of the mark nearest to zero on the other one, or
    // the edge nearer to zero if zero is outside its scale.
    let cross = |other: &Axis, edges: [&'static str; 2]| match other.scale {
        Some(a) if a.lo > 0.0 => (edges[0], -1),
        Some(a) if a.hi < 0.0 => (edges[1], a.marks() as i64),
        Some(a) => {
            let near = |i: &usize, j: &usize| a.mark(*i).abs().total_cmp(&a.mark(*j).abs());
            // (the later one of two equally near, as recorded)
            ("origin", (0..a.marks()).rev().min_by(near).unwrap_or(0) as i64)
        }
        None => ("origin", 0),
    };
    let mut axes = String::new();
    for (name, legend, axis, other, ys) in
        [("xAxis", "Bottom", &p.x, &p.y, false), ("yAxis", "Right", &p.y, &p.x, true)]
    {
        let sc = axis.scale;
        let at = match axis.crosses {
            Some(i) => ("origin", i as i64),
            None => cross(other, if ys { ["left", "right"] } else { ["bottom", "top"] }),
        };
        let _ = write!(
            axes,
            r#"<{name} rank="1" legend-position="PlotBoundary{legend}" start="{}" end="{}"><axisLine position="{}" positionticmark="{}" legendWidth="{}" /><axisGrid><gridFrequency>{}</gridFrequency><gridLabels display="{}" /><gridLines /><tickMarks display="{}" /></axisGrid><axisLabel />"#,
            plain(sc.map_or(-10.0, |a| a.lo)),
            plain(sc.map_or(10.0, |a| a.hi)),
            at.0,
            at.1,
            plain(axis.legend.unwrap_or(if ys { 68.9166666666667 } else { 71.4666666666667 })),
            sc.map_or(11, |a| a.marks()),
            !axis.no_labels,
            !axis.no_ticks,
        );
        markers(&mut axes, axis, result);
        if let Some(f) = &axis.format {
            axes.push_str(&f.xml.0);
        }
        axes.push_str("<plotEquations>");
        for n in &axis.names {
            axes.push_str("<plotEquation><math>");
            expr(&mut axes, &n.expr);
            axes.push_str("</math><math>");
            expr(&mut axes, &n.unit);
            axes.push_str("</math></plotEquation>");
        }
        let _ = write!(
            axes,
            r#"</plotEquations><xyDomain scale-type="{}" auto-scale="true">"#,
            if axis.log { "logarithmic" } else { "linear" }
        );
        for (tag, e, _) in limits(axis) {
            // Without a second mark there is no element for it.
            if e.is_some() || tag != "secondTickValue" {
                limit(&mut axes, tag, e, result);
            }
        }
        axes.push_str("</xyDomain>");
        let _ = write!(axes, "</{name}>");
    }
    s.push_str(&axes);
    s.push_str("</axes></xyPlot></plot>");
}

/// The left side `f(x, y)` of a function definition as Mathcad stores it: `function(f boundVars(x y))`,
/// with plain variables. `None` for anything else.
fn function_head(s: &mut String, lhs: &Expr) -> bool {
    let Expr::Call { func, args } = lhs else { return false };
    let var = |e: &Expr| match e {
        Expr::Id { name, .. } => {
            Some(Expr::Id { name: name.clone(), label: Some(Label::Variable), contextual: false })
        }
        _ => None,
    };
    let Some(f) = (if **func == Expr::Placeholder { Some(Expr::Placeholder) } else { var(func) })
    else {
        return false;
    };
    let Some(params) = args.iter().map(var).collect::<Option<Vec<_>>>() else { return false };
    s.push_str("<ml:function>");
    expr(s, &f);
    s.push_str("<ml:boundVars>");
    params.iter().for_each(|p| expr(s, p));
    s.push_str("</ml:boundVars></ml:function>");
    true
}

fn op_tag(op: Op) -> &'static str {
    match op {
        Op::Plus => "plus",
        Op::Minus => "minus",
        Op::Neg => "neg",
        Op::Mult => "mult",
        Op::Scale => "scale",
        Op::Div | Op::InlineDiv => "div",
        Op::Pow => "pow",
        Op::Equal => "equal",
        Op::NotEqual => "notEqual",
        Op::Less => "lessThan",
        Op::LessOrEqual => "lessOrEqual",
        Op::Greater => "greaterThan",
        Op::GreaterOrEqual => "greaterOrEqual",
        Op::And => "and",
        Op::ElementOf => "elementOf",
        Op::Or => "or",
        Op::Not => "not",
        Op::Xor => "xor",
        Op::Range => "range",
        Op::Sqrt | Op::NthRoot => "nthRoot",
        Op::Factorial => "factorial",
        Op::Percent => "percent",
        Op::Abs => "absval",
        Op::Norm => "determinant",
        Op::FunctionDerivative => "functionDerivative",
        Op::Index => "indexer",
        Op::Transpose => "transpose",
        Op::Vectorize => "vectorize",
        Op::Conjugate => "conjugate",
        Op::Column => "matcol",
        Op::Row => "matrow",
        Op::Derivative => "derivative",
        Op::PartDerivative => "partDerivative",
        Op::Integral => "integral",
        Op::Summation => "summation",
        Op::Product => "product",
        Op::Limit(_) => "limit",
    }
}

fn label(l: &Label) -> &str {
    match l {
        Label::Variable => "VARIABLE",
        Label::Function => "FUNCTION",
        Label::Keyword => "KEYWORD",
        Label::Constant => "CONSTANT",
        Label::Unit => "UNIT",
        Label::Other(s) => s,
    }
}

/// A number: `<real>`, or `<imag symbol="i">` if it ends in `i` or `j`. `sign` is `-` or empty.
fn number(s: &mut String, sign: &str, v: &str) {
    match imag_literal(v) {
        Some((digits, symbol)) => {
            let _ = write!(s, r#"<ml:imag symbol="{symbol}">{sign}{}</ml:imag>"#, esc(digits));
        }
        None => {
            let _ = write!(s, "<ml:real>{sign}{}</ml:real>", esc(v));
        }
    }
}

/// A result of `a + bi` as Mathcad stores it: `<complex>` with both parts as numbers.
fn complex_result(e: &Expr) -> Option<String> {
    let Expr::Apply { op: op @ (Op::Plus | Op::Minus), args } = e else { return None };
    let [re, im] = args.as_slice() else { return None };
    let signed = |e: &Expr, neg: bool| -> Option<(String, bool)> {
        match e {
            Expr::Real(v) => Some((v.clone(), neg)),
            Expr::Apply { op: Op::Neg, args } => match args.as_slice() {
                [Expr::Real(v)] => Some((v.clone(), !neg)),
                _ => None,
            },
            _ => None,
        }
    };
    let (re, re_neg) = signed(re, false)?;
    let (im, im_neg) = signed(im, *op == Op::Minus)?;
    let (_, symbol) = imag_literal(&im)?;
    imag_literal(&re).is_none().then_some(())?;
    let digits = &im[..im.len() - symbol.len_utf8()];
    Some(format!(
        r#"<ml:complex><ml:real>{}{}</ml:real><ml:imag>{}{}</ml:imag></ml:complex>"#,
        if re_neg { "-" } else { "" },
        esc(&re),
        if im_neg { "-" } else { "" },
        esc(digits)
    ))
}

fn expr(s: &mut String, e: &Expr) {
    let wrap = |s: &mut String, tag: &str, parts: &[&Expr]| {
        let _ = write!(s, "<ml:{tag}>");
        parts.iter().for_each(|p| expr(s, p));
        let _ = write!(s, "</ml:{tag}>");
    };
    match e {
        Expr::Real(v) => number(s, "", v),
        Expr::Matrix { rows, cols, items } => {
            let _ = write!(s, r#"<ml:matrix rows="{rows}" cols="{cols}">"#);
            items.iter().for_each(|a| expr(s, a));
            s.push_str("</ml:matrix>");
        }
        Expr::Str(v) => {
            let _ = write!(s, "<ml:str>{}</ml:str>", esc(v));
        }
        Expr::Id { name, label: l, contextual } => {
            s.push_str("<ml:id");
            if let Some(l) = l {
                let _ = write!(s, r#" labels="{}""#, esc(label(l)));
            }
            if *contextual {
                s.push_str(r#" label-is-contextual="true""#);
            }
            s.push_str(r#" xml:space="preserve">"#);
            match name.sub.as_ref().filter(|s| !s.is_empty()) {
                None => s.push_str(&esc(&name.base)),
                Some(sub) => {
                    let _ = write!(
                        s,
                        "{SPAN}{}<pw:Subscript>{}</pw:Subscript></Span>",
                        esc(&name.base),
                        esc(sub)
                    );
                }
            }
            s.push_str("</ml:id>");
        }
        Expr::Placeholder => s.push_str("<ml:placeholder />"),
        Expr::Parens(a) => wrap(s, "parens", &[a]),
        // Mathcad saves a typed `-5` as one number.
        Expr::Apply { op: Op::Neg, args } if matches!(args.as_slice(), [Expr::Real(v)] if !v.starts_with('-')) => {
            if let [Expr::Real(v)] = args.as_slice() {
                number(s, "-", v);
            }
        }
        Expr::Apply {
            op:
                op @ (Op::Derivative
                | Op::PartDerivative
                | Op::Integral
                | Op::Summation
                | Op::Product
                | Op::Limit(_)),
            args,
        } if big_args(*op, args) => {
            // With a limit at infinity the method is noted even where the integral has no value.
            let noted = IN_EVAL.with(std::cell::Cell::get)
                && (HAS_RESULT.with(std::cell::Cell::get) || hypatia_model::improper(args));
            big(s, *op, args, *op == Op::Integral && noted)
        }
        Expr::Apply { op: Op::Range, args } => {
            s.push_str("<ml:range>");
            args.iter().for_each(|a| expr(s, a));
            s.push_str("</ml:range>");
        }
        Expr::Apply { op, args } => {
            let inline = if *op == Op::InlineDiv { " inline=\"true\"" } else { "" };
            let _ = write!(s, "<ml:apply><ml:{}{inline} />", op_tag(*op));
            // As Mathcad writes it: a root with an empty index.
            if *op == Op::Sqrt {
                s.push_str("<ml:placeholder />");
            }
            args.iter().for_each(|a| expr(s, a));
            s.push_str("</ml:apply>");
        }
        Expr::Call { func, args } => {
            s.push_str("<ml:apply>");
            // An index is `indexer`, the base and the indices.
            match func.as_ref() {
                Expr::Apply { op: Op::Index, args: base } => {
                    s.push_str("<ml:indexer />");
                    base.iter().for_each(|b| expr(s, b));
                }
                f => expr(s, f),
            }
            match args.as_slice() {
                [one] => expr(s, one),
                many => {
                    s.push_str("<ml:sequence>");
                    many.iter().for_each(|a| expr(s, a));
                    s.push_str("</ml:sequence>");
                }
            }
            s.push_str("</ml:apply>");
        }
        Expr::Define { lhs, rhs, global } => {
            let tag = if *global { "globalDefine" } else { "define" };
            let _ = write!(s, "<ml:{tag}>");
            if !function_head(s, lhs) {
                expr(s, lhs);
            }
            expr(s, rhs);
            let _ = write!(s, "</ml:{tag}>");
        }
        Expr::Eval { expr: inner, unit } => {
            s.push_str("<ml:eval>");
            // Evaluated, Mathcad notes the method it chose for every integral in it.
            IN_EVAL.with(|e| e.set(true));
            expr(s, inner);
            IN_EVAL.with(|e| e.set(false));
            if let Some(u) = unit {
                wrap(s, "unitOverride", &[u]);
            }
            s.push_str("</ml:eval>");
        }
        Expr::SymEval { expr: inner, command, result } => {
            s.push_str("<ml:symEval>");
            expr(s, inner);
            match command.as_deref() {
                Some(Expr::Stack(lines)) => {
                    lines.iter().for_each(|c| wrap(s, "command", &[&nested_sequence(c)]))
                }
                Some(c) => wrap(s, "command", &[&nested_sequence(c)]),
                None => {}
            }
            match result.as_deref() {
                // Several solutions are a column vector.
                Some(Expr::Sequence(items)) if !items.is_empty() => {
                    let _ =
                        write!(s, r#"<ml:symResult><ml:matrix rows="{}" cols="1">"#, items.len());
                    items.iter().for_each(|a| expr(s, a));
                    s.push_str("</ml:matrix></ml:symResult>");
                }
                Some(Expr::Sequence(_)) | None => {}
                Some(r) => wrap(s, "symResult", &[r]),
            }
            s.push_str("</ml:symEval>");
        }
        // Only meaningful as a command, where the caller writes each line; kept lossless otherwise.
        Expr::Stack(items) => {
            s.push_str("<ml:sequence>");
            items.iter().for_each(|a| expr(s, a));
            s.push_str("</ml:sequence>");
        }
        Expr::Sequence(items) => {
            s.push_str("<ml:sequence>");
            items.iter().for_each(|a| expr(s, a));
            s.push_str("</ml:sequence>");
        }
        Expr::Raw(x) => s.push_str(&x.0),
    }
}

thread_local! {
    /// Whether the region being written has a stored result.
    static HAS_RESULT: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Writing the formula of an `=`.
    static IN_EVAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn big_args(op: Op, args: &[Expr]) -> bool {
    args.len() == if op == Op::Integral { 4 } else { 3 }
}

/// A derivative, integral, sum or product: `lambda(boundVars(x) body)` and the places around it,
/// in the order of the file (the model keeps the order of the cursor, see [`Op::Derivative`]).
fn big(s: &mut String, op: Op, args: &[Expr], algorithm: bool) {
    let side = match op {
        Op::Limit(Side::Left) => " direction=\"left\"",
        Op::Limit(Side::Right) => " direction=\"right\"",
        _ => "",
    };
    let _ = write!(s, "<ml:apply><ml:{}{side} />", op_tag(op));
    let lambda = |s: &mut String, var: &Expr, body: &Expr| {
        s.push_str("<ml:lambda><ml:boundVars>");
        expr(s, var);
        s.push_str("</ml:boundVars>");
        expr(s, body);
        s.push_str("</ml:lambda>");
    };
    let place = |s: &mut String, tag: &str, e: &Expr| {
        let _ = write!(s, "<ml:{tag}>");
        expr(s, e);
        let _ = write!(s, "</ml:{tag}>");
    };
    match (op, args) {
        (Op::Derivative | Op::PartDerivative, [var, degree, body]) => {
            lambda(s, var, body);
            place(s, "degree", degree);
        }
        (Op::Limit(_), [var, point, body]) => {
            lambda(s, var, body);
            expr(s, point);
        }
        (Op::Integral, [lower, upper, body, var]) => {
            lambda(s, var, body);
            place(s, "lowerBound", lower);
            place(s, "upperBound", upper);
            if algorithm {
                let method =
                    if hypatia_model::improper(args) { "infiniteLimit" } else { "adaptive" };
                let _ = write!(s, "<ml:algorithm>autoSelect-{method}</ml:algorithm>");
            }
        }
        (_, [from, upper, body]) => {
            match from {
                Expr::Apply { op: Op::Equal, args } if args.len() == 2 => {
                    lambda(s, &args[0], body);
                    place(s, "lowerBound", &args[1]);
                }
                var => lambda(s, var, body),
            }
            place(s, "upperBound", upper);
        }
        _ => {}
    }
    s.push_str("</ml:apply>");
}

/// A keyword line with more than two items as Mathcad writes it: the comma nests to the left.
fn nested_sequence(e: &Expr) -> Expr {
    match e {
        Expr::Sequence(items) if items.len() > 2 => {
            let (last, head) = items.split_last().expect("more than two items");
            Expr::Sequence(vec![nested_sequence(&Expr::Sequence(head.to_vec())), last.clone()])
        }
        other => other.clone(),
    }
}

fn results_xml(doc: &Document, ws: &Worksheet, texts: &HashMap<u32, NewText>) -> String {
    let mut s = format!(
        r#"{DECL}<resultsList xmlns:ml="http://schemas.mathsoft.com/math50" xmlns:u="http://schemas.mathsoft.com/units10" xmlns="http://schemas.mathsoft.com/result10">"#
    );
    let mut id = 0;
    for r in Zone::ALL.into_iter().flat_map(|z| in_zone(ws, z)) {
        match &r.content {
            Content::Plot(p) => plot_results(&mut s, p, &mut id),
            Content::Math(m) => math_result(&mut s, m, &mut id),
            Content::Text(t) if texts.contains_key(&r.id) => {
                for f in &t.formulas {
                    if let Content::Math(m) = &f.content {
                        math_result(&mut s, m, &mut id);
                    }
                }
            }
            Content::Text(_) => {
                old_results(&mut s, doc, doc.originals.get(&r.id).map_or("", |x| x), &mut id);
            }
            Content::Raw(x) | Content::Damaged(x) => old_results(&mut s, doc, &x.0, &mut id),
            Content::Picture(_) | Content::Auto(_) => {}
        }
    }
    s.push_str("</resultsList>");
    s
}

/// The results of what is saved as it was: those of the file, with their new numbers.
fn old_results(s: &mut String, doc: &Document, xml: &str, id: &mut usize) {
    for old in refs(xml) {
        match doc.results.get(old) {
            Some(r) => {
                let own = format!(r#"result-id="{old}""#);
                s.push_str(&r.replacen(&own, &format!(r#"result-id="{id}""#), 1));
            }
            None => {
                let _ = write!(s, r#"<resultData result-id="{id}" />"#);
            }
        }
        *id += 1;
    }
}

fn math_result(s: &mut String, m: &Math, id: &mut usize) {
    // The one other word Mathcad was seen to write: saved in the middle of a calculation.
    let pending = m.result.status.as_deref() == Some("Pending");
    let status = if pending { "Pending" } else { "Synchronized" };
    let _ = write!(s, r#"<resultData result-id="{id}" calculation-status="{status}""#);
    // Of a global definition Mathcad keeps no value (recorded).
    let global = matches!(m.expr, Expr::Define { global: true, .. });
    match m.result.value.as_ref().filter(|_| !global) {
        Some(v) => {
            s.push_str("><ml:result>");
            match complex_result(v) {
                Some(c) => s.push_str(&c),
                None => expr(s, v),
            }
            s.push_str("</ml:result></resultData>");
        }
        None => s.push_str(" />"),
    }
    *id += 1;
}

/// The place of a line in a plot: 15 digits if they say which number it is, else 17.
fn marker_value(x: f64) -> String {
    let short = plain(x);
    let digits = short.bytes().filter(u8::is_ascii_digit).count();
    let leading = short.bytes().filter(|b| b.is_ascii_digit()).take_while(|b| *b == b'0').count();
    if digits - leading != 16 || short.contains('E') {
        return short;
    }
    let all = format!("{x:.16e}");
    let (_, exp) = all.split_once('e').unwrap_or((&all, "0"));
    let behind = 16 - exp.parse::<i32>().unwrap_or(0);
    if behind < 0 { short } else { format!("{x:.*}", behind as usize) }
}

/// A number as Mathcad writes it in results: whole numbers without `.0`.
fn plain(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 { format!("{x:.0}") } else { num(x) }
}

fn vector(v: &[f64]) -> String {
    format!("[{}]", v.iter().map(|x| plain(*x)).collect::<Vec<_>>().join(","))
}

fn plot_results(s: &mut String, p: &Plot, id: &mut usize) {
    let span = |v: &[f64]| {
        let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (plain(lo), plain(hi))
    };
    for (i, t) in p.traces.iter().enumerate() {
        // As in Mathcad: a curve with an empty field waits for it.
        let hole = |(x, y): (&AxisName, &AxisName)| {
            x.expr == Expr::Placeholder || y.expr == Expr::Placeholder
        };
        let status = if p.names_of(i).is_some_and(hole) { "Pending" } else { "Synchronized" };
        let _ = write!(s, r#"<resultData result-id="{id}" calculation-status="{status}""#);
        match &t.data {
            Some(d) if !d.x.is_empty() => {
                let (xs, ys) = (span(&d.x), span(&d.y));
                let kind = match d.kind {
                    TraceKind::Parametric => "Parametric",
                    TraceKind::Range => "Range",
                    TraceKind::Vector => "Vector",
                };
                let vec = |v: &[f64]| {
                    format!(
                        r#"<ml:DataVectors VectorsType="Columns" Count="1" VectorLength="{}" ValuesType="Numeric">{}</ml:DataVectors>"#,
                        v.len(),
                        vector(v)
                    )
                };
                let _ = write!(
                    s,
                    r#"><ml:Trace2dResult TraceType="{kind}"><ml:RangeInfo Min="{}" Max="{}" /><ml:ResultInfo Min="{}" Max="{}" /><ml:Data><ml:RangePoints>{}</ml:RangePoints><ml:ResultPoints>{}</ml:ResultPoints></ml:Data></ml:Trace2dResult></resultData>"#,
                    xs.0,
                    xs.1,
                    ys.0,
                    ys.1,
                    vec(&d.x),
                    vec(&d.y)
                );
            }
            _ => s.push_str(" />"),
        }
        *id += 1;
    }
    for a in [&p.x, &p.y] {
        let markers = a.markers.iter().map(|m| (m.expr.is_some(), m.value));
        let limits = limits(a).map(|(_, e, v)| (e.is_some(), v));
        for (_, v) in markers.chain(limits).filter(|(typed, _)| *typed) {
            let _ = write!(s, r#"<resultData result-id="{id}" calculation-status="Synchronized""#);
            match v {
                Some(v) => {
                    let _ = write!(
                        s,
                        "><ml:result><ml:real>{}</ml:real></ml:result></resultData>",
                        plain(v)
                    );
                }
                None => s.push_str(" />"),
            }
            *id += 1;
        }
    }
}

/// The parts of a new worksheet, laid out as Mathcad Prime 11 does.
fn new_parts(ws: &Worksheet) -> Vec<(&'static str, String)> {
    let st = &ws.settings;
    vec![
        (CONTENT_TYPES, format!("{DECL}{TYPES}")),
        ("_rels/.rels", format!(r#"{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="/mathcad/worksheet.xml" Id="Rworksheet" /><Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="/mathcad/header.xml" Id="Rheader" /><Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="/mathcad/footer.xml" Id="Rfooter" /><Relationship Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="/docProps/core.xml" Id="Rcore" /></Relationships>"#)),
        ("docProps/core.xml", r#"<?xml version="1.0" encoding="utf-8"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"><dc:creator xmlns:dc="http://purl.org/dc/elements/1.1/">Hypatia</dc:creator><cp:lastModifiedBy>Hypatia</cp:lastModifiedBy><cp:revision>1</cp:revision></cp:coreProperties>"#.to_owned()),
        ("docProps/app.xml", format!(r#"{DECL}<properties xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns="http://schemas.mathsoft.com/extended-properties"><appVersion>11.0.0.0</appVersion><serializationVersion architecture="x64" Culture="de-AT" UiCulture="de-DE">11.0.0.1</serializationVersion><engineVersion>11.0.0.21</engineVersion><build>2025.03.10.001</build><schemaPropertiesList><schemaProperties name="App" version="1.3.4" /><schemaProperties name="Calculation" version="1.11.0" /><schemaProperties name="Integration" version="1.3.1" /><schemaProperties name="Math" version="5.10.9" /><schemaProperties name="Presentation" version="1.11.0" /><schemaProperties name="Provenance" version="1.3.1" /><schemaProperties name="Result" version="1.8.1" /><schemaProperties name="SimpleTypes" version="1.3.1" /><schemaProperties name="Units" version="12.3.1" /><schemaProperties name="Worksheet" version="5.10.7" /></schemaPropertiesList></properties>"#)),
        ("mathcad/worksheet.xml", String::new()),
        ("mathcad/_rels/worksheet.xml.rels", format!(r#"{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships" />"#)),
        ("mathcad/header.xml", format!(r#"<header {WS_NS}><regions /></header>"#)),
        ("mathcad/footer.xml", format!(r#"<footer {WS_NS}><regions /></footer>"#)),
        ("mathcad/integration.xml", format!(r#"{DECL}<regions xmlns="http://schemas.ptc.com/integration10" />"#)),
        ("mathcad/result.xml", String::new()),
        ("mathcad/settings/calculation.xml", format!(r#"{DECL}<calculation cache-worksheet="true" xmlns="http://schemas.ptc.com/mathcad/settings/calculation10"><builtInVariables array-origin="{}" convergence-tolerance="{}" constraint-tolerance="{}" prn-col-width="8" prn-precision="4" random-seed="1" /><calculationBehavior automatic-recalculation="{}" strings-use-origin="false" matrix-strict-singularity-check="false" exact-boolean="true" units-in-symbolics="false" constants-in-symbolics="false" symbolic-engine="axiom" bin-oct-hex-mode="false" /><units><customUnitSystem base-unit-system="si"><baseUnits /><derivedUnits /></customUnitSystem><currentUnitSystem name="si" /></units></calculation>"#, st.array_origin, num(st.convergence_tolerance), num(st.constraint_tolerance), st.automatic_recalculation)),
        ("mathcad/settings/presentation.xml", format!(r#"{DECL}<presentation xmlns:ws="http://schemas.mathsoft.com/worksheet50" xmlns="http://schemas.ptc.com/mathcad/settings/presentation10"><pageModel paper-code="A4" grid-size="Standard" orientation="Portrait" margin-type="Standard" /><mathRendering><ws:results>{}</ws:results></mathRendering></presentation>"#, format::of_sheet(st, ""))),
    ]
}
