use std::borrow::Cow;

use tiktoken::CoreBpe;

use super::*;

pub(super) const ENCODING: &str = "o200k_base";

pub(super) fn rag_chunks(chunks: &[AiChunkOut], max_tokens: usize) -> Vec<AiRagChunkOut> {
    if chunks.is_empty() {
        return Vec::new();
    }
    let encoding = tiktoken::get_encoding(ENCODING).expect("o200k_base is compiled in");
    let limit = if max_tokens == 0 {
        usize::MAX
    } else {
        max_tokens
    };
    let mut result = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let path = compact_section_path(&chunk.heading_path);
        let title = path.last().map(|s| link_labels(s));
        let source = if chunk.kind == ChunkKind::Code {
            &chunk.markdown
        } else {
            &chunk.text
        };
        let text = clean_ai_rag_text(chunk.kind, &path, source);
        let tokens = encoding.count(&text);
        let mut push = |answer: String, count: usize, warning: Option<&str>| {
            let mut warnings = chunk.warnings.clone();
            if let Some(message) = warning {
                warnings.push(message.to_string());
            }
            let (context, dense_text, dense_token_estimate) = contextualize(
                encoding,
                limit,
                title.as_deref(),
                chunk.kind,
                &answer,
                count,
            );
            result.push(AiRagChunkOut {
                chunk_id: chunk_id(result.len()),
                image_paths: chunk.image_paths.clone(),
                kind: chunk.kind,
                block_ids: chunk.block_ids.clone(),
                section_path: path.clone(),
                context,
                page_start: chunk.page_start,
                page_end: chunk.page_end,
                answer_token_estimate: count,
                dense_token_estimate,
                answer_text: answer,
                dense_text,
                heading_source: chunk.heading_source.clone(),
                region: chunk.region.clone(),
                bbox: chunk.bbox.clone(),
                page_bboxes: chunk.page_bboxes.clone(),
                confidence: chunk.confidence,
                page_warnings: chunk.page_warnings.clone(),
                warnings,
            });
        };
        if tokens <= limit {
            push(text, tokens, None);
        } else {
            let body = if chunk.kind == ChunkKind::Code {
                if let Some(parts) = algorithm_parts(encoding, &chunk.text, tokens, limit) {
                    for (code, count) in parts {
                        push(code, count, None);
                    }
                    continue;
                }
                &chunk.text
            } else {
                &text
            };
            split_payload(encoding, limit, chunk.kind, body, &mut push);
        }
    }
    result
}

fn algorithm_parts(
    enc: &CoreBpe,
    text: &str,
    tokens: usize,
    limit: usize,
) -> Option<[(String, usize); 2]> {
    if tokens > limit.saturating_mul(2) || !oximd_core::is_numbered_algorithm(text.lines()) {
        return None;
    }
    let mut offset = 0;
    let mut comment = None;
    let mut outer = None;
    let mut nested = false;
    let mut split = None;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if line.trim_start().starts_with("//") {
            comment.get_or_insert(start);
            continue;
        }
        let at = comment.take().unwrap_or(start);
        if !line.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let Some((_, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let body = rest.trim_start();
        if body.is_empty() {
            continue;
        }
        let column = line.len() - body.len();
        let root = *outer.get_or_insert(column);
        if column == root
            && nested
            && split.is_none_or(|prev: usize| {
                at.abs_diff(text.len() / 2) < prev.abs_diff(text.len() / 2)
            })
        {
            split = Some(at);
        }
        nested = column > root;
    }
    let (left, right) = text.split_at(split?);
    let parts = [left.strip_suffix('\n')?, right].map(|part| {
        let code = fenced_code(part);
        let count = enc.count(&code);
        (code, count)
    });
    parts
        .iter()
        .all(|(_, count)| *count <= limit)
        .then_some(parts)
}

fn link_labels(text: &str) -> Cow<'_, str> {
    if !text.contains("](") {
        return Cow::Borrowed(text);
    }
    static INLINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\\.|`+|\[([^\[\]\n]+)\]\((?:https?://|#)[^()\s]+\)").unwrap()
    });
    let mut ticks = 0;
    let mut out = String::new();
    let mut copied = 0;
    for found in INLINE.captures_iter(text) {
        let span = found.get(0).unwrap();
        if span.as_str().starts_with('`') {
            if ticks == 0 {
                ticks = span.len();
            } else if ticks == span.len() {
                ticks = 0;
            }
        } else if let Some(label) = found.get(1) {
            if ticks != 0 || text[..span.start()].ends_with('!') || label.as_str().trim().is_empty()
            {
                continue;
            }
            out.push_str(&text[copied..span.start()]);
            out.push_str(label.as_str());
            copied = span.end();
        }
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

