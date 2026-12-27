//! The element that says how results are shown, for one region (`resultFormat`) or the whole sheet.
use crate::package::tag_end;
use hypatia_model::{NumberStyle, RawXml, ResultFormat, Settings};
use std::ops::Range;

const STYLES: [(NumberStyle, &str); 5] = [
    (NumberStyle::General, "general"),
    (NumberStyle::Decimal, "decimal"),
    (NumberStyle::Scientific, "scientific"),
    (NumberStyle::Engineering, "engineering"),
    (NumberStyle::Percent, "percent"),
];

pub(crate) fn style_of(tag: &str) -> Option<NumberStyle> {
    STYLES.iter().find(|(_, n)| *n == tag).map(|(s, _)| *s)
}

/// Where the first element naming a style is in `xml`. Mathcad writes them without contents.
fn element(xml: &str) -> Option<Range<usize>> {
    let start = STYLES
        .iter()
        .filter_map(|(_, n)| {
            xml.match_indices(&format!("<{n}"))
                .map(|(i, _)| i)
                .find(|i| xml[i + n.len() + 1..].starts_with([' ', '/']))
        })
        .min()?;
    let end = start + xml[start..].find("/>")? + 2;
    Some(start..end)
}

fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let start = element.find(&format!(" {name}=\""))? + name.len() + 3;
    element[start..].split('"').next()
}

/// The element of `s`, with what `old` says about things Hypatia does not change.
fn written(s: &Settings, old: &str) -> String {
    let radix = attribute(old, "radix").unwrap_or("dec");
    let unit = s.imaginary_value.to_string();
    let unit = attribute(old, "imaginary-value").unwrap_or(&unit);
    let tag = STYLES.iter().find(|(n, _)| *n == s.result_style).map_or("general", |(_, t)| t);
    let common = format!(
        r#"precision="{}" show-trailing-zeros="{}" radix="{radix}""#,
        s.result_precision, s.trailing_zeros
    );
    match s.result_style {
        NumberStyle::General | NumberStyle::Other => format!(
            r#"<{tag} {common} zero-threshold="{}" imaginary-value="{unit}" exponential-threshold="{}" complex-threshold="{}" />"#,
            s.zero_threshold,
            s.exponential_threshold,
            attribute(old, "complex-threshold").unwrap_or(&s.complex_threshold.to_string()),
        ),
        NumberStyle::Decimal | NumberStyle::Percent => {
            format!(r#"<{tag} {common} imaginary-value="{unit}" />"#)
        }
        NumberStyle::Scientific | NumberStyle::Engineering => {
            let e = attribute(old, "use-e-notation").unwrap_or("false");
            format!(r#"<{tag} use-e-notation="{e}" {common} imaginary-value="{unit}" />"#)
        }
    }
}

/// The format of a region with this style, precision and zeros at the end; the rest is as in the
/// region's `old` format or as in the sheet.
pub fn result_format(
    old: Option<&ResultFormat>,
    sheet: &Settings,
    (style, precision, trailing_zeros): (NumberStyle, u32, bool),
) -> ResultFormat {
    let exponential = old.and_then(|f| f.exponential_threshold);
    let zero = old.and_then(|f| f.zero_threshold);
    let s = Settings {
        result_style: style,
        result_precision: precision,
        trailing_zeros,
        exponential_threshold: exponential.unwrap_or(sheet.exponential_threshold),
        zero_threshold: zero.unwrap_or(sheet.zero_threshold),
        ..sheet.clone()
    };
    let empty = "<resultFormat></resultFormat>";
    let mut xml = old.map_or(empty, |f| f.xml.0.as_str()).to_owned();
    if xml.trim_end().ends_with("/>") && !xml.trim_end().ends_with("</resultFormat>") {
        xml = empty.to_owned();
    }
    let range = element(&xml).unwrap_or_else(|| {
        let inside = (tag_end(&xml) + 1).min(xml.len());
        inside..inside
    });
    let new = written(&s, &xml[range.clone()]);
    xml.replace_range(range, &new);
    let general = matches!(style, NumberStyle::General | NumberStyle::Other);
    ResultFormat {
        style,
        precision: Some(precision),
        exponential_threshold: general.then_some(s.exponential_threshold),
        zero_threshold: general.then_some(s.zero_threshold),
        trailing_zeros,
        xml: RawXml(xml),
    }
}

/// The same for the numbers at an axis of a plot.
pub fn axis_format(
    old: Option<&ResultFormat>,
    sheet: &Settings,
    new: (NumberStyle, u32, bool),
) -> ResultFormat {
    let mut f = result_format(old, sheet, new);
    f.xml.0 = f.xml.0.replace("resultFormat>", "numberFormat>");
    f
}

/// The same for the whole sheet, for a new `presentation.xml`.
pub(crate) fn of_sheet(s: &Settings, old: &str) -> String {
    let new = written(s, old);
    new.replace(" />", r#" xmlns="http://schemas.mathsoft.com/worksheet50" />"#)
}

/// Whether two sheets show results differently.
pub(crate) fn differs(a: &Settings, b: &Settings) -> bool {
    let of = |s: &Settings| (s.result_style, s.result_precision, s.trailing_zeros);
    of(a) != of(b)
}

/// `presentation.xml` with the result format of `s`.
pub(crate) fn in_presentation(xml: &str, s: &Settings) -> String {
    let Some(start) = xml.find("results>").map(|i| i + "results>".len()) else {
        return xml.to_owned();
    };
    let end = xml[start..].find("results>").map_or(xml.len(), |i| start + i);
    let Some(r) = element(&xml[start..end]) else {
        return format!("{}{}{}", &xml[..start], of_sheet(s, ""), &xml[start..]);
    };
    let (a, b) = (start + r.start, start + r.end);
    format!("{}{}{}", &xml[..a], of_sheet(s, &xml[a..b]), &xml[b..])
}
