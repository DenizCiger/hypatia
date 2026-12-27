//! An x-y plot on its own picture: axes, marks, curves and the expressions beside the axes.
use crate::draw;
use hypatia_layout::Block;
use hypatia_model::{AxisScale, LineStyle, Symbol};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Mask, Paint, PathBuilder, Pixmap, PixmapMut, Rect, Stroke,
    StrokeDash, Transform,
};

/// Margin between the graph's square and the part the data lives in, in worksheet units.
const INSET: f32 = 19.2;
/// Space around the graph inside the region.
const MARGIN: f32 = 19.2;
const AXIS: (u8, u8, u8) = (0x60, 0x60, 0x60);
const WRONG: (u8, u8, u8) = (0xe0, 0x20, 0x20);
/// How far a curve is drawn beyond the scale, in worksheet units (measured in Mathcad).
const BEYOND: f64 = 2.5;
/// From a marker's line to its value.
const MARKER_GAP: f32 = 9.0;

/// Size of a grid cell: the room beside and under the graph grows in these.
const CELL: f32 = 19.2;
/// From the top of an expression's row to the baseline of a formula of normal height, from there to
/// the line under it, and from that to the next row or to the line of the next trace sharing it.
const BASELINE: f32 = 19.8;
const RULE: f32 = 8.7;
const AFTER: f32 = 4.0;
const NEXT_RULE: f32 = 5.4;
/// How high above the baseline a formula of normal height is, as it is laid out here.
const NORMAL: f32 = 11.74;
/// Below a line of text nothing counts; what reaches lower (fractions) keeps the whole distance to
/// the line under it, and its row is so much higher.
const LOW: f32 = 6.0;
const TALL: f32 = 5.0;
/// The line starts so far left of the expression; the unit stands so far right of it.
const RULE_LEFT: f32 = 6.4;
const UNIT_GAP: f32 = 7.5;
/// Width of a line under an empty expression, and the least room for a unit within it.
const RULE_WIDTH: f32 = 32.6;
const UNIT_WIDTH: f32 = 14.8;
/// The frame around the expressions of an axis stands out so far on both sides together.
const FRAME: f32 = 15.6;
/// The least room beside that frame (recorded: between 7.7 and 9.0).
const BESIDE: f32 = 8.4;
/// Width of the brackets around a unit, which does not count.
const BRACKETS: f32 = 11.6;
/// The line under an expression that is not calculated.
const IDLE: (u8, u8, u8) = (0x80, 0x80, 0x80);

/// An expression at an axis.
pub struct NameArt {
    pub block: Block,
    /// How much wider it is in Mathcad's font; the room beside the graph follows that.
    pub wider: f32,
    /// Its unit in brackets, if shown.
    pub unit: Option<Block>,
    pub unit_wider: f32,
}

impl NameArt {
    /// Length of the line under it.
    fn rule(&self) -> f32 {
        let unit = self.unit.as_ref().map_or(0.0, |u| u.width - BRACKETS + self.unit_wider);
        RULE_WIDTH + self.block.width + self.wider + unit.max(UNIT_WIDTH)
    }

    fn above(&self) -> f32 {
        let unit = self.unit.as_ref().map_or(0.0, |u| u.ascent);
        let tall = if self.low() > 0.0 { TALL } else { 0.0 };
        BASELINE + (self.block.ascent.max(unit) - NORMAL).max(0.0) + tall
    }

    /// From the baseline to the first line under it.
    fn drop(&self) -> f32 {
        RULE + self.low()
    }

    /// How far a fraction or the like reaches below the baseline.
    fn low(&self) -> f32 {
        let low = self.block.descent.max(self.unit.as_ref().map_or(0.0, |u| u.descent));
        if low > LOW { low } else { 0.0 }
    }
}

/// Where an expression stands, from the region's upper left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NamePlace {
    /// Left end of the baseline of the expression, and of its unit.
    pub x: f32,
    pub y: f32,
    pub unit_x: f32,
    /// The first line under it: left end, height, length. More follow for traces sharing it.
    pub rule: (f32, f32, f32),
    pub height: f32,
}

