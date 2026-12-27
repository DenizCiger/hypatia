use crate::font::{Face, face};
use crate::{Block, FaceId, Ink, Item, Mark};
use hypatia_model::{Expr, Ident, Label, NO_RESULT, Op, RawXml, Side, Strength, strength};
use std::cell::RefCell;

/// What to show after an evaluation `=`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shown {
    pub mantissa: Option<String>,
    pub exponent: Option<i32>,
    /// The imaginary part of a complex result: minus sign, mantissa with its `i`, exponent.
    pub tail: Option<(bool, String, Option<i32>)>,
    /// A matrix result: rows, columns and the entries down the columns.
    pub matrix: Option<(usize, usize, Vec<Shown>)>,
    /// The number of the first row and column (`ORIGIN`), if a matrix not all of which is seen shows the numbers of its
    /// rows and columns beside it, as Mathcad does while the formula is edited.
    pub first: Option<i64>,
    /// While the formula is edited the empty place for a unit is seen behind the result.
    pub unit: bool,
}

impl Shown {
    /// What is shown as an expression, for the cursor and for copying: of a matrix only the rows
    /// and columns that are seen, of a matrix in a matrix its size as `Raw`, and [`NO_RESULT`] if there is no result.
    pub fn expr(&self) -> Expr {
        if let Some((rows, cols, cells)) = &self.matrix {
            let (r, c) = ((*rows).min(MOST), (*cols).min(MOST));
            let at = (0..c).flat_map(|c| (0..r).map(move |r| c * rows + r));
            let cell = |i| cells.get(i).map_or(Expr::Placeholder, |s: &Shown| s.expr());
            return Expr::Matrix { rows: r, cols: c, items: at.map(cell).collect() };
        }
        let raw = |s: &str| Expr::Raw(RawXml(s.into()));
        let signed = |s: &str, f: &dyn Fn(&str) -> Expr| match s.strip_prefix(['-', '−']) {
            Some(s) => Expr::apply(Op::Neg, [f(s)]),
            None => f(s),
        };
        let digits = |s: &str| match s.strip_suffix('%') {
            Some(s) => Expr::apply(Op::Percent, [Expr::real(s)]),
            None => Expr::real(s),
        };
        let number = |m: &str, exponent: Option<i32>| {
            let m = signed(m, &digits);
            let ten = |e: i32| match e {
                // As in Mathcad `5·10`, without the 1.
                1 => Expr::real("10"),
                e => {
                    let e = signed(&e.to_string(), &|s| Expr::real(s));
                    Expr::apply(Op::Pow, [Expr::real("10"), e])
                }
            };
            match exponent {
                Some(e) => Expr::apply(Op::Mult, [m, ten(e)]),
                None => m,
            }
        };
        let first = match self.mantissa.as_deref() {
            None => return raw(NO_RESULT),
            Some(m) if m == NO_RESULT || m.starts_with('[') => return raw(m),
            Some(m) => match m.strip_prefix('"').and_then(|m| m.strip_suffix('"')) {
                Some(s) => return Expr::Str(s.into()),
                None => number(m, self.exponent),
            },
        };
        match &self.tail {
            Some((minus, m, e)) => {
                let op = if *minus { Op::Minus } else { Op::Plus };
                Expr::apply(op, [first, number(m, *e)])
            }
            None => first,
        }
    }
}

/// Where a grid has its rows (their baselines) and columns (their middles).
#[derive(Default)]
struct Places {
    rows: Vec<f32>,
    cols: Vec<f32>,
    width: f32,
}

struct Cx<'a> {
    f: &'static Face,
    shown: &'a Shown,
    /// Path of the node being laid out.
    path: RefCell<Vec<usize>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Upright,
    Italic,
    Bold,
}

/// The bundled font is wider than the one worksheets were laid out with; at this factor the widths
/// Mathcad stored in real files are matched on average, so neighbouring regions do not collide.
const FIT: f32 = 0.88;

/// Rows and columns of a result that are shown.
pub const MOST: usize = 12;

/// Size of a literal subscript. Mathcad's are small, about this.
const LITERAL_SUB: f32 = 0.7;

pub fn math(e: &Expr, shown: &Shown, size: f32) -> Block {
    let line = size;
    let size = size * FIT;
    let cx = Cx { f: face(FaceId::Math), shown, path: RefCell::default() };
    let mut b = cx.expr(e, size);
    // Every line is at least as high as ordinary text, so baselines of neighbours agree.
    b.ascent = b.ascent.max(0.8 * line);
    b.descent = b.descent.max(0.24 * line);
    b
}

/// Mathematical alphanumeric of `c`, if Unicode has one.
fn styled(c: char, style: Style) -> Option<char> {
    let at = |base: u32, from: char| char::from_u32(base + (c as u32 - from as u32));
    match (style, c) {
        (Style::Italic, 'h') => Some('ℎ'),
        (Style::Italic, 'a'..='z') => at(0x1D44E, 'a'),
        (Style::Italic, 'A'..='Z') => at(0x1D434, 'A'),
        (Style::Italic, 'α'..='ω') => at(0x1D6FC, 'α'),
        (Style::Bold, 'a'..='z') => at(0x1D41A, 'a'),
        (Style::Bold, 'A'..='Z') => at(0x1D400, 'A'),
        _ => None,
    }
}

