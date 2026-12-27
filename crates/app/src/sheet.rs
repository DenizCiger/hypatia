//! A worksheet laid out and ready to draw, and changed by editing. No window.
use hypatia_cas::Background;
use hypatia_edit::{At, Cursor, Results, with_results};
use hypatia_eval::{
    Cx, Error, Key, Outcome, Value, Waiting, defined, format_complex, format_result, labelled,
    labelled_part,
};
use hypatia_layout::{
    Block, Inline, LINE, Mark, Shown, TextLine, frame_extent, inline_width, math, text,
};
use hypatia_mcdx::{Document, Problem};
use hypatia_model::{
    AutoKind, AutoText, Content, Day, Expr, Filling, Frame, Ident, Label, Math, MathResult,
    NO_RESULT, Op, Picture, Plot, PlotSlot, RawXml, Region, Text, Worksheet, Zone, ZoneArea,
};
use hypatia_render::{self as render, Pixmap};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::files;
use crate::flow::paragraphs;
pub use crate::paper::{PAGE_GAP, Paper};

const SIZE: f32 = 14.666_667;
/// Space between a region's left edge and its contents.
pub const INSET: f32 = 4.7;
/// The part of a text box Mathcad's lines cannot use, both sides together (measured to 0.1).
const TEXT_ROOM: f32 = 12.05;
/// The same for a text that fills itself in: its box is tighter.
const AUTO_INSET: f32 = 3.0;
/// A new text box is this wide; none gets narrower than the other.
const TEXT_WIDTH: f64 = 200.0;
const TEXT_MIN: f64 = 20.0;
/// Neither side of a picture gets smaller by dragging.
const PICTURE_MIN: f64 = 10.0;

/// What a formula is prepared for.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    File,
    /// Drawn, without the cursor in it: places that may stay empty are not seen.
    Left,
    /// Drawn with the cursor in it.
    Edited,
}

/// `e` as Mathcad draws it: the sheet's own functions in italics like variables, and no empty place
/// over a plain `→` unless the cursor is in the formula.
fn as_shown(e: &Expr, look: Look) -> Expr {
    let editing = look != Look::Left;
    let f = |e: &Expr| as_shown(e, look);
    let boxed = |e: &Expr| Box::new(f(e));
    match e {
        Expr::Id { name, label: Some(Label::Function), contextual }
            // These only occur with `→`.
            if !hypatia_eval::is_builtin(&name.base)
                && !matches!(name.base.as_str(), "Δ" | "Psi" | "Zeta") =>
        {
            Expr::Id { name: name.clone(), label: Some(Label::Variable), contextual: *contextual }
        }
        Expr::Parens(a) => Expr::Parens(boxed(a)),
        // The order of `d/dx` as well; the layout draws nothing for an empty list.
        Expr::Apply { op: op @ (Op::Derivative | Op::PartDerivative), args }
            if !editing && args.get(1) == Some(&Expr::Placeholder) =>
        {
            let mut args: Vec<Expr> = args.iter().map(f).collect();
            args[1] = Expr::Sequence(vec![]);
            Expr::Apply { op: *op, args }
        }
        // The place for the side a limit comes from: only while it is edited.
        Expr::Apply { op: op @ Op::Limit(hypatia_model::Side::Both), args }
            if look == Look::Edited =>
        {
            let places = args.iter().map(f).chain([Expr::Placeholder]);
            Expr::Apply { op: *op, args: places.collect() }
        }
        // The limits of an indefinite integral, and the end of a sum over a range.
        Expr::Apply { op: op @ Op::Integral, args }
            if !editing && args.iter().take(2).all(|a| *a == Expr::Placeholder) =>
        {
            let mut args: Vec<Expr> = args.iter().map(f).collect();
            (args[0], args[1]) = (Expr::Sequence(vec![]), Expr::Sequence(vec![]));
            Expr::Apply { op: *op, args }
        }
        Expr::Apply { op: op @ (Op::Summation | Op::Product), args }
            if !editing
                && args.get(1) == Some(&Expr::Placeholder)
                && matches!(args[0], Expr::Id { .. }) =>
        {
            let mut args: Vec<Expr> = args.iter().map(f).collect();
            args[1] = Expr::Sequence(vec![]);
            Expr::Apply { op: *op, args }
        }
        Expr::Apply { op, args } => Expr::apply(*op, args.iter().map(f).collect::<Vec<_>>()),
        Expr::Call { func, args } => {
            Expr::Call { func: boxed(func), args: args.iter().map(f).collect() }
        }
        Expr::Define { lhs, rhs, global } => {
            Expr::Define { lhs: boxed(lhs), rhs: boxed(rhs), global: *global }
        }
        Expr::Eval { expr, unit } => Expr::Eval { expr: boxed(expr), unit: unit.clone() },
        Expr::SymEval { expr, command, result } => Expr::SymEval {
            expr: boxed(expr),
            command: command.clone().filter(|c| editing || **c != Expr::Placeholder),
            result: result.as_deref().map(boxed),
        },
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: items.iter().map(f).collect() }
        }
        Expr::Sequence(items) => Expr::Sequence(items.iter().map(f).collect()),
        e => e.clone(),
    }
}

/// `e` with the labels calculating gave its names. Mathcad does not calculate headers and footers.
fn labels_of(e: &Expr, around: Option<&Around>) -> Expr {
    let (taken, fine) = around.map_or((&[][..], false), |a| (&a.taken, a.fine));
    labelled(e, taken, fine)
}

/// How much higher Mathcad's frame around a text is than its lines.
const TEXT_FRAME: f32 = 2.0;
/// Space above and below a region's contents, for its outline.
const PAD: f32 = 4.0;
/// Extra room around a region's picture for parts that stick out of their advance width.
const BLEED: f32 = 4.0;

/// How strong a formula is drawn that is not worked out yet.
const FAINT: f32 = 0.45;

pub enum Drawing {
    Block(Arc<Block>),
    /// `None` if it could not be read: shown as a grey box.
    Picture(Option<Pixmap>),
    /// An x-y plot, drawn at whatever scale is needed.
    Plot(Box<render::PlotArt>),
}

/// A formula as it is drawn.
struct Formula {
    block: Arc<Block>,
    /// Equal for equal pictures.
    look: u64,
    /// What it shows behind `=`, and behind `→`.
    shown: Shown,
    arrows: Vec<Option<Expr>>,
}

/// The same for a text.
struct Lines {
    block: Arc<Block>,
    look: u64,
    lines: Arc<Vec<TextLine>>,
    /// Of each formula in it: its place, how far it reaches over and under the baseline, and its width.
    formulas: Vec<((f32, f32), f32, f32, f32)>,
}

/// What was laid out for the sheet as it is and as it was before: only what is new is laid out.
struct Laid<T> {
    now: HashMap<Key, Arc<T>>,
    before: HashMap<Key, Arc<T>>,
}

impl<T> Default for Laid<T> {
    fn default() -> Self {
        Self { now: HashMap::new(), before: HashMap::new() }
    }
}

impl<T> Laid<T> {
    fn get(&mut self, key: Key, make: impl FnOnce() -> T) -> Arc<T> {
        let before = &mut self.before;
        let made = || before.remove(&key).unwrap_or_else(|| Arc::new(make()));
        self.now.entry(key).or_insert_with(made).clone()
    }

    /// The sheet is laid out once more.
    fn turn(&mut self) {
        self.before = std::mem::take(&mut self.now);
    }
}

/// What a formula finds in the sheet above it.
#[derive(Default)]
struct Around {
    /// Its names that are defined there.
    taken: Vec<Ident>,
    /// Whether it has no error.
    fine: bool,
    /// The number of the first row of a matrix.
    origin: i64,
}

/// A definition of a name that is already defined.
pub struct Again {
    pub field: Field,
    /// Where the name is in the formula.
    pub path: Vec<usize>,
    pub frame: (f32, f32, f32, f32),
}

pub struct Part {
    /// Index into the worksheet's regions.
    pub region: usize,
    pub zone: Zone,
    /// It fills itself in; a page number is another one on each page.
    pub auto: Option<AutoKind>,
    /// Page coordinates of the top left corner, margin included. In a header or footer those of any
    /// single page.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Page coordinates of the first baseline's left end.
    pub origin: (f32, f32),
    pub error: Option<String>,
    /// The red frames around what is wrong: left, top, width and height in page coordinates.
    pub frames: Vec<(f32, f32, f32, f32)>,
    /// Names that are defined here although they already were further up: green frames.
    pub again: Vec<Again>,
    pub is_math: bool,
    /// A text that can be changed.
    pub is_text: bool,
    /// Its lines, and the formulas in it.
    lines: Arc<Vec<TextLine>>,
    inner: Vec<Inner>,
    /// Not worked out yet: what it shows is grey and may be old.
    pub waiting: bool,
    /// Where the sign beside the formula being worked out is, in page coordinates.
    pub clock: Option<(f32, f32)>,
    /// Equal for equal pictures: drawn images can be reused.
    pub key: u64,
    drawing: Drawing,
}

/// A formula in a text.
pub struct Inner {
    pub id: u32,
    set: Arc<Formula>,
    /// Page coordinates of its baseline's left end.
    origin: (f32, f32),
    width: f32,
    above: f32,
    below: f32,
    error: Option<String>,
    pub waiting: bool,
}

/// Which formula of a region: its own, one in a field of a plot, or one in a text, by its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Own,
    Plot(PlotSlot),
    Text(u32),
}

pub struct Sheet {
    pub worksheet: Worksheet,
    pictures: HashMap<String, Option<Pixmap>>,
    pub parts: Vec<Part>,
    pub height: f32,
    /// Works out the sheet; `→` in the background.
    engine: Background,
    /// How long it took last time to work out and lay out everything, and when that was.
    cost: Duration,
    built: Instant,
    /// Texts changed while something in the sheet waits, by region id: they still have to make room
    /// for the results in them.
    growing: HashSet<u32>,
    /// The file as opened, for the parts Hypatia does not write itself.
    doc: Arc<Document>,
    /// The last numeric result of each math region, by region id, for saving.
    values: HashMap<u32, Value>,
    /// What each formula shows behind `=`, and behind `→`, by its id.
    seen: HashMap<u32, Arc<Formula>>,
    formulas: Laid<Formula>,
    texts: Laid<Lines>,
    /// The formulas that were calculated and came to no value.
    tried: HashSet<u32>,
    /// What the sheet says about every calculated formula and plot.
    names: HashMap<u32, Around>,
    /// The field of a plot being edited, by region index: a limit is then drawn as typed.
    plot_edit: Option<(usize, PlotSlot)>,
    /// The id of the formula being edited: only there the empty place over a plain `→` is shown.
    math_edit: Option<u32>,
    /// What is being edited: the sheet, or the header or footer as seen on this page (from 0).
    zone: Zone,
    page: usize,
    /// How many pages are shown, for the page numbers.
    pages: usize,
    /// For the texts with the file's name and date.
    file: FileInfo,
}

/// What a header or footer can show of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct FileInfo {
    pub name: String,
    pub path: String,
    pub saved: Day,
}

/// Where to draw the cursor, in page coordinates.
#[derive(Debug, Clone, Copy)]
pub enum Caret {
    Line { x: f32, top: f32, bottom: f32 },
    Box { x: f32, top: f32, width: f32, height: f32 },
}

/// `e` with a `?` behind each `→` that has no result; with `all` also behind the others.
fn unanswered(e: &Expr, all: bool) -> Expr {
    match e {
        Expr::SymEval { expr, command, result } => Expr::SymEval {
            expr: Box::new(unanswered(expr, all)),
            command: command.clone(),
            result: match result {
                Some(r) if !all => Some(r.clone()),
                _ => Some(Box::new(Expr::Real("?".into()))),
            },
        },
        Expr::Define { lhs, rhs, global } => {
            let rhs = Box::new(unanswered(rhs, all));
            Expr::Define { lhs: lhs.clone(), rhs, global: *global }
        }
        Expr::Eval { expr, unit } => {
            Expr::Eval { expr: Box::new(unanswered(expr, all)), unit: unit.clone() }
        }
        e => e.clone(),
    }
}

/// The box around the marks at `paths`, for text whose first baseline starts at `origin`.
fn frame_of(
    marks: &[Mark],
    paths: &[Vec<usize>],
    (ox, oy): (f32, f32),
) -> Option<(f32, f32, f32, f32)> {
    let marks: Vec<_> = marks.iter().filter(|m| paths.contains(&m.path)).collect();
    let least = |f: fn(&Mark) -> f32| marks.iter().map(|m| f(m)).reduce(f32::min);
    let most = |f: fn(&Mark) -> f32| marks.iter().map(|m| f(m)).reduce(f32::max);
    let (dx, dy) = FRAME;
    let (x, y) = (least(|m| m.x)? - dx, least(|m| m.y - m.ascent)? - dy);
    let (right, bottom) = (most(|m| m.x + m.width)? + dx, most(|m| m.y + m.descent)? + dy);
    Some((ox + x, oy + y, right - x, bottom - y))
}

/// What is free under a formula at least when ↓ leaves it, and over one that a text block pushes away,
/// as recorded.
pub const CLEAR: f32 = 4.72;

/// The least size of the box for something unknown.
const UNKNOWN: f32 = 24.0;

/// Room between a wrong part and its red frame, beside it and over it.
const FRAME: (f32, f32) = (1.0, 2.5);

impl Sheet {
    pub fn open(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let mut sheet = Self::from_bytes(files::read_worksheet(path)?)?;
        sheet.set_file(files::file_info(Some(path)));
        Ok(sheet)
    }

