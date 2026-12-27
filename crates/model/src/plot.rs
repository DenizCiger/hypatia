use crate::{Expr, Label, NumberStyle, RawXml, ResultFormat};

/// An x-y plot region (file tag `plot`/`xyPlot`), as Mathcad Prime 11 stores it.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    pub traces: Vec<Trace>,
    /// The axes' own square, without the margin of the region, in file units.
    pub graph_width: f64,
    pub graph_height: f64,
    pub x: Axis,
    pub y: Axis,
    /// "Achsenausdrücke" switched off: the expressions beside the axes are not shown.
    pub no_names: bool,
    /// What else Mathcad has set for it, like the colour of its background: attributes as written in XML,
    /// each with a space in front.
    pub attributes: String,
}

/// The numbers of points in Mathcad's menu "Anzahl der Punkte"; the third one is the usual.
pub const POINT_COUNTS: [u32; 9] = [100, 250, 500, 750, 1000, 1500, 2000, 2500, 3000];

/// The colours Mathcad gives to new traces, one after the other and round again.
pub const TRACE_COLORS: [&str; 7] =
    ["#FF00008B", "#FF000000", "#FFFF0000", "#FFFFFF00", "#FFFFA500", "#FF008000", "#FF0000FF"];

/// How many steps a typed second mark may make of an axis; with more it counts as wrong.
const MOST_STEPS: f64 = 100.0;

/// The smallest graph the handles leave.
pub const GRAPH_MIN: (f64, f64) = (96.0, 76.8);

/// A place of a plot that holds a formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlotSlot {
    /// Expression `i` on the vertical axis, and the unit its values are divided by.
    Y(usize),
    YUnit(usize),
    /// The same on the horizontal axis.
    X(usize),
    XUnit(usize),
    /// The lower limit, the second mark and the upper limit of the horizontal axis: numbers under it.
    XStart,
    XSecond,
    XEnd,
    /// The same for the vertical axis.
    YStart,
    YSecond,
    YEnd,
    /// The value of a line marker of an axis: of the vertical lines, which belong to the horizontal
    /// axis, or of the horizontal ones.
    XMarker(usize),
    YMarker(usize),
}

impl PlotSlot {
    /// The numbers of an axis that can be typed over, in the order of Tab.
    pub const LIMITS: [Self; 6] =
        [Self::XStart, Self::XSecond, Self::XEnd, Self::YStart, Self::YSecond, Self::YEnd];

    /// A number at an axis or a marker, not the expression of a trace.
    pub fn is_limit(self) -> bool {
        Self::LIMITS.contains(&self) || self.marker().is_some()
    }

    /// For the value of a marker: whether it belongs to the horizontal axis, and which one it is.
    pub fn marker(self) -> Option<(bool, usize)> {
        match self {
            Self::XMarker(i) => Some((true, i)),
            Self::YMarker(i) => Some((false, i)),
            _ => None,
        }
    }

    /// Whether it belongs to the horizontal axis.
    pub fn on_x(self) -> bool {
        use PlotSlot::*;
        matches!(self, X(_) | XUnit(_) | XStart | XSecond | XEnd | XMarker(_))
    }

    pub fn is_unit(self) -> bool {
        matches!(self, Self::XUnit(_) | Self::YUnit(_))
    }

    /// For an expression or its unit: whether it is on the horizontal axis, and which one it is.
    pub fn name(self) -> Option<(bool, usize)> {
        match self {
            Self::X(i) | Self::XUnit(i) => Some((true, i)),
            Self::Y(i) | Self::YUnit(i) => Some((false, i)),
            _ => None,
        }
    }

    /// Expression `i` of an axis.
    pub fn of(x_axis: bool, i: usize) -> Self {
        if x_axis { Self::X(i) } else { Self::Y(i) }
    }

    /// The mark a limit stands at, of an axis with so many.
    pub fn mark(self, marks: usize) -> usize {
        match self {
            Self::XSecond | Self::YSecond => 1,
            Self::XEnd | Self::YEnd => marks.saturating_sub(1),
            _ => 0,
        }
    }
}

