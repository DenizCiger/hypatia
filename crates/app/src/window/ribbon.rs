//! The ribbon: Mathcad's tabs and groups in its order, with buttons for what Hypatia can do.
use super::menus::Tip;
use super::{App, Msg, RIBBON};
use crate::sheet::Field;
use hypatia_edit::{Cells, Command};
use hypatia_layout::Shown;
use hypatia_model::{
    AutoKind, Content, DATES, Expr, Ident, Label, LineStyle, NumberStyle, Op, PAGE_NUMBERS, Side,
    Symbol, Zone,
};
use iced::widget::{Space, button, column, container, image, row, text};
use iced::{Border, Center, Color, Element, Fill, Point, Theme, mouse};

/// Mathcad's tabs, in its order. "Eingabe/Ausgabe", "Textformatierung", "Berechnung" and
/// "Ressourcen" are left out: they have nothing Hypatia can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Math,
    Functions,
    Matrices,
    Plots,
    Format,
    Document,
}

const TABS: [(Tab, &str, f32, char); 6] = [
    (Tab::Math, "Rechnen", 70.0, 'M'),
    (Tab::Functions, "Funktionen", 86.0, 'N'),
    (Tab::Matrices, "Matrizen/Tabellen", 126.0, 'T'),
    (Tab::Plots, "Diagramme", 86.0, 'P'),
    (Tab::Format, "Mathematische Formatierung", 186.0, 'O'),
    (Tab::Document, "Dokument", 80.0, 'D'),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Operators,
    Symbols,
    Constants,
    Symbolic,
    Distributions,
    Statistics,
    VectorMatrix,
    AllFunctions,
    /// For plots.
    Axes,
    Markers,
    NewMatrix,
    MatrixOperators,
    /// For headers and footers.
    PageNumber,
    SavedDate,
    FileName,
    /// Of the search in the status bar.
    Search,
    /// Lists to choose one from: how results look, and curves.
    Style,
    Precision,
    Symbol,
    Line,
    Weight,
    Points,
    Colors,
    /// Of the right mouse button: on empty paper, for selected regions, in a text.
    Paper,
    Regions,
    InText,
}

