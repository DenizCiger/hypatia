//! Blocks to pixels, on the CPU and without a window.

use hypatia_layout::{Block, FaceId, Ink, Item, face};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, PixmapMut, Rect, Transform};

mod icon;
mod plot;
pub use icon::{icon, icons};
pub use plot::{
    AxisArt, MarkerArt, NameArt, NamePlace, PlotArt, TraceArt, TypedLimit, mark_pos, plot, rgb,
};
pub use tiny_skia::Pixmap;

struct Outline(PathBuilder);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, b, x, y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, b, c, d, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

fn paint(ink: Ink) -> Paint<'static> {
    let (r, g, b) = match ink {
        Ink::Text => (0, 0, 0),
        Ink::Constant => (0x55, 0x6b, 0x2f),
        Ink::Unit => (0, 0, 0x8b),
        Ink::Muted => (0xb0, 0xb0, 0xb8),
        Ink::Number => (0x78, 0x78, 0x78),
    };
    let mut p = Paint { anti_alias: true, ..Paint::default() };
    p.set_color_rgba8(r, g, b, 255);
    p
}

/// Draw `b` with its baseline origin at (x, y) pixels, `scale` pixels per worksheet unit.
pub fn draw(target: &mut PixmapMut, b: &Block, x: f32, y: f32, scale: f32) {
    for item in &b.items {
        match *item {
            Item::Glyph { face: id, id: g, x: gx, y: gy, size, slanted, turned, ink } => {
                let f = face(id);
                let mut o = Outline(PathBuilder::new());
                if f.raw().outline_glyph(ttf_parser::GlyphId(g), &mut o).is_none() {
                    continue;
                }
                let Some(path) = o.0.finish() else { continue };
                let k = f.scale(size) * scale;
                let slant = if slanted { 0.21 * k } else { 0.0 };
                // Baselines of upright text sit on whole pixels: sharper, and level across a line.
                let by = if id == FaceId::Text { (y + gy * scale).round() } else { y + gy * scale };
                let bx = x + gx * scale;
                let t = if turned {
                    Transform::from_row(0.0, -k, -k, 0.0, bx, y + gy * scale)
                } else {
                    Transform::from_row(k, 0.0, slant, -k, bx, by)
                };
                target.fill_path(&path, &paint(ink), FillRule::Winding, t, None);
            }
            Item::Rule { x: rx, y: ry, w, h, ink } => {
                // Whole pixels, at least one thick.
                let (px, pw) = (x + rx * scale, w * scale);
                let ph = (h * scale).round().max(1.0);
                let py = (y + ry * scale + (h * scale - ph) / 2.0).round();
                if let Some(r) = Rect::from_xywh(px, py, pw, ph) {
                    target.fill_rect(r, &paint(ink), Transform::identity(), None);
                }
            }
        }
    }
}

/// `b` on its own transparent picture, with `pad` worksheet units around it.
/// `None` if it would be empty or absurdly large.
pub fn block(b: &Block, pad: f32, scale: f32) -> Option<Pixmap> {
    let w = ((b.width + 2.0 * pad) * scale).ceil();
    let h = ((b.height() + 2.0 * pad) * scale).ceil();
    if !(1.0..=16384.0).contains(&w) || !(1.0..=16384.0).contains(&h) {
        return None;
    }
    let mut p = Pixmap::new(w as u32, h as u32)?;
    let baseline = ((pad + b.ascent) * scale).round();
    draw(&mut p.as_mut(), b, pad * scale, baseline, scale);
    Some(p)
}

/// A white page.
pub fn page(width: u32, height: u32) -> Option<Pixmap> {
    let mut p = Pixmap::new(width, height)?;
    p.fill(Color::WHITE);
    Some(p)
}

/// Stands in for a picture that could not be read.
pub fn grey(width: u32, height: u32) -> Option<Pixmap> {
    let mut p = Pixmap::new(width, height)?;
    p.fill(Color::from_rgba8(0xd8, 0xd8, 0xdc, 255));
    Some(p)
}

/// The type of a picture file, by content, as Mathcad names it.
pub fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => Some("png"),
        image::ImageFormat::Jpeg => Some("jpg"),
        image::ImageFormat::Bmp => Some("bmp"),
        image::ImageFormat::Gif => Some("gif"),
        _ => None,
    }
}

