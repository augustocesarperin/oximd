use std::process::Command;
use std::time::Duration;

use oximd_core::{Error, run_bounded};
use oximd_ocr::{LineBox, ReadLine, ReadWord};

use super::OcrBackendStatus;
use super::read_page::{BASELINE_SHARE, BOX_HEIGHT_EM};

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

const TESSERACT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

const TESSERACT_MIN_CONFIDENCE: f64 = 30.0;

const CAPITAL_HEIGHT_EM: f32 = 0.72;

struct TsvWord<'t> {
    text: &'t str,
    confidence: f64,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    line: (u32, u32, u32),
}

fn tsv_words(tsv: &str) -> impl Iterator<Item = TsvWord<'_>> {
    tsv.lines().skip(1).filter_map(|row| {
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 || cols[0] != "5" || cols[11].trim().is_empty() {
            return None;
        }
        let number = |index: usize| cols[index].trim().parse::<f64>().ok();
        let place = |index: usize| cols[index].trim().parse::<u32>().ok();
        Some(TsvWord {
            text: cols[11].trim(),
            confidence: number(10)?,
            left: number(6)?,
            top: number(7)?,
            width: number(8)?,
            height: number(9)?,
            line: (place(2)?, place(3)?, place(4)?),
        })
    })
}

pub(super) fn lines_from_tsv(tsv: &str) -> Vec<ReadLine> {
    let words: Vec<TsvWord> = tsv_words(tsv)
        .filter(|word| word.confidence >= TESSERACT_MIN_CONFIDENCE)
        .collect();
    words
        .chunk_by(|a, b| a.line == b.line)
        .map(|words| {
            let edge = |value: fn(&TsvWord) -> f64| words.iter().map(value);
            let left = edge(|word| word.left).fold(f64::MAX, f64::min) as f32;
            let right = edge(|word| word.left + word.width).fold(0.0, f64::max) as f32;
            let top = edge(|word| word.top).fold(f64::MAX, f64::min) as f32;
            let mut bottoms: Vec<f64> = edge(|word| word.top + word.height).collect();
            bottoms.sort_by(f64::total_cmp);
            let baseline = bottoms[bottoms.len() / 4] as f32;
            let height = (baseline - top).max(1.0) / CAPITAL_HEIGHT_EM * BOX_HEIGHT_EM as f32;
            ReadLine {
                place: LineBox {
                    center: (
                        (left + right) / 2.0,
                        baseline + height * (0.5 - BASELINE_SHARE as f32),
                    ),
                    along: (1.0, 0.0),
                    length: right - left,
                    height,
                },
                words: words
                    .iter()
                    .map(|word| ReadWord {
                        text: word.text.to_string(),
                        start: word.left as f32 - left,
                        end: (word.left + word.width) as f32 - left,
                    })
                    .collect(),
                confidence: 1.0,
                code: false,
            }
        })
        .collect()
}

fn build_tesseract_tsv_args(image_path: &str, language: Option<&str>) -> Vec<String> {
    let mut args = vec![image_path.to_string(), "stdout".to_string()];
    if let Some(language) = language.map(str::trim).filter(|value| !value.is_empty()) {
        args.push("-l".to_string());
        args.push(language.to_string());
    }
    args.push("tsv".to_string());
    args
}

pub(super) fn run_tesseract_tsv_cli(
    image_path: &str,
    language: Option<&str>,
) -> Result<String, Error> {
    let args = build_tesseract_tsv_args(image_path, language);
    let output = run_bounded(
        Command::new("tesseract")
            .args(args)
            .env("OMP_THREAD_LIMIT", "1"),
        TESSERACT_TIMEOUT,
    )
    .map_err(|err| Error::launching("tesseract", err))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = stderr
        .lines()
        .next()
        .filter(|line| !line.trim().is_empty())
        .or_else(|| stdout.lines().next().filter(|line| !line.trim().is_empty()))
        .unwrap_or("tesseract failed");
    Err(Error::Ocr(format!(
        "tesseract exited with status {:?}: {detail}",
        output.status.code()
    )))
}

