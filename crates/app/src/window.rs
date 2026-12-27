use crate::files;
use crate::keys::evdev;
use crate::sheet::{CLEAR, Caret, Field, PAGE_GAP, Part, Sheet};
use hypatia_cas::Background;
use hypatia_edit::{Command, Editor, TextEditor};
use hypatia_keymap::{Keyboard, Mods, Press, commands};
use hypatia_model::{MAX_DEPTH, Plot, PlotSlot, TraceStyle, Zone};
use iced::advanced::image::{FilterMethod, Handle, Image};
use iced::keyboard::{self, Key, key::Named, key::Physical};
use iced::mouse::{self, ScrollDelta};
use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Stroke, Text};
use iced::{
    Color, Element, Event, Fill, Point, Rectangle, Renderer, Size, Task, Theme, event, window,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;

const DESK: Color = Color::from_rgb(0.91, 0.91, 0.92);
const RED: Color = Color::from_rgb(0.85, 0.1, 0.1);
/// Around a name that is defined a second time.
const GREEN: Color = Color::from_rgb(0.1, 0.72, 0.1);
/// Mathcad's words for it.
const DEFINED_AGAIN: &str = "Dieser Ausdruck definiert zuvor definierte Variable neu.";
/// The rest of the paper while a header or footer is being edited, and the edge of that one.
const REST: Color = Color::from_rgb(0.925, 0.93, 0.93);
const REST_GRID: Color = Color::from_rgb(0.79, 0.86, 0.9);
const EDGE: Color = Color::from_rgb(0.72, 0.85, 0.92);
/// The frame around what is being edited.
const ACTIVE: Color = Color::from_rgb(0.5, 0.64, 0.72);
const READ_ONLY: Color = Color::from_rgb(0.45, 0.45, 0.45);
const BLUE: Color = Color::from_rgb(0.1, 0.35, 0.9);
const BAR: f32 = 26.0;
/// Height of the ribbon: the row of tabs and the groups under the open one.
const RIBBON: f32 = 94.0;
mod ask;
mod bar;
mod find;
mod inner;
mod menus;
mod pen;
mod programs;
mod ribbon;
#[cfg(test)]
mod speed;
#[cfg(test)]
mod strange;
mod view;
mod zones;

use ask::{Answer, Question};
use pen::Pen;
use ribbon::{Menu, Tab, Tool};

/// A drawn picture with its size in device pixels.
type Icon = (Handle, f32, f32);

struct App {
    /// The file name shown in the title.
    name: String,
    /// Where Strg+S saves; `None` for a new worksheet.
    path: Option<PathBuf>,
    /// Counts changes; the recovery copy is written when it moved on.
    generation: Cell<u64>,
    recovered: u64,
    /// Whether the original was copied to `.bak` before the first save over it.
    backed_up: bool,
    /// The recovery copy that is being written, and the change it was made at.
    copying: Option<(u64, std::thread::JoinHandle<Result<(), String>>)>,
    /// Whether the last one could not be written.
    copy_failed: bool,
    /// Where unsaved changes are kept; tests use a temporary folder.
    unsaved: files::Unsaved,
    /// They were opened just now, and it is not yet sure that this works.
    opening: bool,
    /// The checksum of the file as Hypatia last read or wrote it: something else in it is of somebody else.
    /// `None`: there was no file.
    known: Option<u64>,
    sheet: Sheet,
    /// Like `status`, which it hides until the user goes on.
    message: Option<String>,
    /// Shown in the status bar until the next action.
    /// What the bar says: a short first line, at most about 39 characters. Further lines (paths, reasons)
    /// only show when the mouse is over it.
    status: String,
    changed: bool,
    zoom: f32,
    /// Device pixels per logical pixel.
    dpi: f32,
    /// Page coordinates at the top left of the window.
    scroll: (f32, f32),
    view: Size,
    mods: keyboard::Modifiers,
    altgr: bool,
    keyboard: Keyboard,
    /// What it was made from; `None`: the Austrian one, for want of a better one.
    #[cfg(target_os = "linux")]
    layout: Option<programs::Layout>,
    editing: Option<Editing>,
    /// A text being changed; never together with `editing`.
    writing: Option<Writing>,
    /// A picture that was clicked: it shows its handles. Never together with the two above.
    framed: Option<usize>,
    /// The file dialog for a picture is open, or should be opened; the picture goes here.
    asking: Option<((f32, f32), (Zone, usize))>,
    ask: bool,
    /// Strg+Umschalt+S was pressed: the "Save as" dialog is to be opened.
    ask_save: bool,
    /// The same for a PDF, and where the last one of this worksheet went.
    ask_pdf: bool,
    pdf: Option<PathBuf>,
    /// Strg+O was pressed: a worksheet to open is to be chosen.
    ask_open: bool,
    /// The window is to be closed now.
    closing: bool,
    /// It is to be closed as soon as the worksheet is saved.
    leaving: bool,
    /// What the user has to answer first, and the answer that Enter gives.
    asked: Option<Question>,
    answer: usize,
    /// Saved while results were missing: to be written once more with them, if nothing was changed
    /// since. The change it was saved at, and the file.
    unfinished: Option<(u64, PathBuf)>,
    /// Asked for while results were missing: done when they are there.
    export_later: Option<PathBuf>,
    print_later: bool,
    /// Whether the ribbon is shown (in the lab only for scenes that click on it).
    ribbon: bool,
    /// The open tab of the ribbon.
    tab: Tab,
    /// The open menu of the ribbon or the status bar.
    menu: Option<Menu>,
    /// The formula that a space made a text of, for undo.
    word: Option<Editing>,
    /// The entry of it that the keyboard has reached.
    picked: Option<usize>,
    /// Where the right mouse button was pressed.
    context: Point,
    /// The letters over the ribbon, after Alt or F10.
    tips: Option<menus::Tips>,
    /// The open menu was opened by its letter: Esc goes back to the letters.
    by_letter: bool,
    /// Alt was pressed, and nothing since.
    alt_alone: bool,
    /// Pictures of the buttons, drawn for these device pixels per logical pixel.
    icons: RefCell<(f32, HashMap<String, Icon>)>,
    search: find::Search,
    /// Strg+F was pressed: the cursor goes into this field of the status bar.
    ask_focus: Option<&'static str>,
    /// Where typing would start a new math region: (left, baseline) in region coordinates.
    crosshair: Option<(f32, f32)>,
    /// Where the crosshair was in the sheet before a header or footer was entered.
    outside: Option<(f32, f32)>,
    /// The last press of the mouse button, for double clicks.
    last_press: Option<(std::time::Instant, Point)>,
    /// Regions selected as a whole (indices into the worksheet).
    selected: Vec<usize>,
    /// By the number of a plot's region: where the cursor was last.
    fields: HashMap<u32, LastField>,
    drag: Option<Drag>,
    /// Where the mouse was last while dragging, in the sheet's part of the window.
    pointer: Point,
    /// The slider of a scroll bar is held: of which one (0 right, 1 bottom), and where on it.
    sliding: Option<(usize, f32)>,
    /// Pictures were pasted or dropped just now: the view stays where it is.
    placed: bool,
    /// Parts of a step of the wheel that did not zoom yet.
    turned: f32,
    /// The first group of the ribbon that is shown, where not all have room.
    group: usize,
    /// What Strg+C or Strg+X took last.
    clipboard: Option<Clip>,
    /// The clipboard of all programs; `None` in tests, which must not touch it.
    system: Option<hypatia_clipboard::Clipboard>,
    /// It could not take what was copied here last.
    only_here: bool,
    /// Files being dropped: they come one by one under X11.
    dropping: Vec<PathBuf>,
    /// To be run after this message.
    later: Option<Task<Msg>>,
    /// Steps for Strg+Z outside a formula: regions before each change, and where the user was.
    history: Vec<Step>,
    /// What Strg+Z took back outside a formula, for Strg+Y; any other change forgets it.
    future: Vec<Undone>,
    /// Strg+Eingabe took the region with the cursor as a whole: where the cursor was, to go back.
    stepped_out: Option<(usize, Focus)>,
    /// Rasterised regions for the scale they were made at.
    cache: RefCell<Cache>,
    /// The paper with its grid, and the scroll bars.
    paper_drawn: Kept<PaperLook>,
    /// The region with an error the mouse was over when the window was drawn.
    told: Cell<Option<usize>>,
    bars_drawn: Kept<view::BarsLook>,
}

/// Where the cursor was last in a plot: a click into the graph brings it back.
#[derive(Clone)]
struct LastField {
    slot: PlotSlot,
    cursor: hypatia_edit::Cursor,
    /// The last field of an expression or its unit: at a limit, styles apply to its curves.
    name: PlotSlot,
}

struct Writing {
    region: usize,
    editor: TextEditor,
    /// As in [`Editing`].
    before: Option<Vec<hypatia_model::Region>>,
    new_at: Option<(f32, f32)>,
    /// The x that Up and Down keep to, in page coordinates.
    column: Option<f32>,
    /// The cursor is at the end of a wrapped line, not at the start of the next one.
    line_end: bool,
    /// The text as the sheet got it last.
    last: hypatia_model::Text,
}

/// The text around a formula being edited.
struct Host {
    writing: Writing,
    /// The place in front of the formula, and its id.
    at: usize,
    id: u32,
    /// What it was, with its format, when the cursor came into it.
    start: (hypatia_model::Expr, Option<hypatia_model::ResultFormat>),
}

/// Parts of a formula and whole regions are pasted differently.
enum Clip {
    /// And as other programs get it: with the results that are shown.
    Expr(hypatia_model::Expr, String),
    /// With the end of its last paragraph or without.
    Text(hypatia_model::Text, bool),
    Regions(Vec<hypatia_model::Region>),
}

struct Editing {
    region: usize,
    editor: Editor,
    /// The regions as they were before this edit, recorded for Strg+Z at the first change.
    before: Option<Vec<hypatia_model::Region>>,
    /// For a region typed at the crosshair: where the crosshair was. Undo goes back there.
    new_at: Option<(f32, f32)>,
    /// The field of a plot this formula belongs to; `None` for a math region.
    slot: Option<PlotSlot>,
    /// For a formula in a text: that text.
    host: Option<Box<Host>>,
}

/// The regions of a step. Those that are the same in the step before are there only once: else a hundred
/// steps of a long sheet need hundreds of megabytes.
struct Regions(Vec<std::sync::Arc<hypatia_model::Region>>);

impl Regions {
    fn new(regions: Vec<hypatia_model::Region>, before: Option<&Self>) -> Self {
        let before: HashMap<_, _> = before.iter().flat_map(|b| &b.0).map(|r| (r.id, r)).collect();
        let shared = |r: hypatia_model::Region| match before.get(&r.id) {
            Some(b) if ***b == r => std::sync::Arc::clone(b),
            _ => std::sync::Arc::new(r),
        };
        Regions(regions.into_iter().map(shared).collect())
    }

    fn to_vec(&self) -> Vec<hypatia_model::Region> {
        self.0.iter().map(|r| (**r).clone()).collect()
    }

    fn are(&self, regions: &[hypatia_model::Region]) -> bool {
        self.0.len() == regions.len() && self.0.iter().zip(regions).all(|(a, b)| **a == *b)
    }
}

/// One step back: the regions as they were, and where the user was then.
struct Step {
    regions: Regions,
    focus: Focus,
    /// The sheet's settings, if this step changed them.
    settings: Option<hypatia_model::Settings>,
    /// The header or footer the user was in, and on which page.
    zone: (Zone, usize),
}

/// A step that was taken back: how it was before that.
struct Undone {
    step: Step,
    /// The formula or text that was open, if what was typed there can be typed again.
    editing: Option<Editing>,
    writing: Option<Writing>,
}

#[derive(Debug, Clone)]
enum Focus {
    /// In a formula, with the cursor here.
    Field {
        region: usize,
        field: Field,
        cursor: hypatia_edit::Cursor,
    },
    /// In a text, at this place.
    Text {
        region: usize,
        at: usize,
    },
    /// At a picture that was clicked.
    Picture(usize),
    Crosshair((f32, f32)),
    Selection(Vec<usize>),
}

/// A rectangle; its upper or lower side may be left out.
fn outline(r: Rectangle, upper: bool, lower: bool) -> Path {
    if upper && lower {
        return Path::rectangle(r.position(), r.size());
    }
    let (right, bottom) = (r.x + r.width, r.y + r.height);
    Path::new(|p| {
        let mut line = |a: Point, b: Point| {
            p.move_to(a);
            p.line_to(b);
        };
        line(r.position(), Point::new(r.x, bottom));
        line(Point::new(right, r.y), Point::new(right, bottom));
        if upper {
            line(r.position(), Point::new(right, r.y));
        }
        if lower {
            line(Point::new(r.x, bottom), Point::new(right, bottom));
        }
    })
}

/// A press of the left mouse button, in page coordinates.
struct Drag {
    from: (f32, f32),
    now: (f32, f32),
    /// The same two on the sheet as drawn, with the margins and gaps between the pages.
    seen: ((f32, f32), (f32, f32)),
    /// Screen distance moved so far: below a few pixels it is a click.
    moved: bool,
    /// Regions being moved; empty: a selection rectangle.
    regions: Vec<usize>,
    /// Selecting inside this formula instead.
    inside: Option<usize>,
    /// Dragging a handle instead.
    resize: Option<Resize>,
}

#[derive(Clone, Copy)]
struct Resize {
    region: usize,
    /// How large the text or picture was; of a plot, its graph.
    from: (f32, f32),
    side: Side,
}

/// Where a handle is, and so what it changes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    Right,
    Bottom,
    /// Both; only plots have it.
    Corner,
}

/// A handle of a text box, picture or plot, in page coordinates.
struct Grip {
    region: usize,
    x: f32,
    y: f32,
    side: Side,
}

const MAX_HISTORY: usize = 100;

/// The largest picture of a region: pixels in all, and on one side.
const MOST_PIXELS: f32 = 16e6;
const MOST_SIDE: f32 = 8000.0;

/// Drawn regions by content, so that editing one region redraws only that one.
#[derive(Default)]
struct Cache {
    scale: f32,
    /// Each with the drawing of the window that last needed it.
    parts: HashMap<u64, (Option<Raster>, u64)>,
    /// Counts the drawings of the window.
    turn: u64,
}

/// Pictures of regions no longer in view are kept until there are so many bytes of them: at a high zoom a
/// long sheet would need gigabytes.
const MOST_KEPT: f32 = 64e6;

impl Cache {
    /// The window is about to be drawn once more.
    fn next_turn(&mut self) {
        self.turn += 1;
        let bytes = |r: &Option<Raster>| r.as_ref().map_or(0.0, |r| r.width * r.height * 4.0);
        if self.parts.values().map(|(r, _)| bytes(r)).sum::<f32>() > MOST_KEPT {
            let last = self.turn - 1;
            self.parts.retain(|_, (_, seen)| *seen >= last);
        }
    }
}

/// A part of the window that is drawn again only when it looks different. The rest of a canvas is always
/// drawn again, with all that is under it: without a graphics card that takes far longer than a key.
struct Kept<K> {
    look: RefCell<Option<K>>,
    drawn: canvas::Cache,
}

impl<K> Default for Kept<K> {
    fn default() -> Self {
        Kept { look: RefCell::new(None), drawn: canvas::Cache::new() }
    }
}

impl<K: PartialEq> Kept<K> {
    fn draw(
        &self,
        renderer: &Renderer,
        size: Size,
        look: K,
        draw: impl FnOnce(&mut Frame),
    ) -> Geometry {
        if self.look.borrow().as_ref() != Some(&look) {
            self.drawn.clear();
            *self.look.borrow_mut() = Some(look);
        }
        self.drawn.draw(renderer, size, draw)
    }
}

/// All that the drawing of the paper depends on.
#[derive(PartialEq)]
struct PaperLook {
    left: f32,
    top: f32,
    zoom: f32,
    dpi: f32,
    pages: usize,
    zone: (Zone, usize),
    /// Its width, height and grid.
    paper: [f32; 3],
    /// Where the grid is on the first page.
    grid: [f32; 4],
    /// Top and bottom of the header or footer that is being edited, and its room.
    band: Option<([f32; 2], Rectangle)>,
}

#[derive(Clone)]
struct Raster {
    handle: Handle,
    /// Pieces of it, by their columns and rows: of a region that crosses a page break. They are kept, as
    /// one made anew for each picture of the window would each time be another one to draw.
    cuts: std::rc::Rc<RefCell<HashMap<[usize; 4], Handle>>>,
    width: f32,
    height: f32,
    offset: (f32, f32),
    /// 1, or less for one drawn with fewer pixels than the screen has there.
    fit: f32,
}

impl Raster {
    /// What of it one device pixel is, and how it is brought to the screen.
    fn filter(&self) -> FilterMethod {
        if self.fit < 1.0 { FilterMethod::Linear } else { FilterMethod::Nearest }
    }
}

#[derive(Debug, Clone)]
enum Msg {
    Wheel(ScrollDelta, Option<Point>),
    /// With the keys held: the keyboard's own events come another way and can be late.
    Press(Point, keyboard::Modifiers),
    Drag(Point),
    Release(Point, keyboard::Modifiers),
    Key(keyboard::Event),
    Dpi(f32),
    Resized(Size),
    /// The file picked as a picture, or why it could not be read; `None` if cancelled.
    Picture(Option<Result<Vec<u8>, String>>),
    /// The "Save as" dialog was closed with this file, or cancelled.
    SaveAs(Option<PathBuf>),
    /// Where the PDF is to go.
    Pdf(Option<PathBuf>),
    /// The worksheet picked in the dialog of Strg+O.
    Open(Option<PathBuf>),
    /// Files were dropped at this point of the window.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "the window tells it there"))]
    Dropped(Vec<PathBuf>, Point),
    /// One of them, where they come without the place; it is asked for after the last.
    DroppedFile(PathBuf),
    DroppedAll,
    /// The printer's program took it, or why not.
    Printed(Result<String, String>),
    /// There are results from the background.
    Calculated,
    /// Every two seconds: keep a recovery copy of unsaved changes.
    Tick,
    /// The window is to be closed, by its button or by the desktop.
    Close,
    Answer(Answer),
    /// A tab of the ribbon was clicked.
    Tab(Tab),
    /// Open this menu, or close the open one.
    Menu(Option<Menu>),
    /// A button of the ribbon.
    Tool(Tool),
    /// The right mouse button.
    Context(Point),
    /// The window lost the keyboard.
    Left,
    /// The fields of the status bar.
    Find(String),
    Replacement(String),
    /// Search on, or back.
    FindNext(bool),
    Replace,
    Choose(bar::Choice),
    FocusField(&'static str),
    /// By so many steps.
    Zoom(f32),
    /// The slider of the zoom.
    ZoomTo(f32),
    /// Something is held over the edge of the view: it moves on.
    Pull,
    /// Other groups of the ribbon, by so many.
    Groups(i32),
}

/// The colours of fields, lists, checkboxes and tooltips. Always these light ones, like the ribbon and
/// the paper: without a theme iced takes a dark one if the desktop is dark.
fn colours() -> Theme {
    static COLOURS: std::sync::LazyLock<Theme> = std::sync::LazyLock::new(|| {
        let palette = iced::theme::Palette {
            background: Color::WHITE,
            text: Color::from_rgb(0.1, 0.1, 0.1),
            primary: Color::from_rgb(0.2, 0.42, 0.75),
            ..iced::theme::Palette::LIGHT
        };
        Theme::custom("Hypatia", palette)
    });
    COLOURS.clone()
}

/// The name proposed for the PDF of a worksheet: not that of one from elsewhere.
fn pdf_beside(path: &std::path::Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let name = |i: usize| match i {
        0 => path.with_extension("pdf"),
        1 => path.with_file_name(format!("{stem}-hypatia.pdf")),
        _ => path.with_file_name(format!("{stem}-hypatia-{i}.pdf")),
    };
    let ours = |p: &PathBuf| !p.exists() || crate::pdf::is_own(p);
    (0..100).map(name).find(ours).unwrap_or_else(|| name(0))
}

/// The name of a file, with its ending. A dot in the name (`Übung 2.5`) does not make one.
fn with_ending(path: PathBuf, ending: &str) -> PathBuf {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ending)) {
        return path;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(ending);
    path.with_file_name(name)
}

/// Why a worksheet was not saved.
enum Refused {
    /// Somebody else has written to the file.
    Changed,
    Why(String),
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Self::Why(why)
    }
}

/// A file for the bar: its name, and the whole path on the next line.
fn short(path: &std::path::Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    format!("{name}\n{}", path.display())
}

