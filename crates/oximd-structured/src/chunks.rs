mod rag_budget;

use std::collections::HashMap;

use oximd_core::{ChunkPageBox, bbox_union};

use super::*;

const MIN_PROSE_CHUNK_TOKENS: usize = 100;
const MIN_CODE_CHUNK_TOKENS: usize = 48;
const CHUNK_SEPARATOR: &str = "\n\n";

pub fn build_chunks(document: &StructuredDocumentOut, options: &ChunkOptions) -> ChunkExport {
    let budget = options.budget();
    let mut chunks = Vec::new();
    let mut run: Vec<BlockChunkPiece> = Vec::new();
    let mut open_table: Option<OpenTable> = None;
    let mut tables_intact = true;

    for block in document.pages.iter().flat_map(|page| &page.blocks) {
        if should_skip_chunk_block(block) {
            continue;
        }
        if let Some(table) = &block.table {
            flush_run(document, &mut run, budget, &mut chunks);
            let grid = match open_table.take().and_then(|open| open.header_for(block)) {
                Some(header) => with_header(&table.grid, header),
                None => table.grid.clone(),
            };
            let (table_chunks, intact) =
                build_table_chunks(document, block, &grid, budget, chunks.len());
            tables_intact &= intact;
            chunks.extend(table_chunks);
            open_table = OpenTable::after(block, grid);
            continue;
        }
        if block.kind != BlockKind::Footnote {
            open_table = None;
        }
        if block.kind == BlockKind::Code {
            flush_run(document, &mut run, budget, &mut chunks);
            chunks.push(build_code_chunk(document, block, chunks.len()));
            continue;
        }
        for piece in build_textual_chunk_pieces(block, budget) {
            if run.last().is_some_and(|last| !continues_run(last, &piece)) {
                flush_run(document, &mut run, budget, &mut chunks);
            }
            run.push(piece);
        }
    }
    flush_run(document, &mut run, budget, &mut chunks);
    chunks = carry_lone_headings(chunks, budget);

    if options.merge_peers {
        chunks = merge_peer_chunks(chunks, budget);
        for _ in 0..4 {
            let before = chunks.len();
            chunks = fold_small_chunks(chunks, budget, is_undersized_prose_chunk, |host| {
                host.kind == ChunkKind::SectionText
            });
            chunks = fold_small_chunks(chunks, budget, is_foldable_satellite, is_fold_host);
            if chunks.len() >= before {
                break;
            }
        }
        chunks = merge_peer_chunks(chunks, budget);
        renumber_chunks(&mut chunks);
    }

    attach_sources(document, &mut chunks);
    if options.rag {
        return ChunkExport::Rag(Box::new(build_ai_rag_document(
            document,
            &chunks,
            options.max_tokens,
        )));
    }
    for chunk in &mut chunks {
        chunk.full_text = build_chunk_full_text(&chunk.heading_path, &chunk.text);
    }
    ChunkExport::Standard(Box::new(AiChunkDocumentOut {
        schema_version: AI_CHUNKS_SCHEMA_VERSION.to_string(),
        document_type: "ai_chunks".to_string(),
        metadata: document.metadata.clone(),
        chunk_count: chunks.len(),
        embed_gate: Some(build_embed_gate(document, chunks.len(), None)),
        chunk_quality: Some(build_chunk_quality(&chunks, budget, tables_intact)),
        chunks,
    }))
}

fn build_chunk_quality(
    chunks: &[AiChunkOut],
    budget: ChunkBudget,
    tables_intact: bool,
) -> ChunkQualityOut {
    let in_budget_count = chunks
        .iter()
        .filter(|chunk| within_size_budget(chunk, budget))
        .count();
    let table_chunks = chunks.iter().filter(|chunk| chunk.kind == ChunkKind::Table);
    let size_compliance = if chunks.is_empty() {
        1.0
    } else {
        in_budget_count as f64 / chunks.len() as f64
    };
    ChunkQualityOut {
        size_compliance,
        table_intact: tables_intact,
        chunk_count: chunks.len(),
        in_budget_count,
        table_chunk_count: table_chunks.count(),
    }
}

fn within_size_budget(chunk: &AiChunkOut, budget: ChunkBudget) -> bool {
    match chunk.kind {
        ChunkKind::Code | ChunkKind::Table | ChunkKind::Caption | ChunkKind::Footnote => {
            !chunk.full_text.trim().is_empty()
        }
        ChunkKind::SectionText | ChunkKind::List => {
            chunk.token_estimate >= MIN_PROSE_CHUNK_TOKENS
                && budget
                    .max_tokens()
                    .is_none_or(|max| chunk.token_estimate <= max)
        }
    }
}

const CONTINUED_TABLE_MIN_OVERLAP: f64 = 0.8;