    /// With everything worked out.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, Box<dyn std::error::Error>> {
        Self::from_bytes_with(bytes, Background::patient())
    }

    pub fn from_bytes_with(
        bytes: Vec<u8>,
        engine: Background,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let doc = Document::from_bytes(bytes)?;
        let mut pictures = HashMap::new();
        let mut room = render::MOST_PIXELS;
        let mut decode = |b: Vec<u8>| {
            room = room.checked_sub(render::pixels(&b)).ok_or("zu viele große Bilder")?;
            render::decode(&b)
        };
        for r in &doc.worksheet.regions {
            if let Content::Picture(p) = &r.content
                && !pictures.contains_key(&p.part)
            {
                let pix = doc
                    .part(&p.part)
                    .map_err(|e| e.to_string())
                    .and_then(&mut decode)
                    .inspect_err(|e| eprintln!("{}: {e}", p.part))
                    .ok();
                pictures.insert(p.part.clone(), pix);
            }
        }
        let mut sheet = Self {
            worksheet: doc.worksheet.clone(),
            pictures,
            parts: vec![],
            height: 0.0,
            engine,
            cost: Duration::ZERO,
            built: Instant::now(),
            growing: HashSet::new(),
            doc: Arc::new(doc),
            values: HashMap::new(),
            seen: HashMap::new(),
            formulas: Laid::default(),
            texts: Laid::default(),
            tried: HashSet::new(),
            names: HashMap::new(),
            plot_edit: None,
            math_edit: None,
            zone: Zone::Sheet,
            page: 0,
            pages: 1,
            file: files::file_info(None),
        };
        sheet.rebuild();
        sheet.make_all_rooms();
        Ok(sheet)
    }

    #[cfg(test)]
    pub fn empty() -> Self {
        Self::empty_with(Background::patient())
    }

    pub fn empty_with(engine: Background) -> Self {
        let mut sheet = Self {
            worksheet: Worksheet::default(),
            pictures: HashMap::new(),
            parts: vec![],
            height: 0.0,
            engine,
            cost: Duration::ZERO,
            built: Instant::now(),
            growing: HashSet::new(),
            doc: Arc::default(),
            values: HashMap::new(),
            seen: HashMap::new(),
            formulas: Laid::default(),
            texts: Laid::default(),
            tried: HashSet::new(),
            names: HashMap::new(),
            plot_edit: None,
            math_edit: None,
            zone: Zone::Sheet,
            page: 0,
            pages: 1,
            file: files::file_info(None),
        };
        sheet.rebuild();
        sheet
    }

    /// The worksheet as an `.mcdx` file, with current results.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        self.to_write()()
    }

    /// The same as it is now, to be made into bytes on another thread: that takes its time for a large
    /// sheet, or one with pictures.
    pub fn to_write(&self) -> impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static {
        let mut ws = self.worksheet.clone();
        // Sizes as laid out here; Mathcad works out its own when it opens the file.
        for p in &self.parts {
            let Some(r) = ws.regions.get_mut(p.region) else { continue };
            if p.is_math {
                r.frame.actual_width = f64::from(p.width + 2.0 * INSET);
                r.frame.actual_height = f64::from(p.height);
            } else if matches!(r.content, Content::Plot(_)) {
                let (w, h) = (f64::from(p.width), f64::from(p.height));
                (r.frame.width, r.frame.height) = (Some(w), Some(h));
                (r.frame.actual_width, r.frame.actual_height) = (w, h);
            }
        }
        for i in self.parts.iter().flat_map(|p| &p.inner) {
            let Some(r) = ws.region_mut(i.id) else { continue };
            r.frame.actual_width = f64::from(i.width);
            r.frame.actual_height = f64::from(i.above + i.below);
        }
        let waiting: HashSet<u32> = self
            .parts
            .iter()
            .flat_map(|p| {
                let own = self.worksheet.regions.get(p.region).filter(|_| p.waiting).map(|r| r.id);
                own.into_iter().chain(p.inner.iter().filter(|i| i.waiting).map(|i| i.id))
            })
            .collect();
        let pages = self.page_count();
        let mut never = HashSet::new();
        for r in ws.regions.iter_mut().filter(|r| r.frame.zone != Zone::Sheet) {
            never.extend(r.with_formulas().map(|f| f.id));
            if let Content::Auto(a) = &mut r.content {
                a.shown = a.kind.text(&self.filling(0, pages));
                if let Some(b) = auto_block(&a.shown) {
                    r.frame.actual_width = f64::from(b.width + 2.0 * AUTO_INSET);
                    r.frame.actual_height = f64::from(AUTO_HEIGHT);
                }
            }
        }
        for r in &mut ws.regions {
            let Content::Plot(p) = &mut r.content else { continue };
            let taken = self.names.get(&r.id).map_or(&[][..], |n| &n.taken);
            for a in [&mut p.x, &mut p.y] {
                let limits = [&mut a.start, &mut a.second, &mut a.end].into_iter().flatten();
                let markers = a.markers.iter_mut().filter_map(|m| m.expr.as_mut());
                let names = a.names.iter_mut().map(|n| &mut n.expr);
                for e in names.chain(limits).chain(markers) {
                    *e = labelled_part(e, taken);
                }
            }
        }
        for (id, m) in ws.maths_mut() {
            // Mathcad does not calculate headers and footers.
            let waits = waiting.contains(&id) || never.contains(&id);
            // Mathcad labels the sheet's own functions as variables.
            m.expr = labels_of(&as_shown(&m.expr, Look::File), self.names.get(&id));
            if m.is_off() {
                continue;
            }
            m.result = MathResult {
                // As in Mathcad when it saves in the middle of a calculation.
                status: Some(if waits { "Pending" } else { "Synchronized" }.into()),
                // The value of a `→` is only in the formula itself, but a matrix is in both, as
                // in Mathcad.
                value: self
                    .values
                    .get(&id)
                    .filter(|_| !waits)
                    .filter(|_| match &m.expr {
                        Expr::SymEval { result, .. } => {
                            matches!(result.as_deref(), Some(Expr::Matrix { .. }))
                        }
                        _ => true,
                    })
                    .and_then(stored),
                tried: self.tried.contains(&id),
            };
        }
        let doc = self.doc.clone();
        move || doc.save(&ws).map_err(|e| e.to_string())
    }

    /// The paper as what is being edited has it: the sheet, or a header or footer.
    pub fn paper(&self) -> Paper {
        self.paper_of(self.zone, self.page)
    }

    /// The worksheet's own paper.
    pub fn body(&self) -> Paper {
        self.worksheet.settings.page.into()
    }

    /// The paper of a header or footer on a page (from 0).
    pub fn paper_of(&self, zone: Zone, page: usize) -> Paper {
        Paper::of(&self.worksheet.settings.page, zone, page)
    }

    /// What is being edited, and on which page (from 0; 0 for the sheet).
    pub fn zone(&self) -> (Zone, usize) {
        (self.zone, self.page)
    }

    pub fn enter_zone(&mut self, zone: Zone, page: usize) {
        (self.zone, self.page) = (zone, if zone == Zone::Sheet { 0 } else { page });
        self.fill_in();
    }

    /// How many pages the regions take.
    pub fn page_count(&self) -> usize {
        self.body().pages(self.height)
    }

    /// The window shows so many pages; those behind the last region only have the crosshair.
    pub fn show_pages(&mut self, pages: usize) {
        if pages != self.pages || self.page >= pages {
            self.pages = pages;
            self.page = self.page.min(pages.saturating_sub(1));
            self.fill_in();
        }
    }

    pub fn file(&self) -> &FileInfo {
        &self.file
    }

    /// The file was opened or saved as this.
    pub fn set_file(&mut self, file: FileInfo) {
        self.file = file;
        self.fill_in();
    }

    /// What the texts show on a page (from 0).
    fn filling(&self, page: usize, pages: usize) -> Filling {
        let FileInfo { name, path, saved } = self.file.clone();
        Filling { page: page + 1, pages, saved, name, path }
    }

    /// Fill in page numbers, dates and names again.
    fn fill_in(&mut self) {
        let filling = self.filling(self.page, self.pages);
        for p in &mut self.parts {
            let Some(b) = p.auto.and_then(|a| auto_block(&a.text(&filling))) else { continue };
            p.width = b.width;
            p.drawing = Drawing::Block(Arc::new(b));
            p.key = auto_key(&p.drawing, p.width, p.height);
        }
    }

    /// A position as the file has it: on the grid, or at the edges of a header or footer.
    fn place(&self, left: f32, top: f32) -> (f64, f64) {
        let (x, y) = (self.on_grid(left), self.on_grid(top));
        match self.area().map(|a| a.last()) {
            Some((right, low)) => (x.clamp(0.0, right), y.clamp(0.0, low)),
            None => (x, y),
        }
    }

    /// The room of the header or footer being edited.
    fn area(&self) -> Option<ZoneArea> {
        self.worksheet.settings.page.zone(self.zone)
    }

    /// The frame of a new region there.
    fn frame_at(&self, left: f32, top: f32) -> Frame {
        let (left, top) = self.place(left, top);
        Frame { left, top, zone: self.zone, ..Frame::default() }
    }

    /// A distance in whole grid cells, without the noise of single precision.
    fn on_grid(&self, v: f32) -> f64 {
        let grid = self.area().map_or(self.worksheet.settings.page.grid, |a| a.grid);
        (f64::from(v) / grid).round() * grid
    }

    /// Whether something is still being worked out.
    pub fn waiting(&self) -> bool {
        self.engine.waiting()
    }

    /// Take in the results that came since. Returns whether there were any.
    pub fn take_news(&mut self) -> bool {
        if !self.engine.news() {
            return false;
        }
        // A sheet that takes long is not worked out for each single answer.
        let next = self.built + 5 * self.cost;
        if let Some(left) = next.checked_duration_since(Instant::now()).filter(|l| !l.is_zero()) {
            self.engine.wake_in(left);
            return false;
        }
        let growing = std::mem::take(&mut self.growing);
        let heights: Vec<(u32, f32)> = self
            .parts
            .iter()
            .filter_map(|p| Some((self.worksheet.regions.get(p.region)?.id, p.text_height())))
            .filter(|(id, _)| growing.contains(id))
            .collect();
        self.rebuild();
        for (id, before) in heights {
            if let Some(region) = self.worksheet.regions.iter().position(|r| r.id == id) {
                self.measure(region);
                self.make_room(region, before);
            }
        }
        if self.waiting() {
            self.growing.extend(growing);
        }
        true
    }

    /// Recalculate and lay out everything.
    pub fn rebuild(&mut self) {
        let start = Instant::now();
        self.calculate_and_lay_out();
        self.built = Instant::now();
        self.cost = (self.built - start).saturating_sub(self.engine.waited());
    }

    /// The same, also for what had no answer because of FriCAS.
    pub fn rebuild_all(&mut self) {
        self.engine.try_again();
        self.rebuild();
    }

    fn calculate_and_lay_out(&mut self) {
        let outcomes = self.engine.evaluate(&self.worksheet);
        let mut old = std::mem::take(&mut self.values);
        self.values = outcomes
            .iter()
            .filter_map(|o| match &o.value {
                // The old value is shown until there is a new one.
                _ if o.waiting.is_some() => old.remove(&o.region).map(|v| (o.region, v)),
                Ok(Some(
                    v @ (Value::Real(_) | Value::Complex(_) | Value::Matrix(_) | Value::Nested(_)),
                )) => Some((o.region, v.clone())),
                _ => None,
            })
            .collect();
        let tried =
            |e: &Error| matches!(e, Error::Overflow | Error::DivisionByZero | Error::Domain { .. });
        self.tried = outcomes
            .iter()
            .filter(|o| o.value.as_ref().is_err_and(tried))
            .map(|o| o.region)
            .collect();
        let names = |o: &Outcome| {
            let around = Around { taken: o.taken.clone(), fine: o.value.is_ok(), origin: o.origin };
            (o.region, around)
        };
        self.names = outcomes.iter().map(names).collect();
        // Fresh symbolic results go into the worksheet: they are shown and saved from there.
        let of: HashMap<u32, &Outcome> = outcomes.iter().map(|o| (o.region, o)).collect();
        for (id, m) in self.worksheet.maths_mut() {
            if let Some(filled) = of.get(&id).and_then(|o| o.filled.as_ref()) {
                m.expr.clone_from(filled);
            }
        }
        for r in &mut self.worksheet.regions {
            if let Content::Plot(p) = &mut r.content
                && let Some(po) = of.get(&r.id).and_then(|o| o.plot.as_ref())
            {
                for (t, d) in p.traces.iter_mut().zip(&po.traces) {
                    t.data = d.as_ref().ok().cloned();
                }
                (p.x.scale, p.y.scale) = (Some(po.x_scale), Some(po.y_scale));
                for (a, l) in [(&mut p.x, &po.x_limits), (&mut p.y, &po.y_limits)] {
                    (a.start_value, a.second_value, a.end_value) = (l.start, l.second, l.end);
                }
                for (a, v) in [(&mut p.x, &po.x_markers), (&mut p.y, &po.y_markers)] {
                    a.markers.iter_mut().zip(v).for_each(|(m, v)| m.value = *v);
                }
            }
        }
        let body = self.body();
        let filling = self.filling(self.page, self.pages);
        let papers = Zone::ALL.map(|z| self.paper_of(z, 0));
        let ws = &self.worksheet;
        let mut seen = HashMap::new();
        let mut formulas = std::mem::take(&mut self.formulas);
        let mut texts = std::mem::take(&mut self.texts);
        formulas.turn();
        texts.turn();
        let settings = format!("{:?}", ws.settings);
        // The first of the formulas with a question of their own is the one worked on.
        let asks = outcomes.iter().find(|o| o.waiting == Some(Waiting::Answer)).map(|o| o.region);
        self.parts.clear();
        self.height = body.height;
        for (index, r) in ws.regions.iter().enumerate() {
            let zone = r.frame.zone;
            let paper = papers[zone as usize];
            let mut error = None;
            let mut lines = Arc::default();
            let mut inner = vec![];
            let mut look = None;
            // A formula set with its result, and what is wrong with it.
            let mut set = |id: u32, m: &Math| {
                let outcome = of.get(&id);
                let waiting = outcome.is_some_and(|o| o.waiting.is_some());
                // Only the last of several arrows has failed.
                let in_part = outcome.is_some_and(|o| o.value.is_err() && o.filled.is_some());
                let mut error = None;
                // Behind `=`: a value, or these words.
                let kept;
                let (mut value, mut words) = (None, None);
                match outcome.map(|o| &o.value) {
                    Some(Ok(Some(Value::Str(s)))) => words = Some(format!("\"{s}\"")),
                    Some(Ok(Some(v))) => value = Some(v),
                    Some(Err(e)) => {
                        error = Some(e.to_string());
                        words = Some("?".into());
                    }
                    _ if waiting => match self.values.get(&id) {
                        Some(v) => value = Some(v),
                        None => words = Some("?".into()),
                    },
                    // As last calculated in Mathcad.
                    _ if m.is_off() => {
                        kept = match &m.result.value {
                            Some(Expr::Real(v)) => v.parse().ok().map(Value::Real),
                            _ => None,
                        };
                        value = kept.as_ref();
                        words = value.is_none().then(|| "?".into());
                    }
                    // Mathcad does not calculate headers and footers.
                    _ if zone != Zone::Sheet => words = Some("?".into()),
                    _ => {}
                }
                let all = error.is_some() || zone != Zone::Sheet;
                let around = self.names.get(&id);
                let edited = self.math_edit == Some(id);
                let first = around.map(|n| n.origin).filter(|_| edited);
                let flags = (waiting || all, all && !in_part, edited, first);
                let own = (&m.expr, &m.format, &settings);
                let key = hypatia_eval::key(
                    value,
                    (own, &words, flags, around.map(|a| (&a.taken, a.fine))),
                );
                let made = formulas.get(key, || {
                    let mut shown = value.map_or_else(Shown::default, |v| {
                        shown_of(v, &ws.settings, m.format.as_ref())
                    });
                    shown.mantissa = words.or(shown.mantissa);
                    if edited {
                        (shown.first, shown.unit) = (first, true);
                    }
                    let open = (waiting || all).then(|| unanswered(&m.expr, all && !in_part));
                    let look = if edited { Look::Edited } else { Look::Left };
                    let e = open.as_ref().unwrap_or(&m.expr);
                    // (without the places that are only drawn: a result can be copied)
                    let arrows = arrows_of(&labels_of(e, around));
                    let block = math(&labels_of(&as_shown(e, look), around), &shown, SIZE);
                    Formula { look: look_of(&block), block: Arc::new(block), shown, arrows }
                });
                seen.insert(id, made.clone());
                (made, key, error)
            };
            let drawing = match &r.content {
                Content::Math(m) => {
                    let (made, _, e) = set(r.id, m);
                    error = e;
                    look = Some(made.look);
                    Drawing::Block(made.block.clone())
                }
                Content::Text(t) => {
                    let room = paper.room() - r.frame.left as f32;
                    let width = r.frame.width.map_or(room.max(50.0), |w| w as f32);
                    let maths: Vec<_> = (t.formulas.iter())
                        .filter_map(|f| match &f.content {
                            Content::Math(m) => Some((f.id, m, set(f.id, m))),
                            _ => None,
                        })
                        .collect();
                    let keys: Vec<Key> = maths.iter().map(|(_, _, (_, key, _))| *key).collect();
                    let own = (&t.paragraphs, &t.formats, width.to_bits(), keys);
                    let made = texts.get(hypatia_eval::key(None, own), || {
                        let blocks: Vec<Inline> = maths
                            .iter()
                            .map(|(_, m, (f, ..))| Inline::new(&m.expr, (*f.block).clone(), SIZE))
                            .collect();
                        let mut set =
                            text(&paragraphs(t, LINE * SIZE), &blocks, width - TEXT_ROOM, SIZE);
                        set.block.width = width - 2.0 * INSET;
                        let formulas = blocks.iter().zip(set.places);
                        let formulas =
                            formulas.map(|(b, at)| (at, b.above, b.below, inline_width(&b.block)));
                        Lines {
                            look: look_of(&set.block),
                            block: Arc::new(set.block),
                            lines: Arc::new(set.lines),
                            formulas: formulas.collect(),
                        }
                    });
                    lines = made.lines.clone();
                    for ((id, _, (set, _, error)), (at, above, below, width)) in
                        maths.into_iter().zip(&made.formulas)
                    {
                        // In page coordinates below.
                        inner.push(Inner {
                            id,
                            set,
                            origin: *at,
                            width: *width,
                            above: *above,
                            below: *below,
                            error,
                            waiting: false,
                        });
                    }
                    look = Some(made.look);
                    Drawing::Block(made.block.clone())
                }
                Content::Picture(p) => {
                    Drawing::Picture(self.pictures.get(&p.part).cloned().flatten())
                }
                Content::Plot(p) => {
                    let outcome = of.get(&r.id);
                    error = outcome
                        .and_then(|o| o.plot.as_ref())
                        .and_then(|po| po.traces.iter().find_map(|t| t.as_ref().err()))
                        .map(ToString::to_string);
                    let edit = self.plot_edit.filter(|(i, _)| *i == index).map(|(_, s)| s);
                    let bad = outcome.and_then(|o| o.plot.as_ref()).map_or(vec![], bad_limits);
                    let taken = outcome.map_or(&[][..], |o| &o.taken);
                    Drawing::Plot(Box::new(plot_art(p, &r.frame, edit, &bad, &ws.settings, taken)))
                }
                Content::Auto(a) => match auto_block(&a.kind.text(&filling)) {
                    Some(b) => Drawing::Block(Arc::new(b)),
                    None => continue,
                },
                Content::Raw(_) => {
                    error =
                        Some("Hypatia kennt diesen Bereich nicht. Er bleibt, wie er ist.".into());
                    Drawing::Picture(None)
                }
                Content::Damaged(_) => {
                    error = Some("Dieser Bereich ist beschädigt. Er bleibt, wie er ist.".into());
                    Drawing::Picture(None)
                }
            };
            let left = paper.left + r.frame.left as f32;
            let mut top = paper.top + r.frame.top as f32;
            // Of a text box `top` is where the first baseline would be without formulas, of a block
            // the upper edge.
            if let (Content::Text(t), Some(l)) = (&r.content, lines.first()) {
                top += l.above + if t.block { TEXT_FRAME / 2.0 } else { -SIZE };
            }
            // In the file, `top` is the first baseline of math, but a picture's upper edge.
            let inset = if matches!(r.content, Content::Auto(_)) { AUTO_INSET } else { INSET };
            let (x, y, width, height) = match (&drawing, &r.content) {
                (Drawing::Block(b), _) => {
                    (left + inset, top - b.ascent - PAD, b.width, b.height() + 2.0 * PAD)
                }
                (_, Content::Picture(p)) => {
                    (left, top, p.display_width as f32, p.display_height as f32)
                }
                (Drawing::Plot(a), _) => (left, top, a.width, a.height),
                _ => {
                    let size = |v: f64| (v as f32).clamp(UNKNOWN, 1000.0);
                    (left, top, size(r.frame.actual_width), size(r.frame.actual_height))
                }
            };
            if zone == Zone::Sheet {
                self.height = self.height.max(y + height + body.bottom());
            }
            let is_math = matches!(r.content, Content::Math(_));
            let is_text = matches!(&r.content, Content::Text(t) if !t.fixed);
            let origin = (left + inset, top);
            let key = fingerprint(&drawing, look, &r.content, width, height);
            let outcome = of.get(&r.id);
            let at = outcome.map_or(&[][..], |o| o.at.as_slice());
            let mut frames = vec![];
            if let (Drawing::Block(b), true) = (&drawing, error.is_some()) {
                let all = (x - 2.0, y, width + 4.0, height);
                frames.push(frame_of(&b.marks, at, origin).unwrap_or(all));
            }
            let mut again = vec![];
            let mut twice = |id: u32, m: &Math, field, marks: &[Mark], origin| {
                let taken = self.names.get(&id).map_or(&[][..], |n| &n.taken);
                if let Some((_, path)) = defined(&m.expr).filter(|(n, _)| taken.contains(n))
                    && let Some(frame) = frame_of(marks, std::slice::from_ref(&path), origin)
                {
                    again.push(Again { field, path, frame });
                }
            };
            if matches!(r.content, Content::Raw(_) | Content::Damaged(_)) {
                frames.push((x, y, width, height));
            }
            if let (Drawing::Block(b), Content::Math(m)) = (&drawing, &r.content) {
                twice(r.id, m, Field::Own, &b.marks, origin);
            }
            // What is switched off is grey, too.
            let off = |c: &Content| matches!(c, Content::Math(m) if m.is_off());
            let waiting = outcome.is_some_and(|o| o.waiting.is_some()) || off(&r.content);
            let mut clock = (asks == Some(r.id)).then_some((x + width, y + height));
            for i in &mut inner {
                i.origin = (origin.0 + i.origin.0, origin.1 + i.origin.1);
                let own = of.get(&i.id);
                i.waiting = own.is_some_and(|o| o.waiting.is_some());
                let formula = r.with_formulas().into_iter().find(|f| f.id == i.id);
                i.waiting |= formula.is_some_and(|f| off(&f.content));
                if let Some(Content::Math(m)) = formula.map(|f| &f.content) {
                    twice(i.id, m, Field::Text(i.id), &i.set.block.marks, i.origin);
                }
                if asks == Some(i.id) {
                    let (x, y, w, h) = i.frame();
                    clock = Some((x + w, y + h));
                }
                if i.error.is_some() {
                    let at = own.map_or(&[][..], |o| o.at.as_slice());
                    let (x, y, w, h) = i.frame();
                    frames.push(frame_of(&i.set.block.marks, at, i.origin).unwrap_or((x, y, w, h)));
                    error = error.or(i.error.clone());
                }
            }
            // Grey is another picture.
            let mut look = std::hash::DefaultHasher::new();
            (key, waiting).hash(&mut look);
            // The colours of the names of a plot.
            if matches!(r.content, Content::Plot(_)) {
                outcome.map(|o| &o.taken).hash(&mut look);
            }
            inner.iter().for_each(|i| i.waiting.hash(&mut look));
            let key = if inset == AUTO_INSET { key } else { look.finish() };
            self.parts.push(Part {
                region: index,
                zone,
                auto: match &r.content {
                    Content::Auto(a) => Some(a.kind),
                    _ => None,
                },
                x,
                y,
                width,
                height,
                origin,
                error,
                frames,
                again,
                is_math,
                is_text,
                lines,
                inner,
                waiting,
                clock,
                key,
                drawing,
            });
            if let (Some(part), Some(plot)) =
                (self.parts.last_mut(), outcome.and_then(|o| o.plot.as_ref()))
            {
                part.frame_plot(plot);
            }
        }
        (self.seen, self.formulas, self.texts) = (seen, formulas, texts);
    }

    pub fn expr(&self, region: usize) -> Option<&Expr> {
        match &self.worksheet.regions.get(region)?.content {
            Content::Math(m) => Some(&m.expr),
            _ => None,
        }
    }

    /// The formula in a field of a region.
    pub fn formula(&self, region: usize, field: Field) -> Option<Expr> {
        match field {
            Field::Own => self.expr(region).cloned(),
            Field::Plot(slot) => self.plot_expr(region, slot),
            Field::Text(id) => {
                let f = self.text(region)?.formulas.iter().find(|f| f.id == id)?;
                match &f.content {
                    Content::Math(m) => Some(m.expr.clone()),
                    _ => None,
                }
            }
        }
    }

    /// Replace a formula in a text; the text and what is below it make room.
    pub fn set_text_formula(&mut self, region: usize, id: u32, expr: Expr) {
        let Some(mut t) = self.text(region).cloned() else { return };
        for f in t.formulas.iter_mut().filter(|f| f.id == id) {
            if let Content::Math(m) = &mut f.content {
                m.expr = expr.clone();
                m.expr.forget_results();
                m.result = MathResult::default();
            }
        }
        self.values.remove(&id);
        self.set_text(region, t, None);
    }

    /// An empty formula for a text.
    pub fn new_formula(&self) -> Region {
        Region { id: self.free_id(), frame: Frame::default(), content: math_of(Expr::Placeholder) }
    }

    /// The formulas of copied text with ids nothing else has.
    pub fn with_new_ids(&self, mut t: Text) -> Text {
        for (id, f) in (self.free_id()..).zip(&mut t.formulas) {
            f.id = id;
        }
        t
    }

    pub fn plot(&self, region: usize) -> Option<&Plot> {
        match &self.worksheet.regions.get(region)?.content {
            Content::Plot(p) => Some(p),
            _ => None,
        }
    }

    pub fn is_plot(&self, region: usize) -> bool {
        self.plot(region).is_some()
    }

    /// The formula in a field of a plot.
    pub fn plot_expr(&self, region: usize, slot: PlotSlot) -> Option<Expr> {
        self.plot(region)?.slot(slot)
    }

    /// Tell which field of a plot the cursor is in. A limit is then drawn as typed, and the axis of
    /// an expression shows the places for units.
    pub fn set_plot_edit(&mut self, edit: Option<(usize, PlotSlot)>) {
        if self.plot_edit == edit {
            return;
        }
        let look = |e: Option<(usize, PlotSlot)>| {
            e.map(|(r, s)| (r, s.name().map(|(x_axis, _)| x_axis), s.is_limit().then_some(s)))
        };
        let redraw = look(self.plot_edit) != look(edit);
        self.plot_edit = edit;
        if redraw {
            self.rebuild();
        }
    }

    /// The formula with this id, also one in a text.
    fn math(&self, id: u32) -> Option<&Math> {
        self.worksheet.regions.iter().find_map(|r| match &r.content {
            Content::Math(m) if r.id == id => Some(m),
            Content::Text(t) => t.formulas.iter().find_map(|f| match &f.content {
                Content::Math(m) if f.id == id => Some(m),
                _ => None,
            }),
            _ => None,
        })
    }

    /// Tell which formula the cursor is in.
    pub fn set_math_edit(&mut self, edit: Option<u32>) {
        let old = std::mem::replace(&mut self.math_edit, edit);
        let hole = |i: Option<u32>| {
            // Behind the result of `=` there is a place for a unit then, and the rows of a long one have numbers.
            i.and_then(|i| self.math(i)).is_some_and(|m| {
                has_equal(&m.expr)
                    || as_shown(&m.expr, Look::Left) != as_shown(&m.expr, Look::Edited)
            })
        };
        if old != edit && (hole(old) || hole(edit)) {
            self.rebuild();
        }
    }

    /// Replace the formula in a field of a plot; the plot is calculated again.
    pub fn set_plot_expr(&mut self, region: usize, slot: PlotSlot, expr: Expr) {
        self.change_plot(region, |p| p.set_slot(slot, expr));
        if !slot.is_limit() {
            self.fit_plot(region);
        }
    }

    /// Change a plot otherwise and calculate it again.
    pub fn change_plot(&mut self, region: usize, f: impl FnOnce(&mut Plot)) {
        if let Some(Content::Plot(p)) =
            self.worksheet.regions.get_mut(region).map(|r| &mut r.content)
        {
            f(p);
        }
        self.rebuild();
    }

    /// Make room for the expressions of a plot beside its graph, as Mathcad does after each change.
    pub fn fit_plot(&mut self, region: usize) {
        let Some(Drawing::Plot(a)) = self.part_of(region).map(|p| &p.drawing) else { return };
        let ((w, h), (gw, gh)) = a.fitted();
        let legends = [true, false].map(|x| f64::from(a.names_size(x).0));
        if let Some(p) = self.worksheet.regions.get_mut(region).and_then(|r| match &mut r.content {
            Content::Plot(p) => Some(p),
            _ => None,
        }) {
            (p.x.legend, p.y.legend) = (Some(legends[0]), Some(legends[1]));
        }
        let Some(Drawing::Plot(a)) = self.part_of(region).map(|p| &p.drawing) else { return };
        if (w, h) == (a.width, a.height) && (gw, gh) == a.graph {
            return;
        }
        let Some(r) = self.worksheet.regions.get_mut(region) else { return };
        // Without the noise of single precision.
        let clean = |v: f32| (f64::from(v) * 1e3).round() / 1e3;
        (r.frame.width, r.frame.height) = (Some(clean(w)), Some(clean(h)));
        if let Content::Plot(p) = &mut r.content {
            (p.graph_width, p.graph_height) = (clean(gw), clean(gh));
        }
        self.rebuild();
    }

    /// Give the graph of a plot another size; the room beside it stays as it needs to be.
    pub fn set_graph(&mut self, region: usize, (w, h): (f64, f64)) {
        let (least_w, least_h) = hypatia_model::GRAPH_MIN;
        self.change_plot(region, |p| {
            (p.graph_width, p.graph_height) = (w.max(least_w), h.max(least_h));
        });
        self.fit_plot(region);
    }

    /// A new, empty plot with its upper left corner at (left, top), in region coordinates.
    pub fn add_plot(&mut self, left: f32, top: f32) -> usize {
        let id = self.free_id();
        self.worksheet.regions.push(Region {
            id,
            frame: self.frame_at(left, top),
            content: Content::Plot(Box::new(Plot::empty())),
        });
        self.rebuild();
        let region = self.worksheet.regions.len() - 1;
        self.fit_plot(region);
        region
    }

    pub fn text(&self, region: usize) -> Option<&Text> {
        match &self.worksheet.regions.get(region)?.content {
            Content::Text(t) => Some(t),
            _ => None,
        }
    }

    /// Replace a text. Below a text block the others make room by whole rows, as in Mathcad: it
    /// keeps the next region one row more below its first line than it has lines, and takes
    /// everything along by a row for each line it loses. A text box moves nothing.
    /// With `places` (undo) all regions go there instead.
    pub fn set_text(&mut self, region: usize, new: Text, places: Option<&[f64]>) {
        let height = |s: &Self| s.part_of(region).map_or(LINE * SIZE, Part::text_height);
        let Some(old) = self.text(region) else { return };
        // A new text takes its room with the first character.
        let before = if old.paragraphs.is_empty() { 0.0 } else { height(self) };
        let block = new.block;
        if let Content::Text(t) = &mut self.worksheet.regions[region].content {
            *t = new;
        }
        self.rebuild();
        self.measure(region);
        if let Some(places) = places.filter(|p| p.len() == self.worksheet.regions.len()) {
            for (r, top) in self.worksheet.regions.iter_mut().zip(places) {
                r.frame.top = *top;
            }
            return self.rebuild();
        }
        if block && self.waiting() {
            self.growing.insert(self.worksheet.regions[region].id);
        }
        self.make_room(region, before);
    }

    /// As Mathcad does when it opens a sheet: what lies in the room of a text block moves down with
    /// all below it, from the first block to the last.
    fn make_all_rooms(&mut self) {
        let ws = &self.worksheet;
        let is_block = |r: &Region| {
            r.frame.zone == Zone::Sheet
                && matches!(&r.content, Content::Text(t) if t.block && !t.paragraphs.is_empty())
        };
        let mut blocks: Vec<usize> =
            (0..ws.regions.len()).filter(|i| is_block(&ws.regions[*i])).collect();
        blocks.sort_by(|a, b| ws.regions[*a].frame.top.total_cmp(&ws.regions[*b].frame.top));
        for region in blocks {
            self.make_room(region, 0.0);
            // Its formulas may still get results and make it higher.
            if self.waiting() {
                self.growing.insert(self.worksheet.regions[region].id);
            }
        }
    }

    /// A text block that was `before` high takes along what is below it.
    fn make_room(&mut self, region: usize, before: f32) {
        let now = self.part_of(region).map_or(LINE * SIZE, Part::text_height);
        let block = self.text(region).is_some_and(|t| t.block);
        if !block || (now - before).abs() < 0.5 {
            return;
        }
        let top = self.worksheet.regions[region].frame.top;
        let grid = self.worksheet.settings.page.grid;
        // Rows each region below could come closer; negative if it has to move away. Measured: the
        // lines, the region's frame above its baseline and a little more have to fit in between.
        let own = |r: &Region| r.frame.zone == Zone::Sheet;
        let spare = |p: &Part| {
            if p.zone != Zone::Sheet {
                return None;
            }
            let gap = self.worksheet.regions[p.region].frame.top - top;
            // At least a line of text, also above a picture, whose top is its upper edge.
            let formula = self.view(p.region, Field::Own).filter(|_| p.is_math);
            let above = f64::from(match (formula, p.lines.first()) {
                (Some(e), _) => hypatia_layout::room(&e).0 + CLEAR,
                (None, Some(_)) => SIZE + 2.5,
                (None, None) => (p.origin.1 - p.frame().1).max(SIZE) + 2.5,
            });
            let room = f64::from(now) + above;
            (gap > 0.0).then(|| ((gap - room) / grid).floor())
        };
        let Some(spare) = self.parts.iter().filter_map(spare).reduce(f64::min) else { return };
        // Each line taken away is worth the rows it covers.
        let rows = (f64::from(LINE * SIZE) / grid).ceil();
        let less = f64::from((before - now) / (LINE * SIZE));
        let by = if now < before { -spare.min((less * rows).round()) } else { (-spare).max(0.0) };
        if by != 0.0 {
            for r in self.worksheet.regions.iter_mut().filter(|r| own(r) && r.frame.top > top) {
                r.frame.top += by * grid;
            }
            self.rebuild();
        }
    }

    /// Move a region down until it lies on no other one.
    pub fn move_below_others(&mut self, region: usize) {
        let Some(own) = self.part_of(region).map(Part::bounds) else { return };
        let grid = self.paper().grid;
        let others: Vec<_> = self.near().filter(|p| p.region != region).map(Part::bounds).collect();
        let meets = |down: f32| {
            let (x, y, w, h) = (own.0, own.1 + down, own.2, own.3);
            others.iter().any(|o| o.0 < x + w && x < o.0 + o.2 && o.1 < y + h && y < o.1 + o.3)
        };
        let rows = (0..10_000_u32).find(|n| !meets(*n as f32 * grid)).unwrap_or(0);
        if rows > 0 {
            let down = f64::from(rows) * self.worksheet.settings.page.grid;
            self.worksheet.regions[region].frame.top += down;
            self.rebuild();
        }
    }

    /// The parts of what is being edited.
    fn near(&self) -> impl DoubleEndedIterator<Item = &Part> {
        self.parts.iter().filter(|p| p.zone == self.zone)
    }

    /// How far down every region is.
    pub fn places(&self) -> Vec<f64> {
        self.worksheet.regions.iter().map(|r| r.frame.top).collect()
    }

    /// Note the size of a text's box, for the file.
    fn measure(&mut self, region: usize) {
        let height = self.part_of(region).map_or(LINE * SIZE, Part::text_height);
        if let Some(r) = self.worksheet.regions.get_mut(region) {
            r.frame.actual_width = r.frame.width.unwrap_or(r.frame.actual_width);
            r.frame.actual_height = f64::from(height + TEXT_FRAME);
        }
    }

    #[cfg(test)]
    pub fn pictures_read(&self) -> bool {
        !self.pictures.is_empty() && self.pictures.values().all(Option::is_some)
    }

    /// Something Hypatia cannot show. It can only be moved and deleted.
    pub fn is_unknown(&self, region: usize) -> bool {
        let region = self.worksheet.regions.get(region);
        region.is_some_and(|r| matches!(r.content, Content::Raw(_) | Content::Damaged(_)))
    }

    /// What of the file could not be read, for the user.
    pub fn problems(&self) -> Option<String> {
        let all = self.doc.problems().iter().map(|p| match p {
            Problem::Regions(1) => "Ein Bereich ist beschädigt".to_owned(),
            Problem::Regions(n) => format!("{n} Bereiche sind beschädigt"),
            Problem::Zone(Zone::Footer) => "Die Fußzeile ist beschädigt".into(),
            Problem::Zone(_) => "Die Kopfzeile ist beschädigt".into(),
            Problem::Settings => "Einstellungen sind beschädigt".into(),
        });
        let all = all.collect::<Vec<_>>().join(". ");
        (!all.is_empty())
            .then(|| format!("{all}.\nAlles andere ist da; Beschädigtes bleibt in der Datei."))
    }

    /// Whether the region is the same as in the file that was opened.
    pub fn is_as_in_the_file(&self, region: usize) -> bool {
        let plain = |r: &Region| {
            let mut r = r.clone();
            r.forget_results();
            (r.id, r.content)
        };
        let now = self.worksheet.regions.get(region).map(plain);
        now.is_some_and(|n| self.doc.worksheet.regions.iter().any(|r| r.id == n.0 && plain(r) == n))
    }

    pub fn is_picture(&self, region: usize) -> bool {
        let region = self.worksheet.regions.get(region);
        region.is_some_and(|r| matches!(r.content, Content::Picture(_)))
    }

    /// A picture file with its upper left corner at (left, top), in region coordinates, as large as
    /// its resolution says.
    pub fn add_picture(&mut self, left: f32, top: f32, bytes: Vec<u8>) -> Result<usize, String> {
        let kind = render::picture_kind(&bytes).ok_or("nur PNG, JPEG, BMP und GIF")?;
        let pix = render::decode(&bytes)?;
        let (x, y) = render::resolution(&bytes);
        let width = f64::from(pix.width()) * 96.0 / x;
        let height = f64::from(pix.height()) * 96.0 / y;
        let part =
            Arc::make_mut(&mut self.doc).add_picture(bytes, kind).map_err(|e| e.to_string())?;
        self.pictures.insert(part.clone(), Some(pix));
        let id = self.free_id();
        self.worksheet.regions.push(Region {
            id,
            frame: self.frame_at(left, top),
            content: Content::Picture(Picture { part, display_width: 0.0, display_height: 0.0 }),
        });
        let region = self.worksheet.regions.len() - 1;
        self.set_size(region, width, height);
        Ok(region)
    }

    fn set_size(&mut self, region: usize, width: f64, height: f64) {
        if let Some(r) = self.worksheet.regions.get_mut(region)
            && let Content::Picture(p) = &mut r.content
        {
            (p.display_width, p.display_height) = (width, height);
            (r.frame.width, r.frame.height) = (Some(width), Some(height));
            (r.frame.actual_width, r.frame.actual_height) = (width, height);
        }
        self.rebuild();
    }

    /// Give a picture that was `from` (width, height) large another size, in proportion.
    pub fn scale_picture(&mut self, region: usize, from: (f32, f32), by: f32) {
        let (w, h) = (f64::from(from.0).max(1e-3), f64::from(from.1).max(1e-3));
        let by = f64::from(by).max(PICTURE_MIN / w.min(h));
        self.set_size(region, w * by, h * by);
    }

    pub fn set_width(&mut self, region: usize, width: f64) {
        if let Some(r) = self.worksheet.regions.get_mut(region) {
            r.frame.width = Some(width.max(TEXT_MIN));
        }
        self.rebuild();
        self.measure(region);
    }

    /// A formula becomes a text box in its place.
    pub fn make_text(&mut self, region: usize, text: Text) {
        if let Some(r) = self.worksheet.regions.get_mut(region) {
            r.frame.width = Some(TEXT_WIDTH);
            r.content = Content::Text(text);
        }
        self.rebuild();
        self.measure(region);
    }

    /// A new, empty text with its first baseline at (left, top), in region coordinates: a box, or
    /// a block across the page.
    pub fn add_text(&mut self, left: f32, top: f32, block: bool) -> usize {
        let id = self.free_id();
        let page = self.worksheet.settings.page;
        let width = if block { page.width - page.left - page.right } else { TEXT_WIDTH };
        let frame = self.frame_at(if block { 0.0 } else { left }, top);
        self.worksheet.regions.push(Region {
            id,
            frame: Frame { width: Some(width), ..frame },
            content: Content::Text(Text { block, ..Text::default() }),
        });
        self.rebuild();
        let region = self.worksheet.regions.len() - 1;
        self.measure(region);
        region
    }

    /// Replace a math region's expression; the stored result no longer applies.
    pub fn set_expr(&mut self, region: usize, expr: Expr) {
        if let Some(Content::Math(m)) =
            self.worksheet.regions.get_mut(region).map(|r| &mut r.content)
        {
            m.expr = expr;
            m.expr.forget_results();
            m.result = MathResult::default();
        }
        if let Some(r) = self.worksheet.regions.get(region) {
            self.values.remove(&r.id);
        }
        self.rebuild();
    }

    /// A new, empty math region whose baseline starts at (left, top), in region coordinates.
    pub fn add_math(&mut self, left: f32, top: f32) -> usize {
        let id = self.free_id();
        self.worksheet.regions.push(Region {
            id,
            frame: self.frame_at(left, top),
            content: math_of(Expr::Placeholder),
        });
        self.rebuild();
        self.worksheet.regions.len() - 1
    }

    /// Never the id of a text or picture that was deleted: undo may bring it back.
    fn free_id(&self) -> u32 {
        let all = self.worksheet.regions.iter().flat_map(Region::with_formulas);
        let used = all.map(|r| r.id + 1).max().unwrap_or(0);
        used.max(self.doc.free_id())
    }

    /// Copies of `regions` with the first one's baseline and the leftmost one's left edge at
    /// (left, top), in region coordinates. Returns their indices. A header or footer takes no plots
    /// and only one page number, one date, ...; the sheet takes none of these.
    pub fn paste(&mut self, regions: &[Region], left: f32, top: f32) -> Vec<usize> {
        let regions: Vec<_> = regions
            .iter()
            .filter(|r| match &r.content {
                Content::Auto(a) => self.zone != Zone::Sheet && self.auto_like(a.kind).is_none(),
                Content::Plot(_) => self.zone == Zone::Sheet,
                _ => true,
            })
            .collect();
        let least =
            |f: fn(&Region) -> f64| regions.iter().map(|r| f(r)).reduce(f64::min).unwrap_or(0.0);
        let (x0, y0) = (least(|r| r.frame.left), least(|r| r.frame.top));
        let (left, top) = self.place(left, top);
        let area = self.area();
        let first = self.worksheet.regions.len();
        for r in regions {
            let id = self.free_id();
            Arc::make_mut(&mut self.doc).copy_original(r.id, id);
            let mut r = Region { id, ..r.clone() };
            r.frame.zone = self.zone;
            r.frame.left += left - x0;
            r.frame.top += top - y0;
            if let Some(area) = area {
                r.frame.left = r.frame.left.clamp(0.0, area.last().0);
                r.frame.top = r.frame.top.clamp(0.0, area.last().1);
            }
            if let Content::Text(t) = &mut r.content {
                (id + 1..).zip(&mut t.formulas).for_each(|(id, f)| f.id = id);
                // There are no blocks in headers and footers.
                if area.is_some() && t.block {
                    t.block = false;
                    r.frame.width = Some(TEXT_WIDTH);
                }
            }
            self.worksheet.regions.push(r);
        }
        self.rebuild();
        (first..self.worksheet.regions.len()).collect()
    }

    /// What the formula with this id shows behind `=` and `→`.
    pub fn results(&self, id: u32) -> Results {
        let Some(f) = self.seen.get(&id) else { return Results::default() };
        let (shown, mut arrows) = (&f.shown, f.arrows.iter().cloned());
        let arrow = arrows.next().flatten();
        Results { equal: Some(shown.expr()), arrow, before: arrows.collect() }
    }

    /// The formula in a field as the cursor goes through it, with its results.
    pub fn view(&self, region: usize, field: Field) -> Option<Expr> {
        let id = match field {
            Field::Own => self.worksheet.regions.get(region)?.id,
            Field::Text(id) => id,
            Field::Plot(_) => return self.formula(region, field),
        };
        Some(with_results(&self.formula(region, field)?, &self.results(id)))
    }

    /// Some regions as a file of their own, for another window.
    pub fn file_of(&self, regions: Vec<Region>) -> Option<Vec<u8>> {
        let settings = self.worksheet.settings.clone();
        self.doc.save(&Worksheet { regions, settings }).ok()
    }

    /// The regions of such a file, with their pictures, to be pasted here. What only the other sheet can
    /// write (a text with a table) is left out.
    pub fn regions_from(&mut self, file: Vec<u8>) -> Option<Vec<Region>> {
        let other = Document::from_bytes(file).ok()?;
        let mut out = vec![];
        for (id, mut r) in (self.free_id()..).zip(other.worksheet.regions.iter().cloned()) {
            r.id = id;
            match &mut r.content {
                Content::Raw(_) | Content::Damaged(_) => continue,
                Content::Text(t) if t.fixed => continue,
                Content::Text(t) => t.part = None,
                Content::Picture(p) => {
                    let Ok(bytes) = other.part(&p.part) else { continue };
                    let Some(kind) = render::picture_kind(&bytes) else { continue };
                    let pix = render::decode(&bytes).ok();
                    let Ok(part) = Arc::make_mut(&mut self.doc).add_picture(bytes, kind) else {
                        continue;
                    };
                    self.pictures.insert(part.clone(), pix);
                    p.part = part;
                }
                _ => {}
            }
            out.push(r);
        }
        Some(out)
    }

    /// Some regions as they look, on white, and the scale they are drawn at: `scale`, or less if there would
    /// be too many pixels.
    pub fn picture_of(&self, regions: &[usize], scale: f32) -> Option<(Pixmap, f32)> {
        let shown = || self.parts.iter().filter(|p| regions.contains(&p.region));
        let edge = |f: fn(&Part) -> f32, pick: fn(f32, f32) -> f32| shown().map(f).reduce(pick);
        let (left, top) = (edge(|p| p.x, f32::min)?, edge(|p| p.y, f32::min)?);
        let right = edge(|p| p.x + p.width, f32::max)?;
        let bottom = edge(|p| p.y + p.height, f32::max)?;
        // A little room, also for what sticks out of its box.
        let (left, top) = (left - ROOM, top - ROOM);
        let (width, height) = (right + ROOM - left, bottom + ROOM - top);
        let scale = scale.min((MOST_PIXELS / (width * height)).sqrt());
        let scale = scale.min(16384.0 / width.max(height));
        let px = |v: f32| (v * scale).ceil() as u32;
        let mut out = render::page(px(width), px(height))?;
        for p in shown() {
            let Some((pix, (dx, dy))) = p.raster(scale) else { continue };
            let at = |v: f32, d: f32| ((v * scale).round() + d) as i32;
            render::stamp(&mut out, &pix, at(p.x - left, dx), at(p.y - top, dy));
        }
        Some((out, scale))
    }

    /// The page number, date, ... of the header or footer being edited.
    pub fn auto_like(&self, kind: AutoKind) -> Option<usize> {
        self.worksheet.regions.iter().position(|r| {
            let same = matches!(&r.content, Content::Auto(a) if a.kind.is_like(&kind));
            same && r.frame.zone == self.zone
        })
    }

    /// Which one a region is.
    pub fn auto(&self, region: usize) -> Option<AutoKind> {
        match &self.worksheet.regions.get(region)?.content {
            Content::Auto(a) => Some(a.kind),
            _ => None,
        }
    }

    /// A text that fills itself in, with its baseline at (left, top), in region coordinates.
    pub fn add_auto(&mut self, left: f32, top: f32, kind: AutoKind) -> usize {
        let content = Content::Auto(AutoText { kind, format: String::new(), shown: String::new() });
        let (id, frame) = (self.free_id(), self.frame_at(left, top));
        self.worksheet.regions.push(Region { id, frame, content });
        self.rebuild();
        self.worksheet.regions.len() - 1
    }

    /// Give a page number or date another form.
    pub fn set_auto(&mut self, region: usize, kind: AutoKind) {
        if let Some(Content::Auto(a)) =
            self.worksheet.regions.get_mut(region).map(|r| &mut r.content)
        {
            a.kind = kind;
        }
        self.rebuild();
    }

    pub fn remove(&mut self, region: usize) {
        if region < self.worksheet.regions.len() {
            self.worksheet.regions.remove(region);
            self.rebuild();
        }
    }

    /// Move regions by whole grid cells, so that what was aligned stays aligned.
    pub fn move_regions(&mut self, regions: &[usize], dx: f32, dy: f32) {
        // Together, so that they keep their places to each other at the page's edge.
        let least = |f: fn(&Region) -> f64| {
            let all = regions.iter().filter_map(|&i| self.worksheet.regions.get(i));
            all.map(f).reduce(f64::min).unwrap_or(0.0)
        };
        let mut dx = self.on_grid(dx).max(-least(|r| r.frame.left));
        let mut dy = self.on_grid(dy).max(-least(|r| r.frame.top));
        if let Some(area) = self.area() {
            let most = |f: fn(&Region) -> f64| -least(f);
            dx = dx.min((area.last().0 - most(|r| -r.frame.left)).max(0.0));
            dy = dy.min((area.last().1 - most(|r| -r.frame.top)).max(0.0));
        }
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        for &i in regions {
            if let Some(r) = self.worksheet.regions.get_mut(i) {
                r.frame.left += dx;
                r.frame.top += dy;
            }
        }
        self.rebuild();
    }

    /// The first part a straight move between two page points runs into, and where it enters
    /// it. Parts containing the start are passed through. Moves are horizontal or vertical.
    pub fn entered(&self, from: (f32, f32), to: (f32, f32)) -> Option<(&Part, (f32, f32))> {
        let inside = |p: &Part, (x, y): (f32, f32)| {
            let (left, top, width, height) = p.frame();
            x >= left && x <= left + width && y >= top && y <= top + height
        };
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        self.near()
            .filter(|p| !inside(p, from))
            .filter_map(|p| {
                let (left, top, width, height) = p.frame();
                // Distance travelled until the edge, and the point there.
                let (t, at) = if dy == 0.0 {
                    let edge = if dx > 0.0 { left } else { left + width };
                    let t = (edge - from.0) / dx;
                    (t, (edge + dx.signum() * 0.5, from.1))
                } else {
                    let edge = if dy > 0.0 { top } else { top + height };
                    let t = (edge - from.1) / dy;
                    (t, (from.0, edge + dy.signum() * 0.5))
                };
                ((0.0..=1.0).contains(&t) && inside(p, at)).then_some((t, p, at))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, p, at)| (p, at))
    }

    /// Whether a region has its top (baseline) on the line at `y` (region coordinates).
    fn line_taken(&self, y: f32) -> bool {
        let half = self.paper().grid / 2.0;
        let own = self.worksheet.regions.iter().filter(|r| r.frame.zone == Zone::Sheet);
        own.into_iter().any(|r| (r.frame.top as f32 - y).abs() < half)
    }

    /// Move every region whose top is on a line below the one at `y` by so many lines.
    fn shift_below(&mut self, y: f32, lines: f64) {
        let page = self.worksheet.settings.page;
        for r in &mut self.worksheet.regions {
            if r.frame.zone == Zone::Sheet && r.frame.top > f64::from(y) + page.grid / 2.0 {
                r.frame.top += lines * page.grid;
            }
        }
        self.rebuild();
    }

    /// A blank line below the line at `y`: what is on the line itself stays.
    pub fn insert_line(&mut self, y: f32) {
        self.shift_below(y, 1.0);
    }

    /// Take away the line at `y` or else its neighbour below (or `above`), if no region has its
    /// top there. How far regions reach up or down does not matter, as in Mathcad.
    pub fn remove_line(&mut self, y: f32, above: bool) -> bool {
        let grid = self.paper().grid;
        if above && y < grid / 2.0 {
            return false;
        }
        let last = if !self.line_taken(y) {
            y
        } else if above && !self.line_taken(y - grid) {
            y - grid
        } else if !above && !self.line_taken(y + grid) {
            y + grid
        } else {
            return false;
        };
        self.shift_below(last, -1.0);
        true
    }

    /// Regions touching the rectangle between two page points.
    pub fn regions_in(&self, a: (f32, f32), b: (f32, f32)) -> Vec<usize> {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        self.near()
            .filter(|p| p.x < x1 && p.x + p.width > x0 && p.y < y1 && p.y + p.height > y0)
            .map(|p| p.region)
            .collect()
    }

    /// Remove several regions at once.
    pub fn remove_all(&mut self, regions: &[usize]) {
        let mut sorted = regions.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        for i in sorted.into_iter().rev() {
            if i < self.worksheet.regions.len() {
                self.worksheet.regions.remove(i);
            }
        }
        self.rebuild();
    }

    /// The regions, for undo.
    pub fn regions(&self) -> Vec<Region> {
        self.worksheet.regions.clone()
    }

    pub fn restore(&mut self, regions: Vec<Region>) {
        self.worksheet.regions = regions;
        self.rebuild();
    }

    pub fn part_of(&self, region: usize) -> Option<&Part> {
        self.parts.iter().find(|p| p.region == region)
    }

    /// The part under a page point.
    pub fn hit(&self, x: f32, y: f32) -> Option<&Part> {
        self.near().rev().find(|p| {
            // The box of a formula or text has room above and below already.
            let over = if p.is_picture() { 3.0 } else { 0.0 };
            x >= p.x - 3.0
                && x <= p.x + p.width + 3.0
                && y >= p.y - over
                && y <= p.y + p.height + over
        })
    }
}

