use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use oximd_core::{
    Error, StructuredBlockRecord, StructuredLineRecord, StructuredSpanRecord, run_bounded,
};
use oximd_document::{
    render_pdf_pages_to_png_for_ocr as render_pdf_pages_to_png_for_ocr_crate,
    render_pdf_selected_pages_to_png_for_ocr as render_pdf_selected_pages_to_png_for_ocr_crate,
};
use rayon::prelude::*;

use crate::pipeline::median_size;

const TESSERACT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

struct TesseractWord {
    left: f64,
    top: f64,
    height: f64,
    text: String,
}

pub(crate) struct TesseractExtractionOptions<'a> {
    pub(crate) preview_only: bool,
    pub(crate) language: Option<&'a str>,
    pub(crate) tessdata_dir: Option<&'a str>,
}

pub(crate) fn build_tesseract_tsv_args(
    image_path: &str,
    language: Option<&str>,
    tessdata_dir: Option<&str>,
) -> Vec<String> {
    let mut args = vec![image_path.to_string(), "stdout".to_string()];
    if let Some(language) = language.map(str::trim).filter(|value| !value.is_empty()) {
        args.push("-l".to_string());
        args.push(language.to_string());
    }
    if let Some(tessdata_dir) = tessdata_dir
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        args.push("--tessdata-dir".to_string());
        args.push(tessdata_dir.to_string());
    }
    args.push("tsv".to_string());
    args
}

pub(crate) fn run_tesseract_tsv_cli(
    image_path: &str,
    language: Option<&str>,
    tessdata_dir: Option<&str>,
) -> Result<String, Error> {
    let args = build_tesseract_tsv_args(image_path, language, tessdata_dir);
    let output = run_bounded(
        Command::new("tesseract")
            .args(args)
            .env("OMP_THREAD_LIMIT", "1"),
        TESSERACT_TIMEOUT,
    )
    .map_err(|err| Error::launching("tesseract", err))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = stderr
        .lines()
        .next()
        .filter(|line| !line.trim().is_empty())
        .or_else(|| stdout.lines().next().filter(|line| !line.trim().is_empty()))
        .unwrap_or("tesseract failed");
    Err(Error::Ocr(format!(
        "tesseract exited with status {:?}: {detail}",
        output.status.code()
    )))
}