impl Plot {
    /// What Mathcad inserts: one trace with empty fields, 230.4 square.
    pub fn empty() -> Self {
        Self::of(Expr::Placeholder, Expr::Placeholder)
    }

    /// One trace, `y` over `x`.
    pub fn of(x: Expr, y: Expr) -> Self {
        let axis = |e| Axis { names: vec![AxisName::new(e)], ..Axis::default() };
        Self {
            traces: vec![Trace::new(0)],
            graph_width: 230.4,
            graph_height: 230.4,
            x: axis(x),
            y: axis(y),
            no_names: false,
            attributes: String::new(),
        }
    }

    pub fn axis(&self, x_axis: bool) -> &Axis {
        if x_axis { &self.x } else { &self.y }
    }

    pub fn axis_mut(&mut self, x_axis: bool) -> &mut Axis {
        if x_axis { &mut self.x } else { &mut self.y }
    }

    /// What trace `i` draws: its expression on each axis (x, y). An axis with fewer of them than
    /// there are traces shares its last one among the rest.
    pub fn names_of(&self, i: usize) -> Option<(&AxisName, &AxisName)> {
        let of = |a: &'_ Axis| i.min(a.names.len().saturating_sub(1));
        Some((self.x.names.get(of(&self.x))?, self.y.names.get(of(&self.y))?))
    }

    /// The traces that use expression `i` of an axis.
    pub fn traces_of(&self, x_axis: bool, i: usize) -> std::ops::Range<usize> {
        let last = i + 1 >= self.axis(x_axis).names.len();
        i..if last { self.traces.len().max(i) } else { i + 1 }
    }

    /// What a slot holds. A limit not typed yet reads as the number Mathcad shows there.
    pub fn slot(&self, slot: PlotSlot) -> Option<Expr> {
        if let Some((x_axis, i)) = slot.name() {
            let n = self.axis(x_axis).names.get(i)?;
            return Some(if slot.is_unit() { n.unit.clone() } else { n.expr.clone() });
        }
        if let Some((x_axis, i)) = slot.marker() {
            let m = self.axis(x_axis).markers.get(i)?;
            return Some(m.expr.clone().unwrap_or_else(|| number(m.value.unwrap_or(0.0))));
        }
        let (axis, typed) = match slot {
            PlotSlot::XStart => (&self.x, &self.x.start),
            PlotSlot::XSecond => (&self.x, &self.x.second),
            PlotSlot::XEnd => (&self.x, &self.x.end),
            PlotSlot::YStart => (&self.y, &self.y.start),
            PlotSlot::YSecond => (&self.y, &self.y.second),
            _ => (&self.y, &self.y.end),
        };
        let sc = axis.scale.unwrap_or(AxisScale::DEFAULT);
        Some(typed.clone().unwrap_or_else(|| number(sc.mark(slot.mark(sc.marks())))))
    }

    /// Put a formula into a slot; what was calculated no longer applies. An emptied limit is
    /// automatic again.
    pub fn set_slot(&mut self, slot: PlotSlot, e: Expr) {
        if let Some((x_axis, i)) = slot.name() {
            let traces = self.traces_of(x_axis, i);
            self.axis_mut(x_axis).legend = None;
            let Some(n) = self.axis_mut(x_axis).names.get_mut(i) else { return };
            if slot.is_unit() {
                n.unit = as_unit(e);
            } else {
                n.expr = e;
            }
            self.traces[traces].iter_mut().for_each(|t| t.data = None);
            return;
        }
        let limit = if e == Expr::Placeholder { None } else { Some(e) };
        if let Some((x_axis, i)) = slot.marker() {
            if let Some(m) = self.axis_mut(x_axis).markers.get_mut(i) {
                m.expr = limit;
            }
            return;
        }
        *match slot {
            PlotSlot::XStart => &mut self.x.start,
            PlotSlot::XSecond => &mut self.x.second,
            PlotSlot::XEnd => &mut self.x.end,
            PlotSlot::YStart => &mut self.y.start,
            PlotSlot::YSecond => &mut self.y.second,
            _ => &mut self.y.end,
        } = limit;
        self.traces.iter_mut().for_each(|t| t.data = None);
    }