struct OpenTable {
    header: Vec<String>,
    page: usize,
    span: (f64, f64),
    figure_columns: Vec<bool>,
}

impl OpenTable {
    fn after(block: &StructuredBlockOut, mut grid: Vec<Vec<String>>) -> Option<Self> {
        let span = horizontal_span(block)?;
        if grid.is_empty() {
            return None;
        }
        let header = grid.remove(0);
        let figure_columns = (0..header.len())
            .map(|column| {
                let cells: Vec<&str> = grid
                    .iter()
                    .filter_map(|row| row.get(column).map(|cell| cell.trim()))
                    .filter(|cell| !cell.is_empty())
                    .collect();
                cells.iter().filter(|cell| holds_a_figure(cell)).count() * 2 > cells.len()
            })
            .collect();
        Some(Self {
            header,
            page: block.page,
            span,
            figure_columns,
        })
    }

    fn header_for(self, block: &StructuredBlockOut) -> Option<Vec<String>> {
        let first = block.table.as_ref()?.grid.first()?;
        let aligned = horizontal_span(block).is_some_and(|(left, right)| {
            let overlap = right.min(self.span.1) - left.max(self.span.0);
            let wider = (right - left).max(self.span.1 - self.span.0);
            wider > 0.0 && overlap >= wider * CONTINUED_TABLE_MIN_OVERLAP
        });
        let opens_a_new_table = self.figure_columns.contains(&true) && self.reads_as_header(first);
        (block.page == self.page + 1
            && first.len() == self.header.len()
            && aligned
            && !opens_a_new_table
            && self.reads_as_header(&self.header))
        .then_some(self.header)
    }

    fn reads_as_header(&self, row: &[String]) -> bool {
        row.iter()
            .zip(&self.figure_columns)
            .filter(|(_, figures)| **figures)
            .all(|(cell, _)| !holds_a_figure(cell))
    }
}

fn horizontal_span(block: &StructuredBlockOut) -> Option<(f64, f64)> {
    match block.bbox.as_deref()? {
        &[left, _, right, _] if right > left => Some((left, right)),
        _ => None,
    }
}

fn holds_a_figure(cell: &str) -> bool {
    cell.chars().any(|ch| ch.is_ascii_digit())
}

fn with_header(grid: &[Vec<String>], header: Vec<String>) -> Vec<Vec<String>> {
    let normalized = |row: &[String]| -> Vec<String> {
        row.iter()
            .map(|cell| cell.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect()
    };
    if grid
        .first()
        .is_some_and(|first| normalized(first) == normalized(&header))
    {
        return grid.to_vec();
    }
    std::iter::once(header)
        .chain(grid.iter().cloned())
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RagReadiness {
    IncompleteSource,
    Ready,
    NeedsReview,
    LowReadiness,
    NeedsOcrReview,
    PartiallyNeedsOcr,
    NeedsOcr,
    Unusable,
}

impl RagReadiness {
    fn as_str(self) -> &'static str {
        match self {
            Self::IncompleteSource => "incomplete_source",
            Self::Ready => "ready_for_rag",
            Self::NeedsReview => "needs_review",
            Self::LowReadiness => "low_readiness",
            Self::NeedsOcrReview => "partial_needs_ocr_review",
            Self::PartiallyNeedsOcr => "partial_needs_ocr",
            Self::NeedsOcr => "needs_ocr",
            Self::Unusable => "unusable_for_rag",
        }
    }

    fn next_step(self) -> Option<&'static str> {
        match self {
            Self::IncompleteSource => Some("Obtain a complete EPUB before indexing this book."),
            Self::Ready => None,
            Self::NeedsReview => Some(
                "Review the extracted text before indexing; it scored below the ready threshold or was not audited.",
            ),
            Self::LowReadiness => Some(
                "Rerun with OCR or check the extracted text before indexing; it scored too low to embed.",
            ),
            Self::NeedsOcrReview => Some(
                "Check recognized text, especially code symbols, against the flagged pages before indexing.",
            ),
            Self::PartiallyNeedsOcr => Some(
                "Index only after reviewing the flagged pages or converting again with --ocr auto.",
            ),
            Self::NeedsOcr => {
                Some("Convert this PDF again with --ocr auto before indexing it for RAG.")
            }
            Self::Unusable => Some(
                "Review the structured JSON before indexing; no semantic chunks were produced.",
            ),
        }
    }
}

