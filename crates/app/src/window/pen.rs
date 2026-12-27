//! Drawing on the sheet so that only what changed has to be drawn again.
//!
//! Without a graphics card iced draws again just the places where something was or is. For a line it takes
//! its points for that, without its width: a horizontal one has no height at all and would never be
//! taken away. So under everything goes a shape that is not seen and is a little larger.
use iced::widget::canvas::path::lyon_path::Event;
use iced::widget::canvas::{Fill, Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Renderer, Size};

/// How much larger: more than half of the widest line.
const AROUND: f32 = 2.0;

pub(super) struct Pen(Frame);

impl Pen {
    pub fn new(renderer: &Renderer, size: Size) -> Self {
        Pen(Frame::new(renderer, size))
    }

    pub fn fill_rectangle(&mut self, at: Point, size: Size, fill: impl Into<Fill>) {
        self.touch(Rectangle::new(at, size));
        self.0.fill_rectangle(at, size, fill);
    }

    pub fn fill(&mut self, path: &Path, fill: impl Into<Fill>) {
        self.touch(room(path));
        self.0.fill(path, fill);
    }

    pub fn stroke<'a>(&mut self, path: &Path, stroke: impl Into<Stroke<'a>>) {
        self.touch(room(path));
        self.0.stroke(path, stroke);
    }

    /// iced knows where pictures and words are.
    pub fn fill_text(&mut self, text: Text) {
        self.0.fill_text(text);
    }

    pub fn draw_image(&mut self, area: Rectangle, image: iced::advanced::image::Image) {
        self.0.draw_image(area, image);
    }

    pub fn into_geometry(self) -> Geometry {
        self.0.into_geometry()
    }

    fn touch(&mut self, room: Rectangle) {
        let room = room.expand(AROUND);
        self.0.fill_rectangle(room.position(), room.size(), Color::TRANSPARENT);
    }
}

/// The room a path takes: around all its points, also those that only pull a curve.
fn room(path: &Path) -> Rectangle {
    let mut ends: Option<[f32; 4]> = None;
    let mut point = |x: f32, y: f32| {
        let [x0, y0, x1, y1] = ends.unwrap_or([x, y, x, y]);
        ends = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
    };
    for event in path.raw().iter() {
        match event {
            Event::Begin { at } => point(at.x, at.y),
            Event::Line { to, .. } => point(to.x, to.y),
            Event::Quadratic { ctrl, to, .. } => {
                point(ctrl.x, ctrl.y);
                point(to.x, to.y);
            }
            Event::Cubic { ctrl1, ctrl2, to, .. } => {
                point(ctrl1.x, ctrl1.y);
                point(ctrl2.x, ctrl2.y);
                point(to.x, to.y);
            }
            Event::End { .. } => {}
        }
    }
    let [x0, y0, x1, y1] = ends.unwrap_or_default();
    Rectangle::new(Point::new(x0, y0), Size::new(x1 - x0, y1 - y0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_room_around_all_its_points() {
        let line = Path::line(Point::new(3.0, 7.0), Point::new(15.0, 7.0));
        assert_eq!(room(&line), Rectangle::new(Point::new(3.0, 7.0), Size::new(12.0, 0.0)));
        let disc = room(&Path::circle(Point::new(20.0, 30.0), 5.0));
        assert!(disc.x <= 15.0 && disc.y <= 25.0, "{disc:?}");
        assert!(disc.x + disc.width >= 25.0 && disc.y + disc.height >= 35.0, "{disc:?}");
        assert_eq!(room(&Path::new(|_| {})).size(), Size::ZERO);
    }
}
