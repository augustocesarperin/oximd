use std::path::PathBuf;
use std::process::Command;

use mupdf::pdf::{Encryption, PdfDocument, PdfWriteOptions};
use mupdf::text_page::TextBlockType;
use mupdf::{Document, TextPageFlags};

pub fn needs_ocr_probe(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages_to_check: usize,
) -> Result<bool, String> {
    let doc = open_document_with_password(input_pdf, pdf_password)?;
    let total = usize::try_from(doc.page_count().map_err(|err| err.to_string())?)
        .map_err(|err| err.to_string())?
        .min(pages_to_check.max(1));
    if total == 0 {
        return Ok(false);
    }

    let mut text_chars = 0usize;
    let mut scanned_indicators = 0usize;

    for page_index in 0..total {
        let page = doc
            .load_page(i32::try_from(page_index).map_err(|err| err.to_string())?)
            .map_err(|err| err.to_string())?;
        let page_bounds = page.bounds().map_err(|err| err.to_string())?;
        let page_area =
            ((page_bounds.x1 - page_bounds.x0) * (page_bounds.y1 - page_bounds.y0)).abs() as f64;
        let text_page = page
            .to_text_page(TextPageFlags::PRESERVE_IMAGES)
            .map_err(|err| err.to_string())?;
        let text = text_page.to_text().map_err(|err| err.to_string())?;
        text_chars += text.trim().len();

        for block in text_page.blocks() {
            if block.r#type() != TextBlockType::Image {
                continue;
            }
            let bounds = block.bounds();
            let bbox_area = ((bounds.x1 - bounds.x0) * (bounds.y1 - bounds.y0)).abs() as f64;
            if page_area > 0.0 && bbox_area > 0.3 * page_area {
                scanned_indicators += 1;
            }
        }
    }

    if text_chars < 100 && scanned_indicators > 0 {
        return Ok(true);
    }

    let avg_text_per_page = text_chars as f64 / total as f64;
    Ok(avg_text_per_page < 50.0 && scanned_indicators > 0)
}

pub fn prepare_ocr_input(
    input_pdf: &str,
    pdf_password: Option<&str>,
    tmpdir: &PathBuf,
) -> Result<String, String> {
    if pdf_password.filter(|value| !value.is_empty()).is_none() {
        return Ok(input_pdf.to_string());
    }

    let doc = open_document_with_password(input_pdf, pdf_password)?;
    let needs_password = doc.needs_password().map_err(|err| err.to_string())?;
    if !needs_password {
        return Ok(input_pdf.to_string());
    }

    let pdf_doc = PdfDocument::try_from(doc).map_err(|err| err.to_string())?;
    let mut options = PdfWriteOptions::default();
    options.set_encryption(Encryption::None);
    let tmp_plain = tmpdir.join("decrypted_input.pdf");
    pdf_doc
        .save_with_options(tmp_plain.to_string_lossy().as_ref(), options)
        .map_err(|err| err.to_string())?;
    Ok(tmp_plain.to_string_lossy().to_string())
}

pub fn tesseract_cli_available() -> bool {
    command_available("tesseract", &["--version"])
}

pub fn ocrmypdf_cli_available() -> bool {
    command_available("ocrmypdf", &["--version"]) && tesseract_cli_available()
}

fn command_available(command: &str, args: &[&str]) -> bool {
    Command::new(command)
        .args(args)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn open_document_with_password(
    input_pdf: &str,
    pdf_password: Option<&str>,
) -> Result<Document, String> {
    let mut doc = Document::open(input_pdf).map_err(|err| err.to_string())?;
    let needs_password = doc.needs_password().map_err(|err| err.to_string())?;
    if needs_password {
        let Some(password) = pdf_password else {
            return Err("Password required to open this PDF.".to_string());
        };
        let authenticated = doc.authenticate(password).map_err(|err| err.to_string())?;
        if !authenticated {
            return Err("Incorrect PDF password or cannot decrypt.".to_string());
        }
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_backends_report_bool() {
        let _ = tesseract_cli_available();
        let _ = ocrmypdf_cli_available();
    }
}
