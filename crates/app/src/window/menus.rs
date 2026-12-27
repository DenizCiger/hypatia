//! The open menu over the sheet: those of the ribbon and the status bar, and the ones of the right mouse
//! button. Every menu is a list of blocks, so that mouse and keyboard go through all of them alike.
use super::ribbon::{
    COLORS, Face, Menu, Places, STYLES, Tool, Weight, flat, line_name, symbol_name,
};
use super::{App, Msg, bar};
use hypatia_edit::Command;
use hypatia_model::{LINE_WEIGHTS, LineStyle, POINT_COUNTS, Symbol};
use iced::keyboard::{Modifiers, key::Named};
use iced::widget::{
    Space, button, column, container, mouse_area, opaque, pin, rich_text, row, scrollable, span,
    text,
};
use iced::{Center, Color, Element, Fill, Point};

/// Height of a title, and of the line between two groups of entries.
const TITLE: f32 = 18.0;
const LINE: f32 = 7.0;
const PADDING: f32 = 5.0;
const SCROLLED: &str = "menu";

pub enum Look {
    Picture(Face),
    Words(String),
    /// With an icon, the key that does the same, and the letter that picks it in the open menu.
    Line(&'static str, &'static str, &'static str, char),
    /// Something to switch on and off, with a check mark.
    Check(&'static str),
    Color(u32),
    /// A place in the grid of "Matrix einfügen".
    Cell,
}

pub struct Entry {
    look: Look,
    pub msg: Msg,
    pub on: bool,
    marked: bool,
}

pub struct Block {
    title: Option<&'static str>,
    across: usize,
    cell: (f32, f32),
    pub entries: Vec<Entry>,
}

impl Block {
    fn new(across: usize, cell: (f32, f32), entries: Vec<Entry>) -> Self {
        Self { title: None, across, cell, entries }
    }

    fn head(&self, first: bool) -> f32 {
        match self.title {
            Some(_) => TITLE,
            None if first => 0.0,
            None => LINE,
        }
    }

    fn height(&self, first: bool) -> f32 {
        self.head(first) + self.entries.len().div_ceil(self.across) as f32 * self.cell.1
    }
}

fn size(blocks: &[Block]) -> (f32, f32) {
    let w = blocks.iter().map(|b| b.across as f32 * b.cell.0).fold(0.0, f32::max);
    (w, blocks.iter().enumerate().map(|(i, b)| b.height(i == 0)).sum())
}

/// Where the entries are, from the corner of the menu's inside: left, top, and the row in the menu.
fn cells(blocks: &[Block]) -> Vec<(f32, f32, usize)> {
    let (mut all, mut top, mut rows) = (vec![], 0.0, 0);
    for (n, b) in blocks.iter().enumerate() {
        top += b.head(n == 0);
        for i in 0..b.entries.len() {
            let (r, c) = (i / b.across, i % b.across);
            all.push((c as f32 * b.cell.0, top + r as f32 * b.cell.1, rows + r));
        }
        let n = b.entries.len().div_ceil(b.across);
        top += n as f32 * b.cell.1;
        rows += n;
    }
    all
}

impl App {
    fn entry(&self, look: Look, tool: Tool, marked: bool) -> Entry {
        Entry { look, on: self.enabled(&tool), msg: Msg::Tool(tool), marked }
    }

    /// What is in a menu.
    pub(super) fn blocks(&self, menu: Menu) -> Vec<Block> {
        let lines = |lines: Vec<(&'static str, &'static str, &'static str, char, Tool)>| {
            let entry = |(icon, label, keys, c, tool)| {
                self.entry(Look::Line(icon, label, keys, c), tool, false)
            };
            Block::new(1, (270.0, 23.0), lines.into_iter().map(entry).collect())
        };
        let words = |w: f32, all: Vec<(String, Tool, bool)>| {
            let entry = |(s, tool, marked)| self.entry(Look::Words(s), tool, marked);
            vec![Block::new(1, (w, 21.0), all.into_iter().map(entry).collect())]
        };
        let cut = || {
            vec![
                ("cut", "Ausschneiden", "Strg+X", 'c', Tool::Cut),
                ("copy", "Kopieren", "Strg+C", 'k', Tool::Copy),
            ]
        };
        match menu {
            // In the order of Mathcad's.
            Menu::Paper => vec![
                lines(vec![("paste", "Einfügen", "Strg+V", 'e', Tool::Paste)]),
                lines(vec![
                    ("text-block", "Textblock einfügen", "Strg+Umschalt+T", 'b', Tool::TextBlock),
                    ("text", "Textfeld einfügen", "Strg+T", 't', Tool::Text),
                    ("picture", "Bild einfügen", "Strg+Umschalt+B", 'b', Tool::Picture),
                ]),
                lines(vec![("plot", "x-y-Diagramm einfügen", "Strg+2", 'x', Tool::Plot)]),
                lines(vec![
                    ("line-insert", "Abstand hinzufügen", "Eingabe", 'a', Tool::BlankLine(true)),
                    ("line-remove", "Abstand entfernen", "Entf", 't', Tool::BlankLine(false)),
                ]),
            ],
            Menu::Regions => {
                let mut all = cut();
                all.push(("delete-region", "Löschen", "Entf", 'l', Tool::DeleteRegion));
                vec![lines(all)]
            }
            Menu::InText => {
                let mut all = cut();
                all.push(("paste", "Einfügen", "Strg+V", 'e', Tool::Paste));
                vec![lines(all)]
            }
            Menu::Style | Menu::Precision => {
                let now = self.format_now();
                let all = if menu == Menu::Style {
                    let marked = |s| now.is_some_and(|n| n.0 == s);
                    STYLES.map(|(s, n)| (n.to_owned(), Tool::Style(s), marked(s))).into()
                } else {
                    let marked = |p| now.is_some_and(|n| n.1 == p);
                    (0..=15)
                        .map(|p| (Places(p).to_string(), Tool::Precision(p), marked(p)))
                        .collect()
                };
                words(200.0, all)
            }
            Menu::Symbol | Menu::Line | Menu::Weight | Menu::Points => {
                let now = self.current_style();
                let now = now.as_ref();
                let all = match menu {
                    Menu::Symbol => Symbol::ALL
                        .map(|(s, _)| {
                            let marked = now.is_some_and(|n| n.symbol == s);
                            (symbol_name(s).to_owned(), Tool::Symbol(s), marked)
                        })
                        .into(),
                    Menu::Line => LineStyle::ALL
                        .map(|(l, _)| {
                            let marked = now.is_some_and(|n| n.line == l);
                            (line_name(l).to_owned(), Tool::Line(l), marked)
                        })
                        .into(),
                    Menu::Weight => LINE_WEIGHTS
                        .iter()
                        .map(|w| {
                            let marked = now.is_some_and(|n| n.weight == *w);
                            (Weight(*w).to_string(), Tool::Weight(*w), marked)
                        })
                        .collect(),
                    _ => POINT_COUNTS
                        .iter()
                        .map(|n| (n.to_string(), Tool::Points(*n), self.points() == Some(*n)))
                        .collect(),
                };
                words(if matches!(menu, Menu::Symbol | Menu::Line) { 140.0 } else { 70.0 }, all)
            }
            Menu::Colors => {
                let now = self.current_style().map(|s| hypatia_render::rgb(&s.color));
                let entry = |i: usize| {
                    let c = COLORS[i % 10][i / 10];
                    let own = ((c >> 16) as u8, (c >> 8) as u8, c as u8);
                    self.entry(Look::Color(c), Tool::Color(c), now == Some(own))
                };
                vec![Block::new(10, (22.0, 20.0), (0..60).map(entry).collect())]
            }
            Menu::NewMatrix => {
                let entry = |i: usize| {
                    let c = Command::MatrixOf(i / bar::PLACES + 1, i % bar::PLACES + 1);
                    self.entry(Look::Cell, Tool::Math(c), false)
                };
                let all = (0..bar::PLACES * bar::PLACES).map(entry).collect();
                vec![Block::new(bar::PLACES, (bar::CELL, bar::CELL), all)]
            }
            Menu::Search => {
                let s = &self.search;
                let entry = |(label, marked, c)| Entry {
                    look: Look::Check(label),
                    msg: Msg::Choose(c),
                    on: true,
                    marked,
                };
                let all = [
                    ("In Gleichungen suchen", s.in_math, bar::Choice::InMath),
                    ("Im Text suchen", s.in_text, bar::Choice::InText),
                    ("Groß-/Kleinschreibung", s.case, bar::Choice::Case),
                    ("Nur ganze Wörter", s.whole, bar::Choice::Whole),
                ];
                vec![Block::new(1, (170.0, 23.0), all.map(entry).into())]
            }
            Menu::Axes | Menu::Markers => {
                let entry = |(label, tool): (&'static str, Tool)| {
                    let marked = self.is_on(&tool) == Some(true);
                    self.entry(Look::Words(label.into()), tool, marked)
                };
                let all = super::ribbon::plot_entries(menu).into_iter().map(entry).collect();
                vec![Block::new(1, (210.0, 23.0), all)]
            }
            Menu::PageNumber | Menu::SavedDate | Menu::FileName => {
                let entry = |(label, tool): (&'static str, Tool)| {
                    // The one that is there is marked; choosing it again takes it away.
                    let marked = matches!(tool, Tool::Auto(k)
                        if self.sheet.auto_like(k).and_then(|r| self.sheet.auto(r)) == Some(k));
                    self.entry(Look::Words(label.into()), tool, marked)
                };
                let all = super::ribbon::auto_entries(menu).into_iter().map(entry).collect();
                vec![Block::new(1, (190.0, 23.0), all)]
            }
            _ => {
                let signs = matches!(
                    menu,
                    Menu::Operators | Menu::Symbols | Menu::Constants | Menu::MatrixOperators
                );
                let cell = if signs { (48.0, 27.0) } else { (86.0, 22.0) };
                let block = |(title, entries): super::ribbon::Section| Block {
                    title: Some(title),
                    across: 5,
                    cell,
                    entries: (entries.into_iter())
                        .map(|(face, tool)| self.entry(Look::Picture(face), tool, false))
                        .collect(),
                };
                super::ribbon::sections(menu).into_iter().map(block).collect()
            }
        }
    }

    /// How many points the curves of the current expression have.
    pub(super) fn points(&self) -> Option<u32> {
        let (region, x_axis, i) = self.current_name()?;
        let p = self.sheet.plot(region)?;
        Some(p.traces.get(p.traces_of(x_axis, i).start)?.points)
    }

    /// Open a menu, or close the open one. In a list the entry that holds now is picked out.
    pub(super) fn open_menu(&mut self, menu: Option<Menu>) {
        self.menu = menu;
        let list = matches!(
            menu,
            Some(
                Menu::Style
                    | Menu::Precision
                    | Menu::Symbol
                    | Menu::Line
                    | Menu::Weight
                    | Menu::Points
                    | Menu::Colors
            )
        );
        self.picked = menu
            .filter(|_| list)
            .and_then(|m| self.blocks(m).iter().flat_map(|b| &b.entries).position(|e| e.marked));
    }

    /// A key while a menu is open. Returns whether it was used; else the menu is closed.
    pub(super) fn menu_key(&mut self, menu: Menu, n: Named, mods: Modifiers) -> bool {
        let blocks = self.blocks(menu);
        let on: Vec<bool> = blocks.iter().flat_map(|b| &b.entries).map(|e| e.on).collect();
        let cells = cells(&blocks);
        let all = on.len();
        // Forward or back to the next that is not grey, and round.
        let along = |from: Option<usize>, back: bool| {
            let step = |i: usize| if back { (i + all - 1) % all } else { (i + 1) % all };
            let start = from.map_or(if back { all.checked_sub(1) } else { Some(0) }, |i| {
                (all > 0).then(|| step(i))
            });
            std::iter::successors(start, |i| Some(step(*i))).take(all).find(|i| on[*i])
        };
        let across = |from: usize, back: bool| {
            let (x, _, row) = cells[from];
            let rows = cells.last().map_or(0, |c| c.2) + 1;
            (1..=rows).find_map(|k| {
                let row = if back { row + rows - k } else { row + k } % rows;
                // The nearest one there.
                let there = (0..all).filter(|i| cells[*i].2 == row && on[*i]);
                there.min_by(|a, b| (cells[*a].0 - x).abs().total_cmp(&(cells[*b].0 - x).abs()))
            })
        };
        let next = match n {
            Named::ArrowDown | Named::ArrowUp => match self.picked {
                Some(i) => across(i, n == Named::ArrowUp),
                None => along(None, n == Named::ArrowUp),
            },
            Named::ArrowRight | Named::ArrowLeft => along(self.picked, n == Named::ArrowLeft),
            Named::Tab => along(self.picked, mods.shift()),
            Named::Home => along(None, false),
            Named::End => along(None, true),
            Named::Enter | Named::Space => {
                let mut entries = blocks.into_iter().flat_map(|b| b.entries);
                match self.picked.and_then(|i| entries.nth(i)) {
                    Some(e) => self.pick(e),
                    None => self.menu = None,
                }
                return true;
            }
            Named::Escape => {
                self.menu = None;
                if std::mem::take(&mut self.by_letter) {
                    self.tips = Some(Tips::Buttons);
                }
                return true;
            }
            Named::Shift | Named::Control | Named::Alt | Named::AltGraph | Named::Super => {
                return true;
            }
            _ => {
                self.menu = None;
                return false;
            }
        };
        self.picked = next;
        self.show_picked(&blocks, &cells);
        true
    }

    /// Scroll a long menu so that the picked entry is in its middle.
    fn show_picked(&mut self, blocks: &[Block], cells: &[(f32, f32, usize)]) {
        let Some((_, top, _)) = self.picked.and_then(|i| cells.get(i)) else { return };
        let room = self.menu_room();
        if size(blocks).1 > room {
            let y = (top - room / 2.0).max(0.0);
            let to = scrollable::AbsoluteOffset { x: 0.0, y };
            self.later = Some(iced::widget::operation::scroll_to(SCROLLED, to));
        }
    }

    /// The underlined letter of an entry. Several with the same one take turns.
    pub(super) fn menu_letter(&mut self, menu: Menu, c: char) -> bool {
        let entries: Vec<Entry> = self.blocks(menu).into_iter().flat_map(|b| b.entries).collect();
        let c = c.to_lowercase().next().unwrap_or(c);
        let own = |e: &Entry| matches!(e.look, Look::Line(.., l) if l == c) && e.on;
        let with: Vec<usize> = (0..entries.len()).filter(|i| own(&entries[*i])).collect();
        match with[..] {
            // A menu with letters keeps those it does not know to itself.
            [] => entries.iter().any(|e| matches!(e.look, Look::Line(..))),
            [one] => {
                if let Some(e) = entries.into_iter().nth(one) {
                    self.pick(e);
                }
                true
            }
            _ => {
                let next = with.iter().find(|i| self.picked.is_none_or(|p| **i > p));
                self.picked = next.or(with.first()).copied();
                true
            }
        }
    }

    fn pick(&mut self, e: Entry) {
        if e.on {
            self.handle(e.msg);
        }
    }

    /// How high the inside of a menu can be.
    fn menu_room(&self) -> f32 {
        (self.sheet_height() - 20.0).max(80.0)
    }

    /// The corner of the open menu, in the window. `at`: where it belongs under the ribbon.
    fn menu_corner(&self, menu: Menu, blocks: &[Block], at: (f32, f32)) -> Point {
        let (w, h) = size(blocks);
        let h = h.min(self.menu_room()) + 2.0 * PADDING;
        let (x, y) = match menu {
            Menu::Search => (self.search_places().0, self.view.height - self.bar_height() - h),
            Menu::Paper | Menu::Regions | Menu::InText => {
                // Above the mouse where there is no room below it.
                let Point { x, y } = self.context;
                (x, if y + h > self.view.height && y > h { y - h } else { y })
            }
            _ => at,
        };
        let within = |v: f32, size: f32, room: f32| v.min(room - size).max(0.0);
        Point::new(within(x, w + 2.0 * PADDING, self.view.width), within(y, h, self.view.height))
    }

    /// The open menu over the sheet; a click beside it closes it.
    pub(super) fn menu_view(&self, menu: Menu, at: (f32, f32)) -> Element<'_, Msg> {
        let blocks = self.blocks(menu);
        let corner = self.menu_corner(menu, &blocks, at);
        let (w, h) = size(&blocks);
        let room = self.menu_room();
        let panel: Element<'_, Msg> = if menu == Menu::NewMatrix {
            let at = self.picked.map(|i| (i / bar::PLACES + 1, i % bar::PLACES + 1));
            bar::matrix_grid(at)
        } else {
            let (mut all, mut n) = (column![].width(w), 0);
            for (k, block) in blocks.into_iter().enumerate() {
                if let Some(title) = block.title {
                    let head = container(text(title).size(11)).padding([2, 4]);
                    all = all.push(head.width(Fill).height(TITLE).style(|_| container::Style {
                        background: Some(Color::from_rgb(0.92, 0.94, 0.97).into()),
                        ..Default::default()
                    }));
                } else if k > 0 {
                    let line =
                        container(Space::new().width(Fill).height(1)).style(|_| container::Style {
                            background: Some(Color::from_rgb(0.82, 0.84, 0.87).into()),
                            ..Default::default()
                        });
                    all = all.push(container(line).height(LINE).padding([3, 4]));
                }
                let (across, cell) = (block.across, block.cell);
                let mut entries = block.entries.into_iter().peekable();
                while entries.peek().is_some() {
                    let mut line = row![];
                    for e in entries.by_ref().take(across) {
                        line = line.push(self.entry_view(e, cell, self.picked == Some(n)));
                        n += 1;
                    }
                    all = all.push(line);
                }
            }
            if h > room {
                container(scrollable(all).id(SCROLLED)).height(room).into()
            } else {
                all.into()
            }
        };
        let panel = container(panel).padding(PADDING - 1.0).style(|_| container::Style {
            background: Some(Color::WHITE.into()),
            text_color: Some(Color::from_rgb(0.1, 0.1, 0.1)),
            border: iced::border::color(Color::from_rgb(0.55, 0.6, 0.66)).width(1.0),
            ..Default::default()
        });
        let away = mouse_area(Space::new().width(Fill).height(Fill)).on_press(Msg::Menu(None));
        // The ribbon stays free, so that another menu is one click away.
        let away = pin(away).y(if menu == Menu::Search { 0.0 } else { self.top() });
        iced::widget::stack![away, pin(opaque(panel)).x(corner.x).y(corner.y)].into()
    }

