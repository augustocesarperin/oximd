#![no_main]

use std::env;
use std::fs;
use std::process;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let dir = env::temp_dir();
    let input = dir.join(format!("oximd-fuzz-convert-{}.pdf", process::id()));
    let output = dir.join(format!("oximd-fuzz-convert-{}.md", process::id()));
    if fs::write(&input, data).is_err() {
        return;
    }
    let Ok(options) = oximd_core::build_options(
        Some("ai"),
        Some("off"),
        None,
        None,
        None,
        false,
        false,
        false,
    ) else {
        return;
    };
    let _ = oximd_convert::convert_path(
        &input.to_string_lossy(),
        &output.to_string_lossy(),
        None,
        options,
    );
});
