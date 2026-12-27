//! What of the sheet is in view: scrolling, the scroll bars, the zoom, and that the view follows the
//! cursor. As recorded in Mathcad, see recordings, set 37.
use super::{App, Msg};
use crate::sheet::{Caret, PAGE_GAP};
use hypatia_model::Zone;
use iced::mouse::{self, ScrollDelta};
use iced::widget::canvas::{self, Frame, Geometry, Path};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

/// How thick the scroll bars are. They lie over the edge of the sheet.
const BAR: f32 = 12.0;
/// The shortest slider in them.
const LEAST: f32 = 28.0;
/// Below the last page the desk is seen, too.
const BELOW: f32 = 10.0;
/// What can be seen behind a region that goes beyond the paper.
const BESIDE: f32 = 10.0;
/// What the wheel scrolls at each of its steps, in logical pixels.
const NOTCH: f32 = 60.0;
/// Mathcad's limits and steps.
pub const ZOOMS: std::ops::RangeInclusive<f32> = 0.25..=4.0;
const ZOOM_STEPS: f32 = 20.0;

/// A scroll bar in the sheet's part of the window: all of it, and its slider.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Bar {
    pub track: Rectangle,
    pub slider: Rectangle,
    /// The furthest it scrolls, in page units.
    most: f32,
}

/// All that the drawing of the scroll bars depends on: they, and which one is held.
pub(super) type BarsLook = ([Option<Bar>; 2], Option<usize>);

/// Where the user is: what the view follows.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Spot {
    place: Place,
    /// Left, top, right and bottom on the sheet as drawn.
    at: [f32; 4],
    /// How much of the sheet has to be seen around it.
    around: f32,
    /// Counts changes of the sheet.
    generation: u64,
}

#[derive(Debug, Clone, PartialEq)]
enum Place {
    Crosshair,
    Region(usize),
    Selected(Vec<usize>),
}

/// The scroll bars as a layer of their own: in one with the sheet its pictures would be drawn over them.
pub(super) struct Bars<'a>(pub &'a App);

impl canvas::Program<Msg> for Bars<'_> {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let app = self.0;
        let look = (app.bars(), app.sliding.map(|(i, _)| i));
        vec![app.bars_drawn.draw(renderer, bounds.size(), look, |frame| app.draw_bars(frame))]
    }
}

impl App {
    /// Left edge of the paper if nothing is scrolled, in logical pixels.
    fn middle_left(&self) -> f32 {
        ((self.view.width - self.sheet.body().width * self.zoom) / 2.0).max(0.0)
    }

    /// Where the page's left edge is, in logical pixels.
    pub(super) fn page_left(&self) -> f32 {
        self.middle_left() - self.scroll.0 * self.zoom
    }

    /// How much of the sheet is in view, in page units.
    pub(super) fn view_height(&self) -> f32 {
        self.sheet_height() / self.zoom
    }

    /// The height of the sheet's part of the window, in logical pixels.
    pub(super) fn sheet_height(&self) -> f32 {
        (self.view.height - self.bar_height() - self.top()).max(1.0)
    }

    /// Where the sheet ends at the right, in page units: at the paper's edge, or behind a region that
    /// goes beyond it.
    fn right_end(&self) -> f32 {
        let ends = self.sheet.parts.iter().map(|p| p.x + p.width + BESIDE);
        ends.fold(self.sheet.body().width, f32::max)
    }

    /// Whether there is a bar at the right and one at the bottom.
    fn has_bars(&self) -> (bool, bool) {
        let paper = self.sheet.body();
        let width = self.middle_left() + self.right_end() * self.zoom;
        let height = paper.drawn(self.pages()) * self.zoom;
        let right = height > self.sheet_height();
        let bottom = width > self.view.width - if right { BAR } else { 0.0 };
        (right || bottom && height > self.sheet_height() - BAR, bottom)
    }

    /// The furthest the sheet can be scrolled: until its edge and all that is there is free of the bars.
    fn most(&self) -> (f32, f32) {
        let paper = self.sheet.body();
        let (right, bottom) = self.has_bars();
        let thick = |there: bool| if there { BAR } else { 0.0 };
        let page = self.middle_left() + self.right_end() * self.zoom + thick(right);
        let x = if bottom { (page - self.view.width) / self.zoom } else { 0.0 };
        let drawn = paper.drawn(self.pages()) * self.zoom;
        let y = if right { drawn + BELOW + thick(bottom) - self.sheet_height() } else { 0.0 };
        (x.max(0.0), y.max(0.0) / self.zoom)
    }

    pub(super) fn clamp(&mut self) {
        let (x, y) = self.most();
        self.scroll.0 = self.scroll.0.clamp(0.0, x);
        self.scroll.1 = self.scroll.1.clamp(0.0, y);
    }

    /// The scroll bars: at the right and at the bottom, if there is something to scroll.
    pub(super) fn bars(&self) -> [Option<Bar>; 2] {
        let (right, bottom) = self.has_bars();
        let (width, height) = (self.view.width, self.sheet_height());
        let most = self.most();
        let slider = |room: f32, most: f32, at: f32| {
            let most = most * self.zoom;
            let long = (room * room / (room + most)).max(LEAST).min(room);
            let from = if most > 0.0 { at * self.zoom / most } else { 0.0 };
            (from.clamp(0.0, 1.0) * (room - long), long)
        };
        let vertical = right.then(|| {
            let room = height - if bottom { BAR } else { 0.0 };
            let (y, long) = slider(room, most.1, self.scroll.1);
            let x = width - BAR;
            Bar {
                track: Rectangle::new(Point::new(x, 0.0), Size::new(BAR, room)),
                slider: Rectangle::new(Point::new(x, y), Size::new(BAR, long)),
                most: most.1,
            }
        });
        let horizontal = bottom.then(|| {
            let room = width - if right { BAR } else { 0.0 };
            let (x, long) = slider(room, most.0, self.scroll.0);
            let y = height - BAR;
            Bar {
                track: Rectangle::new(Point::new(0.0, y), Size::new(room, BAR)),
                slider: Rectangle::new(Point::new(x, y), Size::new(long, BAR)),
                most: most.0,
            }
        });
        [vertical, horizontal]
    }

