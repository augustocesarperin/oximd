mod charset;
mod css;
mod dom;
pub mod epub;
pub mod html;
mod mathml;
pub mod ocr;
mod read_page;

use oximd_markdown::{Block, render_blocks};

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
        let mut out = String::new();
        if let Some(notice) = self.incomplete_notice() {
            out.push_str("> [!WARNING]\n> ");
            out.push_str(&notice);
        }
        for chapter in &self.chapters {
            let content = render_blocks(chapter);
            if content.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&content);
        }
        out
    }
}
