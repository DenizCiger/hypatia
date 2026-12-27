//! Expression tree, regions and worksheet. No GUI, no file format, no evaluation.

mod expr;
mod linear;
mod notation;
mod plot;
mod worksheet;
mod zone;

pub use expr::{
    Expr, Ident, Label, MAX_DEPTH, NO_RESULT, Op, RawXml, Side, has_variable, imag_literal,
    improper, is_index, is_number, number_or_name,
};
pub use linear::{Strength, strength};
pub use notation::{formula_from_text, notation};
pub use plot::{
    Axis, AxisName, AxisScale, GRAPH_MIN, LINE_WEIGHTS, LineStyle, Marker, POINT_COUNTS, Plot,
    PlotSlot, Symbol, TRACE_COLORS, Trace, TraceData, TraceKind, TraceStyle, number,
};
pub use worksheet::{
    Content, FORMULA, Frame, Kept, ListLevel, Math, MathResult, NumberStyle, Opens, Page,
    ParagraphFormat, Picture, Region, ResultFormat, Settings, Text, Worksheet, attribute,
};
pub use zone::{AutoKind, AutoText, DATES, Day, Filling, PAGE_NUMBERS, Zone, ZoneArea};
