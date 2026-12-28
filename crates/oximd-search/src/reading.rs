use std::ops::Range;
use std::path::Path;

use oximd_core::marked_page;

use crate::document::{Document, Kind, tokens_in};
use crate::pictures::{self, Picture};
use crate::places::{Figure, Place};

pub(super) const MAX_BODY_BYTES: usize = 24_000;
const MIN_BODY_BYTES_OF_A_CUT: usize = MAX_BODY_BYTES / 2;
const MAX_CONTENTS_BYTES: usize = 8_000;
const MAX_OPENING_BYTES: usize = 400;
const MIN_BYTES_WORTH_LISTING: usize = 100;
const MAX_NAMESAKES: usize = 10;
const MAX_MENTION_BYTES: usize = 1_500;
const MAX_CAPTION_BYTES: usize = 120;
const MAX_PICTURES: usize = 8;
const MAX_PICTURE_BYTES: usize = 700_000;
const LONGEST_SIDE_OF_ONE: u32 = 1568;
const LONGEST_SIDE_OF_MANY: u32 = 1000;

pub struct Answer {
    pub text: String,
    pub pictures: Vec<Picture>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pictures {
    Sent,
    Named,
}

pub(super) fn read(
    document: &Document,
    folder: &Path,
    name: &str,
    address: &str,
    pictures: Pictures,
) -> Answer {
    let fits = document.whole().len() <= MAX_BODY_BYTES;
    if address.trim().is_empty() && !fits {
        return Answer {
            text: format!("{name}\n\n{}", contents_of(document)),
            pictures: Vec::new(),
        };
    }
    let place = if address.trim().is_empty() {
        Some(Place::Page(document.whole()))
    } else {
        document.find(address)
    };
    let Some(place) = place else {
        let pages = document
            .last_page()
            .map_or_else(String::new, |last| format!(", a page up to {last}"));
        let kinds = format!("a title, its number, a label such as Figure 5-2{pages} or a line");
        return Answer {
            text: format!(
                "Nothing in {name} is called \"{address}\". Name {kinds}.\n\n{}",
                contents_of(document)
            ),
            pictures: Vec::new(),
        };
    };
    let part = part_at(document, &place);
    let (body, pictures) = match pictures {
        Pictures::Sent => with_pictures(document, folder, part.shown.clone()),
        Pictures::Named => {
            let text = document.text(part.shown.clone());
            (with_files_named(text, folder), Vec::new())
        }
    };
    let heading = heading(document, name, document.start_of_words(part.about));
    let after = part.after.trim_end();
    let mut text = format!("{heading}\n\n{}", body.trim_end());
    if !after.is_empty() {
        text.push_str("\n\n");
        text.push_str(after);
    }
    Answer { text, pictures }
}

struct PartShown {
    about: usize,
    shown: Range<usize>,
    after: String,
}

fn part_at(document: &Document, place: &Place) -> PartShown {
    match place {
        Place::Section(at) => section(document, *at),
        Place::Text(start) => {
            let own = document.sections()[document.section_at(*start)].own.clone();
            up_to_the_limit(document, *start..own.end)
        }
        Place::Page(range) => PartShown {
            about: range.start,
            ..up_to_the_limit(document, from_the_paragraph_before(document, range))
        },
        Place::Shown { figure, namesakes } => shown_with_its_mentions(document, figure, namesakes),
    }
}

fn shown_with_its_mentions(
    document: &Document,
    figure: &Figure,
    namesakes: &[Figure],
) -> PartShown {
    let (shown, goes_on) = cut_to_the_limit(document, &figure.range);
    let mentions = document.mentions(&figure.range).into_iter().map(|mention| {
        let line = document.line_at(mention.start);
        let text = shortened(document.text(mention).trim(), MAX_MENTION_BYTES);
        format!("Line {line}: {text}")
    });
    let others: Vec<String> = namesakes
        .iter()
        .map(|other| {
            let start = other.range.start;
            let caption = document.words_of_the_caption(other);
            format!(
                "line {}: {}: {}",
                document.line_at(start),
                document.path(document.section_at(start)),
                shortened(&caption, MAX_CAPTION_BYTES)
            )
        })
        .collect();
    let after: Vec<String> = goes_on
        .into_iter()
        .chain(mentions)
        .chain(other_places("Other places with this label:", &others))
        .collect();
    PartShown {
        about: shown.start,
        shown,
        after: after.join("\n\n"),
    }
}

fn other_places(heading: &str, places: &[String]) -> Option<String> {
    let listed = places.iter().take(MAX_NAMESAKES);
    let mut lines: Vec<&str> = listed.map(String::as_str).collect();
    let left_out = places.len() - lines.len();
    let more = format!("… and {left_out} more");
    if left_out > 0 {
        lines.push(&more);
    }
    (!lines.is_empty()).then(|| format!("{heading}\n{}", lines.join("\n")))
}

fn shortened(text: &str, bytes: usize) -> String {
    let kept = &text[..text.floor_char_boundary(bytes)];
    let sign = if kept.len() < text.len() { " …" } else { "" };
    format!("{}{sign}", kept.trim_end())
}

fn section(document: &Document, at: usize) -> PartShown {
    let section = &document.sections()[at];
    let whole = section.whole();
    let mut part = if whole.len() <= MAX_BODY_BYTES {
        up_to_the_limit(document, whole)
    } else {
        let mut own = up_to_the_limit(document, section.own.clone());
        let under = titles(document, at + 1, section.end);
        if !under.is_empty() {
            own.after = format!("{}\n\nUnder this title:\n{under}", own.after);
        }
        own
    };
    let namesakes: Vec<String> = document
        .sections()
        .iter()
        .enumerate()
        .filter(|(other, it)| *other != at && !it.title.is_empty() && it.title == section.title)
        .map(|(other, it)| format!("line {}: {}", it.line, document.path(other)))
        .collect();
    if let Some(others) = other_places("Other places with this title:", &namesakes) {
        part.after = format!("{}\n\n{others}", part.after);
    }
    part.after = part.after.trim_start().to_owned();
    part
}

fn up_to_the_limit(document: &Document, range: Range<usize>) -> PartShown {
    let (shown, goes_on) = cut_to_the_limit(document, &range);
    let next = || {
        (range.end < document.whole().end).then(|| {
            let title = &document.sections()[document.section_at(range.end)].title;
            format!("Next: line {}: {title}", document.line_at(range.end))
        })
    };
    PartShown {
        about: range.start,
        shown,
        after: goes_on.or_else(next).unwrap_or_default(),
    }
}

fn cut_to_the_limit(document: &Document, range: &Range<usize>) -> (Range<usize>, Option<String>) {
    if range.len() <= MAX_BODY_BYTES {
        let end = end_without_page_marks(document, range.clone());
        return (range.start..end, None);
    }
    let limit = range.start + MAX_BODY_BYTES;
    let blocks = document.blocks(range.clone()).into_iter();
    let end_of_blocks = blocks
        .map(|block| block.range.end)
        .take_while(|&end| end <= limit)
        .last()
        .filter(|end| end - range.start >= MIN_BODY_BYTES_OF_A_CUT);
    if let Some(end) = end_of_blocks.or_else(|| end_of_lines(document, range, limit)) {
        let line = document.line_at(start_of_text(document, end));
        let shown = range.start..end_without_page_marks(document, range.start..end);
        return (shown, Some(format!("Goes on at line {line}.")));
    }
    let text = document.text(range.clone());
    let end_of_line = text.find('\n').map_or(text.len(), |at| at + 1);
    let end = text.floor_char_boundary(MAX_BODY_BYTES);
    let line = document.line_at(range.start);
    let mut note = format!("{} bytes of line {line} are left out.", end_of_line - end);
    if end_of_line < text.len() {
        note.push_str(&format!(" Goes on at line {}.", line + 1));
    }
    (range.start..range.start + end, Some(note))
}

fn end_of_lines(document: &Document, range: &Range<usize>, limit: usize) -> Option<usize> {
    let mut end = range.start;
    for line in document.text(range.clone()).split_inclusive('\n') {
        if end + line.len() > limit {
            break;
        }
        end += line.len();
    }
    (end > range.start).then_some(end)
}

fn start_of_text(document: &Document, from: usize) -> usize {
    let rest = document.text(from..document.whole().end);
    from + (rest.len() - rest.trim_start().len())
}

fn end_without_page_marks(document: &Document, range: Range<usize>) -> usize {
    let mut text = document.text(range.clone()).trim_end();
    while let Some(last) = text.lines().next_back()
        && marked_page(last).is_some()
    {
        text = text[..text.len() - last.len()].trim_end();
    }
    range.start + text.len()
}

fn from_the_paragraph_before(document: &Document, page: &Range<usize>) -> Range<usize> {
    let section = &document.sections()[document.section_at(page.start)];
    let before = document.blocks(section.own.start..page.start);
    let start = before
        .last()
        .filter(|block| block.kind == Kind::Text)
        .map_or(page.start, |block| block.range.start);
    start..page.end
}

fn heading(document: &Document, name: &str, start: usize) -> String {
    let titles = document.path(document.section_at(start));
    let page = document
        .page_at(start)
        .map_or_else(String::new, |page| format!(", page {page}"));
    let line = document.line_at(start);
    let above = if titles.is_empty() { "" } else { "\n" };
    format!("{name}, line {line}{page}{above}{titles}")
}

pub(super) fn contents_of(document: &Document) -> String {
    let opening = pictures::without_pictures(document.text(document.sections()[0].own.clone()));
    let opening = opening.trim();
    let end = opening.floor_char_boundary(MAX_OPENING_BYTES);
    let titles = titles(document, 0, document.whole().end);
    let opening = &opening[..end];
    let parts = [
        opening,
        "Contents, each title with the size of all that stands under it:",
        &titles,
        "Read one by its title, number or line.",
    ];
    if titles.is_empty() {
        format!("{opening}\n\nThe text has no titles. Read it from `line 1` on, or search it.")
    } else {
        parts.join("\n\n").trim_start().to_owned()
    }
}

fn titles(document: &Document, first: usize, end: usize) -> String {
    let sections: Vec<_> = document.sections()[first..]
        .iter()
        .take_while(|section| section.own.start < end)
        .filter(|section| !section.title.is_empty())
        .filter(|section| section.whole().len() >= MIN_BYTES_WORTH_LISTING)
        .collect();
    let Some(top) = sections.iter().map(|section| section.level).min() else {
        return String::new();
    };
    let listed = |deepest: usize| -> Vec<String> {
        sections
            .iter()
            .filter(|section| section.level <= deepest)
            .map(|section| {
                let indent = "  ".repeat(section.level - top);
                let page = section
                    .page
                    .map_or_else(String::new, |page| format!(", page {page}"));
                let tokens = tokens_in(&section.whole());
                format!(
                    "{indent}line {}{page}: {} ({tokens} tokens)",
                    section.line, section.title
                )
            })
            .collect()
    };
    let bytes = |lines: &[String]| lines.iter().map(|line| line.len() + 1).sum::<usize>();
    let deepest = (top..=6)
        .rev()
        .find(|&deepest| bytes(&listed(deepest)) <= MAX_CONTENTS_BYTES)
        .unwrap_or(top);
    let mut lines = listed(deepest);
    let mut kept = 0;
    let mut size = 0;
    while kept < lines.len() && size + lines[kept].len() < MAX_CONTENTS_BYTES {
        size += lines[kept].len() + 1;
        kept += 1;
    }
    let left_out = lines.len() - kept;
    lines.truncate(kept);
    if left_out > 0 {
        lines.push(format!("… and {left_out} more"));
    }
    lines.join("\n")
}

fn with_files_named(text: &str, folder: &Path) -> String {
    let mut body = String::with_capacity(text.len());
    let mut from = 0;
    for link in pictures::links_in(text) {
        if let Some(file) = pictures::file_below(folder, link.target) {
            body.push_str(&text[from..link.range.start]);
            body.push_str(&format!("![{}]({})", link.alt, file.display()));
            from = link.range.end;
        }
    }
    body.push_str(&text[from..]);
    body
}

fn with_pictures(
    document: &Document,
    folder: &Path,
    shown: Range<usize>,
) -> (String, Vec<Picture>) {
    let text = document.text(shown.clone());
    let links = pictures::links_in(text);
    let standing_alone: Vec<Range<usize>> = document
        .blocks(shown.clone())
        .into_iter()
        .filter(|block| block.kind == Kind::Picture)
        .map(|block| block.range.start - shown.start..block.range.end - shown.start)
        .collect();
    let stands_alone = |at: usize| {
        standing_alone
            .iter()
            .any(|block| block.contains(&links[at].range.start))
    };
    let (mut order, among_words): (Vec<usize>, Vec<usize>) =
        (0..links.len()).partition(|&at| stands_alone(at));
    order.extend(among_words);
    let longest_side = if links.len() == 1 {
        LONGEST_SIDE_OF_ONE
    } else {
        LONGEST_SIDE_OF_MANY
    };
    let mut loaded: Vec<Option<Picture>> = links.iter().map(|_| None).collect();
    let mut left_out = vec![false; links.len()];
    let (mut count, mut bytes) = (0, 0);
    for at in order {
        if count == MAX_PICTURES || bytes >= MAX_PICTURE_BYTES {
            left_out[at] = true;
            continue;
        }
        loaded[at] = pictures::load(folder, links[at].target, longest_side);
        if let Some(picture) = &loaded[at] {
            bytes += picture.base64.len();
            count += 1;
        }
    }
    let mut body = String::with_capacity(text.len());
    let mut sent = Vec::new();
    let mut from = 0;
    for ((link, picture), is_left_out) in links.iter().zip(loaded).zip(left_out) {
        let alt = if link.alt.is_empty() {
            String::new()
        } else {
            format!(": {}", link.alt)
        };
        let note = if let Some(picture) = picture {
            sent.push(picture);
            format!("[picture {}{alt}]", sent.len())
        } else if is_left_out {
            let address = address_of_the_picture(document, shown.start + link.range.start);
            format!("[picture not sent, read \"{address}\" to see it{alt}]")
        } else {
            continue;
        };
        body.push_str(&text[from..link.range.start]);
        body.push_str(&note);
        from = link.range.end;
    }
    body.push_str(&text[from..]);
    (body, sent)
}

fn address_of_the_picture(document: &Document, start: usize) -> String {
    let above = document.text(0..start);
    let start_of_line = above.rfind('\n').map_or(0, |at| at + 1);
    let line = document.line_at(start);
    match pictures::links_in(&above[start_of_line..]).len() {
        0 => format!("picture {line}"),
        before => format!("picture {line}.{}", before + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_in(text: &str, address: &str) -> String {
        let document = Document::new(text.to_owned());
        let folder = Path::new("nowhere");
        read(&document, folder, "book.md", address, Pictures::Sent).text
    }

    fn filler(paragraphs: usize) -> String {
        "Nothing of note stands in this line of the text.\n\n".repeat(paragraphs)
    }

    #[test]
    fn a_section_comes_with_its_place_and_what_follows() {
        let text = "<!-- page 3 -->\n\n# Order\n\nWhy.\n\n## Fences\n\nUse them.\n\n\
                    <!-- page 4 -->\n\n## Locks\n\nWait.\n";
        assert_eq!(
            read_in(text, "Fences"),
            "book.md, line 7, page 3\nOrder > Fences\n\n## Fences\n\nUse them.\n\n\
             Next: line 13: Locks"
        );
        assert_eq!(
            read_in(text, "locks"),
            "book.md, line 13, page 4\nOrder > Locks\n\n## Locks\n\nWait."
        );
        assert!(read_in(text, "").contains("Use them.") && read_in(text, "").contains("Wait."));
    }

    #[test]
    fn a_page_opens_with_the_paragraph_that_runs_onto_it() {
        let text = "<!-- page 3 -->\n\n# Order\n\nWhy it runs over.\n\n<!-- page 4 -->\n\n\
                    Then this.\n\n<!-- page 5 -->\n\nEnd.\n";
        let page = read_in(text, "page 4");
        assert!(page.starts_with("book.md, line 9, page 4\nOrder\n\nWhy it runs over."));
        assert!(
            page.contains("Then this.") && !page.contains("End."),
            "{page}"
        );
        assert!(read_in(text, "page 6").contains("a page up to 5 or a line."));
        let text = "# One\n\nWhy.\n\n<!-- page 2 -->\n\n# Two\n\nSo.\n";
        assert!(read_in(text, "page 2").starts_with("book.md, line 7, page 2\nTwo\n"));
    }

    #[test]
    fn a_chapter_too_long_for_one_answer_gives_its_opening_and_its_titles() {
        let text = format!(
            "# Order\n\nWhy.\n\n## Fences\n\n{}## Locks\n\n{}# End\n",
            filler(300),
            filler(300)
        );
        let chapter = read_in(&text, "Order");
        assert!(chapter.contains("Why."), "{chapter}");
        assert!(
            chapter.contains("line 5: Fences (") && chapter.contains("Locks ("),
            "{chapter}"
        );
        assert!(!chapter.contains("Nothing of note"), "{chapter}");
        let contents = read_in(&text, "");
        assert!(contents.contains("line 1: Order (") && contents.contains("  line 5: Fences ("));
    }

    #[test]
    fn a_long_section_goes_on_where_it_was_cut() {
        let text = format!("# Long\n\n{}The end.\n", filler(1200));
        let mut address = "Long".to_owned();
        let mut whole = String::new();
        for _ in 0..9 {
            let part = read_in(&text, &address);
            assert!(part.len() < MAX_BODY_BYTES + 200);
            let (_, body) = part.split_once("\n\n").unwrap();
            let Some((body, next)) = body.rsplit_once("\n\nGoes on at ") else {
                whole.push_str(body);
                break;
            };
            whole.push_str(body);
            whole.push_str("\n\n");
            address = next.trim_end_matches('.').to_owned();
        }
        assert_eq!(whole, text.trim_end());
    }

    #[test]
    fn a_listing_longer_than_an_answer_goes_on_too() {
        let lines: String = (0..3000)
            .map(|n| format!("let line_{n} = {n};\n"))
            .collect();
        let text = format!("# Code\n\n```rust\n{lines}```\n");
        let first = read_in(&text, "Code");
        let (_, next) = first.rsplit_once("Goes on at ").unwrap();
        let second = read_in(&text, next.trim_end_matches('.'));
        let last_seen = first.lines().filter(|line| line.starts_with("let")).count();
        assert!(
            second.contains(&format!("\nlet line_{last_seen} = ")),
            "{second}"
        );
    }

    #[test]
    fn a_table_or_a_line_longer_than_an_answer_is_cut_and_says_how_to_go_on() {
        let rows: String = (0..2000).map(|n| format!("| {n} | {n} |\n")).collect();
        let text = format!("Table 1. Sizes\n\n| a | b |\n| - | - |\n{rows}\nTable 1 is long.\n");
        let table = read_in(&text, "Table 1");
        assert!(table.len() < MAX_BODY_BYTES + 300);
        let (_, next) = table.split_once("\n\nGoes on at line ").unwrap();
        let (line, mention) = next.split_once(".\n\n").unwrap();
        assert_eq!(mention, "Line 2006: Table 1 is long.");
        assert!(read_in(&text, &format!("line {line}")).contains("| 1999 | 1999 |"));

        let long = "\u{e9}".repeat(20_000);
        let text = format!("# One\n\n{long}\nTwo.\n");
        let line = read_in(&text, "line 3");
        assert!(line.len() < MAX_BODY_BYTES + 300);
        assert!(line.ends_with("16001 bytes of line 3 are left out. Goes on at line 4."));
        assert!(read_in(&text, "line 4").ends_with("Two."));
    }

    #[test]
    fn a_name_that_is_not_there_is_answered_with_the_titles() {
        let text = format!("# Order\n\n{}", filler(600));
        let answer = read_in(&text, "Figure 9-9");
        assert!(answer.starts_with("Nothing in book.md is called \"Figure 9-9\"."));
        assert!(answer.contains("line 1: Order ("));
    }

    #[test]
    fn a_figure_comes_as_an_image_with_the_paragraphs_that_name_it() {
        let folder = std::env::temp_dir().join(format!("oximd_reading_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for number in 1..=9 {
            image::RgbImage::new(2, 2)
                .save(folder.join(format!("{number}.png")))
                .unwrap();
        }
        let text = "# Trees\n\nFigure 1 shows a cell ![](2.png) here.\n\n![A cell](1.png)\n\n\
                    Figure 1. A cell\n\n![](missing.png)\n"
            .to_owned()
            + &(3..=9)
                .map(|n| format!("\n![]({n}.png)\n"))
                .collect::<String>();
        let read = |document, address| read(document, &folder, "book.md", address, Pictures::Sent);
        let document = Document::new(text);
        let figure = read(&document, "Figure 1");
        assert_eq!(
            figure.text,
            "book.md, line 5\nTrees\n\n[picture 1: A cell]\n\nFigure 1. A cell\n\n\
             Line 3: Figure 1 shows a cell ![](2.png) here."
        );
        assert_eq!(figure.pictures.len(), 1);
        let section = read(&document, "Trees");
        assert_eq!(section.pictures.len(), MAX_PICTURES);
        assert!(
            section
                .text
                .contains("a cell [picture not sent, read \"picture 3\" to see it] here")
        );
        assert!(section.text.contains("![](missing.png)"));
        assert!(section.text.contains("[picture 8]"));

        let row: String = (1..=9).map(|n| format!("![]({n}.png)")).collect();
        let document = Document::new(format!("Slides\n{row}\n![](1.png)\n"));
        let slides = read(&document, "picture 2");
        assert!(slides.text.contains("read \"picture 2.9\" to see it"));
        assert!(slides.text.contains("read \"picture 3\" to see it"));
        let last = read(&document, "picture 2.9");
        assert_eq!(last.text, "book.md, line 2\n\n[picture 1]\n[picture 2]");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_figure_can_be_named_by_its_file() {
        let folder = std::env::temp_dir().join(format!("oximd_named_{}", std::process::id()));
        std::fs::create_dir_all(folder.join("my assets")).unwrap();
        std::fs::write(folder.join("my assets/a.png"), "drawing").unwrap();
        let text = "# Cells\n\n![A cell](my%20assets/a.png) and ![](gone.png)\n";
        let document = Document::new(text.to_owned());
        let answer = read(&document, &folder, "book.md", "", Pictures::Named);
        let file = folder.join("my assets/a.png");
        let named = format!("![A cell]({}) and ![](gone.png)", file.display());
        assert!(answer.text.ends_with(&named), "{}", answer.text);
        assert!(answer.pictures.is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn figures_with_the_same_label_are_named_with_their_places() {
        let text = "# One\n\n![](a.png)\n\nFigure 1. Cells\n\nFigure 1 shows cells.\n\n\
                    # Two\n\n![](b.png)\n\nFigure 1. Trees\n\nFigure 1 shows trees.\n";
        assert_eq!(
            read_in(text, "Figure 1"),
            "book.md, line 3\nOne\n\n![](a.png)\n\nFigure 1. Cells\n\n\
             Line 7: Figure 1 shows cells.\n\nLine 15: Figure 1 shows trees.\n\n\
             Other places with this label:\nline 11: Two: Figure 1. Trees"
        );
    }
}