impl Cx<'_> {
    /// Text and the x of each place between its characters.
    fn chars_at(&self, s: &str, style: Style, ink: Ink, size: f32) -> (Block, Vec<f32>) {
        let whole = self.chars(s, style, ink, size);
        let mut stops = vec![0.0];
        let mut x = 0.0;
        for item in whole.items.iter().skip(1) {
            if let Item::Glyph { x: gx, .. } = item {
                x = *gx;
            }
            stops.push(x);
        }
        stops.push(whole.width);
        // Characters without a glyph leave gaps in `items`; fall back to even spacing.
        let n = s.chars().count();
        if stops.len() != n + 1 {
            stops = (0..=n).map(|i| whole.width * i as f32 / n.max(1) as f32).collect();
        }
        (whole, stops)
    }

    fn chars(&self, s: &str, style: Style, ink: Ink, size: f32) -> Block {
        // Math italics are spaced for single letters; words look better as slanted text.
        let word = s.chars().nth(1).is_some();
        Block::row(s.chars().map(|c| {
            let c = if c == '-' { '−' } else { c };
            let plain = style == Style::Italic && word;
            let fancy = styled(c, style).filter(|_| !plain).and_then(|m| self.f.glyph(m));
            // No italic form (ä, ß): slant the upright one.
            let slanted = fancy.is_none() && style == Style::Italic && c.is_alphabetic();
            match fancy.or_else(|| self.f.glyph(c)) {
                Some(g) => self.f.block(FaceId::Math, g, size, ink, slanted),
                None => match face(FaceId::Text).glyph(c) {
                    Some(g) => face(FaceId::Text).block(FaceId::Text, g, size, ink, slanted),
                    None => Block::space(0.5 * size),
                },
            }
        }))
    }

    fn sign(&self, s: &str, size: f32) -> Block {
        self.chars(s, Style::Upright, Ink::Text, size)
    }

    fn axis(&self, size: f32) -> f32 {
        self.f.constant(size, |c| c.axis_height())
    }

    /// Lay out child `i` of the current node.
    fn at(&self, i: usize, f: impl FnOnce() -> Block) -> Block {
        self.path.borrow_mut().push(i);
        let b = f();
        self.path.borrow_mut().pop();
        b
    }

    fn mark(&self, b: &mut Block, stops: Vec<f32>, sub: Vec<f32>, sub_dy: f32) {
        b.marks.push(Mark {
            path: self.path.borrow().clone(),
            x: 0.0,
            y: 0.0,
            width: b.width,
            ascent: b.ascent,
            descent: b.descent,
            stops,
            sub,
            sub_dy,
        });
    }

    fn child(&self, e: &Expr, min: Strength, size: f32) -> Block {
        let b = self.expr(e, size);
        if strength(e) < min { self.fence('(', b, ')', size) } else { b }
    }

    /// The operand `i` of `op`, in brackets if the formula would read differently without them.
    fn operand(&self, op: Op, i: usize, e: &Expr, size: f32) -> Block {
        let b = self.expr(e, size);
        if needs_brackets(op, i, e) { self.fence('(', b, ')', size) } else { b }
    }

    /// What is called: a name, or something in brackets.
    fn called(&self, e: &Expr, size: f32) -> Block {
        let b = self.expr(e, size);
        if binds(e) <= SIGN { self.fence('(', b, ')', size) } else { b }
    }

    /// `b` between delimiters that grow with it.
    fn fence(&self, open: char, b: Block, close: char, size: f32) -> Block {
        let axis = self.axis(size);
        let reach = (b.ascent - axis).max(b.descent + axis);
        let delim = |c| {
            let d = self.f.stretched(c, 2.0 * reach, size);
            // Centre on the axis.
            let dy = (d.ascent - d.descent) / 2.0 - axis;
            let mut out = Block::default();
            out.push(d, dy);
            out
        };
        Block::row([delim(open), b, delim(close)])
    }

    fn ident(&self, name: &Ident, label: Option<&Label>, size: f32) -> Block {
        let (style, ink) = match label {
            Some(Label::Function) => (Style::Upright, Ink::Text),
            Some(Label::Keyword) => (Style::Bold, Ink::Text),
            Some(Label::Constant) => (Style::Italic, Ink::Constant),
            Some(Label::Unit) => (Style::Italic, Ink::Unit),
            Some(Label::Other(l)) if l == "SYSTEM" => (Style::Bold, Ink::Text),
            Some(Label::Variable | Label::Other(_)) | None => (Style::Italic, Ink::Text),
        };
        let (mut b, stops) = self.chars_at(&name.base, style, ink, size);
        let (mut sub_stops, mut down) = (vec![], 0.0);
        if let Some(sub) = &name.sub {
            let small = size * LITERAL_SUB;
            down = self.f.constant(size, |c| c.subscript_shift_down());
            b.push(Block::space(0.04 * size), 0.0);
            let start = b.width;
            let (s, st) = self.chars_at(sub, style, ink, small);
            sub_stops = st.into_iter().map(|x| x + start).collect();
            b.push(s, down);
        }
        // An empty name still needs room for the cursor.
        b.ascent = b.ascent.max(0.7 * size);
        self.mark(&mut b, stops, sub_stops, down);
        b
    }

    /// Items separated by commas; the first is child `first` of the current node.
    fn list(&self, items: &[Expr], first: usize, size: f32) -> Block {
        let mut out = Block::default();
        for (i, e) in items.iter().enumerate() {
            if i > 0 {
                out.push(self.sign(",", size), 0.0);
                out.push(Block::space(0.25 * size), 0.0);
            }
            out.push(self.at(first + i, || self.child(e, 2, size)), 0.0);
        }
        out
    }

    /// Solutions as a column vector in square brackets, as Mathcad shows them.
    fn column(&self, items: &[Expr], size: f32) -> Block {
        let blocks: Vec<Block> =
            items.iter().enumerate().map(|(i, e)| self.at(i, || self.expr(e, size))).collect();
        let gap = 0.3 * size;
        let width = blocks.iter().map(|b| b.width).fold(0.0, f32::max) + 0.2 * size;
        let total = blocks.iter().map(|b| b.ascent + b.descent).sum::<f32>()
            + gap * (blocks.len() - 1) as f32;
        let axis = self.axis(size);
        let mut out = Block {
            width,
            ascent: axis + total / 2.0,
            descent: total / 2.0 - axis,
            ..Block::default()
        };
        let mut y = -(axis + total / 2.0);
        for b in blocks {
            let (w, a, d) = (b.width, b.ascent, b.descent);
            out.absorb(b, (width - w) / 2.0, y + a);
            y += a + d + gap;
        }
        self.fence('[', out, ']', size)
    }

    /// Cells (down the columns) in a grid between square brackets. A cell with an anchor puts that place
    /// (its decimal point) under those of its column; columns without any are centred. A row is as high as
    /// a line of text, or more if what is in it is higher; the distances are Mathcad's.
    fn grid(
        &self,
        rows: usize,
        cols: usize,
        blocks: Vec<(Block, Option<f32>)>,
        size: f32,
    ) -> Block {
        self.places_in_grid(rows, cols, blocks, size, &mut Places::default())
    }

    fn places_in_grid(
        &self,
        rows: usize,
        cols: usize,
        blocks: Vec<(Block, Option<f32>)>,
        size: f32,
        places: &mut Places,
    ) -> Block {
        let line = size / FIT;
        let col_gap = 0.5 * line;
        let axis = self.axis(size);
        let at = |r: usize, c: usize| blocks.get(c * rows + r);
        // Width of each column, and of its part before the anchors.
        let widths: Vec<(f32, Option<f32>)> = (0..cols)
            .map(|c| {
                let col = || (0..rows).filter_map(|r| at(r, c));
                let anchored: Option<Vec<(f32, f32)>> =
                    col().map(|(b, a)| a.map(|a| (a, b.width - a))).collect();
                match anchored {
                    Some(v) => {
                        let left = v.iter().map(|p| p.0).fold(0.0, f32::max);
                        (left + v.iter().map(|p| p.1).fold(0.0, f32::max), Some(left))
                    }
                    None => (col().map(|(b, _)| b.width).fold(0.0, f32::max), None),
                }
            })
            .collect();
        let half = 1.1625 * line / 2.0;
        // Fractions stand further apart than lines of text.
        let room = |b: &Block| if b.height() > 1.5 * line { 0.28 * line } else { 0.0 };
        let heights: Vec<(f32, f32)> = (0..rows)
            .map(|r| {
                (0..cols)
                    .filter_map(|c| at(r, c))
                    .fold((axis + half, half - axis), |(a, d), (b, _)| {
                        (a.max(b.ascent + room(b)), d.max(b.descent + room(b)))
                    })
            })
            .collect();
        let total_w =
            widths.iter().map(|w| w.0).sum::<f32>() + col_gap * cols.saturating_sub(1) as f32;
        places.width = total_w;
        let total_h = heights.iter().map(|(a, d)| a + d).sum::<f32>();
        let mut out = Block {
            width: total_w,
            ascent: axis + total_h / 2.0,
            descent: total_h / 2.0 - axis,
            ..Block::default()
        };
        let mut blocks: Vec<_> = blocks.into_iter().map(Some).collect();
        let mut y = -(axis + total_h / 2.0);
        for (r, (a, d)) in heights.iter().enumerate() {
            let mut x = 0.0;
            for (c, (width, left)) in widths.iter().enumerate() {
                if let Some((b, anchor)) = blocks.get_mut(c * rows + r).and_then(Option::take) {
                    let dx = match (left, anchor) {
                        (Some(left), Some(anchor)) => left - anchor,
                        _ => (width - b.width) / 2.0,
                    };
                    out.absorb(b, x + dx, y + a);
                }
                if r == 0 {
                    places.cols.push(x + width / 2.0);
                }
                x += width + col_gap;
            }
            places.rows.push(y + a);
            y += a + d;
        }
        self.fence('[', out, ']', size)
    }

    /// A result of which only a part is seen, with the numbers of its rows beside it and those of its columns
    /// (turned) above it, both only if some are left out. The number of the last one comes after the dots.
    fn numbered(
        &self,
        grid: Block,
        places: &Places,
        (rows, cols): (usize, usize),
        first: i64,
        size: f32,
    ) -> Block {
        let (line, small) = (size / FIT, 0.8 * size);
        let number = |i: usize| {
            self.chars(&(first + i as i64).to_string(), Style::Upright, Ink::Number, small)
        };
        let dots = || self.chars("⋮", Style::Upright, Ink::Number, small);
        let centre = |b: &Block| (b.ascent - b.descent) / 2.0;
        let axis = self.axis(size);
        let mut out = Block::default();
        let mut left = 0.0;
        if rows > MOST {
            let last = places.rows[MOST] + 0.95 * line;
            let beside: Vec<(Block, f32)> = (0..MOST)
                .map(|i| (number(i), places.rows[i]))
                .chain([(dots(), places.rows[MOST]), (number(rows - 1), last)])
                .collect();
            let width = beside.iter().map(|(b, _)| b.width).fold(0.0, f32::max);
            left = width + 0.8 * line;
            for (i, (b, y)) in beside.into_iter().enumerate() {
                let free = width - b.width;
                let x = 0.25 * line + if i == MOST { free / 2.0 } else { free };
                let y = y - axis + centre(&b);
                out.descent = out.descent.max(y + b.descent);
                out.absorb(b, x, y);
            }
        }
        if cols > MOST {
            let inner = left + (grid.width - places.width) / 2.0;
            let base = -grid.ascent - 0.2 * line;
            let above = (0..MOST)
                .map(|i| (number(i), places.cols[i]))
                .chain([(dots(), places.cols[MOST] - 0.35 * line)])
                .chain([(number(cols - 1), places.cols[MOST] + 0.65 * line)]);
            for (b, x) in above {
                let b = b.turned();
                out.ascent = out.ascent.max(b.ascent - base);
                let x = inner + x - b.width / 2.0;
                out.absorb(b, x, base);
            }
        }
        (out.width, out.ascent) = (left + grid.width, out.ascent.max(grid.ascent));
        out.descent = out.descent.max(grid.descent);
        out.absorb(grid, left, 0.0);
        out
    }

    /// Keyword lines one above the other, all beginning at the left as in Mathcad.
    fn stack(&self, items: &[Expr], size: f32) -> Block {
        let blocks: Vec<Block> =
            items.iter().enumerate().map(|(i, e)| self.at(i, || self.expr(e, size))).collect();
        let gap = 0.15 * size;
        let width = blocks.iter().map(|b| b.width).fold(0.0, f32::max);
        let last = blocks.last().map_or(0.0, |b| b.descent);
        let above: f32 = blocks.iter().map(|b| b.ascent + b.descent).sum::<f32>()
            + gap * blocks.len().saturating_sub(1) as f32
            - last;
        let mut out = Block { width, ascent: above, descent: last, ..Block::default() };
        let mut y = -above;
        for b in blocks {
            let (a, d) = (b.ascent, b.descent);
            out.absorb(b, 0.0, y + a);
            y += a + d + gap;
        }
        out
    }

    fn fraction(&self, num: Block, den: Block, size: f32) -> Block {
        let axis = self.axis(size);
        let rule = self.f.constant(size, |c| c.fraction_rule_thickness());
        let gap = self.f.constant(size, |c| c.fraction_numerator_gap_min()).max(0.34 * size);
        let w = num.width.max(den.width) + 0.2 * size;
        let up = axis + rule / 2.0 + gap + num.descent;
        let down = -axis + rule / 2.0 + gap + den.ascent;
        let (nx, dx) = ((w - num.width) / 2.0, (w - den.width) / 2.0);
        let mut out = Block {
            width: w,
            ascent: up + num.ascent,
            descent: down + den.descent,
            items: vec![Item::Rule { x: 0.0, y: -axis - rule / 2.0, w, h: rule, ink: Ink::Text }],
            marks: vec![],
        };
        out.absorb(num, nx, -up);
        out.absorb(den, dx, down);
        let pad = || Block::space(0.08 * size);
        Block::row([pad(), out, pad()])
    }

    /// A sign of at least `height`, centred on the axis.
    fn big_sign(&self, c: char, height: f32, size: f32) -> Block {
        let d = self.f.stretched(c, height, size);
        let dy = (d.ascent - d.descent) / 2.0 - self.axis(size);
        let mut out = Block::default();
        out.push(d, dy);
        out
    }

    /// A big sign reaching `reach` up and down from the axis, with its limits over and under it.
    fn with_limits(&self, sign: Block, lower: Block, upper: Block, reach: f32, size: f32) -> Block {
        let axis = self.axis(size);
        let w = sign.width.max(upper.width).max(lower.width);
        let gap = 0.12 * size;
        let (up, down) = (reach + axis + gap + upper.descent, reach - axis + gap + lower.ascent);
        let mut out = Block {
            width: w,
            ascent: up + upper.ascent,
            descent: down + lower.descent,
            ..Block::default()
        };
        let (sw, uw, lw) = (sign.width, upper.width, lower.width);
        out.absorb(sign, (w - sw) / 2.0, 0.0);
        out.absorb(upper, (w - uw) / 2.0, -up);
        out.absorb(lower, (w - lw) / 2.0, down);
        out
    }

    /// `b` once more, without marks: the same text drawn a second time must not be hit by clicks.
    fn quiet_copy(&self, mut b: Block) -> Block {
        b.marks.clear();
        b
    }

    fn root(&self, b: Block, size: f32) -> Block {
        let rule = self.f.constant(size, |c| c.radical_rule_thickness());
        let gap = self.f.constant(size, |c| c.radical_display_style_vertical_gap());
        let inner = b.height() + gap;
        let r = self.f.stretched('√', inner + rule, size);
        let top = b.ascent + gap + rule;
        let mut out = Block::default();
        let dy = r.ascent - top;
        out.push(r, dy);
        let (x, w) = (out.width, b.width + 0.1 * size);
        out.items.push(Item::Rule { x, y: -top, w, h: rule, ink: Ink::Text });
        out.push(b, 0.0);
        out.push(Block::space(0.1 * size), 0.0);
        out.ascent = out.ascent.max(top);
        out
    }

    /// A root with its index tucked into the radical sign's crook.
    fn nth_root(&self, index: Block, b: Block, size: f32) -> Block {
        let root = self.root(b, size);
        // The font's RadicalDegreeBottomRaisePercent is 60 in most math fonts.
        let lift = root.descent - root.height() * 0.6;
        let (kern, dy) = ((index.width - 0.35 * size).max(0.0), lift - index.descent);
        let mut out = Block::default();
        out.push(index, dy);
        out.width = kern;
        out.push(root, 0.0);
        out
    }

    fn power(&self, base: Block, exp: Block, size: f32) -> Block {
        let shift = self.f.constant(size, |c| c.superscript_shift_up());
        let drop = self.f.constant(size, |c| c.superscript_baseline_drop_max());
        let bottom_min = self.f.constant(size, |c| c.superscript_bottom_min());
        let up = shift.max(base.ascent - drop).max(exp.descent + bottom_min);
        let mut out = base;
        out.push(Block::space(0.04 * size), 0.0);
        out.push(exp, -up);
        out
    }

    /// The comparison `=`, heavier than the evaluation `=`.
    fn bold_equals(&self, size: f32) -> Block {
        let (axis, w, h) = (self.axis(size), 0.62 * size, 0.13 * size);
        let gap = 0.15 * size;
        let bar = |y| Item::Rule { x: 0.0, y, w, h, ink: Ink::Text };
        Block {
            width: w,
            ascent: axis + gap / 2.0 + h,
            descent: 0.0,
            items: vec![bar(-axis - gap / 2.0 - h), bar(-axis + gap / 2.0)],
            marks: vec![],
        }
    }

    fn infix(&self, l: Block, sign: Block, r: Block, gap: f32) -> Block {
        Block::row([l, Block::space(gap), sign, Block::space(gap), r])
    }

    fn apply(&self, op: Op, args: &[Expr], size: f32) -> Block {
        // The part `i`, in brackets if it needs them there.
        let part = |i: usize| self.at(i, || self.operand(op, i, &args[i], size));
        match (op, args) {
            (Op::Div, [a, b]) => self.fraction(
                self.at(0, || self.expr(a, size)),
                self.at(1, || self.expr(b, size)),
                size,
            ),
            (Op::Pow, [_, b]) => {
                let small = size * self.f.script_factor();
                let base = part(0);
                self.power(base, self.at(1, || self.expr(b, small)), size)
            }
            (Op::Sqrt, [a]) => self.root(self.at(0, || self.expr(a, size)), size),
            (Op::NthRoot, [n, a]) => {
                let small = size * self.f.script_factor();
                let index = self.at(0, || self.expr(n, small));
                self.nth_root(index, self.at(1, || self.expr(a, size)), size)
            }
            (Op::Vectorize, [a]) => {
                // An arrow from one end of the argument to the other.
                let b = self.at(0, || self.expr(a, size));
                let head = self.sign("→", size);
                let rule = self.f.constant(size, |c| c.radical_rule_thickness());
                let (over, axis) = (b.width.max(head.width), self.axis(size));
                let lift = b.ascent + 0.25 * size;
                let mut out = Block { width: over, ..Block::default() };
                let start = (over - b.width) / 2.0;
                out.absorb(b, start, 0.0);
                let line = over - head.width * 0.5;
                if over > head.width {
                    let y = -lift - rule / 2.0;
                    out.items.push(Item::Rule { x: 0.0, y, w: line, h: rule, ink: Ink::Text });
                }
                let x = over - head.width;
                out.absorb(head, x, axis - lift);
                out.ascent = out.ascent.max(lift + 0.15 * size);
                out
            }
            // A thin line over the argument.
            (Op::Conjugate, [a]) => {
                let mut b = self.at(0, || self.expr(a, size));
                let h = self.f.constant(size, |c| c.radical_rule_thickness());
                let lift = b.ascent + 0.3 * size;
                b.items.push(Item::Rule { x: 0.0, y: -lift, w: b.width, h, ink: Ink::Text });
                b.ascent = lift;
                Block::row([Block::space(0.05 * size), b, Block::space(0.05 * size)])
            }
            (Op::Abs, [a]) => self.fence('|', self.at(0, || self.expr(a, size)), '|', size),
            (Op::Norm, [a]) => self.fence('‖', self.at(0, || self.expr(a, size)), '‖', size),
            (Op::Derivative | Op::PartDerivative, [v, n, _]) => {
                let small = size * self.f.script_factor();
                let d = if op == Op::Derivative { "d" } else { "∂" };
                // Empty while the cursor is elsewhere: not drawn.
                let none = matches!(n, Expr::Sequence(v) if v.is_empty());
                let order =
                    if none { Block::space(0.0) } else { self.at(1, || self.expr(n, small)) };
                let var = self.at(0, || self.expr(v, size));
                let top =
                    self.power(self.chars(d, Style::Upright, Ink::Text, size), order.clone(), size);
                let bottom = Block::row([self.chars(d, Style::Upright, Ink::Text, size), var]);
                // The order stands over the variable as well; its own marks were taken above.
                let bottom = self.power(bottom, self.quiet_copy(order), size);
                let body = part(2);
                Block::row([self.fraction(top, bottom, size), Block::space(0.1 * size), body])
            }
            (Op::Integral, [lo, hi, a, v]) => {
                let small = size * self.f.script_factor();
                let body = self.at(2, || self.expr(a, size));
                let var = self.at(3, || self.expr(v, size));
                let lower = self.at(0, || self.expr(lo, small));
                let upper = self.at(1, || self.expr(hi, small));
                let axis = self.axis(size);
                let reach = (body.ascent - axis).max(body.descent + axis).max(0.9 * size);
                let sign = self.big_sign('∫', 2.0 * reach, size);
                // The limits stand over and under the sign, as in Mathcad.
                Block::row([
                    self.with_limits(sign, lower, upper, reach, size),
                    Block::space(0.1 * size),
                    body,
                    Block::space(0.15 * size),
                    self.chars("d", Style::Upright, Ink::Text, size),
                    var,
                ])
            }
            (Op::Limit(side), [v, point, _, empty @ ..]) if empty.len() < 2 => {
                let body = part(2);
                let mut lower = Block::row([
                    self.at(0, || self.expr(v, size)),
                    Block::space(0.1 * size),
                    self.sign("→", size),
                    Block::space(0.1 * size),
                    self.at(1, || self.expr(point, size)),
                ]);
                // From which side, or the empty place for it.
                let small = size * self.f.script_factor();
                let from = match side {
                    Side::Left => self.sign("−", small),
                    Side::Right => self.sign("+", small),
                    Side::Both if empty.is_empty() => Block::default(),
                    Side::Both => self.quiet_copy(self.expr(&Expr::Placeholder, small)),
                };
                lower.push(from, -0.45 * size);
                let lim = self.chars("lim", Style::Upright, Ink::Text, size);
                let w = lim.width.max(lower.width);
                let gap = 0.12 * size;
                let down = lim.descent + gap + lower.ascent;
                let mut stack = Block {
                    width: w,
                    ascent: lim.ascent,
                    descent: down + lower.descent,
                    ..Block::default()
                };
                let (lw, ow) = (lim.width, lower.width);
                stack.absorb(lim, (w - lw) / 2.0, 0.0);
                stack.absorb(lower, (w - ow) / 2.0, down);
                Block::row([stack, Block::space(0.15 * size), body])
            }
            (Op::Summation | Op::Product, [from, hi, _]) => {
                let small = size * self.f.script_factor();
                let body = part(2);
                let lower = self.at(0, || self.expr(from, small));
                let upper = self.at(1, || self.expr(hi, small));
                let axis = self.axis(size);
                let reach = (body.ascent - axis).max(body.descent + axis).max(0.7 * size);
                let glyph = if op == Op::Summation { '∑' } else { '∏' };
                let sign = self.big_sign(glyph, 2.0 * reach, size);
                let limits = self.with_limits(sign, lower, upper, reach, size);
                Block::row([limits, Block::space(0.1 * size), body])
            }
            (Op::Minus | Op::Neg, [a]) => {
                let part = self.at(0, || self.operand(Op::Neg, 0, a, size));
                Block::row([self.sign("−", size), part])
            }
            (Op::Not, [_]) => Block::row([self.sign("¬", size), part(0)]),
            (Op::Factorial, [_]) => Block::row([part(0), self.sign("!", size)]),
            (Op::FunctionDerivative, [_]) => Block::row([part(0), self.sign("′", size)]),
            (Op::Index, [_]) => part(0),
            (Op::Transpose, [_]) => {
                let small = size * self.f.script_factor();
                self.power(part(0), self.sign("T", small), size)
            }
            (Op::Column, [_, n]) => {
                let small = size * self.f.script_factor();
                let base = part(0);
                let angle = |c: &str| self.sign(c, small);
                let sup = Block::row([angle("("), self.at(1, || self.expr(n, small)), angle(")")]);
                self.power(base, sup, size)
            }
            (Op::Row, [_, n]) => {
                // The number between two arcs lying over and under it.
                let small = size * self.f.script_factor();
                let base = part(0);
                let n = self.at(1, || self.expr(n, small));
                // Measured in Mathcad: arcs 9 units wide, the lower one ends 3.8 above the baseline.
                let line = size / FIT;
                let arc = |c| {
                    let g = self.f.glyph(c).unwrap_or_default();
                    let natural = self.f.block(FaceId::Math, g, small, Ink::Text, false);
                    let grown = small * (0.57 * line / natural.width.max(1.0)).max(1.0);
                    self.f.block(FaceId::Math, g, grown, Ink::Text, false)
                };
                let (over, under) = (arc('⏜'), arc('⏝'));
                let gap = 0.1 * line;
                let w = n.width.max(over.width);
                let up = n.ascent + gap + over.descent;
                let down = n.descent + gap + under.ascent;
                let mut sup = Block {
                    width: w,
                    ascent: up + over.ascent,
                    descent: down + under.descent,
                    ..Block::default()
                };
                let mid = |b: &Block| (w - b.width) / 2.0;
                let (dn, dover, dunder) = (mid(&n), mid(&over), mid(&under));
                sup.absorb(n, dn, 0.0);
                sup.absorb(over, dover, -up);
                sup.absorb(under, dunder, down);
                let raised = sup.descent + 0.24 * line;
                let mut out = base;
                out.push(Block::space(0.04 * size), 0.0);
                out.push(sup, -raised);
                out
            }
            (Op::Percent, [_]) => {
                Block::row([part(0), Block::space(0.04 * size), self.sign("%", size)])
            }
            // Implied multiplication: `3 λ`, no sign but a gap, as measured in Mathcad.
            (Op::Scale, [_, _]) => Block::row([part(0), Block::space(0.36 * size), part(1)]),
            (_, [_, _]) => {
                let (sign, gap) = match op {
                    Op::Plus => (self.sign("+", size), 0.2),
                    Op::Minus => (self.sign("−", size), 0.2),
                    Op::Mult => (self.sign("⋅", size), 0.12),
                    Op::InlineDiv => (self.sign("÷", size), 0.2),
                    Op::Equal => (self.bold_equals(size), 0.36),
                    Op::NotEqual => (self.sign("≠", size), 0.26),
                    Op::Less => (self.sign("<", size), 0.26),
                    Op::LessOrEqual => (self.sign("≤", size), 0.26),
                    Op::Greater => (self.sign(">", size), 0.26),
                    Op::GreaterOrEqual => (self.sign("≥", size), 0.26),
                    Op::ElementOf => (self.sign("∈", size), 0.26),
                    Op::And => (self.sign("∧", size), 0.22),
                    Op::Or => (self.sign("∨", size), 0.22),
                    Op::Range => (self.sign("..", size), 0.12),
                    _ => (self.sign("⊕", size), 0.22),
                };
                self.infix(part(0), sign, part(1), gap * size)
            }
            _ => self.unknown(size),
        }
    }

    /// A long arrow with the keywords above it.
    fn arrow(&self, command: Option<Block>, size: f32) -> Block {
        let head = self.sign("→", size);
        let cmd = command.unwrap_or_default();
        let w = (cmd.width + 0.3 * size).max(head.width + 0.4 * size);
        let axis = self.axis(size);
        let h = self.f.constant(size, |c| c.fraction_rule_thickness());
        let hx = w - head.width;
        let mut out = Block {
            width: w,
            ascent: head.ascent,
            descent: head.descent,
            items: vec![Item::Rule {
                x: 0.0,
                y: -axis - h / 2.0,
                w: hx + head.width / 2.0,
                h,
                ink: Ink::Text,
            }],
            marks: vec![],
        };
        out.absorb(head, hx, 0.0);
        if !cmd.items.is_empty() {
            let up = axis + 0.42 * size + cmd.descent;
            out.ascent = out.ascent.max(up + cmd.ascent);
            let x = (w - cmd.width) / 2.0;
            out.absorb(cmd, x, -up);
        }
        out
    }

    fn result(&self, size: f32) -> Block {
        if let Some((rows, cols, cells)) = &self.shown.matrix {
            // Of a big matrix only the first rows and columns, then dots.
            let (r1, c1) = ((*rows).min(MOST + 1), (*cols).min(MOST + 1));
            let mut blocks = Vec::with_capacity(r1 * c1);
            for (c, r) in (0..c1).flat_map(|c| (0..r1).map(move |r| (c, r))) {
                let dots = match (r == MOST, c == MOST) {
                    (true, true) => Some("⋱"),
                    (true, false) => Some("⋮"),
                    (false, true) => Some("⋯"),
                    _ => None,
                };
                // Cut off both ways, Mathcad shows the dots in the corner only.
                if dots.is_some_and(|d| d != "⋱") && r1.min(c1) > MOST {
                    blocks.push(Default::default());
                    continue;
                }
                let place = c * (*rows).min(MOST) + r;
                blocks.push(match (dots, cells.get(c * rows + r)) {
                    (Some(d), _) => {
                        let b = self.sign(d, size);
                        let w = b.width;
                        (b, Some(w))
                    }
                    (None, Some(cell)) => {
                        let b = self.at(place, || {
                            let path = RefCell::new(self.path.borrow().clone());
                            Cx { f: self.f, shown: cell, path }.result(size)
                        });
                        (b, self.point(cell, size))
                    }
                    (None, None) => Default::default(),
                });
            }
            let Some(first) = self.shown.first.filter(|_| (*rows).max(*cols) > MOST) else {
                let mut grid = self.grid(r1, c1, blocks, size);
                self.mark(&mut grid, vec![], vec![], 0.0);
                return grid;
            };
            let mut places = Places::default();
            let mut grid = self.places_in_grid(r1, c1, blocks, size, &mut places);
            self.mark(&mut grid, vec![], vec![], 0.0);
            return self.numbered(grid, &places, (*rows, *cols), first, size);
        }
        if self.shown.mantissa.is_none() {
            let mut nothing = Block::default();
            self.mark(&mut nothing, vec![], vec![], 0.0);
            return nothing;
        }
        self.answer(&self.shown.expr(), size)
    }

    /// The parts of a number as a result shows them, a little closer than in a formula.
    fn answer(&self, e: &Expr, size: f32) -> Block {
        let part = |i: usize, size: f32| match e {
            Expr::Apply { args, .. } => self.at(i, || self.answer(&args[i], size)),
            _ => Block::default(),
        };
        let mut b = match e {
            Expr::Apply { op: Op::Neg, .. } => Block::row([self.sign("−", size), part(0, size)]),
            Expr::Apply { op: Op::Percent, .. } => {
                Block::row([part(0, size), self.sign("%", size)])
            }
            Expr::Apply { op: Op::Mult, .. } => {
                self.infix(part(0, size), self.sign("⋅", size), part(1, size), 0.12 * size)
            }
            Expr::Apply { op: Op::Pow, .. } => {
                let small = size * self.f.script_factor();
                self.power(part(0, size), part(1, small), size)
            }
            Expr::Apply { op: op @ (Op::Plus | Op::Minus), .. } => {
                let sign = self.sign(if *op == Op::Minus { "−" } else { "+" }, size);
                self.infix(part(0, size), sign, part(1, size), 0.2 * size)
            }
            Expr::Raw(RawXml(s)) => self.sign(s, size),
            // Marked there.
            e => return self.expr(e, size),
        };
        self.mark(&mut b, vec![], vec![], 0.0);
        b
    }

    /// The result times the place for its unit. Only an edited formula shows that, but there is always
    /// room for it (recorded: 9.6 units, also in a text and behind a `?`).
    fn result_and_unit(&self, size: f32) -> Block {
        let result = self.at(0, || self.result(size));
        let mut unit = self.at(1, || {
            let mut b = empty_place(0.35, size);
            self.mark(&mut b, vec![], vec![], 0.0);
            b
        });
        let mut times = self.chars("∘", Style::Upright, Ink::Muted, 0.4 * size);
        if !self.shown.unit {
            // Clicks find the place all the same.
            unit.items.clear();
            times.items.clear();
        }
        let mut b = self.infix(result, times, unit, 0.02 * size);
        self.mark(&mut b, vec![], vec![], 0.0);
        b
    }

    /// Where the decimal point of a number is, or would be; none for anything but a real number.
    fn point(&self, cell: &Shown, size: f32) -> Option<f32> {
        let m = cell.mantissa.as_ref().filter(|m| cell.tail.is_none() && !m.starts_with('['))?;
        let whole = m.split(['.', ',']).next().unwrap_or(m);
        Some(self.sign(whole, size).width)
    }

    fn unknown(&self, size: f32) -> Block {
        self.chars("⟨?⟩", Style::Upright, Ink::Muted, size)
    }

    fn expr(&self, e: &Expr, size: f32) -> Block {
        let gap = 0.3 * size;
        let mut b = match e {
            Expr::Real(v) => {
                let (mut b, stops) = self.chars_at(v, Style::Upright, Ink::Text, size);
                self.mark(&mut b, stops, vec![], 0.0);
                return b;
            }
            Expr::Str(s) => {
                let q = self.sign("\"", size);
                let (inner, stops) = self.chars_at(s, Style::Upright, Ink::Text, size);
                let stops = stops.into_iter().map(|x| x + q.width).collect();
                let mut b = Block::row([q.clone(), inner, q]);
                self.mark(&mut b, stops, vec![], 0.0);
                return b;
            }
            Expr::Id { name, label, .. } => return self.ident(name, label.as_ref(), size),
            Expr::Placeholder => empty_place(0.5, size),
            Expr::Parens(e) => self.fence('(', self.at(0, || self.expr(e, size)), ')', size),
            Expr::Apply { op, args } => self.apply(*op, args, size),
            Expr::Call { func, args } if hypatia_model::is_index(func) => {
                let small = size * self.f.script_factor();
                let base = self.at(0, || self.expr(func, size));
                let mut out = base;
                out.push(Block::space(0.04 * size), 0.0);
                out.push(self.list(args, 1, small), 0.22 * size);
                out
            }
            Expr::Call { func, args } => {
                let f = self.at(0, || self.called(func, size));
                Block::row([f, self.fence('(', self.list(args, 1, size), ')', size)])
            }
            Expr::Define { lhs, rhs, global } => self.infix(
                self.at(0, || self.child(lhs, 1, size)),
                self.sign(if *global { "≡" } else { "≔" }, size),
                self.at(1, || self.expr(rhs, size)),
                gap,
            ),
            Expr::Eval { expr, .. } => self.infix(
                self.at(0, || self.expr(expr, size)),
                self.sign("=", size),
                self.at(1, || self.result_and_unit(size)),
                gap,
            ),
            Expr::SymEval { expr, command, result } => {
                let cmd = command.as_ref().map(|c| self.at(1, || self.expr(c, 0.9 * size)));
                let res = result.as_ref().map(|r| {
                    self.at(2, || match r.as_ref() {
                        Expr::Sequence(items) if !items.is_empty() => self.column(items, size),
                        r => self.expr(r, size),
                    })
                });
                let lhs = self.at(0, || match expr.as_ref() {
                    // One arrow goes on with the result of the other.
                    Expr::SymEval { .. } => self.expr(expr, size),
                    _ => self.child(expr, 1, size),
                });
                self.infix(lhs, self.arrow(cmd, size), res.unwrap_or_default(), gap)
            }
            Expr::Sequence(items) => self.list(items, 0, size),
            Expr::Stack(items) => self.stack(items, size),
            Expr::Matrix { rows, cols, items } => {
                let blocks = items
                    .iter()
                    .enumerate()
                    .map(|(i, e)| (self.at(i, || self.expr(e, size)), None))
                    .collect();
                self.grid(*rows, *cols, blocks, size)
            }
            Expr::Raw(_) => self.unknown(size),
        };
        self.mark(&mut b, vec![], vec![], 0.0);
        b
    }
}

