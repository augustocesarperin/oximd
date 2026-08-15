use super::*;

pub(super) fn build_ai_chunk_document(
    document: &StructuredDocumentOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
    merge_peers: bool,
) -> AiChunkDocumentOut {
    let mut chunks = Vec::new();
    let mut next_chunk_id = 1usize;
    let mut current: Option<ChunkBuilder> = None;

    for page in &document.pages {
        for block in &page.blocks {
            if should_skip_chunk_block(block) {
                continue;
            }

            if block.table.is_some() {
                flush_chunk(document, &mut current, &mut chunks, &mut next_chunk_id);
                for chunk in build_table_chunks(
                    document,
                    block,
                    &mut next_chunk_id,
                    chunk_max_chars,
                    chunk_max_tokens,
                ) {
                    chunks.push(chunk);
                }
                continue;
            }

            if block_is_atomic_chunk(block) {
                flush_chunk(document, &mut current, &mut chunks, &mut next_chunk_id);
                chunks.push(build_atomic_chunk(document, block, next_chunk_id));
                next_chunk_id += 1;
                continue;
            }

            for piece in build_textual_chunk_pieces(block, chunk_max_chars, chunk_max_tokens) {
                let should_split = current.as_ref().is_some_and(|chunk| {
                    chunk.heading_path != piece.heading_path
                        || chunk.kind != piece.kind
                        || piece.page > chunk.page_end + 1
                        || chunk_limit_would_overflow(
                            chunk,
                            &piece.text,
                            chunk_max_chars,
                            chunk_max_tokens,
                        )
                });
                if should_split {
                    flush_chunk(document, &mut current, &mut chunks, &mut next_chunk_id);
                }

                let chunk = current.get_or_insert_with(|| {
                    ChunkBuilder::new(piece.kind.clone(), piece.heading_path.clone(), piece.page)
                });
                chunk.push_piece(&piece);
            }
        }
    }

    flush_chunk(document, &mut current, &mut chunks, &mut next_chunk_id);
    if merge_peers {
        chunks = merge_peer_chunks(chunks, chunk_max_chars, chunk_max_tokens);
        for _ in 0..4 {
            let before = chunks.len();
            chunks = absorb_undersized_prose_chunks(chunks, chunk_max_chars, chunk_max_tokens);
            chunks = fold_satellite_chunks(chunks, chunk_max_chars, chunk_max_tokens);
            if chunks.len() >= before {
                break;
            }
        }
        chunks = merge_peer_chunks(chunks, chunk_max_chars, chunk_max_tokens);
        renumber_chunks(&mut chunks);
    }
    let embed_gate = Some(build_embed_gate(document, chunks.len(), None));
    let chunk_quality = Some(build_chunk_quality(chunks.as_slice()));
    AiChunkDocumentOut {
        schema_version: AI_CHUNKS_SCHEMA_VERSION.to_string(),
        document_type: "ai_chunks".to_string(),
        metadata: document.metadata.clone(),
        chunk_count: chunks.len(),
        embed_gate,
        chunk_quality,
        chunks,
    }
}

fn build_chunk_quality(chunks: &[AiChunkOut]) -> oximd_core::ChunkQualityOut {
    let chunk_count = chunks.len();
    let in_budget_count = chunks
        .iter()
        .filter(|chunk| chunk_counts_toward_size_budget(chunk))
        .count();
    let table_chunks: Vec<&AiChunkOut> = chunks
        .iter()
        .filter(|chunk| chunk.kind == "table")
        .collect();
    let table_chunk_count = table_chunks.len();
    let table_intact = table_chunks
        .iter()
        .all(|chunk| table_chunk_keeps_header(chunk));
    let size_compliance = if chunk_count == 0 {
        1.0
    } else {
        in_budget_count as f64 / chunk_count as f64
    };
    oximd_core::ChunkQualityOut {
        size_compliance,
        table_intact,
        chunk_count,
        in_budget_count,
        table_chunk_count,
    }
}

