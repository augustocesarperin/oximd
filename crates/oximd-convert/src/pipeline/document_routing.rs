use super::*;

fn routing_probe_text(text: &str) -> String {
    normalize_spaces(text)
}

fn routing_is_book_heading_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "preface"
            | "foreword"
            | "forward"
            | "introduction"
            | "contents"
            | "brief contents"
            | "contents in detail"
            | "acknowledgments"
            | "acknowledgements"
            | "bibliography"
            | "references"
            | "glossary"
            | "index"
    ) || lower.starts_with("chapter ")
        || lower.starts_with("part ")
        || lower.starts_with("appendix ")
        || lower.starts_with("section ")
}

fn routing_is_cover_signal_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    routing_is_book_heading_text(text)
        || STRUCT_COPYRIGHT_RE.is_match(text)
        || STRUCT_ISBN_RE.is_match(text)
        || STRUCT_PRICE_RE.is_match(text)
        || lower.contains("about this e-book")
        || lower.contains("about the author")
        || lower.contains("all rights reserved")
        || lower.contains("library of congress")
        || lower.contains("cover design")
        || lower.contains("copyeditor")
        || lower.contains("proofreader")
        || lower.contains("production editor")
        || lower.contains("pearson education")
        || lower.contains("informit.com")
        || lower.contains("no starch press")
        || lower.contains("nostarch.com")
        || lower.contains("corporate sales department")
        || lower.contains("click here to view code image")
        || lower.contains("epub is an open, industry-standard format")
}

fn routing_is_back_matter_signal_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "about the author" | "updates" | "colophon" | "email" | "web" | "index"
    ) || lower.starts_with("phone ")
        || lower.starts_with("mail:")
        || lower.contains("sales@")
        || lower.contains("nostarch.com")
        || lower.contains("informit.com")
        || lower.contains("follow ")
        || lower.contains("newsletter")
        || lower.contains("community")
        || lower.contains("bibliography")
        || lower.contains("references")
}

pub(super) fn page_looks_multi_column_for_routing(page: &[StructuredBlockRecord]) -> bool {
    let positioned_blocks: Vec<(usize, f64, f64, f64, f64)> = page
        .iter()
        .filter_map(|block| {
            let bbox = block.bbox?;
            (!routing_probe_text(block.text.as_str()).is_empty()).then_some((
                block.index,
                bbox.0,
                bbox.1,
                bbox.2,
                bbox.3,
            ))
        })
        .collect();
    build_two_column_plan(positioned_blocks.as_slice())
        .is_some_and(|plan| plan.has_columns && plan.ordered_indices.len() >= 4)
}

pub(super) fn block_is_codeish_for_routing(block: &StructuredBlockRecord) -> bool {
    if block.table_grid.is_some() {
        return false;
    }
    let lines: Vec<String> = if block.raw_lines.is_empty() {
        block
            .text
            .lines()
            .map(str::trim_end)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        block.raw_lines.clone()
    };
    if lines.is_empty() {
        return false;
    }
    let stats = block_code_fragment_stats(block, lines.as_slice(), block_monospace_ratio(block));
    stats.is_codeish() && !stats.is_obviously_prose()
}

