use super::*;
use oximd_core::{AuditSeverity, AuditWarning, PageAudit};

fn warning(code: &str) -> AuditWarning {
    AuditWarning {
        code: code.to_string(),
        severity: AuditSeverity::Warning,
        message: String::new(),
        page: None,
    }
}

#[test]
fn the_manifest_reads_cases_and_rejects_unknown_keys() {
    let manifest: Manifest = toml::from_str(
        r#"
            [[cases]]
            id = "dummy"
            category = "simple_digital"
            input_pdf = "fixtures/dummy.pdf"
            expect_high_confidence = true
            expect_markdown_ordered = [["first", "second"]]
        "#,
    )
    .expect("manifest");
    assert_eq!(manifest.cases.len(), 1);
    assert_eq!(manifest.cases[0].expect_markdown_ordered[0][1], "second");

    let typo = toml::from_str::<Manifest>(
        r#"
            [[cases]]
            id = "dummy"
            expect_markdown_contain = ["x"]
        "#,
    );
    assert!(typo.is_err());
}

#[test]
fn audit_expectations_report_each_mismatch() {
    let case = Case {
        expect_high_confidence: Some(false),
        expect_ocr_recommended: Some(true),
        expect_warnings: vec!["encoding_suspect".to_string(), "math_dense".to_string()],
        ..Case::default()
    };
    let audit = DocumentAudit {
        confidence: 0.92,
        warnings: vec![warning("math_dense")],
        ..DocumentAudit::default()
    };

    let failures = evaluate(&case, Some(&audit), "");

    assert_eq!(
        failures,
        [
            "expected_high_confidence=false actual_confidence=0.92",
            "expected_ocr_recommended=true actual_ocr_recommended=false",
            "missing_warning_code=encoding_suspect",
        ]
    );
}

#[test]
fn a_missing_audit_fails_only_cases_that_expect_one() {
    assert!(evaluate(&Case::default(), None, "").is_empty());
    let case = Case {
        expect_ocr_recommended: Some(false),
        ..Case::default()
    };
    assert_eq!(evaluate(&case, None, ""), ["missing_audit"]);
}

#[test]
fn markdown_expectations_check_content_order_and_counts() {
    let markdown = "# Chapter 1\n\nAlpha left column\n\nBeta right column\n\nneedle\nneedle\n";
    let passing = Case {
        expect_markdown_contains: vec!["# Chapter 1".to_string()],
        expect_markdown_not_contains: vec!["forbidden artifact".to_string()],
        expect_markdown_ordered: vec![["Alpha left".to_string(), "Beta right".to_string()]],
        expect_markdown_max_count: vec![CountLimit {
            text: "needle".to_string(),
            max: 2,
        }],
        ..Case::default()
    };
    assert!(evaluate(&passing, None, markdown).is_empty());

    let failing = Case {
        expect_markdown_contains: vec!["# Chapter 2".to_string()],
        expect_markdown_not_contains: vec!["needle".to_string()],
        expect_markdown_ordered: vec![
            ["Beta right".to_string(), "Alpha left".to_string()],
            ["Gamma".to_string(), "Alpha left".to_string()],
        ],
        expect_markdown_max_count: vec![CountLimit {
            text: "needle".to_string(),
            max: 1,
        }],
        ..Case::default()
    };
    assert_eq!(evaluate(&failing, None, markdown).len(), 5);
}

#[test]
fn warning_codes_gather_document_and_page_warnings_once() {
    let page = PageAudit {
        page: 1,
        confidence: 1.0,
        text_chars: 0,
        text_density: 0.0,
        alpha_ratio: 0.0,
        whitespace_ratio: 0.0,
        suspicious_encoding: false,
        suspicious_reading_order: false,
        suspicious_tables: false,
        suspicious_math: false,
        suspicious_columns: false,
        needs_ocr: false,
        spacing: Default::default(),
        classifier: Default::default(),
        warnings: vec![warning("table_signal"), warning("math_dense")],
        recommendations: Vec::new(),
    };
    let audit = DocumentAudit {
        warnings: vec![warning("math_dense")],
        pages: vec![page],
        ..DocumentAudit::default()
    };

    assert_eq!(warning_codes(&audit), ["math_dense", "table_signal"]);
}

#[test]
fn the_summary_lists_every_case_and_its_failures() {
    let report = Report {
        manifest: "corpus.toml".to_string(),
        warmup_runs: 0,
        measured_runs: 3,
        cases: vec![CaseReport {
            id: "tables".to_string(),
            category: "table_heavy".to_string(),
            median_ms: 12,
            min_ms: 10,
            max_ms: 15,
            failures: vec!["missing_markdown_text=\"| a |\"".to_string()],
            phases: vec![PhaseTiming {
                name: "extract",
                millis: 9,
            }],
            ..CaseReport::default()
        }],
    };

    let summary = render_summary(&report);

    assert!(summary.contains(
        "| tables | table_heavy | false | 12 | 10-15 | - | - | - | missing_markdown_text"
    ));
    assert!(summary.contains("| tables | extract=9ms |"));
}

#[test]
fn the_corpus_fixture_converts_and_meets_its_expectations() {
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../benchmarks/corpus.toml");
    let manifest = load_manifest(&manifest_path).expect("corpus manifest");
    let case = manifest
        .cases
        .iter()
        .find(|case| case.id == "dummy")
        .expect("dummy case");
    let output_dir = std::env::temp_dir().join(format!("oximd-bench-{}", std::process::id()));
    let args = Args {
        manifest: manifest_path.clone(),
        output_dir: output_dir.clone(),
        case: Vec::new(),
        repeat: 1,
        warmup_runs: 0,
        profile: false,
    };

    let report = run_case(case, manifest_path.parent().expect("benchmarks dir"), &args);
    let _ = fs::remove_dir_all(&output_dir);

    assert!(report.passed, "{:?}", report.failures);
    assert!(report.word_count.is_some_and(|words| words > 0));
}