    /// Whether a point of the sheet's part of the window is on a scroll bar.
    pub(super) fn on_bar(&self, p: Point) -> bool {
        self.bars().iter().flatten().any(|b| b.track.contains(p))
    }

    /// A press on a scroll bar: on its slider it takes that, beside it the view goes on by its own
    /// height or width. Returns whether it was one.
    pub(super) fn press_bar(&mut self, p: Point) -> bool {
        for (i, bar) in self.bars().into_iter().enumerate() {
            let Some(bar) = bar.filter(|b| b.track.contains(p)) else { continue };
            let (at, from, long) = if i == 0 {
                (p.y, bar.slider.y, bar.slider.height)
            } else {
                (p.x, bar.slider.x, bar.slider.width)
            };
            if (from..from + long).contains(&at) {
                self.sliding = Some((i, at - from));
            } else {
                let by = if at < from { -1.0 } else { 1.0 };
                if i == 0 {
                    self.scroll.1 += by * self.view_height();
                } else {
                    self.scroll.0 += by * self.view.width / self.zoom;
                }
                self.clamp();
            }
            return true;
        }
        false
    }

    /// The mouse moves with the slider of a scroll bar. Returns whether it has one.
    pub(super) fn slide(&mut self, p: Point) -> bool {
        let Some((i, grab)) = self.sliding else { return false };
        // The bar can have gone meanwhile.
        let Some(bar) = self.bars()[i] else { return true };
        let (at, room) = if i == 0 {
            (p.y - grab, bar.track.height - bar.slider.height)
        } else {
            (p.x - grab, bar.track.width - bar.slider.width)
        };
        let to = (at / room.max(1.0)).clamp(0.0, 1.0) * bar.most;
        if i == 0 {
            self.scroll.1 = to;
        } else {
            self.scroll.0 = to;
        }
        true
    }

    fn draw_bars(&self, frame: &mut Frame) {
        for (i, bar) in self.bars().into_iter().enumerate() {
            let Some(b) = bar else { continue };
            let back = Color::from_rgb(0.95, 0.95, 0.96);
            frame.fill_rectangle(b.track.position(), b.track.size(), back);
            let held = self.sliding.is_some_and(|(k, _)| k == i);
            let ink = if held { 0.48 } else { 0.7 };
            let s = b.slider.shrink(2.0);
            let shape = Path::rounded_rectangle(s.position(), s.size(), 4.0.into());
            frame.fill(&shape, Color::from_rgb(ink, ink + 0.02, ink + 0.05));
        }
        if self.has_bars() == (true, true) {
            let at = Point::new(self.view.width - BAR, self.sheet_height() - BAR);
            frame.fill_rectangle(at, Size::new(BAR, BAR), Color::from_rgb(0.95, 0.95, 0.96));
        }
    }

    /// The wheel: scroll, with Strg zoom, with Umschalt sideways.
    pub(super) fn wheel(&mut self, delta: ScrollDelta, at: Option<Point>) {
        if self.mods.control() {
            let at = at.unwrap_or_else(|| self.middle());
            match delta {
                ScrollDelta::Lines { y, .. } => {
                    // Wheels with fine steps send parts of one.
                    self.turned += y;
                    let whole = self.turned.trunc();
                    self.turned -= whole;
                    self.zoom_to(self.zoom_step(whole), at);
                }
                ScrollDelta::Pixels { y, .. } => self.zoom_to(self.zoom * 1.0015f32.powf(y), at),
            }
            return;
        }
        let (mut dx, mut dy) = match delta {
            ScrollDelta::Lines { x, y } => (x * NOTCH, y * NOTCH),
            ScrollDelta::Pixels { x, y } => (x, y),
        };
        // Sideways only if there is something there.
        if self.mods.shift() && dx == 0.0 && self.has_bars().1 {
            (dx, dy) = (dy, 0.0);
        }
        self.scroll.0 -= dx / self.zoom;
        self.scroll.1 -= dy / self.zoom;
    }

    /// The zoom so many steps of 5 % further.
    pub(super) fn zoom_step(&self, by: f32) -> f32 {
        ((self.zoom * ZOOM_STEPS).round() + by) / ZOOM_STEPS
    }

    fn middle(&self) -> Point {
        Point::new(self.view.width / 2.0, self.sheet_height() / 2.0)
    }

    /// A button of the zoom: what the user works at stays where it is, else the middle of the view.
    pub(super) fn zoom_here(&mut self, zoom: f32) {
        let spot = self.spot().filter(|s| self.sees(s)).map(|s| {
            let y = (s.at[1] + s.at[3]) / 2.0;
            Point::new(self.page_left() + s.at[0] * self.zoom, (y - self.scroll.1) * self.zoom)
        });
        self.zoom_to(zoom, spot.unwrap_or_else(|| self.middle()));
    }

    /// Zoom so that what is at this point of the window stays there.
    pub(super) fn zoom_to(&mut self, zoom: f32, at: Point) {
        let (x, y) = self.drawn_at(at);
        self.zoom = zoom.clamp(*ZOOMS.start(), *ZOOMS.end());
        self.scroll = (x - (at.x - self.middle_left()) / self.zoom, y - at.y / self.zoom);
        self.clamp();
    }

