use std::fs;
use std::path::Path;

use lopdf::{Dictionary, Document, Object, decode_text_string};
use oximd_core::{DocumentInfo, Error, PageSignals, StructuredBlockRecord, full_path};

use crate::extract::{extract_document, probe_page_signals, sample_needs_ocr};
use crate::objects::{dict_at, resolve};
use crate::open_document;
use crate::outline::PdfOutlineEntry;
use crate::tables::{apply_tables_to_page, extract_tables_from_pages};

pub fn document_info(path: &str, pdf_password: Option<&str>) -> Result<DocumentInfo, Error> {
    let file = Path::new(path);
    let size_bytes = fs::metadata(file)
        .map_err(|err| Error::opening(file, err))?
        .len();
    let doc = open_document(path, pdf_password)?;
    let info = dict_at(&doc, &doc.trailer, b"Info");
    let value = |key: &[u8]| info_value(&doc, info?, key);
    Ok(DocumentInfo {
        filename: file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        path: full_path(file),
        size_bytes,
        page_count: doc.get_pages().len(),
        pdf_version: doc.version.clone(),
        encrypted: doc.was_encrypted(),
        title: value(b"Title"),
        author: value(b"Author"),
        subject: value(b"Subject"),
        keywords: value(b"Keywords"),
        creator: value(b"Creator"),
        producer: value(b"Producer"),
        creation_date: value(b"CreationDate"),
        mod_date: value(b"ModDate"),
    })
}

fn info_value(doc: &Document, dict: &Dictionary, key: &[u8]) -> Option<String> {
    let object = resolve(doc, dict.get(key).ok()?);
    let text = match object {
        Object::String(..) => decode_text_string(object).ok()?,
        Object::Name(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub fn needs_ocr_probe(
    input_pdf: &str,
    pdf_password: Option<&str>,
    pages_to_check: usize,
) -> Result<bool, Error> {
    let signals = probe_page_signals(input_pdf, pdf_password, pages_to_check)?;
    Ok(sample_needs_ocr(&signals))
}

pub struct PdfDocument {
    pub pages: Vec<Vec<StructuredBlockRecord>>,
    pub page_signals: Vec<PageSignals>,
    pub outline: Vec<PdfOutlineEntry>,
    pub struct_tree_used: bool,
}

pub fn read_pdf(input_pdf: &str, pdf_password: Option<&str>) -> Result<PdfDocument, Error> {
    let document = extract_document(input_pdf, pdf_password, usize::MAX)?;
    let (mut pages, page_signals): (Vec<_>, Vec<_>) = document
        .pages
        .into_iter()
        .map(|page| (page.blocks, page.signals))
        .unzip();
    for (page_index, page_tables) in extract_tables_from_pages(&pages) {
        if let Some(page) = pages.get_mut(page_index) {
            *page = apply_tables_to_page(page, &page_tables);
        }
    }
    Ok(PdfDocument {
        pages,
        page_signals,
        outline: document.outline,
        struct_tree_used: document.struct_tree_used,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    #[test]
    fn the_title_of_a_document_may_be_an_object_of_its_own() {
        let mut doc = Document::new();
        let title = doc.add_object(Object::string_literal("Sample Title"));
        let info = dictionary! { "Title" => title };

        let title = info_value(&doc, &info, b"Title");

        assert_eq!(title.as_deref(), Some("Sample Title"));
    }
}
