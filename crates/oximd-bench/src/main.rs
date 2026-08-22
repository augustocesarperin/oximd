use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::Parser;
use oximd_convert::{benchmark_profile_document_phases_for_perf, convert_path};
use oximd_core::{DocumentAudit, Options};
use serde::{Deserialize, Serialize};

const HIGH_CONFIDENCE: f64 = 0.80;
const TOP_PHASES: usize = 6;

#[derive(Parser, Debug)]
#[command(
    name = "oximd-bench",
    about = "Run the regression corpus: convert each case, check its expectations, time it"
)]
struct Args {
    #[arg(long, default_value = "benchmarks/corpus.toml")]
    manifest: PathBuf,
    #[arg(long, default_value = "target/benchmarks")]
    output_dir: PathBuf,
    /// Run only these case ids
    #[arg(long)]
    case: Vec<String>,
    /// Timed conversions per case; the report keeps the median
    #[arg(long, default_value_t = 1)]
    repeat: usize,
    /// Untimed conversions per case before measuring
    #[arg(long, default_value_t = 0)]
    warmup_runs: usize,
    /// Also time each pipeline phase
    #[arg(long)]
    profile: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    cases: Vec<Case>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Case {
    id: String,
    category: String,
    input_pdf: String,
    password: Option<String>,
    expect_high_confidence: Option<bool>,
    expect_ocr_recommended: Option<bool>,
    expect_warnings: Vec<String>,
    expect_markdown_contains: Vec<String>,
    expect_markdown_not_contains: Vec<String>,
    expect_markdown_ordered: Vec<[String; 2]>,
    expect_markdown_max_count: Vec<CountLimit>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CountLimit {
    text: String,
    max: usize,
}

#[derive(Debug, Serialize)]
struct Report {
    manifest: String,
    warmup_runs: usize,
    measured_runs: usize,
    cases: Vec<CaseReport>,
}

#[derive(Debug, Default, Serialize)]
struct CaseReport {
    id: String,
    category: String,
    input: String,
    passed: bool,
    median_ms: u128,
    min_ms: u128,
    max_ms: u128,
    word_count: Option<usize>,
    confidence: Option<f64>,
    ocr_recommended: Option<bool>,
    warning_codes: Vec<String>,
    failures: Vec<String>,
    phases: Vec<PhaseTiming>,
}

#[derive(Debug, Serialize)]
struct PhaseTiming {
    name: &'static str,
    millis: u128,
}

struct Conversion {
    markdown: String,
    audit: Option<DocumentAudit>,
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(err) => {
            eprintln!("[ERROR] {err}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<bool, String> {
    let args = Args::parse();
    let manifest = load_manifest(&args.manifest)?;
    let cases: Vec<&Case> = manifest
        .cases
        .iter()
        .filter(|case| args.case.is_empty() || args.case.contains(&case.id))
        .collect();
    if cases.is_empty() {
        return Err("no benchmark cases selected".to_string());
    }
    fs::create_dir_all(&args.output_dir).map_err(|err| err.to_string())?;

    let manifest_dir = args.manifest.parent().unwrap_or_else(|| Path::new("."));
    let reports: Vec<CaseReport> = cases
        .into_iter()
        .map(|case| run_case(case, manifest_dir, &args))
        .collect();
    let report = Report {
        manifest: display_path(&args.manifest),
        warmup_runs: args.warmup_runs,
        measured_runs: args.repeat.max(1),
        cases: reports,
    };

    let json = serde_json::to_vec_pretty(&report).map_err(|err| err.to_string())?;
    write_report(&args.output_dir.join("summary.json"), &json)?;
    let summary = render_summary(&report);
    write_report(&args.output_dir.join("summary.md"), summary.as_bytes())?;

    let failed: Vec<&str> = report
        .cases
        .iter()
        .filter(|case| !case.passed)
        .map(|case| case.id.as_str())
        .collect();
    if failed.is_empty() {
        println!("{} cases passed", report.cases.len());
    } else {
        eprintln!("[FAIL] {}", failed.join(", "));
    }
    Ok(failed.is_empty())
}

fn load_manifest(path: &Path) -> Result<Manifest, String> {
    let content = fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))?;
    toml::from_str(&content).map_err(|err| format!("{}: {err}", path.display()))
}

fn write_report(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|err| format!("{}: {err}", path.display()))?;
    println!("Saved {}", path.display());
    Ok(())
}

fn run_case(case: &Case, manifest_dir: &Path, args: &Args) -> CaseReport {
    let input = resolve_path(manifest_dir, &case.input_pdf);
    let output = args.output_dir.join(&case.id).join("out.md");
    let mut report = CaseReport {
        id: case.id.clone(),
        category: case.category.clone(),
        input: display_path(&input),
        ..CaseReport::default()
    };

    for _ in 0..args.warmup_runs {
        let _ = convert(&input, &output, case.password.as_deref());
    }
    let mut durations = Vec::new();
    let mut outcome = None;
    for _ in 0..args.repeat.max(1) {
        let started = Instant::now();
        let result = convert(&input, &output, case.password.as_deref());
        durations.push(started.elapsed().as_millis());
        outcome = Some(result);
    }
    durations.sort_unstable();
    report.median_ms = durations[durations.len() / 2];
    report.min_ms = durations[0];
    report.max_ms = durations[durations.len() - 1];

    match outcome.expect("at least one run") {
        Ok(conversion) => {
            report.word_count = Some(conversion.markdown.split_whitespace().count());
            if let Some(audit) = &conversion.audit {
                report.confidence = Some(audit.confidence);
                report.ocr_recommended = Some(audit.ocr_recommended);
                report.warning_codes = warning_codes(audit);
            }
            report.failures = evaluate(case, conversion.audit.as_ref(), &conversion.markdown);
        }
        Err(err) => report.failures.push(format!("conversion_failed={err}")),
    }
    if args.profile {
        report.phases = profile_phases(&input, case.password.as_deref());
    }
    report.passed = report.failures.is_empty();
    report
}

fn convert(input: &Path, output: &Path, password: Option<&str>) -> Result<Conversion, String> {
    if let Some(dir) = output.parent() {
        fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    }
    let options = Options {
        export_json: true,
        export_audit: true,
        ..Options::default()
    };
    let markdown = convert_path(
        &input.to_string_lossy(),
        &output.to_string_lossy(),
        password,
        options,
    )
    .map_err(|err| err.to_string())?;
    let audit = fs::read_to_string(output.with_extension("audit.json"))
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok());
    Ok(Conversion { markdown, audit })
}

