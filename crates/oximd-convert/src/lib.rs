use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

pub use oximd_core::Error;
use oximd_core::{ConvertPaths, ConvertRequest, DocumentReport, Options};
pub use oximd_pdf::document_info;

mod cache;
mod files;
mod formats;
mod layout;
mod ocr;
mod output_files;
mod pipeline;
pub use cache::{
    DEFAULT_CACHE_DIR, build_fingerprint, cache_clear_all, cache_get_markdown, cache_key,
    cache_store_index, cache_store_markdown, cached_index, converted_copy, default_cache_dir,
};
pub use files::{check_output_path, files_below, has_pages, is_document, markdown_output_paths};
pub use formats::html::file_looks_like_html;
pub use ocr::{OcrBackendStatus, ocr_backends, uses_external_reader};
pub use output_files::write_cached_markdown;
#[cfg(test)]
mod test_pdf;

pub use pipeline::time_conversion_phases;

pub fn convert_path(
    input: &str,
    output_md: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> Result<String, Error> {
    convert_request(&conversion_request(input, output_md, pdf_password, options))
}

pub fn conversion_request(
    input: &str,
    output_md: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> ConvertRequest {
    let output_path = Path::new(output_md);
    let sibling = |enabled: bool, suffix: &str| {
        enabled.then(|| {
            let stem = output_path
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("out");
            output_path
                .with_file_name(format!("{stem}.{suffix}"))
                .to_string_lossy()
                .into_owned()
        })
    };
    ConvertRequest {
        input: input.to_string(),
        pdf_password: pdf_password.map(str::to_string),
        paths: ConvertPaths {
            output_md: output_md.to_string(),
            output_json: sibling(options.export_json, "structured.json"),
            output_chunks: sibling(options.export_chunks, "chunks.json"),
            output_audit: sibling(options.export_audit, "audit.json"),
            output_compare: sibling(options.compare, "compare.html"),
        },
        options,
    }
}

pub fn convert_request(request: &ConvertRequest) -> Result<String, Error> {
    guarded(|| output_files::convert(request))
}

/// A crash on a file is an error of that file, not the end of the program that asked for it.
fn guarded<T>(work: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(Error::Conversion("conversion crashed on this file".into())))
}

pub fn read_path(
    input: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> Result<String, Error> {
    guarded(|| pipeline::read_path(input, pdf_password, &options))
}

pub fn inspect_path(input: &str, pdf_password: Option<&str>) -> Result<DocumentReport, Error> {
    Ok(DocumentReport {
        info: document_info(input, pdf_password)?,
        audit: pipeline::audit_path(input, pdf_password, &Options::default())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::DocumentAudit;
    use std::path::Path;

    #[test]
    fn a_crash_on_a_file_is_an_error_of_that_file() {
        let crashed = guarded(|| -> Result<String, Error> { panic!("broken file") });

        assert_eq!(
            crashed.unwrap_err().to_string(),
            "conversion crashed on this file"
        );
        assert_eq!(guarded(|| Ok(1)).unwrap(), 1);
    }

    fn fixture_path(name: &str) -> String {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn the_report_of_a_file_holds_what_it_is_and_its_audit() {
        let report = inspect_path(&fixture_path("dummy.pdf"), None).expect("inspect");
        assert_eq!(report.info.filename, "dummy.pdf");
        assert_eq!(report.info.page_count, 1);
        assert_eq!(report.audit.pages.len(), 1);
        assert!(report.audit.warnings.is_empty());
    }

    #[test]
    fn the_report_of_a_file_says_what_its_conversion_says() {
        for name in [
            "dummy.pdf",
            "multi-column-interleaved.pdf",
            "scientific-math-mixed.pdf",
            "table-ambiguous-review.pdf",
            "table-borderless-whitespace.pdf",
            "table-numeric-misaligned.pdf",
        ] {
            let input = fixture_path(name);
            let folder = tempfile::tempdir().expect("folder");
            let output = folder.path().join("out.md").to_string_lossy().into_owned();
            let options = Options {
                export_audit: true,
                ..Options::default()
            };
            let request = conversion_request(&input, &output, None, options);
            convert_request(&request).expect("convert");
            let exported = std::fs::read(request.paths.output_audit.unwrap()).expect("audit file");
            let exported: DocumentAudit = serde_json::from_slice(&exported).expect("audit");
            let quick = inspect_path(&input, None).expect("inspect").audit;
            assert_eq!(quick.warnings, exported.warnings, "{name}");
            assert_eq!(quick.pages, exported.pages, "{name}");
        }
    }

    fn report_with_dotted_pages_and_ragged_tables() -> String {
        use crate::test_pdf::{Font, pdf_of_pages, text};

        let topics = ["sales", "costs", "staff", "stock", "loans", "plants"];
        let prose = |page: usize| {
            let topic = topics[page % topics.len()];
            let mut runs = vec![text(
                Font::HelveticaBold,
                14.0,
                54.0,
                72.0,
                format!("Review of {topic}"),
            )];
            for line in 0..18 {
                runs.push(text(
                    Font::Helvetica,
                    11.0,
                    54.0,
                    110.0 + 15.0 * line as f64,
                    format!("The board looked at {topic} in part {line} and agreed on the plan for the coming year."),
                ));
            }
            runs
        };
        let dots = || {
            vec![text(
                Font::Helvetica,
                11.0,
                54.0,
                400.0,
                ". . . . . . . . . . . . . . . .",
            )]
        };
        let table = |page: usize| {
            let mut runs = vec![text(
                Font::HelveticaBold,
                14.0,
                54.0,
                72.0,
                format!("Schedule {page}"),
            )];
            let rows = [
                "Unit           Owner        Due        Status note",
                "north-plant    Maya         12:30      manual  review needed",
                "south-plant    Leon                    waiting on upstream ack",
                "east-plant     Priya        16:45      ready if table aligns",
                "west-plant     Nora         18:00      hold until numeric fix",
            ];
            for (line, row) in rows.iter().enumerate() {
                runs.push(text(
                    Font::Courier,
                    10.0,
                    54.0,
                    110.0 + 15.0 * line as f64,
                    *row,
                ));
            }
            runs
        };
        let pages: Vec<_> = (0..12)
            .map(|page| match page {
                3 | 8 => dots(),
                5 | 6 | 10 => table(page),
                _ => prose(page),
            })
            .collect();
        let path = std::env::temp_dir().join(format!(
            "oximd-report-{}-{:?}.pdf",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, pdf_of_pages(&pages)).expect("write report");
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_report_with_dotted_pages_and_ragged_tables_asks_for_table_review_not_ocr() {
        let report = report_with_dotted_pages_and_ragged_tables();
        let audit = inspect_path(&report, None).expect("inspect").audit;
        let _ = std::fs::remove_file(&report);

        assert!(!audit.ocr_recommended);
        assert!(audit.warns_of("document_tables"), "{:?}", audit.warnings);
        let columns = audit.warns_of("document_reading_order");
        assert!(!columns, "{:?}", audit.warnings);
    }
}
