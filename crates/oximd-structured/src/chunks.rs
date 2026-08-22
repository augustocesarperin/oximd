use super::*;

const MIN_PROSE_CHUNK_TOKENS: usize = 100;
const MIN_CODE_CHUNK_TOKENS: usize = 48;
const CHUNK_SEPARATOR: &str = "\n\n";

pub(super) fn build_ai_chunk_document(
    document: &StructuredDocumentOut,
    options: &ChunkOptions,
) -> AiChunkDocumentOut {
    let budget = options.budget();
    let mut chunks = Vec::new();
    let mut run: Vec<BlockChunkPiece> = Vec::new();

    for block in document.pages.iter().flat_map(|page| &page.blocks) {
        if should_skip_chunk_block(block) {
            continue;
        }
        if block.table.is_some() {
            flush_run(document, &mut run, budget, &mut chunks);
            chunks.extend(build_table_chunks(document, block, budget, chunks.len()));
            continue;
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

    AiChunkDocumentOut {
        schema_version: AI_CHUNKS_SCHEMA_VERSION.to_string(),
        document_type: "ai_chunks".to_string(),
        metadata: document.metadata.clone(),
        chunk_count: chunks.len(),
        embed_gate: Some(build_embed_gate(document, chunks.len(), None)),
        chunk_quality: Some(build_chunk_quality(&chunks, budget)),
        chunks,
    }
}

fn build_chunk_quality(chunks: &[AiChunkOut], budget: ChunkBudget) -> ChunkQualityOut {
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
        table_intact: table_chunks.clone().all(table_chunk_keeps_header),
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

fn table_chunk_keeps_header(chunk: &AiChunkOut) -> bool {
    let mut lines = chunk
        .markdown
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    match (lines.next(), lines.next()) {
        (Some(header), Some(separator)) if header.starts_with('|') => separator.contains("---"),
        _ => true,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RagReadiness {
    Ready,
    NeedsOcrReview,
    PartiallyNeedsOcr,
    NeedsOcr,
    Unusable,
}

impl RagReadiness {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready_for_rag",
            Self::NeedsOcrReview => "partial_needs_ocr_review",
            Self::PartiallyNeedsOcr => "partial_needs_ocr",
            Self::NeedsOcr => "needs_ocr",
            Self::Unusable => "unusable_for_rag",
        }
    }

    fn next_step(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::NeedsOcrReview => {
                Some("Review the OCR-recommended pages before treating the RAG corpus as complete.")
            }
            Self::PartiallyNeedsOcr => {
                Some("Index only after reviewing the flagged pages or rerunning with OCR fallback.")
            }
            Self::NeedsOcr => Some(
                "Run OCR or route this PDF through an OCR converter before indexing it for RAG.",
            ),
            Self::Unusable => Some(
                "Review the structured JSON before indexing; no semantic chunks were produced.",
            ),
        }
    }
}

pub(super) fn build_ai_rag_document(
    document: &StructuredDocumentOut,
    chunk_document: &AiChunkDocumentOut,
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
    let chunks: Vec<AiRagChunkOut> = chunk_document
        .chunks
        .iter()
        .map(build_ai_rag_chunk)
        .collect();
    let readiness = rag_readiness(document, &warnings, chunks.len());
    let embed_gate = build_embed_gate(document, chunks.len(), Some(readiness));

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
            processing_state: Some(readiness.as_str().to_string()),
            recommended_next_steps: readiness
                .next_step()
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
    RagReadiness::Ready
}

fn build_ai_rag_chunk(chunk: &AiChunkOut) -> AiRagChunkOut {
    let section_path = compact_section_path(&chunk.heading_path);
    let context = build_ai_rag_context(chunk.kind, &section_path);
    let answer_text = clean_ai_rag_text(chunk.kind, &section_path, &chunk.text);
    let dense_text = build_ai_rag_dense_text(context.as_deref(), &answer_text);

    AiRagChunkOut {
        chunk_id: chunk.chunk_id.clone(),
        kind: chunk.kind,
        block_ids: chunk.block_ids.clone(),
        section_path,
        context,
        page_start: chunk.page_start,
        page_end: chunk.page_end,
        answer_token_estimate: estimate_token_count(&answer_text),
        dense_token_estimate: estimate_token_count(&dense_text),
        answer_text,
        dense_text,
        heading_source: chunk.heading_source.clone(),
        region: chunk.region.clone(),
        bbox: chunk.bbox.clone(),
        confidence: chunk.confidence,
        warnings: chunk.warnings.clone(),
    }
}

fn continues_run(last: &BlockChunkPiece, next: &BlockChunkPiece) -> bool {
    last.heading_path == next.heading_path && last.kind == next.kind && next.page <= last.page + 1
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
        let mut builder = ChunkBuilder::new(first.kind, first.heading_path.clone(), first.page);
        for piece in &group {
            builder.push_piece(piece);
        }
        chunks.push(finalize_chunk(document, builder, chunks.len()));
    }
}

fn pack_run(run: Vec<BlockChunkPiece>, budget: ChunkBudget) -> Vec<Vec<BlockChunkPiece>> {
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
    AiChunkOut {
        chunk_id: chunk_id(index),
        full_text: build_chunk_full_text(&chunk.heading_path, &chunk.text),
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
        bbox: chunk.bbox,
        confidence: chunk_confidence(document, chunk.page_start, chunk.page_end),
        warnings: chunk_warnings(document, chunk.page_start, chunk.page_end),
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
    budget: ChunkBudget,
    first_index: usize,
) -> Vec<AiChunkOut> {
    let Some(table) = block.table.as_ref() else {
        return Vec::new();
    };
    split_table_grid_for_budget(&table.grid, budget)
        .into_iter()
        .enumerate()
        .map(|(offset, grid)| {
            let text = table_text_from_grid(&grid);
            let markdown = render_markdown_table(&grid).join("\n").trim().to_string();
            finalize_chunk(
                document,
                ChunkBuilder::whole_block(block, ChunkKind::Table, text, markdown),
                first_index + offset,
            )
        })
        .collect()
}

fn should_skip_chunk_block(block: &StructuredBlockOut) -> bool {
    let furniture =
        block.kind == BlockKind::Furniture || block.region.as_deref() == Some("furniture");
    let empty = block.text.trim().is_empty()
        && block
            .table
            .as_ref()
            .is_none_or(|table| table.grid.is_empty());
    furniture || empty || looks_like_dot_leader_toc(block.text.trim())
}

fn looks_like_dot_leader_toc(text: &str) -> bool {
    let dots = text.matches('.').count();
    if dots < 4 || !text.chars().any(|ch| ch.is_ascii_digit()) {
        return false;
    }
    let letters = text.chars().filter(|ch| ch.is_alphabetic()).count();
    dots >= 8 || (letters > 0 && letters * 3 < text.len())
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
    let readiness_score = document.metadata.audit.as_ref().map_or(0.0, |audit| {
        if audit.readiness_score > 0.0 {
            audit.readiness_score
        } else {
            audit.confidence
        }
    });
    let unusable = readiness == Some(RagReadiness::Unusable);
    let needs_ocr = matches!(
        readiness,
        Some(RagReadiness::NeedsOcr | RagReadiness::PartiallyNeedsOcr)
    );
    let low_readiness = readiness_score < EMBED_REFUSE_THRESHOLD;
    let reason_codes = [
        (chunk_count == 0, "zero_chunks"),
        (low_readiness, "low_readiness"),
        (unusable, "unusable"),
        (needs_ocr, "needs_ocr"),
    ]
    .into_iter()
    .filter(|(applies, _)| *applies)
    .map(|(_, code)| code.to_string())
    .collect();
    let refuse_to_embed = chunk_count == 0 || low_readiness || unusable;
    EmbedGateOut {
        readiness_score,
        ready_to_embed: !refuse_to_embed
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
        if let Some(mut next) =
            pending.next_if(|next| is_host(next) && can_fold(&chunk, next, budget))
        {
            absorb(&mut next, chunk, Side::Before);
            folded.push(next);
            continue;
        }
        match folded.last_mut() {
            Some(previous) if is_host(previous) && can_fold(previous, &chunk, budget) => {
                absorb(previous, chunk, Side::After);
            }
            _ => folded.push(chunk),
        }
    }
    folded
}

fn can_fold(first: &AiChunkOut, second: &AiChunkOut, budget: ChunkBudget) -> bool {
    first.page_end + 2 >= second.page_start
        && second.heading_path.starts_with(&first.heading_path)
        && fits_together(first, second, budget)
}

fn fits_together(first: &AiChunkOut, second: &AiChunkOut, budget: ChunkBudget) -> bool {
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
    host.full_text = build_chunk_full_text(&host.heading_path, &host.text);
    host.confidence = host.confidence.min(guest.confidence);
    for warning in guest.warnings {
        if !host.warnings.contains(&warning) {
            host.warnings.push(warning);
        }
    }
    host.bbox = merge_bbox_option(host.bbox.take(), guest.bbox);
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
        if first.last() != Some(&block_id) {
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

fn build_ai_rag_context(kind: ChunkKind, section_path: &[String]) -> Option<String> {
    let section =
        (!section_path.is_empty()).then(|| format!("Section: {}", section_path.join(" > ")));
    let content = (kind != ChunkKind::SectionText).then(|| format!("Content type: {kind}"));
    let parts: Vec<String> = section.into_iter().chain(content).collect();
    (!parts.is_empty()).then(|| parts.join(". "))
}

fn build_ai_rag_dense_text(context: Option<&str>, answer_text: &str) -> String {
    joined(context.unwrap_or_default(), answer_text.trim())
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
    let text = block.text.trim();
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

pub(super) fn table_text_from_grid(grid: &[Vec<String>]) -> String {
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
        BlockKind::List => block
            .lines
            .iter()
            .map(|line| line.text.trim())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => text,
    }
}

fn fenced_code(code: &str) -> String {
    let longest_backtick_run = code.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest_backtick_run.max(2) + 1);
    format!("{fence}\n{code}\n{fence}")
}

fn audit_pages_in(
    document: &StructuredDocumentOut,
    page_start: usize,
    page_end: usize,
) -> impl Iterator<Item = &PageAudit> {
    document
        .metadata
        .audit
        .iter()
        .flat_map(|audit| &audit.pages)
        .filter(move |page| (page_start..=page_end).contains(&page.page))
}

fn chunk_confidence(document: &StructuredDocumentOut, page_start: usize, page_end: usize) -> f64 {
    let Some(audit) = document.metadata.audit.as_ref() else {
        return 0.5;
    };
    let (sum, count) = audit_pages_in(document, page_start, page_end)
        .fold((0.0, 0usize), |(sum, count), page| {
            (sum + page.confidence, count + 1)
        });
    let confidence = if count == 0 {
        audit.confidence
    } else {
        sum / count as f64
    };
    confidence.clamp(0.05, 0.99)
}

fn chunk_warnings(
    document: &StructuredDocumentOut,
    page_start: usize,
    page_end: usize,
) -> Vec<String> {
    audit_pages_in(document, page_start, page_end)
        .flat_map(|page| &page.warnings)
        .map(|warning| warning.code.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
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
    bbox: Option<Vec<f64>>,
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
            bbox: None,
        }
    }

    fn whole_block(
        block: &StructuredBlockOut,
        kind: ChunkKind,
        text: String,
        markdown: String,
    ) -> Self {
        Self {
            kind,
            heading_path: block_heading_path(block),
            page_start: block.page,
            page_end: block.page,
            block_ids: vec![block.id.clone()],
            size: TextSize::of(&text),
            text,
            markdown,
            heading_source: block.heading_source.clone(),
            bbox: block.bbox.clone(),
        }
    }

    fn push_piece(&mut self, piece: &BlockChunkPiece) {
        self.page_end = piece.page;
        if self.block_ids.last() != Some(&piece.block_id) {
            self.block_ids.push(piece.block_id.clone());
        }
        self.size = self.size.joined(CHUNK_SEPARATOR, TextSize::of(&piece.text));
        push_joined(&mut self.text, &piece.text);
        push_joined(&mut self.markdown, &piece.markdown);
        self.heading_source =
            stronger_heading_source(self.heading_source.take(), piece.heading_source.clone());
        self.bbox = merge_bbox_option(self.bbox.take(), piece.bbox.clone());
    }
}

#[derive(Clone, Debug)]
pub(super) struct BlockChunkPiece {
    pub(super) block_id: String,
    pub(super) page: usize,
    pub(super) kind: ChunkKind,
    pub(super) heading_path: Vec<String>,
    pub(super) text: String,
    pub(super) markdown: String,
    pub(super) heading_source: Option<String>,
    pub(super) bbox: Option<Vec<f64>>,
}