pub fn run(file: Option<PathBuf>) -> iced::Result {
    let done = iced::application(move || App::new(file.as_ref()), App::update, App::view)
        .title(App::title)
        .theme(|_: &App| colours())
        // Buttons and bars are as wide as their words in this font: with the system's they may be cut off.
        .font(hypatia_layout::face(hypatia_layout::FaceId::Text).bytes())
        // Signs like → and ▼ on buttons, which not every system has.
        .font(hypatia_layout::face(hypatia_layout::FaceId::Math).bytes())
        .default_font(iced::Font::with_name("Noto Sans"))
        .subscription(|a: &App| {
            let every = |ms: u64| iced::time::every(std::time::Duration::from_millis(ms));
            let pull =
                if a.pulls() { every(30).map(|_| Msg::Pull) } else { iced::Subscription::none() };
            iced::Subscription::batch([
                pull,
                event::listen_with(|e, status, _| match e {
                    // Typed into the search field.
                    Event::Keyboard(keyboard::Event::KeyPressed { .. })
                        if status == event::Status::Captured =>
                    {
                        None
                    }
                    Event::Window(window::Event::Opened { size, .. }) => Some(Msg::Resized(size)),
                    Event::Window(window::Event::Resized(s)) => Some(Msg::Resized(s)),
                    Event::Window(window::Event::Rescaled(s)) => Some(Msg::Dpi(s)),
                    Event::Window(window::Event::FileDropped(path)) => Some(Msg::DroppedFile(path)),
                    Event::Window(window::Event::Unfocused) => Some(Msg::Left),
                    Event::Window(window::Event::CloseRequested) => Some(Msg::Close),
                    Event::Keyboard(k) => Some(Msg::Key(programs::as_elsewhere(k))),
                    _ => None,
                }),
                every(2000).map(|_| Msg::Tick),
            ])
        })
        .window(window::Settings {
            size: Size::new(1000.0, 800.0),
            min_size: Some(Size::new(480.0, 300.0)),
            // It asks first, if there are changes.
            exit_on_close_request: false,
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: "hypatia".into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run();
    // iced does not drop the sheet.
    hypatia_cas::shut_down();
    done
}

/// Let the user choose a picture file, and read it.
async fn pick_picture() -> Option<Result<Vec<u8>, String>> {
    let endings = ["png", "jpg", "jpeg", "bmp", "gif", "PNG", "JPG", "JPEG", "BMP", "GIF"];
    let file = rfd::AsyncFileDialog::new()
        .set_title("Bild suchen")
        .add_filter("Bilddateien", &endings)
        .pick_file()
        .await?;
    Some(files::read_at_most(file.path(), hypatia_mcdx::MAX_ENTRY_BYTES).map_err(|e| e.to_string()))
}

/// Let the user choose where to save, starting in the worksheet's folder.
async fn pick_save_path(
    title: &str,
    (files, ending): (&str, &str),
    start: Option<PathBuf>,
    name: String,
) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(files, &[ending])
        .set_file_name(name);
    if let Some(dir) = start.filter(|d| d.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    Some(dialog.save_file().await?.path().to_path_buf())
}

/// Let the user choose a worksheet to open, starting in the folder of this one.
async fn pick_worksheet(start: Option<PathBuf>) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("Öffnen")
        .add_filter("Arbeitsblätter", &["mcdx", "MCDX"]);
    if let Some(dir) = start.filter(|d| d.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    Some(dialog.pick_file().await?.path().to_path_buf())
}

/// How long a key may wait for the answer to a new `→`, so that quick ones do not flicker.
const PATIENCE: std::time::Duration = std::time::Duration::from_millis(50);

impl App {
    fn new(file: Option<&PathBuf>) -> (Self, Task<Msg>) {
        let recovery = files::recovery_path(file.map(PathBuf::as_path));
        let (wake, woken) = iced::futures::channel::mpsc::unbounded();
        let engine = || {
            let wake = wake.clone();
            Background::new(PATIENCE, move || {
                // The window may be gone already.
                let _ = wake.unbounded_send(());
            })
        };
        let (mut app, task) = Self::with_engine(file, recovery, &engine);
        app.system = Some(hypatia_clipboard::Clipboard::default());
        let tasks = [task, Task::run(woken, |()| Msg::Calculated), programs::drops()];
        (app, Task::batch(tasks))
    }

    /// Never shows anything before it is worked out.
    #[cfg(test)]
    fn with_recovery(file: Option<&PathBuf>, recovery: PathBuf) -> (Self, Task<Msg>) {
        Self::with_engine(file, recovery, &Background::patient)
    }

    fn title(&self) -> String {
        let changed = if self.changed { "• " } else { "" };
        let busy = if self.sheet.waiting() { " (rechnet)" } else { "" };
        format!("{changed}{} – Hypatia{busy}", self.name)
    }

    /// Show the results that came.
    fn calculated(&mut self) {
        if self.sheet.take_news() {
            self.forget_pictures();
        }
    }

    /// Do what waited for the results. After every message: the last one can also come in while
    /// something else has the sheet worked out.
    fn do_what_waited(&mut self) {
        if self.sheet.waiting() || self.asked.is_some() {
            return;
        }
        if let Some((generation, path)) = self.unfinished.take()
            && generation == self.generation.get()
            && self.path.as_ref() == Some(&path)
            // Nobody else wrote to it.
            && files::checksum_of(&path) == self.known
        {
            self.save_to(path);
        }
        if let Some(path) = self.export_later.take() {
            self.write_pdf(path);
        }
        if std::mem::take(&mut self.print_later) {
            self.print();
        }
    }

    fn with_engine(
        file: Option<&PathBuf>,
        recovery: PathBuf,
        engine: &dyn Fn() -> Background,
    ) -> (Self, Task<Msg>) {
        let keyboard = Keyboard::austrian();
        let mut status =
            hypatia_cas::missing().unwrap_or("Klicken und tippen. Strg+S speichert.".into());
        let mut changed = false;
        let read = file.map(|f| files::read_worksheet(f));
        let known = match (&read, file) {
            (Some(Ok(b)), _) => Some(files::checksum(b)),
            (_, Some(f)) => files::checksum_of(f),
            _ => None,
        };
        // Unsaved changes from last time win over the file they were made to, and say so.
        let (mut unsaved, found) =
            files::Unsaved::open(&recovery, file.map(PathBuf::as_path), known);
        let (mut recovered, mut others) = (None, found.others);
        if let Some(b) = found.changes {
            unsaved.belongs_to(known, true);
            recovered = Sheet::from_bytes_with(b, engine()).ok();
            if recovered.is_none() {
                let new = unsaved.for_file(file.map(PathBuf::as_path));
                others.push(std::mem::replace(&mut unsaved, new));
            }
        }
        let opening = recovered.is_some();
        if found.elsewhere {
            status =
                "Schon in einem anderen Fenster offen.\nNur in einem davon weiterarbeiten.".into();
        }
        let (sheet, message) = match (recovered, read) {
            (Some(s), _) => {
                changed = true;
                status = "Änderungen wiederhergestellt.\nSie sind noch nicht gespeichert. \
                          Beim Schließen ohne Speichern werden sie verworfen."
                    .into();
                (s, None)
            }
            (None, None) => (Sheet::empty_with(engine()), None),
            (None, Some(read)) => {
                let open = |b| Sheet::from_bytes_with(b, engine()).map_err(|e| e.to_string());
                match (read.and_then(open), file) {
                    (Err(e), Some(f)) => (
                        Sheet::empty_with(engine()),
                        Some(format!("Nicht geöffnet: {e}\n{}", f.display())),
                    ),
                    (s, _) => (s.unwrap_or_else(|_| Sheet::empty_with(engine())), None),
                }
            }
        };
        // One that could not be opened is not overwritten by what is saved: this is a new sheet. One that is
        // not there yet gets its name.
        let file = file.filter(|f| message.is_none() || !f.exists());
        let known = known.filter(|_| file.is_some());
        if !opening {
            if file.is_none() && message.is_some() {
                unsaved = unsaved.for_file(None);
            }
            unsaved.belongs_to(known, false);
        }
        let mut sheet = sheet;
        if let Some(p) = sheet.problems() {
            status = if changed { format!("{status}\n{p}") } else { p };
        }
        // A recovered one belongs to that file, too.
        sheet.set_file(files::file_info(file.map(PathBuf::as_path)));
        let name = file
            .and_then(|f| f.file_name())
            .map_or("Unbenannt".into(), |n| n.to_string_lossy().into_owned());
        let left = file.map_or("Unbenannt".to_owned(), |_| name.clone());
        let others: Vec<_> = others.into_iter().map(|u| u.hand_over(&left)).collect();
        let app = Self {
            name,
            path: file.cloned(),
            generation: Cell::new(0),
            recovered: 0,
            backed_up: false,
            copying: None,
            copy_failed: false,
            unsaved,
            opening,
            known,
            sheet,
            message,
            status,
            changed,
            zoom: 1.0,
            dpi: 1.0,
            scroll: (0.0, 0.0),
            view: Size::new(1000.0, 800.0),
            mods: keyboard::Modifiers::default(),
            altgr: false,
            keyboard,
            #[cfg(target_os = "linux")]
            layout: None,
            editing: None,
            writing: None,
            framed: None,
            asking: None,
            ask: false,
            ask_save: false,
            ask_pdf: false,
            pdf: None,
            ask_open: false,
            closing: false,
            leaving: false,
            asked: (!others.is_empty()).then_some(Question::Found(others)),
            answer: 0,
            unfinished: None,
            export_later: None,
            print_later: false,
            ribbon: std::env::var_os("HYPATIA_LAB_WORK").is_none()
                || std::env::var_os("HYPATIA_LAB_RIBBON").is_some(),
            tab: Tab::Math,
            menu: None,
            word: None,
            picked: None,
            context: Point::ORIGIN,
            tips: None,
            by_letter: false,
            alt_alone: false,
            icons: RefCell::default(),
            search: find::Search::default(),
            ask_focus: None,
            crosshair: None,
            outside: None,
            last_press: None,
            selected: vec![],
            fields: HashMap::new(),
            drag: None,
            pointer: Point::ORIGIN,
            sliding: None,
            placed: false,
            turned: 0.0,
            group: 0,
            clipboard: None,
            system: None,
            only_here: false,
            dropping: vec![],
            later: None,
            history: vec![],
            future: vec![],
            stepped_out: None,
            cache: RefCell::default(),
            paper_drawn: Kept::default(),
            told: Cell::new(None),
            bars_drawn: Kept::default(),
        };
        let dpi = window::latest().and_then(window::scale_factor).map(Msg::Dpi);
        (app, dpi)
    }

    /// Height of what the ribbon takes from the top of the window.
    fn top(&self) -> f32 {
        if self.ribbon { RIBBON } else { 0.0 }
    }

    /// Strg+S: save where the worksheet came from, or as a new file in ~/Documents/Hypatia.
    fn save(&mut self) {
        let path = self.path.clone().unwrap_or_else(files::new_file_name);
        self.save_to(path);
    }

    /// Strg+P: ask where the PDF of the worksheet is to go.
    fn export_pdf(&mut self) {
        self.ask_pdf = true;
    }

    /// Where the last one went, else beside the worksheet (a new one goes to ~/Documents/Hypatia).
    fn pdf_proposed(&self) -> PathBuf {
        if let Some(path) = &self.pdf {
            return path.clone();
        }
        let path = self.path.clone().unwrap_or_else(files::new_file_name);
        if self.path.is_none() {
            let _ = path.parent().map(std::fs::create_dir_all);
        }
        pdf_beside(&path)
    }

    /// The dialog for the PDF was closed.
    fn pdf_to(&mut self, path: Option<PathBuf>) {
        let Some(path) = path else {
            self.status = "Kein PDF geschrieben.".into();
            return;
        };
        let full = with_ending(path.clone(), "pdf");
        self.pdf = Some(full.clone());
        // The dialog has only asked about the name without the ending: once more, with the whole name.
        if full != path && full.exists() {
            self.status = format!("Gibt es schon: {}", short(&full));
            self.ask_pdf = true;
        } else {
            self.write_pdf(full);
        }
    }

    fn write_pdf(&mut self, path: PathBuf) {
        if self.sheet.waiting() {
            self.export_later = Some(path);
            self.status = "PDF folgt, sobald alles fertig ist.".into();
            return;
        }
        match crate::pdf::export(&self.sheet).and_then(|b| files::write_atomic(&path, &b)) {
            Ok(()) => self.status = format!("PDF geschrieben: {}", short(&path)),
            Err(e) => self.status = format!("PDF nicht geschrieben: {e}"),
        }
    }

    /// Strg+Umschalt+P: print the worksheet (its PDF through `lp`, else `lpr`) on the default printer.
    fn print(&mut self) {
        if self.sheet.waiting() {
            self.print_later = true;
            self.status = "Druckt, sobald alles fertig ist.".into();
            return;
        }
        match crate::pdf::export(&self.sheet) {
            Ok(pdf) => self.send_to_printer(pdf),
            Err(e) => self.status = format!("Nicht gedruckt: {e}"),
        }
    }

    /// Strg+Umschalt+S: ask where to save.
    fn ask_save_as(&mut self) {
        self.ask_save = true;
    }

    /// Write the worksheet to `path`; from then on this is the worksheet's file.
    fn save_to(&mut self, path: PathBuf) {
        self.store(path, false);
    }

    /// The same. `over`: also over what somebody else has written there. What does not work is asked, as
    /// the user would go on or close the window with only a line in the status bar.
    fn store(&mut self, path: PathBuf, over: bool) {
        // Headers and footers show the new name and today.
        let new = files::file_info(Some(&path));
        let saved = files::day(std::time::SystemTime::now());
        let old = self.sheet.file().clone();
        self.sheet.set_file(crate::sheet::FileInfo { saved, ..new });
        match self.write_to(&path, over) {
            Ok(()) => {
                self.asked = None;
                self.closing = std::mem::take(&mut self.leaving);
            }
            Err(refused) => {
                self.sheet.set_file(old);
                match refused {
                    Refused::Changed => {
                        self.status = "Nicht gespeichert: inzwischen geändert.".into();
                        self.ask(Question::Changed(path));
                    }
                    Refused::Why(why) => {
                        self.status = format!("Nicht gespeichert.\n{why}");
                        self.ask(Question::Failed(path, why, over));
                    }
                }
            }
        }
        self.forget_pictures();
    }

    fn write_to(&mut self, path: &std::path::Path, over: bool) -> Result<(), Refused> {
        let moved = self.path.as_deref() != Some(path);
        // Else it would come back after it is removed below.
        self.copied(true);
        let bytes = self.sheet.to_bytes()?;
        let mut note = String::new();
        // A file chosen in the dialog was already confirmed for overwriting there.
        if !moved {
            let now = files::checksum_of(path);
            if now.is_some() && now != self.known {
                if !over {
                    return Err(Refused::Changed);
                }
                let bak = files::backup_again(path)
                    .map_err(|e| format!("Die andere Fassung kann nicht gesichert werden. {e}"))?;
                note = format!("\nAndere Fassung gesichert als {}", bak.display());
            } else if !self.backed_up {
                let bak = files::backup_once(path)
                    .map_err(|e| format!("Das Original kann nicht gesichert werden. {e}"))?;
                if let Some(bak) = bak {
                    note = format!("\nOriginal gesichert als {}", bak.display());
                }
            }
            self.backed_up = true;
        }
        if (moved || self.known.is_none())
            && let Some(dir) = path.parent()
        {
            // One that was there and is gone is another matter: a stick that was pulled out.
            let _ = std::fs::create_dir_all(dir);
        }
        files::write_atomic(path, &bytes)?;
        self.known = Some(files::checksum(&bytes));
        // The recovery copy is no longer needed; a saved new worksheet gets its own from now on.
        self.unsaved.forget();
        if moved {
            self.unsaved = self.unsaved.for_file(Some(path));
            self.pdf = None;
        }
        self.unsaved.belongs_to(self.known, false);
        (self.opening, self.copy_failed) = (false, false);
        self.recovered = self.generation.get();
        self.status = format!("Gespeichert: {}{note}", short(path));
        self.unfinished = None;
        if self.sheet.waiting() {
            // In front of the path, which can be long.
            self.status = format!("Gespeichert, Ergebnisse folgen: {}{note}", short(path));
            self.unfinished = Some((self.generation.get(), path.to_path_buf()));
        }
        self.name =
            path.file_name().map_or(self.name.clone(), |n| n.to_string_lossy().into_owned());
        self.path = Some(path.to_path_buf());
        self.backed_up = true;
        self.changed = false;
        Ok(())
    }

    /// The dialog of "Speichern unter" was closed.
    fn save_as(&mut self, path: Option<PathBuf>) {
        let Some(path) = path else {
            if std::mem::take(&mut self.leaving) {
                self.status = "Nicht gespeichert und nicht geschlossen.\nStrg+S speichert auch \
                               ohne Dialog, in Documents/Hypatia."
                    .into();
            }
            return;
        };
        let full = with_ending(path.clone(), "mcdx");
        // The dialog has only asked about the name without the ending.
        if full != path && full.exists() && self.path.as_ref() != Some(&full) {
            self.ask(Question::Exists(full));
        } else {
            self.save_to(full);
        }
    }

    /// Every two seconds.
    fn tick(&mut self) {
        if std::mem::take(&mut self.opening) {
            self.unsaved.belongs_to(self.known, false);
        }
        self.copy_for_recovery();
    }

    /// Keep a copy of unsaved changes, so that a crash loses at most two seconds. It is written while the user
    /// goes on. Not while the last one is still on its way.
    fn copy_for_recovery(&mut self) {
        self.copied(false);
        let now = self.generation.get();
        if self.copying.is_some() || !self.changed || now == self.recovered {
            return;
        }
        let (bytes, path) = (self.sheet.to_write(), self.unsaved.path.clone());
        let write = move || {
            let _ = path.parent().map(std::fs::create_dir_all);
            files::write_atomic(&path, &bytes()?)
        };
        self.copying = Some((now, std::thread::spawn(write)));
    }

    /// Note how writing the copy went, if it is done or with `wait`.
    fn copied(&mut self, wait: bool) {
        let Some((generation, writing)) = self.copying.take_if(|c| wait || c.1.is_finished())
        else {
            return;
        };
        match writing.join().unwrap_or_else(|_| Err("Fehler beim Schreiben.".into())) {
            Ok(()) => (self.recovered, self.copy_failed) = (generation, false),
            // Tried again every two seconds, said once.
            Err(e) => {
                if !std::mem::replace(&mut self.copy_failed, true) {
                    self.status = format!("Keine Sicherung gegen Abstürze.\n{e} Bitte speichern.");
                }
            }
        }
    }

    fn to_page(&self, p: Point) -> (f32, f32) {
        let (x, drawn) = self.drawn_at(p);
        (x, self.sheet.paper().unshow(drawn))
    }

    /// A window point on the sheet as drawn, page below page.
    fn drawn_at(&self, p: Point) -> (f32, f32) {
        ((p.x - self.page_left()) / self.zoom, p.y / self.zoom + self.scroll.1)
    }

    /// How many pages the sheet has: the regions and the crosshair decide.
    fn pages(&self) -> usize {
        let paper = self.sheet.body();
        // In a header or footer the crosshair of the sheet is only put aside.
        let own = if self.sheet.zone().0 == Zone::Sheet { self.crosshair } else { self.outside };
        let low = own.map_or(0.0, |(_, y)| y + paper.top + paper.bottom());
        paper.pages(self.sheet.height.max(low))
    }

    /// Record the current regions as an undo step, to come back to `focus`.
    fn remember(&mut self, focus: Focus) {
        self.push_step(self.sheet.regions(), focus, None);
    }

    fn push_step(
        &mut self,
        regions: Vec<hypatia_model::Region>,
        focus: Focus,
        settings: Option<hypatia_model::Settings>,
    ) {
        self.future.clear();
        let regions = self.shared(regions);
        self.add_step(Step { regions, focus, settings, zone: self.sheet.zone() });
    }

    /// The regions for a step, sharing what the last one has, too.
    fn shared(&self, regions: Vec<hypatia_model::Region>) -> Regions {
        let last = self.history.last().or(self.future.last().map(|u| &u.step));
        Regions::new(regions, last.map(|s| &s.regions))
    }

    /// Without forgetting what Strg+Y would bring back.
    fn add_step(&mut self, step: Step) {
        self.history.push(step);
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
        }
    }

    /// Where the user is now, if in a formula.
    fn field(&self) -> Option<Focus> {
        if let Some(w) = &self.writing {
            return Some(Focus::Text { region: w.region, at: w.editor.cursor() });
        }
        if let Some(region) = self.framed {
            return Some(Focus::Picture(region));
        }
        let e = self.editing.as_ref()?;
        Some(Focus::Field { region: e.region, field: e.field(), cursor: e.editor.cursor().clone() })
    }

    /// Whether a step would change nothing.
    fn is_now(&self, s: &Step) -> bool {
        // A result that came since is no change.
        let plain = |r: &hypatia_model::Region| {
            let mut r = r.clone();
            r.forget_results();
            r
        };
        let now = &self.sheet.worksheet;
        s.regions.0.len() == now.regions.len()
            && (s.regions.0.iter().zip(&now.regions))
                .all(|(a, b)| **a == *b || plain(a) == plain(b))
            && s.settings.as_ref().is_none_or(|s| *s == now.settings)
    }

    /// After a change from outside of the formula with the cursor: what is typed next is a step of
    /// its own, and undo starts with that change.
    fn typing_is_a_new_step(&mut self) {
        let before = Some(self.sheet.regions());
        if let Some(e) = &mut self.editing {
            let mut editor = Editor::new(e.editor.expr().clone());
            editor.set_cursor(e.editor.cursor().clone());
            e.editor = editor;
            match &mut e.host {
                Some(h) => (h.writing.before, h.writing.new_at) = (before, None),
                None => (e.before, e.new_at) = (before, None),
            }
        }
    }

    /// Where the user is.
    fn place(&self) -> Focus {
        let at = self.crosshair.map(Focus::Crosshair);
        self.field().or(at).unwrap_or_else(|| Focus::Selection(self.selected.clone()))
    }

    /// The sheet as it is, to come back to with Strg+Y.
    fn as_it_is(&mut self) -> Undone {
        let step = Step {
            regions: self.shared(self.sheet.regions()),
            focus: self.place(),
            settings: None,
            zone: self.sheet.zone(),
        };
        let editing = self.editing.take_if(|e| {
            e.host.is_none() && (e.editor.can_redo() || e.slot.is_none() && e.editor.is_empty())
        });
        let writing = self.writing.take_if(|w| w.editor.can_redo() || w.editor.is_empty());
        // An empty one goes, as when it is left.
        let empty = match (&editing, &writing) {
            (Some(e), _) if e.slot.is_none() && e.editor.is_empty() => Some(e.region),
            (_, Some(w)) if w.editor.is_empty() => Some(w.region),
            _ => None,
        };
        if let Some(region) = empty.filter(|r| !self.sheet.is_as_in_the_file(*r)) {
            self.sheet.remove(region);
            self.prune();
        }
        Undone { step, editing, writing }
    }

    /// Strg+Z outside a formula (or inside one with nothing left to undo there).
    fn undo_regions(&mut self) {
        self.tidy_formula();
        let mut undone = self.as_it_is();
        if self.finish() || !undone.step.regions.are(&self.sheet.worksheet.regions) {
            let created = self.history.last().is_some_and(|s| self.is_now(s));
            // Leaving removed an empty formula: that was this undo. The step that created it,
            // now matching what is on screen, only says where the user was before.
            let new_at = (undone.editing.as_ref().and_then(|e| e.new_at))
                .or(undone.writing.as_ref().and_then(|w| w.new_at));
            if let Some(step) = self.history.pop_if(|_| created) {
                self.go_to_zone(step.zone);
                self.focus(step.focus);
            } else if let Some(at) = new_at {
                self.focus(Focus::Crosshair(at));
            }
            self.future.push(undone);
            return;
        }
        // Steps that would change nothing visible are skipped.
        let step = loop {
            match self.history.pop() {
                Some(s) if self.is_now(&s) => continue,
                other => break other,
            }
        };
        let Some(step) = step else {
            self.status = "Nichts rückgängig zu machen.".into();
            return;
        };
        if let Some(s) = step.settings {
            undone.step.settings = Some(std::mem::replace(&mut self.sheet.worksheet.settings, s));
        }
        self.future.push(undone);
        self.sheet.restore(step.regions.to_vec());
        self.changed = true;
        self.prune();
        self.go_to_zone(step.zone);
        self.focus(step.focus);
    }

    /// Strg+Y with nothing to repeat in the formula or text itself.
    fn redo_regions(&mut self) {
        let Some(Undone { step, mut editing, mut writing }) = self.future.pop() else {
            self.status = "Nichts zu wiederholen.".into();
            return;
        };
        let focus = self.place();
        self.finish();
        let regions = self.sheet.regions();
        let old = step.settings.map(|s| std::mem::replace(&mut self.sheet.worksheet.settings, s));
        let zone = self.sheet.zone();
        let own = self.shared(regions.clone());
        self.add_step(Step { regions: own, focus, settings: old, zone });
        self.sheet.restore(step.regions.to_vec());
        self.changed = true;
        self.prune();
        self.go_to_zone(step.zone);
        self.focus(step.focus);
        // An empty one was new: its first letter comes with it. In another one this is a step of its own.
        let own = Some(self.sheet.regions());
        if let Some(e) = &mut editing {
            let new = e.slot.is_none() && e.editor.is_empty();
            e.before = own.filter(|_| !new);
            (self.editing, self.crosshair) = (editing, None);
            if new && self.editing.as_ref().is_some_and(|e| e.editor.can_redo()) {
                self.edit(vec![Command::Redo]);
            }
        } else if let Some(w) = &mut writing {
            let new = w.editor.is_empty();
            w.before = own.filter(|_| !new);
            (self.writing, self.editing, self.crosshair) = (writing, None, None);
            if new && self.writing.as_ref().is_some_and(|w| w.editor.can_redo()) {
                self.redo_text();
            }
        } else if self.crosshair.is_some() {
            self.go_into_the_new_one(&regions);
        }
    }

    /// After Strg+Y: the cursor goes to the end of the only formula or text that is not as it was.
    fn go_into_the_new_one(&mut self, before: &[hypatia_model::Region]) {
        let known = |r: &hypatia_model::Region| {
            before.iter().any(|b| b.id == r.id && b.content == r.content)
        };
        let regions = &self.sheet.worksheet.regions;
        let new: Vec<_> = (0..regions.len()).filter(|i| !known(&regions[*i])).collect();
        let [region] = new[..] else { return };
        match &regions[region].content {
            hypatia_model::Content::Math(m) => {
                let mut editor = Editor::new(m.expr.clone());
                editor.run(&Command::End);
                let cursor = editor.cursor().clone();
                self.focus(Focus::Field { region, field: Field::Own, cursor });
            }
            hypatia_model::Content::Text(t) if !t.fixed => self.write_in(region),
            _ => {}
        }
    }

    /// One step on in the text again, or in the steps outside.
    fn redo_text(&mut self) {
        if self.writing.as_mut().is_some_and(|w| w.editor.redo()) {
            self.take_over(true);
        } else {
            self.redo_regions();
        }
    }

    /// Strg+Z, wherever the user is. A new formula goes with its first letter, as in Mathcad.
    fn undo(&mut self) {
        if self.writing.is_some() {
            self.undo_text();
        } else if self.edit(vec![Command::Undo]) {
            let new =
                |e: &Editing| e.new_at.is_some() && e.editor.is_empty() && !e.editor.can_undo();
            if self.editing.as_ref().is_some_and(new) {
                self.undo_regions();
            }
        } else if !self.undo_in_text() {
            self.undo_regions();
        }
    }

    /// Strg+Y, wherever the user is.
    fn redo(&mut self) {
        if self.writing.is_some() {
            self.redo_text();
        } else if self.editing.is_none() || !self.edit(vec![Command::Redo]) {
            self.redo_regions();
        }
    }

    /// Strg+Eingabe: the region with the cursor as a whole, and with the same again back to where the
    /// cursor was. A sheet has no page breaks of its own, which it makes on empty paper in Mathcad.
    fn step_out(&mut self) {
        if let (Some(focus), None) = (self.field(), self.framed) {
            let region = match focus {
                Focus::Field { region, .. } | Focus::Text { region, .. } => region,
                _ => return,
            };
            // An empty one goes when it is left.
            if !self.finish() {
                (self.selected, self.crosshair) = (vec![region], None);
                self.stepped_out = Some((region, focus));
            }
        } else if let [region] = self.selected[..] {
            match self.stepped_out.take().filter(|(r, _)| *r == region) {
                Some((_, focus)) => self.focus(focus),
                None => self.step_into(region),
            }
        } else if self.crosshair.is_some() {
            self.status = "Seitenumbrüche entstehen hier nur von selbst.".into();
        }
    }

    /// The cursor to the end of a region.
    fn step_into(&mut self, region: usize) {
        let Some(expr) = self.sheet.expr(region).cloned() else {
            if self.sheet.is_plot(region) {
                self.selected.clear();
                self.enter_plot(region);
            } else if self.sheet.text(region).is_some_and(|t| !t.fixed) {
                self.write_in(region);
            } else if self.sheet.is_picture(region) || self.sheet.is_unknown(region) {
                self.frame_picture(region);
            }
            return;
        };
        let mut editor = Editor::new(expr);
        editor.run(&Command::End);
        let cursor = editor.cursor().clone();
        self.focus(Focus::Field { region, field: Field::Own, cursor });
    }

    /// Strg+Umschalt+M on empty paper: an empty formula with the cursor in it.
    fn new_formula(&mut self) {
        let Some((left, top)) = self.crosshair.take() else { return };
        let before = Some(self.sheet.regions());
        let region = self.sheet.add_math(left, top);
        let editor = Editor::new(hypatia_model::Expr::Placeholder);
        let new_at = Some((left, top));
        self.editing = Some(Editing { region, editor, before, new_at, slot: None, host: None });
        self.prune();
    }

    /// F5 and Strg+F5: work everything out again.
    fn recalculate(&mut self) {
        self.sheet.rebuild_all();
        self.prune();
        self.status = hypatia_cas::missing().unwrap_or("Neu berechnet.".into());
    }

    /// Go back to where the user was.
    fn focus(&mut self, focus: Focus) {
        self.selected.clear();
        self.crosshair = None;
        self.editing = None;
        self.writing = None;
        self.framed = None;
        match focus {
            Focus::Picture(region) => self.frame_picture(region),
            Focus::Text { region, at } => {
                self.write_in(region);
                if let Some(w) = &mut self.writing {
                    w.editor.go(at, false);
                }
            }
            Focus::Field { region, field: Field::Text(id), cursor } => {
                self.write_in(region);
                let at = self.writing.as_ref().and_then(|w| w.editor.place_of(id));
                if at.is_some_and(|at| self.enter_formula(at, true))
                    && let Some(e) = &mut self.editing
                {
                    e.editor.set_cursor(cursor);
                }
            }
            Focus::Field { region, field, cursor } => {
                let Some(expr) = self.sheet.formula(region, field) else { return };
                let slot = if let Field::Plot(s) = field { Some(s) } else { None };
                // Back from the text that a word became: its letters can still be undone.
                if let Some(e) = self.word.take()
                    && (e.region, e.field()) == (region, field)
                    && *e.editor.expr() == expr
                {
                    self.editing = Some(e);
                    return;
                }
                let mut editor = Editor::new(expr);
                editor.set_cursor(cursor);
                let before = Some(self.sheet.regions());
                self.editing =
                    Some(Editing { region, editor, before, new_at: None, slot, host: None });
            }
            Focus::Crosshair(at) => {
                self.crosshair = Some(at);
            }
            Focus::Selection(regions) => self.selected = regions,
        }
    }

    fn select_all(&mut self) {
        self.finish();
        self.crosshair = None;
        let own = self.sheet.zone().0;
        let regions = self.sheet.worksheet.regions.iter().enumerate();
        self.selected = regions.filter(|(_, r)| r.frame.zone == own).map(|(i, _)| i).collect();
    }

    fn delete_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        self.remember(Focus::Selection(self.selected.clone()));
        let n = self.selected.len();
        // The crosshair waits where the first one was.
        let regions = &self.sheet.worksheet.regions;
        self.crosshair = self
            .selected
            .iter()
            .filter_map(|&i| regions.get(i))
            .min_by(|a, b| {
                let (a, b) = (&a.frame, &b.frame);
                a.top.total_cmp(&b.top).then(a.left.total_cmp(&b.left))
            })
            .map(|r| (r.frame.left as f32, r.frame.top as f32));
        self.sheet.remove_all(&std::mem::take(&mut self.selected));
        self.changed = true;
        self.status = format!("{n} Bereich(e) gelöscht (Strg+Z).");
        self.prune();
    }

    /// Strg+C, and Strg+X with `cut`: the selection in the formula, else the selected regions.
    /// With nothing selected the clipboard stays as it was.
    fn copy(&mut self, cut: bool) {
        if let Some(w) = &mut self.writing {
            let Some(s) = w.editor.selected() else { return };
            let end = w.editor.selects_end();
            self.put_on_clipboard(Clip::Text(s, end));
            if cut && let Some(w) = &mut self.writing {
                w.editor.delete(true, false);
                self.written();
            }
        } else if let Some(e) = &self.editing {
            let Some(shown) = e.editor.selection_shown() else { return };
            let text = hypatia_model::notation(&shown);
            self.put_on_clipboard(match e.editor.selection() {
                Some(part) => Clip::Expr(part, text),
                None => Clip::Text(programs::text_from(&text), false),
            });
            if cut {
                self.edit(vec![Command::Delete]);
            }
        } else if !self.selected.is_empty() {
            let all = &self.sheet.worksheet.regions;
            let regions = self.selected.iter().filter_map(|&i| all.get(i).cloned()).collect();
            self.put_on_clipboard(Clip::Regions(regions));
            if cut {
                self.delete_selected();
            }
        }
    }

    /// Strg+V: into the formula, or as new regions at the crosshair, which stay selected.
    fn paste(&mut self) {
        let foreign = self.copied_elsewhere();
        self.paste_from(foreign);
    }

    /// The same with what another program has copied since, if it has.
    fn paste_from(&mut self, foreign: Option<programs::Foreign>) {
        match foreign {
            Some(programs::Foreign::Clip(clip)) => self.clipboard = Some(clip),
            Some(programs::Foreign::Picture(bytes)) => return self.paste_picture(bytes),
            Some(programs::Foreign::Nothing(why)) => return self.status = why.into(),
            None => {}
        }
        if self.writing.is_some() {
            let formula = |content: &hypatia_model::Content| {
                let content = content.clone();
                hypatia_model::Region { content, ..self.sheet.new_formula() }
            };
            match &self.clipboard {
                Some(Clip::Text(t, end)) => {
                    let (t, end) = (self.sheet.with_new_ids(t.clone()), *end);
                    self.write_whole(&t, end);
                }
                // A formula stays one.
                Some(Clip::Expr(e, _)) => {
                    let math = hypatia_model::Math {
                        expr: e.clone(),
                        result: hypatia_model::MathResult::default(),
                        format: None,
                        kept: None,
                    };
                    let f = formula(&hypatia_model::Content::Math(math));
                    self.put_formula(f);
                }
                Some(Clip::Regions(r)) => match r.as_slice() {
                    [
                        hypatia_model::Region {
                            content: c @ hypatia_model::Content::Math(_), ..
                        },
                    ] => {
                        let f = formula(c);
                        self.put_formula(f);
                    }
                    [hypatia_model::Region { content: hypatia_model::Content::Text(t), .. }]
                        if !t.fixed =>
                    {
                        let t = self.sheet.with_new_ids(t.clone());
                        self.write_whole(&t, false);
                    }
                    _ => self.status = "Hier gehen nur Text und Formeln.".into(),
                },
                None => {}
            }
            return;
        }
        if let Some(Clip::Text(t, _)) = &self.clipboard {
            let t = t.clone();
            if self.editing.is_some() {
                if let Some(e) = programs::formula_of(&t) {
                    self.edit(vec![Command::Paste(Box::new(e))]);
                }
            } else if self.crosshair.is_some() {
                // Several paragraphs become a block, below what is there (as recorded).
                let block = t.paragraphs.len() > 1 && self.sheet.zone().0 == Zone::Sheet;
                self.new_text(block);
                let t = self.sheet.with_new_ids(t);
                self.write_whole(&t, false);
                if let Some(w) = self.writing.as_ref().filter(|_| block) {
                    self.sheet.move_below_others(w.region);
                    self.prune();
                }
            }
            return;
        }
        let expr = match &self.clipboard {
            Some(Clip::Expr(e, _)) => Some(e.clone()),
            // A single formula can also go into another one.
            Some(Clip::Regions(r)) if self.editing.is_some() => match r.as_slice() {
                [hypatia_model::Region { content: hypatia_model::Content::Math(m), .. }] => {
                    Some(m.expr.clone())
                }
                _ => None,
            },
            _ => None,
        };
        if let Some(e) = expr {
            self.edit(vec![Command::Paste(Box::new(e))]);
            return;
        }
        let (Some(Clip::Regions(regions)), Some((x, y)), None) =
            (&self.clipboard, self.crosshair, &self.editing)
        else {
            return;
        };
        let regions = regions.clone();
        let before = self.sheet.regions();
        let pasted = self.sheet.paste(&regions, x, y);
        if pasted.len() < regions.len() {
            self.status = "Nicht alles kann hier stehen.".into();
        }
        if pasted.is_empty() {
            return;
        }
        self.push_step(before, Focus::Crosshair((x, y)), None);
        self.placed = pasted.iter().all(|&r| self.sheet.is_picture(r));
        self.selected = pasted;
        self.crosshair = None;
        self.changed = true;
        self.prune();
    }

    /// Strg+T: an empty text box at the crosshair, Strg+Umschalt+T a block across the page.
    fn new_text(&mut self, block: bool) {
        if block && self.not_in_zones("Textblöcke") {
            return;
        }
        let Some((left, top)) = self.crosshair.take() else { return };
        let before = self.sheet.regions();
        let region = self.sheet.add_text(left, top, block);
        self.write_in(region);
        if let Some(w) = &mut self.writing {
            w.before = Some(before);
            w.new_at = Some((left, top));
        }
    }

    /// `Das` and a space: the formula becomes a text, wherever the cursor is in it, as in Mathcad.
    fn word_to_text(&mut self, mods: keyboard::Modifiers) -> bool {
        // `A^ -1`: the space only finishes the accent key `^`.
        let accent = self.keyboard.waiting();
        if accent || mods.shift() || mods.control() || mods.alt() {
            return false;
        }
        let own = self.editing.as_ref().filter(|e| e.field() == Field::Own);
        let word = own.and_then(|e| e.editor.word());
        let (Some(word), Some(focus)) = (word, self.field()) else { return false };
        self.remember(focus);
        let Some(e) = self.editing.take() else { return false };
        let region = e.region;
        let mut text = TextEditor::new(&hypatia_model::Text::default());
        text.insert(&format!("{word} "));
        self.sheet.make_text(region, text.text(&hypatia_model::Text::default()));
        self.word = Some(e);
        self.write_in(region);
        self.changed = true;
        self.prune();
        true
    }

    /// Put the cursor into a text, at its end.
    fn write_in(&mut self, region: usize) {
        let Some(text) = self.sheet.text(region).filter(|t| !t.fixed) else { return };
        let mut editor = TextEditor::new(text);
        editor.set_places(self.sheet.places());
        self.editing = None;
        self.crosshair = None;
        self.selected.clear();
        let last = editor.text(text);
        self.writing = Some(Writing {
            region,
            editor,
            last,
            before: Some(self.sheet.regions()),
            new_at: None,
            column: None,
            line_end: false,
        });
    }

    /// Paste into the text: one step for undo.
    fn write_whole(&mut self, t: &hypatia_model::Text, end: bool) {
        if let Some(w) = &mut self.writing {
            w.editor.paste_text(t, end);
            self.written();
        }
    }

    fn write(&mut self, s: &str) {
        if let Some(w) = &mut self.writing {
            w.editor.insert(s);
            self.written();
        }
    }

    /// Take over what the text editor holds, after any of its commands.
    fn written(&mut self) {
        self.take_over(false);
    }

    /// `back`: the editor went to a state it had before, so the other regions do too.
    fn take_over(&mut self, back: bool) {
        let Some(w) = &mut self.writing else { return };
        (w.column, w.line_end) = (None, false);
        let Some(old) = self.sheet.text(w.region) else { return };
        let new = w.editor.text(old);
        let same = |a: &hypatia_model::Text, b: &hypatia_model::Text| {
            (&a.paragraphs, &a.formats, &a.formulas) == (&b.paragraphs, &b.formats, &b.formulas)
        };
        if !same(&new, &w.last) {
            if !back {
                self.future.clear();
            }
            w.last = new.clone();
            let region = w.region;
            let places = back.then(|| w.editor.places().to_vec());
            if let Some(regions) = w.before.take() {
                let focus = match w.new_at {
                    Some(at) => Focus::Crosshair(at),
                    None => Focus::Text { region, at: w.editor.cursor() },
                };
                let regions = self.shared(regions);
                self.add_step(Step { regions, focus, settings: None, zone: self.sheet.zone() });
            }
            self.sheet.set_text(region, new, places.as_deref());
            if let Some(w) = &mut self.writing {
                w.editor.set_places(self.sheet.places());
            }
            self.changed = true;
            self.prune();
        }
    }

    /// A key with a name while in a text. Returns whether it was used.
    fn text_key(&mut self, n: Named, mods: keyboard::Modifiers) -> bool {
        let (shift, word) = (mods.shift(), mods.control());
        let Some(w) = &mut self.writing else { return false };
        let Some(part) = self.sheet.part_of(w.region) else { return false };
        // A selection is left upwards from its start and downwards from its end, whichever the cursor is at
        // (recorded, set 33).
        let range = w.editor.range();
        let at = match n {
            _ if shift || range.is_empty() => w.editor.cursor(),
            Named::Home | Named::ArrowUp => range.start,
            Named::End | Named::ArrowDown => range.end,
            _ => w.editor.cursor(),
        };
        if at != w.editor.cursor() {
            (w.column, w.line_end) = (None, false);
        }
        let line = part.line_of(at, w.line_end);
        let lines = part.lines();
        match n {
            Named::ArrowLeft | Named::ArrowRight => {
                let right = n == Named::ArrowRight;
                let edge = at == if right { w.editor.end() } else { 0 };
                if edge && !shift && w.editor.range().is_empty() {
                    self.leave_frame(if right { 1.0 } else { -1.0 }, 0.0);
                    return true;
                }
                // Into a formula, at its near end.
                if !shift && !word && w.editor.range().is_empty() {
                    let beside = if right { Some(at) } else { at.checked_sub(1) };
                    if beside.is_some_and(|i| self.enter_formula(i, !right)) {
                        return true;
                    }
                }
                let Some(w) = &mut self.writing else { return true };
                w.editor.step(right, word, shift);
            }
            Named::ArrowUp | Named::ArrowDown => {
                let down = n == Named::ArrowDown;
                let next = if down { line + 1 } else { line.wrapping_sub(1) };
                let caret = part.text_caret(at, w.line_end).map_or(0.0, |c| c.0);
                let x = *w.column.get_or_insert(caret);
                if next < lines.len() {
                    w.editor.go(part.place_in_line(next, x), shift);
                } else if shift {
                    w.editor.go(if down { w.editor.end() } else { 0 }, true);
                } else {
                    self.leave_frame(0.0, if down { 1.0 } else { -1.0 });
                    return true;
                }
                w.line_end = false;
                return true;
            }
            Named::Home | Named::End if word => {
                w.editor.go(if n == Named::End { w.editor.end() } else { 0 }, shift);
            }
            Named::Home => w.editor.go(lines.get(line).map_or(0, |l| l.start), shift),
            Named::End => {
                w.editor.go(lines.get(line).map_or(0, |l| l.end), shift);
                (w.column, w.line_end) = (None, true);
                return true;
            }
            Named::Backspace | Named::Delete => {
                w.editor.delete(n == Named::Delete, word);
            }
            Named::Enter => {
                if shift {
                    w.editor.insert("\n")
                } else {
                    w.editor.enter()
                };
            }
            Named::Tab => {
                w.editor.tab(shift);
            }
            Named::Escape => {
                self.finish();
                return true;
            }
            _ => return false,
        }
        self.written();
        true
    }

    /// Strg+Umschalt+B: ask for a picture file, for the crosshair.
    fn ask_picture(&mut self) {
        if self.asking.is_some() {
            return;
        }
        self.asking = self.crosshair.map(|at| (at, self.sheet.zone()));
        self.ask = self.asking.is_some();
        if !self.ask {
            self.status = "Zuerst auf eine freie Stelle klicken.".into();
        }
    }

    /// The dialog was closed.
    fn picture_chosen(&mut self, file: Option<Result<Vec<u8>, String>>) {
        let (Some(((left, top), zone)), Some(file)) = (self.asking.take(), file) else { return };
        self.finish();
        self.go_to_zone(zone);
        self.put_picture((left, top), file);
    }

    /// Show a picture's handles, as after a click on it.
    fn frame_picture(&mut self, region: usize) {
        self.crosshair = None;
        self.selected.clear();
        self.framed = Some(region);
    }

    /// Leave a text or picture across one of its edges; the crosshair lands just outside of its
    /// frame.
    fn leave_frame(&mut self, dx: f32, dy: f32) {
        let region = self.writing.as_ref().map(|w| w.region).or(self.framed);
        let paper = self.sheet.paper();
        let spot = region.and_then(|region| {
            let (x, y, width, height) = self.sheet.part_of(region)?.bounds();
            let (x, y) = (x - paper.left, y - paper.top);
            let f = &self.sheet.worksheet.regions.get(region)?.frame;
            let (left, top) = (f.left as f32, f.top as f32);
            Some(if dx != 0.0 {
                (paper.column_beside(x, x + width, dx > 0.0)?, top)
            } else if dy < 0.0 {
                (left, paper.line_before(y))
            } else {
                (left, paper.line_after(y + height))
            })
        });
        if spot.is_none() {
            return;
        }
        self.finish();
        self.crosshair = spot;
    }

    /// The handle of a text box or picture that is selected or being changed.
    fn handle_at(&self, x: f32, y: f32) -> Option<Grip> {
        let reach = 6.0 / self.zoom;
        self.handles().into_iter().find(|g| (x - g.x).abs() <= reach && (y - g.y).abs() <= reach)
    }

    fn handles(&self) -> Vec<Grip> {
        let mut grips = vec![];
        let plot = self.editing.as_ref().filter(|e| e.slot.is_some()).map(|e| e.region);
        let host = self.editing.as_ref().filter(|e| e.host.is_some()).map(|e| e.region);
        let active =
            self.writing.iter().map(|w| w.region).chain(self.framed).chain(plot).chain(host);
        for region in active.chain(self.selected.iter().copied()) {
            let picture = self.sheet.is_picture(region);
            let plot = self.sheet.is_plot(region);
            if !picture && !plot && self.sheet.text(region).is_none_or(|t| t.block) {
                continue;
            }
            let Some((x, y, w, h)) = self.sheet.part_of(region).map(|p| p.bounds()) else {
                continue;
            };
            grips.push(Grip { region, x: x + w, y: y + h / 2.0, side: Side::Right });
            if picture || plot {
                grips.push(Grip { region, x: x + w / 2.0, y: y + h, side: Side::Bottom });
            }
            if plot {
                grips.push(Grip { region, x: x + w, y: y + h, side: Side::Corner });
            }
        }
        grips
    }

    /// Move the selected regions with the arrow keys, one grid cell at a time.
    fn move_selected(&mut self, dx: f32, dy: f32) {
        let before = self.sheet.regions();
        let grid = self.sheet.paper().grid;
        self.sheet.move_regions(&self.selected, dx * grid, dy * grid);
        if before != self.sheet.worksheet.regions {
            self.push_step(before, Focus::Selection(self.selected.clone()), None);
            self.changed = true;
            self.prune();
        }
    }

    /// Remove the region being edited and put the crosshair where it was.
    fn delete_editing(&mut self) {
        let Some(focus) = self.field() else { return };
        self.remember(focus);
        let Some(e) = self.editing.take() else { return };
        if let Some(r) = self.sheet.worksheet.regions.get(e.region) {
            self.crosshair = Some((r.frame.left as f32, r.frame.top as f32));
        }
        self.sheet.remove(e.region);
        self.prune();
    }

    /// The crosshair one grid cell further, starting at the top left of the view. Running into a
    /// formula enters it at its near end; running into text or a picture selects it.
    fn nudge(&mut self, dx: f32, dy: f32) {
        self.finish();
        let paper = self.sheet.paper();
        let (left, top) = (paper.left, paper.top);
        let (from, to) = match self.crosshair {
            Some(at) => (at, paper.step(at, dx, dy)),
            None if self.sheet.zone().0 != Zone::Sheet => (paper.first(), paper.first()),
            None => {
                let (x, y) = (self.scroll.0 + 40.0, self.scroll.1 + 60.0);
                let start = paper.snap(x.max(left), y.max(top));
                (start, start)
            }
        };
        let hit = self
            .sheet
            .entered((from.0 + left, from.1 + top), (to.0 + left, to.1 + top))
            .map(|(part, at)| (part.region, part.is_math, at));
        self.selected.clear();
        match hit {
            Some((region, true, _)) => {
                let Some(expr) = self.sheet.expr(region) else { return };
                let mut editor = Editor::new(expr.clone());
                // In front of all of it or behind, wherever it was hit.
                let forward = dx > 0.0 || dy > 0.0;
                editor.run(if forward { &Command::Home } else { &Command::End });
                let before = Some(self.sheet.regions());
                self.editing =
                    Some(Editing { region, editor, before, new_at: None, slot: None, host: None });
                self.crosshair = None;
                return;
            }
            Some((region, false, (x, y))) if self.sheet.text(region).is_some_and(|t| !t.fixed) => {
                let at = self.sheet.part_of(region).map_or(0, |p| p.text_at(x, y));
                self.write_in(region);
                if let Some(w) = &mut self.writing {
                    w.editor.go(at, false);
                }
                return;
            }
            Some((region, false, _))
                if self.sheet.is_picture(region)
                    || self.sheet.is_unknown(region)
                    || self.sheet.auto(region).is_some() =>
            {
                self.frame_picture(region);
                return;
            }
            Some((region, false, _)) => self.selected = vec![region],
            None => {}
        }
        self.crosshair = Some(to);
    }

    /// Enter on empty paper: a blank line below the crosshair's, which goes along. Delete removes a
    /// blank line there, Backspace too and takes the crosshair up with it.
    fn blank_line(&mut self, insert: bool, above: bool) {
        let Some((x, y)) = self.crosshair else { return };
        let paper = self.sheet.paper();
        // A header or footer has no lines to insert or take away: Enter only goes down (as recorded).
        if self.sheet.zone().0 != Zone::Sheet {
            if insert {
                self.crosshair = Some(paper.step((x, y), 0.0, 1.0));
            }
            return;
        }
        self.remember(Focus::Crosshair((x, y)));
        if insert {
            self.sheet.insert_line(y);
            self.crosshair = Some((x, y + paper.grid));
        } else if !self.sheet.remove_line(y, above) {
            self.status = "Die Zeile ist nicht leer.".into();
            self.history.pop();
            return;
        } else if above {
            self.crosshair = Some((x, (y - paper.grid).max(0.0)));
        }
        self.changed = true;
        self.prune();
    }

    /// Leave the region being edited across one of its edges; the crosshair lands just outside.
    fn leave_side(&mut self, dx: f32, dy: f32) {
        // A formula in a text: only out of the formula, and up or down from there.
        if self.leave_formula(dx > 0.0) {
            if dy != 0.0 {
                let key = if dy < 0.0 { Named::ArrowUp } else { Named::ArrowDown };
                self.text_key(key, keyboard::Modifiers::empty());
            }
            return;
        }
        let paper = self.sheet.paper();
        let spot = self.editing.as_ref().and_then(|e| {
            let (x, y, width, height) = self.sheet.part_of(e.region)?.frame();
            let (x, y) = (x - paper.left, y - paper.top);
            let f = &self.sheet.worksheet.regions.get(e.region)?.frame;
            let (left, baseline) = (f.left as f32, f.top as f32);
            // The first lines outside of the frame, up and down in the region's left column.
            Some(if dx != 0.0 {
                (paper.column_beside(x, x + width, dx > 0.0)?, baseline)
            } else if dy < 0.0 {
                (left, paper.line_before(y))
            } else {
                let low = self.low_end(e).map(|low| paper.line_from(low + CLEAR));
                (left, low.unwrap_or_else(|| paper.line_after(y + height)))
            })
        });
        if spot.is_none() {
            return;
        }
        self.finish();
        self.crosshair = spot;
    }

    fn press(&mut self, p: Point) {
        if self.press_elsewhere(p) {
            return;
        }
        let (at, seen) = (self.to_page(p), self.drawn_at(p));
        if let Some(Grip { region, side, .. }) = self.handle_at(at.0, at.1) {
            let (.., width, height) =
                self.sheet.part_of(region).map_or_else(Default::default, |p| p.bounds());
            let graph =
                self.sheet.plot(region).map(|p| (p.graph_width as f32, p.graph_height as f32));
            let resize = Some(Resize { region, from: graph.unwrap_or((width, height)), side });
            self.drag = Some(Drag {
                from: at,
                now: at,
                seen: (seen, seen),
                moved: false,
                regions: vec![],
                inside: None,
                resize,
            });
            return;
        }
        // Pressing outside the formula being edited leaves it (and may remove it, if empty).
        let outside = self.sheet.hit(at.0, at.1).map(|part| part.region);
        let on_paper = outside.is_some() || self.on_paper(p);
        if on_paper
            && (self.editing.as_ref().is_some_and(|e| Some(e.region) != outside)
                || self.writing.as_ref().is_some_and(|w| Some(w.region) != outside)
                || self.framed.is_some_and(|f| Some(f) != outside))
        {
            self.finish();
        }
        let part = self.sheet.hit(at.0, at.1);
        let hit = part.map(|part| part.region);
        // As in Mathcad, dragging over a formula or text selects in it. The outline of the one the cursor is in, or
        // of a selected one, moves it.
        let active = |r: usize| {
            self.selected.contains(&r)
                || self.editing.as_ref().is_some_and(|e| e.region == r)
                || self.writing.as_ref().is_some_and(|w| w.region == r)
        };
        // A picture can only be moved by its outline once it was clicked, or when it is selected.
        let picture = |p: &crate::sheet::Part| {
            p.is_picture()
                && !self.selected.contains(&p.region)
                && !(self.framed == Some(p.region) && p.on_border(at.0, at.1))
        };
        let inside = part
            .filter(|p| {
                let plot = self.sheet.is_plot(p.region) && !self.selected.contains(&p.region);
                let writes = p.is_math || p.is_text;
                picture(p)
                    || writes && !active(p.region)
                    || (writes || plot) && !p.on_border(at.0, at.1)
            })
            .map(|p| p.region);
        let regions = match hit {
            Some(_) if inside.is_some() => vec![],
            Some(r) if self.selected.contains(&r) => self.selected.clone(),
            Some(r) => vec![r],
            None => vec![],
        };
        self.drag = Some(Drag {
            from: at,
            now: at,
            seen: (seen, seen),
            moved: false,
            regions,
            inside,
            resize: None,
        });
    }

    fn dragging(&mut self, p: Point) {
        let (at, seen) = (self.to_page(p), self.drawn_at(p));
        if let Some(d) = &mut self.drag {
            let first = !d.moved;
            (d.now, d.seen.1) = (at, seen);
            let (dx, dy) = (seen.0 - d.seen.0.0, seen.1 - d.seen.0.1);
            if dx.hypot(dy) * self.zoom > 4.0 {
                d.moved = true;
            }
            if let (true, Some(Resize { region, from, side })) = (d.moved, d.resize) {
                let start = d.from;
                if first {
                    self.remember(self.field().unwrap_or(Focus::Selection(vec![region])));
                }
                if self.sheet.is_picture(region) {
                    let by = if side == Side::Bottom {
                        (from.1 + at.1 - start.1) / from.1
                    } else {
                        (from.0 + at.0 - start.0) / from.0
                    };
                    self.sheet.scale_picture(region, from, by);
                } else if self.sheet.is_plot(region) {
                    // The graph follows the mouse exactly, without the grid (as recorded).
                    let across = if side == Side::Bottom { 0.0 } else { at.0 - start.0 };
                    let down = if side == Side::Right { 0.0 } else { at.1 - start.1 };
                    let size = (f64::from(from.0 + across), f64::from(from.1 + down));
                    self.sheet.set_graph(region, size);
                } else {
                    self.sheet.set_width(region, f64::from(from.0 + at.0 - start.0));
                }
                // Undoing what is typed next must not take this back too.
                let regions = self.sheet.regions();
                if let Some(before) = self.writing.as_mut().and_then(|w| w.before.as_mut()) {
                    *before = regions;
                } else if let Some(e) = &mut self.editing {
                    // (what was typed before goes back with this, as with another field)
                    let cursor = e.editor.cursor().clone();
                    e.editor = Editor::new(e.editor.expr().clone());
                    e.editor.set_cursor(cursor);
                    match &mut e.host {
                        Some(h) => h.writing.before = Some(regions),
                        None => (e.before, e.new_at) = (Some(regions), None),
                    }
                }
                self.changed = true;
                self.prune();
                return;
            }
            if let (true, Some(region)) = (d.moved, d.inside) {
                let from = d.from;
                self.select_inside(region, from, at);
            }
        }
    }

    /// Select in a formula between two page points, entering it first if needed.
    fn select_inside(&mut self, region: usize, from: (f32, f32), to: (f32, f32)) {
        if self.sheet.is_picture(region) || self.sheet.is_unknown(region) {
            return self.frame_picture(region);
        }
        if self.sheet.is_plot(region) {
            if self.editing.as_ref().is_none_or(|e| e.region != region) {
                self.enter_plot(region);
            }
            return;
        }
        if let Some(part) = self.sheet.part_of(region).filter(|p| p.is_text) {
            let inner = part.inner_at(from.0, from.1);
            if let Some(id) = inner.filter(|_| part.inner_at(to.0, to.1) == inner) {
                if !self.in_formula(region, id) {
                    self.finish();
                    self.write_in(region);
                    let at = self.writing.as_ref().and_then(|w| w.editor.place_of(id));
                    at.map(|at| self.enter_formula(at, true));
                }
                let (Some(part), Some(e)) = (self.sheet.part_of(region), &mut self.editing) else {
                    return;
                };
                e.editor.set_results(self.sheet.results(id));
                let view = e.editor.view();
                let at = |(x, y)| part.cursor_at(Field::Text(id), &view, x, y);
                if let (Some(a), Some(b)) = (at(from), at(to)) {
                    e.editor.select(a, b);
                }
                return;
            }
            let (a, b) = (part.text_at(from.0, from.1), part.text_at(to.0, to.1));
            self.leave_formula(true);
            if self.writing.as_ref().is_none_or(|w| w.region != region) {
                self.write_in(region);
            }
            if let Some(w) = &mut self.writing {
                w.editor.go(a, false);
                w.editor.go(b, true);
                (w.column, w.line_end) = (None, false);
            }
            return;
        }
        let Some(expr) = self.sheet.expr(region) else { return };
        let Some(part) = self.sheet.part_of(region) else { return };
        let Some(view) = self.sheet.view(region, Field::Own) else { return };
        let at = |(x, y)| part.cursor_at(Field::Own, &view, x, y);
        let (Some(a), Some(b)) = (at(from), at(to)) else { return };
        if self.editing.as_ref().is_none_or(|e| e.region != region) {
            let before = Some(self.sheet.regions());
            let editor = Editor::new(expr.clone());
            self.editing =
                Some(Editing { region, editor, before, new_at: None, slot: None, host: None });
        }
        self.sync_results();
        if let Some(e) = &mut self.editing {
            e.editor.select(a, b);
        }
        self.crosshair = None;
        self.selected.clear();
    }

    fn release(&mut self, p: Point) {
        let Some(d) = self.drag.take() else { return };
        if d.resize.is_some() {
            return;
        }
        if !d.moved {
            let hit = self.sheet.hit(d.from.0, d.from.1).map(|part| part.region);
            if hit.is_none() && !self.on_paper(p) {
                return;
            }
            // Strg+click adds a region to the selected ones or takes it away.
            if let (true, Some(r)) = (self.mods.control(), hit) {
                if self.finish() {
                    return;
                }
                self.crosshair = None;
                match self.selected.iter().position(|&s| s == r) {
                    Some(i) => drop(self.selected.remove(i)),
                    None => self.selected.push(r),
                }
                return;
            }
            self.selected.clear();
            self.click(p);
            return;
        }
        if d.inside.is_some() {
            return;
        }
        self.crosshair = None;
        self.leave_formula(true);
        if d.regions.is_empty() {
            self.finish();
            self.selected = self.sheet.regions_in(d.from, d.now);
        } else if self.writing.as_ref().is_some_and(|w| w.editor.is_empty())
            || self.editing.as_ref().is_some_and(|e| e.slot.is_none() && e.editor.is_empty())
        {
            self.finish();
        } else if !self.sheet.paper().takes(d.seen.0.1, d.seen.1.1) {
            // It goes back to where it was.
            self.finish();
            self.selected = d.regions;
        } else {
            let focus = self.field().unwrap_or(Focus::Selection(d.regions.clone()));
            self.remember(focus);
            self.note_field();
            (self.writing, self.editing, self.framed) = (None, None, None);
            self.sheet.move_regions(&d.regions, d.now.0 - d.from.0, d.now.1 - d.from.1);
            self.selected = d.regions;
            self.changed = true;
            self.prune();
        }
    }

    /// Leave the formula being edited. Returns whether it was empty and therefore removed.
    fn finish(&mut self) -> bool {
        self.tidy_formula();
        self.framed = None;
        self.note_field();
        self.leave_formula(true);
        // An empty region goes, but not one that was empty in the file and has only been looked at: that
        // could not be undone.
        if let Some(w) = self.writing.take() {
            let goes = w.editor.is_empty() && !self.sheet.is_as_in_the_file(w.region);
            if goes {
                self.sheet.remove(w.region);
                self.prune();
            }
            return goes;
        }
        if let Some(e) = self.editing.take()
            && e.slot.is_none()
            && e.editor.is_empty()
            && !self.sheet.is_as_in_the_file(e.region)
        {
            self.sheet.remove(e.region);
            self.prune();
            return true;
        }
        false
    }

    fn put_expr(&mut self, region: usize, field: Field, expr: hypatia_model::Expr) {
        match field {
            Field::Plot(slot) => self.sheet.set_plot_expr(region, slot, expr),
            Field::Own => self.sheet.set_expr(region, expr),
            Field::Text(id) => self.sheet.set_text_formula(region, id, expr),
        }
    }

    /// Before the formula is left: see [`Editor::tidy`]. That is no step of its own.
    fn tidy_formula(&mut self) {
        if let Some(e) = &mut self.editing
            && e.editor.tidy()
        {
            let (region, field, expr) = (e.region, e.field(), e.editor.expr().clone());
            self.put_expr(region, field, expr);
            self.prune();
        }
    }

    /// Returns whether the formula changed.
    fn edit(&mut self, cmds: Vec<Command>) -> bool {
        if cmds.is_empty() {
            return false;
        }
        if self.writing.is_some() {
            return false;
        }
        if self.editing.is_none()
            && self.crosshair.is_some()
            && matches!(cmds.as_slice(), [Command::Char('@') | Command::Plot])
        {
            self.insert_plot();
            return true;
        }
        if self.editing.is_none() {
            // Only something that types can start a region: a space or Undo cannot.
            let starts = cmds.iter().any(|c| {
                matches!(
                    c,
                    Command::Char(_)
                        | Command::Infix(_)
                        | Command::Symbolic
                        | Command::Name(_)
                        | Command::Paste(_)
                        | Command::Template(_)
                        | Command::Matrix
                        | Command::MatrixOf(..)
                        | Command::Function(..)
                        | Command::Keyword(_)
                        | Command::Prime
                        | Command::Transpose
                        | Command::Not
                        | Command::MatrixColumn
                        | Command::MatrixRow
                        | Command::Vectorize
                        | Command::Conjugate
                        | Command::Norm
                        | Command::Global
                        | Command::Index
                )
            });
            if !starts || self.crosshair.is_none() {
                return false;
            }
            self.new_formula();
        }
        self.sync_results();
        let Some(e) = &mut self.editing else { return false };
        let cursor = e.editor.cursor().clone();
        let mut changed = false;
        for c in &cmds {
            if let Command::NotYet(what) = c {
                self.status = format!("{what}: nicht in Hypatia.");
            }
            changed |= e.editor.run(c);
            if e.editor.refused() {
                self.status = format!(
                    "Die Formel ist zu tief verschachtelt.\nMehr als {MAX_DEPTH} Teile ineinander öffnet auch Mathcad nicht."
                );
                break;
            }
        }
        if changed {
            if !matches!(cmds.as_slice(), [Command::Undo | Command::Redo]) {
                self.future.clear();
            }
            let (region, field) = (e.region, e.field());
            let (before, new_at) = match &mut e.host {
                Some(h) => (h.writing.before.take(), h.writing.new_at),
                None => (e.before.take(), e.new_at),
            };
            if let Some(regions) = before {
                let focus = match new_at {
                    Some(at) => Focus::Crosshair(at),
                    None => Focus::Field { region, field, cursor },
                };
                let regions = self.shared(regions);
                self.add_step(Step { regions, focus, settings: None, zone: self.sheet.zone() });
            }
            let Some(e) = &self.editing else { return changed };
            let expr = e.editor.expr().clone();
            self.put_expr(region, field, expr);
            self.changed = true;
            self.prune();
            self.sync_results();
        }
        changed
    }

    /// Strg+2 or the button: an empty plot at the crosshair, with the cursor in the field of the
    /// vertical axis. `@` does it too; Mathcad types the name `@` there.
    fn insert_plot(&mut self) {
        if self.not_in_zones("Diagramme") {
            return;
        }
        let Some((left, top)) = self.crosshair.take() else { return };
        let regions = self.sheet.regions();
        let region = self.sheet.add_plot(left, top);
        self.push_step(regions, Focus::Crosshair((left, top)), None);
        self.changed = true;
        self.edit_field(region, PlotSlot::Y(0), None);
        self.prune();
    }

    /// Put the cursor into a field of a plot, at `at` if given (a page point).
    fn edit_field(&mut self, region: usize, slot: PlotSlot, at: Option<(f32, f32)>) {
        let Some(expr) = self.sheet.plot_expr(region, slot) else { return };
        self.sheet.set_plot_edit(Some((region, slot)));
        // A click on a limit puts the cursor behind the number, wherever it hit (as in Mathcad).
        let at = at.filter(|_| !slot.is_limit());
        let cursor = at.and_then(|(x, y)| {
            self.sheet.part_of(region)?.cursor_at(Field::Plot(slot), &expr, x, y)
        });
        let mut editor = Editor::new(expr);
        if let Some(c) = cursor {
            editor.set_cursor(c);
        }
        let before = Some(self.sheet.regions());
        self.editing =
            Some(Editing { region, editor, before, new_at: None, slot: Some(slot), host: None });
        self.crosshair = None;
        self.sync_plot_edit();
        self.selected.clear();
    }

    /// The same, with the cursor at the start or the end.
    fn enter_field(&mut self, region: usize, slot: PlotSlot, end: bool) {
        self.edit_field(region, slot, None);
        if let Some(e) = &mut self.editing {
            e.editor.run(if end { &Command::End } else { &Command::Home });
        }
    }

    /// The field of an expression used last in a plot.
    fn last_name(&self, region: usize) -> PlotSlot {
        let id = self.sheet.worksheet.regions.get(region).map(|r| r.id);
        let name = id.and_then(|id| self.fields.get(&id)).map(|f| f.name);
        let still = |s: &PlotSlot| self.sheet.plot_expr(region, *s).is_some();
        name.filter(still).unwrap_or(PlotSlot::Y(0))
    }

    /// Into a plot where the cursor was last.
    fn enter_plot(&mut self, region: usize) {
        let id = self.sheet.worksheet.regions.get(region).map(|r| r.id);
        let last = id.and_then(|id| self.fields.get(&id)).cloned();
        match last.filter(|f| self.sheet.plot_expr(region, f.slot).is_some()) {
            Some(f) => {
                self.enter_field(region, f.slot, true);
                if let Some(e) = &mut self.editing {
                    e.editor.set_cursor(f.cursor);
                }
            }
            None => self.enter_field(region, PlotSlot::Y(0), true),
        }
    }

    /// Remember where the cursor is in a plot.
    fn note_field(&mut self) {
        let Some(e) = &self.editing else { return };
        let (Some(slot), Some(r)) = (e.slot, self.sheet.worksheet.regions.get(e.region)) else {
            return;
        };
        let before = self.fields.get(&r.id).map_or(PlotSlot::Y(0), |f| f.name);
        let name = if slot.is_limit() { before } else { slot };
        self.fields.insert(r.id, LastField { slot, cursor: e.editor.cursor().clone(), name });
    }

    /// The plot the cursor is in, and the expression there or used last: whether it is on the
    /// horizontal axis, and which one it is. Curves are added, removed and styled there.
    fn current_name(&self) -> Option<(usize, bool, usize)> {
        let e = self.editing.as_ref()?;
        let slot = e.slot?;
        if slot.marker().is_some() {
            return None;
        }
        let slot = if slot.is_limit() { self.last_name(e.region) } else { slot };
        let (x_axis, i) = slot.name()?;
        Some((e.region, x_axis, i))
    }

    /// The plot the cursor is in, and which of its axes: the one its field belongs to.
    fn current_axis(&self) -> Option<(usize, bool)> {
        let e = self.editing.as_ref()?;
        Some((e.region, e.slot?.on_x()))
    }

    /// The line marker the cursor is in the value of.
    fn current_marker(&self) -> Option<(usize, PlotSlot)> {
        let e = self.editing.as_ref()?;
        let slot = e.slot?;
        slot.marker().map(|_| (e.region, slot))
    }

    /// "Markierung hinzufügen": the cursor goes to its value.
    fn add_marker(&mut self, x_axis: bool) {
        let Some((region, _)) = self.current_axis() else { return };
        self.change_plot(region, |p| {
            p.add_marker(x_axis);
        });
        let n = self.sheet.plot(region).map_or(0, |p| p.axis(x_axis).markers.len());
        let slot = if x_axis { PlotSlot::XMarker } else { PlotSlot::YMarker };
        self.edit_field(region, slot(n.saturating_sub(1)), None);
    }

    /// "Markierung löschen": the cursor goes back to the expression used last.
    fn remove_marker(&mut self) {
        let Some((region, slot)) = self.current_marker() else { return };
        let Some((x_axis, i)) = slot.marker() else { return };
        self.change_plot(region, |p| {
            p.axis_mut(x_axis).markers.remove(i);
        });
        let name = self.last_name(region);
        self.enter_field(region, name, true);
    }

    /// How the curve looks that the buttons change.
    fn current_style(&self) -> Option<TraceStyle> {
        if let Some((region, slot)) = self.current_marker() {
            let (x_axis, i) = slot.marker()?;
            let m = self.sheet.plot(region)?.axis(x_axis).markers.get(i)?;
            let line = TraceStyle::new(&m.color);
            return Some(TraceStyle { weight: m.weight, line: m.line, ..line });
        }
        let (region, x_axis, i) = self.current_name()?;
        let p = self.sheet.plot(region)?;
        Some(p.traces.get(p.traces_of(x_axis, i).start)?.style.clone())
    }

    /// Change the plot the cursor is in, as one step to undo.
    fn change_plot(&mut self, region: usize, f: impl FnOnce(&mut Plot)) {
        let Some(focus) = self.field() else { return };
        let regions = self.sheet.regions();
        self.sheet.change_plot(region, f);
        self.sheet.fit_plot(region);
        if regions == self.sheet.worksheet.regions {
            return;
        }
        self.push_step(regions, focus, None);
        self.changed = true;
        self.prune();
    }

    /// "Spur hinzufügen", also Umschalt+Eingabe: another expression after the current one, or
    /// before it if the cursor is at its very start.
    fn add_trace(&mut self) {
        let Some((region, x_axis, i)) = self.current_name() else {
            self.status = "Zuerst in ein Diagramm klicken.".into();
            return;
        };
        let before = self.editing.as_ref().is_some_and(|e| {
            let mut start = e.editor.clone();
            start.run(&Command::Home);
            e.slot == Some(PlotSlot::of(x_axis, i))
                && !e.editor.is_empty()
                && start.cursor() == e.editor.cursor()
        });
        let i = if before { i } else { i + 1 };
        self.change_plot(region, |p| p.add_name(x_axis, i));
        self.edit_field(region, PlotSlot::of(x_axis, i), None);
    }

    /// "Spur entfernen": the current expression goes, the cursor to the next one.
    fn remove_trace(&mut self) {
        let Some((region, x_axis, i)) = self.current_name() else {
            self.status = "Zuerst in ein Diagramm klicken.".into();
            return;
        };
        self.change_plot(region, |p| p.remove_name(x_axis, i));
        let left = self.sheet.plot(region).map_or(1, |p| p.axis(x_axis).names.len());
        self.enter_field(region, PlotSlot::of(x_axis, i.min(left - 1)), false);
    }

    /// Give the curves of the current expression another look.
    fn style(&mut self, f: impl Fn(&mut TraceStyle)) {
        if let (Some((region, slot)), Some(mut s)) = (self.current_marker(), self.current_style()) {
            f(&mut s);
            self.change_plot(region, |p| {
                let at = slot.marker().and_then(|(x, i)| p.axis_mut(x).markers.get_mut(i));
                if let Some(m) = at {
                    (m.color, m.weight, m.line) = (s.color, s.weight, s.line);
                }
            });
            return self.typing_is_a_new_step();
        }
        let Some((region, x_axis, i)) = self.current_name() else {
            self.status = "Zuerst in ein Diagramm klicken.".into();
            return;
        };
        self.change_plot(region, |p| {
            let traces = p.traces_of(x_axis, i);
            p.traces[traces].iter_mut().for_each(|t| f(&mut t.style));
        });
        // What is typed next is a step of its own.
        let regions = self.sheet.regions();
        if let Some(e) = &mut self.editing {
            let cursor = e.editor.cursor().clone();
            e.editor = Editor::new(e.editor.expr().clone());
            e.editor.set_cursor(cursor);
            e.before = Some(regions);
        }
    }

    /// Up or Down in a field of a plot: the expression above or below, those of the vertical axis
    /// first, or the number before or after a limit. Returns false where the plot ends.
    fn field_above_or_below(&mut self, down: bool) -> bool {
        let Some((region, Some(slot))) = self.editing.as_ref().map(|e| (e.region, e.slot)) else {
            return false;
        };
        if slot.marker().is_some() {
            return true;
        }
        if slot.is_limit() {
            let i = PlotSlot::LIMITS.iter().position(|s| *s == slot).unwrap_or(0);
            let next = if down { Some(i + 1) } else { i.checked_sub(1) };
            // At either end nothing happens (as in Mathcad).
            if let Some(s) = next.and_then(|i| PlotSlot::LIMITS.get(i)) {
                self.enter_field(region, *s, false);
            }
            return true;
        }
        let (Some((x_axis, i)), Some(p)) = (slot.name(), self.sheet.plot(region)) else {
            return false;
        };
        let (ys, all) = (p.y.names.len(), p.y.names.len() + p.x.names.len());
        let n = if x_axis { ys + i } else { i };
        let next = if down { Some(n + 1).filter(|n| *n < all) } else { n.checked_sub(1) };
        let Some(n) = next else { return false };
        let slot = if n < ys { PlotSlot::Y(n) } else { PlotSlot::X(n - ys) };
        self.enter_field(region, slot, false);
        true
    }

    /// Right at the end of a field of a plot, or Left at its start: into the next or previous one.
    /// Returns false where the plot ends.
    fn field_beside(&mut self, right: bool) -> bool {
        let Some((region, Some(slot))) = self.editing.as_ref().map(|e| (e.region, e.slot)) else {
            return false;
        };
        let slots = self.sheet.plot(region).map(|p| p.slots(slot)).unwrap_or_default();
        let i = slots.iter().position(|s| *s == slot);
        let next = i.and_then(|i| if right { Some(i + 1) } else { i.checked_sub(1) });
        match next.and_then(|i| slots.get(i)) {
            Some(s) => self.enter_field(region, *s, !right),
            None => return slot.is_limit(),
        }
        true
    }

    /// Let the sheet know which field of a plot is being edited (a limit shows as typed).
    fn sync_plot_edit(&mut self) {
        let edit = self.editing.as_ref().and_then(|e| Some((e.region, e.slot?)));
        self.note_field();
        self.sheet.set_plot_edit(edit);
        self.sheet.set_math_edit(self.edited_math());
        self.sync_results();
    }

    /// Tell the editor what its formula shows behind `=` and `→`: the cursor goes through it.
    fn sync_results(&mut self) {
        let results = self.edited_math().map(|id| self.sheet.results(id));
        if let (Some(r), Some(e)) = (results, &mut self.editing) {
            e.editor.set_results(r);
        }
    }

    /// The id of the formula being edited, also of one in a text.
    fn edited_math(&self) -> Option<u32> {
        let e = self.editing.as_ref()?;
        match e.field() {
            Field::Own => self.sheet.worksheet.regions.get(e.region).map(|r| r.id),
            Field::Text(id) => Some(id),
            Field::Plot(_) => None,
        }
    }

    /// Tab and Umschalt+Tab: to the start of the next formula or plot in reading order, or to the end of
    /// the one before, round and round. Texts and pictures are passed over.
    fn next_region(&mut self, back: bool) {
        // Counted by id: leaving an empty formula removes it.
        let regions = &self.sheet.worksheet.regions;
        let from = match (&self.editing, self.crosshair) {
            (Some(e), _) => regions.get(e.region).map(|r| (r.frame.top, r.frame.left)),
            (None, Some((left, top))) => Some((f64::from(top), f64::from(left))),
            _ => None,
        };
        let Some(from) = from else { return };
        let here = self.editing.as_ref().and_then(|e| match e.field() {
            Field::Text(id) => Some(id),
            _ => regions.get(e.region).map(|r| r.id),
        });
        self.finish();
        // A formula in a text stands where the text does.
        let mut at = (0.0, 0.0);
        let mut order: Vec<(u32, (f64, f64))> = vec![];
        for r in self.sheet.worksheet.reading_order_in(self.sheet.zone().0) {
            if self.sheet.worksheet.regions.iter().any(|own| own.id == r.id) {
                at = (r.frame.top, r.frame.left);
            }
            if matches!(
                r.content,
                hypatia_model::Content::Math(_) | hypatia_model::Content::Plot(_)
            ) {
                order.push((r.id, at));
            }
        }
        let after = |at: (f64, f64)| at.partial_cmp(&from) == Some(std::cmp::Ordering::Greater);
        let own = order.iter().position(|(id, _)| Some(*id) == here);
        let n = order.len();
        if n == 0 {
            self.crosshair = Some((from.1 as f32, from.0 as f32));
            return;
        }
        // The first one behind this place.
        let next =
            own.map_or_else(|| order.iter().position(|(_, at)| after(*at)).unwrap_or(n), |i| i + 1);
        let i = if back { (own.unwrap_or(next) + n - 1) % n } else { next % n };
        let id = order[i].0;
        let holds = |r: &hypatia_model::Region| r.with_formulas().any(|f| f.id == id);
        let Some(region) = self.sheet.worksheet.regions.iter().position(holds) else { return };
        if self.sheet.text(region).is_some() {
            self.write_in(region);
            let at = self.writing.as_ref().and_then(|w| w.editor.place_of(id));
            at.map(|at| self.enter_formula(at, back));
            return;
        }
        if let Some(p) = self.sheet.plot(region) {
            let slots = p.slots(PlotSlot::Y(0));
            let slot = if back { slots.last() } else { slots.first() };
            self.enter_field(region, slot.copied().unwrap_or(PlotSlot::Y(0)), back);
            return;
        }
        let Some(expr) = self.sheet.expr(region).cloned() else { return };
        let mut editor = Editor::new(expr);
        editor.run(if back { &Command::End } else { &Command::Home });
        let before = Some(self.sheet.regions());
        self.editing =
            Some(Editing { region, editor, before, new_at: None, slot: None, host: None });
        self.crosshair = None;
        self.selected.clear();
        self.sync_plot_edit();
    }

    /// Tab and Umschalt+Tab in a field of a plot: the next field, then the next region.
    fn next_field(&mut self, back: bool) {
        let Some((region, Some(slot))) = self.editing.as_ref().map(|e| (e.region, e.slot)) else {
            return;
        };
        let slots = self.sheet.plot(region).map(|p| p.slots(slot)).unwrap_or_default();
        let Some(i) = slots.iter().position(|s| *s == slot) else { return };
        let next = if back { i.checked_sub(1) } else { Some(i + 1) };
        match next.and_then(|i| slots.get(i)) {
            Some(s) => self.enter_field(region, *s, back),
            None if slot.is_limit() => {
                let round = if back { slots.last() } else { slots.first() };
                self.enter_field(region, *round.unwrap_or(&slot), back);
            }
            None => self.next_region(back),
        }
    }

    /// Whether the cursor is in this formula of a text.
    fn in_formula(&self, region: usize, id: u32) -> bool {
        let here = self.editing.as_ref().map(|e| (e.region, e.field()));
        here == Some((region, Field::Text(id)))
    }

    fn click(&mut self, p: Point) {
        let (x, y) = self.to_page(p);
        let hit = self.sheet.hit(x, y).map(|part| (part.region, part.is_math));
        match hit {
            Some((region, true)) => {
                if self.editing.as_ref().is_none_or(|e| e.region != region) {
                    self.finish();
                }
                // Removing an empty region may have shifted the indices.
                let Some(part) = self.sheet.parts.iter().find(|p| {
                    x >= p.x - 3.0 && x <= p.x + p.width + 3.0 && y >= p.y && y <= p.y + p.height
                }) else {
                    return;
                };
                let region = part.region;
                let Some(expr) = self.sheet.expr(region) else { return };
                let view = self.sheet.view(region, Field::Own);
                let cursor = view.and_then(|e| part.cursor_at(Field::Own, &e, x, y));
                let before = (self.editing.is_none()).then(|| self.sheet.regions());
                let editing = self.editing.get_or_insert_with(|| Editing {
                    region,
                    editor: Editor::new(expr.clone()),
                    before,
                    new_at: None,
                    slot: None,
                    host: None,
                });
                if let Some(c) = cursor {
                    editing.editor.set_cursor(c);
                }
                self.crosshair = None;
            }
            Some((region, false)) if self.sheet.is_plot(region) => {
                let slot = self.sheet.part_of(region).and_then(|p| p.plot_slot_at(x, y));
                match slot {
                    Some(slot) => {
                        let same = self
                            .editing
                            .as_ref()
                            .is_some_and(|e| e.region == region && e.slot == Some(slot));
                        if same {
                            let expr = self.sheet.plot_expr(region, slot);
                            let cursor = expr.and_then(|e| {
                                self.sheet.part_of(region)?.cursor_at(Field::Plot(slot), &e, x, y)
                            });
                            if let (Some(c), Some(e)) = (cursor, &mut self.editing) {
                                e.editor.set_cursor(c);
                            }
                        } else {
                            self.finish();
                            self.edit_field(region, slot, Some((x, y)));
                        }
                    }
                    // As in Mathcad the graph takes the cursor to the field used last; Strg+click
                    // selects the plot.
                    None if self.editing.as_ref().is_none_or(|e| e.region != region) => {
                        self.finish();
                        self.enter_plot(region);
                    }
                    None => {}
                }
            }
            Some((region, false)) if self.sheet.text(region).is_some_and(|t| !t.fixed) => {
                let at = self.sheet.part_of(region).map_or(0, |p| p.text_at(x, y));
                let inner = self.sheet.part_of(region).and_then(|p| p.inner_at(x, y));
                if inner.is_none_or(|id| !self.in_formula(region, id)) {
                    self.leave_formula(true);
                }
                if self.writing.as_ref().is_none_or(|w| w.region != region)
                    && self.editing.as_ref().is_none_or(|e| e.host.is_none())
                {
                    self.finish();
                    self.write_in(region);
                }
                if let Some(id) = inner.filter(|_| !self.mods.shift()) {
                    let place = self.writing.as_ref().and_then(|w| w.editor.place_of(id));
                    place.map(|at| self.enter_formula(at, true));
                    if let (Some(p), Some(e)) = (self.sheet.part_of(region), &mut self.editing)
                        && let Some(view) = self.sheet.view(region, Field::Text(id))
                        && let Some(c) = p.cursor_at(Field::Text(id), &view, x, y)
                    {
                        e.editor.set_cursor(c);
                    }
                    return;
                }
                if let Some(w) = &mut self.writing {
                    w.editor.go(at, self.mods.shift());
                    (w.column, w.line_end) = (None, false);
                }
            }
            Some((region, false)) => {
                self.finish();
                self.crosshair = None;
                if self.sheet.is_picture(region)
                    || self.sheet.is_unknown(region)
                    || self.sheet.auto(region).is_some()
                {
                    self.frame_picture(region);
                } else {
                    self.status =
                        "Dieser Text ist nur lesbar.\nEr enthält etwas, das Hypatia nicht kennt."
                            .into();
                }
            }
            None => {
                self.finish();
                self.crosshair = Some(self.sheet.paper().snap(x, y));
            }
        }
    }

    fn key(&mut self, ev: keyboard::Event) {
        match ev {
            keyboard::Event::ModifiersChanged(m) => self.mods = m,
            keyboard::Event::KeyReleased {
                physical_key: Physical::Code(keyboard::key::Code::AltRight),
                ..
            } => {
                self.altgr = false;
            }
            keyboard::Event::KeyReleased { key: Key::Named(Named::Alt), .. } => {
                if std::mem::take(&mut self.alt_alone) {
                    self.toggle_tips();
                }
            }
            keyboard::Event::KeyPressed {
                key,
                modified_key,
                physical_key,
                modifiers,
                location,
                text,
                ..
            } => {
                // `key` is what a key does without Num Lock, too: 7 would be Home.
                let digit = location == keyboard::Location::Numpad
                    && matches!(modified_key, Key::Character(_));
                let shifted = modified_key.clone();
                let key = if digit { modified_key } else { key };
                // What types a sign is no key with a name, whatever the system calls it.
                let key = match (&key, &text) {
                    (Key::Named(n), Some(t))
                        if *n != Named::Space
                            && t.chars().next().is_some_and(|c| !c.is_control() && c != ' ') =>
                    {
                        Key::Character(t.clone())
                    }
                    _ => key,
                };
                if physical_key == Physical::Code(keyboard::key::Code::AltRight) {
                    self.altgr = true;
                    return;
                }
                // Both Option keys type signs there.
                if cfg!(target_os = "macos") && self.system.is_some() {
                    self.altgr = modifiers.alt();
                }
                let other = modifiers.control() || modifiers.shift() || modifiers.logo();
                self.alt_alone = key == Key::Named(Named::Alt) && !other;
                if self.alt_alone {
                    return;
                }
                if self.key_in_menus(&key, modifiers) {
                    return;
                }
                if let Key::Named(n) = key
                    && self.named(n, modifiers)
                {
                    return;
                }
                let code = match physical_key {
                    Physical::Code(code) => Some(code),
                    Physical::Unidentified(_) => None,
                };
                // Keys on the screen and programs that type have no place, only a sign.
                let typed = || {
                    let sign = text.as_ref().and_then(|t| t.chars().next());
                    (!cfg!(target_os = "linux") && sign.is_some_and(|c| !c.is_control()))
                        .then_some(0)
                };
                let Some(ev) = code.and_then(evdev).or_else(typed) else { return };
                // Without Num Lock the number pad has arrows, which were not used above.
                if matches!(key, Key::Named(_)) && code != Some(keyboard::key::Code::Space) {
                    return;
                }
                let mods = Mods {
                    ctrl: modifiers.control(),
                    shift: modifiers.shift(),
                    alt: modifiers.alt() && !self.altgr,
                    altgr: self.altgr,
                };
                let press = self.meaning(ev, mods, (&key, &shifted, text.as_deref()));
                if let Press::Shortcut(s) = &press
                    && (s.base, s.shift) == ('f', false)
                {
                    self.ask_focus = Some(bar::FIND);
                    return;
                }
                if let Press::Shortcut(s) = &press
                    && !s.shift
                {
                    if let Some(w) = &mut self.writing {
                        match s.base {
                            'a' => w.editor.select_all(),
                            'z' => return self.undo(),
                            'y' => return self.redo(),
                            'c' => return self.copy(false),
                            'x' => return self.copy(true),
                            'v' => return self.paste(),
                            's' => return self.save(),
                            'p' => return self.export_pdf(),
                            'n' => return self.new_window(),
                            'o' => return self.ask_open = true,
                            'w' => return self.close(),
                            _ => {}
                        }
                        return self.written();
                    }
                    match (s.base, &self.editing) {
                        ('t', None) => return self.new_text(false),
                        ('a', Some(e))
                            if *e.editor.cursor()
                                == (hypatia_edit::Cursor {
                                    path: vec![],
                                    at: hypatia_edit::At::Whole,
                                }) =>
                        {
                            return self.select_all();
                        }
                        ('a', Some(_)) => {
                            self.edit(vec![Command::SelectAll]);
                            return;
                        }
                        ('y', _) => return self.redo(),
                        ('a', None) => return self.select_all(),
                        ('z', _) => return self.undo(),
                        ('c', _) => return self.copy(false),
                        ('x', _) => return self.copy(true),
                        ('v', _) => return self.paste(),
                        ('p', _) => return self.export_pdf(),
                        _ => {}
                    }
                }
                if let Press::Shortcut(s) = &press
                    && s.base == 's'
                {
                    if s.shift {
                        self.ask_save_as();
                    } else {
                        self.save();
                    }
                    return;
                }
                if let Press::Shortcut(s) = &press {
                    match (s.base, s.shift) {
                        ('p', true) => return self.print(),
                        ('n', false) => return self.new_window(),
                        ('o', false) => return self.ask_open = true,
                        ('w', false) => return self.close(),
                        ('m', true) if self.editing.is_none() && self.writing.is_none() => {
                            return self.new_formula();
                        }
                        _ => {}
                    }
                }
                // Hypatia's own key: in Mathcad there is only the button „Bild“.
                if let Press::Shortcut(s) = &press
                    && (s.base, s.shift) == ('b', true)
                {
                    return self.ask_picture();
                }
                if let Press::Shortcut(s) = &press
                    && (s.base, s.shift) == ('t', true)
                    && self.editing.is_none()
                    && self.writing.is_none()
                {
                    return self.new_text(true);
                }
                if let Some(w) = &mut self.writing {
                    match &press {
                        Press::Text(t) => self.write(t),
                        Press::Shortcut(s) if s.shift => match s.base {
                            'm' => self.insert_formula(),
                            'l' | 'n' => {
                                w.editor.toggle_list(if s.base == 'l' {
                                    "Disc"
                                } else {
                                    "Decimal"
                                });
                                self.written();
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                    return;
                }
                self.edit(commands(&press));
            }
            _ => {}
        }
    }

    /// Keys of the open menu and of the letters over the ribbon. Returns whether it was used.
    fn key_in_menus(&mut self, key: &Key, mods: keyboard::Modifiers) -> bool {
        // Alt and a letter: at once to the tab with it.
        let direct = mods.alt() && !mods.control() && !self.altgr;
        match key {
            Key::Named(Named::F10) if mods.shift() => self.context_key(),
            Key::Named(Named::ContextMenu) => self.context_key(),
            Key::Named(Named::F10) => self.toggle_tips(),
            Key::Named(Named::Escape) if self.tips.is_some() => {
                self.tips = match self.tips {
                    Some(menus::Tips::Buttons) => Some(menus::Tips::Tabs),
                    _ => None,
                };
            }
            Key::Named(n) if self.tips.is_some() => {
                let held =
                    matches!(n, Named::Shift | Named::Control | Named::Alt | Named::AltGraph);
                if !held {
                    self.tips = None;
                }
                return held;
            }
            Key::Named(n) => return self.menu.is_some_and(|m| self.menu_key(m, *n, mods)),
            Key::Character(c) if self.ribbon && (direct || self.tips.is_some()) => {
                if mods.control() {
                    self.tips = None;
                    return false;
                }
                self.menu = None;
                if direct {
                    self.tips = Some(menus::Tips::Tabs);
                }
                return c.chars().next().is_none_or(|c| self.tip_letter(c));
            }
            Key::Character(c) if self.menu.is_some() => {
                let letter = c.chars().next().filter(|_| !mods.control() && !mods.alt());
                let used = self
                    .menu
                    .zip(letter)
                    .is_some_and(|(menu, letter)| self.menu_letter(menu, letter));
                if !used {
                    self.menu = None;
                }
                return used;
            }
            _ => return false,
        }
        true
    }

    /// Keys with a name. Returns whether it was used.
    fn named(&mut self, n: Named, mods: keyboard::Modifiers) -> bool {
        let moves = matches!(
            n,
            Named::Backspace
                | Named::Delete
                | Named::ArrowLeft
                | Named::ArrowRight
                | Named::ArrowUp
                | Named::ArrowDown
                | Named::Home
                | Named::End
        );
        // An accent key that waits for its letter: they only take it back (recorded).
        let typing = self.editing.is_some() || self.writing.is_some();
        if moves && typing && self.keyboard.drop_accent() {
            return true;
        }
        if n == Named::Enter && mods.control() {
            self.step_out();
            return true;
        }
        if n == Named::F5 {
            self.recalculate();
            return true;
        }
        if matches!(n, Named::PageDown | Named::PageUp) {
            self.turn_page(n == Named::PageDown);
            return true;
        }
        let only_control = mods.control() && !mods.shift();
        if matches!(n, Named::Home | Named::End) && only_control && self.writing.is_none() {
            self.view_end(n == Named::End);
            return true;
        }
        if self.writing.is_some() && self.text_key(n, mods) {
            return true;
        }
        if n == Named::F2 && self.ribbon {
            self.tab = Tab::Functions;
            self.open_menu(Some(Menu::AllFunctions));
            return true;
        }
        let empty = self.editing.as_ref().is_some_and(|e| e.slot.is_none() && e.editor.is_empty());
        let editing = self.editing.is_some();
        let cmd = match n {
            // An empty formula in a text goes away.
            Named::Backspace | Named::Delete
                if empty && self.editing.as_ref().is_some_and(|e| e.host.is_some()) =>
            {
                self.delete_formula();
                return true;
            }
            // An empty region goes away and leaves the crosshair, as in Mathcad.
            Named::Backspace | Named::Delete if empty => {
                self.delete_editing();
                return true;
            }
            Named::Backspace | Named::Delete
                if self.framed.is_some_and(|r| self.sheet.auto(r).is_some()) =>
            {
                self.delete_region();
                return true;
            }
            Named::Backspace | Named::Delete if !editing && !self.selected.is_empty() => {
                self.delete_selected();
                return true;
            }
            Named::Enter | Named::Delete | Named::Backspace
                if !editing && self.crosshair.is_some() =>
            {
                self.blank_line(n == Named::Enter, n == Named::Backspace);
                return true;
            }
            Named::ArrowLeft | Named::ArrowUp if editing && mods.shift() => Command::SelectLeft,
            Named::ArrowRight | Named::ArrowDown if editing && mods.shift() => Command::SelectRight,
            Named::Home if editing && mods.shift() => Command::LeafStart,
            Named::End if editing && mods.shift() => Command::LeafEnd,
            Named::ArrowLeft | Named::ArrowRight if editing && mods.control() && !empty => {
                self.sync_results();
                if n == Named::ArrowRight { Command::OperandRight } else { Command::OperandLeft }
            }
            Named::ArrowLeft | Named::ArrowRight if editing => {
                let right = n == Named::ArrowRight;
                self.sync_results();
                let Some(e) = &mut self.editing else { return true };
                let selecting = e.editor.selecting() || e.editor.marked().is_some();
                let before = e.editor.cursor().clone();
                e.editor.run(if right { &Command::Right } else { &Command::Left });
                if *e.editor.cursor() == before && !selecting && !self.field_beside(right) {
                    self.leave_side(if right { 1.0 } else { -1.0 }, 0.0);
                }
                return true;
            }
            Named::ArrowUp | Named::ArrowDown | Named::Tab
                if self.editing.as_mut().is_some_and(|e| e.editor.unmark()) =>
            {
                return true;
            }
            Named::ArrowUp | Named::ArrowDown
                if self
                    .editing
                    .as_mut()
                    .is_some_and(|e| e.editor.move_cell(n == Named::ArrowDown)) =>
            {
                return true;
            }
            Named::Tab if self.editing.as_ref().is_some_and(|e| e.slot.is_some()) => {
                self.next_field(mods.shift());
                return true;
            }
            Named::Tab if self.editing.as_ref().is_some_and(|e| e.editor.in_matrix_cell()) => {
                if !mods.shift() {
                    let at = |a: &Self| a.editing.as_ref().map(|e| e.editor.cursor().clone());
                    let before = at(self);
                    // Behind the last place of a result it goes on to the next region.
                    if !self.edit(vec![Command::Tab]) && at(self) == before {
                        self.next_region(false);
                    }
                } else if !self.editing.as_mut().is_some_and(|e| e.editor.previous_cell()) {
                    self.next_region(true);
                }
                return true;
            }
            Named::Tab if editing || self.crosshair.is_some() => {
                self.next_region(mods.shift());
                return true;
            }
            // A word alone, and then a space: it was to be a text.
            Named::Space if self.word_to_text(mods) => return true,
            Named::Space
                if mods.shift()
                    && self.editing.as_ref().is_some_and(|e| e.editor.in_matrix_cell()) =>
            {
                Command::NewColumn
            }
            Named::ArrowUp | Named::ArrowDown if editing => {
                // Always out of it, also from a numerator.
                if self.field_above_or_below(n == Named::ArrowDown) {
                    return true;
                }
                self.leave_side(0.0, if n == Named::ArrowDown { 1.0 } else { -1.0 });
                return true;
            }
            Named::Home if editing => Command::Home,
            Named::End if editing => Command::End,
            Named::Backspace if editing => Command::Backspace,
            Named::Delete if editing => Command::Delete,
            Named::ArrowLeft => return self.arrow(-1.0, 0.0, mods),
            Named::ArrowRight => return self.arrow(1.0, 0.0, mods),
            Named::ArrowUp => return self.arrow(0.0, -1.0, mods),
            Named::ArrowDown => return self.arrow(0.0, 1.0, mods),
            Named::Escape if self.leave_with_escape() => return true,
            Named::Escape => {
                self.finish();
                self.crosshair = None;
                self.selected.clear();
                return true;
            }
            // Another curve; nothing at a limit (as in Mathcad).
            Named::Enter
                if mods.shift() && self.editing.as_ref().is_some_and(|e| e.slot.is_some()) =>
            {
                if self.editing.as_ref().and_then(|e| e.slot).is_some_and(|s| !s.is_limit()) {
                    self.add_trace();
                }
                return true;
            }
            Named::Enter if editing && mods.shift() => Command::NewLine,
            // Leave the region; the crosshair waits on the next line below it.
            Named::Enter if editing => {
                self.leave_below();
                return true;
            }
            Named::Shift | Named::Control | Named::Alt | Named::AltGraph | Named::Super => {
                return true;
            }
            _ => return false,
        };
        self.edit(vec![cmd]);
        true
    }

    /// An arrow key outside a formula. Regions the crosshair merely passes through stay put.
    fn arrow(&mut self, dx: f32, dy: f32, mods: keyboard::Modifiers) -> bool {
        if self.framed.is_some() {
            self.leave_frame(dx, dy);
        } else if self.selected.is_empty() || self.crosshair.is_some() {
            self.nudge(dx, dy);
        } else if !mods.shift() && !mods.control() {
            self.move_selected(dx, dy);
        }
        true
    }

    /// How far down a formula with its results reaches as Mathcad sees it, in region coordinates. `None`
    /// for the fields of a plot.
    fn low_end(&self, e: &Editing) -> Option<f32> {
        let r = self.sheet.worksheet.regions.get(e.region)?;
        let math = matches!(r.content, hypatia_model::Content::Math(_));
        math.then(|| r.frame.top as f32 + hypatia_layout::room(&e.editor.view()).1)
    }

    /// Enter in a formula: leave it; the crosshair goes to the first grid line below it, at its left.
    fn leave_below(&mut self) {
        if self.leave_formula(true) {
            return;
        }
        let paper = self.sheet.paper();
        let spot = self.editing.as_ref().and_then(|e| {
            let r = self.sheet.worksheet.regions.get(e.region)?;
            let low = match self.low_end(e) {
                // Half a grid line more than ↓
                Some(low) => low + CLEAR + paper.grid / 2.0,
                None => {
                    let (_, y, _, height) = self.sheet.part_of(e.region)?.frame();
                    y + height + 3.7 - paper.top
                }
            };
            Some((r.frame.left as f32, paper.line_from(low)))
        });
        self.finish();
        self.crosshair = spot;
    }

    fn handle(&mut self, msg: Msg) {
        if self.asked.is_some() {
            match msg {
                Msg::Key(keyboard::Event::KeyPressed { key, modifiers, .. })
                    if key != Key::Named(Named::AltGraph) =>
                {
                    return self.question_key(&key, modifiers);
                }
                // Results, the window itself, and answers of dialogs that were open.
                Msg::Answer(_) | Msg::Key(_) | Msg::Dpi(_) | Msg::Resized(_) | Msg::Left => {}
                Msg::Calculated | Msg::Tick | Msg::Printed(_) | Msg::Release(..) => {}
                Msg::Picture(_) | Msg::SaveAs(_) | Msg::Pdf(_) | Msg::Open(_) => {}
                Msg::DroppedFile(_) => {}
                _ => return,
            }
        }
        if matches!(
            msg,
            Msg::Key(keyboard::Event::KeyPressed { .. }) | Msg::Press(..) | Msg::Tool(_)
        ) {
            self.message = None;
        }
        // The mouse puts the letters over the ribbon away.
        if matches!(msg, Msg::Press(..) | Msg::Context(_) | Msg::Tab(_) | Msg::Menu(_)) {
            (self.tips, self.alt_alone, self.by_letter) = (None, false, false);
        }
        match msg {
            Msg::Dpi(s) if s > 0.0 => self.dpi = s,
            Msg::Dpi(_) => {}
            Msg::Resized(s) => self.view = s,
            Msg::Calculated => self.calculated(),
            Msg::Tick => self.tick(),
            Msg::Close => self.close(),
            Msg::Answer(a) => self.answered(a),
            Msg::Picture(file) => self.picture_chosen(file),
            Msg::SaveAs(path) => self.save_as(path),
            Msg::Pdf(path) => self.pdf_to(path),
            Msg::Open(None) => {}
            Msg::Open(Some(path)) => self.open_other(&path),
            Msg::Dropped(paths, at) => self.dropped(&paths, at),
            Msg::DroppedFile(path) => {
                self.dropping.push(path);
                self.later = Some(Task::done(Msg::DroppedAll));
            }
            Msg::DroppedAll => {
                let paths = std::mem::take(&mut self.dropping);
                // Not every system tells where: then it goes to the middle.
                let at = self.system.as_mut().and_then(|s| s.pointer());
                let at = at.map(|at| Point::new(at.0 / self.dpi, at.1 / self.dpi));
                let at = at.unwrap_or(Point::new(self.view.width / 2.0, self.view.height / 2.0));
                if !paths.is_empty() {
                    self.dropped(&paths, at);
                }
            }
            Msg::Printed(Ok(said)) => self.status = said,
            Msg::Printed(Err(e)) => self.status = format!("Nicht gedruckt: {e}"),
            Msg::Key(k) => self.key(k),
            Msg::Tab(t) => (self.tab, self.menu, self.group) = (t, None, 0),
            Msg::Menu(m) => self.open_menu(m),
            Msg::Find(s) => (self.search.text, self.search.at_end) = (s, None),
            Msg::Replacement(s) => self.search.replacement = s,
            Msg::FindNext(back) => self.find(back),
            Msg::Replace => self.replace(),
            Msg::Choose(c) => self.choose(c),
            Msg::FocusField(id) => self.ask_focus = Some(id),
            Msg::Zoom(by) => {
                let zoom = self.zoom_step(by);
                self.zoom_here(zoom);
            }
            Msg::ZoomTo(zoom) => self.zoom_here(zoom),
            Msg::Pull => self.pull(),
            Msg::Groups(by) => self.turn_groups(by),
            Msg::Tool(t) => self.tool(t),
            Msg::Context(p) => self.context_menu(p),
            Msg::Left => self.alt_alone = false,
            Msg::Press(p, mods) => {
                self.mods = mods;
                self.pointer = p;
                if !self.press_bar(p) {
                    self.press(p);
                }
            }
            Msg::Drag(p) => {
                self.pointer = p;
                if !self.slide(p) {
                    self.dragging(p);
                }
            }
            Msg::Release(p, mods) => {
                self.mods = mods;
                if self.sliding.take().is_none() {
                    self.release(p);
                }
            }
            Msg::Wheel(delta, at) => self.wheel(delta, at),
        }
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        // The view follows the cursor, but not while the user looks elsewhere on purpose.
        let looks = matches!(
            msg,
            Msg::Wheel(..)
                | Msg::Zoom(_)
                | Msg::ZoomTo(_)
                | Msg::Press(..)
                | Msg::Drag(_)
                | Msg::Pull
                | Msg::Context(_)
                | Msg::Calculated
                | Msg::Tick
        );
        let other_window = matches!(msg, Msg::Resized(_) | Msg::Dpi(_));
        let rescaled = matches!(msg, Msg::Dpi(_));
        let before = self.spot();
        let seen = other_window && self.sees_spot();
        self.handle(msg);
        self.sheet.show_pages(self.pages());
        self.clamp();
        self.sync_plot_edit();
        if seen {
            self.follow(None);
        } else if !looks && !other_window {
            self.follow(before.as_ref());
        }
        if rescaled {
            // Its size in logical pixels is another one now.
            self.later = Some(window::latest().and_then(window::size).map(Msg::Resized));
        }
        self.do_what_waited();
        self.note_places();
        if std::mem::take(&mut self.closing) {
            return iced::exit();
        }
        if let Some(task) = self.later.take() {
            return task;
        }
        if std::mem::take(&mut self.ask) {
            return Task::perform(pick_picture(), Msg::Picture);
        }
        if std::mem::take(&mut self.ask_save) {
            let start = self
                .path
                .as_ref()
                .and_then(|p| p.parent())
                .map(PathBuf::from)
                .or_else(|| files::new_file_name().parent().map(PathBuf::from));
            let name = self.name.clone();
            let name = if name.ends_with(".mcdx") { name } else { format!("{name}.mcdx") };
            let kind = ("Arbeitsblätter", "mcdx");
            return Task::perform(
                pick_save_path("Speichern unter", kind, start, name),
                Msg::SaveAs,
            );
        }
        if std::mem::take(&mut self.ask_pdf) {
            let path = self.pdf_proposed();
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let start = path.parent().map(PathBuf::from);
            let kind = ("PDF-Dateien", "pdf");
            return Task::perform(pick_save_path("Als PDF speichern", kind, start, name), Msg::Pdf);
        }
        if std::mem::take(&mut self.ask_open) {
            let path = self.path.clone().unwrap_or_else(files::new_file_name);
            return Task::perform(pick_worksheet(path.parent().map(PathBuf::from)), Msg::Open);
        }
        if let Some(id) = self.ask_focus.take() {
            use iced::widget::operation::{focus, select_all};
            return Task::batch([focus(id), select_all(id)]);
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Msg> {
        // A layer of its own: pictures are only cut at the edge of their layer, so without it regions at
        // the edge of the sheet are drawn over the status bar and the ribbon.
        let sheet = iced::widget::Stack::new()
            .push(iced::widget::Space::new().width(Fill).height(Fill))
            .push(Canvas::new(self).width(Fill).height(Fill))
            .push(Canvas::new(view::Bars(self)).width(Fill).height(Fill))
            .clip(true);
        let (window, at): (Element<'_, Msg>, _) = if self.ribbon {
            let (ribbon, at, _) = self.ribbon_view();
            (iced::widget::column![ribbon, sheet, self.status_bar()].into(), at)
        } else {
            (iced::widget::column![sheet, self.status_bar()].into(), (0.0, 0.0))
        };
        // Always a stack, so that the fields keep their cursor when a menu opens.
        let mut all = iced::widget::Stack::new().push(window);
        if let Some(menu) = self.menu {
            all = all.push(self.menu_view(menu, at));
        }
        if self.tips.is_some() {
            all = all.push(self.tips_view());
        }
        if let Some(q) = &self.asked {
            all = all.push(self.question_view(q));
        }
        all.into()
    }

    /// The paper's corner in the window, on whole device pixels.
    fn corner(&self) -> (f32, f32) {
        let snap = |v: f32| (v * self.dpi).round() / self.dpi;
        (snap(self.page_left()), snap(-self.scroll.1 * self.zoom))
    }

    /// The desk, the pages and their grid.
    fn draw_paper(&self, renderer: &Renderer, size: Size) -> Geometry {
        let paper = self.sheet.body();
        let (zone, zone_page) = self.sheet.zone();
        let (zoom, dpi, pages) = (self.zoom, self.dpi, self.pages());
        let (left, top) = self.corner();
        let area = paper.grid_area(paper.height);
        let band = (zone != Zone::Sheet).then(|| (paper.band(zone), self.zone_area(zoom)));
        let look = PaperLook {
            left,
            top,
            zoom,
            dpi,
            pages,
            zone: (zone, zone_page),
            paper: [paper.width, paper.height, paper.grid],
            grid: area,
            band,
        };
        self.paper_drawn.draw(renderer, size, look, |frame| {
            let bounds = size;
            frame.fill_rectangle(Point::ORIGIN, bounds, DESK);
            let snap = |v: f32| (v * dpi).round() / dpi;
            let stride = paper.height + PAGE_GAP;
            for n in 0..pages {
                let at = Point::new(left, top + n as f32 * stride * zoom);
                let size = Size::new(paper.width * zoom, paper.height * zoom);
                if at.y < bounds.height && at.y + size.height > 0.0 {
                    // As in Mathcad: only the header or footer that is being edited stays white.
                    let sheet = if zone == Zone::Sheet { Color::WHITE } else { REST };
                    frame.fill_rectangle(at, size, sheet);
                    if let Some((band, area)) = band.filter(|_| n == zone_page) {
                        let [y0, y1] = band.map(|y| snap(at.y + y * zoom));
                        let size = Size::new(size.width, y1 - y0);
                        frame.fill_rectangle(Point::new(at.x, y0), size, Color::WHITE);
                        let at = Point::new(
                            (at.x + area.x).floor() + 0.5,
                            (at.y + area.y).floor() + 0.5,
                        );
                        let edge = Stroke::default().with_color(EDGE).with_width(1.0);
                        frame.stroke(&Path::rectangle(at, area.size()), edge);
                    }
                }
            }
            let [r, g, b] = hypatia_render::GRID_RGB;
            let ink = if zone == Zone::Sheet { Color::from_rgb8(r, g, b) } else { REST_GRID };
            let (hair, grid) = (1.0 / dpi, paper.grid);
            let [x0, y0, x1, y1] = area;
            let (gx, gy) = (|v: f32| snap(left + v * zoom), |v: f32| snap(top + v * zoom));
            let columns = ((x1 - x0) / grid).round() as usize;
            let rows = ((y1 - y0) / grid).round() as usize;
            for n in 0..pages {
                let down = n as f32 * stride;
                if gy(down + y1) < 0.0 || gy(down + y0) > bounds.height {
                    continue;
                }
                for i in 0..=columns {
                    let at = Point::new(gx(x0 + i as f32 * grid), gy(down + y0));
                    frame.fill_rectangle(at, Size::new(hair, gy(down + y1) - gy(down + y0)), ink);
                }
                for i in 0..=rows {
                    let y = gy(down + y0 + i as f32 * grid);
                    if (0.0..=bounds.height).contains(&y) {
                        let at = Point::new(gx(x0), y);
                        frame.fill_rectangle(at, Size::new(gx(x1) - gx(x0), hair), ink);
                    }
                }
            }
        })
    }

    /// Where a region is in the window: what is framed, and where the mouse is over it. `ex` is how much
    /// lower the page breaks put it, `extra` how much lower they put a place in it.
    fn area_of(&self, p: &Part, ex: f32, extra: impl Fn(f32) -> f32) -> Rectangle {
        let ((left, top), zoom) = (self.corner(), self.zoom);
        if p.is_text || p.is_picture() || p.auto.is_some() {
            let (x, y, w, h) = p.bounds();
            let at = Point::new(left + x * zoom, top + (y + extra(y)) * zoom);
            return Rectangle::new(at, Size::new(w * zoom, h * zoom));
        }
        let at = Point::new(left + p.x * zoom - 2.0, top + (p.y + ex) * zoom);
        Rectangle::new(at, Size::new(p.width * zoom + 4.0, p.height * zoom))
    }

    /// The region with an error at this place in the window.
    fn error_at(&self, at: Point) -> Option<usize> {
        let (zone, page) = self.sheet.zone();
        let mut wrong = self.sheet.parts.iter().filter(|p| p.error.is_some() && p.zone == zone);
        wrong.find_map(|p| {
            let own = self.sheet.paper_of(p.zone, page);
            let ex = own.extra(p.origin.1);
            let (first, last) = own.pages_spanned(p.origin.1, p.y + p.height);
            let extra = |y: f32| if first == last { ex } else { own.extra(y).max(ex) };
            self.area_of(p, ex, extra).contains(at).then_some(p.region)
        })
    }

    fn raster(&self, part: &Part, scale: f32) -> Option<Raster> {
        let mut cache = self.cache.borrow_mut();
        if cache.scale != scale {
            *cache = Cache { scale, parts: HashMap::new(), turn: cache.turn };
        }
        let turn = cache.turn;
        let (picture, seen) = cache.parts.entry(part.key).or_insert_with(|| {
            let draw = || {
                // Large ones at a high zoom with fewer pixels: else they would take hundreds of
                // megabytes, or not be drawn at all.
                let (w, h) = (part.width * scale, part.height * scale);
                let mut fit = (MOST_PIXELS / (w * h)).sqrt().min(MOST_SIDE / w.max(h)).min(1.0);
                let (p, offset) = loop {
                    match part.raster(scale * fit) {
                        Some(r) => break r,
                        None if w.max(h) * fit > 1000.0 => fit *= 0.7,
                        None => return None,
                    }
                };
                let handle = Handle::from_rgba(p.width(), p.height(), hypatia_render::rgba(&p));
                let (width, height) = (p.width() as f32, p.height() as f32);
                Some(Raster { handle, cuts: Default::default(), width, height, offset, fit })
            };
            (draw(), turn)
        });
        *seen = turn;
        picture.clone()
    }

    /// Forget pictures of regions that no longer look like that. Called after every change.
    fn prune(&self) {
        self.generation.set(self.generation.get() + 1);
        self.forget_pictures();
    }

    fn forget_pictures(&self) {
        let keys: std::collections::HashSet<u64> = self.sheet.parts.iter().map(|p| p.key).collect();
        self.cache.borrow_mut().parts.retain(|k, _| keys.contains(k));
    }
}

#[derive(Default)]
pub struct Mouse {
    down: bool,
    /// Where the last move event was. Several events can arrive at once, and `cursor` is then
    /// already where the last of them ends, not where the button was pressed.
    at: Option<Point>,
    /// Keys held, in step with the mouse.
    mods: keyboard::Modifiers,
}

/// The sign beside a formula that is being worked out: a disc with a piece left out, as in Mathcad.
fn clock(frame: &mut Pen, at: Point, zoom: f32) {
    let r = 4.0 * zoom;
    let disc = Path::new(|b| {
        b.move_to(at);
        b.line_to(Point::new(at.x, at.y - r));
        b.arc(canvas::path::Arc {
            center: at,
            radius: r,
            start_angle: iced::Radians(-std::f32::consts::FRAC_PI_2),
            end_angle: iced::Radians(std::f32::consts::PI),
        });
        b.close();
    });
    frame.fill(&disc, Color::from_rgb(1.0, 0.65, 0.0));
}

impl canvas::Program<Msg> for App {
    type State = Mouse;

    fn mouse_interaction(
        &self,
        state: &Mouse,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.down && self.drag.as_ref().is_some_and(|d| d.moved && !d.regions.is_empty()) {
            return mouse::Interaction::Grabbing;
        }
        let Some(p) = cursor.position_in(bounds) else { return mouse::Interaction::default() };
        if self.outside_zone(p) || self.sliding.is_some() || self.on_bar(p) {
            return mouse::Interaction::Idle;
        }
        let (x, y) = self.to_page(p);
        let dragged = self.drag.as_ref().and_then(|d| d.resize).map(|r| r.side);
        match dragged.or(self.handle_at(x, y).map(|g| g.side)) {
            Some(Side::Bottom) => return mouse::Interaction::ResizingVertically,
            Some(Side::Right) => return mouse::Interaction::ResizingHorizontally,
            Some(Side::Corner) => return mouse::Interaction::ResizingDiagonallyDown,
            None => {}
        }
        match self.sheet.hit(x, y) {
            Some(part) if (part.is_math || part.is_text) && !part.on_border(x, y) => {
                mouse::Interaction::Text
            }
            Some(part)
                if part.is_picture()
                    && !self.selected.contains(&part.region)
                    && !(self.framed == Some(part.region) && part.on_border(x, y)) =>
            {
                mouse::Interaction::Pointer
            }
            Some(_) => mouse::Interaction::Grab,
            None if !self.on_paper(p) => mouse::Interaction::Idle,
            None => mouse::Interaction::Crosshair,
        }
    }

    fn update(
        &self,
        state: &mut Mouse,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Msg>> {
        if let Event::Mouse(mouse::Event::CursorMoved { position }) = event {
            state.at = Some(*position);
        }
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
            state.mods = programs::mods_as_elsewhere(*m);
        }
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => Some(
                canvas::Action::publish(Msg::Wheel(*delta, cursor.position_in(bounds)))
                    .and_capture(),
            ),
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = state.at.or(cursor.position()).filter(|p| bounds.contains(*p))?;
                let p = Point::new(at.x - bounds.x, at.y - bounds.y);
                state.down = true;
                Some(canvas::Action::publish(Msg::Press(p, state.mods)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) if !state.down => {
                let at = state.at.or(cursor.position()).filter(|p| bounds.contains(*p))?;
                let p = Point::new(at.x - bounds.x, at.y - bounds.y);
                Some(canvas::Action::publish(Msg::Context(p)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.down => {
                state.down = false;
                let at = state.at.or(cursor.position())?;
                let p = Point::new(at.x - bounds.x, at.y - bounds.y);
                Some(canvas::Action::publish(Msg::Release(p, state.mods)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.down => {
                let p = Point::new(position.x - bounds.x, position.y - bounds.y);
                Some(canvas::Action::publish(Msg::Drag(p)))
            }
            // The error under the mouse is shown. Nothing else changes with it.
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
                let over = cursor.position_in(bounds).and_then(|p| self.error_at(p));
                (self.told.get() != over).then(canvas::Action::request_redraw)
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _: &Mouse,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        self.cache.borrow_mut().next_turn();
        let paper_drawn = self.draw_paper(renderer, bounds.size());
        let mut frame = Pen::new(renderer, bounds.size());
        let sheet = &self.sheet;
        let paper = sheet.body();
        let (zone, zone_page) = sheet.zone();
        let (zoom, dpi) = (self.zoom, self.dpi);
        let scale = zoom * dpi;
        // Everything is placed on whole device pixels.
        let snap = |v: f32| (v * dpi).round() / dpi;
        let (left, top) = self.corner();
        // What is being edited can also be a header or footer.
        let active = sheet.paper();
        let page = |x: f32, y: f32| Point::new(left + x * zoom, top + active.show(y) * zoom);
        let pages = self.pages();
        let stride = paper.height + PAGE_GAP;
        let hair = 1.0 / dpi;
        let mut tip = None;
        let over = cursor.position_in(bounds).and_then(|p| self.error_at(p));
        self.told.set(over);
        // Regions being dragged follow the mouse, also between the pages; the others selected with the one
        // that was taken keep their distances to it.
        let mut taken = None;
        let (moving, shift) = match &self.drag {
            Some(d) if d.moved && !d.regions.is_empty() => {
                taken = sheet.hit(d.from.0, d.from.1).map(|p| p.origin.1);
                let ((x0, y0), (x1, y1)) = d.seen;
                (d.regions.as_slice(), ((x1 - x0) * zoom, (y1 - y0) * zoom))
            }
            _ => (&[][..], (0.0, 0.0)),
        };
        for p in &sheet.parts {
            let (sx, sy) = if moving.contains(&p.region) { shift } else { (0.0, 0.0) };
            if p.zone != Zone::Sheet {
                for n in 0..pages {
                    let y = top + n as f32 * stride * zoom;
                    if y < bounds.height && y + paper.height * zoom > 0.0 {
                        self.draw_in_zone(&mut frame, p, n, pages, Point::new(left + sx, y + sy));
                    }
                }
                if p.zone != zone {
                    continue;
                }
            }
            let own = sheet.paper_of(p.zone, zone_page);
            // A region stays on the page its baseline is on.
            let on_move = moving.contains(&p.region);
            let ex = own.extra(taken.filter(|_| on_move).unwrap_or(p.origin.1));
            // The first and last page it is on; while it is dragged it is in one piece.
            let (first, last) =
                if on_move { (0, 0) } else { own.pages_spanned(p.origin.1, p.y + p.height) };
            let extra = |y: f32| if first == last { ex } else { own.extra(y).max(ex) };
            let page = |x: f32, y: f32| Point::new(left + x * zoom, top + (y + extra(y)) * zoom);
            let y = top + (p.y + ex) * zoom + sy;
            if y > bounds.height || y + (p.height + 60.0) * zoom < 0.0 {
                continue;
            }
            let x = left + p.x * zoom + sx;
            if let Some(r) = self.raster(p, scale).filter(|_| p.zone == Zone::Sheet) {
                // Pixels of the picture, which can be larger than those of the screen.
                let (scale, dpi) = (scale * r.fit, dpi * r.fit);
                let filter = r.filter();
                let at = Point::new(snap(x) + r.offset.0 / dpi, snap(y) + r.offset.1 / dpi);
                let size = Size::new(r.width / dpi, r.height / dpi);
                // A region across a page break is cut there and goes on at the top of the next page,
                // as in Mathcad (it is not pushed).
                let (first, last) =
                    paper.pages_spanned(p.origin.1, p.y + (r.offset.1 + r.height) / scale);
                if first == last || on_move {
                    let image = Image::new(r.handle.clone()).filter_method(filter).snap(true);
                    frame.draw_image(Rectangle::new(at, size), image);
                }
                let (first, last) = if on_move { (0, 0) } else { (first, last) };
                for k in (first..=last).filter(|_| first != last) {
                    // The rows of the picture that fall in the grid of page k.
                    let [_, y0, _, y1] = paper.grid_area(paper.height);
                    let strip = paper.strip();
                    let (area_top, area_bottom) =
                        (paper.top + k as f32 * strip, paper.top + k as f32 * strip + (y1 - y0));
                    let own = p.y + r.offset.1 / scale;
                    let (from, to) = (own.max(area_top), (own + r.height / scale).min(area_bottom));
                    let rows = |v: f32| {
                        (((v - own) * scale).round().max(0.0) as usize).min(r.height as usize)
                    };
                    let (r0, r1) = (rows(from), rows(to));
                    if r1 <= r0 {
                        continue;
                    }
                    let handle = zones::cut_out(&r, 0..r.width as usize, r0..r1);
                    let extra = k as f32 * (paper.height + PAGE_GAP - strip);
                    let drawn_at = Point::new(
                        snap(x) + r.offset.0 / dpi,
                        snap(top + (own + extra) * zoom + sy) + r0 as f32 / dpi,
                    );
                    let image = Image::new(handle).filter_method(filter).snap(true);
                    frame.draw_image(
                        Rectangle::new(drawn_at, Size::new(r.width / dpi, (r1 - r0) as f32 / dpi)),
                        image,
                    );
                }
            }
            let area = self.area_of(p, ex, extra) + iced::Vector::new(sx, sy);
            // A frame across a page break is cut there like the region, without a line at the cut.
            let pieces = |area: Rectangle, whole_pixels: bool| {
                let strip = own.strip();
                let screen = |y: f32| (y - sy - top) / zoom - ex;
                let (above, below) = (screen(area.y), screen(area.y + area.height));
                (first..=last)
                    .filter_map(|k| {
                        let mut piece = area;
                        if first != last {
                            let start = own.top + k as f32 * strip;
                            let extra = k as f32 * (own.height + PAGE_GAP - strip);
                            let (y0, y1) = (above.max(start), below.min(start + strip));
                            piece.y = top + (y0 + extra) * zoom;
                            piece.height = (y1 - y0) * zoom;
                        }
                        if whole_pixels {
                            // (else the thin line blurs)
                            piece.x = piece.x.floor() + 0.5;
                            piece.y = piece.y.floor() + 0.5;
                            piece.width = piece.width.round();
                            piece.height = piece.height.round();
                        }
                        let line = outline(piece, k == first, k == last);
                        (piece.height > 0.0).then_some((piece, line))
                    })
                    .collect::<Vec<_>>()
            };
            if let Some((cx, cy)) = p.clock {
                let at = page(cx, cy);
                clock(&mut frame, Point::new(at.x + sx, at.y + sy), zoom);
            }
            // The cursor is not seen while its region is dragged.
            let writing = self.writing.as_ref().filter(|w| w.region == p.region && !on_move);
            if let Some(w) = writing {
                for (mx, my, mw, mh) in p.text_marks(&w.editor.range()) {
                    let size = Size::new(mw * zoom, mh * zoom);
                    frame.fill_rectangle(page(mx, my), size, Color { a: 0.2, ..BLUE });
                }
                if let Some((cx, top, bottom)) = p.text_caret(w.editor.cursor(), w.line_end) {
                    let a = page(cx, top);
                    let size = Size::new(1.5_f32.max(hair), (bottom - top) * zoom);
                    frame.fill_rectangle(Point::new(snap(a.x), a.y), size, BLUE);
                }
            }
            if self.selected.contains(&p.region) || moving.contains(&p.region) {
                let stroke = Stroke::default().with_color(Color { a: 0.6, ..BLUE }).with_width(1.0);
                for (part, line) in pieces(area, false) {
                    frame.fill_rectangle(part.position(), part.size(), Color { a: 0.08, ..BLUE });
                    frame.stroke(&line, stroke);
                }
            }
            let editing = self.editing.as_ref().filter(|e| e.region == p.region && !on_move);
            if editing.is_some() || writing.is_some() || self.framed == Some(p.region) && !on_move {
                // As in Mathcad: what is being edited has a thin dashed frame.
                let dashes = canvas::LineDash { segments: &[5.0, 3.0], offset: 0 };
                let stroke = Stroke { line_dash: dashes, ..Stroke::default().with_color(ACTIVE) };
                for (_, line) in pieces(area, true) {
                    frame.stroke(&line, stroke);
                }
            }
            if let Some(Field::Text(id)) = editing.map(Editing::field)
                && let Some((fx, fy, w, h)) = p.inner_frame(id)
            {
                let at = page(fx, fy);
                let at = Point::new(at.x.floor() + 0.5, at.y.floor() + 0.5);
                let size = Size::new((w * zoom).round(), (h * zoom).round());
                let dashes = canvas::LineDash { segments: &[5.0, 3.0], offset: 0 };
                let stroke = Stroke { line_dash: dashes, ..Stroke::default().with_color(ACTIVE) };
                frame.stroke(&Path::rectangle(at, size), stroke);
            }
            // The expressions of the axis the cursor is at, with Mathcad's names of the fields.
            if let Some((x_axis, i)) = editing.and_then(|e| e.slot?.name())
                && let Some(((fx, fy, w, h), unit)) = p.names_frame(x_axis, i)
            {
                let at = page(fx, fy);
                let at = Point::new(at.x.floor() + 0.5, at.y.floor() + 0.5);
                let size = Size::new((w * zoom).round(), (h * zoom).round());
                let dashes = canvas::LineDash { segments: &[5.0, 3.0], offset: 0 };
                let stroke = Stroke { line_dash: dashes, ..Stroke::default().with_color(ACTIVE) };
                frame.stroke(&Path::rectangle(at, size), stroke);
                let name = if x_axis { "x-Achse" } else { "y-Achse" };
                let mut small = |s: &str, x: f32, y: f32| {
                    frame.fill_text(Text {
                        content: s.into(),
                        position: Point::new(x, y),
                        color: ACTIVE,
                        size: (6.0 * zoom).into(),
                        ..Text::default()
                    });
                };
                small(name, at.x, at.y - 8.0 * zoom);
                if i == 0 {
                    small("Einheiten", page(unit, 0.0).x, at.y + 0.5 * zoom);
                }
            }
            let green = p.again.iter().map(|a| (&a.frame, GREEN));
            for ((fx, fy, w, h), colour) in green.chain(p.frames.iter().map(|f| (f, RED))) {
                let at = page(*fx, *fy);
                let at = Point::new(at.x.floor() + 0.5, at.y.floor() + 0.5);
                let size = Size::new((w * zoom).round(), (h * zoom).round());
                let shape = Path::rounded_rectangle(at, size, (3.0 * zoom).into());
                frame.stroke(&shape, Stroke::default().with_color(colour).with_width(1.0));
            }
            // The cursor is in a name that was already defined.
            if let Some(e) = editing
                && (p.again.iter())
                    .any(|a| a.field == e.field() && e.editor.cursor().path.starts_with(&a.path))
            {
                tip = Some((Rectangle { x, y, ..area }, DEFINED_AGAIN.into(), GREEN));
            }
            // What is wrong is told where the cursor is, else where the mouse is.
            if let Some(e) = &p.error
                && (editing.is_some() || tip.is_none() && over == Some(p.region))
            {
                tip = Some((Rectangle { x, y, ..area }, e.clone(), RED));
            }
            if let Some(e) = editing
                && let Some((fx, fy, w, h)) =
                    e.editor.marked().and_then(|at| p.result_box(e.field(), &at))
            {
                // Once more Backspace or Entf takes it away.
                let size = Size::new(w * zoom, h * zoom);
                frame.fill_rectangle(page(fx, fy), size, Color { a: 0.3, ..RED });
            } else if let Some(e) = editing
                && let Some(c) = p.caret(e.field(), &e.editor.view(), e.editor.cursor())
            {
                // Grey where nothing can be typed, as in Mathcad.
                let colour = if e.editor.behind_formula() { READ_ONLY } else { BLUE };
                match c {
                    Caret::Line { x, top, bottom } => {
                        let a = page(x, top);
                        frame.fill_rectangle(
                            Point::new(snap(a.x), a.y),
                            Size::new(1.5_f32.max(hair), (bottom - top) * zoom),
                            colour,
                        );
                    }
                    Caret::Box { x, top, width, height } => {
                        let a = page(x, top);
                        let size = Size::new(width * zoom, height * zoom);
                        frame.fill_rectangle(a, size, Color { a: 0.15, ..colour });
                        frame.stroke(
                            &Path::rectangle(a, size),
                            Stroke::default().with_color(colour).with_width(1.0),
                        );
                    }
                }
            }
        }
        let handle = if self.writing.is_some() || self.framed.is_some() { ACTIVE } else { BLUE };
        for Grip { x: hx, y: hy, .. } in self.handles().into_iter().filter(|_| moving.is_empty()) {
            let c = page(hx, hy);
            let at = Point::new(c.x.floor() - 2.5, c.y.floor() - 2.5);
            let size = Size::new(6.0, 6.0);
            frame.fill_rectangle(at, size, Color::WHITE);
            frame.stroke(
                &Path::rectangle(at, size),
                Stroke::default().with_color(handle).with_width(1.0),
            );
        }
        let rubber =
            |d: &&Drag| d.moved && d.regions.is_empty() && d.inside.is_none() && d.resize.is_none();
        if let Some(d) = self.drag.as_ref().filter(rubber) {
            let (a, b) = (page(d.from.0, d.from.1), page(d.now.0, d.now.1));
            let at = Point::new(a.x.min(b.x), a.y.min(b.y));
            let size = Size::new((a.x - b.x).abs(), (a.y - b.y).abs());
            frame.fill_rectangle(at, size, Color { a: 0.08, ..BLUE });
            frame.stroke(
                &Path::rectangle(at, size),
                Stroke::default().with_color(BLUE).with_width(1.0),
            );
        }
        if let Some((cx, cy)) = self.crosshair {
            let c = page(cx + active.left, cy + active.top);
            let arm = 6.0 * zoom.max(1.0);
            let stroke = Stroke::default().with_color(BLUE).with_width(1.5);
            frame.stroke(
                &Path::line(Point::new(c.x - arm, c.y), Point::new(c.x + arm, c.y)),
                stroke,
            );
            frame.stroke(
                &Path::line(Point::new(c.x, c.y - arm), Point::new(c.x, c.y + arm)),
                stroke,
            );
        }
        if let Some((area, words, color)) = tip {
            let (position, content) = self.tip_place(area, &words);
            frame.fill_text(Text {
                content,
                position,
                color,
                size: 14.0.into(),
                ..Text::default()
            });
        }
        vec![paper_drawn, frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::GRID;
    use hypatia_edit::{At, Cursor};
    use hypatia_model::{Expr, LineStyle, Op, Symbol};

    const NONE: keyboard::Modifiers = keyboard::Modifiers::empty();

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hypatia-app-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn app() -> App {
        let dir = temp("app");
        App::with_recovery(None, dir.join("recovery.mcdx")).0
    }

    fn typ(a: &mut App, s: &str) {
        let cmds = s.chars().map(Command::Char).collect();
        a.edit(cmds);
    }

    /// The keys as the comparison with Mathcad writes them.
    fn tokens(a: &mut App, keys: &str) {
        let mut rest = keys;
        while let Some(c) = rest.chars().next() {
            let token = rest.strip_prefix('{').and_then(|r| r.split_once('}'));
            let Some((name, after)) = token else {
                typ(a, &c.to_string());
                rest = &rest[c.len_utf8()..];
                continue;
            };
            rest = after;
            let command = match name {
                "49" => {
                    rest = rest.strip_prefix("{space}").unwrap_or(rest);
                    Command::Char('^')
                }
                "Right" => Command::Right,
                "ctrl+minus" => Command::Subscript,
                "ctrl+period" => Command::Symbolic,
                "ctrl+m" => Command::Matrix,
                "shift+Return" => Command::NewLine,
                "shift+space" => Command::NewColumn,
                "108+20" => Command::Char('\\'),
                "108+17" => Command::Char('['),
                "108+94" => Command::Char('|'),
                "ctrl+shift+i" => Command::Template(Op::Integral),
                "ctrl+shift+d" => Command::Template(Op::Derivative),
                "ctrl+shift+4" => Command::Template(Op::Summation),
                "ctrl+l" => Command::Template(Op::Limit(hypatia_model::Side::Both)),
                "!equal" => Command::Infix(Op::Equal),
                name => panic!("{name}"),
            };
            a.edit(vec![command]);
        }
    }

    #[test]
    fn steps_to_undo_share_what_did_not_change() {
        let mut a = app();
        for row in 0..4 {
            a.crosshair = Some((0.0, row as f32 * 3.0 * GRID));
            typ(&mut a, "1+2=");
            a.finish();
        }
        let [.., one, two] = a.history.as_slice() else { panic!() };
        for (x, y) in one.regions.0.iter().zip(&two.regions.0).take(2) {
            assert!(std::sync::Arc::ptr_eq(x, y));
        }
        // And they still say how it was.
        let now = a.sheet.regions();
        a.undo_regions();
        assert_ne!(a.sheet.regions().len(), now.len());
        a.redo_regions();
        assert_eq!(a.sheet.regions(), now);
    }

    #[test]
    fn pictures_out_of_view_go_when_there_are_many() {
        let mut a = app();
        for row in 0..12 {
            a.crosshair = Some((0.0, row as f32 * 3.0 * GRID));
            typ(&mut a, &format!("{row}+123456789+123456789="));
            a.finish();
        }
        let bytes = |a: &App| {
            let cache = a.cache.borrow();
            cache
                .parts
                .values()
                .filter_map(|(r, _)| r.as_ref())
                .map(|r| r.width * r.height * 4.0)
                .sum::<f32>()
        };
        // Each is in view once.
        let mut largest = 0.0_f32;
        for p in &a.sheet.parts {
            a.cache.borrow_mut().next_turn();
            a.raster(p, 24.0).unwrap();
            largest = largest.max(bytes(&a));
        }
        let one = bytes(&a) / a.cache.borrow().parts.len() as f32;
        assert!(12.0 * one > MOST_KEPT, "too small for this test: {one}");
        assert!(largest <= MOST_KEPT + one * 1.5, "{largest}");
        // What was drawn last stays.
        assert!(a.cache.borrow().parts.contains_key(&a.sheet.parts.last().unwrap().key));
    }

    /// Empty without the maintainer's recordings, which are not published (CONTRIBUTING.md).
    fn recorded(name: &str) -> String {
        let lab = concat!(env!("CARGO_MANIFEST_DIR"), "/../../lab");
        if !std::path::Path::new(lab).exists() {
            eprintln!("no recordings: skipped");
            return String::new();
        }
        std::fs::read_to_string(format!("{lab}/recorded/app/{name}.txt")).unwrap()
    }

    #[test]
    fn enter_and_down_go_where_they_go_in_mathcad() {
        for line in recorded("below").lines().filter(|l| !l.starts_with('#')) {
            let (keys, want) = line.split_once("  ==>  ").unwrap();
            let want: Vec<f32> = want.split_whitespace().map(|n| n.parse().unwrap()).collect();
            for (i, want) in want.into_iter().enumerate() {
                let mut a = app();
                // Letter, as in the recording
                let grid = if i % 2 == 0 { 19.2 } else { 9.6 };
                a.sheet.worksheet.settings.page.grid = f64::from(grid);
                a.crosshair = Some((grid, 4.0 * grid));
                tokens(&mut a, keys);
                a.named(Named::End, NONE);
                a.named(if i < 2 { Named::Enter } else { Named::ArrowDown }, NONE);
                let (x, y) = a.crosshair.unwrap();
                assert_eq!((x / grid, (y / grid - 4.0).round()), (1.0, want), "{keys} {i}");
            }
        }
    }

    #[test]
    fn formulas_are_as_high_as_in_mathcad() {
        for line in recorded("heights").lines().filter(|l| !l.starts_with('#')) {
            let (keys, want) = line.split_once("  ==>  ").unwrap();
            let mut a = app();
            a.crosshair = Some((GRID, 4.0 * GRID));
            tokens(&mut a, keys);
            let (above, below) = hypatia_layout::room(a.editing.as_ref().unwrap().editor.expr());
            let want: f32 = want.parse().unwrap();
            assert!((above + below - want).abs() < 0.75, "{keys}: {}, not {want}", above + below);
        }
    }

    /// Recorded in `task-equations-num.scene`: the long solutions in the middle need the room.
    #[test]
    fn enter_goes_below_the_results_of_all_arrows() {
        let mut a = app();
        a.crosshair = Some((GRID, 4.0 * GRID));
        tokens(
            &mut a,
            "x{49}{space}3{Right}-2*x-5{!equal}0{ctrl+period}solve,x{ctrl+period}float,5",
        );
        a.named(Named::Enter, NONE);
        let (_, y) = a.crosshair.unwrap();
        assert_eq!((y / GRID).round(), 12.0);
    }

    /// What a sheet of `lab/mathcad/sequences` shows after typing it, as the comparison does.
    #[test]
    #[ignore = "a tool: SCENE=file, QUICK=1 for the patience of the window"]
    fn a_sheet_typed_as_in_the_comparison() {
        let scene = std::fs::read_to_string(std::env::var("SCENE").unwrap()).unwrap();
        let dir = temp("scene");
        let quick = std::env::var("QUICK").is_ok();
        let engine =
            || if quick { Background::new(PATIENCE, || {}) } else { Background::patient() };
        let mut a = App::with_engine(None, dir.join("recovery.mcdx"), &engine).0;
        let wait = |a: &mut App| {
            while a.sheet.waiting() {
                let _ = a.update(Msg::Calculated);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        // Letter, as there
        let grid = 19.2;
        a.sheet.worksheet.settings.page.grid = f64::from(grid);
        a.crosshair = Some((2.0 * grid, 2.0 * grid));
        for part in scene.replace('\n', "").split_inclusive('}') {
            let (keys, token) = part.rsplit_once('{').unwrap_or((part, ""));
            for c in keys.chars() {
                if a.editing.is_some() || a.writing.is_none() {
                    typ(&mut a, &c.to_string());
                } else {
                    a.write(&c.to_string());
                }
            }
            match token {
                "" => {}
                t if t.starts_with('@') => {}
                "space}" => {}
                "ctrl+g}" => _ = a.edit(vec![Command::Greek]),
                "!wait}" => wait(&mut a),
                "Return}" => _ = a.named(Named::Enter, NONE),
                "Tab}" => _ = a.named(Named::Tab, NONE),
                "Down}" => _ = a.named(Named::ArrowDown, NONE),
                "ctrl+shift+t}" => a.tool(Tool::TextBlock),
                "ctrl+t}" => a.tool(Tool::Text),
                t => tokens(&mut a, &format!("{{{t}")),
            }
        }
        wait(&mut a);
        for (i, p) in a.sheet.parts.iter().enumerate() {
            println!(
                "{i} ({}): {} ==> {:?}",
                a.sheet.worksheet.regions[p.region].frame.top / f64::from(grid),
                a.sheet.view(p.region, Field::Own).map(|e| e.to_string()).unwrap_or_default(),
                p.error
            );
        }
    }

    fn shown(a: &App, region: usize) -> String {
        a.sheet.expr(region).map(|e| e.to_string()).unwrap_or_default()
    }

    #[test]
    fn arguments_that_go_next_are_marked() {
        let mut a = app();
        a.crosshair = Some((GRID, 2.0 * GRID));
        typ(&mut a, "f(1,2)");
        let marked = |a: &App| {
            let e = a.editing.as_ref().unwrap();
            let at = e.editor.marked()?;
            let (left, _, width, height) = a.sheet.part_of(e.region)?.result_box(e.field(), &at)?;
            assert!(left > 0.0 && width > 20.0 && height > 10.0, "{left} {width} {height}");
            Some(e.editor.cursor().clone())
        };
        assert_eq!(marked(&a), None);
        a.named(Named::Backspace, NONE);
        let at = marked(&a).expect("marked");
        // A click elsewhere takes the mark away, and with it what the next key would do.
        let e = a.editing.as_mut().unwrap();
        e.editor.set_cursor(at);
        assert_eq!(marked(&a), None);
        a.named(Named::Backspace, NONE);
        assert!(marked(&a).is_some());
        a.named(Named::ArrowUp, NONE);
        assert_eq!(marked(&a), None);
        for _ in 0..2 {
            a.named(Named::Backspace, NONE);
        }
        assert_eq!(shown(&a, 0), "f");
    }

    #[test]
    fn the_cursor_goes_through_a_result_and_cannot_change_it() {
        let mut a = app();
        a.crosshair = Some((GRID, 2.0 * GRID));
        typ(&mut a, "12*3=");
        let copied = |a: &mut App| {
            a.copy(false);
            match a.clipboard.take() {
                Some(Clip::Expr(_, text)) => text,
                Some(Clip::Text(t, _)) => t.paragraphs.join("|"),
                _ => String::new(),
            }
        };
        a.named(Named::ArrowLeft, NONE);
        a.named(Named::ArrowLeft, NONE);
        a.named(Named::ArrowLeft, keyboard::Modifiers::SHIFT);
        assert_eq!(copied(&mut a), "36");
        a.named(Named::ArrowLeft, keyboard::Modifiers::SHIFT);
        assert_eq!(copied(&mut a), "(= 3 36)");
        typ(&mut a, "7");
        a.named(Named::Backspace, NONE);
        assert_eq!(shown(&a, 0), "12*3 =");
        // The mark goes with an arrow key, which does nothing else.
        a.named(Named::End, NONE);
        for key in [Named::ArrowLeft, Named::ArrowRight, Named::ArrowUp, Named::Tab] {
            a.named(Named::Backspace, NONE);
            assert!(a.editing.as_ref().unwrap().editor.marked().is_some());
            a.named(key, NONE);
            assert!(a.editing.as_ref().is_some_and(|e| e.editor.marked().is_none()), "{key:?}");
        }
        // The next Right leaves the formula: it was at its end.
        a.named(Named::ArrowRight, NONE);
        assert!(a.editing.is_none() && a.crosshair.is_some());
        // Back in from the right, and taken away.
        // One step: there is room for the unit in the frame, which is the same as while editing.
        a.named(Named::ArrowLeft, NONE);
        assert!(a.editing.is_some());
        a.named(Named::Backspace, NONE);
        a.named(Named::Backspace, NONE);
        assert_eq!(shown(&a, 0), "12*3");
        a.named(Named::ArrowRight, NONE);
        assert!(a.editing.is_none());
    }

    /// `x →` is `x`; with `slow` in it only once the flag is set.
    struct Slow(std::sync::Arc<std::sync::atomic::AtomicBool>, hypatia_cas::Stop);

    impl hypatia_eval::Symbolic for Slow {
        fn symbolic(&mut self, e: &Expr, _: Option<&Expr>) -> Result<Expr, String> {
            while e.to_string().contains("slow")
                && !self.0.load(std::sync::atomic::Ordering::SeqCst)
                && !self.1.is_due()
            {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            // Something high, for `tall`.
            Ok(if e.to_string().contains("tall") {
                let half = Expr::apply(hypatia_model::Op::Div, [e.clone(), e.clone()]);
                Expr::apply(hypatia_model::Op::Div, [half.clone(), half])
            } else {
                e.clone()
            })
        }
    }

    /// A window that waits for slow answers in the background, and what lets them come.
    fn slow_app(name: &str) -> (App, PathBuf, impl Fn(&mut App)) {
        let go = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = go.clone();
        let engine = move || {
            let flag = flag.clone();
            Background::with(
                Box::new(move |stop| Box::new(Slow(flag.clone(), stop))),
                Some(std::time::Duration::from_millis(20)),
                || {},
            )
        };
        let dir = temp(name);
        let a = App::with_engine(None, dir.join("recovery.mcdx"), &engine).0;
        let finish = move |a: &mut App| {
            go.store(true, std::sync::atomic::Ordering::SeqCst);
            let start = std::time::Instant::now();
            while a.sheet.waiting() {
                assert!(start.elapsed().as_secs() < 10, "no answer");
                let _ = a.update(Msg::Calculated);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            go.store(false, std::sync::atomic::Ordering::SeqCst);
        };
        (a, dir, finish)
    }

    fn waits(a: &App) -> Vec<bool> {
        a.sheet.parts.iter().map(|p| p.waiting).collect()
    }

    #[test]
    fn typing_goes_on_while_an_answer_is_slow() {
        let (mut a, _, finish) = slow_app("slow-typing");
        let first = formula(&mut a, 3.0, "a:3");
        formula(&mut a, 5.0, "a+1=");
        formula(&mut a, 7.0, "7=");
        assert_eq!(waits(&a), [false; 3]);
        formula(&mut a, 9.0, "slow");
        a.edit(vec![Command::Symbolic]);
        // Only this one waits, and typing goes on elsewhere and in it.
        assert_eq!(waits(&a), [false, false, false, true]);
        assert!(a.sheet.parts[3].clock.is_some() && a.title().ends_with("(rechnet)"));
        let start = std::time::Instant::now();
        let last = formula(&mut a, 11.0, "2+3=");
        assert!(start.elapsed().as_secs() < 5);
        assert_eq!(shown(&a, last), "2 + 3 =");
        assert_eq!(waits(&a), [false, false, false, true, false]);
        finish(&mut a);
        assert_eq!(waits(&a), [false; 5]);
        assert_eq!(shown(&a, 3), "slow →[□] slow");
        assert!(a.sheet.parts[3].clock.is_none() && !a.title().contains("rechnet"));
        // The result is no step of its own for undo.
        let _ = a.update(Msg::Calculated);
        a.undo_regions();
        assert_ne!(shown(&a, last), "2 + 3 =");
        while a.sheet.worksheet.regions.len() > 4 {
            a.undo_regions();
        }
        // A definition above that waits: the old value stays, in grey, until there is a new one.
        a.sheet.set_expr(first, Expr::define(Expr::id("a"), sym("slow")));
        assert_eq!(waits(&a)[..3], [true, true, false]);
        assert!(a.sheet.parts[1].error.is_none());
        finish(&mut a);
        assert_eq!(waits(&a), [false; 4]);
        assert!(a.sheet.parts[1].error.is_some(), "`slow` has no value");
    }

    fn sym(name: &str) -> Expr {
        Expr::SymEval { expr: Box::new(Expr::id(name)), command: None, result: None }
    }

    #[test]
    fn saving_does_not_wait_and_the_results_come_after() {
        let (mut a, dir, finish) = slow_app("slow-saving");
        formula(&mut a, 3.0, "slow");
        a.edit(vec![Command::Symbolic]);
        let file = dir.join("a.mcdx");
        let read = || {
            let doc = hypatia_mcdx::Document::from_bytes(std::fs::read(&file).unwrap()).unwrap();
            let hypatia_model::Content::Math(m) = &doc.worksheet.regions[0].content else {
                panic!()
            };
            (m.expr.to_string(), m.result.status.clone().unwrap_or_default())
        };
        let open = ("slow →[□]".to_owned(), "Pending".to_owned());
        let done = ("slow →[□] slow".to_owned(), "Synchronized".to_owned());
        a.save_to(file.clone());
        assert_eq!(read(), open);
        let pdf = file.with_extension("pdf");
        a.pdf_to(Some(pdf.clone()));
        assert!(!pdf.exists());
        finish(&mut a);
        assert_eq!(read(), done);
        assert!(pdf.exists() && !a.changed);
        // Not over what was changed since, here or by somebody else.
        for other in [false, true] {
            formula(&mut a, 3.0, "slow");
            let last = a.sheet.worksheet.regions.len() - 1;
            a.sheet.set_expr(last, sym(if other { "slowly" } else { "slower" }));
            a.save_to(file.clone());
            let saved = std::fs::read(&file).unwrap();
            if other {
                std::fs::write(&file, b"theirs").unwrap();
            } else {
                typ(&mut a, "x");
            }
            finish(&mut a);
            let now = std::fs::read(&file).unwrap();
            assert!(if other { now == b"theirs" } else { now == saved && a.changed });
        }
    }

    #[test]
    fn a_text_makes_room_when_the_result_in_it_comes() {
        let (mut a, _, finish) = slow_app("slow-text");
        formula(&mut a, 6.0, "1");
        a.finish();
        a.crosshair = Some((0.0, 4.0 * GRID));
        a.tool(Tool::TextBlock);
        a.write("ab ");
        a.insert_formula();
        typ(&mut a, "slowtall");
        a.edit(vec![Command::Symbolic]);
        let text = a.sheet.parts.iter().position(|p| p.is_text).unwrap();
        let part = |a: &App| (a.sheet.parts[text].key, a.sheet.parts[text].waiting);
        let top = |a: &App| a.sheet.worksheet.regions[0].frame.top;
        assert!(a.sheet.waiting() && a.sheet.parts[text].clock.is_some());
        // Only the formula is grey: another picture, but no waiting region.
        let (before, was) = (part(&a), top(&a));
        assert!(!before.1);
        finish(&mut a);
        assert_ne!(part(&a).0, before.0);
        assert!(top(&a) > was, "{} {was}", top(&a));
    }

    #[test]
    fn ribbon_buttons_do_what_their_keys_do() {
        let mut a = app();
        assert!(a.ribbon && a.top() == RIBBON);
        let _ = a.update(Msg::Tab(Tab::Document));
        assert_eq!(a.tab, Tab::Document);
        a.crosshair = Some((GRID, 3.0 * GRID));
        a.tool(Tool::Math(Command::Matrix));
        assert!(a.editing.is_some());
        assert!(shown(&a, 0).contains('['), "{}", shown(&a, 0));
        a.tool(Tool::Undo);
        a.named(Named::Escape, NONE);
        a.crosshair = Some((GRID, 6.0 * GRID));
        a.tool(Tool::Text);
        assert!(a.writing.is_some());
        a.ribbon = false;
        assert_eq!(a.top(), 0.0);
    }

    fn formula(a: &mut App, line: f32, s: &str) -> usize {
        a.finish();
        a.crosshair = Some((GRID, line * GRID));
        typ(a, s);
        a.editing.as_ref().unwrap().region
    }

    #[test]
    fn menus_type_into_formulas_and_start_them() {
        use hypatia_edit::Cells;
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        let _ = a.update(Msg::Menu(Some(Menu::Statistics)));
        let _ = a.update(Msg::Tool(Tool::Math(Command::Function("corr", 2))));
        assert_eq!(a.menu, None);
        typ(&mut a, "x");
        assert_eq!(shown(&a, 0), hypatia_model::Expr::to_string(a.sheet.expr(0).unwrap()));
        assert!(shown(&a, 0).starts_with("corr(x"), "{}", shown(&a, 0));
        // Grey over a selection.
        a.edit(vec![Command::SelectAll]);
        assert!(!a.enabled(&Tool::Math(Command::Function("sin", 1))));
        a.named(Named::Escape, NONE);
        a.crosshair = Some((GRID, 9.0 * GRID));
        a.selected.clear();
        assert!(!a.enabled(&Tool::Math(Command::Cells(Cells::RowAbove))));
        a.tool(Tool::Math(Command::MatrixOf(2, 3)));
        assert!(a.enabled(&Tool::Math(Command::Cells(Cells::RowAbove))));
        a.tool(Tool::Math(Command::Cells(Cells::RowAbove)));
        let m = a.sheet.expr(1).unwrap();
        assert!(matches!(m, hypatia_model::Expr::Matrix { rows: 3, cols: 3, .. }), "{m}");
    }

    #[test]
    fn blank_line_buttons_leave_the_crosshair() {
        let mut a = app();
        formula(&mut a, 9.0, "x");
        a.finish();
        let top = |a: &App| (a.sheet.worksheet.regions[0].frame.top as f32 / GRID).round();
        let here = Some((GRID, 5.0 * GRID));
        a.crosshair = here;
        a.tool(Tool::BlankLine(true));
        assert_eq!((top(&a), a.crosshair), (10.0, here));
        a.tool(Tool::BlankLine(false));
        assert_eq!((top(&a), a.crosshair), (9.0, here));
    }

    #[test]
    fn delete_region_takes_what_the_cursor_is_in() {
        let mut a = app();
        let line = |a: &App| a.crosshair.map(|(_, y)| (y / GRID).round());
        let r = formula(&mut a, 3.0, "x+1");
        a.tool(Tool::DeleteRegion);
        assert!(a.sheet.worksheet.regions.is_empty() && a.editing.is_none());
        assert_eq!(line(&a), Some(3.0));
        a.tool(Tool::Undo);
        assert_eq!(shown(&a, r), "x + 1");
        // An empty one, too.
        a.finish();
        a.selected.clear();
        formula(&mut a, 9.0, "x");
        a.edit(vec![Command::Backspace]);
        a.tool(Tool::DeleteRegion);
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        assert_eq!(line(&a), Some(9.0));
        a.tool(Tool::Text);
        a.write("ab");
        a.tool(Tool::DeleteRegion);
        assert!(a.writing.is_none() && a.sheet.worksheet.regions.len() == 1);
        a.tool(Tool::Undo);
        assert_eq!(a.sheet.text(1).unwrap().paragraphs, ["ab"]);
        a.finish();
        a.selected.clear();
        a.crosshair = Some((GRID, 15.0 * GRID));
        a.tool(Tool::Plot);
        typ(&mut a, "x");
        a.tool(Tool::DeleteRegion);
        assert!(a.editing.is_none() && a.sheet.worksheet.regions.len() == 2);
        // Those selected.
        a.crosshair = None;
        a.selected = vec![0, 1];
        a.tool(Tool::DeleteRegion);
        assert!(a.sheet.worksheet.regions.is_empty());
    }

    #[test]
    fn letters_from_the_menus_go_into_texts() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        a.tool(Tool::Text);
        a.write("a");
        // A letter begins a formula there, as in Mathcad.
        a.tool(Tool::Name("Ω"));
        assert_eq!(a.sheet.text(0).unwrap().paragraphs, ["a\u{FFFC}"]);
        assert_eq!(inner(&a, 0), ["Ω"]);
        assert!(a.enabled(&Tool::Math(Command::Matrix)));
        a.leave_formula(true);
        a.write("b");
        assert_eq!(a.sheet.text(0).unwrap().paragraphs, ["a\u{FFFC}b"]);
        while a.undo_text() && a.sheet.text(0).is_some_and(|t| t.paragraphs != ["a"]) {}
        assert!(inner(&a, 0).is_empty());
    }

    /// The formulas of a text.
    fn inner(a: &App, region: usize) -> Vec<String> {
        let maths = a.sheet.worksheet.regions[region].formulas().iter();
        maths
            .map(|r| match &r.content {
                hypatia_model::Content::Math(m) => m.expr.to_string(),
                _ => panic!(),
            })
            .collect()
    }

    fn text_app(s: &str) -> App {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        a.tool(Tool::Text);
        a.write(s);
        a
    }

    #[test]
    fn formulas_in_a_text_are_entered_changed_and_left() {
        let mut a = text_app("ab");
        a.insert_formula();
        typ(&mut a, "x+1");
        assert_eq!(inner(&a, 0), ["x + 1"]);
        a.named(Named::Enter, NONE);
        assert!(a.editing.is_none() && a.writing.is_some());
        a.write("c");
        assert_eq!(a.sheet.text(0).unwrap().paragraphs, ["ab\u{FFFC}c"]);
        // Into it from behind, and out in front of it.
        a.text_key(Named::ArrowLeft, NONE);
        a.text_key(Named::ArrowLeft, NONE);
        assert!(a.editing.is_some());
        typ(&mut a, "2");
        assert_eq!(inner(&a, 0), ["x + 12"]);
        a.edit(vec![Command::Home]);
        a.named(Named::ArrowLeft, NONE);
        assert_eq!(a.writing.as_ref().unwrap().editor.cursor(), 2);
        // The change was one step.
        a.undo_text();
        assert_eq!(inner(&a, 0), ["x + 1"]);
        // Backspace behind it takes it whole.
        a.writing.as_mut().unwrap().editor.go(3, false);
        a.text_key(Named::Backspace, NONE);
        assert_eq!(a.sheet.text(0).unwrap().paragraphs, ["abc"]);
        a.finish();
        a.undo_regions();
    }

    #[test]
    fn an_empty_formula_in_a_text_goes_with_backspace_and_with_undo() {
        let mut a = text_app("ab");
        a.insert_formula();
        a.named(Named::Backspace, NONE);
        assert_eq!(a.sheet.text(0).unwrap().paragraphs, ["ab"]);
        a.insert_formula();
        typ(&mut a, "x");
        while a.edit(vec![Command::Undo]) {}
        assert!(a.undo_in_text());
        assert_eq!(a.sheet.text(0).unwrap().paragraphs, ["ab"]);
        assert!(a.writing.is_some());
    }

    #[test]
    fn formulas_in_a_text_are_calculated_where_the_text_is() {
        let mut a = text_app("a ");
        a.insert_formula();
        typ(&mut a, "a:5");
        a.finish();
        let r = formula(&mut a, 6.0, "a=");
        a.finish();
        let saved = Sheet::from_bytes(a.sheet.to_bytes().unwrap()).unwrap();
        let hypatia_model::Content::Math(m) = &saved.worksheet.regions[r].content else { panic!() };
        assert_eq!(m.result.value, Some(Expr::real("5")), "{:?}", m.result);
    }

    #[test]
    fn search_and_result_formats_reach_formulas_in_texts() {
        use hypatia_model::NumberStyle::Scientific;
        let mut a = text_app("ab ");
        a.insert_formula();
        typ(&mut a, "ab+1234=");
        a.leave_formula(true);
        a.write(" ab");
        a.finish();
        a.crosshair = Some((0.0, GRID));
        let _ = a.update(Msg::Find("ab".into()));
        // The text before the formula, the name in it, the text behind it.
        let mut seen = vec![];
        for _ in 0..3 {
            a.find(false);
            seen.push(a.editing.as_ref().map(|e| e.editor.selection().map(|e| e.to_string())));
        }
        assert_eq!(seen, [None, Some(Some("ab".to_owned())), None]);
        a.find(true);
        assert!(a.editing.is_some());
        // Its result has a format of its own, and that is one step to undo.
        a.tool(Tool::Style(Scientific));
        let style = |a: &App| match &a.sheet.worksheet.regions[0].formulas()[0].content {
            hypatia_model::Content::Math(m) => m.format.as_ref().map(|f| f.style),
            _ => panic!(),
        };
        assert_eq!(style(&a), Some(Scientific));
        a.finish();
        assert_eq!(style(&a), Some(Scientific));
        let saved = Sheet::from_bytes(a.sheet.to_bytes().unwrap()).unwrap();
        let hypatia_model::Content::Math(m) = &saved.worksheet.regions[0].formulas()[0].content
        else {
            panic!()
        };
        assert_eq!(m.format.as_ref().map(|f| f.style), Some(Scientific));
        a.undo_regions();
        assert_ne!(style(&a), Some(Scientific));
        assert_eq!(inner(&a, 0).len(), 1);
    }

    /// Sheets with texts saved by Mathcad (HYPATIA_FILES="a.mcdx b.mcdx"): every text can be
    /// changed, and is changed at its start, its end and in each formula. Writes a-changed.mcdx
    /// beside each, to open in Mathcad.
    #[test]
    #[ignore = "writes files for the lab"]
    fn change_texts_of_files() {
        for f in std::env::var("HYPATIA_FILES").expect("HYPATIA_FILES").split_whitespace() {
            let mut a = app();
            a.sheet = Sheet::open(std::path::Path::new(f)).unwrap();
            let same = Sheet::from_bytes(a.sheet.to_bytes().unwrap()).unwrap();
            for r in 0..a.sheet.worksheet.regions.len() {
                let Some(t) = a.sheet.text(r).cloned() else { continue };
                assert!(!t.fixed, "{f}");
                let again = same.text(r).unwrap();
                assert_eq!((&again.paragraphs, &again.formats), (&t.paragraphs, &t.formats), "{f}");
                assert_eq!(again.formulas.len(), t.formulas.len(), "{f}");
                a.write_in(r);
                a.writing.as_mut().unwrap().editor.go(0, false);
                a.write("Neu ");
                for i in &t.formulas {
                    let at = a.writing.as_ref().unwrap().editor.place_of(i.id).unwrap();
                    assert!(a.enter_formula(at, false));
                    typ(&mut a, "7");
                    a.leave_formula(true);
                }
                let w = a.writing.as_mut().unwrap();
                w.editor.go(w.editor.end(), false);
                a.write(" Schluss");
                a.finish();
                let new = a.sheet.text(r).unwrap();
                assert_eq!(new.paragraphs.len(), t.paragraphs.len(), "{f}");
                assert!(new.paragraphs[0].starts_with("Neu "), "{f}");
            }
            let to = f.trim_end_matches(".mcdx");
            std::fs::write(format!("{to}-changed.mcdx"), a.sheet.to_bytes().unwrap()).unwrap();
        }
    }

    fn result(a: &App, region: usize) -> (hypatia_model::NumberStyle, Option<u32>, bool) {
        match &a.sheet.worksheet.regions[region].content {
            hypatia_model::Content::Math(m) => {
                m.format.as_ref().map(|f| (f.style, f.precision, f.trailing_zeros)).unwrap()
            }
            _ => panic!(),
        }
    }

    #[test]
    fn result_formats_are_changed_and_undone() {
        use hypatia_model::NumberStyle::{General, Scientific};
        let mut a = app();
        let r = formula(&mut a, 3.0, "12345,678=".replace(',', ".").as_str());
        assert_eq!(a.format_now(), Some((General, 3, false)));
        a.tool(Tool::Style(Scientific));
        a.tool(Tool::Precision(1));
        assert_eq!(result(&a, r), (Scientific, Some(1), false));
        a.tool(Tool::Undo);
        assert_eq!(a.format_now(), Some((Scientific, 3, false)));
        assert!(a.editing.is_some());
        a.tool(Tool::Undo);
        assert_eq!(a.format_now(), Some((General, 3, false)));
        a.tool(Tool::TrailingZeros);
        assert_eq!(result(&a, r), (General, Some(3), true));
        assert!(a.enabled(&Tool::ClearFormat));
        a.tool(Tool::ClearFormat);
        assert!(!a.enabled(&Tool::ClearFormat));
        // Without a result there is nothing to format.
        formula(&mut a, 9.0, "x:3");
        assert_eq!(a.format_now(), None);
        // With the crosshair it is the format of the sheet.
        a.finish();
        a.crosshair = Some((GRID, 20.0 * GRID));
        a.tool(Tool::Precision(6));
        assert_eq!(a.sheet.worksheet.settings.result_precision, 6);
        a.tool(Tool::Undo);
        assert_eq!(a.sheet.worksheet.settings.result_precision, 3);
        // Several selected formulas in one step.
        let r2 = formula(&mut a, 25.0, "1/3=");
        a.finish();
        a.crosshair = None;
        a.selected = vec![r, r2];
        a.tool(Tool::Precision(5));
        assert_eq!((result(&a, r).1, result(&a, r2).1), (Some(5), Some(5)));
        a.tool(Tool::Undo);
        assert_eq!(a.format_now().unwrap().1, 3);
    }

    #[test]
    fn typing_after_a_format_is_undone_before_it() {
        let mut a = app();
        let r = formula(&mut a, 3.0, "1/3=");
        a.tool(Tool::Precision(5));
        a.edit(vec![Command::Home, Command::Char('4')]);
        let typed = shown(&a, r);
        a.tool(Tool::Undo);
        assert_ne!(shown(&a, r), typed);
        assert_eq!(a.format_now().unwrap().1, 5);
        a.tool(Tool::Undo);
        assert_eq!(a.format_now().unwrap().1, 3);
    }

    fn hit(a: &App) -> String {
        if let Some(w) = &a.writing {
            let t = a.sheet.text(w.region).unwrap().paragraphs.join("\n");
            return t.chars().skip(w.editor.range().start).take(w.editor.range().len()).collect();
        }
        let e = a.editing.as_ref().unwrap();
        format!("{}:{}", e.region, e.editor.selection().unwrap())
    }

    #[test]
    fn search_goes_through_formulas_and_texts_and_round() {
        let mut a = app();
        formula(&mut a, 3.0, "ab:12");
        formula(&mut a, 9.0, "sin(ab)+3=");
        a.finish();
        a.crosshair = Some((GRID, 15.0 * GRID));
        a.tool(Tool::Text);
        a.write("Xab und AB");
        a.finish();
        a.crosshair = Some((0.0, GRID));
        let _ = a.update(Msg::Find("ab".into()));
        let mut seen = vec![];
        for _ in 0..4 {
            a.find(false);
            seen.push(hit(&a));
        }
        assert_eq!(seen, ["0:ab", "1:ab", "ab", "AB"]);
        a.find(false);
        assert_eq!((a.status.as_str(), hit(&a).as_str()), ("Ende des Arbeitsblattes", "AB"));
        a.find(false);
        assert_eq!(hit(&a), "0:ab");
        a.find(true);
        assert_eq!(a.status, "Anfang des Arbeitsblattes");
        a.find(true);
        assert_eq!(hit(&a), "AB");
        a.find(true);
        assert_eq!(hit(&a), "ab");
        // Options.
        a.choose(bar::Choice::Whole);
        a.choose(bar::Choice::Case);
        a.choose(bar::Choice::InMath);
        a.find(true);
        assert_eq!(a.status, "Anfang des Arbeitsblattes");
        a.choose(bar::Choice::InMath);
        a.find(true);
        assert_eq!(hit(&a), "1:ab");
        // A function's name is found, too.
        let _ = a.update(Msg::Find("si".into()));
        a.choose(bar::Choice::Whole);
        a.find(true);
        assert_eq!(hit(&a), "1:sin");
    }

    #[test]
    fn replacing_changes_names_numbers_texts_and_plots() {
        let mut a = app();
        let r = formula(&mut a, 3.0, "ab+12+sin(ab)=");
        a.finish();
        a.crosshair = Some((GRID, 9.0 * GRID));
        a.tool(Tool::Text);
        a.write("ab, ab");
        a.finish();
        a.crosshair = Some((GRID, 15.0 * GRID));
        a.tool(Tool::Plot);
        let plot = a.editing.as_ref().unwrap().region;
        typ(&mut a, "ab");
        a.finish();
        a.crosshair = Some((0.0, GRID));
        let _ = a.update(Msg::Find("ab".into()));
        let _ = a.update(Msg::Replacement("cd".into()));
        a.replace();
        assert_eq!(a.status, "Keine Ersetzung");
        a.find(false);
        for _ in 0..5 {
            a.replace();
        }
        assert_eq!(a.status, "Ende des Arbeitsblattes");
        assert!(!shown(&a, r).contains("ab"), "{}", shown(&a, r));
        assert_eq!(a.sheet.text(1).unwrap().paragraphs, ["cd, cd"]);
        assert_eq!(a.sheet.plot_expr(plot, PlotSlot::Y(0)).unwrap().to_string(), "cd");
        // A number, and the name of a function.
        a.finish();
        a.crosshair = Some((0.0, GRID));
        let _ = a.update(Msg::Find("12".into()));
        let _ = a.update(Msg::Replacement("7".into()));
        a.find(false);
        a.replace();
        a.finish();
        a.crosshair = Some((0.0, GRID));
        let _ = a.update(Msg::Find("sin".into()));
        let _ = a.update(Msg::Replacement("cos".into()));
        a.find(false);
        a.replace();
        let s = shown(&a, r);
        assert!(s.contains('7') && s.contains("cos(cd)"), "{s}");
        // Undo takes back one replacement after the other.
        a.undo_regions();
        assert!(shown(&a, r).contains("sin(cd)"), "{}", shown(&a, r));
    }

    #[test]
    fn the_page_is_that_of_the_crosshair() {
        let mut a = app();
        a.crosshair = Some((GRID, GRID));
        assert_eq!(a.page_now(), (1, 1));
        a.crosshair = Some((GRID, a.sheet.paper().height * 1.5));
        assert_eq!(a.page_now(), (2, 2));
    }

    #[test]
    fn typed_powers_have_the_value_of_powers() {
        for (keys, value) in [("5²=", 25), ("5²+1=", 26), ("2³=", 8), ("²5=", 25), ("-5²=", -25)]
        {
            let mut a = app();
            a.crosshair = Some((GRID, 3.0 * GRID));
            typ(&mut a, keys);
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(a.sheet.to_bytes().unwrap()));
            let mut result = String::new();
            let mut file = z.as_mut().unwrap().by_name("mathcad/result.xml").unwrap();
            std::io::Read::read_to_string(&mut file, &mut result).unwrap();
            assert!(result.contains(&format!("real>{value}<")), "{keys}: {result}");
        }
    }

    #[test]
    fn undo_of_a_new_formula_returns_to_the_crosshair() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "12");
        a.named(Named::Escape, NONE);
        a.undo_regions();
        assert!(a.sheet.worksheet.regions.is_empty());
        assert_eq!(a.crosshair, Some((GRID, 3.0 * GRID)));
        assert!(a.editing.is_none());
    }

    /// A key as the window gets it.
    fn press_key(a: &mut App, n: Named, mods: keyboard::Modifiers) {
        assert!(a.named(n, mods), "{n:?}");
    }

    #[test]
    fn redo_brings_back_regions_and_what_was_typed() {
        let mut a = app();
        a.crosshair = Some((GRID, GRID));
        typ(&mut a, "a+1");
        a.finish();
        a.crosshair = Some((GRID, 4.0 * GRID));
        typ(&mut a, "b+2");
        for _ in 0..3 {
            a.tool(Tool::Undo);
        }
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        // As in Mathcad the region comes with its first letter.
        a.tool(Tool::Redo);
        assert_eq!(shown(&a, 1), "b");
        a.tool(Tool::Redo);
        a.tool(Tool::Redo);
        assert_eq!(shown(&a, 1), "b + 2");
        assert!(!a.enabled(&Tool::Redo));
        a.finish();
        // From outside a formula goes as a whole, and comes back with the cursor in it.
        a.undo_regions();
        a.undo_regions();
        assert_eq!(a.sheet.worksheet.regions.len(), 0);
        a.redo();
        assert_eq!(shown(&a, 0), "a + 1");
        assert!(a.editing.is_some());
        a.redo();
        assert_eq!(shown(&a, 1), "b + 2");
        a.finish();
        a.selected = vec![0, 1];
        a.delete_selected();
        a.undo_regions();
        assert_eq!((a.sheet.worksheet.regions.len(), a.selected.clone()), (2, vec![0, 1]));
        a.redo();
        assert_eq!(a.sheet.worksheet.regions.len(), 0);
        a.undo_regions();
        a.move_selected(0.0, 1.0);
        let moved = a.sheet.regions();
        a.undo_regions();
        assert_ne!(a.sheet.worksheet.regions, moved);
        a.redo();
        assert_eq!((a.sheet.worksheet.regions.clone(), a.selected.clone()), (moved, vec![0, 1]));
        // Anything new forgets what was taken back.
        a.undo_regions();
        a.crosshair = Some((GRID, 9.0 * GRID));
        a.selected.clear();
        typ(&mut a, "c");
        a.finish();
        a.redo();
        assert_eq!(a.status, "Nichts zu wiederholen.");
    }

    #[test]
    fn redo_goes_through_texts_and_settings() {
        let mut a = text_app("ab");
        a.write(" cd");
        while !a.sheet.worksheet.regions.is_empty() {
            a.undo_text();
        }
        a.redo();
        a.redo();
        a.redo();
        assert_eq!(lines(&a, 0), "ab cd");
        a.finish();
        a.crosshair = Some((GRID, 9.0 * GRID));
        a.tool(Tool::Precision(7));
        a.undo_regions();
        assert_ne!(a.sheet.worksheet.settings.result_precision, 7);
        a.redo();
        assert_eq!(a.sheet.worksheet.settings.result_precision, 7);
        a.undo_regions();
        assert_ne!(a.sheet.worksheet.settings.result_precision, 7);
    }

    #[test]
    fn strg_enter_takes_the_region_and_goes_back_into_it() {
        const CTRL: keyboard::Modifiers = keyboard::Modifiers::CTRL;
        let mut a = app();
        a.crosshair = Some((GRID, GRID));
        typ(&mut a, "ab+c");
        press_key(&mut a, Named::Home, NONE);
        press_key(&mut a, Named::ArrowRight, NONE);
        let cursor = a.editing.as_ref().unwrap().editor.cursor().clone();
        press_key(&mut a, Named::Enter, CTRL);
        assert!(a.editing.is_none());
        assert_eq!(a.selected, [0]);
        press_key(&mut a, Named::Enter, CTRL);
        assert_eq!(*a.editing.as_ref().unwrap().editor.cursor(), cursor);
        // To the end of the sum, not letter by letter.
        press_key(&mut a, Named::ArrowRight, CTRL);
        typ(&mut a, "d");
        assert_eq!(shown(&a, 0), "abd + c");
        a.finish();
        a.crosshair = Some((GRID, 5.0 * GRID));
        press_key(&mut a, Named::Enter, CTRL);
        assert_eq!(a.crosshair, Some((GRID, 5.0 * GRID)), "no blank line");
        a.new_formula();
        assert!(a.editing.as_ref().unwrap().editor.is_empty());
        press_key(&mut a, Named::Enter, CTRL);
        assert_eq!(a.sheet.worksheet.regions.len(), 1, "an empty one goes");
    }

    #[test]
    fn undo_from_outside_puts_the_cursor_back_where_the_change_was() {
        let mut a = app();
        a.crosshair = Some((4.0 * GRID, 3.0 * GRID));
        typ(&mut a, "12");
        a.named(Named::Escape, NONE);
        // Run into it from the left: the cursor is at the start.
        a.crosshair = Some((GRID, 3.0 * GRID));
        for _ in 0..5 {
            if a.editing.is_none() {
                a.nudge(1.0, 0.0);
            }
        }
        assert_eq!(a.editing.as_ref().map(|e| e.editor.cursor().at), Some(At::Base(0)));
        typ(&mut a, "5");
        a.named(Named::Escape, NONE);
        assert_eq!(shown(&a, 0), "512");
        a.undo_regions();
        assert_eq!(shown(&a, 0), "12");
        let e = a.editing.as_ref().expect("back in the formula");
        assert_eq!(*e.editor.cursor(), Cursor { path: vec![], at: At::Base(0) });
    }

    #[test]
    fn a_deleted_empty_formula_comes_back_with_the_cursor_inside() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "1");
        a.named(Named::Backspace, NONE);
        a.named(Named::Delete, NONE);
        assert!(a.sheet.worksheet.regions.is_empty());
        assert!(a.crosshair.is_some());
        a.undo_regions();
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        let e = a.editing.as_ref().expect("back in the formula");
        assert_eq!(e.editor.cursor().at, At::Hole);
        assert!(a.crosshair.is_none());
    }

    #[test]
    fn a_plot_is_inserted_typed_into_and_undone() {
        let mut a = app();
        a.crosshair = Some((2.0 * GRID, 4.0 * GRID));
        typ(&mut a, "@");
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        assert!(a.sheet.is_plot(0) && a.crosshair.is_none());
        // The cursor starts in the vertical axis' field; an empty plot is no error.
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::Y(0))));
        assert!(a.sheet.part_of(0).unwrap().error.is_none());
        typ(&mut a, "x^2");
        let y = |a: &App| a.sheet.plot_expr(0, PlotSlot::Y(0)).unwrap().to_string();
        let x = |a: &App| a.sheet.plot_expr(0, PlotSlot::X(0)).unwrap().to_string();
        assert_eq!(y(&a), "x^2");
        // Tab goes to the unit, then to the field of the horizontal axis, and round again.
        a.named(Named::Tab, NONE);
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::YUnit(0))));
        a.named(Named::Tab, NONE);
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::X(0))));
        typ(&mut a, "x");
        assert_eq!(x(&a), "x");
        let data = |a: &App| a.sheet.plot(0).unwrap().traces[0].data.as_ref().map(|d| d.x.len());
        assert_eq!(data(&a), Some(499));
        a.named(Named::Tab, NONE);
        a.named(Named::Tab, NONE);
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::Y(0))));
        // Backspace in an empty field leaves the plot alone.
        a.named(Named::Tab, mods_shift());
        a.named(Named::Tab, mods_shift());
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::X(0))));
        a.edit(vec![Command::Backspace]);
        a.edit(vec![Command::Backspace]);
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        assert_eq!(x(&a), "□");
        a.edit(vec![Command::Undo]);
        assert_eq!(x(&a), "x");
        // Saved with the typed fields and the calculated points.
        let again = hypatia_mcdx::Document::from_bytes(a.sheet.to_bytes().unwrap()).unwrap();
        let hypatia_model::Content::Plot(p) = &again.worksheet.regions[0].content else {
            panic!("not a plot")
        };
        assert_eq!(
            (p.x.names[0].expr.to_string(), p.y.names[0].expr.to_string()),
            ("x".into(), "x^2".into())
        );
        // Enter leaves the plot, the crosshair waits below it.
        a.named(Named::Enter, NONE);
        assert!(a.editing.is_none() && a.crosshair.is_some());
        // Undo comes back into the field, then the plot is gone.
        a.undo_regions();
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::X(0))));
        a.undo_regions();
        a.undo_regions();
        assert!(a.sheet.worksheet.regions.is_empty(), "{}", a.sheet.worksheet.regions.len());
        assert_eq!(a.crosshair, Some((2.0 * GRID, 4.0 * GRID)));
    }

    #[test]
    fn clicking_in_a_plot_enters_its_fields_and_the_outline_moves_it() {
        let mut a = app();
        a.crosshair = Some((2.0 * GRID, 4.0 * GRID));
        typ(&mut a, "@");
        a.named(Named::Escape, NONE);
        let p = a.sheet.part_of(0).unwrap();
        let (px, py, pw) = (p.x, p.y, p.width);
        let at = |a: &App, (x, y): (f32, f32)| {
            Point::new(a.page_left() + x * a.zoom, (y - a.scroll.1) * a.zoom)
        };
        let field_x = a.sheet.part_of(0).and_then(|p| p.plot_slot_at(px + 100.0, py + 100.0));
        assert_eq!(field_x, None);
        let (x_field, y_field) = (
            at(&a, (px + 19.2 + 115.2 - 4.0, py + 19.2 + 230.4 + 20.0)),
            at(&a, (px + 19.2 + 230.4 + 30.0, py + 19.2 + 115.2 + 10.0)),
        );
        a.press(x_field);
        a.release(x_field);
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::X(0))));
        a.press(y_field);
        a.release(y_field);
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::Y(0))));
        typ(&mut a, "3");
        assert_eq!(a.sheet.plot_expr(0, PlotSlot::Y(0)).unwrap().to_string(), "3");
        // On empty paper the formula is left and the crosshair is set.
        let paper = at(&a, (px + pw + 40.0, py + 10.0));
        a.press(paper);
        a.release(paper);
        assert!(a.editing.is_none() && a.crosshair.is_some());
        // A click or a drag in the graph goes to the field used last and moves nothing.
        let inside = at(&a, (px + 60.0, py + 60.0));
        a.press(inside);
        a.release(inside);
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::Y(0))));
        // (and to the very place in it)
        a.named(Named::Home, NONE);
        a.named(Named::Escape, NONE);
        a.press(inside);
        a.release(inside);
        assert_eq!(a.editing.as_ref().map(|e| e.editor.cursor().at), Some(At::Base(0)));
        a.named(Named::Escape, NONE);
        drag(&mut a, inside, Point::new(inside.x + 40.0, inside.y + 40.0));
        assert!(a.editing.is_some() && a.sheet.worksheet.regions[0].frame.left < 40.0);
        // Strg+click selects it; arrow keys move it.
        a.mods = keyboard::Modifiers::CTRL;
        a.press(inside);
        a.release(inside);
        a.mods = NONE;
        assert!(a.editing.is_none());
        assert_eq!(a.selected, vec![0]);
        a.named(Named::ArrowDown, NONE);
        let top = a.sheet.worksheet.regions[0].frame.top;
        assert!((top - 5.0 * f64::from(GRID)).abs() < 1e-3, "{top}");
        // Dragging it by its outline moves it too.
        let edge = at(&a, (px + 60.0, py + 1.0 + GRID));
        let to = Point::new(edge.x + 2.0 * GRID * a.zoom, edge.y);
        drag(&mut a, edge, to);
        assert!((a.sheet.worksheet.regions[0].frame.left - 4.0 * f64::from(GRID)).abs() < 1e-3);
    }

    #[test]
    fn a_limit_is_typed_by_clicking_the_end_number_of_an_axis() {
        let mut a = app();
        a.crosshair = Some((2.0 * GRID, 4.0 * GRID));
        typ(&mut a, "@");
        typ(&mut a, "x");
        a.named(Named::Tab, NONE);
        a.named(Named::Tab, NONE);
        typ(&mut a, "x");
        a.named(Named::Escape, NONE);
        let p = a.sheet.part_of(0).unwrap();
        let (px, py) = (p.x, p.y);
        let at = |a: &App, (x, y): (f32, f32)| {
            Point::new(a.page_left() + x * a.zoom, (y - a.scroll.1) * a.zoom)
        };
        // The last number under the horizontal axis is the upper limit, shown as 10.
        let click = at(&a, (px + 230.4 - 1.0, py + 134.4 + 9.0));
        a.press(click);
        a.release(click);
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::XEnd)));
        assert_eq!(a.sheet.plot_expr(0, PlotSlot::XEnd).unwrap().to_string(), "10");
        a.named(Named::Backspace, NONE);
        a.named(Named::Backspace, NONE);
        typ(&mut a, "5");
        let plot = a.sheet.plot(0).unwrap();
        assert_eq!(plot.x.end.as_ref().map(ToString::to_string), Some("5".into()));
        let d = plot.traces[0].data.as_ref().unwrap();
        assert_eq!((d.x[0], d.x[d.x.len() - 1]), (-10.0, 5.0));
        let sc = plot.x.scale.unwrap();
        assert_eq!((sc.lo, sc.hi, sc.step), (-10.5, 6.0, 1.5));
        // Enter leaves the plot; emptying a limit makes it automatic again.
        a.named(Named::Enter, NONE);
        assert!(a.editing.is_none());
        a.undo_regions();
        assert_eq!(a.editing.as_ref().map(|e| e.slot), Some(Some(PlotSlot::XEnd)));
    }

    /// Writes a sheet with a plot typed in the window, to open in Mathcad (HYPATIA_PLOT_OUT=file).
    #[test]
    #[ignore = "writes a file for the lab"]
    fn a_typed_plot_for_mathcad() {
        let mut a = with_plot();
        typ(&mut a, "x^2");
        tabs(&mut a, 1);
        typ(&mut a, "2");
        a.tool(Tool::Color(0xED1D2F));
        a.tool(Tool::Line(LineStyle::DashDot));
        a.tool(Tool::Weight(2.0));
        a.tool(Tool::AddTrace);
        typ(&mut a, "5x");
        a.tool(Tool::Symbol(Symbol::Star));
        a.tool(Tool::Line(LineStyle::None));
        a.tool(Tool::AddTrace);
        typ(&mut a, "20");
        tabs(&mut a, 2);
        typ(&mut a, "x");
        a.edit_field(0, PlotSlot::XSecond, None);
        (0..3).for_each(|_| assert!(a.named(Named::Backspace, NONE)));
        typ(&mut a, "-5");
        a.named(Named::Escape, NONE);
        a.crosshair = Some((2.0 * GRID, 20.0 * GRID));
        a.tool(Tool::Plot);
        let out = std::env::var("HYPATIA_PLOT_OUT").expect("HYPATIA_PLOT_OUT");
        std::fs::write(out, a.sheet.to_bytes().unwrap()).unwrap();
    }

    fn mods_shift() -> keyboard::Modifiers {
        keyboard::Modifiers::SHIFT
    }

    /// A plot with the cursor in its first field.
    fn with_plot() -> App {
        let mut a = app();
        a.crosshair = Some((2.0 * GRID, 4.0 * GRID));
        a.tool(Tool::Plot);
        a
    }

    fn tabs(a: &mut App, n: usize) {
        (0..n).for_each(|_| assert!(a.named(Named::Tab, NONE)));
    }

    fn slot(a: &App) -> Option<PlotSlot> {
        a.editing.as_ref().and_then(|e| e.slot)
    }

    #[test]
    fn strg_2_inserts_a_plot() {
        let mut a = app();
        a.crosshair = Some((2.0 * GRID, 4.0 * GRID));
        let s = hypatia_keymap::Shortcut { base: '2', shift: false };
        a.edit(commands(&Press::Shortcut(s)));
        assert_eq!(slot(&a), Some(PlotSlot::Y(0)));
        // Not in a formula.
        assert!(!a.edit(vec![Command::Plot]));
        assert_eq!(names(&a).0, "□");
    }

    /// `legendWidth` as Mathcad stores it, for an expression with a unit.
    #[test]
    fn expressions_beside_an_axis_are_as_wide_as_in_mathcad() {
        let recorded: [(&str, &str, f32); 31] = [
            ("1", "", 71.0),
            ("12", "", 78.98),
            ("1234", "", 94.94),
            ("2.5", "", 83.38),
            ("x", "", 71.47),
            ("a", "", 71.15),
            ("t", "", 68.86),
            ("y", "", 71.28),
            ("i", "", 68.08),
            ("U", "", 74.18),
            ("x+1", "", 94.2),
            ("x+1+2", "", 116.93),
            ("x-1", "", 94.2),
            ("-x", "", 82.22),
            ("2*x", "", 88.33),
            ("x*x*x", "", 106.13),
            ("2x", "", 84.78),
            ("x^2", "", 80.02),
            ("sin(x)", "", 105.01),
            ("tan(x)", "", 108.53),
            ("ln(x)", "", 98.71),
            ("exp(x)", "", 109.78),
            ("cos(2*x)", "", 124.15),
            ("f(x)", "", 90.55),
            ("x/2", "", 76.27),
            ("x+1 /2", "", 99.0),
            ("\\x", "", 85.84),
            ("(x+1)", "", 106.46),
            ("(x+1)*x", "", 123.79),
            ("x", "2", 71.47),
            ("x", "123456", 104.59),
        ];
        for (y, unit, width) in recorded {
            let mut a = with_plot();
            typ(&mut a, y);
            tabs(&mut a, 1);
            typ(&mut a, unit);
            let ((_, _, w, _), _) = a.sheet.part_of(0).unwrap().names_frame(false, 0).unwrap();
            assert!((w - width).abs() < 1.4, "{y} ({unit}): {w} instead of {width}");
        }
    }

    /// The expressions of both axes with their units, and how many curves there are.
    fn names(a: &App) -> (String, String, usize) {
        let p = a.sheet.plot(0).unwrap();
        let list = |x_axis: bool| {
            let names = p.axis(x_axis).names.iter().map(|n| format!("{}|{}", n.expr, n.unit));
            names.collect::<Vec<_>>().join(" ").replace("|□", "")
        };
        (list(false), list(true), p.traces.len())
    }

    fn sizes(a: &App) -> (f64, f64, f64, f64) {
        let (p, f) = (a.sheet.plot(0).unwrap(), &a.sheet.worksheet.regions[0].frame);
        (f.width.unwrap(), f.height.unwrap(), p.graph_width, p.graph_height)
    }

    /// recordings, set 16.
    #[test]
    fn curves_are_added_and_removed_where_the_cursor_is() {
        let mut a = with_plot();
        let of = |y: &str, x: &str, n| (y.to_owned(), x.to_owned(), n);
        typ(&mut a, "1");
        a.tool(Tool::AddTrace);
        assert_eq!((names(&a), slot(&a)), (of("1 □", "□", 2), Some(PlotSlot::Y(1))));
        typ(&mut a, "2");
        // Umschalt+Eingabe is the same; with the cursor at the very start it goes before.
        a.named(Named::Enter, mods_shift());
        typ(&mut a, "3");
        a.named(Named::Home, NONE);
        a.named(Named::Enter, mods_shift());
        typ(&mut a, "4");
        assert_eq!(names(&a), of("1 2 4 3", "□", 4));
        // From a limit the expression used last counts; Umschalt+Eingabe does nothing there.
        a.edit_field(0, PlotSlot::XStart, None);
        a.named(Named::Enter, mods_shift());
        assert_eq!(names(&a).2, 4);
        a.tool(Tool::RemoveTrace);
        assert_eq!((names(&a), slot(&a)), (of("1 2 3", "□", 3), Some(PlotSlot::Y(2))));
        // One step each to undo.
        a.undo_regions();
        assert_eq!((names(&a), slot(&a)), (of("1 2 4 3", "□", 4), Some(PlotSlot::XStart)));
        a.undo_regions();
        a.undo_regions();
        assert_eq!((names(&a), slot(&a)), (of("1 2 3", "□", 3), Some(PlotSlot::Y(2))));
        // The only expression of an axis is just emptied.
        a.edit_field(0, PlotSlot::X(0), None);
        typ(&mut a, "x");
        a.tool(Tool::RemoveTrace);
        assert_eq!((names(&a), slot(&a)), (of("1 2 3", "□", 3), Some(PlotSlot::X(0))));
        // Outside of a plot nothing happens.
        a.named(Named::Escape, NONE);
        a.tool(Tool::AddTrace);
        assert_eq!(names(&a).2, 3);
    }

    /// recordings, set 18.
    #[test]
    fn tab_goes_from_region_to_region() {
        let mut a = app();
        let put = |a: &mut App, row: f32, s: &str| {
            a.crosshair = Some((2.0 * GRID, row * GRID));
            typ(a, s);
            a.named(Named::Escape, NONE);
        };
        put(&mut a, 2.0, "11");
        put(&mut a, 28.0, "33");
        a.crosshair = Some((2.0 * GRID, 4.0 * GRID));
        a.tool(Tool::Plot);
        let show = |a: &App, i: usize| a.sheet.expr(i).unwrap().to_string();
        // From the last field of the plot to the start of the next region, round to the first one.
        tabs(&mut a, 3);
        assert_eq!(slot(&a), Some(PlotSlot::XUnit(0)));
        tabs(&mut a, 1);
        typ(&mut a, "4");
        assert_eq!(show(&a, 1), "433");
        tabs(&mut a, 1);
        typ(&mut a, "5");
        assert_eq!(show(&a, 0), "511");
        tabs(&mut a, 1);
        assert_eq!(slot(&a), Some(PlotSlot::Y(0)));
        // Back it goes to the ends.
        a.named(Named::Tab, mods_shift());
        typ(&mut a, "6");
        assert_eq!(show(&a, 0), "5116");
        a.named(Named::Tab, mods_shift());
        typ(&mut a, "7");
        assert_eq!(show(&a, 1), "4337");
        a.named(Named::Tab, mods_shift());
        assert_eq!(slot(&a), Some(PlotSlot::XUnit(0)));
        // From the paper to what comes next; an empty formula left this way is gone.
        a.named(Named::Escape, NONE);
        a.crosshair = Some((2.0 * GRID, 26.0 * GRID));
        a.edit(vec![Command::Matrix]);
        a.edit(vec![Command::Undo]);
        tabs(&mut a, 1);
        typ(&mut a, "8");
        assert_eq!((show(&a, 1), a.sheet.worksheet.regions.len()), ("84337".into(), 3));
    }

    /// recordings, set 18.
    #[test]
    fn a_red_frame_goes_around_what_is_wrong() {
        let mut a = app();
        a.crosshair = Some((2.0 * GRID, 2.0 * GRID));
        typ(&mut a, "123+q=");
        let p = a.sheet.part_of(0).unwrap();
        let [(x, _, w, _)] = p.frames[..] else { panic!("{:?}", p.frames) };
        assert!(p.error.is_some() && x > p.x + 20.0 && w < 16.0, "{x} {w}");
        a.named(Named::Escape, NONE);
        a.crosshair = Some((2.0 * GRID, 6.0 * GRID));
        a.tool(Tool::Plot);
        typ(&mut a, "x+q");
        tabs(&mut a, 2);
        typ(&mut a, "x");
        assert_eq!(a.sheet.part_of(1).unwrap().frames.len(), 1);
        // A plot that cannot be calculated has one itself and one around each expression.
        a.edit_field(1, PlotSlot::Y(0), None);
        a.named(Named::Backspace, NONE);
        typ(&mut a, "1/0");
        assert_eq!(a.sheet.part_of(1).unwrap().frames.len(), 3);
    }

    /// recordings, set 16.
    #[test]
    fn keys_go_from_field_to_field_of_a_plot() {
        use PlotSlot::{X, XEnd, XSecond, XStart, XUnit, Y, YEnd, YStart, YUnit};
        let mut a = with_plot();
        typ(&mut a, "1");
        a.tool(Tool::AddTrace);
        typ(&mut a, "2");
        let mut go = |from: PlotSlot, n: Named, mods| {
            a.edit_field(0, from, None);
            a.named(if n == Named::ArrowRight { Named::End } else { Named::Home }, NONE);
            a.named(n, mods);
            slot(&a)
        };
        let ring = [Y(0), YUnit(0), Y(1), YUnit(1), X(0), XUnit(0)];
        for (i, s) in ring.into_iter().enumerate() {
            assert_eq!(go(s, Named::Tab, NONE), Some(ring[(i + 1) % 6]));
            assert_eq!(go(s, Named::Tab, mods_shift()), Some(ring[(i + 5) % 6]));
            // Left and Right leave the plot at both ends.
            assert_eq!(go(s, Named::ArrowRight, NONE), ring.get(i + 1).copied());
            assert_eq!(go(s, Named::ArrowLeft, NONE), (i > 0).then(|| ring[i - 1]));
            let rows = [Y(0), Y(1), X(0)];
            assert_eq!(go(s, Named::ArrowDown, NONE), rows.get(i / 2 + 1).copied());
            assert_eq!(go(s, Named::ArrowUp, NONE), (i > 1).then(|| rows[i / 2 - 1]));
        }
        assert_eq!(go(XStart, Named::Tab, NONE), Some(XSecond));
        assert_eq!(go(XStart, Named::Tab, mods_shift()), Some(YEnd));
        assert_eq!(go(XEnd, Named::Tab, NONE), Some(YStart));
        // The numbers are not left with the arrows.
        for n in [Named::ArrowRight, Named::ArrowDown] {
            assert_eq!((go(XSecond, n, NONE), go(YEnd, n, NONE)), (Some(XEnd), Some(YEnd)));
        }
        for n in [Named::ArrowLeft, Named::ArrowUp] {
            assert_eq!((go(XSecond, n, NONE), go(XStart, n, NONE)), (Some(XStart), Some(XStart)));
        }
    }

    #[test]
    fn a_unit_and_a_second_mark_are_typed_into_a_plot() {
        let mut a = with_plot();
        typ(&mut a, "x^2");
        tabs(&mut a, 1);
        typ(&mut a, "2");
        tabs(&mut a, 1);
        typ(&mut a, "x");
        assert_eq!(names(&a), ("x^2|2".into(), "x".into(), 1));
        let d = a.sheet.plot(0).unwrap().traces[0].data.clone().unwrap();
        assert_eq!((d.x[0], d.y[0]), (-10.0, 50.0));
        a.edit_field(0, PlotSlot::XSecond, None);
        (0..3).for_each(|_| assert!(a.named(Named::Backspace, NONE)));
        typ(&mut a, "-5");
        assert_eq!(a.sheet.plot(0).unwrap().x.scale.map(|s| (s.hi, s.step)), Some((10.0, 5.0)));
    }

    #[test]
    fn styles_apply_to_the_curves_of_the_current_expression() {
        let mut a = with_plot();
        typ(&mut a, "1");
        a.tool(Tool::AddTrace);
        typ(&mut a, "2");
        let look = |a: &App| {
            let of = |t: &hypatia_model::Trace| {
                let s = &t.style;
                format!("{}{}{:?}{:?}", s.color, s.weight, s.line, s.symbol)
            };
            a.sheet.plot(0).unwrap().traces.iter().map(of).collect::<Vec<_>>()
        };
        a.tool(Tool::Color(0xED1D2F));
        a.tool(Tool::Weight(4.0));
        a.tool(Tool::Symbol(Symbol::Plus));
        a.tool(Tool::Line(LineStyle::Dash));
        let second = "#FFED1D2F4DashPlus";
        assert_eq!(look(&a), ["#FF00008B1SolidNone", second]);
        // Typing goes on where it was, and each change is undone alone.
        typ(&mut a, "5");
        assert_eq!(names(&a).0, "1 25");
        assert!(a.edit(vec![Command::Undo]) && !a.edit(vec![Command::Undo]));
        a.undo_regions();
        assert_eq!(look(&a)[1], "#FFED1D2F4SolidPlus");
        // The horizontal expression is shared: both curves change.
        tabs(&mut a, 2);
        a.tool(Tool::Weight(0.5));
        assert_eq!(look(&a), ["#FF00008B0.5SolidNone", "#FFED1D2F0.5SolidPlus"]);
    }

    /// The menus "Achsen" and "Markierung" (recordings, set 31).
    #[test]
    fn axes_and_markers_are_changed_and_undone() {
        let mut a = with_plot();
        typ(&mut a, "x");
        tabs(&mut a, 2);
        typ(&mut a, "x");
        // The axis is the one the cursor is at; its numbers become powers of ten.
        a.tool(Tool::LogAxis);
        let of = |a: &App| {
            let p = a.sheet.plot(0).unwrap();
            let s = p.x.scale.unwrap();
            (p.x.log, p.y.log, s.lo, s.hi)
        };
        assert_eq!(of(&a), (true, false, 0.01, 10.0));
        assert_eq!(a.format_now(), Some((hypatia_model::NumberStyle::Scientific, 3, false)));
        a.tool(Tool::ClearFormat);
        a.tool(Tool::LogAxis);
        assert_eq!(of(&a), (false, false, -10.0, 10.0));
        a.undo_regions();
        assert_eq!(of(&a), (true, false, 0.01, 10.0));
        a.undo_regions();
        a.undo_regions();
        assert_eq!(of(&a), (false, false, -10.0, 10.0));
        for t in [Tool::Ticks, Tool::TickLabels, Tool::AxisNames] {
            a.tool(t);
        }
        let p = a.sheet.plot(0).unwrap();
        assert!(p.x.no_ticks && p.x.no_labels && p.no_names && !p.y.no_ticks);
        assert!(!a.enabled(&Tool::CrossAtZero));

        // A marker comes at the end of the scale with the cursor in its value.
        a.tool(Tool::AddMarker(true));
        assert_eq!(slot(&a), Some(PlotSlot::XMarker(0)));
        assert!(!a.enabled(&Tool::Symbol(Symbol::X)) && !a.enabled(&Tool::AddTrace));
        a.tool(Tool::Weight(2.0));
        (0..2).for_each(|_| assert!(a.named(Named::Backspace, NONE)));
        typ(&mut a, "3");
        let m = a.sheet.plot(0).unwrap().x.markers[0].clone();
        assert_eq!((m.value, m.weight), (Some(3.0), 2.0));
        a.tool(Tool::RemoveMarker);
        assert!(a.sheet.plot(0).unwrap().x.markers.is_empty());
        assert_eq!(slot(&a), Some(PlotSlot::X(0)));
        a.tool(Tool::Points(100));
        let t = &a.sheet.plot(0).unwrap().traces[0];
        assert_eq!((t.points, t.data.as_ref().unwrap().x.len()), (100, 99));
    }

    /// The sizes are Mathcad's (recordings, set 16).
    #[test]
    fn a_plot_makes_room_for_its_expressions() {
        let mut a = with_plot();
        assert_eq!(sizes(&a), (326.4, 288.0, 230.4, 230.4));
        typ(&mut a, "x");
        assert_eq!(sizes(&a), (345.6, 288.0, 230.4, 230.4));
        for _ in 1..10 {
            a.tool(Tool::AddTrace);
            typ(&mut a, "x");
        }
        assert_eq!(sizes(&a), (345.6, 345.6, 230.4, 230.4));
        a.tool(Tool::AddTrace);
        typ(&mut a, "x");
        assert_eq!(sizes(&a), (345.6, 384.0, 230.4, 268.8));
    }

    #[test]
    fn handles_change_the_size_of_a_plot() {
        let mut a = with_plot();
        let pull = |a: &mut App, side: Side, dx: f32, dy: f32| {
            let g = a.handles().into_iter().find(|g| g.side == side).unwrap();
            let from = Point::new(a.page_left() + g.x * a.zoom, (g.y - a.scroll.1) * a.zoom);
            drag(a, from, Point::new(from.x + dx, from.y + dy));
        };
        pull(&mut a, Side::Right, 50.0, 30.0);
        assert_eq!(sizes(&a), (376.4, 288.0, 280.4, 230.4));
        pull(&mut a, Side::Bottom, 50.0, 30.0);
        assert_eq!(sizes(&a), (376.4, 318.0, 280.4, 260.4));
        // The field is still being edited, and goes on being so.
        typ(&mut a, "1");
        assert_eq!(names(&a).0, "1");
        a.edit(vec![Command::Undo]);
        pull(&mut a, Side::Corner, -900.0, -900.0);
        assert_eq!((sizes(&a).2, sizes(&a).3), hypatia_model::GRAPH_MIN);
        a.undo_regions();
        assert_eq!((sizes(&a).2, sizes(&a).3), (280.4, 260.4));
        a.undo_regions();
        assert_eq!((sizes(&a).2, sizes(&a).3), (280.4, 230.4));
    }

    #[test]
    fn a_plot_is_copied_with_everything() {
        let mut a = with_plot();
        typ(&mut a, "1");
        a.tool(Tool::AddTrace);
        typ(&mut a, "2");
        a.tool(Tool::Line(LineStyle::Dot));
        a.named(Named::Escape, NONE);
        a.selected = vec![0];
        a.copy(false);
        a.selected.clear();
        a.crosshair = Some((2.0 * GRID, 30.0 * GRID));
        a.paste();
        assert_eq!((a.selected.clone(), a.sheet.worksheet.regions.len()), (vec![1], 2));
        assert_eq!(a.sheet.plot(0), a.sheet.plot(1));
    }

    #[test]
    fn undo_inside_continues_outside_when_the_formula_has_nothing_left() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "7");
        a.named(Named::Escape, NONE);
        a.crosshair = Some((GRID, 6.0 * GRID));
        typ(&mut a, "8");
        // Inside "8": undo its typing, then the step outside (the whole of "8"), then "7".
        assert!(a.edit(vec![Command::Undo]));
        assert!(!a.edit(vec![Command::Undo]));
        // The empty "8" goes, nothing else; the crosshair is where "8" was started.
        a.undo_regions();
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        assert_eq!(shown(&a, 0), "7");
        assert_eq!(a.crosshair, Some((GRID, 6.0 * GRID)));
        a.undo_regions();
        assert!(a.sheet.worksheet.regions.is_empty());
        assert_eq!(a.crosshair, Some((GRID, 3.0 * GRID)));
    }

    #[test]
    fn enter_in_a_formula_goes_one_line_down() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "1");
        a.named(Named::Enter, NONE);
        assert_eq!(a.crosshair, Some((GRID, 4.0 * GRID)));
        // A fraction is taller: two lines, as recorded.
        typ(&mut a, "1/2");
        a.named(Named::Enter, NONE);
        assert_eq!(a.crosshair, Some((GRID, 6.0 * GRID)));
        // So is a name with a subscript, but not one in an exponent.
        for (keys, lines) in [("x\u{1}1", 2.0), ("x", 1.0)] {
            a.crosshair = Some((GRID, 10.0 * GRID));
            for part in keys.split_inclusive('\u{1}') {
                typ(&mut a, part.trim_end_matches('\u{1}'));
                if part.ends_with('\u{1}') {
                    a.edit(vec![Command::Subscript]);
                }
            }
            a.named(Named::Enter, NONE);
            assert_eq!(a.crosshair, Some((GRID, (10.0 + lines) * GRID)), "{keys:?}");
        }
    }

    #[test]
    fn saving_and_recovering_after_a_crash() {
        let dir = temp("save");
        let file = dir.join("hü.mcdx");
        let rec = dir.join("recovery.mcdx");
        let mut a = App::with_recovery(Some(&file), rec.clone()).0;
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "a:21*2");
        a.named(Named::Escape, NONE);
        assert!(a.changed);
        // The two-second tick keeps a copy; a "crash" now loses nothing.
        let _ = a.update(Msg::Tick);
        // Saving in the middle of it would leave it behind.
        assert!(a.copying.is_some());
        a.copied(true);
        assert!(a.copying.is_none() && a.recovered == a.generation.get());
        assert!(rec.exists(), "{} / {:?}", a.status, a.message);
        drop(a);
        let mut a = App::with_recovery(Some(&file), rec.clone()).0;
        assert_eq!(shown(&a, 0), "a := 21*2");
        assert!(a.changed && a.status.contains("wiederhergestellt"));
        // Saving writes the file and drops the copy.
        a.save();
        assert!(!a.changed, "{}", a.status);
        assert!(!rec.exists());
        let back = hypatia_mcdx::read(&file).unwrap();
        assert_eq!(back.regions.len(), 1);
        // A first save over an existing file keeps the original as .bak, once.
        drop(a);
        let mut c = App::with_recovery(Some(&file), rec.clone()).0;
        c.crosshair = Some((GRID, 6.0 * GRID));
        typ(&mut c, "b:1");
        c.named(Named::Escape, NONE);
        c.save();
        assert!(dir.join("hü.mcdx.bak").exists());
        assert_eq!(hypatia_mcdx::read(&dir.join("hü.mcdx.bak")).unwrap().regions.len(), 1);
        assert_eq!(hypatia_mcdx::read(&file).unwrap().regions.len(), 2);
        // Saving as: a new file, which is the worksheet's file from then on; the old one stays.
        let other = dir.join("zwei.mcdx");
        c.save_to(other.clone());
        assert!(!c.changed, "{}", c.status);
        assert_eq!(c.path.as_ref(), Some(&other));
        assert_eq!(c.name, "zwei.mcdx");
        assert_eq!(hypatia_mcdx::read(&other).unwrap().regions.len(), 2);
        assert_eq!(hypatia_mcdx::read(&file).unwrap().regions.len(), 2);
        assert!(!dir.join("zwei.mcdx.bak").exists());
        // Strg+P asks where the PDF goes, and proposes a place beside the worksheet's file.
        c.export_pdf();
        assert!(std::mem::take(&mut c.ask_pdf));
        c.pdf_to(None);
        assert!(!dir.join("zwei.pdf").exists());
        assert_eq!(c.pdf_proposed(), dir.join("zwei.pdf"));
        c.pdf_to(Some(c.pdf_proposed()));
        let pdf = std::fs::read(dir.join("zwei.pdf")).unwrap();
        assert!(pdf.starts_with(b"%PDF"), "{}", c.status);
        // Somewhere else, and there again the next time. Without the ending the dialog could not know that
        // the file exists.
        let sent = dir.join("Abgabe 2.5");
        c.pdf_to(Some(sent.clone()));
        assert_eq!(c.pdf_proposed(), dir.join("Abgabe 2.5.pdf"));
        assert!(c.pdf_proposed().exists() && !c.ask_pdf);
        std::fs::write(c.pdf_proposed(), b"another").unwrap();
        c.pdf_to(Some(sent));
        assert!(c.ask_pdf);
        assert_eq!(std::fs::read(c.pdf_proposed()).unwrap(), b"another");
    }

    #[test]
    fn the_number_pad_types_with_num_lock_and_moves_without() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "12");
        let press = |a: &mut App, with: Key, is: Named, code| {
            a.key(keyboard::Event::KeyPressed {
                key: Key::Named(is),
                modified_key: with,
                physical_key: Physical::Code(code),
                location: keyboard::Location::Numpad,
                modifiers: NONE,
                text: None,
                repeat: false,
            });
        };
        use keyboard::key::Code::{Numpad4, Numpad7};
        press(&mut a, Key::Character("7".into()), Named::Home, Numpad7);
        press(&mut a, Key::Named(Named::ArrowLeft), Named::ArrowLeft, Numpad4);
        press(&mut a, Key::Character("4".into()), Named::ArrowLeft, Numpad4);
        a.named(Named::Escape, NONE);
        assert_eq!(shown(&a, 0), "1247");
    }

    #[test]
    fn deleted_and_moved_regions_come_back_selected() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "1");
        a.named(Named::Escape, NONE);
        a.selected = vec![0];
        a.delete_selected();
        assert!(a.sheet.worksheet.regions.is_empty());
        a.undo_regions();
        assert_eq!(a.selected, vec![0]);
        // Blank line: undo returns the crosshair.
        a.selected.clear();
        a.crosshair = Some((0.0, GRID));
        a.blank_line(true, false);
        assert_eq!(a.crosshair, Some((0.0, 2.0 * GRID)));
        a.undo_regions();
        assert_eq!(a.crosshair, Some((0.0, GRID)));
    }

    /// A window point over a formula: `part` of its width, on its baseline or on its outline.
    fn over(a: &App, region: usize, part: f32, outline: bool) -> Point {
        let p = a.sheet.part_of(region).unwrap();
        let y = if outline { p.y + 1.0 } else { p.origin.1 - 4.0 };
        let x = a.page_left() + (p.x + p.width * part) * a.zoom;
        Point::new(x, (y - a.scroll.1) * a.zoom)
    }

    fn drag(a: &mut App, from: Point, to: Point) {
        a.press(from);
        a.dragging(Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0));
        a.dragging(to);
        a.release(to);
    }

    #[test]
    fn dragging_selects_inside_and_the_outline_moves() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "12+34+56");
        a.named(Named::Escape, NONE);
        let (from, to) = (over(&a, 0, 0.5, false), over(&a, 0, 0.95, false));
        drag(&mut a, from, to);
        typ(&mut a, "7");
        assert_eq!(shown(&a, 0), "12 + 7");
        a.named(Named::Escape, NONE);
        // While the cursor is elsewhere the outline is a part of the formula like any other (as recorded).
        let from = over(&a, 0, 0.5, true);
        let to = Point::new(from.x + 2.0 * GRID, from.y + GRID);
        drag(&mut a, from, to);
        assert_eq!(a.sheet.worksheet.regions[0].frame.left as f32, GRID);
        assert!(a.selected.is_empty() && a.editing.is_some());
        let from = over(&a, 0, 0.5, true);
        drag(&mut a, from, to);
        let f = &a.sheet.worksheet.regions[0].frame;
        assert!(
            (f.left as f32 - 3.0 * GRID).abs() < 1e-3 && (f.top as f32 - 4.0 * GRID).abs() < 1e-3
        );
        assert_eq!(a.selected, vec![0]);
        assert!(a.editing.is_none());
        assert_eq!(shown(&a, 0), "12 + 7");
    }

    #[test]
    fn typing_and_dragging_are_undone_one_after_the_other() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "12");
        let from = over(&a, 0, 0.5, true);
        drag(&mut a, from, Point::new(from.x + 2.0 * GRID, from.y));
        let left = |a: &App| (a.sheet.worksheet.regions[0].frame.left as f32 / GRID).round();
        assert_eq!((left(&a), a.selected.clone()), (3.0, vec![0]));
        a.undo_regions();
        assert_eq!((left(&a), shown(&a, 0).as_str()), (1.0, "12"));
        a.undo_regions();
        assert!(a.sheet.worksheet.regions.is_empty());
    }

    #[test]
    fn a_region_is_dragged_across_a_page_end() {
        let mut a = app();
        for row in [42.0, 50.0] {
            a.crosshair = Some((2.0 * GRID, row * GRID));
            typ(&mut a, "12");
            a.named(Named::Escape, NONE);
        }
        a.selected.clear();
        let paper = a.sheet.paper();
        let place = |a: &App, i: usize| {
            let f = &a.sheet.worksheet.regions[i].frame;
            ((f.left as f32 / GRID).round(), (f.top as f32 / GRID).round())
        };
        // The window shows the end of page 1 and the beginning of page 2.
        a.scroll.1 = 700.0;
        let on = |a: &App, i: usize| {
            let p = a.sheet.part_of(i).unwrap();
            Point::new(
                a.page_left() + p.x + 5.0,
                paper.show(p.origin.1) - (p.origin.1 - p.y) + 1.0 - 700.0,
            )
        };
        let to_row = |a: &mut App, row: f32| {
            a.selected = vec![0];
            let from = on(a, 0);
            let was = paper.show(a.sheet.part_of(0).unwrap().origin.1);
            let now = paper.show(paper.top + row * GRID);
            drag(a, from, Point::new(from.x + GRID, from.y + now - was));
        };
        to_row(&mut a, 48.0);
        assert_eq!((place(&a, 0), place(&a, 1)), ((3.0, 48.0), (2.0, 50.0)));
        a.undo_regions();
        // Between the pages it is not taken.
        a.selected = vec![0];
        let from = on(&a, 0);
        drag(&mut a, from, Point::new(from.x, paper.height + 5.0 - 700.0));
        assert_eq!((place(&a, 0), a.selected.clone()), ((2.0, 42.0), vec![0]));
        assert!(a.editing.is_none());
        // Both keep their distance.
        a.selected = vec![0, 1];
        let from = on(&a, 0);
        drag(&mut a, from, Point::new(from.x, from.y - 2.0 * GRID));
        assert_eq!((place(&a, 0), place(&a, 1)), ((2.0, 40.0), (2.0, 48.0)));
    }

    #[test]
    fn regions_are_copied_cut_and_moved_with_the_keyboard() {
        let mut a = app();
        for (row, s) in [(3.0, "11"), (6.0, "22")] {
            a.crosshair = Some((2.0 * GRID, row * GRID));
            typ(&mut a, s);
            a.named(Named::Escape, NONE);
        }
        let place = |a: &App, i: usize| {
            let f = &a.sheet.worksheet.regions[i].frame;
            ((f.left as f32 / GRID).round(), (f.top as f32 / GRID).round())
        };
        a.selected = vec![0, 1];
        a.copy(false);
        a.selected.clear();
        a.crosshair = Some((12.0 * GRID, 12.0 * GRID));
        a.paste();
        assert_eq!((place(&a, 2), place(&a, 3)), ((12.0, 12.0), (12.0, 15.0)));
        assert_eq!(a.selected, vec![2, 3]);
        // With the copies still selected another Strg+V does nothing.
        a.paste();
        assert_eq!(a.sheet.worksheet.regions.len(), 4);
        a.named(Named::ArrowRight, NONE);
        a.named(Named::ArrowDown, NONE);
        a.named(Named::ArrowDown, keyboard::Modifiers::SHIFT);
        assert_eq!((place(&a, 2), place(&a, 3)), ((13.0, 13.0), (13.0, 16.0)));
        (0..3).for_each(|_| a.undo_regions());
        assert_eq!(a.sheet.worksheet.regions.len(), 2);
        assert_eq!(a.crosshair, Some((12.0 * GRID, 12.0 * GRID)));
        // At the page's edge they stop together.
        a.crosshair = None;
        a.selected = vec![0, 1];
        for _ in 0..5 {
            a.named(Named::ArrowUp, NONE);
        }
        assert_eq!((place(&a, 0), place(&a, 1)), ((2.0, 0.0), (2.0, 3.0)));
        a.selected = vec![1];
        a.copy(true);
        assert_eq!(a.sheet.worksheet.regions.len(), 1);
        let (x, y) = a.crosshair.unwrap();
        assert!((x - 2.0 * GRID).abs() < 1e-3 && (y - 3.0 * GRID).abs() < 1e-3);
        // A single formula goes into another one.
        typ(&mut a, "4+");
        a.paste();
        assert_eq!(shown(&a, 1), "4 + 22");
    }

    fn lines(a: &App, region: usize) -> String {
        a.sheet.text(region).map(|t| t.paragraphs.join("|")).unwrap_or_default()
    }

    // word-space.scene, word-space-undo.scene
    #[test]
    fn a_word_and_a_space_make_a_text() {
        let start = |typed: &str| {
            let mut a = app();
            a.crosshair = Some((3.0 * GRID, 5.0 * GRID));
            a.edit(typed.chars().map(Command::Char).collect());
            a
        };
        let is_text = |a: &App| a.sheet.text(0).is_some();
        let mut a = start("Das");
        a.named(Named::ArrowLeft, NONE);
        a.named(Named::Space, NONE);
        a.write("ist");
        assert_eq!(lines(&a, 0), "Das ist");
        // More than a word stays a formula.
        let mut a = start("x+ab");
        a.named(Named::Space, NONE);
        assert!(!is_text(&a));
        // Nor does the space that finishes the accent key `^` in `A^ -1` make a text.
        let mut a = start("A");
        let none = Mods { ctrl: false, shift: false, alt: false, altgr: false };
        a.keyboard.press(41, none);
        assert!(!a.named(Named::Space, NONE) && !is_text(&a));
        // Undo brings the formula back, with its own steps.
        let mut a = start("wo");
        a.edit(vec![Command::Char('r')]);
        a.named(Named::Space, NONE);
        assert!(is_text(&a));
        a.undo_regions();
        assert_eq!(a.sheet.expr(0), Some(&hypatia_model::Expr::id("wor")));
        a.edit(vec![Command::Undo]);
        assert_eq!(a.sheet.expr(0), Some(&hypatia_model::Expr::id("wo")));
    }

    #[test]
    fn texts_are_typed_left_and_undone() {
        let mut a = app();
        a.crosshair = Some((3.0 * GRID, 5.0 * GRID));
        a.new_text(false);
        a.named(Named::Escape, NONE);
        assert!(a.sheet.worksheet.regions.is_empty(), "an empty text goes away");
        a.crosshair = Some((3.0 * GRID, 5.0 * GRID));
        a.new_text(false);
        a.write("iiiiiiii");
        a.named(Named::Enter, NONE);
        a.write("ab\u{2029}iiiiiiii");
        // Up and Down keep the column, typing starts a new one.
        a.named(Named::ArrowUp, NONE);
        a.named(Named::ArrowUp, NONE);
        a.write("X");
        a.named(Named::ArrowDown, NONE);
        a.write("Y");
        assert_eq!(lines(&a, 0), "iiiiiiiiX|abY|iiiiiiii");
        // Out at the top; the crosshair stands above the box, at its left.
        a.named(Named::ArrowUp, NONE);
        a.named(Named::ArrowUp, NONE);
        assert!(a.writing.is_none());
        let (x, y) = a.crosshair.unwrap();
        assert!((x - 3.0 * GRID).abs() < 1e-2 && (y - 4.0 * GRID).abs() < 1e-2);
        // And in again from there.
        a.named(Named::ArrowDown, NONE);
        a.write("Z");
        assert!(lines(&a, 0).starts_with("Z"), "{}", lines(&a, 0));
        a.named(Named::Escape, NONE);
        a.undo_regions();
        assert!(a.writing.is_some() && lines(&a, 0).starts_with("iiii"));
        a.undo_regions();
        assert!(a.sheet.worksheet.regions.is_empty());
    }

    #[test]
    fn the_handle_changes_the_width_and_the_mouse_selects() {
        let mut a = app();
        a.crosshair = Some((3.0 * GRID, 5.0 * GRID));
        a.new_text(false);
        a.write("eins zwei drei vier fünf");
        let at = |a: &App| {
            let Grip { x, y, .. } = a.handles()[0];
            Point::new(a.page_left() + x, y - a.scroll.1)
        };
        let from = at(&a);
        drag(&mut a, from, Point::new(from.x - 120.0, from.y + 3.0));
        let width = |a: &App| a.sheet.worksheet.regions[0].frame.width.unwrap();
        assert!((width(&a) - 80.0).abs() < 0.1, "{}", width(&a));
        assert!(a.sheet.part_of(0).unwrap().lines().len() > 1);
        assert!(a.writing.is_some(), "still in the text");
        let from = at(&a);
        drag(&mut a, from, Point::new(from.x - 500.0, from.y));
        assert_eq!(width(&a), 20.0);
        a.named(Named::Escape, NONE);
        a.undo_regions();
        a.undo_regions();
        assert_eq!(width(&a), 200.0);
        // Select a word with the mouse and type over it.
        a.named(Named::Escape, NONE);
        let p = a.sheet.part_of(0).unwrap();
        let (l, y) = (a.page_left(), p.origin.1 - 4.0 - a.scroll.1);
        let x = |i| p.text_caret(i, false).unwrap().0 + l;
        let (from, to) = (Point::new(x(5), y), Point::new(x(9), y));
        drag(&mut a, from, to);
        a.write("2");
        assert_eq!(lines(&a, 0), "eins 2 drei vier fünf");
    }

    #[test]
    fn typing_after_resizing_is_undone_alone() {
        let mut a = app();
        a.crosshair = Some((3.0 * GRID, 5.0 * GRID));
        a.new_text(false);
        a.write("abc");
        a.named(Named::Escape, NONE);
        a.write_in(0);
        let Grip { x, y, .. } = a.handles()[0];
        let from = Point::new(a.page_left() + x, y - a.scroll.1);
        drag(&mut a, from, Point::new(from.x - 100.0, from.y));
        a.write("d");
        a.named(Named::Escape, NONE);
        a.undo_regions();
        let width = |a: &App| a.sheet.worksheet.regions[0].frame.width.unwrap().round();
        assert_eq!((lines(&a, 0).as_str(), width(&a)), ("abc", 100.0));
        a.undo_regions();
        assert_eq!((lines(&a, 0).as_str(), width(&a)), ("abc", 200.0));
    }

    fn picture_file() -> Vec<u8> {
        // 100 x 60 pixels, no resolution given.
        hypatia_render::page(100, 60).unwrap().encode_png().unwrap()
    }

    fn with_picture() -> App {
        let mut a = app();
        a.crosshair = Some((2.0 * GRID, 4.0 * GRID));
        a.ask_picture();
        assert!(std::mem::take(&mut a.ask));
        a.picture_chosen(Some(Ok(picture_file())));
        a
    }

    fn size(a: &App) -> (f64, f64) {
        let f = &a.sheet.worksheet.regions[0].frame;
        (f.actual_width.round(), f.actual_height.round())
    }

    /// Recorded from Mathcad Prime 11 on 2026-12-20.
    #[test]
    fn pictures_are_inserted_resized_and_left() {
        let mut a = with_picture();
        assert_eq!((size(&a), a.framed), ((100.0, 60.0), Some(0)));
        // Nothing that is typed goes anywhere.
        typ(&mut a, "x");
        a.named(Named::Delete, NONE);
        a.copy(false);
        assert!(a.sheet.worksheet.regions.len() == 1 && a.clipboard.is_none());
        let grip = |a: &App, i: usize| {
            let g = &a.handles()[i];
            Point::new(a.page_left() + g.x, g.y - a.scroll.1)
        };
        // Either handle keeps the proportions.
        let from = grip(&a, 0);
        drag(&mut a, from, Point::new(from.x + 40.0, from.y + 5.0));
        assert_eq!(size(&a), (140.0, 84.0));
        a.undo_regions();
        assert_eq!((size(&a), a.framed), ((100.0, 60.0), Some(0)));
        let from = grip(&a, 1);
        drag(&mut a, from, Point::new(from.x + 5.0, from.y + 30.0));
        assert_eq!(size(&a), (150.0, 90.0));
        let from = grip(&a, 0);
        drag(&mut a, from, Point::new(from.x - 500.0, from.y));
        assert_eq!(size(&a), (17.0, 10.0));
        a.undo_regions();
        a.undo_regions();
        // Dragging inside does not move it, the outline does.
        let p = a.sheet.part_of(0).unwrap();
        let middle = Point::new(a.page_left() + p.x + 50.0, p.y + 30.0 - a.scroll.1);
        let edge = Point::new(a.page_left() + p.x + 20.0, p.y + 1.0 - a.scroll.1);
        let left = |a: &App| (a.sheet.worksheet.regions[0].frame.left as f32 / GRID).round();
        drag(&mut a, middle, Point::new(middle.x + 60.0, middle.y));
        assert_eq!((left(&a), a.framed), (2.0, Some(0)));
        drag(&mut a, edge, Point::new(edge.x + 2.0 * GRID, edge.y));
        assert_eq!((left(&a), a.framed, a.selected.as_slice()), (4.0, None, &[0][..]));
        a.undo_regions();
        // Out of it on each side.
        for (key, at) in [
            (Named::ArrowLeft, (1.0, 4.0)),
            (Named::ArrowRight, (8.0, 4.0)),
            (Named::ArrowUp, (2.0, 3.0)),
            (Named::ArrowDown, (2.0, 8.0)),
        ] {
            a.frame_picture(0);
            a.named(key, NONE);
            let (x, y) = a.crosshair.unwrap();
            assert_eq!(((x / GRID).round(), (y / GRID).round()), at);
        }
        a.undo_regions();
        assert!(a.sheet.worksheet.regions.is_empty() && a.crosshair.is_some());
    }

    #[test]
    fn inserted_pictures_are_saved_and_copied() {
        let mut a = with_picture();
        a.finish();
        a.selected = vec![0];
        a.copy(false);
        a.selected.clear();
        a.crosshair = Some((12.0 * GRID, 4.0 * GRID));
        a.paste();
        let back = Sheet::from_bytes(a.sheet.to_bytes().unwrap()).unwrap();
        assert_eq!(back.worksheet.regions.len(), 2);
        assert!(back.pictures_read());
        // Files that are no pictures, and no place for one.
        a.crosshair = Some((12.0 * GRID, 14.0 * GRID));
        a.ask_picture();
        a.picture_chosen(Some(Ok(b"kein Bild".to_vec())));
        assert!(a.status.contains("nicht eingefügt"), "{}", a.status);
        assert!(a.sheet.worksheet.regions.len() == 2 && a.crosshair.is_some());
        a.ask = false;
        a.crosshair = None;
        a.ask_picture();
        assert!(!a.ask && a.asking.is_none());
    }

    #[test]
    fn an_empty_text_dragged_by_its_outline_goes_away() {
        let mut a = app();
        a.crosshair = Some((3.0 * GRID, 5.0 * GRID));
        a.new_text(false);
        let (x, y, ..) = a.sheet.part_of(0).unwrap().text_frame();
        let from = Point::new(a.page_left() + x + 40.0, y + 0.5 - a.scroll.1);
        drag(&mut a, from, Point::new(from.x + 60.0, from.y + 40.0));
        a.named(Named::Escape, NONE);
        assert!(a.sheet.worksheet.regions.is_empty());
    }

    /// Recorded from Mathcad Prime 11 on 2026-12-20.
    /// Recorded: Mathcad moves what is too close under a text block when it opens a sheet, its own too.
    #[test]
    fn opening_a_sheet_gives_text_blocks_their_room() {
        let mut a = app();
        let grid = 19.2;
        a.sheet.worksheet.settings.page.grid = f64::from(grid);
        let two = "Zwei Zeilen ".repeat(10);
        let two = two.as_str();
        let all = [("eins", "x+1"), (two, "1/2"), ("drei", "matrix"), ("vier", "y+1"), ("", "1/3")];
        for (i, (text, formula)) in all.into_iter().enumerate() {
            let row = 8.0 * i as f32 + 2.0;
            if !text.is_empty() {
                a.crosshair = Some((2.0 * grid, row * grid));
                a.new_text(true);
                a.write(text);
                a.named(Named::Escape, NONE);
            }
            a.crosshair = Some((2.0 * grid, (row + 4.0) * grid));
            if formula == "matrix" {
                tokens(&mut a, "{ctrl+m}1{shift+Return}2{shift+Return}3");
            } else {
                typ(&mut a, formula);
            }
            a.finish();
        }
        for (rows, opened) in [
            ([2, 3, 6, 8, 12, 13, 18, 18, 19], [2, 4, 7, 11, 15, 18, 23, 23, 26]),
            ([2, 4, 6, 9, 12, 14, 18, 17, 20], [2, 4, 6, 10, 13, 16, 20, 19, 23]),
            ([2, 5, 8, 12, 16, 19, 24, 26, 26], [2, 5, 8, 12, 16, 19, 24, 27, 27]),
        ] {
            assert_eq!(a.sheet.worksheet.regions.len(), rows.len());
            for (r, row) in a.sheet.worksheet.regions.iter_mut().zip(rows) {
                r.frame.top = f64::from(row) * f64::from(grid);
            }
            let sheet = Sheet::from_bytes(a.sheet.to_bytes().unwrap()).unwrap();
            let row = |t: f64| (t / f64::from(grid)).round() as i32;
            let there: Vec<i32> = sheet.places().into_iter().map(row).collect();
            assert_eq!(there, opened, "{rows:?}");
        }
    }

    #[test]
    fn a_text_block_makes_room_below() {
        let mut a = app();
        for at in [7.0, 20.0] {
            a.crosshair = Some((2.0 * GRID, at * GRID));
            typ(&mut a, "1");
            a.named(Named::Escape, NONE);
        }
        a.crosshair = Some((2.0 * GRID, 5.0 * GRID));
        a.new_text(true);
        let rows = |a: &App| {
            let row = |i: usize| (a.sheet.worksheet.regions[i].frame.top as f32 / GRID).round();
            (row(0), row(1))
        };
        let typed = ["a", "\u{2029}", "\u{2029}", "\u{2029}"];
        for (s, at) in typed.into_iter().zip([7.0, 8.0, 9.0, 10.0]) {
            a.write(s);
            assert_eq!(rows(&a), (at, at + 13.0));
        }
        a.named(Named::Backspace, NONE);
        assert_eq!(rows(&a), (9.0, 22.0));
        assert_eq!(a.sheet.worksheet.regions[2].frame.left, 0.0);
        // Undo puts them back where they were.
        let undo = |a: &mut App| {
            assert!(a.writing.as_mut().unwrap().editor.undo());
            a.take_over(true);
        };
        undo(&mut a);
        assert_eq!(rows(&a), (10.0, 23.0));
        (0..3).for_each(|_| undo(&mut a));
        assert_eq!(rows(&a), (7.0, 20.0));
    }

    #[test]
    fn text_and_formulas_share_the_clipboard() {
        let mut a = app();
        a.crosshair = Some((2.0 * GRID, 3.0 * GRID));
        a.new_text(false);
        a.write("xy");
        if let Some(w) = &mut a.writing {
            w.editor.select_all();
        }
        a.copy(false);
        a.named(Named::Escape, NONE);
        a.crosshair = Some((2.0 * GRID, 6.0 * GRID));
        a.paste();
        assert_eq!(lines(&a, 1), "xy");
        a.named(Named::Escape, NONE);
        a.crosshair = Some((2.0 * GRID, 9.0 * GRID));
        typ(&mut a, "3+");
        a.paste();
        assert_eq!(shown(&a, 2), "3 + xy");
    }

    #[test]
    fn a_part_of_one_formula_goes_into_another() {
        let mut a = app();
        a.crosshair = Some((GRID, 3.0 * GRID));
        typ(&mut a, "1+2+3");
        for _ in 0..2 {
            a.named(Named::ArrowLeft, keyboard::Modifiers::SHIFT);
        }
        a.copy(true);
        assert_eq!(shown(&a, 0), "1 + □");
        a.named(Named::Escape, NONE);
        a.crosshair = Some((GRID, 6.0 * GRID));
        a.paste();
        assert_eq!(shown(&a, 1), "2 + 3");
    }
}

/// Text wraps as in Mathcad: it stored the height of every text in the examples.
#[test]
fn texts_of_the_examples_have_as_many_lines_as_in_mathcad() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let (mut all, mut wrong) = (0, vec![]);
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "mcdx") {
            continue;
        }
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let sheet = Sheet::open(&path).unwrap();
        // Nothing is too close under a text block in them.
        let file = hypatia_mcdx::Document::open(&path).unwrap();
        let there: Vec<f64> = file.worksheet.regions.iter().map(|r| r.frame.top).collect();
        assert_eq!(sheet.places(), there, "{name}");
        for p in sheet.parts.iter().filter(|p| p.is_text) {
            let f = &sheet.worksheet.regions[p.region].frame;
            let there = ((f.actual_height - 2.0) / 17.7033).round() as usize;
            all += 1;
            if p.lines().len() != there {
                wrong.push((name.clone(), p.region, p.lines().len(), there));
            }
        }
    }
    assert!(all > 50, "{all} texts");
    assert!(wrong.is_empty(), "{} of {all}: {wrong:?}", wrong.len());
}
