//! Headers and footers: into them and out again, the texts that fill themselves in, and drawing them
//! on every page. As recorded in Mathcad, see recordings, set 26.
use super::pen::Pen;
use super::{App, Focus, Raster};
use crate::sheet::Part;
use hypatia_model::{AutoKind, Zone};
use iced::advanced::image::{Handle, Image};
use iced::{Point, Rectangle, Size};
use std::time::{Duration, Instant};

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

impl App {
    /// The button "Kopfzeile" or "Fußzeile": into it on the page in view, or back to the sheet.
    pub(super) fn switch_zone(&mut self, zone: Zone) {
        if self.sheet.zone().0 == zone {
            return self.leave_zone();
        }
        let stride = self.sheet.body().height + crate::sheet::PAGE_GAP;
        let middle = self.scroll.1 + self.view_height() / 2.0;
        let page = ((middle / stride).floor().max(0.0) as usize).min(self.pages() - 1);
        self.enter_zone(zone, page);
        self.crosshair = Some(self.sheet.paper().first());
        // All of it.
        let band = self.sheet.body().band(zone);
        self.show_band(band);
    }

    fn enter_zone(&mut self, zone: Zone, page: usize) {
        self.finish();
        self.selected.clear();
        if self.sheet.zone().0 == Zone::Sheet {
            self.outside = self.crosshair;
        }
        self.crosshair = None;
        self.sheet.enter_zone(zone, page);
        let name = if zone == Zone::Header { "Kopfzeile" } else { "Fußzeile" };
        self.status = format!(
            "{name}, gleich auf jeder Seite.\nEsc oder ein Doppelklick ins Blatt beendet sie."
        );
    }

    /// Back to the sheet, with the crosshair where it was.
    pub(super) fn leave_zone(&mut self) {
        if self.sheet.zone().0 == Zone::Sheet {
            return;
        }
        self.finish();
        self.selected.clear();
        self.sheet.enter_zone(Zone::Sheet, 0);
        self.crosshair = self.outside.take();
        self.status.clear();
    }

    /// For undo: where a step was made.
    pub(super) fn go_to_zone(&mut self, (zone, page): (Zone, usize)) {
        match (self.sheet.zone(), zone) {
            (now, _) if now == (zone, page) => {}
            (_, Zone::Sheet) => self.leave_zone(),
            _ => self.enter_zone(zone, page.min(self.pages() - 1)),
        }
    }

    /// Esc with nothing being edited leaves a header or footer (in Mathcad it does nothing).
    pub(super) fn leave_with_escape(&mut self) -> bool {
        let busy = self.editing.is_some()
            || self.writing.is_some()
            || self.framed.is_some()
            || !self.selected.is_empty();
        if busy || self.sheet.zone().0 == Zone::Sheet {
            return false;
        }
        self.leave_zone();
        true
    }

    /// Whether to say that headers and footers cannot have these.
    pub(super) fn not_in_zones(&mut self, what: &str) -> bool {
        let there = self.sheet.zone().0 != Zone::Sheet;
        if there {
            self.status = format!("{what} gehen nur im Blatt.");
        }
        there
    }

    /// The header or footer at a point of the window.
    fn zone_at(&self, p: Point) -> Option<(Zone, usize)> {
        let paper = self.sheet.body();
        let x = (p.x - self.page_left()) / self.zoom;
        let at = paper.zone_at(p.y / self.zoom + self.scroll.1)?;
        ((0.0..=paper.width).contains(&x) && at.1 < self.pages()).then_some(at)
    }

    /// Whether a header or footer is being edited, and this point is not in it.
    pub(super) fn outside_zone(&self, p: Point) -> bool {
        let now = self.sheet.zone();
        now.0 != Zone::Sheet && self.zone_at(p) != Some(now)
    }

