use crate::font::face;
use crate::room::Inline;
use crate::{Block, FaceId, Ink, Item};
use hypatia_model::FORMULA;

/// Noto Sans is wider than Tahoma, whose widths the characters get (see [`crate::tahoma`]).
const FIT: f32 = 0.93;
/// Line height per font size, as Mathcad's boxes grow.
pub const LINE: f32 = 1.2071;

/// Room on both sides of a formula in a text.
const BESIDE: f32 = 2.7;
/// Room above and below a formula in its frame.
const PAD: f32 = 4.0;

/// How far the frame Mathcad draws around a formula reaches over and under the baseline.
/// Mathcad's fractions are higher than the ones drawn here, each level 21.6 instead of 19.3; the
/// numbers fit the rows recorded for fractions up to four levels.
pub fn frame_extent(b: &Block) -> (f32, f32) {
    let (above, below) = (b.ascent + PAD, b.descent + PAD);
    (
        if above > 17.0 { 1.121 * above + 2.0 } else { above },
        if below > 10.0 { 1.121 * below + 3.9 } else { below },
    )
}

/// The width a formula takes in a text.
pub fn inline_width(b: &Block) -> f32 {
    b.width + 2.0 * BESIDE
}

/// A paragraph to lay out. A `\n` in it breaks the line, a [`FORMULA`] stands for the next
/// formula.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Paragraph {
    pub text: String,
    /// Room on the left, and more of it in the first line.
    pub left: f32,
    pub first: f32,
    /// The bullet or number of an item, left of the text.
    pub marker: Option<String>,
    /// An empty line before it.
    pub gap: bool,
}

/// One line as drawn. Places are counted through the whole text: one for each character or
/// formula, and one for the end of each paragraph.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    pub start: usize,
    /// The place after its last character. A line that was only wrapped ends where the next starts.
    pub end: usize,
    /// x of every place from `start` to `end`.
    pub xs: Vec<f32>,
    /// Its baseline below the first one.
    pub y: f32,
    /// How far it reaches over and under its baseline.
    pub above: f32,
    pub below: f32,
}

/// Paragraphs and what they became.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextBlock {
    /// Its baseline is that of the first line.
    pub block: Block,
    pub lines: Vec<TextLine>,
    /// The left end of each formula's baseline.
    pub places: Vec<(f32, f32)>,
}

