use crate::Error;
use crate::package::parse_xml;
use hypatia_model::{Page, Settings};
use roxmltree::Node;

/// As many as Mathcad shows; there are no more in a number.
pub const MOST_DIGITS: u32 = 15;

fn find<'a, 'i>(root: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    root.descendants().find(|n| n.is_element() && n.tag_name().name() == name)
}

fn bad(what: &str, value: &str) -> Error {
    Error::BadValue { what: what.to_owned(), value: value.to_owned() }
}

fn float(n: Node, attr: &str, out: &mut f64) -> Result<(), Error> {
    if let Some(v) = n.attribute(attr) {
        *out = v
            .trim()
            .parse()
            .ok()
            .filter(|x| (0.0..=1.0).contains(x))
            .ok_or_else(|| bad(attr, v))?;
    }
    Ok(())
}

/// Apply `settings/calculation.xml` on top of `s`. Missing elements and attributes keep `s`.
pub fn apply_calculation(xml: &str, s: &mut Settings) -> Result<(), Error> {
    let doc = parse_xml(xml, "mathcad/settings/calculation.xml")?;
    let root = doc.root_element();
    if let Some(b) = find(root, "builtInVariables") {
        if let Some(v) = b.attribute("array-origin") {
            // Larger ones nobody means, and indices could not be counted from them.
            let origin =
                v.trim().parse().ok().filter(|o: &i64| (-1_000_000..=1_000_000).contains(o));
            s.array_origin = origin.ok_or_else(|| bad("array-origin", v))?;
        }
        float(b, "convergence-tolerance", &mut s.convergence_tolerance)?;
        float(b, "constraint-tolerance", &mut s.constraint_tolerance)?;
    }
    if let Some(v) =
        find(root, "calculationBehavior").and_then(|b| b.attribute("automatic-recalculation"))
    {
        s.automatic_recalculation = match v.trim().to_ascii_lowercase().as_str() {
            "true" => true,
            "false" => false,
            _ => return Err(bad("automatic-recalculation", v)),
        };
    }
    Ok(())
}

/// The page a `pageModel` describes (see the recordings). Grid and margins are round
/// numbers in the paper's own units. What is not known counts as Mathcad's standard, so that the
/// file still opens.
fn page(n: Node) -> Page {
    const INCH: f64 = 96.0;
    const MM: f64 = 96.0 / 25.4;
    let is = |attr: &str, value: &str| {
        n.attribute(attr).is_some_and(|v| v.trim().eq_ignore_ascii_case(value))
    };
    let inches = |w: f64, h: f64| (w * INCH, h * INCH, true);
    let (width, height, us) = match n.attribute("paper-code").map(str::trim) {
        Some("Letter") => inches(8.5, 11.0),
        Some("Legal") => inches(8.5, 14.0),
        Some("Ledger") => inches(11.0, 17.0),
        Some("A3") => (297.0 * MM, 420.0 * MM, false),
        Some("A5") => (148.0 * MM, 210.0 * MM, false),
        _ => (210.0 * MM, 297.0 * MM, false),
    };
    let (width, height) =
        if is("orientation", "Landscape") { (height, width) } else { (width, height) };
    let standard = if us { INCH } else { 25.0 * MM };
    let margin = match n.attribute("margin-type").map(str::trim) {
        Some("Narrow") => standard / 2.0,
        Some("Wide") => standard * 2.0,
        Some("Legacy") => 1.2 * INCH,
        _ => standard,
    };
    let own = n.attribute("page-margin").filter(|_| is("margin-type", "Custom")).and_then(|v| {
        let v: Vec<f64> = v.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
        <[f64; 4]>::try_from(v).ok()
    });
    let grid = if us { 0.2 * INCH } else { 5.0 * MM };
    let grid = if is("grid-size", "Fine") { grid / 2.0 } else { grid };
    // Margins have to leave room for something between them.
    let [left, top, right, bottom] = own
        .filter(|m| m.iter().all(|v| v.is_finite() && *v >= 0.0))
        .filter(|[l, t, r, b]| l + r + 2.0 * grid <= width && t + b + 2.0 * grid <= height)
        .unwrap_or([margin; 4]);
    Page { width, height, left, top, right, bottom, grid, inches: us }
}

/// Apply `settings/presentation.xml` (`pageModel`, the format of results) on top of `s`.
pub fn apply_presentation(xml: &str, s: &mut Settings) -> Result<(), Error> {
    let doc = parse_xml(xml, "mathcad/settings/presentation.xml")?;
    if let Some(n) = find(doc.root_element(), "pageModel") {
        s.page = page(n);
    }
    let format = doc
        .root_element()
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "results")
        .flat_map(|r| r.children())
        .find_map(|n| Some((n, crate::format::style_of(n.tag_name().name())?)));
    if let Some((g, style)) = format {
        s.result_style = style;
        s.trailing_zeros = g.attribute("show-trailing-zeros").is_some_and(|v| v.trim() == "true");
        for (attr, out) in [
            ("precision", &mut s.result_precision),
            ("exponential-threshold", &mut s.exponential_threshold),
            ("zero-threshold", &mut s.zero_threshold),
            ("complex-threshold", &mut s.complex_threshold),
        ] {
            if let Some(v) = g.attribute(attr) {
                *out = v.trim().parse().map_err(|_| bad(attr, v))?;
            }
        }
        s.result_precision = s.result_precision.min(MOST_DIGITS);
        if let Some(v) = g.attribute("imaginary-value") {
            s.imaginary_value = if v.trim() == "j" { 'j' } else { 'i' };
        }
    }
    Ok(())
}
