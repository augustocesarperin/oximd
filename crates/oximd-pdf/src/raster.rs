use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use oximd_core::{Error, path_operand, run_bounded};

const PAGE_RASTER_TIMEOUT: Duration = Duration::from_secs(120);
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

pub fn render_pages_png(
    input_pdf: &str,
    pdf_password: Option<&str>,
    page_indexes: &[usize],
    dpi: i32,
    tmpdir: &Path,
) -> Result<Vec<(usize, String)>, Error> {
    let pdftoppm = find_pdftoppm().ok_or(Error::MissingTool("pdftoppm"))?;
    let password = pdf_password.filter(|password| !password.is_empty());
    let dpi = dpi.max(36);
    let mut out = Vec::new();
    let pages: Vec<usize> = if page_indexes.is_empty() {
        let count = pdf_page_count(input_pdf, password)?;
        (0..count).collect()
    } else {
        let mut pages = page_indexes.to_vec();
        pages.sort_unstable();
        pages.dedup();
        pages
    };
    for page_index in pages {
        let prefix = tmpdir.join(format!("native_ocr_{page_index}"));
        let mut command = Command::new(&pdftoppm);
        if let Some(password) = password {
            command.args(["-upw", password]);
        }
        command
            .args([
                "-png",
                "-r",
                &dpi.to_string(),
                "-f",
                &(page_index + 1).to_string(),
                "-l",
                &(page_index + 1).to_string(),
                "-singlefile",
            ])
            .arg(path_operand(input_pdf))
            .arg(prefix.as_os_str());
        let output = run_bounded(&mut command, PAGE_RASTER_TIMEOUT)
            .map_err(|err| Error::Ocr(format!("pdftoppm on page {}: {err}", page_index + 1)))?;
        if !output.status.success() {
            return Err(Error::Ocr(format!(
                "pdftoppm failed on page {}",
                page_index + 1
            )));
        }
        let image_path = PathBuf::from(format!("{}.png", prefix.to_string_lossy()));
        if !image_path.is_file() {
            return Err(Error::Ocr(format!(
                "pdftoppm wrote no image for page {}",
                page_index + 1
            )));
        }
        out.push((page_index, image_path.to_string_lossy().to_string()));
    }
    Ok(out)
}

fn pdf_page_count(input_pdf: &str, password: Option<&str>) -> Result<usize, Error> {
    let doc = crate::open_document(input_pdf, password)?;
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
    run_bounded(Command::new(cmd).arg("-v"), PROBE_TIMEOUT)
        .map(|o| o.status.success() || !o.stderr.is_empty() || !o.stdout.is_empty())
        .unwrap_or(false)
}