    /// Whether a click here is one on the paper: beside the grid Mathcad does not take any, and what
    /// was open stays open.
    pub(super) fn on_paper(&self, p: Point) -> bool {
        if self.sheet.zone().0 != Zone::Sheet {
            return true;
        }
        let paper = self.sheet.body();
        let (x, y) = self.drawn_at(p);
        let stride = paper.height + PAGE_GAP;
        let page = (y / stride).floor().max(0.0);
        let y = y - page * stride;
        // The line at the edge can be met from both sides.
        let by = 2.0 / self.zoom;
        (paper.left - by..=paper.left + paper.room() + by).contains(&x)
            && (paper.top - by..=paper.top + paper.strip() + by).contains(&y)
            && (page as usize) < self.pages()
    }

    /// Bild auf and Bild ab: the view goes on by its own height, and the crosshair with it. A formula
    /// or text is left for that.
    pub(super) fn turn_page(&mut self, down: bool) {
        let paper = self.sheet.paper();
        let at = self.crosshair.or_else(|| {
            let region = self.own_region()?;
            let f = self.sheet.worksheet.regions.get(region)?.frame;
            Some((f.left as f32, f.top as f32))
        });
        let old = self.scroll.1;
        let by = self.view_height() * if down { 1.0 } else { -1.0 };
        self.scroll.1 += by;
        self.clamp();
        let by = self.scroll.1 - old;
        let Some((x, y)) = at.filter(|_| self.sheet.zone().0 == Zone::Sheet) else { return };
        self.finish();
        self.selected.clear();
        // Never out of view: there it would take the view back.
        let (low, high) = (self.scroll.1 + paper.grid, self.scroll.1 + self.seen().1 - paper.grid);
        let shown = (paper.show(y + paper.top) + by).clamp(low, high.max(low));
        let to = paper.snap(x + paper.left, paper.unshow(shown));
        self.crosshair = Some(if by == 0.0 { (x, y) } else { to });
        self.clamp();
    }

    /// The region the user is in.
    fn own_region(&self) -> Option<usize> {
        (self.editing.as_ref().map(|e| e.region))
            .or(self.writing.as_ref().map(|w| w.region))
            .or(self.framed)
            .or(self.selected.first().copied())
    }

    /// Strg+Pos1 and Strg+Ende: only the view goes there.
    pub(super) fn view_end(&mut self, end: bool) {
        self.scroll.1 = if end { self.most().1 } else { 0.0 };
    }

    /// How much is free of the scroll bars, in page units.
    fn seen(&self) -> (f32, f32) {
        let (right, bottom) = self.has_bars();
        let free = |room: f32, bar: bool| (room - if bar { BAR } else { 0.0 }) / self.zoom;
        (free(self.view.width, right), free(self.sheet_height(), bottom))
    }

    /// Where the user is, on the sheet as drawn.
    pub(super) fn spot(&self) -> Option<Spot> {
        let paper = self.sheet.paper();
        let generation = self.generation.get();
        // Of a cursor over a page break, its lower end counts.
        let line = |x: f32, top: f32, right: f32, bottom: f32| {
            let low = paper.show(bottom);
            [x, low - (bottom - top), right, low]
        };
        let caret = if let Some(w) = &self.writing {
            let part = self.sheet.part_of(w.region)?;
            let (x, top, bottom) = part.text_caret(w.editor.cursor(), w.line_end)?;
            Some((w.region, line(x, top, x, bottom)))
        } else if let Some(e) = &self.editing {
            let part = self.sheet.part_of(e.region)?;
            let at = match part.caret(e.field(), &e.editor.view(), e.editor.cursor()) {
                Some(Caret::Line { x, top, bottom }) => line(x, top, x, bottom),
                Some(Caret::Box { x, top, width, height }) => line(x, top, x + width, top + height),
                None => self.box_of(e.region)?,
            };
            Some((e.region, at))
        } else {
            None
        };
        if let Some((region, at)) = caret {
            return Some(Spot { place: Place::Region(region), at, around: 6.0, generation });
        }
        if let Some(region) = self.framed {
            let at = self.box_of(region)?;
            return Some(Spot { place: Place::Region(region), at, around: 6.0, generation });
        }
        if let Some((x, y)) = self.crosshair {
            let (x, y) = (x + paper.left, paper.show(y + paper.top));
            // One cell, as in Mathcad.
            let around = paper.grid;
            return Some(Spot { place: Place::Crosshair, at: [x, y, x, y], around, generation });
        }
        let at = self.box_of(*self.selected.first()?)?;
        Some(Spot { place: Place::Selected(self.selected.clone()), at, around: 6.0, generation })
    }

    /// The frame of a region on the sheet as drawn.
    fn box_of(&self, region: usize) -> Option<[f32; 4]> {
        let paper = self.sheet.paper();
        let part = self.sheet.part_of(region)?;
        let (x, y, w, h) = part.bounds();
        // Its page is that of its baseline.
        let extra = paper.extra(part.origin.1);
        Some([x, y + extra, x + w, (y + extra + h).max(paper.show(y + h))])
    }

    /// Whether any of it can be seen.
    fn sees(&self, s: &Spot) -> bool {
        self.sees_box(s.at)
    }

    fn sees_box(&self, [x0, y0, x1, y1]: [f32; 4]) -> bool {
        let (w, h) = self.seen();
        let left = -self.page_left() / self.zoom;
        x1 >= left && x0 <= left + w && y1 >= self.scroll.1 && y0 <= self.scroll.1 + h
    }

    /// Whether the user's place can be seen now.
    pub(super) fn sees_spot(&self) -> bool {
        self.spot().is_some_and(|s| self.sees(&s))
    }

