mod xycut;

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
    #[inline]
    pub fn left(&self) -> f32 {
        self.x0
    }

    #[inline]
    pub fn right(&self) -> f32 {
        self.x1
    }

    #[inline]
    pub fn top(&self) -> f32 {
        self.y0
    }

    #[inline]
    pub fn bottom(&self) -> f32 {
        self.y1
    }

    #[inline]
    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    #[inline]
    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }
}

pub fn layout_span_from_points(index: usize, x0: f32, y0: f32, x1: f32, y1: f32) -> LayoutSpan {
    LayoutSpan {
        sequence: index,
        x0: x0.min(x1),
        y0: y0.min(y1),
        x1: x0.max(x1),
        y1: y0.max(y1),
    }
}
