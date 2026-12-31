use oximd_core::{CodeFences, FenceLine, marked_page, page_mark, starts_with_list_marker};

const OPENING_LETTERS: usize = 24;
const LINES_TO_KNOW_A_PAGE_BY: usize = 4;
const MAX_LETTERS_LOST_PER_PAGE: usize = 400;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PageStart {
    page: usize,
    first_lines: Vec<Line>,
}

#[derive(Debug, PartialEq, Eq)]
struct Line {
    letters_before: usize,
    opening: String,
}

struct MarkPlace {
    offset: usize,
    line: Line,
    after_a_blank: bool,
}

pub(crate) fn take_page_marks_out(markdown: &str) -> (String, Vec<PageStart>) {
    let mut bare = String::with_capacity(markdown.len());
    let mut starts: Vec<PageStart> = Vec::new();
    let mut fences = CodeFences::default();
    let mut letters_before = 0;
    for line in markdown.split_inclusive('\n') {
        if let Some(page) = marked_page(line) {
            starts.push(PageStart {
                page,
                first_lines: Vec::new(),
            });
            continue;
        }
        bare.push_str(line);
        let opening = opening_letters(line);
        if fences.classify(line).is_delimiter() || opening.is_empty() {
            continue;
        }
        if let Some(start) = starts.last_mut()
            && start.first_lines.len() < LINES_TO_KNOW_A_PAGE_BY
        {
            start.first_lines.push(Line {
                letters_before,
                opening,
            });
        }
        letters_before += letters_in(line);
    }
    (bare, starts)
}

pub(crate) fn put_page_marks_in(markdown: &str, starts: &[PageStart]) -> String {
    let places = places_for_a_mark(markdown);
    let mut marks: Vec<(usize, usize)> = Vec::new();
    let mut letters_moved = 0;
    let mut next = 0;
    for start in starts {
        let known = start.first_lines.iter().find_map(|line| {
            let at = next + nearest(&places[next..], line, letters_moved)?;
            let moved = places[at].line.letters_before.cast_signed();
            Some((at, moved - line.letters_before.cast_signed()))
        });
        let at = if let Some((at, moved)) = known {
            letters_moved = moved;
            next = at + 1;
            at
        } else {
            let Some(first) = start.first_lines.first() else {
                continue;
            };
            let expected = first.letters_before.saturating_add_signed(letters_moved);
            next += places[next..].partition_point(|it| it.line.letters_before < expected);
            next
        };
        marks.pop_if(|(above, _)| *above == at);
        marks.push((at, start.page));
    }
    let mut marked = String::with_capacity(markdown.len() + marks.len() * 24);
    let mut copied = 0;
    for (at, page) in marks {
        let Some(place) = places.get(at) else {
            break;
        };
        marked.push_str(&markdown[copied..place.offset]);
        marked.push_str(&page_mark(page));
        marked.push_str(if place.after_a_blank { "\n\n" } else { "\n" });
        copied = place.offset;
    }
    marked.push_str(&markdown[copied..]);
    marked
}

fn nearest(places: &[MarkPlace], line: &Line, letters_moved: isize) -> Option<usize> {
    let expected = line.letters_before.saturating_add_signed(letters_moved);
    let from =
        places.partition_point(|it| it.line.letters_before + MAX_LETTERS_LOST_PER_PAGE < expected);
    places[from..]
        .iter()
        .enumerate()
        .take_while(|(_, it)| it.line.letters_before <= expected + MAX_LETTERS_LOST_PER_PAGE)
        .filter(|(_, it)| opens_alike(&it.line.opening, &line.opening))
        .min_by_key(|(_, it)| it.line.letters_before.abs_diff(expected))
        .map(|(at, _)| from + at)
}