    /// Scroll as little as needed to have this rectangle in view, with some room around it. Of one
    /// that is too large its start is shown.
    pub(super) fn reveal(&mut self, [x0, y0, x1, y1]: [f32; 4], around: f32) {
        let (w, h) = self.seen();
        let to = |now: f32, room: f32, from: f32, to: f32| {
            let around = around.min((room - (to - from)).max(0.0) / 2.0);
            let (from, to) = (from - around, to + around);
            if from < now || to - from > room { from } else { now.max(to - room) }
        };
        let left = self.middle_left() / self.zoom;
        self.scroll.0 = to(self.scroll.0 - left, w, x0, x1) + left;
        self.scroll.1 = to(self.scroll.1, h, y0, y1);
        self.clamp();
    }

    /// After something was done: go to where the user is now, if that is somewhere else than before or
    /// the sheet has changed.
    pub(super) fn follow(&mut self, before: Option<&Spot>) {
        let placed = std::mem::take(&mut self.placed);
        let Some(now) = self.spot() else { return };
        if before == Some(&now) {
            return;
        }
        // Neither a pasted picture nor Strg+A moves the view, as in Mathcad.
        let chosen = matches!(now.place, Place::Selected(_))
            && before.is_some_and(|b| b.generation == now.generation);
        if chosen || placed && self.sees(&now) {
            return;
        }
        let other = before.is_none_or(|b| b.place != now.place);
        match &now.place {
            Place::Selected(all) if all.len() > 1 => {
                // Several can be anywhere: some of them are enough.
                let seen = |r: &usize| self.box_of(*r).is_some_and(|b| self.sees_box(b));
                if !all.iter().any(seen) {
                    self.reveal(now.at, now.around);
                }
                return;
            }
            // Another region is shown as a whole.
            Place::Region(region) if other => {
                if let Some(all) = self.box_of(*region) {
                    let (w, h) = self.seen();
                    if all[2] - all[0] <= w && all[3] - all[1] <= h {
                        self.reveal(all, now.around);
                    }
                }
            }
            _ => {}
        }
        self.reveal(now.at, now.around);
    }

    /// How far a point is over the edge of the view, towards which something is dragged.
    fn over(&self, p: Point) -> (f32, f32) {
        // At the edge of the screen the mouse can go no further.
        let over = |v: f32, room: f32| if v < 2.0 { v - 2.0 } else { (v - room + 2.0).max(0.0) };
        let (x, y) = (over(p.x, self.view.width), over(p.y, self.sheet_height()));
        let (most_x, most_y) = self.most();
        let left = |by: f32, at: f32, most: f32| by < 0.0 && at > 0.0 || by > 0.0 && at < most;
        (
            if left(x, self.scroll.0, most_x) { x } else { 0.0 },
            if left(y, self.scroll.1, most_y) { y } else { 0.0 },
        )
    }

    /// Whether something is being dragged over the edge, so that the view moves on.
    pub(super) fn pulls(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.moved) && self.over(self.pointer) != (0.0, 0.0)
    }

    /// One step of that, faster the further the mouse is out.
    pub(super) fn pull(&mut self) {
        if !self.pulls() {
            return;
        }
        let (x, y) = self.over(self.pointer);
        let by = |v: f32| if v == 0.0 { 0.0 } else { v.signum() * (6.0 + v.abs() * 0.4).min(60.0) };
        self.scroll.0 += by(x) / self.zoom;
        self.scroll.1 += by(y) / self.zoom;
        self.clamp();
        self.dragging(self.pointer);
    }

    /// Where a message about the region or the cursor goes: below `area`, or above it if it would be cut
    /// off there. The lines are broken to the width of the window.
    pub(super) fn tip_place(&self, area: Rectangle, words: &str) -> (Point, String) {
        // (a letter takes about 7 pixels)
        let room = self.view.width - BAR - 8.0;
        let lines = broken(words, (room / 7.0).max(12.0) as usize);
        let long = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * 7.0;
        let high = lines.len() as f32 * TIP_LINE;
        let bottom = self.sheet_height() - if self.has_bars().1 { BAR } else { 0.0 };
        let below = area.y + area.height + 4.0;
        let y = if below + high <= bottom {
            below
        } else if area.y - high - 4.0 >= 0.0 {
            area.y - high - 4.0
        } else {
            bottom - high
        };
        let y = y.min(bottom - high).max(0.0);
        let x = area.x.min(room - long).max(4.0);
        (Point::new(x, y), lines.join("\n"))
    }

    /// For a header or footer: all of its band.
    pub(super) fn show_band(&mut self, [top, bottom]: [f32; 2]) {
        let paper = self.sheet.paper();
        let left = self.scroll.0;
        self.reveal([0.0, paper.show(top), 0.0, paper.show(bottom)], 0.0);
        self.scroll.0 = left;
    }
}

/// The height of a line of these messages.
const TIP_LINE: f32 = 19.0;