/// The mark for something missing, this wide with its room.
fn empty_place(width: f32, size: f32) -> Block {
    Block {
        width: width * size,
        ascent: 0.65 * size,
        descent: 0.05 * size,
        items: vec![Item::Rule {
            x: 0.06 * size,
            y: -0.6 * size,
            w: (width - 0.12) * size,
            h: 0.6 * size,
            ink: Ink::Muted,
        }],
        marks: vec![],
    }
}

/// How strongly the parts of a formula hold together where it is drawn, weakest first.
fn binds(e: &Expr) -> u8 {
    let Expr::Apply { op, args } = e else { return if strength(e) < 2 { 0 } else { WHOLE } };
    match op {
        Op::Or | Op::Range => 1,
        Op::Xor => 2,
        Op::And => 3,
        Op::Equal
        | Op::NotEqual
        | Op::Less
        | Op::LessOrEqual
        | Op::Greater
        | Op::GreaterOrEqual
        | Op::ElementOf => RELATION,
        Op::Minus if args.len() == 1 => SIGN,
        Op::Plus | Op::Minus => SUM,
        Op::Mult | Op::InlineDiv => PRODUCT,
        Op::Scale => PRODUCT + 1,
        Op::Neg | Op::Not => SIGN,
        _ => WHOLE,
    }
}
const RELATION: u8 = 4;
const SUM: u8 = 5;
const PRODUCT: u8 = 6;
const SIGN: u8 = 8;
const WHOLE: u8 = 9;