impl Inner {
    /// Left, top, width and height in page coordinates.
    fn frame(&self) -> (f32, f32, f32, f32) {
        let beside = inline_width(&Block::default()) / 2.0;
        (self.origin.0 - beside, self.origin.1 - self.above, self.width, self.above + self.below)
    }
}

fn math_of(expr: Expr) -> Content {
    Content::Math(Math { expr, result: MathResult::default(), format: None, kept: None })
}

/// Where the place for the side of the limit at `path` is: its left, upper, right and lower edge.
fn limit_side(marks: &[Mark], path: &[usize]) -> Option<(f32, f32, f32, f32)> {
    let point = [path, &[1]].concat();
    let p = marks.iter().find(|m| m.path == point)?;
    let (left, top) = (p.x + p.width, p.y - p.ascent - 4.0);
    Some((left, top, left + 9.0, top + 10.0))
}

/// The box over the operator, comma or bracket the cursor `c` is on, whose node is at `m`: its left, upper,
/// right and lower edge.
fn on_sign(marks: &[Mark], expr: &Expr, c: &Cursor, m: &Mark) -> Option<(f32, f32, f32, f32)> {
    let side = |i: usize| {
        let p = [c.path.as_slice(), &[i]].concat();
        marks.iter().find(|m| m.path == p)
    };
    let end = |m: &Mark| m.x + m.width;
    let (above, below) = (|m: &Mark| m.y - m.ascent, |m: &Mark| m.y + m.descent);
    let (top, bottom) = (above(m) - 1.0, below(m) + 1.0);
    let node = hypatia_edit::get(expr, &c.path)?;
    if matches!(node, Expr::Apply { op: Op::Sqrt, .. }) {
        let inner = side(0)?.x;
        return Some(match c.at {
            // The empty place for the index of a root.
            At::Open => (m.x, top, m.x + 4.0, (top + bottom) / 2.0),
            At::Op => (m.x, top, inner, bottom),
            _ => return None,
        });
    }
    let across = |left: f32, right: f32| Some((left, top, right, bottom));
    if let (Expr::SymEval { .. }, At::Op) = (node, c.at) {
        return across(end(side(0)?), side(2).map_or(end(m), |r| r.x));
    }
    match c.at {
        At::Comma(i) => across(end(side(i - 1)?), side(i)?.x),
        At::Open | At::Close => {
            let mut inner: Vec<_> = marks
                .iter()
                .filter(|k| k.path.len() == c.path.len() + 1 && k.path.starts_with(&c.path))
                .collect();
            inner.sort_by(|a, b| a.path.cmp(&b.path));
            match (c.at, inner.as_slice()) {
                (At::Open, [only]) => across(m.x, only.x),
                (At::Open, [name, first, ..]) => across(end(name), first.x),
                (_, [.., last]) => across(end(last), end(m)),
                _ => None,
            }
        }
        _ => match (side(0)?, side(1)) {
            (l, Some(r)) => match node {
                Expr::Apply { op: Op::Div, .. } => {
                    Some((m.x, below(l), end(m), above(r).max(below(l))))
                }
                Expr::Apply { op: Op::NthRoot, .. } => Some((m.x, below(l), r.x, bottom)),
                // Raised or lowered: the room under or over it.
                Expr::Apply { op: Op::Pow | Op::Column | Op::Row, .. } => {
                    Some((end(l), below(r), end(r), bottom))
                }
                Expr::Call { .. } => Some((end(l), top, end(r), above(r))),
                _ => across(end(l), r.x),
            },
            // A sign in front of its operand, or `!` behind it.
            (l, None) if matches!(node, Expr::Apply { op: Op::Neg | Op::Minus | Op::Not, .. }) => {
                across(m.x, l.x)
            }
            (l, None) => across(end(l), end(m)),
        },
    }
}

