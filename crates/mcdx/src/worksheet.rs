//! `worksheet.xml`, `result.xml`, the relationships part and text parts.
use crate::Error;
use crate::expr::parse_expr;
use crate::package::{Package, decode, parse_xml, tag_end, written};
use crate::write::esc;
use hypatia_model::{
    AutoKind, AutoText, Axis, AxisName, Content, DATES, Expr, FORMULA, Frame, Kept, LineStyle,
    ListLevel, Marker, Math, MathResult, NumberStyle, Opens, PAGE_NUMBERS, ParagraphFormat,
    Picture, Plot, RawXml, Region, ResultFormat, Symbol, Text, Trace, TraceStyle, Zone,
};
use roxmltree::Node;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write;

pub const WORKSHEET_PART: &str = "mathcad/worksheet.xml";
pub const HEADER_PART: &str = "mathcad/header.xml";
pub const FOOTER_PART: &str = "mathcad/footer.xml";
pub const RESULT_PART: &str = "mathcad/result.xml";
pub const RELS_PART: &str = "mathcad/_rels/worksheet.xml.rels";

/// The part with the regions of a zone, and the one with their relationships.
pub fn parts(zone: Zone) -> (&'static str, &'static str) {
    match zone {
        Zone::Sheet => (WORKSHEET_PART, RELS_PART),
        Zone::Header => (HEADER_PART, "mathcad/_rels/header.xml.rels"),
        Zone::Footer => (FOOTER_PART, "mathcad/_rels/footer.xml.rels"),
    }
}

/// The regions of a zone as in the file.
pub struct ZoneXml {
    pub zone: Zone,
    pub xml: String,
    rels: HashMap<String, String>,
    /// Added to every region's id, so that no two regions of the package have the same.
    pub shift: u32,
}

/// The worksheet, and header and footer if there are any. A header or footer that cannot be read is
/// left out and named in the second list.
pub fn zones(pkg: &mut Package) -> Result<(Vec<ZoneXml>, Vec<Zone>), Error> {
    let (mut out, mut bad) = (vec![], vec![]);
    let mut used: HashSet<u32> = HashSet::new();
    for zone in Zone::ALL {
        let (part, rels) = parts(zone);
        let xml = match pkg.read_xml_opt(part) {
            Ok(Some(xml)) => xml,
            Ok(None) if zone == Zone::Sheet => return Err(Error::MissingPart(part.to_owned())),
            Ok(None) => continue,
            Err(e) if zone == Zone::Sheet => return Err(e),
            Err(_) => {
                bad.push(zone);
                continue;
            }
        };
        // Without them what needs them is damaged, the rest is not.
        let rels = parse_rels(pkg.read_somehow(rels).as_deref(), rels).unwrap_or_default();
        let ids = parse_xml(&xml, part).map(|doc| -> HashSet<u32> {
            let all = doc.descendants().filter(|n| name_is(*n, "region"));
            all.filter_map(wanted_id).collect()
        });
        let ids = match ids {
            Ok(ids) => ids,
            Err(e) if zone == Zone::Sheet => return Err(e),
            Err(_) => {
                bad.push(zone);
                continue;
            }
        };
        let next = used.iter().max().map_or(0, |id| id.saturating_add(1));
        let shift = if used.is_disjoint(&ids) { 0 } else { next };
        used.extend(ids.iter().map(|id| id.saturating_add(shift)));
        out.push(ZoneXml { zone, xml, rels, shift });
    }
    Ok((out, bad))
}

/// The id a region has in the file. Nobody has so many regions: larger ones could not be counted on.
fn wanted_id(r: Node) -> Option<u32> {
    r.attribute("region-id")?.trim().parse().ok().filter(|id| *id < 1 << 30)
}

/// Gives every region an id of its own: the one in the file, or a new one if that is missing or taken.
#[derive(Default)]
pub struct Ids {
    used: HashSet<u32>,
    next: u32,
}

