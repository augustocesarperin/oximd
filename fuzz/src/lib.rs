use std::env;
use std::fs;
use std::process;

pub fn convert(data: &[u8], extension: &str) {
    let name = format!("oximd-fuzz-{extension}-{}", process::id());
    let input = env::temp_dir().join(format!("{name}.{extension}"));
    let output = env::temp_dir().join(format!("{name}.md"));
    if fs::write(&input, data).is_err() {
        return;
    }
    let options = oximd_core::build_options(Some("ai"), Some("off"), None, None, None);
    let _ = oximd_convert::convert_path(
        &input.to_string_lossy(),
        &output.to_string_lossy(),
        None,
        options.expect("valid options"),
    );
}