pub(super) fn tesseract_status() -> OcrBackendStatus {
    let first_line = |text: &[u8]| {
        let text = String::from_utf8_lossy(text);
        text.lines().next().unwrap_or_default().trim().to_string()
    };
    let version = run_bounded(Command::new("tesseract").arg("--version"), PROBE_TIMEOUT);
    let (available, detail) = match version {
        Ok(output) if output.status.success() => (true, first_line(&output.stdout)),
        Ok(output) => {
            let reason = first_line(&output.stderr);
            (false, format!("tesseract --version failed: {reason}"))
        }
        Err(err) => (false, format!("not found on PATH: {err}")),
    };
    OcrBackendStatus {
        name: "tesseract",
        available,
        detail,
        languages: if available {
            inspect_tesseract_languages()
        } else {
            Vec::new()
        },
    }
}

fn inspect_tesseract_languages() -> Vec<String> {
    let Ok(output) = run_bounded(Command::new("tesseract").arg("--list-langs"), PROBE_TIMEOUT)
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    parse_tesseract_language_list(combined.as_str())
}

fn parse_tesseract_language_list(output: &str) -> Vec<String> {
    let mut languages = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| {
            !line
                .to_ascii_lowercase()
                .starts_with("list of available languages")
        })
        .filter(|line| {
            line.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        })
        .map(str::to_string)
        .collect::<Vec<_>>();
    languages.sort();
    languages.dedup();
    languages
}

#[cfg(test)]
mod tests {
    use super::*;

    const TSV_HEADER: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

    #[test]
    fn tesseract_words_become_lines_with_the_place_of_every_word() {
        let tsv = format!(
            "{TSV_HEADER}\n2\t1\t1\t0\t0\t0\t0\t0\t600\t800\t-1\t\n\
             5\t1\t1\t1\t1\t1\t60\t50\t50\t18\t96\tHello\n\
             5\t1\t1\t1\t1\t2\t120\t50\t60\t18\t96\tworld\n\
             5\t1\t1\t1\t1\t3\t190\t50\t9\t18\t12\t~\n\
             5\t1\t1\t1\t2\t1\t60\t80\t50\t18\t96\tagain"
        );

        let lines = lines_from_tsv(&tsv);

        let texts: Vec<String> = lines.iter().map(ReadLine::text).collect();
        assert_eq!(texts, ["Hello world", "again"]);
        assert_eq!(
            (lines[0].words[1].start, lines[0].words[1].end),
            (60.0, 120.0)
        );
        let baseline = lines[0]
            .place
            .at(0.0, lines[0].place.height * BASELINE_SHARE as f32);
        assert!((baseline.0 - 60.0).abs() < 0.01 && (baseline.1 - 68.0).abs() < 0.01);
    }

    #[test]
    fn rows_that_are_no_words_give_no_lines() {
        assert!(lines_from_tsv("").is_empty());
        assert!(lines_from_tsv(&format!("{TSV_HEADER}\n5\t1\t1\t1\t1")).is_empty());
        let blank = format!("{TSV_HEADER}\n5\t1\t1\t1\t1\t1\t60\t50\t40\t12\t96\t ");
        assert!(lines_from_tsv(&blank).is_empty());
    }

    #[test]
    fn tesseract_is_told_the_language_that_was_asked_for() {
        assert_eq!(
            build_tesseract_tsv_args("page.png", Some(" eng+por ")),
            ["page.png", "stdout", "-l", "eng+por", "tsv"]
        );
        assert_eq!(
            build_tesseract_tsv_args("page.png", Some(" ")),
            ["page.png", "stdout", "tsv"]
        );
    }

    #[test]
    fn parse_tesseract_language_list_ignores_header_and_sorts_codes() {
        let languages = parse_tesseract_language_list(
            "List of available languages in \"C:\\Program Files\\Tesseract-OCR/tessdata/\" (3):\r\npor\r\neng\r\nosd\r\n",
        );

        assert_eq!(languages, vec!["eng", "osd", "por"]);
    }
}
