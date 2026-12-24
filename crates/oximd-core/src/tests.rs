use super::*;

#[test]
fn a_mode_sets_how_much_is_repaired_and_how_much_is_tidied() {
    let of = |mode| {
        let options = Options::of(mode);
        (options.profile, options.content_mode)
    };
    assert_eq!(
        of(Mode::Standard),
        (Profile::Quality, ContentMode::Preserve)
    );
    assert_eq!(of(Mode::Clean), (Profile::Quality, ContentMode::Smart));
    assert_eq!(of(Mode::Fast), (Profile::Fast, ContentMode::Preserve));
    assert_eq!(Options::of(Mode::default()), Options::default());
}

#[test]
fn a_choice_is_read_and_written_by_its_name() {
    for &mode in OcrMode::ALL {
        assert_eq!(mode.as_str().parse(), Ok(mode));
        assert_eq!(serde_json::to_string(&mode).unwrap(), format!("\"{mode}\""));
    }
    assert_eq!(" Force ".parse(), Ok(OcrMode::Force));
    assert_eq!(" AI ".parse(), Ok(Mode::Clean));
}

#[test]
fn an_unknown_choice_is_answered_with_the_known_ones() {
    let error = "legacy_ocr".parse::<OcrBackend>().unwrap_err();
    assert_eq!(error.to_string(), "choose from: auto, tesseract");
}

#[test]
fn only_llm_leaves_out_contents_pages_and_only_preserve_leaves_the_text_untidied() {
    let what_it_does = |mode: ContentMode| (mode.tidies_the_text(), mode.keeps_contents_pages());
    assert_eq!(what_it_does(ContentMode::Preserve), (false, true));
    assert_eq!(what_it_does(ContentMode::Smart), (true, true));
    assert_eq!(what_it_does(ContentMode::Llm), (true, false));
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
