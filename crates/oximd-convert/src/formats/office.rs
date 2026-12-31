use std::fs::File;
use std::io::Read;
use std::path::Path;

use oximd_core::{Error, LeftOutLine, LeftOutReason};

use super::MarkupDocument;
use super::assets::Assets;
use super::charset::decode_markup;
use super::html::file_looks_like_html;

mod art;
mod bytes;
mod chart;
mod compound;
mod counting;
mod diagram;
mod drawing;
mod equation;
mod excel;
mod flow;
mod listing;
mod math;
mod number_formats;
mod package;
mod pictures;
mod powerpoint;
mod stream;
mod text;
mod titles;
mod word;
mod xml;

use compound::{Container, SIGNATURE as OLD_CONTAINER};
use package::Package;
use xml::Tree;

const ENDINGS: [&str; 15] = [
    "docx", "docm", "dotx", "dotm", "xlsx", "xlsm", "xltx", "xltm", "xlsb", "pptx", "pptm", "ppsx",
    "ppsm", "potx", "potm",
];
/// The names from before 2007. Some programs give them to web pages that hold a table.
const OLD_ENDINGS: [&str; 4] = ["doc", "xls", "ppt", "pps"];
const NOT_OFFICE: &str = "The file is not a document of Word, Excel or PowerPoint.";
const CUT_OFF: &str = "The document is damaged or an incomplete download.";
const PROTECTED: &str =
    "The document is protected by a password: open it in its program and save it without one.";
const WEB_PAGE: &str = "The file is a web page under the name of an Office document: open its \
                        address in a browser and download the document again.";
const OLDER: &str = "The document was saved by a version of Office from before 97: open it in its \
                     program and save it as .docx, .xlsx or .pptx.";
const RICH_TEXT: &str = "The document is in the RTF format: open it in Word and save it as .docx.";
const WEB_ARCHIVE: &str = "The document is a web archive: open it in Word and save it as .docx.";
const OFFICE_2003: &str = "The document is in the XML format of Office 2003: open it in its program \
                           and save it as .docx or .xlsx.";

