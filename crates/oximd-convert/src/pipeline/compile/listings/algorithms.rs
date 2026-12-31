use oximd_core::{
    BlockRole, StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord,
    StructuredSpanRecord,
};

use super::{LINE_PITCH_EM, SIZE_TOLERANCE, ink_box};

const MAX_DEPTH: usize = 20;

fn assignment(text: &str) -> bool {
    text.contains('←') || text.contains('⟵') || text.contains('≔') || text.contains(":=")
}

fn origin(line: &StructuredLineRecord) -> Option<&StructuredSpanRecord> {
    line.spans.iter().find(|s| !s.text.trim().is_empty())
}

fn follows(a: &StructuredLineRecord, b: &StructuredLineRecord) -> bool {
    let (Some(a), Some(b)) = (origin(a), origin(b)) else {
        return false;
    };
    let (Some((x, _, _, y)), Some((left, _, _, baseline))) = (a.bbox, b.bbox) else {
        return false;
    };
    (a.size - b.size).abs() <= a.size * SIZE_TOLERANCE
        && LINE_PITCH_EM.contains(&((baseline - y) / a.size))
        && (x - left).abs() <= 6.0 * a.size
}

fn nesting(blocks: &[StructuredBlockRecord]) -> Option<Vec<usize>> {
    let lines = || blocks.iter().flat_map(|b| &b.lines);
    lines().filter(|l| assignment(&l.text)).nth(1)?;
    let mut levels = Vec::<f64>::new();
    let mut depths = Vec::new();
    let mut opened = 0;
    let mut returned = false;
    let mut previous = None;
    for line in lines() {
        let first = origin(line)?;
        if first.is_monospace || first.size <= 0.0 {
            return None;
        }
        let x = first.bbox?.0;
        let tolerance = first.size * 0.3;
        if let Some(above) = previous {
            if !follows(above, line) {
                return None;
            }
            let left = *levels.last()?;
            if x > left + tolerance {
                if levels.len() > MAX_DEPTH {
                    return None;
                }
                if origin(above)?.bold {
                    opened += 1;
                } else if depths.len() != 1 {
                    return None;
                }
                levels.push(x);
            } else if x < left - tolerance {
                let at = levels.iter().rposition(|v| (x - v).abs() <= tolerance)?;
                levels.truncate(at + 1);
                returned = true;
            }
        } else {
            levels.push(x);
        }
        depths.push(levels.len() - 1);
        previous = Some(line);
    }
    (opened >= 2 && returned).then_some(depths)
}

pub(crate) fn group_typeset_algorithms(page: &mut StructuredPageRecord) {
    if !page.iter().any(|b| assignment(&b.text)) {
        return;
    }
    let eligible = |b: &StructuredBlockRecord| {
        b.table_grid.is_none()
            && matches!(b.role, None | Some(BlockRole::Paragraph))
            && b.lines.len() == b.raw_lines.len()
            && !b.lines.is_empty()
    };
    let mut start = 0;
    while start < page.len() {
        if !eligible(&page[start]) {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < page.len()
            && eligible(&page[end])
            && page[end - 1]
                .lines
                .last()
                .is_some_and(|a| follows(a, &page[end].lines[0]))
        {
            end += 1;
        }
        let Some(depths) = nesting(&page[start..end]) else {
            start = end;
            continue;
        };
        if end > start + 1 {
            let (first, rest) = page[start..end].split_at_mut(1);
            let listing = &mut first[0];
            for block in rest {
                listing.lines.append(&mut block.lines);
                listing.raw_lines.append(&mut block.raw_lines);
                listing.line_sizes.append(&mut block.line_sizes);
            }
            listing.bbox = ink_box(listing);
            listing.text = listing.raw_lines.join("\n");
            page.drain(start + 1..end);
        }
        let listing = &mut page[start];
        for (line, depth) in listing.lines.iter_mut().zip(depths) {
            line.math_kind = None;
            line.math_tex = None;
            line.text = format!("{:width$}{}", "", line.text.trim(), width = depth * 2);
        }
        listing.role = Some(BlockRole::Code);
        start += 1;
    }
}
