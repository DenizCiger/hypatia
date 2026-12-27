use crate::{AutoText, Expr, Plot, RawXml, Zone};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Worksheet {
    /// In file order, those of the header and the footer too. Evaluation uses
    /// [`Worksheet::reading_order`].
    pub regions: Vec<Region>,
    pub settings: Settings,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub id: u32,
    pub frame: Frame,
    pub content: Content,
}

/// Position and size in the file's units (96 per inch).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    /// What `left` and `top` are counted from.
    pub zone: Zone,
    pub left: f64,
    pub top: f64,
    /// Set by the user; `None` means sized by content.
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// As last rendered.
    pub actual_width: f64,
    pub actual_height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Math(Math),
    Text(Text),
    Picture(Picture),
    /// An x-y plot; its upper edge is `top`, as with a picture.
    Plot(Box<Plot>),
    /// Only in a header or footer.
    Auto(AutoText),
    /// Something Hypatia does not know, in place of the contents.
    Raw(RawXml),
    /// Something that cannot be read: all of its region as in the file. It stays there.
    Damaged(RawXml),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Math {
    pub expr: Expr,
    pub result: MathResult,
    /// This region's own result format; `None` uses the worksheet's.
    pub format: Option<ResultFormat>,
    /// What else Mathcad has set for this formula. It is written back as it was.
    pub kept: Option<Box<Kept>>,
}

impl Math {
    /// Switched off in Mathcad ("Bereich deaktivieren"): not calculated, and it defines nothing.
    pub fn is_off(&self) -> bool {
        self.kept.as_ref().is_some_and(|k| k.off)
    }
}

/// Of a formula, what Hypatia does not show, like a colour behind it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Kept {
    pub off: bool,
    /// Attributes as written in XML, each with a space in front.
    pub attributes: String,
    /// Elements behind the formula and its format.
    pub rest: String,
}

/// How a region shows its result, as chosen in Mathcad for this region alone.
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct ResultFormat {
    pub style: NumberStyle,
    /// Decimal places; `None` keeps the worksheet's.
    pub precision: Option<u32>,
    pub exponential_threshold: Option<u32>,
    pub zero_threshold: Option<u32>,
    /// `0.250` instead of `0.25`.
    pub trailing_zeros: bool,
    /// The element as written in the file, written back unchanged: it holds more than the
    /// fields above (matrix display, radix, imaginary unit).
    pub xml: RawXml,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NumberStyle {
    General,
    /// Never in powers of ten.
    Decimal,
    /// Always in powers of ten: `5·10²`.
    Scientific,
    /// The same with exponents that are multiples of three.
    Engineering,
    /// Times 100, with a `%` sign.
    Percent,
    /// A style Hypatia does not know yet; shown as `General`.
    Other,
}

/// The result stored in the file for a math region.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MathResult {
    /// The file's status word, e.g. `Synchronized`.
    pub status: Option<String>,
    /// `None` if the region stores no value (a plain definition, for example).
    pub value: Option<Expr>,
    /// It was calculated, but has no value: an integral is stored with its method then as well.
    pub tried: bool,
}

/// Stands in a text's paragraphs where a formula is.
pub const FORMULA: char = '\u{FFFC}';

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Text {
    /// A `\n` inside a paragraph is a line break (Umschalt+Eingabe), a [`FORMULA`] a formula.
    pub paragraphs: Vec<String>,
    /// The math regions inside the text, one for each [`FORMULA`] in the same order. Their frames
    /// have no place, only a size.
    pub formulas: Vec<Region>,
    /// Formatting of each paragraph, kept as written in the file. May be missing.
    pub formats: Vec<ParagraphFormat>,
    /// A text block: as wide as the page, and what is below moves when it grows.
    pub block: bool,
    /// Holds something Hypatia would lose (a table, a link): shown, but not to be changed.
    pub fixed: bool,
    /// The part it was read from; `None` for a new text.
    pub part: Option<String>,
}

/// Attributes as in the file, with a leading space: ` style="Normal"`.
#[derive(Debug, Clone, PartialEq, Default, Hash)]
pub struct ParagraphFormat {
    pub attrs: String,
    /// The lists it is in, the outermost first.
    pub lists: Vec<ListLevel>,
    /// Attributes of so many characters, one after another.
    pub runs: Vec<(usize, String)>,
}

