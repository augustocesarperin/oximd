use oximd_core::Error;

mod content_stream;
mod extract;
mod outline;
mod raster;
mod repair;
mod ruled_tables;
mod standard_fonts;
mod stream;
mod structure;
mod tables;
mod unicode;

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod extraction_contract_tests;

pub use extract::{
    ExtractedDocument, ExtractedPage, PageExtractSignals, extract_document,
    extract_document_bundle, probe_page_signals, sample_needs_ocr,
};
pub use outline::PdfOutlineEntry;
pub use raster::{prepare_ocr_input_copy, render_pages_png};
pub use stream::decoded_stream_bytes;
pub use tables::{
    NativeTable, apply_tables_to_page, detect_tables_on_page, extract_tables_from_pages,
};

pub fn load_document_repairing(input_pdf: &str) -> Result<lopdf::Document, Error> {
    let data = std::fs::read(input_pdf).map_err(|err| Error::opening(input_pdf, err))?;
    if !has_pdf_header(&data) {
        return Err(Error::NotPdf);
    }
    let mut doc = lopdf::Document::load_mem(&data).or_else(|err| {
        repair::rebuild_cross_reference(&data)
            .and_then(|repaired| lopdf::Document::load_mem(&repaired).ok())
            .ok_or_else(|| Error::Damaged(err.to_string()))
    })?;
    if !doc.is_encrypted() {
        repair::pin_compressed_objects(&mut doc);
    }
    Ok(doc)
}

pub fn open_document(input_pdf: &str, password: Option<&str>) -> Result<lopdf::Document, Error> {
    let mut doc = load_document_repairing(input_pdf)?;
    if doc.is_encrypted() {
        let password = password.unwrap_or_default();
        doc.decrypt(password.as_bytes())
            .map_err(|err| decryption_error(err, password.is_empty()))?;
    }
    Ok(doc)
}

fn decryption_error(err: lopdf::Error, no_password: bool) -> Error {
    use lopdf::encryption::DecryptionError as Cause;
    match err {
        lopdf::Error::Decryption(Cause::IncorrectPassword) if no_password => {
            Error::PasswordRequired
        }
        lopdf::Error::Decryption(Cause::IncorrectPassword) => Error::WrongPassword,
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
    fn dummy_pdf_line_has_no_false_spaces() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/pdf-regression/dummy.pdf"
        );
        let pages = crate::extract_document_bundle(path, None, 1).expect("extract");
        let text = &pages[0][0].1;
        assert_eq!(text, "Dummy PDF file");
    }
}