/// What the buttons do; almost everything has a key, too.
#[derive(Debug, Clone, PartialEq)]
pub enum Tool {
    /// Something typed into a formula.
    Math(Command),
    /// A letter or sign, also for texts.
    Name(&'static str),
    Text,
    TextBlock,
    Picture,
    Plot,
    DeleteRegion,
    /// Worksheets open in windows of their own.
    New,
    Open,
    Save,
    SaveAs,
    Pdf,
    Print,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    /// A blank line at the crosshair, or away with it.
    BlankLine(bool),
    AddTrace,
    RemoveTrace,
    /// "Anzahl der Punkte"
    Points(u32),
    /// A line across the graph at a value of the horizontal axis, or of the vertical one.
    AddMarker(bool),
    RemoveMarker,
    /// On or off for the axis the cursor is at; the last two for the whole plot.
    LogAxis,
    Ticks,
    TickLabels,
    CrossAtZero,
    AxisNames,
    Symbol(Symbol),
    Line(LineStyle),
    Weight(f64),
    /// `0xRRGGBB`
    Color(u32),
    Style(NumberStyle),
    Precision(u32),
    TrailingZeros,
    ClearFormat,
    /// Into the header or footer, or out of it.
    Zone(Zone),
    /// A text that fills itself in, or away with the one of its kind.
    Auto(AutoKind),
    RemoveAuto(AutoKind),
}

/// A picture on a button.
#[derive(Debug, Clone)]
pub enum Face {
    Icon(&'static str),
    Math(Expr),
    /// A field of this colour, `#AARRGGBB`.
    Color(String),
}

/// The colours of Mathcad's menu "Spurfarbe", column by column.
#[rustfmt::skip]
pub(super) const COLORS: [[u32; 6]; 10] = [
    [0x000000, 0xA1A3A6, 0xB8B9BC, 0xCFD0D2, 0xE2E3E4, 0xFFFFFF],
    [0x6D450A, 0x3B2313, 0x5C5435, 0xCAAD68, 0xDBD8C6, 0xEDEBE2],
    [0x2A5072, 0x3E3E40, 0x58585A, 0x6D6E71, 0x818285, 0x939598],
    [0x2E3192, 0x1C155E, 0x124C7A, 0x7693AF, 0x92B4D7, 0xC8D9EB],
    [0x31ADC2, 0x203F4B, 0x3A6071, 0x2775A0, 0x8ED0DC, 0xC6E7ED],
    [0xED1D2F, 0x660004, 0x932329, 0xCA5053, 0xDB9796, 0xEDCBCA],
    [0x068149, 0x587D47, 0x748F4F, 0x9ABC66, 0xC3D9A5, 0xE1ECD2],
    [0x662D91, 0x360151, 0x4C3469, 0x82669E, 0xB3A3C8, 0xD9D1E3],
    [0xFFF200, 0x8B4325, 0xB07F09, 0xD1AF03, 0xFFF397, 0xFFF9CB],
    [0xF6881F, 0xCB4C23, 0xF47D44, 0xF79457, 0xFBBF96, 0xFDDFCA],
];

const DISTRIBUTIONS: &str = "Wahrscheinlichkeitsverteilung";
const STATISTICS: &str = "Statistik";
const VECTOR_MATRIX: &str = "Vektor und Matrix";

/// Functions by Mathcad's categories, with the number of places its menus insert: four for those that
/// take any number of arguments.
#[rustfmt::skip]
const FUNCTIONS: [(&str, &[(&str, usize)]); 14] = [
    ("Abschneiden von Stellen und Abrunden", &[("ceil", 1), ("floor", 1), ("round", 2), ("trunc", 1)]),
    ("Hyperbolisch", &[("acosh", 1), ("asinh", 1), ("atanh", 1), ("cosh", 1), ("sinh", 1), ("tanh", 1)]),
    ("Komplexe Zahlen", &[("abs", 1), ("arg", 1), ("conj", 1), ("Im", 1), ("Re", 1)]),
    ("Kurvenanpassung und -glättung", &[("intercept", 2), ("slope", 2)]),
    ("Logarithmus und Exponential", &[("exp", 1), ("ln", 1), ("log", 2)]),
    ("Sortieren", &[("csort", 2), ("reverse", 1), ("rsort", 2), ("sort", 1)]),
    ("Spezial", &[("erf", 1), ("erfc", 1), ("Γ", 1)]),
    (STATISTICS, &[("corr", 2), ("cvar", 2), ("gmean", 4), ("hmean", 4), ("mean", 4), ("median", 4), ("stdev", 4), ("Stdev", 4), ("var", 4), ("Var", 4)]),
    ("Stückweise stetige Funktionen", &[("sign", 1), ("δ", 2), ("Φ", 1)]),
    ("Trigonometrie", &[("acos", 1), ("acot", 1), ("asin", 1), ("atan", 1), ("cos", 1), ("cot", 1), ("csc", 1), ("sec", 1), ("sin", 1), ("tan", 1)]),
    (VECTOR_MATRIX, &[("augment", 4), ("cols", 1), ("cond1", 1), ("cond2", 1), ("conde", 1), ("condi", 1), ("det", 1), ("diag", 1), ("eigenvals", 1), ("eigenvec", 2), ("eigenvecs", 1), ("identity", 1), ("last", 1), ("length", 1), ("lsolve", 2), ("lu", 1), ("max", 4), ("min", 4), ("norm1", 1), ("norm2", 1), ("norme", 1), ("normi", 1), ("rank", 1), ("rows", 1), ("rref", 1), ("stack", 4), ("submatrix", 5), ("tr", 1)]),
    ("Wahrscheinlichkeitsdichte", &[("dbinom", 3), ("dchisq", 2), ("dexp", 2), ("dF", 3), ("dgeom", 2), ("dhypergeom", 4), ("dnbinom", 3), ("dnorm", 3), ("dpois", 2), ("dt", 2), ("dunif", 3)]),
    (DISTRIBUTIONS, &[("pbinom", 3), ("pchisq", 2), ("pexp", 2), ("pF", 3), ("pgeom", 2), ("phypergeom", 4), ("pnbinom", 3), ("pnorm", 3), ("ppois", 2), ("pt", 2), ("punif", 3), ("qbinom", 3), ("qchisq", 2), ("qexp", 2), ("qF", 3), ("qgeom", 2), ("qhypergeom", 4), ("qnbinom", 3), ("qnorm", 3), ("qpois", 2), ("qt", 2), ("qunif", 3)]),
    ("Zahlentheorie/Kombinatorik", &[("combin", 2), ("gcd", 4), ("lcm", 4), ("mod", 2), ("permut", 2)]),
];

const KEYWORDS: [&str; 18] = [
    "assume",
    "coeffs",
    "collect",
    "expand",
    "explicit",
    "factor",
    "float",
    "fourier",
    "invfourier",
    "invlaplace",
    "invztrans",
    "laplace",
    "parfrac",
    "series",
    "simplify",
    "solve",
    "substitute",
    "ztrans",
];

#[rustfmt::skip]
const SYMBOLS: [(&str, &[&str]); 4] = [
    ("Griechischer Großbuchstabe", &["Α", "Β", "Γ", "Δ", "Ε", "Ζ", "Η", "Θ", "Ι", "Κ", "Λ", "Μ", "Ν", "Ξ", "Ο", "Π", "Ρ", "Σ", "Τ", "Υ", "Φ", "Χ", "Ψ", "Ω"]),
    ("Griechischer Kleinbuchstabe", &["α", "β", "γ", "δ", "ε", "ζ", "η", "θ", "ι", "κ", "λ", "μ", "ν", "ξ", "ο", "π", "ρ", "σ", "τ", "υ", "φ", "ϕ", "χ", "ψ", "ω"]),
    ("Rechensymbole", &["°", "∞"]),
    ("Geldsymbole", &["€"]),
];

pub(super) const STYLES: [(NumberStyle, &str); 5] = [
    (NumberStyle::General, "5·10⁴ (Allgemein)"),
    (NumberStyle::Decimal, "50000 (Dezimal)"),
    (NumberStyle::Scientific, "5·10⁴ (Wissenschaftlich)"),
    (NumberStyle::Engineering, "50·10³ (Ingenieurtechnisch)"),
    (NumberStyle::Percent, "5000000 % (Prozent)"),
];

/// A section of a menu: its title, and what is in it.
pub(super) type Section = (&'static str, Vec<(Face, Tool)>);

/// Upright letters or signs.
fn sign(s: &str) -> Face {
    Face::Math(Expr::Id { name: Ident::new(s), label: Some(Label::Function), contextual: true })
}

fn functions(category: &'static str) -> Section {
    let all = FUNCTIONS.iter().find(|(n, _)| *n == category).map_or(&[][..], |(_, f)| f);
    let entry =
        |(n, places): &(&'static str, usize)| (sign(n), Tool::Math(Command::Function(n, *places)));
    (category, all.iter().map(entry).collect())
}

fn matrix_operators() -> Vec<(Face, Tool)> {
    let m = || Expr::id("M");
    let of = |op, args: Vec<Expr>| Face::Math(Expr::apply(op, args));
    vec![
        (
            Face::Math(Expr::Id {
                name: Ident::with_sub("M", "i"),
                label: None,
                contextual: false,
            }),
            Tool::Math(Command::Index),
        ),
        (of(Op::Column, vec![m(), Expr::id("i")]), Tool::Math(Command::MatrixColumn)),
        (of(Op::Row, vec![m(), Expr::id("i")]), Tool::Math(Command::MatrixRow)),
        (of(Op::Transpose, vec![m()]), Tool::Math(Command::Transpose)),
        (of(Op::Vectorize, vec![Expr::id("V")]), Tool::Math(Command::Vectorize)),
    ]
}

/// What a menu holds, in Mathcad's order and without what Hypatia does not have.
pub(super) fn sections(menu: Menu) -> Vec<Section> {
    use Command::{Char, Conjugate, Infix, Not, Prime, Symbolic, Template};
    let of = |op, args: Vec<Expr>| Face::Math(Expr::apply(op, args));
    let x = || Expr::id("x");
    let math = |c: Command| Tool::Math(c);
    let fraction = |a: &str, b: &str| {
        let up = |s: &str| match sign(s) {
            Face::Math(e) => e,
            Face::Icon(_) | Face::Color(_) => Expr::Placeholder,
        };
        Face::Math(Expr::apply(Op::Div, [up(a), up(b)]))
    };
    let arrow = || (sign("→"), math(Symbolic));
    let limit = || (sign("lim"), math(Template(Op::Limit(Side::Both))));
    match menu {
        Menu::Operators => {
            let range = |from| of(Op::Range, vec![from, Expr::id("n")]);
            let mut matrix = matrix_operators();
            matrix.insert(0, (Face::Icon("matrix"), math(Command::Matrix)));
            matrix.insert(0, (of(Op::Norm, vec![x()]), math(Command::Norm)));
            matrix.push((range(Expr::real("1")), math(Infix(Op::Range))));
            matrix.push((
                range(Expr::Sequence(vec![Expr::real("1"), Expr::real("3")])),
                math(Char(',')),
            ));
            vec![
                (
                    "Algebra",
                    vec![
                        (sign("+"), math(Char('+'))),
                        (sign("−"), math(Char('-'))),
                        (sign("⋅"), math(Char('*'))),
                        (sign("÷"), math(Infix(Op::InlineDiv))),
                        (sign("/"), math(Char('/'))),
                        (of(Op::Pow, vec![x(), Expr::id("y")]), math(Char('^'))),
                        (of(Op::Sqrt, vec![x()]), math(Char('\\'))),
                        (of(Op::Abs, vec![x()]), math(Char('|'))),
                        (of(Op::Factorial, vec![x()]), math(Char('!'))),
                        (sign("%"), math(Char('%'))),
                        (sign("()"), math(Char('('))),
                        (sign(","), math(Command::Comma)),
                    ],
                ),
                (
                    "Analysis",
                    vec![
                        (fraction("d", "dx"), math(Template(Op::Derivative))),
                        (sign("∫"), math(Template(Op::Integral))),
                        limit(),
                        (fraction("∂", "∂x"), math(Template(Op::PartDerivative))),
                        (of(Op::FunctionDerivative, vec![x()]), math(Prime)),
                        (sign("∏"), math(Template(Op::Product))),
                        (sign("∑"), math(Template(Op::Summation))),
                    ],
                ),
                (
                    "Definition und Auswertung",
                    vec![
                        (sign(":="), math(Char(':'))),
                        (sign("="), math(Char('='))),
                        (sign("≡"), math(Command::Global)),
                        arrow(),
                    ],
                ),
                ("Ingenieurtechnisch", vec![(of(Op::Conjugate, vec![x()]), math(Conjugate))]),
                ("Vektor und Matrix", matrix),
                (
                    "Vergleich",
                    vec![
                        (Face::Math(Expr::apply(Op::Equal, [x(), Expr::id("y")])), {
                            math(Infix(Op::Equal))
                        }),
                        (sign("⊕"), math(Infix(Op::Xor))),
                        (sign(">"), math(Infix(Op::Greater))),
                        (sign("≥"), math(Infix(Op::GreaterOrEqual))),
                        (sign("<"), math(Infix(Op::Less))),
                        (sign("≤"), math(Infix(Op::LessOrEqual))),
                        (sign("∧"), math(Infix(Op::And))),
                        (sign("¬"), math(Not)),
                        (sign("∨"), math(Infix(Op::Or))),
                        (sign("≠"), math(Infix(Op::NotEqual))),
                    ],
                ),
            ]
        }
        Menu::Symbols => {
            let entry = |s: &&'static str| (sign(s), Tool::Name(s));
            SYMBOLS.iter().map(|(n, all)| (*n, all.iter().map(entry).collect())).collect()
        }
        Menu::Constants => {
            vec![("Rechnen", ["∞", "e", "π"].map(|s| (sign(s), Tool::Name(s))).into())]
        }
        Menu::Symbolic => {
            let word = |k: &'static str| (sign(k), math(Command::Keyword(k)));
            vec![
                ("Operatoren", vec![limit(), arrow()]),
                ("Schlüsselwörter", KEYWORDS.map(word).into()),
                ("Modifikatoren", vec![(sign("real"), math(Command::Name("real")))]),
            ]
        }
        Menu::Distributions => vec![functions(DISTRIBUTIONS)],
        Menu::Statistics => vec![functions(STATISTICS)],
        Menu::VectorMatrix => {
            // Mathcad has this one only among all functions.
            let (title, mut all) = functions(VECTOR_MATRIX);
            all.retain(|(_, t)| !matches!(t, Tool::Math(Command::Function("lu", _))));
            vec![(title, all)]
        }
        Menu::AllFunctions => FUNCTIONS.iter().map(|(n, _)| functions(n)).collect(),
        Menu::MatrixOperators => vec![("Vektor-/Matrixoperatoren", matrix_operators())],
        _ => vec![],
    }
}

/// The entries of a menu for plots, with Mathcad's names.
pub(super) fn plot_entries(menu: Menu) -> Vec<(&'static str, Tool)> {
    if menu == Menu::Markers {
        return vec![
            ("Vertikale Markierung hinzufügen", Tool::AddMarker(true)),
            ("Horizontale Markierung hinzufügen", Tool::AddMarker(false)),
            ("Markierung löschen", Tool::RemoveMarker),
        ];
    }
    vec![
        ("Logarithmische Skalierung", Tool::LogAxis),
        ("Achsen kreuzen an 0,0", Tool::CrossAtZero),
        ("Teilstriche", Tool::Ticks),
        ("Teilstrichwerte", Tool::TickLabels),
        ("Achsenausdrücke", Tool::AxisNames),
    ]
}

/// The entries of a menu for headers and footers, in Mathcad's order.
pub(super) fn auto_entries(menu: Menu) -> Vec<(&'static str, Tool)> {
    let list = |forms: &[(&'static str, &'static str)], kind: fn(usize) -> AutoKind, remove| {
        let forms = forms.iter().enumerate().map(|(i, (_, label))| (*label, Tool::Auto(kind(i))));
        forms.chain([(remove, Tool::RemoveAuto(kind(0)))]).collect()
    };
    match menu {
        Menu::PageNumber => list(&PAGE_NUMBERS, AutoKind::PageNumber, "Seitenzahl entfernen"),
        Menu::SavedDate => list(&DATES, AutoKind::DateSaved, "Speicherdatum entfernen"),
        Menu::FileName => {
            vec![("Name", Tool::Auto(AutoKind::FileName)), ("Pfad", Tool::Auto(AutoKind::FilePath))]
        }
        _ => vec![],
    }
}

/// A line weight in a list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Weight(pub f64);

impl std::fmt::Display for Weight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.to_string().replace('.', ","))
    }
}

/// Decimal places in a list, as in Mathcad: `0.577 (3)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Places(pub u32);

impl std::fmt::Display for Places {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:.*} ({})", self.0 as usize, std::f64::consts::EULER_GAMMA, self.0)
    }
}

