use super::footnote_links::{is_raised_label, is_raised_mark};
use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredPageRecord, bbox_union};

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
    if split_contact_columns(page) {
        return;
    }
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

fn split_contact_columns(page: &mut StructuredPageRecord) -> bool {
    let Some(start) = page
        .iter()
        .take(8)
        .position(|b| b.text.matches('@').count() >= 2)
    else {
        return false;
    };
    let Some(mut groups) = affiliations(&page[start]) else {
        return false;
    };
    if groups.len() < 2 {
        return false;
    }
    let mut end = start + 1;
    while let Some(more) = page.get(end).and_then(affiliations) {
        groups.extend(more);
        end += 1;
    }
    page.splice(start..end, groups);
    for (i, block) in page.iter_mut().enumerate() {
        block.index = i;
    }
    true
}

fn affiliations(block: &StructuredBlockRecord) -> Option<Vec<StructuredBlockRecord>> {
    let count = block.lines.last()?.text.matches('@').count();
    if !(1..=6).contains(&count)
        || !(3..=5).contains(&block.lines.len())
        || block.table_grid.is_some()
        || block.lines.len() != block.line_sizes.len()
        || !block.lines.first()?.spans.iter().any(|s| s.bold)
    {
        return None;
    }
    let mut groups = vec![StructuredBlockRecord::default(); count];
    for (i, line) in block.lines.iter().enumerate() {
        if !line.has_exact_positioned_text() {
            return None;
        }
        let size = block.line_sizes[i];
        let mut cells = Vec::new();
        let mut first = 0;
        for (j, pair) in line.spans.windows(2).enumerate() {
            if pair[1].bbox?.0 - pair[0].bbox?.2 >= size * 1.5 {
                cells.push(&line.spans[first..=j]);
                first = j + 1;
            }
        }
        cells.push(&line.spans[first..]);
        if cells.len() != count {
            return None;
        }
        for (group, spans) in groups.iter_mut().zip(cells) {
            let bbox = spans.iter().filter_map(|s| s.bbox).reduce(bbox_union)?;
            if let Some(b) = group.bbox {
                if (bbox.0 + bbox.2 - b.0 - b.2).abs() > 2. * size {
                    return None;
                }
            }
            let text = spans.iter().map(|s| s.text.as_str()).collect::<String>();
            if i + 1 == block.lines.len() && text.matches('@').count() != 1 {
                return None;
            }
            group.bbox = Some(group.bbox.map_or(bbox, |b| bbox_union(b, bbox)));
            group.raw_lines.push(text.trim().to_owned());
            group.lines.push(StructuredLineRecord {
                text,
                spans: spans.to_vec(),
                ..Default::default()
            });
            group.line_sizes.push(size);
        }
    }
    for group in &mut groups {
        group.semantic_role = Some(BYLINE.into());
        group.text = group.raw_lines.join("\n");
    }
    Some(groups)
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

#[test]
fn contact_columns_keep_names_with_their_own_address() {
    let mut b = StructuredBlockRecord::default();
    for (row, pair) in [["Ana ", "Bob"], ["South ", "North"], ["a@s.br ", "b@n.ca"]]
        .iter()
        .enumerate()
    {
        b.lines.push(StructuredLineRecord {
            text: pair.concat(),
            spans: pair
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    let x = i as f64 * 80.;
                    oximd_core::StructuredSpanRecord {
                        text: text.to_string(),
                        bold: row == 0,
                        bbox: Some((x, 0., x + 35., 10.)),
                        ..Default::default()
                    }
                })
                .collect(),
            ..Default::default()
        });
        b.line_sizes.push(10.);
    }
    let split = affiliations(&b).unwrap();
    assert_eq!(split[1].text, "Bob\nNorth\nb@n.ca");
    b.lines[1].spans[1].bbox = Some((110., 0., 145., 10.));
    assert!(affiliations(&b).is_none());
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
