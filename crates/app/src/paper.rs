//! The paper of the sheet, and of its headers and footers: where regions are drawn, and which places
//! the crosshair can take.
use hypatia_model::{Page, Zone};

/// The grey space between two pages on screen (Mathcad: 25 px at 130 %).
pub const PAGE_GAP: f32 = 19.2;

/// The worksheet's page for drawing: the same as `Page`, in single precision.
///
/// In the sheet, page coordinates count through all pages as if they were one strip. In a header or
/// footer they are those of a single page.
#[derive(Clone, Copy, Debug)]
pub struct Paper {
    pub width: f32,
    pub height: f32,
    /// Regions are placed relative to the left and top margin, or to the corner of the header or
    /// footer.
    pub left: f32,
    pub top: f32,
    right: f32,
    bottom: f32,
    /// Grid spacing.
    pub grid: f32,
    band: Option<Band>,
}

/// A header or footer.
#[derive(Clone, Copy, Debug)]
struct Band {
    /// The page it is seen on, from 0.
    page: usize,
    /// The last column and line of its grid.
    last: (f32, f32),
}

impl From<Page> for Paper {
    fn from(p: Page) -> Self {
        Self::of(&p, Zone::Sheet, 0)
    }
}

impl Paper {
    /// The paper of the sheet, or of a header or footer on a page.
    pub fn of(p: &Page, zone: Zone, page: usize) -> Self {
        let sheet = Self {
            width: p.width as f32,
            height: p.height as f32,
            left: p.left as f32,
            top: p.top as f32,
            right: p.right as f32,
            bottom: p.bottom as f32,
            grid: p.grid as f32,
            band: None,
        };
        let Some(a) = p.zone(zone) else { return sheet };
        let (right, low) = a.last();
        let band = Band { page, last: (right as f32, low as f32) };
        Self {
            left: a.left as f32,
            top: a.top as f32,
            right: (p.width - a.left - a.width) as f32,
            bottom: (p.height - a.top - a.height) as f32,
            grid: a.grid as f32,
            band: Some(band),
            ..sheet
        }
    }

    /// Between the left and the right margin.
    pub fn room(&self) -> f32 {
        self.width - self.left - self.right
    }

    /// The last line of the grid across, where the crosshair stops (recorded, set 37).
    fn last_column(&self) -> f32 {
        (self.room() / self.grid + 0.01).floor() * self.grid
    }

    /// The nearest place the crosshair can take, in region coordinates like all of these. In the sheet
    /// the first line is one below the margin; a header or footer ends at its sides, too.
    fn clamp(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (x, y) = match self.band {
            Some(b) => (x.clamp(0.0, b.last.0), y.clamp(0.0, b.last.1)),
            None => (x.clamp(0.0, self.last_column()), y.max(self.grid)),
        };
        // Not -0, which a click just left of the grid is rounded to: it would go into the file.
        (x + 0.0, y + 0.0)
    }

    /// Snap a page point to the grid and give it in region coordinates (left, baseline).
    pub fn snap(&self, x: f32, y: f32) -> (f32, f32) {
        let s = |v: f32| (v / self.grid).round() * self.grid;
        self.clamp((s(x - self.left), s(y - self.top)))
    }

    /// Where the crosshair starts.
    pub fn first(&self) -> (f32, f32) {
        self.clamp((0.0, self.grid))
    }

    /// The crosshair one cell further.
    pub fn step(&self, (x, y): (f32, f32), dx: f32, dy: f32) -> (f32, f32) {
        self.clamp((x + dx * self.grid, y + dy * self.grid))
    }

    /// The last line of the grid above `y`.
    pub fn line_before(&self, y: f32) -> f32 {
        self.clamp((0.0, ((y - 1.0) / self.grid).floor() * self.grid)).1
    }

    /// The first line of the grid below `y`.
    pub fn line_after(&self, y: f32) -> f32 {
        self.line_from(y + 1.0)
    }

