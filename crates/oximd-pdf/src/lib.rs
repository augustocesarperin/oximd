use lopdf::LoadOptions;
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
mod tests;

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
    let mut doc = match parse(&data) {
        Ok(doc) => doc,
        Err(err @ (lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_))) => {
            return Err(decryption_error(err, password.is_none_or(str::is_empty)));
        }
        Err(err) => {
            let Some(repaired) = repair::rebuild_cross_reference(&data) else {
                return Err(Error::Damaged(err.to_string()));
            };
            match parse(&repaired) {
                Ok(doc) => doc,
                Err(err @ (lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_))) => {
                    return Err(decryption_error(err, password.is_none_or(str::is_empty)));
                }
                Err(_) => return Err(Error::Damaged(err.to_string())),
            }
        }
    };
    if !doc.is_encrypted() {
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
    fn dummy_pdf_line_has_no_false_spaces() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/dummy.pdf");
        let pages = crate::extract_document_bundle(path, None, 1).expect("extract");
        let text = &pages[0][0].1;
        assert_eq!(text, "Dummy PDF file");
    }
}