fn build_ai_rag_document(
    document: &StructuredDocumentOut,
    source_chunks: &[AiChunkOut],
    max_tokens: usize,
) -> AiRagDocumentOut {
    let warnings: Vec<String> = document
        .metadata
        .audit
        .iter()
        .flat_map(|audit| &audit.warnings)
        .map(|warning| warning.code.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let chunks = rag_budget::rag_chunks(source_chunks, max_tokens);
    let readiness = rag_readiness(document, &warnings, chunks.len());
    let embed_gate = build_embed_gate(document, chunks.len(), Some(readiness));

    AiRagDocumentOut {
        schema_version: AI_RAG_SCHEMA_VERSION.to_string(),
        document_type: "ai_rag_chunks".to_string(),
        source: AiRagSourceOut {
            page_count: document.metadata.page_count,
            tokenizer: Some(rag_budget::ENCODING.to_string()),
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
            processing_state: Some(readiness.as_str().to_string()),
            recommended_next_steps: document
                .metadata
                .audit
                .as_ref()
                .and_then(|audit| audit.no_text_notice())
                .or_else(|| readiness.next_step())
                .map(str::to_string)
                .into_iter()
                .collect(),
            refuse_to_embed: Some(embed_gate.refuse_to_embed),
            embed_gate: Some(embed_gate),
        },
        chunk_count: chunks.len(),
        chunks,
    }
}

fn rag_readiness(
    document: &StructuredDocumentOut,
    warning_codes: &[String],
    chunk_count: usize,
) -> RagReadiness {
    let audit = document.metadata.audit.as_ref();
    let has_warning = |code: &str| warning_codes.iter().any(|warning| warning == code);
    if has_warning(oximd_core::EPUB_MISSING_CHAPTER) {
        return RagReadiness::IncompleteSource;
    }
    let needs_ocr = has_warning("needs_ocr");
    let ocr_recommended = has_warning("document_ocr_recommended")
        || has_warning("ocr_recommended")
        || audit.is_some_and(|audit| audit.ocr_recommended);
    let audit_text_chars: usize = audit.map_or(0, |audit| {
        audit.pages.iter().map(|page| page.text_chars).sum()
    });
    let page_text_chars: usize = document
        .pages
        .iter()
        .map(|page| page.text.chars().count())
        .sum();
    let page_count = document
        .metadata
        .page_count
        .max(document.pages.len())
        .max(audit.map_or(0, |audit| audit.pages.len()));
    let ocr_page_count = audit.map_or(0, |audit| {
        audit.pages.iter().filter(|page| page.needs_ocr).count()
    });
    let mostly_needs_ocr = page_count > 0 && ocr_page_count * 2 >= page_count;
    let too_little_text = audit_text_chars.max(page_text_chars) < 800;

    if chunk_count == 0 {
        if has_warning(oximd_core::NO_TEXT_EXTRACTED) && !ocr_recommended {
            return RagReadiness::Unusable;
        }
        return if needs_ocr || ocr_recommended || mostly_needs_ocr || too_little_text {
            RagReadiness::NeedsOcr
        } else {
            RagReadiness::Unusable
        };
    }
    if needs_ocr || (ocr_recommended && (mostly_needs_ocr || too_little_text)) {
        return RagReadiness::PartiallyNeedsOcr;
    }
    if ocr_recommended {
        return RagReadiness::NeedsOcrReview;
    }
    match audited_readiness(document) {
        Some(score) if score < EMBED_REFUSE_THRESHOLD => RagReadiness::LowReadiness,
        _ if has_warning(oximd_core::OCR_CODE_REVIEW)
            || has_warning(oximd_core::IMAGE_TABLE_UNREAD) =>
        {
            RagReadiness::NeedsOcrReview
        }
        Some(score) if score >= EMBED_READY_THRESHOLD => RagReadiness::Ready,
        _ => RagReadiness::NeedsReview,
    }
}

fn audited_readiness(document: &StructuredDocumentOut) -> Option<f64> {
    document.metadata.audit.as_ref().map(|audit| {
        if audit.has_missing_chapter() {
            0.0
        } else if audit.readiness_score > 0.0 {
            audit.readiness_score
        } else {
            audit.confidence
        }
    })
}

fn continues_run(last: &BlockChunkPiece, next: &BlockChunkPiece) -> bool {
    last.heading_path == next.heading_path
        && last.kind == next.kind
        && next.block.page <= last.block.page + 1
}

fn flush_run(
    document: &StructuredDocumentOut,
    run: &mut Vec<BlockChunkPiece>,
    budget: ChunkBudget,
    chunks: &mut Vec<AiChunkOut>,
) {
    let mut groups = pack_run(std::mem::take(run), budget);
    balance_last_group(&mut groups, budget);
    for group in groups {
        let first = &group[0];
        let mut builder =
            ChunkBuilder::new(first.kind, first.heading_path.clone(), first.block.page);
        for piece in &group {
            builder.push_piece(piece);
        }
        chunks.push(finalize_chunk(document, builder, chunks.len()));
    }
}

fn pack_run(run: Vec<BlockChunkPiece<'_>>, budget: ChunkBudget) -> Vec<Vec<BlockChunkPiece<'_>>> {
    let mut groups: Vec<Vec<BlockChunkPiece>> = Vec::new();
    let mut size = TextSize::default();
    for piece in run {
        let piece_size = TextSize::of(&piece.text);
        match groups.last_mut() {
            Some(group) if budget.admits(size.joined(CHUNK_SEPARATOR, piece_size)) => {
                size = size.joined(CHUNK_SEPARATOR, piece_size);
                group.push(piece);
            }
            _ => {
                size = piece_size;
                groups.push(vec![piece]);
            }
        }
    }
    groups
}

fn balance_last_group(groups: &mut [Vec<BlockChunkPiece>], budget: ChunkBudget) {
    let [.., previous, last] = groups else {
        return;
    };
    while group_size(last).tokens() < MIN_PROSE_CHUNK_TOKENS && previous.len() > 1 {
        let moved = &previous[previous.len() - 1];
        let grown = TextSize::of(&moved.text).joined(CHUNK_SEPARATOR, group_size(last));
        let shrunk = group_size(&previous[..previous.len() - 1]);
        if !budget.admits(grown) || shrunk.tokens() < grown.tokens() {
            break;
        }
        let piece = previous.pop().expect("previous holds more than one piece");
        last.insert(0, piece);
    }
}

fn group_size(group: &[BlockChunkPiece]) -> TextSize {
    group.iter().fold(TextSize::default(), |size, piece| {
        size.joined(CHUNK_SEPARATOR, TextSize::of(&piece.text))
    })
}

fn chunk_id(index: usize) -> String {
    format!("chunk-{:04}", index + 1)
}

fn finalize_chunk(
    document: &StructuredDocumentOut,
    chunk: ChunkBuilder,
    index: usize,
) -> AiChunkOut {
    let (confidence, warnings, page_warnings) =
        chunk_audit(document, chunk.page_start, chunk.page_end);
    AiChunkOut {
        chunk_id: chunk_id(index),
        image_paths: Vec::new(),
        full_text: String::new(),
        heading_path: chunk.heading_path,
        page_start: chunk.page_start,
        page_end: chunk.page_end,
        block_ids: chunk.block_ids,
        kind: chunk.kind,
        text: chunk.text,
        markdown: chunk.markdown,
        token_estimate: chunk.size.tokens(),
        heading_source: chunk.heading_source,
        region: "body".to_string(),
        bbox: None,
        page_bboxes: Vec::new(),
        confidence,
        warnings,
        page_warnings,
    }
}

fn build_code_chunk(
    document: &StructuredDocumentOut,
    block: &StructuredBlockOut,
    index: usize,
) -> AiChunkOut {
    let text = block_text_for_chunk(block);
    let markdown = block_markdown_for_chunk(block);
    finalize_chunk(
        document,
        ChunkBuilder::whole_block(block, ChunkKind::Code, text, markdown),
        index,
    )
}

fn build_table_chunks(
    document: &StructuredDocumentOut,
    block: &StructuredBlockOut,
    grid: &[Vec<String>],
    budget: ChunkBudget,
    first_index: usize,
) -> (Vec<AiChunkOut>, bool) {
    let pieces = split_table_grid_for_budget(grid, budget);
    let intact = pieces.iter().all(|piece| piece.first() == grid.first());
    let chunks = pieces
        .into_iter()
        .enumerate()
        .map(|(offset, piece)| {
            let text = table_text_from_grid(&piece);
            let markdown = if budget.rag {
                String::new()
            } else {
                render_markdown_table(&piece).join("\n").trim().to_string()
            };
            finalize_chunk(
                document,
                ChunkBuilder::whole_block(block, ChunkKind::Table, text, markdown),
                first_index + offset,
            )
        })
        .collect();
    (chunks, intact)
}

fn should_skip_chunk_block(block: &StructuredBlockOut) -> bool {
    let furniture =
        block.kind == BlockKind::Furniture || block.region.as_deref() == Some("furniture");
    let empty = block.text.trim().is_empty()
        && block
            .table
            .as_ref()
            .is_none_or(|table| table.grid.is_empty());
    let contents_line =
        block.kind != BlockKind::Code && reads_as_contents_entries(block.text.trim());
    furniture || empty || contents_line
}

const MIN_LEADER_DOTS: usize = 4;
const MIN_LEADER_DOTS_AFTER_A_NUMBER: usize = 6;
const MAX_WORDS_PER_CONTENTS_ENTRY: usize = 14;
const MIN_ENTRIES_RUN_TOGETHER: usize = 3;

static LEADER_TO_PAGE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)((?:[.\x{2026}][ \x{a0}]*){2,})(?:\d{1,4}|[ivxlc]{1,7})\b([ \x{a0}]*$)?")
        .expect("valid contents leader regex")
});