/// Lines of at most `most` letters, broken between words.
fn broken(words: &str, most: usize) -> Vec<String> {
    let mut lines = vec![];
    for line in words.lines() {
        let mut now = String::new();
        for word in line.split(' ') {
            if !now.is_empty() && now.chars().count() + 1 + word.chars().count() > most {
                lines.push(std::mem::take(&mut now));
            }
            if !now.is_empty() {
                now.push(' ');
            }
            now.push_str(word);
        }
        lines.push(now);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::super::ribbon::Tab;
    use super::super::{Editing, Msg};
    use super::*;
    use crate::sheet::GRID;
    use hypatia_edit::Command;
    use iced::keyboard::{self, Key, Location, Modifiers, key, key::Named};

    const NONE: Modifiers = Modifiers::empty();
    const SIZES: [(f32, f32); 7] = [
        (480.0, 300.0),
        (500.0, 900.0),
        (640.0, 400.0),
        (822.0, 600.0),
        (899.0, 500.0),
        (1000.0, 800.0),
        (1920.0, 1080.0),
    ];

    /// `n` formulas, four rows apart, with the crosshair below the ribbon at the top.
    fn app(name: &str, n: usize) -> App {
        let d = std::env::temp_dir().join(format!("hypatia-view-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut a = App::with_recovery(None, d.join("recovery.mcdx")).0;
        a.ribbon = true;
        for i in 0..n {
            a.crosshair = Some(((i % 4) as f32 * 5.0 * GRID, (1 + 4 * i) as f32 * GRID));
            a.edit(format!("a{i}").chars().map(Command::Char).collect());
            a.finish();
        }
        a.crosshair = Some((2.0 * GRID, 2.0 * GRID));
        a.clamp();
        a
    }

    fn window(a: &mut App, (w, h): (f32, f32)) {
        let _ = a.update(Msg::Resized(Size::new(w, h)));
    }

    fn press(a: &mut App, key: Key, code: key::Code, modifiers: Modifiers) {
        let _ = a.update(Msg::Key(keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: key::Physical::Code(code),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }));
    }

    fn named(a: &mut App, n: Named, times: usize) {
        for _ in 0..times {
            press(a, Key::Named(n), key::Code::Fn, NONE);
        }
    }

    fn letter(a: &mut App) {
        press(a, Key::Character("a".into()), key::Code::KeyA, NONE);
    }

    fn click(a: &mut App, p: Point) {
        let _ = a.update(Msg::Press(p, NONE));
        let _ = a.update(Msg::Release(p, NONE));
    }

    /// Where the crosshair is in the window.
    fn cross(a: &App) -> Point {
        let paper = a.sheet.paper();
        let (x, y) = a.crosshair.unwrap();
        let y = paper.show(y + paper.top) - a.scroll.1;
        Point::new(a.page_left() + (x + paper.left) * a.zoom, y * a.zoom)
    }

    #[test]
    fn the_view_goes_with_the_crosshair() {
        for size in SIZES {
            for zoom in [0.25, 1.0, 1.3, 4.0] {
                let mut a = app("crosshair", 0);
                window(&mut a, size);
                a.zoom_to(zoom, Point::ORIGIN);
                let (w, h) = a.seen();
                let cell = (GRID * a.zoom).min(w * a.zoom / 2.0).min(h * a.zoom / 2.0) - 0.1;
                let mut check = |n: Named, times: usize| {
                    for _ in 0..times {
                        named(&mut a, n, 1);
                        let (p, (w, h)) = (cross(&a), a.seen());
                        let inside = p.x >= 0.0
                            && p.x <= w * a.zoom
                            && p.y >= cell
                            && p.y <= h * a.zoom - cell;
                        assert!(inside, "{size:?} {zoom} {n:?} {p:?} {:?}", a.scroll);
                    }
                };
                check(Named::ArrowDown, 60);
                check(Named::ArrowRight, 40);
                check(Named::ArrowUp, 60);
                check(Named::ArrowLeft, 40);
            }
        }
    }

    /// Recorded: at the bottom one cell of the grid stays free.
    #[test]
    fn at_the_edge_it_scrolls_line_by_line() {
        let mut a = app("edge", 0);
        let lines = ((a.view_height() - a.sheet.paper().top) / GRID).floor() as usize;
        a.crosshair = Some((0.0, (lines - 1) as f32 * GRID));
        a.scroll.1 = 0.0;
        named(&mut a, Named::ArrowDown, 1);
        let low = a.sheet_height();
        assert!((cross(&a).y - (low - GRID)).abs() < 0.1, "{:?} {low}", cross(&a));
        let before = a.scroll.1;
        named(&mut a, Named::ArrowDown, 1);
        assert!((a.scroll.1 - before - GRID).abs() < 0.1);
    }

    #[test]
    fn typing_brings_the_cursor_back() {
        let mut a = app("typing", 60);
        letter(&mut a);
        assert!(a.editing.is_some());
        for y in [2000.0, 0.0] {
            a.scroll.1 = y;
            // Looking elsewhere is no reason to go back …
            let _ = a.update(Msg::Wheel(ScrollDelta::Lines { x: 0.0, y: -30.0 }, None));
            assert!(!a.sees_spot());
            // … typing is.
            letter(&mut a);
            assert!(a.sees_spot());
        }
    }

    #[test]
    fn a_long_formula_goes_sideways() {
        let mut a = app("long", 0);
        window(&mut a, (640.0, 500.0));
        for _ in 0..90 {
            letter(&mut a);
            let s = a.spot().unwrap();
            let right = a.page_left() + s.at[2] * a.zoom;
            assert!(a.sees(&s) && right <= a.seen().0 * a.zoom, "{right}");
        }
        assert!(a.scroll.0 > 100.0);
        named(&mut a, Named::Home, 1);
        assert!(a.sees_spot());
    }

    #[test]
    fn tab_undo_and_search_go_where_it_happens() {
        let mut a = app("far", 60);
        a.crosshair = None;
        a.scroll.1 = 0.0;
        a.search.text = "a57".into();
        let _ = a.update(Msg::FindNext(false));
        assert!(a.editing.is_some() && a.scroll.1 > 3000.0 && a.sees_spot());
        named(&mut a, Named::Tab, 1);
        assert!(a.sees_spot());
        letter(&mut a);
        a.scroll.1 = 0.0;
        press(&mut a, Key::Character("z".into()), key::Code::KeyY, Modifiers::CTRL);
        assert!(a.scroll.1 > 3000.0 && a.sees_spot());
    }

    /// Recorded from Mathcad: a picture that reaches below the view does not move it when it is
    /// pasted; out of the file dialog, moved with the arrows or brought back by undo it is shown as a whole.
    #[test]
    fn a_pasted_picture_leaves_the_view_alone() {
        let png = hypatia_render::page(200, 300).unwrap().encode_png().unwrap();
        for paste in [true, false] {
            let mut a = app("picture", 0);
            window(&mut a, (1000.0, 640.0));
            a.scroll.1 = 0.0;
            a.crosshair = Some((2.0 * GRID, 15.0 * GRID));
            if paste {
                a.paste_picture(png.clone());
                a.follow(None);
            } else {
                a.ask_picture();
                a.ask = false;
                let _ = a.update(Msg::Picture(Some(Ok(png.clone()))));
            }
            let whole = |a: &App| {
                let b = a.box_of(0).unwrap();
                b[1] >= a.scroll.1 && b[3] <= a.scroll.1 + a.seen().1
            };
            assert_eq!((a.sheet.worksheet.regions.len(), whole(&a)), (1, !paste));
            assert_eq!(a.scroll.1 == 0.0, paste);
            if paste {
                // Hypatia's own copy, too.
                press(&mut a, Key::Character("x".into()), key::Code::KeyX, Modifiers::CTRL);
                press(&mut a, Key::Character("v".into()), key::Code::KeyV, Modifiers::CTRL);
                assert_eq!((a.sheet.worksheet.regions.len(), a.scroll.1), (1, 0.0));
                named(&mut a, Named::ArrowRight, 1);
                assert!(whole(&a));
            }
            a.scroll.1 = 0.0;
            // After the dialog it has its handles, and Delete does nothing.
            press(&mut a, Key::Character("a".into()), key::Code::KeyA, Modifiers::CTRL);
            named(&mut a, Named::Delete, 1);
            assert_eq!((a.sheet.worksheet.regions.len(), a.scroll.1), (0, 0.0), "{paste}");
            press(&mut a, Key::Character("z".into()), key::Code::KeyY, Modifiers::CTRL);
            assert!(whole(&a), "{paste}");
        }
    }

    /// Recorded from Mathcad.
    #[test]
    fn selecting_everything_leaves_the_view_alone() {
        for n in [1, 60] {
            let mut a = app("all", n);
            a.crosshair = Some((10.0 * GRID, 40.0 * GRID));
            for y in [0.5 * GRID + a.sheet.paper().top, 700.0] {
                a.scroll.1 = y;
                a.clamp();
                let before = a.scroll;
                a.selected.clear();
                a.crosshair = Some((10.0 * GRID, 40.0 * GRID));
                press(&mut a, Key::Character("a".into()), key::Code::KeyA, Modifiers::CTRL);
                assert_eq!((a.selected.len(), a.scroll), (n, before));
            }
        }
    }

    /// Recorded: the view moves by its height, the crosshair stays at its place in the window.
    #[test]
    fn page_keys_take_the_crosshair_along() {
        let mut a = app("pages", 60);
        a.scroll.1 = 0.0;
        a.crosshair = Some((2.0 * GRID, 10.0 * GRID));
        let (before, view) = (cross(&a), a.view_height());
        named(&mut a, Named::PageDown, 1);
        assert!((a.scroll.1 - view).abs() < 1.0, "{} {view}", a.scroll.1);
        let after = cross(&a);
        assert!((after.x - before.x).abs() < 0.1 && (after.y - before.y).abs() <= GRID);
        // To the end and not further.
        named(&mut a, Named::PageDown, 30);
        let last = a.crosshair;
        assert!((a.scroll.1 - a.most().1).abs() < 0.1 && a.sees_spot());
        named(&mut a, Named::PageDown, 1);
        assert_eq!(a.crosshair, last);
        named(&mut a, Named::PageUp, 30);
        assert!(a.scroll.1 == 0.0 && a.sees_spot());
        // A formula is left.
        named(&mut a, Named::Tab, 1);
        assert!(a.editing.is_some());
        named(&mut a, Named::PageDown, 1);
        assert!(a.editing.is_none() && a.crosshair.is_some() && a.sees_spot());
    }

    /// Recorded: only the view goes there, what is open stays open.
    #[test]
    fn first_and_last_page() {
        let mut a = app("ends", 60);
        a.scroll.1 = 0.0;
        letter(&mut a);
        press(&mut a, Key::Named(Named::End), key::Code::End, Modifiers::CTRL);
        assert!((a.scroll.1 - a.most().1).abs() < 0.1 && a.scroll.1 > 3000.0);
        assert!(matches!(a.editing, Some(Editing { .. })));
        press(&mut a, Key::Named(Named::Home), key::Code::Home, Modifiers::CTRL);
        assert_eq!(a.scroll.1, 0.0);
    }

    #[test]
    fn the_zoom_goes_by_five_percent_and_stays_at_the_mouse() {
        let mut a = app("zoom", 60);
        a.zoom_to(1.5, Point::ORIGIN);
        a.scroll = (60.0, 900.0);
        let p = Point::new(400.0, 300.0);
        let there = a.drawn_at(p);
        a.mods = Modifiers::CTRL;
        let turn = |a: &mut App, y: f32| {
            let _ = a.update(Msg::Wheel(ScrollDelta::Lines { x: 0.0, y }, Some(p)));
        };
        turn(&mut a, 1.0);
        assert_eq!((a.zoom * 100.0).round(), 155.0);
        for _ in 0..8 {
            turn(&mut a, 0.5);
        }
        assert_eq!((a.zoom * 100.0).round(), 175.0);
        let now = a.drawn_at(p);
        assert!((now.0 - there.0).abs() < 0.1 && (now.1 - there.1).abs() < 0.1, "{now:?}");
        turn(&mut a, 500.0);
        assert_eq!(a.zoom, 4.0);
        turn(&mut a, -500.0);
        assert_eq!(a.zoom, 0.25);
        let _ = a.update(Msg::Zoom(1.0));
        assert_eq!((a.zoom * 100.0).round(), 30.0);
    }

    #[test]
    fn the_buttons_of_the_zoom_keep_the_cursor_in_view() {
        for size in SIZES {
            let mut a = app("zoom-buttons", 60);
            window(&mut a, size);
            assert!(a.sees_spot());
            for _ in 0..80 {
                let _ = a.update(Msg::Zoom(1.0));
                assert!(a.sees_spot(), "{size:?} {}", a.zoom);
            }
            assert_eq!(a.zoom, 4.0);
        }
    }

    /// Recorded: beside the grid a click does nothing at all, a drag selects.
    #[test]
    fn clicks_beside_the_grid_are_not_taken() {
        let mut a = app("beside", 3);
        a.scroll = (0.0, 0.0);
        let left = a.page_left();
        letter(&mut a);
        let beside = [
            Point::new(left - 20.0, 300.0),
            Point::new(left + 50.0, 300.0),
            Point::new(left + 92.0, 300.0),
            Point::new(left + 780.0, 300.0),
            Point::new(left + 400.0, 50.0),
        ];
        for p in beside {
            click(&mut a, p);
            assert!(a.editing.is_some() && a.crosshair.is_none(), "{p:?}");
        }
        click(&mut a, Point::new(left + 400.0, 500.0));
        let there = a.crosshair;
        assert!(a.editing.is_none() && there.is_some());
        for p in beside {
            click(&mut a, p);
            assert_eq!(a.crosshair, there, "{p:?}");
        }
        // The first line of the grid is part of it.
        click(&mut a, Point::new(left + 95.0, 300.0));
        assert_eq!(a.crosshair.unwrap().0, 0.0);
        assert!(a.crosshair.unwrap().0.is_sign_positive());
        let _ = a.update(Msg::Press(beside[1], NONE));
        let _ = a.update(Msg::Drag(Point::new(left + 700.0, 90.0)));
        let _ = a.update(Msg::Release(Point::new(left + 700.0, 90.0), NONE));
        assert!(!a.selected.is_empty());
    }

    /// Recorded: the crosshair stops at the last line of the grid (32 on Letter paper).
    #[test]
    fn the_crosshair_stays_on_the_paper() {
        let mut a = app("right", 0);
        named(&mut a, Named::ArrowRight, 60);
        assert_eq!((a.crosshair.unwrap().0 / GRID).round(), 32.0);
    }

    /// Recorded: where there is no column beside it, the cursor stays in the formula or text.
    #[test]
    fn the_sides_of_the_paper_keep_the_cursor_in() {
        let mut a = app("sides", 0);
        for (column, leaves) in [(0.0, [false, true]), (5.0, [true, true]), (31.8, [true, false])] {
            for right in [false, true] {
                for text in [false, true] {
                    a.finish();
                    a.crosshair = Some((column * GRID, 5.0 * GRID));
                    if text {
                        a.new_text(false);
                        a.write("a");
                        let r = a.writing.as_ref().unwrap().region;
                        a.sheet.set_width(r, 20.0);
                    } else {
                        letter(&mut a);
                    }
                    let region = a.own_region().unwrap();
                    named(&mut a, if right { Named::End } else { Named::Home }, 1);
                    named(&mut a, if right { Named::ArrowRight } else { Named::ArrowLeft }, 1);
                    let left = a.crosshair.is_some();
                    assert_eq!(left, leaves[usize::from(right)], "{column} {right} {text}");
                    a.finish();
                    a.crosshair = None;
                    a.selected = vec![region];
                    a.delete_selected();
                }
            }
        }
    }

    /// With the scroll bars every corner of the sheet can be seen, and nothing of it is under them.
    #[test]
    fn the_bars_reach_everything() {
        let mut a = app("bars", 30);
        a.crosshair = None;
        for size in SIZES {
            window(&mut a, size);
            for zoom in [0.25, 0.7, 1.0, 1.21, 2.0, 4.0] {
                a.zoom_to(zoom, Point::ORIGIN);
                let what = format!("{size:?} {zoom}");
                let slide = |a: &mut App, i: usize, end: bool| {
                    let Some(b) = a.bars()[i] else { return };
                    let long = b.slider.width.min(b.track.width) > 0.0;
                    assert!(long && b.slider.width <= b.track.width + 0.1, "{b:?}");
                    let from = b.slider.center();
                    let far = if end { 1e4 } else { -1e4 };
                    let _ = a.update(Msg::Press(from, NONE));
                    let _ = a.update(Msg::Drag(Point::new(from.x + far, from.y + far)));
                    let _ = a.update(Msg::Release(from, NONE));
                    assert!(a.sliding.is_none());
                };
                let paper = a.sheet.body();
                slide(&mut a, 0, true);
                slide(&mut a, 1, true);
                let (w, h) = a.seen();
                let right = (a.page_left() + paper.width * a.zoom) / a.zoom;
                assert!(right <= w + 0.1 || a.bars()[1].is_none(), "{what} {right} {w}");
                assert!(paper.drawn(a.pages()) - a.scroll.1 <= h + 0.1, "{what}");
                slide(&mut a, 0, false);
                slide(&mut a, 1, false);
                assert!(a.scroll.1.abs() < 0.01 && a.page_left() > -0.1, "{what} {:?}", a.scroll);
            }
        }
        // Beside the slider it goes on by one view.
        a.zoom_to(1.0, Point::ORIGIN);
        let b = a.bars()[0].unwrap();
        click(&mut a, Point::new(b.track.x + 5.0, b.track.height - 3.0));
        assert!((a.scroll.1 - a.view_height()).abs() < 0.1);
        // The right button does nothing there.
        let _ = a.update(Msg::Context(b.slider.center()));
        assert!(a.selected.is_empty() && a.crosshair.is_none() && a.menu.is_none());
    }

    #[test]
    fn dragging_over_the_edge_goes_on() {
        let mut a = app("pull", 60);
        a.scroll.1 = 0.0;
        let left = a.page_left();
        let _ = a.update(Msg::Press(Point::new(left + 700.0, 100.0), NONE));
        let below = Point::new(left + 60.0, a.sheet_height() + 30.0);
        let _ = a.update(Msg::Drag(below));
        assert!(a.pulls());
        for _ in 0..200 {
            let _ = a.update(Msg::Pull);
        }
        assert!(a.scroll.1 > 1500.0);
        let _ = a.update(Msg::Release(below, NONE));
        assert!(!a.pulls() && a.selected.len() > 20, "{}", a.selected.len());
        // Only while something is held, and not beyond the end.
        let there = a.scroll.1;
        let _ = a.update(Msg::Pull);
        assert_eq!(a.scroll.1, there);
    }

    #[test]
    fn a_smaller_window_keeps_the_cursor() {
        let mut a = app("smaller", 60);
        a.scroll.1 = 0.0;
        a.crosshair = Some((25.0 * GRID, 28.0 * GRID));
        assert!(a.sees_spot());
        window(&mut a, (480.0, 400.0));
        assert!(a.sees_spot());
        // If it was elsewhere, the view stays there.
        a.scroll = (0.0, 2500.0);
        window(&mut a, (700.0, 500.0));
        assert!(!a.sees_spot() && a.scroll.1 == 2500.0);
    }

    /// Every button of every tab can be reached and is inside of the window.
    #[test]
    fn the_ribbon_and_the_bar_have_room_in_narrow_windows() {
        let mut a = app("narrow", 1);
        a.crosshair = Some((GRID, 9.0 * GRID));
        a.insert_plot();
        let plot = a.editing.as_ref().unwrap().region;
        let tabs =
            [Tab::Math, Tab::Functions, Tab::Matrices, Tab::Plots, Tab::Format, Tab::Document];
        for width in (480..1400).step_by(37) {
            window(&mut a, (width as f32, 600.0));
            let bar = a.tab_tips();
            for t in &bar {
                assert!(t.at.x > 0.0 && t.at.x < width as f32, "{width} {t:?}");
            }
            for tab in tabs {
                let _ = a.update(Msg::Tab(tab));
                assert_eq!(a.editing.as_ref().map(|e| e.region), Some(plot));
                let all = a.ribbon_view().2.len();
                let mut seen = std::collections::BTreeSet::new();
                for _ in 0..12 {
                    let tips = a.ribbon_view().2;
                    for t in tips.iter().filter(|t| t.seen) {
                        assert!(t.at.x > 0.0 && t.at.x < width as f32, "{width} {tab:?} {t:?}");
                        seen.insert(t.letter);
                    }
                    let _ = a.update(Msg::Groups(1));
                }
                assert_eq!(seen.len(), all, "{width} {tab:?}");
                for _ in 0..12 {
                    let _ = a.update(Msg::Groups(-1));
                }
                assert_eq!(a.group, 0);
            }
        }
    }

    /// Too large for a picture with all its pixels: drawn with fewer, not left out.
    #[test]
    fn large_regions_are_drawn_at_a_high_zoom() {
        let mut a = app("large", 0);
        a.insert_plot();
        let plot = a.editing.as_ref().unwrap().region;
        a.sheet.set_graph(plot, (1400.0, 1900.0));
        a.finish();
        a.crosshair = Some((0.0, 120.0 * GRID));
        a.new_text(true);
        a.write(&"Ein langer Text über mehrere Seiten. ".repeat(500));
        a.finish();
        let mut fits = vec![];
        for part in &a.sheet.parts {
            let r = a.raster(part, 8.0).unwrap();
            assert!(
                r.width * r.height < 1.2 * super::super::MOST_PIXELS,
                "{} {}",
                r.width,
                r.height
            );
            // It covers the same place.
            let off = (r.width / r.fit - part.width * 8.0).abs();
            assert!(off < 400.0, "{off}");
            fits.push(r.fit);
        }
        assert!(fits.len() == 2 && fits.iter().all(|f| *f < 1.0), "{fits:?}");
    }

    #[test]
    fn messages_stay_in_the_window() {
        let mut a = app("tips", 0);
        for size in SIZES {
            window(&mut a, size);
            let (w, h) = (a.view.width, a.sheet_height());
            for (x, y) in [(10.0, 20.0), (w - 30.0, h - 30.0), (w / 2.0, h - 5.0), (5.0, h + 40.0)]
            {
                let area = Rectangle::new(Point::new(x, y), Size::new(60.0, 24.0));
                let words = "Diese Variable ist nicht definiert. Prüfen Sie, ob sie über dieser Stelle steht.";
                let (at, text) = a.tip_place(area, words);
                let long = text.lines().map(|l| l.chars().count()).max().unwrap() as f32 * 7.0;
                let high = text.lines().count() as f32 * TIP_LINE;
                assert!(at.x >= 0.0 && at.x + long <= w, "{size:?} {at:?} {text}");
                assert!(at.y >= 0.0 && at.y + high <= h + 0.1, "{size:?} {at:?} {text}");
                assert_eq!(text.replace('\n', " "), words);
            }
        }
    }
}