/// The words on a button that opens a menu. A small ▼, as ▾ is in none of the fonts that come with Hypatia.
pub(super) fn opens(label: &str, size: f32) -> iced::widget::text::Rich<'static, (), Msg> {
    let words = iced::widget::span(format!("{label} ")).size(size);
    iced::widget::rich_text([words, iced::widget::span("▼").size(size * 0.6)]).size(size)
}

pub(super) fn symbol_name(s: Symbol) -> &'static str {
    match s {
        Symbol::None => "kein Symbol",
        Symbol::X => "× Kreuz",
        Symbol::Plus => "+ Plus",
        Symbol::Point => "● Punkt",
        Symbol::FilledRectangle => "■ Quadrat",
        Symbol::FilledRhombus => "◆ Raute",
        Symbol::FilledTriangle => "▲ Dreieck",
        Symbol::FilledStar => "★ Stern",
        Symbol::Circle => "○ Kreis",
        Symbol::Rectangle => "□ Quadrat, leer",
        Symbol::Rhombus => "◇ Raute, leer",
        Symbol::Triangle => "△ Dreieck, leer",
        Symbol::Star => "☆ Stern, leer",
    }
}

pub(super) fn line_name(l: LineStyle) -> &'static str {
    match l {
        LineStyle::None => "keine Linie",
        LineStyle::Solid => "durchgezogen",
        LineStyle::Dot => "gepunktet",
        LineStyle::Dash => "gestrichelt",
        LineStyle::DashDot => "Strich-Punkt",
        LineStyle::DashDotDot => "Strich-Punkt-Punkt",
    }
}

/// Buttons without a frame until the mouse is over them.
pub(super) fn flat(open: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let over = open || matches!(status, button::Status::Hovered | button::Status::Pressed);
        let ink = if status == button::Status::Disabled { 0.62 } else { 0.1 };
        button::Style {
            background: over.then(|| Color::from_rgb(0.83, 0.89, 0.96).into()),
            text_color: Color::from_rgb(ink, ink, ink),
            border: iced::border::rounded(3),
            ..Default::default()
        }
    }
}

/// The groups of a tab from left to right. Every width is fixed, so that a menu can open under its
/// button.
struct Groups<'a> {
    app: &'a App,
    row: iced::widget::Row<'static, Msg>,
    x: f32,
    /// How far the group being built reaches so far.
    inside: f32,
    /// Where the open menu belongs.
    menu_at: (f32, f32),
    /// The letters of the buttons, `' '` for those without one.
    tips: Vec<Tip>,
    /// Which groups are shown; the others have no room.
    shown: std::ops::Range<usize>,
    /// Where the letters of the group being built begin.
    letters: usize,
    /// How wide each group is, also those left out.
    widths: Vec<f32>,
}

/// Where the groups begin, under the tabs.
const GROUPS: f32 = 26.0;
const GAP: f32 = 13.0;
/// The buttons for the groups that have no room.
const ARROW: f32 = 18.0;

impl<'a> Groups<'a> {
    fn new(app: &'a App, shown: std::ops::Range<usize>) -> Self {
        let x = 6.0 + if shown.start > 0 { ARROW } else { 0.0 };
        let (row, tips, widths) = (row![], vec![], vec![]);
        Self { app, row, x, inside: 0.0, menu_at: (0.0, 0.0), tips, shown, letters: 0, widths }
    }