fn reads_as_contents_entries(text: &str) -> bool {
    let mut entries = 0;
    let mut ends_a_line = false;
    for found in LEADER_TO_PAGE_RE.captures_iter(text) {
        let leader = &found[1];
        let dots: usize = leader
            .chars()
            .map(|ch| match ch {
                '.' => 1,
                '\u{2026}' => 3,
                _ => 0,
            })
            .sum();
        let before = text[..found.get(1).map_or(0, |leader| leader.start())].trim_end();
        let needed = if before.ends_with(|ch: char| ch.is_ascii_digit()) {
            MIN_LEADER_DOTS_AFTER_A_NUMBER
        } else {
            MIN_LEADER_DOTS
        };
        if dots >= needed {
            entries += 1;
            ends_a_line |= found.get(2).is_some();
        }
    }
    let words = text
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count();
    (ends_a_line || entries >= MIN_ENTRIES_RUN_TOGETHER)
        && words <= entries * MAX_WORDS_PER_CONTENTS_ENTRY
}

fn build_chunk_full_text(heading_path: &[String], text: &str) -> String {
    let text = text.trim();
    if heading_path.is_empty() {
        return text.to_string();
    }
    joined(&heading_path.join(" > "), text)
}

fn build_embed_gate(
    document: &StructuredDocumentOut,
    chunk_count: usize,
    readiness: Option<RagReadiness>,
) -> EmbedGateOut {
    let audited = audited_readiness(document);
    let readiness_score = audited.unwrap_or(0.0);
    let unusable = readiness == Some(RagReadiness::Unusable);
    let needs_ocr = matches!(
        readiness,
        Some(RagReadiness::NeedsOcr | RagReadiness::PartiallyNeedsOcr)
    );
    let audit = document.metadata.audit.as_ref();
    let review_code = audit.is_some_and(|audit| audit.has_ocr_code());
    let unread_table = audit.is_some_and(|audit| audit.has_unread_table());
    let low_readiness = readiness_score < EMBED_REFUSE_THRESHOLD;
    let reason_codes = [
        (
            audit.is_some_and(|a| a.has_missing_chapter()),
            oximd_core::EPUB_MISSING_CHAPTER,
        ),
        (chunk_count == 0, "zero_chunks"),
        (audited.is_none(), "no_audit"),
        (audited.is_some() && low_readiness, "low_readiness"),
        (
            !low_readiness && readiness_score < EMBED_READY_THRESHOLD,
            "below_ready_threshold",
        ),
        (unusable, "unusable"),
        (needs_ocr, "needs_ocr"),
        (review_code, oximd_core::OCR_CODE_REVIEW),
        (unread_table, oximd_core::IMAGE_TABLE_UNREAD),
        (
            !review_code && !unread_table && readiness == Some(RagReadiness::NeedsOcrReview),
            "needs_ocr_review",
        ),
    ]
    .into_iter()
    .filter(|(applies, _)| *applies)
    .map(|(_, code)| code.to_string())
    .collect();
    let refuse_to_embed = chunk_count == 0 || low_readiness || unusable;
    EmbedGateOut {
        readiness_score,
        ready_to_embed: !refuse_to_embed
            && !review_code
            && !unread_table
            && readiness_score >= EMBED_READY_THRESHOLD
            && readiness.is_none_or(|readiness| readiness == RagReadiness::Ready),
        refuse_to_embed,
        reason_codes,
    }
}

