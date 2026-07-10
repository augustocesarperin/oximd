use std::collections::HashMap;

use once_cell::sync::Lazy;
use oximd_core::{
    StructuredBlockRecord, StructuredDocumentRecord, StructuredLineRecord, StructuredPageRecord,
    StructuredSpanRecord, TransformBlockInput, TransformBulletBlockPlan, TransformDropBlockPlan,
    TransformLineInput, TransformLineKeepBlockPlan, TransformPagePlan,
};
use oximd_markdown::is_footer_noise;
use regex::Regex;
use strsim::normalized_levenshtein;

static EDGE_PAGE_NUM_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)\b(?:page|p\.)\s*\d+\b").unwrap());
static EDGE_NUMBER_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b\d+\b").unwrap());
static EDGE_ROMAN_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b[ivxlcdm]{1,8}\b").unwrap());
static EDGE_ANNUAL_REPORT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\bannual\s+report\b.*\b20\d{2}\b(?:\s*[-/]\s*(?:20)?\d{2})?").unwrap()
});
static EDGE_COMPANY_FOOTER_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)^(?:[A-Za-z][A-Za-z&'./-]*\s+){1,8}(?:Ltd\.?|Limited|Pvt\.?\s+Ltd\.?|Private\s+Limited|LLP|PLC|Inc\.?|Corp\.?|Corporation)$",
    )
    .unwrap()
});
static STRUCT_ISBN_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\bisbn(?:-1[03])?:?\s*(?:97[89][\s-]?)?[\dXx][\dXx\s-]*").unwrap()
});
static STRUCT_URLISH_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:https?://|www\.|[\w.+-]+@[\w.-]+\.\w+)").unwrap());
static STRUCT_PRICE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:US|CAN|EUR|GBP|R\\$)?\s*[$€£]\s*\d").unwrap());
static STRUCT_COPYRIGHT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:copyright|all rights reserved|printed in(?: the)? [a-z ]+)\b").unwrap()
});
static STRUCT_PROMO_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:visit|follow|connect|contact|sales|community|newsletter)\b").unwrap()
});
static STRUCT_HANDLE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:^|[^\w])@[A-Za-z0-9_][A-Za-z0-9_.-]*").unwrap());

const EDGE_FUZZY_CLUSTER_MAX_CANDIDATES: usize = 400;

type DropPlan = Vec<Vec<usize>>;
type BulletPlan = Vec<(usize, bool, String)>;
type PageCleanupPlan = (DropPlan, BulletPlan);
type NoiseBlockInput = (String, bool, bool, bool, bool);

const LLM_NOISE_PHRASES: &[&str] = &[
    "visit",
    "follow",
    "connect",
    "newsletter",
    "register",
    "copyright",
    "all rights reserved",
    "isbn",
    "library of congress",
];
const EDGE_MATCH_THRESHOLD_NATIVE: f64 = 0.9;
const EDGE_STRICT_MATCH_NATIVE: f64 = 0.93;
const EDGE_LOOSE_MATCH_NATIVE: f64 = 0.9;
const EDGE_TOP_RATIO_SMART_NATIVE: f64 = 0.08;
const EDGE_BOTTOM_RATIO_SMART_NATIVE: f64 = 0.08;
const EDGE_TOP_RATIO_LLM_NATIVE: f64 = 0.14;
const EDGE_BOTTOM_RATIO_LLM_NATIVE: f64 = 0.12;
const EDGE_SKIP_INITIAL_PAGES_NATIVE: usize = 4;

#[derive(Clone)]
struct PreparedTransformBlock {
    drop_plan: TransformDropBlockPlan,
    bullet_plan: TransformBulletBlockPlan,
    merged_lines: Vec<String>,
    bbox: Option<(f64, f64, f64, f64)>,
    is_structural_table: bool,
}

struct FilteredTransformBlock {
    text: String,
    line_count: usize,
    tabular_line_count: usize,
    bbox: Option<(f64, f64, f64, f64)>,
    is_structural_table: bool,
}

pub fn find_common_edge_texts(candidates: &[String], similarity_threshold: f64) -> Vec<String> {
    let prepared: Vec<(usize, String, String)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(idx, raw)| {
            let raw = raw.trim().to_string();
            let norm = normalize_edge_text(&raw);
            if norm.is_empty() {
                None
            } else {
                Some((idx, raw, norm))
            }
        })
        .collect();

    if prepared.len() < 3 {
        return Vec::new();
    }

    let exact_common = find_common_edge_texts_exact(prepared.as_slice());
    if !exact_common.is_empty() || prepared.len() > EDGE_FUZZY_CLUSTER_MAX_CANDIDATES {
        return exact_common;
    }

    struct Cluster {
        norm: String,
        raw: String,
        indexes: Vec<usize>,
        count: usize,
    }

    let mut clusters: Vec<Cluster> = Vec::new();
    for (idx, raw, norm) in prepared.iter() {
        let mut best_cluster_index: Option<usize> = None;
        let mut best_sim = 0.0f64;
        for (cluster_index, cluster) in clusters.iter().enumerate() {
            let sim = similarity_ratio(norm, &cluster.norm, true);
            if sim >= similarity_threshold && sim > best_sim {
                best_cluster_index = Some(cluster_index);
                best_sim = sim;
            }
        }
        match best_cluster_index {
            Some(cluster_index) => {
                let cluster = &mut clusters[cluster_index];
                cluster.indexes.push(*idx);
                cluster.count += 1;
            }
            None => clusters.push(Cluster {
                norm: norm.clone(),
                raw: raw.clone(),
                indexes: vec![*idx],
                count: 1,
            }),
        }
    }

    let total = prepared.len() as f64;
    let mut common: Vec<(usize, usize, String)> = clusters
        .into_iter()
        .filter_map(|cluster| {
            let count = cluster.count;
            let streak = max_consecutive_run(&cluster.indexes);
            let fraction = count as f64 / total;
            if count >= 3 && (fraction >= 0.2 || streak >= 3) {
                Some((count, streak, cluster.raw))
            } else {
                None
            }
        })
        .collect();

    common.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| right.2.len().cmp(&left.2.len()))
    });

    common.into_iter().map(|(_, _, raw)| raw).collect()
}