    fn entry_view(&self, e: Entry, (w, h): (f32, f32), picked: bool) -> Element<'static, Msg> {
        let grey = |on: bool| if on { 0.1 } else { 0.62 };
        let ink = Color::from_rgb(grey(e.on), grey(e.on), grey(e.on));
        let body: Element<'static, Msg> = match e.look {
            Look::Picture(face) => container(self.face(&face, 19.0, e.on)).center(Fill).into(),
            Look::Words(s) => container(text(s).size(12)).padding([0, 8]).center_y(Fill).into(),
            Look::Check(s) => {
                let mark = container(text(if e.marked { "✓" } else { "" }).size(12)).width(18);
                container(row![mark, text(s).size(12)]).padding([0, 6]).center_y(Fill).into()
            }
            Look::Line(icon, label, keys, letter) => {
                let at = label.to_lowercase().find(letter).unwrap_or(0);
                let end = at + label[at..].chars().next().map_or(0, char::len_utf8);
                let label = rich_text::<(), Msg, _, _>([
                    span(&label[..at]),
                    span(&label[at..end]).underline(true),
                    span(&label[end..]),
                ]);
                let line = row![
                    container(self.face(&Face::Icon(icon), 14.0, e.on)).width(24),
                    label.size(12).width(Fill),
                    text(keys).size(11).color(Color::from_rgb(0.5, 0.52, 0.56)),
                ];
                container(line.align_y(Center)).padding([0, 6]).center_y(Fill).into()
            }
            Look::Color(c) => {
                let (r, g, b) = ((c >> 16) as u8, (c >> 8) as u8, c as u8);
                let edge = if e.marked { Color::BLACK } else { Color::from_rgb(0.8, 0.8, 0.8) };
                let fill = container(Space::new().width(Fill).height(Fill)).style(move |_| {
                    container::Style {
                        background: Some(Color::from_rgb8(r, g, b).into()),
                        border: iced::border::color(edge).width(if edge == Color::BLACK {
                            2.0
                        } else {
                            1.0
                        }),
                        ..Default::default()
                    }
                });
                container(fill).padding(3).into()
            }
            Look::Cell => Space::new().into(),
        };
        let marked = e.marked && !matches!(e.msg, Msg::Choose(_));
        let b = button(body).padding(0).width(w).height(h);
        let b = b.on_press_maybe(e.on.then_some(e.msg)).style(move |theme, status| {
            let mut style = flat(marked)(theme, status);
            style.text_color = ink;
            if picked {
                style.border =
                    iced::border::color(Color::from_rgb(0.2, 0.42, 0.75)).width(1.0).rounded(3);
                style.background = Some(Color::from_rgb(0.83, 0.89, 0.96).into());
            }
            style
        });
        b.into()
    }

    /// The right mouse button at a point of the sheet's part of the window, as recorded (set 36).
    pub(super) fn context_menu(&mut self, p: Point) {
        self.menu = None;
        self.drag = None;
        if self.outside_zone(p) || self.on_bar(p) {
            return;
        }
        self.context = Point::new(p.x, p.y + self.top());
        let (x, y) = self.to_page(p);
        let part = self.sheet.hit(x, y);
        let hit = part.map(|p| p.region);
        let on_selected = hit.is_some_and(|r| self.selected.contains(&r));
        // Beside the grid of the page the selection stays, too.
        let beside = hit.is_none() && !self.selected.is_empty() && !self.on_grid(x);
        if on_selected || beside {
            return self.open_menu(Some(Menu::Regions));
        }
        let text = part.filter(|p| p.is_text && p.inner_at(x, y).is_none());
        if let (Some(part), Some(w)) = (text, &self.writing)
            && w.region == part.region
            && w.editor.range().contains(&part.text_at(x, y))
        {
            return self.open_menu(Some(Menu::InText));
        }
        // Else first as with the left button.
        self.mods = Modifiers::empty();
        self.selected.clear();
        self.click(p);
        if self.writing.is_some() {
            self.open_menu(Some(Menu::InText));
        } else if self.framed.is_some() {
            self.open_menu(Some(Menu::Regions));
        } else if self.editing.is_none() && self.crosshair.is_some() {
            self.open_menu(Some(Menu::Paper));
        }
    }

    fn on_grid(&self, x: f32) -> bool {
        let paper = self.sheet.paper();
        (paper.left..=paper.left + paper.room()).contains(&x)
    }

    /// The menu key and Umschalt+F10: the menu for what is there, where it is. In formulas there is none.
    pub(super) fn context_key(&mut self) {
        let part = |r: usize| self.sheet.part_of(r).map(|p| (p.x, p.y + p.height));
        let paper = self.sheet.paper();
        let (menu, at) = if let Some(w) = &self.writing {
            let caret = self.sheet.part_of(w.region);
            let caret = caret.and_then(|p| p.text_caret(w.editor.cursor(), w.line_end));
            (Menu::InText, caret.map(|(x, _, bottom)| (x, bottom)))
        } else if self.editing.is_some() {
            return;
        } else if let Some(region) = self.framed.or(self.selected.first().copied()) {
            (Menu::Regions, part(region))
        } else {
            let at = self.crosshair.map(|(x, y)| (x + paper.left, y + paper.top));
            (Menu::Paper, at)
        };
        let (width, height) = (self.view.width, self.view.height);
        // Out of view: in the middle.
        self.context = at
            .map(|(x, y)| {
                let y = (paper.show(y) - self.scroll.1) * self.zoom + self.top();
                Point::new(self.page_left() + x * self.zoom, y)
            })
            .filter(|p| {
                (0.0..width).contains(&p.x)
                    && (self.top()..height - self.bar_height()).contains(&p.y)
            })
            .unwrap_or_else(|| Point::new(width / 2.0, height / 2.0));
        self.open_menu(Some(menu));
    }

    /// For the comparison with Mathcad and the tests: every entry of the open menu with the middle of
    /// where it is in the window.
    pub(super) fn menu_places(&self, menu: Menu) -> Vec<(Msg, Point)> {
        let (_, at, _) = self.ribbon_view();
        let blocks = self.blocks(menu);
        let corner = self.menu_corner(menu, &blocks, at);
        let head = if menu == Menu::NewMatrix { bar::HEAD } else { 0.0 };
        let cells = cells(&blocks);
        let entries = blocks.into_iter().flat_map(|b| {
            let cell = b.cell;
            b.entries.into_iter().map(move |e| (e, cell))
        });
        entries
            .zip(cells)
            .map(|((e, (w, h)), (x, y, _))| {
                let at =
                    (corner.x + PADDING + x + w / 2.0, corner.y + PADDING + head + y + h / 2.0);
                (e.msg, Point::new(at.0, at.1))
            })
            .collect()
    }
}