fn merge_peer_chunks(chunks: Vec<AiChunkOut>, budget: ChunkBudget) -> Vec<AiChunkOut> {
    let mut merged: Vec<AiChunkOut> = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        match merged.last_mut() {
            Some(previous)
                if previous.kind == chunk.kind
                    && previous.heading_path == chunk.heading_path
                    && previous.page_end + 1 >= chunk.page_start
                    && fits_together(previous, &chunk, budget) =>
            {
                absorb(previous, chunk, Side::After);
            }
            _ => merged.push(chunk),
        }
    }
    merged
}

fn fold_small_chunks(
    chunks: Vec<AiChunkOut>,
    budget: ChunkBudget,
    is_small: fn(&AiChunkOut) -> bool,
    is_host: fn(&AiChunkOut) -> bool,
) -> Vec<AiChunkOut> {
    let mut folded: Vec<AiChunkOut> = Vec::with_capacity(chunks.len());
    let mut pending = chunks.into_iter().peekable();
    while let Some(chunk) = pending.next() {
        if !is_small(&chunk) {
            folded.push(chunk);
            continue;
        }
        if let Some(mut next) = pending
            .next_if(|next| is_host(next) && hosts(next, &chunk) && can_fold(&chunk, next, budget))
        {
            absorb(&mut next, chunk, Side::Before);
            folded.push(next);
            continue;
        }
        match folded.last_mut() {
            Some(previous)
                if is_host(previous)
                    && hosts(previous, &chunk)
                    && can_fold(previous, &chunk, budget) =>
            {
                absorb(previous, chunk, Side::After);
            }
            _ => folded.push(chunk),
        }
    }
    folded
}