pub(crate) fn extract_tesseract_document_from_pdf_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    tmpdir: &Path,
    options: TesseractExtractionOptions<'_>,
) -> Result<Vec<Vec<StructuredBlockRecord>>, Error> {
    let limit = if options.preview_only { 3 } else { usize::MAX };
    let dpi = if options.preview_only { 200 } else { 300 };
    let image_jobs =
        render_pdf_pages_to_png_for_ocr_crate(input_pdf, pdf_password, limit, dpi, tmpdir)?;

    let mut page_results = image_jobs
        .into_par_iter()
        .map(|(page_index, image_path)| {
            let tsv = run_tesseract_tsv_cli(&image_path, options.language, options.tessdata_dir)?;
            let (page_struct, _) = parse_tesseract_tsv_page(&tsv);
            Ok::<(usize, Vec<StructuredBlockRecord>), Error>((page_index, page_struct))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    page_results.sort_by_key(|(page_index, _)| *page_index);
    Ok(page_results
        .into_iter()
        .map(|(_, page_struct)| page_struct)
        .collect())
}

pub(crate) fn extract_selected_tesseract_pages_from_pdf_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    page_indexes: &[usize],
    tmpdir: &Path,
    options: TesseractExtractionOptions<'_>,
) -> Result<Vec<(usize, Vec<StructuredBlockRecord>)>, Error> {
    let dpi = if options.preview_only { 200 } else { 300 };
    let image_jobs = render_pdf_selected_pages_to_png_for_ocr_crate(
        input_pdf,
        pdf_password,
        page_indexes,
        dpi,
        tmpdir,
    )?;

    let mut page_results = image_jobs
        .into_par_iter()
        .map(|(page_index, image_path)| {
            let tsv = run_tesseract_tsv_cli(&image_path, options.language, options.tessdata_dir)?;
            let (page_struct, _) = parse_tesseract_tsv_page(&tsv);
            Ok::<(usize, Vec<StructuredBlockRecord>), Error>((page_index, page_struct))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    page_results.sort_by_key(|(page_index, _)| *page_index);
    Ok(page_results)
}

pub(crate) fn parse_tesseract_tsv_page(tsv: &str) -> (Vec<StructuredBlockRecord>, Vec<f64>) {
    let mut lines = tsv.lines();
    let Some(header) = lines.next() else {
        return (Vec::new(), Vec::new());
    };
    if !header.contains("text") {
        return (Vec::new(), Vec::new());
    }
    let mut groups: HashMap<(i32, i32, i32), Vec<TesseractWord>> = HashMap::new();
    for line in lines {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let text = cols[11].trim().to_string();
        if text.is_empty() {
            continue;
        }
        let block_num = cols[2].parse::<i32>().unwrap_or(0);
        let paragraph_num = cols[3].parse::<i32>().unwrap_or(0);
        let line_num = cols[4].parse::<i32>().unwrap_or(0);
        let left = cols[6].parse::<f64>().unwrap_or(0.0);
        let top = cols[7].parse::<f64>().unwrap_or(0.0);
        let height = cols[9].parse::<f64>().unwrap_or(0.0);
        groups
            .entry((block_num, paragraph_num, line_num))
            .or_default()
            .push(TesseractWord {
                left,
                top,
                height,
                text,
            });
    }
    if groups.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut ordered_keys: Vec<(i32, i32, i32)> = groups.keys().copied().collect();
    ordered_keys.sort_by(|a, b| {
        let top_a = groups
            .get(a)
            .and_then(|words| words.iter().map(|word| word.top).reduce(f64::min))
            .unwrap_or(0.0);
        let top_b = groups
            .get(b)
            .and_then(|words| words.iter().map(|word| word.top).reduce(f64::min))
            .unwrap_or(0.0);
        a.0.cmp(&b.0).then_with(|| top_a.total_cmp(&top_b))
    });
    let mut page = Vec::new();
    let mut page_sizes = Vec::new();
    let mut current_block_num: Option<i32> = None;
    let mut block_index = 0usize;
    let mut raw_lines = Vec::new();
    let mut line_sizes = Vec::new();
    let mut native_lines = Vec::new();
    for key in ordered_keys {
        let block_num = key.0;
        let mut words = groups.remove(&key).unwrap_or_default();
        if words.is_empty() {
            continue;
        }
        let heights: Vec<f64> = words.iter().map(|word| word.height).collect();
        let size_est = median_size(heights);
        words.sort_by(|a, b| a.left.total_cmp(&b.left));
        let line_text = words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let trimmed = line_text.trim().to_string();
        if trimmed.is_empty() {
            continue;
        }
        if current_block_num.is_none() {
            current_block_num = Some(block_num);
        }
        if current_block_num != Some(block_num) {
            if !native_lines.is_empty() {
                page.push(StructuredBlockRecord {
                    index: block_index,
                    text: raw_lines.join("\n").trim().to_string(),
                    raw_lines: std::mem::take(&mut raw_lines),
                    line_sizes: std::mem::take(&mut line_sizes),
                    lines: std::mem::take(&mut native_lines),
                    bbox: None,
                    table_grid: None,
                    table_type: None,
                    table_score: 0.0,
                    semantic_role: None,
                });
                block_index += 1;
            }
            current_block_num = Some(block_num);
        }
        raw_lines.push(trimmed.clone());
        line_sizes.push(size_est);
        page_sizes.push(size_est);
        native_lines.push(StructuredLineRecord {
            text: trimmed.clone(),
            spans: vec![StructuredSpanRecord {
                text: trimmed,
                size: size_est,
                bold: false,
                italic: false,
                is_monospace: false,
                bbox: None,
            }],
            math_kind: None,
            math_tex: None,
        });
    }
    if !native_lines.is_empty() {
        page.push(StructuredBlockRecord {
            index: block_index,
            text: raw_lines.join("\n").trim().to_string(),
            raw_lines,
            line_sizes,
            lines: native_lines,
            bbox: None,
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        });
    }
    (page, page_sizes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TSV_HEADER: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

    fn tsv(words: &[(u32, u32, u32, u32, u32, &str)]) -> String {
        let mut out = String::from(TSV_HEADER);
        out.push_str("\n2\t1\t1\t0\t0\t0\t0\t0\t600\t800\t-1\t");
        for (index, &(block, paragraph, line, left, top, text)) in words.iter().enumerate() {
            out.push_str(&format!(
                "\n5\t1\t{block}\t{paragraph}\t{line}\t{}\t{left}\t{top}\t40\t12\t96\t{text}",
                index + 1
            ));
        }
        out
    }

    #[test]
    fn tesseract_words_become_lines_in_reading_order_and_blocks() {
        let page = tsv(&[
            (1, 1, 1, 120, 50, "world"),
            (1, 1, 1, 60, 50, "Hello"),
            (1, 1, 2, 60, 70, "again"),
            (2, 1, 1, 60, 200, "Second"),
            (2, 1, 1, 120, 200, "block"),
        ]);

        let (blocks, sizes) = parse_tesseract_tsv_page(&page);

        let texts: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
        assert_eq!(texts, ["Hello world\nagain", "Second block"]);
        assert_eq!(sizes, [12.0, 12.0, 12.0]);
        assert_eq!(blocks[1].index, 1);
    }

    #[test]
    fn two_paragraphs_of_one_block_keep_their_first_lines_apart() {
        let page = tsv(&[
            (1, 1, 1, 60, 50, "First"),
            (1, 1, 1, 120, 50, "paragraph"),
            (1, 2, 1, 60, 90, "Second"),
            (1, 2, 1, 120, 90, "paragraph"),
        ]);

        let (blocks, _) = parse_tesseract_tsv_page(&page);

        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].raw_lines, ["First paragraph", "Second paragraph"]);
    }

    #[test]
    fn rows_without_words_or_without_a_header_give_no_text() {
        assert_eq!(parse_tesseract_tsv_page("").0.len(), 0);
        assert_eq!(
            parse_tesseract_tsv_page("5\t1\t1\t1\t1\t1\t60\t50\t40\t12\t96\tWord")
                .0
                .len(),
            0
        );
        let blank_words = tsv(&[(1, 1, 1, 60, 50, " "), (1, 1, 1, 90, 50, "")]);
        assert_eq!(parse_tesseract_tsv_page(&blank_words).0.len(), 0);
        let short_row = format!("{TSV_HEADER}\n5\t1\t1\t1\t1");
        assert_eq!(parse_tesseract_tsv_page(&short_row).0.len(), 0);
    }

    #[test]
    fn build_tesseract_tsv_args_includes_language_and_tessdata_dir() {
        assert_eq!(
            build_tesseract_tsv_args("page.png", Some(" eng+por "), Some(" C:\\tessdata ")),
            vec![
                "page.png",
                "stdout",
                "-l",
                "eng+por",
                "--tessdata-dir",
                "C:\\tessdata",
                "tsv"
            ]
        );
    }

    #[test]
    fn build_tesseract_tsv_args_omits_blank_language_options() {
        assert_eq!(
            build_tesseract_tsv_args("page.png", Some(" "), None),
            vec!["page.png", "stdout", "tsv"]
        );
    }
}