    /// The slots Tab goes through from this one, round and round: the numbers at the axes, or the
    /// expressions with their units, first those of the vertical axis.
    pub fn slots(&self, from: PlotSlot) -> Vec<PlotSlot> {
        if from.marker().is_some() {
            let xs = (0..self.x.markers.len()).map(PlotSlot::XMarker);
            return xs.chain((0..self.y.markers.len()).map(PlotSlot::YMarker)).collect();
        }
        if from.is_limit() {
            return PlotSlot::LIMITS.to_vec();
        }
        let ys = (0..self.y.names.len()).flat_map(|i| [PlotSlot::Y(i), PlotSlot::YUnit(i)]);
        let xs = (0..self.x.names.len()).flat_map(|i| [PlotSlot::X(i), PlotSlot::XUnit(i)]);
        ys.chain(xs).collect()
    }

    /// "Spur hinzufügen": an empty expression on one axis, at place `i`. There is a new trace only
    /// if this axis now has more expressions than there were traces.
    pub fn add_name(&mut self, x_axis: bool, i: usize) {
        let names = &mut self.axis_mut(x_axis).names;
        let i = i.min(names.len());
        names.insert(i, AxisName::new(Expr::Placeholder));
        if names.len() > self.traces.len() {
            self.traces.insert(i, Trace::new(self.traces.len()));
        }
        self.traces.iter_mut().for_each(|t| t.data = None);
    }

    /// "Markierung hinzufügen": a line across the graph at the upper end of an axis, until another
    /// value is typed. Gives its field.
    pub fn add_marker(&mut self, x_axis: bool) -> PlotSlot {
        let a = self.axis_mut(x_axis);
        let end = a.scale.unwrap_or(AxisScale::DEFAULT).hi;
        a.markers.push(Marker { value: Some(end), ..Marker::default() });
        let i = a.markers.len() - 1;
        if x_axis { PlotSlot::XMarker(i) } else { PlotSlot::YMarker(i) }
    }

    /// "Logarithmische Skalierung" on or off. The numbers of an axis are then shown as powers of ten.
    pub fn set_log(&mut self, x_axis: bool, on: bool) {
        let a = self.axis_mut(x_axis);
        a.log = on;
        if on && a.format.is_none() {
            a.format = Some(powers());
        }
        self.traces.iter_mut().for_each(|t| t.data = None);
    }

    /// "Spur entfernen": expression `i` of one axis goes, the only one is emptied. Its trace goes
    /// too unless the other axis still has an expression for each.
    pub fn remove_name(&mut self, x_axis: bool, i: usize) {
        let names = &mut self.axis_mut(x_axis).names;
        if i >= names.len() {
            return;
        }
        if names.len() == 1 {
            names[0] = AxisName::new(Expr::Placeholder);
        } else {
            names.remove(i);
        }
        if self.traces.len() > self.x.names.len().max(self.y.names.len()) {
            self.traces.remove(i);
        }
        self.traces.iter_mut().for_each(|t| t.data = None);
    }
}

/// Names typed into the field of a unit are units, whatever they are elsewhere, as in Mathcad.
fn as_unit(e: Expr) -> Expr {
    let all = |v: Vec<Expr>| v.into_iter().map(as_unit).collect::<Vec<_>>();
    match e {
        Expr::Id { name, contextual, .. } => {
            Expr::Id { name, label: Some(Label::Unit), contextual }
        }
        Expr::Parens(a) => Expr::Parens(Box::new(as_unit(*a))),
        Expr::Apply { op, args } => Expr::apply(op, all(args)),
        Expr::Call { func, args } => Expr::Call { func, args: all(args) },
        Expr::Sequence(items) => Expr::Sequence(all(items)),
        Expr::Matrix { rows, cols, items } => Expr::Matrix { rows, cols, items: all(items) },
        e => e,
    }
}

/// An expression at an axis.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisName {
    pub expr: Expr,
    /// What its values are divided by; a placeholder if nothing.
    pub unit: Expr,
}

impl AxisName {
    pub fn new(expr: Expr) -> Self {
        Self { expr, unit: Expr::Placeholder }
    }
}

