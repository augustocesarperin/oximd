use lopdf::LoadOptions;
use oximd_core::Error;

mod bidi;
mod bytes;
mod content_stream;
mod document;
mod extract;
mod objects;
mod outline;
mod page_images;
mod picture_page;
mod pictures;
mod repair;
mod ruled_tables;
mod standard_fonts;
mod stream;
mod structure;
mod symbol_fonts;
mod tables;
mod unicode;

#[cfg(test)]
mod tests;

pub use document::{PdfDocument, document_info, needs_ocr_probe, read_pdf};
#[cfg(test)]
pub(crate) use extract::extract_blocks;
pub use extract::{
    ExtractedDocument, ExtractedPage, PageExtractSignals, ReadPage, ReadSign, ReadText, TextTurn,
    extract_document, lay_out_read_page, mark_page_edges, page_body_size, probe_page_signals,
    reads_as_a_sentence, sample_needs_ocr,
};
pub use outline::PdfOutlineEntry;
pub use page_images::{PageImage, PageImages};
pub use picture_page::{is_picture, save_picture_as_pdf};
pub use pictures::{
    ExportedImage, ImageForOcr, MAX_IMAGES_PER_PAGE, export_pdf_images,
    write_selected_images_for_ocr,
};
pub use symbol_fonts::symbol_font_char;
pub use tables::{
    PdfTable, apply_tables_to_page, detect_tables_on_page, extract_tables_from_pages,
};
pub use unicode::is_monospace_font_name;

pub fn open_document(input_pdf: &str, password: Option<&str>) -> Result<lopdf::Document, Error> {
    let doc = load_document(input_pdf, password)?;
    if doc.is_encrypted() {
        return Err(Error::PasswordRequired);
    }
    if doc.page_iter().next().is_none() {
        return Err(Error::Damaged("no page could be read".into()));
    }
    Ok(doc)
}

fn load_document(input_pdf: &str, password: Option<&str>) -> Result<lopdf::Document, Error> {
    let data = std::fs::read(input_pdf).map_err(|err| Error::opening(input_pdf, err))?;
    if !has_pdf_header(&data) {
        return Err(Error::NotPdf);
    }
    let parse = |bytes: &[u8]| match password {
        Some(password) => {
            lopdf::Document::load_mem_with_options(bytes, LoadOptions::with_password(password))
        }
        None => lopdf::Document::load_mem(bytes),
    };
    let (mut doc, parsed) = match parse(&data) {
        Ok(doc) if !doc.is_encrypted() && repair::has_misplaced_objects(&doc, &data) => {
            let repaired = repair::rebuild_cross_reference(&data);
            repaired
                .and_then(|data| Some((parse(&data).ok()?, data)))
                .filter(|(repaired, _)| repaired.get_pages().len() >= doc.get_pages().len())
                .unwrap_or((doc, data))
        }
        Ok(doc) => (doc, data),
        Err(err @ (lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_))) => {
            return Err(decryption_error(err, password.is_none_or(str::is_empty)));
        }
        Err(err) => {
            let Some(repaired) = repair::rebuild_cross_reference(&data) else {
                return Err(Error::Damaged(err.to_string()));
            };
            match parse(&repaired) {
                Ok(doc) => (doc, repaired),
                Err(err @ (lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_))) => {
                    return Err(decryption_error(err, password.is_none_or(str::is_empty)));
                }
                Err(_) => return Err(Error::Damaged(err.to_string())),
            }
        }
    };
    if !doc.is_encrypted() {
        repair::fill_streams_without_length(&mut doc, &parsed);
        repair::pin_compressed_objects(&mut doc);
    }
    Ok(doc)
}

fn decryption_error(err: lopdf::Error, no_password: bool) -> Error {
    use lopdf::encryption::DecryptionError as Cause;
    match err {
        lopdf::Error::InvalidPassword | lopdf::Error::Decryption(Cause::IncorrectPassword)
            if no_password =>
        {
            Error::PasswordRequired
        }
        lopdf::Error::InvalidPassword | lopdf::Error::Decryption(Cause::IncorrectPassword) => {
            Error::WrongPassword
        }
        lopdf::Error::Decryption(
            Cause::UnsupportedEncryption | Cause::InvalidKeyLength | Cause::InvalidRevision,
        ) => Error::UnsupportedEncryption,
        other => Error::Damaged(other.to_string()),
    }
}

fn has_pdf_header(data: &[u8]) -> bool {
    data[..data.len().min(1024)]
        .windows(5)
        .any(|window| window == b"%PDF-")
}

#[cfg(test)]
mod smoke {
    #[test]
    fn a_stream_written_without_its_length_keeps_its_content() {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
             /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> >>",
            "<< >>\nstream\nBT /F1 12 Tf 72 700 Td (Recovered without a length) Tj ET\nendstream",
        ];
        let mut pdf = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (index, body) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
        }
        let xref = pdf.len();
        let size = objects.len() + 1;
        pdf.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
        for offset in &offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n")
                .as_bytes(),
        );
        let path = std::env::temp_dir().join(format!("oximd-no-length-{}.pdf", std::process::id()));
        std::fs::write(&path, &pdf).expect("write fixture");
        let pages = crate::extract_blocks(path.to_str().expect("utf-8 path"), None, 1);
        std::fs::remove_file(&path).expect("remove fixture");
        let text: Vec<String> = pages.expect("extract")[0]
            .iter()
            .map(|block| block.text.clone())
            .collect();
        assert_eq!(text, ["Recovered without a length"]);
    }

    #[test]
    fn dummy_pdf_line_has_no_false_spaces() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/dummy.pdf");
        let pages = crate::extract_blocks(path, None, 1).expect("extract");
        let text = &pages[0][0].text;
        assert_eq!(text, "Dummy PDF file");
    }
}
