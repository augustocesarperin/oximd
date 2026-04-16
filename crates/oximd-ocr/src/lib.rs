use std::path::Path;
use std::process::Command;

pub fn needs_ocr_probe(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages_to_check: usize,
) -> Result<bool, String> {
    oximd_document::needs_ocr_probe(input_pdf, pdf_password, pages_to_check)
}

pub fn prepare_ocr_input(
    input_pdf: &str,
    pdf_password: Option<&str>,
    tmpdir: &Path,
) -> Result<String, String> {
    oximd_document::prepare_ocr_input(input_pdf, pdf_password, tmpdir)
}

pub fn tesseract_cli_available() -> bool {
    command_available("tesseract", &["--version"])
}

fn command_available(command: &str, args: &[&str]) -> bool {
    Command::new(command)
        .args(args)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_backend_report_bool() {
        let _ = tesseract_cli_available();
    }
}
