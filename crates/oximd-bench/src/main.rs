use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use clap::Parser;
use oximd_convert::{benchmark_profile_document_phases_for_perf, convert_path, inspect_path};
use oximd_core::{DocumentAudit, DocumentInfo, Options};
use serde::{Deserialize, Serialize};

#[derive(Parser, Debug)]
#[command(name = "oximd-bench", about = "Run OxiMD benchmark corpus cases")]
struct Args {
    #[arg(long, default_value = "benchmarks/corpus.toml")]
    manifest: String,
    #[arg(long, default_value = "target/benchmarks")]
    output_dir: String,
    #[arg(long)]
    case: Vec<String>,
    #[arg(long)]
    engine: Vec<String>,
    #[arg(long, default_value_t = 5)]
    sample_pages: usize,
    #[arg(long, default_value_t = 1)]
    repeat: usize,
    #[arg(long, default_value_t = 0)]
    warmup_runs: usize,
}

#[derive(Debug, Clone, Deserialize)]
struct CorpusManifest {
    #[serde(default)]
    profile_intent: Option<String>,
    #[serde(default = "default_engines")]
    engines: Vec<EngineConfig>,
    cases: Vec<BenchmarkCase>,
}

#[derive(Debug, Clone, Deserialize)]
struct EngineConfig {
    id: String,
    #[serde(default = "default_engine_kind")]
    kind: String,
    #[serde(default = "default_true")]
    run_inspect: bool,
    #[serde(default = "default_true")]
    run_convert: bool,
    #[serde(default)]
    profile_phases: bool,
    #[serde(default = "default_true")]
    export_json: bool,
    #[serde(default)]
    export_chunks: bool,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    inspect_command: Option<String>,
    #[serde(default)]
    inspect_args: Vec<String>,
    cwd: Option<String>,
    output_markdown: Option<String>,
    output_json: Option<String>,
    #[serde(default)]
    capture_stdout_markdown: bool,
    notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct BenchmarkCase {
    id: String,
    category: String,
    input_pdf: String,
    password: Option<String>,
    expect_high_confidence: Option<bool>,
    expect_ocr_recommended: Option<bool>,
    expect_warnings: Option<Vec<String>>,
    #[serde(default)]
    expect_markdown_contains: Vec<String>,
    #[serde(default)]
    expect_markdown_not_contains: Vec<String>,
    #[serde(default)]
    expect_markdown_ordered: Vec<Vec<String>>,
    #[serde(default)]
    expect_markdown_max_count: Vec<MarkdownCountExpectation>,
    notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct MarkdownCountExpectation {
    text: String,
    max: usize,
}

#[derive(Debug, Clone, Serialize)]
struct BenchmarkRunReport {
    generated_at_unix: u64,
    manifest_path: String,
    output_dir: String,
    profile_intent: String,
    warmup_runs: usize,
    measured_runs: usize,
    engines: Vec<EngineReport>,
}

#[derive(Debug, Clone, Serialize)]
struct EngineReport {
    engine: String,
    kind: String,
    workload: String,
    notes: Option<String>,
    cases: Vec<CaseReport>,
}

#[derive(Debug, Clone, Serialize)]
struct CaseReport {
    engine: String,
    id: String,
    category: String,
    input_pdf: String,
    success: bool,
    runs: usize,
    inspect_ms: Option<u128>,
    convert_ms: Option<u128>,
    profile_ms: Option<u128>,
    total_ms: u128,
    min_total_ms: u128,
    max_total_ms: u128,
    output_markdown: Option<String>,
    output_json: Option<String>,
    word_count: Option<usize>,
    confidence: Option<f64>,
    ocr_recommended: Option<bool>,
    pages_requiring_attention: Vec<usize>,
    warning_codes: Vec<String>,
    expectation_failures: Vec<String>,
    notes: Option<String>,
    info: Option<DocumentInfo>,
    audit: Option<DocumentAudit>,
    raw_inspect_output: Option<String>,
    phase_profile: Option<DocumentPhaseProfileReport>,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct DocumentPhaseProfileReport {
    page_count: usize,
    block_count: usize,
    markdown_bytes: usize,
    attention_pages: usize,
    warning_count: usize,
    phases: Vec<PhaseTimingReport>,
}

#[derive(Debug, Clone, Serialize)]
struct PhaseTimingReport {
    name: String,
    millis: u128,
}

#[derive(Debug, Clone, Default)]
struct PlaceholderContext {
    input_pdf: String,
    output_md: String,
    output_json: String,
    case_dir: String,
    password: String,
}

#[derive(Debug, Clone)]
struct CommandOutput {
    stdout: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ExternalAnalysis {
    confidence: Option<f64>,
    ocr_recommended: Option<bool>,
    #[serde(default)]
    pages_requiring_attention: Vec<usize>,
    #[serde(default)]
    warning_codes: Vec<String>,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("[ERROR] {err}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), String> {
    let args = Args::parse();
    let manifest_path = PathBuf::from(&args.manifest);
    let manifest = load_manifest(&manifest_path)?;
    let manifest_profile_intent = manifest.profile_intent.clone();
    let output_dir = PathBuf::from(&args.output_dir);
    fs::create_dir_all(&output_dir).map_err(|err| err.to_string())?;

    let selected_cases = if args.case.is_empty() {
        manifest.cases
    } else {
        manifest
            .cases
            .into_iter()
            .filter(|case| args.case.iter().any(|wanted| wanted == &case.id))
            .collect()
    };
    if selected_cases.is_empty() {
        return Err("No benchmark cases selected.".to_string());
    }

    let selected_engines = if args.engine.is_empty() {
        manifest.engines
    } else {
        manifest
            .engines
            .into_iter()
            .filter(|engine| args.engine.iter().any(|wanted| wanted == &engine.id))
            .collect()
    };
    if selected_engines.is_empty() {
        return Err("No benchmark engines selected.".to_string());
    }

    let manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let repeat = args.repeat.max(1);
    let warmup_runs = args.warmup_runs;
    let mut case_runs_by_engine: Vec<Vec<Vec<CaseReport>>> = selected_engines
        .iter()
        .map(|_| {
            selected_cases
                .iter()
                .map(|_| Vec::with_capacity(repeat))
                .collect()
        })
        .collect();

    for _ in 0..warmup_runs {
        for case in &selected_cases {
            for engine in &selected_engines {
                let _ = run_case(
                    engine,
                    case,
                    manifest_dir,
                    &output_dir,
                    args.sample_pages,
                    1,
                );
            }
        }
    }

    for _ in 0..repeat {
        for (case_index, case) in selected_cases.iter().enumerate() {
            for (engine_index, engine) in selected_engines.iter().enumerate() {
                let report = run_case(
                    engine,
                    case,
                    manifest_dir,
                    &output_dir,
                    args.sample_pages,
                    1,
                );
                case_runs_by_engine[engine_index][case_index].push(report);
            }
        }
    }

    let mut engine_reports = Vec::with_capacity(selected_engines.len());
    for (engine_index, engine) in selected_engines.iter().enumerate() {
        let cases = case_runs_by_engine[engine_index]
            .drain(..)
            .map(aggregate_case_runs)
            .collect();
        engine_reports.push(EngineReport {
            engine: engine.id.clone(),
            kind: engine.kind.clone(),
            workload: engine_workload_label(engine),
            notes: engine.notes.clone(),
            cases,
        });
    }

    let report = BenchmarkRunReport {
        generated_at_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        manifest_path: display_path(&manifest_path),
        output_dir: display_path(&output_dir),
        profile_intent: resolve_profile_intent(
            manifest_profile_intent.as_deref(),
            selected_engines.as_slice(),
            selected_cases.as_slice(),
        ),
        warmup_runs,
        measured_runs: repeat,
        engines: engine_reports,
    };

    let json_path = output_dir.join("summary.json");
    let markdown_path = output_dir.join("summary.md");
    fs::write(
        &json_path,
        serde_json::to_vec_pretty(&report).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())?;
    fs::write(&markdown_path, render_summary_markdown(&report).as_bytes())
        .map_err(|err| err.to_string())?;

    println!("Saved {}", json_path.display());
    println!("Saved {}", markdown_path.display());
    Ok(())
}

fn default_engines() -> Vec<EngineConfig> {
    vec![EngineConfig {
        id: "oximd".to_string(),
        kind: default_engine_kind(),
        run_inspect: true,
        run_convert: true,
        profile_phases: false,
        export_json: true,
        export_chunks: false,
        command: None,
        args: Vec::new(),
        inspect_command: None,
        inspect_args: Vec::new(),
        cwd: None,
        output_markdown: None,
        output_json: None,
        capture_stdout_markdown: false,
        notes: Some("Built-in Rust service adapter.".to_string()),
    }]
}

fn default_engine_kind() -> String {
    "oximd".to_string()
}

fn default_true() -> bool {
    true
}

fn resolve_profile_intent(
    manifest_profile_intent: Option<&str>,
    selected_engines: &[EngineConfig],
    selected_cases: &[BenchmarkCase],
) -> String {
    if let Some(profile_intent) = manifest_profile_intent {
        let trimmed = profile_intent.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    let any_audit_expectations = selected_cases.iter().any(case_requires_audit);
    let all_oximd = selected_engines.iter().all(|engine| engine.kind == "oximd");
    let any_inspect = selected_engines
        .iter()
        .any(|engine| engine.run_inspect || engine.inspect_command.is_some());

    if any_audit_expectations {
        "product_compare".to_string()
    } else if all_oximd {
        "product_perf".to_string()
    } else if any_inspect {
        "mixed_compare".to_string()
    } else {
        "speed_compare".to_string()
    }
}

fn engine_workload_label(engine: &EngineConfig) -> String {
    match engine.kind.as_str() {
        "oximd" => {
            let mut parts = Vec::new();
            if engine.run_inspect {
                parts.push("audit");
            }
            if engine.run_convert {
                parts.push("markdown");
            }
            if engine.profile_phases {
                parts.push("profile");
            }
            if engine.export_json {
                parts.push("json");
            }
            if engine.export_chunks {
                parts.push("chunks");
            }
            if parts.is_empty() {
                "none".to_string()
            } else {
                parts.join("+")
            }
        }
        "command" => {
            let inspect = engine.inspect_command.is_some();
            let convert = engine.command.is_some();
            match (inspect, convert) {
                (true, true) => "inspect+convert".to_string(),
                (true, false) => "inspect-only".to_string(),
                (false, true) => "convert-only".to_string(),
                (false, false) => "none".to_string(),
            }
        }
        other => other.to_string(),
    }
}

fn load_manifest(path: &Path) -> Result<CorpusManifest, String> {
    let content = fs::read_to_string(path).map_err(|err| err.to_string())?;
    toml::from_str(&content).map_err(|err| err.to_string())
}

fn run_case(
    engine: &EngineConfig,
    case: &BenchmarkCase,
    manifest_dir: &Path,
    output_root: &Path,
    sample_pages: usize,
    repeat: usize,
) -> CaseReport {
    let mut runs = Vec::with_capacity(repeat);
    for _ in 0..repeat {
        let report = match engine.kind.as_str() {
            "oximd" => run_case_oximd(engine, case, manifest_dir, output_root, sample_pages),
            "command" => run_case_command(engine, case, manifest_dir, output_root),
            other => failed_case(
                engine,
                case,
                &display_case_input(manifest_dir, &case.input_pdf),
                0,
                Some(format!("Unsupported engine kind: {other}")),
            ),
        };
        runs.push(report);
    }
    aggregate_case_runs(runs)
}

fn run_case_oximd(
    engine: &EngineConfig,
    case: &BenchmarkCase,
    manifest_dir: &Path,
    output_root: &Path,
    sample_pages: usize,
) -> CaseReport {
    let started = Instant::now();
    let input_pdf = resolve_case_path(manifest_dir, &case.input_pdf);
    let case_dir = output_root.join(&engine.id).join(&case.id);
    let output_markdown = case_dir.join("out.md");
    let output_json = case_dir.join("out.structured.json");
    let options = Options {
        export_json: engine.export_json,
        export_chunks: engine.export_chunks,
        ..Options::default()
    };
    let audit_from_convert_json = engine.run_inspect
        && engine.run_convert
        && engine.export_json
        && !case_requires_ocr_triage(case);

    if !engine.run_inspect && !engine.run_convert && !engine.profile_phases {
        return failed_case(
            engine,
            case,
            &display_path(&input_pdf),
            started.elapsed().as_millis(),
            Some(
                "oximd engine must enable run_inspect, run_convert, and/or profile_phases"
                    .to_string(),
            ),
        );
    }

    let (inspect_ms, info, audit) = if engine.run_inspect && !audit_from_convert_json {
        let inspect_started = Instant::now();
        let inspect_result = inspect_path(
            &input_pdf.to_string_lossy(),
            case.password.as_deref(),
            sample_pages,
        );
        let inspect_ms = inspect_started.elapsed().as_millis();

        match inspect_result {
            Ok(info) => {
                let audit = info
                    .analysis
                    .as_ref()
                    .and_then(|analysis| analysis.audit.clone());
                (Some(inspect_ms), Some(info), audit)
            }
            Err(err) => {
                return failed_case_with_metrics(
                    engine,
                    case,
                    &display_path(&input_pdf),
                    started.elapsed().as_millis(),
                    Some(inspect_ms),
                    None,
                    None,
                    None,
                    None,
                    err.to_string(),
                );
            }
        }
    } else {
        (None, None, None)
    };

    let (profile_ms, phase_profile) = if engine.profile_phases {
        let profile_started = Instant::now();
        match benchmark_profile_document_phases_for_perf(
            &input_pdf.to_string_lossy(),
            case.password.as_deref(),
            &options,
        ) {
            Ok(profile) => (
                Some(profile_started.elapsed().as_millis()),
                Some(DocumentPhaseProfileReport {
                    page_count: profile.page_count,
                    block_count: profile.block_count,
                    markdown_bytes: profile.markdown_bytes,
                    attention_pages: profile.attention_pages,
                    warning_count: profile.warning_count,
                    phases: profile
                        .phases
                        .into_iter()
                        .map(|phase| PhaseTimingReport {
                            name: phase.name.to_string(),
                            millis: phase.millis,
                        })
                        .collect(),
                }),
            ),
            Err(err) => {
                return failed_case_with_state(
                    engine,
                    case,
                    &display_path(&input_pdf),
                    started.elapsed().as_millis(),
                    inspect_ms,
                    None,
                    info,
                    audit,
                    Some(err.to_string()),
                    None,
                    Some(profile_started.elapsed().as_millis()),
                    None,
                );
            }
        }
    } else {
        (None, None)
    };

    if engine.run_convert {
        if let Err(err) = fs::create_dir_all(&case_dir) {
            return failed_case_with_state(
                engine,
                case,
                &display_path(&input_pdf),
                started.elapsed().as_millis(),
                inspect_ms,
                None,
                info,
                audit,
                Some(err.to_string()),
                None,
                profile_ms,
                phase_profile,
            );
        }
    }

    if !engine.run_convert {
        return success_case(
            engine,
            case,
            &display_path(&input_pdf),
            started.elapsed().as_millis(),
            inspect_ms,
            None,
            None,
            None,
            None,
            info,
            audit,
            None,
            profile_ms,
            phase_profile,
        );
    }

    let convert_started = Instant::now();
    let convert_result = convert_path(
        &input_pdf.to_string_lossy(),
        &output_markdown.to_string_lossy(),
        case.password.as_deref(),
        options,
    );
    let convert_ms = convert_started.elapsed().as_millis();

    match convert_result {
        Ok(markdown) => {
            let audit = if audit.is_none() && audit_from_convert_json {
                audit_from_structured_output_json(&output_json)
            } else {
                audit
            };
            success_case(
                engine,
                case,
                &display_path(&input_pdf),
                started.elapsed().as_millis(),
                inspect_ms,
                Some(convert_ms),
                output_markdown
                    .exists()
                    .then(|| display_path(&output_markdown)),
                output_json.exists().then(|| display_path(&output_json)),
                Some(markdown.split_whitespace().count()),
                info,
                audit,
                None,
                profile_ms,
                phase_profile,
            )
        }
        Err(err) => failed_case_with_state(
            engine,
            case,
            &display_path(&input_pdf),
            started.elapsed().as_millis(),
            inspect_ms,
            Some(convert_ms),
            info,
            audit,
            Some(err.to_string()),
            None,
            profile_ms,
            phase_profile,
        ),
    }
}

fn audit_from_structured_output_json(path: &Path) -> Option<DocumentAudit> {
    let text = fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(text.as_str()).ok()?;
    let audit = value.get("metadata")?.get("audit")?.clone();
    serde_json::from_value(audit).ok()
}

fn run_case_command(
    engine: &EngineConfig,
    case: &BenchmarkCase,
    manifest_dir: &Path,
    output_root: &Path,
) -> CaseReport {
    let started = Instant::now();
    let input_pdf = resolve_case_path(manifest_dir, &case.input_pdf);
    let case_dir = output_root.join(&engine.id).join(&case.id);
    let _ = fs::create_dir_all(&case_dir);
    let output_markdown = case_dir.join("out.md");
    let output_json = case_dir.join("out.structured.json");
    let context = PlaceholderContext {
        input_pdf: display_path(&input_pdf),
        output_md: display_path(&output_markdown),
        output_json: display_path(&output_json),
        case_dir: display_path(&case_dir),
        password: case.password.clone().unwrap_or_default(),
    };
    let (markdown_path, json_path) =
        resolve_external_output_paths(engine, manifest_dir, &context, output_markdown, output_json);

    let mut confidence = None;
    let mut ocr_recommended = None;
    let mut pages_requiring_attention = Vec::new();
    let mut warning_codes = Vec::new();
    let mut raw_inspect_output = None;
    let mut inspect_ms = None;

    if let Some(command) = engine.inspect_command.as_ref() {
        let inspect_started = Instant::now();
        let inspect = run_command_adapter(
            command,
            &engine.inspect_args,
            engine.cwd.as_deref(),
            manifest_dir,
            &context,
            true,
        );
        inspect_ms = Some(inspect_started.elapsed().as_millis());
        match inspect {
            Ok(output) => {
                raw_inspect_output = output.stdout.clone();
                if let Some(parsed) = parse_external_analysis(output.stdout.as_deref()) {
                    confidence = parsed.confidence;
                    ocr_recommended = parsed.ocr_recommended;
                    pages_requiring_attention = parsed.pages_requiring_attention;
                    warning_codes = parsed.warning_codes;
                }
            }
            Err(err) => {
                return failed_case_with_external(
                    engine,
                    case,
                    &display_path(&input_pdf),
                    started.elapsed().as_millis(),
                    inspect_ms,
                    None,
                    confidence,
                    ocr_recommended,
                    pages_requiring_attention,
                    warning_codes,
                    Some(err),
                    raw_inspect_output,
                );
            }
        }
    }

    if !engine.run_convert {
        return success_case_external(
            engine,
            case,
            &display_path(&input_pdf),
            started.elapsed().as_millis(),
            inspect_ms,
            None,
            None,
            None,
            None,
            confidence,
            ocr_recommended,
            pages_requiring_attention,
            warning_codes,
            raw_inspect_output,
        );
    }

    let convert_started = Instant::now();
    let convert = engine
        .command
        .as_ref()
        .ok_or_else(|| "command adapter requires `command`".to_string())
        .and_then(|command| {
            run_command_adapter(
                command,
                &engine.args,
                engine.cwd.as_deref(),
                manifest_dir,
                &context,
                engine.capture_stdout_markdown,
            )
        });
    let convert_ms = Some(convert_started.elapsed().as_millis());

    match convert {
        Ok(output) => {
            if engine.capture_stdout_markdown {
                if let Some(stdout) = output.stdout.as_deref() {
                    let _ = fs::write(&markdown_path, stdout.as_bytes());
                }
            }
            let markdown_text = match validate_external_markdown_output(markdown_path.as_path()) {
                Ok(markdown_text) => markdown_text,
                Err(err) => {
                    return failed_case_with_external(
                        engine,
                        case,
                        &display_path(&input_pdf),
                        started.elapsed().as_millis(),
                        inspect_ms,
                        convert_ms,
                        confidence,
                        ocr_recommended,
                        pages_requiring_attention,
                        warning_codes,
                        Some(err),
                        raw_inspect_output,
                    );
                }
            };
            let total_ms = started.elapsed().as_millis();
            let word_count = markdown_text.split_whitespace().count();
            success_case_external(
                engine,
                case,
                &display_path(&input_pdf),
                total_ms,
                inspect_ms,
                convert_ms,
                markdown_path.exists().then(|| display_path(&markdown_path)),
                json_path.exists().then(|| display_path(&json_path)),
                Some(word_count),
                confidence,
                ocr_recommended,
                pages_requiring_attention,
                warning_codes,
                raw_inspect_output,
            )
        }
        Err(err) => failed_case_with_external(
            engine,
            case,
            &display_path(&input_pdf),
            started.elapsed().as_millis(),
            inspect_ms,
            convert_ms,
            confidence,
            ocr_recommended,
            pages_requiring_attention,
            warning_codes,
            Some(err),
            raw_inspect_output,
        ),
    }
}

fn external_analysis_for_expectations(
    engine: &EngineConfig,
    confidence: Option<f64>,
    ocr_recommended: Option<bool>,
    pages_requiring_attention: &[usize],
    warning_codes: &[String],
) -> Option<ExternalAnalysis> {
    if engine.inspect_command.is_some()
        || confidence.is_some()
        || ocr_recommended.is_some()
        || !pages_requiring_attention.is_empty()
        || !warning_codes.is_empty()
    {
        Some(ExternalAnalysis {
            confidence,
            ocr_recommended,
            pages_requiring_attention: pages_requiring_attention.to_vec(),
            warning_codes: warning_codes.to_vec(),
        })
    } else {
        None
    }
}

fn evaluate_external_expectations(
    case: &BenchmarkCase,
    analysis: Option<&ExternalAnalysis>,
    output_markdown: Option<&str>,
) -> Vec<String> {
    let mut failures = Vec::new();
    if let Some(analysis) = analysis {
        if let Some(expect_high_confidence) = case.expect_high_confidence {
            match analysis.confidence {
                Some(confidence) => {
                    let actual = confidence >= 0.80;
                    if actual != expect_high_confidence {
                        failures.push(format!(
                            "expected_high_confidence={} actual_confidence={:.2}",
                            expect_high_confidence, confidence
                        ));
                    }
                }
                None => failures.push(format!(
                    "expected_high_confidence={} actual_confidence=missing",
                    expect_high_confidence
                )),
            }
        }

        if let Some(expect_ocr) = case.expect_ocr_recommended {
            match analysis.ocr_recommended {
                Some(actual_ocr) => {
                    if actual_ocr != expect_ocr {
                        failures.push(format!(
                            "expected_ocr_recommended={} actual_ocr_recommended={}",
                            expect_ocr, actual_ocr
                        ));
                    }
                }
                None => failures.push(format!(
                    "expected_ocr_recommended={} actual_ocr_recommended=missing",
                    expect_ocr
                )),
            }
        }

        if let Some(expected_codes) = case.expect_warnings.as_ref() {
            for code in expected_codes {
                if !analysis.warning_codes.iter().any(|actual| actual == code) {
                    failures.push(format!("missing_warning_code={code}"));
                }
            }
        }
    } else if case_requires_audit(case) {
        failures.push("missing_external_analysis".to_string());
    }

    failures.extend(evaluate_markdown_expectations(case, output_markdown));
    failures
}

fn case_requires_markdown(case: &BenchmarkCase) -> bool {
    !case.expect_markdown_contains.is_empty()
        || !case.expect_markdown_not_contains.is_empty()
        || !case.expect_markdown_ordered.is_empty()
        || !case.expect_markdown_max_count.is_empty()
}

fn evaluate_markdown_expectations(
    case: &BenchmarkCase,
    output_markdown: Option<&str>,
) -> Vec<String> {
    let mut failures = Vec::new();
    if !case_requires_markdown(case) {
        return failures;
    }

    let Some(path) = output_markdown else {
        failures.push("missing_markdown_output".to_string());
        return failures;
    };
    let markdown = match fs::read_to_string(path) {
        Ok(markdown) => markdown,
        Err(err) => {
            failures.push(format!("markdown_unreadable={err}"));
            return failures;
        }
    };

    for expected in &case.expect_markdown_contains {
        if !markdown.contains(expected) {
            failures.push(format!("missing_markdown_text={expected:?}"));
        }
    }

    for forbidden in &case.expect_markdown_not_contains {
        if markdown.contains(forbidden) {
            failures.push(format!("forbidden_markdown_text={forbidden:?}"));
        }
    }

    for ordered in &case.expect_markdown_ordered {
        let [before, after] = ordered.as_slice() else {
            failures.push(format!("invalid_markdown_ordered_pair={ordered:?}"));
            continue;
        };
        match (markdown.find(before), markdown.find(after)) {
            (Some(left), Some(right)) if left < right => {}
            (Some(_), Some(_)) => failures.push(format!(
                "markdown_order_violation={before:?}_before_{after:?}"
            )),
            (None, Some(_)) => failures.push(format!("markdown_order_missing_before={before:?}")),
            (Some(_), None) => failures.push(format!("markdown_order_missing_after={after:?}")),
            (None, None) => failures.push(format!(
                "markdown_order_missing_both={before:?}_and_{after:?}"
            )),
        }
    }

    for expected in &case.expect_markdown_max_count {
        let actual = markdown.match_indices(expected.text.as_str()).count();
        if actual > expected.max {
            failures.push(format!(
                "markdown_text_count_exceeded={:?} actual={} max={}",
                expected.text, actual, expected.max
            ));
        }
    }

    failures
}

#[allow(clippy::too_many_arguments)]
fn success_case_external(
    engine: &EngineConfig,
    case: &BenchmarkCase,
    input_pdf: &str,
    total_ms: u128,
    inspect_ms: Option<u128>,
    convert_ms: Option<u128>,
    output_markdown: Option<String>,
    output_json: Option<String>,
    word_count: Option<usize>,
    confidence: Option<f64>,
    ocr_recommended: Option<bool>,
    pages_requiring_attention: Vec<usize>,
    warning_codes: Vec<String>,
    raw_inspect_output: Option<String>,
) -> CaseReport {
    let analysis = external_analysis_for_expectations(
        engine,
        confidence,
        ocr_recommended,
        pages_requiring_attention.as_slice(),
        warning_codes.as_slice(),
    );
    let expectation_failures =
        evaluate_external_expectations(case, analysis.as_ref(), output_markdown.as_deref());
    let success = expectation_failures.is_empty();
    CaseReport {
        engine: engine.id.clone(),
        id: case.id.clone(),
        category: case.category.clone(),
        input_pdf: input_pdf.to_string(),
        success,
        runs: 1,
        inspect_ms,
        convert_ms,
        profile_ms: None,
        total_ms,
        min_total_ms: total_ms,
        max_total_ms: total_ms,
        output_markdown,
        output_json,
        word_count,
        confidence,
        ocr_recommended,
        pages_requiring_attention,
        warning_codes,
        expectation_failures,
        notes: case.notes.clone(),
        info: None,
        audit: None,
        raw_inspect_output,
        phase_profile: None,
        error: None,
    }
}

fn resolve_external_output_paths(
    engine: &EngineConfig,
    manifest_dir: &Path,
    context: &PlaceholderContext,
    default_output_markdown: PathBuf,
    default_output_json: PathBuf,
) -> (PathBuf, PathBuf) {
    let markdown_path = engine
        .output_markdown
        .as_ref()
        .map(|template| {
            resolve_manifest_relative_path(manifest_dir, &render_template(template, context))
        })
        .unwrap_or(default_output_markdown);
    let json_path = engine
        .output_json
        .as_ref()
        .map(|template| {
            resolve_manifest_relative_path(manifest_dir, &render_template(template, context))
        })
        .unwrap_or(default_output_json);
    (markdown_path, json_path)
}

fn validate_external_markdown_output(markdown_path: &Path) -> Result<String, String> {
    if !markdown_path.exists() {
        return Err(format!(
            "external adapter did not produce markdown output: {}",
            display_path(markdown_path)
        ));
    }

    let markdown_text = fs::read_to_string(markdown_path).map_err(|err| {
        format!(
            "failed to read external markdown output {}: {err}",
            display_path(markdown_path)
        )
    })?;

    let trimmed = markdown_text.trim();
    if trimmed.is_empty() {
        return Err(format!(
            "external adapter produced empty markdown output: {}",
            display_path(markdown_path)
        ));
    }

    if trimmed.split_whitespace().next().is_none() {
        return Err(format!(
            "external adapter produced markdown with zero words: {}",
            display_path(markdown_path)
        ));
    }

    Ok(markdown_text)
}

fn failed_case(
    engine: &EngineConfig,
    case: &BenchmarkCase,
    input_pdf: &str,
    total_ms: u128,
    error: Option<String>,
) -> CaseReport {
    CaseReport {
        engine: engine.id.clone(),
        id: case.id.clone(),
        category: case.category.clone(),
        input_pdf: input_pdf.to_string(),
        success: false,
        runs: 1,
        inspect_ms: None,
        convert_ms: None,
        profile_ms: None,
        total_ms,
        min_total_ms: total_ms,
        max_total_ms: total_ms,
        output_markdown: None,
        output_json: None,
        word_count: None,
        confidence: None,
        ocr_recommended: None,
        pages_requiring_attention: Vec::new(),
        warning_codes: Vec::new(),
        expectation_failures: Vec::new(),
        notes: case.notes.clone(),
        info: None,
        audit: None,
        raw_inspect_output: None,
        phase_profile: None,
        error,
    }
}

#[allow(clippy::too_many_arguments)]
fn failed_case_with_metrics(
    engine: &EngineConfig,
    case: &BenchmarkCase,
    input_pdf: &str,
    total_ms: u128,
    inspect_ms: Option<u128>,
    convert_ms: Option<u128>,
    confidence: Option<f64>,
    ocr_recommended: Option<bool>,
    raw_inspect_output: Option<String>,
    error: String,
) -> CaseReport {
    CaseReport {
        engine: engine.id.clone(),
        id: case.id.clone(),
        category: case.category.clone(),
        input_pdf: input_pdf.to_string(),
        success: false,
        runs: 1,
        inspect_ms,
        convert_ms,
        profile_ms: None,
        total_ms,
        min_total_ms: total_ms,
        max_total_ms: total_ms,
        output_markdown: None,
        output_json: None,
        word_count: None,
        confidence,
        ocr_recommended,
        pages_requiring_attention: Vec::new(),
        warning_codes: Vec::new(),
        expectation_failures: Vec::new(),
        notes: case.notes.clone(),
        info: None,
        audit: None,
        raw_inspect_output,
        phase_profile: None,
        error: Some(error),
    }
}

#[allow(clippy::too_many_arguments)]
fn failed_case_with_state(
    engine: &EngineConfig,
    case: &BenchmarkCase,
    input_pdf: &str,
    total_ms: u128,
    inspect_ms: Option<u128>,
    convert_ms: Option<u128>,
    info: Option<DocumentInfo>,
    audit: Option<DocumentAudit>,
    error: Option<String>,
    raw_inspect_output: Option<String>,
    profile_ms: Option<u128>,
    phase_profile: Option<DocumentPhaseProfileReport>,
) -> CaseReport {
    CaseReport {
        engine: engine.id.clone(),
        id: case.id.clone(),
        category: case.category.clone(),
        input_pdf: input_pdf.to_string(),
        success: false,
        runs: 1,
        inspect_ms,
        convert_ms,
        profile_ms,
        total_ms,
        min_total_ms: total_ms,
        max_total_ms: total_ms,
        output_markdown: None,
        output_json: None,
        word_count: None,
        confidence: audit.as_ref().map(|value| value.confidence),
        ocr_recommended: audit.as_ref().map(|value| value.ocr_recommended),
        pages_requiring_attention: audit
            .as_ref()
            .map(|value| value.pages_requiring_attention.clone())
            .unwrap_or_default(),
        warning_codes: audit
            .as_ref()
            .map(flatten_warning_codes)
            .unwrap_or_default(),
        expectation_failures: Vec::new(),
        notes: case.notes.clone(),
        info,
        audit,
        raw_inspect_output,
        phase_profile,
        error,
    }
}

#[allow(clippy::too_many_arguments)]
fn failed_case_with_external(
    engine: &EngineConfig,
    case: &BenchmarkCase,
    input_pdf: &str,
    total_ms: u128,
    inspect_ms: Option<u128>,
    convert_ms: Option<u128>,
    confidence: Option<f64>,
    ocr_recommended: Option<bool>,
    pages_requiring_attention: Vec<usize>,
    warning_codes: Vec<String>,
    error: Option<String>,
    raw_inspect_output: Option<String>,
) -> CaseReport {
    CaseReport {
        engine: engine.id.clone(),
        id: case.id.clone(),
        category: case.category.clone(),
        input_pdf: input_pdf.to_string(),
        success: false,
        runs: 1,
        inspect_ms,
        convert_ms,
        profile_ms: None,
        total_ms,
        min_total_ms: total_ms,
        max_total_ms: total_ms,
        output_markdown: None,
        output_json: None,
        word_count: None,
        confidence,
        ocr_recommended,
        pages_requiring_attention,
        warning_codes,
        expectation_failures: Vec::new(),
        notes: case.notes.clone(),
        info: None,
        audit: None,
        raw_inspect_output,
        phase_profile: None,
        error,
    }
}

#[allow(clippy::too_many_arguments)]
fn success_case(
    engine: &EngineConfig,
    case: &BenchmarkCase,
    input_pdf: &str,
    total_ms: u128,
    inspect_ms: Option<u128>,
    convert_ms: Option<u128>,
    output_markdown: Option<String>,
    output_json: Option<String>,
    word_count: Option<usize>,
    info: Option<DocumentInfo>,
    audit: Option<DocumentAudit>,
    raw_inspect_output: Option<String>,
    profile_ms: Option<u128>,
    phase_profile: Option<DocumentPhaseProfileReport>,
) -> CaseReport {
    let expectation_failures =
        evaluate_expectations(case, audit.as_ref(), output_markdown.as_deref());
    let success = expectation_failures.is_empty();
    CaseReport {
        engine: engine.id.clone(),
        id: case.id.clone(),
        category: case.category.clone(),
        input_pdf: input_pdf.to_string(),
        success,
        runs: 1,
        inspect_ms,
        convert_ms,
        profile_ms,
        total_ms,
        min_total_ms: total_ms,
        max_total_ms: total_ms,
        output_markdown,
        output_json,
        word_count,
        confidence: audit.as_ref().map(|value| value.confidence),
        ocr_recommended: audit.as_ref().map(|value| value.ocr_recommended),
        pages_requiring_attention: audit
            .as_ref()
            .map(|value| value.pages_requiring_attention.clone())
            .unwrap_or_default(),
        warning_codes: audit
            .as_ref()
            .map(flatten_warning_codes)
            .unwrap_or_default(),
        expectation_failures,
        notes: case.notes.clone(),
        info,
        audit,
        raw_inspect_output,
        phase_profile,
        error: None,
    }
}

fn aggregate_case_runs(runs: Vec<CaseReport>) -> CaseReport {
    let mut iter = runs.into_iter();
    let mut aggregate = iter.next().expect("at least one run");
    let mut total_samples = vec![aggregate.total_ms];
    let mut inspect_samples: Vec<u128> = aggregate.inspect_ms.into_iter().collect();
    let mut convert_samples: Vec<u128> = aggregate.convert_ms.into_iter().collect();
    let mut profile_samples: Vec<u128> = aggregate.profile_ms.into_iter().collect();
    let mut word_count_samples: Vec<usize> = aggregate.word_count.into_iter().collect();
    let mut confidence_samples: Vec<f64> = aggregate.confidence.into_iter().collect();
    let mut ocr_true = usize::from(aggregate.ocr_recommended == Some(true));
    let mut ocr_false = usize::from(aggregate.ocr_recommended == Some(false));

    for run in iter {
        total_samples.push(run.total_ms);
        if let Some(value) = run.inspect_ms {
            inspect_samples.push(value);
        }
        if let Some(value) = run.convert_ms {
            convert_samples.push(value);
        }
        if let Some(value) = run.profile_ms {
            profile_samples.push(value);
        }
        if let Some(value) = run.word_count {
            word_count_samples.push(value);
        }
        if let Some(value) = run.confidence {
            confidence_samples.push(value);
        }
        if run.ocr_recommended == Some(true) {
            ocr_true += 1;
        } else if run.ocr_recommended == Some(false) {
            ocr_false += 1;
        }

        aggregate.success &= run.success;
        aggregate
            .pages_requiring_attention
            .extend(run.pages_requiring_attention);
        aggregate.warning_codes.extend(run.warning_codes);
        aggregate
            .expectation_failures
            .extend(run.expectation_failures);
        if aggregate.error.is_none() {
            aggregate.error = run.error;
        }
        if aggregate.raw_inspect_output.is_none() {
            aggregate.raw_inspect_output = run.raw_inspect_output;
        }
        if aggregate.output_markdown.is_none() {
            aggregate.output_markdown = run.output_markdown;
        }
        if aggregate.output_json.is_none() {
            aggregate.output_json = run.output_json;
        }
        if aggregate.info.is_none() {
            aggregate.info = run.info;
        }
        if aggregate.audit.is_none() {
            aggregate.audit = run.audit;
        }
        if aggregate.phase_profile.is_none() {
            aggregate.phase_profile = run.phase_profile;
        }
    }

    aggregate.runs = total_samples.len();
    aggregate.total_ms = median_u128(total_samples.as_mut_slice()).unwrap_or(aggregate.total_ms);
    aggregate.min_total_ms = *total_samples.iter().min().unwrap_or(&aggregate.total_ms);
    aggregate.max_total_ms = *total_samples.iter().max().unwrap_or(&aggregate.total_ms);
    aggregate.inspect_ms = median_u128(inspect_samples.as_mut_slice());
    aggregate.convert_ms = median_u128(convert_samples.as_mut_slice());
    aggregate.profile_ms = median_u128(profile_samples.as_mut_slice());
    aggregate.word_count = median_usize(word_count_samples.as_mut_slice());
    aggregate.confidence = median_f64(confidence_samples.as_mut_slice());
    aggregate.ocr_recommended = if ocr_true == 0 && ocr_false == 0 {
        None
    } else {
        Some(ocr_true >= ocr_false)
    };
    aggregate.pages_requiring_attention.sort_unstable();
    aggregate.pages_requiring_attention.dedup();
    aggregate.warning_codes.sort();
    aggregate.warning_codes.dedup();
    aggregate.expectation_failures.sort();
    aggregate.expectation_failures.dedup();
    aggregate
}

fn median_u128(values: &mut [u128]) -> Option<u128> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

fn median_usize(values: &mut [usize]) -> Option<usize> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

fn median_f64(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(|left, right| left.total_cmp(right));
    Some(values[values.len() / 2])
}

fn run_command_adapter(
    command: &str,
    args: &[String],
    cwd: Option<&str>,
    manifest_dir: &Path,
    context: &PlaceholderContext,
    capture_stdout: bool,
) -> Result<CommandOutput, String> {
    let rendered_command = render_template(command, context);
    let mut cmd = Command::new(resolve_command_program(manifest_dir, &rendered_command));
    if let Some(cwd) = cwd {
        cmd.current_dir(resolve_manifest_relative_path(
            manifest_dir,
            &render_template(cwd, context),
        ));
    }
    for arg in args {
        let rendered = render_template(arg, context);
        if !rendered.is_empty() {
            cmd.arg(rendered);
        }
    }
    cmd.env("PYTHONUTF8", "1");
    cmd.env("PYTHONIOENCODING", "utf-8");
    cmd.env("RICH_DISABLE", "1");
    cmd.env("RICH_FORCE_TERMINAL", "0");
    if capture_stdout {
        cmd.stdout(Stdio::piped());
    }
    let output = cmd.output().map_err(|err| err.to_string())?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = stderr
            .lines()
            .next()
            .filter(|line| !line.trim().is_empty())
            .or_else(|| stdout.lines().next().filter(|line| !line.trim().is_empty()))
            .unwrap_or("external adapter failed");
        return Err(format!(
            "command adapter failed with status {:?}: {}",
            output.status.code(),
            detail
        ));
    }
    Ok(CommandOutput {
        stdout: capture_stdout.then(|| String::from_utf8_lossy(&output.stdout).to_string()),
    })
}

fn resolve_command_program(manifest_dir: &Path, rendered_command: &str) -> std::ffi::OsString {
    if manifest_relative_program_path(rendered_command) {
        resolve_manifest_or_workspace_path(manifest_dir, rendered_command).into_os_string()
    } else {
        rendered_command.into()
    }
}

fn manifest_relative_program_path(rendered_command: &str) -> bool {
    rendered_command.starts_with('.')
        || rendered_command.contains('\\')
        || rendered_command.contains('/')
}

fn resolve_manifest_relative_path(base_dir: &Path, input: &str) -> PathBuf {
    let path = PathBuf::from(input);
    if path.is_absolute() {
        path
    } else {
        base_dir.join(path)
    }
}

fn resolve_manifest_or_workspace_path(base_dir: &Path, input: &str) -> PathBuf {
    let path = PathBuf::from(input);
    if path.is_absolute() {
        return path;
    }

    let manifest_candidate = base_dir.join(&path);
    if manifest_candidate.exists() {
        return manifest_candidate;
    }

    if let Some(workspace_root) = find_workspace_root(base_dir) {
        let workspace_candidate = workspace_root.join(&path);
        if workspace_candidate.exists() {
            return workspace_candidate;
        }
    }

    manifest_candidate
}

fn find_workspace_root(start_dir: &Path) -> Option<PathBuf> {
    for candidate in start_dir.ancestors() {
        if candidate.join("Cargo.toml").exists() {
            return Some(candidate.to_path_buf());
        }
    }
    None
}

fn parse_external_analysis(raw: Option<&str>) -> Option<ExternalAnalysis> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(value) = serde_json::from_str::<ExternalAnalysis>(raw) {
        return Some(value);
    }
    if let Ok(info) = serde_json::from_str::<DocumentInfo>(raw) {
        if let Some(analysis) = info.analysis {
            if let Some(audit) = analysis.audit {
                let warning_codes = flatten_warning_codes(&audit);
                let pages_requiring_attention = audit.pages_requiring_attention.clone();
                return Some(ExternalAnalysis {
                    confidence: Some(audit.confidence),
                    ocr_recommended: Some(audit.ocr_recommended),
                    pages_requiring_attention,
                    warning_codes,
                });
            }
            return Some(ExternalAnalysis {
                confidence: Some(analysis.confidence),
                ocr_recommended: Some(analysis.is_scanned),
                pages_requiring_attention: Vec::new(),
                warning_codes: Vec::new(),
            });
        }
    }
    if let Some(value) = parse_external_tool_analysis_text(raw) {
        return Some(value);
    }
    None
}

fn parse_external_tool_analysis_text(raw: &str) -> Option<ExternalAnalysis> {
    if !raw.contains("Confidence:") && !raw.contains("OCR pages:") {
        return None;
    }

    let mut confidence = None;
    let mut ocr_pages = None;
    let mut pages_requiring_attention = Vec::new();
    let mut warning_codes = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();

        if let Some(rest) = trimmed.strip_prefix("Confidence:") {
            let digits: String = rest
                .chars()
                .filter(|ch| ch.is_ascii_digit() || *ch == '.')
                .collect();
            if let Ok(value) = digits.parse::<f64>() {
                confidence = Some(value / 100.0);
            }
        }

        if let Some(rest) = trimmed.strip_prefix("OCR pages:") {
            let digits: String = rest.chars().filter(|ch| ch.is_ascii_digit()).collect();
            if let Ok(value) = digits.parse::<usize>() {
                ocr_pages = Some(value);
            }
        }

        if lower.contains("needs ocr") {
            if !warning_codes
                .iter()
                .any(|code| code == "document_ocr_recommended")
            {
                warning_codes.push("document_ocr_recommended".to_string());
            }
            if let Some(page) = extract_first_number(trimmed) {
                pages_requiring_attention.push(page);
            }
        }

        if lower.contains("table") {
            if !warning_codes.iter().any(|code| code == "document_tables") {
                warning_codes.push("document_tables".to_string());
            }
            if !warning_codes.iter().any(|code| code == "table_signal") {
                warning_codes.push("table_signal".to_string());
            }
        }

        if lower.contains("empty page") || lower.contains("ocr'd") || lower.contains("ocr pages") {
            if !warning_codes
                .iter()
                .any(|code| code == "document_ocr_recommended")
            {
                warning_codes.push("document_ocr_recommended".to_string());
            }
            pages_requiring_attention.extend(extract_page_list(trimmed));
        }
    }

    pages_requiring_attention.sort_unstable();
    pages_requiring_attention.dedup();

    let ocr_recommended = ocr_pages.map(|count| count > 0).or_else(|| {
        warning_codes
            .iter()
            .any(|code| code == "document_ocr_recommended")
            .then_some(true)
    });

    if confidence.is_none()
        && ocr_recommended.is_none()
        && pages_requiring_attention.is_empty()
        && warning_codes.is_empty()
    {
        return None;
    }

    Some(ExternalAnalysis {
        confidence,
        ocr_recommended,
        pages_requiring_attention,
        warning_codes,
    })
}

fn extract_first_number(input: &str) -> Option<usize> {
    input
        .split(|ch: char| !ch.is_ascii_digit())
        .find_map(|part| {
            (!part.is_empty())
                .then(|| part.parse::<usize>().ok())
                .flatten()
        })
}

fn extract_page_list(input: &str) -> Vec<usize> {
    let Some((_, tail)) = input.split_once("pages:") else {
        return Vec::new();
    };
    tail.split(|ch: char| !ch.is_ascii_digit())
        .filter_map(|part| {
            (!part.is_empty())
                .then(|| part.parse::<usize>().ok())
                .flatten()
        })
        .collect()
}

fn render_template(template: &str, context: &PlaceholderContext) -> String {
    let mut replacements = BTreeMap::new();
    replacements.insert("{input_pdf}", context.input_pdf.as_str());
    replacements.insert("{output_md}", context.output_md.as_str());
    replacements.insert("{output_json}", context.output_json.as_str());
    replacements.insert("{case_dir}", context.case_dir.as_str());
    replacements.insert("{password}", context.password.as_str());

    let mut out = template.to_string();
    for (needle, value) in replacements {
        out = out.replace(needle, value);
    }
    out
}

fn resolve_case_path(base_dir: &Path, input: &str) -> PathBuf {
    let path = PathBuf::from(input);
    if path.is_absolute() {
        path
    } else {
        base_dir.join(path)
    }
}

fn display_case_input(base_dir: &Path, input: &str) -> String {
    display_path(&resolve_case_path(base_dir, input))
}

fn display_path(path: &Path) -> String {
    if let Ok(canonical) = fs::canonicalize(path) {
        canonical.to_string_lossy().into_owned()
    } else {
        path.to_string_lossy().into_owned()
    }
}

fn flatten_warning_codes(audit: &DocumentAudit) -> Vec<String> {
    let mut codes: Vec<String> = audit
        .warnings
        .iter()
        .map(|warning| warning.code.clone())
        .collect();
    for page in &audit.pages {
        for warning in &page.warnings {
            codes.push(warning.code.clone());
        }
    }
    codes.sort();
    codes.dedup();
    codes
}

fn case_requires_audit(case: &BenchmarkCase) -> bool {
    case.expect_high_confidence.is_some()
        || case.expect_ocr_recommended.is_some()
        || case
            .expect_warnings
            .as_ref()
            .map(|warnings| !warnings.is_empty())
            .unwrap_or(false)
}

fn case_requires_ocr_triage(case: &BenchmarkCase) -> bool {
    case.expect_ocr_recommended == Some(true)
        || case.expect_warnings.as_ref().is_some_and(|warnings| {
            warnings
                .iter()
                .any(|code| code == "document_ocr_recommended" || code == "ocr_recommended")
        })
}

fn evaluate_expectations(
    case: &BenchmarkCase,
    audit: Option<&DocumentAudit>,
    output_markdown: Option<&str>,
) -> Vec<String> {
    let mut failures = Vec::new();
    if let Some(audit) = audit {
        if let Some(expect_high_confidence) = case.expect_high_confidence {
            let actual = audit.confidence >= 0.80;
            if actual != expect_high_confidence {
                failures.push(format!(
                    "expected_high_confidence={} actual_confidence={:.2}",
                    expect_high_confidence, audit.confidence
                ));
            }
        }

        if let Some(expect_ocr) = case.expect_ocr_recommended {
            if audit.ocr_recommended != expect_ocr {
                failures.push(format!(
                    "expected_ocr_recommended={} actual_ocr_recommended={}",
                    expect_ocr, audit.ocr_recommended
                ));
            }
        }

        if let Some(expected_codes) = case.expect_warnings.as_ref() {
            let actual_codes = flatten_warning_codes(audit);
            for code in expected_codes {
                if !actual_codes.iter().any(|actual| actual == code) {
                    failures.push(format!("missing_warning_code={code}"));
                }
            }
        }
    } else if case_requires_audit(case) {
        failures.push("missing_audit".to_string());
    }

    failures.extend(evaluate_markdown_expectations(case, output_markdown));
    failures
}

fn render_summary_markdown(report: &BenchmarkRunReport) -> String {
    let mut out = String::new();
    out.push_str("# OxiMD Benchmark Summary\n\n");
    out.push_str(&format!("- Manifest: `{}`\n", report.manifest_path));
    out.push_str(&format!("- Output dir: `{}`\n", report.output_dir));
    out.push_str(&format!("- Profile intent: `{}`\n", report.profile_intent));
    out.push_str(&format!(
        "- Warmup runs discarded: `{}`\n",
        report.warmup_runs
    ));
    out.push_str(&format!("- Measured runs: `{}`\n\n", report.measured_runs));
    out.push_str("## Engine Workloads\n\n");
    for engine in &report.engines {
        out.push_str(&format!(
            "- `{}` (`{}`): `{}`\n",
            engine.engine, engine.kind, engine.workload
        ));
    }
    out.push('\n');
    out.push_str("| Engine | Workload | Case | Category | Success | Runs | Median ms | Profile ms | Range ms | Confidence | OCR | Warnings | Expectation failures |\n");
    out.push_str("|--------|----------|------|----------|---------|------|----------|------------|----------|------------|-----|----------|----------------------|\n");
    for engine in &report.engines {
        for case in &engine.cases {
            let confidence = case
                .confidence
                .map(|value| format!("{value:.2}"))
                .unwrap_or_else(|| "-".to_string());
            let ocr = case
                .ocr_recommended
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string());
            let warnings = if case.warning_codes.is_empty() {
                "-".to_string()
            } else {
                case.warning_codes.join(", ")
            };
            let failures = if case.expectation_failures.is_empty() {
                "-".to_string()
            } else {
                case.expectation_failures.join("; ")
            };
            let profile_ms = case
                .profile_ms
                .map(|value| value.to_string())
                .unwrap_or_else(|| "-".to_string());
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} | {}-{} | {} | {} | {} | {} |\n",
                engine.engine,
                engine.workload,
                case.id,
                case.category,
                case.success,
                case.runs,
                case.total_ms,
                profile_ms,
                case.min_total_ms,
                case.max_total_ms,
                confidence,
                ocr,
                warnings,
                failures
            ));
        }
    }

    let mut has_phase_profiles = false;
    for engine in &report.engines {
        for case in &engine.cases {
            if case.phase_profile.is_some() {
                has_phase_profiles = true;
                break;
            }
        }
    }
    if has_phase_profiles {
        out.push_str("\n## Phase Profiles\n\n");
        out.push_str("| Engine | Case | Pages | Blocks | Markdown bytes | Attention pages | Warnings | Top phases |\n");
        out.push_str("|--------|------|-------|--------|----------------|-----------------|----------|------------|\n");
        for engine in &report.engines {
            for case in &engine.cases {
                let Some(profile) = case.phase_profile.as_ref() else {
                    continue;
                };
                let top_phases = format_top_profile_phases(profile);
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
                    engine.engine,
                    case.id,
                    profile.page_count,
                    profile.block_count,
                    profile.markdown_bytes,
                    profile.attention_pages,
                    profile.warning_count,
                    top_phases
                ));
            }
        }
    }
    out
}

fn format_top_profile_phases(profile: &DocumentPhaseProfileReport) -> String {
    let mut phases: Vec<&PhaseTimingReport> = profile
        .phases
        .iter()
        .filter(|phase| {
            !phase.name.starts_with("prepare_") || phase.name == "prepare_definition_tables"
        })
        .collect();
    phases.sort_by_key(|phase| std::cmp::Reverse(phase.millis));
    let rendered: Vec<String> = phases
        .into_iter()
        .take(6)
        .map(|phase| format!("{}={}ms", phase.name, phase.millis))
        .collect();
    if rendered.is_empty() {
        "-".to_string()
    } else {
        rendered.join(", ")
    }
}

#[cfg(test)]
mod tests;