    /// `build` puts the items in and gives their width.
    fn group(&mut self, name: &'static str, items: Vec<(f32, Element<'static, Msg>)>) {
        let width: f32 = items.iter().map(|(w, _)| w).sum();
        let body = items.into_iter().fold(row![], |r, (w, e)| r.push(container(e).width(w)));
        let body = container(body).height(52);
        let title = container(text(name).size(10).color(Color::from_rgb(0.35, 0.38, 0.42)))
            .center_x(width)
            .height(14);
        let line = container(Space::new()).width(1).height(60).style(|_| container::Style {
            background: Some(Color::from_rgb(0.8, 0.82, 0.85).into()),
            ..Default::default()
        });
        self.inside = 0.0;
        self.widths.push(width + GAP);
        let shown = self.shown.contains(&(self.widths.len() - 1));
        // Letters of what is not seen are not drawn over other things, but still work.
        self.tips[self.letters..].iter_mut().for_each(|t| t.seen = shown);
        self.letters = self.tips.len();
        if !shown {
            return;
        }
        let row = std::mem::replace(&mut self.row, row![]);
        let gap = || Space::new().width((GAP - 1.0) / 2.0);
        self.row = row.push(column![body, title]).push(gap()).push(line).push(gap());
        self.x += width + GAP;
    }

    fn face(&self, icon: &Face, size: f32, on: bool) -> Element<'static, Msg> {
        self.app.face(icon, size, on)
    }

    /// A letter for what is at this height, `w` wide, at the end of the group so far. `show`: where
    /// it is drawn, from the left end and the top, so that it leaves the label free.
    fn tip(&mut self, letter: char, w: f32, y: f32, show: (f32, f32), msg: Msg, on: bool) {
        let left = self.x + self.inside;
        let at = Point::new(left + w / 2.0, GROUPS + y);
        let show = Point::new(left + show.0, GROUPS + show.1);
        self.tips.push(Tip { letter, at, show, msg, on, seen: true });
    }

    /// Picture above the label, over the full height.
    fn big(
        &mut self,
        icon: Face,
        label: &'static str,
        w: f32,
        tool: Tool,
        letter: char,
    ) -> (f32, Element<'static, Msg>) {
        let on = self.app.enabled(&tool);
        self.tip(letter, w, 26.0, (w / 2.0 - 1.0, 56.0), Msg::Tool(tool.clone()), on);
        self.inside += w;
        let face = container(self.face(&icon, 24.0, on)).center_y(25);
        let label = text(label).size(11).line_height(1.0).align_x(Center);
        let body = column![face, label].align_x(Center).width(Fill);
        let pressed = matches!(tool, Tool::Zone(z) if z == self.app.sheet.zone().0);
        let b = button(body).padding([1, 1]).width(w - 2.0).height(51).style(flat(pressed));
        (w, b.on_press_maybe(on.then_some(Msg::Tool(tool))).into())
    }

    /// The same, opening a menu.
    fn opens(
        &mut self,
        icon: Face,
        label: &'static str,
        w: f32,
        menu: Menu,
        letter: char,
    ) -> (f32, Element<'static, Msg>) {
        let open = self.app.menu == Some(menu);
        let zones = matches!(menu, Menu::PageNumber | Menu::SavedDate | Menu::FileName);
        let on = !zones || self.app.sheet.zone().0 != Zone::Sheet;
        if open {
            self.menu_at = (self.x + self.inside, RIBBON - 2.0);
        }
        self.tip(letter, w, 26.0, (w / 2.0 - 1.0, 56.0), Msg::Menu(Some(menu)), on);
        self.inside += w;
        let face = container(self.face(&icon, 24.0, on)).center_y(25);
        let label = opens(label, 11.0).line_height(1.0).align_x(Center);
        let body = column![face, label].align_x(Center).width(Fill);
        let b = button(body).padding([1, 1]).width(w - 2.0).height(51).style(flat(open));
        (w, b.on_press_maybe(on.then_some(Msg::Menu((!open).then_some(menu)))).into())
    }

    /// A field with what holds now, opening the list to choose from. `y`: how far down it is.
    fn field(
        &mut self,
        now: String,
        w: f32,
        y: f32,
        menu: Menu,
        letter: char,
    ) -> Element<'static, Msg> {
        let open = self.app.menu == Some(menu);
        if open {
            self.menu_at = (self.x + self.inside, GROUPS + y + 24.0);
        }
        self.tip(letter, w, y + 11.0, (w - 11.0, y + 11.0), Msg::Menu(Some(menu)), true);
        let body =
            row![text(now).size(12).width(Fill).wrapping(text::Wrapping::None), text("▼").size(7)];
        let b = button(body.align_y(Center)).padding([0, 6]).width(w - 3.0).height(22);
        let b = b.on_press(Msg::Menu((!open).then_some(menu)));
        // White like the fields of the search.
        b.style(move |_, status| {
            let blue = open || status != button::Status::Active;
            let c = if blue { (0.2, 0.42, 0.75) } else { (0.72, 0.75, 0.79) };
            button::Style {
                background: Some(Color::WHITE.into()),
                text_color: Color::from_rgb(0.1, 0.1, 0.1),
                border: iced::border::color(Color::from_rgb(c.0, c.1, c.2)).width(1.0).rounded(2),
                ..Default::default()
            }
        })
        .into()
    }

    /// Up to three lines with a small picture each.
    fn stack(
        &mut self,
        w: f32,
        lines: Vec<(&'static str, &'static str, Tool, char)>,
    ) -> (f32, Element<'static, Msg>) {
        let mut y = 8.0;
        for (_, _, tool, letter) in &lines {
            let on = self.app.enabled(tool);
            self.tip(*letter, w, y, (10.0, y), Msg::Tool(tool.clone()), on);
            y += 17.0;
        }
        self.inside += w;
        let line = |(icon, label, tool, _): (&'static str, &'static str, Tool, char)| {
            let on = self.app.enabled(&tool);
            let body = row![self.face(&Face::Icon(icon), 14.0, on), text(label).size(11)]
                .spacing(4)
                .align_y(Center);
            let b = button(body).padding([0, 3]).width(w - 2.0).height(17).style(flat(false));
            Element::from(b.on_press_maybe(on.then_some(Msg::Tool(tool))))
        };
        (w, lines.into_iter().fold(column![], |c, l| c.push(line(l))).into())
    }
}

