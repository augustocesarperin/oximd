use std::collections::HashMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

pub use oximd_core::Error;
use oximd_core::{ConvertPaths, ConvertRequest, DocumentReport, Options, run_bounded};
pub use oximd_document::document_info;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

mod cache;
pub mod extraction;
mod pipeline;
mod publication;
use cache::cache_store_folder;
pub use cache::{
    cache_clear_all, cache_get_markdown, cache_key, cache_store_index, cache_store_markdown,
    cached_index,
};
pub use publication::write_cached_markdown;
#[cfg(test)]
mod test_pdf;

pub use pipeline::time_conversion_phases;

pub const DEFAULT_CACHE_DIR: &str = ".oximd/cache";
const COPY_NAME: &str = "text.md";
const MAX_FILES_LOOKED_AT: usize = 200_000;

const DOCUMENT_EXTENSIONS: [&str; 23] = [
    "pdf", "epub", "html", "htm", "xhtml", "docx", "docm", "dotx", "dotm", "doc", "xlsx", "xlsm",
    "xltx", "xltm", "xls", "pptx", "pptm", "ppsx", "ppsm", "potx", "potm", "ppt", "pps",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcrBackendStatus {
    pub name: &'static str,
    pub available: bool,
    pub detail: String,
    pub languages: Vec<String>,
}

/// Whether a file of a folder is a document. Office lays a "~$Report.docx" beside an open one.
pub fn is_document(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default();
    let ending = path.extension().unwrap_or_default();
    !name.as_encoded_bytes().starts_with(b"~$")
        && DOCUMENT_EXTENSIONS
            .iter()
            .any(|known| ending.eq_ignore_ascii_case(known))
}

pub fn files_below(folder: &Path) -> Result<Vec<fs::DirEntry>, Error> {
    let mut folders = vec![folder.to_path_buf()];
    let mut files = Vec::new();
    let mut looked_at = 0;
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            looked_at += 1;
            if looked_at > MAX_FILES_LOOKED_AT {
                return Err(Error::Conversion(format!(
                    "the folder holds more than {MAX_FILES_LOOKED_AT} files; name a smaller one"
                )));
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            match entry.file_type() {
                _ if name.starts_with('.') => {}
                Ok(kind) if kind.is_dir() && name.ends_with("_assets") => {}
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(_) => files.push(entry),
                Err(_) => {}
            }
        }
    }
    Ok(files)
}

pub fn has_pages(input: &Path) -> bool {
    let input = input.to_string_lossy();
    !extraction::office::file_looks_like_office(&input)
        && !extraction::epub::file_looks_like_epub(&input)
        && !extraction::html::file_looks_like_html(&input)
}

pub fn default_cache_dir() -> PathBuf {
    cache_dir_from(std::env::var_os("OXIMD_CACHE_DIR"), dirs_home())
}

fn cache_dir_from(chosen: Option<std::ffi::OsString>, home: Option<PathBuf>) -> PathBuf {
    let chosen = chosen.filter(|folder| !folder.is_empty());
    chosen.map_or_else(
        || home.unwrap_or(PathBuf::from(".")).join(DEFAULT_CACHE_DIR),
        PathBuf::from,
    )
}

/// A destination may be an alias of the input, including a hard link.
pub fn check_output_path(input: &Path, output: &Path) -> Result<(), Error> {
    if input == output || (output.try_exists()? && same_file::is_same_file(input, output)?) {
        return Err(Error::Conversion(format!(
            "refusing to overwrite the input file: {}",
            input.display()
        )));
    }
    Ok(())
}

pub fn convert_path(
    input_pdf: &str,
    output_md: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> Result<String, Error> {
    convert_request(&conversion_request(
        input_pdf,
        output_md,
        pdf_password,
        options,
    ))
}

pub fn conversion_request(
    input_pdf: &str,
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
        input_pdf: input_pdf.to_string(),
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
    guarded(|| publication::convert(request))
}

/// A crash on a file is an error of that file, not the end of the program that asked for it.
fn guarded<T>(work: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(Error::Conversion("conversion crashed on this file".into())))
}

pub fn read_path(
    input_pdf: &str,
    pdf_password: Option<&str>,
    options: Options,
) -> Result<String, Error> {
    guarded(|| pipeline::read_path(input_pdf, pdf_password, &options))
}

pub fn converted_copy(input: &Path, cache_dir: &Path, options: Options) -> Result<PathBuf, Error> {
    let build = build_fingerprint().unwrap_or(env!("CARGO_PKG_VERSION"));
    let options_hash = format!("{build}:{}", options.cache_key()?);
    let key = cache_key(input, &options_hash).map_err(|error| Error::opening(input, error))?;
    let folder = cache_store_folder(cache_dir, &key, |folder| {
        let text = folder.join(COPY_NAME);
        if text.is_file() {
            return Ok(());
        }
        convert_path(
            &input.to_string_lossy(),
            &text.to_string_lossy(),
            None,
            options,
        )
        .map(drop)
    })?;
    Ok(folder.join(COPY_NAME))
}

