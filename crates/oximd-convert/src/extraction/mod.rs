mod assets;
mod charset;
mod css;
mod dom;
pub mod epub;
mod grid;
pub mod html;
mod inline;
mod mathml;
pub mod ocr;
pub mod office;
mod read_page;

use oximd_core::{LeftOutLine, page_mark};
use oximd_markdown::{Block, append_blocks};

pub(crate) fn asset_destination(path: &str) -> String {
    use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
    const ESCAPE: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'/')
        .remove(b'.')
        .remove(b'-')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(path, ESCAPE).to_string()
}

#[derive(Default)]
pub(crate) struct MarkupDocument {
    pub(crate) chapters: Vec<Vec<Block>>,
    /// The number of each chapter, where the chapters are slides or sheets.
    pub(crate) pages: Vec<usize>,
    pub(crate) missing_chapters: Vec<String>,
    pub(crate) hidden: Vec<LeftOutLine>,
    pub(crate) notices: Vec<String>,
}

impl MarkupDocument {
    pub(crate) fn incomplete_notice(&self) -> Option<String> {
        let first = self.missing_chapters.first()?.replace(['\r', '\n'], " ");
        Some(format!(
            "Incomplete document: {} part(s) could not be read, starting with {first}.",
            self.missing_chapters.len()
        ))
    }

    fn notices(&self) -> Vec<String> {
        let mut notices = Vec::new();
        if let Some(notice) = self.incomplete_notice() {
            notices.push(format!("> [!WARNING]\n> {notice}"));
        }
        notices.extend(self.notices.iter().map(|notice| format!("> {notice}")));
        if self.hidden.iter().any(LeftOutLine::is_a_sentence) {
            notices.push("> Text that a reader cannot see was left out.".to_owned());
        }
        notices
    }

    pub(crate) fn markdown(&self, compact: bool, mark_pages: bool) -> String {
        let mut out = self.notices().join("\n\n");
        for (at, chapter) in self.chapters.iter().enumerate() {
            if let Some(&page) = self.pages.get(at).filter(|_| mark_pages) {
                out.push_str(if out.is_empty() { "" } else { "\n\n" });
                out.push_str(&page_mark(page));
            }
            append_blocks(&mut out, chapter, compact);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slides_and_sheets_carry_their_number_and_notices_stand_on_top() {
        let slide = |text: &str| vec![Block::Paragraph(text.to_owned())];
        let document = MarkupDocument {
            chapters: vec![slide("One"), slide("Three")],
            pages: vec![1, 3],
            notices: vec!["Slide 2 is hidden and was left out.".to_owned()],
            ..MarkupDocument::default()
        };
        assert_eq!(
            document.markdown(false, true),
            "> Slide 2 is hidden and was left out.\n\n<!-- page 1 -->\n\nOne\n\n<!-- page 3 -->\n\nThree"
        );
        assert_eq!(
            document.markdown(false, false),
            "> Slide 2 is hidden and was left out.\n\nOne\n\nThree"
        );
    }
}