impl App {
    /// A picture for a button, drawn for the screen's resolution.
    pub(super) fn face(&self, face: &Face, size: f32, on: bool) -> Element<'static, Msg> {
        if let Face::Color(c) = face {
            let (r, g, b) = hypatia_render::rgb(c);
            let field = container(Space::new()).width(size + 8.0).height(size - 6.0);
            return field
                .style(move |_| container::Style {
                    background: Some(Color::from_rgb8(r, g, b).into()),
                    border: iced::border::color(Color::from_rgb(0.5, 0.5, 0.5)).width(1.0),
                    ..Default::default()
                })
                .into();
        }
        let mut icons = self.icons.borrow_mut();
        if icons.0 != self.dpi {
            *icons = (self.dpi, std::collections::HashMap::new());
        }
        let (handle, w, h) = icons
            .1
            .entry(format!("{size} {face:?}"))
            .or_insert_with(|| {
                let p = match face {
                    Face::Icon(n) => hypatia_render::icon(n, (size * self.dpi).round() as u32),
                    Face::Color(_) => None,
                    Face::Math(e) => {
                        // Fractions are as high as other pictures.
                        let high = matches!(e, Expr::Apply { op: Op::Div, .. });
                        let size = size * if high { 0.44 } else { 0.7 };
                        let b = hypatia_layout::math(e, &Shown::default(), size);
                        hypatia_render::block(&b, 1.0, self.dpi)
                    }
                };
                match p {
                    Some(p) => {
                        let (w, h) = (p.width(), p.height());
                        let rgba = hypatia_render::rgba(&p);
                        (image::Handle::from_rgba(w, h, rgba), w as f32, h as f32)
                    }
                    None => (image::Handle::from_rgba(1, 1, vec![0; 4]), 1.0, 1.0),
                }
            })
            .clone();
        let opacity = if on { 1.0 } else { 0.35_f32 };
        image(handle).width(w / self.dpi).height(h / self.dpi).opacity(opacity).into()
    }

    /// Whether a button does something now; else it is grey.
    pub(super) fn enabled(&self, t: &Tool) -> bool {
        let editing = self.editing.is_some();
        let empty = self.crosshair.is_some() && !editing && self.writing.is_none();
        let part = self.editing.as_ref().is_some_and(|e| e.editor.selection().is_some());
        let in_zone = self.sheet.zone().0 != Zone::Sheet;
        match t {
            Tool::Math(Command::Cells(_)) => {
                self.editing.as_ref().is_some_and(|e| e.editor.in_matrix_cell())
            }
            Tool::Math(Command::Subscript) => editing,
            // As in Mathcad. In a text they begin a formula.
            Tool::Math(Command::Function(..) | Command::Keyword(_)) => {
                (editing || empty || self.writing.is_some()) && !part
            }
            Tool::Math(_) => editing || empty || self.writing.is_some(),
            Tool::Name(_) => editing || empty || self.writing.is_some(),
            Tool::Text | Tool::Picture => empty,
            // As in Mathcad.
            Tool::TextBlock | Tool::Plot | Tool::BlankLine(_) => empty && !in_zone,
            Tool::Zone(_) => true,
            Tool::Auto(k) => {
                in_zone && (empty || self.framed.is_some() || self.sheet.auto_like(*k).is_some())
            }
            Tool::RemoveAuto(k) => in_zone && self.sheet.auto_like(*k).is_some(),
            Tool::DeleteRegion => {
                editing
                    || self.writing.is_some()
                    || self.framed.is_some()
                    || !self.selected.is_empty()
            }
            Tool::Cut | Tool::Copy => {
                part || self.writing.as_ref().is_some_and(|w| !w.editor.range().is_empty())
                    || !self.selected.is_empty()
            }
            Tool::Paste => {
                // What other programs have copied is only asked for when it is needed.
                let some = self.clipboard.is_some() || self.system.is_some();
                some && (editing || empty || self.writing.is_some())
            }
            Tool::Redo => {
                !self.future.is_empty()
                    || self.editing.as_ref().is_some_and(|e| e.editor.can_redo())
                    || self.writing.as_ref().is_some_and(|w| w.editor.can_redo())
            }
            Tool::AddTrace | Tool::RemoveTrace | Tool::Symbol(_) | Tool::Points(_) => {
                self.current_name().is_some()
            }
            Tool::Line(_) | Tool::Weight(_) | Tool::Color(_) => self.current_style().is_some(),
            Tool::RemoveMarker => self.current_marker().is_some(),
            Tool::AddMarker(_)
            | Tool::LogAxis
            | Tool::Ticks
            | Tool::TickLabels
            | Tool::AxisNames => self.current_axis().is_some(),
            // Only a file from Mathcad has axes that cross elsewhere.
            Tool::CrossAtZero => self.is_on(t) == Some(false),
            Tool::Style(_) | Tool::Precision(_) | Tool::TrailingZeros => {
                self.format_now().is_some()
            }
            Tool::ClearFormat => {
                let axis = self.current_axis().and_then(|(r, x)| Some(self.sheet.plot(r)?.axis(x)));
                axis.is_some_and(|a| a.format.is_some())
                    || self
                        .formatted()
                        .is_some_and(|r| r.iter().any(|i| self.own_format(*i).is_some()))
            }
            Tool::New
            | Tool::Open
            | Tool::Save
            | Tool::SaveAs
            | Tool::Pdf
            | Tool::Print
            | Tool::Undo => true,
        }
    }

    /// Whether something that can be switched on and off in a plot is on.
    pub(super) fn is_on(&self, t: &Tool) -> Option<bool> {
        let (region, x_axis) = self.current_axis()?;
        let p = self.sheet.plot(region)?;
        let a = p.axis(x_axis);
        Some(match t {
            Tool::LogAxis => a.log,
            Tool::Ticks => !a.no_ticks,
            Tool::TickLabels => !a.no_labels,
            Tool::CrossAtZero => p.x.crosses.is_none() && p.y.crosses.is_none(),
            Tool::AxisNames => !p.no_names,
            _ => return None,
        })
    }

    /// Switch something in the plot the cursor is in.
    fn switch(&mut self, t: &Tool) {
        let (Some((region, x_axis)), Some(on)) = (self.current_axis(), self.is_on(t)) else {
            return;
        };
        self.change_plot(region, |p| match t {
            Tool::LogAxis => p.set_log(x_axis, !on),
            Tool::Ticks => p.axis_mut(x_axis).no_ticks = on,
            Tool::TickLabels => p.axis_mut(x_axis).no_labels = on,
            Tool::CrossAtZero => (p.x.crosses, p.y.crosses) = (None, None),
            Tool::AxisNames => p.no_names = on,
            _ => {}
        });
        self.typing_is_a_new_step();
    }

    /// The letters of the tabs and of the status bar.
    pub(super) fn tab_tips(&self) -> Vec<Tip> {
        let mut x = 6.0;
        let mut all = vec![];
        for (tab, _, w, letter) in self.tabs() {
            let at = Point::new(x + w / 2.0, 13.0);
            let show = Point::new(at.x, 27.0);
            all.push(Tip { letter, at, show, msg: Msg::Tab(tab), on: true, seen: true });
            x += w + 2.0;
        }
        let (w, low) = (self.view.width, self.view.height - super::BAR / 2.0);
        let high = self.view.height - self.bar_height() + super::BAR / 2.0;
        let (options, find) = self.search_places();
        let bar = [
            ('S', find, high, Msg::FocusField(super::bar::FIND)),
            ('X', options + 38.0, high, Msg::Menu(Some(Menu::Search))),
            ('-', w - 82.0 - self.slider_width(), low, Msg::Zoom(-1.0)),
            ('+', w - 16.0, low, Msg::Zoom(1.0)),
        ];
        let bar = bar.map(|(letter, x, y, msg)| {
            let at = Point::new(x, y);
            Tip { letter, at, show: Point::new(x, y - 12.0), msg, on: true, seen: true }
        });
        all.extend(bar);
        all
    }

    /// The groups of the open tab; only some of them are shown.
    fn groups(&self, shown: std::ops::Range<usize>) -> Groups<'_> {
        let mut g = Groups::new(self, shown);
        match self.tab {
            Tab::Math => math_tab(&mut g),
            Tab::Functions => functions_tab(&mut g),
            Tab::Matrices => matrices_tab(&mut g),
            Tab::Plots => self.plots_tab(&mut g),
            Tab::Format => self.format_tab(&mut g),
            Tab::Document => document_tab(&mut g),
        }
        g
    }

    /// The tabs with their widths; in a narrow window with short names.
    fn tabs(&self) -> [(Tab, &'static str, f32, char); 6] {
        if self.view.width >= TABS.iter().map(|t| t.2 + 2.0).sum::<f32>() + 10.0 {
            return TABS;
        }
        let short = ["Rechnen", "Funktionen", "Matrizen", "Diagramme", "Format", "Dokument"];
        let widths = [58.0, 74.0, 60.0, 72.0, 52.0, 68.0];
        let mut tabs = TABS;
        for (tab, (name, w)) in tabs.iter_mut().zip(short.into_iter().zip(widths)) {
            (tab.1, tab.2) = (name, w);
        }
        tabs
    }

    /// The groups that are shown: from the one the user went to, as many as have room. Never some
    /// further on while there is room for all behind them.
    fn shown_groups(&self, widths: &[f32]) -> std::ops::Range<usize> {
        let all = widths.len();
        let long = |r: std::ops::Range<usize>| widths[r].iter().sum::<f32>() - GAP;
        let room = self.view.width - 12.0;
        if long(0..all) <= room {
            return 0..all;
        }
        let last = (1..all).find(|i| long(*i..all) <= room - ARROW).unwrap_or(all - 1);
        let first = self.group.min(last);
        if first == last {
            return first..all;
        }
        let room = room - ARROW - if first > 0 { ARROW } else { 0.0 };
        let end = (first + 1..all).rev().find(|e| long(first..*e) <= room);
        first..end.unwrap_or(first + 1)
    }

    /// Show groups further on, or back.
    pub(super) fn turn_groups(&mut self, by: i32) {
        let widths = self.groups(0..0).widths;
        self.group = self.shown_groups(&widths).start.saturating_add_signed(by as isize);
        self.group = self.shown_groups(&widths).start;
        self.menu = None;
    }

    /// The ribbon, where the open menu belongs, and the letters of the buttons.
    pub(super) fn ribbon_view(&self) -> (Element<'_, Msg>, (f32, f32), Vec<Tip>) {
        let tabs = self.tabs().into_iter().fold(row![].spacing(2), |r, (tab, name, w, _)| {
            let own = tab == self.tab;
            let name = text(name).size(12).width(Fill).align_x(Center);
            let b = button(name.wrapping(text::Wrapping::None)).padding([3, 2]);
            r.push(b.width(w).on_press(Msg::Tab(tab)).style(flat(own)))
        });
        let shown = self.shown_groups(&self.groups(0..0).widths);
        let g = self.groups(shown.clone());
        let (before, more) = (shown.start > 0, shown.end < g.widths.len());
        let (at, tips) = (g.menu_at, g.tips);
        let arrow = |sign: &'static str, by: i32| {
            button(container(text(sign).size(8)).center(Fill))
                .padding(0)
                .width(ARROW - 3.0)
                .height(66)
                .on_press(Msg::Groups(by))
                .style(flat(true))
        };
        let mut line = row![];
        if before {
            line = line.push(container(arrow("◀", -1)).width(ARROW));
        }
        line = line.push(container(g.row).width(Fill).clip(true));
        if more {
            line = line.push(container(arrow("▶", 1)).width(ARROW).align_x(iced::Right));
        }
        let line = iced::widget::mouse_area(container(line).padding([2, 0])).on_scroll(|d| {
            let (mouse::ScrollDelta::Lines { x, y } | mouse::ScrollDelta::Pixels { x, y }) = d;
            Msg::Groups(if x + y > 0.0 { -1 } else { 1 })
        });
        let ribbon = container(column![tabs, line])
            .width(Fill)
            .height(RIBBON)
            .padding([2, 6])
            .clip(true)
            .style(|_| container::Style {
                background: Some(Color::from_rgb(0.95, 0.95, 0.96).into()),
                text_color: Some(Color::from_rgb(0.1, 0.1, 0.1)),
                ..Default::default()
            });
        (ribbon.into(), at, tips)
    }

    /// The groups of the tab "Diagramme". What needs a curve is there only with the cursor in a plot.
    fn plots_tab(&self, g: &mut Groups<'_>) {
        let traces = vec![
            g.big(Face::Icon("plot"), "Diagramm\neinfügen", 66.0, Tool::Plot, '0'),
            g.big(Face::Icon("add-trace"), "Spur\nhinzufügen", 70.0, Tool::AddTrace, '2'),
            g.big(Face::Icon("remove-trace"), "Spur\nentfernen", 62.0, Tool::RemoveTrace, '3'),
        ];
        g.group("Spuren", traces);
        let Some(style) = self.current_style() else { return };
        let look = vec![
            in_middle(g, symbol_name(style.symbol).into(), 125.0, Menu::Symbol, 'Y'),
            in_middle(g, line_name(style.line).into(), 135.0, Menu::Line, 'L'),
            in_middle(g, Weight(style.weight).to_string(), 62.0, Menu::Weight, 'K'),
        ];
        g.group("Symbol, Linienstil, Spurdicke", look);
        let color = g.opens(Face::Color(style.color.clone()), "Farbe", 58.0, Menu::Colors, 'O');
        g.group("Spurfarbe", vec![color]);
        if let Some(n) = self.points() {
            let field = in_middle(g, n.to_string(), 66.0, Menu::Points, '4');
            g.group("Punkte", vec![field]);
        }
        if self.current_axis().is_some() {
            let lines = vec![
                g.opens(Face::Icon("axes"), "Achsen", 56.0, Menu::Axes, 'X'),
                g.opens(Face::Icon("marker"), "Markierung", 80.0, Menu::Markers, 'M'),
            ];
            g.group("Achsen", lines);
        }
    }

    fn format_tab(&self, g: &mut Groups<'_>) {
        let now = self.format_now();
        let zeros = now.is_some_and(|(_, _, z)| z);
        let lists: Element<'static, Msg> = if let Some((style, places, _)) = now {
            let style = STYLES.iter().find(|(x, _)| *x == style).map_or("", |(_, n)| *n);
            let style = g.field(style.into(), 213.0, 2.0, Menu::Style, 'R');
            let places = g.field(Places(places).to_string(), 213.0, 27.0, Menu::Precision, 'P');
            container(column![style, places].spacing(3)).padding([2, 0]).into()
        } else {
            text("Nur für Formeln mit = und Achsen").size(11).into()
        };
        g.inside += 213.0;
        let mut zero = g.big(sign("0.50"), "Nullen\nam Ende", 62.0, Tool::TrailingZeros, 'Z');
        if zeros {
            let on = container(zero.1).style(|_| container::Style {
                border: Border {
                    color: Color::from_rgb(0.4, 0.6, 0.85),
                    width: 1.0,
                    radius: 3.into(),
                },
                ..Default::default()
            });
            zero.1 = on.into();
        }
        let clear = g.big(Face::Icon("clear"), "Format\nlöschen", 58.0, Tool::ClearFormat, 'C');
        let axis = self.current_axis().map(|(_, x)| if x { "x-Achse" } else { "y-Achse" });
        g.group(axis.unwrap_or("Ergebnisse"), vec![(213.0, lists), zero, clear]);
    }

    /// The formulas whose result format the buttons change: the one with the cursor, or those
    /// selected, by id. An empty list stands for the whole sheet; `None`: there is nothing to format.
    fn formatted(&self) -> Option<Vec<u32>> {
        let id = |r: usize| self.sheet.worksheet.regions.get(r).map(|r| r.id);
        let regions: Vec<u32> = match &self.editing {
            Some(e) => match e.field() {
                Field::Plot(_) => return None,
                Field::Text(id) => vec![id],
                Field::Own => id(e.region).into_iter().collect(),
            },
            None if self.writing.is_some() || self.framed.is_some() => return None,
            None if self.selected.is_empty() => return Some(vec![]),
            None => self.selected.iter().filter_map(|r| id(*r)).collect(),
        };
        let shows = |e: &Expr| match e {
            Expr::Define { rhs, .. } => matches!(**rhs, Expr::Eval { .. }),
            e => matches!(e, Expr::Eval { .. }),
        };
        let with: Vec<_> =
            regions.into_iter().filter(|r| self.math(*r).is_some_and(|m| shows(&m.expr))).collect();
        (!with.is_empty()).then_some(with)
    }

    fn math(&self, id: u32) -> Option<&hypatia_model::Math> {
        match &self.sheet.worksheet.region(id)?.content {
            Content::Math(m) => Some(m),
            _ => None,
        }
    }

    fn own_format(&self, id: u32) -> Option<&hypatia_model::ResultFormat> {
        self.math(id)?.format.as_ref()
    }

    /// Style, decimal places, and whether zeros at the end are shown.
    pub(super) fn format_now(&self) -> Option<(NumberStyle, u32, bool)> {
        let s = &self.sheet.worksheet.settings;
        if let Some((region, x_axis)) = self.current_axis() {
            let f = self.sheet.plot(region)?.axis(x_axis).format.as_ref();
            return Some(f.map_or((NumberStyle::General, s.result_precision, false), |f| {
                (f.style, f.precision.unwrap_or(s.result_precision), f.trailing_zeros)
            }));
        }
        let own = self.formatted()?.first().and_then(|r| self.own_format(*r));
        Some(own.map_or((s.result_style, s.result_precision, s.trailing_zeros), |f| {
            (f.style, f.precision.unwrap_or(s.result_precision), f.trailing_zeros)
        }))
    }

    /// Change the format of results, one step for undo.
    pub(super) fn set_format(&mut self, f: impl Fn(&mut (NumberStyle, u32, bool))) {
        if let (Some((region, x_axis)), Some(mut now)) = (self.current_axis(), self.format_now()) {
            f(&mut now);
            let settings = self.sheet.worksheet.settings.clone();
            self.change_plot(region, |p| {
                let a = p.axis_mut(x_axis);
                a.format = Some(hypatia_mcdx::axis_format(a.format.as_ref(), &settings, now));
            });
            return self.typing_is_a_new_step();
        }
        let Some(targets) = self.formatted() else { return };
        let settings = self.sheet.worksheet.settings.clone();
        let regions = self.sheet.regions();
        if targets.is_empty() {
            let mut now =
                (settings.result_style, settings.result_precision, settings.trailing_zeros);
            f(&mut now);
            let s = &mut self.sheet.worksheet.settings;
            (s.result_style, s.result_precision, s.trailing_zeros) = now;
        }
        for r in targets {
            let old = self.own_format(r).cloned();
            let mut now = old.as_ref().map_or(
                (settings.result_style, settings.result_precision, settings.trailing_zeros),
                |f| (f.style, f.precision.unwrap_or(settings.result_precision), f.trailing_zeros),
            );
            f(&mut now);
            self.put_format(r, Some(hypatia_mcdx::result_format(old.as_ref(), &settings, now)));
        }
        self.reformatted(regions, settings);
    }

    /// "Format löschen": as the rest of the sheet again.
    pub(super) fn clear_format(&mut self) {
        if let Some((region, x_axis)) = self.current_axis() {
            self.change_plot(region, |p| p.axis_mut(x_axis).format = None);
            return self.typing_is_a_new_step();
        }
        let regions = self.sheet.regions();
        for r in self.formatted().unwrap_or_default() {
            self.put_format(r, None);
        }
        self.reformatted(regions, self.sheet.worksheet.settings.clone());
    }

    fn put_format(&mut self, id: u32, f: Option<hypatia_model::ResultFormat>) {
        if let Some(Content::Math(m)) = self.sheet.worksheet.region_mut(id).map(|r| &mut r.content)
        {
            m.format = f;
        }
    }

    fn reformatted(
        &mut self,
        regions: Vec<hypatia_model::Region>,
        settings: hypatia_model::Settings,
    ) {
        if regions == self.sheet.worksheet.regions && settings == self.sheet.worksheet.settings {
            return;
        }
        self.sheet.rebuild();
        let here = self.crosshair.map(super::Focus::Crosshair);
        let focus =
            self.field().or(here).unwrap_or_else(|| super::Focus::Selection(self.selected.clone()));
        self.push_step(regions, focus, Some(settings));
        self.changed = true;
        self.prune();
        self.typing_is_a_new_step();
    }

    /// A button was pressed.
    pub(super) fn tool(&mut self, t: Tool) {
        self.menu = None;
        self.tips = None;
        if !self.enabled(&t) {
            return;
        }
        if self.writing.is_some() && matches!(t, Tool::Math(_) | Tool::Name(_)) {
            self.insert_formula();
        }
        match t {
            Tool::Math(c) => {
                self.edit(vec![c]);
            }
            Tool::Name(n) => {
                self.edit(vec![Command::Name(n)]);
            }
            Tool::Text => self.new_text(false),
            Tool::TextBlock => self.new_text(true),
            Tool::Picture => self.ask_picture(),
            Tool::Plot => self.insert_plot(),
            Tool::DeleteRegion => self.delete_region(),
            Tool::BlankLine(insert) => {
                // Other than with Enter, the crosshair stays (as recorded).
                let here = self.crosshair;
                self.blank_line(insert, false);
                self.crosshair = here;
            }
            Tool::AddTrace => self.add_trace(),
            Tool::RemoveTrace => self.remove_trace(),
            Tool::Symbol(s) => self.style(|t| t.set_symbol(s)),
            Tool::Line(l) => self.style(|t| t.set_line(l)),
            Tool::Weight(w) => self.style(|t| t.weight = w),
            Tool::Points(n) => {
                if let Some((region, x_axis, i)) = self.current_name() {
                    self.change_plot(region, |p| {
                        let traces = p.traces_of(x_axis, i);
                        p.traces[traces].iter_mut().for_each(|t| (t.points, t.data) = (n, None));
                    });
                    self.typing_is_a_new_step();
                }
            }
            Tool::AddMarker(x_axis) => self.add_marker(x_axis),
            Tool::RemoveMarker => self.remove_marker(),
            Tool::LogAxis
            | Tool::Ticks
            | Tool::TickLabels
            | Tool::CrossAtZero
            | Tool::AxisNames => self.switch(&t),
            Tool::Color(c) => self.style(|t| t.color = format!("#FF{c:06X}")),
            Tool::Style(s) => self.set_format(|f| f.0 = s),
            Tool::Precision(p) => self.set_format(|f| f.1 = p),
            Tool::TrailingZeros => {
                let on = self.format_now().is_some_and(|(_, _, z)| z);
                self.set_format(|f| f.2 = !on);
            }
            Tool::ClearFormat => self.clear_format(),
            Tool::New => self.new_window(),
            Tool::Open => self.ask_open = true,
            Tool::Save => self.save(),
            Tool::SaveAs => self.ask_save_as(),
            Tool::Pdf => self.export_pdf(),
            Tool::Print => self.print(),
            Tool::Cut => self.copy(true),
            Tool::Copy => self.copy(false),
            Tool::Paste => self.paste(),
            Tool::Redo => self.redo(),
            Tool::Undo => self.undo(),
            Tool::Zone(z) => self.switch_zone(z),
            Tool::Auto(k) => self.put_auto(k),
            Tool::RemoveAuto(k) => self.remove_auto(k),
        }
    }

    /// "Bereich löschen": also the formula, text or picture the cursor is in.
    pub(super) fn delete_region(&mut self) {
        if self.editing.as_ref().is_some_and(|e| e.host.is_some()) {
            return self.delete_formula();
        }
        let here = (self.editing.as_ref().map(|e| e.region))
            .or(self.writing.as_ref().map(|w| w.region))
            .or(self.framed);
        if let Some(r) = here {
            let left = self.sheet.worksheet.regions.get(r).map(|r| r.frame);
            // Leaving an empty one removes it.
            if self.finish() {
                self.crosshair = left.map(|f| (f.left as f32, f.top as f32));
                return;
            }
            self.selected = vec![r];
        }
        self.delete_selected();
    }
}

