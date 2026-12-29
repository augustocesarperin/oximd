use super::*;

mod inks;
mod layers;

pub(super) use inks::Inks;
pub(super) use layers::Layers;

type Rgb = [f64; 3];

const PAPER: Rgb = [1.0; 3];
const SAME_COLOR: f64 = 0.05;
const MIN_GROUND: f64 = 3.0;
const MIN_LETTER_SHARE: f64 = 0.3;
const MAX_LETTER_SHARE: f64 = 1.1;
const MIN_SHARE_ON_A_SHAPE: f64 = 0.5;
const MAX_PAINTS: usize = 20_000;
const MAX_GROUNDS: usize = 64;
const MAX_COMPARISONS: usize = 100_000_000;
const SMALLEST_READABLE: f64 = 1.5;
const SMALLEST_SHARE_OF_PAGE: f64 = 0.002;
pub(super) const EVERYWHERE: Bbox = (f64::MIN, f64::MIN, f64::MAX, f64::MAX);

pub(super) fn smallest_readable_size(doc: &Document, page_id: ObjectId) -> f64 {
    page_box(doc, page_id).map_or(SMALLEST_READABLE, |[x0, y0, x1, y1]| {
        let longest_side = (x1 - x0).abs().max((y1 - y0).abs());
        SMALLEST_READABLE.min(SMALLEST_SHARE_OF_PAGE * longest_side)
    })
}

#[derive(Clone, Copy)]
pub(super) enum Look {
    Unseen,
    Undrawn,
    Drawn { color: Rgb, alpha: f64 },
    Unknown,
}

impl Look {
    fn blends_into(self, ground: Rgb) -> bool {
        match self {
            Self::Drawn { color, alpha } => iter::zip(color, ground)
                .all(|(ink, ground)| (ink - ground).abs() * alpha <= SAME_COLOR),
            _ => false,
        }
    }
}

struct Letters {
    area: Option<Bbox>,
    look: Look,
    is_a_shape: bool,
}

struct Paint {
    area: Bbox,
    color: Option<Rgb>,
    letters_before: usize,
}

#[derive(Default)]
pub(super) struct Canvas {
    letters: Vec<Letters>,
    paints: Vec<Paint>,
    grounds: Vec<Rgb>,
}

impl Canvas {
    pub(super) fn write(&mut self, text: &str, area: Option<Bbox>, look: Look) {
        self.letters.push(Letters {
            area,
            look,
            is_a_shape: could_be_a_shape(text),
        });
    }

    pub(super) fn paint(&mut self, area: Bbox, color: Option<Rgb>) {
        if self.paints.len() == MAX_PAINTS {
            return;
        }
        if let Some(color) = color.filter(|_| is_large(area))
            && self.grounds.len() < MAX_GROUNDS
            && !self.grounds.contains(&color)
        {
            self.grounds.push(color);
        }
        self.paints.push(Paint {
            area,
            color,
            letters_before: self.letters.len(),
        });
    }

    pub(super) fn hidden_letters(&self, marks: Option<&Vec<Mark>>) -> Vec<bool> {
        let mut hidden = vec![false; self.letters.len()];
        let mut undrawn = Vec::new();
        let mut blended = Vec::new();
        for (at, letters) in self.letters.iter().enumerate() {
            let Some(area) = letters.area else {
                continue;
            };
            match letters.look {
                Look::Unseen => hidden[at] = true,
                Look::Undrawn => undrawn.push((at, area)),
                Look::Drawn { .. } if self.may_blend(letters.look) => blended.push((at, area)),
                Look::Drawn { .. } | Look::Unknown => {}
            }
        }
        if self.paints.len() == MAX_PAINTS {
            return hidden;
        }
        if let Some(marks) = marks
            && is_quick(undrawn.len(), marks.len() + self.paints.len())
        {
            for (at, area) in undrawn {
                hidden[at] = !self.shows_a_picture(0, area)
                    && !marks.iter().any(|mark| may_show_letters(mark, area));
            }
        }
        if is_quick(blended.len(), self.paints.len() + self.letters.len()) {
            for (at, area) in blended {
                hidden[at] = self.lies_on_its_own_color(at, area)
                    && !self.shows_a_picture(self.painted_before(at), area)
                    && !self.lies_on_a_shape(at, area);
            }
        }
        for at in self.covered_letters() {
            hidden[at] = true;
        }
        hidden
    }

    fn may_blend(&self, look: Look) -> bool {
        self.grounds.len() == MAX_GROUNDS
            || look.blends_into(PAPER)
            || self.grounds.iter().any(|&ground| look.blends_into(ground))
    }

