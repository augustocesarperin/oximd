use super::*;

#[test]
fn only_the_clean_mode_and_the_retrieval_files_tidy_the_text() {
    let tidies = |mode, ai_rag| {
        let options = Options {
            ai_rag,
            ..Options::of(mode)
        };
        options.tidies_the_text()
    };
    assert!(!tidies(Mode::Standard, false) && !tidies(Mode::Fast, false));
    assert!(tidies(Mode::Clean, false) && tidies(Mode::Standard, true));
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
fn the_cache_key_changes_with_every_option() {
    let base = Options::default();
    let variants = [
        Options::of(Mode::Clean),
        Options {
            export_json: true,
            ..base.clone()
        },
        Options {
            chunk_max_tokens: base.chunk_max_tokens + 64,
            ..base.clone()
        },
        Options {
            ocr_language: Some("chi_sim+eng".to_string()),
            ..base.clone()
        },
    ];
    for variant in variants {
        assert_ne!(base.cache_key(), variant.cache_key(), "{variant:?}");
    }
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
