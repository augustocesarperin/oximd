use std::borrow::Cow;
use std::cmp::Reverse;
use std::ops::Range;

use oximd_core::{
    is_short_for_a_division, opening_division, opens_a_numbered_caption, plain_letters,
};

use crate::document::{Block, Document, Kind};
use crate::pictures;

const LETTERS_OF_A_NAME: usize = 3;
const MIN_LETTERS_OF_A_PART_OF_A_TITLE: usize = 4;
const MENTIONS: usize = 2;
const MAX_BYTES_TO_ITS_CAPTION: usize = 700;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Place {
    Section(usize),
    Text(usize),
    Page(Range<usize>),
    Shown {
        figure: Figure,
        namesakes: Vec<Figure>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Figure {
    pub(super) range: Range<usize>,
    pub(super) caption: Range<usize>,
}

#[derive(Debug, PartialEq, Eq)]
struct Label {
    name: String,
    number: String,
}

fn parts_a_number(ch: char) -> bool {
    matches!(ch, '.' | '-' | '\u{2010}' | '\u{2011}' | '\u{2013}')
}

fn name_and_number(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start_matches(|ch: char| !ch.is_alphanumeric());
    let end_of_name = text.find(|ch: char| !ch.is_alphabetic());
    let (name, rest) = text.split_at(end_of_name.unwrap_or(text.len()));
    let is_the_letter_of_an_appendix = name.len() == 1 && rest.starts_with(parts_a_number);
    let (name, rest) = if is_the_letter_of_an_appendix {
        ("", text)
    } else {
        let gap = |ch: char| matches!(ch, '.' | '*' | '_') || ch.is_whitespace();
        (name, rest.trim_start_matches(gap))
    };
    let end = rest.find(|ch: char| !ch.is_ascii_alphanumeric() && !parts_a_number(ch));
    let number = rest[..end.unwrap_or(rest.len())].trim_end_matches(parts_a_number);
    let is_a_numeral = number.len() == 1 || number.chars().all(|ch| "IVXLC".contains(ch));
    let is_a_number = number.starts_with(|ch: char| ch.is_ascii_digit() || ch.is_ascii_uppercase())
        && (number.contains(|ch: char| ch.is_ascii_digit()) || is_a_numeral && !name.is_empty());
    is_a_number.then_some((name, number))
}

impl Label {
    fn of(text: &str) -> Option<Self> {
        let (name, number) = name_and_number(text)?;
        let letter = |ch: char| {
            if parts_a_number(ch) {
                '.'
            } else {
                ch.to_ascii_lowercase()
            }
        };
        Some(Self {
            name: plain_letters(name)
                .chars()
                .take(LETTERS_OF_A_NAME)
                .collect(),
            number: number.chars().map(letter).collect(),
        })
    }

    fn is_named_like(&self, other: &Self) -> bool {
        let is_shorter = !self.name.is_empty() && other.name.starts_with(&self.name);
        is_shorter || self.name == other.name
    }

    fn means(&self, other: &Self) -> bool {
        self.number == other.number && self.is_named_like(other)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Above,
    Below,
}

impl Side {
    fn other(self) -> Self {
        match self {
            Self::Above => Self::Below,
            Self::Below => Self::Above,
        }
    }
}

struct Page<'a> {
    document: &'a Document,
    blocks: Vec<Block>,
}

impl Page<'_> {
    fn text(&self, at: usize) -> &str {
        self.document.text(self.blocks[at].range.clone())
    }

    fn beside(&self, at: usize, side: Side) -> Option<usize> {
        match side {
            Side::Above => at.checked_sub(1),
            Side::Below => Some(at + 1).filter(|&at| at < self.blocks.len()),
        }
    }

    fn is_a_caption(&self, at: usize) -> bool {
        let text = self.text(at);
        let words = text.trim_start_matches(|ch: char| !ch.is_alphanumeric());
        self.blocks[at].kind == Kind::Text && opens_a_numbered_caption(words)
    }

    fn with_the_text(&self, caption: usize, side: Side) -> usize {
        let mut bytes = 0;
        let mut last = caption;
        while let Some(next) = self
            .beside(last, side)
            .filter(|&at| self.blocks[at].kind == Kind::Text && !self.is_a_caption(at))
        {
            bytes += self.blocks[next].range.len();
            if bytes > MAX_BYTES_TO_ITS_CAPTION {
                break;
            }
            last = next;
        }
        last
    }

    fn beyond_the_text(&self, from: usize, side: Side) -> Option<usize> {
        self.beside(self.with_the_text(from, side), side)
    }

    fn shown_beyond_the_text(&self, caption: usize, side: Side) -> Option<usize> {
        self.beyond_the_text(caption, side)
            .filter(|&at| self.blocks[at].kind.is_shown_with_a_caption())
    }

    fn with_its_pictures(&self, shown: usize, side: Side) -> usize {
        let mut last = shown;
        while let Some(next) = self
            .beside(last, side)
            .filter(|&at| self.blocks[at].kind == Kind::Picture)
        {
            last = next;
        }
        last
    }

    fn has_another_caption_on(&self, side: Side, shown: usize) -> bool {
        self.beyond_the_text(self.with_its_pictures(shown, side), side)
            .is_some_and(|at| self.is_a_caption(at))
    }

    fn usual_side(&self, captions: &[usize]) -> Side {
        let with_their_own_on = |side: Side| {
            captions
                .iter()
                .filter_map(|&at| self.shown_beyond_the_text(at, side))
                .filter(|&shown| !self.has_another_caption_on(side, shown))
                .count()
        };
        if with_their_own_on(Side::Below) > with_their_own_on(Side::Above) {
            Side::Below
        } else {
            Side::Above
        }
    }

    fn shown_with(&self, caption: usize, usual: Side) -> Option<usize> {
        if self.blocks[caption].kind == Kind::Picture {
            return Some(caption);
        }
        self.shown_beyond_the_text(caption, usual).or_else(|| {
            self.beside(caption, usual.other())
                .filter(|&at| self.blocks[at].kind.is_shown_with_a_caption())
                .filter(|&at| !self.has_another_caption_on(usual.other(), at))
        })
    }

    fn figure(&self, caption: usize, usual: Side) -> Figure {
        let (first, last) = match self.shown_with(caption, usual) {
            Some(shown) if shown == caption => (caption, caption),
            Some(shown) if shown < caption => (self.with_its_pictures(shown, Side::Above), caption),
            Some(shown) => (caption, self.with_its_pictures(shown, Side::Below)),
            None => {
                let last = self.with_the_text(caption, usual);
                (last.min(caption), last.max(caption))
            }
        };
        Figure {
            range: self.blocks[first].range.start..self.blocks[last].range.end,
            caption: self.blocks[caption].range.clone(),
        }
    }
}

impl Document {
    pub(super) fn find(&self, address: &str) -> Option<Place> {
        let address = address.trim();
        if let Some((unit, number)) = address.split_once(' ') {
            let (whole, nth) = number.split_once('.').unwrap_or((number, "1"));
            let unit = unit.to_ascii_lowercase();
            match (unit.as_str(), number.parse()) {
                ("line", Ok(line)) => return self.on_line(line),
                ("page" | "p.", Ok(page)) => return self.page(page).map(Place::Page),
                ("picture", _) => {
                    if let (Ok(line), Ok(nth)) = (whole.parse(), nth.parse())
                        && let Some(picture) = self.picture_on_line(line, nth)
                    {
                        return Some(picture);
                    }
                }
                _ => {}
            }
        }
        let (Some(label), Some((name, number))) = (Label::of(address), name_and_number(address))
        else {
            return self.titled(address);
        };
        let labelled = || self.labelled(&label, name);
        let is_a_label_alone = address
            .trim_end_matches(|ch: char| !ch.is_alphanumeric())
            .ends_with(number);
        if is_a_label_alone {
            labelled().or_else(|| self.titled(address))
        } else {
            self.titled(address).or_else(labelled)
        }
    }

    fn on_line(&self, line: usize) -> Option<Place> {
        let start = self.start_of_line(line)?;
        let section = self.section_at(start);
        let is_a_title = self.sections()[section].own.start == start;
        Some(if is_a_title {
            Place::Section(section)
        } else {
            Place::Text(start)
        })
    }

    fn picture_on_line(&self, line: usize, nth: usize) -> Option<Place> {
        let start = self.start_of_line(line)?;
        let own = self.sections()[self.section_at(start)].own.clone();
        let blocks = self.blocks(own);
        let block = blocks.iter().find(|block| block.range.contains(&start))?;
        let text = self.text(start..block.range.end);
        let end_of_line = text.find('\n').unwrap_or(text.len());
        let link = pictures::links_in(text)
            .into_iter()
            .filter(|link| link.range.start < end_of_line)
            .nth(nth.checked_sub(1)?)?;
        let from = if nth == 1 { 0 } else { link.range.start };
        let range = start + from..block.range.end;
        Some(Place::Shown {
            figure: Figure {
                caption: range.clone(),
                range,
            },
            namesakes: Vec::new(),
        })
    }

    fn labelled(&self, label: &Label, name: &str) -> Option<Place> {
        let section = |is_meant: &dyn Fn(&Label, &str) -> bool| {
            self.longest_section(|title| {
                Label::of(title).is_some_and(|other| is_meant(&other, title))
            })
        };
        let by_number = || {
            section(&|other, title| {
                let is_named_alike = other.name.is_empty() || label.is_named_like(other);
                let is_a_division = label.name.is_empty() && opening_division(title).is_some();
                other.number == label.number && (is_named_alike || is_a_division)
            })
        };
        let is_a_division = label.name.is_empty() || is_short_for_a_division(name);
        let section = if is_a_division {
            by_number()
        } else {
            section(&|other, _| label.means(other))
        };
        section.or_else(|| self.captioned(label))
    }

    fn titled(&self, address: &str) -> Option<Place> {
        let path = plain_letters(address);
        let title = plain_letters(address.rsplit(" > ").next()?);
        if title.is_empty() {
            return None;
        }
        let same = || {
            (0..self.sections().len())
                .filter(|&at| plain_letters(&self.sections()[at].title) == title)
                .max_by_key(|&at| {
                    let is_under_the_same_titles = plain_letters(&self.path(at)).ends_with(&path);
                    (is_under_the_same_titles, self.sections()[at].whole().len())
                })
                .map(Place::Section)
        };
        let is_enough = title.chars().count() >= MIN_LETTERS_OF_A_PART_OF_A_TITLE;
        let holding = || self.longest_section(|other| plain_letters(other).contains(&title));
        same().or_else(|| holding().filter(|_| is_enough))
    }

    fn longest_section(&self, is_meant: impl Fn(&str) -> bool) -> Option<Place> {
        let sections = self.sections().iter().enumerate();
        sections
            .filter(|(_, section)| is_meant(&section.title))
            .max_by_key(|(_, section)| section.whole().len())
            .map(|(at, _)| Place::Section(at))
    }

    fn captioned(&self, label: &Label) -> Option<Place> {
        let mut blocks = self.blocks(self.whole());
        blocks.retain(|block| block.kind != Kind::PageMark);
        let named: Vec<(usize, Label)> = blocks
            .iter()
            .enumerate()
            .filter_map(|(at, block)| Some((at, Label::of(&self.words_of(block)?)?)))
            .filter(|(_, other)| label.is_named_like(other))
            .collect();
        let page = Page {
            document: self,
            blocks,
        };
        let is_text = |at: usize| page.blocks[at].kind == Kind::Text;
        let is_a_caption = |at: usize| !goes_on_as_a_sentence(page.text(at));
        let captions: Vec<usize> = named
            .iter()
            .map(|&(at, _)| at)
            .filter(|&at| is_text(at) && is_a_caption(at))
            .collect();
        let usual = page.usual_side(&captions);
        let mut with_this_label: Vec<usize> = named
            .iter()
            .filter(|(_, other)| label.means(other))
            .map(|&(at, _)| at)
            .collect();
        with_this_label.sort_by_cached_key(|&at| {
            Reverse((
                is_a_caption(at),
                page.shown_with(at, usual).is_some(),
                is_text(at),
                !ends_with_a_number(page.text(at)),
                Reverse(at),
            ))
        });
        let (&best, others) = with_this_label.split_first()?;
        let figure = page.figure(best, usual);
        let namesakes = others
            .iter()
            .filter(|&&at| is_text(at) && is_a_caption(at))
            .filter(|&&at| page.shown_with(at, usual).is_some())
            .map(|&at| page.figure(at, usual))
            .filter(|other| !other.range.contains(&figure.caption.start))
            .collect();
        Some(Place::Shown { figure, namesakes })
    }

    fn words_of(&self, block: &Block) -> Option<Cow<'_, str>> {
        let text = self.text(block.range.clone());
        match block.kind {
            Kind::Text if text.contains("![") => Some(pictures::without_pictures(text).into()),
            Kind::Text => Some(text.into()),
            Kind::Picture => pictures::links_in(text).first().map(|link| link.alt.into()),
            _ => None,
        }
    }

    pub(super) fn words_of_the_caption(&self, figure: &Figure) -> String {
        let words = pictures::without_pictures(self.text(figure.caption.clone()));
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub(super) fn mentions(&self, shown: &Range<usize>) -> Vec<Range<usize>> {
        let blocks = self.blocks(shown.clone());
        let caption = blocks.iter().find_map(|block| {
            let words = self.words_of(block)?;
            let (name, number) = name_and_number(&words)?;
            Some((plain_letters(name), number.to_owned()))
        });
        let Some((name, number)) = caption.filter(|(name, _)| !name.is_empty()) else {
            return Vec::new();
        };
        let distance = |range: &Range<usize>| {
            let above = shown.start.saturating_sub(range.end);
            above + range.start.saturating_sub(shown.end)
        };
        let mut nearest: Vec<Range<usize>> = self
            .blocks(self.whole())
            .into_iter()
            .filter(|block| block.kind == Kind::Text)
            .map(|block| block.range)
            .filter(|range| range.end <= shown.start || range.start >= shown.end)
            .filter(|range| names(self.text(range.clone()), &name, &number))
            .filter(|range| {
                let text = self.text(range.clone());
                let opens_with_it = name_and_number(text)
                    .is_some_and(|(other, same)| same == number && plain_letters(other) == name);
                !opens_with_it || goes_on_as_a_sentence(text)
            })
            .collect();
        nearest.sort_by_key(distance);
        nearest.truncate(MENTIONS);
        nearest.sort_by_key(|range| range.start);
        nearest
    }
}

fn names(text: &str, name: &str, number: &str) -> bool {
    text.match_indices(number).any(|(at, _)| {
        let mut after = text[at + number.len()..].chars();
        let goes_on = match after.next() {
            Some(ch) if parts_a_number(ch) => after.next().is_some_and(|ch| ch.is_ascii_digit()),
            Some(ch) => ch.is_ascii_alphanumeric(),
            None => false,
        };
        let before = text[..at].trim_end_matches(|ch: char| ch == '.' || ch.is_whitespace());
        let start_of_word = before
            .rfind(|ch: char| !ch.is_alphabetic())
            .map_or(0, |at| {
                at + before[at..].chars().next().map_or(0, char::len_utf8)
            });
        let word = plain_letters(&before[start_of_word..]);
        let first_letters: String = name.chars().take(LETTERS_OF_A_NAME).collect();
        !goes_on && before.len() < at && word.starts_with(&first_letters)
    })
}

fn goes_on_as_a_sentence(text: &str) -> bool {
    let mut words = text.split_whitespace().skip(1);
    words
        .next()
        .is_some_and(|number| number.ends_with(|ch: char| ch.is_ascii_alphanumeric() || ch == ','))
        && words
            .next()
            .is_some_and(|word| word.starts_with(char::is_lowercase))
}

fn ends_with_a_number(text: &str) -> bool {
    text.trim_end().ends_with(|ch: char| ch.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(document: &Document, address: &str) -> String {
        let range = match document.find(address) {
            Some(Place::Section(at)) => document.sections()[at].whole(),
            Some(Place::Page(range)) => range,
            Some(Place::Shown { figure, .. }) => figure.range,
            Some(Place::Text(start)) => start..document.whole().end,
            None => return String::new(),
        };
        document.text(range).trim().to_owned()
    }

    #[test]
    fn a_label_is_the_same_however_it_is_written() {
        let label = Label::of("Figure 5-2. The layout").unwrap();
        for text in [
            "figure 5.2",
            "Fig. 5-2",
            "Fig.5\u{2013}2:",
            "**Figura 5.2** – A forma",
            "FIGURE\u{a0}5-2",
        ] {
            assert_eq!(Label::of(text).as_ref(), Some(&label), "{text}");
        }
        for (text, name, number) in [
            ("3.5.4 Fences", "", "3.5.4"),
            ("A.2 Tables", "", "a.2"),
            ("Appendix B", "app", "b"),
            ("Part IV", "par", "iv"),
            ("图3-5 布局", "图", "3.5"),
        ] {
            let label = Label::of(text).unwrap();
            assert_eq!((label.name.as_str(), label.number.as_str()), (name, number));
        }
        for text in [
            "Fences",
            "Rust: 3 ways",
            "Intel x86",
            "A Guide",
            "Table of contents",
            "",
        ] {
            assert_eq!(Label::of(text), None, "{text}");
        }
    }

    #[test]
    fn a_section_is_found_by_its_number_or_its_title() {
        let document = Document::new(
            "# Contents\n\n3.5 Fences 70\n\n# 3 Order\n\nWhy.\n\n## 3.5 Fences\n\nUse them.\n\n\
             ## Summary\n\nShort.\n\n# Chapter 4: Locks\n\nWait.\n\n## Summary\n\nLock it all.\n"
                .into(),
        );
        for address in [
            "3.5",
            "3.5.",
            "Section 3.5",
            "§ 3.5",
            "3.5 Fences",
            "fences",
        ] {
            assert!(
                read(&document, address).starts_with("## 3.5 Fences"),
                "{address}"
            );
        }
        for address in ["Chapter 4", "chapter 4", "4", "Ch. 4", "Locks"] {
            assert!(
                read(&document, address).starts_with("# Chapter 4"),
                "{address}"
            );
        }
        assert!(read(&document, "Chapter 3").starts_with("# 3 Order"));
        let notes =
            Document::new("# 5 Trees\n\nThey grow.\n\n# Notes\n\n## Chapter 5\n\nA.\n".into());
        assert!(read(&notes, "Chapter 5").starts_with("# 5 Trees"));
        assert!(read(&document, "Summary").ends_with("Lock it all."));
        assert!(read(&document, "3 Order > Summary").ends_with("Short."));
        for address in ["Sec. 3.5", "Section 3.5.", "3.5 Fences"] {
            assert!(read(&document, address).starts_with("## 3.5"), "{address}");
        }
        for address in ["Figure 3.5", "Exercise 3.5", "9.9", "Barriers", "?", ""] {
            assert_eq!(document.find(address), None, "{address}");
        }
        let networks = Document::new(
            "# IPv6 sockets\n\nThey are many, and this is long.\n\n# IPv6 addresses\n\nShort.\n"
                .into(),
        );
        assert!(read(&networks, "IPv6 addresses").ends_with("Short."));
        assert!(read(&networks, "IPv6").starts_with("# IPv6 sockets"));
    }

    #[test]
    fn a_line_and_a_page_are_places_too() {
        let document = Document::new(
            "<!-- page 7 -->\n\n# Order\n\nWhy.\n\n![](a.png)\n\nFigure 1. Two threads\n\nSo.\n\n\
             <!-- page 8 -->\n\nThen.\n"
                .into(),
        );
        assert!(read(&document, "line 3").starts_with("# Order"));
        assert!(read(&document, "line 5").starts_with("Why."));
        assert!(read(&document, "line 7").starts_with("![](a.png)\n\nFigure 1. Two threads"));
        assert_eq!(read(&document, "picture 7"), "![](a.png)");
        assert_eq!(document.find("picture 5"), None);
        assert!(read(&document, "Page 8").starts_with("<!-- page 8 -->\n\nThen."));
        assert_eq!(document.find("line 90"), None);
        assert_eq!(document.find("page 3"), None);
    }

    #[test]
    fn a_figure_is_the_caption_with_the_picture_on_its_side() {
        let document = Document::new(
            "Figure 5-1. Pages 12\n\nFigure 5-2. Cells 14\n\n# 5 Trees\n\n\
             Figure 5-2 shows the cells.\n\n![](one.png)\n\nFigure 5-1. Pages\n\n![](two.png)\n\n\
             ![](three.png)\n\n<!-- page 9 -->\n\n**Figure 5-2.** Cells\n\n![](four.png)\n\n\
             Figure 5-3. Keys\n\nTable 5-1. Costs\n\n| a |\n| - |\n\nTable 5-2. Sizes\n\n| b |\n| - |\n"
                .into(),
        );
        assert_eq!(
            read(&document, "Fig. 5.2"),
            "![](two.png)\n\n![](three.png)\n\n<!-- page 9 -->\n\n**Figure 5-2.** Cells"
        );
        assert_eq!(
            read(&document, "table 5-1"),
            "Table 5-1. Costs\n\n| a |\n| - |"
        );
        assert_eq!(
            read(&document, "Table 5-2"),
            "Table 5-2. Sizes\n\n| b |\n| - |"
        );
        assert_eq!(document.find("Figure 5-4"), None);
        assert_eq!(document.find("Listing 5-1"), None);
    }

    #[test]
    fn a_caption_written_as_a_title_is_found_with_its_picture() {
        let document = Document::new(
            "# Trees\n\n![](oak.png)\n\n###### Figure 1-1. An oak\n\nCut it.\n\n\
             ![](ash.png)\n\n###### Figure 1-2. An ash\n\nBurn it.\n"
                .into(),
        );
        assert_eq!(
            read(&document, "Figure 1-1"),
            "![](oak.png)\n\n###### Figure 1-1. An oak"
        );
        assert_eq!(
            read(&document, "Figure 1-2"),
            "![](ash.png)\n\n###### Figure 1-2. An ash"
        );
    }

    #[test]
    fn the_picture_of_another_caption_is_never_taken() {
        let document = Document::new(
            "![](one.png)\n\n> 0 8 16\n\nTime\n\nFigure 1. Tahoe\n\n![](two.png)\n\nTime\n\n\
             **Figure 2** Reno\n\nFigure 3. Lost\n\n![](four.png)\n\nFigure 4. Vegas\n\n\
             ![](five.png)\n\nFigure 5. Cubic\n"
                .into(),
        );
        assert_eq!(
            read(&document, "Figure 1"),
            "![](one.png)\n\n> 0 8 16\n\nTime\n\nFigure 1. Tahoe"
        );
        assert_eq!(
            read(&document, "Figure 2"),
            "![](two.png)\n\nTime\n\n**Figure 2** Reno"
        );
        assert_eq!(read(&document, "Figure 3"), "Figure 3. Lost");

        let far = "Nothing here speaks of the drawing. ".repeat(30);
        let document = Document::new(format!(
            "![](one.png)\n\nFigure 1. Cells\n\n![](photo.png)\n\n{far}\n\nFigure 2. Keys\n\n\
             # Roles\n\nteacher (name, salary)\n\nFigure 3. Schema\n"
        ));
        assert_eq!(
            read(&document, "Figure 3"),
            "teacher (name, salary)\n\nFigure 3. Schema"
        );
        assert!(read(&document, "Figure 2").starts_with("Figure 2. Keys"));
    }

    #[test]
    fn a_named_picture_comes_with_its_caption() {
        let drawing = "![](a.png)\n\n| Crick | Zhang |\n| - | - |\n\nteacher\n\nFigure 2. Roles";
        let document = Document::new(format!("Text.\n\n{drawing}\n\nText.\n"));
        assert_eq!(read(&document, "Figure 2"), drawing);

        let document = Document::new(
            "![Figure 2. Cells](a.png)\n\nFigure 2. Cells\n\n![Figure 3](b.png)\n\n![Figure 4](c.png)\n"
                .into(),
        );
        assert_eq!(
            read(&document, "Figure 2"),
            "![Figure 2. Cells](a.png)\n\nFigure 2. Cells"
        );
        assert_eq!(read(&document, "Figure 3"), "![Figure 3](b.png)");
    }

    #[test]
    fn the_paragraphs_nearest_to_a_figure_that_name_it_are_its_mentions() {
        let document = Document::new(
            "See Figure 2 first.\n\nIn Fig. 2, a cell.\n\nFigure 2.1 is another, and Figure 21.\n\n\
             ![](a.png)\n\nFigure 2. Cells\n\nThe 2 cells.\n\nBack to Figure 2.\n"
                .into(),
        );
        let Some(Place::Shown { figure, .. }) = document.find("Figure 2") else {
            panic!("no figure");
        };
        let mentions: Vec<&str> = document
            .mentions(&figure.range)
            .into_iter()
            .map(|range| document.text(range).trim())
            .collect();
        assert_eq!(mentions, ["In Fig. 2, a cell.", "Back to Figure 2."]);
    }
}