fn hosts(host: &AiChunkOut, guest: &AiChunkOut) -> bool {
    !(host.kind == ChunkKind::Code
        && matches!(guest.kind, ChunkKind::SectionText | ChunkKind::List))
}

fn carry_lone_headings(chunks: Vec<AiChunkOut>, budget: ChunkBudget) -> Vec<AiChunkOut> {
    let mut carried: Vec<AiChunkOut> = Vec::with_capacity(chunks.len());
    let mut pending: Option<AiChunkOut> = None;
    for mut chunk in chunks {
        let lone = holds_only_headings(&chunk);
        if let Some(previous) = pending.take() {
            if chunk.kind != ChunkKind::Table
                && previous.page_end + 2 >= chunk.page_start
                && fits_together(&previous, &chunk, budget)
            {
                absorb(&mut chunk, previous, Side::Before);
            } else {
                carried.push(previous);
            }
        }
        if lone {
            pending = Some(chunk);
        } else {
            carried.push(chunk);
        }
    }
    carried.extend(pending);
    carried
}

fn holds_only_headings(chunk: &AiChunkOut) -> bool {
    let mut parts = chunk
        .text
        .split(CHUNK_SEPARATOR)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .peekable();
    chunk.kind == ChunkKind::SectionText
        && parts.peek().is_some()
        && parts.all(|part| chunk.heading_path.iter().any(|heading| heading == part))
}

fn can_fold(first: &AiChunkOut, second: &AiChunkOut, budget: ChunkBudget) -> bool {
    first.page_end + 2 >= second.page_start
        && second.heading_path.starts_with(&first.heading_path)
        && fits_together(first, second, budget)
}

fn fits_together(first: &AiChunkOut, second: &AiChunkOut, budget: ChunkBudget) -> bool {
    if budget.rag
        && (first.kind == ChunkKind::Table
            || second.kind == ChunkKind::Table
            || (first.kind == ChunkKind::Code) != (second.kind == ChunkKind::Code))
    {
        return false;
    }
    budget.admits(TextSize::of(&first.text).joined(CHUNK_SEPARATOR, TextSize::of(&second.text)))
}

fn is_undersized_prose_chunk(chunk: &AiChunkOut) -> bool {
    matches!(chunk.kind, ChunkKind::SectionText | ChunkKind::List)
        && chunk.token_estimate < MIN_PROSE_CHUNK_TOKENS
}

fn is_foldable_satellite(chunk: &AiChunkOut) -> bool {
    match chunk.kind {
        ChunkKind::Caption | ChunkKind::Footnote => true,
        ChunkKind::Code => chunk.token_estimate < MIN_CODE_CHUNK_TOKENS,
        ChunkKind::SectionText | ChunkKind::List => is_undersized_prose_chunk(chunk),
        ChunkKind::Table => false,
    }
}

fn is_fold_host(chunk: &AiChunkOut) -> bool {
    matches!(
        chunk.kind,
        ChunkKind::SectionText | ChunkKind::List | ChunkKind::Code | ChunkKind::Caption
    )
}

#[derive(Clone, Copy)]
enum Side {
    Before,
    After,
}

fn absorb(host: &mut AiChunkOut, guest: AiChunkOut, guest_side: Side) {
    let host_ids = std::mem::take(&mut host.block_ids);
    match guest_side {
        Side::Before => {
            host.text = joined(&guest.text, &host.text);
            host.markdown = joined(&guest.markdown, &host.markdown);
            host.block_ids = concat_block_ids(guest.block_ids, host_ids);
        }
        Side::After => {
            push_joined(&mut host.text, &guest.text);
            push_joined(&mut host.markdown, &guest.markdown);
            host.block_ids = concat_block_ids(host_ids, guest.block_ids);
        }
    }
    host.page_start = host.page_start.min(guest.page_start);
    host.page_end = host.page_end.max(guest.page_end);
    host.token_estimate = estimate_token_count(&host.text);
    host.confidence = host.confidence.min(guest.confidence);
    for (current, additional) in [
        (&mut host.warnings, guest.warnings),
        (&mut host.page_warnings, guest.page_warnings),
    ] {
        for warning in additional {
            if !current.contains(&warning) {
                current.push(warning);
            }
        }
    }
    host.heading_source = stronger_heading_source(host.heading_source.take(), guest.heading_source);
}

