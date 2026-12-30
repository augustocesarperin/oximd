use crate::{LineBox, ReadLine};

mod signs;
mod spacing;
mod two_readings;

pub(crate) use spacing::Spacing;
pub(crate) use two_readings::{certainty, settled};

use signs::{Reads, by_signs};

const MIN_LINES: usize = 3;
const EVEN: f32 = 0.1;
const SAME_STEP: f32 = 0.1;
const LINES_TO_A_LINE_OF_CODE: usize = 4;
const SAME_ROW: f32 = 0.3;
const MIN_PITCH: f32 = 0.5;
const MAX_PITCH: f32 = 4.0;
const MAX_INDENT: f32 = 10.0;
const NEXT_ROW: f32 = 1.25;
const NEXT_BUT_ONE_ROW: f32 = 2.3;
const LEVEL: f32 = 0.9;
const MAX_SKIPPED_ROWS: usize = 4;
const MAX_OUTDENT: f32 = 3.5;

pub(crate) fn mark(lines: &mut [ReadLine], spacings: &[Option<Spacing>]) {
    let by_font = in_a_code_font(lines, spacings);
    let has_a_font = by_font.is_some();
    let mut reads =
        by_font.unwrap_or_else(|| lines.iter().map(|line| by_signs(&line.text())).collect());
    for (line, reads) in lines.iter().zip(&mut reads) {
        if line.place.along.0 < LEVEL {
            *reads = Reads::Prose;
        }
    }
    let columns = columns(lines);
    let pitch = pitch(lines, &columns, &reads).unwrap_or_default();
    let goes_on = |&above: &usize, &below: &usize| {
        let rows = if reads[above].tells_code() && reads[below].tells_code() {
            NEXT_BUT_ONE_ROW
        } else {
            NEXT_ROW
        };
        reads[above] != Reads::Prose
            && reads[below] != Reads::Prose
            && drop_between(&lines[above].place, &lines[below].place) <= rows * pitch
    };
    let mut code: Vec<usize> = Vec::new();
    for run in columns.iter().flat_map(|column| column.chunk_by(goes_on)) {
        let listing = listing_in(run, &reads);
        let sure = listing.iter().filter(|&&at| reads[at] == Reads::Code);
        let told = listing.iter().filter(|&&at| reads[at].tells_code());
        let is_code = match listing {
            [alone] if has_a_font => by_signs(&lines[*alone].text()).tells_code(),
            _ if has_a_font => true,
            _ => sure.count() >= MIN_LINES && 2 * told.count() >= listing.len(),
        };
        if is_code {
            code.extend(listing);
        }
    }
    let goes_on_in_its_row = |at: usize| {
        let place = &lines[at].place;
        reads[at] != Reads::Prose
            && code
                .iter()
                .any(|&code| is_in_the_same_row(&lines[code].place, place))
    };
    let pieces: Vec<usize> = (0..lines.len())
        .filter(|&at| goes_on_in_its_row(at))
        .collect();
    let counters: Vec<usize> = columns
        .iter()
        .flat_map(|column| counters_beside(lines, column, &pieces))
        .collect();
    for at in pieces.into_iter().chain(counters) {
        lines[at].code = true;
    }
}

fn counters_beside(lines: &[ReadLine], column: &[usize], code: &[usize]) -> Vec<usize> {
    let is_counter = |&at: &usize| {
        let text = lines[at].text();
        let number = text.trim_end_matches(['.', ':', '。']);
        !number.is_empty() && number.bytes().all(|ch| ch.is_ascii_digit())
    };
    let is_beside_code = |&at: &usize| {
        let counter = &lines[at].place;
        code.iter().map(|&code| &lines[code].place).any(|code| {
            let height = counter.height.max(code.height);
            drop_between(counter, code).abs() < SAME_ROW * height
                && code.start().0 > counter.start().0
                && aside(counter, code) < MAX_INDENT * height
        })
    };
    let beside = |counters: &[usize]| {
        let first = counters.iter().position(is_beside_code)?;
        let last = counters.iter().rposition(is_beside_code)?;
        (first < last).then(|| counters[first..=last].to_vec())
    };
    column
        .chunk_by(|a, b| is_counter(a) && is_counter(b))
        .filter_map(beside)
        .flatten()
        .collect()
}

fn listing_in<'a>(run: &'a [usize], reads: &[Reads]) -> &'a [usize] {
    let told = |&at: &usize| reads[at].tells_code();
    match (run.iter().position(told), run.iter().rposition(told)) {
        (Some(first), Some(last)) if run.iter().any(|&at| reads[at] == Reads::Code) => {
            &run[first..=last]
        }
        _ => &[],
    }
}