pub(super) fn classify_document_routing_records(
    pages: &[StructuredPageRecord],
    page_body_sizes: &[f64],
    max_heading_levels: usize,
    heading_size_ratio: f64,
    caps_to_headings: bool,
) -> DocumentRoutingProfileOut {
    if pages.is_empty() {
        return DocumentRoutingProfileOut {
            document_kind: "document".to_string(),
            front_matter_likely: false,
            back_matter_likely: false,
            multi_column: false,
            table_heavy: false,
            code_heavy: false,
            aggressive_cleanup: false,
        };
    }

    let (profile_body_size, profile_heading_sizes) =
        build_document_profile_from_structured_records_crate(
            pages,
            page_body_sizes,
            max_heading_levels,
        );
    let mut all_page_semantics: Vec<Vec<BlockSemanticsNative>> = pages
        .par_iter()
        .enumerate()
        .map(|(page_index, page)| {
            let page_body_size = page_body_sizes.get(page_index).copied().unwrap_or(11.0);
            let mut page_semantics: Vec<BlockSemanticsNative> = page
                .iter()
                .map(|block| {
                    classify_block_native(BlockClassificationInput {
                        text: block.text.as_str(),
                        raw_lines: block.raw_lines.as_slice(),
                        line_sizes: block.line_sizes.as_slice(),
                        is_structural_table: block
                            .table_grid
                            .as_ref()
                            .map(|grid| !grid.is_empty())
                            .unwrap_or(false),
                        page_body_size,
                        profile_body_size,
                        profile_heading_sizes: &profile_heading_sizes,
                        heading_size_ratio,
                        caps_to_headings,
                        page_index,
                    })
                })
                .collect();
            normalize_page_semantics_for_document_context_native(
                page,
                page_semantics.as_mut_slice(),
                PageHeadingScaleNative {
                    page_body_size,
                    profile_body_size,
                    profile_heading_sizes: &profile_heading_sizes,
                    heading_size_ratio,
                    caps_to_headings,
                    page_index,
                },
            );
            page_semantics
        })
        .collect();

    let mut page_contexts: Vec<PageDocumentContextNative> = pages
        .iter()
        .enumerate()
        .map(|(page_index, page)| {
            page_document_context_native(
                page_index,
                page,
                all_page_semantics[page_index].as_slice(),
            )
        })
        .collect();

    let repeated_heading_styles = collect_repeated_heading_style_counts_native(
        pages,
        page_body_sizes,
        all_page_semantics.as_slice(),
        page_contexts.as_slice(),
    );
    if !repeated_heading_styles.is_empty() {
        for (page_index, (page, page_semantics)) in
            pages.iter().zip(all_page_semantics.iter_mut()).enumerate()
        {
            let context = page_contexts.get(page_index).copied().unwrap_or_default();
            if context.probable_toc || context.probable_front_matter {
                continue;
            }
            let page_body_size = page_body_sizes.get(page_index).copied().unwrap_or(11.0);
            for (block, semantics) in page.iter().zip(page_semantics.iter_mut()) {
                if let Some(promoted) = promote_repeated_heading_style_native(
                    block,
                    semantics,
                    page_body_size,
                    profile_body_size,
                    &profile_heading_sizes,
                    caps_to_headings,
                    &repeated_heading_styles,
                ) {
                    *semantics = promoted;
                }
            }
        }
        page_contexts = pages
            .iter()
            .enumerate()
            .map(|(page_index, page)| {
                page_document_context_native(
                    page_index,
                    page,
                    all_page_semantics[page_index].as_slice(),
                )
            })
            .collect();
    }

    let early_page_limit = pages.len().min(12);
    let late_page_start = pages.len().saturating_sub(8);
    let front_context_pages = page_contexts
        .iter()
        .take(early_page_limit)
        .filter(|context| context.probable_toc || context.probable_front_matter)
        .count();
    let mut early_cover_signals = 0usize;
    let mut early_book_headings = 0usize;
    let mut late_signals = 0usize;
    let mut late_back_headings = 0usize;
    let mut table_pages = 0usize;
    let mut code_pages = 0usize;
    let mut multi_column_pages = 0usize;

    for (page_index, page) in pages.iter().enumerate() {
        if page_looks_multi_column_for_routing(page) {
            multi_column_pages += 1;
        }
        if page.iter().any(|block| block.table_grid.is_some()) {
            table_pages += 1;
        }
        if page
            .iter()
            .filter(|block| block_is_codeish_for_routing(block))
            .count()
            >= 2
        {
            code_pages += 1;
        }

        let semantics = all_page_semantics.get(page_index);
        let is_early = page_index < early_page_limit;
        let is_late = page_index >= late_page_start;
        for (block_index, block) in page.iter().enumerate() {
            let text = routing_probe_text(block.text.as_str());
            if text.is_empty() {
                continue;
            }
            let is_heading = semantics
                .and_then(|page_semantics| page_semantics.get(block_index))
                .is_some_and(|semantics| semantics.kind == BlockKind::Heading);
            if is_early && routing_is_cover_signal_text(text.as_str()) {
                early_cover_signals += 1;
            }
            if is_early && is_heading && routing_is_book_heading_text(text.as_str()) {
                early_book_headings += 1;
            }
            if is_late && routing_is_back_matter_signal_text(text.as_str()) {
                late_signals += 1;
            }
            if is_late
                && is_heading
                && matches!(
                    text.to_ascii_lowercase().as_str(),
                    "bibliography" | "references" | "glossary" | "index"
                )
            {
                late_back_headings += 1;
            }
        }
    }

    let page_count = pages.len();
    let front_matter_likely =
        front_context_pages > 0 || early_cover_signals >= 3 || early_book_headings >= 2;
    let back_matter_likely = late_signals >= 3 || late_back_headings >= 1;
    let multi_column =
        multi_column_pages >= 2 || (page_count >= 6 && multi_column_pages * 3 >= page_count.max(1));
    let table_heavy =
        table_pages >= 2 && (table_pages * 4 >= page_count.max(1) || table_pages >= 6);
    let code_heavy = code_pages >= 2 && (code_pages * 3 >= page_count.max(1) || code_pages >= 6);

    let document_kind = if front_matter_likely
        && (early_book_headings >= 1 || page_count >= 24 || back_matter_likely)
    {
        "book"
    } else if code_heavy && !front_matter_likely {
        "manual"
    } else if page_count <= 12 && !front_matter_likely && !back_matter_likely {
        "article"
    } else {
        "document"
    };

    DocumentRoutingProfileOut {
        document_kind: document_kind.to_string(),
        front_matter_likely,
        back_matter_likely,
        multi_column,
        table_heavy,
        code_heavy,
        aggressive_cleanup: document_kind == "book"
            || early_cover_signals >= 4
            || late_signals >= 4,
    }
}

