use oximd_core::StructuredBlockRecord;
use rustc_hash::FxHashMap;

use super::*;

const MIN_MONOSPACE_CHARS: usize = 200;
const MIN_CODE_LINES: usize = 100;
const MAX_LINES_PER_CODE_LINE: usize = 3;
const CODE_MARKS: [&str; 11] = [
    "()", "==", "->", "=>", ":=", "!=", "&&", "||", "+=", "//", "</",
];

#[derive(Clone, Copy, Default)]
pub(super) struct FamilyUse {
    chars: usize,
    lines: usize,
    code_lines: usize,
}

pub(super) type FontUse = FxHashMap<u64, FamilyUse>;

pub(super) fn shows_code_in_no_code_font(pages: &[ExtractedPage]) -> bool {
    let lines = || {
        pages
            .iter()
            .flat_map(|page| &page.blocks)
            .flat_map(|block| &block.lines)
    };
    let monospace: usize = lines()
        .flat_map(|line| &line.spans)
        .filter(|span| span.is_monospace)
        .map(|span| span.text.chars().count())
        .sum();
    monospace < MIN_MONOSPACE_CHARS
        && lines()
            .filter(|line| reads_as_code(&line.text))
            .nth(MIN_CODE_LINES - 1)
            .is_some()
}

/// The family a document writes its code in may set its titles too, so there the font alone is no
/// proof of code.
pub(super) fn set_titles_apart(pages: &mut [ExtractedPage]) {
    let blocks = pages.iter_mut().flat_map(|page| &mut page.blocks);
    for title in blocks.filter(|block| is_title(block)) {
        for span in title.lines.iter_mut().flat_map(|line| &mut line.spans) {
            span.is_monospace = false;
        }
    }
}

fn is_title(block: &StructuredBlockRecord) -> bool {
    let mut spans = block.lines.iter().flat_map(|line| &line.spans);
    spans.all(|span| span.text.trim().is_empty() || span.is_monospace && span.bold)
        && block.lines.iter().all(|line| {
            line.text.trim_start().starts_with(char::is_alphanumeric) && !reads_as_code(&line.text)
        })
}

pub(super) fn font_use(spans: &[TextSpanOut]) -> FontUse {
    let mut families = FontUse::default();
    let on_one_line = |a: &TextSpanOut, b: &TextSpanOut| {
        a.family == b.family && (a.y - b.y).abs() <= a.size * SAME_BASELINE_EM
    };
    for line in spans.chunk_by(on_one_line) {
        if line[0].math || line[0].invisible {
            continue;
        }
        let text: String = line.iter().map(|span| span.text.as_str()).collect();
        if text.trim().is_empty() {
            continue;
        }
        let family = families.entry(line[0].family).or_default();
        family.chars += text.trim().chars().count();
        family.lines += 1;
        family.code_lines += usize::from(reads_as_code(&text));
    }
    families
}

pub(super) fn add_font_use(mut sum: FontUse, page: FontUse) -> FontUse {
    for (family, on_page) in page {
        let total = sum.entry(family).or_default();
        total.chars += on_page.chars;
        total.lines += on_page.lines;
        total.code_lines += on_page.code_lines;
    }
    sum
}

pub(super) fn code_family(families: &FontUse) -> Option<u64> {
    let (body, _) = families.iter().max_by_key(|(_, used)| used.chars)?;
    families
        .iter()
        .filter(|(family, used)| {
            *family != body
                && used.code_lines >= MIN_CODE_LINES
                && used.code_lines * MAX_LINES_PER_CODE_LINE >= used.lines
        })
        .max_by_key(|(_, used)| used.code_lines)
        .map(|(family, _)| *family)
}

fn reads_as_code(line: &str) -> bool {
    let line = line.trim();
    line.ends_with([';', '{', '}'])
        || CODE_MARKS.iter().any(|mark| line.contains(mark))
        || line.as_bytes().windows(3).any(|three| {
            three[1] == b'_' && three[0].is_ascii_alphabetic() && three[2].is_ascii_alphabetic()
        })
}