/// One of the lists around a paragraph.
#[derive(Debug, Clone, PartialEq, Eq, Default, Hash)]
pub struct ListLevel {
    /// What begins with this paragraph.
    pub opens: Opens,
    /// Attributes of the list and of the item, as in the file with a leading space.
    pub list: String,
    pub item: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Opens {
    /// The paragraph belongs to the item of the one before.
    Nothing,
    Item,
    /// A new list, also right behind another one.
    #[default]
    List,
}

impl ListLevel {
    /// `Disc`, `Decimal`, ...
    pub fn marker(&self) -> &str {
        attribute(&self.list, "MarkerStyle").unwrap_or("Disc")
    }

    /// The number of the first item.
    pub fn start(&self) -> usize {
        attribute(&self.list, "StartIndex").and_then(|v| v.parse().ok()).unwrap_or(1)
    }
}

/// The value of an attribute in text like ` Margin="20,0,0,0" TextIndent="20"`.
pub fn attribute<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let from = attrs.find(&format!(" {name}=\""))? + name.len() + 3;
    attrs[from..].split('"').next()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub part: String,
    pub display_width: f64,
    pub display_height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub array_origin: i64,
    pub convergence_tolerance: f64,
    pub constraint_tolerance: f64,
    pub automatic_recalculation: bool,
    /// How results are shown that have no format of their own.
    pub result_style: NumberStyle,
    pub trailing_zeros: bool,
    /// Decimal places shown.
    pub result_precision: u32,
    /// Powers of ten from which results switch to `·10^n`.
    pub exponential_threshold: u32,
    /// Values below 10^-n are shown as 0.
    pub zero_threshold: u32,
    /// A part of a complex number smaller than 10^-n times the other one is not shown.
    pub complex_threshold: u32,
    /// How the imaginary unit is written in results: `i` or `j`.
    pub imaginary_value: char,
    pub page: Page,
}

/// Paper, margins and grid, in 1/96 inch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    /// Width and height of a grid cell.
    pub grid: f64,
    /// American paper, laid out in inches.
    pub inches: bool,
}

impl Default for Page {
    /// A4 upright with margins of 2.5 cm and a 5 mm grid.
    fn default() -> Self {
        let mm = |v: f64| v * 96.0 / 25.4;
        let margin = mm(25.0);
        Self {
            width: mm(210.0),
            height: mm(297.0),
            left: margin,
            top: margin,
            right: margin,
            bottom: margin,
            grid: mm(5.0),
            inches: false,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            array_origin: 0,
            convergence_tolerance: 1e-3,
            constraint_tolerance: 1e-3,
            automatic_recalculation: true,
            result_style: NumberStyle::General,
            trailing_zeros: false,
            result_precision: 3,
            exponential_threshold: 3,
            zero_threshold: 15,
            complex_threshold: 10,
            imaginary_value: 'i',
            page: Page::default(),
        }
    }
}

impl Worksheet {
    /// Top to bottom, then left to right: the order Mathcad evaluates in. The formulas of a text come
    /// right behind it, whichever line they are on. Without the header and the footer: formulas there
    /// are never worked out.
    pub fn reading_order(&self) -> Vec<&Region> {
        self.reading_order_in(Zone::Sheet)
    }

    pub fn reading_order_in(&self, zone: Zone) -> Vec<&Region> {
        let mut r: Vec<_> = self.regions.iter().filter(|r| r.frame.zone == zone).collect();
        r.sort_by(|a, b| {
            a.frame.top.total_cmp(&b.frame.top).then(a.frame.left.total_cmp(&b.frame.left))
        });
        r.into_iter().flat_map(Region::with_formulas).collect()
    }

    /// A region by its id, also a formula in a text.
    pub fn region(&self, id: u32) -> Option<&Region> {
        self.regions.iter().flat_map(Region::with_formulas).find(|r| r.id == id)
    }