    fn lies_on_its_own_color(&self, at: usize, area: Bbox) -> bool {
        let look = self.letters[at].look;
        let below = &self.paints[..self.painted_before(at)];
        for paint in below.iter().rev().filter(|paint| overlap(paint.area, area)) {
            if !paint.color.is_some_and(|color| look.blends_into(color)) {
                return false;
            }
            if holds(paint.area, area) {
                return true;
            }
        }
        look.blends_into(PAPER)
    }

    fn painted_before(&self, at: usize) -> usize {
        self.paints
            .partition_point(|paint| paint.letters_before <= at)
    }

    fn shows_a_picture(&self, from: usize, area: Bbox) -> bool {
        self.paints[from..]
            .iter()
            .any(|paint| paint.color.is_none() && overlap(paint.area, area))
    }

    fn lies_on_a_shape(&self, at: usize, area: Bbox) -> bool {
        let look = self.letters[at].look;
        self.letters[..at].iter().any(|below| {
            let shows = match below.look {
                Look::Unseen | Look::Undrawn => false,
                Look::Drawn { color, .. } => !look.blends_into(color),
                Look::Unknown => true,
            };
            let shared = below.area.and_then(|below| bbox_intersection(area, below));
            shows
                && below.is_a_shape
                && shared.is_some_and(|shared| size(shared) >= MIN_SHARE_ON_A_SHAPE * size(area))
        })
    }

    fn covered_letters(&self) -> Vec<usize> {
        let covers: Vec<&Paint> = self
            .paints
            .iter()
            .filter(|paint| paint.letters_before > 0 && paint.color.is_some())
            .filter(|paint| is_large(paint.area))
            .collect();
        if covers.is_empty() {
            return Vec::new();
        }
        let mut by_foot: Vec<(usize, Bbox)> = self
            .letters
            .iter()
            .enumerate()
            .filter(|(_, letters)| !matches!(letters.look, Look::Undrawn))
            .filter_map(|(at, letters)| Some((at, letters.area?)))
            .collect();
        by_foot.sort_by(|(_, a), (_, b)| a.1.total_cmp(&b.1));
        let mut is_covered = vec![false; by_foot.len()];
        let mut compared = 0;
        for cover in covers {
            let from = by_foot.partition_point(|(_, area)| area.1 < cover.area.1);
            let to = by_foot.partition_point(|(_, area)| area.1 <= cover.area.3);
            compared += to.saturating_sub(from);
            if compared > MAX_COMPARISONS {
                return Vec::new();
            }
            for index in from..to {
                let (at, area) = by_foot[index];
                is_covered[index] |= at < cover.letters_before && holds(cover.area, area);
            }
        }
        let mut covered: Vec<(usize, Bbox)> = iter::zip(by_foot, is_covered)
            .filter_map(|(letters, is_covered)| is_covered.then_some(letters))
            .collect();
        if !is_quick(covered.len(), self.paints.len()) {
            return Vec::new();
        }
        covered.retain(|&(at, area)| !self.shows_a_picture(self.painted_before(at), area));
        covered.into_iter().map(|(at, _)| at).collect()
    }
}

fn is_quick(some: usize, others: usize) -> bool {
    some.saturating_mul(others) <= MAX_COMPARISONS
}

fn could_be_a_shape(text: &str) -> bool {
    let mut signs = text.chars().filter(|sign| !sign.is_whitespace());
    let is_a_shape = |sign: char| !sign.is_alphanumeric() && !sign.is_ascii_punctuation();
    match (signs.next(), signs.next()) {
        (Some(_), None) => true,
        (Some(first), Some(second)) => [first, second].into_iter().chain(signs).all(is_a_shape),
        (None, _) => false,
    }
}

fn is_large((x0, y0, x1, y1): Bbox) -> bool {
    x1 - x0 >= MIN_GROUND && y1 - y0 >= MIN_GROUND
}

fn size((x0, y0, x1, y1): Bbox) -> f64 {
    (x1 - x0) * (y1 - y0)
}

fn overlap(a: Bbox, b: Bbox) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn holds(outer: Bbox, inner: Bbox) -> bool {
    outer.0 <= inner.0 && outer.1 <= inner.1 && outer.2 >= inner.2 && outer.3 >= inner.3
}

fn may_show_letters(mark: &Mark, letters: Bbox) -> bool {
    let height = |area: Bbox| area.3 - area.1;
    let share = height(mark.bbox) / height(letters);
    let could_be_a_letter = (MIN_LETTER_SHARE..=MAX_LETTER_SHARE).contains(&share);
    bbox_intersection(mark.bbox, letters).is_some()
        && (mark.kind != MarkKind::Straight || could_be_a_letter)
}