fn find_common_edge_texts_exact(prepared: &[(usize, String, String)]) -> Vec<String> {
    #[derive(Default)]
    struct ExactCluster {
        raw: String,
        indexes: Vec<usize>,
        count: usize,
    }

    let mut exact: HashMap<&str, ExactCluster> = HashMap::new();
    for (idx, raw, norm) in prepared.iter() {
        let entry = exact.entry(norm.as_str()).or_default();
        if entry.raw.is_empty() {
            entry.raw = raw.clone();
        }
        entry.indexes.push(*idx);
        entry.count += 1;
    }

    let total = prepared.len() as f64;
    let mut common: Vec<(usize, usize, String)> = exact
        .into_values()
        .filter_map(|cluster| {
            let count = cluster.count;
            let streak = max_consecutive_run(cluster.indexes.as_slice());
            let fraction = count as f64 / total;
            if count >= 3 && (fraction >= 0.2 || streak >= 3) {
                Some((count, streak, cluster.raw))
            } else {
                None
            }
        })
        .collect();

    common.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| right.2.len().cmp(&left.2.len()))
    });

    common.into_iter().map(|(_, _, raw)| raw).collect()
}

pub fn strip_drop_caps_line_plan(line: &[(String, f64)]) -> Vec<usize> {
    let keep_all: Vec<usize> = (0..line.len()).collect();
    let Some((first_idx, first_text, first_size)) =
        line.iter().enumerate().find_map(|(idx, (text, size))| {
            if text.trim().is_empty() {
                None
            } else {
                Some((idx, text.trim().to_string(), *size))
            }
        })
    else {
        return keep_all;
    };

    let rest = &line[first_idx + 1..];
    if first_text.chars().count() != 1
        || !first_text.chars().all(|ch| ch.is_alphabetic())
        || first_size <= 0.0
        || rest.is_empty()
    {
        return keep_all;
    }

    let mut sizes: Vec<f64> = rest
        .iter()
        .map(|(_, size)| *size)
        .filter(|size| *size > 0.0)
        .collect();
    if sizes.is_empty() {
        return keep_all;
    }

    sizes.sort_by(|a, b| a.total_cmp(b));
    let mid = sizes.len() / 2;
    let median = if sizes.len() % 2 == 1 {
        sizes[mid]
    } else {
        0.5 * (sizes[mid - 1] + sizes[mid])
    };
    if first_size < 1.5 * median {
        return keep_all;
    }

    line.iter()
        .enumerate()
        .filter_map(|(idx, _)| (idx != first_idx).then_some(idx))
        .collect()
}

pub fn strip_drop_caps_plan(pages: Vec<Vec<Vec<(String, f64)>>>) -> Vec<Vec<Vec<usize>>> {
    pages
        .into_iter()
        .map(|page| {
            page.into_iter()
                .map(|line| strip_drop_caps_line_plan(&line))
                .collect()
        })
        .collect()
}

pub fn merge_bullet_page_plan(page: &[String]) -> Vec<(usize, bool, String)> {
    let mut plan = Vec::with_capacity(page.len());
    let mut index = 0usize;
    while index < page.len() {
        let text = page[index].trim().to_string();
        let bullet_only = text
            .chars()
            .next()
            .map(|ch| matches!(ch, '•' | '◦' | '·' | '-' | '—' | '–'))
            .unwrap_or(false)
            && text.chars().count() == 1;
        if bullet_only && index + 1 < page.len() {
            plan.push((index + 1, true, text));
            index += 1;
            plan.push((index, false, String::new()));
            index += 1;
            continue;
        }
        plan.push((index, false, String::new()));
        index += 1;
    }
    plan
}

pub fn plan_page_text_cleanup(pages: Vec<Vec<Vec<(String, f64)>>>) -> Vec<PageCleanupPlan> {
    pages
        .into_iter()
        .map(|page| {
            let drop_plan: Vec<Vec<usize>> = page
                .iter()
                .map(|line| strip_drop_caps_line_plan(line))
                .collect();
            let line_texts: Vec<String> = page
                .iter()
                .map(|line| {
                    line.iter()
                        .map(|(text, _)| text.as_str())
                        .collect::<String>()
                })
                .collect();
            let bullet_plan = merge_bullet_page_plan(&line_texts);
            (drop_plan, bullet_plan)
        })
        .collect()
}

pub fn merge_bullet_lines_plan(pages: Vec<Vec<String>>) -> Vec<Vec<(usize, bool, String)>> {
    pages
        .into_iter()
        .map(|page| merge_bullet_page_plan(&page))
        .collect()
}

pub fn remove_noise_blocks_plan(
    pages: Vec<Vec<NoiseBlockInput>>,
    common_top_edges: &[String],
    common_bottom_edges: &[String],
    edge_match_threshold: f64,
    mode: &str,
) -> Vec<Vec<usize>> {
    pages
        .into_iter()
        .enumerate()
        .map(|(page_index, page)| {
            let last_block_idx = page.len().saturating_sub(1);
            let mut keep_indexes = Vec::with_capacity(page.len());

            for (
                block_index,
                (text, in_top_band, in_bottom_band, is_furniture, is_structural_table),
            ) in page.into_iter().enumerate()
            {
                if is_structural_table {
                    keep_indexes.push(block_index);
                    continue;
                }
                if is_furniture {
                    continue;
                }

                let trimmed = text.trim().to_string();
                if !trimmed.is_empty() {
                    let top_zone = block_index <= 1 || in_top_band;
                    let bottom_zone =
                        block_index >= last_block_idx.saturating_sub(1) || in_bottom_band;
                    if top_zone
                        && common_top_edges.iter().any(|edge| {
                            similarity_ratio(&trimmed, edge, true) >= edge_match_threshold
                        })
                    {
                        continue;
                    }
                    if bottom_zone
                        && common_bottom_edges.iter().any(|edge| {
                            similarity_ratio(&trimmed, edge, true) >= edge_match_threshold
                        })
                    {
                        continue;
                    }
                    if mode == "llm"
                        && page_index <= 8
                        && (in_top_band || block_index <= 2)
                        && contains_llm_noise_phrase(&trimmed)
                    {
                        continue;
                    }
                }

                keep_indexes.push(block_index);
            }

            keep_indexes
        })
        .collect()
}

pub fn plan_noise_cleanup(
    pages: Vec<Vec<NoiseBlockInput>>,
    similarity_threshold: f64,
    edge_match_threshold: f64,
    mode: &str,
) -> Vec<Vec<usize>> {
    let top_candidates: Vec<String> = pages
        .iter()
        .filter_map(|page| {
            page.iter().find_map(|(text, _, _, _, _)| {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            })
        })
        .collect();
    let bottom_candidates: Vec<String> = pages
        .iter()
        .filter_map(|page| {
            page.iter().rev().find_map(|(text, _, _, _, _)| {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            })
        })
        .collect();
    let common_top_edges = find_common_edge_texts(&top_candidates, similarity_threshold);
    let common_bottom_edges = find_common_edge_texts(&bottom_candidates, similarity_threshold);
    remove_noise_blocks_plan(
        pages,
        &common_top_edges,
        &common_bottom_edges,
        edge_match_threshold,
        mode,
    )
}