/// One curve. What it draws is at the axes, see [`Plot::names_of`].
#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    pub style: TraceStyle,
    /// "Anzahl der Punkte" of a curve over a free variable.
    pub points: u32,
    /// Points as calculated; `None` until evaluated.
    pub data: Option<TraceData>,
}

impl Trace {
    /// A new trace for a plot that has `others`.
    pub fn new(others: usize) -> Self {
        let style = TraceStyle::new(TRACE_COLORS[others % TRACE_COLORS.len()]);
        Self { style, points: POINT_COUNTS[2], data: None }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraceStyle {
    /// `#AARRGGBB`
    pub color: String,
    pub symbol: Symbol,
    pub weight: f64,
    pub line: LineStyle,
}

impl TraceStyle {
    pub fn new(color: &str) -> Self {
        Self { color: color.into(), symbol: Symbol::None, weight: 1.0, line: LineStyle::Solid }
    }

    /// As from Mathcad's menu "Linienstil": without a symbol the line stays, else nothing was left.
    pub fn set_line(&mut self, line: LineStyle) {
        if line != LineStyle::None || self.symbol != Symbol::None {
            self.line = line;
        }
    }

    /// The same for "Symbol".
    pub fn set_symbol(&mut self, symbol: Symbol) {
        if symbol != Symbol::None || self.line != LineStyle::None {
            self.symbol = symbol;
        }
    }
}

/// What stands at each point of a trace, in the order of Mathcad's menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Symbol {
    None,
    X,
    Plus,
    Point,
    FilledRectangle,
    FilledRhombus,
    FilledTriangle,
    FilledStar,
    Circle,
    Rectangle,
    Rhombus,
    Triangle,
    Star,
}

impl Symbol {
    /// With the names in the file.
    pub const ALL: [(Self, &str); 13] = [
        (Self::None, "none"),
        (Self::X, "x"),
        (Self::Plus, "plus"),
        (Self::Point, "point"),
        (Self::FilledRectangle, "filledRectangle"),
        (Self::FilledRhombus, "filledRhombus"),
        (Self::FilledTriangle, "filledTriangle"),
        (Self::FilledStar, "filledStar"),
        (Self::Circle, "circle"),
        (Self::Rectangle, "rectangle"),
        (Self::Rhombus, "rhombus"),
        (Self::Triangle, "triangle"),
        (Self::Star, "star"),
    ];
}

/// The line of a trace, in the order of Mathcad's menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineStyle {
    None,
    Solid,
    Dot,
    Dash,
    DashDot,
    DashDotDot,
}

impl LineStyle {
    /// With the names in the file.
    pub const ALL: [(Self, &str); 6] = [
        (Self::None, "None"),
        (Self::Solid, "Solid"),
        (Self::Dot, "Dot"),
        (Self::Dash, "Dash"),
        (Self::DashDot, "DashDot"),
        (Self::DashDotDot, "DashDotDot"),
    ];
}

/// The line weights of Mathcad's menu "Spurdicke".
pub const LINE_WEIGHTS: [f64; 5] = [0.5, 1.0, 2.0, 4.0, 6.0];

/// Where the points of a trace come from (`TraceType` in the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceKind {
    /// A free variable run over the limits of the horizontal axis.
    Parametric,
    /// A range variable, one point per entry.
    Range,
    /// Vectors or plain numbers.
    Vector,
}