    /// A press outside of what is being edited: the second one of a double click goes there. Returns
    /// whether the press is dealt with.
    pub(super) fn press_elsewhere(&mut self, p: Point) -> bool {
        let last = self.last_press.replace((Instant::now(), p));
        let double = last.is_some_and(|(t, q)| {
            t.elapsed() < DOUBLE_CLICK && (p.x - q.x).abs() < 4.0 && (p.y - q.y).abs() < 4.0
        });
        let (now, there) = (self.sheet.zone(), self.zone_at(p));
        if double && there.is_some_and(|t| t != now) || double && self.outside_zone(p) {
            self.last_press = None;
            self.drag = None;
            match there {
                Some((zone, page)) => self.enter_zone(zone, page),
                None => self.leave_zone(),
            }
            let (x, y) = self.to_page(p);
            self.crosshair = Some(self.sheet.paper().snap(x, y));
            return true;
        }
        self.outside_zone(p)
    }

    /// A button for a page number, date or name: a new text at the crosshair, or behind the one that
    /// was clicked. One that is there already gets the new form instead (in Mathcad the old one has to
    /// be removed first); the same one again takes it away.
    pub(super) fn put_auto(&mut self, kind: AutoKind) {
        if let Some(region) = self.sheet.auto_like(kind) {
            if self.sheet.auto(region) == Some(kind) {
                return self.remove_auto(kind);
            }
            let focus = self.place();
            self.remember(focus);
            self.finish();
            // Leaving an empty region may have moved it up.
            if let Some(region) = self.sheet.auto_like(kind) {
                self.sheet.set_auto(region, kind);
                self.frame_picture(region);
            }
        } else {
            if self.framed.is_some() {
                self.leave_frame(1.0, 0.0);
            }
            let Some((left, top)) = self.crosshair else { return };
            self.remember(Focus::Crosshair((left, top)));
            let region = self.sheet.add_auto(left, top, kind);
            self.frame_picture(region);
        }
        self.changed = true;
        self.prune();
    }

    pub(super) fn remove_auto(&mut self, kind: AutoKind) {
        let Some(region) = self.sheet.auto_like(kind) else { return };
        let id = self.sheet.worksheet.regions.get(region).map(|r| r.id);
        self.finish();
        let regions = &self.sheet.worksheet.regions;
        if let Some(region) = regions.iter().position(|r| Some(r.id) == id) {
            self.selected = vec![region];
            self.delete_selected();
        }
    }

    /// The room of the header or footer being edited, from the corner of its page, in logical pixels.
    pub(super) fn zone_area(&self, zoom: f32) -> Rectangle {
        let paper = self.sheet.paper();
        let size = Size::new(paper.room(), paper.strip());
        Rectangle::new(Point::new(paper.left, paper.top), size) * zoom
    }

    /// A part of a header or footer on page `n`, whose corner is at `corner`. What does not fit between
    /// the paper's edges and the margin is cut off.
    pub(super) fn draw_in_zone(
        &self,
        frame: &mut Pen,
        p: &Part,
        n: usize,
        pages: usize,
        corner: Point,
    ) {
        let paper = self.sheet.body();
        let own =
            if (p.zone, n) == self.sheet.zone() { None } else { p.on_page(&self.sheet, n, pages) };
        let p = own.as_ref().unwrap_or(p);
        let Some(r) = self.raster(p, self.zoom * self.dpi) else { return };
        // In whole device pixels.
        let px = |v: f32| (v * self.dpi).round();
        let (x, y) = (px(corner.x + p.x * self.zoom), px(corner.y + p.y * self.zoom));
        let (x, y) = (x + (r.offset.0 / r.fit).round(), y + (r.offset.1 / r.fit).round());
        let page_y = -self.scroll.1 * self.zoom
            + n as f32 * (paper.height + crate::sheet::PAGE_GAP) * self.zoom;
        let [top, bottom] = paper.band(p.zone).map(|v| px(page_y + v * self.zoom));
        let sides = [0.0, paper.width].map(|v| px(self.page_left() + v * self.zoom));
        let cut = |v: f32, most: f32| v.clamp(0.0, most) as usize;
        let cut = |v: f32, most: f32| cut(v * r.fit, most);
        let columns = cut(sides[0] - x, r.width)..cut(sides[1] - x, r.width);
        let rows = cut(top - y, r.height)..cut(bottom - y, r.height);
        if columns.is_empty() || rows.is_empty() {
            return;
        }
        let on_screen = |v: usize| v as f32 / r.fit;
        let at = Point::new(
            (x + on_screen(columns.start)) / self.dpi,
            (y + on_screen(rows.start)) / self.dpi,
        );
        let size = Size::new(on_screen(columns.len()) / self.dpi, on_screen(rows.len()) / self.dpi);
        let image = Image::new(cut_out(&r, columns, rows));
        frame.draw_image(Rectangle::new(at, size), image.filter_method(r.filter()).snap(true));
    }
}

