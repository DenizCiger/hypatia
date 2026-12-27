//! The paragraphs of a text as the layout wants them: how far each is moved in, and the bullets
//! and numbers of its lists.
use hypatia_edit::indents;
use hypatia_layout::Paragraph;
use hypatia_model::{Opens, Text};

/// Room for the marker of an item, in lines of text (measured in Mathcad).
const BULLET: f32 = 2.0;
const NUMBER: f32 = 3.0;

/// `line` is the height of a line of text.
pub fn paragraphs(t: &Text, line: f32) -> Vec<Paragraph> {
    // The number reached in each list around the paragraph before.
    let mut numbers: Vec<usize> = vec![];
    let mut out = vec![];
    for (i, p) in t.paragraphs.iter().enumerate() {
        let format = t.formats.get(i);
        let lists = format.map_or(&[][..], |f| &f.lists);
        let opened = lists.iter().any(|l| l.opens == Opens::List);
        let gap = i > 0 && (opened || lists.len() < numbers.len());
        numbers.truncate(lists.len());
        let mut left = 0.0;
        let mut marker = None;
        for (k, l) in lists.iter().enumerate() {
            let kind = l.marker();
            left += line * if is_number(kind) { NUMBER } else { BULLET };
            match l.opens {
                Opens::Nothing => continue,
                Opens::Item if k < numbers.len() => {
                    numbers.truncate(k + 1);
                    numbers[k] += 1;
                }
                _ => {
                    numbers.truncate(k);
                    numbers.push(l.start());
                }
            }
            marker = Some(sign(kind, numbers[k])).filter(|s| !s.is_empty());
        }
        let (first, margin) = format.map_or((0.0, 0.0), |f| indents(&f.attrs));
        out.push(Paragraph {
            text: p.clone(),
            left: left + margin as f32,
            first: first as f32,
            marker,
            gap,
        });
    }
    out
}

fn is_number(kind: &str) -> bool {
    matches!(kind, "Decimal" | "LowerLatin" | "UpperLatin" | "LowerRoman" | "UpperRoman")
}

/// The marker of item `n`, with the names of XAML.
fn sign(kind: &str, n: usize) -> String {
    match kind {
        "Decimal" => format!("{n}."),
        "LowerLatin" => format!("{}.", latin(n)),
        "UpperLatin" => format!("{}.", latin(n).to_uppercase()),
        "LowerRoman" => format!("{}.", roman(n)),
        "UpperRoman" => format!("{}.", roman(n).to_uppercase()),
        "Circle" => "◦".into(),
        "Square" => "▪".into(),
        "Box" => "□".into(),
        "None" => String::new(),
        _ => "•".into(),
    }
}

/// `a` to `z`, then `aa`.
fn latin(mut n: usize) -> String {
    let mut s = vec![];
    while n > 0 {
        s.push(char::from(b'a' + ((n - 1) % 26) as u8));
        n = (n - 1) / 26;
    }
    s.iter().rev().collect()
}

fn roman(mut n: usize) -> String {
    if n == 0 || n > 3999 {
        return n.to_string();
    }
    let signs = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut s = String::new();
    for (v, sign) in signs {
        while n >= v {
            s += sign;
            n -= v;
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use hypatia_model::{ListLevel, ParagraphFormat};

    #[test]
    fn markers_and_gaps() {
        let level = |opens, kind: &str, more: &str| ListLevel {
            opens,
            list: format!(" MarkerStyle=\"{kind}\"{more}"),
            item: String::new(),
        };
        use Opens::{Item, List, Nothing};
        let rows = [
            vec![],
            vec![level(List, "Decimal", " StartIndex=\"9\"")],
            vec![level(Item, "Decimal", "")],
            vec![level(Nothing, "Decimal", "")],
            vec![level(Nothing, "Decimal", ""), level(List, "Disc", "")],
            vec![level(Nothing, "Decimal", ""), level(Item, "Disc", "")],
            vec![level(Item, "Decimal", "")],
            vec![level(List, "LowerRoman", "")],
            vec![],
        ];
        let t = Text {
            paragraphs: vec![String::new(); rows.len()],
            formats: rows
                .into_iter()
                .map(|lists| ParagraphFormat { lists, ..ParagraphFormat::default() })
                .collect(),
            ..Text::default()
        };
        let p = paragraphs(&t, 10.0);
        let marks: Vec<_> = p.iter().map(|p| p.marker.as_deref().unwrap_or("")).collect();
        assert_eq!(marks, ["", "9.", "10.", "", "•", "•", "11.", "i.", ""]);
        let gaps: Vec<_> = p.iter().map(|p| p.gap).collect();
        assert_eq!(gaps, [false, true, false, false, true, false, true, true, true]);
        let left: Vec<_> = p.iter().map(|p| p.left).collect();
        assert_eq!(left, [0.0, 30.0, 30.0, 30.0, 50.0, 50.0, 30.0, 30.0, 0.0]);
        assert_eq!((latin(28).as_str(), roman(1994).as_str()), ("ab", "mcmxciv"));
    }
}