/// The points of a trace. NaN is a place where the curve has no value: it breaks off there.
#[derive(Debug, Clone)]
pub struct TraceData {
    pub kind: TraceKind,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

/// Bit by bit, so that a curve with a gap (NaN) equals itself: undo compares whole worksheets.
impl PartialEq for TraceData {
    fn eq(&self, o: &Self) -> bool {
        let same = |a: &[f64], b: &[f64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.to_bits() == q.to_bits())
        };
        self.kind == o.kind && same(&self.x, &o.x) && same(&self.y, &o.y)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Axis {
    /// The expressions beside it, at least one.
    pub names: Vec<AxisName>,
    /// Limits as typed; `None` is a placeholder (automatic). The second mark sets the step.
    pub start: Option<Expr>,
    pub second: Option<Expr>,
    pub end: Option<Expr>,
    /// Their values, if calculated.
    pub start_value: Option<f64>,
    pub second_value: Option<f64>,
    pub end_value: Option<f64>,
    /// The scale as calculated.
    pub scale: Option<AxisScale>,
    /// "Logarithmische Skalierung"
    pub log: bool,
    /// "Teilstriche" and "Teilstrichwerte" switched off.
    pub no_ticks: bool,
    pub no_labels: bool,
    /// How its numbers are shown ("Diagrammwerte formatieren"); its `xml` is a `<numberFormat>`.
    pub format: Option<ResultFormat>,
    pub markers: Vec<Marker>,
    /// The mark of the other axis this one crosses it at; `None` is at zero ("Achsen kreuzen an 0,0").
    pub crosses: Option<usize>,
    /// The room its expressions need, which the file has as `legendWidth`.
    pub legend: Option<f64>,
}

/// A line across the graph at a value of an axis, with that value in a frame at its end.
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    /// Its value as typed; `None` for a new one, which stands at the end of the scale.
    pub expr: Option<Expr>,
    /// The value, if calculated.
    pub value: Option<f64>,
    /// `#AARRGGBB`
    pub color: String,
    pub weight: f64,
    pub line: LineStyle,
}

impl Default for Marker {
    fn default() -> Self {
        Self {
            expr: None,
            value: None,
            color: "#FF000000".into(),
            weight: 1.0,
            line: LineStyle::Solid,
        }
    }
}

/// The format Mathcad gives an axis that becomes logarithmic.
fn powers() -> ResultFormat {
    ResultFormat {
        style: NumberStyle::Scientific,
        precision: Some(3),
        exponential_threshold: None,
        zero_threshold: None,
        trailing_zeros: false,
        xml: RawXml(
            r#"<numberFormat><scientific use-e-notation="false" precision="3" show-trailing-zeros="false" radix="dec" imaginary-value="i" /></numberFormat>"#
                .into(),
        ),
    }
}

/// A number as a formula: a negative one is a negation, as Mathcad stores it.
pub fn number(v: f64) -> Expr {
    let t = format!("{:.6}", v.abs());
    let t = t.trim_end_matches('0').trim_end_matches('.');
    let t = if t.is_empty() { "0" } else { t };
    let n = Expr::real(t);
    if v < 0.0 && t != "0" { Expr::apply(crate::Op::Neg, [n]) } else { n }
}

/// Where an axis starts and ends and how it is divided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisScale {
    pub lo: f64,
    pub hi: f64,
    /// From one mark to the next; on a logarithmic axis in decades.
    pub step: f64,
    pub log: bool,
}

impl AxisScale {
    /// What an axis without data shows.
    pub const DEFAULT: Self = Self { lo: -10.0, hi: 10.0, step: 2.0, log: false };
    /// The same for a logarithmic axis.
    pub const DEFAULT_LOG: Self = Self { lo: 1.0, hi: 10.0, step: 1.0, log: true };

    /// The scale of a logarithmic axis: whole decades around the data. Below zero there is nothing; an
    /// axis that would begin there begins at 0.01. With more than ten decades only every second one
    /// (third, ...) has its number, and the last.
    pub fn logarithmic(min: f64, max: f64) -> Self {
        if max.is_nan() || max <= 0.0 || max.is_infinite() {
            return Self::DEFAULT_LOG;
        }
        let decade = |v: f64| clean(v.log10());
        let lo = if min > 0.0 { decade(min).floor() } else { -2.0 };
        let hi = decade(max).ceil().max(lo + 1.0);
        let power = |n: f64| 10f64.powi(n as i32);
        Self { lo: power(lo), hi: power(hi), step: ((hi - lo) / 10.0).ceil(), log: true }
    }

    /// Where a value is on the axis: 0 at its lower end, 1 at the upper one.
    pub fn place(&self, v: f64) -> f64 {
        if self.log {
            // (NaN for what is not above zero: a curve breaks off there)
            return (v.log10() - self.lo.log10()) / (self.hi.log10() - self.lo.log10());
        }
        // Values far outside are too big for a plain difference.
        v / (self.hi - self.lo) - self.lo / (self.hi - self.lo)
    }

    fn decades(&self) -> usize {
        (self.hi / self.lo).log10().round() as usize
    }