/// Some columns and rows of a drawn region.
pub(super) fn cut_out(
    r: &Raster,
    columns: std::ops::Range<usize>,
    rows: std::ops::Range<usize>,
) -> Handle {
    let width = r.width as usize;
    if columns.len() == width && rows.len() == r.height as usize {
        return r.handle.clone();
    }
    let key = [columns.start, columns.end, rows.start, rows.end];
    if let Some(cut) = r.cuts.borrow().get(&key) {
        return cut.clone();
    }
    let Handle::Rgba { pixels, .. } = &r.handle else { return r.handle.clone() };
    let (w, h) = (columns.len() as u32, rows.len() as u32);
    let mut cut = Vec::with_capacity(columns.len() * rows.len() * 4);
    for row in rows {
        let start = row * width;
        cut.extend(&pixels[(start + columns.start) * 4..(start + columns.end) * 4]);
    }
    let cut = Handle::from_rgba(w, h, cut);
    let mut cuts = r.cuts.borrow_mut();
    // While it is dragged over an edge, each picture has another one.
    if cuts.len() >= 16 {
        cuts.clear();
    }
    cuts.insert(key, cut.clone());
    cut
}

#[cfg(test)]
mod tests {
    use super::super::Msg;
    use super::super::ribbon::Tool;
    use super::*;
    use crate::sheet::{GRID, Sheet};
    use hypatia_edit::Command;
    use hypatia_model::Content;
    use iced::keyboard::{Modifiers, key::Named};
    use std::path::PathBuf;

    const PAGE_2: AutoKind = AutoKind::PageNumber(4);