pub fn inspect_path(input_pdf: &str, pdf_password: Option<&str>) -> Result<DocumentReport, Error> {
    Ok(DocumentReport {
        info: document_info(input_pdf, pdf_password)?,
        audit: pipeline::audit_path(input_pdf, pdf_password, &Options::default())?,
    })
}

pub fn markdown_output_paths(inputs: &[PathBuf], output_dir: Option<&Path>) -> Vec<PathBuf> {
    let folder = |input: &PathBuf| match output_dir {
        Some(dir) => dir.to_path_buf(),
        None => input.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    let lowercase =
        |name: Option<&std::ffi::OsStr>| name.unwrap_or_default().to_string_lossy().to_lowercase();
    let mut stems: HashMap<(PathBuf, String), usize> = HashMap::new();
    for input in inputs {
        *stems
            .entry((folder(input), lowercase(input.file_stem())))
            .or_default() += 1;
    }
    let mut reserved = HashMap::with_capacity(inputs.len());
    let mut names = Vec::with_capacity(inputs.len());
    for input in inputs {
        let dir = folder(input);
        let name = if stems[&(dir.clone(), lowercase(input.file_stem()))] > 1 {
            input.file_name()
        } else {
            input.file_stem()
        }
        .unwrap_or_default()
        .to_string_lossy();
        let key = (dir, name.to_lowercase());
        reserved.insert(key.clone(), 0usize);
        names.push((key, name));
    }
    names
        .into_iter()
        .map(|(key, name)| {
            let (dir, lower) = &key;
            let mut n = reserved[&key] + 1;
            if n > 1 {
                while reserved.contains_key(&(dir.clone(), format!("{lower}-{n}"))) {
                    n += 1;
                }
            }
            let output = if n == 1 {
                dir.join(format!("{name}.md"))
            } else {
                dir.join(format!("{name}-{n}.md"))
            };
            reserved.insert(key, n);
            output
        })
        .collect()
}

pub fn build_fingerprint() -> Option<&'static str> {
    static FINGERPRINT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FINGERPRINT
        .get_or_init(|| fingerprint_of(&std::env::current_exe().ok()?))
        .as_deref()
}

fn fingerprint_of(program: &Path) -> Option<String> {
    let about = fs::metadata(program).ok()?;
    let changed = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let (version, size) = (env!("CARGO_PKG_VERSION"), about.len());
    Some(format!("{version}-{size}-{}", changed.as_nanos()))
}

pub fn ocr_backends() -> Vec<OcrBackendStatus> {
    let built_in = OcrBackendStatus {
        name: "built-in",
        available: true,
        detail: "Latin letters, nothing to install".to_string(),
        languages: oximd_ocr::LANGUAGES.map(str::to_string).to_vec(),
    };
    vec![built_in, tesseract_status()]
}

fn tesseract_status() -> OcrBackendStatus {
    let first_line = |text: &[u8]| {
        let text = String::from_utf8_lossy(text);
        text.lines().next().unwrap_or_default().trim().to_string()
    };
    let version = run_bounded(Command::new("tesseract").arg("--version"), PROBE_TIMEOUT);
    let (available, detail) = match version {
        Ok(output) if output.status.success() => (true, first_line(&output.stdout)),
        Ok(output) => {
            let reason = first_line(&output.stderr);
            (false, format!("tesseract --version failed: {reason}"))
        }
        Err(err) => (false, format!("not found on PATH: {err}")),
    };
    OcrBackendStatus {
        name: "tesseract",
        available,
        detail,
        languages: if available {
            inspect_tesseract_languages()
        } else {
            Vec::new()
        },
    }
}

fn inspect_tesseract_languages() -> Vec<String> {
    let Ok(output) = run_bounded(Command::new("tesseract").arg("--list-langs"), PROBE_TIMEOUT)
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    parse_tesseract_language_list(combined.as_str())
}

fn parse_tesseract_language_list(output: &str) -> Vec<String> {
    let mut languages = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| {
            !line
                .to_ascii_lowercase()
                .starts_with("list of available languages")
        })
        .filter(|line| {
            line.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        })
        .map(str::to_string)
        .collect::<Vec<_>>();
    languages.sort();
    languages.dedup();
    languages
}

fn dirs_home() -> Option<PathBuf> {
    home_from(std::env::var_os("USERPROFILE"), std::env::var_os("HOME"))
}