/// A field alone in its group, in the middle of the height.
fn in_middle(
    g: &mut Groups<'_>,
    now: String,
    w: f32,
    menu: Menu,
    letter: char,
) -> (f32, Element<'static, Msg>) {
    let field = g.field(now, w, 14.0, menu, letter);
    g.inside += w;
    (w, column![Space::new().height(14), field].into())
}

fn math_tab(g: &mut Groups<'_>) {
    let regions = vec![
        g.stack(
            84.0,
            vec![
                ("text-block", "Textblock", Tool::TextBlock, 'B'),
                ("text", "Textfeld", Tool::Text, 'T'),
                ("picture", "Bild", Tool::Picture, 'I'),
            ],
        ),
        g.big(Face::Icon("delete-region"), "Bereich\nlöschen", 56.0, Tool::DeleteRegion, 'D'),
    ];
    g.group("Bereiche", regions);
    let nth_root = Expr::apply(Op::NthRoot, [Expr::real("3"), Expr::id("x")]);
    let menus = vec![
        g.opens(Face::Math(nth_root), "Operatoren", 82.0, Menu::Operators, 'O'),
        g.opens(sign("β"), "Symbole", 68.0, Menu::Symbols, 'Y'),
        g.opens(sign("π"), "Konstanten", 82.0, Menu::Constants, 'A'),
        g.opens(sign("x→"), "Symbolische\nMathematik", 88.0, Menu::Symbolic, 'W'),
    ];
    g.group("Operatoren und Symbole", menus);
    let sub = Expr::Id { name: Ident::with_sub("a", "2"), label: None, contextual: false };
    let sub = g.big(Face::Math(sub), "Tiefgestellt", 72.0, Tool::Math(Command::Subscript), 'R');
    g.group("Stil", vec![sub]);
    let clipboard = vec![g.stack(
        96.0,
        vec![
            ("cut", "Ausschneiden", Tool::Cut, 'X'),
            ("copy", "Kopieren", Tool::Copy, 'C'),
            ("paste", "Einfügen", Tool::Paste, 'V'),
        ],
    )];
    g.group("Zwischenablage", clipboard);
    let steps = vec![g.stack(
        94.0,
        vec![("undo", "Rückgängig", Tool::Undo, 'Z'), ("redo", "Wiederholen", Tool::Redo, 'N')],
    )];
    g.group("Schritte", steps);
}

