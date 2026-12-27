//! Headers and footers: where they are on the page, and the texts in them that fill themselves in.
use crate::Page;

/// What a region's place is counted from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Zone {
    /// The worksheet itself, between the margins.
    #[default]
    Sheet,
    /// Above and below it, the same on every page.
    Header,
    Footer,
}

impl Zone {
    /// In the order in which regions are written and their results numbered.
    pub const ALL: [Zone; 3] = [Zone::Sheet, Zone::Header, Zone::Footer];
}

/// Where a header or footer can hold regions, in page units from the paper's upper left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneArea {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// Its grid, from its corner: half of the sheet's standard one, also if the sheet has a fine one.
    pub grid: f64,
}

impl ZoneArea {
    /// The last column and line of the grid: nothing is put further right or down.
    pub fn last(&self) -> (f64, f64) {
        let whole = |v: f64| (v / self.grid + 0.01).floor() * self.grid;
        (whole(self.width), whole(self.height))
    }
}

impl Page {
    /// The room of a header or footer (see the recordings): 5 mm from the sides of the
    /// paper and 2.5 mm from its edge and from the margin, on American paper 1/4 and 1/8 inch.
    /// Nothing for the worksheet itself.
    pub fn zone(&self, zone: Zone) -> Option<ZoneArea> {
        let mm = |v: f64| v * 96.0 / 25.4;
        let (side, edge, grid) =
            if self.inches { (24.0, 12.0, 9.6) } else { (mm(5.0), mm(2.5), mm(2.5)) };
        let (top, margin) = match zone {
            Zone::Sheet => return None,
            Zone::Header => (edge, self.top),
            Zone::Footer => (self.height - self.bottom + edge, self.bottom),
        };
        let height = (margin - 2.0 * edge).max(0.0);
        let width = (self.width - 2.0 * side).max(0.0);
        Some(ZoneArea { left: side, top, width, height, grid })
    }
}

/// A text in a header or footer that fills itself in.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoText {
    pub kind: AutoKind,
    /// Font and colours as in the file: the attributes of its `FlowDocument`, with a leading space.
    /// Empty for a new one.
    pub format: String,
    /// What it showed when the file was saved. Never shown: it is always filled in afresh.
    pub shown: String,
}

/// Page numbers, saving dates and names are the entries of [`PAGE_NUMBERS`] and [`DATES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoKind {
    PageNumber(usize),
    DateSaved(usize),
    FileName,
    FilePath,
}

/// Templates in the file, and Mathcad's menu: the first `#` is the page, the second how many there are.
/// Mathcad does not survive any other template.
pub const PAGE_NUMBERS: [(&str, &str); 8] = [
    ("@PageNo", "#"),
    ("Page_@PageNo", "Seite #"),
    ("p._@PageNo", "S. #"),
    ("@PageNo_of_@PagesTotal", "# von #"),
    ("Page_@PageNo_of_@PagesTotal", "Seite # von #"),
    ("-_@PageNo_-", "- # -"),
    ("(@PageNo)", "(#)"),
    ("@PageNo_(@PagesTotal)", "#(#)"),
];

/// The same for dates. Mathcad's menu calls the first two like the next two; here they have the names
/// of what they show.
pub const DATES: [(&str, &str); 7] = [
    ("mm_dd_yyyy", "mm.tt.jjjj"),
    ("mm_dd_yy", "mm.tt.jj"),
    ("dd_mm_yyyy", "tt.mm.jjjj"),
    ("dd_mm_yy", "tt.mm.jj"),
    ("yyyy_mm_dd", "jjjj-mm-tt"),
    ("System_Short", "Kurzes Systemdatum"),
    ("System_Long", "Langes Systemdatum"),
];

/// A day of the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Day {
    pub year: i32,
    /// From 1.
    pub month: u32,
    pub day: u32,
    /// From 0, Monday.
    pub weekday: u32,
}

/// What the texts are filled with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Filling {
    /// From 1.
    pub page: usize,
    pub pages: usize,
    /// When the file was saved.
    pub saved: Day,
    pub name: String,
    pub path: String,
}