/// Pixels per inch across and down, as the file says; 96 if it does not.
pub fn resolution(bytes: &[u8]) -> (f64, f64) {
    let found = match picture_kind(bytes) {
        Some("png") => png_resolution(bytes),
        Some("jpg") => jpeg_resolution(bytes),
        Some("bmp") => {
            let at = |i: usize| Some(f64::from(u32::from_le_bytes(word(bytes, i)?)) * 0.0254);
            at(38).zip(at(42))
        }
        _ => None,
    };
    found
        .filter(|(x, y)| [x, y].iter().all(|v| (1.0..100_000.0).contains(*v)))
        .unwrap_or((96.0, 96.0))
}

fn word(bytes: &[u8], at: usize) -> Option<[u8; 4]> {
    bytes.get(at..at.checked_add(4)?)?.try_into().ok()
}

fn png_resolution(bytes: &[u8]) -> Option<(f64, f64)> {
    let number = |at: usize| word(bytes, at).map(u32::from_be_bytes);
    let mut at = 8;
    loop {
        let len = usize::try_from(number(at)?).ok()?;
        match &word(bytes, at + 4)? {
            b"pHYs" if bytes.get(at + 16) == Some(&1) => {
                let dpi = |at| Some(f64::from(number(at)?) * 0.0254);
                return dpi(at + 8).zip(dpi(at + 12));
            }
            b"IDAT" | b"pHYs" => return None,
            _ => at = at.checked_add(len)?.checked_add(12)?,
        }
    }
}

fn jpeg_resolution(bytes: &[u8]) -> Option<(f64, f64)> {
    let number = |at: usize| Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]));
    let mut at = 2;
    loop {
        match number(at)? {
            0xffe0 if bytes.get(at + 4..at + 9) == Some(b"JFIF\0") => {
                let unit = match bytes.get(at + 11)? {
                    1 => 1.0,
                    2 => 2.54,
                    _ => return None,
                };
                let dpi = |at| Some(f64::from(number(at)?) * unit);
                return dpi(at + 12).zip(dpi(at + 14));
            }
            // The picture itself begins.
            0xffda | 0..=0xfeff => return None,
            _ => at += 2 + usize::from(number(at + 2)?.max(2)),
        }
    }
}

/// The pixels of all pictures of a sheet together: a small file can say that it has any number.
pub const MOST_PIXELS: u64 = 100_000_000;

/// How many pixels a picture says it has.
pub fn pixels(bytes: &[u8]) -> u64 {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok();
    let size = reader.and_then(|r| r.into_dimensions().ok());
    size.map_or(0, |(w, h)| u64::from(w) * u64::from(h))
}

/// Decode a picture by its content: Mathcad stores bitmaps under `.png` names.
pub fn decode(bytes: &[u8]) -> Result<Pixmap, String> {
    if pixels(bytes) > MOST_PIXELS {
        return Err("Das Bild ist zu groß.".into());
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    let mut img = reader.decode().map_err(|e| e.to_string())?.into_rgba8();
    // 32-bit bitmaps often leave alpha unused.
    if img.pixels().all(|p| p.0[3] == 0) {
        img.pixels_mut().for_each(|p| p.0[3] = 255);
    }
    let mut out = Pixmap::new(img.width(), img.height()).ok_or("empty picture")?;
    for (to, from) in out.pixels_mut().iter_mut().zip(img.pixels()) {
        let [r, g, b, a] = from.0;
        *to = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Ok(out)
}

/// `src` scaled to `width` x `height` pixels.
pub fn scaled(src: &Pixmap, width: u32, height: u32) -> Option<Pixmap> {
    let mut out = Pixmap::new(width, height)?;
    let t = Transform::from_scale(
        width as f32 / src.width() as f32,
        height as f32 / src.height() as f32,
    );
    let paint =
        tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, src.as_ref(), &paint, t, None);
    Some(out)
}

/// Only this part (left, top, right, bottom) of `src` scaled to `width` x `height` pixels.
pub fn scaled_part(src: &Pixmap, [width, height]: [f32; 2], part: [f32; 4]) -> Option<Pixmap> {
    let [l, t, r, b] = part;
    let mut out = Pixmap::new((r - l) as u32, (b - t) as u32)?;
    let scale = Transform::from_scale(width / src.width() as f32, height / src.height() as f32);
    let paint =
        tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, src.as_ref(), &paint, scale.post_translate(-l, -t), None);
    Some(out)
}