pub fn plan_document_transform_payload(
    pages: Vec<Vec<TransformBlockInput>>,
    apply_drop_caps: bool,
    cleanup_mode: &str,
    remove_headers_footers: bool,
) -> (Vec<TransformPagePlan>, Option<String>, Option<String>) {
    plan_document_transform_prepared(
        prepared_transform_pages_from_payload(pages, apply_drop_caps),
        cleanup_mode,
        remove_headers_footers,
    )
}

pub fn plan_document_transform_records(
    pages: &[StructuredPageRecord],
    apply_drop_caps: bool,
    cleanup_mode: &str,
    remove_headers_footers: bool,
) -> (Vec<TransformPagePlan>, Option<String>, Option<String>) {
    plan_document_transform_prepared(
        prepared_transform_pages_from_structured_inputs(pages, apply_drop_caps),
        cleanup_mode,
        remove_headers_footers,
    )
}

pub fn apply_document_transform_records(
    pages: &[StructuredPageRecord],
    apply_drop_caps: bool,
    cleanup_mode: &str,
    remove_headers_footers: bool,
) -> Result<(StructuredDocumentRecord, Option<String>, Option<String>), String> {
    let prepared_pages = prepared_transform_pages_from_structured_inputs(pages, apply_drop_caps);
    let (page_plans, header, footer) =
        plan_document_transform_prepared(prepared_pages, cleanup_mode, remove_headers_footers);
    if page_plans.len() != pages.len() {
        return Err("native transform plan/page length mismatch".to_string());
    }

    let mut out_pages = Vec::with_capacity(pages.len());
    for (page, page_plan) in pages.iter().zip(page_plans) {
        let (drop_plans, bullet_plans, line_keep_plans, block_keep_indexes) = page_plan;
        if drop_plans.len() != page.len()
            || bullet_plans.len() != page.len()
            || line_keep_plans.len() != page.len()
        {
            return Err("native transform block plan length mismatch".to_string());
        }

        let mut out_page = Vec::with_capacity(block_keep_indexes.len().min(page.len()));
        for block_index in block_keep_indexes {
            let Some(block) = page.get(block_index) else {
                continue;
            };
            let Some(updated_block) = apply_transform_plan_to_structured_block(
                block,
                &drop_plans[block_index],
                &bullet_plans[block_index],
                &line_keep_plans[block_index],
            ) else {
                continue;
            };
            out_page.push(updated_block);
        }
        out_pages.push(out_page);
    }

    Ok((out_pages, header, footer))
}

fn plan_document_transform_prepared(
    prepared_pages: Vec<Vec<PreparedTransformBlock>>,
    cleanup_mode: &str,
    remove_headers_footers: bool,
) -> (Vec<TransformPagePlan>, Option<String>, Option<String>) {
    let (header, footer) = if remove_headers_footers {
        let header_candidates: Vec<String> = prepared_pages
            .iter()
            .skip(EDGE_SKIP_INITIAL_PAGES_NATIVE)
            .filter_map(|page| first_nonblank_line_from_prepared(page))
            .collect();
        let footer_candidates: Vec<String> = prepared_pages
            .iter()
            .skip(EDGE_SKIP_INITIAL_PAGES_NATIVE)
            .filter_map(|page| last_nonblank_line_from_prepared(page))
            .collect();
        let common_headers =
            find_common_edge_texts(&header_candidates, EDGE_MATCH_THRESHOLD_NATIVE);
        let common_footers =
            find_common_edge_texts(&footer_candidates, EDGE_MATCH_THRESHOLD_NATIVE);
        (
            common_headers.first().cloned(),
            common_footers.first().cloned(),
        )
    } else {
        (None, None)
    };

    let mut line_keep_pages: Vec<Vec<TransformLineKeepBlockPlan>> =
        Vec::with_capacity(prepared_pages.len());
    let mut filtered_pages: Vec<Vec<FilteredTransformBlock>> =
        Vec::with_capacity(prepared_pages.len());

    for page in &prepared_pages {
        let top_ratio = if cleanup_mode == "llm" {
            EDGE_TOP_RATIO_LLM_NATIVE
        } else {
            EDGE_TOP_RATIO_SMART_NATIVE
        };
        let bottom_ratio = if cleanup_mode == "llm" {
            EDGE_BOTTOM_RATIO_LLM_NATIVE
        } else {
            EDGE_BOTTOM_RATIO_SMART_NATIVE
        };
        let page_span = page_vertical_span_from_prepared(page);
        let mut page_line_keep = Vec::with_capacity(page.len());
        let mut filtered_page = Vec::with_capacity(page.len());

        for block in page {
            let mut keep_lines = Vec::with_capacity(block.merged_lines.len());
            let (in_top_band, in_bottom_band) =
                edge_band_flags_native(block.bbox, page_span, top_ratio, bottom_ratio);
            for (line_index, text) in block.merged_lines.iter().enumerate() {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    keep_lines.push(line_index);
                    continue;
                }
                if let Some(header_text) = &header {
                    if similarity_ratio(trimmed, header_text, true) >= EDGE_STRICT_MATCH_NATIVE {
                        continue;
                    }
                }
                if let Some(footer_text) = &footer {
                    if similarity_ratio(trimmed, footer_text, true) >= EDGE_STRICT_MATCH_NATIVE {
                        continue;
                    }
                }
                if is_edge_footer_noise_native(trimmed) && (in_top_band || in_bottom_band) {
                    continue;
                }
                keep_lines.push(line_index);
            }

            let mut filtered_text = String::new();
            let mut line_count = 0usize;
            let mut tabular_line_count = 0usize;
            for line_index in &keep_lines {
                let Some(line) = block.merged_lines.get(*line_index) else {
                    continue;
                };
                if !filtered_text.is_empty() {
                    filtered_text.push('\n');
                }
                filtered_text.push_str(line);
                line_count += 1;
                if looks_tabular(line) {
                    tabular_line_count += 1;
                }
            }

            page_line_keep.push(keep_lines);
            filtered_page.push(FilteredTransformBlock {
                text: filtered_text,
                line_count,
                tabular_line_count,
                bbox: block.bbox,
                is_structural_table: block.is_structural_table,
            });
        }

        line_keep_pages.push(page_line_keep);
        filtered_pages.push(filtered_page);
    }

    let block_keep_pages: Vec<Vec<usize>> = if cleanup_mode == "preserve" {
        filtered_pages
            .iter()
            .map(|page| (0..page.len()).collect())
            .collect()
    } else {
        let top_candidates: Vec<String> = filtered_pages
            .iter()
            .skip(EDGE_SKIP_INITIAL_PAGES_NATIVE)
            .filter_map(|page| first_nonempty_filtered_block_text(page))
            .collect();
        let bottom_candidates: Vec<String> = filtered_pages
            .iter()
            .skip(EDGE_SKIP_INITIAL_PAGES_NATIVE)
            .filter_map(|page| last_nonempty_filtered_block_text(page))
            .collect();
        let common_top_edges = find_common_edge_texts(&top_candidates, EDGE_MATCH_THRESHOLD_NATIVE);
        let common_bottom_edges =
            find_common_edge_texts(&bottom_candidates, EDGE_MATCH_THRESHOLD_NATIVE);
        let top_ratio = if cleanup_mode == "llm" {
            EDGE_TOP_RATIO_LLM_NATIVE
        } else {
            EDGE_TOP_RATIO_SMART_NATIVE
        };
        let bottom_ratio = if cleanup_mode == "llm" {
            EDGE_BOTTOM_RATIO_LLM_NATIVE
        } else {
            EDGE_BOTTOM_RATIO_SMART_NATIVE
        };
        let edge_match_threshold = if cleanup_mode == "llm" {
            EDGE_LOOSE_MATCH_NATIVE
        } else {
            EDGE_STRICT_MATCH_NATIVE
        };

        filtered_pages
            .iter()
            .enumerate()
            .map(|(page_index, page)| {
                let page_span = page_vertical_span_from_filtered(page);
                let last_block_idx = page.len().saturating_sub(1);
                let mut keep_blocks = Vec::with_capacity(page.len());

                for (block_index, block) in page.iter().enumerate() {
                    if block.is_structural_table
                        || block_looks_tabular_native(block.tabular_line_count)
                    {
                        keep_blocks.push(block_index);
                        continue;
                    }
                    if is_furniture_like_native(
                        &block.text,
                        block.line_count,
                        page_index,
                        block_index,
                    ) {
                        continue;
                    }

                    let trimmed = block.text.trim();
                    if !trimmed.is_empty() {
                        let (in_top_band, in_bottom_band) =
                            edge_band_flags_native(block.bbox, page_span, top_ratio, bottom_ratio);
                        let top_zone = block_index <= 1 || in_top_band;
                        let bottom_zone =
                            block_index >= last_block_idx.saturating_sub(1) || in_bottom_band;

                        if page_index >= EDGE_SKIP_INITIAL_PAGES_NATIVE
                            && top_zone
                            && common_top_edges.iter().any(|edge| {
                                similarity_ratio(trimmed, edge, true) >= edge_match_threshold
                            })
                        {
                            continue;
                        }
                        if page_index >= EDGE_SKIP_INITIAL_PAGES_NATIVE
                            && bottom_zone
                            && common_bottom_edges.iter().any(|edge| {
                                similarity_ratio(trimmed, edge, true) >= edge_match_threshold
                            })
                        {
                            continue;
                        }
                        if cleanup_mode == "llm"
                            && page_index <= 8
                            && (in_top_band || block_index <= 2)
                            && contains_llm_noise_phrase(trimmed)
                        {
                            continue;
                        }
                    }

                    keep_blocks.push(block_index);
                }

                keep_blocks
            })
            .collect()
    };

    let page_plans = prepared_pages
        .into_iter()
        .zip(line_keep_pages)
        .zip(block_keep_pages)
        .map(|((page, line_keep), block_keep)| {
            let drop_plans = page.iter().map(|block| block.drop_plan.clone()).collect();
            let bullet_plans = page.iter().map(|block| block.bullet_plan.clone()).collect();
            (drop_plans, bullet_plans, line_keep, block_keep)
        })
        .collect();

    (page_plans, header, footer)
}

