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
}

impl MarkupDocument {
    pub(crate) fn markdown(&self) -> String {
        let mut out = String::new();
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
