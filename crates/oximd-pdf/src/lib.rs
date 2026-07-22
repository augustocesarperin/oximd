mod extract;
mod outline;
mod raster;
mod structure;
mod tables;
mod unicode;

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod extraction_contract_tests;

pub use extract::{PageExtractSignals, extract_document_bundle, probe_page_signals};
pub use outline::{PdfOutlineEntry, extract_document_outline, extract_outline_from_document};
pub use raster::{prepare_ocr_input_copy, render_pages_png};
pub use structure::{document_struct_tree_used, struct_tree_is_trustworthy};
pub use tables::{
    NativeTable, apply_tables_to_page, detect_tables_on_page, extract_tables_from_pages,
};

fn load_document(input_pdf: &str, password: Option<&str>) -> Result<lopdf::Document, String> {
    let mut doc = lopdf::Document::load(input_pdf)
        .map_err(|err| format!("cannot open PDF {input_pdf}: {err}"))?;
    if doc.is_encrypted() {
        doc.decrypt(password.unwrap_or_default().as_bytes())
            .map_err(|err| format!("cannot decrypt PDF {input_pdf}: {err}"))?;
    }
    Ok(doc)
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