fn joined(first: &str, second: &str) -> String {
    match (first.is_empty(), second.is_empty()) {
        (true, _) => second.to_string(),
        (_, true) => first.to_string(),
        _ => format!("{first}{CHUNK_SEPARATOR}{second}"),
    }
}

fn push_joined(target: &mut String, part: &str) {
    if part.is_empty() {
        return;
    }
    if !target.is_empty() {
        target.push_str(CHUNK_SEPARATOR);
    }
    target.push_str(part);
}

fn concat_block_ids(mut first: Vec<String>, second: Vec<String>) -> Vec<String> {
    for block_id in second {
        if !first.contains(&block_id) {
            first.push(block_id);
        }
    }
    first
}

fn heading_source_rank(source: &str) -> u8 {
    match source {
        "bookmark" => 3,
        "numbering" => 2,
        _ => 1,
    }
}

fn stronger_heading_source(current: Option<String>, candidate: Option<String>) -> Option<String> {
    match (current, candidate) {
        (Some(current), Some(candidate))
            if heading_source_rank(&candidate) > heading_source_rank(&current) =>
        {
            Some(candidate)
        }
        (Some(current), _) => Some(current),
        (None, candidate) => candidate,
    }
}

fn attach_sources(document: &StructuredDocumentOut, chunks: &mut [AiChunkOut]) {
    let mut images: HashMap<&str, Vec<&str>> = HashMap::new();
    for image in document.pages.iter().flat_map(|page| &page.images) {
        if let Some(caption) = image.caption_id.as_deref() {
            images.entry(caption).or_default().push(&image.path);
        }
    }
    let blocks: HashMap<_, _> = document
        .pages
        .iter()
        .flat_map(|page| &page.blocks)
        .map(|block| (block.id.as_str(), block))
        .collect();
    for chunk in chunks {
        let mut single = None;
        let mut table = chunk.kind == ChunkKind::Table;
        let mut math = false;
        for id in &chunk.block_ids {
            if let Some(paths) = images.get(id.as_str()) {
                for &path in paths {
                    if !chunk.image_paths.iter().any(|p| p == path) {
                        chunk.image_paths.push(path.to_owned());
                    }
                }
            }
            let Some(block) = blocks.get(id.as_str()) else {
                continue;
            };
            table |= block.table.is_some();
            if !math && block.kind != BlockKind::Code && !chunk.page_warnings.is_empty() {
                math = block.kind == BlockKind::Math
                    || block
                        .lines
                        .iter()
                        .any(|line| line.math_kind.is_some() || line.math_tex.is_some());
            }
            let Some(&[x0, y0, x1, y1]) = block.bbox.as_deref() else {
                continue;
            };
            let bbox = (x0, y0, x1, y1);
            if chunk.page_start == chunk.page_end {
                single = Some(single.map_or(bbox, |old| bbox_union(old, bbox)));
            } else {
                let page = block.page;
                match chunk.page_bboxes.binary_search_by_key(&page, |b| b.page) {
                    Ok(i) => {
                        let current = &mut chunk.page_bboxes[i].bbox;
                        *current = bbox_union(*current, bbox);
                    }
                    Err(i) => chunk.page_bboxes.insert(i, ChunkPageBox { page, bbox }),
                }
            }
        }
        chunk.bbox = single.map(|(a, b, c, d)| vec![a, b, c, d]);
        for code in chunk.page_warnings.extract_if(.., |code| {
            (table && code == "table_signal") || (math && code == "math_dense")
        }) {
            if !chunk.warnings.contains(&code) {
                chunk.warnings.push(code);
            }
        }
    }
}

fn renumber_chunks(chunks: &mut [AiChunkOut]) {
    for (index, chunk) in chunks.iter_mut().enumerate() {
        chunk.chunk_id = chunk_id(index);
    }
}

fn compact_section_path(path: &[String]) -> Vec<String> {
    let mut compact: Vec<String> = path
        .iter()
        .map(|title| title.trim())
        .filter(|title| !title.is_empty())
        .map(str::to_string)
        .collect();
    compact.dedup();
    compact
}

pub(super) fn block_group_kind(block: &StructuredBlockOut) -> ChunkKind {
    match block.kind {
        BlockKind::List => ChunkKind::List,
        BlockKind::Caption => ChunkKind::Caption,
        BlockKind::Footnote => ChunkKind::Footnote,
        _ => ChunkKind::SectionText,
    }
}

pub(super) fn block_heading_path(block: &StructuredBlockOut) -> Vec<String> {
    block.section_path.clone().unwrap_or_default()
}

