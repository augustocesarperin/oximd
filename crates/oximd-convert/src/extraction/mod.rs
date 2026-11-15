mod charset;
mod css;
mod dom;
pub mod epub;
pub mod html;
mod mathml;
pub mod ocr;
mod read_page;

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
    pub(crate) missing_chapters: Vec<String>,
}

impl MarkupDocument {
    pub(crate) fn incomplete_notice(&self) -> Option<String> {
        let first = self.missing_chapters.first()?.replace(['\r', '\n'], " ");
        Some(format!(
            "Incomplete EPUB: {} chapter(s) could not be read, starting with {first}.",
            self.missing_chapters.len()
        ))
    }

    pub(crate) fn markdown(&self) -> String {
        self.markdown_with_spacing(false)
    }

    pub(crate) fn markdown_with_spacing(&self, compact: bool) -> String {
        let mut out = String::new();
        if let Some(notice) = self.incomplete_notice() {
            out.push_str("> [!WARNING]\n> ");
            out.push_str(&notice);
        }
        for chapter in &self.chapters {
            append_blocks(&mut out, chapter, compact);
        }
        out
    }
}
