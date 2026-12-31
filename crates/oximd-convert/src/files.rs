use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use oximd_core::Error;

use crate::formats;

const MAX_FILES_LOOKED_AT: usize = 200_000;

const DOCUMENT_EXTENSIONS: [&str; 23] = [
    "pdf", "epub", "html", "htm", "xhtml", "docx", "docm", "dotx", "dotm", "doc", "xlsx", "xlsm",
    "xltx", "xltm", "xls", "pptx", "pptm", "ppsx", "ppsm", "potx", "potm", "ppt", "pps",
];

/// Whether a file of a folder is a document. Office lays a "~$Report.docx" beside an open one.
pub fn is_document(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default();
    let ending = path.extension().unwrap_or_default();
    !name.as_encoded_bytes().starts_with(b"~$")
        && DOCUMENT_EXTENSIONS
            .iter()
            .any(|known| ending.eq_ignore_ascii_case(known))
}

pub fn files_below(folder: &Path) -> Result<Vec<fs::DirEntry>, Error> {
    let mut folders = vec![folder.to_path_buf()];
    let mut files = Vec::new();
    let mut looked_at = 0;
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            looked_at += 1;
            if looked_at > MAX_FILES_LOOKED_AT {
                return Err(Error::Conversion(format!(
                    "the folder holds more than {MAX_FILES_LOOKED_AT} files; name a smaller one"
                )));
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            match entry.file_type() {
                _ if name.starts_with('.') => {}
                Ok(kind) if kind.is_dir() && name.ends_with("_assets") => {}
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(_) => files.push(entry),
                Err(_) => {}
            }
        }
    }
    Ok(files)
}

pub fn has_pages(input: &Path) -> bool {
    let input = input.to_string_lossy();
    !formats::office::file_looks_like_office(&input)
        && !formats::epub::file_looks_like_epub(&input)
        && !formats::html::file_looks_like_html(&input)
}

/// A destination may be an alias of the input, including a hard link.
pub fn check_output_path(input: &Path, output: &Path) -> Result<(), Error> {
    if input == output || (output.try_exists()? && same_file::is_same_file(input, output)?) {
        return Err(Error::Conversion(format!(
            "refusing to overwrite the input file: {}",
            input.display()
        )));
    }
    Ok(())
}

pub fn markdown_output_paths(inputs: &[PathBuf], output_dir: Option<&Path>) -> Vec<PathBuf> {
    let folder = |input: &PathBuf| match output_dir {
        Some(dir) => dir.to_path_buf(),
        None => input.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    let lowercase =
        |name: Option<&std::ffi::OsStr>| name.unwrap_or_default().to_string_lossy().to_lowercase();
    let mut stems: HashMap<(PathBuf, String), usize> = HashMap::new();
    for input in inputs {
        *stems
            .entry((folder(input), lowercase(input.file_stem())))
            .or_default() += 1;
    }
    let mut reserved = HashMap::with_capacity(inputs.len());
    let mut names = Vec::with_capacity(inputs.len());
    for input in inputs {
        let dir = folder(input);
        let name = if stems[&(dir.clone(), lowercase(input.file_stem()))] > 1 {
            input.file_name()
        } else {
            input.file_stem()
        }
        .unwrap_or_default()
        .to_string_lossy();
        let key = (dir, name.to_lowercase());
        reserved.insert(key.clone(), 0usize);
        names.push((key, name));
    }
    names
        .into_iter()
        .map(|(key, name)| {
            let (dir, lower) = &key;
            let mut n = reserved[&key] + 1;
            if n > 1 {
                while reserved.contains_key(&(dir.clone(), format!("{lower}-{n}"))) {
                    n += 1;
                }
            }
            let output = if n == 1 {
                dir.join(format!("{name}.md"))
            } else {
                dir.join(format!("{name}-{n}.md"))
            };
            reserved.insert(key, n);
            output
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_are_known_by_their_ending_and_lock_files_are_none() {
        for name in [
            "Book.PDF",
            "a.b/novel.epub",
            "page.html",
            "Report.docx",
            "Sales.XLSX",
            "Old report.doc",
        ] {
            assert!(is_document(Path::new(name)), "{name}");
        }
        for name in ["photo.png", "folder", "~$Report.docx", "text.md", ".pdf"] {
            assert!(!is_document(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn batch_names_never_reuse_a_numbered_destination() {
        let inputs = ["a.pdf", "a.html", "a.pdf.epub", "A.PDF-2.html", "b.pdf"].map(PathBuf::from);
        let outputs = markdown_output_paths(&inputs, Some(Path::new("out")));
        assert_eq!(
            outputs,
            [
                "out/a.pdf.md",
                "out/a.html.md",
                "out/a.pdf-3.md",
                "out/A.PDF-2.md",
                "out/b.md"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn documents_sharing_a_name_get_markdown_files_that_do_not_collide() {
        let inputs: Vec<PathBuf> = ["books/a.pdf", "books/a.epub", "books/b.pdf", "notes/b.pdf"]
            .into_iter()
            .map(PathBuf::from)
            .collect();

        assert_eq!(
            markdown_output_paths(&inputs, Some(Path::new("out"))),
            [
                "out/a.pdf.md",
                "out/a.epub.md",
                "out/b.pdf.md",
                "out/b.pdf-2.md"
            ]
            .map(PathBuf::from)
        );
        assert_eq!(
            markdown_output_paths(&inputs, None),
            [
                "books/a.pdf.md",
                "books/a.epub.md",
                "books/b.md",
                "notes/b.md"
            ]
            .map(PathBuf::from)
        );
    }
}
