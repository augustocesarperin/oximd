#![no_main]

use std::env;
use std::fs;
use std::process;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let path = env::temp_dir().join(format!("oximd-fuzz-extract-{}.pdf", process::id()));
    if fs::write(&path, data).is_err() {
        return;
    }
    if let Ok(pages) = oximd_pdf::extract_document_pages(&path.to_string_lossy(), None, 64) {
        for page in pages {
            if let Some(error) = page.signals.extraction_error {
                assert!(!error.contains("panicked"), "{error}");
            }
        }
    }
});
