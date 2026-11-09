use super::*;
use tiktoken::CoreBpe;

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
            let (context, dense_text, dense_token_estimate) =
                contextualize(encoding, limit, &path, &answer, count);
            result.push(AiRagChunkOut {
                chunk_id: chunk_id(result.len()),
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
                &chunk.text
            } else {
                &text
            };
            split_payload(encoding, limit, chunk.kind, body, &mut push);
        }
    }
    result
}

fn contextualize(
    enc: &CoreBpe,
    limit: usize,
    path: &[String],
    answer: &str,
    count: usize,
) -> (Option<String>, String, usize) {
    let starts_with_title = |title: &str| {
        let text = answer.trim_start();
        text.split_at_checked(title.len())
            .is_some_and(|(prefix, rest)| {
                prefix.eq_ignore_ascii_case(title)
                    && (rest.is_empty() || rest.starts_with(char::is_whitespace))
            })
    };
    if let Some(section) = path.last().filter(|title| !starts_with_title(title)) {
        let context = format!("Section: {section}");
        let dense = joined(&context, answer);
        let tokens = enc.count(&dense);
        if tokens <= limit {
            return (Some(context), dense, tokens);
        }
    }
    (None, answer.to_owned(), count)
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
    let (_, ends) = enc.encode_with_ends(content);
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
