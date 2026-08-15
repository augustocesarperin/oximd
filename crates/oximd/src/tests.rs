use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join(name)
}

fn temp_output_dir(prefix: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nonce));
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn base_args() -> Args {
    Args {
        input: None,
        output: None,
        batch: false,
        workers: 1,
        no_cache: false,
        ocr: "off".to_string(),
        ocr_backend: "auto".to_string(),
        ocr_language: None,
        tesseract_data_dir: None,
        mode: None,
        profile: None,
        content_mode: None,
        preview_only: false,
        caps_to_headings: true,
        _no_caps_to_headings: false,
        defragment_short: true,
        _no_defragment_short: false,
        heading_size_ratio: 1.15,
        orphan_max_len: 45,
        remove_headers_footers: true,
        _no_remove_headers_footers: false,
        insert_page_breaks: false,
        export_images: false,
        export_json: false,
        export_chunks: false,
        export_audit: false,
        strict_quality: false,
        strict_embed: false,
        ai_rag: false,
        chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
        chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
        no_chunk_merge_peers: false,
        password: None,
        clear_cache: false,
        setup: false,
        ocr_doctor: false,
        audit: false,
        layout_inspect: false,
    }
}

#[test]
fn output_defaults_to_pdf_stem() {
    let path = PathBuf::from("sample.pdf");
    assert_eq!(output_for_single(&path, None), PathBuf::from("sample.md"));
}

#[test]
fn format_typed_runtime_error_prefixes_kind_and_path() {
    let formatted = format_typed_runtime_error(Path::new("secure.pdf"), &Error::PasswordRequired);
    assert_eq!(
        formatted,
        "[encrypted_pdf] secure.pdf: the PDF is encrypted and needs a password"
    );
}

#[test]
fn format_batch_failure_summary_groups_failure_kinds() {
    let summary = format_batch_failure_summary(
        4,
        &[
            (PathBuf::from("a.pdf"), Error::PasswordRequired),
            (PathBuf::from("b.pdf"), Error::WrongPassword),
            (PathBuf::from("c.pdf"), Error::MissingTool("tesseract")),
        ],
    )
    .expect("summary");
    assert_eq!(
        summary,
        "[SUMMARY] total=4 ok=1 failed=3 kinds: encrypted_pdf=2, external_tool_missing=1"
    );
}

#[test]
fn mode_builds_clean_profile() {
    let args = Args {
        input: None,
        output: None,
        batch: false,
        workers: 1,
        no_cache: false,
        ocr: "auto".to_string(),
        ocr_backend: "auto".to_string(),
        ocr_language: None,
        tesseract_data_dir: None,
        mode: Some("clean".to_string()),
        profile: None,
        content_mode: None,
        preview_only: false,
        caps_to_headings: true,
        _no_caps_to_headings: false,
        defragment_short: true,
        _no_defragment_short: false,
        heading_size_ratio: 1.15,
        orphan_max_len: 45,
        remove_headers_footers: true,
        _no_remove_headers_footers: false,
        insert_page_breaks: false,
        export_images: false,
        export_json: false,
        export_chunks: false,
        export_audit: false,
        strict_quality: false,
        strict_embed: false,
        ai_rag: false,
        chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
        chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
        no_chunk_merge_peers: false,
        password: None,
        clear_cache: false,
        setup: false,
        ocr_doctor: false,
        audit: false,
        layout_inspect: false,
    };
    let options = build_cli_options(&args).expect("options");
    assert_eq!(options.profile, "quality");
    assert_eq!(options.content_mode, "smart");
}

#[test]
fn build_cli_options_applies_chunk_limits() {
    let args = Args {
        input: None,
        output: None,
        batch: false,
        workers: 1,
        no_cache: false,
        ocr: "auto".to_string(),
        ocr_backend: "auto".to_string(),
        ocr_language: None,
        tesseract_data_dir: None,
        mode: None,
        profile: None,
        content_mode: None,
        preview_only: false,
        caps_to_headings: true,
        _no_caps_to_headings: false,
        defragment_short: true,
        _no_defragment_short: false,
        heading_size_ratio: 1.15,
        orphan_max_len: 45,
        remove_headers_footers: true,
        _no_remove_headers_footers: false,
        insert_page_breaks: false,
        export_images: false,
        export_json: false,
        export_chunks: true,
        export_audit: false,
        strict_quality: false,
        strict_embed: false,
        ai_rag: false,
        chunk_max_chars: 1024,
        chunk_max_tokens: 256,
        no_chunk_merge_peers: false,
        password: None,
        clear_cache: false,
        setup: false,
        ocr_doctor: false,
        audit: false,
        layout_inspect: false,
    };
    let options = build_cli_options(&args).expect("options");
    assert_eq!(options.chunk_max_chars, 1024);
    assert_eq!(options.chunk_max_tokens, 256);
}