fn full_keep_indexes(line: &TransformLineInput) -> Vec<usize> {
    (0..line.len()).collect()
}

fn line_text_from_keep_indexes(line: &TransformLineInput, keep_indexes: &[usize]) -> String {
    keep_indexes
        .iter()
        .filter_map(|index| line.get(*index))
        .map(|(text, _)| text.as_str())
        .collect::<String>()
        .trim()
        .to_string()
}

fn full_keep_indexes_structured_line(line: &StructuredLineRecord) -> Vec<usize> {
    (0..line.spans.len()).collect()
}

fn structured_line_text_from_keep_indexes(
    line: &StructuredLineRecord,
    keep_indexes: &[usize],
) -> String {
    keep_indexes
        .iter()
        .filter_map(|index| line.spans.get(*index))
        .map(|span| span.text.as_str())
        .collect::<String>()
        .trim()
        .to_string()
}

fn prepared_transform_block_from_lines(
    lines: &[TransformLineInput],
    bbox: Option<(f64, f64, f64, f64)>,
    is_structural_table: bool,
    apply_drop_caps: bool,
) -> PreparedTransformBlock {
    let drop_plan: TransformDropBlockPlan = lines
        .iter()
        .map(|line| {
            if apply_drop_caps {
                strip_drop_caps_line_plan(line)
            } else {
                full_keep_indexes(line)
            }
        })
        .collect();
    let dropped_lines: Vec<String> = lines
        .iter()
        .zip(drop_plan.iter())
        .map(|(line, keep_indexes)| line_text_from_keep_indexes(line, keep_indexes))
        .collect();
    let bullet_plan = merge_bullet_page_plan(&dropped_lines);
    let merged_lines = apply_bullet_plan_to_texts(&dropped_lines, &bullet_plan);

    PreparedTransformBlock {
        drop_plan,
        bullet_plan,
        merged_lines,
        bbox,
        is_structural_table,
    }
}

fn prepared_transform_block_from_structured(
    block: &StructuredBlockRecord,
    apply_drop_caps: bool,
) -> PreparedTransformBlock {
    let drop_plan: TransformDropBlockPlan = block
        .lines
        .iter()
        .map(|line| {
            if apply_drop_caps {
                let pairs: Vec<(String, f64)> = line
                    .spans
                    .iter()
                    .map(|span| (span.text.clone(), span.size))
                    .collect();
                strip_drop_caps_line_plan(&pairs)
            } else {
                full_keep_indexes_structured_line(line)
            }
        })
        .collect();
    let dropped_lines: Vec<String> = block
        .lines
        .iter()
        .zip(drop_plan.iter())
        .map(|(line, keep_indexes)| structured_line_text_from_keep_indexes(line, keep_indexes))
        .collect();
    let bullet_plan = merge_bullet_page_plan(&dropped_lines);
    let merged_lines = apply_bullet_plan_to_texts(&dropped_lines, &bullet_plan);

    PreparedTransformBlock {
        drop_plan,
        bullet_plan,
        merged_lines,
        bbox: block.bbox,
        is_structural_table: block.table_grid.is_some(),
    }
}