/// The only place for the cursor in what a result shows instead of a number.
fn only_stop(e: &Expr) -> Option<At> {
    match hypatia_edit::stops(e).as_slice() {
        [c] if matches!(e, Expr::Raw(_)) => Some(c.at),
        _ => None,
    }
}

impl Part {
    /// On the outline: there a drag moves the region, further inside it selects.
    pub fn on_border(&self, x: f32, y: f32) -> bool {
        let side = if self.is_picture() { PAD } else { 0.0 };
        x < self.x + side
            || x > self.x + self.width - side
            || y < self.y + PAD
            || y > self.y + self.height - PAD
    }

    pub fn is_picture(&self) -> bool {
        matches!(self.drawing, Drawing::Picture(_))
    }

    /// Where the crosshair runs into it: left, top, width, height.
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        if self.auto.is_some() {
            let top = self.origin.1 - AUTO_ABOVE;
            return (self.x - AUTO_INSET, top, self.width + 2.0 * AUTO_INSET, AUTO_HEIGHT);
        }
        if self.is_text { self.text_frame() } else { (self.x, self.y, self.width, self.height) }
    }

    /// Mathcad's frame around a region, where the crosshair enters and leaves it: left, top, width,
    /// height.
    pub fn frame(&self) -> (f32, f32, f32, f32) {
        if !self.is_math {
            return self.bounds();
        }
        let Drawing::Block(b) = &self.drawing else { return self.bounds() };
        let (above, below) = frame_extent(b);
        (self.x - INSET, self.origin.1 - above, self.width + 2.0 * INSET, above + below)
    }

    /// The frame around a text: left, top, width, height.
    pub fn text_frame(&self) -> (f32, f32, f32, f32) {
        let above = self.lines.first().map_or(SIZE, |l| l.above);
        let top = self.origin.1 - above - TEXT_FRAME;
        (self.x - INSET, top, self.width + 2.0 * INSET, self.text_height() + TEXT_FRAME)
    }

    /// How high the lines of a text are together.
    fn text_height(&self) -> f32 {
        let (Some(a), Some(b)) = (self.lines.first(), self.lines.last()) else {
            return LINE * SIZE;
        };
        a.above + b.y + b.below
    }

    /// The formula of a text at a page point.
    pub fn inner_at(&self, x: f32, y: f32) -> Option<u32> {
        let inside = |i: &&Inner| {
            let (left, top, w, h) = i.frame();
            x >= left && x <= left + w && y >= top && y <= top + h
        };
        self.inner.iter().find(inside).map(|i| i.id)
    }

    /// The frame around a formula in a text.
    pub fn inner_frame(&self, id: u32) -> Option<(f32, f32, f32, f32)> {
        self.inner.iter().find(|i| i.id == id).map(Inner::frame)
    }

    /// The line a place in the text is on. Where a line was wrapped, a place belongs to the next
    /// line unless `line_end`.
    pub fn line_of(&self, at: usize, line_end: bool) -> usize {
        let on = |l: &TextLine| l.start <= at && at <= l.end;
        let found =
            if line_end { self.lines.iter().position(on) } else { self.lines.iter().rposition(on) };
        found.unwrap_or(0)
    }

    pub fn lines(&self) -> &[TextLine] {
        &self.lines
    }

    /// The place in line `i` nearest to a page x.
    pub fn place_in_line(&self, i: usize, x: f32) -> usize {
        let Some(l) = self.lines.get(i) else { return 0 };
        let x = x - self.origin.0;
        // The end of a wrapped line is drawn at the start of the next one.
        let wrapped = self.lines.get(i + 1).is_some_and(|n| n.start == l.end);
        let n = l.xs.len() - usize::from(wrapped && l.xs.len() > 1);
        let near =
            |a: &(usize, &f32), b: &(usize, &f32)| (a.1 - x).abs().total_cmp(&(b.1 - x).abs());
        l.start + l.xs[..n].iter().enumerate().min_by(near).map_or(0, |(k, _)| k)
    }

    /// The place in a text nearest to a page point.
    pub fn text_at(&self, x: f32, y: f32) -> usize {
        let reaches = |l: &TextLine| y < self.origin.1 + l.y + l.below;
        let i = self.lines.iter().position(reaches);
        self.place_in_line(i.unwrap_or(self.lines.len().saturating_sub(1)), x)
    }

    /// The cursor in a text: x, top and bottom in page coordinates.
    pub fn text_caret(&self, at: usize, line_end: bool) -> Option<(f32, f32, f32)> {
        let l = self.lines.get(self.line_of(at, line_end))?;
        let (x, y) = (self.origin.0 + l.xs.get(at - l.start)?, self.origin.1 + l.y);
        Some((x, y - 0.95 * SIZE, y + 0.25 * SIZE))
    }

    /// Rectangles behind selected characters: x, top, width, height.
    pub fn text_marks(&self, r: &std::ops::Range<usize>) -> Vec<(f32, f32, f32, f32)> {
        let one = |l: &TextLine| {
            let (a, b) = (r.start.max(l.start), r.end.min(l.end));
            let (x0, x1) = (l.xs.get(a.checked_sub(l.start)?)?, l.xs.get(b.checked_sub(l.start)?)?);
            // A little for the end of a paragraph.
            let more = if r.end > l.end && r.start <= l.end { 4.0 } else { 0.0 };
            let top = self.origin.1 + l.y - 0.95 * SIZE;
            (x1 - x0 + more > 0.0 && b >= a).then_some((
                self.origin.0 + x0,
                top,
                x1 - x0 + more,
                1.2 * SIZE,
            ))
        };
        self.lines.iter().filter_map(one).collect()
    }

    fn marks(&self) -> &[Mark] {
        match &self.drawing {
            Drawing::Block(b) => &b.marks,
            Drawing::Picture(_) | Drawing::Plot(_) => &[],
        }
    }

    /// The block of a field of a plot and its baseline's left end, in page coordinates.
    fn plot_field(&self, slot: PlotSlot) -> Option<(&Block, (f32, f32))> {
        let Drawing::Plot(a) = &self.drawing else { return None };
        let axis = |x_axis: bool| if x_axis { &a.x } else { &a.y };
        let (b, (fx, fy)) = if let Some((x_axis, i)) = slot.name() {
            let (n, p) = (axis(x_axis).names.get(i)?, *a.name_places(x_axis).get(i)?);
            if slot.is_unit() {
                (n.unit.as_ref()?, (p.unit_x, p.y))
            } else {
                (&n.block, (p.x, p.y))
            }
        } else {
            if let Some((x_axis, i)) = slot.marker() {
                let ((x, y), _) = a.marker_pos(x_axis, i)?;
                return Some((&axis(x_axis).markers[i].block, (self.x + x, self.y + y)));
            }
            let x_axis = slot.on_x();
            let i = slot.mark(axis(x_axis).marks.len());
            let b = axis(x_axis).label(i)?;
            (b, render::mark_pos(a, x_axis, i, b.width, b.ascent))
        };
        Some((b, (self.x + fx, self.y + fy)))
    }

    /// The frame around the expressions of an axis of a plot, and the left end of the unit in row
    /// `i`, in page coordinates.
    pub fn names_frame(&self, x_axis: bool, i: usize) -> Option<((f32, f32, f32, f32), f32)> {
        let Drawing::Plot(a) = &self.drawing else { return None };
        let (x, y, w, h) = a.names_frame(x_axis);
        let unit = a.name_places(x_axis).get(i)?.unit_x;
        Some(((self.x + x, self.y + y, w, h), self.x + unit))
    }

    /// The field of a plot at a page point.
    pub fn plot_slot_at(&self, x: f32, y: f32) -> Option<PlotSlot> {
        let Drawing::Plot(a) = &self.drawing else { return None };
        let xs = (0..a.x.markers.len()).map(PlotSlot::XMarker);
        let markers = xs.chain((0..a.y.markers.len()).map(PlotSlot::YMarker));
        // The last mark is the upper limit, also if it is the second one.
        for s in markers.chain(PlotSlot::LIMITS.into_iter().rev()) {
            let Some((b, (fx, fy))) = self.plot_field(s) else { continue };
            if x >= fx - 3.0
                && x <= fx + b.width + 3.0
                && y >= fy - b.ascent - 3.0
                && y <= fy + b.descent + 3.0
            {
                return Some(s);
            }
        }
        for x_axis in [false, true] {
            for (i, p) in a.name_places(x_axis).iter().enumerate() {
                let (left, rule, width) = p.rule;
                let bottom = self.y + rule + 4.0;
                let across = x >= self.x + left - 4.0 && x <= self.x + left + width + 4.0;
                if across && y <= bottom && y >= bottom - p.height {
                    let names = if x_axis { &a.x.names } else { &a.y.names };
                    let unit = names[i].unit.is_some() && x >= self.x + p.unit_x;
                    return Some(match (x_axis, unit) {
                        (true, true) => PlotSlot::XUnit(i),
                        (true, false) => PlotSlot::X(i),
                        (false, true) => PlotSlot::YUnit(i),
                        (false, false) => PlotSlot::Y(i),
                    });
                }
            }
        }
        None
    }

    /// The red frames of a plot: around the names and empty places at fault, or around the whole plot and all
    /// its expressions if it could not be calculated.
    fn frame_plot(&mut self, outcome: &hypatia_eval::PlotOutcome) {
        let mut frames = vec![];
        if let (true, Drawing::Plot(a)) = (outcome.failed, &self.drawing) {
            frames.push((self.x, self.y, self.width, self.height));
            for x_axis in [false, true] {
                // Down to the line under the expression.
                frames.extend(a.name_places(x_axis).iter().map(|n| {
                    let (left, rule, width) = n.rule;
                    let top = self.y + rule - n.height + 4.0;
                    (self.x + left, top, width, self.y + rule - top)
                }));
            }
        }
        for (slot, path) in &outcome.at {
            let (marks, origin) = self.field(Field::Plot(*slot));
            frames.extend(frame_of(marks, std::slice::from_ref(path), origin));
        }
        self.frames = frames;
    }

    /// Marks and baseline of what is edited: a formula of a math region, or a field of a plot.
    fn field(&self, field: Field) -> (&[Mark], (f32, f32)) {
        match field {
            Field::Own => (self.marks(), self.origin),
            Field::Plot(s) => self
                .plot_field(s)
                .map_or((&[], self.origin), |(b, origin)| (b.marks.as_slice(), origin)),
            Field::Text(id) => self
                .inner
                .iter()
                .find(|i| i.id == id)
                .map_or((&[], self.origin), |i| (i.set.block.marks.as_slice(), i.origin)),
        }
    }

    /// The cursor position nearest to a page point.
    pub fn cursor_at(&self, slot: Field, expr: &Expr, x: f32, y: f32) -> Option<Cursor> {
        let (marks, origin) = self.field(slot);
        let (px, py) = (x - origin.0, y - origin.1);
        // The place for the side of a limit has no node of its own.
        for m in marks {
            if let Some(Expr::Apply { op: Op::Limit(_), .. }) = hypatia_edit::get(expr, &m.path)
                && let Some((left, top, right, bottom)) = limit_side(marks, &m.path)
                && (left + 1.0..right).contains(&px)
                && (top..bottom).contains(&py)
            {
                return Some(Cursor { path: m.path.clone(), at: At::Sign });
            }
        }
        let leaf = |m: &&Mark| {
            !m.stops.is_empty()
                || hypatia_edit::get(expr, &m.path)
                    .is_some_and(|e| *e == Expr::Placeholder || only_stop(e).is_some())
        };
        let m = marks.iter().filter(leaf).min_by(|a, b| {
            a.distance(px, py).total_cmp(&b.distance(px, py)).then(b.path.len().cmp(&a.path.len()))
        })?;
        let at = match hypatia_edit::get(expr, &m.path) {
            Some(Expr::Placeholder) => Some(At::Hole),
            Some(e) => only_stop(e),
            None => None,
        };
        if let Some(at) = at {
            return Some(Cursor { path: m.path.clone(), at });
        }
        let nearest = |stops: &[f32]| {
            stops
                .iter()
                .enumerate()
                .min_by(|a, b| (m.x + a.1 - px).abs().total_cmp(&(m.x + b.1 - px).abs()))
                .map(|(i, s)| (i, (m.x + s - px).abs()))
        };
        let base = nearest(&m.stops);
        let sub = nearest(&m.sub);
        let at = match (base, sub) {
            (Some((_, db)), Some((j, ds))) if ds < db => At::Sub(j),
            (Some((i, _)), _) => At::Base(i),
            _ => At::Hole,
        };
        Some(Cursor { path: m.path.clone(), at })
    }

    pub fn caret(&self, slot: Field, expr: &Expr, c: &Cursor) -> Option<Caret> {
        let (marks_all, (ox, oy)) = self.field(slot);
        if let At::Run(..) = c.at {
            // One box around all selected operands.
            let paths = hypatia_edit::covered(expr, c);
            let marks: Vec<_> = marks_all.iter().filter(|m| paths.contains(&m.path)).collect();
            let least = |f: fn(&Mark) -> f32| marks.iter().map(|m| f(m)).reduce(f32::min);
            let most = |f: fn(&Mark) -> f32| marks.iter().map(|m| f(m)).reduce(f32::max);
            let (x, top) = (least(|m| m.x)? - 1.0, least(|m| m.y - m.ascent)? - 1.0);
            return Some(Caret::Box {
                x: ox + x,
                top: oy + top,
                width: most(|m| m.x + m.width)? + 1.0 - x,
                height: most(|m| m.y + m.descent)? + 1.0 - top,
            });
        }
        let m = marks_all.iter().find(|m| m.path == c.path)?;
        let (x, y) = (ox + m.x, oy + m.y);
        Some(match c.at {
            At::Base(i) => {
                Caret::Line { x: x + m.stops.get(i)?, top: y - m.ascent, bottom: y + m.descent }
            }
            At::Sub(i) => {
                let b = y + m.sub_dy;
                Caret::Line { x: x + m.sub.get(i)?, top: b - 8.0, bottom: b + 2.5 }
            }
            At::Left => Caret::Line { x, top: y - m.ascent, bottom: y + m.descent },
            At::Right => Caret::Line { x: x + m.width, top: y - m.ascent, bottom: y + m.descent },
            // The place for the side of a limit, behind its point.
            At::Sign
                if let Some(Expr::Apply { op: Op::Limit(_), .. }) =
                    hypatia_edit::get(expr, &c.path) =>
            {
                let (left, top, right, bottom) = limit_side(marks_all, &c.path)?;
                Caret::Box {
                    x: ox + left,
                    top: oy + top,
                    width: right - left,
                    height: bottom - top,
                }
            }
            // On the sign of a template: a box around all of it.
            At::Sign => Caret::Box {
                x,
                top: y - m.ascent - 1.0,
                width: m.width,
                height: m.ascent + m.descent + 2.0,
            },
            At::Op if hypatia_edit::get(expr, &c.path).is_some_and(hypatia_edit::is_big) => {
                Caret::Box {
                    x,
                    top: y - m.ascent - 1.0,
                    width: m.width,
                    height: m.ascent + m.descent + 2.0,
                }
            }
            // A matrix in a matrix.
            At::Op if matches!(hypatia_edit::get(expr, &c.path), Some(Expr::Raw(_))) => {
                Caret::Box {
                    x: x - 1.0,
                    top: y - m.ascent - 1.0,
                    width: m.width + 2.0,
                    height: m.ascent + m.descent + 2.0,
                }
            }
            At::Op | At::Comma(_) | At::Open | At::Close => {
                let (left, top, right, bottom) = on_sign(marks_all, expr, c, m)?;
                // Between the factors of `2 x` there is almost no room.
                let (width, height) = ((right - left).max(3.0), (bottom - top).max(3.0));
                Caret::Box {
                    x: ox + (left + right - width) / 2.0,
                    top: oy + (top + bottom - height) / 2.0,
                    width,
                    height,
                }
            }
            At::Hole | At::Whole | At::Run(..) => Caret::Box {
                x: x - 1.0,
                top: y - m.ascent - 1.0,
                width: m.width + 2.0,
                height: m.ascent + m.descent + 2.0,
            },
        })
    }

    /// The result of the `=` or `→` at `path`, or the arguments of the call there: left, top, width and height in page coordinates.
    pub fn result_box(&self, field: Field, path: &[usize]) -> Option<(f32, f32, f32, f32)> {
        let (marks, (ox, oy)) = self.field(field);
        let left = marks.iter().find(|m| m.path.strip_prefix(path) == Some(&[0]))?;
        let left = left.x + left.width;
        // The result, and the keywords over an arrow, or all arguments.
        let behind =
            |m: &&Mark| m.path.strip_prefix(path).is_some_and(|p| matches!(p, [i] if *i > 0));
        let behind: Vec<_> = marks.iter().filter(behind).collect();
        let most = |f: fn(&Mark) -> f32| behind.iter().map(|m| f(m)).reduce(f32::max);
        let top = -most(|m| m.ascent - m.y)?;
        let (right, bottom) = (most(|m| m.x + m.width)?, most(|m| m.y + m.descent)?);
        Some((ox + left, oy + top - 1.0, right - left + 1.0, bottom - top + 2.0))
    }

    /// The same part on another page: only a page number differs.
    pub fn on_page(&self, sheet: &Sheet, page: usize, pages: usize) -> Option<Part> {
        let kind = self.auto.filter(|k| matches!(k, AutoKind::PageNumber(_)))?;
        let block = auto_block(&kind.text(&sheet.filling(page, pages)))?;
        let (width, drawing) = (block.width, Drawing::Block(Arc::new(block)));
        let key = auto_key(&drawing, width, self.height);
        Some(Part {
            width,
            drawing,
            key,
            error: None,
            frames: vec![],
            again: vec![],
            lines: Arc::default(),
            inner: vec![],
            ..*self
        })
    }

    /// Pixels at `scale` device pixels per unit, and the offset of their top left corner from
    /// (x, y) in device pixels.
    pub fn raster(&self, scale: f32) -> Option<(Pixmap, (f32, f32))> {
        let (mut p, (dx, dy)) = self.full_raster(scale)?;
        if self.waiting {
            let all = [0.0, 0.0, p.width() as f32, p.height() as f32];
            render::fade(&mut p, all, FAINT);
        }
        for i in self.inner.iter().filter(|i| i.waiting) {
            let (x, y, w, h) = i.frame();
            let (x, y) = ((x - self.x) * scale - dx, (y - self.y) * scale - dy);
            render::fade(&mut p, [x, y, x + w * scale, y + h * scale], FAINT);
        }
        Some((p, (dx, dy)))
    }

    /// The same for paper: of a picture only what is inside `view` (left, top, right and bottom from its
    /// corner, in device pixels). A damaged file can say that it is a hundred pages large.
    fn raster_in(&self, scale: f32, view: [f32; 4]) -> Option<(Pixmap, (f32, f32))> {
        let Drawing::Picture(Some(pix)) = &self.drawing else { return self.raster(scale) };
        let [w, h] = [self.width, self.height].map(|v| (v * scale).round().max(1.0));
        let part = [view[0].max(0.0), view[1].max(0.0), view[2].min(w), view[3].min(h)];
        if part[0] >= part[2] || part[1] >= part[3] {
            return None;
        }
        Some((render::scaled_part(pix, [w, h], part)?, (part[0], part[1])))
    }

    fn full_raster(&self, scale: f32) -> Option<(Pixmap, (f32, f32))> {
        match &self.drawing {
            Drawing::Block(b) => {
                let p = render::block(b, BLEED, scale)?;
                let bleed = -(BLEED * scale).round();
                Some((p, (bleed, (PAD * scale).round() + bleed)))
            }
            Drawing::Plot(a) => {
                let (p, out) = render::plot(a, scale)?;
                Some((p, (-out, 0.0)))
            }
            Drawing::Picture(pix) => {
                let px = |v: f32| (v * scale).round().clamp(1.0, 8192.0) as u32;
                let (w, h) = (px(self.width), px(self.height));
                let p = match pix {
                    Some(p) => render::scaled(p, w, h)?,
                    None => render::grey(w, h)?,
                };
                Some((p, (0.0, 0.0)))
            }
        }
    }
}

