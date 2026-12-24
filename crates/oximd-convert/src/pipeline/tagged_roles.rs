use oximd_core::{BlockKind, BlockRole, HeadingSource, StructuredBlockRecord};

use super::block_semantics::BlockSemantics;

fn tagged_heading_level(block: &StructuredBlockRecord) -> Option<usize> {
    match block.role? {
        BlockRole::Heading(level) => Some(usize::from(level)),
        _ => None,
    }
}

pub(super) fn apply_tagged_heading_roles(
    pages: &[Vec<StructuredBlockRecord>],
    all_page_semantics: &mut [Vec<BlockSemantics>],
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
            let anchored_to_bookmark =
                block_semantics.heading_source == Some(HeadingSource::Outline);
            if let Some(level) = tagged_heading_level(block).filter(|_| !anchored_to_bookmark) {
                let text = block.text.split_whitespace().collect::<Vec<_>>().join(" ");
                if text.is_empty() {
                    continue;
                }
                *block_semantics = BlockSemantics::heading(
                    level.clamp(1, 6),
                    text,
                    block.raw_lines.len().max(1),
                    HeadingSource::Tag,
                );
                applied += 1;
            } else if block.role == Some(BlockRole::Paragraph)
                && block_semantics.kind == BlockKind::Heading
                && !anchored_to_bookmark
            {
                *block_semantics = BlockSemantics::default();
            }
        }
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &str, role: Option<BlockRole>) -> StructuredBlockRecord {
        StructuredBlockRecord {
            index: 0,
            text: text.to_string(),
            raw_lines: vec![text.to_string()],
            line_sizes: vec![10.0],
            lines: Vec::new(),
            bbox: None,
            role,
            ..Default::default()
        }
    }

    fn guessed(kind: BlockKind, level: Option<usize>) -> BlockSemantics {
        BlockSemantics {
            kind,
            heading_level: level,
            heading_text: level.map(|_| "guess".to_string()),
            heading_line_count: usize::from(level.is_some()),
            heading_source: level.map(|_| HeadingSource::Style),
        }
    }

    #[test]
    fn tags_name_headings_and_overrule_style_guesses() {
        let pages = vec![vec![
            block("Getting started", Some(BlockRole::Heading(2))),
            block("Short bold line", Some(BlockRole::Paragraph)),
            block("Body text", Some(BlockRole::Paragraph)),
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
        assert_eq!(heading.heading_source, Some(HeadingSource::Tag));
        assert_eq!(
            (demoted.kind, demoted.heading_level),
            (BlockKind::Paragraph, None)
        );
        assert_eq!(body.kind, BlockKind::Paragraph);
    }

    #[test]
    fn a_tree_without_heading_tags_leaves_the_guesses_alone() {
        let pages = vec![vec![block("Short bold line", Some(BlockRole::Paragraph))]];
        let mut semantics = vec![vec![guessed(BlockKind::Heading, Some(2))]];
        assert_eq!(apply_tagged_heading_roles(&pages, &mut semantics), 0);
        assert_eq!(semantics[0][0].kind, BlockKind::Heading);
    }
}