/// One axis, as far as drawing goes.
pub struct AxisArt {
    pub scale: AxisScale,
    /// Marks and their labels.
    pub marks: Vec<(f64, Block)>,
    /// Whether the marks and their labels are shown.
    pub ticks: bool,
    pub labels: bool,
    /// The mark of the other axis it crosses that one at; at zero if there is none.
    pub crosses: Option<usize>,
    pub markers: Vec<MarkerArt>,
    /// What stands beside the axis.
    pub names: Vec<NameArt>,
    /// Limits shown as typed.
    pub typed: Vec<TypedLimit>,
}

/// A limit that is being edited or is wrong: it stands in place of the number of its mark.
pub struct TypedLimit {
    pub mark: usize,
    pub block: Block,
    /// Wrong limits get a red frame.
    pub bad: bool,
}

/// A line across the graph with its value in a frame.
pub struct MarkerArt {
    /// `None`, or outside the scale: it stands at the edge of the graph and is marked as wrong.
    pub value: Option<f64>,
    pub block: Block,
    pub rgb: (u8, u8, u8),
    pub weight: f32,
    pub line: LineStyle,
}

impl AxisArt {
    /// Where a marker is, from the lower end of the graph (0) to its upper end (`len`), and whether
    /// it is inside.
    fn marker(&self, i: usize, len: f32) -> Option<(f32, bool)> {
        let v = self.markers.get(i)?.value.unwrap_or(self.scale.hi);
        let at = INSET + self.scale.place(v) as f32 * (len - 2.0 * INSET);
        let good = self.scale.lo <= v && v <= self.scale.hi;
        // (NaN is a value below zero on a logarithmic axis)
        Some(if at.is_nan() { (0.0, false) } else { (at.clamp(0.0, len), good) })
    }

    /// What stands at mark `i`: its number, or the limit typed there.
    pub fn label(&self, i: usize) -> Option<&Block> {
        let typed = self.typed.iter().find(|t| t.mark == i).map(|t| &t.block);
        typed.or_else(|| self.marks.get(i).map(|m| &m.1))
    }
}

pub struct TraceArt {
    pub rgb: (u8, u8, u8),
    pub symbol: Symbol,
    pub weight: f32,
    pub line: LineStyle,
    /// Whether it could be calculated: only then the lines under its expressions have its colour.
    pub good: bool,
    /// NaN breaks the curve off.
    pub points: Vec<(f64, f64)>,
}

pub struct PlotArt {
    pub width: f32,
    pub height: f32,
    /// Side lengths of the square of the axes.
    pub graph: (f32, f32),
    pub x: AxisArt,
    pub y: AxisArt,
    pub traces: Vec<TraceArt>,
    /// Whether the expressions beside the axes are shown.
    pub named: bool,
}

impl PlotArt {
    /// Where the value of a marker stands (left end and baseline, from the region's upper left
    /// corner), and whether the marker is inside the scale: beside the upper end of a vertical line,
    /// above the left end of a horizontal one.
    pub fn marker_pos(&self, x_axis: bool, i: usize) -> Option<((f32, f32), bool)> {
        let (gw, gh) = self.graph;
        let b = &self.axis(x_axis).markers.get(i)?.block;
        Some(if x_axis {
            let (at, good) = self.x.marker(i, gw)?;
            ((MARGIN + at + MARKER_GAP, MARGIN + b.ascent - 1.0), good)
        } else {
            let (at, good) = self.y.marker(i, gh)?;
            ((MARGIN - 1.0, MARGIN + gh - at - MARKER_GAP + 2.5 - b.descent), good)
        })
    }

    fn axis(&self, x_axis: bool) -> &AxisArt {
        if x_axis { &self.x } else { &self.y }
    }

    /// The traces that use expression `i` of an axis: the last one is shared by all the rest.
    fn traces_of(&self, x_axis: bool, i: usize) -> std::ops::Range<usize> {
        let last = i + 1 >= self.axis(x_axis).names.len();
        i..if last { self.traces.len().max(i + 1) } else { i + 1 }
    }

