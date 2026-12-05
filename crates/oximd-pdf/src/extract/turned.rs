use super::*;
use oximd_core::{Bbox, StructuredBlockRecord};

const TURNED_TEXT_GAP_EM: f64 = 2.0;
const TURNED_LINE_PITCH_EM: f64 = 1.8;

pub(super) fn turned_blocks(
    spans: &[&TextSpanOut],
    tags: Option<&PageTags>,
    page_top: f64,
) -> Vec<StructuredBlockRecord> {
    [SidewaysText::RunsUp, SidewaysText::RunsDown]
        .into_iter()
        .flat_map(|direction| {
            let level: Vec<TextSpanOut> = spans
                .iter()
                .filter(|span| span.sideways == Some(direction))
                .map(|span| turned_level(span, direction))
                .collect();
            let mut builder = BlockBuilder {
                tags,
                ..BlockBuilder::default()
            };
            for text in texts_of(&level) {
                for (y, line) in &text {
                    builder.push_line(*y, line);
                }
                builder.flush();
            }
            let mut blocks = builder.finish();
            for block in &mut blocks {
                turn_back(block, direction, page_top);
                block.semantic_role = Some(oximd_core::FIGURE_TEXT_ROLE.to_string());
            }
            blocks
        })
        .collect()
}

fn turned_level(span: &TextSpanOut, direction: SidewaysText) -> TextSpanOut {
    let (x, y, end_x) = match direction {
        SidewaysText::RunsUp => (span.y, -span.x, span.end_y),
        SidewaysText::RunsDown => (-span.y, span.x, -span.end_y),
    };
    TextSpanOut {
        x,
        ink_x: x,
        ink_end_x: end_x,
        y,
        level: y,
        end_x,
        end_y: y,
        sideways: None,
        ..span.clone()
    }
}

fn turn_back(block: &mut StructuredBlockRecord, direction: SidewaysText, page_top: f64) {
    let on_the_page = |(left, top, right, bottom): Bbox| match direction {
        SidewaysText::RunsUp => (top, page_top - right, bottom, page_top - left),
        SidewaysText::RunsDown => (-bottom, page_top + left, -top, page_top + right),
    };
    block.bbox = block.bbox.map(on_the_page);
    for span in block.lines.iter_mut().flat_map(|line| &mut line.spans) {
        span.bbox = span.bbox.map(on_the_page);
    }
}

fn texts_of(level: &[TextSpanOut]) -> Vec<Vec<Row<'_>>> {
    let mut ornaments = Vec::new();
    let body = body_size(level).unwrap_or(0.0);
    let mut rows = strict_rows(level.iter().collect(), body, &mut ornaments);
    rows.extend(ornaments.into_iter().map(|span| (span.y, vec![span])));
    let mut texts: Vec<Vec<Row>> = Vec::new();
    for (y, line) in rows {
        for part in parts_between_gaps(line) {
            let above = texts
                .iter_mut()
                .find(|text| text.last().is_some_and(|row| goes_on_under(row, y, &part)));
            match above {
                Some(text) => text.push((y, part)),
                None => texts.push(vec![(y, part)]),
            }
        }
    }
    texts
}

fn parts_between_gaps(line: Vec<&TextSpanOut>) -> Vec<Vec<&TextSpanOut>> {
    let mut parts: Vec<Vec<&TextSpanOut>> = Vec::new();
    for span in line {
        match parts.last_mut() {
            Some(part) if span.x - side_extent(part).1 < span.size * TURNED_TEXT_GAP_EM => {
                part.push(span);
            }
            _ => parts.push(vec![span]),
        }
    }
    parts
}

fn goes_on_under((above_y, above): &Row, y: f64, line: &[&TextSpanOut]) -> bool {
    let size = line.iter().map(|span| span.size).fold(0.0, f64::max);
    let ((left, right), (above_left, above_right)) = (side_extent(line), side_extent(above));
    let drop = above_y - y;
    drop > 0.0 && drop <= size * TURNED_LINE_PITCH_EM && left < above_right && above_left < right
}