fn chunk_counts_toward_size_budget(chunk: &AiChunkOut) -> bool {
    match chunk.kind.as_str() {
        "code" | "table" | "caption" | "footnote" => !chunk.full_text.trim().is_empty(),
        _ => chunk.token_estimate >= 100 && chunk.token_estimate <= 1100,
    }
}

fn table_chunk_keeps_header(chunk: &AiChunkOut) -> bool {
    let lines: Vec<&str> = chunk
        .markdown
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return true;
    }
    let has_pipe_header = lines[0].starts_with('|');
    if !has_pipe_header {
        return true;
    }
    if lines.len() == 1 {
        return true;
    }
    lines.get(1).is_some_and(|line| line.contains("---"))
}

pub(super) fn build_ai_rag_document(
    document: &StructuredDocumentOut,
    chunk_document: &AiChunkDocumentOut,
) -> AiRagDocumentOut {
    let warnings = document
        .metadata
        .audit
        .as_ref()
        .map(|audit| {
            let mut codes = BTreeSet::new();
            for warning in &audit.warnings {
                codes.insert(warning.code.clone());
            }
            codes.into_iter().collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let chunks: Vec<AiRagChunkOut> = chunk_document
        .chunks
        .iter()
        .map(build_ai_rag_chunk)
        .collect();
    let (processing_state, recommended_next_steps) =
        ai_rag_source_processing_state(document, warnings.as_slice(), chunks.len());
    let embed_gate = build_embed_gate(document, chunks.len(), Some(processing_state.as_str()));

    AiRagDocumentOut {
        schema_version: AI_RAG_SCHEMA_VERSION.to_string(),
        document_type: "ai_rag_chunks".to_string(),
        source: AiRagSourceOut {
            page_count: document.metadata.page_count,
            profile: document.metadata.profile.clone(),
            ocr_mode: document.metadata.ocr_mode.clone(),
            ocr_backend: document.metadata.ocr_backend.clone(),
            document_kind: document
                .metadata
                .document_routing
                .as_ref()
                .map(|routing| routing.document_kind.clone()),
            document_confidence: document
                .metadata
                .audit
                .as_ref()
                .map(|audit| audit.confidence),
            warnings,
            processing_state: Some(processing_state),
            recommended_next_steps,
            refuse_to_embed: Some(embed_gate.refuse_to_embed),
            embed_gate: Some(embed_gate),
        },
        chunk_count: chunks.len(),
        chunks,
    }
}

fn ai_rag_source_processing_state(
    document: &StructuredDocumentOut,
    warning_codes: &[String],
    chunk_count: usize,
) -> (String, Vec<String>) {
    let audit = document.metadata.audit.as_ref();
    let has_needs_ocr = warning_codes.iter().any(|code| code == "needs_ocr");
    let has_document_ocr_warning = warning_codes
        .iter()
        .any(|code| code == "document_ocr_recommended" || code == "ocr_recommended")
        || audit.map(|audit| audit.ocr_recommended).unwrap_or(false);
    let audit_text_chars = audit
        .map(|audit| audit.pages.iter().map(|page| page.text_chars).sum())
        .unwrap_or(0usize);
    let page_text_chars: usize = document
        .pages
        .iter()
        .map(|page| page.text.chars().count())
        .sum();
    let text_chars = audit_text_chars.max(page_text_chars);
    let page_count = document
        .metadata
        .page_count
        .max(document.pages.len())
        .max(audit.map(|audit| audit.pages.len()).unwrap_or(0));
    let ocr_page_count = audit
        .map(|audit| audit.pages.iter().filter(|page| page.needs_ocr).count())
        .unwrap_or(0usize);
    let ocr_page_majority = page_count > 0 && ocr_page_count * 2 >= page_count;
    let native_text_unusable = text_chars < 800;

    if chunk_count == 0 {
        if has_needs_ocr || has_document_ocr_warning || ocr_page_majority || native_text_unusable {
            return (
                "needs_ocr".to_string(),
                vec![
                    "Run OCR or route this PDF through an OCR converter before indexing it for RAG."
                        .to_string(),
                ],
            );
        }
        return (
            "unusable_for_rag".to_string(),
            vec![
                "Review the structured JSON before indexing; no semantic chunks were produced."
                    .to_string(),
            ],
        );
    }

    if has_needs_ocr || (has_document_ocr_warning && (ocr_page_majority || native_text_unusable)) {
        return (
            "partial_needs_ocr".to_string(),
            vec![
                "Index only after reviewing the flagged pages or rerunning with OCR fallback."
                    .to_string(),
            ],
        );
    }

    if has_document_ocr_warning {
        return (
            "partial_needs_ocr_review".to_string(),
            vec![
                "Review the OCR-recommended pages before treating the RAG corpus as complete."
                    .to_string(),
            ],
        );
    }

    ("ready_for_rag".to_string(), Vec::new())
}

fn build_ai_rag_chunk(chunk: &AiChunkOut) -> AiRagChunkOut {
    let section_path = compact_section_path(chunk.heading_path.as_slice());
    let context = build_ai_rag_context(chunk.kind.as_str(), section_path.as_slice());
    let answer_text = clean_ai_rag_text(
        chunk.kind.as_str(),
        section_path.as_slice(),
        chunk.text.as_str(),
    );
    let dense_text = build_ai_rag_dense_text(context.as_deref(), answer_text.as_str());

    AiRagChunkOut {
        chunk_id: chunk.chunk_id.clone(),
        kind: chunk.kind.clone(),
        block_ids: chunk.block_ids.clone(),
        section_path,
        context,
        page_start: chunk.page_start,
        page_end: chunk.page_end,
        answer_text: answer_text.clone(),
        dense_text: dense_text.clone(),
        answer_token_estimate: estimate_token_count(answer_text.as_str()),
        dense_token_estimate: estimate_token_count(dense_text.as_str()),
        heading_source: chunk.heading_source.clone(),
        region: chunk.region.clone(),
        bbox: chunk.bbox.clone(),
        confidence: chunk.confidence,
        warnings: chunk.warnings.clone(),
    }
}

fn flush_chunk(
    document: &StructuredDocumentOut,
    current: &mut Option<ChunkBuilder>,
    chunks: &mut Vec<AiChunkOut>,
    next_chunk_id: &mut usize,
) {
    let Some(chunk) = current.take() else {
        return;
    };
    chunks.push(finalize_chunk(document, chunk, *next_chunk_id));
    *next_chunk_id += 1;
}

fn finalize_chunk(
    document: &StructuredDocumentOut,
    chunk: ChunkBuilder,
    next_chunk_id: usize,
) -> AiChunkOut {
    let full_text = build_chunk_full_text(chunk.heading_path.as_slice(), chunk.text.as_str());
    AiChunkOut {
        chunk_id: format!("chunk-{next_chunk_id:04}"),
        heading_path: chunk.heading_path,
        page_start: chunk.page_start,
        page_end: chunk.page_end,
        block_ids: chunk.block_ids,
        kind: chunk.kind,
        text: chunk.text,
        markdown: chunk.markdown,
        full_text,
        token_estimate: chunk.estimated_tokens,
        heading_source: chunk.heading_source,
        region: "body".to_string(),
        bbox: chunk.bbox,
        confidence: chunk_confidence(document, chunk.page_start, chunk.page_end),
        warnings: chunk_warnings(document, chunk.page_start, chunk.page_end),
    }
}

fn build_atomic_chunk(
    document: &StructuredDocumentOut,
    block: &StructuredBlockOut,
    next_chunk_id: usize,
) -> AiChunkOut {
    let text = block_text_for_chunk(block);
    let markdown = block_markdown_for_chunk(block);
    finalize_chunk(
        document,
        ChunkBuilder {
            kind: atomic_chunk_kind(block).to_string(),
            heading_path: block_heading_path(block),
            page_start: block.page,
            page_end: block.page,
            block_ids: vec![block.id.clone()],
            text_len: text.len(),
            estimated_tokens: estimate_token_count(&text),
            text,
            markdown,
            heading_source: block.heading_source.clone(),
            bbox: block.bbox.clone(),
        },
        next_chunk_id,
    )
}

fn build_table_chunks(
    document: &StructuredDocumentOut,
    block: &StructuredBlockOut,
    next_chunk_id: &mut usize,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<AiChunkOut> {
    let Some(table) = block.table.as_ref() else {
        return Vec::new();
    };
    let row_groups =
        split_table_grid_for_budget(table.grid.as_slice(), chunk_max_chars, chunk_max_tokens);
    let mut chunks = Vec::new();

    for grid in row_groups {
        let text = table_text_from_grid(grid.as_slice());
        let markdown = render_markdown_table(grid.as_slice())
            .join("\n")
            .trim()
            .to_string();
        chunks.push(finalize_chunk(
            document,
            ChunkBuilder {
                kind: "table".to_string(),
                heading_path: block_heading_path(block),
                page_start: block.page,
                page_end: block.page,
                block_ids: vec![block.id.clone()],
                text_len: text.len(),
                estimated_tokens: estimate_token_count(&text),
                text,
                markdown,
                heading_source: block.heading_source.clone(),
                bbox: block.bbox.clone(),
            },
            *next_chunk_id,
        ));
        *next_chunk_id += 1;
    }

    chunks
}

fn should_skip_chunk_block(block: &StructuredBlockOut) -> bool {
    if block.kind == "furniture_like" || block.region.as_deref() == Some("furniture") {
        return true;
    }
    if block.text.trim().is_empty()
        && block
            .table
            .as_ref()
            .map(|table| table.grid.is_empty())
            .unwrap_or(true)
    {
        return true;
    }
    looks_like_toc_residue_chunk_text(block.text.as_str())
}

fn looks_like_toc_residue_chunk_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper == "CONTENTS"
        || upper == "BRIEF CONTENTS"
        || upper == "TABLE OF CONTENTS"
        || upper == "DETAILED CONTENTS"
    {
        return true;
    }
    let dot_leaders = trimmed.matches('.').count();
    if dot_leaders >= 4 && trimmed.chars().any(|ch| ch.is_ascii_digit()) {
        let alpha = trimmed.chars().filter(|ch| ch.is_alphabetic()).count();
        if alpha > 0 && alpha * 3 < trimmed.len() {
            return true;
        }
        if dot_leaders >= 8 {
            return true;
        }
    }
    false
}

fn build_chunk_full_text(heading_path: &[String], text: &str) -> String {
    let trimmed = text.trim();
    if heading_path.is_empty() {
        return trimmed.to_string();
    }
    if trimmed.is_empty() {
        return heading_path.join(" > ");
    }
    format!("{}\n\n{trimmed}", heading_path.join(" > "))
}

fn build_embed_gate(
    document: &StructuredDocumentOut,
    chunk_count: usize,
    processing_state: Option<&str>,
) -> EmbedGateOut {
    let readiness_score = document
        .metadata
        .audit
        .as_ref()
        .map(|audit| {
            if audit.readiness_score > 0.0 {
                audit.readiness_score
            } else {
                audit.confidence
            }
        })
        .unwrap_or(0.0);
    let state = processing_state.unwrap_or("");
    let mut reason_codes = Vec::new();
    if chunk_count == 0 {
        reason_codes.push("zero_chunks".to_string());
    }
    if readiness_score < EMBED_REFUSE_THRESHOLD {
        reason_codes.push("low_readiness".to_string());
    }
    if state == "unusable_for_rag" {
        reason_codes.push("unusable".to_string());
    }
    if state == "needs_ocr" || state == "partial_needs_ocr" {
        reason_codes.push("needs_ocr".to_string());
    }
    let refuse_to_embed =
        chunk_count == 0 || readiness_score < EMBED_REFUSE_THRESHOLD || state == "unusable_for_rag";
    let ready_to_embed = !refuse_to_embed
        && readiness_score >= EMBED_READY_THRESHOLD
        && (state.is_empty() || state == "ready_for_rag");
    EmbedGateOut {
        readiness_score,
        ready_to_embed,
        refuse_to_embed,
        reason_codes,
    }
}

fn merge_peer_chunks(
    chunks: Vec<AiChunkOut>,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<AiChunkOut> {
    if chunks.len() < 2 {
        return chunks;
    }
    let mut merged: Vec<AiChunkOut> = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        if let Some(previous) = merged.last_mut() {
            if previous.kind == chunk.kind
                && previous.heading_path == chunk.heading_path
                && previous.page_end + 1 >= chunk.page_start
                && can_merge_peer_texts(
                    previous.text.as_str(),
                    chunk.text.as_str(),
                    chunk_max_chars,
                    chunk_max_tokens,
                )
            {
                append_chunk_into(previous, chunk);
                continue;
            }
        }
        merged.push(chunk);
    }
    merged
}

fn absorb_undersized_prose_chunks(
    chunks: Vec<AiChunkOut>,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<AiChunkOut> {
    if chunks.len() < 2 {
        return chunks;
    }
    let mut out: Vec<AiChunkOut> = Vec::with_capacity(chunks.len());
    let mut index = 0usize;
    while index < chunks.len() {
        let current = chunks[index].clone();
        if is_undersized_prose_chunk(&current) {
            if index + 1 < chunks.len() {
                let next = &chunks[index + 1];
                if next.kind == "section_text"
                    && current.page_end + 2 >= next.page_start
                    && can_merge_peer_texts(
                        current.text.as_str(),
                        next.text.as_str(),
                        chunk_max_chars,
                        chunk_max_tokens,
                    )
                {
                    let mut absorbed = next.clone();
                    prepend_chunk_into(&mut absorbed, current);
                    out.push(absorbed);
                    index += 2;
                    continue;
                }
            }
            if let Some(previous) = out.last_mut() {
                if previous.kind == "section_text"
                    && previous.page_end + 2 >= current.page_start
                    && can_merge_peer_texts(
                        previous.text.as_str(),
                        current.text.as_str(),
                        chunk_max_chars,
                        chunk_max_tokens,
                    )
                {
                    append_chunk_into(previous, current);
                    index += 1;
                    continue;
                }
            }
        }
        out.push(current);
        index += 1;
    }
    out
}

fn is_undersized_prose_chunk(chunk: &AiChunkOut) -> bool {
    (chunk.kind == "section_text" || chunk.kind == "list") && chunk.token_estimate < 100
}

fn fold_satellite_chunks(
    chunks: Vec<AiChunkOut>,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<AiChunkOut> {
    if chunks.len() < 2 {
        return chunks;
    }
    let mut out: Vec<AiChunkOut> = Vec::with_capacity(chunks.len());
    let mut index = 0usize;
    while index < chunks.len() {
        let current = chunks[index].clone();
        if is_foldable_satellite(&current) {
            if index + 1 < chunks.len() {
                let next = &chunks[index + 1];
                if is_fold_host(next)
                    && current.page_end + 2 >= next.page_start
                    && can_merge_peer_texts(
                        current.text.as_str(),
                        next.text.as_str(),
                        chunk_max_chars,
                        chunk_max_tokens,
                    )
                {
                    let mut absorbed = next.clone();
                    prepend_chunk_into(&mut absorbed, current);
                    out.push(absorbed);
                    index += 2;
                    continue;
                }
            }
            if let Some(previous) = out.last_mut() {
                if is_fold_host(previous)
                    && previous.page_end + 2 >= current.page_start
                    && can_merge_peer_texts(
                        previous.text.as_str(),
                        current.text.as_str(),
                        chunk_max_chars,
                        chunk_max_tokens,
                    )
                {
                    append_chunk_into(previous, current);
                    index += 1;
                    continue;
                }
            }
        }
        out.push(current);
        index += 1;
    }
    out
}

fn is_foldable_satellite(chunk: &AiChunkOut) -> bool {
    match chunk.kind.as_str() {
        "caption" | "footnote" => true,
        "code" => chunk.token_estimate < 48,
        "section_text" | "list" => chunk.token_estimate < 100,
        _ => false,
    }
}

fn is_fold_host(chunk: &AiChunkOut) -> bool {
    matches!(
        chunk.kind.as_str(),
        "section_text" | "list" | "code" | "caption"
    )
}

fn append_chunk_into(previous: &mut AiChunkOut, chunk: AiChunkOut) {
    if !chunk.text.is_empty() {
        if !previous.text.is_empty() {
            previous.text.push_str("\n\n");
        }
        previous.text.push_str(chunk.text.as_str());
    }
    if !chunk.markdown.is_empty() {
        if !previous.markdown.is_empty() {
            previous.markdown.push_str("\n\n");
        }
        previous.markdown.push_str(chunk.markdown.as_str());
    }
    previous.page_end = previous.page_end.max(chunk.page_end);
    for block_id in chunk.block_ids {
        if previous.block_ids.last() != Some(&block_id) {
            previous.block_ids.push(block_id);
        }
    }
    previous.token_estimate = estimate_token_count(previous.text.as_str());
    previous.full_text =
        build_chunk_full_text(previous.heading_path.as_slice(), previous.text.as_str());
    previous.confidence = previous.confidence.min(chunk.confidence);
    for warning in chunk.warnings {
        if !previous.warnings.contains(&warning) {
            previous.warnings.push(warning);
        }
    }
    previous.bbox = merge_bbox_option(previous.bbox.take(), chunk.bbox);
    if previous.heading_source.as_deref() != Some("bookmark")
        && (chunk.heading_source.as_deref() == Some("bookmark")
            || previous.heading_source.is_none())
    {
        previous.heading_source = chunk.heading_source;
    }
}

fn prepend_chunk_into(target: &mut AiChunkOut, prefix: AiChunkOut) {
    if !prefix.text.is_empty() {
        if target.text.is_empty() {
            target.text = prefix.text;
        } else {
            target.text = format!("{}\n\n{}", prefix.text, target.text);
        }
    }
    if !prefix.markdown.is_empty() {
        if target.markdown.is_empty() {
            target.markdown = prefix.markdown;
        } else {
            target.markdown = format!("{}\n\n{}", prefix.markdown, target.markdown);
        }
    }
    target.page_start = target.page_start.min(prefix.page_start);
    let mut block_ids = prefix.block_ids;
    for block_id in target.block_ids.drain(..) {
        if block_ids.last() != Some(&block_id) {
            block_ids.push(block_id);
        }
    }
    target.block_ids = block_ids;
    target.token_estimate = estimate_token_count(target.text.as_str());
    target.full_text = build_chunk_full_text(target.heading_path.as_slice(), target.text.as_str());
    target.confidence = target.confidence.min(prefix.confidence);
    for warning in prefix.warnings {
        if !target.warnings.contains(&warning) {
            target.warnings.push(warning);
        }
    }
    target.bbox = merge_bbox_option(prefix.bbox, target.bbox.take());
}

fn can_merge_peer_texts(
    left: &str,
    right: &str,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> bool {
    let combined = if left.is_empty() {
        right.to_string()
    } else if right.is_empty() {
        left.to_string()
    } else {
        format!("{left}\n\n{right}")
    };
    text_within_chunk_budget(combined.as_str(), chunk_max_chars, chunk_max_tokens)
}

fn merge_bbox_option(left: Option<Vec<f64>>, right: Option<Vec<f64>>) -> Option<Vec<f64>> {
    match (left, right) {
        (Some(a), Some(b)) if a.len() >= 4 && b.len() >= 4 => Some(vec![
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        _ => None,
    }
}

fn renumber_chunks(chunks: &mut [AiChunkOut]) {
    for (index, chunk) in chunks.iter_mut().enumerate() {
        chunk.chunk_id = format!("chunk-{:04}", index + 1);
    }
}

fn compact_section_path(path: &[String]) -> Vec<String> {
    let mut compact = Vec::with_capacity(path.len());
    for value in path {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        if compact.last().is_some_and(|last: &String| last == trimmed) {
            continue;
        }
        compact.push(trimmed.to_string());
    }
    compact
}

fn build_ai_rag_context(kind: &str, section_path: &[String]) -> Option<String> {
    let mut parts = Vec::new();
    if !section_path.is_empty() {
        parts.push(format!("Section: {}", section_path.join(" > ")));
    }
    match kind {
        "table" => parts.push("Content type: table".to_string()),
        "code" => parts.push("Content type: code".to_string()),
        "list" => parts.push("Content type: list".to_string()),
        "caption" => parts.push("Content type: caption".to_string()),
        "footnote" => parts.push("Content type: footnote".to_string()),
        _ => {}
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(". "))
    }
}

fn build_ai_rag_dense_text(context: Option<&str>, answer_text: &str) -> String {
    let trimmed_answer = answer_text.trim();
    match (context, trimmed_answer.is_empty()) {
        (Some(context_text), false) => format!("{context_text}\n\n{trimmed_answer}"),
        (Some(context_text), true) => context_text.to_string(),
        (None, _) => trimmed_answer.to_string(),
    }
}

fn block_is_atomic_chunk(block: &StructuredBlockOut) -> bool {
    block.table.is_some() || block.kind == "code"
}

fn atomic_chunk_kind(block: &StructuredBlockOut) -> &'static str {
    if block.table.is_some() {
        "table"
    } else {
        "code"
    }
}

pub(super) fn block_group_kind(block: &StructuredBlockOut) -> &'static str {
    if block.kind == "list" {
        "list"
    } else if block.kind == "caption" {
        "caption"
    } else if block.kind == "footnote" {
        "footnote"
    } else {
        "section_text"
    }
}

pub(super) fn block_heading_path(block: &StructuredBlockOut) -> Vec<String> {
    block.section_path.clone().unwrap_or_default()
}

pub(super) fn block_text_for_chunk(block: &StructuredBlockOut) -> String {
    if let Some(table) = block.table.as_ref() {
        return table_text_for_chunk(table);
    }
    if !block.text.trim().is_empty() {
        return block.text.trim().to_string();
    }
    let lines: Vec<&str> = block
        .lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}

fn table_text_for_chunk(table: &StructuredTableOut) -> String {
    table_text_from_grid(table.grid.as_slice())
}

pub(super) fn table_text_from_grid(grid: &[Vec<String>]) -> String {
    grid.iter()
        .map(|row| row.join(" | "))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn block_markdown_for_chunk(block: &StructuredBlockOut) -> String {
    if let Some(table) = block.table.as_ref() {
        return render_markdown_table(table.grid.as_slice())
            .join("\n")
            .trim()
            .to_string();
    }

    let text = block_text_for_chunk(block);
    if text.is_empty() {
        return String::new();
    }

    match block.kind.as_str() {
        "heading" => {
            let level = block
                .heading_level
                .or(block.section_level)
                .unwrap_or(2usize)
                .clamp(1, 6);
            format!("{} {}", "#".repeat(level), text)
        }
        "code" => format!("```\n{}\n```", text.trim_end()),
        "caption" => format!("*{}*", text.trim().trim_matches('*').trim()),
        "list" => block
            .lines
            .iter()
            .map(|line| line.text.trim())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => text,
    }
}

fn chunk_confidence(document: &StructuredDocumentOut, page_start: usize, page_end: usize) -> f64 {
    let Some(audit) = document.metadata.audit.as_ref() else {
        return 0.5;
    };
    let values: Vec<f64> = audit
        .pages
        .iter()
        .filter(|page| page.page >= page_start && page.page <= page_end)
        .map(|page| page.confidence)
        .collect();
    if values.is_empty() {
        return audit.confidence.clamp(0.05, 0.99);
    }
    (values.iter().sum::<f64>() / values.len() as f64).clamp(0.05, 0.99)
}

fn chunk_limit_would_overflow(
    chunk: &ChunkBuilder,
    block_text: &str,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> bool {
    let projected_chars =
        chunk.text_len + block_text.len() + if chunk.text_len > 0 { 2 } else { 0 };
    if chunk_max_chars > 0 && projected_chars > chunk_max_chars {
        return true;
    }

    let projected_tokens = chunk.estimated_tokens + estimate_token_count(block_text);
    chunk_max_tokens > 0 && projected_tokens > chunk_max_tokens
}

fn chunk_warnings(
    document: &StructuredDocumentOut,
    page_start: usize,
    page_end: usize,
) -> Vec<String> {
    let Some(audit) = document.metadata.audit.as_ref() else {
        return Vec::new();
    };
    let mut warnings = BTreeSet::new();
    for page in audit
        .pages
        .iter()
        .filter(|page| page.page >= page_start && page.page <= page_end)
    {
        for warning in &page.warnings {
            warnings.insert(warning.code.clone());
        }
    }
    warnings.into_iter().collect()
}

struct ChunkBuilder {
    kind: String,
    heading_path: Vec<String>,
    page_start: usize,
    page_end: usize,
    block_ids: Vec<String>,
    text: String,
    markdown: String,
    text_len: usize,
    estimated_tokens: usize,
    heading_source: Option<String>,
    bbox: Option<Vec<f64>>,
}

impl ChunkBuilder {
    fn new(kind: String, heading_path: Vec<String>, page: usize) -> Self {
        Self {
            kind,
            heading_path,
            page_start: page,
            page_end: page,
            block_ids: Vec::new(),
            text: String::new(),
            markdown: String::new(),
            text_len: 0,
            estimated_tokens: 0,
            heading_source: None,
            bbox: None,
        }
    }

    fn push_piece(&mut self, piece: &BlockChunkPiece) {
        self.page_end = piece.page;
        if self.block_ids.last() != Some(&piece.block_id) {
            self.block_ids.push(piece.block_id.clone());
        }
        if !piece.text.is_empty() {
            if !self.text.is_empty() {
                self.text.push_str("\n\n");
            }
            self.text.push_str(piece.text.as_str());
            self.text_len = self.text.len();
            self.estimated_tokens += estimate_token_count(piece.text.as_str());
        }
        if !piece.markdown.is_empty() {
            if !self.markdown.is_empty() {
                self.markdown.push_str("\n\n");
            }
            self.markdown.push_str(piece.markdown.as_str());
        }
        self.merge_heading_source(piece.heading_source.as_deref());
        self.bbox = merge_bbox_option(self.bbox.take(), piece.bbox.clone());
    }

    fn merge_heading_source(&mut self, source: Option<&str>) {
        let Some(source) = source else {
            return;
        };
        let rank = |value: &str| -> u8 {
            match value {
                "bookmark" => 3,
                "numbering" => 2,
                _ => 1,
            }
        };
        let normalized = match source {
            "bookmark" => "bookmark",
            "numbering" => "numbering",
            _ => "style",
        };
        match self.heading_source.as_deref() {
            Some(existing) if rank(existing) >= rank(normalized) => {}
            _ => self.heading_source = Some(normalized.to_string()),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct BlockChunkPiece {
    pub(super) block_id: String,
    pub(super) page: usize,
    pub(super) kind: String,
    pub(super) heading_path: Vec<String>,
    pub(super) text: String,
    pub(super) markdown: String,
    pub(super) heading_source: Option<String>,
    pub(super) bbox: Option<Vec<f64>>,
}