    fn app(name: &str) -> (App, PathBuf) {
        let d = std::env::temp_dir().join(format!("hypatia-zones-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        (App::with_recovery(None, d.join("recovery.mcdx")).0, d)
    }

    fn typ(a: &mut App, s: &str) {
        a.edit(s.chars().map(Command::Char).collect());
    }

    fn formula(a: &mut App, row: f32, s: &str) {
        a.finish();
        a.crosshair = Some((0.0, row * GRID));
        typ(a, s);
        a.finish();
    }

    /// A press and release where a point of a page (from 0) is in the window.
    fn click(a: &mut App, page: usize, x: f32, y: f32) {
        let down = page as f32 * (a.sheet.body().height + crate::sheet::PAGE_GAP) + y;
        let p = Point::new(a.page_left() + x * a.zoom, (down - a.scroll.1) * a.zoom);
        let _ = a.update(Msg::Press(p, Modifiers::empty()));
        let _ = a.update(Msg::Release(p, Modifiers::empty()));
    }

    fn double(a: &mut App, page: usize, x: f32, y: f32) {
        a.last_press = None;
        click(a, page, x, y);
        click(a, page, x, y);
    }

    fn tool(a: &mut App, t: Tool) {
        let _ = a.update(Msg::Tool(t));
    }

    fn close(a: Option<(f32, f32)>, b: (f32, f32)) {
        let a = a.unwrap();
        assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05, "{a:?} is not {b:?}");
    }

    fn zone_of(a: &App, region: usize) -> Zone {
        a.sheet.worksheet.regions[region].frame.zone
    }

    #[test]
    fn in_and_out_with_buttons_double_clicks_and_escape() {
        let (mut a, _) = app("ways");
        a.crosshair = Some((2.0 * GRID, 3.0 * GRID));
        tool(&mut a, Tool::Zone(Zone::Header));
        assert_eq!(a.sheet.zone(), (Zone::Header, 0));
        assert_eq!(a.scroll.1, 0.0);
        close(a.crosshair, (0.0, GRID / 2.0));
        // The button again: back, and the crosshair is where it was.
        tool(&mut a, Tool::Zone(Zone::Header));
        assert_eq!(a.sheet.zone().0, Zone::Sheet);
        close(a.crosshair, (2.0 * GRID, 3.0 * GRID));
        double(&mut a, 0, 100.0, 40.0);
        assert_eq!(a.sheet.zone(), (Zone::Header, 0));
        close(a.crosshair, (4.5 * GRID, 1.5 * GRID));
        // A single click in the sheet does nothing, a double click goes there.
        a.last_press = None;
        click(&mut a, 0, 300.0, 300.0);
        assert_eq!(a.sheet.zone(), (Zone::Header, 0));
        close(a.crosshair, (4.5 * GRID, 1.5 * GRID));
        double(&mut a, 0, 300.0, 300.0);
        assert_eq!(a.sheet.zone().0, Zone::Sheet);
        let paper = a.sheet.body();
        close(a.crosshair, paper.snap(300.0, 300.0));
        // From one into the other.
        tool(&mut a, Tool::Zone(Zone::Footer));
        assert!(a.scroll.1 + a.view_height() >= paper.height - 1.0, "all of it is in view");
        tool(&mut a, Tool::Zone(Zone::Header));
        assert_eq!(a.sheet.zone().0, Zone::Header);
        typ(&mut a, "x");
        assert!(a.named(Named::Escape, Modifiers::empty()));
        assert_eq!(a.sheet.zone().0, Zone::Header, "first out of the formula");
        assert!(a.named(Named::Escape, Modifiers::empty()));
        assert_eq!(a.sheet.zone().0, Zone::Sheet);
    }

    #[test]
    fn regions_of_a_header_are_its_own() {
        let (mut a, _) = app("own");
        formula(&mut a, 3.0, "x:5");
        formula(&mut a, 5.0, "x=");
        tool(&mut a, Tool::Zone(Zone::Header));
        typ(&mut a, "x=");
        a.finish();
        assert_eq!(zone_of(&a, 2), Zone::Header);
        // Never calculated, but no error either; and nothing it defines is seen in the sheet.
        assert!(a.sheet.part_of(2).unwrap().error.is_none());
        a.crosshair = Some((10.0 * GRID, 1.5 * GRID));
        typ(&mut a, "x:7");
        a.finish();
        assert!(a.sheet.parts.iter().all(|p| p.error.is_none()));
        // Everything selected is what the header has.
        a.select_all();
        assert_eq!(a.selected, [2, 3]);
        // No plots, blocks and blank lines, but Enter goes down.
        a.selected.clear();
        a.crosshair = Some((0.0, GRID / 2.0));
        let n = a.sheet.worksheet.regions.len();
        typ(&mut a, "@");
        tool(&mut a, Tool::TextBlock);
        assert_eq!(a.sheet.worksheet.regions.len(), n);
        let places = a.sheet.places();
        a.crosshair = Some((0.0, GRID / 2.0));
        a.named(Named::Enter, Modifiers::empty());
        close(a.crosshair, (0.0, GRID));
        a.named(Named::Delete, Modifiers::empty());
        assert_eq!(a.sheet.places(), places);
        // Tab goes round in the header.
        a.next_region(false);
        assert_eq!(a.editing.as_ref().map(|e| e.region), Some(3));
        // A blank line in the sheet does not move the header.
        a.leave_zone();
        a.crosshair = Some((0.0, GRID));
        a.blank_line(true, false);
        let now = a.sheet.places();
        assert!(now[0] > places[0] && now[2..] == places[2..]);
        // The search does not look there, as in Mathcad.
        a.search.text = "x".into();
        assert_eq!(a.search.hits(&a.sheet.worksheet).len(), 2);
    }

    #[test]
    fn undo_is_one_history_and_goes_back_into_the_header() {
        let (mut a, _) = app("undo");
        tool(&mut a, Tool::Zone(Zone::Footer));
        tool(&mut a, Tool::Auto(PAGE_2));
        a.leave_zone();
        formula(&mut a, 3.0, "1+2=");
        while a.sheet.worksheet.regions.len() > 1 {
            a.undo_regions();
        }
        assert_eq!(a.sheet.zone().0, Zone::Sheet);
        a.undo_regions();
        assert_eq!(a.sheet.zone().0, Zone::Footer);
        assert!(a.sheet.worksheet.regions.is_empty());
        close(a.crosshair, (0.0, GRID / 2.0));
    }

    #[test]
    fn page_numbers_dates_and_names() {
        let (mut a, _) = app("fields");
        assert!(!a.enabled(&Tool::Auto(PAGE_2)), "only in a header or footer");
        tool(&mut a, Tool::Zone(Zone::Header));
        tool(&mut a, Tool::Auto(PAGE_2));
        assert_eq!(a.framed, Some(0));
        // Another form replaces it, in the same place.
        let frame = a.sheet.worksheet.regions[0].frame;
        tool(&mut a, Tool::Auto(AutoKind::PageNumber(3)));
        assert_eq!(a.sheet.auto(0), Some(AutoKind::PageNumber(3)));
        assert_eq!(a.sheet.worksheet.regions[0].frame, frame);
        a.undo_regions();
        assert_eq!(a.sheet.auto(0), Some(PAGE_2));
        // The next one goes behind the one that is framed.
        a.frame_picture(0);
        tool(&mut a, Tool::Auto(AutoKind::DateSaved(2)));
        let f = a.sheet.worksheet.regions[1].frame;
        assert!(f.left > 50.0 && f.top == frame.top);
        // The same again takes it away, so does Entf.
        tool(&mut a, Tool::Auto(AutoKind::DateSaved(2)));
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        a.frame_picture(0);
        a.named(Named::Delete, Modifiers::empty());
        assert!(a.sheet.worksheet.regions.is_empty() && a.crosshair.is_some());
        a.undo_regions();
        // Copies only go where there is none, and never into the sheet.
        a.select_all();
        a.copy(false);
        a.selected.clear();
        a.crosshair = Some((GRID, GRID / 2.0));
        a.paste();
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        a.leave_zone();
        a.crosshair = Some((GRID, GRID));
        a.paste();
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        tool(&mut a, Tool::Zone(Zone::Footer));
        a.paste();
        assert_eq!((a.sheet.worksheet.regions.len(), zone_of(&a, 1)), (2, Zone::Footer));
    }

    #[test]
    fn what_is_moved_stays_in_the_header() {
        let (mut a, _) = app("moving");
        tool(&mut a, Tool::Zone(Zone::Header));
        tool(&mut a, Tool::Auto(AutoKind::FileName));
        let area = a.sheet.worksheet.settings.page.zone(Zone::Header).unwrap();
        let frame = |a: &App| a.sheet.worksheet.regions[0].frame;
        a.sheet.move_regions(&[0], 5000.0, 5000.0);
        assert!((frame(&a).left - area.width).abs() < 1e-6);
        assert!((frame(&a).top - area.height).abs() < 1e-6);
        // And back.
        a.sheet.move_regions(&[0], -5000.0, -GRID);
        assert_eq!(frame(&a).left, 0.0);
        let rows = frame(&a).top / area.grid;
        assert!((rows - rows.round()).abs() < 1e-6, "{rows}");
    }

    /// Dark pixels in a part of a page, given in page units.
    fn ink(p: &hypatia_render::Pixmap, [left, top, right, bottom]: [f32; 4]) -> Vec<usize> {
        let w = p.width() as usize;
        let dark = |i: &usize| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let c = p.pixels()[*i];
            x >= left && x < right && y >= top && y < bottom && c.red() < 100
        };
        (0..p.pixels().len()).filter(dark).collect()
    }

