use oximd_core::{BlockKind, StructuredBlockRecord};

use super::block_semantics::BlockSemanticsNative;

fn tagged_heading_level(block: &StructuredBlockRecord) -> Option<usize> {
    block
        .semantic_role
        .as_deref()?
        .strip_prefix("heading:")?
        .parse()
        .ok()
}

pub(super) fn apply_tagged_heading_roles(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemanticsNative>],
) -> usize {
    if !pages
        .iter()
        .flatten()
        .any(|block| tagged_heading_level(block).is_some())
    {
        return 0;
    }
    let mut applied = 0;
    for (blocks, semantics) in pages.iter().zip(all_page_semantics.iter_mut()) {
        for (block, block_semantics) in blocks.iter().zip(semantics.iter_mut()) {
            let anchored_to_bookmark = block_semantics.heading_source == Some("outline");
            if let Some(level) = tagged_heading_level(block).filter(|_| !anchored_to_bookmark) {
                let text = block.text.split_whitespace().collect::<Vec<_>>().join(" ");
                if text.is_empty() {
                    continue;
                }
                block_semantics.kind = BlockKind::Heading;
                block_semantics.heading_level = Some(level.clamp(1, 6));
                block_semantics.heading_text = Some(text);
                block_semantics.heading_line_count = block.raw_lines.len().max(1);
                block_semantics.heading_source = Some("tag");
                applied += 1;
            } else if block.semantic_role.as_deref() == Some("paragraph")
                && block_semantics.kind == BlockKind::Heading
                && !anchored_to_bookmark
            {
                block_semantics.kind = BlockKind::Paragraph;
                block_semantics.heading_level = None;
                block_semantics.heading_text = None;
                block_semantics.heading_line_count = 0;
                block_semantics.heading_source = None;
            }
        }
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &str, role: Option<&str>) -> StructuredBlockRecord {
        StructuredBlockRecord {
            index: 0,
            text: text.to_string(),
            raw_lines: vec![text.to_string()],
            line_sizes: vec![10.0],
            lines: Vec::new(),
            bbox: None,
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: role.map(str::to_string),
        }
    }

    fn guessed(kind: BlockKind, level: Option<usize>) -> BlockSemanticsNative {
        BlockSemanticsNative {
            kind,
            heading_level: level,
            heading_text: level.map(|_| "guess".to_string()),
            heading_line_count: usize::from(level.is_some()),
            heading_source: level.map(|_| "style"),
        }
    }

    #[test]
    fn tags_name_headings_and_overrule_style_guesses() {
        let pages = vec![vec![
            block("Getting started", Some("heading:2")),
            block("Short bold line", Some("paragraph")),
            block("Body text", Some("paragraph")),
        ]];
        let mut semantics = vec![vec![
            guessed(BlockKind::Paragraph, None),
            guessed(BlockKind::Heading, Some(3)),
            guessed(BlockKind::Paragraph, None),
        ]];
        assert_eq!(apply_tagged_heading_roles(&pages, &mut semantics), 1);
        let [heading, demoted, body] = &semantics[0][..] else {
            panic!("three blocks expected");
        };
        assert_eq!(
            (heading.kind, heading.heading_level),
            (BlockKind::Heading, Some(2))
        );
        assert_eq!(heading.heading_source, Some("tag"));
        assert_eq!(
            (demoted.kind, demoted.heading_level),
            (BlockKind::Paragraph, None)
        );
        assert_eq!(body.kind, BlockKind::Paragraph);
    }

    #[test]
    fn a_tree_without_heading_tags_leaves_the_guesses_alone() {
        let pages = vec![vec![block("Short bold line", Some("paragraph"))]];
        let mut semantics = vec![vec![guessed(BlockKind::Heading, Some(2))]];
        assert_eq!(apply_tagged_heading_roles(&pages, &mut semantics), 0);
        assert_eq!(semantics[0][0].kind, BlockKind::Heading);
    }
}