fn places_for_a_mark(markdown: &str) -> Vec<MarkPlace> {
    let mut places: Vec<MarkPlace> = Vec::new();
    let mut fences = CodeFences::default();
    let (mut offset, mut letters_before) = (0, 0);
    let mut after_a_blank = true;
    for line in markdown.split_inclusive('\n') {
        let fence = fences.classify(line);
        let is_blank = line.trim().is_empty();
        let (mut opening, mut letters) = (String::new(), 0);
        if !fence.is_delimiter() {
            opening = opening_letters(line);
            letters = letters_in(line);
        }
        let takes_a_mark = match fence {
            FenceLine::Opening => true,
            FenceLine::Text => !is_blank && (after_a_blank || starts_with_list_marker(line)),
            FenceLine::Code | FenceLine::Closing => false,
        };
        if takes_a_mark {
            places.push(MarkPlace {
                offset,
                line: Line {
                    letters_before,
                    opening,
                },
                after_a_blank,
            });
        } else if fence == FenceLine::Code
            && let Some(listing) = places.last_mut()
            && listing.line.opening.is_empty()
        {
            listing.line.opening = opening;
        }
        letters_before += letters;
        after_a_blank = is_blank && !fence.is_code();
        offset += line.len();
    }
    places
}

fn opens_alike(line: &str, opening: &str) -> bool {
    !line.is_empty() && (line.starts_with(opening) || opening.starts_with(line))
}

fn letters_in(line: &str) -> usize {
    line.chars().filter(|ch| ch.is_alphanumeric()).count()
}

fn opening_letters(line: &str) -> String {
    line.chars()
        .filter(|ch| ch.is_alphanumeric())
        .take(OPENING_LETTERS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(marked: &str, clean: impl Fn(&str) -> String) -> String {
        let (bare, starts) = take_page_marks_out(marked);
        put_page_marks_in(&clean(&bare), &starts)
    }

    #[test]
    fn each_page_is_marked_above_the_first_line_that_starts_on_it() {
        let marked = "<!-- page 1 -->\n# Tools\n\nUnpack them.\n\n<!-- page 2 -->\n```\nlet a = 1;\n\
                      ```\n\n<!-- page 4 -->\n| a | b |\n| --- | --- |\n";
        assert_eq!(
            cleaned(marked, str::to_owned),
            "<!-- page 1 -->\n\n# Tools\n\nUnpack them.\n\n<!-- page 2 -->\n\n```\nlet a = 1;\n\
             ```\n\n<!-- page 4 -->\n\n| a | b |\n| --- | --- |\n"
        );
        assert_eq!(cleaned("Unpack them.\n", str::to_owned), "Unpack them.\n");
    }

    #[test]
    fn a_page_whose_first_words_went_to_the_page_before_is_marked_above_the_next_text() {
        let marked = "<!-- page 1 -->\nThe tools stand\n\n<!-- page 2 -->\nin the shed.\n\n\
                      Take one.\n\n<!-- page 3 -->\nPut it back.\n";
        assert_eq!(
            cleaned(marked, |text| text.replace("stand\n\nin", "stand in")),
            "<!-- page 1 -->\n\nThe tools stand in the shed.\n\n<!-- page 2 -->\n\nTake one.\n\n\
             <!-- page 3 -->\n\nPut it back.\n"
        );
    }

    #[test]
    fn a_page_without_a_line_of_its_own_gets_no_mark() {
        let marked = "Saw and\n\n<!-- page 2 -->\nhammer and\n\n<!-- page 3 -->\nnails.\n\nEnd.\n";
        assert_eq!(
            cleaned(marked, |text| text.replace("and\n\n", "and ")),
            "Saw and hammer and nails.\n\n<!-- page 3 -->\n\nEnd.\n"
        );
    }

    #[test]
    fn marks_find_their_lines_after_words_were_taken_out_and_code_was_labelled() {
        let page = |number: usize| {
            format!(
                "<!-- page {number} -->\nClick to enlarge\n\nText {number} of the book.\n\n\
                 ```\nlet n = {number};\n```\n\n"
            )
        };
        let marked: String = (1..60).map(page).collect();
        let cleaned = cleaned(&marked, |text| {
            text.replace("Click to enlarge\n\n", "")
                .replace("```\nlet", "```rust\nlet")
        });
        for number in 1..60 {
            let start = format!("<!-- page {number} -->\n\nText {number} of the book.");
            assert!(cleaned.contains(&start), "{number}: {cleaned}");
        }
    }

    #[test]
    fn a_page_that_starts_with_an_item_is_marked_between_the_items() {
        let marked = "- a saw\n- a drill\n<!-- page 2 -->\n- a hammer\n";
        assert_eq!(cleaned(marked, str::to_owned), marked);
    }
}
