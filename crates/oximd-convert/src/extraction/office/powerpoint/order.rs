/// A gap between two rows counts for more than one between columns: most slides are read across.
const ROWS_FIRST: f64 = 2.0;
/// A label takes less room than this part of what it names.
const ROOM_OF_LABELS: f64 = 0.5;
/// Each cut goes one call deeper.
const MOST_CUT: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Frame {
    pub(super) left: f64,
    pub(super) top: f64,
    pub(super) right: f64,
    pub(super) bottom: f64,
}

impl Frame {
    pub(super) fn width(&self) -> f64 {
        self.right - self.left
    }

    pub(super) fn height(&self) -> f64 {
        self.bottom - self.top
    }

    fn area(&self) -> f64 {
        self.width() * self.height()
    }

    pub(super) fn is_outside(&self, sheet: &Self) -> bool {
        self.right <= sheet.left
            || self.left >= sheet.right
            || self.bottom <= sheet.top
            || self.top >= sheet.bottom
    }
}

#[derive(Clone, Copy)]
enum Across {
    Rows,
    Columns,
}

impl Across {
    fn span(self, frame: &Frame) -> (f64, f64) {
        match self {
            Self::Rows => (frame.top, frame.bottom),
            Self::Columns => (frame.left, frame.right),
        }
    }
}

pub(super) fn reading_order(frames: &[Frame]) -> Vec<usize> {
    let mut places: Vec<usize> = (0..frames.len()).collect();
    if places.len() <= MOST_CUT {
        cut(&mut places, frames);
    } else {
        from_the_top(&mut places, frames);
    }
    places
}

fn from_the_top(places: &mut [usize], frames: &[Frame]) {
    places.sort_by(|&a, &b| {
        let by_top = frames[a].top.total_cmp(&frames[b].top);
        by_top.then(frames[a].left.total_cmp(&frames[b].left))
    });
}

fn cut(places: &mut [usize], frames: &[Frame]) {
    let rows = Parts::of(places, frames, Across::Rows);
    let columns = Parts::of(places, frames, Across::Columns);
    let is_by_rows = match (rows.widest, columns.widest) {
        (None, None) => return from_the_top(places, frames),
        (None, Some(_)) => false,
        (Some(_), None) => true,
        (Some((row, _)), Some((column, _))) => {
            match (
                columns.open_with_labels(frames),
                rows.open_with_labels(frames),
            ) {
                (true, false) => true,
                (false, true) => false,
                _ => row * ROWS_FIRST >= column,
            }
        }
    };
    let parts = if is_by_rows { rows } else { columns };
    places.copy_from_slice(&parts.places);
    let before = parts.widest.map_or(0, |(_, before)| before);
    let (before, after) = places.split_at_mut(before);
    cut(before, frames);
    cut(after, frames);
}

struct Parts {
    places: Vec<usize>,
    starts: Vec<usize>,
    widest: Option<(f64, usize)>,
}

impl Parts {
    fn of(places: &[usize], frames: &[Frame], across: Across) -> Self {
        let span = |place: usize| across.span(&frames[place]);
        let mut places = places.to_vec();
        places.sort_by(|&a, &b| span(a).0.total_cmp(&span(b).0));
        let mut starts = vec![0];
        let mut widest: Option<(f64, usize)> = None;
        let mut end = places.first().map_or(0.0, |&place| span(place).1);
        for (at, &place) in places.iter().enumerate().skip(1) {
            let (from, to) = span(place);
            let width = from - end;
            if width >= 0.0 {
                starts.push(at);
                if widest.is_none_or(|(widest, _)| width > widest) {
                    widest = Some((width, at));
                }
            }
            end = end.max(to);
        }
        Self {
            places,
            starts,
            widest,
        }
    }

    fn open_with_labels(&self, frames: &[Frame]) -> bool {
        let end = self.starts.get(2).copied().unwrap_or(self.places.len());
        let [_, second, ..] = self.starts[..] else {
            return false;
        };
        let (first, second) = self.places[..end].split_at(second);
        let area = |part: &[usize]| part.iter().map(|&place| frames[place].area()).sum::<f64>();
        first.len() > 1
            && first.len() == second.len()
            && area(first) < area(second) * ROOM_OF_LABELS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(left: f64, top: f64, width: f64, height: f64) -> Frame {
        Frame {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    #[test]
    fn two_columns_are_read_one_after_the_other_below_what_spans_them() {
        let frames = [
            frame(50.0, 60.0, 40.0, 30.0),
            frame(0.0, 0.0, 90.0, 10.0),
            frame(0.0, 20.0, 40.0, 70.0),
            frame(50.0, 20.0, 40.0, 38.0),
        ];
        assert_eq!(reading_order(&frames), [1, 2, 3, 0]);
    }

    #[test]
    fn a_grid_of_cards_is_read_row_by_row() {
        let frames = [
            frame(50.0, 50.0, 40.0, 40.0),
            frame(0.0, 50.0, 40.0, 40.0),
            frame(50.0, 0.0, 40.0, 40.0),
            frame(0.0, 0.0, 40.0, 40.0),
        ];
        assert_eq!(reading_order(&frames), [3, 2, 1, 0]);
    }

    #[test]
    fn a_number_is_read_with_the_text_it_stands_beside() {
        let frames = [
            frame(0.0, 0.0, 10.0, 10.0),
            frame(0.0, 12.0, 10.0, 10.0),
            frame(0.0, 24.0, 10.0, 10.0),
            frame(18.0, 1.0, 90.0, 8.0),
            frame(18.0, 13.0, 90.0, 8.0),
            frame(18.0, 25.0, 90.0, 8.0),
        ];
        assert_eq!(reading_order(&frames), [0, 3, 1, 4, 2, 5]);
        let above = frames.map(|side| frame(side.top * 4.0, side.left, 20.0, side.width() / 2.0));
        assert_eq!(reading_order(&above), [0, 3, 1, 4, 2, 5]);
    }

    #[test]
    fn a_card_keeps_its_head_and_its_text_together() {
        let frames = [
            frame(0.0, 0.0, 28.0, 8.0),
            frame(35.0, 0.0, 28.0, 8.0),
            frame(0.0, 9.0, 28.0, 40.0),
            frame(35.0, 9.0, 28.0, 30.0),
        ];
        assert_eq!(reading_order(&frames), [0, 2, 1, 3]);
    }

    #[test]
    fn pieces_that_overlap_are_read_from_the_top() {
        let frames = [
            frame(10.0, 30.0, 50.0, 50.0),
            frame(0.0, 0.0, 50.0, 50.0),
            frame(5.0, 0.0, 50.0, 50.0),
        ];
        assert_eq!(reading_order(&frames), [1, 2, 0]);
        assert!(reading_order(&[]).is_empty());
        assert_eq!(
            reading_order(
                &[Frame {
                    left: f64::NAN,
                    ..Frame::default()
                }; 3]
            ),
            [0, 1, 2]
        );
    }
}
