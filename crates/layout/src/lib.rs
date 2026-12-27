//! Expressions and text to positioned glyphs. No drawing.
//!
//! Units are the worksheet's (96 per inch). In a [`Block`] the origin is the left end of the
//! baseline and y grows downwards.

mod font;
mod math;
mod room;
mod tahoma;
mod text;

pub use font::{Face, face};
pub use math::{MOST, Shown, math};

impl Mark {
    /// Distance from (px, py) to the node's box; 0 inside.
    pub fn distance(&self, px: f32, py: f32) -> f32 {
        let dx = (self.x - px).max(px - self.x - self.width).max(0.0);
        let dy = (self.y - self.ascent - py).max(py - self.y - self.descent).max(0.0);
        dx.hypot(dy)
    }
}
pub use room::{Inline, room};
pub use text::{LINE, Paragraph, TextBlock, TextLine, frame_extent, inline_width, text};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceId {
    Math,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Text,
    Constant,
    Unit,
    Muted,
    /// The numbers beside the rows of a long result.
    Number,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Glyph {
        face: FaceId,
        id: u16,
        x: f32,
        y: f32,
        size: f32,
        slanted: bool,
        /// Read from below: turned to the left by a right angle.
        turned: bool,
        ink: Ink,
    },
    /// A filled rectangle; `y` is its top.
    Rule { x: f32, y: f32, w: f32, h: f32, ink: Ink },
}

/// Where a node of the expression ended up, for the cursor and for clicks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mark {
    /// Child indices from the root, as the editor counts them.
    pub path: Vec<usize>,
    /// Left end of the node's baseline.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    /// For names, numbers and strings: x of each place between characters, from `x`.
    pub stops: Vec<f32>,
    /// The same in a literal subscript, whose baseline is `sub_dy` lower.
    pub sub: Vec<f32>,
    pub sub_dy: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Block {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub items: Vec<Item>,
    pub marks: Vec<Mark>,
}

impl Block {
    pub fn height(&self) -> f32 {
        self.ascent + self.descent
    }

    pub fn space(width: f32) -> Self {
        Self { width, ..Self::default() }
    }

    /// Take over the contents of `b`, moved by (dx, dy), without changing the size.
    fn absorb(&mut self, mut b: Block, dx: f32, dy: f32) {
        for i in &mut b.items {
            match i {
                Item::Glyph { x, y, .. } | Item::Rule { x, y, .. } => {
                    *x += dx;
                    *y += dy;
                }
            }
        }
        for m in &mut b.marks {
            m.x += dx;
            m.y += dy;
        }
        self.items.append(&mut b.items);
        self.marks.append(&mut b.marks);
    }

    /// The block turned to the left by a right angle, so that it is read from below; it stands on the baseline.
    fn turned(mut self) -> Self {
        for i in &mut self.items {
            if let Item::Glyph { x, y, turned, .. } = i {
                (*x, *y) = (self.ascent + *y, -*x);
                *turned = true;
            }
        }
        (self.width, self.ascent, self.descent) = (self.height(), self.width, 0.0);
        self.marks.clear();
        self
    }

    /// Append `b` to the right, its baseline `dy` below this one's.
    pub fn push(&mut self, b: Block, dy: f32) {
        self.ascent = self.ascent.max(b.ascent - dy);
        self.descent = self.descent.max(b.descent + dy);
        let (x, w) = (self.width, b.width);
        self.absorb(b, x, dy);
        self.width += w;
    }

    pub fn row(blocks: impl IntoIterator<Item = Block>) -> Self {
        let mut out = Self::default();
        for b in blocks {
            out.push(b, 0.0);
        }
        out
    }
}