    #[test]
    fn every_page_has_its_own_number_also_in_the_pdf() {
        let (mut a, dir) = app("pages");
        let page = a.sheet.body();
        let rows = (page.strip() / GRID).floor();
        for n in 0..3 {
            formula(&mut a, n as f32 * rows + 4.0, "1+2=");
        }
        tool(&mut a, Tool::Zone(Zone::Footer));
        tool(&mut a, Tool::Auto(PAGE_2));
        a.leave_zone();
        assert_eq!(a.sheet.page_count(), 3);
        let file = dir.join("a.mcdx");
        a.save_to(file.clone());
        let sheet = Sheet::open(&file).unwrap();
        let all: Vec<_> =
            (0..3).map(|i| crate::sheet::page_image(&sheet, i, 3, 1.0).unwrap()).collect();
        let foot = [0.0, page.height - page.bottom(), page.width, page.height];
        let numbers: Vec<_> = all.iter().map(|p| ink(p, foot)).collect();
        assert!(
            numbers.iter().all(|n| n.len() > 50),
            "{:?}",
            numbers.iter().map(Vec::len).collect::<Vec<_>>()
        );
        assert!(numbers[0] != numbers[1] && numbers[1] != numbers[2]);
        // Each formula is on its page, at the same height as on the first one but for part of a line.
        let first = |p| ink(p, [0.0, page.top, page.width, 300.0])[0] / page.width as usize;
        assert!(all.iter().all(|p| first(p).abs_diff(first(&all[0])) <= GRID as usize));
        let pdf = crate::pdf::export(&sheet).unwrap();
        assert!(String::from_utf8_lossy(&pdf).contains("/Count 3"));
        // As written in the file: the first page.
        let Content::Auto(f) = &sheet.worksheet.regions[3].content else { panic!() };
        assert_eq!(f.shown, "Seite 1 von 3");
    }