/// Whether Mathcad draws brackets around `e` as the part `i` of `op` where the file has none (results
/// of `→` seldom have them). Recorded for every pair (recordings, set 31).
fn needs_brackets(op: Op, i: usize, e: &Expr) -> bool {
    let inner = if let Expr::Apply { op, .. } = e { Some(*op) } else { None };
    let is = |ops: &[Op]| inner.is_some_and(|o| ops.contains(&o));
    let derivative = is(&[Op::Derivative, Op::PartDerivative]);
    // Open at their right end.
    let open =
        derivative || is(&[Op::Summation, Op::Product]) || matches!(inner, Some(Op::Limit(_)));
    let index = matches!(e, Expr::Call { func, .. } if hypatia_model::is_index(func));
    let column = is(&[Op::Column, Op::Row]);
    let b = binds(e);
    match (op, i) {
        (Op::Plus, _) | (Op::Minus, 0) => b <= RELATION,
        (Op::Minus, 1) => b <= SUM,
        (Op::Mult, 0) => b <= SUM || open,
        (Op::Mult, _) => b <= SUM || derivative,
        (Op::InlineDiv, 0) => b <= SUM || open,
        (Op::InlineDiv, _) => b <= PRODUCT || open,
        (Op::Scale, 0) => b <= PRODUCT || open,
        (Op::Scale, _) => b <= PRODUCT,
        (Op::Derivative | Op::PartDerivative | Op::Summation | Op::Limit(_), _) => b <= SUM,
        (Op::Product, _) => b <= PRODUCT,
        (Op::Neg | Op::Not, _) => b < SIGN || open,
        (Op::Pow, _) => b <= SIGN || open || column || is(&[Op::Div, Op::Pow, Op::Integral]),
        (Op::Factorial, _) => {
            let high = is(&[Op::Div, Op::Pow, Op::Transpose, Op::Sqrt, Op::NthRoot]);
            b <= SIGN || open || column || index || high
        }
        (Op::Percent, _) => {
            let high = is(&[Op::Pow, Op::Transpose, Op::Sqrt, Op::NthRoot]);
            b <= SIGN || open || column || index || high
        }
        (Op::Transpose | Op::Column | Op::Row, _) => b <= SIGN || open || column,
        (Op::Index, _) => b <= SIGN || open || column || index || is(&[Op::Div, Op::Pow]),
        (Op::FunctionDerivative, _) => b <= SIGN || open || column || index || is(&[Op::Pow]),
        (Op::And, 0) => b <= 2,
        (Op::And, _) => b <= 3,
        (Op::Or, 0) => b < 1,
        (Op::Or, _) => b <= 1,
        (Op::Xor, 0) => b <= 1,
        (Op::Xor, _) => b <= 2,
        // `1, 3..9`.
        (Op::Range, 0) if matches!(e, Expr::Sequence(_)) => false,
        (Op::Range, _) => b <= 1,
        // `k = 1..5` under a sum.
        (Op::Equal, 1) if is(&[Op::Range]) => false,
        _ => b < RELATION,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay(e: &Expr) -> Block {
        math(e, &Shown::default(), 16.0)
    }
    fn n(v: &str) -> Expr {
        Expr::real(v)
    }

    fn cells(rows: usize, cols: usize, v: &[&str]) -> Block {
        let cells =
            v.iter().map(|m| Shown { mantissa: Some((*m).into()), ..Shown::default() }).collect();
        let shown = Shown { matrix: Some((rows, cols, cells)), ..Shown::default() };
        math(&Expr::eval(n("1")), &shown, 16.0)
    }

    /// Where the digit `d` is drawn.
    fn place(b: &Block, d: char) -> f32 {
        let want = face(FaceId::Math).glyph(d).map(|g| g.0);
        let glyph = b.items.iter().find_map(|i| match i {
            Item::Glyph { x, id, .. } if Some(*id) == want => Some(*x),
            _ => None,
        });
        glyph.unwrap_or_else(|| panic!("{d} is not drawn"))
    }

    // Recorded from Mathcad (matrix-align.txt, matrix-long-num.txt): pictures.
    #[test]
    fn results_line_up_at_the_decimal_point_and_long_ones_end_in_dots() {
        let b = cells(2, 1, &["10", "3"]);
        assert!((place(&b, '0') - place(&b, '3')).abs() < 0.01);
        // As high as Mathcad's 12 rows and the dots, however long.
        let v = vec!["1"; 21];
        let (long, full) = (cells(21, 1, &v), cells(13, 1, &v[..13]));
        assert!((long.height() - full.height()).abs() < 0.01);
        // From one row to the next.
        let two = cells(2, 1, &["7", "2"]);
        let down = |d: char| {
            let want = face(FaceId::Math).glyph(d).map(|g| g.0);
            two.items.iter().find_map(|i| match i {
                Item::Glyph { y, id, .. } if Some(*id) == want => Some(*y),
                _ => None,
            })
        };
        let pitch = down('2').unwrap() - down('7').unwrap();
        assert!((pitch - 18.6).abs() < 0.1, "{pitch}");
    }

    #[test]
    fn a_range_with_a_step_has_no_brackets() {
        let start = Expr::Sequence(vec![n("1"), n("3")]);
        let range = lay(&Expr::apply(Op::Range, [start, n("9")]));
        // Three numbers, a comma and two dots.
        assert_eq!(range.items.len(), 6);
    }

    // Recorded from Mathcad (recordings, set 31): pictures.
    #[test]
    fn a_long_result_being_edited_has_numbers_at_its_rows_and_columns() {
        let draw = |rows: usize, cols: usize, first: Option<i64>| {
            let one = Shown { mantissa: Some("7".into()), ..Shown::default() };
            let matrix = Some((rows, cols, vec![one; rows * cols]));
            math(&Expr::eval(Expr::id("a")), &Shown { matrix, first, ..Shown::default() }, 14.67)
        };
        let muted = |b: &Block, up: bool| {
            let glyphs = b.items.iter();
            glyphs
                .filter(
                    |i| matches!(i, Item::Glyph { ink: Ink::Number, turned, .. } if *turned == up),
                )
                .count()
        };
        // Nothing is left out of 12 rows, so there are no numbers.
        assert_eq!(draw(12, 12, Some(0)), draw(12, 12, None));
        // 0 to 11, the dots, and 14.
        let (long, plain) = (draw(15, 1, Some(0)), draw(15, 1, None));
        assert_eq!((muted(&long, false), muted(&long, true)), (12 + 2 + 1 + 2, 0));
        assert!(long.width > plain.width && long.descent > plain.descent);
        assert_eq!(muted(&plain, false), 0);
        let wide = draw(2, 15, Some(1));
        assert_eq!((muted(&wide, false), muted(&wide, true)), (0, 9 + 2 * 3 + 1 + 2));
        let both = draw(15, 15, Some(0));
        assert_eq!((muted(&both, false), muted(&both, true)), (17, 17));
    }

    // Recorded with files that hold no brackets (recordings, set 31): one line for each operator, its
    // operands in the order of `parts`, `(` where Mathcad draws brackets.
    #[test]
    fn brackets_stand_where_mathcad_draws_them() {
        use Op::*;
        let of = |op, args: &[Expr]| Expr::apply(op, args.to_vec());
        let (a, none) = (|| Expr::id("a"), || Expr::Placeholder);
        let two = |op| of(op, &[a(), a()]);
        let parts = [
            two(Equal),
            two(Plus),
            two(Minus),
            two(Mult),
            two(Scale),
            of(Neg, &[a()]),
            two(Div),
            two(Pow),
            Expr::call(a(), [a()]),
            of(Derivative, &[a(), none(), a()]),
            of(Integral, &[a(), a(), a(), a()]),
            of(Summation, &[a(), a(), a()]),
            of(Limit(Side::Both), &[a(), a(), a()]),
            of(Factorial, &[a()]),
            of(Transpose, &[a()]),
            of(Percent, &[a()]),
            of(FunctionDerivative, &[a()]),
        ];
        for (op, i, want) in [
            (Plus, 0, "(................"),
            (Plus, 1, "(................"),
            (Minus, 0, "(................"),
            (Minus, 1, "(((.............."),
            (Neg, 0, "(((((....(.((...."),
            (Mult, 0, "(((......(.((...."),
            (Mult, 1, "(((......(......."),
            (Scale, 0, "((((.....(.((...."),
            (Scale, 1, "((((............."),
            (Pow, 0, "((((((((.((((...."),
            (Factorial, 0, "((((((((.(.((.(.."),
            (Percent, 0, "((((((.(.(.((.(.."),
            (Transpose, 0, "((((((...(.((...."),
            (Equal, 0, "................."),
            (Equal, 1, "................."),
            (Derivative, 2, "(((.............."),
            (Summation, 2, "(((.............."),
            (Limit(Side::Both), 2, "(((.............."),
            (Product, 2, "((((............."),
        ] {
            let drawn: String =
                parts.iter().map(|e| if needs_brackets(op, i, e) { '(' } else { '.' }).collect();
            assert_eq!(drawn, want, "{op:?} {i}");
        }
    }

    #[test]
    fn a_negated_bracket_starts_a_sum() {
        let side = |op| {
            let w = Expr::apply(op, [Expr::id("ω"), n("1")]);
            let pi_i = Expr::apply(Op::Mult, [Expr::id("π"), n("1i")]);
            Expr::apply(Op::Mult, [pi_i, Expr::call(Expr::id("Δ"), [w])])
        };
        let first = Expr::apply(Op::Neg, [Expr::Parens(Box::new(side(Op::Plus)))]);
        let sum = Expr::apply(Op::Plus, [first, side(Op::Minus)]);
        assert!(lay(&sum).width > 0.0);
    }

    #[test]
    fn fraction_is_taller_and_centred_on_the_axis() {
        let plain = lay(&n("1"));
        let f = lay(&Expr::apply(Op::Div, [n("1"), n("2")]));
        assert!(f.height() > 1.5 * plain.height());
        let rule = f.items.iter().find_map(|i| match i {
            Item::Rule { y, h, .. } => Some(y + h / 2.0),
            _ => None,
        });
        let axis = face(FaceId::Math).constant(16.0 * FIT, |c| c.axis_height());
        assert!((rule.unwrap() + axis).abs() < 1e-3);
    }

    #[test]
    fn brackets_and_roots_grow() {
        let deep = |k: usize| (0..k).fold(n("1"), |e, _| Expr::apply(Op::Div, [e, n("2")]));
        for k in [1, 3, 8] {
            let inner = lay(&deep(k));
            let p = lay(&Expr::Parens(Box::new(deep(k))));
            assert!(p.height() >= inner.height() * 0.95, "bracket too small at {k}");
            let r = lay(&Expr::apply(Op::Sqrt, [deep(k)]));
            assert!(r.height() > inner.height(), "root too small at {k}");
        }
    }

    #[test]
    fn powers_of_fractions_and_sums_are_bracketed() {
        let count = |e: &Expr| lay(e).items.len();
        let base = Expr::apply(Op::Div, [n("5"), n("6")]);
        let pow = Expr::apply(Op::Pow, [base.clone(), n("4")]);
        // rule, 5, 6, two brackets, 4
        assert_eq!(count(&pow), 6);
        let explicit = Expr::apply(Op::Pow, [Expr::Parens(Box::new(base)), n("4")]);
        assert_eq!(count(&explicit), 6);
    }

    #[test]
    fn a_negated_fraction_has_no_brackets() {
        let third = Expr::apply(Op::Div, [n("1"), n("3")]);
        let (plain, less) = (lay(&third).items.len(), lay(&Expr::apply(Op::Neg, [third])));
        assert_eq!(less.items.len(), plain + 1);
    }

    #[test]
    fn a_product_in_a_product_has_no_brackets() {
        let mul = |a, b| Expr::apply(Op::Mult, [a, b]);
        let right = lay(&mul(n("3"), mul(n("2"), n("1"))));
        let left = lay(&mul(mul(n("3"), n("2")), n("1")));
        assert_eq!(right.items.len(), left.items.len());
    }

    #[test]
    fn nothing_is_drawn_outside_the_block() {
        let e = Expr::apply(
            Op::Equal,
            [
                Expr::id("z"),
                Expr::apply(
                    Op::Div,
                    [Expr::apply(Op::Minus, [Expr::id("x"), Expr::id("μ")]), Expr::id("σ")],
                ),
            ],
        );
        let b = lay(&e);
        for i in &b.items {
            if let Item::Rule { x, y, w, h, .. } = i {
                assert!(*x >= 0.0 && x + w <= b.width + 1e-3);
                assert!(*y >= -b.ascent - 1e-3 && y + h <= b.descent + 1e-3);
            }
        }
    }

    #[test]
    fn every_kind_of_expression_lays_out() {
        let all = [
            Expr::Placeholder,
            Expr::Str("ä".into()),
            Expr::id("Größe"),
            Expr::Raw(hypatia_model::RawXml("<x/>".into())),
            Expr::Sequence(vec![n("1"), n("2")]),
            Expr::apply(Op::Factorial, [n("3")]),
            Expr::apply(Op::Abs, [n("-3")]),
            Expr::apply(Op::Xor, [n("1"), n("0")]),
            Expr::apply(Op::Not, []),
        ];
        for e in all {
            let b = lay(&e);
            assert!(b.width > 0.0 && b.width.is_finite(), "{e}");
        }
    }
}

#[cfg(test)]
mod marks {
    use super::*;

    #[test]
    fn every_node_has_a_mark_with_its_path() {
        let e = Expr::define(
            Expr::Id { name: Ident::with_sub("x", "u"), label: None, contextual: false },
            Expr::eval(Expr::apply(Op::Div, [Expr::real("12"), Expr::Placeholder])),
        );
        let b = math(&e, &Shown::default(), 16.0);
        let paths: Vec<_> = b.marks.iter().map(|m| m.path.clone()).collect();
        for p in [vec![], vec![0], vec![1], vec![1, 0], vec![1, 0, 0], vec![1, 0, 1]] {
            assert!(paths.contains(&p), "no mark for {p:?}");
        }
        let x = b.marks.iter().find(|m| m.path == vec![0]).unwrap();
        assert_eq!((x.stops.len(), x.sub.len()), (2, 2));
        assert!(x.sub[0] > x.stops[1] && x.sub_dy > 0.0);
        let n = b.marks.iter().find(|m| m.path == vec![1, 0, 0]).unwrap();
        assert_eq!(n.stops.len(), 3);
        assert!(n.stops[0] < n.stops[1] && n.stops[1] < n.stops[2]);
        let den = b.marks.iter().find(|m| m.path == vec![1, 0, 1]).unwrap();
        assert!(den.y > n.y, "denominator below numerator");
    }

    #[test]
    fn percent_and_implied_product_have_no_dot() {
        let dot = |e: &Expr| {
            let b = math(e, &Shown::default(), 16.0);
            let g = face(FaceId::Math).glyph('⋅').unwrap().0;
            b.items.iter().any(|i| matches!(i, Item::Glyph { id, .. } if *id == g))
        };
        assert!(!dot(&Expr::apply(Op::Percent, [Expr::real("90")])));
        assert!(!dot(&Expr::apply(Op::Scale, [Expr::real("3"), Expr::id("λ")])));
        assert!(dot(&Expr::apply(Op::Mult, [Expr::real("90"), Expr::id("x")])));
    }
}