impl Ids {
    /// Those that are in the file, so that new ones are none of them.
    pub fn of(zones: &[ZoneXml]) -> Self {
        let mut next = 0;
        for z in zones {
            let Ok(doc) = parse_xml(&z.xml, parts(z.zone).0) else { continue };
            let ids = doc.descendants().filter(|n| name_is(*n, "region")).filter_map(wanted_id);
            next = next.max(ids.max().map_or(0, |id| id.saturating_add(z.shift) + 1));
        }
        Self { used: HashSet::new(), next }
    }

    fn take(&mut self, id: Option<u32>, shift: u32) -> u32 {
        let id = id.map(|id| id.saturating_add(shift)).filter(|id| self.used.insert(*id));
        id.unwrap_or_else(|| {
            self.next += 1;
            self.used.insert(self.next - 1);
            self.next - 1
        })
    }

    /// Above all of them.
    pub fn next(&self) -> u32 {
        self.next
    }
}

const DOCUMENT_PART: &str = "Xaml/Document.xaml";

fn name_is(n: Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}

fn elements<'a, 'i>(n: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(|c| c.is_element())
}

fn num(n: Node, attr: &str) -> Result<Option<f64>, Error> {
    match n.attribute(attr) {
        None => Ok(None),
        Some(v) => match v.trim().parse::<f64>() {
            Ok(x) if x.is_finite() => Ok(Some(x)),
            _ => Err(Error::BadValue { what: attr.to_owned(), value: v.to_owned() }),
        },
    }
}

fn required<'a>(n: Node<'a, '_>, attr: &str) -> Result<&'a str, Error> {
    n.attribute(attr).ok_or_else(|| Error::MissingAttr {
        element: n.tag_name().name().to_owned(),
        attr: attr.to_owned(),
    })
}

fn required_num(n: Node, attr: &str) -> Result<f64, Error> {
    num(n, attr)?.ok_or_else(|| Error::MissingAttr {
        element: n.tag_name().name().to_owned(),
        attr: attr.to_owned(),
    })
}

/// `Id` to `Target` without the leading slash. An absent part gives an empty map.
fn parse_rels(xml: Option<&str>, part: &str) -> Result<HashMap<String, String>, Error> {
    let mut map = HashMap::new();
    if let Some(xml) = xml {
        let doc = parse_xml(xml, part)?;
        for r in doc.descendants().filter(|n| name_is(*n, "Relationship")) {
            if let (Some(id), Some(target)) = (r.attribute("Id"), r.attribute("Target")) {
                map.insert(id.to_owned(), target.trim_start_matches('/').to_owned());
            }
        }
    }
    Ok(map)
}

/// `result-id` to stored result. An absent part gives an empty map.
pub fn parse_results(xml: Option<&str>) -> Result<HashMap<String, MathResult>, Error> {
    let mut map = HashMap::new();
    let Some(xml) = xml else {
        return Ok(map);
    };
    let doc = parse_xml(xml, RESULT_PART)?;
    for d in doc.descendants().filter(|n| name_is(*n, "resultData")) {
        let Some(id) = d.attribute("result-id") else { continue };
        // One that cannot be read is worked out again like all the others.
        let value = match elements(d).find(|c| name_is(*c, "result")) {
            None => None,
            Some(r) => match elements(r).collect::<Vec<_>>().as_slice() {
                [] => None,
                [e] => parse_expr(*e, xml, 0).ok(),
                _ => Some(Expr::Raw(RawXml(written(r, xml)))),
            },
        };
        let status = d.attribute("calculation-status").map(str::to_owned);
        map.insert(id.to_owned(), MathResult { status, value, tried: false });
    }
    Ok(map)
}

/// What is in a zone.
#[derive(Default)]
pub struct ZoneContents {
    /// In file order.
    pub regions: Vec<Region>,
    /// Each region's content element as written in the file, by region id: text and pictures are
    /// saved again from these, unchanged.
    pub originals: HashMap<u32, String>,
    /// How many of the regions are damaged.
    pub damaged: usize,
    /// What stands beside the regions; Mathcad Prime 11 writes nothing there.
    pub rest: String,
}

