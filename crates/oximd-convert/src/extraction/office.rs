use std::fs::File;
use std::io::Read;
use std::path::Path;

use oximd_core::{Error, LeftOutLine, LeftOutReason};

use super::MarkupDocument;
use super::assets::Assets;

mod chart;
mod compound;
mod counting;
mod diagram;
mod drawing;
mod equation;
mod excel;
mod flow;
mod formats;
mod math;
mod package;
mod pictures;
mod powerpoint;
mod stream;
mod text;
mod titles;
mod word;
mod xml;

use compound::SIGNATURE as OLD_CONTAINER;
use package::Package;

const ENDINGS: [&str; 15] = [
    "docx", "docm", "dotx", "dotm", "xlsx", "xlsm", "xltx", "xltm", "xlsb", "pptx", "pptm", "ppsx",
    "ppsm", "potx", "potm",
];
const NOT_OFFICE: &str = "The file is not a document of Word, Excel or PowerPoint.";

pub fn file_looks_like_office(path: &str) -> bool {
    has_ending(path, &ENDINGS)
        || match first_bytes(path) {
            Some(OLD_CONTAINER) => true,
            Some([b'P', b'K', 3, 4, ..]) => !has_ending(path, &["epub"]) && holds_office(path),
            _ => false,
        }
}

fn has_ending(path: &str, endings: &[&str]) -> bool {
    let ending = Path::new(path).extension().unwrap_or_default();
    endings
        .iter()
        .any(|known| ending.eq_ignore_ascii_case(known))
}

fn first_bytes(path: &str) -> Option<[u8; 8]> {
    let mut bytes = [0; 8];
    File::open(path).ok()?.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn holds_office(path: &str) -> bool {
    Package::open(path).is_ok_and(|mut package| package.main_part().is_some())
}

fn refuse_old_container(path: &str) -> Result<(), Error> {
    if first_bytes(path) != Some(OLD_CONTAINER) {
        return Ok(());
    }
    let name = "EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes);
    let name: Vec<u8> = name.collect();
    let bytes = std::fs::read(path)?;
    let is_encrypted = bytes.windows(name.len()).any(|window| window == name);
    Err(if is_encrypted {
        "The document is protected by a password: open it in its program and save it without one."
    } else {
        "This is the format Office used before 2007 (.doc, .xls, .ppt): open the document and save \
         it as .docx, .xlsx or .pptx."
    }
    .into())
}

pub(crate) fn extract_office(
    input_path: &str,
    output_md: &str,
    export_images: bool,
) -> Result<MarkupDocument, Error> {
    refuse_old_container(input_path)?;
    let mut package = Package::open(input_path)?;
    let main = package.main_part().ok_or(NOT_OFFICE)?;
    if main.ends_with(".bin") {
        return Err(
            "This is a binary workbook (.xlsb): open it in Excel and save it as .xlsx.".into(),
        );
    }
    let tree = package.tree(&main)?;
    let mut assets = Assets::new(output_md, export_images, false);
    let document = match tree.root().name() {
        "w:document" => word::read(&mut package, &main, &tree, &mut assets),
        "x:workbook" => excel::read(&mut package, &main, &tree, &mut assets),
        "p:presentation" => powerpoint::read(&mut package, &main, &tree, &mut assets),
        _ => return Err(NOT_OFFICE.into()),
    };
    assets.finish()?;
    Ok(document)
}

fn hidden_notice(kind: &str, names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("{kind} {one} is hidden and was left out.")),
        _ => Some(format!(
            "{kind}s {} are hidden and were left out.",
            names.join(", ")
        )),
    }
}

fn formula_notice(unread: usize) -> Option<String> {
    match unread {
        0 => None,
        1 => Some("One formula could not be read.".to_owned()),
        _ => Some(format!("{unread} formulas could not be read.")),
    }
}

#[derive(Default)]
struct Hidden {
    line: String,
    lines: Vec<LeftOutLine>,
}

impl Hidden {
    fn push(&mut self, text: &str) {
        self.line.push_str(text);
    }

    fn end_line(&mut self, page: usize) {
        let text = std::mem::take(&mut self.line);
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            self.lines.push(LeftOutLine {
                page,
                text,
                reason: LeftOutReason::Hidden,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::package::tests::{OnDisk, package};
    use super::*;

    #[test]
    fn a_document_is_known_by_its_name_or_by_what_it_holds() {
        assert!(file_looks_like_office("missing/Report.DOCX"));
        assert!(!file_looks_like_office("missing/report.pdf"));
        let word = package(&[
            ("[Content_Types].xml", "<Types/>"),
            ("word/document.xml", "<w/>"),
        ]);
        let without_ending = OnDisk::new("upload", &word);
        assert!(file_looks_like_office(&without_ending.path()));
        let other = package(&[("readme.txt", "words")]);
        let archive = OnDisk::new("words.zip", &other);
        assert!(!file_looks_like_office(&archive.path()));
    }

    #[test]
    fn an_old_or_protected_file_says_what_to_do() {
        let mut bytes = OLD_CONTAINER.to_vec();
        bytes.extend([0; 600]);
        let error = |bytes: &[u8]| {
            let file = OnDisk::new("old.doc", bytes);
            assert!(file_looks_like_office(&file.path()));
            extract_office(&file.path(), "out.md", false)
                .err()
                .unwrap()
                .to_string()
        };
        assert!(error(&bytes).contains(".docx"));
        bytes.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
        assert!(error(&bytes).contains("password"));
    }

    #[test]
    fn a_broken_file_gives_an_error() {
        let file = OnDisk::new("cut.docx", b"PK\x03\x04 cut here");
        assert!(extract_office(&file.path(), "out.md", false).is_err());
        let empty = OnDisk::new("empty.docx", &package(&[("word/document.xml", "")]));
        assert!(extract_office(&empty.path(), "out.md", false).is_err());
    }
}