/// The largest picture that is copied.
const MOST_PIXELS: f32 = 12e6;
/// Around what it shows.
const ROOM: f32 = 3.0;

/// The box of a text that fills itself in: from its top to the baseline, and its height (measured).
const AUTO_ABOVE: f32 = 15.4;
const AUTO_HEIGHT: f32 = 19.703;

/// Such a text, on one line. Nothing for an empty one.
fn auto_block(s: &str) -> Option<Block> {
    let paragraph = hypatia_layout::Paragraph {
        text: s.to_owned(),
        left: 0.0,
        first: 0.0,
        marker: None,
        gap: false,
    };
    if s.is_empty() {
        return None;
    }
    let set = text(&[paragraph], &[], f32::MAX, SIZE);
    // The block is as wide as it may get, not as its text.
    let width = *set.lines.first()?.xs.last()?;
    Some(Block { width, ..set.block })
}

fn auto_key(d: &Drawing, width: f32, height: f32) -> u64 {
    fingerprint(d, None, &Content::Text(Text::default()), width, height)
}

/// Equal for equal pictures.
fn look_of(b: &Block) -> u64 {
    use hypatia_layout::Item;
    let mut h = std::hash::DefaultHasher::new();
    let mut floats = vec![];
    for i in &b.items {
        match *i {
            Item::Glyph { face, id, x, y, size, slanted, turned, ink } => {
                floats.extend([x, y, size]);
                (face as u8, id, slanted, turned, ink as u8).hash(&mut h);
            }
            Item::Rule { x, y, w, h: rh, ink } => {
                floats.extend([x, y, w, rh]);
                (ink as u8).hash(&mut h);
            }
        }
    }
    floats.iter().for_each(|v| v.to_bits().hash(&mut h));
    h.finish()
}