pub fn parse_regions(
    z: &ZoneXml,
    results: &HashMap<String, MathResult>,
    pkg: &mut Package,
    ids: &mut Ids,
) -> Result<ZoneContents, Error> {
    let (part, _) = parts(z.zone);
    let name = match z.zone {
        Zone::Sheet => "worksheet",
        Zone::Header => "header",
        Zone::Footer => "footer",
    };
    let doc = parse_xml(&z.xml, part)?;
    let root = doc.root_element();
    if !name_is(root, name) {
        return Err(Error::Structure(format!(
            "{part} beginnt mit <{}> statt <{name}>",
            root.tag_name().name()
        )));
    }
    let mut out = ZoneContents::default();
    for n in elements(root).filter(|n| !name_is(*n, "regions")) {
        out.rest += &written(n, &z.xml);
    }
    for container in elements(root).filter(|n| name_is(*n, "regions")) {
        for n in elements(container) {
            let region = name_is(n, "region");
            let read = region.then(|| parse_content_of(n, &z.xml, &z.rels, results, pkg));
            let mut content = read.and_then(Result::ok).unwrap_or_else(|| {
                out.damaged += usize::from(region);
                Content::Damaged(RawXml(written(n, &z.xml)))
            });
            let id = ids.take(wanted_id(n), z.shift);
            if let Content::Text(t) = &mut content {
                t.formulas.iter_mut().for_each(|f| f.id = ids.take(Some(f.id), z.shift));
            }
            if let Some(c) = single(n) {
                out.originals.insert(id, written(c, &z.xml));
            }
            let frame = Frame { zone: z.zone, ..frame_of(n) };
            out.regions.push(Region { id, frame, content });
        }
    }
    Ok(out)
}

/// The largest page is not 1200 units high, so this is some thousand pages. Further out there is
/// nothing but damage, and distances there have no meaning any more in single precision.
const FARTHEST: f64 = 4_000_000.0;
/// How far right something can be, or how large.
const WIDEST: f64 = 100_000.0;

/// What is missing or no number counts as nothing, what is beyond the left or upper edge comes to it
/// (as recorded).
fn frame_of(r: Node) -> Frame {
    let of = |name| num(r, name).ok().flatten();
    let size = |name| of(name).filter(|v| *v >= 0.0).map(|v| v.min(WIDEST));
    Frame {
        zone: Zone::Sheet,
        left: of("left").unwrap_or(0.0).clamp(0.0, WIDEST) + 0.0,
        top: of("top").unwrap_or(0.0).clamp(0.0, FARTHEST) + 0.0,
        width: size("width"),
        height: size("height"),
        actual_width: size("actualWidth").unwrap_or(0.0),
        actual_height: size("actualHeight").unwrap_or(0.0),
    }
}

/// A text that fills itself in; `None` for what Hypatia does not know, which is kept as written.
fn auto_text(c: Node, src: &str) -> Option<AutoText> {
    let [text, kind] = elements(c).collect::<Vec<_>>()[..] else { return None };
    let flow = single(text).filter(|f| name_is(text, "text") && name_is(*f, "FlowDocument"))?;
    let paragraph = single(flow).filter(|p| name_is(*p, "Paragraph"))?;
    if paragraph.attributes().len() > 0 || elements(paragraph).next().is_some() {
        return None;
    }
    let template = kind.attribute("template");
    let entry = |all: &[(&str, &str)]| all.iter().position(|(t, _)| Some(*t) == template);
    let kind = match kind.tag_name().name() {
        "pageNumber" => AutoKind::PageNumber(entry(&PAGE_NUMBERS)?),
        "dateSaved" => AutoKind::DateSaved(entry(&DATES)?),
        "fileName" => AutoKind::FileName,
        "filePath" => AutoKind::FilePath,
        _ => return None,
    };
    // They would have no meaning where they are written again.
    if flow.attributes().any(|a| a.namespace().is_some_and(|n| n != roxmltree::NS_XML_URI)) {
        return None;
    }
    let shown = paragraph.text().unwrap_or("").to_owned();
    Some(AutoText { kind, format: attributes(flow, src), shown })
}

