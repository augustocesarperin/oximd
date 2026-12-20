use super::*;

#[test]
fn mode_aliases_choose_the_same_defaults() {
    let options = |mode| build_options(Some(mode), None, None, None, None);
    assert_eq!(options(" AI "), options("clean"));
    assert_eq!(options("default"), options("standard"));
    assert_eq!(options(""), options("standard"));
    assert_eq!(
        options("turbo").unwrap_err(),
        "invalid mode 'turbo' (choose from: standard, clean, ai, fast)"
    );
}

#[test]
fn build_options_uses_mode_defaults() {
    let options = build_options(Some("fast"), None, None, None, None).expect("options");
    assert_eq!(options.profile, "fast");
    assert_eq!(options.content_mode, "preserve");
    assert_eq!(options.ocr_mode, "off");
    assert_eq!(options.ocr_backend, "auto");
    assert_eq!(options.chunk_max_chars, DEFAULT_CHUNK_MAX_CHARS);
    assert_eq!(options.chunk_max_tokens, DEFAULT_CHUNK_MAX_TOKENS);
}

#[test]
fn build_options_normalizes_ocr_inputs() {
    let options =
        build_options(None, Some(" Force "), Some(" TESSERACT "), None, None).expect("options");
    assert_eq!(options.ocr_mode, "force");
    assert_eq!(options.ocr_backend, "tesseract");
}

#[test]
fn build_options_rejects_unavailable_ocr_backend() {
    let err = build_options(None, None, Some("rust"), None, None)
        .expect_err("unavailable backend should fail");
    assert!(err.contains("invalid ocr_backend 'rust'"));
}

#[test]
fn build_options_rejects_invalid_ocr_mode() {
    let err = build_options(None, Some("weird"), None, None, None)
        .expect_err("invalid ocr_mode should fail");
    assert!(err.contains("invalid ocr_mode 'weird'"));
}

#[test]
fn build_options_rejects_invalid_ocr_backend() {
    let err = build_options(None, None, Some("custom"), None, None)
        .expect_err("invalid ocr_backend should fail");
    assert!(err.contains("invalid ocr_backend 'custom'"));
}

#[test]
fn build_options_rejects_removed_legacy_ocr_backend() {
    let err = build_options(None, None, Some("legacy_ocr"), None, None)
        .expect_err("removed backend should fail");
    assert!(err.contains("invalid ocr_backend 'legacy_ocr'"));
}

#[test]
fn cache_key_changes_with_exports() {
    let base = Options::default();
    let mut variant = base.clone();
    variant.export_json = true;
    assert_ne!(base.cache_key().unwrap(), variant.cache_key().unwrap());
    let mut audit_variant = base.clone();
    audit_variant.export_audit = true;
    assert_ne!(
        base.cache_key().unwrap(),
        audit_variant.cache_key().unwrap()
    );
}

#[test]
fn cache_key_changes_with_chunk_limits() {
    let base = Options::default();
    let mut variant = base.clone();
    variant.chunk_max_chars += 256;
    variant.chunk_max_tokens += 64;
    assert_ne!(base.cache_key().unwrap(), variant.cache_key().unwrap());
}

#[test]
fn cache_key_changes_with_tesseract_language_options() {
    let base = Options::default();
    let mut variant = base.clone();
    variant.ocr_language = Some("chi_sim+eng".to_string());
    variant.tesseract_data_dir = Some("D:\\tessdata".to_string());
    assert_ne!(base.cache_key().unwrap(), variant.cache_key().unwrap());
}

#[test]
fn the_whole_path_of_a_file_is_written_as_the_system_writes_it() {
    let path = full_path(std::path::Path::new("Cargo.toml"));
    assert!(std::path::Path::new(&path).is_absolute());
    assert!(
        path.ends_with("Cargo.toml") && !path.starts_with(r"\\?\"),
        "{path}"
    );
}