fn prepared_transform_pages_from_payload(
    pages: Vec<Vec<TransformBlockInput>>,
    apply_drop_caps: bool,
) -> Vec<Vec<PreparedTransformBlock>> {
    pages
        .into_iter()
        .map(|page| {
            page.into_iter()
                .map(|(lines, bbox, is_structural_table)| {
                    prepared_transform_block_from_lines(
                        &lines,
                        bbox,
                        is_structural_table,
                        apply_drop_caps,
                    )
                })
                .collect()
        })
        .collect()
}

fn prepared_transform_pages_from_structured_inputs(
    pages: &[StructuredPageRecord],
    apply_drop_caps: bool,
) -> Vec<Vec<PreparedTransformBlock>> {
    pages
        .iter()
        .map(|page| {
            page.iter()
                .map(|block| prepared_transform_block_from_structured(block, apply_drop_caps))
                .collect()
        })
        .collect()
}

fn apply_bullet_plan_to_texts(lines: &[String], plan: &[(usize, bool, String)]) -> Vec<String> {
    let mut merged = Vec::with_capacity(lines.len());
    let mut local_index = 0usize;
    while local_index < lines.len() {
        let (next_index, merge, prefix) = &plan[local_index];
        let line = lines[local_index].clone();
        if *merge && *next_index < lines.len() {
            let next_line = lines[*next_index].trim_start();
            let prefix_text = if prefix.trim().is_empty() {
                "•".to_string()
            } else {
                prefix.trim().to_string()
            };
            merged.push(format!("{} {}", prefix_text, next_line));
            local_index += 2;
            continue;
        }
        merged.push(line);
        local_index += 1;
    }
    merged
}

fn first_nonblank_line_from_prepared(page: &[PreparedTransformBlock]) -> Option<String> {
    page.iter()
        .flat_map(|block| block.merged_lines.iter())
        .find_map(|line| {
            let trimmed = line.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        })
}

fn last_nonblank_line_from_prepared(page: &[PreparedTransformBlock]) -> Option<String> {
    page.iter()
        .rev()
        .flat_map(|block| block.merged_lines.iter().rev())
        .find_map(|line| {
            let trimmed = line.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        })
}