    /// The small marks between the decades of a logarithmic axis.
    pub fn between(&self) -> Vec<f64> {
        if !self.log {
            return vec![];
        }
        (0..self.decades())
            .flat_map(|d| (1..=9).map(move |k| (d, k)))
            .filter(|(d, k)| *k > 1 || *d > 0)
            .map(|(d, k)| self.lo * 10f64.powi(d as i32) * f64::from(k))
            .collect()
    }

    /// The scale with a typed second mark: from the lower end as it is, in steps up to that mark, to
    /// the first one not below the upper end. `None` if the mark is no use: not above the lower end,
    /// or too close to it.
    pub fn stepped(lo: f64, hi: f64, second: f64) -> Option<Self> {
        let step = second - lo;
        let steps = ((hi - lo) / step - 1e-9).ceil().max(1.0);
        (step > 0.0 && steps <= MOST_STEPS).then(|| Self {
            lo,
            hi: clean(lo + steps * step),
            step: clean(step),
            log: false,
        })
    }

    /// Mathcad's automatic scale: the rule fits all recorded ranges (recordings, set 14), the
    /// noise of plain floating-point arithmetic included, so its divisions stay as they are. About
    /// ten steps; a step is 1, 1.5, 2, ... 9.5 times a power of ten. Around zero the ten are shared
    /// between both sides, zero is a mark and both ends are multiples of the step; otherwise the
    /// scale starts at the lower end, rounded down to the unit the steps count in.
    pub fn auto(min: f64, max: f64) -> Self {
        let (min, max) = match (min, max) {
            (a, b) if a.is_nan() || b.is_nan() || (a >= b && a == 0.0) => (-1.0, 1.0),
            // A constant is drawn halfway between zero and its double.
            (a, b) if a >= b => ((2.0 * a).min(0.0), (2.0 * a).max(0.0)),
            both => both,
        };
        let unit = |raw: f64| 10f64.powi(clean(raw).log10().floor() as i32) / 2.0;
        let step_of = |raw: f64| clean(raw / unit(raw)).round_ties_even() * unit(raw);
        if min < 0.0 && max > 0.0 {
            let below = (10.0 * -min / (max - min)).round_ties_even().clamp(1.0, 9.0);
            let step = clean(step_of((-min / below).max(max / (10.0 - below))));
            // (both sides have at least one step, however small they are)
            let steps = |v: f64| (v / step - 2e-14).ceil().max(1.0);
            let (lo, hi) = (clean(-steps(-min) * step), clean(steps(max) * step));
            return Self { lo, hi, step, log: false };
        }
        let raw = (max - min) / 10.0;
        let (step, unit) = (step_of(raw), unit(raw));
        let (lo, top) = ((min / unit).floor() * unit, (max / unit).ceil() * unit);
        let hi = lo + ((top - lo) / step).ceil() * step;
        Self { lo: clean(lo), hi: clean(hi), step: clean(step), log: false }
    }

    /// Number of marks, the ends included.
    pub fn marks(&self) -> usize {
        if self.log {
            // The upper end always has a number, the mark right before it gives way.
            let (n, step) = (self.decades(), self.step as usize);
            return (n.saturating_sub(usize::from(step > 1))).div_ceil(step.max(1)) + 1;
        }
        ((self.hi - self.lo) / self.step).round() as usize + 1
    }

    pub fn mark(&self, i: usize) -> f64 {
        if self.log {
            let last = i + 1 >= self.marks();
            return if last {
                self.hi
            } else {
                clean(self.lo * 10f64.powi(i as i32 * self.step as i32))
            };
        }
        clean(self.lo + self.step * i as f64)
    }
}