impl AutoKind {
    pub fn text(&self, f: &Filling) -> String {
        match *self {
            Self::PageNumber(i) => {
                let pattern = PAGE_NUMBERS.get(i).map_or("#", |p| p.1);
                let page = pattern.replacen('#', &f.page.to_string(), 1);
                page.replacen('#', &f.pages.to_string(), 1)
            }
            Self::DateSaved(i) => {
                let Day { year, month, day, weekday } = f.saved;
                let short = year.rem_euclid(100);
                match i {
                    0 => format!("{month:02}.{day:02}.{year:04}"),
                    1 => format!("{month:02}.{day:02}.{short:02}"),
                    3 => format!("{day:02}.{month:02}.{short:02}"),
                    4 => format!("{year:04}-{month:02}-{day:02}"),
                    6 => {
                        let name = |all: &[&'static str], i: u32| {
                            all.get(i as usize).copied().unwrap_or("")
                        };
                        let (weekday, month) =
                            (name(&WEEKDAYS, weekday), name(&MONTHS, month.wrapping_sub(1)));
                        format!("{weekday}, {day}. {month} {year}")
                    }
                    _ => format!("{day:02}.{month:02}.{year:04}"),
                }
            }
            Self::FileName => f.name.clone(),
            Self::FilePath => f.path.clone(),
        }
    }

    /// Whether both are page numbers, both dates, ...: a header or footer has only one of each.
    pub fn is_like(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

const WEEKDAYS: [&str; 7] =
    ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
const MONTHS: [&str; 12] = [
    "Jänner",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// As recorded from Mathcad.
    #[test]
    fn texts_are_filled_in() {
        let saved = Day { year: 2026, month: 12, day: 24, weekday: 3 };
        let f =
            Filling { page: 2, pages: 5, saved, name: "a.mcdx".into(), path: "/x/a.mcdx".into() };
        let pages: Vec<_> = (0..8).map(|i| AutoKind::PageNumber(i).text(&f)).collect();
        assert_eq!(
            pages,
            ["2", "Seite 2", "S. 2", "2 von 5", "Seite 2 von 5", "- 2 -", "(2)", "2(5)"]
        );
        let dates: Vec<_> = (0..7).map(|i| AutoKind::DateSaved(i).text(&f)).collect();
        assert_eq!(
            dates,
            [
                "12.24.2026",
                "12.24.26",
                "24.12.2026",
                "24.12.26",
                "2026-12-24",
                "24.12.2026",
                "Donnerstag, 24. Dezember 2026"
            ]
        );
        assert_eq!(AutoKind::FileName.text(&f), "a.mcdx");
        assert_eq!(AutoKind::FilePath.text(&f), "/x/a.mcdx");
        assert!(AutoKind::PageNumber(1).is_like(&AutoKind::PageNumber(2)));
        assert!(!AutoKind::FileName.is_like(&AutoKind::FilePath));
    }

    /// The rectangles measured in Mathcad, to a pixel.
    #[test]
    fn zones_are_where_mathcad_has_them() {
        let page = Page::default();
        let is = |a: f64, b: f64| assert!((a - b).abs() < 0.6, "{a} instead of {b}");
        assert_eq!(page.zone(Zone::Sheet), None);
        let h = page.zone(Zone::Header).unwrap();
        for (a, b) in
            [(h.left, 18.9), (h.top, 9.45), (h.width, 755.9), (h.height, 75.6), (h.grid, 9.45)]
        {
            is(a, b);
        }
        let f = page.zone(Zone::Footer).unwrap();
        is(f.top, page.height - page.bottom + 9.45);
        is(f.height, 75.6);
        let letter = Page {
            width: 816.0,
            height: 1056.0,
            top: 96.0,
            bottom: 96.0,
            inches: true,
            grid: 19.2,
            ..page
        };
        let h = letter.zone(Zone::Header).unwrap();
        for (a, b) in
            [(h.left, 24.0), (h.top, 12.0), (h.width, 768.0), (h.height, 72.0), (h.grid, 9.6)]
        {
            is(a, b);
        }
        // Seven and a half cells high.
        assert_eq!(h.last(), (768.0, 67.2));
        // No margin, no room.
        assert_eq!(Page { top: 0.0, ..page }.zone(Zone::Header).unwrap().height, 0.0);
    }
}