pub fn file_looks_like_office(path: &str) -> bool {
    let has_an_old_name = has_ending(path, &OLD_ENDINGS);
    has_ending(path, &ENDINGS)
        || match first_bytes(path) {
            Some(OLD_CONTAINER) => true,
            Some([b'P', b'K', 3, 4, ..]) => {
                has_an_old_name || !has_ending(path, &["epub"]) && holds_office(path)
            }
            _ => has_an_old_name && !file_looks_like_html(path),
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

fn reason_to_refuse(path: &str) -> Result<&'static str, Error> {
    const LONGEST_HEAD: u64 = 4096;
    if file_looks_like_html(path) {
        return Ok(WEB_PAGE);
    }
    let mut head = Vec::new();
    let file = File::open(path)?;
    file.take(LONGEST_HEAD).read_to_end(&mut head)?;
    Ok(match head.as_slice() {
        [b'{', b'\\', b'r', b't', b'f', ..] => RICH_TEXT,
        [0x9B | 0xDB, 0xA5, ..] | [9, 0 | 2 | 4, 4 | 6, 0, ..] => OLDER,
        head if head.iter().all(|&byte| byte == 0) => CUT_OFF,
        head => {
            let head = decode_markup(head).to_ascii_lowercase();
            let names = |name: &str| head.contains(name);
            if names("mime-version:") {
                WEB_ARCHIVE
            } else if names("<?mso-application") || names("schemas-microsoft-com:office:") {
                OFFICE_2003
            } else {
                NOT_OFFICE
            }
        }
    })
}

fn holds_office(path: &str) -> bool {
    Package::open(path).is_ok_and(|mut package| package.main_part().is_some())
}

type ReadPackage = fn(&mut Package, &str, &Tree, &mut Assets) -> MarkupDocument;

fn read_old(path: &str, assets: &mut Assets, export_images: bool) -> Result<MarkupDocument, Error> {
    const BESIDE_POWERPOINT_95: &str = "PP97_DUALSTORAGE";
    let bytes = std::fs::read(path)?;
    let container = Container::open(&bytes).ok_or(CUT_OFF)?;
    let container = container.rooted_in(BESIDE_POWERPOINT_95);
    if container.holds("EncryptedPackage") {
        return Err(PROTECTED.into());
    }
    let book = container.stream(&["Workbook"]);
    if let Some(book) = book.or_else(|| container.stream(&["Book"])) {
        return excel::read_records(&book, assets);
    }
    if container.holds("PP40") {
        return Err(OLDER.into());
    }
    let slides = container.stream(&["PowerPoint Document"]);
    let ((parts, main), read): (_, ReadPackage) = if let Some(slides) = slides {
        let parts = powerpoint::unpacked(&container, &slides, export_images)?;
        (parts, powerpoint::read)
    } else {
        let letters = container.stream(&["WordDocument"]).ok_or(NOT_OFFICE)?;
        let parts = word::unpacked(&container, &letters, export_images)?;
        (parts, word::read)
    };
    let mut package = Package::made(parts);
    let tree = package.tree(main)?;
    Ok(read(&mut package, main, &tree, assets))
}

pub(crate) fn extract_office(
    input_path: &str,
    output_md: &str,
    export_images: bool,
) -> Result<MarkupDocument, Error> {
    let mut assets = Assets::new(output_md, export_images, false);
    match first_bytes(input_path) {
        Some(OLD_CONTAINER) => {
            let document = read_old(input_path, &mut assets, export_images)?;
            assets.finish()?;
            return Ok(document);
        }
        Some([b'P', b'K', ..]) => {}
        _ => return Err(reason_to_refuse(input_path)?.into()),
    }
    let mut package = Package::open(input_path)?;
    let main = package.main_part().ok_or(NOT_OFFICE)?;
    if main.ends_with(".bin") {
        return Err(
            "This is a binary workbook (.xlsb): open it in Excel and save it as .xlsx.".into(),
        );
    }
    let tree = package.tree(&main)?;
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
    use super::compound::tests::container;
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
    fn a_protected_or_cut_off_file_says_what_to_do() {
        let error = |bytes: &[u8]| {
            let file = OnDisk::new("plan", bytes);
            assert!(file_looks_like_office(&file.path()));
            let document = extract_office(&file.path(), "out.md", false);
            document.err().unwrap().to_string()
        };
        let protected = container(&[("EncryptedPackage", &[7; 5000])]);
        assert!(error(&protected).contains("password"));
        assert_eq!(error(&protected[..700]), CUT_OFF);
        assert_eq!(error(&container(&[("Other", b"words")])), NOT_OFFICE);
    }

    #[test]
    fn a_file_that_only_has_an_old_name_says_what_it_is() {
        let said = |name: &str, bytes: &[u8]| {
            let file = OnDisk::new(name, bytes);
            assert!(file_looks_like_office(&file.path()), "{name}");
            let document = extract_office(&file.path(), "out.md", false);
            document.err().unwrap().to_string()
        };
        let workbook = b"<?xml version='1.0'?>
            <Workbook xmlns='urn:schemas-microsoft-com:office:spreadsheet'/>";
        let archive = b"MIME-Version: 1.0\r\nContent-Type: multipart/related";
        assert_eq!(said("a.doc", b"{\\rtf1\\ansi words}"), RICH_TEXT);
        assert_eq!(said("b.xls", workbook), OFFICE_2003);
        assert_eq!(said("c.doc", archive), WEB_ARCHIVE);
        assert_eq!(said("d.xls", &[9, 4, 6, 0, 0, 0, 16, 0]), OLDER);
        assert_eq!(said("e.doc", &[0xDB, 0xA5, 45, 0, 0, 0, 0, 0]), OLDER);
        assert_eq!(said("f.ppt", &container(&[("PP40", b"slides")])), OLDER);
        assert_eq!(said("g.xls", b"name;price\npaper;3\n"), NOT_OFFICE);
        assert_eq!(said("h.doc", &[0; 600]), CUT_OFF);
        assert_eq!(said("i.doc", b""), CUT_OFF);
        let page = OnDisk::new("j.xls", b"\n<table><tr><td>Paper</td></tr></table>");
        assert!(!file_looks_like_office(&page.path()));
        assert!(file_looks_like_html(&page.path()));
    }

    #[test]
    fn a_broken_file_gives_an_error() {
        let file = OnDisk::new("cut.docx", b"PK\x03\x04 cut here");
        assert!(extract_office(&file.path(), "out.md", false).is_err());
        let empty = OnDisk::new("empty.docx", &package(&[("word/document.xml", "")]));
        assert!(extract_office(&empty.path(), "out.md", false).is_err());
        let page = OnDisk::new("plan.docx", b"\n<!DOCTYPE html>\n<html lang='pt-br'>");
        let error = extract_office(&page.path(), "out.md", false).err().unwrap();
        assert!(error.to_string().contains("web page"), "{error}");
    }
}