fn first_nonempty_filtered_block_text(page: &[FilteredTransformBlock]) -> Option<String> {
    page.iter().find_map(|block| {
        let trimmed = block.text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

fn last_nonempty_filtered_block_text(page: &[FilteredTransformBlock]) -> Option<String> {
    page.iter().rev().find_map(|block| {
        let trimmed = block.text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

fn page_vertical_span_from_prepared(page: &[PreparedTransformBlock]) -> Option<(f64, f64)> {
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for block in page {
        if let Some((_, y0, _, y1)) = block.bbox {
            min_y = min_y.min(y0);
            max_y = max_y.max(y1);
        }
    }
    if min_y.is_finite() && max_y.is_finite() {
        Some((min_y, max_y))
    } else {
        None
    }
}

fn page_vertical_span_from_filtered(page: &[FilteredTransformBlock]) -> Option<(f64, f64)> {
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for block in page {
        if let Some((_, y0, _, y1)) = block.bbox {
            min_y = min_y.min(y0);
            max_y = max_y.max(y1);
        }
    }
    if min_y.is_finite() && max_y.is_finite() {
        Some((min_y, max_y))
    } else {
        None
    }
}

fn is_edge_footer_noise_native(text: &str) -> bool {
    let trimmed = text.trim();
    is_footer_noise(trimmed)
        || (EDGE_ANNUAL_REPORT_RE.is_match(trimmed)
            && trimmed.split_whitespace().count() >= 5
            && !trimmed.starts_with('#'))
        || EDGE_COMPANY_FOOTER_RE.is_match(trimmed)
}

fn edge_band_flags_native(
    bbox: Option<(f64, f64, f64, f64)>,
    page_span: Option<(f64, f64)>,
    top_ratio: f64,
    bottom_ratio: f64,
) -> (bool, bool) {
    let (Some((_, block_y0, _, block_y1)), Some((page_y0, page_y1))) = (bbox, page_span) else {
        return (false, false);
    };
    let page_h = page_y1 - page_y0;
    if page_h <= 1e-6 {
        return (false, false);
    }
    let top_limit = page_y0 + page_h * top_ratio.clamp(0.0, 0.45);
    let bottom_limit = page_y1 - page_h * bottom_ratio.clamp(0.0, 0.45);
    (block_y0 <= top_limit, block_y1 >= bottom_limit)
}

fn block_looks_tabular_native(tabular_line_count: usize) -> bool {
    tabular_line_count >= 2
}

fn rebuild_structured_line(
    spans: Vec<StructuredSpanRecord>,
    math_kind: Option<String>,
    math_tex: Option<String>,
) -> StructuredLineRecord {
    let text = spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<String>()
        .trim()
        .to_string();
    StructuredLineRecord {
        text,
        spans,
        math_kind,
        math_tex,
    }
}

fn structured_line_size(spans: &[StructuredSpanRecord]) -> f64 {
    let mut sizes: Vec<f64> = spans
        .iter()
        .filter_map(|span| (span.size > 0.0 && !span.text.trim().is_empty()).then_some(span.size))
        .collect();
    if sizes.is_empty() {
        return 0.0;
    }
    sizes.sort_by(|a, b| a.total_cmp(b));
    let mid = sizes.len() / 2;
    if sizes.len() % 2 == 1 {
        sizes[mid]
    } else {
        0.5 * (sizes[mid - 1] + sizes[mid])
    }
}

fn apply_transform_plan_to_structured_block(
    block: &StructuredBlockRecord,
    drop_plan: &TransformDropBlockPlan,
    bullet_plan: &TransformBulletBlockPlan,
    keep_line_indexes: &TransformLineKeepBlockPlan,
) -> Option<StructuredBlockRecord> {
    if drop_plan.len() != block.lines.len() || bullet_plan.len() != block.lines.len() {
        return None;
    }

    if transform_plan_is_identity(block, drop_plan, bullet_plan, keep_line_indexes) {
        return Some(block.clone());
    }

    if bullet_plan_is_identity(bullet_plan)
        && keep_line_indexes_are_sorted_unique(keep_line_indexes)
    {
        let mut filtered_lines = Vec::with_capacity(keep_line_indexes.len().min(block.lines.len()));
        let mut keep_iter = keep_line_indexes.iter().copied().peekable();
        for (line_index, line) in block.lines.iter().enumerate() {
            while matches!(keep_iter.peek(), Some(&keep_index) if keep_index < line_index) {
                keep_iter.next();
            }
            if keep_iter.peek().copied() != Some(line_index) {
                continue;
            }
            let keep_indexes = &drop_plan[line_index];
            filtered_lines.push(apply_drop_plan_to_structured_line(line, keep_indexes));
            keep_iter.next();
        }
        return rebuild_transformed_block(block, filtered_lines);
    }

    let mut dropped_lines = Vec::with_capacity(block.lines.len());
    for (line, keep_indexes) in block.lines.iter().zip(drop_plan.iter()) {
        dropped_lines.push(apply_drop_plan_to_structured_line(line, keep_indexes));
    }

    let mut merged_lines = Vec::with_capacity(dropped_lines.len());
    let mut local_index = 0usize;
    while local_index < dropped_lines.len() {
        let (next_index, merge, prefix) = &bullet_plan[local_index];
        let line = dropped_lines[local_index].clone();
        if *merge && *next_index < dropped_lines.len() {
            let next_line = &dropped_lines[*next_index];
            let mut updated_spans = next_line.spans.clone();
            let prefix_text = if prefix.trim().is_empty() {
                "•".to_string()
            } else {
                prefix.trim().to_string()
            };
            if let Some(first_span) = updated_spans.first_mut() {
                first_span.text = format!("{} {}", prefix_text, first_span.text.trim_start());
            } else if let Some(src_span) = line.spans.first() {
                updated_spans.push(StructuredSpanRecord {
                    text: prefix_text,
                    size: src_span.size,
                    bold: src_span.bold,
                    italic: src_span.italic,
                    is_monospace: src_span.is_monospace,
                    bbox: None,
                });
            } else {
                updated_spans.push(StructuredSpanRecord {
                    text: prefix_text,
                    size: 0.0,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    bbox: None,
                });
            }
            merged_lines.push(rebuild_structured_line(
                updated_spans,
                next_line.math_kind.clone(),
                next_line.math_tex.clone(),
            ));
            local_index += 2;
            continue;
        }
        merged_lines.push(line);
        local_index += 1;
    }

    let mut keep_lines = vec![false; merged_lines.len()];
    for &line_index in keep_line_indexes {
        if let Some(keep) = keep_lines.get_mut(line_index) {
            *keep = true;
        }
    }
    let filtered_lines: Vec<StructuredLineRecord> = merged_lines
        .into_iter()
        .enumerate()
        .filter_map(|(line_index, line)| {
            keep_lines
                .get(line_index)
                .copied()
                .unwrap_or(false)
                .then_some(line)
        })
        .collect();
    rebuild_transformed_block(block, filtered_lines)
}

fn rebuild_transformed_block(
    block: &StructuredBlockRecord,
    filtered_lines: Vec<StructuredLineRecord>,
) -> Option<StructuredBlockRecord> {
    let has_structural_table = block
        .table_grid
        .as_ref()
        .map(|grid| !grid.is_empty())
        .unwrap_or(false);
    if filtered_lines.is_empty() && !has_structural_table {
        return None;
    }

    let mut raw_lines = Vec::with_capacity(filtered_lines.len());
    let mut line_sizes = Vec::with_capacity(filtered_lines.len());
    for line in &filtered_lines {
        let trimmed = line.text.trim();
        if !trimmed.is_empty() {
            raw_lines.push(trimmed.to_string());
        }
        line_sizes.push(structured_line_size(line.spans.as_slice()));
    }
    let text = raw_lines.join("\n");
    Some(StructuredBlockRecord {
        index: block.index,
        text,
        raw_lines,
        line_sizes,
        lines: filtered_lines,
        bbox: block.bbox,
        table_grid: block.table_grid.clone(),
        table_type: block.table_type.clone(),
        table_score: block.table_score,
        semantic_role: None,
    })
}

fn apply_drop_plan_to_structured_line(
    line: &StructuredLineRecord,
    keep_indexes: &[usize],
) -> StructuredLineRecord {
    if drop_plan_is_identity_for_line(line, keep_indexes) {
        return line.clone();
    }

    let mut new_spans = Vec::with_capacity(keep_indexes.len());
    for index in keep_indexes {
        if let Some(span) = line.spans.get(*index) {
            new_spans.push(span.clone());
        }
    }
    rebuild_structured_line(new_spans, line.math_kind.clone(), line.math_tex.clone())
}

fn transform_plan_is_identity(
    block: &StructuredBlockRecord,
    drop_plan: &TransformDropBlockPlan,
    bullet_plan: &TransformBulletBlockPlan,
    keep_line_indexes: &TransformLineKeepBlockPlan,
) -> bool {
    if keep_line_indexes.len() != block.lines.len() {
        return false;
    }
    if keep_line_indexes
        .iter()
        .enumerate()
        .any(|(line_index, kept_index)| *kept_index != line_index)
    {
        return false;
    }

    let drop_identity = block
        .lines
        .iter()
        .zip(drop_plan.iter())
        .all(|(line, keep_indexes)| {
            keep_indexes.len() == line.spans.len()
                && keep_indexes
                    .iter()
                    .enumerate()
                    .all(|(span_index, kept_index)| *kept_index == span_index)
        });
    if !drop_identity {
        return false;
    }

    bullet_plan
        .iter()
        .enumerate()
        .all(|(line_index, (next_index, merge, prefix))| {
            *next_index == line_index && !merge && prefix.trim().is_empty()
        })
}

fn bullet_plan_is_identity(bullet_plan: &TransformBulletBlockPlan) -> bool {
    bullet_plan
        .iter()
        .enumerate()
        .all(|(line_index, (next_index, merge, prefix))| {
            *next_index == line_index && !merge && prefix.trim().is_empty()
        })
}

fn keep_line_indexes_are_sorted_unique(keep_line_indexes: &TransformLineKeepBlockPlan) -> bool {
    keep_line_indexes.windows(2).all(|pair| pair[0] < pair[1])
}

fn drop_plan_is_identity_for_line(line: &StructuredLineRecord, keep_indexes: &[usize]) -> bool {
    keep_indexes.len() == line.spans.len()
        && keep_indexes
            .iter()
            .enumerate()
            .all(|(span_index, kept_index)| *kept_index == span_index)
}

fn normalized_text(text: &str) -> String {
    let trimmed = text.trim().to_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    normalize_spaces(&trimmed)
}

fn normalize_edge_text(text: &str) -> String {
    let normalized = normalized_text(text);
    if normalized.is_empty() {
        return String::new();
    }
    let without_page = EDGE_PAGE_NUM_RE.replace_all(&normalized, " ");
    let without_numbers = EDGE_NUMBER_RE.replace_all(&without_page, " ");
    let without_roman = EDGE_ROMAN_RE.replace_all(&without_numbers, " ");
    normalize_spaces(&without_roman)
}

fn similarity_ratio(a: &str, b: &str, edge_mode: bool) -> f64 {
    let left = if edge_mode {
        normalize_edge_text(a)
    } else {
        normalized_text(a)
    };
    let right = if edge_mode {
        normalize_edge_text(b)
    } else {
        normalized_text(b)
    };
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    if left == right {
        return 1.0;
    }
    if edge_mode && !edge_similarity_can_reach_threshold(left.as_str(), right.as_str(), 0.90) {
        return 0.0;
    }
    normalized_levenshtein(&left, &right)
}

fn edge_similarity_can_reach_threshold(left: &str, right: &str, threshold: f64) -> bool {
    let left_len = left.chars().count();
    let right_len = right.chars().count();
    let max_len = left_len.max(right_len);
    if max_len == 0 {
        return false;
    }
    let min_len = left_len.min(right_len);
    min_len as f64 / max_len as f64 >= threshold
}

fn max_consecutive_run(indexes: &[usize]) -> usize {
    if indexes.is_empty() {
        return 0;
    }
    let mut ordered = indexes.to_vec();
    ordered.sort_unstable();
    ordered.dedup();
    let mut run = 1usize;
    let mut best = 1usize;
    for pair in ordered.windows(2) {
        if pair[1] == pair[0] + 1 {
            run += 1;
            best = best.max(run);
        } else {
            run = 1;
        }
    }
    best
}

fn contains_llm_noise_phrase(text: &str) -> bool {
    let lower = text.to_lowercase();
    LLM_NOISE_PHRASES
        .iter()
        .any(|phrase| lower.contains(phrase))
}

fn normalize_spaces(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut normalized = String::with_capacity(trimmed.len());
    let mut last_was_space = false;
    for ch in trimmed.chars() {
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

fn looks_like_sentence_native(text: &str) -> bool {
    text.split_whitespace().count() >= 8 && text.chars().any(|ch| ".!?;:".contains(ch))
}

fn early_noise_score_native(text: &str) -> i32 {
    let mut score = 0i32;
    if STRUCT_ISBN_RE.is_match(text) {
        score += 3;
    }
    if STRUCT_COPYRIGHT_RE.is_match(text) {
        score += 3;
    }
    if STRUCT_PRICE_RE.is_match(text) {
        score += 1;
    }
    if STRUCT_URLISH_RE.is_match(text) {
        score += 1;
    }
    if STRUCT_HANDLE_RE.is_match(text) {
        score += 1;
    }
    if STRUCT_PROMO_RE.is_match(text) {
        score += 1;
    }
    score
}

fn is_furniture_like_native(
    text: &str,
    line_count: usize,
    page_index: usize,
    block_index: usize,
) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let norm = normalize_spaces(text).to_lowercase();
    if norm.is_empty() || page_index >= 4 || block_index >= 6 {
        return false;
    }
    if line_count > 4 || norm.chars().count() > 180 {
        return false;
    }
    if page_index > 0 && line_count > 2 && looks_like_sentence_native(text) {
        return false;
    }
    if page_index > 0 && norm.chars().count() > 72 && looks_like_sentence_native(text) {
        return false;
    }
    let score = early_noise_score_native(text);
    if score <= 0 {
        return false;
    }
    let has_urlish = STRUCT_URLISH_RE.is_match(text) || STRUCT_HANDLE_RE.is_match(text);
    let has_promo = STRUCT_PROMO_RE.is_match(text);
    if page_index == 0 && has_urlish && has_promo {
        return true;
    }
    if looks_like_sentence_native(text) && score < 3 {
        return false;
    }
    if page_index == 0 && score >= 2 {
        return true;
    }
    score >= 3
}

fn looks_tabular(text: &str) -> bool {
    let stripped = text.trim();
    if stripped.is_empty() {
        return false;
    }
    if stripped.contains('|') || stripped.contains('¦') || text.contains('\t') {
        return true;
    }
    if stripped.chars().count() > 140 || !has_table_gap(text) {
        return false;
    }
    let tokens: Vec<&str> = stripped.split_whitespace().collect();
    if tokens.len() < 2 {
        return false;
    }
    let numericish = tokens
        .iter()
        .filter(|token| token.chars().count() <= 18)
        .filter(|token| is_numericish(token.trim_matches(|c| "()[]".contains(c))))
        .count();
    let shortish = tokens
        .iter()
        .filter(|token| token.chars().count() <= 18)
        .count();
    numericish >= 1 || (shortish as f64 / tokens.len() as f64) >= 0.8
}

fn has_table_gap(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < 4 {
        return false;
    }
    for i in 0..chars.len() {
        if chars[i].is_whitespace() {
            continue;
        }
        let mut gap = 0usize;
        let mut j = i + 1;
        while j < chars.len() && chars[j].is_whitespace() {
            gap += 1;
            j += 1;
        }
        if gap >= 2 && j < chars.len() && !chars[j].is_whitespace() {
            return true;
        }
    }
    false
}

fn is_numericish(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let mut chars = token.chars();
    let first = chars.next().unwrap();
    let mut rest = token;
    if matches!(first, '$' | '€' | '£' | '+' | '-') {
        rest = chars.as_str();
    }
    let mut rest_chars = rest.chars();
    let first_rest = match rest_chars.next() {
        Some(ch) => ch,
        None => return false,
    };
    if !first_rest.is_ascii_digit() {
        return false;
    }
    rest_chars.all(|ch| ch.is_ascii_digit() || matches!(ch, ',' | '.' | '%' | ':' | '/' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_edge_detection_clusters_similar_lines() {
        let candidates = vec![
            "Report Header 1".to_string(),
            "Report Header 2".to_string(),
            "Report Header 3".to_string(),
            "Introduction".to_string(),
        ];
        let result = find_common_edge_texts(&candidates, 0.9);
        assert_eq!(result.first().map(String::as_str), Some("Report Header 1"));
    }

    #[test]
    fn edge_similarity_rejects_length_impossible_matches() {
        assert_eq!(
            similarity_ratio(
                "Black Hat Python chapter body with many unrelated words and sentences",
                "Black Hat Python",
                true,
            ),
            0.0
        );
        assert!(similarity_ratio("Report Header 1", "Report Header 2", true) >= 0.9);
    }

    #[test]
    fn apply_transform_records_drops_annual_report_footer_in_bottom_band() {
        let body = StructuredBlockRecord {
            index: 0,
            text: "Meaningful body text".to_string(),
            raw_lines: vec!["Meaningful body text".to_string()],
            line_sizes: vec![11.0],
            lines: vec![StructuredLineRecord {
                text: "Meaningful body text".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "Meaningful body text".to_string(),
                    size: 11.0,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            }],
            bbox: Some((40.0, 320.0, 280.0, 350.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        };
        let footer = StructuredBlockRecord {
            index: 1,
            text: "Patel Integrated Logistics Ltd. 55th Annual Report 2016 - 2017".to_string(),
            raw_lines: vec![
                "Patel Integrated Logistics Ltd. 55th Annual Report 2016 - 2017".to_string(),
            ],
            line_sizes: vec![10.0],
            lines: vec![StructuredLineRecord {
                text: "Patel Integrated Logistics Ltd. 55th Annual Report 2016 - 2017".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "Patel Integrated Logistics Ltd. 55th Annual Report 2016 - 2017"
                        .to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            }],
            bbox: Some((40.0, 760.0, 560.0, 790.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        };

        let (pages, _, _) =
            apply_document_transform_records(&[vec![body, footer]], false, "smart", true)
                .expect("transform");

        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].len(), 1);
        assert_eq!(pages[0][0].text, "Meaningful body text");
    }

    #[test]
    fn apply_transform_records_drops_company_name_footer_in_bottom_band() {
        let body = StructuredBlockRecord {
            index: 0,
            text: "Meaningful body text".to_string(),
            raw_lines: vec!["Meaningful body text".to_string()],
            line_sizes: vec![11.0],
            lines: vec![StructuredLineRecord {
                text: "Meaningful body text".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "Meaningful body text".to_string(),
                    size: 11.0,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            }],
            bbox: Some((40.0, 320.0, 280.0, 350.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        };
        let footer = StructuredBlockRecord {
            index: 1,
            text: "Patel Integrated Logistics Ltd.".to_string(),
            raw_lines: vec!["Patel Integrated Logistics Ltd.".to_string()],
            line_sizes: vec![10.0],
            lines: vec![StructuredLineRecord {
                text: "Patel Integrated Logistics Ltd.".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "Patel Integrated Logistics Ltd.".to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                    is_monospace: false,
                    bbox: None,
                }],
                math_kind: None,
                math_tex: None,
            }],
            bbox: Some((40.0, 760.0, 280.0, 790.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        };

        let (pages, _, _) =
            apply_document_transform_records(&[vec![body, footer]], false, "smart", true)
                .expect("transform");

        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].len(), 1);
        assert_eq!(pages[0][0].text, "Meaningful body text");
    }

    #[test]
    fn compact_transform_merges_bullet_prefix_line() {
        let page = vec![StructuredBlockRecord {
            index: 0,
            text: "•\nItem".to_string(),
            raw_lines: vec!["•".to_string(), "Item".to_string()],
            line_sizes: vec![11.0, 11.0],
            lines: vec![
                StructuredLineRecord {
                    text: "•".to_string(),
                    spans: vec![StructuredSpanRecord {
                        text: "•".to_string(),
                        size: 11.0,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        bbox: None,
                    }],
                    math_kind: None,
                    math_tex: None,
                },
                StructuredLineRecord {
                    text: "Item".to_string(),
                    spans: vec![StructuredSpanRecord {
                        text: "Item".to_string(),
                        size: 11.0,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        bbox: None,
                    }],
                    math_kind: None,
                    math_tex: None,
                },
            ],
            bbox: None,
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        }];
        let (pages, _, _) =
            apply_document_transform_records(&[page], false, "smart", false).expect("transform");
        assert_eq!(pages[0][0].lines[0].text, "• Item");
    }

    #[test]
    fn normalize_spaces_collapses_unicode_whitespace_without_regex() {
        assert_eq!(normalize_spaces(" \tA\u{00A0}\nB\u{2003} C  "), "A B C");
    }

    #[test]
    fn apply_transform_plan_returns_original_block_on_identity_plan() {
        let block = StructuredBlockRecord {
            index: 3,
            text: "Alpha\nBeta".to_string(),
            raw_lines: vec!["Alpha".to_string(), "Beta".to_string()],
            line_sizes: vec![11.0, 11.0],
            lines: vec![
                StructuredLineRecord {
                    text: "Alpha".to_string(),
                    spans: vec![StructuredSpanRecord {
                        text: "Alpha".to_string(),
                        size: 11.0,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        bbox: None,
                    }],
                    math_kind: None,
                    math_tex: None,
                },
                StructuredLineRecord {
                    text: "Beta".to_string(),
                    spans: vec![StructuredSpanRecord {
                        text: "Beta".to_string(),
                        size: 11.0,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        bbox: None,
                    }],
                    math_kind: None,
                    math_tex: None,
                },
            ],
            bbox: Some((0.0, 0.0, 10.0, 10.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        };

        let transformed = apply_transform_plan_to_structured_block(
            &block,
            &vec![vec![0], vec![0]],
            &vec![(0, false, String::new()), (1, false, String::new())],
            &vec![0, 1],
        )
        .expect("identity plan should keep block");

        assert_eq!(transformed, block);
    }

    #[test]
    fn apply_transform_plan_filters_lines_without_bullet_merge() {
        let block = StructuredBlockRecord {
            index: 4,
            text: "Alpha\nBullet\nGamma".to_string(),
            raw_lines: vec![
                "Alpha".to_string(),
                "Bullet".to_string(),
                "Gamma".to_string(),
            ],
            line_sizes: vec![11.0, 11.0, 11.0],
            lines: vec![
                StructuredLineRecord {
                    text: "Alpha".to_string(),
                    spans: vec![StructuredSpanRecord {
                        text: "Alpha".to_string(),
                        size: 11.0,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        bbox: None,
                    }],
                    math_kind: None,
                    math_tex: None,
                },
                StructuredLineRecord {
                    text: "Bullet".to_string(),
                    spans: vec![
                        StructuredSpanRecord {
                            text: "Bul".to_string(),
                            size: 11.0,
                            bold: false,
                            italic: false,
                            is_monospace: false,
                            bbox: None,
                        },
                        StructuredSpanRecord {
                            text: "let".to_string(),
                            size: 11.0,
                            bold: false,
                            italic: false,
                            is_monospace: false,
                            bbox: None,
                        },
                    ],
                    math_kind: None,
                    math_tex: None,
                },
                StructuredLineRecord {
                    text: "Gamma".to_string(),
                    spans: vec![StructuredSpanRecord {
                        text: "Gamma".to_string(),
                        size: 11.0,
                        bold: false,
                        italic: false,
                        is_monospace: false,
                        bbox: None,
                    }],
                    math_kind: None,
                    math_tex: None,
                },
            ],
            bbox: Some((0.0, 0.0, 10.0, 10.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        };

        let transformed = apply_transform_plan_to_structured_block(
            &block,
            &vec![vec![0], vec![1], vec![0]],
            &vec![
                (0, false, String::new()),
                (1, false, String::new()),
                (2, false, String::new()),
            ],
            &vec![0, 1],
        )
        .expect("filtered plan should keep block");

        assert_eq!(transformed.text, "Alpha\nlet");
        assert_eq!(
            transformed.raw_lines,
            vec!["Alpha".to_string(), "let".to_string()]
        );
        assert_eq!(transformed.lines.len(), 2);
        assert_eq!(transformed.lines[1].text, "let");
    }
}
