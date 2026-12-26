//! A drawing kept as shapes, so it stays sharp at any size.

use fuse_ui::{Canvas, Color, Matrix, Path, Pen, Rect};

#[derive(Clone)]
pub enum Part {
    Group(Group),
    Shape(Shape),
}

#[derive(Clone)]
pub struct Shape {
    pub path: Path,
    pub fill: Option<Color>,
    pub pen: Option<Pen>,
}

#[derive(Clone)]
pub struct Group {
    pub parts: Vec<Part>,
    pub opacity: f64,
    pub transform: Matrix,
}

impl Default for Group {
    fn default() -> Self {
        Self { parts: vec![], opacity: 1.0, transform: Matrix::IDENTITY }
    }
}

impl Shape {
    pub fn draw(&self, canvas: &mut Canvas) {
        if let Some(fill) = self.fill {
            canvas.fill(&self.path, fill);
        }
        if let Some(pen) = &self.pen {
            canvas.stroke(&self.path, pen);
        }
    }
    /// With its line. Empty when it draws nothing.
    pub fn bounds(&self) -> Rect {
        match (&self.pen, self.fill) {
            (Some(pen), _) => self.path.stroke_bounds(pen.width),
            (None, Some(_)) => self.path.bounds(),
            _ => Rect::default(),
        }
    }
}

impl Group {
    pub fn draw(&self, canvas: &mut Canvas) {
        canvas.with_transform(self.transform, |canvas| {
            let draw = |canvas: &mut Canvas| {
                for part in &self.parts {
                    match part {
                        Part::Group(g) => g.draw(canvas),
                        Part::Shape(s) => s.draw(canvas),
                    }
                }
            };
            if self.opacity < 1.0 { canvas.with_opacity(self.opacity, draw) } else { draw(canvas) }
        });
    }
    pub fn bounds(&self) -> Rect {
        let own = |p: &Part| match p {
            Part::Group(g) => g.bounds(),
            Part::Shape(s) => s.bounds(),
        };
        let inside = self.parts.iter().map(own).filter(|r| !r.is_empty()).reduce(Rect::union);
        inside.map_or(Rect::default(), |r| self.transform.bounds(r))
    }
    pub fn groups(&self) -> impl Iterator<Item = &Group> {
        self.parts.iter().filter_map(|p| if let Part::Group(g) = p { Some(g) } else { None })
    }
    /// The first shape right inside it.
    pub fn shape(&self) -> Option<&Shape> {
        self.parts.iter().find_map(|p| if let Part::Shape(s) = p { Some(s) } else { None })
    }
}