/// `look` is [`look_of`] its block, if that is known already.
fn fingerprint(d: &Drawing, look: Option<u64>, c: &Content, width: f32, height: f32) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    let mut floats = vec![width, height];
    match (d, c) {
        (Drawing::Block(b), _) => look.unwrap_or_else(|| look_of(b)).hash(&mut h),
        (Drawing::Picture(_), Content::Picture(p)) => p.part.hash(&mut h),
        (Drawing::Plot(a), _) => {
            if let Content::Plot(p) = c {
                for ax in [&p.x, &p.y] {
                    let limits = (&ax.start, &ax.second, &ax.end);
                    format!("{:?}{limits:?}", ax.names).hash(&mut h);
                    (ax.no_ticks, ax.no_labels, ax.crosses).hash(&mut h);
                    format!("{:?}{:?}", ax.format, ax.markers).hash(&mut h);
                }
                p.traces.iter().for_each(|t| format!("{:?}", t.style).hash(&mut h));
            }
            floats.extend([a.graph.0, a.graph.1]);
            a.named.hash(&mut h);
            for t in &a.traces {
                t.points.iter().for_each(|(x, y)| floats.extend([*x as f32, *y as f32]));
                t.good.hash(&mut h);
            }
            for ax in [&a.x, &a.y] {
                floats.extend([ax.scale.lo as f32, ax.scale.hi as f32]);
                ax.scale.log.hash(&mut h);
                ax.markers.iter().for_each(|m| floats.push(m.block.width));
                ax.marks.iter().for_each(|(_, b)| floats.push(b.width));
                ax.names.iter().for_each(|n| n.unit.is_some().hash(&mut h));
                ax.typed.iter().for_each(|t| (t.mark, t.bad).hash(&mut h));
            }
        }
        _ => {}
    }
    floats.iter().for_each(|v| v.to_bits().hash(&mut h));
    h.finish()
}

/// Width and height of a plot region unless the file says otherwise.
const PLOT_SIZE: (f64, f64) = (345.6, 288.0);
/// Size of the numbers at the axes.
const MARK_SIZE: f32 = 9.0;