/// Colour of the worksheet grid.
pub const GRID_RGB: [u8; 3] = [0xe0, 0xec, 0xf4];

/// One-pixel grid lines over `area` (left, top, right, bottom) in worksheet units.
pub fn grid(target: &mut Pixmap, area: [f32; 4], step: f32, scale: f32) {
    let [l, t, r, b] = area.map(|v| (v * scale).round());
    let mut paint = Paint::default();
    paint.set_color_rgba8(GRID_RGB[0], GRID_RGB[1], GRID_RGB[2], 255);
    let mut line = |x, y, w, h| {
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            target.fill_rect(rect, &paint, Transform::identity(), None);
        }
    };
    let mut i = 0;
    while area[0] + i as f32 * step <= area[2] + 0.1 {
        line(((area[0] + i as f32 * step) * scale).round(), t, 1.0, b - t);
        i += 1;
    }
    let mut i = 0;
    while area[1] + i as f32 * step <= area[3] + 0.1 {
        line(l, ((area[1] + i as f32 * step) * scale).round(), r - l, 1.0);
        i += 1;
    }
}

/// Copy `src` onto `target` at whole pixels.
pub fn stamp(target: &mut Pixmap, src: &Pixmap, x: i32, y: i32) {
    let paint = tiny_skia::PixmapPaint::default();
    target.draw_pixmap(x, y, src.as_ref(), &paint, Transform::identity(), None);
}

/// The same, but only inside of `area`: left, top, right and bottom in pixels.
pub fn stamp_in(target: &mut Pixmap, src: &Pixmap, (x, y): (i32, i32), area: [i32; 4]) {
    let [left, top, right, bottom] = area;
    let (w, h) = (src.width() as i32, src.height() as i32);
    if x >= left && y >= top && x + w <= right && y + h <= bottom {
        return stamp(target, src, x, y);
    }
    let (x0, y0) = (x.max(left), y.max(top));
    let size = |a: i32, b: i32| u32::try_from(b - a).unwrap_or(0);
    let (w, h) = (size(x0, (x + w).min(right)), size(y0, (y + h).min(bottom)));
    if let Some(mut cut) = Pixmap::new(w, h) {
        stamp(&mut cut, src, x - x0, y - y0);
        stamp(target, &cut, x0, y0);
    }
}

/// Make a part of a picture fainter: `area` is left, top, right and bottom in pixels.
pub fn fade(p: &mut Pixmap, area: [f32; 4], strength: f32) {
    let width = p.width() as usize;
    let [x0, y0, x1, y1] = area.map(|v| v.round().max(0.0) as usize);
    let part = |v: u8| (f32::from(v) * strength).round() as u8;
    for row in p.pixels_mut().chunks_mut(width.max(1)).take(y1).skip(y0) {
        for c in row.iter_mut().take(x1).skip(x0) {
            let parts = [c.red(), c.green(), c.blue(), c.alpha()].map(part);
            let [r, g, b, a] = parts;
            if let Some(new) = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, a) {
                *c = new;
            }
        }
    }
}

