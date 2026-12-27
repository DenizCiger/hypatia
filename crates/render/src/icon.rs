//! Hypatia's own icons for the toolbar: lines and shapes on a field of 24 by 24.
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

const INK: u32 = 0x33475B;
const BLUE: u32 = 0x2B6CB0;
const PALE: u32 = 0xCFE0F2;
const RED: u32 = 0xC53030;
const GREEN: u32 = 0x2F855A;

/// A shape: its path, whether it is filled, and its colour. `M x y`, `L x y`, `C x y x y x y`, `Z`.
type Shape = (&'static str, bool, u32);

const PLUS: Shape = ("M18 14 L18 22 M14 18 L22 18", false, GREEN);
const CROSS: Shape = ("M15 15 L22 22 M22 15 L15 22", false, RED);
const CELLS: Shape = ("M3 3 L21 3 L21 15 L3 15 Z M3 9 L21 9 M9 3 L9 15 M15 3 L15 15", false, INK);

#[rustfmt::skip]
const ICONS: &[(&str, &[Shape])] = &[
    ("text-block", &[("M2 4 L22 4 M2 9 L22 9 M2 14 L22 14 M2 19 L14 19", false, INK)]),
    ("text", &[("M2 4 L22 4 L22 20 L2 20 Z", false, BLUE), ("M7 9 L17 9 M12 9 L12 16", false, INK)]),
    ("picture", &[("M2 4 L22 4 L22 20 L2 20 Z", false, INK), ("M4 18 L10 10 L14 15 L17 12 L20 18 Z", true, GREEN), ("M15 6 L18 6 L18 9 L15 9 Z", true, 0xD69E2E)]),
    ("delete-region", &[("M2 5 L18 5 L18 16 L2 16 Z", false, INK), CROSS]),
    ("cut", &[("M6 3 L16 17 M18 3 L8 17", false, INK), ("M3 18 C3 15 8 15 8 18 C8 22 3 22 3 18 Z M16 18 C16 15 21 15 21 18 C21 22 16 22 16 18 Z", false, BLUE)]),
    ("copy", &[("M3 3 L14 3 L14 16 L3 16 Z", false, INK), ("M9 8 L20 8 L20 21 L9 21 Z", true, PALE), ("M9 8 L20 8 L20 21 L9 21 Z", false, BLUE)]),
    ("paste", &[("M4 4 L20 4 L20 21 L4 21 Z", false, INK), ("M9 2 L15 2 L15 6 L9 6 Z", true, INK), ("M8 11 L16 11 M8 15 L16 15", false, BLUE)]),
    ("undo", &[("M8 4 L3 9 L8 14 M3 9 L14 9 C22 9 22 20 14 20 L9 20", false, BLUE)]),
    ("redo", &[("M16 4 L21 9 L16 14 M21 9 L10 9 C2 9 2 20 10 20 L15 20", false, BLUE)]),
    ("matrix", &[("M7 3 L3 3 L3 21 L7 21 M17 3 L21 3 L21 21 L17 21", false, INK), ("M7 7 L10 7 L10 10 L7 10 Z M14 7 L17 7 L17 10 L14 10 Z M7 14 L10 14 L10 17 L7 17 Z M14 14 L17 14 L17 17 L14 17 Z", true, BLUE)]),
    ("row-above", &[("M3 3 L21 3 L21 9 L3 9 Z", true, PALE), CELLS, PLUS]),
    ("row-below", &[("M3 9 L21 9 L21 15 L3 15 Z", true, PALE), CELLS, PLUS]),
    ("column-left", &[("M3 3 L9 3 L9 15 L3 15 Z", true, PALE), CELLS, PLUS]),
    ("column-right", &[("M15 3 L21 3 L21 15 L15 15 Z", true, PALE), CELLS, PLUS]),
    ("delete-row", &[("M3 9 L21 9 L21 15 L3 15 Z", true, 0xF5C6C6), CELLS, CROSS]),
    ("delete-column", &[("M15 3 L21 3 L21 15 L15 15 Z", true, 0xF5C6C6), CELLS, CROSS]),
    ("clear", &[("M13 4 L21 12 L13 20 L8 20 L3 15 Z", false, INK), ("M8 10 L15 17", false, INK), ("M3 21 L21 21", false, BLUE)]),
    ("plot", &[("M4 2 L4 20 L22 20", false, INK), ("M5 17 C9 2 12 4 14 11 C16 17 19 14 21 5", false, BLUE)]),
    ("add-trace", &[("M3 2 L3 20 L12 20", false, INK), ("M4 17 C8 2 11 4 13 9 C15 13 18 11 20 4", false, BLUE), PLUS]),
    ("remove-trace", &[("M3 2 L3 20 L12 20", false, INK), ("M4 17 C8 2 11 4 13 9 C15 13 18 11 20 4", false, BLUE), CROSS]),
    ("axes", &[("M12 2 L12 22 M2 12 L22 12", false, INK), ("M5 10 L5 14 M8.5 10 L8.5 14 M15.5 10 L15.5 14 M19 10 L19 14 M10 5 L14 5 M10 19 L14 19", false, BLUE)]),
    ("marker", &[("M3 2 L3 20 L22 20", false, INK), ("M4 17 C9 15 14 11 20 4", false, 0xB8C4D0), ("M12 2 L12 20", false, RED)]),
    ("line-insert", &[("M2 4 L22 4 M2 20 L12 20", false, INK), ("M2 9 L15 9 L15 14 L2 14 Z", true, PALE), PLUS]),
    ("line-remove", &[("M2 4 L22 4 M2 20 L12 20", false, INK), ("M2 9 L15 9 L15 14 L2 14 Z", true, 0xF5C6C6), CROSS]),
    ("new", &[("M4 2 L14 2 L19 7 L19 13 M14 2 L14 7 L19 7 M4 2 L4 22 L12 22", false, INK), PLUS]),
    ("open", &[("M2 20 L2 4 L9 4 L11 7 L19 7 L19 10", false, INK), ("M2 20 L6 10 L23 10 L19 20 Z", true, PALE), ("M2 20 L6 10 L23 10 L19 20 Z", false, BLUE)]),
    ("save", &[("M3 3 L18 3 L21 6 L21 21 L3 21 Z", false, INK), ("M7 3 L16 3 L16 9 L7 9 Z", true, BLUE), ("M7 13 L17 13 L17 21 L7 21 Z", true, PALE)]),
    ("save-as", &[("M3 3 L16 3 L19 6 L19 12 M3 3 L3 19 L10 19", false, INK), ("M7 3 L14 3 L14 8 L7 8 Z", true, BLUE), ("M12 21 L13 17 L20 10 L23 13 L16 20 Z", true, 0xD69E2E)]),
    ("pdf", &[("M5 2 L15 2 L20 7 L20 22 L5 22 Z M15 2 L15 7 L20 7", false, INK), ("M8 12 L17 12 L17 18 L8 18 Z", true, RED)]),
    ("print", &[("M6 9 L6 2 L18 2 L18 9", false, INK), ("M2 9 L22 9 L22 17 L2 17 Z", true, PALE), ("M2 9 L22 9 L22 17 L18 17 M2 9 L2 17 L6 17 M6 14 L18 14 L18 22 L6 22 Z", false, INK)]),
    ("header", &[("M4 2 L20 2 L20 22 L4 22 Z", false, INK), ("M6 4 L18 4 L18 9 L6 9 Z", true, BLUE), ("M7 13 L17 13 M7 17 L17 17", false, 0xB8C4D0)]),
    ("footer", &[("M4 2 L20 2 L20 22 L4 22 Z", false, INK), ("M6 15 L18 15 L18 20 L6 20 Z", true, BLUE), ("M7 7 L17 7 M7 11 L17 11", false, 0xB8C4D0)]),
    ("page-number", &[("M4 2 L20 2 L20 22 L4 22 Z", false, INK), ("M10 7 L9 17 M15 7 L14 17 M7 10 L17 10 M7 14 L17 14", false, BLUE)]),
    ("date", &[("M3 5 L21 5 L21 21 L3 21 Z", false, INK), ("M3 5 L21 5 L21 10 L3 10 Z", true, BLUE), ("M8 2 L8 6 M16 2 L16 6 M7 14 L9 14 M12 14 L14 14 M7 18 L9 18 M12 18 L14 18", false, INK)]),
    ("file", &[("M5 2 L15 2 L20 7 L20 22 L5 22 Z M15 2 L15 7 L20 7", false, INK), ("M8 12 L17 12 M8 16 L17 16", false, BLUE)]),
    ("before", &[("M14 4 L6 12 L14 20", false, INK), ("M6 12 L20 12", false, INK)]),
    ("after", &[("M10 4 L18 12 L10 20", false, INK), ("M4 12 L18 12", false, INK)]),
    ("replace", &[("M10 4 L18 12 L10 20", false, BLUE), ("M4 12 L18 12 M21 4 L21 20", false, BLUE)]),
];

fn path(d: &str) -> Option<Path> {
    let mut b = PathBuilder::new();
    let mut words = d.split_whitespace();
    while let Some(w) = words.next() {
        let (kind, first) = w.split_at(1);
        if kind == "Z" {
            b.close();
            continue;
        }
        let mut n = |first: Option<&str>| first.or_else(|| words.next())?.parse::<f32>().ok();
        let (x, y) = (n(Some(first))?, n(None)?);
        match kind {
            "M" => b.move_to(x, y),
            "L" => b.line_to(x, y),
            "C" => {
                let (x1, y1, x2, y2) = (n(None)?, n(None)?, n(None)?, n(None)?);
                b.cubic_to(x, y, x1, y1, x2, y2);
            }
            _ => return None,
        }
    }
    b.finish()
}

/// The names of all icons.
pub fn icons() -> impl Iterator<Item = &'static str> {
    ICONS.iter().map(|(n, _)| *n)
}

/// An icon of `size` by `size` pixels on nothing.
pub fn icon(name: &str, size: u32) -> Option<Pixmap> {
    let shapes = ICONS.iter().find(|(n, _)| *n == name)?.1;
    let mut p = Pixmap::new(size, size)?;
    let t = Transform::from_scale(size as f32 / 24.0, size as f32 / 24.0);
    for (d, filled, color) in shapes {
        let path = path(d)?;
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color_rgba8((color >> 16) as u8, (color >> 8) as u8, *color as u8, 255);
        if *filled {
            p.fill_path(&path, &paint, FillRule::Winding, t, None);
        } else {
            let stroke = Stroke {
                width: 1.8,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            p.stroke_path(&path, &paint, &stroke, t, None);
        }
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_drawn() {
        for n in icons() {
            let p = icon(n, 48).unwrap_or_else(|| panic!("{n}"));
            assert!(p.pixels().iter().filter(|p| p.alpha() > 0).count() > 100, "{n}");
        }
        assert!(icon("unknown", 24).is_none());
    }
}