/// A number at an axis, in the worksheet's format for results.
fn mark_label(
    v: f64,
    s: &hypatia_model::Settings,
    own: Option<&hypatia_model::ResultFormat>,
) -> Block {
    let signed = |t: &str| match t.strip_prefix('-') {
        Some(t) => Expr::apply(Op::Neg, [Expr::real(t)]),
        None => Expr::real(t),
    };
    let general = hypatia_model::Settings {
        result_style: hypatia_model::NumberStyle::General,
        trailing_zeros: false,
        ..s.clone()
    };
    let f = format_result(v, &general, own);
    let e = match f.exponent {
        Some(n) => {
            // (the first power of ten has no exponent, as in Mathcad)
            let power = match n {
                1 => Expr::real("10"),
                n => Expr::apply(Op::Pow, [Expr::real("10"), signed(&n.to_string())]),
            };
            Expr::apply(Op::Mult, [signed(&f.mantissa), power])
        }
        None => signed(&f.mantissa),
    };
    math(&e, &Shown::default(), MARK_SIZE)
}

/// The limits of a plot that are wrong and stay on show as typed.
fn bad_limits(o: &hypatia_eval::PlotOutcome) -> Vec<PlotSlot> {
    let (x, y) = (o.x_limits, o.y_limits);
    let bad = [x.bad_start, x.bad_second, x.bad_end, y.bad_start, y.bad_second, y.bad_end];
    PlotSlot::LIMITS.into_iter().zip(bad).filter_map(|(slot, bad)| bad.then_some(slot)).collect()
}

/// How much wider an expression beside an axis is in Mathcad's font than in ours, by kind of sign
/// (fitted to 30 widths measured there, recordings, set 16).
fn wider(e: &Expr) -> f32 {
    let all = |v: &[Expr]| v.iter().map(wider).sum::<f32>();
    match e {
        Expr::Placeholder => -2.2,
        Expr::Real(t) => t.chars().map(|c| if c == '.' { 0.32 } else { -0.22 }).sum(),
        Expr::Id { .. } => -0.6,
        Expr::Parens(a) => 0.7 + wider(a),
        Expr::Apply { op, args } => match op {
            Op::Plus | Op::Minus => all(args) - 0.6,
            Op::Neg => all(args) + 0.6,
            Op::Mult | Op::InlineDiv => all(args) + 2.0,
            Op::Scale => all(args) + 0.6,
            Op::Pow => args.first().map_or(0.0, wider) + 1.5,
            Op::Div => args.iter().map(wider).fold(f32::MIN, f32::max),
            Op::Sqrt | Op::NthRoot => args.last().map_or(0.0, wider) + 4.3,
            _ => all(args),
        },
        // Upright names of functions; one letter is as a variable.
        Expr::Call { func, args } => {
            all(args) + if func.to_string().chars().count() > 1 { 3.9 } else { -1.4 }
        }
        _ => 0.0,
    }
}

/// The unit of an expression at an axis, in brackets. Its marks are those of the unit alone.
fn unit_block(e: &Expr) -> Block {
    let mut b = math(&Expr::Parens(Box::new(e.clone())), &Shown::default(), SIZE);
    b.marks.retain_mut(|m| {
        let inside = !m.path.is_empty();
        if inside {
            m.path.remove(0);
        }
        inside
    });
    b
}

fn plot_art(
    p: &Plot,
    frame: &Frame,
    edit: Option<PlotSlot>,
    bad: &[PlotSlot],
    s: &hypatia_model::Settings,
    taken: &[Ident],
) -> render::PlotArt {
    let axis_art = |x_axis: bool| {
        let a = p.axis(x_axis);
        let sc = a.scale.unwrap_or(hypatia_model::AxisScale::DEFAULT);
        // Places for units still empty are only shown at the axis the cursor is at.
        let here = edit.and_then(PlotSlot::name).is_some_and(|(x, _)| x == x_axis);
        let limits = if x_axis { 0..3 } else { 3..6 };
        let shown = |s: &&PlotSlot| edit == Some(**s) || bad.contains(s);
        render::AxisArt {
            scale: sc,
            marks: (0..sc.marks())
                .map(|i| (sc.mark(i), mark_label(sc.mark(i), s, a.format.as_ref())))
                .collect(),
            ticks: !a.no_ticks,
            labels: !a.no_labels,
            crosses: a.crosses,
            markers: (a.markers.iter().enumerate())
                .map(|(i, m)| {
                    let slot = if x_axis { PlotSlot::XMarker(i) } else { PlotSlot::YMarker(i) };
                    let block = match (&m.expr, m.value) {
                        (None, Some(v)) if edit != Some(slot) => {
                            mark_label(v, s, a.format.as_ref())
                        }
                        _ => {
                            let e = p.slot(slot).unwrap_or(Expr::Placeholder);
                            math(&labelled_part(&e, taken), &Shown::default(), MARK_SIZE)
                        }
                    };
                    render::MarkerArt {
                        value: m.value,
                        block,
                        rgb: render::rgb(&m.color),
                        weight: m.weight as f32,
                        line: m.line,
                    }
                })
                .collect(),
            names: a
                .names
                .iter()
                .map(|n| render::NameArt {
                    block: math(
                        &labelled_part(&as_shown(&n.expr, Look::Left), taken),
                        &Shown::default(),
                        SIZE,
                    ),
                    wider: wider(&n.expr),
                    unit_wider: wider(&n.unit),
                    unit: (here || n.unit != Expr::Placeholder).then(|| unit_block(&n.unit)),
                })
                .collect(),
            typed: PlotSlot::LIMITS[limits]
                .iter()
                .filter(shown)
                .filter_map(|slot| {
                    let e = labelled_part(&p.slot(*slot)?, taken);
                    Some(render::TypedLimit {
                        mark: slot.mark(sc.marks()),
                        block: math(&e, &Shown::default(), MARK_SIZE),
                        bad: bad.contains(slot),
                    })
                })
                .collect(),
        }
    };
    let (w, h) = (frame.width.unwrap_or(PLOT_SIZE.0), frame.height.unwrap_or(PLOT_SIZE.1));
    render::PlotArt {
        width: w as f32,
        height: h as f32,
        graph: (p.graph_width as f32, p.graph_height as f32),
        x: axis_art(true),
        y: axis_art(false),
        // An expression the cursor is in shows also when they are switched off.
        named: !p.no_names || edit.is_some_and(|s| s.name().is_some()),
        traces: p
            .traces
            .iter()
            .map(|t| render::TraceArt {
                rgb: render::rgb(&t.style.color),
                symbol: t.style.symbol,
                weight: t.style.weight as f32,
                line: t.style.line,
                good: t.data.as_ref().is_some_and(|d| !d.x.is_empty()),
                points: t
                    .data
                    .iter()
                    .flat_map(|d| d.x.iter().copied().zip(d.y.iter().copied()))
                    .collect(),
            })
            .collect(),
    }
}

/// A page (from 0) of so many, with its header and footer.
pub fn page_image(sheet: &Sheet, page: usize, pages: usize, scale: f32) -> Option<Pixmap> {
    let paper = sheet.body();
    let px = |v: f32| (v * scale).round() as i32;
    let (width, height) = (px(paper.width), px(paper.height));
    let mut out = render::page(u32::try_from(width).ok()?, u32::try_from(height).ok()?)?;
    let area = paper.grid_area(paper.height);
    render::grid(&mut out, area, paper.grid, scale);
    let mut put = |p: &Part, up: f32, [top, bottom]: [i32; 2]| {
        let (x, y) = ((p.x * scale).round(), ((p.y - up) * scale).round());
        let view = [-x, top as f32 - y, width as f32 - x, bottom as f32 - y];
        let Some((pix, (dx, dy))) = p.raster_in(scale, view) else { return };
        render::stamp_in(
            &mut out,
            &pix,
            ((x + dx) as i32, (y + dy) as i32),
            [0, top, width, bottom],
        );
    };
    for p in &sheet.parts {
        match p.zone {
            Zone::Sheet => {
                let (first, last) = paper.pages_spanned(p.origin.1, p.y + p.height);
                if (first..=last).contains(&page) {
                    // Cut at a page break, and going on at the top of the next page.
                    let top = if page == first { 0 } else { px(area[1]) };
                    let bottom = if page == last { height } else { px(area[3]) };
                    put(p, page as f32 * paper.strip(), [top, bottom]);
                }
            }
            zone => {
                let own = p.on_page(sheet, page, pages);
                put(own.as_ref().unwrap_or(p), 0.0, paper.band(zone).map(px));
            }
        }
    }
    Some(out)
}

/// The whole sheet as one picture: its pages below each other, as on the screen.
pub fn image(sheet: &Sheet, scale: f32) -> Option<Pixmap> {
    let paper = sheet.body();
    let pages = sheet.page_count();
    // As many as a picture can hold.
    let fit = ((16384.0 / scale + PAGE_GAP) / (paper.height + PAGE_GAP)).floor() as usize;
    let shown = pages.min(fit.max(1));
    let (w, h) = ((paper.width * scale).round(), (paper.drawn(shown) * scale).round());
    let mut all = render::grey(w as u32, h as u32)?;
    for i in 0..shown {
        let page = page_image(sheet, i, pages, scale)?;
        let top = (i as f32 * (paper.height + PAGE_GAP) * scale).round();
        render::stamp(&mut all, &page, 0, top as i32);
    }
    Some(all)
}

/// The grid of a new worksheet.
#[cfg(test)]
pub const GRID: f32 = 18.897_638;

/// The names of a result say themselves what they are, as in Mathcad: `(@LABEL VARIABLE x)`.
fn told(e: &Expr) -> Expr {
    let all = |v: &[Expr]| v.iter().map(told).collect::<Vec<_>>();
    match e {
        Expr::Id { name, label: None | Some(Label::Variable), .. } => {
            Expr::Id { name: name.clone(), label: Some(Label::Variable), contextual: false }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(told(a))),
        Expr::Apply { op, args } => Expr::apply(*op, all(args)),
        Expr::Call { func, args } => Expr::Call { func: func.clone(), args: all(args) },
        Expr::Sequence(items) => Expr::Sequence(all(items)),
        Expr::Matrix { rows, cols, items } => {
            Expr::Matrix { rows: *rows, cols: *cols, items: all(items) }
        }
        e => e.clone(),
    }
}

/// What is shown behind each `→` of a formula, from the last to the first.
fn arrows_of(e: &Expr) -> Vec<Option<Expr>> {
    match e {
        Expr::Define { rhs: e, .. } | Expr::Eval { expr: e, .. } => arrows_of(e),
        Expr::SymEval { expr, result, .. } => {
            let own = result.as_deref().map(|r| match r {
                Expr::Real(s) if s == NO_RESULT => Expr::Raw(RawXml(s.clone())),
                e => told(e),
            });
            std::iter::once(own).chain(arrows_of(expr)).collect()
        }
        _ => vec![],
    }
}

/// What a value shows after `=`.
fn shown_of(
    v: &Value,
    s: &hypatia_model::Settings,
    f: Option<&hypatia_model::ResultFormat>,
) -> Shown {
    match v {
        Value::Real(v) => {
            let f = format_result(*v, s, f);
            Shown { mantissa: Some(f.mantissa), exponent: f.exponent, ..Shown::default() }
        }
        Value::Complex(Cx { re, im }) => {
            let f = format_complex(*re, *im, s, f);
            Shown {
                mantissa: Some(f.mantissa),
                exponent: f.exponent,
                tail: f.tail.map(|t| (t.minus, t.mantissa, t.exponent)),
                ..Shown::default()
            }
        }
        Value::Matrix(m) => Shown {
            matrix: Some((
                m.rows,
                m.cols,
                m.data.iter().map(|x| shown_of(&Value::Real(*x), s, f)).collect(),
            )),
            ..Shown::default()
        },
        Value::Nested(m) => Shown {
            matrix: Some((m.rows, m.cols, m.items.iter().map(|x| shown_inside(x, s, f)).collect())),
            ..Shown::default()
        },
        _ => Shown::default(),
    }
}

/// Whether a formula ends with an `=`.
fn has_equal(e: &Expr) -> bool {
    match e {
        Expr::Define { rhs, .. } => has_equal(rhs),
        e => matches!(e, Expr::Eval { .. }),
    }
}

/// An entry of a matrix: one that is a matrix itself shows only its size, as in Mathcad.
fn shown_inside(
    v: &Value,
    s: &hypatia_model::Settings,
    f: Option<&hypatia_model::ResultFormat>,
) -> Shown {
    let size =
        |rows, cols| Shown { mantissa: Some(format!("[{rows} × {cols}]")), ..Shown::default() };
    match v {
        Value::Matrix(m) => size(m.rows, m.cols),
        Value::Nested(m) => size(m.rows, m.cols),
        v => shown_of(v, s, f),
    }
}

