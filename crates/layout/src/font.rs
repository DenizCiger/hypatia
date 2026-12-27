use crate::{Block, FaceId, Ink, Item};
use std::sync::LazyLock;
use ttf_parser::{GlyphId, math};

pub struct Face(ttf_parser::Face<'static>);

static MATH: LazyLock<Face> =
    LazyLock::new(|| Face::load(include_bytes!("../../../assets/fonts/DejaVuMathTeXGyre.ttf")));
static TEXT: LazyLock<Face> =
    LazyLock::new(|| Face::load(include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf")));

pub fn face(id: FaceId) -> &'static Face {
    match id {
        FaceId::Math => &MATH,
        FaceId::Text => &TEXT,
    }
}

impl Face {
    fn load(bytes: &'static [u8]) -> Self {
        Self(ttf_parser::Face::parse(bytes, 0).expect("the bundled font is valid"))
    }

    pub fn raw(&self) -> &ttf_parser::Face<'static> {
        &self.0
    }

    /// The whole font file.
    pub fn bytes(&self) -> &'static [u8] {
        self.0.raw_face().data
    }

    /// Font units to worksheet units.
    pub fn scale(&self, size: f32) -> f32 {
        size / f32::from(self.0.units_per_em())
    }

    pub fn glyph(&self, c: char) -> Option<GlyphId> {
        self.0.glyph_index(c)
    }

    pub fn advance(&self, g: GlyphId, size: f32) -> f32 {
        f32::from(self.0.glyph_hor_advance(g).unwrap_or(0)) * self.scale(size)
    }

    fn table(&self) -> math::Table<'static> {
        self.0.tables().math.expect("the bundled math font has a MATH table")
    }

    /// A MATH constant in worksheet units.
    pub fn constant(
        &self,
        size: f32,
        f: impl Fn(&math::Constants<'static>) -> math::MathValue<'static>,
    ) -> f32 {
        let c = self.table().constants.expect("MATH table has constants");
        f32::from(f(&c).value) * self.scale(size)
    }

    /// Script size factor, e.g. 0.8.
    pub fn script_factor(&self) -> f32 {
        let c = self.table().constants.expect("MATH table has constants");
        f32::from(c.script_percent_scale_down()) / 100.0
    }

    /// One glyph with its real extents.
    pub fn block(&self, id: FaceId, g: GlyphId, size: f32, ink: Ink, slanted: bool) -> Block {
        let s = self.scale(size);
        let (top, bottom) = match self.0.glyph_bounding_box(g) {
            Some(b) => (f32::from(b.y_max) * s, f32::from(-b.y_min) * s),
            None => (0.0, 0.0),
        };
        Block {
            width: self.advance(g, size),
            ascent: top,
            descent: bottom,
            items: vec![Item::Glyph {
                face: id,
                id: g.0,
                x: 0.0,
                y: 0.0,
                size,
                slanted,
                turned: false,
                ink,
            }],
            marks: vec![],
        }
    }

    /// `c` grown to at least `height`, top at `-ascent`; the natural glyph if it cannot grow.
    pub fn stretched(&self, c: char, height: f32, size: f32) -> Block {
        let Some(base) = self.glyph(c) else { return Block::default() };
        let plain = |g| self.block(FaceId::Math, g, size, Ink::Text, false);
        let natural = plain(base);
        if natural.height() >= height {
            return natural;
        }
        let Some(con) = self
            .table()
            .variants
            .and_then(|v| v.vertical_constructions.get(base).map(|c| (c, v.min_connector_overlap)))
        else {
            return natural;
        };
        let (con, overlap) = con;
        let s = self.scale(size);
        let mut largest = natural;
        for v in con.variants {
            largest = plain(v.variant_glyph);
            if f32::from(v.advance_measurement) * s >= height {
                return largest;
            }
        }
        match con.assembly {
            Some(a) => self.assemble(a, f32::from(overlap) * s, height, size),
            None => largest,
        }
    }

    fn assemble(&self, a: math::GlyphAssembly, overlap: f32, height: f32, size: f32) -> Block {
        let s = self.scale(size);
        let total = |n: usize| {
            let (mut h, mut count) = (0.0, 0usize);
            for p in a.parts {
                let times = if p.part_flags.extender() { n } else { 1 };
                h += f32::from(p.full_advance) * s * times as f32;
                count += times;
            }
            h - overlap * count.saturating_sub(1) as f32
        };
        let mut n = 1;
        while total(n) < height && n < 200 {
            n += 1;
        }
        let mut out = Block { ascent: total(n), ..Block::default() };
        // Parts run from bottom to top; y is the bottom of the next part.
        let mut y = 0.0;
        for p in a.parts {
            let times = if p.part_flags.extender() { n } else { 1 };
            for _ in 0..times {
                let g = self.block(FaceId::Math, p.glyph_id, size, Ink::Text, false);
                out.width = out.width.max(g.width);
                let d = g.descent;
                out.absorb(g, 0.0, y - d);
                y -= f32::from(p.full_advance) * s - overlap;
            }
        }
        out
    }
}