fn profile_phases(input: &Path, password: Option<&str>) -> Vec<PhaseTiming> {
    let Ok(profile) = benchmark_profile_document_phases_for_perf(
        &input.to_string_lossy(),
        password,
        &Options::default(),
    ) else {
        return Vec::new();
    };
    let mut phases: Vec<PhaseTiming> = profile
        .phases
        .into_iter()
        .map(|phase| PhaseTiming {
            name: phase.name,
            millis: phase.millis,
        })
        .collect();
    phases.sort_by_key(|phase| std::cmp::Reverse(phase.millis));
    phases
}

fn evaluate(case: &Case, audit: Option<&DocumentAudit>, markdown: &str) -> Vec<String> {
    let mut failures = audit.map_or_else(
        || {
            if expects_audit(case) {
                vec!["missing_audit".to_string()]
            } else {
                Vec::new()
            }
        },
        |audit| audit_failures(case, audit),
    );
    failures.extend(markdown_failures(case, markdown));
    failures
}

fn expects_audit(case: &Case) -> bool {
    case.expect_high_confidence.is_some()
        || case.expect_ocr_recommended.is_some()
        || !case.expect_warnings.is_empty()
}

fn audit_failures(case: &Case, audit: &DocumentAudit) -> Vec<String> {
    let mut failures = Vec::new();
    if let Some(expected) = case.expect_high_confidence {
        if (audit.confidence >= HIGH_CONFIDENCE) != expected {
            failures.push(format!(
                "expected_high_confidence={expected} actual_confidence={:.2}",
                audit.confidence
            ));
        }
    }
    if let Some(expected) = case.expect_ocr_recommended {
        if audit.ocr_recommended != expected {
            failures.push(format!(
                "expected_ocr_recommended={expected} actual_ocr_recommended={}",
                audit.ocr_recommended
            ));
        }
    }
    let actual = warning_codes(audit);
    for code in &case.expect_warnings {
        if !actual.contains(code) {
            failures.push(format!("missing_warning_code={code}"));
        }
    }
    failures
}

