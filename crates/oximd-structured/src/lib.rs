use std::collections::BTreeSet;
use std::fs;

pub mod ast;

use oximd_core::{
    AI_CHUNKS_SCHEMA_VERSION, AI_RAG_SCHEMA_VERSION, AiChunkDocumentOut, AiChunkOut, AiRagChunkOut,
    AiRagDocumentOut, AiRagSourceOut, DEFAULT_CHUNK_MAX_CHARS, DEFAULT_CHUNK_MAX_TOKENS,
    EMBED_READY_THRESHOLD, EMBED_REFUSE_THRESHOLD, EmbedGateOut,
    STRUCTURED_DOCUMENT_SCHEMA_VERSION, StructuredBlockOut, StructuredDocumentOut,
    StructuredPageRecord, StructuredTableOut,
};
use oximd_core::{DocumentAstNode, StructuredMetadataOut, StructuredPageOut};
use oximd_markdown::{estimate_table_row_capacity, render_markdown_table};
use serde::Serialize;

pub fn export_structured_document(
    document: &StructuredDocumentOut,
) -> Result<(String, String), String> {
    export_structured_document_with_chunk_options(
        document,
        DEFAULT_CHUNK_MAX_CHARS,
        DEFAULT_CHUNK_MAX_TOKENS,
        false,
    )
}

pub fn export_structured_document_with_chunk_config(
    document: &StructuredDocumentOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Result<(String, String), String> {
    export_structured_document_with_chunk_options(
        document,
        chunk_max_chars,
        chunk_max_tokens,
        false,
    )
}

pub fn export_structured_document_with_chunk_options(
    document: &StructuredDocumentOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
    ai_rag: bool,
) -> Result<(String, String), String> {
    export_structured_document_with_chunk_controls(
        document,
        chunk_max_chars,
        chunk_max_tokens,
        ai_rag,
        true,
    )
}

#[derive(Serialize)]
struct StructuredJson<'a> {
    schema_version: &'static str,
    document_type: &'static str,
    metadata: &'a StructuredMetadataOut,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_node: Option<DocumentAstNode>,
    pages: &'a [StructuredPageOut],
}

pub fn export_structured_document_with_chunk_controls(
    document: &StructuredDocumentOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
    ai_rag: bool,
    merge_peers: bool,
) -> Result<(String, String), String> {
    let json_text = serde_json::to_string(&StructuredJson {
        schema_version: STRUCTURED_DOCUMENT_SCHEMA_VERSION,
        document_type: "structured_document",
        metadata: &document.metadata,
        document_node: crate::ast::build_document_ast(document),
        pages: &document.pages,
    })
    .map_err(|err| err.to_string())?;
    let chunk_document =
        build_ai_chunk_document(document, chunk_max_chars, chunk_max_tokens, merge_peers);
    let chunks_text = if ai_rag {
        serde_json::to_string(&build_ai_rag_document(document, &chunk_document))
    } else {
        serde_json::to_string(&chunk_document)
    }
    .map_err(|err| err.to_string())?;
    Ok((json_text, chunks_text))
}

pub fn export_structured_document_to_files(
    document: &StructuredDocumentOut,
    json_path: Option<&str>,
    chunks_path: Option<&str>,
) -> Result<bool, String> {
    let (json_text, chunks_text) = export_structured_document(document)?;
    if let Some(path) = json_path {
        fs::write(path, json_text.as_bytes()).map_err(|err| err.to_string())?;
    }
    if let Some(path) = chunks_path {
        fs::write(path, chunks_text.as_bytes()).map_err(|err| err.to_string())?;
    }
    Ok(true)
}

fn build_ai_chunk_document(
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

fn build_ai_rag_document(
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

fn clean_ai_rag_text(kind: &str, section_path: &[String], text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match kind {
        "table" | "code" => trimmed.to_string(),
        "list" => clean_ai_rag_list_text(trimmed),
        _ => clean_ai_rag_prose_text(trimmed, section_path),
    }
}

fn clean_ai_rag_list_text(text: &str) -> String {
    let mut items = Vec::new();
    for line in text.lines() {
        let normalized = normalize_inline_whitespace(line);
        if normalized.is_empty() {
            continue;
        }
        if items
            .last()
            .is_some_and(|last: &String| *last == normalized && normalized.len() > 12)
        {
            continue;
        }
        items.push(normalized);
    }
    items.join("\n")
}

fn clean_ai_rag_prose_text(text: &str, section_path: &[String]) -> String {
    let mut paragraphs = Vec::new();
    let mut current_lines = Vec::new();

    for line in text.lines() {
        let normalized = normalize_inline_whitespace(line);
        if normalized.is_empty() {
            if !current_lines.is_empty() {
                paragraphs.push(current_lines.join(" "));
                current_lines.clear();
            }
            continue;
        }
        current_lines.push(normalized);
    }
    if !current_lines.is_empty() {
        paragraphs.push(current_lines.join(" "));
    }

    if let Some(section_title) = section_path.last() {
        if paragraphs.len() > 1 && same_normalized_text(paragraphs[0].as_str(), section_title) {
            paragraphs.remove(0);
        }
    }

    let mut compact = Vec::new();
    for paragraph in paragraphs {
        if compact
            .last()
            .is_some_and(|last: &String| *last == paragraph && paragraph.len() > 24)
        {
            continue;
        }
        compact.push(paragraph);
    }

    compact.join("\n\n")
}

fn normalize_inline_whitespace(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    let mut last_was_space = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !last_was_space {
                normalized.push(' ');
                last_was_space = true;
            }
        } else {
            normalized.push(ch);
            last_was_space = false;
        }
    }
    normalized
}

