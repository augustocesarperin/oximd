use super::footnote_links::{is_raised_label, is_raised_mark};
use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord};

const BYLINE: &str = "byline";
const AFFILIATION: &str = "affiliation";

pub(super) fn role(block: &StructuredBlockRecord) -> Option<&'static str> {
    match block.semantic_role.as_deref()? {
        BYLINE => Some(BYLINE),
        AFFILIATION => Some(AFFILIATION),
        _ => None,
    }
}

/// Match raised numbers on the names to the labels above the contact address.
/// A solitary exponent or note in body text is not a byline.
pub(super) fn separate_affiliations(page: &mut StructuredPageRecord) {
    let Some((contact, row)) = page.iter().enumerate().find_map(|(index, block)| {
        if block.table_grid.is_some()
            || matches!(block.semantic_role.as_deref(), Some("code" | "math"))
        {
            return None;
        }
        block
            .raw_lines
            .iter()
            .position(|line| oximd_markdown::is_email_line(line))
            .map(|row| (index, row))
    }) else {
        return;
    };
    if row > 0 && page[contact].raw_lines.len() == page[contact].lines.len() {
        let tail = page[contact].split_off_lines(row);
        page.insert(contact + 1, tail);
    }
    let before = contact + usize::from(row > 0);
    if let Some(author) = page[..before].iter().rposition(|block| {
        block.table_grid.is_none() && block.lines.iter().any(|line| marks(line).next().is_some())
    }) {
        let (prefix, suffix) = page.split_at_mut(author + 1);
        let byline = &mut prefix[author];
        let groups = &mut suffix[..before - author - 1];
        let labels: Vec<_> = groups
            .iter()
            .flat_map(|block| &block.lines)
            .filter_map(label)
            .collect();
        let numbers: Vec<_> = byline
            .lines
            .iter()
            .flat_map(|line| marks(line).map(|index| line.spans[index].text.trim()))
            .collect();
        if !labels.is_empty()
            && labels.iter().all(|number| {
                numbers
                    .iter()
                    .any(|group| group.split(',').any(|n| n.trim() == *number))
            })
            && groups.iter().all(|block| {
                block.table_grid.is_none() && block.lines.len() == block.raw_lines.len()
            })
        {
            normalize_numbers(byline, BYLINE);
            for index in (author + 1..before).rev() {
                let starts: Vec<_> = page[index]
                    .lines
                    .iter()
                    .enumerate()
                    .filter_map(|(at, line)| label(line).map(|_| at))
                    .collect();
                for at in starts.into_iter().rev() {
                    if at == 0 {
                        normalize_numbers(&mut page[index], AFFILIATION);
                    } else {
                        let mut tail = page[index].split_off_lines(at);
                        normalize_numbers(&mut tail, AFFILIATION);
                        page.insert(index + 1, tail);
                    }
                }
            }
        }
    }
    for (index, block) in page.iter_mut().enumerate() {
        block.index = index;
    }
}

fn marks(line: &StructuredLineRecord) -> impl Iterator<Item = usize> + '_ {
    let mut ongoing = false;
    line.spans
        .windows(2)
        .enumerate()
        .filter_map(move |(index, pair)| {
            let (prev, span) = (&pair[0], &pair[1]);
            let mark = span.text.trim();
            let raised =
                prev.text.trim_end().ends_with(char::is_alphabetic) && is_raised_mark(prev, span);
            let same_run = ongoing
                && prev.bbox.zip(span.bbox).is_some_and(|(a, b)| {
                    (a.3 - b.3).abs() < span.size * 0.1 && (b.0 - a.2).abs() < span.size * 0.5
                });
            ongoing = (raised || same_run)
                && mark.starts_with(|c: char| c.is_ascii_digit())
                && mark.bytes().all(|c| c.is_ascii_digit() || c == b',');
            ongoing.then_some(index + 1)
        })
}

fn label(line: &StructuredLineRecord) -> Option<&str> {
    let [mark, body, ..] = &line.spans[..] else {
        return None;
    };
    let number = mark.text.trim();
    (!number.is_empty()
        && number.bytes().all(|c| c.is_ascii_digit())
        && is_raised_label(mark, body))
    .then_some(number)
}

fn normalize_numbers(block: &mut StructuredBlockRecord, role: &str) {
    const SUPERSCRIPT: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    block.semantic_role = Some(role.to_string());
    for (line, raw) in block.lines.iter_mut().zip(&mut block.raw_lines) {
        if !line.has_exact_positioned_text() {
            continue;
        }
        let positions = if role == BYLINE {
            marks(line).collect::<Vec<_>>()
        } else if label(line).is_some() {
            vec![0]
        } else {
            continue;
        };
        for at in positions {
            if role == BYLINE {
                if let Some(next) = line.spans.get_mut(at + 1) {
                    if next
                        .text
                        .strip_prefix(',')
                        .is_some_and(|tail| tail.starts_with(char::is_alphabetic))
                    {
                        next.text.insert(1, ' ');
                    }
                }
            }
            let span = &mut line.spans[at];
            span.text = span
                .text
                .chars()
                .map(|c| c.to_digit(10).map_or(c, |d| SUPERSCRIPT[d as usize]))
                .collect();
        }
        if role == BYLINE {
            for span in &mut line.spans {
                span.bold = false;
            }
        }
        line.text = line.spans.iter().map(|span| span.text.as_str()).collect();
        *raw = line.text.trim().to_string();
    }
    block.text = block.raw_lines.join("\n");
}