/// The letters over the ribbon after Alt or F10.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tips {
    /// Of the tabs and the status bar.
    Tabs,
    /// Of the buttons in the open tab.
    Buttons,
}

/// A letter of them: the middle of what it belongs to, where it is drawn, and what it does.
#[derive(Debug, Clone)]
pub struct Tip {
    pub letter: char,
    pub at: Point,
    pub show: Point,
    pub msg: Msg,
    pub on: bool,
    /// Whether its button has room in the window.
    pub seen: bool,
}

impl App {
    /// The letters that can be typed now.
    pub(super) fn tips_now(&self) -> Vec<Tip> {
        let (_, _, buttons) = self.ribbon_view();
        match self.tips {
            None => vec![],
            Some(Tips::Buttons) => buttons.into_iter().filter(|t| t.letter != ' ').collect(),
            Some(Tips::Tabs) => self.tab_tips(),
        }
    }

    /// Alt or F10: show the letters, or put them away.
    pub(super) fn toggle_tips(&mut self) {
        self.menu = None;
        self.tips = if self.tips.is_some() || !self.ribbon { None } else { Some(Tips::Tabs) };
    }

    /// A key while the letters are shown. Returns whether it was used.
    pub(super) fn tip_letter(&mut self, c: char) -> bool {
        let c = c.to_uppercase().next().unwrap_or(c);
        let Some(tip) = self.tips_now().into_iter().find(|t| t.letter == c) else {
            // Nothing with this letter: they wait for another one.
            return true;
        };
        self.tips = None;
        if matches!(tip.msg, Msg::Tab(_)) {
            self.handle(tip.msg);
            self.tips = Some(Tips::Buttons);
        } else if tip.on {
            self.handle(tip.msg);
            self.by_letter = self.menu.is_some();
        }
        true
    }