    /// Width and height of all expressions of an axis together.
    pub fn names_size(&self, x_axis: bool) -> (f32, f32) {
        let names = &self.axis(x_axis).names;
        let row = |(i, n): (usize, &NameArt)| {
            let more = self.traces_of(x_axis, i).len().saturating_sub(1);
            n.above() + n.drop() + AFTER + NEXT_RULE * more as f32
        };
        let width = names.iter().map(NameArt::rule).fold(0.0, f32::max) + FRAME;
        (width, names.iter().enumerate().map(row).sum())
    }

    /// The sizes that fit the expressions: of the region and of the graph, which only grows. As
    /// Mathcad does it, the room beside the graph and under it is a whole number of cells, and so
    /// is the region if the graph has to give way.
    pub fn fitted(&self) -> ((f32, f32), (f32, f32)) {
        let cells = |v: f32| (v / CELL - 1e-3).ceil() * CELL;
        let ((right, tall), (wide, under)) = (self.names_size(false), self.names_size(true));
        let (right, under) = (cells(right + BESIDE), cells(under));
        let (mut w, mut h) = self.graph;
        if tall + MARGIN > MARGIN + h + under {
            h = cells(tall + MARGIN) - MARGIN - under;
        }
        if wide > w {
            w = cells(wide + MARGIN);
        }
        ((MARGIN + w + right, MARGIN + h + under), (w, h))
    }

    /// The frame around all expressions of an axis (left, top, width, height): in the middle of the
    /// room right of the graph or under it, the vertical one in the middle of the region's height.
    pub fn names_frame(&self, x_axis: bool) -> (f32, f32, f32, f32) {
        let (wide, tall) = self.names_size(x_axis);
        let (right, bottom) = (MARGIN + self.graph.0, MARGIN + self.graph.1);
        let (cx, cy) = if x_axis {
            (MARGIN + self.graph.0 / 2.0, (bottom + self.height) / 2.0)
        } else {
            ((right + self.width) / 2.0, self.height / 2.0)
        };
        (cx - wide / 2.0, cy - tall / 2.0, wide, tall)
    }

    /// Where the expressions of an axis stand: one under the other in that frame.
    pub fn name_places(&self, x_axis: bool) -> Vec<NamePlace> {
        let (frame_left, mut top, ..) = self.names_frame(x_axis);
        let left = frame_left + FRAME / 2.0;
        let place = |(i, n): (usize, &NameArt)| {
            let more = self.traces_of(x_axis, i).len().saturating_sub(1);
            let (x, y) = (left + RULE_LEFT, top + n.above());
            let height = n.above() + n.drop() + AFTER + NEXT_RULE * more as f32;
            top += height;
            let rule = (left, y + n.drop(), n.rule());
            NamePlace { x, y, unit_x: x + n.block.width + UNIT_GAP, rule, height }
        };
        self.axis(x_axis).names.iter().enumerate().map(place).collect()
    }
}

fn paint(rgb: (u8, u8, u8)) -> Paint<'static> {
    let mut p = Paint { anti_alias: true, ..Paint::default() };
    p.set_color_rgba8(rgb.0, rgb.1, rgb.2, 255);
    p
}