fn same_normalized_text(left: &str, right: &str) -> bool {
    normalize_inline_whitespace(left).to_lowercase()
        == normalize_inline_whitespace(right).to_lowercase()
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

fn block_group_kind(block: &StructuredBlockOut) -> &'static str {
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

fn block_heading_path(block: &StructuredBlockOut) -> Vec<String> {
    block.section_path.clone().unwrap_or_default()
}

fn block_text_for_chunk(block: &StructuredBlockOut) -> String {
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

fn table_text_from_grid(grid: &[Vec<String>]) -> String {
    grid.iter()
        .map(|row| row.join(" | "))
        .collect::<Vec<_>>()
        .join("\n")
}

fn block_markdown_for_chunk(block: &StructuredBlockOut) -> String {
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

fn build_textual_chunk_pieces(
    block: &StructuredBlockOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<BlockChunkPiece> {
    let heading_path = block_heading_path(block);
    let kind = block_group_kind(block).to_string();
    let text = block_text_for_chunk(block);
    if text.is_empty() {
        return Vec::new();
    }

    let piece = |text: String, markdown: String| BlockChunkPiece {
        block_id: block.id.clone(),
        page: block.page,
        kind: kind.clone(),
        heading_path: heading_path.clone(),
        text,
        markdown,
        heading_source: block.heading_source.clone(),
        bbox: block.bbox.clone(),
    };
    if block.kind == "heading" || text_within_chunk_budget(&text, chunk_max_chars, chunk_max_tokens)
    {
        return vec![piece(text.clone(), block_markdown_for_chunk(block))];
    }

    let segments = if block.kind == "list" {
        split_list_text_for_budget(block, chunk_max_chars, chunk_max_tokens)
    } else {
        split_plain_text_for_budget(&text, chunk_max_chars, chunk_max_tokens)
    };

    segments
        .into_iter()
        .filter(|segment| !segment.trim().is_empty())
        .map(|segment| piece(segment.clone(), segment))
        .collect()
}

fn split_list_text_for_budget(
    block: &StructuredBlockOut,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<String> {
    let mut units: Vec<String> = block
        .lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    if units.is_empty() {
        units = block_text_for_chunk(block)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
    }
    pack_units_into_segments(units, "\n", chunk_max_chars, chunk_max_tokens)
}

fn split_plain_text_for_budget(
    text: &str,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<String> {
    let sentence_units = sentence_like_units(text);
    if sentence_units.len() > 1 {
        return pack_units_into_segments(sentence_units, " ", chunk_max_chars, chunk_max_tokens);
    }

    let word_units: Vec<String> = text
        .split_whitespace()
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect();
    if word_units.is_empty() {
        return vec![text.trim().to_string()];
    }
    pack_units_into_segments(word_units, " ", chunk_max_chars, chunk_max_tokens)
}

fn sentence_like_units(text: &str) -> Vec<String> {
    let mut units = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (idx, ch) in chars.iter().enumerate() {
        current.push(*ch);
        let next = chars.get(idx + 1);
        let boundary = matches!(ch, '.' | '!' | '?' | ';' | ':')
            && next.is_none_or(|next| next.is_whitespace());
        if boundary {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                units.push(trimmed.to_string());
            }
            current.clear();
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        units.push(trimmed.to_string());
    }
    units
}

fn pack_units_into_segments(
    units: Vec<String>,
    separator: &str,
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();

    for unit in units {
        let candidate = if current.is_empty() {
            unit.clone()
        } else {
            format!("{current}{separator}{unit}")
        };

        if !current.is_empty()
            && !text_within_chunk_budget(&candidate, chunk_max_chars, chunk_max_tokens)
        {
            segments.push(current);
            current = unit;
        } else {
            current = candidate;
        }
    }

    if !current.is_empty() {
        segments.push(current);
    }
    if segments.is_empty() {
        vec![String::new()]
    } else {
        segments
    }
}

fn split_table_grid_for_budget(
    grid: &[Vec<String>],
    chunk_max_chars: usize,
    chunk_max_tokens: usize,
) -> Vec<Vec<Vec<String>>> {
    if grid.is_empty() {
        return Vec::new();
    }
    if grid.len() == 1 {
        return vec![grid.to_vec()];
    }
    let full_table_text = table_text_from_grid(grid);
    if text_within_chunk_budget(&full_table_text, chunk_max_chars, chunk_max_tokens) {
        return vec![grid.to_vec()];
    }

    let header = grid[0].clone();
    let data_rows = &grid[1..];
    let header_text = table_text_from_grid(std::slice::from_ref(&header));
    let header_fits = text_within_chunk_budget(&header_text, chunk_max_chars, chunk_max_tokens);
    let mut groups: Vec<Vec<Vec<String>>> = Vec::new();
    let mut current: Vec<Vec<String>> = if header_fits {
        vec![header.clone()]
    } else {
        Vec::new()
    };

    for row in data_rows {
        let row_owned = row.clone();
        let mut candidate = current.clone();
        candidate.push(row_owned.clone());
        let candidate_text = table_text_from_grid(candidate.as_slice());
        if text_within_chunk_budget(&candidate_text, chunk_max_chars, chunk_max_tokens) {
            current = candidate;
            continue;
        }

        let current_has_data = current.len() > usize::from(header_fits);
        if current_has_data {
            groups.push(current);
        }

        let mut fresh = if header_fits {
            vec![header.clone(), row_owned.clone()]
        } else {
            vec![row_owned.clone()]
        };
        let fresh_text = table_text_from_grid(fresh.as_slice());
        if !text_within_chunk_budget(&fresh_text, chunk_max_chars, chunk_max_tokens) {
            fresh = vec![row_owned];
        }
        current = fresh;
    }

    if !current.is_empty() {
        if current.len() == 1 && header_fits && current[0] == header {
            return groups;
        }
        groups.push(current);
    }

    if groups.is_empty() {
        vec![grid.to_vec()]
    } else {
        groups
    }
}

fn text_within_chunk_budget(text: &str, chunk_max_chars: usize, chunk_max_tokens: usize) -> bool {
    (chunk_max_chars == 0 || text.len() <= chunk_max_chars)
        && (chunk_max_tokens == 0 || estimate_token_count(text) <= chunk_max_tokens)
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

fn estimate_token_count(text: &str) -> usize {
    let word_count = text.split_whitespace().count();
    let char_count = text.chars().filter(|ch| !ch.is_whitespace()).count();
    word_count.max(char_count.div_ceil(4))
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
struct BlockChunkPiece {
    block_id: String,
    page: usize,
    kind: String,
    heading_path: Vec<String>,
    text: String,
    markdown: String,
    heading_source: Option<String>,
    bbox: Option<Vec<f64>>,
}

pub fn estimate_document_output_capacities_records(
    pages: &[StructuredPageRecord],
) -> (usize, usize, usize) {
    let mut markdown = 64usize;
    let mut json = 256usize;
    let mut chunks = 64usize;

    for page in pages {
        json += 64;
        for block in page {
            let text_len = block.text.len();
            markdown += text_len + 8;
            json += text_len + 160;
            chunks += text_len + 96;

            for raw_line in &block.raw_lines {
                json += raw_line.len() + 8;
            }

            for line in &block.lines {
                json += line.text.len() + 24;
                chunks += line.text.len() + 24;
                if let Some(value) = line.math_kind.as_deref() {
                    json += value.len() + 16;
                    chunks += value.len() + 16;
                }
                if let Some(value) = line.math_tex.as_deref() {
                    json += value.len() + 16;
                    chunks += value.len() + 16;
                }
                for span in &line.spans {
                    let span_bytes = span.text.len() + 32;
                    json += span_bytes;
                    chunks += span_bytes;
                    markdown += span.text.len() + 4;
                }
            }

            if let Some(grid) = block.table_grid.as_ref() {
                for row in grid {
                    markdown += estimate_table_row_capacity(row, row.len()) + 1;
                    for cell in row {
                        let cell_bytes = cell.len() + 8;
                        json += cell_bytes;
                        chunks += cell_bytes;
                    }
                }
            }
        }
    }

    (markdown, json, chunks)
}

pub fn build_document_profile_from_structured_records(
    pages: &[StructuredPageRecord],
    body_sizes: &[f64],
    max_heading_levels: usize,
) -> (f64, Vec<f64>) {
    let mut font_sizes: std::collections::HashMap<i32, usize> = std::collections::HashMap::new();
    for page in pages {
        for block in page {
            for (line, size) in block.raw_lines.iter().zip(block.line_sizes.iter()) {
                let line = line.trim();
                if line.is_empty() || *size <= 0.0 {
                    continue;
                }
                let rounded = size.round() as i32;
                let entry = font_sizes.entry(rounded).or_insert(0usize);
                *entry += line.chars().count();
            }
        }
    }

    let fallback_sizes: Vec<f64> = body_sizes
        .iter()
        .copied()
        .filter(|size| *size > 0.0)
        .collect();
    let fallback_body = if fallback_sizes.is_empty() {
        11.0
    } else {
        let mut sorted = fallback_sizes;
        sorted.sort_by(|a, b| a.total_cmp(b));
        let mid = sorted.len() / 2;
        if sorted.len() % 2 == 1 {
            sorted[mid]
        } else {
            0.5 * (sorted[mid - 1] + sorted[mid])
        }
    };

    if font_sizes.is_empty() {
        return (fallback_body, Vec::new());
    }

    let dominant_size = font_sizes
        .iter()
        .max_by(|(left_size, left_weight), (right_size, right_weight)| {
            left_weight
                .cmp(right_weight)
                .then_with(|| left_size.cmp(right_size))
        })
        .map(|(size, _)| *size)
        .unwrap_or(fallback_body.round() as i32);

    let body_size = fallback_body.round().max(dominant_size as f64);
    let mut heading_sizes: Vec<f64> = font_sizes
        .keys()
        .filter(|size| (**size as f64) > body_size)
        .map(|size| *size as f64)
        .collect();
    heading_sizes.sort_by(|a, b| b.total_cmp(a));
    heading_sizes.truncate(max_heading_levels);

    (body_size, heading_sizes)
}

#[cfg(test)]
mod capacity_tests {
    use super::{
        build_document_profile_from_structured_records, estimate_document_output_capacities_records,
    };
    use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredSpanRecord};

    #[test]
    fn capacity_estimation_counts_text_and_table_content() {
        let pages = vec![vec![StructuredBlockRecord {
            index: 0,
            text: "Heading".to_string(),
            raw_lines: vec!["Heading".to_string()],
            line_sizes: vec![14.0],
            lines: vec![StructuredLineRecord {
                text: "Heading".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "Heading".to_string(),
                    size: 14.0,
                    bold: true,
                    italic: false,
                    is_monospace: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            }],
            bbox: None,
            table_grid: Some(vec![vec!["A".to_string(), "B".to_string()]]),
            table_type: Some("grid".to_string()),
            table_score: 0.95,
            semantic_role: None,
        }]];

        let (markdown, json, chunks) = estimate_document_output_capacities_records(&pages);
        assert!(markdown > 64);
        assert!(json > 256);
        assert!(chunks > 64);
    }

    #[test]
    fn profile_builder_picks_body_and_heading_sizes() {
        let pages = vec![vec![
            StructuredBlockRecord {
                index: 0,
                text: "Body".to_string(),
                raw_lines: vec!["Body".to_string()],
                line_sizes: vec![11.0],
                lines: Vec::new(),
                bbox: None,
                table_grid: None,
                table_type: None,
                table_score: 0.0,
                semantic_role: None,
            },
            StructuredBlockRecord {
                index: 1,
                text: "Heading".to_string(),
                raw_lines: vec!["Heading".to_string()],
                line_sizes: vec![18.0],
                lines: Vec::new(),
                bbox: None,
                table_grid: None,
                table_type: None,
                table_score: 0.0,
                semantic_role: None,
            },
        ]];

        let (body, headings) = build_document_profile_from_structured_records(&pages, &[11.0], 3);
        assert_eq!(body, 18.0);
        assert!(headings.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::{
        AuditSeverity, AuditWarning, DocumentAudit, PageAudit, PageRoutingKindOut,
        PageRoutingProfileOut, StructuredBlockOut, StructuredDocumentOut, StructuredLineOut,
        StructuredMetadataOut, StructuredOutlineEntryOut, StructuredPageOut, StructuredSpanOut,
        TextSpacingAudit,
    };
    use serde_json::Value;

    #[test]
    fn export_structured_document_writes_json_and_chunks() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: None,
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Hello".to_string(),
                blocks: vec![StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "paragraph".to_string(),
                    text: "Hello".to_string(),
                    lines: vec![StructuredLineOut {
                        text: "Hello".to_string(),
                        spans: vec![StructuredSpanOut {
                            text: "Hello".to_string(),
                            size: 11.0,
                            bold: false,
                            italic: false,
                            bbox: None,
                        }],
                        math_kind: None,
                        math_tex: None,
                    }],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: None,
                    section_title: None,
                    section_level: None,
                    semantic_role: Some("body".to_string()),
                    heading_source: None,
                    region: None,
                }],
            }],
        };

        let (json_text, chunks_text) = export_structured_document(&document).expect("export");
        let json_value: Value = serde_json::from_str(&json_text).expect("json value");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
        assert_eq!(
            json_value["schema_version"].as_str(),
            Some(STRUCTURED_DOCUMENT_SCHEMA_VERSION)
        );
        assert_eq!(json_value["metadata"]["page_count"].as_u64(), Some(1));
        assert!(json_value["pages"][0]["blocks"].is_array());
        assert_eq!(
            json_value["pages"][0]["blocks"][0]["semantic_role"].as_str(),
            Some("body")
        );
        assert_eq!(
            chunk_value["schema_version"].as_str(),
            Some(AI_CHUNKS_SCHEMA_VERSION)
        );
        assert_eq!(chunk_value["chunk_count"].as_u64(), Some(1));
        assert_eq!(
            chunk_value["chunks"][0]["block_ids"][0].as_str(),
            Some("p1-b1")
        );
    }

    #[test]
    fn export_structured_document_ai_rag_mode_compacts_payload() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: Some(DocumentAudit {
                    confidence: 0.91,
                    readiness_score: 0.0,
                    furniture_blocks: 0,
                    pages_requiring_attention: vec![],
                    suspicious_encoding: false,
                    suspicious_reading_order: false,
                    suspicious_tables: false,
                    suspicious_math: false,
                    ocr_recommended: false,
                    warnings: vec![AuditWarning {
                        code: "heading_recovered".to_string(),
                        severity: AuditSeverity::Info,
                        message: "Recovered heading context.".to_string(),
                        page: Some(1),
                    }],
                    recommendations: vec![],
                    pages: vec![],
                    page_router: None,
                    table_honesty: None,
                    outline_applied: false,
                    struct_tree_used: false,
                    text_coverage: None,
                }),
                document_routing: None,
                table_of_contents: vec![StructuredOutlineEntryOut {
                    id: "p1-b1".to_string(),
                    title: "Chapter 1".to_string(),
                    heading_level: 1,
                    page: 1,
                    block: 1,
                    bbox: None,
                }],
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Chapter 1\n\nHello world".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: "heading".to_string(),
                        text: "Chapter 1".to_string(),
                        lines: vec![],
                        heading_level: Some(1),
                        heading_line_count: 1,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Chapter 1".to_string()]),
                        section_title: Some("Chapter 1".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: None,
                        region: None,
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: "paragraph".to_string(),
                        text: "Hello world".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Chapter 1".to_string()]),
                        section_title: Some("Chapter 1".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: None,
                        region: None,
                    },
                ],
            }],
        };

        let (json_text, chunks_text) =
            export_structured_document_with_chunk_options(&document, 4096, 700, true)
                .expect("export");
        let json_value: Value = serde_json::from_str(&json_text).expect("json value");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
        assert_eq!(
            json_value["metadata"]["table_of_contents"][0]["title"].as_str(),
            Some("Chapter 1")
        );
        assert_eq!(
            chunk_value["schema_version"].as_str(),
            Some(AI_RAG_SCHEMA_VERSION)
        );
        assert_eq!(chunk_value["document_type"].as_str(), Some("ai_rag_chunks"));
        assert_eq!(chunk_value["source"]["page_count"].as_u64(), Some(1));
        assert_eq!(
            chunk_value["source"]["processing_state"].as_str(),
            Some("ready_for_rag")
        );
        assert_eq!(
            chunk_value["chunks"][0]["context"].as_str(),
            Some("Section: Chapter 1")
        );
        assert_eq!(
            chunk_value["chunks"][0]["block_ids"][0].as_str(),
            Some("p1-b1")
        );
        assert_eq!(
            chunk_value["chunks"][0]["block_ids"][1].as_str(),
            Some("p1-b2")
        );
        assert_eq!(
            chunk_value["chunks"][0]["answer_text"].as_str(),
            Some("Hello world")
        );
        assert_eq!(
            chunk_value["chunks"][0]["dense_text"].as_str(),
            Some("Section: Chapter 1\n\nHello world")
        );
        assert!(chunk_value["chunks"][0].get("markdown").is_none());
        assert!(
            chunk_value["chunks"][0]["answer_token_estimate"]
                .as_u64()
                .is_some()
        );
        assert!(
            chunk_value["chunks"][0]["dense_token_estimate"]
                .as_u64()
                .is_some()
        );
    }

    #[test]
    fn export_structured_document_ai_rag_marks_ocr_only_payload() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: Some(DocumentAudit {
                    confidence: 0.31,
                    readiness_score: 0.0,
                    furniture_blocks: 0,
                    pages_requiring_attention: vec![1],
                    suspicious_encoding: false,
                    suspicious_reading_order: false,
                    suspicious_tables: false,
                    suspicious_math: false,
                    ocr_recommended: true,
                    warnings: vec![
                        AuditWarning {
                            code: "document_ocr_recommended".to_string(),
                            severity: AuditSeverity::Critical,
                            message: "OCR recommended.".to_string(),
                            page: None,
                        },
                        AuditWarning {
                            code: "needs_ocr".to_string(),
                            severity: AuditSeverity::Critical,
                            message: "Needs OCR fallback.".to_string(),
                            page: None,
                        },
                    ],
                    recommendations: vec!["Route through OCR before indexing.".to_string()],
                    pages: vec![PageAudit {
                        page: 1,
                        confidence: 0.31,
                        text_chars: 0,
                        text_density: 0.0,
                        alpha_ratio: 0.0,
                        whitespace_ratio: 1.0,
                        suspicious_encoding: false,
                        suspicious_reading_order: false,
                        suspicious_tables: false,
                        suspicious_math: false,
                        suspicious_columns: false,
                        needs_ocr: true,
                        spacing: TextSpacingAudit::default(),
                        classifier: oximd_core::PageClassifierSignals::default(),
                        warnings: Vec::new(),
                        recommendations: Vec::new(),
                    }],
                    page_router: None,
                    table_honesty: None,
                    outline_applied: false,
                    struct_tree_used: false,
                    text_coverage: None,
                }),
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: String::new(),
                blocks: Vec::new(),
            }],
        };

        let (_json_text, chunks_text) =
            export_structured_document_with_chunk_options(&document, 4096, 700, true)
                .expect("export");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");

        assert_eq!(chunk_value["chunk_count"].as_u64(), Some(0));
        assert_eq!(
            chunk_value["source"]["processing_state"].as_str(),
            Some("needs_ocr")
        );
        assert!(
            chunk_value["source"]["warnings"]
                .as_array()
                .expect("warnings")
                .iter()
                .any(|code| code.as_str() == Some("needs_ocr"))
        );
        assert!(
            chunk_value["source"]["recommended_next_steps"]
                .as_array()
                .expect("steps")
                .iter()
                .any(|step| step.as_str().unwrap_or_default().contains("OCR or route"))
        );
    }

    #[test]
    fn export_structured_document_includes_audit_metadata() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "auto".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: Some(DocumentAudit {
                    confidence: 0.73,
                    readiness_score: 0.0,
                    furniture_blocks: 0,
                    pages_requiring_attention: vec![1],
                    suspicious_encoding: true,
                    suspicious_reading_order: false,
                    suspicious_tables: true,
                    suspicious_math: true,
                    ocr_recommended: false,
                    warnings: vec![AuditWarning {
                        code: "encoding_suspect".to_string(),
                        severity: AuditSeverity::Warning,
                        message: "Encoding looks damaged.".to_string(),
                        page: Some(1),
                    }],
                    recommendations: vec!["Review page 1.".to_string()],
                    pages: vec![PageAudit {
                        page: 1,
                        confidence: 0.73,
                        text_chars: 24,
                        text_density: 2.18,
                        alpha_ratio: 0.82,
                        whitespace_ratio: 0.18,
                        suspicious_encoding: true,
                        suspicious_reading_order: false,
                        suspicious_tables: true,
                        suspicious_math: true,
                        suspicious_columns: false,
                        needs_ocr: false,
                        spacing: TextSpacingAudit::default(),
                        classifier: oximd_core::PageClassifierSignals::default(),
                        warnings: vec![AuditWarning {
                            code: "table_signal".to_string(),
                            severity: AuditSeverity::Info,
                            message: "Possible table".to_string(),
                            page: Some(1),
                        }],
                        recommendations: vec!["Inspect structured output.".to_string()],
                    }],
                    page_router: None,
                    table_honesty: None,
                    outline_applied: false,
                    struct_tree_used: false,
                    text_coverage: None,
                }),
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: vec![PageRoutingProfileOut {
                    page: 1,
                    kind: PageRoutingKindOut::NativeText,
                    garbled_text: false,
                    multi_column: false,
                    table_heavy: true,
                    code_heavy: false,
                    likely_needs_ocr: false,
                }],
                page_router: None,
            },
            pages: vec![],
        };

        let (json_text, _chunks_text) = export_structured_document(&document).expect("export");
        assert!(json_text.contains("\"audit\":{"));
        assert!(json_text.contains("\"page_routing\":["));
        assert!(json_text.contains("\"confidence\":0.73"));
        assert!(json_text.contains("\"pages_requiring_attention\":[1]"));
        assert!(json_text.contains("\"suspicious_math\":true"));
        assert!(json_text.contains("\"spacing\":{"));
        assert!(json_text.contains("\"encoding_suspect\""));
        assert!(json_text.contains("\"Inspect structured output.\""));
    }

    #[test]
    fn export_structured_document_groups_semantic_chunks() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: Some(DocumentAudit {
                    confidence: 0.88,
                    readiness_score: 0.0,
                    furniture_blocks: 0,
                    pages_requiring_attention: vec![],
                    suspicious_encoding: false,
                    suspicious_reading_order: false,
                    suspicious_tables: false,
                    suspicious_math: false,
                    ocr_recommended: false,
                    warnings: vec![],
                    recommendations: vec![],
                    pages: vec![PageAudit {
                        page: 1,
                        confidence: 0.88,
                        text_chars: 42,
                        text_density: 3.0,
                        alpha_ratio: 0.9,
                        whitespace_ratio: 0.1,
                        suspicious_encoding: false,
                        suspicious_reading_order: false,
                        suspicious_tables: false,
                        suspicious_math: false,
                        suspicious_columns: false,
                        needs_ocr: false,
                        spacing: TextSpacingAudit::default(),
                        classifier: oximd_core::PageClassifierSignals::default(),
                        warnings: vec![AuditWarning {
                            code: "table_signal".to_string(),
                            severity: AuditSeverity::Info,
                            message: "Possible table".to_string(),
                            page: Some(1),
                        }],
                        recommendations: vec![],
                    }],
                    page_router: None,
                    table_honesty: None,
                    outline_applied: false,
                    struct_tree_used: false,
                    text_coverage: None,
                }),
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Chapter 1\n\nHello world".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: "heading".to_string(),
                        text: "Chapter 1".to_string(),
                        lines: vec![StructuredLineOut {
                            text: "Chapter 1".to_string(),
                            spans: vec![StructuredSpanOut {
                                text: "Chapter 1".to_string(),
                                size: 16.0,
                                bold: true,
                                italic: false,
                                bbox: None,
                            }],
                            math_kind: None,
                            math_tex: None,
                        }],
                        heading_level: Some(1),
                        heading_line_count: 1,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Chapter 1".to_string()]),
                        section_title: Some("Chapter 1".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: None,
                        region: None,
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: "paragraph".to_string(),
                        text: "Hello world".to_string(),
                        lines: vec![StructuredLineOut {
                            text: "Hello world".to_string(),
                            spans: vec![StructuredSpanOut {
                                text: "Hello world".to_string(),
                                size: 11.0,
                                bold: false,
                                italic: false,
                                bbox: None,
                            }],
                            math_kind: None,
                            math_tex: None,
                        }],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Chapter 1".to_string()]),
                        section_title: Some("Chapter 1".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: None,
                        region: None,
                    },
                    StructuredBlockOut {
                        id: "p1-b3".to_string(),
                        page: 1,
                        block: 3,
                        kind: "paragraph".to_string(),
                        text: "Name Value".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: Some(StructuredTableOut {
                            grid: vec![
                                vec!["Name".to_string(), "Value".to_string()],
                                vec!["Latency".to_string(), "Fast".to_string()],
                            ],
                            table_type: Some("table".to_string()),
                            score: 0.93,
                        }),
                        section_path: Some(vec!["Chapter 1".to_string()]),
                        section_title: Some("Chapter 1".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: None,
                        region: None,
                    },
                ],
            }],
        };

        let (_json_text, chunks_text) = export_structured_document(&document).expect("export");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
        let chunks = chunk_value["chunks"].as_array().expect("chunks array");
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0]["kind"].as_str(), Some("section_text"));
        assert_eq!(chunks[0]["heading_path"][0].as_str(), Some("Chapter 1"));
        assert_eq!(
            chunks[0]["block_ids"].as_array().map(|ids| ids.len()),
            Some(2)
        );
        assert_eq!(chunks[1]["kind"].as_str(), Some("table"));
        assert_eq!(chunks[1]["warnings"][0].as_str(), Some("table_signal"));
        assert!(chunk_value["chunk_quality"].is_object());
        assert_eq!(
            chunk_value["chunk_quality"]["table_intact"].as_bool(),
            Some(true)
        );
        assert!(
            chunk_value["chunk_quality"]["size_compliance"]
                .as_f64()
                .is_some()
        );
    }

    #[test]
    fn table_chunk_split_repeats_header_and_reports_quality() {
        let mut grid = vec![vec!["ColA".to_string(), "ColB".to_string()]];
        for i in 0..40 {
            grid.push(vec![format!("row{i}"), format!("val{i}")]);
        }
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: None,
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "table".to_string(),
                blocks: vec![StructuredBlockOut {
                    id: "p1-t1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "table".to_string(),
                    text: "table".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: Some(StructuredTableOut {
                        grid,
                        table_type: Some("table".to_string()),
                        score: 0.95,
                    }),
                    section_path: None,
                    section_title: None,
                    section_level: None,
                    semantic_role: Some("body".to_string()),
                    heading_source: None,
                    region: Some("body".to_string()),
                }],
            }],
        };
        let (_json, chunks_text) =
            export_structured_document_with_chunk_options(&document, 180, 40, false)
                .expect("export");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk json");
        let chunks = chunk_value["chunks"].as_array().expect("chunks");
        assert!(chunks.len() >= 2);
        for chunk in chunks {
            assert_eq!(chunk["kind"].as_str(), Some("table"));
            let md = chunk["markdown"].as_str().unwrap_or("");
            assert!(md.contains("| ColA | ColB |") || md.starts_with("| ColA"));
        }
        assert_eq!(
            chunk_value["chunk_quality"]["table_intact"].as_bool(),
            Some(true)
        );
        assert!(
            chunk_value["chunk_quality"]["table_chunk_count"]
                .as_u64()
                .unwrap_or(0)
                >= 2
        );
    }

    #[test]
    fn absorb_undersized_section_text_into_neighbors() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: None,
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Short.\n\nLong body text that should absorb the short neighbor chunk into a healthier size.".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: "paragraph".to_string(),
                        text: "Short.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["A".to_string()]),
                        section_title: Some("A".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("body".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: "paragraph".to_string(),
                        text: "Long body text that should absorb the short neighbor chunk into a healthier size. Repeat enough tokens for a meaningful section body after absorption of the tiny sibling.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["B".to_string()]),
                        section_title: Some("B".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("body".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                ],
            }],
        };
        let (_json, chunks_text) =
            export_structured_document_with_chunk_controls(&document, 3200, 700, false, true)
                .expect("export");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("json");
        let chunks = chunk_value["chunks"].as_array().expect("chunks");
        assert_eq!(chunks.len(), 1);
        let text = chunks[0]["full_text"].as_str().unwrap_or("");
        assert!(text.contains("Short."));
        assert!(text.contains("Long body text"));
    }

    #[test]
    fn fold_caption_and_micro_code_into_neighbors() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: None,
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Body prose for the section that should host satellites.".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: "paragraph".to_string(),
                        text: "Body prose for the section that should host satellites and remain a healthy chunk after folding nearby caption and tiny code stubs into it for retrieval quality.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Host".to_string()]),
                        section_title: Some("Host".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("body".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: "caption".to_string(),
                        text: "Figure 1. Tiny caption".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Host".to_string()]),
                        section_title: Some("Host".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("caption".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b3".to_string(),
                        page: 1,
                        block: 3,
                        kind: "code".to_string(),
                        text: "ssh".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Host".to_string()]),
                        section_title: Some("Host".to_string()),
                        section_level: Some(1),
                        semantic_role: Some("code".to_string()),
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                ],
            }],
        };
        let (_json, chunks_text) =
            export_structured_document_with_chunk_controls(&document, 3200, 700, false, true)
                .expect("export");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("json");
        let chunks = chunk_value["chunks"].as_array().expect("chunks");
        assert_eq!(chunks.len(), 1);
        let text = chunks[0]["full_text"].as_str().unwrap_or("");
        assert!(text.contains("Body prose"));
        assert!(text.contains("Figure 1"));
        assert!(text.contains("ssh"));
        assert!(
            chunk_value["chunk_quality"]["size_compliance"]
                .as_f64()
                .unwrap_or(0.0)
                >= 0.99
        );
    }

    #[test]
    fn export_structured_document_respects_token_budget() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: None,
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "One two three four\n\nFive six seven eight".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: "paragraph".to_string(),
                        text: "One two three four".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Section".to_string()]),
                        section_title: Some("Section".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: None,
                        region: None,
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: "paragraph".to_string(),
                        text: "Five six seven eight".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Section".to_string()]),
                        section_title: Some("Section".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: None,
                        region: None,
                    },
                ],
            }],
        };

        let (_json_text, chunks_text) =
            export_structured_document_with_chunk_config(&document, 4096, 4).expect("export");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
        let chunks = chunk_value["chunks"].as_array().expect("chunks array");
        assert!(chunks.len() >= 2);
        let block_ids: Vec<&str> = chunks
            .iter()
            .filter_map(|chunk| chunk["block_ids"][0].as_str())
            .collect();
        assert!(block_ids.contains(&"p1-b1"));
        assert!(block_ids.contains(&"p1-b2"));
        for chunk in chunks {
            let text = chunk["text"].as_str().expect("chunk text");
            assert!(text_within_chunk_budget(text, 4096, 4));
        }
    }

    #[test]
    fn export_structured_document_splits_single_oversized_block() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: None,
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Alpha beta gamma delta epsilon zeta eta theta iota kappa.".to_string(),
                blocks: vec![StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "paragraph".to_string(),
                    text: "Alpha beta gamma delta epsilon zeta eta theta iota kappa.".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: Some(vec!["Section".to_string()]),
                    section_title: Some("Section".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: None,
                }],
            }],
        };

        let (_json_text, chunks_text) =
            export_structured_document_with_chunk_config(&document, 18, 4).expect("export");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
        let chunks = chunk_value["chunks"].as_array().expect("chunks array");
        assert!(chunks.len() >= 2);
        for chunk in chunks {
            let text = chunk["text"].as_str().expect("chunk text");
            assert!(text_within_chunk_budget(text, 18, 4));
            assert_eq!(chunk["block_ids"][0].as_str(), Some("p1-b1"));
        }
    }

    #[test]
    fn export_structured_document_splits_large_tables_and_repeats_header() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: None,
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Metrics table".to_string(),
                blocks: vec![StructuredBlockOut {
                    id: "p1-b7".to_string(),
                    page: 1,
                    block: 7,
                    kind: "paragraph".to_string(),
                    text: "Metrics table".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: Some(StructuredTableOut {
                        grid: vec![
                            vec!["Metric".to_string(), "Value".to_string()],
                            vec!["Latency".to_string(), "Fast".to_string()],
                            vec!["Memory".to_string(), "Low".to_string()],
                        ],
                        table_type: Some("table".to_string()),
                        score: 0.97,
                    }),
                    section_path: Some(vec!["Benchmarks".to_string()]),
                    section_title: Some("Benchmarks".to_string()),
                    section_level: Some(1),
                    semantic_role: None,
                    heading_source: None,
                    region: None,
                }],
            }],
        };

        let (_json_text, chunks_text) =
            export_structured_document_with_chunk_config(&document, 4096, 6).expect("export");
        let chunk_value: Value = serde_json::from_str(&chunks_text).expect("chunk value");
        let chunks = chunk_value["chunks"].as_array().expect("chunks array");
        assert_eq!(chunks.len(), 2);
        for chunk in chunks {
            assert_eq!(chunk["kind"].as_str(), Some("table"));
            assert_eq!(chunk["block_ids"][0].as_str(), Some("p1-b7"));
            let markdown = chunk["markdown"].as_str().expect("chunk markdown");
            assert!(markdown.contains("| Metric | Value |"));
        }
    }

    #[test]
    fn merge_peers_combines_undersized_same_path_chunks() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: Some(DocumentAudit {
                    confidence: 0.9,
                    readiness_score: 0.88,
                    furniture_blocks: 0,
                    pages_requiring_attention: Vec::new(),
                    suspicious_encoding: false,
                    suspicious_reading_order: false,
                    suspicious_tables: false,
                    suspicious_math: false,
                    ocr_recommended: false,
                    warnings: Vec::new(),
                    recommendations: Vec::new(),
                    pages: Vec::new(),
                    page_router: None,
                    table_honesty: None,
                    outline_applied: false,
                    struct_tree_used: false,
                    text_coverage: None,
                }),
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "Alpha.\n\nBeta.".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: "paragraph".to_string(),
                        text: "Alpha.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: Some(vec![0.0, 0.0, 10.0, 10.0]),
                        table: None,
                        section_path: Some(vec!["Chapter".to_string()]),
                        section_title: Some("Chapter".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: Some("bookmark".to_string()),
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: "paragraph".to_string(),
                        text: "Beta.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: Some(vec![0.0, 20.0, 10.0, 30.0]),
                        table: None,
                        section_path: Some(vec!["Chapter".to_string()]),
                        section_title: Some("Chapter".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: Some("bookmark".to_string()),
                        region: Some("body".to_string()),
                    },
                ],
            }],
        };
        let (_json, chunks_text) =
            export_structured_document_with_chunk_controls(&document, 4096, 700, false, true)
                .expect("export");
        let value: Value = serde_json::from_str(&chunks_text).expect("json");
        assert_eq!(value["schema_version"].as_str(), Some("oximd.chunks.v2"));
        assert_eq!(value["chunk_count"].as_u64(), Some(1));
        assert_eq!(
            value["chunks"][0]["full_text"].as_str(),
            Some("Chapter\n\nAlpha.\n\nBeta.")
        );
        assert!(value["chunks"][0]["token_estimate"].as_u64().unwrap() > 0);
        assert_eq!(value["embed_gate"]["ready_to_embed"].as_bool(), Some(true));
        assert_eq!(
            value["embed_gate"]["refuse_to_embed"].as_bool(),
            Some(false)
        );
    }

    #[test]
    fn toc_residue_and_brief_contents_skipped_from_chunks() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: None,
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "BRIEF CONTENTS\n\nKeep me.".to_string(),
                blocks: vec![
                    StructuredBlockOut {
                        id: "p1-b1".to_string(),
                        page: 1,
                        block: 1,
                        kind: "paragraph".to_string(),
                        text: "BRIEF CONTENTS".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: None,
                        section_title: None,
                        section_level: None,
                        semantic_role: None,
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                    StructuredBlockOut {
                        id: "p1-b2".to_string(),
                        page: 1,
                        block: 2,
                        kind: "paragraph".to_string(),
                        text: "Keep me.".to_string(),
                        lines: vec![],
                        heading_level: None,
                        heading_line_count: 0,
                        bbox: None,
                        table: None,
                        section_path: Some(vec!["Body".to_string()]),
                        section_title: Some("Body".to_string()),
                        section_level: Some(1),
                        semantic_role: None,
                        heading_source: None,
                        region: Some("body".to_string()),
                    },
                ],
            }],
        };
        let (_json, chunks_text) = export_structured_document(&document).expect("export");
        let value: Value = serde_json::from_str(&chunks_text).expect("json");
        let chunks = value["chunks"].as_array().expect("chunks");
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0]["text"].as_str().unwrap().contains("Keep me."));
        assert!(!chunks_text.contains("BRIEF CONTENTS"));
    }

    #[test]
    fn embed_gate_refuses_zero_readiness_document() {
        let document = StructuredDocumentOut {
            metadata: StructuredMetadataOut {
                page_count: 1,
                header: None,
                footer: None,
                profile: "quality".to_string(),
                ocr_mode: "off".to_string(),
                ocr_backend: "auto".to_string(),
                preview_only: false,
                audit: Some(DocumentAudit {
                    confidence: 0.1,
                    readiness_score: 0.1,
                    furniture_blocks: 0,
                    pages_requiring_attention: vec![1],
                    suspicious_encoding: true,
                    suspicious_reading_order: false,
                    suspicious_tables: false,
                    suspicious_math: false,
                    ocr_recommended: true,
                    warnings: Vec::new(),
                    recommendations: Vec::new(),
                    pages: Vec::new(),
                    page_router: None,
                    table_honesty: None,
                    outline_applied: false,
                    struct_tree_used: false,
                    text_coverage: None,
                }),
                document_routing: None,
                table_of_contents: Vec::new(),
                page_routing: Vec::new(),
                page_router: None,
            },
            pages: vec![StructuredPageOut {
                page: 1,
                body_size: 11.0,
                text: "x".to_string(),
                blocks: vec![StructuredBlockOut {
                    id: "p1-b1".to_string(),
                    page: 1,
                    block: 1,
                    kind: "paragraph".to_string(),
                    text: "x".to_string(),
                    lines: vec![],
                    heading_level: None,
                    heading_line_count: 0,
                    bbox: None,
                    table: None,
                    section_path: None,
                    section_title: None,
                    section_level: None,
                    semantic_role: None,
                    heading_source: None,
                    region: Some("body".to_string()),
                }],
            }],
        };
        let (_json, chunks_text) = export_structured_document(&document).expect("export");
        let value: Value = serde_json::from_str(&chunks_text).expect("json");
        assert_eq!(value["embed_gate"]["refuse_to_embed"].as_bool(), Some(true));
        assert_eq!(value["embed_gate"]["ready_to_embed"].as_bool(), Some(false));
        let reasons = value["embed_gate"]["reason_codes"]
            .as_array()
            .expect("codes");
        assert!(
            reasons
                .iter()
                .any(|code| code.as_str() == Some("low_readiness"))
        );
    }
}
