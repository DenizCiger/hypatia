//! The status bar with find and replace, and the grid of "Matrix einfügen".
use super::ribbon::{Menu, Tool, flat};
use super::{App, BAR, Msg};
use hypatia_edit::Command;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Stroke, Text};
use iced::widget::{Space, button, container, row, text, text_input, tooltip};
use iced::{
    Center, Color, Element, Event, Fill, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
    mouse,
};

pub const FIND: &str = "find";
pub const REPLACEMENT: &str = "replacement";
/// A narrower window has two rows: the search, and below it page, message and zoom.
const ONE_ROW: f32 = 900.0;
/// What the search takes with fields of their full width, and that width.
const SEARCH: f32 = 534.0;
const FIELD: f32 = 112.0;
/// From here on there is room for the slider of the zoom.
const SLIDER: f32 = 1100.0;

/// Options of the search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    InMath,
    InText,
    Case,
    Whole,
}

impl App {
    pub(super) fn two_rows(&self) -> bool {
        self.view.width < ONE_ROW
    }

    pub(super) fn bar_height(&self) -> f32 {
        if self.two_rows() { 2.0 * BAR } else { BAR }
    }

    /// The slider of the zoom, where there is room for it.
    pub(super) fn slider_width(&self) -> f32 {
        if self.two_rows() || self.view.width >= SLIDER { 90.0 } else { 0.0 }
    }

    /// How wide the fields of the search are: less in a very narrow window.
    fn field_width(&self) -> f32 {
        (FIELD - (SEARCH - self.view.width).max(0.0) / 2.0).max(30.0)
    }

    /// Where the button "Optionen" starts, for its menu, and the first field.
    pub(super) fn search_places(&self) -> (f32, f32) {
        let start = if self.two_rows() { 6.0 } else { 66.0 };
        // Labels, buttons and gaps between them
        (start + 48.0 + 2.0 * (self.field_width() + 6.0) + 162.0, start + 48.0 + 26.0)
    }

