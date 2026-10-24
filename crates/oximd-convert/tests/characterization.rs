//! Characterization tests: the Markdown, structured JSON, chunks and audit each sample PDF in
//! `fixtures/` converts to today, kept in `fixtures/expected/`. Any change in what a sample turns
//! into fails here. When the change is intended, run the tests with `OXIMD_BLESS=1` to record
//! the new output, and review the diff of `fixtures/expected/` with the change.

use std::fs;
use std::path::{Path, PathBuf};

const SAMPLES: &[(&str, Option<&str>)] = &[
    ("dummy", None),
    ("dummy-encrypted", Some("123456")),
    ("multi-column-interleaved", None),
    ("scientific-math-mixed", None),
    ("table-ambiguous-review", None),
    ("table-borderless-whitespace", None),
    ("table-numeric-misaligned", None),
];

const OUTPUTS: &[&str] = &["md", "structured.json", "chunks.json", "audit.json"];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn read_text(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n")
}

#[test]
fn samples_convert_as_recorded() {
    let bless = std::env::var_os("OXIMD_BLESS").is_some();
    let scratch =
        std::env::temp_dir().join(format!("oximd-characterization-{}", std::process::id()));
    fs::create_dir_all(&scratch).expect("scratch folder");
    let expected = fixtures().join("expected");
    let mut changed = Vec::new();

    for &(name, password) in SAMPLES {
        let input = fixtures().join(format!("{name}.pdf"));
        let output = scratch.join(format!("{name}.md"));
        let mut options =
            oximd_core::build_options(Some("clean"), None, None, None, None).expect("options");
        options.export_json = true;
        options.export_chunks = true;
        options.export_audit = true;
        oximd_convert::convert_path(
            &input.to_string_lossy(),
            &output.to_string_lossy(),
            password,
            options,
        )
        .unwrap_or_else(|error| panic!("{name}: {error}"));

        for suffix in OUTPUTS {
            let file = format!("{name}.{suffix}");
            let produced = read_text(&scratch.join(&file));
            if bless {
                fs::create_dir_all(&expected).expect("expected folder");
                fs::write(expected.join(&file), &produced).expect("recorded output");
            } else if produced != read_text(&expected.join(&file)) {
                changed.push(file);
            }
        }
    }
    let _ = fs::remove_dir_all(&scratch);

    assert!(
        changed.is_empty(),
        "these outputs changed: {changed:?}; if the change is intended, run with OXIMD_BLESS=1 \
         and review the diff of fixtures/expected/"
    );
}

#[test]
fn sample_blocks_keep_their_lines_in_step() {
    for &(name, password) in SAMPLES {
        let input = fixtures().join(format!("{name}.pdf"));
        let document = oximd_pdf::extract_document(&input.to_string_lossy(), password, usize::MAX)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        for block in document.pages.iter().flat_map(|page| &page.blocks) {
            assert!(block.lines_in_step(), "{name}: {block:?}");
        }
    }
}