/// Paragraphs wrapped to `width`, and where every character and formula went.
pub fn text(paragraphs: &[Paragraph], formulas: &[Inline], width: f32, size: f32) -> TextBlock {
    // Noto Sans has no arrows and few signs of mathematics; the other font has them.
    let glyph = |c: char| {
        [FaceId::Text, FaceId::Math].into_iter().find_map(|id| Some((id, face(id).glyph(c)?)))
    };
    let tab = 4.0 * size;
    let plain = (size, (LINE - 1.0) * size);
    let full = size;
    let size = size * FIT;
    let mut out = TextBlock { block: Block { width, ..Block::default() }, ..TextBlock::default() };
    let draw = |out: &mut Block, c: char, x: f32, y: f32| {
        if !c.is_whitespace()
            && let Some((face, g)) = glyph(c)
        {
            let ink = Ink::Text;
            // In the middle of the room Tahoma gives it.
            let free = crate::tahoma::width(c)
                .map_or(0.0, |w| w * full - crate::font::face(face).advance(g, size));
            let x = x + free / 2.0;
            out.items.push(Item::Glyph {
                face,
                id: g.0,
                x,
                y,
                size,
                slanted: false,
                turned: false,
                ink,
            });
        }
    };
    let own = |c: char| glyph(c).map_or(0.5 * size, |(id, g)| face(id).advance(g, size));
    let advance = |c: char| crate::tahoma::width(c).map_or_else(|| own(c), |w| w * full);
    // Tab stops count from where the paragraph begins, not from the frame.
    let step = |c: char, x: f32, left: f32, formula: Option<&Inline>| match (c, formula) {
        ('\t', _) => left + (((x - left) / tab).floor() + 1.0) * tab,
        (FORMULA, Some(f)) => x + inline_width(&f.block),
        _ => x + advance(c),
    };
    let mut at = 0;
    // The next formula, and the upper edge of the next line.
    let mut next = 0;
    let mut top = 0.0;
    let none = [Paragraph::default()];
    for p in if paragraphs.is_empty() { &none } else { paragraphs } {
        if p.gap {
            top += plain.0 + plain.1;
        }
        let mut fresh = true;
        for part in p.text.split('\n') {
            let chars: Vec<char> = part.chars().collect();
            let mut from = 0;
            loop {
                let begin = p.left + if fresh { p.first } else { 0.0 };
                let mut xs = vec![begin];
                let mut x = begin;
                let mut after_space = None;
                let mut i = from;
                let mut f = next;
                while let Some(&c) = chars.get(i) {
                    let formula = c == FORMULA;
                    let to = step(c, x, p.left, formulas.get(f).filter(|_| formula));
                    let tabbed = i > from && chars[i - 1] == '\t';
                    if (c == '\t' || !c.is_whitespace()) && to > width && i > from {
                        // At the last space or formula, or inside a word too long for a line.
                        let here = c == '\t' || formula && !tabbed;
                        i = if here { i } else { after_space.unwrap_or(i) };
                        break;
                    }
                    f += usize::from(formula);
                    // A tab goes to the next line with the word behind it.
                    if c == '\t' && i > from {
                        after_space = Some(i);
                    }
                    x = to;
                    xs.push(x);
                    i += 1;
                    if c != '\t' && (c.is_whitespace() || formula) {
                        after_space = Some(i);
                    }
                }
                xs.truncate(i - from + 1);
                let row = &chars[from..i];
                let count = row.iter().filter(|c| **c == FORMULA).count();
                let inside =
                    &formulas[next.min(formulas.len())..(next + count).min(formulas.len())];
                // A line of formulas alone is only as high as they are.
                let least = if count > 0 && count == row.len() { (0.0, 0.0) } else { plain };
                let (above, below) =
                    inside.iter().fold(least, |(a, b), f| (a.max(f.above), b.max(f.below)));
                let first = out.lines.first().map_or(above, |l| l.above);
                let y = top + above - first;
                top += above + below;
                let mut inside = inside.iter();
                for (&c, &x) in row.iter().zip(&xs) {
                    if c != FORMULA {
                        draw(&mut out.block, c, x, y);
                    } else if let Some(f) = inside.next() {
                        out.places.push((x + BESIDE, y));
                        out.block.absorb(Block { marks: vec![], ..f.block.clone() }, x + BESIDE, y);
                    }
                }
                next += count;
                if let Some(m) = p.marker.as_ref().filter(|_| fresh) {
                    let mut x = p.left - 0.6 * full - m.chars().map(advance).sum::<f32>();
                    for c in m.chars() {
                        draw(&mut out.block, c, x, y);
                        x += advance(c);
                    }
                }
                fresh = false;
                out.lines.push(TextLine { start: at + from, end: at + i, xs, y, above, below });
                from = i;
                if i >= chars.len() {
                    break;
                }
            }
            at += chars.len() + 1;
        }
    }
    out.block.ascent = out.lines.first().map_or(plain.0, |l| l.above);
    out.block.descent = top - out.block.ascent;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(all: &[&str]) -> Vec<Paragraph> {
        all.iter().map(|s| Paragraph { text: (*s).into(), ..Paragraph::default() }).collect()
    }

    #[test]
    fn wraps_at_words() {
        let p = plain(&["eins zwei drei vier"]);
        let wide = text(&p, &[], 1000.0, 16.0).block;
        let TextBlock { block: narrow, lines, .. } = text(&p, &[], 60.0, 16.0);
        assert_eq!(wide.items.len(), narrow.items.len());
        assert!(narrow.height() > 2.0 * wide.height());
        assert!(lines.windows(2).all(|w| w[0].end == w[1].start));
        assert!(lines.iter().all(|l| l.xs.len() == l.end - l.start + 1));
        assert_eq!(lines.last().map(|l| l.end), Some(19));
    }

    #[test]
    fn signs_noto_sans_lacks_are_drawn() {
        assert_eq!(text(&plain(&["a→≤∞"]), &[], 1000.0, 16.0).block.items.len(), 4);
    }

    #[test]
    fn empty_paragraphs_take_a_line() {
        let a = text(&plain(&["a", "", "b\nc"]), &[], 100.0, 16.0);
        assert!((a.block.height() - 4.0 * LINE * 16.0).abs() < 0.1);
        let places: Vec<_> = a.lines.iter().map(|l| (l.start, l.end)).collect();
        assert_eq!(places, [(0, 1), (2, 2), (3, 4), (5, 6)]);
    }

    #[test]
    fn a_word_wider_than_the_box_is_split() {
        assert_eq!(text(&plain(&["abc"]), &[], 1.0, 16.0).lines.len(), 3);
    }

    /// Heights Mathcad Prime 11 stored for such texts (2026-12-23), without the 2 of its frame.
    #[test]
    fn formulas_make_lines_as_high_as_in_mathcad() {
        use crate::{Shown, math};
        use hypatia_model::{Expr, Op};
        const SIZE: f32 = 14.666_667;
        let div = |a, b| Expr::apply(Op::Div, [a, b]);
        let set = |e: Expr| Inline::new(&e, math(&e, &Shown::default(), SIZE), SIZE);
        let x = || set(Expr::id("x"));
        let half = || set(div(Expr::id("a"), Expr::id("b")));
        let high = |p: &[&str], f: &[Inline]| text(&plain(p), f, 500.0, SIZE).block.height();
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.6, "{a} instead of {b}");
        near(high(&["Sei \u{FFFC}"], &[x()]), 19.073);
        near(high(&["L1\nb \u{FFFC}\u{FFFC}", "\u{FFFC}"], &[x(), x(), x()]), 54.377);
        near(high(&["kurz \u{FFFC}\u{FFFC}"], &[x(), half()]), 39.2);
        let deep = set(div(Expr::id("a"), div(Expr::id("b"), Expr::id("d"))));
        near(high(&["kurz \u{FFFC}\u{FFFC}", "neu \u{FFFC}"], &[x(), half(), deep]), 100.0);
        let of = |e: Expr| high(&["a \u{FFFC}"], &[set(e)]) + 2.0;
        let ab = || div(Expr::id("a"), Expr::id("b"));
        let ones =
            |rows, cols| Expr::Matrix { rows, cols, items: vec![Expr::real("1"); rows * cols] };
        let sub = hypatia_model::Ident::with_sub("x", "1");
        let solve = |e| Expr::SymEval {
            expr: Box::new(e),
            command: Some(Box::new(Expr::id("solve"))),
            result: None,
        };
        let index = Expr::apply(Op::Index, [Expr::id("y")]);
        near(of(Expr::apply(Op::Pow, [Expr::id("x"), Expr::real("2")])), 21.8);
        near(of(Expr::Id { name: sub, label: None, contextual: false }), 23.3);
        near(of(Expr::call(index, [Expr::real("2")])), 32.3);
        near(of(Expr::apply(Op::Sqrt, [Expr::id("a")])), 26.4);
        near(of(Expr::apply(Op::Sqrt, [ab()])), 44.0);
        near(of(Expr::apply(Op::Abs, [ab()])), 41.2);
        near(of(ones(2, 2)), 38.2);
        near(of(ones(3, 1)), 56.8);
        near(of(solve(Expr::id("x"))), 33.2);
        near(of(solve(ab())), 45.2);
        // A formula moves as a whole to the next line, and the text behind it goes on there.
        let t = text(&plain(&["eins \u{FFFC} vier"]), &[half()], 40.0, SIZE);
        assert_eq!(t.lines.iter().map(|l| l.start).collect::<Vec<_>>(), [0, 5, 7]);
        assert_eq!(t.places.len(), 1);
        assert_eq!((t.places[0].0, t.places[0].1), (BESIDE, t.lines[1].y));
        // In the first line it moves the text down, not up.
        let t = text(&plain(&["a \u{FFFC}"]), &[half()], 500.0, SIZE);
        assert!(t.lines[0].y == 0.0 && t.block.ascent > 20.0);
    }

    #[test]
    fn items_have_their_marker_beside_and_room_around_the_list() {
        let mut p = plain(&["a", "b", "c d"]);
        (p[1].left, p[1].marker, p[1].gap) = (35.4, Some("•".into()), true);
        (p[2].left, p[2].marker, p[2].first) = (35.4, Some("10.".into()), 20.0);
        let t = text(&p, &[], 60.0, 16.0);
        assert_eq!(t.lines.len(), 4);
        assert_eq!((t.lines[2].xs[0], t.lines[3].xs[0]), (55.4, 35.4));
        assert!((t.lines[1].y - 2.0 * LINE * 16.0).abs() < 0.1);
        assert_eq!(t.block.items.len(), 4 + 1 + 3);
    }

    #[test]
    fn tab_stops_count_from_the_start_of_the_paragraph() {
        let mut p = plain(&["c\td", "c\td"]);
        p[1].left = 53.1;
        let t = text(&p, &[], 500.0, 16.0);
        assert_eq!((t.lines[0].xs[2], t.lines[1].xs[2]), (64.0, 53.1 + 64.0));
        // The line breaks in front of a tab, not behind it.
        let starts = |s| -> Vec<_> {
            text(&plain(&[s]), &[], 186.0, 14.666_667).lines.iter().map(|l| l.start).collect()
        };
        assert_eq!(starts("a\t\tabcdefghijklm"), [0, 2]);
        assert_eq!(starts("a\tb\tc\tabcd"), [0, 5]);
        assert_eq!(starts("a\tabcdefghijklmnopqrstuv").len(), 3);
        // One past the edge begins the next line itself.
        assert_eq!(starts("a\t\t\t\t"), [0, 4]);
        assert_eq!(starts("a\t\t\t\t\tb"), [0, 4]);
        // A formula stays with the tab before it.
        use crate::{Shown, math};
        let e = hypatia_model::Expr::id("xxxxxxxx");
        let f = Inline::new(&e, math(&e, &Shown::default(), 14.666_667), 14.666_667);
        let t = text(&plain(&["a\t\t\t\u{FFFC}"]), &[f], 186.0, 14.666_667);
        assert_eq!(t.lines.iter().map(|l| l.start).collect::<Vec<_>>(), [0, 3]);
        // A formula may be the only thing behind a leading tab, however narrow the text is.
        assert_eq!(text(&plain(&["\ta"]), &[], 1.0, 16.0).lines.len(), 2);
    }
}
