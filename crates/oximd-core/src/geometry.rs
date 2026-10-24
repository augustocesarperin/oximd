/// A box as its two horizontal and two vertical edges: `(x0, y0, x1, y1)`.
pub type Bbox = (f64, f64, f64, f64);

pub fn bbox_union(a: Bbox, b: Bbox) -> Bbox {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}