pub(crate) fn skipped_rows(lines: &[ReadLine]) -> Vec<LineBox> {
    let mut rows = Vec::new();
    for column in columns(lines) {
        for listing in column.split(|&at| !lines[at].code) {
            let places: Vec<LineBox> = listing.iter().map(|&at| lines[at].place).collect();
            rows.extend(rows_beside(&places));
        }
    }
    rows.retain(|row| {
        let taken = |line: &ReadLine| {
            is_in_row(&line.place, row) && (line.code || line.text().chars().count() > 1)
        };
        !lines.iter().any(taken)
    });
    rows
}

pub(crate) fn is_in_row(line: &LineBox, row: &LineBox) -> bool {
    drop_between(line, row).abs() < line.height / 2.0 && aside(line, row) <= 0.0
}

fn rows_beside(places: &[LineBox]) -> Vec<LineBox> {
    let drops = places
        .array_windows()
        .map(|[above, below]| drop_between(above, below));
    let Some(pitch) = drops.min_by(f32::total_cmp) else {
        return Vec::new();
    };
    let left = places.iter().map(|place| place.start().0);
    let left = left.fold(f32::INFINITY, f32::min);
    let right = places.iter().map(|place| place.start().0 + place.length);
    let right = right.fold(0.0, f32::max);
    let row = |beside: &LineBox, rows: f32| {
        let start = left - MAX_OUTDENT * beside.height;
        let length = right - start;
        LineBox {
            center: (start + length / 2.0, beside.start().1 + rows * pitch),
            along: (1.0, 0.0),
            length,
            height: beside.height,
        }
    };
    let between = places.array_windows().flat_map(|[above, below]| {
        let skipped = (drop_between(above, below) / pitch).round() as usize;
        (1..skipped.min(MAX_SKIPPED_ROWS)).map(move |rows| (above, rows as f32))
    });
    let ends = places.first().map(|first| (first, -1.0)).into_iter();
    let ends = ends.chain(places.last().map(|last| (last, 1.0)));
    ends.chain(between)
        .map(|(beside, rows)| row(beside, rows))
        .collect()
}

pub(crate) fn mark_headers(lines: &mut [ReadLine]) {
    for column in columns(lines) {
        for &[header, opening, body] in column.array_windows() {
            let drop = |a: usize, b: usize| drop_between(&lines[a].place, &lines[b].place);
            if lines[opening].code
                && lines[body].code
                && lines[opening].text() == "{"
                && drop(header, opening) <= NEXT_ROW * drop(opening, body)
                && by_signs(&lines[header].text()) != Reads::Prose
            {
                lines[header].code = true;
            }
        }
    }
}

fn is_in_the_same_row(line: &LineBox, other: &LineBox) -> bool {
    let height = line.height.max(other.height);
    drop_between(line, other).abs() < SAME_ROW * height && aside(line, other) < height
}

fn in_a_code_font(lines: &[ReadLine], spacings: &[Option<Spacing>]) -> Option<Vec<Reads>> {
    let even_step = |spacing: &Option<Spacing>| {
        let spacing = (*spacing)?;
        (spacing.unevenness? < EVEN).then_some(spacing.step)
    };
    let even = spacings.iter().filter_map(even_step).count();
    let signs: Vec<Reads> = lines.iter().map(|line| by_signs(&line.text())).collect();
    let of_code: Vec<Spacing> = spacings
        .iter()
        .zip(&signs)
        .filter(|(_, signs)| **signs == Reads::Code)
        .filter_map(|(spacing, _)| (*spacing).filter(|spacing| spacing.unevenness.is_some()))
        .collect();
    let steps: Vec<f32> = of_code
        .iter()
        .filter_map(|&spacing| even_step(&Some(spacing)))
        .collect();
    if steps.is_empty()
        || steps.len() * LINES_TO_A_LINE_OF_CODE < even
        || steps.len() * 2 < of_code.len()
    {
        return None;
    }
    let as_code = |own: f32| {
        steps
            .iter()
            .any(|step| (own / step - 1.0).abs() <= SAME_STEP)
    };
    let reads = spacings.iter().zip(signs).map(|(spacing, signs)| {
        let is_even = even_step(spacing).is_some_and(as_code);
        let told = spacing.is_some_and(|spacing| spacing.unevenness.is_some());
        let in_step = is_even || !told && spacing.is_some_and(|spacing| as_code(spacing.step));
        match signs {
            Reads::Prose if is_even => Reads::Either,
            Reads::Prose => Reads::Prose,
            _ if is_even => Reads::Code,
            Reads::Code if in_step => Reads::Code,
            Reads::Code | Reads::SignsOfCode => Reads::SignsOfCode,
            Reads::Either if told => Reads::Prose,
            Reads::Either => Reads::Either,
        }
    });
    Some(reads.collect())
}

