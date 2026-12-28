use std::collections::HashSet;
use std::ops::Range;

use oximd_core::{
    CodeFences, Division, is_contents_title, is_index_title, marked_page, opening_division,
    opens_a_numbered_caption,
};

use crate::pictures;

const TITLE_LEVELS: usize = 6;
const BEFORE_ANY_TITLE: usize = TITLE_LEVELS + 1;
const BYTES_PER_TOKEN: usize = 4;
const MIN_CHAPTERS: usize = 5;
const MAX_CHAPTERS: usize = 100;

pub(super) struct Document {
    text: String,
    sections: Vec<Section>,
}

pub(super) struct Section {
    pub(super) level: usize,
    pub(super) title: String,
    pub(super) line: usize,
    pub(super) page: Option<usize>,
    pub(super) own: Range<usize>,
    pub(super) end: usize,
}

impl Section {
    pub(super) fn whole(&self) -> Range<usize> {
        self.own.start..self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Text,
    Title,
    Picture,
    Table,
    Code,
    PageMark,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Block {
    pub(super) range: Range<usize>,
    pub(super) kind: Kind,
}

impl Kind {
    fn of(block: &str) -> Self {
        let block = block.trim_start();
        let line = block.lines().next().unwrap_or_default();
        if marked_page(line).is_some() {
            Self::PageMark
        } else if block.starts_with("```") {
            Self::Code
        } else if block.starts_with('|') {
            Self::Table
        } else if block.starts_with("![") && pictures::without_pictures(block).trim().is_empty() {
            Self::Picture
        } else {
            Self::Text
        }
    }

    pub(super) fn is_shown_with_a_caption(self) -> bool {
        matches!(self, Self::Picture | Self::Table | Self::Code)
    }
}

impl Document {
    pub(super) fn new(text: String) -> Self {
        let mut titles = vec![(BEFORE_ANY_TITLE, String::new(), 1, None, 0)];
        let mut fences = CodeFences::default();
        let mut page = None;
        let mut start = 0;
        let mut above = Kind::Text;
        for (line_number, line) in (1..).zip(text.split_inclusive('\n')) {
            let is_code = fences.classify(line).is_code();
            let title = title_in(line).filter(|_| !is_code);
            let mut kind = match title {
                Some(_) => Kind::Title,
                None if is_code => Kind::Code,
                None => Kind::of(line),
            };
            if let Some((level, title)) = title {
                if above.is_shown_with_a_caption() && opens_a_numbered_caption(&title) {
                    kind = Kind::Text;
                } else {
                    titles.push((level, title, line_number, page, start));
                }
            } else if kind.is_shown_with_a_caption() && above == Kind::Title {
                titles.pop_if(|(_, title, ..)| opens_a_numbered_caption(title));
            }
            start += line.len();
            if kind == Kind::PageMark {
                page = marked_page(line);
            } else if !line.trim().is_empty() {
                above = kind;
            }
        }
        let mut next_title = [text.len(); BEFORE_ANY_TITLE + 1];
        let mut sections = Vec::with_capacity(titles.len());
        for (level, title, line, page, start) in titles.into_iter().rev() {
            sections.push(Section {
                level,
                title,
                line,
                page,
                own: start..next_title[BEFORE_ANY_TITLE],
                end: next_title[level],
            });
            next_title[level..].fill(start);
        }
        sections.reverse();
        Self { text, sections }
    }

    pub(super) fn text(&self, range: Range<usize>) -> &str {
        &self.text[range]
    }

    pub(super) fn whole(&self) -> Range<usize> {
        0..self.text.len()
    }

    pub(super) fn can_be_cut_at(&self, range: &Range<usize>) -> bool {
        self.text.get(range.clone()).is_some()
    }

    pub(super) fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub(super) fn chapters(&self) -> Vec<&str> {
        let least = self.text.len() / MAX_CHAPTERS;
        let titles_of = |is_wanted: &dyn Fn(&Section) -> bool| -> Vec<&str> {
            let wanted = self.sections.iter().filter(|section| is_wanted(section));
            let mut seen = HashSet::new();
            wanted
                .map(|section| section.title.as_str())
                .filter(|title| !is_contents_title(title) && !is_index_title(title))
                .filter(|title| seen.insert(*title))
                .collect()
        };
        let long_of_level =
            |level| titles_of(&|it: &Section| it.level == level && it.whole().len() >= least);
        let mut most = Vec::new();
        for titles in (1..=TITLE_LEVELS).map(long_of_level) {
            if titles.len() > most.len() {
                most = titles;
            }
            if most.len() >= MIN_CHAPTERS {
                return most;
            }
        }
        let called_so = titles_of(&|it: &Section| {
            opening_division(&it.title) == Some(Division::Chapter)
                && it.title.split_whitespace().count() > 2
        });
        if called_so.len() > most.len() {
            called_so
        } else {
            most
        }
    }

    pub(super) fn section_at(&self, offset: usize) -> usize {
        let started = self
            .sections
            .partition_point(|section| section.own.start <= offset);
        started - 1
    }

    fn is_a_title(&self, start: usize) -> bool {
        let section = &self.sections[self.section_at(start)];
        section.own.start == start && !section.title.is_empty()
    }

    pub(super) fn title_line(&self, section: usize) -> Range<usize> {
        let section = &self.sections[section];
        let own = self.text(section.own.clone());
        let length = if section.title.is_empty() {
            0
        } else {
            own.find('\n').map_or(own.len(), |end| end + 1)
        };
        section.own.start..section.own.start + length
    }

    pub(super) fn is_blank(&self, range: Range<usize>) -> bool {
        self.text(range)
            .lines()
            .all(|line| line.trim().is_empty() || marked_page(line).is_some())
    }

    pub(super) fn path(&self, section: usize) -> String {
        self.titles_above(section).join(" > ")
    }

    pub(super) fn titles_above(&self, section: usize) -> Vec<&str> {
        let mut titles = Vec::new();
        let mut level = BEFORE_ANY_TITLE;
        for section in self.sections[..=section].iter().rev() {
            if section.level < level {
                level = section.level;
                titles.push(section.title.as_str());
            }
            if level == 1 {
                break;
            }
        }
        titles.reverse();
        titles
    }

    pub(super) fn line_at(&self, offset: usize) -> usize {
        let section = &self.sections[self.section_at(offset)];
        let above = &self.text.as_bytes()[section.own.start..offset];
        section.line + above.iter().filter(|&&byte| byte == b'\n').count()
    }

    pub(super) fn start_of_line(&self, line: usize) -> Option<usize> {
        let titles_above = self
            .sections
            .partition_point(|section| section.line <= line);
        let section = &self.sections[titles_above.checked_sub(1)?];
        let lines = self.text[section.own.start..].split_inclusive('\n');
        let start =
            section.own.start + lines.take(line - section.line).map(str::len).sum::<usize>();
        (start < self.text.len()).then_some(start)
    }

    pub(super) fn page_at(&self, offset: usize) -> Option<usize> {
        let section = &self.sections[self.section_at(offset)];
        self.text[section.own.start..offset]
            .lines()
            .rev()
            .find_map(marked_page)
            .or(section.page)
    }

    pub(super) fn page(&self, page: usize) -> Option<Range<usize>> {
        let mut start = 0;
        let marks: Vec<(usize, usize)> = self
            .text
            .split_inclusive('\n')
            .filter_map(|line| {
                start += line.len();
                Some((marked_page(line)?, start - line.len()))
            })
            .collect();
        let (last, _) = *marks.last()?;
        let after = marks.partition_point(|&(marked, _)| marked <= page);
        let (_, from) = *marks.get(after.checked_sub(1)?)?;
        let to = marks.get(after).map_or(self.text.len(), |&(_, next)| next);
        (page <= last).then_some(from..to)
    }

    pub(super) fn last_page(&self) -> Option<usize> {
        self.page_at(self.text.len())
    }

    pub(super) fn start_of_words(&self, from: usize) -> usize {
        let mut start = from;
        for line in self.text[from..].split_inclusive('\n') {
            if !line.trim().is_empty() && marked_page(line).is_none() {
                return start + (line.len() - line.trim_start().len());
            }
            start += line.len();
        }
        from
    }

    pub(super) fn blocks(&self, within: Range<usize>) -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        let mut fences = CodeFences::default();
        let mut start = within.start;
        let mut above = None;
        for line in self.text[within].split_inclusive('\n') {
            let end = start + line.len();
            let is_code = fences.classify(line).is_code();
            let is_title = !is_code && line.starts_with('#') && self.is_a_title(start);
            let this = (is_code || !line.trim().is_empty()).then_some((is_code, is_title));
            match blocks.last_mut() {
                Some(block) if above == this && !is_title && this.is_some() => {
                    block.range.end = end;
                }
                _ if this.is_some() => blocks.push(Block {
                    range: start..end,
                    kind: if is_title { Kind::Title } else { Kind::Text },
                }),
                _ => {}
            }
            above = this;
            start = end;
        }
        for block in &mut blocks {
            if block.kind != Kind::Title {
                block.kind = Kind::of(&self.text[block.range.clone()]);
            }
        }
        blocks
    }
}

fn title_in(line: &str) -> Option<(usize, String)> {
    let level = line.bytes().take_while(|&byte| byte == b'#').count();
    let title = line[level..].strip_prefix(' ')?;
    let words: Vec<&str> = title.split_whitespace().collect();
    (1..=TITLE_LEVELS)
        .contains(&level)
        .then(|| (level, words.join(" ").replace(['*', '`', '\\'], "")))
}

pub(super) fn tokens_in(range: &Range<usize>) -> usize {
    range.len().div_ceil(BYTES_PER_TOKEN)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOK: &str = "Printed in May.\n\n<!-- page 1 -->\n\n# Tools\n\nUnpack *them*.\n\n\
                        ## `Saws`\n\n```sh\n# not a title\n\nsaw\n```\n\n<!-- page 2 -->\n\n\
                        ### Teeth\n\nFile them.\n\n# Wood\n\n<!-- page 4 -->\n\n![](oak.png)\n\n\
                        | a |\n| - |\n";

    fn book() -> Document {
        Document::new(BOOK.to_owned())
    }

    #[test]
    fn a_section_holds_its_own_text_and_the_sections_under_it() {
        let book = book();
        let titles: Vec<&str> = book.sections().iter().map(|it| it.title.as_str()).collect();
        assert_eq!(titles, ["", "Tools", "Saws", "Teeth", "Wood"]);
        let text = |range: Range<usize>| book.text(range).trim();
        assert_eq!(
            text(book.sections()[0].whole()),
            "Printed in May.\n\n<!-- page 1 -->"
        );
        assert_eq!(
            text(book.sections()[1].own.clone()),
            "# Tools\n\nUnpack *them*."
        );
        assert!(text(book.sections()[1].whole()).ends_with("File them."));
        assert!(text(book.sections()[2].whole()).ends_with("File them."));
        assert_eq!(book.path(3), "Tools > Saws > Teeth");
        assert_eq!(book.path(4), "Wood");
        assert_eq!(book.path(0), "");
    }

    #[test]
    fn a_place_has_a_line_and_a_page() {
        let book = book();
        for (words, line, page) in [
            ("Printed", 1, None),
            ("# Tools", 5, Some(1)),
            ("saw\n", 14, Some(1)),
            ("### Teeth", 19, Some(2)),
            ("# Wood", 23, Some(2)),
            ("| a |", 29, Some(4)),
        ] {
            let offset = BOOK.find(words).unwrap();
            assert_eq!(book.line_at(offset), line, "{words}");
            assert_eq!(book.page_at(offset), page, "{words}");
            assert_eq!(book.start_of_line(line), Some(offset), "{words}");
        }
        assert_eq!(book.start_of_line(0), None);
        assert_eq!(book.start_of_line(400), None);
    }

    #[test]
    fn the_chapters_are_the_long_sections_or_those_that_are_called_so() {
        let sections = |level: &str, title: &str, words: usize| -> String {
            let text = |at| format!("{level} {title} {at}\n\n{}\n\n", "word ".repeat(words));
            (1..=6).map(text).collect()
        };
        let parts = "# A part\n\n## Index\n\n".to_owned();
        let book = Document::new(parts + &sections("##", "On saw", 90) + "## A note\n\nMind.\n");
        assert_eq!(
            book.chapters().join("; "),
            "On saw 1; On saw 2; On saw 3; On saw 4; On saw 5; On saw 6"
        );

        let short: String = (1..=6)
            .map(|at| {
                let teeth = sections("#", &format!("Teeth {at}"), 90);
                let more = sections("#", &format!("Blades {at}"), 90);
                let last = sections("#", &format!("Handles {at}"), 90);
                format!("# Chapter {at}. Saws of kind {at}\n\nIntro.\n\n{teeth}{more}{last}")
            })
            .collect();
        let flat = Document::new(short);
        assert_eq!(flat.chapters().len(), 6);
        assert_eq!(flat.chapters()[1], "Chapter 2. Saws of kind 2");
        assert!(Document::new("No titles.".to_owned()).chapters().is_empty());
    }

    #[test]
    fn a_page_on_which_nothing_starts_stands_on_the_one_before() {
        let book = book();
        let page = |number| book.page(number).map(|range| book.text(range).trim());
        assert!(page(1).unwrap().starts_with("<!-- page 1 -->\n\n# Tools"));
        assert!(page(1).unwrap().ends_with("```"));
        assert_eq!(page(2), page(3));
        assert!(page(4).unwrap().ends_with("| - |"));
        assert_eq!(page(0), None);
        assert_eq!(page(5), None);
        assert_eq!(book.last_page(), Some(4));
        assert_eq!(Document::new("No marks.".into()).page(1), None);
    }

    #[test]
    fn blocks_are_parted_by_blank_lines_but_a_listing_is_one() {
        let book = book();
        let kinds: Vec<Kind> = book.blocks(book.whole()).iter().map(|it| it.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Text,
                Kind::PageMark,
                Kind::Title,
                Kind::Text,
                Kind::Title,
                Kind::Code,
                Kind::PageMark,
                Kind::Title,
                Kind::Text,
                Kind::Title,
                Kind::PageMark,
                Kind::Picture,
                Kind::Table,
            ]
        );
    }