/// `#AARRGGBB` as Mathcad writes colours.
pub fn rgb(color: &str) -> (u8, u8, u8) {
    let h = color.trim_start_matches('#');
    let v = u32::from_str_radix(h, 16).unwrap_or(0xFF00_008B);
    ((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Where on this axis the other one crosses it, from 0 (lower end of the graph) to `len`: at zero,
/// or at the end of the graph nearer to zero if zero is out of range, as in Mathcad.
///
/// `mark` is the one the other axis was put at instead, if any.
fn crossing(a: &AxisArt, mark: Option<usize>, len: f32) -> f32 {
    let at = |v: f64| INSET + a.scale.place(v) as f32 * (len - 2.0 * INSET);
    if let Some(i) = mark {
        at(a.scale.mark(i.min(a.scale.marks() - 1)))
    } else if a.scale.lo > 0.0 {
        0.0
    } else if a.scale.hi < 0.0 {
        len
    } else {
        at(0.0)
    }
}

/// Where the label of mark `i` of an axis stands (left end and baseline, from the region's upper
/// left corner), for a block `width` wide and `ascent` high in place of the usual one.
pub fn mark_pos(a: &PlotArt, x_axis: bool, i: usize, width: f32, ascent: f32) -> (f32, f32) {
    let (gw, gh) = a.graph;
    let (dw, dh) = (gw - 2.0 * INSET, gh - 2.0 * INSET);
    let tx = |v: f64| MARGIN + INSET + a.x.scale.place(v) as f32 * dw;
    let ty = |v: f64| MARGIN + gh - INSET - a.y.scale.place(v) as f32 * dh;
    let ox = MARGIN + crossing(&a.x, a.y.crosses, gw);
    let oy = MARGIN + gh - crossing(&a.y, a.x.crosses, gh);
    let tick = 3.0;
    if x_axis {
        let v = a.x.marks.get(i).map_or(0.0, |m| m.0);
        (tx(v) - width / 2.0, oy + tick + ascent)
    } else {
        let v = a.y.marks.get(i).map_or(0.0, |m| m.0);
        (ox - tick - 1.1 - width, ty(v) + ascent / 2.0 - 1.0)
    }
}

/// The part of the line from `a` to `b` inside the rectangle, if any.
fn clip(
    (a, b): ((f64, f64), (f64, f64)),
    (left, right, top, bottom): (f64, f64, f64, f64),
) -> Option<((f64, f64), (f64, f64))> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (d, room) in [(-dx, a.0 - left), (dx, right - a.0), (-dy, a.1 - top), (dy, bottom - a.1)] {
        if d == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if d < 0.0 {
            from = from.max(room / d);
        } else {
            to = to.min(room / d);
        }
    }
    let at = |t: f64| (a.0 + t * dx, a.1 + t * dy);
    (from <= to)
        .then(|| (if from == 0.0 { a } else { at(from) }, if to == 1.0 { b } else { at(to) }))
}

/// A curve as pieces of lines: broken off where it has no value and at the edge of the scale.
fn curve(points: &[(f64, f64)], edge: (f64, f64, f64, f64)) -> Vec<Vec<(f64, f64)>> {
    let mut pieces: Vec<Vec<(f64, f64)>> = vec![];
    for w in points.windows(2) {
        if [w[0].0, w[0].1, w[1].0, w[1].1].iter().any(|v| !v.is_finite()) {
            continue;
        }
        let Some((a, b)) = clip((w[0], w[1]), edge) else { continue };
        match pieces.last_mut() {
            Some(p) if p.last() == Some(&a) => p.push(b),
            _ => pieces.push(vec![a, b]),
        }
    }
    pieces
}

/// The picture of a plot, and how many pixels of it stand left of its region: long numbers at the
/// vertical axis stick out, as in Mathcad.
pub fn plot(a: &PlotArt, scale: f32) -> Option<(Pixmap, f32)> {
    let label = |x_axis: bool, i: usize| {
        let ax = if x_axis { &a.x } else { &a.y };
        ax.label(i).filter(|_| ax.labels || ax.typed.iter().any(|t| t.mark == i))
    };
    let out = (0..a.y.marks.len())
        .filter_map(|i| Some((i, label(false, i)?)))
        .map(|(i, b)| 1.0 - mark_pos(a, false, i, b.width, b.ascent).0)
        .fold(0.0, f32::max);
    let out = (out * scale).ceil();
    let (w, h) = ((a.width * scale).ceil() + out, (a.height * scale).ceil());
    if !(1.0..=8192.0).contains(&w) || !(1.0..=8192.0).contains(&h) {
        return None;
    }
    let mut pix = Pixmap::new(w as u32, h as u32)?;
    let (gx, gy) = (out + MARGIN * scale, MARGIN * scale);
    let (gw, gh) = (a.graph.0 * scale, a.graph.1 * scale);
    // Only the graph hides the grid of the page.
    let square = Rect::from_xywh(gx.round(), gy.round(), gw.round(), gh.round())?;
    pix.fill_rect(square, &paint((255, 255, 255)), Transform::identity(), None);
    let inset = INSET * scale;
    let (dw, dh) = (gw - 2.0 * inset, gh - 2.0 * inset);
    let tx = |v: f64| gx + inset + a.x.scale.place(v) as f32 * dw;
    let ty = |v: f64| gy + gh - inset - a.y.scale.place(v) as f32 * dh;
    let ox = gx + crossing(&a.x, a.y.crosses, a.graph.0) * scale;
    let oy = gy + gh - crossing(&a.y, a.x.crosses, a.graph.1) * scale;
    let line = Stroke { width: scale.max(1.0), line_cap: LineCap::Butt, ..Stroke::default() };
    let mut axes = PathBuilder::new();
    axes.move_to(gx, oy);
    axes.line_to(gx + gw, oy);
    axes.move_to(ox, gy + gh);
    axes.line_to(ox, gy);
    let tick = 3.0 * scale;
    let marks = |ax: &AxisArt| {
        let all = ax.marks.iter().map(|m| m.0).chain(ax.scale.between());
        if ax.ticks { all.collect::<Vec<_>>() } else { vec![] }
    };
    for v in marks(&a.x) {
        axes.move_to(tx(v), oy - tick);
        axes.line_to(tx(v), oy + tick);
    }
    for v in marks(&a.y) {
        axes.move_to(ox - tick, ty(v));
        axes.line_to(ox + tick, ty(v));
    }
    if let Some(p) = axes.finish() {
        pix.stroke_path(&p, &paint(AXIS), &line, Transform::identity(), None);
    }
    // arrow heads
    let head = 4.0 * scale;
    let mut arrows = PathBuilder::new();
    // (none on an axis at the upper or right edge, as in Mathcad)
    if a.y.scale.hi >= 0.0 || a.x.crosses.is_some() {
        arrows.move_to(gx + gw, oy);
        arrows.line_to(gx + gw - 2.0 * head, oy - head / 2.0);
        arrows.line_to(gx + gw - 2.0 * head, oy + head / 2.0);
        arrows.close();
    }
    if a.x.scale.hi >= 0.0 || a.y.crosses.is_some() {
        arrows.move_to(ox, gy);
        arrows.line_to(ox - head / 2.0, gy + 2.0 * head);
        arrows.line_to(ox + head / 2.0, gy + 2.0 * head);
        arrows.close();
    }
    if let Some(p) = arrows.finish() {
        pix.fill_path(&p, &paint(AXIS), FillRule::Winding, Transform::identity(), None);
    }
    // labels: numbers under the horizontal axis, left of the vertical one
    let (w0, h0) = (pix.width(), pix.height());
    let mut target = pix.as_mut();
    for (x_axis, ax) in [(true, &a.x), (false, &a.y)] {
        for i in 0..ax.marks.len() {
            let Some(b) = label(x_axis, i) else { continue };
            let (x, y) = mark_pos(a, x_axis, i, b.width, b.ascent);
            draw(&mut target, b, out + x * scale, y * scale, scale);
            if ax.typed.iter().any(|t| t.mark == i && t.bad) {
                let (w, h) = ((b.width + 3.0) * scale, (b.height() + 3.0) * scale);
                let (x, y) = (out + (x - 1.5) * scale, (y - b.ascent - 1.5) * scale);
                if let Some(r) = Rect::from_xywh(x, y, w, h) {
                    let frame = PathBuilder::from_rect(r);
                    target.stroke_path(&frame, &paint(WRONG), &line, Transform::identity(), None);
                }
            }
        }
    }
    // curves
    let (sw, sh, sc) = (f64::from(dw), f64::from(dh), f64::from(scale));
    let edge = (-BEYOND * sc, sw + BEYOND * sc, -BEYOND * sc, sh + BEYOND * sc);
    for t in &a.traces {
        // Pixels from the upper left corner of the scale; values far outside are too big for f32.
        let points: Vec<_> = t
            .points
            .iter()
            .map(|(x, y)| (a.x.scale.place(*x) * sw, (1.0 - a.y.scale.place(*y)) * sh))
            .collect();
        let mut pb = PathBuilder::new();
        for piece in curve(&points, edge) {
            for (i, (x, y)) in piece.iter().enumerate() {
                let (px, py) = (gx + inset + *x as f32, gy + inset + *y as f32);
                if i == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
        }
        line_of(&mut target, pb, (t.line, t.weight), t.rgb, scale, None);
        if t.symbol != Symbol::None {
            for (x, y) in &points {
                if *x >= edge.0 && *x <= edge.1 && *y >= edge.2 && *y <= edge.3 {
                    let at = (gx + inset + *x as f32, gy + inset + *y as f32);
                    symbol(&mut target, t, at, t.rgb, scale, None);
                }
            }
        }
    }
    // markers: a line across the whole graph, its value in a frame with round corners
    for x_axis in [true, false] {
        let ax = a.axis(x_axis);
        for (i, m) in ax.markers.iter().enumerate() {
            let Some(((x, y), good)) = a.marker_pos(x_axis, i) else { continue };
            let Some((at, _)) = ax.marker(i, if x_axis { a.graph.0 } else { a.graph.1 }) else {
                continue;
            };
            let mut pb = PathBuilder::new();
            if x_axis {
                pb.move_to(gx + at * scale, gy);
                pb.line_to(gx + at * scale, gy + gh);
            } else {
                pb.move_to(gx, gy + gh - at * scale);
                pb.line_to(gx + gw, gy + gh - at * scale);
            }
            // Outside the scale only a thin line at the edge shows where it would be.
            let look = if good { (m.line, m.weight) } else { (LineStyle::Solid, 0.5) };
            line_of(&mut target, pb, look, if good { m.rgb } else { AXIS }, scale, None);
            draw(&mut target, &m.block, out + x * scale, y * scale, scale);
            for (room, rgb) in
                [(4.0, AXIS), (2.0, WRONG)].into_iter().take(if good { 1 } else { 2 })
            {
                let (left, top) = (x - room, y - m.block.ascent - room);
                let (w, h) = (m.block.width + 2.0 * room, m.block.height() + 2.0 * room);
                let at = (out + left * scale, top * scale);
                if let Some(p) = rounded(at, (w * scale, h * scale), room.min(3.5) * scale) {
                    target.stroke_path(&p, &paint(rgb), &line, Transform::identity(), None);
                }
            }
        }
    }
    if !a.named {
        return Some((pix, out));
    }
    // the expressions: vertical ones right of the graph, horizontal ones under it, each over a line
    // drawn like its trace
    for x_axis in [false, true] {
        for (i, p) in a.name_places(x_axis).iter().enumerate() {
            let n = &a.axis(x_axis).names[i];
            draw(&mut target, &n.block, out + p.x * scale, p.y * scale, scale);
            if let Some(u) = &n.unit {
                draw(&mut target, u, out + p.unit_x * scale, p.y * scale, scale);
            }
            for (k, t) in a.traces_of(x_axis, i).filter_map(|t| a.traces.get(t)).enumerate() {
                let (x, y, w) = p.rule;
                let y = (y + NEXT_RULE * k as f32) * scale;
                let (x0, x1) = (out + x * scale, out + (x + w) * scale);
                let mut pb = PathBuilder::new();
                pb.move_to(x0, y);
                pb.line_to(x1, y);
                let rgb = if t.good { t.rgb } else { IDLE };
                // Round ends and symbols are cut off at both ends.
                let clip = Rect::from_ltrb(x0, y - 4.0 * scale, x1, y + 4.0 * scale)
                    .and_then(|r| mask(w0, h0, r));
                line_of(&mut target, pb, (t.line, t.weight), rgb, scale, clip.as_ref());
                for x in [x0, (x0 + x1) / 2.0, x1] {
                    symbol(&mut target, t, (x, y), rgb, scale, clip.as_ref());
                }
            }
        }
    }
    Some((pix, out))
}

/// A rectangle with round corners.
fn rounded((x, y): (f32, f32), (w, h): (f32, f32), r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.quad_to(x + w, y, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.quad_to(x + w, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.quad_to(x, y + h, x, y + h - r);
    p.line_to(x, y + r);
    p.quad_to(x, y, x + r, y);
    p.close();
    p.finish()
}

fn mask(w: u32, h: u32, r: Rect) -> Option<Mask> {
    let mut m = Mask::new(w, h)?;
    m.fill_path(&PathBuilder::from_rect(r), FillRule::Winding, true, Transform::identity());
    Some(m)
}

/// Draw a line in the style of a trace. The lengths of dashes are multiples of its weight, their
/// ends are round: a dash of no length is a dot.
fn line_of(
    target: &mut PixmapMut,
    pb: PathBuilder,
    (style, weight): (LineStyle, f32),
    rgb: (u8, u8, u8),
    scale: f32,
    clip: Option<&Mask>,
) {
    let Some(p) = pb.finish() else { return };
    let dashes: &[f32] = match style {
        LineStyle::None => return,
        LineStyle::Solid => &[],
        LineStyle::Dot => &[0.0, 2.0],
        LineStyle::Dash => &[2.0, 2.0],
        LineStyle::DashDot => &[2.0, 2.0, 0.0, 2.0],
        LineStyle::DashDotDot => &[2.0, 2.0, 0.0, 2.0, 0.0, 2.0],
    };
    let width = weight * scale;
    let mut s = Stroke { width, line_join: LineJoin::Round, ..Stroke::default() };
    if !dashes.is_empty() {
        s.line_cap = LineCap::Round;
        // It begins in the middle of a dash; dots begin with one.
        let from = if style == LineStyle::Dot { 0.0 } else { width };
        let dash = StrokeDash::new(dashes.iter().map(|d| d.max(0.02) * width).collect(), from);
        // As an outline: drawn as a line, one thinner than a pixel would lose its gaps.
        let outline = dash.and_then(|d| p.dash(&d, 1.0)).and_then(|p| p.stroke(&s, 1.0));
        if let Some(o) = outline {
            target.fill_path(&o, &paint(rgb), FillRule::Winding, Transform::identity(), clip);
        }
        return;
    }
    target.stroke_path(&p, &paint(rgb), &s, Transform::identity(), clip);
}

/// The symbol of a trace, with its middle at a point. Its outline is as wide as the trace's line,
/// a filled one has it too.
fn symbol(
    target: &mut PixmapMut,
    t: &TraceArt,
    (x, y): (f32, f32),
    rgb: (u8, u8, u8),
    scale: f32,
    clip: Option<&Mask>,
) {
    let r = 2.0 * scale;
    let mut pb = PathBuilder::new();
    let mut lines = |points: &[(f32, f32)], close: bool| {
        for (i, (dx, dy)) in points.iter().enumerate() {
            let (px, py) = (x + dx * r, y + dy * r);
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if close {
            pb.close();
        }
    };
    match t.symbol {
        Symbol::None => return,
        Symbol::X => {
            lines(&[(-0.8, -0.8), (0.8, 0.8)], false);
            lines(&[(-0.8, 0.8), (0.8, -0.8)], false);
        }
        Symbol::Plus => {
            lines(&[(-1.0, 0.0), (1.0, 0.0)], false);
            lines(&[(0.0, -1.0), (0.0, 1.0)], false);
        }
        Symbol::FilledRectangle | Symbol::Rectangle => {
            lines(&[(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)], true);
        }
        Symbol::FilledRhombus | Symbol::Rhombus => {
            lines(&[(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)], true);
        }
        Symbol::FilledTriangle | Symbol::Triangle => {
            lines(&[(0.0, -1.0), (1.0, 0.9), (-1.0, 0.9)], true);
        }
        Symbol::FilledStar | Symbol::Star => {
            let point = |i: u8| {
                let (sin, cos) = (f32::from(i) * std::f32::consts::PI / 5.0).sin_cos();
                let far = if i.is_multiple_of(2) { 1.2 } else { 0.5 };
                (sin * far, -cos * far)
            };
            lines(&(0..10).map(point).collect::<Vec<_>>(), true);
        }
        Symbol::Point | Symbol::Circle => pb.push_circle(x, y, 0.8 * r),
    }
    let Some(p) = pb.finish() else { return };
    let filled = matches!(
        t.symbol,
        Symbol::Point
            | Symbol::FilledRectangle
            | Symbol::FilledRhombus
            | Symbol::FilledTriangle
            | Symbol::FilledStar
    );
    if filled {
        target.fill_path(&p, &paint(rgb), FillRule::Winding, Transform::identity(), clip);
    }
    let s = Stroke { width: t.weight * scale, ..Stroke::default() };
    target.stroke_path(&p, &paint(rgb), &s, Transform::identity(), clip);
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDGE: (f64, f64, f64, f64) = (0.0, 10.0, 0.0, 10.0);

    #[test]
    fn a_curve_breaks_off_where_it_has_no_value() {
        let nan = (f64::NAN, f64::NAN);
        let c = curve(&[(1.0, 1.0), (2.0, 2.0), nan, (3.0, 3.0), (4.0, 4.0), (5.0, 4.0)], EDGE);
        assert_eq!(c, [vec![(1.0, 1.0), (2.0, 2.0)], vec![(3.0, 3.0), (4.0, 4.0), (5.0, 4.0)]]);
        assert!(curve(&[(1.0, 1.0), (2.0, f64::NAN), (3.0, 1.0)], EDGE).is_empty());
    }

    #[test]
    fn a_curve_ends_at_the_edge_of_the_scale() {
        let c = curve(&[(-5.0, 5.0), (5.0, 5.0), (5.0, 1e300), (7.0, 5.0)], EDGE);
        assert_eq!(c[0], [(0.0, 5.0), (5.0, 5.0), (5.0, 10.0)]);
        assert_eq!((c.len(), c[1][1]), (2, (7.0, 5.0)));
        // Both ends outside: the part between is there, or nothing.
        assert_eq!(curve(&[(-10.0, 0.0), (20.0, 15.0)], EDGE), [vec![(0.0, 5.0), (10.0, 10.0)]]);
        assert!(curve(&[(-10.0, 11.0), (20.0, 12.0)], EDGE).is_empty());
    }

    /// How many pixels a horizontal line and its symbols colour, at ten pixels per unit.
    fn inked(line: LineStyle, symbol_kind: Symbol, weight: f32) -> usize {
        let t = TraceArt {
            rgb: (255, 0, 0),
            symbol: symbol_kind,
            weight,
            line,
            good: true,
            points: vec![],
        };
        let mut pix = Pixmap::new(400, 100).unwrap();
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, 50.0);
        pb.line_to(400.0, 50.0);
        line_of(&mut pix.as_mut(), pb, (t.line, t.weight), t.rgb, 10.0, None);
        symbol(&mut pix.as_mut(), &t, (200.0, 50.0), t.rgb, 10.0, None);
        pix.pixels().iter().filter(|p| p.alpha() > 127).count()
    }

    #[test]
    fn line_styles_and_symbols_differ() {
        let line = |l| inked(l, Symbol::None, 1.0);
        assert_eq!((line(LineStyle::None), line(LineStyle::Solid)), (0, 4000));
        // A dash is twice the weight with round ends, a gap as long: more ink than dots.
        let mut last = 4000;
        for l in [LineStyle::Dash, LineStyle::DashDot, LineStyle::DashDotDot, LineStyle::Dot] {
            assert!(line(l) < last && line(l) > 1000, "{l:?} {}", line(l));
            last = line(l);
        }
        // Also a line thinner than a pixel keeps its gaps.
        let thin = |line| {
            let t = TraceArt {
                rgb: (0, 0, 0),
                symbol: Symbol::None,
                weight: 0.5,
                line,
                good: true,
                points: vec![],
            };
            let mut pix = Pixmap::new(100, 9).unwrap();
            let mut pb = PathBuilder::new();
            pb.move_to(0.0, 4.5);
            pb.line_to(100.0, 4.5);
            line_of(&mut pix.as_mut(), pb, (t.line, t.weight), t.rgb, 1.3, None);
            let row = |x| pix.pixel(x, 4).map_or(0, |p| p.alpha());
            let row: Vec<_> = (10..90).map(row).collect();
            row.iter().max().unwrap() - row.iter().min().unwrap()
        };
        assert!(thin(LineStyle::Solid) < 5);
        assert!(thin(LineStyle::DashDotDot) > 40, "{}", thin(LineStyle::DashDotDot));
        // Filled symbols have the outline of the empty ones, which is as wide as the line.
        let s = |s, w| inked(LineStyle::None, s, w);
        assert!((2400..=2600).contains(&s(Symbol::FilledRectangle, 1.0)));
        assert!((1500..=1700).contains(&s(Symbol::Rectangle, 1.0)));
        assert!(s(Symbol::Plus, 2.0) > s(Symbol::Plus, 1.0));
    }
}