    #[test]
    fn a_header_is_cut_off_at_the_margin() {
        let (mut a, _) = app("cut");
        tool(&mut a, Tool::Zone(Zone::Header));
        a.crosshair = Some((0.0, 75.6));
        typ(&mut a, "1/2/3/4/5");
        a.finish();
        let paper = a.sheet.body();
        let page = crate::sheet::page_image(&a.sheet, 0, 1, 1.0).unwrap();
        assert!(!ink(&page, [0.0, 0.0, paper.width, paper.top]).is_empty());
        assert!(ink(&page, [0.0, paper.top + 1.0, paper.width, paper.height]).is_empty());
    }

    #[test]
    fn the_file_name_is_the_one_it_was_saved_as() {
        let (mut a, dir) = app("name");
        tool(&mut a, Tool::Zone(Zone::Header));
        tool(&mut a, Tool::Auto(AutoKind::FileName));
        let file = dir.join("Zug.mcdx");
        a.save_to(file.clone());
        let sheet = Sheet::open(&file).unwrap();
        let Content::Auto(f) = &sheet.worksheet.regions[0].content else { panic!() };
        assert_eq!(f.shown, "Zug.mcdx");
        // As wide as Mathcad has it.
        a.save_to(dir.join("m.mcdx"));
        let width = a.sheet.parts[0].bounds().2;
        assert!((width - 57.217).abs() < 0.1, "{width}");
        a.save_to(file);
        // Not over what could not be written.
        a.save_to(dir.join("Zug.mcdx/b.mcdx"));
        assert_eq!(a.sheet.file().name, "Zug.mcdx");
    }
}