    #[test]
    fn a_title_beside_the_picture_or_the_listing_it_names_is_a_caption() {
        let text = "# Trees\n\nThey grow.\n\n![](oak.png)\n\n<!-- page 2 -->\n\n\
                    ###### Figure 1-1. An oak\n\nCut it.\n\n\
                    ##### Listing 1-1. A saw\n\n```sh\nsaw\n```\n\nThen stop.\n\n\
                    ## Table 2: What is left\n\nNothing.\n\n![](ash.png)\n\n## Ash\n\nIt burns.\n";
        let document = Document::new(text.to_owned());
        let titles: Vec<&str> = document
            .sections()
            .iter()
            .map(|it| it.title.as_str())
            .collect();
        assert_eq!(titles, ["", "Trees", "Table 2: What is left", "Ash"]);
        let trees = document.sections()[1].own.clone();
        assert!(document.text(trees.clone()).contains("Then stop."));
        let kinds: Vec<Kind> = document.blocks(trees).iter().map(|it| it.kind).collect();
        assert_eq!(
            kinds,
            [
                Kind::Title,
                Kind::Text,
                Kind::Picture,
                Kind::PageMark,
                Kind::Text,
                Kind::Text,
                Kind::Text,
                Kind::Code,
                Kind::Text,
            ]
        );
    }

    #[test]
    fn a_title_and_a_listing_end_where_text_follows_without_a_blank_line() {
        let text = "# Tools\nUnpack them\nwith care.\n```sh\nsaw\n```\n**Figure 1** A saw.\n";
        let document = Document::new(text.to_owned());
        let blocks = document.blocks(document.whole());
        let kinds: Vec<Kind> = blocks.iter().map(|it| it.kind).collect();
        assert_eq!(kinds, [Kind::Title, Kind::Text, Kind::Code, Kind::Text]);
        assert_eq!(
            document.text(blocks[1].range.clone()),
            "Unpack them\nwith care.\n"
        );
    }
}