fn home_from(
    user_profile: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    [user_profile, home]
        .into_iter()
        .flatten()
        .find(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::DocumentAudit;
    use std::path::Path;

    #[test]
    fn documents_are_known_by_their_ending_and_lock_files_are_none() {
        for name in [
            "Book.PDF",
            "a.b/novel.epub",
            "page.html",
            "Report.docx",
            "Sales.XLSX",
            "Old report.doc",
        ] {
            assert!(is_document(Path::new(name)), "{name}");
        }
        for name in ["photo.png", "folder", "~$Report.docx", "text.md", ".pdf"] {
            assert!(!is_document(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn a_crash_on_a_file_is_an_error_of_that_file() {
        let crashed = guarded(|| -> Result<String, Error> { panic!("broken file") });

        assert_eq!(
            crashed.unwrap_err().to_string(),
            "conversion crashed on this file"
        );
        assert_eq!(guarded(|| Ok(1)).unwrap(), 1);
    }

    #[test]
    fn a_program_that_was_built_again_has_another_fingerprint() {
        let name = format!("oximd-build-{}", std::process::id());
        let program = std::env::temp_dir().join(name);
        fs::write(&program, "one").unwrap();
        let first = fingerprint_of(&program).unwrap();
        assert_eq!(fingerprint_of(&program).unwrap(), first);

        fs::write(&program, "other").unwrap();
        let second = fingerprint_of(&program).unwrap();
        let file = fs::File::options().write(true).open(&program).unwrap();
        file.set_modified(UNIX_EPOCH).unwrap();
        let third = fingerprint_of(&program).unwrap();
        fs::remove_file(&program).unwrap();

        assert_ne!(first, second);
        assert_ne!(second, third);
        assert!(build_fingerprint().is_some());
    }

    #[test]
    fn an_empty_home_variable_does_not_count_as_a_home() {
        let set = |value: &str| Some(std::ffi::OsString::from(value));

        assert_eq!(
            home_from(set(""), set("/home/reader")),
            Some(PathBuf::from("/home/reader"))
        );
        assert_eq!(
            home_from(set("C:\\Users\\reader"), set("/home/reader")),
            Some(PathBuf::from("C:\\Users\\reader"))
        );
        assert_eq!(home_from(set(""), set("")), None);
        assert_eq!(home_from(None, None), None);
    }

    #[test]
    fn batch_names_never_reuse_a_numbered_destination() {
        let inputs = ["a.pdf", "a.html", "a.pdf.epub", "A.PDF-2.html", "b.pdf"].map(PathBuf::from);
        let outputs = markdown_output_paths(&inputs, Some(Path::new("out")));
        assert_eq!(
            outputs,
            [
                "out/a.pdf.md",
                "out/a.html.md",
                "out/a.pdf-3.md",
                "out/A.PDF-2.md",
                "out/b.md"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn documents_sharing_a_name_get_markdown_files_that_do_not_collide() {
        let inputs: Vec<PathBuf> = ["books/a.pdf", "books/a.epub", "books/b.pdf", "notes/b.pdf"]
            .into_iter()
            .map(PathBuf::from)
            .collect();

        assert_eq!(
            markdown_output_paths(&inputs, Some(Path::new("out"))),
            [
                "out/a.pdf.md",
                "out/a.epub.md",
                "out/b.pdf.md",
                "out/b.pdf-2.md"
            ]
            .map(PathBuf::from)
        );
        assert_eq!(
            markdown_output_paths(&inputs, None),
            [
                "books/a.pdf.md",
                "books/a.epub.md",
                "books/b.md",
                "notes/b.md"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn the_cache_is_in_the_home_folder_unless_another_is_chosen() {
        let folder = |chosen: Option<&str>| {
            let folder = cache_dir_from(chosen.map(Into::into), Some("/home/ana".into()));
            folder.to_string_lossy().replace('\\', "/")
        };
        assert_eq!(folder(None), "/home/ana/.oximd/cache");
        assert_eq!(folder(Some("")), "/home/ana/.oximd/cache");
        assert_eq!(folder(Some("/data/cache")), "/data/cache");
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

    #[test]
    fn the_built_in_reader_is_always_there_and_tesseract_is_looked_for() {
        let backends = ocr_backends();
        assert_eq!(backends[0].name, "built-in");
        assert!(backends[0].available);
        assert_eq!(backends[1].name, "tesseract");
    }

    #[test]
    fn parse_tesseract_language_list_ignores_header_and_sorts_codes() {
        let languages = parse_tesseract_language_list(
            "List of available languages in \"C:\\Program Files\\Tesseract-OCR/tessdata/\" (3):\r\npor\r\neng\r\nosd\r\n",
        );

        assert_eq!(languages, vec!["eng", "osd", "por"]);
    }
}