fn markdown_failures(case: &Case, markdown: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for expected in &case.expect_markdown_contains {
        if !markdown.contains(expected.as_str()) {
            failures.push(format!("missing_markdown_text={expected:?}"));
        }
    }
    for forbidden in &case.expect_markdown_not_contains {
        if markdown.contains(forbidden.as_str()) {
            failures.push(format!("forbidden_markdown_text={forbidden:?}"));
        }
    }
    for [before, after] in &case.expect_markdown_ordered {
        match (
            markdown.find(before.as_str()),
            markdown.find(after.as_str()),
        ) {
            (Some(left), Some(right)) if left < right => {}
            (Some(_), Some(_)) => failures.push(format!(
                "markdown_order_violation={before:?}_before_{after:?}"
            )),
            (None, _) => failures.push(format!("markdown_order_missing={before:?}")),
            (_, None) => failures.push(format!("markdown_order_missing={after:?}")),
        }
    }
    for limit in &case.expect_markdown_max_count {
        let actual = markdown.matches(limit.text.as_str()).count();
        if actual > limit.max {
            failures.push(format!(
                "markdown_text_count_exceeded={:?} actual={actual} max={}",
                limit.text, limit.max
            ));
        }
    }
    failures
}

fn warning_codes(audit: &DocumentAudit) -> Vec<String> {
    let mut codes: Vec<String> = audit
        .warnings
        .iter()
        .chain(audit.pages.iter().flat_map(|page| &page.warnings))
        .map(|warning| warning.code.clone())
        .collect();
    codes.sort();
    codes.dedup();
    codes
}

fn resolve_path(base_dir: &Path, input: &str) -> PathBuf {
    let path = Path::new(input);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base_dir.join(path)
    }
}

fn display_path(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn or_dash(value: Option<String>) -> String {
    value.unwrap_or_else(|| "-".to_string())
}

fn joined_or_dash(items: &[String], separator: &str) -> String {
    if items.is_empty() {
        "-".to_string()
    } else {
        items.join(separator)
    }
}

fn render_summary(report: &Report) -> String {
    let mut out = String::from("# OxiMD regression corpus\n\n");
    let _ = writeln!(out, "- Manifest: `{}`", report.manifest);
    let _ = writeln!(out, "- Warmup runs: {}", report.warmup_runs);
    let _ = writeln!(out, "- Measured runs: {}\n", report.measured_runs);
    out.push_str("| Case | Category | Passed | Median ms | Range ms | Confidence | OCR | Warnings | Failures |\n");
    out.push_str("|------|----------|--------|-----------|----------|------------|-----|----------|----------|\n");
    for case in &report.cases {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {}-{} | {} | {} | {} | {} |",
            case.id,
            case.category,
            case.passed,
            case.median_ms,
            case.min_ms,
            case.max_ms,
            or_dash(case.confidence.map(|value| format!("{value:.2}"))),
            or_dash(case.ocr_recommended.map(|value| value.to_string())),
            joined_or_dash(&case.warning_codes, ", "),
            joined_or_dash(&case.failures, "; "),
        );
    }
    if report.cases.iter().any(|case| !case.phases.is_empty()) {
        out.push_str("\n## Slowest phases\n\n| Case | Phases |\n|------|--------|\n");
        for case in report.cases.iter().filter(|case| !case.phases.is_empty()) {
            let phases: Vec<String> = case
                .phases
                .iter()
                .take(TOP_PHASES)
                .map(|phase| format!("{}={}ms", phase.name, phase.millis))
                .collect();
            let _ = writeln!(out, "| {} | {} |", case.id, phases.join(", "));
        }
    }
    out
}

#[cfg(test)]
mod tests;