/// A result as it is stored in the file: a number, or `a + bi`.
fn stored(v: &Value) -> Option<Expr> {
    let lit = |x: f64| {
        let t = hypatia_eval::literal(x.abs());
        if x < 0.0 { Expr::apply(Op::Neg, [Expr::Real(t)]) } else { Expr::Real(t) }
    };
    match v {
        Value::Real(x) => Some(lit(*x)),
        Value::Complex(Cx { re, im }) => {
            let imaginary = Expr::Real(format!("{}i", hypatia_eval::literal(im.abs())));
            let imaginary = if *im < 0.0 { Expr::apply(Op::Neg, [imaginary]) } else { imaginary };
            Some(if *re == 0.0 { imaginary } else { Expr::apply(Op::Plus, [lit(*re), imaginary]) })
        }
        Value::Matrix(m) => {
            // Inside a matrix a negative number is one number, not a negation.
            let items = m.data.iter().map(|x| Expr::Real(hypatia_eval::literal(*x))).collect();
            Some(Expr::Matrix { rows: m.rows, cols: m.cols, items })
        }
        Value::Nested(m) => {
            let items = m.items.iter().map(stored).collect::<Option<_>>()?;
            Some(Expr::Matrix { rows: m.rows, cols: m.cols, items })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hypatia_edit::{Command, Editor, stops};

    fn typed(s: &str) -> Expr {
        let mut ed = Editor::new(Expr::Placeholder);
        for c in s.chars() {
            let cmd = match c {
                '_' => Command::Subscript,
                '>' => Command::Right,
                c => Command::Char(c),
            };
            ed.run(&cmd);
        }
        ed.expr().clone()
    }

    #[test]
    fn clicking_on_the_caret_gives_the_same_cursor() {
        for s in ["x_unten:qnorm(0.025,m,s)=", "1/(2+x)^3+a", "f(1,2)", "a+(1+", "\"ab\""] {
            let mut sheet = Sheet::empty();
            let r = sheet.add_math(GRID, 2.0 * GRID);
            sheet.set_expr(r, typed(s));
            let expr = sheet.expr(r).unwrap().clone();
            let part = sheet.part_of(r).unwrap();
            for c in stops(&expr) {
                if !matches!(c.at, At::Base(_) | At::Sub(_) | At::Hole) {
                    continue;
                }
                let Some(
                    Caret::Line { x, top, bottom }
                    | Caret::Box { x, top, width: _, height: bottom },
                ) = part.caret(Field::Own, &expr, &c)
                else {
                    panic!("{s}: no caret for {c:?}");
                };
                let y = if matches!(c.at, At::Hole) {
                    top + bottom / 2.0
                } else {
                    (top + bottom) / 2.0
                };
                let x = if matches!(c.at, At::Hole) { x + 2.0 } else { x };
                let back = part.cursor_at(Field::Own, &expr, x, y).unwrap();
                let again = part.caret(Field::Own, &expr, &back);
                // Different cursors may share a place (end of one name, start of a subscript).
                let same_place = match (part.caret(Field::Own, &expr, &c), again) {
                    (Some(Caret::Line { x: a, .. }), Some(Caret::Line { x: b, .. })) => {
                        (a - b).abs() < 0.5
                    }
                    _ => back == c,
                };
                assert!(back == c || same_place, "{s}: {c:?} came back as {back:?}");
            }
        }
    }

    #[test]
    fn every_stop_in_a_result_shows_a_caret_and_can_be_clicked() {
        let matrix = |items: Vec<Expr>| Expr::Matrix { rows: 1, cols: items.len(), items };
        let inside = matrix(vec![matrix(vec![Expr::real("1"), Expr::real("2")]), Expr::real("3")]);
        let mut all =
            ["2*3=", "1-3=", "1/7=", "2*10^9=", "1+2i=", "2/0=", "\"ab\">=", "a:2*3=", "0..14="]
                .map(typed)
                .to_vec();
        all.push(Expr::eval(inside));
        for e in all {
            let mut sheet = Sheet::empty();
            let r = sheet.add_math(GRID, 2.0 * GRID);
            sheet.set_expr(r, e.clone());
            let width = sheet.part_of(r).unwrap().width;
            sheet.set_math_edit(Some(sheet.worksheet.regions[r].id));
            let (view, part) = (sheet.view(r, Field::Own).unwrap(), sheet.part_of(r).unwrap());
            // The room for the unit is always there; the numbers beside long results are not.
            assert!((part.width - width).abs() < 0.1 || e.to_string() == "0..14 =", "{e}");
            let at = if matches!(e, Expr::Define { .. }) { vec![1] } else { vec![] };
            assert!(part.result_box(Field::Own, &at).is_some_and(|b| b.2 > 5.0), "{e}");
            let mut last = f32::MIN;
            for c in stops(&view) {
                let Some(caret) = part.caret(Field::Own, &view, &c) else {
                    panic!("{e}: no caret for {c:?}");
                };
                let (x, y) = match caret {
                    Caret::Line { x, top, bottom } => (x, (top + bottom) / 2.0),
                    Caret::Box { x, top, width, height } => (x + width / 2.0, top + height / 2.0),
                };
                // In the result of a single number from left to right.
                let number = !matches!(e, Expr::Eval { ref expr, .. } if matches!(**expr,
                    Expr::Matrix { .. } | Expr::Apply { op: Op::Range | Op::Div, .. }));
                if number && !view_has_power(&e) {
                    assert!(x > last - 1.0, "{e}: {c:?} at {x}, before {last}");
                    last = x;
                }
                if matches!(c.at, At::Base(_) | At::Hole) {
                    let back = part.cursor_at(Field::Own, &view, x, y).unwrap();
                    let same = part.caret(Field::Own, &view, &back);
                    let near = matches!((same, caret), (Some(Caret::Line { x: a, .. }), Caret::Line { x: b, .. })
                        if (a - b).abs() < 0.5);
                    assert!(back == c || near, "{e}: {c:?} came back as {back:?}");
                }
            }
        }
    }

    fn view_has_power(e: &Expr) -> bool {
        e.to_string().contains('^')
    }

    #[test]
    fn every_stop_shows_a_caret_at_its_place() {
        let of = |op, args: Vec<Expr>| Expr::apply(op, args);
        let (x, two) = (Expr::id("x"), Expr::real("2"));
        let one = |op| of(op, vec![x.clone()]);
        let both = |op| of(op, vec![x.clone(), two.clone()]);
        let mut all: Vec<Expr> = [
            "2x", "x*2", "12/34", "x^2", "x!", "x%", "-x", "f(1,2)", "|x|", "(x)", "x:2", "1,2..5",
            "v[7", "v[1,2", "\\9", "x<2",
        ]
        .map(typed)
        .into();
        all.extend([Op::Transpose, Op::FunctionDerivative, Op::Not, Op::Conjugate].map(one));
        all.extend([Op::NthRoot, Op::Column, Op::Row, Op::And, Op::Range].map(both));
        for e in [
            Command::Template(Op::Integral),
            Command::Template(Op::Limit(hypatia_model::Side::Both)),
            Command::Matrix,
        ] {
            let mut ed = Editor::new(Expr::Placeholder);
            ed.run(&e);
            all.push(ed.expr().clone());
        }
        for e in all {
            let mut sheet = Sheet::empty();
            let r = sheet.add_math(GRID, 2.0 * GRID);
            sheet.set_expr(r, e.clone());
            sheet.set_math_edit(Some(sheet.worksheet.regions[r].id));
            let part = sheet.part_of(r).unwrap();
            for c in stops(&e) {
                let caret = part.caret(Field::Own, &e, &c);
                let (left, top, right, bottom) = match caret {
                    Some(Caret::Line { x, top, bottom }) => (x, top, x, bottom),
                    Some(Caret::Box { x, top, width, height }) => (x, top, x + width, top + height),
                    None => panic!("{e:?}: no caret for {c:?}"),
                };
                assert!(right >= left && bottom - top >= 3.0, "{e:?}: {c:?} {caret:?}");
                assert!(
                    left > part.x - 3.0
                        && right < part.x + part.width + 3.0
                        && top > part.y - 3.0
                        && bottom < part.y + part.height + 3.0,
                    "{e:?}: {c:?} {caret:?}"
                );
            }
        }
    }

    #[test]
    fn moving_selecting_removing() {
        let mut sheet = Sheet::empty();
        let a = sheet.add_math(GRID, 2.0 * GRID);
        let b = sheet.add_math(GRID, 6.0 * GRID);
        sheet.set_expr(a, typed("1"));
        sheet.set_expr(b, typed("2"));
        let before = sheet.regions();
        sheet.move_regions(&[a], 2.4 * GRID, -0.6 * GRID);
        let f = &sheet.worksheet.regions[a].frame;
        assert!((f.left as f32 - 3.0 * GRID).abs() < 1e-3 && (f.top as f32 - GRID).abs() < 1e-3);
        let pa = sheet.part_of(a).unwrap();
        let picked = sheet.regions_in((pa.x - 1.0, pa.y - 1.0), (pa.x + 1.0, pa.y + 1.0));
        assert_eq!(picked, vec![a]);
        let paper = sheet.paper();
        let all = sheet.regions_in((0.0, 0.0), (paper.width, paper.height));
        sheet.remove_all(&all);
        assert!(sheet.parts.is_empty());
        sheet.restore(before);
        assert_eq!(sheet.parts.len(), 2);
    }

    /// Rows as Mathcad 11 left them (scenes blank-*).
    #[test]
    fn blank_lines_look_at_baselines_only() {
        let at = |rows: &[f32]| {
            let mut sheet = Sheet::empty();
            for row in rows {
                let r = sheet.add_math(0.0, row * GRID);
                sheet.set_expr(r, typed("1/2"));
            }
            sheet
        };
        let rows = |s: &Sheet| -> Vec<f32> {
            s.places().iter().map(|t| (*t as f32 / GRID).round()).collect()
        };
        let mut s = at(&[6.0, 7.0, 8.0]);
        s.insert_line(6.0 * GRID);
        assert_eq!(rows(&s), [6.0, 8.0, 9.0]);
        // Delete: up to the crosshair's line, or the one below if something is on it.
        let mut s = at(&[10.0]);
        while rows(&s)[0] > 6.0 {
            assert!(s.remove_line(6.0 * GRID, false));
        }
        assert!(s.remove_line(6.0 * GRID, false), "the empty line below goes");
        assert_eq!(rows(&s), [6.0]);
        let mut s = at(&[6.0, 10.0]);
        while s.remove_line(6.0 * GRID, false) {}
        assert_eq!(rows(&s), [6.0, 7.0]);
        // Backspace, with the crosshair going up line by line.
        let mut s = at(&[5.0, 12.0]);
        for y in (4..=9).rev() {
            assert!(s.remove_line(y as f32 * GRID, true));
        }
        assert_eq!(rows(&s), [3.0, 6.0]);
        let mut s = at(&[4.0, 5.0]);
        assert!(!s.remove_line(5.0 * GRID, true));
    }

    #[test]
    fn new_regions_and_removal() {
        let mut sheet = Sheet::empty();
        let a = sheet.add_math(0.0, GRID);
        let b = sheet.add_math(0.0, 3.0 * GRID);
        sheet.set_expr(b, typed("1+1="));
        assert_eq!(sheet.parts.len(), 2);
        assert!(sheet.parts.iter().all(|p| p.error.is_none()));
        sheet.remove(a);
        assert_eq!(sheet.parts.len(), 1);
        assert_eq!(sheet.expr(0).unwrap().to_string(), "1 + 1 =");
        let p = sheet.paper();
        assert_eq!(p.snap(p.left + 1.2 * GRID, p.top + 2.6 * GRID), (GRID, 3.0 * GRID));
    }

    #[test]
    fn pages_have_gaps_and_the_strip_runs_on() {
        let p: Paper = hypatia_model::Page::default().into();
        let strip = p.strip();
        assert!((strip - (p.height - p.top - p.bottom())).abs() < 1e-3);
        let (top, step) = (p.top, p.height + PAGE_GAP);
        // The last grid line still belongs to page 1, one row further is on page 2.
        assert_eq!(p.show(top + strip), top + strip);
        assert_eq!(p.show(top + strip + 19.2), step + top + 19.2 + (strip - strip));
        assert_eq!(p.pages(p.height), 1);
        assert_eq!(p.pages(p.height + 1.0), 2);
        assert_eq!(p.drawn(2), 2.0 * p.height + PAGE_GAP);
        // Clicks go back; footer, gap and header give the nearest grid line.
        assert!((p.unshow(step + top + 19.2) - (top + strip + 19.2)).abs() < 1e-3);
        assert_eq!(p.unshow(p.height - 10.0), top + strip);
        assert_eq!(p.unshow(p.height + 5.0), top + strip);
        assert_eq!(p.unshow(step + 3.0), top + strip);
    }

    #[test]
    fn constants_are_green_until_the_sheet_defines_them() {
        let mut sheet = Sheet::empty();
        for (i, t) in ["e+1=", "f(e):e+2", "e:5", "e+1="].iter().enumerate() {
            let r = sheet.add_math(GRID, (2 + 2 * i) as f32 * GRID);
            sheet.set_expr(r, typed(t));
        }
        let green = |i: usize| {
            let part = sheet.parts.iter().find(|p| p.region == i).unwrap();
            let Drawing::Block(b) = &part.drawing else { panic!("no formula") };
            let ink = hypatia_layout::Ink::Constant;
            b.items
                .iter()
                .any(|x| matches!(x, hypatia_layout::Item::Glyph { ink: i, .. } if *i == ink))
        };
        assert_eq!([0, 1, 2, 3].map(green), [true, false, false, false]);
    }

    #[test]
    fn a_symbolic_result_is_not_stored_as_a_value() {
        let xml = |e: Expr| {
            let mut sheet = Sheet::empty();
            let r = sheet.add_math(GRID, 2.0 * GRID);
            sheet.set_expr(r, e);
            let again = Sheet::from_bytes(sheet.to_bytes().unwrap()).unwrap();
            let Content::Math(m) = &again.worksheet.regions[0].content else { panic!("no math") };
            m.result.value.clone()
        };
        let sym = Expr::SymEval { expr: Box::new(Expr::real("5")), command: None, result: None };
        assert_eq!(xml(sym), None);
        let row = Expr::Matrix { rows: 1, cols: 2, items: vec![Expr::real("5"), Expr::real("2")] };
        let sym = Expr::SymEval { expr: Box::new(row.clone()), command: None, result: None };
        assert_eq!(xml(sym), Some(row));
        assert_eq!(xml(typed("5=")), Some(Expr::real("5")));
    }

    #[test]
    fn numbers_at_an_axis_are_in_the_result_format_and_may_stick_out() {
        let s = hypatia_model::Settings::default();
        assert!(mark_label(5000.0, &s, None).items.len() > mark_label(500.0, &s, None).items.len());
        let axis = |lo, hi| hypatia_model::Axis {
            scale: Some(hypatia_model::AxisScale::auto(lo, hi)),
            ..Default::default()
        };
        let p = |y| Plot { x: axis(5.0, 60.0), y, ..Plot::empty() };
        let out = |y| {
            render::plot(&plot_art(&p(y), &Frame::default(), None, &[], &s, &[]), 1.0).unwrap().1
        };
        assert_eq!(out(axis(0.0, 8.0)), 0.0);
        assert!(out(axis(5000.0, 60000.0)) > 5.0);
        // Below zero the axes stand at the upper and right edge, the numbers inside.
        let mut left = p(axis(5000.0, 60000.0));
        left.x = axis(-20.0, -3.0);
        let art = plot_art(&left, &Frame::default(), None, &[], &s, &[]);
        assert_eq!(render::plot(&art, 1.0).unwrap().1, 0.0);
    }

    #[test]
    fn a_plot_is_calculated_drawn_and_saved_with_its_results() {
        let mut sheet = Sheet::empty();
        let x = sheet.add_math(GRID, 2.0 * GRID);
        sheet.set_expr(x, typed("x:-3"));
        let range = Expr::apply(Op::Range, [Expr::real("-3"), Expr::real("3")]);
        sheet.set_expr(x, Expr::define(Expr::id("x"), range));
        let y = Expr::apply(Op::Pow, [Expr::id("x"), Expr::real("2")]);
        let plot = Plot::of(Expr::id("x"), y);
        let id = sheet.free_id();
        sheet.worksheet.regions.push(Region {
            id,
            frame: Frame { left: 4.0 * GRID as f64, top: 6.0 * GRID as f64, ..Frame::default() },
            content: Content::Plot(Box::new(plot)),
        });
        sheet.rebuild();
        let part = sheet.parts.iter().find(|p| p.region == 1).expect("the plot is laid out");
        assert_eq!((part.width, part.height), (345.6, 288.0));
        assert!(part.raster(1.3).is_some());
        let again = Document::from_bytes(sheet.to_bytes().unwrap()).unwrap().worksheet;
        let Content::Plot(p) = &again.regions[1].content else { panic!("not a plot") };
        assert_eq!(p.traces.len(), 1);
        let bytes = sheet.to_bytes().unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut result = String::new();
        std::io::Read::read_to_string(&mut z.by_name("mathcad/result.xml").unwrap(), &mut result)
            .unwrap();
        assert!(result.contains("[9,4,1,0,1,4,9]"), "{result}");
        let mut book = String::new();
        std::io::Read::read_to_string(&mut z.by_name("mathcad/worksheet.xml").unwrap(), &mut book)
            .unwrap();
        assert!(
            book.contains(r#"start="0" end="9""#) && book.contains("<gridFrequency>11"),
            "{book}"
        );
    }

    /// Calculates files as opening them does, for comparing with what Mathcad stored
    /// (HYPATIA_FILES="a.mcdx b.mcdx": writes a-h.mcdx and a-h.png beside each; HYPATIA_SCALE=1.3 for Mathcad's zoom).
    #[test]
    #[ignore = "writes files for the lab"]
    fn recalculate_files() {
        let scale = std::env::var("HYPATIA_SCALE").map_or(1.0, |s| s.parse().unwrap());
        for f in std::env::var("HYPATIA_FILES").expect("HYPATIA_FILES").split_whitespace() {
            let sheet = Sheet::open(Path::new(f)).unwrap();
            let to = f.trim_end_matches(".mcdx");
            std::fs::write(format!("{to}-h.mcdx"), sheet.to_bytes().unwrap()).unwrap();
            image(&sheet, scale).unwrap().save_png(format!("{to}-h.png")).unwrap();
        }
    }

    /// Measured in pictures of Mathcad (recordings, set 16), from the axis or the middle of the
    /// region; the font is another one, so not to the last unit.
    #[test]
    fn numbers_and_expressions_of_a_plot_stand_as_in_mathcad() {
        let art = |y: &str| {
            let p = Plot::of(typed("x"), typed(y));
            let frame = Frame { width: Some(345.6), height: Some(288.0), ..Frame::default() };
            plot_art(&p, &frame, None, &[], &hypatia_model::Settings::default(), &[])
        };
        let near = |a: f32, b: f32, what: &str| assert!((a - b).abs() < 1.5, "{what}: {a} {b}");
        let a = art("x");
        // The lower ends of the numbers under the axis, the right ends of those beside the other.
        let axis = 19.2 + 115.2;
        let b = a.x.label(0).unwrap();
        let (left, base) = render::mark_pos(&a, true, 0, b.width, b.ascent);
        near(base - axis, 10.4, "numbers below");
        near(left + b.width / 2.0 - axis, -96.0, "centred at the mark");
        let b = a.y.label(0).unwrap();
        let (left, base) = render::mark_pos(&a, false, 0, b.width, b.ascent);
        near(axis - left - b.width, 4.5, "numbers beside");
        near(base - 3.1 - axis, 96.0, "at the height of the mark");
        // The line under the vertical expression, from the middle of the region.
        for (y, rule) in [("x", 12.3), ("x^2", 13.4), ("x/2", 23.0), ("\\x/2", 24.6)] {
            near(art(y).name_places(false)[0].rule.1 - 144.0, rule, y);
        }
    }
}
