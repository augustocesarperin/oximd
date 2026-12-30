use image::GrayImage;
use image::imageops::rotate90;
use oximd_core::Error;

use crate::letters::Allowed;
use crate::read::LineReader;
use crate::{Finds, LineBox};

const SAME_PLACE: f32 = 0.5;
const SURE: f32 = 0.9;

pub(crate) fn settle(
    page: &GrayImage,
    places: &mut Vec<LineBox>,
    find: &Finds<'_>,
    reader: &LineReader,
) -> Result<(), Error> {
    let crowd = crowd(places);
    if crowd.is_empty() {
        return Ok(());
    }
    let found = find(&rotate90(page))?.lines;
    let lines = lines_over(&crowd, &found, page.height() as f32);
    put_lines_for_pieces(places, lines, |place| {
        place
            .ways_to_read()
            .iter()
            .try_fold(0.0, |surest: f32, way| {
                let glance = reader.look(page, way)?;
                Ok(surest.max(glance.certainty(Allowed::EVERYTHING)))
            })
    })
}

fn crowd(places: &[LineBox]) -> Vec<LineBox> {
    let is_crowded = |(at, place): (usize, &LineBox)| {
        places.iter().enumerate().any(|(other_at, other)| {
            at != other_at
                && (place.is_tall() || other.is_tall())
                && shared(place, other) >= SAME_PLACE
        })
    };
    let crowded = places.iter().enumerate().filter(|&place| is_crowded(place));
    crowded.map(|(_, place)| *place).collect()
}

fn lines_over(crowd: &[LineBox], found: &[LineBox], page_height: f32) -> Vec<LineBox> {
    found
        .iter()
        .map(|line| standing(line, page_height))
        .filter(|line| line.is_tall() && crowd.iter().any(|piece| line.covers(piece.center)))
        .collect()
}

fn put_lines_for_pieces(
    places: &mut Vec<LineBox>,
    lines: Vec<LineBox>,
    certainty: impl Fn(&LineBox) -> Result<f32, Error>,
) -> Result<(), Error> {
    for line in lines {
        let is_a_piece =
            |place: &LineBox| shared(place, &line) >= SAME_PLACE || line.covers(place.center);
        let (pieces, others): (Vec<LineBox>, Vec<LineBox>) =
            places.iter().partition(|place| is_a_piece(place));
        let certainties = pieces
            .iter()
            .map(&certainty)
            .collect::<Result<Vec<_>, Error>>()?;
        let of_pieces = certainties.iter().sum::<f32>() / certainties.len().max(1) as f32;
        if certainty(&line)? >= of_pieces.min(SURE) {
            *places = others;
            places.push(line);
        }
    }
    Ok(())
}

fn standing(line: &LineBox, page_height: f32) -> LineBox {
    let (x, y) = line.center;
    LineBox {
        center: (y, page_height - x),
        along: line.along,
        length: line.height,
        height: line.length,
    }
}

fn shared(a: &LineBox, b: &LineBox) -> f32 {
    let (a, b) = (a.bounds(), b.bounds());
    let width = (a.2.min(b.2) - a.0.max(b.0)).max(0.0);
    let height = (a.3.min(b.3) - a.1.max(b.1)).max(0.0);
    let area = |(left, top, right, bottom): (f32, f32, f32, f32)| (right - left) * (bottom - top);
    width * height / area(a).min(area(b)).max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(center: (f32, f32), length: f32, height: f32) -> LineBox {
        LineBox {
            center,
            along: (1.0, 0.0),
            length,
            height,
        }
    }

    #[test]
    fn pieces_of_a_line_that_runs_up_the_page_make_way_for_the_line() {
        let pieces = [100.0, 130.0, 160.0].map(|y| place((40.0, y), 45.0, 90.0));
        let mark = place((42.0, 120.0), 20.0, 22.0);
        let number = place((80.0, 130.0), 30.0, 14.0);
        let mut places = vec![number, pieces[0], pieces[1], mark, pieces[2]];
        let line = place((300.0 - 130.0, 40.0), 160.0, 18.0);
        let elsewhere = place((300.0 - 130.0, 200.0), 160.0, 18.0);

        let crowd = crowd(&places);
        let lines = lines_over(&crowd, &[line, elsewhere], 300.0);
        put_lines_for_pieces(&mut places, lines, |place| {
            Ok(if place.height == 160.0 { 0.8 } else { 0.6 })
        })
        .expect("read");

        assert_eq!(crowd, [pieces[0], pieces[1], mark, pieces[2]]);
        assert_eq!(places, [number, place((40.0, 130.0), 18.0, 160.0)]);
    }

    #[test]
    fn numbers_under_one_another_are_no_line_that_runs_up_the_page() {
        let numbers = [100.0, 130.0, 160.0].map(|y| place((40.0, y), 45.0, 18.0));
        let mut places = numbers.to_vec();
        let column = place((40.0, 130.0), 45.0, 80.0);

        put_lines_for_pieces(&mut places, vec![column], |place| {
            Ok(if place.height == 80.0 { 0.8 } else { 0.95 })
        })
        .expect("read");

        assert_eq!(places, numbers);
    }

    #[test]
    fn brackets_and_lines_of_text_are_no_crowd() {
        let text = [40.0, 60.0].map(|y| place((200.0, y), 300.0, 24.0));
        let brackets = [30.0, 370.0].map(|x| place((x, 50.0), 10.0, 60.0));

        assert!(crowd(&[text, brackets].concat()).is_empty());
    }

    #[test]
    fn a_line_that_runs_up_the_page_is_read_upwards_and_downwards() {
        let line = place((100.0, 40.0), 160.0, 18.0);

        let ways = standing(&line, 300.0).ways_to_read();

        assert_eq!(ways.len(), 2);
        assert!(ways.iter().any(|way| way.along == (0.0, -1.0)));
        assert!(ways.iter().all(|way| way.center == (40.0, 200.0)));
        assert!(
            ways.iter()
                .all(|way| (way.length, way.height) == (160.0, 18.0))
        );
    }
}