    pub(super) fn tips_view(&self) -> Element<'static, Msg> {
        let mut all = iced::widget::Stack::new();
        for t in self.tips_now().into_iter().filter(|t| t.seen) {
            let ink = if t.on { 0.1 } else { 0.6 };
            let label = container(text(t.letter.to_string()).size(11).line_height(1.0));
            let label = label.padding([2, 4]).style(move |_| container::Style {
                background: Some(Color::from_rgb(1.0, 1.0, 0.88).into()),
                text_color: Some(Color::from_rgb(ink, ink, ink)),
                border: iced::border::color(Color::from_rgb(0.5, 0.5, 0.5)).width(1.0).rounded(2),
                ..Default::default()
            });
            all = all.push(pin(label).x(t.show.x - 7.0).y(t.show.y - 8.0));
        }
        all.into()
    }

    /// The bounds of what can be reached with the mouse, for `lab/mathcad`: written down after every
    /// change, so that it need not know where the buttons are.
    pub(super) fn note_places(&self) {
        use std::fmt::Write;
        let Some(dir) = std::env::var_os("HYPATIA_LAB_WORK").filter(|_| self.ribbon) else {
            return;
        };
        let mut all = String::new();
        let mut line = |msg: &Msg, at: Point| {
            let _ = writeln!(all, "{}\t{}\t{msg:?}", at.x, at.y);
        };
        let (_, _, buttons) = self.ribbon_view();
        self.tab_tips().iter().chain(&buttons).for_each(|t| line(&t.msg, t.at));
        if let Some(menu) = self.menu {
            self.menu_places(menu).iter().for_each(|(m, at)| line(m, *at));
        }
        let _ =
            crate::files::write_atomic(&std::path::Path::new(&dir).join("places"), all.as_bytes());
    }
}