    pub(super) fn status_bar(&self) -> Element<'_, Msg> {
        let small = |label: &'static str, w: f32, m: Msg| {
            button(text(label).size(12).width(Fill).align_x(Center))
                .padding([2, 0])
                .width(w)
                .on_press(m)
                .style(flat(false))
        };
        let icon = |name: &'static str, tip: &'static str, m: Msg| {
            let face = container(self.face(&super::ribbon::Face::Icon(name), 14.0, true));
            let b = button(face.center(Fill)).padding(0).width(22).height(20);
            let tip = container(text(tip).size(11)).padding(4).style(container::rounded_box);
            tooltip(b.on_press(m).style(flat(false)), tip, tooltip::Position::Top)
        };
        let wide = self.field_width();
        let field = |id: &'static str, value: &str, input: fn(String) -> Msg, submit: Msg| {
            let next = Msg::FocusField(if id == FIND { REPLACEMENT } else { FIND });
            let f = text_input("", value).id(id).on_input(input).on_submit(submit);
            container(Element::new(Guard {
                content: f.size(12).padding([2, 5]).width(wide).into(),
                next,
            }))
            .width(wide + 6.0)
        };
        let label = |s: &'static str, w: f32| container(text(s).size(12)).width(w);
        let (page, pages) = self.page_now();
        let open = self.menu == Some(Menu::Search);
        let options = button(super::ribbon::opens("Optionen", 12.0)).padding([2, 5]).width(76);
        let line = self.message.as_deref().unwrap_or(&self.status);
        let slider = self.slider_width() > 0.0;
        let taken = if self.two_rows() { 330.0 } else { 750.0 } + self.slider_width();
        let first = brief(line, self.view.width - taken);
        let message = container(text(first).size(12).wrapping(text::Wrapping::None))
            .width(Fill)
            .padding([0, 6])
            .clip(true);
        // For reports: the only place in the window where the version is.
        let all = format!("{line}\n\n{}", crate::VERSION).trim_start().to_owned();
        let whole = container(text(all).size(12)).max_width(600).padding(6);
        let message = tooltip(message, whole.style(container::rounded_box), tooltip::Position::Top);
        let changed = if self.changed { "geändert" } else { "" };
        let page = container(text(format!("{page} / {pages}")).size(12)).width(60);
        let search = row![
            label("Suchen", 48.0),
            field(FIND, &self.search.text, Msg::Find, Msg::FindNext(false)),
            icon("before", "Vorheriges", Msg::FindNext(true)),
            icon("after", "Nächstes", Msg::FindNext(false)),
            Space::new().width(6),
            label("Ersetzen durch", 90.0),
            field(REPLACEMENT, &self.search.replacement, Msg::Replacement, Msg::Replace),
            icon("replace", "Ersetzen und weitersuchen", Msg::Replace),
            options.on_press(Msg::Menu((!open).then_some(Menu::Search))).style(flat(open)),
        ]
        .align_y(Center);
        let mut zoom = row![small("−", 20.0, Msg::Zoom(-1.0))].align_y(Center);
        if slider {
            let all = super::view::ZOOMS;
            zoom = zoom.push(
                iced::widget::slider(all, self.zoom, Msg::ZoomTo)
                    .step(0.05_f32)
                    .width(self.slider_width())
                    .height(14),
            );
        }
        let now = text(format!("{} %", (self.zoom * 100.0).round())).size(12);
        let zoom = zoom
            .push(container(now.wrapping(text::Wrapping::None)).center_x(46))
            .push(small("+", 20.0, Msg::Zoom(1.0)));
        let state = row![message, text(changed).size(12), Space::new().width(6), zoom];
        let body: Element<'_, Msg> = if self.two_rows() {
            let below = row![page, state.align_y(Center)].align_y(Center);
            iced::widget::column![search.height(BAR - 2.0), below.height(BAR - 2.0)].into()
        } else {
            row![page, search, state.align_y(Center)].align_y(Center).into()
        };
        container(body)
            .width(Fill)
            .height(self.bar_height())
            .padding([2, 6])
            .style(|_| container::Style {
                background: Some(Color::from_rgb(0.95, 0.95, 0.96).into()),
                text_color: Some(Color::from_rgb(0.1, 0.1, 0.1)),
                ..Default::default()
            })
            .into()
    }

    pub(super) fn choose(&mut self, c: Choice) {
        let s = &mut self.search;
        let on = match c {
            Choice::InMath => &mut s.in_math,
            Choice::InText => &mut s.in_text,
            Choice::Case => &mut s.case,
            Choice::Whole => &mut s.whole,
        };
        *on = !*on;
        s.at_end = None;
    }

    /// The page of the cursor or crosshair, as in Mathcad, and how many there are.
    pub(super) fn page_now(&self) -> (usize, usize) {
        let paper = self.sheet.paper();
        let part = |r: usize| self.sheet.part_of(r);
        let y = if let Some(w) = &self.writing {
            part(w.region)
                .and_then(|p| p.text_caret(w.editor.cursor(), w.line_end))
                .map(|(_, top, _)| top)
        } else {
            let region = (self.editing.as_ref().map(|e| e.region))
                .or(self.framed)
                .or(self.selected.first().copied());
            match region {
                Some(r) => part(r).map(|p| p.y),
                None => self.crosshair.map(|(_, y)| y + paper.top),
            }
        };
        let y = y.unwrap_or_else(|| paper.unshow(self.scroll.1)).max(0.0);
        let pages = self.pages();
        ((paper.pages_spanned(y, y).0 + 1).min(pages), pages)
    }
}

/// The first line of a message, cut with `…` to about `room` pixels (a letter takes 6.3 on average).
/// Not less than its first words: a narrow window clips them.
fn brief(message: &str, room: f32) -> String {
    let line = message.lines().next().unwrap_or_default();
    let most = (room / 6.3).max(12.0) as usize;
    if line.chars().count() <= most {
        return line.to_owned();
    }
    let cut: String = line.chars().take(most - 1).collect();
    format!("{}…", cut.trim_end())
}