    pub fn region_mut(&mut self, id: u32) -> Option<&mut Region> {
        self.regions.iter_mut().find_map(|r| {
            if r.id == id {
                return Some(r);
            }
            match &mut r.content {
                Content::Text(t) => t.formulas.iter_mut().find(|f| f.id == id),
                _ => None,
            }
        })
    }

    /// Every math region with its id, those in texts included.
    pub fn maths_mut(&mut self) -> impl Iterator<Item = (u32, &mut Math)> {
        self.regions.iter_mut().flat_map(|r| {
            let id = r.id;
            let (own, inner) = match &mut r.content {
                Content::Math(m) => (Some((id, m)), &mut [][..]),
                Content::Text(t) => (None, &mut t.formulas[..]),
                _ => (None, &mut [][..]),
            };
            own.into_iter().chain(inner.iter_mut().filter_map(|f| match &mut f.content {
                Content::Math(m) => Some((f.id, m)),
                _ => None,
            }))
        })
    }
}

impl Region {
    /// Take away what was calculated and leave what the user made: two regions that differ only in
    /// how far they are worked out are then equal.
    pub fn forget_results(&mut self) {
        match &mut self.content {
            Content::Math(m) => {
                m.expr.forget_results();
                m.result = MathResult::default();
            }
            Content::Text(t) => t.formulas.iter_mut().for_each(Self::forget_results),
            Content::Plot(p) => {
                p.traces.iter_mut().for_each(|t| t.data = None);
                for a in [&mut p.x, &mut p.y] {
                    a.scale = None;
                    (a.start_value, a.second_value, a.end_value) = (None, None, None);
                    a.legend = None;
                    // A new marker has its place from the scale it was made with, not worked out.
                    a.markers.iter_mut().filter(|m| m.expr.is_some()).for_each(|m| m.value = None);
                }
            }
            Content::Picture(_) | Content::Auto(_) | Content::Raw(_) | Content::Damaged(_) => {}
        }
    }

    /// The formulas in it, if it is a text.
    pub fn formulas(&self) -> &[Region] {
        match &self.content {
            Content::Text(t) => &t.formulas,
            _ => &[],
        }
    }

    /// The region and then the formulas in it.
    pub fn with_formulas(&self) -> impl Iterator<Item = &Region> {
        std::iter::once(self).chain(self.formulas())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_without_their_results() {
        let math = |result: Option<Expr>, value| {
            let result = result.map(Box::new);
            let sym = Expr::SymEval { expr: Box::new(Expr::id("x")), command: None, result };
            let expr = Expr::define(Expr::id("a"), Expr::eval(sym));
            let content = Content::Math(Math {
                expr,
                result: MathResult { value, ..MathResult::default() },
                format: None,
                kept: None,
            });
            Region { id: 1, frame: Frame::default(), content }
        };
        let text = |inner| {
            let content = Content::Text(Text { formulas: vec![inner], ..Text::default() });
            Region { id: 2, frame: Frame::default(), content }
        };
        let open = math(None, None);
        let done = math(Some(Expr::real("1")), Some(Expr::real("1")));
        for (mut r, want) in [(done.clone(), open.clone()), (text(done), text(open))] {
            assert_ne!(r, want);
            r.forget_results();
            assert_eq!(r, want);
        }
    }

    #[test]
    fn reading_order_is_top_then_left() {
        let region = |id, top, left| Region {
            id,
            frame: Frame { top, left, ..Frame::default() },
            content: Content::Text(Text::default()),
        };
        let ws = Worksheet {
            regions: vec![region(0, 20.0, 0.0), region(1, 10.0, 50.0), region(2, 10.0, 0.0)],
            ..Worksheet::default()
        };
        let ids = |ws: &Worksheet| ws.reading_order().iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(ids(&ws), [2, 1, 0]);
        // Formulas in a text come where the text is.
        let mut ws = ws;
        let formulas = vec![region(7, 0.0, 0.0), region(8, 0.0, 0.0)];
        ws.regions[2].content = Content::Text(Text { formulas, ..Text::default() });
        assert_eq!(ids(&ws), [2, 7, 8, 1, 0]);
        assert!(ws.region(8).is_some() && ws.region_mut(8).is_some() && ws.region(9).is_none());
    }
}