    /// The same, or the one at `y`.
    pub fn line_from(&self, y: f32) -> f32 {
        self.clamp((0.0, (y / self.grid).ceil() * self.grid)).1
    }

    /// The first column beside what reaches from `x` to `to`, where the crosshair goes from it. `None`
    /// if there is none on the paper: then the cursor stays inside (recorded, set 37).
    pub fn column_beside(&self, x: f32, to: f32, right: bool) -> Option<f32> {
        let at = if right { (to + 1.0) / self.grid } else { (x - 1.0) / self.grid };
        let at = if right { at.ceil() } else { at.floor() } * self.grid;
        match self.band {
            Some(_) => Some(self.clamp((at, 0.0)).0),
            None => (-0.1..=self.last_column() + 0.1).contains(&at).then_some(at),
        }
    }

    pub fn bottom(&self) -> f32 {
        self.bottom
    }

    /// What one page holds between its margins; regions run on across a break as if the pages
    /// were one strip (recorded from Mathcad).
    pub fn strip(&self) -> f32 {
        self.height - self.top - self.bottom
    }

    /// How many pages a sheet that high has.
    pub fn pages(&self, height: f32) -> usize {
        (((height - self.top - self.bottom) / self.strip() - 0.001).ceil() as usize).max(1)
    }

    /// The page a baseline is on: one at the last grid line still belongs to the page above it.
    fn page_of(&self, y: f32) -> f32 {
        (((y - self.top) / self.strip() - 0.001).ceil() - 1.0).max(0.0)
    }

    /// The first and last page (from 0) that a vertical extent from `from` to `to` touches, in
    /// region coordinates.
    pub fn pages_spanned(&self, from: f32, to: f32) -> (usize, usize) {
        if let Some(b) = self.band {
            return (b.page, b.page);
        }
        let first = self.page_of(from) as usize;
        let last = (self.page_of(to) as usize).max(first);
        (first, last)
    }

    /// How far down the screen (page units) a baseline is pushed by the margins and the gaps of
    /// the pages before it.
    pub fn extra(&self, y: f32) -> f32 {
        match self.band {
            Some(b) => b.page as f32 * (self.height + PAGE_GAP),
            None => self.page_of(y) * (self.height + PAGE_GAP - self.strip()),
        }
    }

    /// Where a point of the strip is drawn.
    pub fn show(&self, y: f32) -> f32 {
        y + self.extra(y)
    }

    /// The point of the strip that a point on the drawn sheet stands for. The footer, the gap and
    /// the header belong to no region: they give the nearest line of the grid.
    pub fn unshow(&self, d: f32) -> f32 {
        let stride = self.height + PAGE_GAP;
        if let Some(b) = self.band {
            return (d - b.page as f32 * stride).clamp(0.0, self.height);
        }
        let n = (d / stride).floor().max(0.0);
        let local = (d - n * stride).clamp(self.top, self.top + self.strip());
        n * self.strip() + local
    }

    /// Whether regions taken at one height of the drawn sheet can be dropped at another. Recorded
    /// from Mathcad: not between the pages, and in a footer only if they come from a page
    /// below (they then go to the first line of the next page, as from a header).
    pub fn takes(&self, from: f32, to: f32) -> bool {
        let stride = self.height + PAGE_GAP;
        let page = |d: f32| (d / stride).floor().max(0.0);
        let local = to - page(to) * stride;
        let low = self.top + self.strip() + self.grid / 2.0;
        self.band.is_some() || local < low || local < self.height && page(from) > page(to)
    }

    /// The height of the drawn sheet with this many pages.
    pub fn drawn(&self, pages: usize) -> f32 {
        pages as f32 * (self.height + PAGE_GAP) - PAGE_GAP
    }