fn drop_between(above: &LineBox, below: &LineBox) -> f32 {
    below.start().1 - above.start().1
}

fn aside(above: &LineBox, below: &LineBox) -> f32 {
    let (a, b) = (above.start().0, below.start().0);
    (b - a - above.length).max(a - b - below.length).max(0.0)
}

fn columns(lines: &[ReadLine]) -> Vec<Vec<usize>> {
    let place = |at: usize| &lines[at].place;
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by(|&a, &b| place(a).start().1.total_cmp(&place(b).start().1));
    for row in order.chunk_by_mut(|&a, &b| {
        drop_between(place(a), place(b)) < SAME_ROW * place(a).height.max(place(b).height)
    }) {
        row.sort_by(|&a, &b| place(a).start().0.total_cmp(&place(b).start().0));
    }
    let mut columns: Vec<Vec<usize>> = Vec::new();
    for at in order {
        let below = place(at);
        let nearness = |column: &Vec<usize>| {
            let above = place(*column.last()?);
            let line = above.height.max(below.height);
            let (drop, aside) = (
                drop_between(above, below) / line,
                aside(above, below) / line,
            );
            ((MIN_PITCH..=MAX_PITCH).contains(&drop) && aside <= MAX_INDENT)
                .then_some((aside, drop))
        };
        let nearest = columns
            .iter_mut()
            .filter_map(|column| nearness(column).map(|near| (near, column)))
            .min_by(|(a, _), (b, _)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        match nearest {
            Some((_, column)) => column.push(at),
            None => columns.push(vec![at]),
        }
    }
    columns
}

fn pitch(lines: &[ReadLine], columns: &[Vec<usize>], reads: &[Reads]) -> Option<f32> {
    let mut drops: Vec<f32> = columns
        .iter()
        .flat_map(|column| column.array_windows())
        .filter(|pair| pair.iter().all(|&at| reads[at] != Reads::Prose))
        .filter(|pair| pair.iter().any(|&at| reads[at] == Reads::Code))
        .map(|&[above, below]| drop_between(&lines[above].place, &lines[below].place))
        .collect();
    if drops.is_empty() {
        return None;
    }
    let at = drops.len() / 4;
    Some(*drops.select_nth_unstable_by(at, f32::total_cmp).1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ReadWord;

    const EVEN_FACE: Option<Spacing> = Some(Spacing {
        step: 10.0,
        unevenness: Some(0.0),
    });
    const UNEVEN_FACE: Option<Spacing> = Some(Spacing {
        step: 9.0,
        unevenness: Some(0.2),
    });

    fn line(text: &str, left: f32, row: f32) -> ReadLine {
        let length = text.chars().count() as f32 * 10.0;
        ReadLine {
            place: LineBox {
                center: (left + length / 2.0, 100.0 + row * 25.0),
                along: (1.0, 0.0),
                length,
                height: 20.0,
            },
            words: text
                .split(' ')
                .map(|word| ReadWord {
                    text: word.to_string(),
                    ..ReadWord::default()
                })
                .collect(),
            confidence: 1.0,
            code: false,
        }
    }

    fn marked(page: &[(&str, f32, f32, Option<Spacing>)]) -> Vec<String> {
        let place = |&(text, left, row, _): &(&str, f32, f32, _)| line(text, left, row);
        let mut lines: Vec<ReadLine> = page.iter().map(place).collect();
        let spacings: Vec<Option<Spacing>> = page.iter().map(|line| line.3).collect();
        mark(&mut lines, &spacings);
        let code = lines.iter().filter(|line| line.code);
        code.map(ReadLine::text).collect()
    }

    #[test]
    fn a_listing_in_letters_of_one_width_is_code_with_the_short_lines_in_it() {
        let page = [
            (
                "The program below counts the lines of its input",
                0.0,
                0.0,
                UNEVEN_FACE,
            ),
            (
                "and prints the sum of them, as the first one did",
                0.0,
                1.0,
                UNEVEN_FACE,
            ),
            ("#include <stdio.h>", 40.0, 2.5, EVEN_FACE),
            ("main()", 40.0, 4.5, None),
            ("{", 40.0, 5.5, None),
            ("while (getchar() != EOF)", 80.0, 6.5, EVEN_FACE),
            ("if (last == NEWLINE)", 120.0, 7.5, EVEN_FACE),
            ("++lines;", 160.0, 8.5, None),
            ("else", 120.0, 9.5, None),
            ("last = next_letter(input);", 160.0, 10.5, EVEN_FACE),
            ("}", 40.0, 11.5, None),
            ("or", 0.0, 13.0, None),
            ("printf(total);", 40.0, 14.5, EVEN_FACE),
            (
                "The function returns what it has read so far",
                0.0,
                16.0,
                UNEVEN_FACE,
            ),
        ];

        assert_eq!(
            marked(&page),
            [
                "#include <stdio.h>",
                "main()",
                "{",
                "while (getchar() != EOF)",
                "if (last == NEWLINE)",
                "++lines;",
                "else",
                "last = next_letter(input);",
                "}",
                "printf(total);",
            ]
        );
    }

    #[test]
    fn a_line_found_in_pieces_and_the_lines_above_it_stay_in_the_listing() {
        let page = [
            (
                "The first member is not touched by the others:",
                0.0,
                0.0,
                UNEVEN_FACE,
            ),
            ("union {", 40.0, 2.0, None),
            ("int type;", 80.0, 3.0, None),
            ("int", 80.0, 4.0, None),
            ("node;", 112.0, 4.0, None),
            ("float number_of_nodes;", 80.0, 5.0, EVEN_FACE),
            ("} u;", 40.0, 6.0, None),
            ("u.type = next_type(node);", 40.0, 7.0, EVEN_FACE),
        ];

        assert_eq!(marked(&page).len(), 7);
    }

    #[test]
    fn a_short_line_that_reads_as_code_is_told_by_the_width_of_its_letters() {
        let wide = |step| {
            Some(Spacing {
                step,
                unevenness: None,
            })
        };
        let page = [
            ("int total = next(list);", 40.0, 0.0, EVEN_FACE),
            (
                "adds the first number to it; the expression",
                0.0,
                2.0,
                UNEVEN_FACE,
            ),
            ("node->next", 40.0, 4.0, wide(10.0)),
            (
                "goes to the one that comes after, as said in",
                0.0,
                6.0,
                UNEVEN_FACE,
            ),
            ("main().", 0.0, 7.0, wide(8.0)),
        ];

        assert_eq!(marked(&page), ["int total = next(list);", "node->next"]);
    }

    #[test]
    fn a_row_left_out_of_a_listing_is_looked_for_where_it_should_stand() {
        let mut lines = vec![
            line("The class holds a number", 0.0, 0.0),
            line("int number;", 40.0, 4.0),
            line("void Add(int more) {", 40.0, 5.0),
            line("number += more;", 80.0, 6.0),
            line("void Clear() {", 40.0, 9.0),
        ];
        for line in &mut lines[1..] {
            line.code = true;
        }

        let rows: Vec<f32> = skipped_rows(&lines)
            .iter()
            .map(|row| (row.center.1 - 100.0) / 25.0)
            .collect();

        assert_eq!(rows, [3.0, 10.0, 7.0, 8.0]);
        assert!(
            skipped_rows(&lines)
                .iter()
                .all(|row| row.start().0 == -30.0)
        );
        lines.push(ReadLine {
            code: true,
            ..line("}", 40.0, 7.0)
        });
        assert_eq!(skipped_rows(&lines).len(), 3);
    }

    #[test]
    fn the_line_above_an_opening_brace_belongs_to_the_listing() {
        let mut lines = vec![
            line("The class holds a number", 0.0, 0.0),
            line("Example 2", 0.0, 1.0),
            line("public class Holder", 40.0, 4.0),
            line("{", 40.0, 5.0),
            line("int number;", 80.0, 6.0),
        ];
        for line in &mut lines[3..] {
            line.code = true;
        }

        mark_headers(&mut lines);

        let code: Vec<bool> = lines.iter().map(|line| line.code).collect();
        assert_eq!(code, [false, false, true, true, true]);
    }

    #[test]
    fn one_line_that_stands_evenly_by_chance_makes_no_code_font() {
        let page = [
            ("private double _radius;", 0.0, 0.0, EVEN_FACE),
            ("public double Radius", 0.0, 1.0, UNEVEN_FACE),
            ("{", 0.0, 2.0, None),
            ("get { return _radius; }", 40.0, 3.0, UNEVEN_FACE),
            ("set { _radius = value; }", 40.0, 4.0, UNEVEN_FACE),
            ("}", 0.0, 5.0, None),
        ];

        assert_eq!(marked(&page).len(), 6);
    }

    #[test]
    fn the_numbers_of_the_lines_belong_to_the_listing_also_beside_an_empty_line() {
        let page = [
            ("1.", 0.0, 0.0, None),
            ("class Reader(Source):", 60.0, 0.0, EVEN_FACE),
            ("2.", 0.0, 1.0, None),
            ("3.", 0.0, 2.0, None),
            ("self.items = list()", 150.0, 2.0, EVEN_FACE),
            ("4.", 0.0, 3.0, None),
        ];

        assert_eq!(
            marked(&page),
            [
                "1.",
                "class Reader(Source):",
                "2.",
                "3.",
                "self.items = list()"
            ]
        );
    }

    #[test]
    fn a_line_alone_is_code_only_by_its_letters_and_its_signs() {
        let page = [
            ("if (value == NULL)", 40.0, 0.0, EVEN_FACE),
            ("“available”", 0.0, 4.0, EVEN_FACE),
            ("(1) reader.py", 0.0, 8.0, None),
        ];

        assert_eq!(marked(&page), ["if (value == NULL)"]);
    }

    #[test]
    fn the_items_of_a_contract_are_no_code_in_any_letters() {
        for face in [EVEN_FACE, UNEVEN_FACE] {
            let page = [
                ("The buyer gives with the order:", 0.0, 0.0, face),
                ("a) full name;", 40.0, 1.0, face),
                ("b) address;", 40.0, 2.0, face),
                ("c) tax number (if any);", 40.0, 3.0, face),
                ("d) date of birth;", 40.0, 4.0, face),
            ];

            assert_eq!(marked(&page), [""; 0]);
        }
    }

    #[test]
    fn a_typed_letter_is_no_code_though_its_letters_have_one_width() {
        let page = [
            ("Dear Sirs,", 0.0, 0.0, EVEN_FACE),
            (
                "we thank you for the letter of the third of May;",
                0.0,
                2.0,
                EVEN_FACE,
            ),
            (
                "the goods left our house on the day before.",
                0.0,
                3.0,
                EVEN_FACE,
            ),
            ("Sincerely,", 0.0, 5.0, EVEN_FACE),
        ];

        assert_eq!(marked(&page), [""; 0]);
    }

    #[test]
    fn a_run_of_lines_that_read_as_code_is_code_in_any_letters() {
        let page = [
            (
                "Sorting puts the elements of a list in order",
                0.0,
                0.0,
                UNEVEN_FACE,
            ),
            ("Quick sort", 0.0, 2.0, None),
            ("public void Sort(int[] list) {", 0.0, 4.0, UNEVEN_FACE),
            ("if (low < high)", 40.0, 5.0, UNEVEN_FACE),
            ("{", 40.0, 6.0, None),
            ("int middle = Partition(list);", 80.0, 7.0, UNEVEN_FACE),
            ("}", 40.0, 8.0, None),
            ("}", 0.0, 9.0, None),
        ];

        assert_eq!(marked(&page).len(), 6);
        assert_eq!(marked(&page)[1], "if (low < high)");
    }

    #[test]
    fn sentences_that_name_functions_are_no_code() {
        let page = [
            (
                "When the program calls getchar() it waits for a key",
                0.0,
                0.0,
                UNEVEN_FACE,
            ),
            (
                "and with putchar() it shows the letter that was typed,",
                0.0,
                1.0,
                UNEVEN_FACE,
            ),
            (
                "which printf() does for a whole line of them; so",
                0.0,
                2.0,
                UNEVEN_FACE,
            ),
            ("call exit().", 0.0, 3.0, None),
        ];

        assert_eq!(marked(&page), [""; 0]);
    }

    #[test]
    fn the_text_beside_a_listing_does_not_part_it() {
        let mut page = Vec::new();
        for row in 0..4 {
            let row = row as f32;
            page.push(("total = total + next(list);", 0.0, row, EVEN_FACE));
            page.push((
                "the column of text at its side",
                330.0,
                row + 0.1,
                UNEVEN_FACE,
            ));
        }

        assert_eq!(marked(&page).len(), 4);
    }
}