pub(super) fn block_text_for_chunk(block: &StructuredBlockOut) -> String {
    if let Some(table) = block.table.as_ref() {
        return table_text_from_grid(&table.grid);
    }
    let text = if block.kind == BlockKind::Code {
        block.text.trim_matches(['\r', '\n'])
    } else {
        block.text.trim()
    };
    if !text.is_empty() {
        return text.to_string();
    }
    block
        .lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn table_text_from_grid(grid: &[Vec<String>]) -> String {
    grid.iter()
        .map(|row| row.join(" | "))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn block_markdown_for_chunk(block: &StructuredBlockOut) -> String {
    if let Some(table) = block.table.as_ref() {
        return render_markdown_table(&table.grid)
            .join("\n")
            .trim()
            .to_string();
    }
    let text = block_text_for_chunk(block);
    if text.is_empty() {
        return text;
    }
    match block.kind {
        BlockKind::Heading => {
            let level = block
                .heading_level
                .or(block.section_level)
                .unwrap_or(2)
                .clamp(1, 6);
            format!("{} {text}", "#".repeat(level))
        }
        BlockKind::Code => fenced_code(text.trim_end()),
        BlockKind::Caption => format!("*{}*", text.trim().trim_matches('*').trim()),
        _ => text,
    }
}

fn fenced_code(code: &str) -> String {
    let longest_backtick_run = code.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest_backtick_run.max(2) + 1);
    format!("{fence}\n{code}\n{fence}")
}

fn chunk_audit(
    document: &StructuredDocumentOut,
    page_start: usize,
    page_end: usize,
) -> (f64, Vec<String>, Vec<String>) {
    let Some(audit) = document.metadata.audit.as_ref() else {
        return (0.5, Vec::new(), Vec::new());
    };
    let start = audit.pages.partition_point(|page| page.page < page_start);
    let mut sum = 0.0;
    let mut count = 0usize;
    let mut codes = BTreeSet::new();
    let mut hints = BTreeSet::new();
    for page in audit.pages[start..]
        .iter()
        .take_while(|page| page.page <= page_end)
    {
        sum += page.confidence;
        count += 1;
        for warning in &page.warnings {
            if warning.severity == oximd_core::AuditSeverity::Info
                && matches!(
                    warning.code.as_str(),
                    "math_dense" | "table_signal" | "whitespace_sanity" | "navigation_omitted"
                )
            {
                hints.insert(&warning.code);
            } else {
                codes.insert(&warning.code);
            }
        }
    }
    let confidence = if count == 0 {
        audit.confidence
    } else {
        sum / count as f64
    };
    (
        confidence.clamp(0.05, 0.99),
        codes.into_iter().cloned().collect(),
        hints.into_iter().cloned().collect(),
    )
}

struct ChunkBuilder {
    kind: ChunkKind,
    heading_path: Vec<String>,
    page_start: usize,
    page_end: usize,
    block_ids: Vec<String>,
    text: String,
    markdown: String,
    size: TextSize,
    heading_source: Option<String>,
}

impl ChunkBuilder {
    fn new(kind: ChunkKind, heading_path: Vec<String>, page: usize) -> Self {
        Self {
            kind,
            heading_path,
            page_start: page,
            page_end: page,
            block_ids: Vec::new(),
            text: String::new(),
            markdown: String::new(),
            size: TextSize::default(),
            heading_source: None,
        }
    }

    fn whole_block(
        block: &StructuredBlockOut,
        kind: ChunkKind,
        text: String,
        markdown: String,
    ) -> Self {
        let mut chunk = Self::new(kind, block_heading_path(block), block.page);
        chunk.record_source(block);
        chunk.size = TextSize::of(&text);
        chunk.text = text;
        chunk.markdown = markdown;
        chunk.heading_source = block.heading_source.clone();
        chunk
    }

    fn record_source(&mut self, block: &StructuredBlockOut) {
        self.page_start = self.page_start.min(block.page);
        self.page_end = self.page_end.max(block.page);
        if !self.block_ids.contains(&block.id) {
            self.block_ids.push(block.id.clone());
        }
        for source in &block.continuation_sources {
            self.page_start = self.page_start.min(source.page);
            self.page_end = self.page_end.max(source.page);
            if !self.block_ids.contains(&source.block_id) {
                self.block_ids.push(source.block_id.clone());
            }
        }
    }

    fn push_piece(&mut self, piece: &BlockChunkPiece) {
        let block = piece.block;
        self.record_source(block);
        self.size = self.size.joined(CHUNK_SEPARATOR, TextSize::of(&piece.text));
        push_joined(&mut self.text, &piece.text);
        push_joined(&mut self.markdown, &piece.markdown);
        self.heading_source =
            stronger_heading_source(self.heading_source.take(), block.heading_source.clone());
    }
}

#[derive(Clone, Debug)]
pub(super) struct BlockChunkPiece<'a> {
    pub(super) block: &'a StructuredBlockOut,
    pub(super) kind: ChunkKind,
    pub(super) heading_path: Vec<String>,
    pub(super) text: String,
    pub(super) markdown: String,
}