/// All of them.
#[cfg(test)]
pub(super) const MENUS: [Menu; 26] = [
    Menu::Operators,
    Menu::Symbols,
    Menu::Constants,
    Menu::Symbolic,
    Menu::Distributions,
    Menu::Statistics,
    Menu::VectorMatrix,
    Menu::AllFunctions,
    Menu::Axes,
    Menu::Markers,
    Menu::NewMatrix,
    Menu::MatrixOperators,
    Menu::PageNumber,
    Menu::SavedDate,
    Menu::FileName,
    Menu::Search,
    Menu::Style,
    Menu::Precision,
    Menu::Symbol,
    Menu::Line,
    Menu::Weight,
    Menu::Points,
    Menu::Colors,
    Menu::Paper,
    Menu::Regions,
    Menu::InText,
];

#[cfg(test)]
mod tests {
    use super::super::ribbon::Tab;
    use super::*;
    use crate::sheet::GRID;
    use hypatia_model::Zone;
    use iced::keyboard::{self, Key, Location, key};
    use std::path::PathBuf;

    const NONE: Modifiers = Modifiers::empty();
    const TABS: [Tab; 6] =
        [Tab::Math, Tab::Functions, Tab::Matrices, Tab::Plots, Tab::Format, Tab::Document];

    fn app(name: &str) -> (App, PathBuf) {
        let d = std::env::temp_dir().join(format!("hypatia-menus-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut a = App::with_recovery(None, d.join("recovery.mcdx")).0;
        a.ribbon = true;
        a.crosshair = Some((GRID, 2.0 * GRID));
        (a, d)
    }

    fn send(a: &mut App, key: Key, code: key::Code, mods: Modifiers) {
        let _ = a.update(Msg::Key(keyboard::Event::KeyPressed {
            modified_key: key.clone(),
            key,
            physical_key: key::Physical::Code(code),
            location: Location::Standard,
            modifiers: mods,
            text: None,
            repeat: false,
        }));
    }

    fn named(a: &mut App, n: Named) {
        send(a, Key::Named(n), key::Code::Fn, NONE);
    }

    fn letter(a: &mut App, c: &str) {
        send(a, Key::Character(c.into()), key::Code::KeyA, NONE);
    }

    fn alt(a: &mut App) {
        let alt = Key::Named(Named::Alt);
        send(a, alt.clone(), key::Code::AltLeft, Modifiers::ALT);
        let _ = a.update(Msg::Key(keyboard::Event::KeyReleased {
            modified_key: alt.clone(),
            key: alt,
            physical_key: key::Physical::Code(key::Code::AltLeft),
            location: Location::Left,
            modifiers: NONE,
        }));
    }

    fn formula(a: &App, region: usize) -> String {
        a.sheet.view(region, crate::sheet::Field::Own).map(|e| e.to_string()).unwrap_or_default()
    }

    /// A formula, a text and a plot, with the cursor nowhere.
    fn sheet(name: &str) -> (App, PathBuf) {
        let (mut a, d) = app(name);
        a.edit("a+1=".chars().map(Command::Char).collect());
        a.finish();
        a.crosshair = Some((GRID, 5.0 * GRID));
        a.new_text(false);
        a.write("abc def");
        a.finish();
        a.crosshair = Some((GRID, 9.0 * GRID));
        a.insert_plot();
        a.finish();
        (a, d)
    }

    /// The keys with Strg in docs/KEYMAP.md: each does something, or says what is not there.
    #[test]
    fn every_documented_shortcut_does_something() {
        let doc = include_str!("../../../../docs/KEYMAP.md");
        let doc = doc.split("## Tasten für Programme").next().unwrap();
        let doc = doc.split_once("| Operator |").unwrap().1;
        let mut keys: Vec<(bool, char)> = doc
            .split('`')
            .filter_map(|t| t.strip_prefix("Strg+"))
            .map(|t| t.strip_prefix("Ums+").map_or((false, t), |t| (true, t)))
            .filter(|(_, t)| t.chars().count() == 1 && !matches!(*t, "←" | "→"))
            .map(|(shift, t)| (shift, t.to_lowercase().chars().next().unwrap()))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        assert!(keys.len() > 40, "{}", keys.len());
        let codes: Vec<(u32, key::Code)> = [
            key::Code::Digit0,
            key::Code::Digit1,
            key::Code::Digit2,
            key::Code::Digit3,
            key::Code::Digit4,
            key::Code::Digit5,
            key::Code::Digit6,
            key::Code::Digit7,
            key::Code::Digit8,
            key::Code::Digit9,
            key::Code::Minus,
            key::Code::Equal,
            key::Code::KeyA,
            key::Code::KeyB,
            key::Code::KeyC,
            key::Code::KeyD,
            key::Code::KeyE,
            key::Code::KeyF,
            key::Code::KeyG,
            key::Code::KeyH,
            key::Code::KeyI,
            key::Code::KeyJ,
            key::Code::KeyK,
            key::Code::KeyL,
            key::Code::KeyM,
            key::Code::KeyN,
            key::Code::KeyO,
            key::Code::KeyP,
            key::Code::KeyQ,
            key::Code::KeyR,
            key::Code::KeyS,
            key::Code::KeyT,
            key::Code::KeyU,
            key::Code::KeyV,
            key::Code::KeyW,
            key::Code::KeyX,
            key::Code::KeyY,
            key::Code::KeyZ,
            key::Code::BracketLeft,
            key::Code::BracketRight,
            key::Code::Semicolon,
            key::Code::Quote,
            key::Code::Backquote,
            key::Code::Backslash,
            key::Code::Comma,
            key::Code::Period,
            key::Code::Slash,
        ]
        .into_iter()
        .filter_map(|c| Some((crate::keys::evdev(c)?, c)))
        .collect();
        // What can be seen of a key.
        let seen = |a: &App| {
            let at = a.editing.as_ref().map(|e| e.editor.cursor().clone());
            let all = format!("{:?}", a.sheet.regions());
            let asked = (a.ask_open, a.ask_focus, a.ask, a.clipboard.is_some(), a.menu, a.tab);
            (all, at, a.selected.clone(), a.crosshair.is_some(), a.status.clone(), asked)
        };
        let mut dead = vec![];
        for (shift, base) in keys {
            // They start another program, a window or a file.
            if matches!(base, 'n' | 'p' | 's' | 'w') && !(shift && base == 'n') {
                continue;
            }
            let (ev, _) = hypatia_keymap::position(base).unwrap_or_else(|| panic!("{base}"));
            let Some((_, code)) = codes.iter().find(|(e, _)| *e == ev) else {
                panic!("no key for {base}")
            };
            let mods = if shift { Modifiers::CTRL | Modifiers::SHIFT } else { Modifiers::CTRL };
            let does = (0..4).any(|place| {
                let (mut a, _) = sheet("shortcut");
                if base == 'v' {
                    a.selected = vec![0];
                    a.copy(false);
                    a.selected.clear();
                }
                match place {
                    0 => a.crosshair = Some((GRID, 30.0 * GRID)),
                    1 => {
                        a.crosshair = Some((GRID, 30.0 * GRID));
                        a.edit("a+b".chars().map(Command::Char).collect());
                    }
                    2 => {
                        a.crosshair = Some((GRID, 30.0 * GRID));
                        a.new_text(false);
                        a.write("abc");
                    }
                    _ => a.selected = vec![0],
                }
                let before = seen(&a);
                a.key(keyboard::Event::KeyPressed {
                    modified_key: Key::Character(base.to_string().into()),
                    key: Key::Character(base.to_string().into()),
                    physical_key: key::Physical::Code(*code),
                    location: Location::Standard,
                    modifiers: mods,
                    text: None,
                    repeat: false,
                });
                seen(&a) != before
            });
            if !does {
                dead.push((shift, base));
            }
        }
        assert!(dead.is_empty(), "nothing happens: {dead:?}");
    }

    #[test]
    fn every_global_definition_stays_one() {
        let (mut a, d) = app("global");
        for (i, name) in ["j", "k", "m"].into_iter().enumerate() {
            a.crosshair = Some((GRID, (3 + 4 * i) as f32 * GRID));
            a.edit(vec![Command::Char(name.chars().next().unwrap())]);
            a.handle(Msg::Menu(Some(Menu::Operators)));
            a.handle(Msg::Tool(Tool::Math(Command::Global)));
            a.edit(vec![Command::Char('5')]);
            a.finish();
        }
        let global = |ws: &hypatia_model::Worksheet| {
            let of = |r: &hypatia_model::Region| match &r.content {
                hypatia_model::Content::Math(m) => {
                    matches!(m.expr, hypatia_model::Expr::Define { global: true, .. })
                }
                _ => false,
            };
            ws.regions.iter().map(of).collect::<Vec<_>>()
        };
        assert_eq!(global(&a.sheet.worksheet), [true; 3]);
        let file = d.join("global.mcdx");
        a.save_to(file.clone());
        let bytes = std::fs::read(file).unwrap();
        assert_eq!(global(&hypatia_mcdx::read_bytes(&bytes).unwrap()), [true; 3]);
    }

    #[test]
    fn letters_open_tabs_and_press_buttons() {
        let (mut a, _) = app("letters");
        alt(&mut a);
        assert_eq!(a.tips, Some(Tips::Tabs));
        letter(&mut a, "d");
        assert_eq!((a.tab, a.tips), (Tab::Document, Some(Tips::Buttons)));
        named(&mut a, Named::Escape);
        assert_eq!(a.tips, Some(Tips::Tabs));
        letter(&mut a, "m");
        letter(&mut a, "o");
        assert_eq!((a.tab, a.menu, a.tips), (Tab::Math, Some(Menu::Operators), None));
        // Esc goes back step by step, as in Mathcad.
        for tips in [Some(Tips::Buttons), Some(Tips::Tabs), None] {
            named(&mut a, Named::Escape);
            assert_eq!((a.menu, a.tips), (None, tips));
        }
        a.handle(Msg::Menu(Some(Menu::Operators)));
        named(&mut a, Named::Escape);
        assert_eq!(a.menu, None);
        // At once with Alt held.
        send(&mut a, Key::Character("n".into()), key::Code::KeyN, Modifiers::ALT);
        assert_eq!((a.tab, a.tips), (Tab::Functions, Some(Tips::Buttons)));
        letter(&mut a, "t");
        assert_eq!(a.menu, Some(Menu::Statistics));
        for n in [Named::ArrowDown, Named::Enter] {
            named(&mut a, n);
        }
        assert_eq!(a.menu, None);
        assert!(formula(&a, 0).starts_with("corr"), "{}", formula(&a, 0));
        // With another key in between Alt is only held.
        send(&mut a, Key::Named(Named::Alt), key::Code::AltLeft, Modifiers::ALT);
        let _ = a.update(Msg::Wheel(iced::mouse::ScrollDelta::Lines { x: 0.0, y: 0.0 }, None));
        named(&mut a, Named::F10);
        assert!(a.tips.is_some());
        named(&mut a, Named::F10);
        assert!(a.tips.is_none());
    }

    #[test]
    fn every_button_has_a_letter_of_its_own() {
        let (mut a, _) = sheet("own");
        let check = |a: &App, what: &str| {
            let (_, _, tips) = a.ribbon_view();
            let mut letters: Vec<char> = tips.iter().map(|t| t.letter).collect();
            assert!(!letters.contains(&' '), "{what}");
            letters.sort_unstable();
            let n = letters.len();
            letters.dedup();
            assert_eq!(letters.len(), n, "{what}: {tips:?}");
            for t in tips {
                assert!((0.0..1000.0).contains(&t.at.x) && t.at.y < super::super::RIBBON, "{t:?}");
            }
        };
        for tab in TABS {
            a.tab = tab;
            check(&a, &format!("{tab:?}"));
        }
        a.enter_plot(2);
        a.tab = Tab::Plots;
        check(&a, "in a plot");
        assert_eq!(a.ribbon_view().2.len(), 10);
    }

    /// Every menu there is, with the user where it can be opened.
    fn go_where_it_opens(a: &mut App, menu: Menu) {
        a.finish();
        a.selected.clear();
        a.leave_zone();
        a.crosshair = None;
        match menu {
            Menu::Axes
            | Menu::Markers
            | Menu::Symbol
            | Menu::Line
            | Menu::Weight
            | Menu::Points
            | Menu::Colors => a.enter_plot(2),
            Menu::PageNumber | Menu::SavedDate | Menu::FileName => a.switch_zone(Zone::Header),
            Menu::Regions => a.selected = vec![0],
            Menu::InText => {
                a.write_in(1);
                a.writing.as_mut().unwrap().editor.select_all();
            }
            // (between the first two regions)
            Menu::Paper => a.crosshair = Some((GRID, 3.0 * GRID)),
            _ => a.crosshair = Some((GRID, 40.0 * GRID)),
        }
        a.clamp();
    }

    #[test]
    fn every_menu_closes_with_escape_and_goes_by_arrows() {
        let (mut a, _) = sheet("escape");
        for menu in MENUS {
            go_where_it_opens(&mut a, menu);
            let before = a.sheet.worksheet.regions.clone();
            a.open_menu(Some(menu));
            named(&mut a, Named::Escape);
            assert_eq!(a.menu, None, "{menu:?}");
            // Down as often as there are entries reaches one that is not grey every time.
            a.open_menu(Some(menu));
            a.picked = None;
            let on: Vec<bool> =
                a.blocks(menu).iter().flat_map(|b| &b.entries).map(|e| e.on).collect();
            assert!(on.contains(&true), "{menu:?}");
            let mut seen = std::collections::BTreeSet::new();
            for _ in 0..on.len() {
                named(&mut a, Named::ArrowRight);
                assert!(a.picked.is_some_and(|i| on[i]), "{menu:?} {:?}", a.picked);
                seen.extend(a.picked);
            }
            assert_eq!(seen.len(), on.iter().filter(|o| **o).count(), "{menu:?}");
            for n in [Named::End, Named::ArrowDown, Named::Home, Named::ArrowUp, Named::ArrowLeft] {
                named(&mut a, n);
                assert!(a.picked.is_some_and(|i| on[i]), "{menu:?}");
            }
            // Its places are in the window, inside of the menu.
            for (msg, p) in a.menu_places(menu) {
                assert!(p.x > 0.0 && p.x < a.view.width && p.y > 0.0, "{menu:?} {msg:?} {p:?}");
            }
            named(&mut a, Named::Escape);
            assert_eq!(a.menu, None);
            assert_eq!(a.sheet.worksheet.regions, before, "{menu:?}");
        }
    }

    /// Every menu lies in the window, however small that is; long ones scroll.
    #[test]
    fn menus_have_room_in_small_windows() {
        let (mut a, _) = sheet("small");
        for (w, h) in [(480.0, 300.0), (520.0, 700.0), (700.0, 400.0), (1000.0, 800.0)] {
            let _ = a.update(Msg::Resized(iced::Size::new(w, h)));
            for menu in MENUS {
                go_where_it_opens(&mut a, menu);
                a.context = Point::new(w - 20.0, h - 60.0);
                a.open_menu(Some(menu));
                let blocks = a.blocks(menu);
                let (_, at, _) = a.ribbon_view();
                let corner = a.menu_corner(menu, &blocks, at);
                let (wide, high) = size(&blocks);
                let (wide, high) = (wide + 2.0 * PADDING, high.min(a.menu_room()) + 2.0 * PADDING);
                let inside = corner.x >= 0.0
                    && corner.y >= 0.0
                    && corner.x + wide <= w + 0.1
                    && corner.y + high <= h + 0.1;
                assert!(inside, "{w} {h} {menu:?} {corner:?} {wide} {high}");
                a.menu = None;
            }
        }
    }

    #[test]
    fn lists_begin_at_what_holds_now() {
        let (mut a, _) = sheet("lists");
        go_where_it_opens(&mut a, Menu::Precision);
        a.open_menu(Some(Menu::Precision));
        assert_eq!(a.picked, Some(3));
        named(&mut a, Named::ArrowDown);
        named(&mut a, Named::Enter);
        assert_eq!((a.menu, a.sheet.worksheet.settings.result_precision), (None, 4));
        a.enter_plot(2);
        a.tool(Tool::Color(COLORS[2][1]));
        a.open_menu(Some(Menu::Colors));
        let first = a.picked.unwrap();
        named(&mut a, Named::ArrowRight);
        named(&mut a, Named::ArrowDown);
        assert_eq!(a.picked, Some((first + 11) % 60));
        named(&mut a, Named::Enter);
        let c = COLORS[(first + 11) % 10][(first + 11) % 60 / 10];
        assert_eq!(a.current_style().unwrap().color, format!("#FF{c:06X}"));
        // The grid of a matrix.
        go_where_it_opens(&mut a, Menu::NewMatrix);
        a.open_menu(Some(Menu::NewMatrix));
        for n in [Named::ArrowDown, Named::ArrowDown, Named::ArrowRight, Named::Enter] {
            named(&mut a, n);
        }
        let shape = a.sheet.worksheet.regions.last().map(|r| r.content.clone());
        let Some(hypatia_model::Content::Math(m)) = shape else { panic!() };
        assert!(
            matches!(m.expr, hypatia_model::Expr::Matrix { rows: 2, cols: 2, .. }),
            "{:?}",
            m.expr
        );
    }

    /// The point of the window over the middle of a region.
    fn over(a: &App, region: usize) -> Point {
        let (x, y, w, h) = a.sheet.part_of(region).unwrap().bounds();
        let (px, py) = (x + w / 2.0, a.sheet.paper().show(y + h / 2.0) - a.scroll.1);
        Point::new(a.page_left() + px * a.zoom, py * a.zoom)
    }

    #[test]
    fn the_right_button_opens_what_mathcad_opens() {
        let (mut a, _) = sheet("right");
        let _ = a.update(Msg::Context(over(&a, 0)));
        assert!(a.editing.as_ref().is_some_and(|e| e.region == 0));
        assert_eq!(a.menu, None, "none in a formula");
        let _ = a.update(Msg::Context(over(&a, 1)));
        assert_eq!(a.menu, Some(Menu::InText));
        assert!(!a.blocks(Menu::InText)[0].entries[0].on, "nothing selected");
        // Inside of a selection it stays.
        a.writing.as_mut().unwrap().editor.select_all();
        let mut inside = over(&a, 1);
        inside.x = a.page_left() + a.sheet.part_of(1).unwrap().bounds().0 + 20.0;
        let _ = a.update(Msg::Context(inside));
        assert_eq!(a.writing.as_ref().unwrap().editor.range().len(), 7);
        letter(&mut a, "c");
        assert_eq!(a.menu, None);
        assert!(a.writing.as_ref().unwrap().editor.is_empty(), "cut");
        a.undo_text();
        a.finish();
        // Selected regions keep their menu, also a plot.
        a.selected = vec![0, 2];
        a.crosshair = None;
        let _ = a.update(Msg::Context(over(&a, 2)));
        assert_eq!((a.menu, a.selected.clone()), (Some(Menu::Regions), vec![0, 2]));
        named(&mut a, Named::Escape);
        // Beside the grid, too.
        let beside = Point::new(a.page_left() + 3.0, 300.0);
        let _ = a.update(Msg::Context(beside));
        assert_eq!(a.menu, Some(Menu::Regions));
        // On empty paper the crosshair goes there.
        let empty = Point::new(a.page_left() + 500.0, 60.0);
        let _ = a.update(Msg::Context(empty));
        assert_eq!((a.menu, a.selected.len()), (Some(Menu::Paper), 0));
        assert!(a.crosshair.is_some_and(|(x, _)| x > 300.0));
        // Two entries with the same letter take turns, and Enter takes one.
        letter(&mut a, "t");
        let first = a.picked;
        letter(&mut a, "t");
        assert!(first.is_some() && a.picked != first && a.menu.is_some());
        letter(&mut a, "t");
        assert_eq!(a.picked, first);
        named(&mut a, Named::Enter);
        assert!(a.writing.is_some(), "a new text");
        a.finish();
        // The keys for it.
        a.selected = vec![0];
        named(&mut a, Named::ContextMenu);
        assert_eq!(a.menu, Some(Menu::Regions));
        letter(&mut a, "l");
        assert_eq!((a.menu, a.sheet.worksheet.regions.len()), (None, 2));
        send(&mut a, Key::Named(Named::F10), key::Code::F10, Modifiers::SHIFT);
        assert_eq!(a.menu, Some(Menu::Paper));
        named(&mut a, Named::Escape);
        a.enter_plot(1);
        named(&mut a, Named::ContextMenu);
        assert_eq!(a.menu, None);
    }

    /// Every entry of every menu and every button: it does something, undo takes it back and redo does
    /// it again.
    #[test]
    fn everything_is_undone_and_redone() {
        let (mut start, _) = sheet("undo");
        start.finish();
        let all_menus = MENUS.iter().filter(|m| **m != Menu::Search);
        let from_menus = all_menus.flat_map(|m| {
            go_where_it_opens(&mut start, *m);
            let on = start.blocks(*m).into_iter().flat_map(|b| b.entries).filter(|e| e.on);
            on.map(|e| (*m, e.msg)).collect::<Vec<_>>()
        });
        // One of the matrices is like the other.
        let from_menus: Vec<(Menu, Msg)> = from_menus
            .collect::<Vec<_>>()
            .into_iter()
            .filter(|(m, msg)| *m != Menu::NewMatrix || format!("{msg:?}").contains("(2, 3)"))
            .collect();
        assert!(from_menus.len() > 300, "{}", from_menus.len());
        let plain = |a: &App| {
            let mut all = a.sheet.regions();
            all.iter_mut().for_each(hypatia_model::Region::forget_results);
            // Ids are given anew.
            all.iter_mut().for_each(|r| r.id = 0);
            (all, a.sheet.worksheet.settings.clone())
        };
        let (mut a, _) = sheet("undone");
        for (menu, msg) in from_menus {
            let Msg::Tool(tool) = &msg else { panic!("{msg:?}") };
            // Not in the sheet, or asks first.
            if matches!(tool, Tool::Copy | Tool::Picture | Tool::Paste) {
                continue;
            }
            go_where_it_opens(&mut a, menu);
            let typed = matches!(menu, Menu::Operators | Menu::MatrixOperators);
            if typed {
                // Some need something to stand on.
                let on = if matches!(tool, Tool::Math(Command::Comma)) { "f(x" } else { "f" };
                a.edit(on.chars().map(Command::Char).collect());
            }
            let before = plain(&a);
            a.handle(msg.clone());
            let after = plain(&a);
            // What holds already.
            if before == after {
                let none = matches!(
                    tool,
                    Tool::Style(_)
                        | Tool::Precision(_)
                        | Tool::Symbol(_)
                        | Tool::Line(_)
                        | Tool::Weight(_)
                        | Tool::Points(_)
                        | Tool::Color(_)
                        | Tool::RemoveAuto(_)
                );
                let comma = format!("{msg:?}").contains("Char(',')");
                assert!(none || comma, "{menu:?} {msg:?} does nothing");
                a.finish();
                continue;
            }
            a.tool(Tool::Undo);
            assert_eq!(plain(&a), before, "{menu:?} {msg:?} undone");
            a.tool(Tool::Redo);
            assert_eq!(plain(&a), after, "{menu:?} {msg:?} redone");
            a.tool(Tool::Undo);
            if typed {
                a.tool(Tool::Undo);
            }
            a.finish();
        }
    }
}
