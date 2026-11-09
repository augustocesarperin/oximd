use super::*;
use oximd_core::StructuredLineRecord;

pub(super) fn targets(doc: &Document, page: ObjectId, page_top: f64) -> (Vec<&str>, Vec<Bbox>) {
    let mut urls = Vec::new();
    let mut internal = Vec::new();
    for link in doc.get_page_annotations(page).unwrap_or_default() {
        if link.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Link") {
            continue;
        }
        let action = link
            .get(b"A")
            .ok()
            .and_then(|value| resolve_dict(doc, value));
        let kind = action.and_then(|a| a.get(b"S").ok()?.as_name().ok());
        if kind == Some(b"URI") {
            if let Some(url) = action
                .and_then(|a| a.get(b"URI").ok()?.as_str().ok())
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
            {
                urls.push(url);
            }
        } else if link.has(b"Dest")
            || (kind == Some(b"GoTo") && action.is_some_and(|a| a.has(b"D")))
        {
            if let Some([x0, y0, x1, y1]) = link.get(b"Rect").ok().and_then(rect_from_object) {
                internal.push((
                    x0.min(x1),
                    page_top - y0.max(y1),
                    x0.max(x1),
                    page_top - y0.min(y1),
                ));
            }
        }
    }
    (urls, internal)
}

/// Only join visible text. Never substitute a PDF action's destination for what the page says.
pub(super) fn continues(
    previous: &BuiltLine,
    line: &StructuredLineRecord,
    gap: f64,
    targets: &[&str],
) -> bool {
    let above = &previous.record;
    let Some(start) = above.text.split_whitespace().next_back() else {
        return false;
    };
    let start = start.trim_start_matches(['(', '[', '<']);
    let is_link =
        |s: &str| s.starts_with("https:") || s.starts_with("http:") || s.starts_with("www.");
    if !is_link(start)
        || !(0.5..=1.8).contains(&(gap / previous.size))
        || previous
            .element
            .is_some_and(|tag| matches!(tag.role, TagRole::Code | TagRole::TableCell))
    {
        return false;
    }
    let visible = |span: &&oximd_core::StructuredSpanRecord| !span.text.trim().is_empty();
    let (Some(last), Some(first)) = (
        above.spans.iter().rev().find(visible),
        line.spans.iter().find(visible),
    ) else {
        return false;
    };
    let Some((left, ..)) = first.bbox else {
        return false;
    };
    if left >= previous.bbox.2
        || left < previous.bbox.0 - previous.size * 2.0
        || sizes_differ(first.size, last.size)
    {
        return false;
    }
    let next = line.text.trim();
    if next.is_empty() || is_link(next) {
        return false;
    }
    let mut annotated = false;
    for rest in targets.iter().filter_map(|url| url.strip_prefix(start)) {
        annotated = true;
        if !rest.is_empty()
            && (rest.starts_with(next)
                || next.strip_prefix(rest).is_some_and(|tail| {
                    tail.is_empty()
                        || tail.starts_with(|c: char| c.is_whitespace() || c.is_ascii_punctuation())
                }))
        {
            return true;
        }
    }
    if annotated
        || !last.is_monospace
        || !first.is_monospace
        || !above
            .spans
            .iter()
            .any(|s| !s.is_monospace && s.text.chars().any(char::is_alphabetic))
    {
        return false;
    }
    let code = line
        .spans
        .iter()
        .skip_while(|s| s.text.trim().is_empty())
        .take_while(|s| s.is_monospace)
        .map(|s| s.text.as_str())
        .collect::<String>();
    !code.trim().contains(char::is_whitespace)
        && (start.ends_with(['/', '.', '-', '_', '?', '=', '#', '&', '%'])
            || start.ends_with(':') && next.starts_with("//"))
}
