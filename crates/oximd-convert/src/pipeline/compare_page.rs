use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::codecs::jpeg::JpegEncoder;
use oximd_core::{
    AuditSeverity, CodeFences, ConvertRequest, DocumentAudit, Error, FenceLine, LeftOutReason,
    marked_page,
};
use oximd_document::PageImages;

use crate::extraction::ocr::on_threads;

const TEMPLATE: &str = include_str!("compare_page.html");
const PAGES_SHOWN: usize = 40;
const MOST_DOUBTFUL_PAGES: usize = 100;
const PICTURE_DPI: f32 = 110.0;
const PICTURE_QUALITY: u8 = 75;

pub(super) fn html(
    request: &ConvertRequest,
    text_by_page: &str,
    audit: &DocumentAudit,
) -> Result<String, Error> {
    let images = PageImages::open(
        &request.input_pdf,
        request.pdf_password.as_deref(),
        PICTURE_DPI,
    )?;
    let name = Path::new(&request.input_pdf)
        .file_stem()
        .unwrap_or_default();
    let name = escaped(&name.to_string_lossy());
    let texts = texts_of_pages(text_by_page);
    let doubtful = &audit.pages_requiring_attention;
    let pages = pages_shown(doubtful, images.page_count());
    let sheets = on_threads(&pages, |&page| {
        let picture = images.image(page - 1).ok().and_then(|image| {
            let mut bytes = Vec::new();
            let mut encoder = JpegEncoder::new_with_quality(&mut bytes, PICTURE_QUALITY);
            encoder.encode_image(&image.pixels).ok()?;
            Some(STANDARD.encode(bytes))
        });
        sheet(&name, page, picture.as_deref(), &texts, audit)
    });
    let count = match doubtful.len() {
        0 => "no doubtful page".to_owned(),
        1 => "1 doubtful page".to_owned(),
        many => format!("{many} doubtful pages"),
    };
    Ok(TEMPLATE
        .replace("{{name}}", &name)
        .replace("{{count}}", &count)
        .replace("{{sheets}}", &sheets.join("\n")))
}

fn pages_shown(doubtful: &[usize], count: usize) -> Vec<usize> {
    let known = doubtful.iter().copied().filter(|page| *page <= count);
    let mut pages: Vec<usize> = known.take(MOST_DOUBTFUL_PAGES).collect();
    let others: Vec<usize> = (1..=count)
        .filter(|page| !doubtful.contains(page))
        .collect();
    let room = PAGES_SHOWN.saturating_sub(pages.len()).min(others.len());
    pages.extend((0..room).map(|at| others[at * others.len() / room]));
    pages
}

fn texts_of_pages(text_by_page: &str) -> BTreeMap<usize, String> {
    let mut fences = CodeFences::default();
    let mut texts = BTreeMap::from([(1, String::new())]);
    let mut page = 1;
    for line in text_by_page.lines() {
        if let Some(next) = marked_page(line) {
            page = next;
            continue;
        }
        let text = texts.entry(page).or_default();
        text.push_str(&colored(line, fences.classify(line)));
        text.push('\n');
    }
    texts
}

fn colored(line: &str, kind: FenceLine) -> String {
    let text = escaped(line);
    let class = match kind {
        FenceLine::Code => "code",
        FenceLine::Opening | FenceLine::Closing => "fence",
        FenceLine::Text if line.starts_with('#') => "title",
        FenceLine::Text if line.starts_with('|') => "table",
        FenceLine::Text => return text,
    };
    format!("<span class=\"{class}\">{text}</span>")
}

fn sheet(
    name: &str,
    page: usize,
    picture: Option<&str>,
    texts: &BTreeMap<usize, String>,
    audit: &DocumentAudit,
) -> String {
    let doubts = doubts_about(page, audit);
    let picture = picture.map_or_else(
        || "This page cannot be drawn.".to_owned(),
        |bytes| format!("<img src=\"data:image/jpeg;base64,{bytes}\" alt=\"Page {page}\">"),
    );
    let text = texts
        .range(..=page)
        .next_back()
        .map_or("", |(_, text)| text);
    let left_out = left_out_of(page, audit);
    format!(
        "<section data-page=\"{page}\" hidden>{doubts}<div>\
         <figure><figcaption>{name}, page {page}</figcaption><div>{picture}</div></figure>\
         <figure><figcaption>{name}.md</figcaption><pre>{text}{left_out}</pre></figure>\
         </div></section>"
    )
}

fn doubts_about(page: usize, audit: &DocumentAudit) -> String {
    let warnings = audit
        .pages
        .iter()
        .filter(|known| known.page == page)
        .flat_map(|known| &known.warnings)
        .filter(|warning| warning.severity != AuditSeverity::Info);
    let doubts: Vec<String> = warnings.map(|warning| escaped(&warning.message)).collect();
    if doubts.is_empty() {
        return String::new();
    }
    format!("<p>{}</p>", doubts.join(" "))
}

fn left_out_of(page: usize, audit: &DocumentAudit) -> String {
    let lines = audit.text_coverage.iter().flat_map(|text| &text.left_out);
    lines
        .filter(|line| line.page == page)
        .map(|line| {
            let reason = match line.reason {
                LeftOutReason::PageNumber | LeftOutReason::NumberedEdge => "page number",
                LeftOutReason::RepeatedLine | LeftOutReason::RunningTitle => "running title",
                LeftOutReason::Margin => "margin",
                LeftOutReason::DetachedScript => "loose sign",
                LeftOutReason::Hidden => "hidden from the reader",
            };
            let text = escaped(&line.text);
            format!("\n<span class=\"out\">left out, {reason}: {text}</span>")
        })
        .collect()
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_doubtful_pages_come_first_and_others_fill_the_room() {
        assert_eq!(pages_shown(&[3], 4), [3, 1, 2, 4]);
        assert!(pages_shown(&[], 0).is_empty());
        let few = pages_shown(&[700, 9], 802);
        assert_eq!(few[..3], [700, 9, 1]);
        assert_eq!(few.len(), PAGES_SHOWN);
        assert!(few[2..].is_sorted() && few.last() > Some(&700));
        let many: Vec<usize> = (1..=300).collect();
        assert_eq!(pages_shown(&many, 300).len(), MOST_DOUBTFUL_PAGES);
    }

    #[test]
    fn a_listing_keeps_its_color_over_the_page_and_no_line_becomes_html() {
        let marked = "# A & B\n\n```\nif a < b {\n<!-- page 2 -->\n}\n```\n\n| a |";
        let texts = texts_of_pages(marked);
        assert_eq!(
            texts[&1],
            "<span class=\"title\"># A &amp; B</span>\n\n\
             <span class=\"fence\">```</span>\n<span class=\"code\">if a &lt; b {</span>\n"
        );
        assert_eq!(
            texts[&2],
            "<span class=\"code\">}</span>\n<span class=\"fence\">```</span>\n\n\
             <span class=\"table\">| a |</span>\n"
        );
    }
}