pub(crate) fn page_routing_from_document_audit(
    audit: &DocumentAudit,
) -> Vec<PageRoutingProfileOut> {
    audit
        .pages
        .iter()
        .map(|page| PageRoutingProfileOut {
            page: page.page,
            kind: page_routing_kind_from_page_audit(page),
            garbled_text: page.suspicious_encoding,
            multi_column: page.suspicious_columns,
            table_heavy: page.suspicious_tables,
            code_heavy: false,
            likely_needs_ocr: page.needs_ocr || page.suspicious_encoding,
        })
        .collect()
}

fn page_routing_kind_from_page_audit(page: &PageAudit) -> PageRoutingKindOut {
    if page.needs_ocr && page.text_chars <= 80 {
        PageRoutingKindOut::ScannedPage
    } else if page.needs_ocr || page.suspicious_encoding {
        PageRoutingKindOut::HybridPage
    } else {
        PageRoutingKindOut::NativeText
    }
}

pub(super) fn classify_page_routing_records(
    pages: &[StructuredPageRecord],
    audit: Option<&DocumentAudit>,
) -> Vec<PageRoutingProfileOut> {
    let mut routing = audit
        .map(page_routing_from_document_audit)
        .unwrap_or_else(|| {
            (0..pages.len())
                .map(|page_index| PageRoutingProfileOut {
                    page: page_index + 1,
                    kind: PageRoutingKindOut::NativeText,
                    garbled_text: false,
                    multi_column: false,
                    table_heavy: false,
                    code_heavy: false,
                    likely_needs_ocr: false,
                })
                .collect()
        });

    if routing.len() < pages.len() {
        routing.extend(
            (routing.len()..pages.len()).map(|page_index| PageRoutingProfileOut {
                page: page_index + 1,
                kind: PageRoutingKindOut::NativeText,
                garbled_text: false,
                multi_column: false,
                table_heavy: false,
                code_heavy: false,
                likely_needs_ocr: false,
            }),
        );
    }

    for (page_index, page) in pages.iter().enumerate() {
        let Some(profile) = routing.get_mut(page_index) else {
            continue;
        };
        let code_blocks = page
            .iter()
            .filter(|block| block_is_codeish_for_routing(block))
            .count();
        profile.code_heavy = profile.code_heavy || code_blocks >= 2;
        profile.table_heavy =
            profile.table_heavy || page.iter().any(|block| block.table_grid.is_some());
        profile.multi_column = profile.multi_column || page_looks_multi_column_for_routing(page);
        if profile.garbled_text && matches!(profile.kind, PageRoutingKindOut::NativeText) {
            profile.kind = PageRoutingKindOut::HybridPage;
            profile.likely_needs_ocr = true;
        }
    }

    routing
}
