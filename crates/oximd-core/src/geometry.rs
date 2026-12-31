/// A box as its two horizontal and two vertical edges: `(x0, y0, x1, y1)`.
pub type Bbox = (f64, f64, f64, f64);

pub fn bbox_union(a: Bbox, b: Bbox) -> Bbox {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

pub fn bbox_intersection(a: Bbox, b: Bbox) -> Option<Bbox> {
    let shared = (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3));
    (shared.0 <= shared.2 && shared.1 <= shared.3).then_some(shared)
}

pub fn bbox_contains(a: Bbox, b: Bbox) -> bool {
    a.0 <= b.0 && a.1 <= b.1 && a.2 >= b.2 && a.3 >= b.3
}