/// A text field that keeps all keys to itself while the cursor is in it, except those for the
/// whole window. Otherwise they would also type into the sheet.
struct Guard<'a> {
    content: Element<'a, Msg>,
    /// For Tab.
    next: Msg,
}

type Field = text_input::State<<Renderer as iced::advanced::text::Renderer>::Paragraph>;

impl Widget<Msg, Theme, Renderer> for Guard<'_> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        let inside = tree.state.downcast_ref::<Field>().is_focused();
        let widget = self.content.as_widget_mut();
        widget.update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
        let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
            return;
        };
        if !inside {
            return;
        }
        let window = modifiers.command()
            && matches!(key.as_ref(), Key::Character("s" | "S" | "f" | "F" | "p" | "P"));
        if window {
            return;
        }
        if *key == Key::Named(Named::Tab) {
            shell.publish(self.next.clone());
        }
        shell.capture_event();
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
    }
}

/// Places in each direction of the grid, as in Mathcad.
pub const PLACES: usize = 12;
pub const CELL: f32 = 16.0;
pub const HEAD: f32 = 20.0;
const GRID_SIZE: Size = Size::new(PLACES as f32 * CELL + 1.0, PLACES as f32 * CELL + HEAD + 1.0);

/// With the place picked by the arrow keys.
struct Grid(Option<(usize, usize)>);

impl Grid {
    /// Rows and columns up to the mouse.
    fn at(bounds: Rectangle, cursor: mouse::Cursor) -> Option<(usize, usize)> {
        let p = cursor.position_in(bounds)?;
        let (r, c) = ((p.y - HEAD) / CELL, p.x / CELL);
        (r >= 0.0).then(|| ((r as usize + 1).min(PLACES), (c as usize + 1).min(PLACES)))
    }
}

impl canvas::Program<Msg> for Grid {
    type State = ();

    fn update(
        &self,
        _: &mut (),
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Msg>> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let (r, c) = Self::at(bounds, cursor)?;
                let tool = Tool::Math(Command::MatrixOf(r, c));
                Some(canvas::Action::publish(Msg::Tool(tool)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                Some(canvas::Action::request_redraw())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let (rows, cols) = Self::at(bounds, cursor).or(self.0).unwrap_or((0, 0));
        f.fill_text(Text {
            content: if rows == 0 { "Matrix".into() } else { format!("Matrix {rows} × {cols}") },
            position: Point::new(2.0, 2.0),
            size: 12.0.into(),
            ..Text::default()
        });
        for r in 0..PLACES {
            for c in 0..PLACES {
                let at = Point::new(c as f32 * CELL + 1.5, HEAD + r as f32 * CELL + 1.5);
                let size = Size::new(CELL - 3.0, CELL - 3.0);
                let on = r < rows && c < cols;
                if on {
                    f.fill_rectangle(at, size, Color::from_rgb(0.75, 0.85, 0.96));
                }
                let ink = if on { [0.25, 0.45, 0.75] } else { [0.7, 0.72, 0.75] };
                let line = Stroke::default().with_width(1.0).with_color(ink.into());
                f.stroke(&Path::rectangle(at, size), line);
            }
        }
        vec![f.into_geometry()]
    }
}

pub fn matrix_grid(picked: Option<(usize, usize)>) -> Element<'static, Msg> {
    Canvas::new(Grid(picked)).width(GRID_SIZE.width).height(GRID_SIZE.height).into()
}

#[cfg(test)]
mod tests {
    use super::brief;

    #[test]
    fn the_bar_shows_the_first_line_and_cuts_a_long_one() {
        assert_eq!(brief("Gespeichert: a.mcdx\n/home/x/a.mcdx", 260.0), "Gespeichert: a.mcdx");
        let long = brief("Gespeichert: ein sehr langer Name für eine Datei, Übung 12.mcdx", 260.0);
        assert!(long.ends_with('…') && long.chars().count() <= 41, "{long}");
        assert_eq!(brief("", -100.0), "");
    }
}
