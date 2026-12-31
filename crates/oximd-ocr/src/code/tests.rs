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