#[test]
fn build_cli_options_applies_tesseract_language_options() {
    let args = Args {
        input: None,
        output: None,
        batch: false,
        workers: 1,
        no_cache: false,
        ocr: "force".to_string(),
        ocr_backend: "tesseract".to_string(),
        ocr_language: Some(" chi_sim+eng ".to_string()),
        tesseract_data_dir: Some(" D:\\tessdata ".to_string()),
        mode: None,
        profile: None,
        content_mode: None,
        preview_only: false,
        caps_to_headings: true,
        _no_caps_to_headings: false,
        defragment_short: true,
        _no_defragment_short: false,
        heading_size_ratio: 1.15,
        orphan_max_len: 45,
        remove_headers_footers: true,
        _no_remove_headers_footers: false,
        insert_page_breaks: false,
        export_images: false,
        export_json: false,
        export_chunks: false,
        export_audit: false,
        strict_quality: false,
        strict_embed: false,
        ai_rag: false,
        chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
        chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
        no_chunk_merge_peers: false,
        password: None,
        clear_cache: false,
        setup: false,
        ocr_doctor: false,
        audit: false,
        layout_inspect: false,
    };
    let options = build_cli_options(&args).expect("options");
    assert_eq!(options.ocr_language.as_deref(), Some("chi_sim+eng"));
    assert_eq!(options.tesseract_data_dir.as_deref(), Some("D:\\tessdata"));
}

#[test]
fn build_cli_options_ai_rag_enables_text_sidecars_without_images() {
    let args = Args {
        input: None,
        output: None,
        batch: false,
        workers: 1,
        no_cache: false,
        ocr: "auto".to_string(),
        ocr_backend: "auto".to_string(),
        ocr_language: None,
        tesseract_data_dir: None,
        mode: None,
        profile: None,
        content_mode: None,
        preview_only: false,
        caps_to_headings: true,
        _no_caps_to_headings: false,
        defragment_short: true,
        _no_defragment_short: false,
        heading_size_ratio: 1.15,
        orphan_max_len: 45,
        remove_headers_footers: true,
        _no_remove_headers_footers: false,
        insert_page_breaks: false,
        export_images: false,
        export_json: false,
        export_chunks: false,
        export_audit: false,
        strict_quality: false,
        strict_embed: false,
        ai_rag: true,
        chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
        chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
        no_chunk_merge_peers: false,
        password: None,
        clear_cache: false,
        setup: false,
        ocr_doctor: false,
        audit: false,
        layout_inspect: false,
    };
    let options = build_cli_options(&args).expect("options");
    assert!(options.ai_rag);
    assert!(!options.export_images);
    assert!(options.export_json);
    assert!(options.export_chunks);
    assert!(options.export_audit);
    assert_eq!(options.content_mode, "llm");
}

#[test]
fn build_cli_options_ai_rag_preserves_explicit_image_export() {
    let args = Args {
        input: None,
        output: None,
        batch: false,
        workers: 1,
        no_cache: false,
        ocr: "off".to_string(),
        ocr_backend: "auto".to_string(),
        ocr_language: None,
        tesseract_data_dir: None,
        mode: None,
        profile: None,
        content_mode: None,
        preview_only: false,
        caps_to_headings: true,
        _no_caps_to_headings: false,
        defragment_short: true,
        _no_defragment_short: false,
        heading_size_ratio: 1.15,
        orphan_max_len: 45,
        remove_headers_footers: true,
        _no_remove_headers_footers: false,
        insert_page_breaks: false,
        export_images: true,
        export_json: false,
        export_chunks: false,
        export_audit: false,
        strict_quality: false,
        strict_embed: false,
        ai_rag: true,
        chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
        chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
        no_chunk_merge_peers: false,
        password: None,
        clear_cache: false,
        setup: false,
        ocr_doctor: false,
        audit: false,
        layout_inspect: false,
    };
    let options = build_cli_options(&args).expect("options");
    assert!(options.ai_rag);
    assert!(options.export_images);
    assert!(options.export_json);
    assert!(options.export_chunks);
    assert!(options.export_audit);
}