/// Rid a value of the noise of floating-point arithmetic (12 significant digits).
fn clean(v: f64) -> f64 {
    if v == 0.0 {
        return 0.0;
    }
    format!("{v:.11e}").parse().unwrap_or(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers are Mathcad's (recordings, set 16).
    #[test]
    fn a_second_mark_sets_the_step() {
        let s = |lo, hi, m| AxisScale::stepped(lo, hi, m).map(|s| (s.hi, s.marks()));
        assert_eq!(s(-10.0, 10.0, -9.5), Some((10.0, 41)));
        assert_eq!(s(-10.0, 10.0, -7.0), Some((11.0, 8)));
        assert_eq!(s(-10.0, 10.0, 5.0), Some((20.0, 3)));
        assert_eq!(s(-10.0, 10.0, 10.0), Some((10.0, 2)));
        assert_eq!(s(-10.0, 10.0, 12.0), Some((12.0, 2)));
        assert_eq!(s(-10.0, 10.0, -8.3333), Some((10.0004, 13)));
        assert_eq!(s(-3.3, 3.7, -3.0), Some((3.9, 25)));
        assert_eq!(s(0.0, 100.0, 1.0), Some((100.0, 101)));
        assert_eq!(s(0.0, 100.0, 1.02), Some((100.98, 100)));
        for m in [0.99, 0.5, 0.0, -1.0] {
            assert_eq!(s(0.0, 100.0, m), None, "{m}");
        }
    }

    /// Recorded (set 31): whole decades around the data, how many of them have a number.
    #[test]
    fn a_logarithmic_axis_has_whole_decades() {
        let s = |lo, hi| {
            let s = AxisScale::logarithmic(lo, hi);
            (s.lo, s.hi, s.marks())
        };
        assert_eq!(s(1.0, 101.0), (1.0, 1000.0, 4));
        assert_eq!(s(1.0, 100.0), (1.0, 100.0, 3));
        assert_eq!(s(0.5, 7.0), (0.1, 10.0, 3));
        assert_eq!(s(0.003, 20.0), (0.001, 100.0, 6));
        assert_eq!(s(0.02, 0.07), (0.01, 0.1, 2));
        assert_eq!(s(99.0, 101.0), (10.0, 1000.0, 3));
        assert_eq!(s(200.0, 700.0), (100.0, 1000.0, 2));
        // Not above zero: from 0.01, or nothing at all.
        assert_eq!(s(-10.0, 10.0), (0.01, 10.0, 4));
        assert_eq!(s(0.0, 32.0), (0.01, 100.0, 5));
        assert_eq!(s(-7.0, -2.0), (1.0, 10.0, 2));
        for (n, marks) in [(7, 8), (10, 11), (11, 6), (12, 7), (14, 8), (15, 8), (16, 9), (21, 8)] {
            assert_eq!(s(1.0, 10f64.powi(n)).2, marks, "{n}");
        }
        let far = AxisScale::logarithmic(1.0, 1e11);
        let marks: Vec<_> = (0..far.marks()).map(|i| far.mark(i).log10().round()).collect();
        assert_eq!(marks, [0.0, 2.0, 4.0, 6.0, 8.0, 11.0]);
        let s = AxisScale::logarithmic(1.0, 100.0);
        assert_eq!((s.place(1.0), s.place(10.0), s.place(100.0)), (0.0, 0.5, 1.0));
        assert!(s.place(-1.0).is_nan());
        assert_eq!((s.between().len(), s.between()[0], s.between()[8]), (17, 2.0, 10.0));
    }

    #[test]
    fn expressions_are_added_and_removed_per_axis() {
        let e = |s: &str| Expr::real(s);
        let colors = |p: &Plot| {
            let of = |t: &Trace| TRACE_COLORS.iter().position(|c| *c == t.style.color).unwrap();
            p.traces.iter().map(of).collect::<Vec<_>>()
        };
        let mut p = Plot::of(Expr::id("x"), e("1"));
        for i in 1..10 {
            p.add_name(false, i);
            p.set_slot(PlotSlot::Y(i), e(&i.to_string()));
        }
        assert_eq!(colors(&p), [0, 1, 2, 3, 4, 5, 6, 0, 1, 2]);
        // One in between takes the colour of the next number; taken away again, all is as before.
        p.add_name(false, 6);
        assert_eq!(colors(&p), [0, 1, 2, 3, 4, 5, 3, 6, 0, 1, 2]);
        p.remove_name(false, 6);
        assert_eq!(colors(&p), [0, 1, 2, 3, 4, 5, 6, 0, 1, 2]);
        // All share the only expression of the other axis; a second one is no new trace.
        assert_eq!((p.traces_of(true, 0), p.traces_of(false, 3)), (0..10, 3..4));
        p.add_name(true, 1);
        assert_eq!((p.traces.len(), p.traces_of(true, 0), p.traces_of(true, 1)), (10, 0..1, 1..10));
        assert_eq!(
            p.names_of(4).map(|n| (&n.0.expr, &n.1.expr)),
            Some((&Expr::Placeholder, &e("4")))
        );
        // As long as the other axis has two, there are two traces; the last expression is emptied.
        let mut p = Plot::of(Expr::id("x"), e("2"));
        p.add_name(true, 1);
        p.add_name(false, 1);
        p.remove_name(false, 0);
        p.set_slot(PlotSlot::Y(0), e("3"));
        assert_eq!((p.traces.len(), p.y.names.len()), (2, 1));
        p.remove_name(false, 0);
        assert_eq!((p.traces.len(), &p.y.names[0].expr), (2, &Expr::Placeholder));
    }

    #[test]
    fn automatic_scales_as_in_mathcad() {
        let a = |lo, hi| {
            let s = AxisScale::auto(lo, hi);
            (s.lo, s.hi, s.marks())
        };
        assert_eq!(a(-10.0, 10.0), (-10.0, 10.0, 11));
        assert_eq!(a(-3.0, 3.0), (-3.0, 3.0, 11));
        assert_eq!(a(0.0, 9.0), (0.0, 9.0, 11));
        assert_eq!(a(0.0, 100.0), (0.0, 100.0, 11));
        assert_eq!(a(-10.0, 5.0), (-10.5, 6.0, 12));
        assert_eq!(a(-3.0, 5.0), (-3.4, 5.1, 11));
        assert_eq!(a(-10.0, 265.0), (-30.0, 270.0, 11));
        assert_eq!(a(-1.0, 3.0), (-1.0, 3.0, 9));
        assert_eq!(a(-5.0, 1.0), (-5.4, 1.2, 12));
        assert_eq!(a(-7.0, 2.0), (-7.0, 2.0, 10));
        assert_eq!(a(-100.0, 37.0), (-105.0, 45.0, 11));
        assert_eq!(a(0.0, 13.0), (0.0, 13.5, 10));
        assert_eq!(a(235.0, 265.0), (235.0, 265.0, 11));
        assert_eq!(a(12.0, 95.0), (12.0, 97.0, 11));
        assert_eq!(a(-20.0, -3.0), (-20.0, -2.0, 13));
        assert_eq!(a(0.2, 0.9), (0.2, 0.9, 11));
        assert_eq!(a(1.0, 100.0), (1.0, 101.0, 11));
        assert_eq!(a(1.0, 200.0), (0.0, 200.0, 11));
        assert_eq!(a(0.5, 1200.0), (0.0, 1200.0, 13));
        assert_eq!(a(20.0, 1000.0), (20.0, 1020.0, 11));
        assert_eq!(a(2.3, 9.8), (2.25, 10.5, 12));
        assert_eq!(a(5.2, 8.2), (5.2, 8.5, 12));
        assert_eq!(a(3.7, 11.2), (3.7, 11.95, 12));
        assert_eq!(a(1.234, 7.9), (1.2, 8.35, 12));
        assert_eq!(a(1013.25, 1999.0), (1010.0, 2010.0, 11));
        assert_eq!(a(-3.456, -3.123), (-3.46, -3.11, 11));
        assert_eq!(a(0.0137, 0.0891), (0.0135, 0.096, 12));
        assert_eq!(a(5000.5, 60000.5), (5000.0, 65500.0, 12));
        assert_eq!(a(4.0, 4.0), (0.0, 8.0, 11));
        assert_eq!(a(-5.0, -5.0), (-10.0, 0.0, 11));
        assert_eq!(a(-7.0, -7.0), (-14.0, 1.0, 11));
        assert_eq!(a(0.0, 0.0), (-1.0, 1.0, 11));
        // The noise of 1/(-10 + 9.98) counts.
        assert_eq!(a(-50.00000000000107, 49.60159362549775), (-60.0, 50.0, 12));
        assert_eq!(a(-10.0, 1e307), (-1e306, 1e307, 12));
    }
}