fn functions_tab(g: &mut Groups<'_>) {
    let menus = vec![
        g.opens(sign("P(x)"), "Wahrscheinlich-\nkeitsverteilung", 112.0, Menu::Distributions, 'P'),
        g.opens(sign("σ"), "Statistik", 72.0, Menu::Statistics, 'T'),
        g.opens(sign("[⋮]"), "Vektor und\nMatrix", 84.0, Menu::VectorMatrix, 'V'),
        g.opens(sign("f(x)"), "Alle\nFunktionen", 84.0, Menu::AllFunctions, 'F'),
    ];
    g.group("Funktionen", menus);
}

fn matrices_tab(g: &mut Groups<'_>) {
    let menus = vec![
        g.opens(Face::Icon("matrix"), "Matrix\neinfügen", 70.0, Menu::NewMatrix, 'M'),
        g.opens(sign("Mᵢ"), "Vektor-/Matrix-\noperatoren", 100.0, Menu::MatrixOperators, 'O'),
        g.opens(sign("f(M)"), "Vektor-/Matrix-\nfunktionen", 100.0, Menu::VectorMatrix, 'F'),
    ];
    g.group("Matrizen und Tabellen", menus);
    let cells = |c| Tool::Math(Command::Cells(c));
    let buttons = vec![
        g.big(Face::Icon("row-above"), "Oberhalb\neinfügen", 62.0, cells(Cells::RowAbove), 'A'),
        g.big(Face::Icon("row-below"), "Unterhalb\neinfügen", 64.0, cells(Cells::RowBelow), 'B'),
        g.big(Face::Icon("column-left"), "Links\neinfügen", 58.0, cells(Cells::ColumnLeft), 'L'),
        g.big(Face::Icon("column-right"), "Rechts\neinfügen", 58.0, cells(Cells::ColumnRight), 'R'),
        g.big(Face::Icon("delete-row"), "Zeile\nlöschen", 54.0, cells(Cells::DeleteRow), 'W'),
        g.big(
            Face::Icon("delete-column"),
            "Spalte\nlöschen",
            54.0,
            cells(Cells::DeleteColumn),
            'D',
        ),
        g.big(Face::Icon("clear"), "Zelle\nlöschen", 54.0, cells(Cells::Clear), 'C'),
    ];
    g.group("Zeilen und Spalten", buttons);
}