#[test]
fn convert_one_writes_markdown_via_service_runtime() {
    let input = fixture_path("dummy.pdf");
    let dir = temp_output_dir("oximd_cli_smoke");
    let output = dir.join("dummy.md");
    let options = Options::default();
    let args = Args {
        input: Some(input.to_string_lossy().into_owned()),
        output: Some(output.to_string_lossy().into_owned()),
        batch: false,
        workers: 1,
        no_cache: true,
        ocr: "off".to_string(),
        ocr_backend: "auto".to_string(),
        ocr_language: None,
        tesseract_data_dir: None,
        mode: None,
        profile: None,
        content_mode: None,
        preview_only: false,
        caps_to_headings: true,
        _no_caps_to_headings: false,
        defragment_short: true,
        _no_defragment_short: false,
        heading_size_ratio: 1.15,
        orphan_max_len: 45,
        remove_headers_footers: true,
        _no_remove_headers_footers: false,
        insert_page_breaks: false,
        export_images: false,
        export_json: false,
        export_chunks: false,
        export_audit: false,
        strict_quality: false,
        strict_embed: false,
        ai_rag: false,
        chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
        chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
        no_chunk_merge_peers: false,
        password: None,
        clear_cache: false,
        setup: false,
        ocr_doctor: false,
        audit: false,
        layout_inspect: false,
    };

    convert_one(&input, &output, &options, &args).expect("convert one");
    let markdown = fs::read_to_string(&output).expect("markdown");
    assert!(!markdown.trim().is_empty());
    assert!(markdown.contains("Dummy"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn convert_one_writes_structured_json_and_chunks() {
    let input = fixture_path("dummy.pdf");
    let dir = temp_output_dir("oximd_cli_structured");
    let output = dir.join("dummy.md");
    let options = Options {
        export_json: true,
        export_chunks: true,
        ..Options::default()
    };
    let args = Args {
        input: Some(input.to_string_lossy().into_owned()),
        output: Some(output.to_string_lossy().into_owned()),
        batch: false,
        workers: 1,
        no_cache: true,
        ocr: "off".to_string(),
        ocr_backend: "auto".to_string(),
        ocr_language: None,
        tesseract_data_dir: None,
        mode: None,
        profile: None,
        content_mode: None,
        preview_only: false,
        caps_to_headings: true,
        _no_caps_to_headings: false,
        defragment_short: true,
        _no_defragment_short: false,
        heading_size_ratio: 1.15,
        orphan_max_len: 45,
        remove_headers_footers: true,
        _no_remove_headers_footers: false,
        insert_page_breaks: false,
        export_images: false,
        export_json: true,
        export_chunks: true,
        export_audit: false,
        strict_quality: false,
        strict_embed: false,
        ai_rag: false,
        chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
        chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
        no_chunk_merge_peers: false,
        password: None,
        clear_cache: false,
        setup: false,
        ocr_doctor: false,
        audit: false,
        layout_inspect: false,
    };

    convert_one(&input, &output, &options, &args).expect("convert one");
    assert!(output.exists());
    assert!(dir.join("dummy.structured.json").exists());
    assert!(dir.join("dummy.chunks.json").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn convert_one_writes_ai_rag_chunk_payload() {
    let input = fixture_path("dummy.pdf");
    let dir = temp_output_dir("oximd_cli_ai_rag");
    let output = dir.join("dummy.md");
    let stale_assets = dir.join("dummy_assets");
    fs::create_dir_all(&stale_assets).expect("create stale assets");
    fs::write(stale_assets.join("stale.txt"), b"old image").expect("write stale asset");
    let options = Options {
        export_json: true,
        export_chunks: true,
        export_audit: true,
        strict_quality: false,
        strict_embed: false,
        ai_rag: true,
        ..Options::default()
    };
    let args = Args {
        input: Some(input.to_string_lossy().into_owned()),
        output: Some(output.to_string_lossy().into_owned()),
        batch: false,
        workers: 1,
        no_cache: true,
        ocr: "off".to_string(),
        ocr_backend: "auto".to_string(),
        ocr_language: None,
        tesseract_data_dir: None,
        mode: None,
        profile: None,
        content_mode: None,
        preview_only: false,
        caps_to_headings: true,
        _no_caps_to_headings: false,
        defragment_short: true,
        _no_defragment_short: false,
        heading_size_ratio: 1.15,
        orphan_max_len: 45,
        remove_headers_footers: true,
        _no_remove_headers_footers: false,
        insert_page_breaks: false,
        export_images: false,
        export_json: false,
        export_chunks: false,
        export_audit: false,
        strict_quality: false,
        strict_embed: false,
        ai_rag: true,
        chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
        chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
        no_chunk_merge_peers: false,
        password: None,
        clear_cache: false,
        setup: false,
        ocr_doctor: false,
        audit: false,
        layout_inspect: false,
    };

    convert_one(&input, &output, &options, &args).expect("convert one");
    let chunks_text = fs::read_to_string(dir.join("dummy.chunks.json")).expect("chunks");
    let audit_text = fs::read_to_string(dir.join("dummy.audit.json")).expect("audit");
    assert!(chunks_text.contains("\"schema_version\":\"oximd.ai_rag.v2\""));
    assert!(!chunks_text.contains("\"markdown\""));
    assert!(chunks_text.contains("\"block_ids\""));
    assert!(chunks_text.contains("\"dense_text\""));
    assert!(chunks_text.contains("\"answer_text\""));
    assert!(audit_text.contains("\"confidence\""));
    assert!(dir.join("dummy.structured.json").exists());
    assert!(!dir.join("dummy_assets").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn options_cache_hash_changes_when_page_breaks_toggle() {
    let base = Options::default();
    let mut variant = base.clone();
    variant.insert_page_breaks = true;

    assert_ne!(
        options_cache_hash(&base).expect("base hash"),
        options_cache_hash(&variant).expect("variant hash")
    );
}

#[test]
fn args_parse_audit_mode() {
    let parsed = Args::try_parse_from(["oximd", "--audit", "dummy.pdf"]).expect("args");
    assert!(parsed.audit);
    assert_eq!(parsed.input.as_deref(), Some("dummy.pdf"));
}

#[test]
fn args_parse_layout_inspect_mode() {
    let parsed = Args::try_parse_from(["oximd", "--layout-inspect", "dummy.pdf"]).expect("args");
    assert!(parsed.layout_inspect);
    assert_eq!(parsed.input.as_deref(), Some("dummy.pdf"));
}

#[test]
fn args_parse_ocr_doctor_without_input() {
    let parsed = Args::try_parse_from(["oximd", "--ocr-doctor"]).expect("args");
    assert!(parsed.ocr_doctor);
    assert!(parsed.input.is_none());
}

#[test]
fn args_reject_removed_legacy_ocr_backend() {
    let err = Args::try_parse_from(["oximd", "--ocr-backend", "legacy_ocr", "dummy.pdf"])
        .expect_err("removed backend should fail");
    let text = err.to_string();
    assert!(text.contains("legacy_ocr"));
}

#[test]
fn args_reject_unavailable_rust_ocr_backend() {
    Args::try_parse_from(["oximd", "--ocr-backend", "rust", "dummy.pdf"])
        .expect_err("unavailable backend should fail");
}

#[test]
fn args_parse_tesseract_language_options() {
    let parsed = Args::try_parse_from([
        "oximd",
        "--ocr-backend",
        "tesseract",
        "--ocr-lang",
        "chi_sim+eng",
        "--tessdata-dir",
        "D:\\tessdata",
        "dummy.pdf",
    ])
    .expect("args");
    assert_eq!(parsed.ocr_backend, "tesseract");
    assert_eq!(parsed.ocr_language.as_deref(), Some("chi_sim+eng"));
    assert_eq!(parsed.tesseract_data_dir.as_deref(), Some("D:\\tessdata"));
}