    /// Where the grid is drawn on a sheet so high: left, top, right, bottom in page units. Whole
    /// cells only.
    pub fn grid_area(&self, height: f32) -> [f32; 4] {
        let cells = |room: f32| (room / self.grid + 0.01).floor() * self.grid;
        let (w, h) = (cells(self.room()), cells(height - self.top - self.bottom));
        [self.left, self.top, self.left + w, self.top + h]
    }

    /// From the edge of the sheet's paper to its margin: nothing of a header or footer is seen outside
    /// of this. Top and bottom, on each page.
    pub fn band(&self, zone: Zone) -> [f32; 2] {
        match zone {
            Zone::Sheet => [self.top, self.height - self.bottom],
            Zone::Header => [0.0, self.top],
            Zone::Footer => [self.height - self.bottom, self.height],
        }
    }

    /// The page (from 0) and the header or footer at a point of the drawn sheet's height, if any.
    pub fn zone_at(&self, d: f32) -> Option<(Zone, usize)> {
        let stride = self.height + PAGE_GAP;
        let page = (d / stride).floor().max(0.0);
        let y = d - page * stride;
        let inside = |z: &Zone| {
            let [top, bottom] = self.band(*z);
            y >= top && y < bottom
        };
        let zone = [Zone::Header, Zone::Footer].into_iter().find(inside)?;
        Some((zone, page as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letter, a region taken on page 1 or 2 and dropped around the page break (recordings, set 31).
    #[test]
    fn nothing_is_dropped_between_the_pages() {
        let p = Paper::from(Page::default());
        let (end, next) = (p.top + p.strip(), p.height + PAGE_GAP);
        let (one, two) = (p.top + 100.0, next + p.top + 100.0);
        // On the grid, a little below it, and in the header of the next page.
        for to in [end - 5.0, end + 5.0, next + 20.0, next + p.top + 50.0] {
            assert!(p.takes(one, to) && p.takes(two, to), "{to}");
        }
        assert!(!p.takes(one, end + 15.0) && p.takes(two, end + 15.0));
        assert!(!p.takes(one, p.height + 5.0) && !p.takes(two, p.height + 5.0));
    }

    /// The arrow keys in a header, as recorded.
    #[test]
    fn the_crosshair_stays_in_a_header() {
        let p = Paper::of(&Page::default(), Zone::Header, 1);
        let near = |a: (f32, f32), b: (f32, f32)| {
            assert!((a.0 - b.0).abs() < 0.02 && (a.1 - b.1).abs() < 0.02, "{a:?} is not {b:?}");
        };
        let mut at = p.first();
        near(at, (0.0, 9.449));
        near(p.step(at, 0.0, -1.0), (0.0, 0.0));
        near(p.step((0.0, 0.0), 0.0, 1.0), (0.0, 9.449));
        near(p.step(at, -1.0, 0.0), at);
        for _ in 0..9 {
            at = p.step(at, 0.0, 1.0);
        }
        near(at, (0.0, 75.59));
        near(p.step(at, 0.0, -1.0), (0.0, 66.142));
        for _ in 0..90 {
            at = p.step(at, 1.0, 0.0);
        }
        near(at, (755.906, 75.59));
        near(p.snap(p.left + 40.0, p.top + 30.0), (37.795, 28.346));
        near(p.snap(p.left + 48.0, p.top + 20.0), (47.244, 18.898));
        near(p.snap(-50.0, -50.0), (0.0, 0.0));
        // It is drawn on its page.
        let stride = p.height + PAGE_GAP;
        assert_eq!(p.show(12.0), stride + 12.0);
        assert_eq!(p.unshow(stride + 12.0), 12.0);
        let sheet = Paper::from(Page::default());
        assert_eq!(sheet.zone_at(stride + 5.0), Some((Zone::Header, 1)));
        assert_eq!(sheet.zone_at(sheet.height - 5.0), Some((Zone::Footer, 0)));
        assert_eq!(sheet.zone_at(sheet.height + 5.0), None);
        assert_eq!(sheet.zone_at(sheet.top + 5.0), None);
    }
}
