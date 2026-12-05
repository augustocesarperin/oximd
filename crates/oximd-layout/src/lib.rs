mod line_flow;
mod xycut;

pub use line_flow::{Flow, Mark, TextLine, Word, line_flow};
pub use xycut::XYCutStrategy;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutSpan {
    pub sequence: usize,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl LayoutSpan {
    pub fn new(sequence: usize, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self {
            sequence,
            x0: x0.min(x1),
            y0: y0.min(y1),
            x1: x0.max(x1),
            y1: y0.max(y1),
        }
    }

    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }
}