fn contextualize(
    enc: &CoreBpe,
    limit: usize,
    title: Option<&str>,
    kind: ChunkKind,
    original: &str,
    count: usize,
) -> (Option<String>, String, usize) {
    let answer = if kind == ChunkKind::Code {
        Cow::Borrowed(original)
    } else {
        link_labels(original)
    };
    let starts_with_title = |title: &str| {
        let text = answer.trim_start();
        text.split_at_checked(title.len())
            .is_some_and(|(prefix, rest)| {
                prefix.eq_ignore_ascii_case(title)
                    && (rest.is_empty() || rest.starts_with(char::is_whitespace))
            })
    };
    if let Some(section) = title.filter(|title| !starts_with_title(title)) {
        let context = format!("Section: {section}");
        let dense = joined(&context, &answer);
        let tokens = enc.count(&dense);
        if tokens <= limit {
            return (Some(context), dense, tokens);
        }
    }
    if let Cow::Owned(body) = answer {
        let tokens = enc.count(&body);
        if tokens <= limit {
            return (None, body, tokens);
        }
    }
    (None, original.to_owned(), count)
}

fn split_payload(
    enc: &CoreBpe,
    limit: usize,
    kind: ChunkKind,
    text: &str,
    emit: &mut impl FnMut(String, usize, Option<&str>),
) {
    let code = kind == ChunkKind::Code;
    let header = (kind == ChunkKind::Table)
        .then(|| text.split_once('\n'))
        .flatten()
        .filter(|(head, rows)| !rows.is_empty() && enc.count(head) + 1 < limit);
    let content = header.map_or(text, |(_, rows)| rows);
    let prefix = header.map_or(String::new(), |(head, _)| format!("{head}\n"));
    let overhead = if code {
        enc.count(&fenced_code(""))
    } else {
        enc.count(&prefix)
    };
    let capacity = limit.saturating_sub(overhead).max(1);
    let ends = token_ends(enc, content);
    let mut start = 0;
    while start < content.len() {
        let first = ends.partition_point(|&end| end <= start);
        let left = ends.len() - first;
        let mut take = if kind == ChunkKind::SectionText
            && left > capacity
            && left - capacity < capacity / 2
        {
            left.div_ceil(2)
        } else {
            capacity.min(left)
        };
        let remaining = &content[start..];
        let scalar = remaining
            .chars()
            .next()
            .expect("nonempty suffix")
            .len_utf8();
        loop {
            let end = content.floor_char_boundary(ends[first + take - 1]);
            let available = end.saturating_sub(start).max(scalar);
            let cut = boundary(remaining, available, kind);
            let slice = &remaining[..cut];
            let line = slice.strip_suffix('\n').unwrap_or(slice);
            let part = if code {
                fenced_code(line)
            } else {
                format!("{prefix}{line}")
            };
            let count = enc.count(&part);
            if count <= limit {
                let breaks_line = cut < remaining.len() && !slice.ends_with('\n');
                let warning = match kind {
                    ChunkKind::Code if breaks_line => Some("code_line_split"),
                    ChunkKind::Table if breaks_line || header.is_none() => Some("table_row_split"),
                    _ => None,
                };
                if !line.trim().is_empty() {
                    emit(part, count, warning);
                }
                start += cut;
                break;
            }
            if take == 1 || cut <= scalar {
                let part = &remaining[..scalar];
                let tokens = enc.count(part);
                let warning = if tokens > limit {
                    "token_budget_below_one_character"
                } else {
                    "format_exceeds_token_budget"
                };
                emit(part.to_owned(), tokens, Some(warning));
                start += scalar;
                break;
            }
            take = take.saturating_sub(count - limit).max(1);
        }
    }
}

fn token_ends(enc: &CoreBpe, text: &str) -> Vec<usize> {
    enc.encode(text)
        .iter()
        .scan(0, |end, &token| {
            *end += enc.decode(&[token]).len();
            Some(*end)
        })
        .collect()
}

fn boundary(text: &str, available: usize, kind: ChunkKind) -> usize {
    if available >= text.len() {
        return text.len();
    }
    let head = &text[..available];
    if let Some(at) = head.rfind('\n') {
        if matches!(kind, ChunkKind::Table | ChunkKind::Code | ChunkKind::List)
            || at >= available / 2
        {
            return at + 1;
        }
    }
    if !matches!(kind, ChunkKind::Table | ChunkKind::Code) {
        if let Some((at, _)) = head.rmatch_indices(['.', '?', '!', ';']).find(|(at, _)| {
            *at >= available / 2 && text[*at + 1..].starts_with(char::is_whitespace)
        }) {
            return at + 1;
        }
        if let Some(at) = head.rfind(' ').filter(|&at| at > 0) {
            return at + 1;
        }
    }
    available
}
