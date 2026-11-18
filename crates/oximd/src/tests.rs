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
    Args::try_parse_from(["oximd"]).expect("default args")
}

#[test]
fn setup_prefers_the_bundled_server_over_another_installation() {
    let dir = temp_output_dir("oximd setup");
    let cli = dir.join("oximd");
    let server = dir.join(format!("oximd-mcp{}", std::env::consts::EXE_SUFFIX));
    assert_eq!(mcp_entry(Some(&cli))["oximd"]["command"], "oximd-mcp");
    fs::write(&server, b"test").unwrap();
    assert_eq!(
        mcp_entry(Some(&cli))["oximd"]["command"],
        server.to_str().unwrap()
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_conversion_with_a_password_never_uses_the_cache() {
    let options = Options::default();
    let mut args = base_args();
    assert!(cache_allowed(Path::new("book.pdf"), &args, &options));
    args.password = Some("secret".to_string());
    assert!(!cache_allowed(Path::new("book.pdf"), &args, &options));
}

#[test]
fn ocr_of_external_html_assets_is_not_keyed_by_the_html_alone() {
    let args = base_args();
    let mut options = Options::default();
    let html = Path::new("chapter.xhtml");
    assert!(cache_allowed(html, &args, &options));
    for mode in ["glyphs", "auto", "force"] {
        options.ocr_mode = mode.into();
        assert!(!cache_allowed(html, &args, &options));
        assert!(cache_allowed(Path::new("book.epub"), &args, &options));
    }
}

#[test]
fn an_unidentified_build_cannot_reuse_other_builds_markdown() {
    let options = Options::default();
    assert!(options_cache_hash(&options, None).is_none());
    assert_ne!(
        options_cache_hash(&options, Some("old")),
        options_cache_hash(&options, Some("new"))
    );
}

#[test]
fn changing_external_ocr_models_cannot_leave_stale_markdown() {
    let args = base_args();
    let mut options = Options {
        ocr_backend: "tesseract".into(),
        ocr_mode: "auto".into(),
        ..Options::default()
    };
    assert!(!cache_allowed(Path::new("book.pdf"), &args, &options));
    options.ocr_mode = "off".into();
    assert!(cache_allowed(Path::new("book.pdf"), &args, &options));
    options.ocr_mode = "auto".into();
    options.ocr_backend = "auto".into();
    options.ocr_language = Some("por+eng".into());
    assert!(cache_allowed(Path::new("book.pdf"), &args, &options));
    options.ocr_language = Some("jpn".into());
    assert!(!cache_allowed(Path::new("book.pdf"), &args, &options));
}

#[test]
fn strict_gates_judge_markup_by_its_own_text() {
    let dir = temp_output_dir("oximd_strict_markup");
    let page = |name: &str, text: &str| {
        let input = dir.join(name);
        let html = format!("<html><body><h1>Title</h1><p>{text}</p></body></html>");
        fs::write(&input, html).unwrap();
        input
    };
    let clean = page("clean.html", &"Readable text stays readable. ".repeat(20));
    let damaged = page(
        "damaged.html",
        &"A programa\u{fffd}\u{fffd}o b\u{fffd}sica. ".repeat(20),
    );
    let mut args = base_args();
    args.no_cache = true;
    args.export_audit = true;
    args.strict_quality = true;
    args.strict_embed = true;
    let options = build_cli_options(&args).unwrap();
    let convert = |input: &Path| {
        let output = input.with_extension("md");
        let result = convert_one(input, &output, &options, &args, &dir.join("cache"));
        (
            result,
            output.exists(),
            input.with_extension("audit.json").exists(),
        )
    };
    let (passed, refused) = (convert(&clean), convert(&damaged));
    let _ = fs::remove_dir_all(&dir);
    assert!(passed.0.is_ok(), "{:?}", passed.0);
    assert_eq!((passed.1, passed.2), (true, true));
    let message = refused.0.unwrap_err().to_string();
    assert!(message.contains("encoding_suspect"), "{message}");
    assert_eq!((refused.1, refused.2), (false, true));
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
        ocr: "auto".to_string(),
        mode: Some("clean".to_string()),
        ..base_args()
    };
    let options = build_cli_options(&args).expect("options");
    assert_eq!(options.profile, "quality");
    assert_eq!(options.content_mode, "smart");
}

#[test]
fn the_older_no_options_turn_their_repair_off() {
    let defaults = build_cli_options(&base_args()).expect("options");
    assert!(defaults.caps_to_headings && defaults.defragment_short);
    assert!(defaults.remove_headers_footers);
    let args = Args::try_parse_from([
        "oximd",
        "--no-caps-to-headings",
        "--no-defragment-short",
        "--no-remove-headers-footers",
        "dummy.pdf",
    ])
    .expect("args");
    let options = build_cli_options(&args).expect("options");
    assert!(!options.caps_to_headings);
    assert!(!options.defragment_short);
    assert!(!options.remove_headers_footers);
}

#[test]
fn build_cli_options_applies_chunk_limits() {
    let args = Args {
        ocr: "auto".to_string(),
        export_chunks: true,
        chunk_max_chars: 1024,
        chunk_max_tokens: 256,
        ..base_args()
    };
    let options = build_cli_options(&args).expect("options");
    assert_eq!(options.chunk_max_chars, 1024);
    assert_eq!(options.chunk_max_tokens, 256);
}

#[test]
fn build_cli_options_applies_tesseract_language_options() {
    let args = Args {
        ocr: "force".to_string(),
        ocr_backend: "tesseract".to_string(),
        ocr_language: Some(" chi_sim+eng ".to_string()),
        tesseract_data_dir: Some(" D:\\tessdata ".to_string()),
        ..base_args()
    };
    let options = build_cli_options(&args).expect("options");
    assert_eq!(options.ocr_language.as_deref(), Some("chi_sim+eng"));
    assert_eq!(options.tesseract_data_dir.as_deref(), Some("D:\\tessdata"));
}

#[test]
fn an_unknown_mode_names_the_valid_choices() {
    let mut args = base_args();
    args.mode = Some("xyz".to_string());

    let err = build_cli_options(&args).expect_err("unknown mode");

    assert!(err.contains("invalid mode 'xyz'"), "{err}");
    assert!(err.contains("clean"), "{err}");
}

#[test]
fn batch_outputs_of_documents_sharing_a_name_do_not_collide() {
    let inputs = [
        PathBuf::from("in/report.pdf"),
        PathBuf::from("in/Report.epub"),
        PathBuf::from("in/notes.html"),
    ];

    let outputs = markdown_output_paths(&inputs, Some(Path::new("out")));

    assert_eq!(
        outputs,
        [
            PathBuf::from("out/report.pdf.md"),
            PathBuf::from("out/Report.epub.md"),
            PathBuf::from("out/notes.md"),
        ]
    );
}

#[test]
fn build_cli_options_ai_rag_enables_text_sidecars_without_images() {
    let args = Args {
        ocr: "auto".to_string(),
        ai_rag: true,
        ..base_args()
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
fn rag_chunks_write_only_markdown_and_retrieval_data_by_default() {
    let input = fixture_path("dummy.pdf");
    let dir = temp_output_dir("oximd_cli_rag_chunks");
    let args = Args::try_parse_from(["oximd", "--rag-chunks", "--no-cache"]).unwrap();
    let options = build_cli_options(&args).unwrap();
    assert!(options.ai_rag && options.export_chunks);
    assert_eq!(options.content_mode, "llm");
    let output = dir.join("dummy.md");
    convert_one(&input, &output, &options, &args, &dir.join("cache")).unwrap();
    assert!(output.exists());
    let chunks = fs::read_to_string(dir.join("dummy.chunks.json")).unwrap();
    assert!(chunks.contains("\"schema_version\":\"oximd.ai_rag.v2\""));
    assert!(!dir.join("dummy.structured.json").exists());
    assert!(!dir.join("dummy.audit.json").exists());
    let extra = Args::try_parse_from([
        "oximd",
        "--rag-chunks",
        "--export-audit",
        "--content-mode",
        "smart",
    ])
    .unwrap();
    let options = build_cli_options(&extra).unwrap();
    assert!(options.export_audit && !options.export_json);
    assert_eq!(options.content_mode, "smart");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn build_cli_options_ai_rag_preserves_explicit_image_export() {
    let args = Args {
        export_images: true,
        ai_rag: true,
        ..base_args()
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
        no_cache: true,
        ..base_args()
    };

    convert_one(&input, &output, &options, &args, &dir.join("cache")).expect("convert one");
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
        no_cache: true,
        export_json: true,
        export_chunks: true,
        ..base_args()
    };

    convert_one(&input, &output, &options, &args, &dir.join("cache")).expect("convert one");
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
    fs::write(stale_assets.join("img_001_01.png"), b"old image").expect("write stale image");
    fs::write(stale_assets.join("notes.txt"), b"mine").expect("write user file");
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
        no_cache: true,
        ai_rag: true,
        ..base_args()
    };

    convert_one(&input, &output, &options, &args, &dir.join("cache")).expect("convert one");
    let chunks_text = fs::read_to_string(dir.join("dummy.chunks.json")).expect("chunks");
    let audit_text = fs::read_to_string(dir.join("dummy.audit.json")).expect("audit");
    assert!(chunks_text.contains("\"schema_version\":\"oximd.ai_rag.v2\""));
    assert!(!chunks_text.contains("\"markdown\""));
    assert!(chunks_text.contains("\"block_ids\""));
    assert!(chunks_text.contains("\"dense_text\""));
    assert!(chunks_text.contains("\"answer_text\""));
    assert!(audit_text.contains("\"confidence\""));
    assert!(dir.join("dummy.structured.json").exists());
    assert_eq!(
        fs::read(stale_assets.join("img_001_01.png")).unwrap(),
        b"old image"
    );
    assert!(stale_assets.join("notes.txt").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn options_cache_hash_changes_when_page_breaks_toggle() {
    let base = Options::default();
    let mut variant = base.clone();
    variant.insert_page_breaks = true;

    assert_ne!(
        options_cache_hash(&base, build_fingerprint()).expect("base hash"),
        options_cache_hash(&variant, build_fingerprint()).expect("variant hash")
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
fn glyph_only_ocr_is_selectable() {
    let args = Args::try_parse_from(["oximd", "--ocr", "glyphs", "book.pdf"]).unwrap();
    assert_eq!(args.ocr, "glyphs");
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

#[test]
fn a_cached_conversion_is_served_until_the_options_change() {
    let input = fixture_path("dummy.pdf");
    let dir = temp_output_dir("oximd_cli_cache");
    let cache = dir.join("cache");
    let output = dir.join("dummy.md");
    let args = base_args();
    let options = build_cli_options(&args).expect("options");
    let hash = options_cache_hash(&options, build_fingerprint()).expect("hash");
    cache_store_markdown(
        &cache,
        &input,
        "from the cache\n",
        Some(&hash),
        DEFAULT_MAX_CACHE_SIZE_MB,
    )
    .expect("store");

    convert_one(&input, &output, &options, &args, &cache).expect("cached");
    let served = fs::read_to_string(&output).expect("served");
    let mut paged = options.clone();
    paged.insert_page_breaks = true;
    convert_one(&input, &output, &paged, &args, &cache).expect("other options");
    let reconverted = fs::read_to_string(&output).expect("reconverted");
    let uncached = Args {
        no_cache: true,
        ..base_args()
    };
    convert_one(&input, &output, &options, &uncached, &cache).expect("no cache");
    let bypassed = fs::read_to_string(&output).expect("bypassed");
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(served, "from the cache\n");
    assert!(reconverted.contains("Dummy"), "{reconverted}");
    assert!(bypassed.contains("Dummy"), "{bypassed}");
}

#[test]
fn a_batch_with_a_broken_file_fails_but_converts_the_rest() {
    let dir = temp_output_dir("oximd_cli_batch_exit");
    fs::copy(fixture_path("dummy.pdf"), dir.join("good.pdf")).expect("copy");
    fs::write(dir.join("broken.pdf"), b"%PDF-1.4 not a document at all").expect("write");
    let args = Args {
        batch: true,
        no_cache: true,
        ..base_args()
    };
    let options = build_cli_options(&args).expect("options");

    let with_broken = run_batch(&dir, None, &options, &args).expect("batch");
    let good = fs::read_to_string(dir.join("good.md")).unwrap_or_default();
    fs::remove_file(dir.join("broken.pdf")).expect("remove");
    let all_good = run_batch(&dir, None, &options, &args).expect("batch");
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(with_broken, ExitCode::FAILURE);
    assert!(good.contains("Dummy"), "{good}");
    assert_eq!(all_good, ExitCode::SUCCESS);
}

#[test]
fn a_missing_input_is_reported_as_not_found() {
    let dir = temp_output_dir("oximd_cli_missing");
    let input = dir.join("absent.pdf");
    let args = Args {
        no_cache: true,
        ..base_args()
    };

    let result = convert_one(
        &input,
        &dir.join("absent.md"),
        &Options::default(),
        &args,
        &dir.join("cache"),
    );
    let _ = fs::remove_dir_all(&dir);

    let Err(err) = result else {
        panic!("a missing file converted");
    };
    assert!(matches!(err, Error::NotFound(_)));
    assert!(format_typed_runtime_error(&input, &err).contains("absent.pdf"));
}

#[test]
fn the_cache_key_names_the_build_that_made_the_entry() {
    let options = build_cli_options(&base_args()).expect("options");
    let hash = options_cache_hash(&options, build_fingerprint()).expect("hash");

    assert!(
        hash.starts_with(build_fingerprint().expect("build hash")),
        "{hash}"
    );
    assert_ne!(
        hash,
        options_cache_hash(
            &Options {
                insert_page_breaks: true,
                ..options.clone()
            },
            build_fingerprint()
        )
        .expect("hash")
    );
}

#[test]
fn a_batch_audit_reports_every_file_and_fails_if_one_cannot_be_read() {
    let dir = temp_output_dir("oximd_cli_batch_audit");
    fs::copy(fixture_path("dummy.pdf"), dir.join("good.pdf")).expect("copy");
    fs::write(dir.join("broken.pdf"), b"%PDF-1.4 not a document at all").expect("write");
    let mut seen = Vec::new();

    let code = report_each(&dir, true, |path| {
        seen.push(
            Path::new(path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        inspect_path(path, None, AUDIT_SAMPLE_PAGES)
    });
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(seen, ["broken.pdf", "good.pdf"]);
    assert_eq!(code, Ok(ExitCode::FAILURE));
}