/// Straight (not premultiplied) RGBA bytes.
pub fn rgba(p: &Pixmap) -> Vec<u8> {
    p.pixels()
        .iter()
        .flat_map(|c| {
            let c = c.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

/// The picture as a PNG file that says how many pixels are an inch.
pub fn png(p: &Pixmap, per_inch: f32) -> Option<Vec<u8>> {
    let mut file = p.encode_png().ok()?;
    let per_metre = ((per_inch / 0.0254).round() as u32).to_be_bytes();
    let chunk = [&b"pHYs"[..], &per_metre, &per_metre, &[1]].concat();
    let crc = !chunk.iter().fold(!0u32, |crc, b| {
        (0..8).fold(crc ^ u32::from(*b), |c, _| (c >> 1) ^ (0xedb8_8320 * (c & 1)))
    });
    // Behind the signature and the header, which are always this long.
    let chunk = [&9u32.to_be_bytes()[..], &chunk, &crc.to_be_bytes()].concat();
    file.splice(33..33, chunk);
    Some(file)
}

/// A bitmap file as a PNG, which is much smaller, as Mathcad keeps one that is pasted; other files as they are.
pub fn without_bmp(bytes: Vec<u8>) -> Vec<u8> {
    let (x, y) = resolution(&bytes);
    // With other resolutions across and down it stays what it is: `png` knows only one.
    if !bytes.starts_with(b"BM") || (x - y).abs() > 0.1 {
        return bytes;
    }
    decode(&bytes).ok().and_then(|p| png(&p, x as f32)).unwrap_or(bytes)
}

/// The same as a bitmap file, with 32 bits a pixel, for programs that know no PNG.
pub fn bmp(p: &Pixmap, per_inch: f32) -> Vec<u8> {
    const HEAD: u32 = 14 + 40 + 12;
    let size = p.width() * p.height() * 4;
    let per_metre = (per_inch / 0.0254).round() as u32;
    let mut out = b"BM".to_vec();
    for v in [HEAD + size, 0, HEAD, 40, p.width(), p.height(), 1 | 32 << 16, 3, size] {
        out.extend(v.to_le_bytes());
    }
    // The resolution, no palette, and which bits are red, green and blue.
    for v in [per_metre, per_metre, 0, 0, 0xff_0000, 0xff00, 0xff] {
        out.extend(v.to_le_bytes());
    }
    // From the bottom up.
    for row in p.pixels().chunks(p.width() as usize).rev() {
        out.extend(row.iter().flat_map(|c| {
            let c = c.demultiply();
            [c.blue(), c.green(), c.red(), c.alpha()]
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A few bytes can say that they are a picture of any size.
    #[test]
    fn huge_pictures_are_not_unpacked() {
        let mut bmp = bmp(&page(7, 5).unwrap(), 96.0);
        assert_eq!(pixels(&bmp), 35);
        bmp[18..22].copy_from_slice(&60_000_i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&60_000_i32.to_le_bytes());
        assert_eq!(pixels(&bmp), 3_600_000_000);
        assert_eq!(decode(&bmp).err().as_deref(), Some("Das Bild ist zu groß."));
    }

    #[test]
    fn written_pictures_are_read_with_their_resolution() {
        let mut p = page(7, 5).unwrap();
        fade(&mut p, [0.0, 0.0, 3.0, 2.0], 0.5);
        p.pixels_mut()[34] = tiny_skia::PremultipliedColorU8::from_rgba(200, 100, 50, 255).unwrap();
        let q = Pixmap::clone(&p);
        for file in [png(&p, 192.0).unwrap(), bmp(&p, 192.0)] {
            let (x, y) = resolution(&file);
            assert!((x - 192.0).abs() < 0.1 && (y - 192.0).abs() < 0.1);
            let back = decode(&file).unwrap();
            assert_eq!((back.width(), back.height()), (7, 5));
            assert_eq!(back.pixels()[34], q.pixels()[34]);
            assert_eq!(back.pixels()[20], q.pixels()[20]);
        }
    }

    #[test]
    fn reads_the_resolution() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x02gAMAab????\0\0\0\x09pHYs".to_vec();
        png.extend([0, 0, 0x1d, 0x88, 0, 0, 0x0e, 0xc4, 1]);
        let (x, y) = resolution(&png);
        assert!((x - 192.0).abs() < 0.1 && (y - 96.0).abs() < 0.1, "{x} {y}");
        let jpg = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01\x01\x00\x48\x00\x60\0\0";
        assert_eq!(resolution(jpg), (72.0, 96.0));
        for n in 0..png.len() {
            resolution(&png[..n]);
            resolution(&jpg[..n.min(jpg.len())]);
        }
        assert_eq!(resolution(b"GIF89a"), (96.0, 96.0));
    }

    #[test]
    fn decodes_by_content_and_survives_junk() {
        let mut img = image::RgbaImage::new(3, 2);
        img.put_pixel(1, 1, image::Rgba([200, 10, 20, 255]));
        for format in [image::ImageFormat::Bmp, image::ImageFormat::Png] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            img.write_to(&mut bytes, format).unwrap();
            let p = decode(bytes.get_ref()).unwrap();
            assert_eq!((p.width(), p.height()), (3, 2));
            let c = p.pixel(1, 1).unwrap();
            assert_eq!((c.red(), c.green(), c.blue()), (200, 10, 20));
        }
        assert!(decode(b"no picture").is_err());
        assert!(decode(b"").is_err());
        assert!(decode(b"BM\xff\xff\xff\xff").is_err());
    }

    #[test]
    fn huge_blocks_are_refused() {
        let b = Block { width: 1e9, ascent: 1.0, ..Block::default() };
        assert!(block(&b, 0.0, 1.0).is_none());
    }
}
