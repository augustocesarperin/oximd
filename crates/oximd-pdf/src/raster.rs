use std::path::{Path, PathBuf};
use std::process::Command;

pub fn render_pages_png(
    input_pdf: &str,
    pdf_password: Option<&str>,
    page_indexes: &[usize],
    dpi: i32,
    tmpdir: &Path,
) -> Result<Vec<(usize, String)>, String> {
    let pdftoppm = find_pdftoppm().ok_or_else(|| {
        "pdftoppm not found (install Poppler/MiKTeX) for native OCR raster".to_string()
    })?;
    let _ = pdf_password;
    let dpi = dpi.max(36);
    let mut out = Vec::new();
    let pages: Vec<usize> = if page_indexes.is_empty() {
        let count = pdf_page_count(input_pdf)?;
        (0..count).collect()
    } else {
        let mut pages = page_indexes.to_vec();
        pages.sort_unstable();
        pages.dedup();
        pages
    };
    for page_index in pages {
        let prefix = tmpdir.join(format!("native_ocr_{page_index}"));
        let status = Command::new(&pdftoppm)
            .args([
                "-png",
                "-r",
                &dpi.to_string(),
                "-f",
                &(page_index + 1).to_string(),
                "-l",
                &(page_index + 1).to_string(),
                "-singlefile",
                input_pdf,
                prefix.to_string_lossy().as_ref(),
            ])
            .status()
            .map_err(|err| err.to_string())?;
        if !status.success() {
            return Err(format!("pdftoppm failed for page {}", page_index + 1));
        }
        let image_path = PathBuf::from(format!("{}.png", prefix.to_string_lossy()));
        if !image_path.is_file() {
            return Err(format!("missing raster {}", image_path.display()));
        }
        out.push((page_index, image_path.to_string_lossy().to_string()));
    }
    Ok(out)
}

pub fn prepare_ocr_input_copy(input_pdf: &str, tmpdir: &Path) -> Result<String, String> {
    let dest = tmpdir.join("ocr_input.pdf");
    std::fs::copy(input_pdf, &dest).map_err(|err| err.to_string())?;
    Ok(dest.to_string_lossy().to_string())
}

fn pdf_page_count(input_pdf: &str) -> Result<usize, String> {
    let doc = lopdf::Document::load(input_pdf).map_err(|err| err.to_string())?;
    Ok(doc.get_pages().len().max(1))
}

fn find_pdftoppm() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("OXIMD_PDFTOPPM") {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    let candidates = [
        r"C:\Program Files\poppler\Library\bin\pdftoppm.exe",
        "pdftoppm",
        "pdftoppm.exe",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.is_file() {
            return Some(p);
        }
        if which_exists(c) {
            return Some(PathBuf::from(c));
        }
    }
    None
}

fn which_exists(cmd: &str) -> bool {
    Command::new(cmd)
        .arg("-v")
        .output()
        .map(|o| o.status.success() || !o.stderr.is_empty() || !o.stdout.is_empty())
        .unwrap_or(false)
}