/// What a region holds. Nothing or several things: that is no region.
fn parse_content_of(
    r: Node,
    src: &str,
    rels: &HashMap<String, String>,
    results: &HashMap<String, MathResult>,
    pkg: &mut Package,
) -> Result<Content, Error> {
    let c = single(r).ok_or_else(|| Error::Structure("region".to_owned()))?;
    parse_content(c, src, rels, results, pkg)
}

fn parse_content(
    c: Node,
    src: &str,
    rels: &HashMap<String, String>,
    results: &HashMap<String, MathResult>,
    pkg: &mut Package,
) -> Result<Content, Error> {
    let raw = || Content::Raw(RawXml(written(c, src)));
    match c.tag_name().name() {
        "math" => {
            let mut all = elements(c).peekable();
            let Some(e) = all.next() else { return Ok(raw()) };
            let format = all.next_if(|f| name_is(*f, "resultFormat"));
            let format = format.map(|f| result_format(f, src));
            let mut kept = Kept::default();
            for n in all {
                if !name_is(n, "formattingOverride") {
                    return Ok(raw());
                }
                kept.rest += &written(n, src);
            }
            for a in c.attributes().filter(|a| a.name() != "resultRef") {
                if a.namespace().is_some() {
                    return Ok(raw());
                }
                kept.off |= a.name() == "disable-calc" && a.value().trim() == "true";
                let _ = write!(kept.attributes, r#" {}="{}""#, a.name(), esc(a.value()));
            }
            let result = c.attribute("resultRef").and_then(|k| results.get(k)).cloned();
            Ok(Content::Math(Math {
                expr: parse_expr(e, src, 0)?,
                result: result.unwrap_or_default(),
                format,
                kept: (kept != Kept::default()).then(|| Box::new(kept)),
            }))
        }
        "text" => {
            let part = lookup(rels, required(c, "item-idref")?)?;
            // Formulas in a text are regions of its own.
            let mut formulas = vec![];
            // It is written again as it is, up to its end.
            let flow = c.descendants().filter(|n| name_is(*n, "FlowDocument")).collect::<Vec<_>>();
            let plain = |n: &Node| src[n.range()].starts_with("<FlowDocument");
            let mut known = match flow.as_slice() {
                [] => true,
                [n] => plain(n) && n.parent() == Some(c),
                _ => false,
            };
            for n in elements(c).filter(|n| !name_is(*n, "FlowDocument")) {
                known &= name_is(n, "regions");
                for r in elements(n) {
                    let at = r.attribute("text-caret-position").and_then(|v| v.trim().parse().ok());
                    let math = single(r).is_some_and(|m| name_is(m, "math"));
                    match at {
                        Some(at) if math && name_is(r, "region") => {
                            let content = parse_content_of(r, src, rels, results, pkg)?;
                            known &= matches!(content, Content::Math(_));
                            if matches!(content, Content::Math(_)) {
                                // One that is missing gets a new one, like one that is taken.
                                let id = wanted_id(r).unwrap_or(0);
                                formulas.push((at, Region { id, frame: frame_of(r), content }));
                            }
                        }
                        _ => known = false,
                    }
                }
            }
            let mut text = read_text(pkg, &part, formulas)?;
            text.block = c.attribute("is-text-block") == Some("true");
            text.fixed |= !known;
            Ok(Content::Text(text))
        }
        "picture" => match single(c) {
            // `png`, `jpg`, `bmp`, `gif`, or `unknown` for other endings.
            Some(p) if p.has_attribute("item-idref") && p.has_attribute("display-width") => {
                Ok(Content::Picture(Picture {
                    part: lookup(rels, required(p, "item-idref")?)?,
                    display_width: required_num(p, "display-width")?.clamp(1.0, WIDEST),
                    display_height: required_num(p, "display-height")?.clamp(1.0, WIDEST),
                }))
            }
            _ => Ok(raw()),
        },
        "fieldText" => Ok(auto_text(c, src).map_or_else(raw, Content::Auto)),
        "plot" => Ok(parse_plot(c, src).map_or_else(raw, |p| Content::Plot(Box::new(p)))),
        _ => Ok(raw()),
    }
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    elements(n).find(|c| name_is(*c, name))
}

/// An x-y plot as Mathcad Prime 11 writes it; `None` for any other shape (kept as written).
fn parse_plot(c: Node, src: &str) -> Option<Plot> {
    let xy = single(c).filter(|n| name_is(*n, "xyPlot"))?;
    let mut attributes = String::new();
    for a in c.attributes() {
        match a.name() {
            "origin-positioning" | "show-axis-expressions" | "resultRef" => {}
            // Switched off, its curves would have to stay as they are.
            "disable-calc" => return None,
            name => {
                let _ = write!(attributes, r#" {name}="{}""#, esc(a.value()));
            }
        }
    }
    let size = child(xy, "graph-size")?;
    let axes = child(xy, "axes")?;
    // What Hypatia has no place for must not get lost by saving.
    let bare = |n: Node| {
        elements(n).next().is_none()
            && n.attributes().len() == 0
            && n.text().is_none_or(|t| t.trim().is_empty())
    };
    let empty = |n: Node, name: &str| child(n, name).is_none_or(bare);
    if !empty(xy, "title") || !empty(xy, "legend") {
        return None;
    }
    let at_zero = c.attribute("origin-positioning") != Some("false");
    let one = |n: Node| -> Option<Expr> { parse_expr(single(n)?, src, 0).ok() };
    let axis = |name: &str| -> Option<Axis> {
        let a = child(axes, name)?;
        let grid = child(a, "axisGrid")?;
        let shown = |name| match child(grid, name)?.attribute("display")? {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
        if !empty(a, "axisLabel") || !empty(grid, "gridLines") {
            return None;
        }
        let markers = child(a, "markers")
            .into_iter()
            .flat_map(elements)
            .map(|m| marker(m, src))
            .collect::<Option<Vec<_>>>()?;
        let line = child(a, "axisLine")?;
        let crosses = match line.attribute("positionticmark") {
            Some(i) if !at_zero => i.trim().parse().ok(),
            _ => None,
        };
        let names = elements(child(a, "plotEquations")?)
            .filter(|e| name_is(*e, "plotEquation"))
            .map(|e| {
                let mut parts = elements(e).filter(|m| name_is(*m, "math"));
                let expr = one(parts.next()?)?;
                let unit = parts.next().map_or(Some(Expr::Placeholder), one)?;
                Some(AxisName { expr, unit })
            })
            .collect::<Option<Vec<_>>>()?;
        let dom = child(a, "xyDomain")?;
        let log = match dom.attribute("scale-type")? {
            "linear" => false,
            "logarithmic" => true,
            _ => return None,
        };
        if names.is_empty() {
            return None;
        }
        let limit = |name: &str| -> Option<Option<Expr>> {
            Some(one(child(dom, name)?)?).map(|e| (e != Expr::Placeholder).then_some(e))
        };
        let second = match child(dom, "secondTickValue") {
            Some(_) => limit("secondTickValue")?,
            None => None,
        };
        let (start, end) = (limit("startValue")?, limit("endValue")?);
        Some(Axis {
            names,
            start,
            second,
            end,
            log,
            no_ticks: !shown("tickMarks")?,
            no_labels: !shown("gridLabels")?,
            format: child(a, "numberFormat").map(|f| result_format(f, src)),
            markers,
            crosses,
            legend: num(line, "legendWidth").ok().flatten(),
            ..Axis::default()
        })
    };
    let (x, y) = (axis("xAxis")?, axis("yAxis")?);
    let traces = elements(child(xy, "traces")?)
        .filter(|t| name_is(*t, "trace"))
        .map(|t| {
            let points =
                t.attribute("num-of-points").map_or(Some(500), |n| n.trim().parse().ok())?;
            let points: u32 = points;
            Some(Trace {
                style: trace_style(child(t, "traceStyle")?)?,
                points: points.clamp(2, MOST_POINTS),
                data: None,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let room = |v: &f64| (1.0..=WIDEST).contains(v);
    if traces.len() != x.names.len().max(y.names.len()) {
        return None;
    }
    Some(Plot {
        traces,
        graph_width: num(size, "width").ok()?.filter(room)?,
        graph_height: num(size, "height").ok()?.filter(room)?,
        x,
        y,
        no_names: c.attribute("show-axis-expressions") == Some("false"),
        attributes,
    })
}

/// More than any menu offers.
const MOST_POINTS: u32 = 100_000;
/// The widest line.
const THICKEST: f64 = 100.0;

/// A line marker of an axis.
fn marker(m: Node, src: &str) -> Option<Marker> {
    if !name_is(m, "marker") || m.attribute("display") != Some("true") {
        return None;
    }
    let line = m.attribute("line-style").unwrap_or("Solid");
    Some(Marker {
        expr: match single(m) {
            Some(e) => Some(parse_expr(e, src, 0).ok()?).filter(|e| *e != Expr::Placeholder),
            None if elements(m).next().is_some() => return None,
            None => None,
        },
        value: num(m, "value").ok().flatten(),
        color: m.attribute("color")?.to_owned(),
        weight: num(m, "line-weight").ok()?.unwrap_or(1.0).clamp(0.0, THICKEST),
        line: LineStyle::ALL.iter().find(|(_, n)| *n == line)?.0,
    })
}

fn trace_style(s: Node) -> Option<TraceStyle> {
    if s.text().map(str::trim) != Some("lines") {
        return None;
    }
    let (symbol, line) = (s.attribute("symbol")?, s.attribute("line-style")?);
    Some(TraceStyle {
        color: s.attribute("color")?.to_owned(),
        symbol: Symbol::ALL.iter().find(|(_, n)| *n == symbol)?.0,
        weight: num(s, "line-weight").ok()??.clamp(0.0, THICKEST),
        line: LineStyle::ALL.iter().find(|(_, n)| *n == line)?.0,
    })
}

/// `<resultFormat>` of one region: its first child names the style and carries the numbers.
fn result_format(f: Node, src: &str) -> ResultFormat {
    let style = elements(f).next();
    let attr = |name: &str| {
        style.and_then(|n| n.attribute(name)).and_then(|v| v.trim().parse::<u32>().ok())
    };
    ResultFormat {
        style: style
            .and_then(|n| crate::format::style_of(n.tag_name().name()))
            .unwrap_or(NumberStyle::Other),
        trailing_zeros: style
            .and_then(|n| n.attribute("show-trailing-zeros"))
            .is_some_and(|v| v.trim() == "true"),
        precision: attr("precision").map(|p| p.min(crate::settings::MOST_DIGITS)),
        exponential_threshold: attr("exponential-threshold"),
        zero_threshold: attr("zero-threshold"),
        xml: RawXml(written(f, src)),
    }
}

fn single<'a, 'i>(n: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    let mut it = elements(n);
    let first = it.next()?;
    if it.next().is_some() { None } else { Some(first) }
}

fn lookup(rels: &HashMap<String, String>, id: &str) -> Result<String, Error> {
    rels.get(id).cloned().ok_or_else(|| Error::Structure(format!("{id:?} ist nirgends")))
}

/// The contents of a text part, which is itself a zip with `Xaml/Document.xaml`. `formulas` are the
/// regions inside the text with their places.
fn read_text(pkg: &mut Package, part: &str, formulas: Vec<(usize, Region)>) -> Result<Text, Error> {
    let (xaml, names) = pkg.read_inside(part, DOCUMENT_PART)?;
    let xaml = decode(xaml, DOCUMENT_PART)?;
    let mut text = paragraphs(&xaml, formulas)?;
    let known = ["_rels/.rels", "[Content_Types].xml", DOCUMENT_PART];
    text.fixed |= names.iter().any(|n| !known.contains(&n.as_str()));
    text.part = Some(part.to_owned());
    Ok(text)
}

/// The attributes of an element as written, with a leading space.
fn attributes(n: Node, src: &str) -> String {
    let ranges: Vec<_> = n.attributes().map(|a| a.range()).collect();
    match (ranges.first(), ranges.last()) {
        (Some(a), Some(b)) => format!(" {}", &src[a.start..b.end]),
        _ => String::new(),
    }
}

/// The opening tag of the `<Section>` around the paragraphs: the text's own font and size.
pub fn section_tag(xaml: &str) -> Result<String, Error> {
    let doc = parse_xml(xaml, DOCUMENT_PART)?;
    let all = &xaml[doc.root_element().range()];
    Ok(all[..tag_end(all)].trim_end_matches('/').to_owned() + ">")
}

/// The part of a text's package that holds its paragraphs.
pub fn document(part: &[u8]) -> Result<String, Error> {
    decode(Package::open(part)?.read(DOCUMENT_PART)?, DOCUMENT_PART)
}

/// The paragraphs of a text and the lists around them. A formula is a run with a single space in
/// the document; its place counts one for each tag before it and one for each UTF-16 unit.
pub fn paragraphs(xaml: &str, formulas: Vec<(usize, Region)>) -> Result<Text, Error> {
    let doc = parse_xml(xaml, DOCUMENT_PART)?;
    let root = doc.root_element();
    let names = root.namespaces().count();
    let mut walk = Walk { xaml, names, at: 0, text: Text::default(), formulas: formulas.into() };
    // It is written again as this.
    let tag = xaml[root.range()].strip_prefix("<Section");
    walk.text.fixed = !tag.is_some_and(|t| t.starts_with([' ', '>', '/', '\n', '\r', '\t']));
    walk.formulas.make_contiguous().sort_by_key(|f| f.0);
    walk.blocks(root, &mut vec![], 0);
    let Walk { mut text, formulas, .. } = walk;
    for (_, f) in formulas {
        // Not where a formula can be: shown at the end, and the text is not changed.
        text.fixed = true;
        if text.paragraphs.is_empty() {
            text.paragraphs.push(String::new());
            text.formats.push(ParagraphFormat::default());
        }
        if let (Some(p), Some(o)) = (text.paragraphs.last_mut(), text.formats.last_mut()) {
            p.push(FORMULA);
            o.runs.push((1, String::new()));
        }
        text.formulas.push(f);
    }
    Ok(text)
}

/// Lists and other elements inside each other deeper than this are not read.
const MAX_NESTING: usize = 40;

struct Walk<'a> {
    xaml: &'a str,
    /// How many names of namespaces the whole document declares.
    names: usize,
    /// The place reached, as `text-caret-position` counts.
    at: usize,
    text: Text,
    /// Those not found yet, by place.
    formulas: VecDeque<(usize, Region)>,
}

impl Walk<'_> {
    /// The attributes of an element. Names it declares itself would be lost.
    fn attributes(&mut self, n: Node) -> String {
        self.text.fixed |= n.namespaces().count() != self.names;
        attributes(n, self.xaml)
    }

    /// Paragraphs and lists. What else there is makes the text fixed: only what is written back the
    /// same way may be changed.
    fn blocks(&mut self, n: Node, lists: &mut Vec<ListLevel>, depth: usize) {
        if depth > MAX_NESTING {
            self.text.fixed = true;
            return;
        }
        for c in n.children() {
            if name_is(c, "Paragraph") {
                self.paragraph(c, lists);
            } else if name_is(c, "List") {
                self.list(c, lists, depth);
            } else if c.is_element() || c.text().is_some_and(|t| !t.trim().is_empty()) {
                self.text.fixed = true;
                self.at += 1;
                self.blocks(c, lists, depth + 1);
                self.at += 1;
            }
        }
    }

    fn list(&mut self, n: Node, lists: &mut Vec<ListLevel>, depth: usize) {
        self.at += 1;
        let list = self.attributes(n);
        lists.push(ListLevel { opens: Opens::List, list, item: String::new() });
        let mut first = true;
        for item in elements(n) {
            self.text.fixed |= !name_is(item, "ListItem");
            let own = self.attributes(item);
            if let Some(l) = lists.last_mut() {
                l.opens = if first { Opens::List } else { Opens::Item };
                l.item = own;
            }
            first = false;
            self.at += 1;
            let before = self.text.paragraphs.len();
            self.blocks(item, lists, depth + 1);
            // An item has text of its own, and begins with it.
            let own = elements(item).next().is_some_and(|c| name_is(c, "Paragraph"));
            self.text.fixed |= self.text.paragraphs.len() == before || !own;
            self.at += 1;
        }
        self.text.fixed |= first;
        lists.pop();
        self.at += 1;
    }

    fn paragraph(&mut self, n: Node, lists: &mut [ListLevel]) {
        self.at += 1;
        self.text.paragraphs.push(String::new());
        let attrs = self.attributes(n);
        self.text.formats.push(ParagraphFormat { attrs, lists: lists.to_vec(), runs: vec![] });
        for l in lists {
            l.opens = Opens::Nothing;
        }
        self.inlines(n, 0);
        self.at += 1;
    }

    fn inlines(&mut self, n: Node, depth: usize) {
        for c in n.children() {
            if name_is(c, "LineBreak") {
                let attrs = self.attributes(c);
                self.put("\n", attrs);
                self.at += 2;
            } else if name_is(c, "Run") {
                let plain = |t: Node| t.is_text() && !t.text().unwrap_or("").contains('\n');
                self.text.fixed |= !c.children().all(plain);
                let s: String =
                    c.descendants().filter_map(|t| t.text().filter(|_| t.is_text())).collect();
                if s == " " && self.formulas.front().is_some_and(|f| f.0 == self.at) {
                    self.put(&FORMULA.to_string(), String::new());
                    self.text.formulas.extend(self.formulas.pop_front().map(|f| f.1));
                } else {
                    // The sign of a formula has no meaning of its own in a file.
                    self.text.fixed |= s.contains(FORMULA);
                    let attrs = self.attributes(c);
                    self.put(&s.replace(FORMULA, " "), attrs);
                }
                self.at += 2 + s.encode_utf16().count();
            } else if c.is_element() {
                self.text.fixed = true;
                self.at += 1;
                if depth < MAX_NESTING {
                    self.inlines(c, depth + 1);
                }
                self.at += 1;
            } else {
                self.text.fixed |= c.text().is_some_and(|t| !t.is_empty());
            }
        }
    }

    fn put(&mut self, s: &str, attrs: String) {
        if let (Some(p), Some(f)) = (self.text.paragraphs.last_mut(), self.text.formats.last_mut())
        {
            p.push_str(s);
            f.runs.push((s.chars().count(), attrs));
        }
    }
}

/// Each stored result as written in the file, by its `result-id`.
pub fn result_contents(xml: &str) -> Result<HashMap<String, String>, Error> {
    let doc = parse_xml(xml, RESULT_PART)?;
    let all = doc.descendants().filter(|n| name_is(*n, "resultData"));
    let whole = |n: Node| {
        let raw = &xml[n.range()];
        // Prefixes declared further up go along; two of them every file written here has.
        let mut names = String::new();
        for ns in n.namespaces() {
            if let Some(p) = ns.name().filter(|p| !matches!(*p, "ml" | "u" | "xml"))
                && raw.contains(&format!("{p}:"))
                && !raw.contains(&format!("xmlns:{p}="))
            {
                names += &format!(" xmlns:{p}=\"{}\"", ns.uri());
            }
        }
        raw.replacen("resultData", &format!("resultData{names}"), 1)
    };
    Ok(all.filter_map(|n| Some((n.attribute("result-id")?.to_owned(), whole(n)))).collect())
}