fn document_tab(g: &mut Groups<'_>) {
    let file = vec![
        g.big(Face::Icon("new"), "Neu", 44.0, Tool::New, 'N'),
        g.big(Face::Icon("open"), "Öffnen", 54.0, Tool::Open, 'O'),
        g.big(Face::Icon("save"), "Speichern", 66.0, Tool::Save, 'S'),
        g.big(Face::Icon("save-as"), "Speichern\nunter", 66.0, Tool::SaveAs, 'U'),
        g.big(Face::Icon("pdf"), "PDF", 46.0, Tool::Pdf, 'P'),
        g.big(Face::Icon("print"), "Drucken", 56.0, Tool::Print, 'D'),
    ];
    g.group("Datei", file);
    let regions = vec![g.stack(
        84.0,
        vec![
            ("text-block", "Textblock", Tool::TextBlock, 'B'),
            ("text", "Textfeld", Tool::Text, 'T'),
            ("picture", "Bild", Tool::Picture, 'I'),
        ],
    )];
    g.group("Bereiche", regions);
    let lines = vec![
        g.big(Face::Icon("line-insert"), "Leerzeile\neinfügen", 62.0, Tool::BlankLine(true), 'A'),
        g.big(Face::Icon("line-remove"), "Leerzeile\nentfernen", 62.0, Tool::BlankLine(false), 'R'),
    ];
    g.group("Abstand", lines);
    let zones = vec![
        g.big(Face::Icon("header"), "Kopfzeile", 62.0, Tool::Zone(Zone::Header), 'K'),
        g.big(Face::Icon("footer"), "Fußzeile", 58.0, Tool::Zone(Zone::Footer), 'F'),
        g.opens(Face::Icon("page-number"), "Seitenzahl", 78.0, Menu::PageNumber, 'G'),
        g.opens(Face::Icon("date"), "Speicher-\ndatum", 70.0, Menu::SavedDate, 'M'),
        g.opens(Face::Icon("file"), "Datei", 54.0, Menu::FileName, 'E'),
    ];
    g.group("Kopf- und Fußzeilen", zones);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_function_is_in_one_category() {
        let mut listed: Vec<&str> =
            FUNCTIONS.iter().flat_map(|(_, f)| f.iter().map(|(n, _)| *n)).collect();
        listed.sort_unstable();
        let n = listed.len();
        listed.dedup();
        assert_eq!(listed.len(), n, "listed twice");
        let mut known = hypatia_eval::function_names();
        known.sort_unstable();
        known.dedup();
        assert_eq!(listed, known);
    }

    #[test]
    fn everything_in_the_menus_types_something() {
        use Menu::{AllFunctions, Constants, MatrixOperators, Operators, Symbolic, Symbols};
        for menu in [Operators, Symbols, Constants, Symbolic, MatrixOperators, AllFunctions] {
            for (face, tool) in sections(menu).into_iter().flat_map(|(_, e)| e) {
                let c = match tool {
                    Tool::Math(c) => c,
                    Tool::Name(n) => Command::Name(n),
                    t => panic!("{t:?}"),
                };
                // Some need something to stand on.
                let typed = ["", "f", "f(x"].into_iter().any(|s| {
                    let mut e = hypatia_edit::Editor::new(Expr::Placeholder);
                    s.chars().for_each(|c| {
                        e.run(&Command::Char(c));
                    });
                    e.run(&c)
                });
                assert!(typed, "{c:?}");
                if let Face::Icon(n) = face {
                    assert!(hypatia_render::icon(n, 24).is_some(), "{n}");
                }
            }
        }
    }
}
