use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use epub::doc::EpubDoc;
use oximd_core::Error;
use regex::Regex;

static HTML_NOISE_BLOCK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<style\b[^>]*>.*?</style>|<script\b[^>]*>.*?</script>")
        .expect("valid html noise regex")
});

static HTML_TABLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<table\b[^>]*>.*?</table>").expect("valid table regex"));

static HTML_TABLE_STRUCTURE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)</?(?:table|thead|tbody|tfoot|tr|td|th|colgroup|col|caption)\b[^>]*>")
        .expect("valid table structure regex")
});

static HTML_ANCHOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<a\b([^>]*)>((?:[^<]|<[^a/]|</[^a])*?)</a>").expect("valid anchor regex")
});

static HTML_PRE_BLOCK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<pre\b[^>]*>(.*?)</pre>").expect("valid pre regex"));

static HTML_INNER_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<[^>]+>").expect("valid tag regex"));

static HTML_BR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<br\b[^>]*>").expect("valid br regex"));

static EMPTY_DOUBLE_ANCHOR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[([^\[\]]*)\]\]\(\s*\)").expect("valid double anchor regex"));

static EMPTY_TARGET_REF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!?\[([^\[\]]*)\]\(\s*\)").expect("valid empty ref regex"));

static ORPHAN_EMPTY_REF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r" ?\]\(\s*\)").expect("valid orphan ref regex"));

static BARE_EMPTY_REF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r" ?\[\]([^A-Za-z0-9_]|$)").expect("valid bare empty ref regex"));

static GLUED_EMPHASIS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"([A-Za-z,;:)])\*([A-Za-z][^*
]{1,80}?)\*",
    )
    .expect("valid glued emphasis regex")
});

static ORPHAN_INTERNAL_TAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[\s\(\{\[])\]\((?:[A-Za-z0-9_./\\-]*\.x?html?)?#[^)\s]*\)")
        .expect("valid orphan tail regex")
});

static ESCAPED_HEAD_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"\\<(?:link\b[^\n<>{}]*?rel="stylesheet"[^\n<>{}]*?\.css"[^\n<>{}]*?|meta\b[^\n<>{}]*?(?:charset=|name="(?:generator|viewport)")[^\n<>{}]*?)/?\\>"#,
    )
    .expect("valid escaped head tag regex")
});

static HTML_FOOTNOTE_REF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)<a\b([^>]*data-type=["']noteref["'][^>]*)>(.*?)</a>|<sup\b[^>]*>(.*?)</sup>"#,
    )
    .expect("valid footnote regex")
});

static HTML_FOOTNOTE_DEF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)<(?:aside|div|section)\b[^>]*(?:data-type=["']footnote["']|epub:type=["']footnote["']|class=["'][^"']*footnote[^"']*["'])[^>]*>(.*?)</(?:aside|div|section)>"#,
    )
    .expect("valid footnote def regex")
});

static HTML_TAG_STRIP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<[^>]+>").expect("valid html tag strip regex"));

static HTML_CODELINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)<p\b[^>]*class="[^"]*codelink[^"]*"[^>]*>.*?</p>|<a\b[^>]*>\s*Click here to view code image\s*</a>"#,
    )
    .expect("valid codelink regex")
});

static HTML_XML_PROLOG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<\?xml\b[^>]*\?>|<!DOCTYPE[^>]*>").expect("valid xml prolog regex")
});

static HTML_XMLNS_ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\s+xmlns(:[a-z0-9]+)?\s*=\s*"[^"]*""#).expect("valid xmlns regex")
});

static HTML_INDEXTERM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)<a\b[^>]*?(?:data-type="indexterm"|class="[^"]*indexterm[^"]*"|id="_idIndexMarker[0-9]+")[^>]*?(?:/>|>\s*</a>)"#,
    )
    .expect("valid indexterm regex")
});

fn normalize_xhtml_for_html2md(html: &str) -> String {
    let without_prolog = HTML_XML_PROLOG_RE.replace_all(html, " ");
    let without_xmlns = HTML_XMLNS_ATTR_RE.replace_all(without_prolog.as_ref(), "");
    let closed = XHTML_SELF_CLOSED_RE.replace_all(without_xmlns.as_ref(), "<$1$2></$1>");
    HTML_INDEXTERM_RE
        .replace_all(closed.as_ref(), " ")
        .into_owned()
}

static XHTML_SELF_CLOSED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)<(a|span|div|p|i|b|em|strong|code|sup|sub|section|aside)\b([^<>]*?)\s*/>")
        .expect("valid self-closed element regex")
});

static DOUBLE_SPACE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"  +").expect("valid space regex"));

fn collapse_double_spaces_in_prose(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence || line.starts_with(' ') || line.starts_with('\t') || trimmed.starts_with('|') {
            out.push_str(line);
        } else {
            out.push_str(DOUBLE_SPACE_RE.replace_all(line, " ").as_ref());
        }
        out.push('\n');
    }
    let trimmed = out.trim_end();
    let mut result = String::with_capacity(trimmed.len() + 1);
    result.push_str(trimmed);
    result.push('\n');
    result
}

const LEAKED_TAG_NAMES: &str = r"(?:p|span|div|a|body|html|head|code|pre|br|hr|img|image|ul|ol|li|dl|dt|dd|h[1-6]|table|tr|td|th|thead|tbody|tfoot|em|strong|sup|sub|section|article|nav|header|footer|figure|figcaption|blockquote|small|mark|cite|abbr)";

static LEAKED_HTML_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)</?{LEAKED_TAG_NAMES}\b[^<>]*?>")).expect("valid leaked tag regex")
});

static ESCAPED_HTML_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)\\<\\?/?{LEAKED_TAG_NAMES}\b[^<>]*?\\?>"))
        .expect("valid escaped tag regex")
});

fn without_quote_marks(line: &str) -> &str {
    line.trim_start_matches(|c: char| c == '>' || c.is_whitespace())
}

fn toggles_fence(line: &str) -> bool {
    let line = without_quote_marks(line);
    line.starts_with("```") || line.starts_with("~~~")
}

fn is_pure_fence_marker(trimmed: &str) -> bool {
    let trimmed = without_quote_marks(trimmed);
    for prefix in ["```", "~~~"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            if rest.chars().all(|c| c.is_alphanumeric()) {
                return true;
            }
        }
    }
    false
}

fn strip_leaked_html_tags(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if is_pure_fence_marker(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let escaped_cleared = ESCAPED_HTML_TAG_RE.replace_all(line, "");
        if in_fence {
            out.push_str(escaped_cleared.as_ref());
        } else {
            out.push_str(
                LEAKED_HTML_TAG_RE
                    .replace_all(escaped_cleared.as_ref(), "")
                    .as_ref(),
            );
        }
        out.push('\n');
    }
    out
}

static HTML_PRE_PARA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<p\b[^>]*class="[^"]*\bpre\b[^"]*"[^>]*>(.*?)</p>"#)
        .expect("valid pre-para regex")
});

fn lift_pre_paragraphs(html: &str, base: usize) -> (String, Vec<String>) {
    let mut fences = Vec::new();
    let rewritten = HTML_PRE_PARA_RE
        .replace_all(html, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
            let normalized_breaks = HTML_BR_RE.replace_all(inner, "\u{1}");

            let lines: Vec<String> = normalized_breaks
                .split('\u{1}')
                .map(|segment| {
                    let stripped = HTML_INNER_TAG_RE.replace_all(segment, "");
                    let decoded = decode_code_entities(stripped.as_ref());
                    let decoded = decoded.replace('\u{fffd}', "").replace(['\n', '\r'], " ");
                    let trimmed = decoded.trim_end();
                    let indent_len = trimmed.len() - trimmed.trim_start().len();
                    let (indent, rest) = trimmed.split_at(indent_len);
                    let body = rest.split_whitespace().collect::<Vec<_>>().join(" ");
                    format!("{indent}{body}")
                })
                .collect();
            let mut trimmed = lines;
            while trimmed.first().is_some_and(|l| l.is_empty()) {
                trimmed.remove(0);
            }
            while trimmed.last().is_some_and(|l| l.is_empty()) {
                trimmed.pop();
            }
            if trimmed.iter().all(|l| l.is_empty()) {
                return caps
                    .get(0)
                    .map(|m| m.as_str())
                    .unwrap_or_default()
                    .to_string();
            }
            let placeholder = format!("<p>{}</p>", codeish_placeholder(base + fences.len()));
            fences.push(format!("```\n{}\n```", trimmed.join("\n")));
            placeholder
        })
        .into_owned();
    (rewritten, fences)
}

static HTML_CODE_TABLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)<table\b[^>]*class="[^"]*(?:processedcode|sourcecode|codelisting|programlisting|code[- _]?listing|listing)[^"]*"[^>]*>.*?</table>"#,
    )
    .expect("valid code table regex")
});

static HTML_TABLE_CELL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<t[dh]\b[^>]*>(.*?)</t[dh]>").expect("valid cell regex"));

static HTML_TABLE_ROW_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr>").expect("valid row regex"));

fn lift_all_code_blocks(html: &str) -> (String, Vec<String>) {
    let (after_tables, mut fences) = lift_code_tables(html, 0);
    let (after_runs, run_fences) = lift_codeish_paragraph_runs(after_tables.as_str(), fences.len());
    fences.extend(run_fences);
    let (after_pre, pre_fences) = lift_pre_paragraphs(after_runs.as_str(), fences.len());
    fences.extend(pre_fences);
    (after_pre, fences)
}

fn lift_code_tables(html: &str, base: usize) -> (String, Vec<String>) {
    let mut fences = Vec::new();
    let rewritten = HTML_CODE_TABLE_RE
        .replace_all(html, |caps: &regex::Captures| {
            let table = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
            let mut lines: Vec<String> = Vec::new();
            for row in HTML_TABLE_ROW_RE.captures_iter(table) {
                let row_html = row.get(1).map(|m| m.as_str()).unwrap_or_default();
                let mut cells: Vec<String> = Vec::new();
                for cell in HTML_TABLE_CELL_RE.captures_iter(row_html) {
                    let inner = cell.get(1).map(|m| m.as_str()).unwrap_or_default();
                    let with_breaks = HTML_BR_RE.replace_all(inner, "\n");
                    let stripped = HTML_INNER_TAG_RE.replace_all(with_breaks.as_ref(), "");
                    let text = decode_code_entities(stripped.as_ref());
                    let text = text.trim_matches('\u{200b}').trim_end();
                    if !text.trim().is_empty() {
                        cells.push(text.to_string());
                    }
                }
                let line = cells.join(" ");
                let line = line.trim_end();
                if !line.trim().is_empty() {
                    lines.push(line.to_string());
                }
            }
            while lines.last().is_some_and(|l| l.trim().is_empty()) {
                lines.pop();
            }
            if lines.is_empty() {
                return table.to_string();
            }
            let indent = lines
                .iter()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.len() - l.trim_start().len())
                .min()
                .unwrap_or(0);
            let code: Vec<String> = lines
                .iter()
                .map(|l| l.get(indent..).unwrap_or(l).to_string())
                .collect();
            let placeholder = format!("<p>{}</p>", codeish_placeholder(base + fences.len()));
            fences.push(format!("```\n{}\n```", code.join("\n")));
            placeholder
        })
        .into_owned();
    (rewritten, fences)
}

static HTML_CODEISH_RUN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)(?:<p\b[^>]*class="[^"]*(?:consolas|courier|monospace|sourcecode|programlisting|listing|code[- _a-z0-9]*)[^"]*"[^>]*>(?:[^<]|<[^ph/]|</[^ph])*?</p>\s*){2,}"#,
    )
    .expect("valid codeish run regex")
});

static HTML_PARA_INNER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<p\b[^>]*>(.*?)</p>").expect("valid para regex"));

fn pre_placeholder(index: usize) -> String {
    format!("OXIMDPREBLOCK{index}X")
}

fn codeish_placeholder(index: usize) -> String {
    format!("OXIMDCODERUN{index}X")
}

fn lift_codeish_paragraph_runs(html: &str, base: usize) -> (String, Vec<String>) {
    let mut fences = Vec::new();
    let rewritten = HTML_CODEISH_RUN_RE
        .replace_all(html, |caps: &regex::Captures| {
            let run = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
            let mut lines: Vec<String> = Vec::new();
            for para in HTML_PARA_INNER_RE.captures_iter(run) {
                let inner = para.get(1).map(|m| m.as_str()).unwrap_or_default();
                let with_breaks = HTML_BR_RE.replace_all(inner, "\n");
                let stripped = HTML_INNER_TAG_RE.replace_all(with_breaks.as_ref(), "");
                let code = decode_code_entities(stripped.as_ref());
                lines.push(code.trim_end().to_string());
            }
            while lines.last().is_some_and(|l| l.trim().is_empty()) {
                lines.pop();
            }
            if !run_has_code(lines.as_slice()) {
                return run.to_string();
            }
            let rebuilt = segment_codeish_run(lines.as_slice());
            if rebuilt.trim().is_empty() {
                return run.to_string();
            }
            let placeholder = format!("<p>{}</p>", codeish_placeholder(base + fences.len()));
            fences.push(rebuilt);
            placeholder
        })
        .into_owned();
    (rewritten, fences)
}

fn line_looks_codeish(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains(['{', '}', ';', '=', '(', ')', '[', ']', '<', '>'])
        || trimmed.contains("::")
        || trimmed.contains("//")
        || trimmed.contains('\t')
    {
        return true;
    }
    let words = trimmed.split_whitespace().count();
    words <= 4 || !trimmed.ends_with(['.', ':', '?', '!'])
}

fn run_has_code(lines: &[String]) -> bool {
    lines.iter().filter(|l| line_looks_codeish(l)).count() >= 2
}

fn segment_codeish_run(lines: &[String]) -> String {
    let mut out = String::new();
    let mut code_buf: Vec<&str> = Vec::new();
    for line in lines {
        let trimmed = line.trim_end();
        if trimmed.trim().is_empty() {
            continue;
        }
        if line_looks_codeish(line) {
            code_buf.push(trimmed);
        } else {
            flush_code_buffer(&mut out, &mut code_buf);
            out.push_str(trimmed.trim());
            out.push_str("\n\n");
        }
    }
    flush_code_buffer(&mut out, &mut code_buf);
    out.trim_end().to_string()
}

fn flush_code_buffer(out: &mut String, code_buf: &mut Vec<&str>) {
    if code_buf.is_empty() {
        return;
    }
    let indent = code_buf
        .iter()
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    out.push_str("```\n");
    for line in code_buf.iter() {
        let dedented = line.get(indent..).unwrap_or(line);
        out.push_str(dedented);
        out.push('\n');
    }
    out.push_str("```\n\n");
    code_buf.clear();
}

fn restore_codeish_runs(markdown: &str, fences: &[String]) -> String {
    let mut restored = markdown.to_string();
    for (index, fence) in fences.iter().enumerate() {
        let token = codeish_placeholder(index);
        if restored.contains(token.as_str()) {
            restored = restored.replace(token.as_str(), fence.as_str());
        }
    }
    restored
}

static NUMERIC_ENTITY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&#(x?[0-9a-fA-F]+);").expect("valid numeric entity regex"));

static ANY_ENTITY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"&(#x?[0-9a-fA-F]+|[a-zA-Z][a-zA-Z0-9]{1,10});").expect("valid entity regex")
});

fn decode_leftover_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    ANY_ENTITY_RE
        .replace_all(text, |caps: &regex::Captures| {
            let body = &caps[1];
            if let Some(rest) = body.strip_prefix('#') {
                let code =
                    if let Some(hex) = rest.strip_prefix('x').or_else(|| rest.strip_prefix('X')) {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        rest.parse::<u32>().ok()
                    };
                return match code.and_then(char::from_u32) {
                    Some('\r') => String::new(),
                    Some(ch) => ch.to_string(),
                    None => caps[0].to_string(),
                };
            }
            match body {
                "amp" => "&",
                "lt" => "<",
                "gt" => ">",
                "quot" => "\"",
                "apos" => "'",
                "nbsp" => " ",
                "mdash" => "\u{2014}",
                "ndash" => "\u{2013}",
                "hellip" => "\u{2026}",
                "rsquo" => "\u{2019}",
                "lsquo" => "\u{2018}",
                "ldquo" => "\u{201c}",
                "rdquo" => "\u{201d}",
                "copy" => "\u{00a9}",
                "reg" => "\u{00ae}",
                "trade" => "\u{2122}",
                _ => return caps[0].to_string(),
            }
            .to_string()
        })
        .into_owned()
}

fn decode_code_entities(text: &str) -> String {
    let named = text
        .replace("&#13;", "")
        .replace("&#10;", "\n")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace('\u{a0}', " ");
    let numeric = NUMERIC_ENTITY_RE.replace_all(named.as_str(), |caps: &regex::Captures| {
        let raw = &caps[1];
        let code = if let Some(hex) = raw.strip_prefix('x').or_else(|| raw.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            raw.parse::<u32>().ok()
        };
        match code.and_then(char::from_u32) {
            Some('\r') => String::new(),
            Some(ch) => ch.to_string(),
            None => caps[0].to_string(),
        }
    });
    numeric.replace("&amp;", "&")
}

fn lift_pre_blocks(html: &str) -> (String, Vec<String>) {
    let mut fences = Vec::new();
    let rewritten = HTML_PRE_BLOCK_RE
        .replace_all(html, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or_default();

            let with_breaks = HTML_BR_RE.replace_all(inner, "\n");
            let stripped = HTML_INNER_TAG_RE.replace_all(with_breaks.as_ref(), "");
            let code = decode_code_entities(stripped.as_ref());
            let code = code.trim_matches('\n');
            let fence = if code.trim().is_empty() {
                String::new()
            } else {
                format!("```\n{code}\n```")
            };
            let placeholder = format!("<p>{}</p>", pre_placeholder(fences.len()));
            fences.push(fence);
            placeholder
        })
        .into_owned();
    (rewritten, fences)
}

fn restore_pre_blocks(markdown: &str, fences: &[String]) -> String {
    let mut restored = markdown.to_string();
    for (index, fence) in fences.iter().enumerate() {
        let token = pre_placeholder(index);
        if restored.contains(token.as_str()) {
            restored = restored.replace(token.as_str(), fence.as_str());
        }
    }
    restored
}

static HTML_IMG_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<img\b[^>]*>").expect("valid img regex"));
static HTML_SVG_IMAGE_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<image\b[^>]*>").expect("valid svg image regex"));
static HTML_ATTR_SRC_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\bsrc\s*=\s*("([^"]*)"|'([^']*)')"#).expect("valid src regex")
});
static HTML_ATTR_ALT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\balt\s*=\s*("([^"]*)"|'([^']*)')"#).expect("valid alt regex")
});
static HTML_ATTR_HREF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\b(?:xlink:)?href\s*=\s*("([^"]*)"|'([^']*)')"#).expect("valid href regex")
});

fn img_placeholder(index: usize) -> String {
    format!("OXIMDIMGBLOCK{index}X")
}

fn extract_attr(re: &Regex, tag: &str) -> Option<String> {
    let caps = re.captures(tag)?;
    caps.get(2)
        .or_else(|| caps.get(3))
        .map(|m| m.as_str().to_string())
}

struct EpubImageExporter {
    assets_dir: PathBuf,
    assets_dir_name: String,
    enabled: bool,
    dir_ready: bool,
    written: HashMap<String, String>,
    counter: usize,
}

impl EpubImageExporter {
    fn new(output_md: &str, enabled: bool) -> Self {
        let output_path = Path::new(output_md);
        let stem = output_path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("output");
        let assets_dir_name = format!("{stem}_assets");
        let assets_dir = output_path.with_file_name(&assets_dir_name);
        Self {
            assets_dir,
            assets_dir_name,
            enabled,
            dir_ready: false,
            written: HashMap::new(),
            counter: 0,
        }
    }

    fn clear_stale(&self) {
        if self.assets_dir.is_dir() {
            let _ = fs::remove_dir_all(&self.assets_dir);
        }
    }

    fn register<R: Read + Seek>(
        &mut self,
        doc: &mut EpubDoc<R>,
        archive_path: &str,
    ) -> Option<String> {
        if let Some(existing) = self.written.get(archive_path) {
            return Some(existing.clone());
        }
        let bytes = doc.get_resource_by_path(archive_path)?;
        if bytes.is_empty() {
            return None;
        }
        if !self.dir_ready {
            fs::create_dir_all(&self.assets_dir).ok()?;
            self.dir_ready = true;
        }
        self.counter += 1;
        let base = Path::new(archive_path)
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("image");
        let file_name = format!("{:03}_{}", self.counter, sanitize_asset_name(base));
        let output_file = self.assets_dir.join(&file_name);
        fs::write(&output_file, &bytes).ok()?;
        let link = format!("{}/{}", self.assets_dir_name, file_name);
        self.written.insert(archive_path.to_string(), link.clone());
        Some(link)
    }

    fn register_by_basename<R: Read + Seek>(
        &mut self,
        doc: &mut EpubDoc<R>,
        archive_path: &str,
    ) -> Option<String> {
        let target = Path::new(archive_path)
            .file_name()
            .and_then(|value| value.to_str())?
            .to_ascii_lowercase();
        let found = doc.resources.values().find_map(|item| {
            if !item.mime.starts_with("image/") {
                return None;
            }
            let path = item.path.to_string_lossy().replace('\\', "/");
            let base = Path::new(&path)
                .file_name()
                .and_then(|value| value.to_str())?
                .to_ascii_lowercase();
            (base == target).then_some(path)
        })?;
        self.register(doc, found.as_str())
    }
}

fn sanitize_asset_name(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        out.push_str("image");
    }
    out
}

fn archive_parent_dir(path: &str) -> String {
    match path.rfind('/') {
        Some(index) => path[..index].to_string(),
        None => String::new(),
    }
}

fn resolve_archive_path(chapter_dir: &str, raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let raw = raw.split(['#', '?']).next().unwrap_or(raw);
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("mailto:")
    {
        return None;
    }
    let decoded = percent_decode(raw);
    let combined = if let Some(stripped) = decoded.strip_prefix('/') {
        stripped.to_string()
    } else if chapter_dir.is_empty() {
        decoded
    } else {
        format!("{chapter_dir}/{decoded}")
    };
    let normalized = normalize_archive_path(combined.as_str());
    (!normalized.is_empty()).then_some(normalized)
}

fn normalize_archive_path(path: &str) -> String {
    let path = path.split('#').next().unwrap_or(path);
    let mut stack: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    stack.join("/")
}

fn build_toc_heading_map(
    toc: &[epub::doc::NavPoint],
    depth: usize,
    out: &mut HashMap<String, (usize, String)>,
) {
    for point in toc {
        let raw = point.content.to_string_lossy().replace('\\', "/");
        let normalized = normalize_archive_path(raw.as_str());
        let label = point.label.trim().to_string();
        if !normalized.is_empty() && !label.is_empty() {
            out.entry(normalized).or_insert((depth, label));
        }
        build_toc_heading_map(&point.children, depth + 1, out);
    }
}

fn chapter_already_headed(markdown: &str) -> bool {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut checked = 0usize;
    for i in 0..lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            return true;
        }
        if let Some(next) = lines.get(i + 1) {
            let rule = next.trim();
            if rule.len() >= 2 && (rule.chars().all(|c| c == '=') || rule.chars().all(|c| c == '-'))
            {
                return true;
            }
        }
        checked += 1;
        if checked >= 8 {
            break;
        }
    }
    false
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn lift_img_blocks<R: Read + Seek>(
    html: &str,
    doc: &mut EpubDoc<R>,
    chapter_dir: &str,
    exporter: &mut EpubImageExporter,
) -> (String, Vec<String>) {
    let mut refs: Vec<String> = Vec::new();
    let after_img = HTML_IMG_TAG_RE
        .replace_all(html, |caps: &regex::Captures| {
            let tag = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
            let src = extract_attr(&HTML_ATTR_SRC_RE, tag);
            let alt = extract_attr(&HTML_ATTR_ALT_RE, tag).unwrap_or_default();
            build_image_placeholder(
                src.as_deref(),
                alt.as_str(),
                doc,
                chapter_dir,
                exporter,
                &mut refs,
            )
        })
        .into_owned();
    let after_image = HTML_SVG_IMAGE_TAG_RE
        .replace_all(after_img.as_str(), |caps: &regex::Captures| {
            let tag = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
            let href = extract_attr(&HTML_ATTR_HREF_RE, tag);
            build_image_placeholder(href.as_deref(), "", doc, chapter_dir, exporter, &mut refs)
        })
        .into_owned();
    (after_image, refs)
}

fn build_image_placeholder<R: Read + Seek>(
    raw_ref: Option<&str>,
    alt: &str,
    doc: &mut EpubDoc<R>,
    chapter_dir: &str,
    exporter: &mut EpubImageExporter,
    refs: &mut Vec<String>,
) -> String {
    if !exporter.enabled {
        return String::new();
    }
    let link = raw_ref
        .and_then(|raw| resolve_archive_path(chapter_dir, raw))
        .and_then(|archive_path| {
            exporter
                .register(doc, archive_path.as_str())
                .or_else(|| exporter.register_by_basename(doc, archive_path.as_str()))
        });
    let Some(link) = link else {
        return String::new();
    };
    let alt = alt.replace(['\n', '\r', ']', '['], " ");
    let alt = alt.trim();
    let markdown = format!("![{alt}]({link})");
    let placeholder = format!("<p>{}</p>", img_placeholder(refs.len()));
    refs.push(markdown);
    placeholder
}

fn restore_img_blocks(markdown: &str, refs: &[String]) -> String {
    let mut restored = markdown.to_string();
    for (index, image) in refs.iter().enumerate() {
        let token = img_placeholder(index);
        if restored.contains(token.as_str()) {
            restored = restored.replace(token.as_str(), image.as_str());
        }
    }
    restored
}

static MD_LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)(!?)\[([^\]]*)\]\(([^)]*)\)").expect("valid md link regex"));

fn rewrite_internal_epub_links(markdown: &str) -> String {
    MD_LINK_RE
        .replace_all(markdown, |caps: &regex::Captures| {
            let whole = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
            let is_image = caps.get(1).is_some_and(|m| !m.as_str().is_empty());
            let text = caps.get(2).map(|m| m.as_str()).unwrap_or_default();
            let target = caps.get(3).map(|m| m.as_str()).unwrap_or_default().trim();
            if is_image || link_target_is_external(target) {
                return whole.to_string();
            }
            if target.is_empty() {
                return text.trim().to_string();
            }
            let slug = if let Some(hash) = target.split('#').nth(1) {
                hash.trim().to_string()
            } else {
                slugify_link_target(target)
            };
            if slug.is_empty() {
                return text.trim().to_string();
            }
            format!("[{}](#{})", text.trim(), slug)
        })
        .into_owned()
}

fn slugify_link_target(target: &str) -> String {
    let base = target
        .rsplit('/')
        .next()
        .unwrap_or(target)
        .trim()
        .trim_end_matches(".xhtml")
        .trim_end_matches(".html")
        .trim_end_matches(".htm");
    let mut out = String::new();
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if ch == '-' || ch == '_' {
            out.push(ch);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn convert_html_footnotes(html: &str) -> (String, Vec<(String, String)>) {
    let mut defs: Vec<(String, String)> = Vec::new();
    let mut counter = 0usize;
    let with_refs = HTML_FOOTNOTE_REF_RE.replace_all(html, |caps: &regex::Captures| {
        counter += 1;
        let id = format!("fn{counter}");
        let label = caps
            .get(2)
            .or_else(|| caps.get(3))
            .map(|m| m.as_str())
            .unwrap_or("")
            .trim();
        let label = if label.is_empty() {
            counter.to_string()
        } else {
            label.to_string()
        };
        defs.push((id.clone(), label));
        format!("[^{id}]")
    });
    let mut body = with_refs.into_owned();
    for (i, caps) in HTML_FOOTNOTE_DEF_RE.captures_iter(html).enumerate() {
        let text = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
        let plain = HTML_TAG_STRIP_RE.replace_all(text, " ");
        let plain = collapse_blank_runs(plain.trim());
        if plain.is_empty() {
            continue;
        }
        if let Some((_, label)) = defs.get_mut(i) {
            *label = plain;
        } else {
            defs.push((format!("fn{}", i + 1), plain));
        }
        if let Some(m) = caps.get(0) {
            body = body.replacen(m.as_str(), " ", 1);
        }
    }
    (body, defs)
}

fn append_markdown_footnotes(markdown: &str, defs: &[(String, String)]) -> String {
    if defs.is_empty() {
        return markdown.to_string();
    }
    let mut out = String::from(markdown.trim_end());
    out.push_str("\n\n");
    for (id, body) in defs {
        out.push_str(&format!("[^{id}]: {}\n", body.trim()));
    }
    out
}

fn apply_shared_book_markdown_repairs(markdown: &str) -> String {
    let flattened = rewrite_internal_epub_links(markdown);
    let flattened = strip_empty_target_refs(flattened.as_str());
    let flattened = strip_leaked_html_tags(flattened.as_str());
    let flattened = strip_pervasive_blockquotes(flattened.as_str());
    let flattened = strip_zero_width_noise(flattened.as_str());
    let flattened = strip_scanned_page_markers(flattened.as_str());
    let flattened = normalize_setext_headings_to_atx(flattened.as_str());
    let flattened = space_before_inline_code(flattened.as_str());
    let flattened = space_before_inline_emphasis(flattened.as_str());
    let flattened = unescape_intraword_underscores(flattened.as_str());
    let flattened = normalize_indented_fence_markers(flattened.as_str());
    let flattened = unflatten_fused_inline_code(flattened.as_str());
    let flattened = fence_blockquoted_code_runs(flattened.as_str());
    let flattened = fence_unmarked_code_runs(flattened.as_str());
    let flattened = straighten_quotes_in_code_fences(flattened.as_str());
    let flattened = decode_leftover_entities(flattened.as_str());
    let flattened = collapse_double_spaces_in_prose(flattened.as_str());
    let flattened = compact_lists_and_tables(flattened.as_str());
    collapse_blank_runs(flattened.as_str())
}

fn compact_lists_and_tables(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
        }
        if in_fence {
            out.push_str(line);
        } else if let Some(item) = trimmed.strip_prefix("* ") {
            out.push_str(&line[..line.len() - trimmed.len()]);
            out.push_str("- ");
            out.push_str(item);
        } else if trimmed.len() > 1 && trimmed.starts_with('|') && trimmed.ends_with('|') {
            out.push_str(&compact_table_row(trimmed));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn compact_table_row(row: &str) -> String {
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut escaped = false;
    for ch in row[1..row.len() - 1].chars() {
        if ch == '|' && !escaped {
            cells.push(std::mem::take(&mut cell));
        } else {
            cell.push(ch);
        }
        escaped = ch == '\\' && !escaped;
    }
    cells.push(cell);
    let cells: Vec<String> = cells
        .iter()
        .map(|cell| {
            let cell = cell.trim();
            if !cell.is_empty() && cell.chars().all(|ch| ch == '-' || ch == ':') {
                let left = if cell.starts_with(':') { ":" } else { "" };
                let right = if cell.len() > 1 && cell.ends_with(':') {
                    ":"
                } else {
                    ""
                };
                format!("{left}---{right}")
            } else {
                cell.to_string()
            }
        })
        .collect();
    format!("| {} |", cells.join(" | "))
}

fn strip_empty_target_refs(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence {
            out.push_str(line);
            out.push('\n');
            continue;
        }

        let mut in_code = false;
        for (idx, segment) in line.split('`').enumerate() {
            if idx > 0 {
                out.push('`');
                in_code = !in_code;
            }
            if in_code {
                out.push_str(segment);
            } else {
                out.push_str(&rewrite_empty_target_refs(segment));
            }
        }
        out.push('\n');
    }
    out
}

fn rewrite_empty_target_refs(text: &str) -> String {
    let anchored = EMPTY_DOUBLE_ANCHOR_RE.replace_all(text, "[$1]");
    let labelled = EMPTY_TARGET_REF_RE.replace_all(&anchored, |caps: &regex::Captures| {
        caps.get(1)
            .map(|m| m.as_str())
            .unwrap_or_default()
            .trim()
            .to_string()
    });
    let no_orphans = ORPHAN_EMPTY_REF_RE.replace_all(&labelled, "");
    let no_tails = ORPHAN_INTERNAL_TAIL_RE.replace_all(&no_orphans, "");
    let no_bare = BARE_EMPTY_REF_RE.replace_all(&no_tails, "$1");
    ESCAPED_HEAD_TAG_RE.replace_all(&no_bare, "").into_owned()
}

fn link_target_is_external(target: &str) -> bool {
    let lower = target.trim().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("mailto:")
        || lower.starts_with("tel:")
}

pub fn file_looks_like_epub(input_path: &str) -> bool {
    let path = Path::new(input_path);
    if path
        .extension()
        .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("epub"))
    {
        return true;
    }

    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 64];
    let Ok(read) = file.read(&mut header) else {
        return false;
    };
    let header = &header[..read];
    if !header.starts_with(b"PK\x03\x04") {
        return false;
    }

    if header
        .windows(20)
        .any(|window| window == b"application/epub+zip")
    {
        return true;
    }

    EpubDoc::new(path).is_ok()
}

pub fn convert_epub_to_markdown(
    input_path: &str,
    output_md: &str,
    export_images: bool,
) -> Result<String, Error> {
    let mut doc = EpubDoc::new(input_path).map_err(|err| {
        let detail = err.to_string();
        if detail.contains("EOCD") || detail.contains("invalid Zip") {
            format!(
                "EPUB is corrupt or an incomplete download (the ZIP container is truncated): {detail}"
            )
        } else {
            format!("Failed to open EPUB container: {detail}")
        }
    })?;

    let mut exporter = EpubImageExporter::new(output_md, export_images);
    exporter.clear_stale();

    let mut markdown = String::new();
    let title = doc
        .mdata("title")
        .map(|item| item.value.trim().to_string())
        .filter(|value| !value.is_empty());
    if let Some(title) = title {
        markdown.push_str("# ");
        markdown.push_str(title.as_str());
        markdown.push_str("\n\n");
        let author = doc
            .mdata("creator")
            .map(|item| item.value.trim().to_string())
            .filter(|value| !value.is_empty());
        if let Some(author) = author {
            markdown.push('*');
            markdown.push_str(author.as_str());
            markdown.push_str("*\n\n");
        }
    }

    let spine_ids: Vec<String> = doc.spine.iter().map(|item| item.idref.clone()).collect();
    if spine_ids.is_empty() {
        return Err("EPUB has an empty spine (no readable chapters).".into());
    }

    let mut toc_headings: HashMap<String, (usize, String)> = HashMap::new();
    build_toc_heading_map(&doc.toc, 1, &mut toc_headings);

    let mut converted_chapters = 0usize;
    for id in spine_ids {
        let resource = doc
            .resources
            .get(id.as_str())
            .map(|item| item.path.to_string_lossy().replace('\\', "/"));
        let chapter_dir = resource
            .as_deref()
            .map(archive_parent_dir)
            .unwrap_or_default();
        let chapter_path = resource
            .as_deref()
            .map(normalize_archive_path)
            .unwrap_or_default();
        let Some((content, mime)) = doc.get_resource_str(id.as_str()) else {
            continue;
        };
        if !mime.contains("html") && !mime.contains("xml") {
            continue;
        }
        let (cleaned, footnote_defs) = clean_html_body(content.as_str());
        let (pre_lifted, pre_fences) = lift_pre_blocks(cleaned.as_str());
        let (code_lifted, code_fences) = lift_all_code_blocks(pre_lifted.as_str());
        let (img_lifted, img_refs) = lift_img_blocks(
            code_lifted.as_str(),
            &mut doc,
            chapter_dir.as_str(),
            &mut exporter,
        );
        let chapter_markdown = html2md::parse_html(img_lifted.as_str());
        let chapter_markdown = restore_pre_blocks(chapter_markdown.as_str(), &pre_fences);
        let chapter_markdown = restore_codeish_runs(chapter_markdown.as_str(), &code_fences);
        let chapter_markdown = restore_img_blocks(chapter_markdown.as_str(), &img_refs);
        let chapter_markdown = append_markdown_footnotes(chapter_markdown.as_str(), &footnote_defs);
        let trimmed = chapter_markdown.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((depth, label)) = toc_headings.get(chapter_path.as_str()) {
            if !chapter_already_headed(trimmed) {
                markdown.push_str(&"#".repeat((*depth).clamp(1, 6)));
                markdown.push(' ');
                markdown.push_str(label);
                markdown.push_str("\n\n");
            }
        }
        markdown.push_str(trimmed);
        markdown.push_str("\n\n");
        converted_chapters += 1;
    }

    if converted_chapters == 0 {
        return Err("EPUB spine contained no convertible XHTML chapters.".into());
    }

    Ok(apply_shared_book_markdown_repairs(markdown.as_str()))
}

static INDENTED_FENCE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[ \t]+(```+|~~~+)([A-Za-z0-9]*)[ \t]*$").expect("valid indented fence regex")
});

fn normalize_indented_fence_markers(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    for line in markdown.lines() {
        if let Some(caps) = INDENTED_FENCE_RE.captures(line) {
            out.push_str(&caps[1]);
            out.push_str(&caps[2]);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    let trimmed = out.trim_end();
    let mut result = String::with_capacity(trimmed.len() + 1);
    result.push_str(trimmed);
    result.push('\n');
    result
}

fn straighten_quotes_in_code_fences(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence {
            for c in line.chars() {
                match c {
                    '\u{201c}' | '\u{201d}' => out.push('"'),
                    '\u{2018}' | '\u{2019}' => out.push('\''),
                    other => out.push(other),
                }
            }
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    let trimmed = out.trim_end();
    let mut result = String::with_capacity(trimmed.len() + 1);
    result.push_str(trimmed);
    result.push('\n');
    result
}

static ESCAPED_INTRAWORD_UNDERSCORE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([\p{L}\p{N}])\\_([\p{L}\p{N}])").expect("valid escaped underscore regex")
});

static ESCAPED_HASH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\#(?P<a>[^\s#])").expect("valid escaped hash regex"));

fn unescape_intraword_underscores(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence || !line.contains('\\') {
            out.push_str(line);
            out.push('\n');
            continue;
        }

        let once = ESCAPED_INTRAWORD_UNDERSCORE_RE.replace_all(line, "${1}_${2}");
        let twice = ESCAPED_INTRAWORD_UNDERSCORE_RE.replace_all(once.as_ref(), "${1}_${2}");
        let hashed = ESCAPED_HASH_RE.replace_all(twice.as_ref(), "#${a}");
        out.push_str(hashed.as_ref());
        out.push('\n');
    }
    let trimmed = out.trim_end();
    let mut result = String::with_capacity(trimmed.len() + 1);
    result.push_str(trimmed);
    result.push('\n');
    result
}

fn following_is_code_suffix(rest: &[char]) -> bool {
    let word: String = rest.iter().take_while(|c| c.is_alphabetic()).collect();
    if word.len() <= 2 {
        return true;
    }
    matches!(
        word.as_str(),
        "es" | "ed" | "ing" | "ers" | "est" | "ify" | "ised" | "ized"
    )
}

const CODE_LINE_KEYWORDS: &[&str] = &[
    "function ",
    "const ",
    "let ",
    "var ",
    "def ",
    "class ",
    "public ",
    "private ",
    "protected ",
    "static ",
    "void ",
    "int ",
    "return ",
    "import ",
    "export ",
    "package ",
    "func ",
    "fn ",
    "use ",
    "struct ",
    "impl ",
    "if (",
    "for (",
    "while (",
    "switch (",
    "#include",
    "#define",
    "print(",
    "println",
    "console.",
    "System.out",
    "@Override",
    "async ",
    "await ",
    "throw ",
    "new ",
    "final ",
    "abstract ",
];

const SQL_STMT_KEYWORDS: &[&str] = &[
    "SELECT ",
    "INSERT ",
    "UPDATE ",
    "DELETE ",
    "CREATE ",
    "ALTER ",
    "DROP ",
    "DECLARE ",
    "BEGIN ",
    "GROUP BY",
    "ORDER BY",
    "INNER JOIN",
    "LEFT JOIN",
];

fn line_is_strongly_code(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || t.chars().count() > 140 {
        return false;
    }

    if t.starts_with('#')
        || t.starts_with('|')
        || t.starts_with('>')
        || t.starts_with("* ")
        || t.starts_with("- ")
        || t.starts_with("![")
        || t.starts_with("```")
    {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    let starts_kw = CODE_LINE_KEYWORDS.iter().any(|kw| lower.starts_with(kw))
        || SQL_STMT_KEYWORDS.iter().any(|kw| t.starts_with(kw));
    let ends_code = t.ends_with('{')
        || t.ends_with('}')
        || t.ends_with(';')
        || t.ends_with("=>")
        || t.ends_with("->")
        || t.ends_with(") {")
        || (t.ends_with(',') && t.contains('('));
    let has_assign = t.contains(" = ") || t.contains(" == ") || t.contains(" += ");
    let has_call = CALLISH_RE.is_match(t);
    let symbol_run = t.contains("::") || t.contains("{}") || t.contains("()") || t.contains("=>");

    if prose_word_count(&lower) >= 3 && !ends_code && !starts_kw {
        return false;
    }

    let sentence_end = matches!(t.chars().last(), Some('.') | Some('?') | Some('!'))
        && t.split_whitespace().count() >= 6;
    if sentence_end && !ends_code && !starts_kw {
        return false;
    }
    let score =
        starts_kw as u8 + ends_code as u8 + has_assign as u8 + has_call as u8 + symbol_run as u8;
    score >= 2 || (starts_kw && (ends_code || has_call))
}

const PROSE_WORDS: &[&str] = &[
    "the",
    "that",
    "this",
    "with",
    "from",
    "which",
    "when",
    "will",
    "would",
    "should",
    "notice",
    "instead",
    "because",
    "however",
    "these",
    "those",
    "their",
    "there",
    "about",
    "into",
    "than",
    "then",
    "what",
    "does",
    "doesn't",
    "isn't",
    "aren't",
    "simply",
    "backward",
    "alphabetically",
    "each",
    "both",
    "same",
    "here",
    "your",
];

fn prose_word_count(lower_line: &str) -> usize {
    lower_line
        .split(|c: char| !c.is_ascii_alphabetic() && c != '\'')
        .filter(|w| PROSE_WORDS.contains(w))
        .count()
}

static CALLISH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z_][A-Za-z0-9_]*\([^)]*\)").expect("valid callish regex"));

static DOTTED_SELECTOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*\.[A-Za-z_][A-Za-z0-9_]*").expect("valid selector regex")
});

fn is_code_bracket_line(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty()
        && t.len() <= 6
        && t.chars()
            .all(|c| matches!(c, '{' | '}' | '(' | ')' | '[' | ']' | ';' | ','))
}

static CODE_MD_ESCAPE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\([<>_*#\[\]`~|])").expect("valid code escape regex"));

fn unescape_markdown_in_code(line: &str) -> String {
    if line.contains('\\') {
        CODE_MD_ESCAPE_RE.replace_all(line, "$1").into_owned()
    } else {
        line.to_string()
    }
}

fn strip_zero_width_noise(markdown: &str) -> String {
    if !markdown.contains('\u{200b}') && !markdown.contains('\u{feff}') {
        return markdown.to_string();
    }
    markdown
        .chars()
        .filter(|&c| c != '\u{200b}' && c != '\u{feff}')
        .collect()
}

fn strip_pervasive_blockquotes(markdown: &str) -> String {
    let mut non_empty = 0usize;
    let mut quoted = 0usize;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        non_empty += 1;
        if trimmed.starts_with('>') {
            quoted += 1;
        }
    }
    if non_empty == 0 || (quoted * 2) <= non_empty {
        return markdown.to_string();
    }

    let mut out = String::with_capacity(markdown.len());
    for line in markdown.lines() {
        out.push_str(strip_leading_quote_markers(line));
        out.push('\n');
    }
    out
}

fn strip_leading_quote_markers(line: &str) -> &str {
    let mut rest = line.trim_start();
    while let Some(stripped) = rest.strip_prefix('>') {
        rest = stripped.strip_prefix(' ').unwrap_or(stripped).trim_start();
    }
    rest
}

fn fence_blockquoted_code_runs(markdown: &str) -> String {
    fn split_quote_markers(line: &str) -> Option<&str> {
        let mut rest = line.trim_start();
        let mut depth = 0usize;
        while let Some(stripped) = rest.strip_prefix('>') {
            depth += 1;
            rest = stripped.strip_prefix(' ').unwrap_or(stripped);
        }
        (depth > 0).then_some(rest)
    }

    let lines: Vec<&str> = markdown.lines().collect();
    let mut out = String::with_capacity(markdown.len() + 64);
    let mut in_fence = false;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            i += 1;
            continue;
        }
        let starts_code_quote =
            !in_fence && split_quote_markers(line).is_some_and(line_is_strongly_code);
        if !starts_code_quote {
            out.push_str(line);
            out.push('\n');
            i += 1;
            continue;
        }

        let mut run: Vec<String> = Vec::new();
        let mut code_count = 0usize;
        let mut j = i;
        while j < lines.len() {
            let Some(inner) = split_quote_markers(lines[j]) else {
                break;
            };
            if line_is_strongly_code(inner) {
                code_count += 1;
                run.push(inner.to_string());
                j += 1;
            } else if is_code_bracket_line(inner) || inner.trim().is_empty() {
                run.push(inner.to_string());
                j += 1;
            } else {
                break;
            }
        }
        if code_count >= 3 {
            while run.last().is_some_and(|l| l.trim().is_empty()) {
                run.pop();
            }
            out.push_str("```\n");
            for l in &run {
                out.push_str(unescape_markdown_in_code(l.trim_end()).as_str());
                out.push('\n');
            }
            out.push_str("```\n");
            i = j;
        } else {
            out.push_str(line);
            out.push('\n');
            i += 1;
        }
    }
    out
}

fn unflatten_fused_inline_code(markdown: &str) -> String {
    if !markdown.contains("``") {
        return markdown.to_string();
    }
    let mut out = String::with_capacity(markdown.len() + 64);
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if let Some(split) = split_fused_inline_code_line(trimmed) {
            for piece in split {
                out.push_str(&piece);
                out.push('\n');
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn split_fused_inline_code_line(line: &str) -> Option<Vec<String>> {
    if !line.starts_with('`') || !line.ends_with('`') || line.len() < 6 {
        return None;
    }

    let segs: Vec<&str> = line.split('`').collect();
    let mut spans: Vec<String> = Vec::new();
    for (idx, seg) in segs.iter().enumerate() {
        let outside = idx % 2 == 0;
        if outside {
            if !seg.trim().is_empty() {
                return None;
            }
        } else {
            spans.push(seg.to_string());
        }
    }
    if spans.len() < 3 {
        return None;
    }

    let code_like = spans.iter().filter(|s| span_looks_codey(s)).count();
    if code_like * 3 < spans.len() * 2 {
        return None;
    }
    Some(spans)
}

fn span_looks_codey(span: &str) -> bool {
    let t = span.trim();
    if t.is_empty() {
        return false;
    }
    if line_is_strongly_code(t) || is_code_bracket_line(t) {
        return true;
    }
    let lower = t.to_ascii_lowercase();
    if CODE_LINE_KEYWORDS.iter().any(|kw| lower.starts_with(kw)) {
        return true;
    }

    t.contains(['{', '}', '(', ')', ';', '='])
        || CALLISH_RE.is_match(t)
        || DOTTED_SELECTOR_RE.is_match(t)
}

fn fence_unmarked_code_runs(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut out = String::with_capacity(markdown.len() + 64);
    let mut in_fence = false;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            i += 1;
            continue;
        }
        if in_fence || !line_is_strongly_code(line) {
            out.push_str(line);
            out.push('\n');
            i += 1;
            continue;
        }

        let mut run: Vec<&str> = Vec::new();
        let mut j = i;
        while j < lines.len() {
            if line_is_strongly_code(lines[j]) || is_code_bracket_line(lines[j]) {
                run.push(lines[j]);
                j += 1;
            } else if lines[j].trim().is_empty()
                && j + 1 < lines.len()
                && (line_is_strongly_code(lines[j + 1]) || is_code_bracket_line(lines[j + 1]))
            {
                run.push("");
                j += 1;
            } else {
                break;
            }
        }

        let code_count = run.iter().filter(|l| line_is_strongly_code(l)).count();
        if code_count >= 3 {
            while run.last().is_some_and(|l| l.trim().is_empty()) {
                run.pop();
            }
            out.push_str("```\n");
            for l in &run {
                out.push_str(unescape_markdown_in_code(l.trim_end()).as_str());
                out.push('\n');
            }
            out.push_str("```\n");
            i = j;
        } else {
            out.push_str(line);
            out.push('\n');
            i += 1;
        }
    }
    out
}

fn space_before_inline_emphasis(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len() + 64);
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence || !line.contains('*') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let mut in_code = false;
        for (idx, segment) in line.split('`').enumerate() {
            if idx > 0 {
                out.push('`');
                in_code = !in_code;
            }
            if in_code {
                out.push_str(segment);
            } else {
                out.push_str(&GLUED_EMPHASIS_RE.replace_all(segment, "$1 *$2*"));
            }
        }
        out.push('\n');
    }
    out
}

fn space_before_inline_code(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len() + 64);
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence || !line.contains('`') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let mut open = true;
        let mut prev: Option<char> = None;
        for (i, &c) in chars.iter().enumerate() {
            if c == '`' {
                let is_double = chars.get(i + 1) == Some(&'`') || prev == Some('`');
                if !is_double {
                    if open {
                        if prev.is_some_and(|p| p.is_alphanumeric()) {
                            out.push(' ');
                        }
                        out.push(c);
                        open = false;
                        prev = Some(c);
                        continue;
                    }

                    out.push(c);
                    open = true;
                    if chars.get(i + 1).is_some_and(|n| n.is_alphabetic())
                        && !following_is_code_suffix(&chars[i + 1..])
                    {
                        out.push(' ');
                    }
                    prev = Some(c);
                    continue;
                }
                open = !open;
            }
            out.push(c);
            prev = Some(c);
        }
        out.push('\n');
    }
    let trimmed = out.trim_end();
    let mut result = String::with_capacity(trimmed.len() + 1);
    result.push_str(trimmed);
    result.push('\n');
    result
}

static SETEXT_RULE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(=+|-+)\s*$").expect("valid setext rule regex"));

fn normalize_setext_headings_to_atx(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if toggles_fence(trimmed) {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            i += 1;
            continue;
        }
        if !in_fence
            && i + 1 < lines.len()
            && setext_title_line_is_eligible(line)
            && SETEXT_RULE_RE.is_match(lines[i + 1])
        {
            let rule = lines[i + 1].trim();
            let marker = if rule.starts_with('=') { "#" } else { "##" };
            out.push_str(marker);
            out.push(' ');
            out.push_str(line.trim());
            out.push('\n');
            i += 2;
            continue;
        }

        if !in_fence
            && trimmed.trim_end().chars().all(|c| c == '=')
            && trimmed.trim_end().len() >= 2
        {
            i += 1;
            continue;
        }
        out.push_str(line);
        out.push('\n');
        i += 1;
    }
    out
}

fn setext_title_line_is_eligible(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.len() < 2 || trimmed.chars().count() > 200 {
        return false;
    }
    if trimmed.starts_with('#')
        || trimmed.starts_with('|')
        || trimmed.starts_with('>')
        || trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("```")
    {
        return false;
    }
    trimmed.chars().any(|c| c.is_alphanumeric())
}

static SCANNED_PAGE_MARKER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:#+\s*|\*\*)?Page \d+\**\s*$").expect("valid page marker regex")
});

const MIN_SCANNED_PAGE_MARKERS: usize = 5;

fn strip_scanned_page_markers(markdown: &str) -> String {
    let marker_count = markdown
        .lines()
        .filter(|line| SCANNED_PAGE_MARKER_RE.is_match(line))
        .count();
    if marker_count < MIN_SCANNED_PAGE_MARKERS {
        return markdown.to_string();
    }
    let mut out = String::with_capacity(markdown.len());
    for line in markdown.lines() {
        if SCANNED_PAGE_MARKER_RE.is_match(line) {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn collapse_blank_runs(markdown: &str) -> String {
    let normalized = markdown.replace('\u{a0}', " ");
    let mut out = String::with_capacity(normalized.len());
    let mut blank_streak = 0usize;
    for line in normalized.lines() {
        if line.trim().is_empty() {
            blank_streak += 1;
            if blank_streak > 1 {
                continue;
            }
            out.push('\n');
        } else {
            blank_streak = 0;
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
    let trimmed = out.trim_end();
    let mut result = String::with_capacity(trimmed.len() + 1);
    result.push_str(trimmed);
    result.push('\n');
    result
}

static HTML_HEAD_BLOCK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<head\b[^>]*>.*?</head>").expect("valid head regex"));

pub fn file_looks_like_html(input_path: &str) -> bool {
    let path = Path::new(input_path);
    if path.extension().is_some_and(|ext| {
        matches!(
            ext.to_string_lossy().to_ascii_lowercase().as_str(),
            "html" | "htm" | "xhtml"
        )
    }) {
        return true;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 512];
    let Ok(read) = file.read(&mut header) else {
        return false;
    };
    let head = String::from_utf8_lossy(&header[..read]).to_ascii_lowercase();
    head.contains("<!doctype html") || head.contains("<html")
}

struct HtmlDiskImageExporter {
    base_dir: PathBuf,
    assets_dir: PathBuf,
    assets_dir_name: String,
    enabled: bool,
    dir_ready: bool,
    written: HashMap<String, String>,
    counter: usize,
}

impl HtmlDiskImageExporter {
    fn new(input_html: &str, output_md: &str, enabled: bool) -> Self {
        let base_dir = Path::new(input_html)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let output_path = Path::new(output_md);
        let stem = output_path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("output");
        let assets_dir_name = format!("{stem}_assets");
        let assets_dir = output_path.with_file_name(&assets_dir_name);
        Self {
            base_dir,
            assets_dir,
            assets_dir_name,
            enabled,
            dir_ready: false,
            written: HashMap::new(),
            counter: 0,
        }
    }

    fn clear_stale(&self) {
        if self.assets_dir.is_dir() {
            let _ = fs::remove_dir_all(&self.assets_dir);
        }
    }

    fn register(&mut self, rel_path: &str) -> Option<String> {
        if let Some(existing) = self.written.get(rel_path) {
            return Some(existing.clone());
        }
        let source = self
            .base_dir
            .join(rel_path.replace('/', std::path::MAIN_SEPARATOR_STR));
        let bytes = fs::read(&source).ok()?;
        if bytes.is_empty() {
            return None;
        }
        if !self.dir_ready {
            fs::create_dir_all(&self.assets_dir).ok()?;
            self.dir_ready = true;
        }
        self.counter += 1;
        let base = Path::new(rel_path)
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("image");
        let file_name = format!("{:03}_{}", self.counter, sanitize_asset_name(base));
        fs::write(self.assets_dir.join(&file_name), &bytes).ok()?;
        let link = format!("{}/{}", self.assets_dir_name, file_name);
        self.written.insert(rel_path.to_string(), link.clone());
        Some(link)
    }
}

fn lift_html_disk_img_blocks(
    html: &str,
    exporter: &mut HtmlDiskImageExporter,
) -> (String, Vec<String>) {
    let mut refs: Vec<String> = Vec::new();
    let after_img = HTML_IMG_TAG_RE
        .replace_all(html, |caps: &regex::Captures| {
            let tag = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
            let src = extract_attr(&HTML_ATTR_SRC_RE, tag);
            let alt = extract_attr(&HTML_ATTR_ALT_RE, tag).unwrap_or_default();
            build_html_disk_image_placeholder(src.as_deref(), alt.as_str(), exporter, &mut refs)
        })
        .into_owned();
    let after_image = HTML_SVG_IMAGE_TAG_RE
        .replace_all(after_img.as_str(), |caps: &regex::Captures| {
            let tag = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
            let href = extract_attr(&HTML_ATTR_HREF_RE, tag);
            build_html_disk_image_placeholder(href.as_deref(), "", exporter, &mut refs)
        })
        .into_owned();
    (after_image, refs)
}

fn build_html_disk_image_placeholder(
    raw_ref: Option<&str>,
    alt: &str,
    exporter: &mut HtmlDiskImageExporter,
    refs: &mut Vec<String>,
) -> String {
    if !exporter.enabled {
        return String::new();
    }
    let link = raw_ref
        .and_then(|raw| resolve_archive_path("", raw))
        .and_then(|rel| exporter.register(rel.as_str()));
    let Some(link) = link else {
        return String::new();
    };
    let alt = alt.replace(['\n', '\r', ']', '['], " ");
    let markdown = format!("![{}]({link})", alt.trim());
    let placeholder = format!("<p>{}</p>", img_placeholder(refs.len()));
    refs.push(markdown);
    placeholder
}

fn clean_html_body(html: &str) -> (String, Vec<(String, String)>) {
    let without_head = HTML_HEAD_BLOCK_RE.replace(html, " ");
    let cleaned = normalize_xhtml_for_html2md(without_head.as_ref());
    let cleaned = HTML_NOISE_BLOCK_RE.replace_all(cleaned.as_str(), " ");
    let cleaned = unwrap_layout_tables(cleaned.as_ref());
    let cleaned = unwrap_anchors_without_target(cleaned.as_str());
    let cleaned = unlink_headings(cleaned.as_str());
    let (cleaned, footnote_defs) = convert_html_footnotes(cleaned.as_str());
    let cleaned = HTML_CODELINK_RE
        .replace_all(cleaned.as_str(), " ")
        .into_owned();
    (cleaned, footnote_defs)
}

fn unwrap_layout_tables(html: &str) -> String {
    HTML_TABLE_RE
        .replace_all(html, |caps: &regex::Captures| {
            let table = &caps[0];
            if table.to_ascii_lowercase().contains("<pre") {
                HTML_TABLE_STRUCTURE_RE.replace_all(table, " ").into_owned()
            } else {
                table.to_string()
            }
        })
        .into_owned()
}

fn unwrap_anchors_without_target(html: &str) -> String {
    HTML_ANCHOR_RE
        .replace_all(html, |caps: &regex::Captures| {
            let attributes = &caps[1];
            if attributes.trim_end().ends_with('/')
                || attributes.to_ascii_lowercase().contains("href")
            {
                caps[0].to_string()
            } else {
                caps[2].to_string()
            }
        })
        .into_owned()
}

fn main_content(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    let landmark = |pattern: &str| {
        let mut starts = lower.match_indices(pattern).map(|(at, _)| at);
        match (starts.next(), starts.next()) {
            (Some(at), None) => Some(at),
            _ => None,
        }
    };
    let start = landmark("<main")
        .or_else(|| landmark("role=\"main\"").and_then(|attribute| lower[..attribute].rfind('<')))
        .or_else(|| landmark("<article"));
    start
        .and_then(|start| element_extent(&lower, start))
        .map_or(html, |(start, end)| &html[start..end])
}

fn element_extent(lower: &str, start: usize) -> Option<(usize, usize)> {
    let name: String = lower[start + 1..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    if name.is_empty() {
        return None;
    }
    let open = format!("<{name}");
    let close = format!("</{name}");
    let mut depth = 0usize;
    let mut at = start;
    while at < lower.len() {
        let next_open = lower[at..].find(open.as_str()).map(|i| i + at);
        let next_close = lower[at..].find(close.as_str()).map(|i| i + at);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                at = o + open.len();
            }
            (_, Some(c)) => {
                depth = depth.saturating_sub(1);
                at = c + close.len();
                if depth == 0 {
                    let end = lower[at..].find('>').map_or(lower.len(), |i| at + i + 1);
                    return Some((start, end));
                }
            }
            _ => return None,
        }
    }
    None
}

fn unlink_headings(html: &str) -> String {
    HTML_HEADING_RE
        .replace_all(html, |caps: &regex::Captures| {
            let without_marks = HTML_PERMALINK_MARK_RE.replace_all(&caps[2], "");
            let unlinked = HTML_ANCHOR_TAG_RE.replace_all(without_marks.as_ref(), "");
            format!("{}{}{}", &caps[1], unlinked, &caps[3])
        })
        .into_owned()
}

static HTML_HEADING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)(<h[1-6]\b[^>]*>)(.*?)(</h[1-6]>)").expect("valid heading regex")
});

static HTML_PERMALINK_MARK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<a\b[^>]*>\s*(?:\u{b6}|#|\u{a7}|\u{1f517})\s*</a>")
        .expect("valid permalink regex")
});

static HTML_ANCHOR_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)</?a\b[^>]*>").expect("valid anchor tag regex"));

pub fn convert_html_to_markdown(
    input_path: &str,
    output_md: &str,
    export_images: bool,
) -> Result<String, Error> {
    let raw = fs::read(input_path).map_err(|err| format!("Failed to read HTML file: {err}"))?;
    let content = String::from_utf8_lossy(&raw).into_owned();

    let mut exporter = HtmlDiskImageExporter::new(input_path, output_md, export_images);
    exporter.clear_stale();

    let (cleaned, footnote_defs) = clean_html_body(main_content(content.as_str()));
    let (pre_lifted, pre_fences) = lift_pre_blocks(cleaned.as_str());
    let (code_lifted, code_fences) = lift_all_code_blocks(pre_lifted.as_str());
    let (img_lifted, img_refs) = lift_html_disk_img_blocks(code_lifted.as_str(), &mut exporter);
    let body = html2md::parse_html(img_lifted.as_str());
    let body = restore_pre_blocks(body.as_str(), &pre_fences);
    let body = restore_codeish_runs(body.as_str(), &code_fences);
    let body = restore_img_blocks(body.as_str(), &img_refs);
    let body = append_markdown_footnotes(body.as_str(), &footnote_defs);

    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err("HTML document contained no convertible content.".into());
    }

    Ok(apply_shared_book_markdown_repairs(trimmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_sibling_image_relative_to_chapter_dir() {
        assert_eq!(
            resolve_archive_path("OEBPS", "images/gitk.png").as_deref(),
            Some("OEBPS/images/gitk.png")
        );
    }

    #[test]
    fn resolves_parent_relative_image() {
        assert_eq!(
            resolve_archive_path("OEBPS/text", "../images/fig.png").as_deref(),
            Some("OEBPS/images/fig.png")
        );
    }

    #[test]
    fn resolves_absolute_archive_path() {
        assert_eq!(
            resolve_archive_path("OEBPS/text", "/OEBPS/images/fig.png").as_deref(),
            Some("OEBPS/images/fig.png")
        );
    }

    #[test]
    fn strips_fragment_and_query() {
        assert_eq!(
            resolve_archive_path("OEBPS", "images/fig.png#anchor").as_deref(),
            Some("OEBPS/images/fig.png")
        );
    }

    #[test]
    fn decodes_percent_escaped_spaces() {
        assert_eq!(
            resolve_archive_path("OEBPS", "images/my%20fig.png").as_deref(),
            Some("OEBPS/images/my fig.png")
        );
    }

    #[test]
    fn rejects_external_and_inline_references() {
        assert_eq!(
            resolve_archive_path("OEBPS", "https://example.com/x.png"),
            None
        );
        assert_eq!(
            resolve_archive_path("OEBPS", "data:image/png;base64,AAAA"),
            None
        );
        assert_eq!(resolve_archive_path("OEBPS", "   "), None);
    }

    #[test]
    fn normalizes_dot_segments() {
        assert_eq!(normalize_archive_path("a/./b/../c/d"), "a/c/d");
        assert_eq!(
            normalize_archive_path("OEBPS//images/fig.png"),
            "OEBPS/images/fig.png"
        );
    }

    #[test]
    fn sanitizes_unsafe_asset_names() {
        assert_eq!(sanitize_asset_name("my fig (1).png"), "my_fig__1_.png");
        assert_eq!(sanitize_asset_name("cover.png"), "cover.png");
    }

    #[test]
    fn extracts_src_and_alt_attributes() {
        let tag = r#"<img src="images/gitk.png" alt="The gitk viewer."/>"#;
        assert_eq!(
            extract_attr(&HTML_ATTR_SRC_RE, tag).as_deref(),
            Some("images/gitk.png")
        );
        assert_eq!(
            extract_attr(&HTML_ATTR_ALT_RE, tag).as_deref(),
            Some("The gitk viewer.")
        );
    }

    #[test]
    fn extracts_xlink_href_from_svg_image() {
        let tag = r#"<image width="1050" height="1600" xlink:href="jacket/cover.png"/>"#;
        assert_eq!(
            extract_attr(&HTML_ATTR_HREF_RE, tag).as_deref(),
            Some("jacket/cover.png")
        );
    }

    #[test]
    fn rewrites_internal_cross_references_to_slugs() {
        let md = "See [the index](ch07-git-tools.xhtml#_the_index) and [note](#fn1).";
        let out = rewrite_internal_epub_links(md);
        assert!(
            out.contains("[the index](#_the_index)"),
            "chapter hash: {out}"
        );
        assert!(out.contains("[note](#fn1)"), "anchor kept: {out}");
    }

    #[test]
    fn keeps_external_links_and_images() {
        let md = "[docs](https://git-scm.com/docs) and ![fig](Book_assets/001_fig.png)";
        assert_eq!(
            rewrite_internal_epub_links(md),
            "[docs](https://git-scm.com/docs) and ![fig](Book_assets/001_fig.png)"
        );
    }

    #[test]
    fn unescapes_intraword_underscores_but_keeps_emphasis() {
        let md = "call test\\_store\\_response and see my\\_survey here";
        let out = unescape_intraword_underscores(md);
        assert!(
            out.contains("test_store_response"),
            "identifier unescaped: {out}"
        );
        assert!(out.contains("my_survey"), "chain unescaped: {out}");

        let emph = "this is \\_important\\_ text";
        assert_eq!(unescape_intraword_underscores(emph).trim(), emph);
    }

    #[test]
    fn intraword_underscore_unescape_skips_fences() {
        let md = "```\nlet a\\_b = 1;\n```";
        assert!(unescape_intraword_underscores(md).contains("a\\_b"));
    }

    #[test]
    fn unescapes_hash_before_nonspace_but_keeps_heading_escape() {
        let md = "use the \\#include directive and callout \\#1 here";
        let out = unescape_intraword_underscores(md);
        assert!(out.contains("#include"), "directive unescaped: {out}");
        assert!(out.contains("#1"), "callout unescaped: {out}");

        let heading = "\\# not a heading";
        assert_eq!(unescape_intraword_underscores(heading).trim(), heading);
    }

    #[test]
    fn fences_unmarked_code_run() {
        let md = "Here is an example:\n\nfunction getData() {\nconst x = fetch();\nreturn x;\n}\n\nThat was the code.";
        let out = fence_unmarked_code_runs(md);
        assert!(
            out.contains("```\nfunction getData() {"),
            "code fenced: {out}"
        );
        assert!(
            out.contains("return x;\n}\n```"),
            "closing brace inside fence: {out}"
        );
        assert!(out.contains("Here is an example:"), "prose before kept");
        assert!(out.contains("That was the code."), "prose after kept");
    }

    #[test]
    fn does_not_fence_prose_paragraph() {
        let md = "This is a normal sentence about software design.\nAnother sentence describing the architecture in detail.\nA third line of ordinary explanatory prose here.";
        let out = fence_unmarked_code_runs(md);
        assert!(!out.contains("```"), "prose must not be fenced: {out}");
    }

    #[test]
    fn unflattens_fused_inline_code_line() {
        let md = "Here is the program:\n\n`package main``import \"fmt\"``func main() {``fmt.Println(\"Hello\")``}`\n\nThat prints Hello.";
        let out = unflatten_fused_inline_code(md);
        assert!(out.contains("\npackage main\n"), "split into lines: {out}");
        assert!(out.contains("func main() {"), "line kept: {out}");
        assert!(!out.contains("``"), "fused backticks gone: {out}");
        assert!(out.contains("Here is the program:"), "prose kept: {out}");
    }

    #[test]
    fn does_not_split_inline_code_in_prose() {
        let md = "Use `Vec` and `HashMap` together for this pattern in your code.";
        let out = unflatten_fused_inline_code(md);
        assert_eq!(out.trim_end(), md, "prose with inline code untouched");
    }

    #[test]
    fn fences_blockquoted_code_run() {
        let md = "The listing shows the entity:\n\n> > public class BacklogItem extends Entity {\n> > private SprintId sprintId;\n> > public void commitTo(Sprint aSprint) {\n> > this.setSprintId(aSprint.sprintId());\n> > }\n> > }\n\nAfter the code, prose resumes.";
        let out = fence_blockquoted_code_runs(md);
        assert!(
            out.contains("```\npublic class BacklogItem extends Entity {"),
            "quoted code fenced without markers: {out}"
        );
        assert!(
            out.contains("The listing shows the entity:"),
            "prose kept: {out}"
        );
        assert!(
            out.contains("After the code, prose resumes."),
            "prose kept: {out}"
        );
        assert!(
            !out.contains("> > public class"),
            "quote markers stripped: {out}"
        );
    }

    #[test]
    fn strips_empty_target_refs_keeping_text() {
        let md = "![Organizational models]() and [[ABADI12]]() and [see Chapter 3]() but ![real](x.png) and [ok](https://e.com)";
        let out = strip_empty_target_refs(md);
        assert!(out.contains("Organizational models"), "caption kept: {out}");
        assert!(!out.contains("]()"), "empty targets removed: {out}");
        assert!(out.contains("[ABADI12]"), "citation key kept: {out}");
        assert!(out.contains("see Chapter 3"), "link label kept: {out}");
        assert!(
            out.contains("![real](x.png)"),
            "real image untouched: {out}"
        );
        assert!(
            out.contains("[ok](https://e.com)"),
            "real link untouched: {out}"
        );
    }

    #[test]
    fn strips_orphan_empty_ref() {
        let md = "It probably won't. ]() And the text continues here.";
        let out = strip_empty_target_refs(md);
        assert!(!out.contains("]()"), "orphan ref removed: {out}");
        assert!(
            out.contains("It probably won't. And the text"),
            "text kept: {out}"
        );
    }

    #[test]
    fn strips_orphan_internal_tail_and_escaped_head_tags() {
        let md = "Item 1: Consider static factory methods ](ch2.xhtml#pch2ex1)\n\nBody text. \\<link rel=\"stylesheet\" type=\"text/css\" href=\"core.css\"/\\> more text.";
        let out = strip_empty_target_refs(md);
        assert!(!out.contains("](ch2.xhtml"), "orphan tail removed: {out}");
        assert!(
            out.contains("Consider static factory methods"),
            "text kept: {out}"
        );
        assert!(
            !out.contains("stylesheet"),
            "escaped head tag removed: {out}"
        );
        assert!(out.contains("more text."), "surrounding prose kept: {out}");
    }

    #[test]
    fn keeps_taught_link_tag_with_template_syntax() {
        let md = r#"Add this to your template: \<link rel="stylesheet" href="{{ url_for('static', filename='styles.css') }}"\> and reload."#;
        let out = strip_empty_target_refs(md);
        assert!(
            out.contains("url_for"),
            "taught template link must survive: {out}"
        );
    }

    #[test]
    fn does_not_touch_array_call_in_code() {
        let fenced = "```\nhandlers[i]()\ncallbacks[0]()\n```";
        assert_eq!(
            strip_empty_target_refs(fenced).trim_end(),
            fenced,
            "fenced code must be untouched"
        );
        let inline = "Call `handlers[i]()` to dispatch the event.";
        let out = strip_empty_target_refs(inline);
        assert!(
            out.contains("`handlers[i]()`"),
            "inline code untouched: {out}"
        );
    }

    #[test]
    fn strips_pervasive_nested_blockquotes() {
        let md = "> > > > Chapter One\n> >\n> > This is the opening paragraph of the book.\n> > > It continues across several lines here.\n> > public class Foo {\n> > return bar;\n> > }";
        let out = strip_pervasive_blockquotes(md);
        assert!(!out.contains('>'), "all quote markers stripped: {out}");
        assert!(out.contains("Chapter One"), "heading text kept: {out}");
        assert!(
            out.contains("This is the opening paragraph"),
            "prose kept: {out}"
        );
        assert!(out.contains("public class Foo {"), "code kept: {out}");
    }

    #[test]
    fn keeps_sparse_real_blockquotes() {
        let md = "The author makes a key point in this paragraph of ordinary prose.\nAnother ordinary line of the running text goes here.\nA third line continues the same paragraph of prose.\n\n> This is a genuine pulled quotation.\n\nAnd the prose resumes for several more ordinary lines of text.";
        let out = strip_pervasive_blockquotes(md);
        assert_eq!(
            out.trim_end(),
            md,
            "sparse quotes must be preserved untouched"
        );
    }

    #[test]
    fn keeps_legitimate_quoted_prose() {
        let md = "> The great strength of the model is that it forms a language\n> shared by the whole team, and every change to the model\n> becomes a change to the language they all speak daily.";
        let out = fence_blockquoted_code_runs(md);
        assert_eq!(out.trim_end(), md, "quoted prose must stay a blockquote");
    }

    #[test]
    fn keeps_short_quoted_code_mention() {
        let md = "> Use `return x;` here as shown\n> const y = 1;\n> and continue reading the explanation.";
        let out = fence_blockquoted_code_runs(md);
        assert!(
            !out.contains("```"),
            "fewer than 3 code lines stays quoted: {out}"
        );
    }

    #[test]
    fn decodes_leftover_entities_in_alt_text_and_prose() {
        let md =
            "![Cover of Foo&#8217;s Book](x.png)\n\nSee &#8220;quotes&#8221; and A &amp; B here.";
        let out = decode_leftover_entities(md);
        assert!(
            out.contains("Foo\u{2019}s Book"),
            "numeric entity decoded: {out}"
        );
        assert!(
            out.contains("\u{201c}quotes\u{201d}"),
            "curly quotes decoded: {out}"
        );
        assert!(out.contains("A & B"), "named entity decoded: {out}");
    }

    #[test]
    fn leaves_unknown_named_entity_untouched() {
        let md = "the &foobar; token stays";
        assert_eq!(decode_leftover_entities(md), md);
    }

    #[test]
    fn collapses_double_spaces_in_prose_not_code() {
        let md = "The  application   for checking things.\n\n```\n    indented  code  kept;\n```";
        let out = collapse_double_spaces_in_prose(md);
        assert!(
            out.contains("The application for checking things."),
            "prose collapsed: {out}"
        );
        assert!(
            out.contains("    indented  code  kept;"),
            "code spacing kept: {out}"
        );
    }

    #[test]
    fn moves_indented_fence_markers_to_column_zero() {
        let md = "* item:\n\n  ```\n  code();\n  ```\n\nnext";
        let out = normalize_indented_fence_markers(md);
        let fence_lines: Vec<&str> = out.lines().filter(|l| l.trim() == "```").collect();
        assert_eq!(fence_lines.len(), 2);
        assert!(
            fence_lines.iter().all(|l| *l == "```"),
            "markers at col 0: {out}"
        );
        assert!(out.contains("  code();"), "code indentation kept");
    }

    #[test]
    fn straightens_curly_quotes_only_inside_fences() {
        let md = "He said \u{201c}hello\u{201d} to me.\n\n```\nString s = \u{201c}102\u{201d};\nchar c = \u{2018}x\u{2019};\n```";
        let out = straighten_quotes_in_code_fences(md);
        assert!(
            out.contains("String s = \"102\";"),
            "code quotes straightened: {out}"
        );
        assert!(
            out.contains("char c = 'x';"),
            "code single-quotes straightened: {out}"
        );
        assert!(
            out.contains("He said \u{201c}hello\u{201d} to me."),
            "prose quotes kept curly"
        );
    }

    #[test]
    fn does_not_double_fence_existing_code() {
        let md = "```\nfn main() {\n    let x = 1;\n    println!(\"{}\", x);\n}\n```";
        let out = fence_unmarked_code_runs(md);
        assert_eq!(
            out.matches("```").count(),
            2,
            "no extra fences added: {out}"
        );
    }

    #[test]
    fn requires_three_code_lines_to_fence() {
        let md = "See config.set(x); for details in the manual.";
        let out = fence_unmarked_code_runs(md);
        assert!(!out.contains("```"), "single code-ish line not fenced");
    }

    #[test]
    fn adds_space_before_glued_inline_code() {
        let md = "compiling`hello_cargo` now with `rustup` done";
        let out = space_before_inline_code(md);
        assert!(
            out.contains("compiling `hello_cargo`"),
            "glued open fixed: {out}"
        );
        assert!(
            out.contains("with `rustup`"),
            "already-spaced untouched: {out}"
        );
    }

    #[test]
    fn preserves_plural_after_inline_code() {
        let md = "one `Vec`s and many `HashMap`s here";
        let out = space_before_inline_code(md);
        assert_eq!(out.trim(), md, "plural suffix stays glued");
    }

    #[test]
    fn adds_space_after_inline_code_before_real_word() {
        let md = "the `const`keyword and the `Window`object";
        let out = space_before_inline_code(md);
        assert!(out.contains("`const` keyword"), "real word spaced: {out}");
        assert!(out.contains("`Window` object"), "real word spaced: {out}");
    }

    #[test]
    fn inline_code_spacing_skips_fenced_code() {
        let md = "```\nlet x = foo`bar`;\n```";
        let out = space_before_inline_code(md);
        assert!(out.contains("foo`bar`"), "fence content untouched: {out}");
    }

    #[test]
    fn strips_bulk_scanned_page_markers() {
        let md = "Page 0\n\nreal text one\n\nPage 1\n\nreal text two\n\nPage 2\n\nPage 3\n\nPage 4\n\nend";
        let out = strip_scanned_page_markers(md);
        assert!(
            !out.contains("Page 0"),
            "scan markers should be gone: {out}"
        );
        assert!(out.contains("real text one") && out.contains("real text two"));
        assert!(out.contains("end"));
    }

    #[test]
    fn keeps_a_lone_page_line_in_a_real_book() {
        let md = "Some chapter text.\n\nPage 1\n\nMore chapter text.";
        assert_eq!(strip_scanned_page_markers(md), md);
    }

    #[test]
    fn converts_setext_headings_to_atx() {
        let md = "Working with Creational Patterns\n==========\n\nbody\n\nSubsection\n---\n\nmore";
        let out = normalize_setext_headings_to_atx(md);
        assert!(out.contains("# Working with Creational Patterns"));
        assert!(out.contains("## Subsection"));
        assert!(!out.contains("=========="));
    }

    #[test]
    fn leaves_setext_rules_inside_code_fences_alone() {
        let md = "```\nheader\n======\n```";
        assert_eq!(
            normalize_setext_headings_to_atx(md),
            "```\nheader\n======\n```\n"
        );
    }

    #[test]
    fn does_not_treat_table_or_list_lines_as_setext_titles() {
        let md = "| cell |\n---\n";
        let out = normalize_setext_headings_to_atx(md);
        assert!(!out.contains("## | cell |"));
    }

    #[test]
    fn detects_html_by_extension_and_content() {
        assert!(file_looks_like_html("doc.html"));
        assert!(file_looks_like_html("doc.HTM"));
        assert!(!file_looks_like_html("doc.pdf"));
    }

    #[test]
    fn lifts_code_class_tables_into_fences() {
        let html = r#"<table class="processedcode"><tr><td> </td><td>INSERT INTO Products</td></tr><tr><td> </td><td>VALUES (DEFAULT, 'x', 12);</td></tr></table>"#;
        let (rewritten, fences) = lift_code_tables(html, 0);
        assert_eq!(fences.len(), 1);
        assert!(fences[0].contains("```"));
        assert!(fences[0].contains("INSERT INTO Products"));
        assert!(fences[0].contains("VALUES (DEFAULT, 'x', 12);"));
        assert!(rewritten.contains("OXIMDCODERUN0X"));
    }

    #[test]
    fn code_table_and_para_run_placeholders_do_not_collide() {
        let html = concat!(
            r#"<table class="processedcode"><tr><td>SELECT 1;</td></tr></table>"#,
            r#"<p class="Consolas-10">let x = 1;</p><p class="Consolas-10">let y = 2;</p>"#,
        );
        let (_, fences) = lift_all_code_blocks(html);
        assert_eq!(fences.len(), 2);
        assert!(fences[0].contains("SELECT 1;"));
        assert!(fences[1].contains("let x = 1;"));
    }

    #[test]
    fn fences_monospace_paragraph_runs_as_code() {
        let html = r#"<p class="Consolas-10">package main</p><p class="Consolas-10">import "fmt"</p><p class="Consolas-10">func main() {}</p>"#;
        let (_, fences) = lift_codeish_paragraph_runs(html, 0);
        assert_eq!(fences.len(), 1);
        assert!(fences[0].contains("```"));
        assert!(fences[0].contains("package main"));
        assert!(fences[0].contains("func main() {}"));
    }

    #[test]
    fn segmentation_keeps_prose_out_of_code_fences() {
        let lines = vec![
            "go version".to_string(),
            "The output depends on the version you install and will look as follows.".to_string(),
            "go version go1.22.1".to_string(),
            "some command %".to_string(),
        ];
        let out = segment_codeish_run(&lines);
        assert!(out.contains("The output depends on"));
        let prose_pos = out.find("The output depends on").unwrap();
        let before = &out[..prose_pos];
        let fence_count_before = before.matches("```").count();
        assert_eq!(
            fence_count_before % 2,
            0,
            "prose must sit outside a fence: {out}"
        );
    }

    #[test]
    fn does_not_fence_pure_prose_run() {
        let html = r#"<p class="body-code-note">This is a full sentence of explanatory prose.</p><p class="body-code-note">And another complete sentence of prose here.</p>"#;
        let (_, fences) = lift_codeish_paragraph_runs(html, 0);
        assert!(fences.is_empty(), "prose-only run must not be fenced");
    }

    #[test]
    fn strips_leaked_html_tags_outside_fences_only() {
        let md = "\\<p class=\"x\"\\>SELECT DISTINCT\\</p\\> in MySQL\n\n```\nvec<T> and a<b\n```";
        let out = strip_leaked_html_tags(md);
        assert!(out.contains("SELECT DISTINCT in MySQL"), "text kept: {out}");
        assert!(!out.contains("class="), "leaked tag removed: {out}");
        assert!(
            out.contains("vec<T> and a<b"),
            "code fence untouched: {out}"
        );
    }

    #[test]
    fn leaked_tag_strip_keeps_inline_code_angle_brackets() {
        let md = "Use the type `Vec<u8>` and compare a < b here.";
        assert_eq!(strip_leaked_html_tags(md).trim(), md);
    }

    #[test]
    fn chapter_already_headed_detects_atx_and_setext() {
        assert!(chapter_already_headed("# Chapter 1\n\nbody"));
        assert!(chapter_already_headed(
            "Chapter 2. B-Tree Basics\n==========\n\nbody"
        ));
        assert!(chapter_already_headed(
            "intro line\n\nChapter 2\n---\n\nbody"
        ));
        assert!(!chapter_already_headed(
            "Some body paragraph of prose text here."
        ));
        assert!(!chapter_already_headed(
            "prose line\n\nanother prose line\n\nmore prose"
        ));
        assert!(!chapter_already_headed(""));
    }

    #[test]
    fn normalize_archive_path_strips_fragment() {
        assert_eq!(
            normalize_archive_path("OEBPS/ch1.html#sec2"),
            "OEBPS/ch1.html"
        );
    }

    #[test]
    fn converts_standalone_html_file() {
        let dir = std::env::temp_dir().join(format!("tp_html_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let html = dir.join("page.html");
        fs::write(
            &html,
            "<html><head><title>Ignore</title></head><body><h1>Hello</h1><p>Body with <code>x</code>.</p><pre><code>fn a(){}</code></pre></body></html>",
        )
        .unwrap();
        let out = dir.join("page.md");
        let md =
            convert_html_to_markdown(html.to_str().unwrap(), out.to_str().unwrap(), false).unwrap();
        assert!(md.contains("# Hello"));
        assert!(md.contains("`x`"));
        assert!(md.contains("```"));
        assert!(!md.contains("Ignore"));
        let _ = fs::remove_dir_all(&dir);
    }

    fn convert_html_source(name: &str, html: &str) -> String {
        let dir = std::env::temp_dir().join(format!("tp_{name}_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let input = dir.join("page.html");
        fs::write(&input, html).unwrap();
        let md = convert_html_to_markdown(
            input.to_str().unwrap(),
            dir.join("page.md").to_str().unwrap(),
            false,
        )
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        md
    }

    #[test]
    fn html_footnotes_become_markdown_footnotes_and_anchors_survive() {
        let md = convert_html_source(
            "footnotes",
            r##"<html><body>
<p>The claim needs support<a data-type="noteref" href="#n1">1</a>, see the <a href="#sec">next section</a>.</p>
<h2 id="sec">Next</h2><p>More text.</p>
<aside data-type="footnote" id="n1"><p>Footnote body one.</p></aside>
</body></html>"##,
        );
        assert!(md.contains("support[^fn1]"), "{md}");
        assert!(md.contains("[^fn1]: Footnote body one."), "{md}");
        assert!(md.contains("[next section](#sec)"), "{md}");
    }

    #[test]
    fn a_web_page_keeps_its_main_content_with_plain_headings() {
        let md = convert_html_source(
            "landmarks",
            r##"<html><body>
<nav><h2>Keyboard shortcuts</h2><ul><li><a href="/a">Home</a></li></ul></nav>
<div class="body" role="main"><div class="section">
<h1>Classes<a class="headerlink" href="#classes">¶</a></h1>
<h2 id="scopes"><a class="header" href="#scopes">Scopes and Namespaces</a></h2>
<p>A namespace maps names to objects.</p>
</div></div>
<footer><p>Copyright notice</p></footer>
</body></html>"##,
        );
        assert!(md.contains("# Classes\n"), "{md}");
        assert!(md.contains("## Scopes and Namespaces\n"), "{md}");
        assert!(md.contains("A namespace maps names to objects."), "{md}");
        assert!(!md.contains("Keyboard shortcuts"), "{md}");
        assert!(!md.contains("Copyright notice"), "{md}");
    }

    #[test]
    fn html_code_image_links_are_dropped_and_listings_kept() {
        let md = convert_html_source(
            "codeish",
            r##"<html><body>
<p>Hello world, the program below prints a greeting.</p>
<p class="codelink"><a href="images/listing.png">Click here to view code image</a></p>
<pre><code>fn main() {
    println!("hi");
}</code></pre>
</body></html>"##,
        );
        assert!(md.contains("Hello world"), "{md}");
        assert!(md.contains("    println!(\"hi\");"), "{md}");
        assert!(
            !md.to_ascii_lowercase()
                .contains("click here to view code image"),
            "{md}"
        );
    }

    #[test]
    fn a_listing_laid_out_in_a_table_stays_a_plain_listing() {
        let md = convert_html_source(
            "layout_table",
            r##"<html><body>
<p>Call the method:</p>
<table><tr><td><pre>perim := Path{
    {1, 1},
}
fmt.Println(perim.Distance())</pre></td><td><img src="callout.png" alt=""/></td></tr></table>
<p><a id="x1">In the call above</a> the compiler picks the method.</p>
<h2><a id="x2"/>Method Values</h2><p>See <a href="#x2">method values</a>.</p>
<h4 id="s5"><a id="page_16"/>Moving the Amount</h4><p>Next step.</p>
<p class="programlisting">first();</p><h4>Rental</h4><p>The rental class.</p>
<p class="programlisting">second();</p><p class="programlisting">third();</p>
<table><tr><th>Kind</th><th>Size</th></tr><tr><td>int</td><td>8</td></tr></table>
</body></html>"##,
        );
        assert!(
            md.contains(
                "```
perim := Path{
    {1, 1},
}"
            ),
            "{md}"
        );
        assert!(!md.contains("|```"), "{md}");
        assert!(md.contains("In the call above the compiler"), "{md}");
        assert!(md.contains("## Method Values"), "{md}");
        assert!(md.contains("#### Moving the Amount"), "{md}");
        assert!(md.contains("#### Rental"), "{md}");
        assert!(md.contains("The rental class."), "{md}");
        assert!(md.contains("[method values](#x2)"), "{md}");
        assert!(md.contains("| Kind | Size |"), "{md}");
    }

    fn write_epub(path: &Path, chapters: &[(&str, &str)]) {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file("mimetype", stored).unwrap();
        zip.write_all(b"application/epub+zip").unwrap();
        zip.start_file("META-INF/container.xml", stored).unwrap();
        zip.write_all(br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#).unwrap();
        let manifest: String = (0..chapters.len())
            .map(|i| {
                format!(r#"<item id="c{i}" href="c{i}.xhtml" media-type="application/xhtml+xml"/>"#)
            })
            .collect();
        let spine: String = (0..chapters.len())
            .map(|i| format!(r#"<itemref idref="c{i}"/>"#))
            .collect();
        zip.start_file("OEBPS/content.opf", stored).unwrap();
        write!(zip, r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">sample</dc:identifier><dc:title>Sample Book</dc:title><dc:language>en</dc:language></metadata><manifest>{manifest}</manifest><spine>{spine}</spine></package>"#).unwrap();
        for (i, (title, body)) in chapters.iter().enumerate() {
            zip.start_file(format!("OEBPS/c{i}.xhtml"), stored).unwrap();
            write!(zip, r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head><body><h1>{title}</h1>{body}</body></html>"#).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn epub_chapters_convert_in_spine_order_with_their_structure() {
        let dir = std::env::temp_dir().join(format!("tp_epub_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let book = dir.join("sample.epub");
        write_epub(
            &book,
            &[
                (
                    "Chapter One",
                    "<p>Opening words.</p><ul><li>first point</li><li>second point</li></ul>",
                ),
                (
                    "Chapter Two",
                    "<p>Use <code>cargo build</code> here.</p><pre><code>let x = 1;\nlet y = 2;</code></pre><table><tr><th>Name</th><th>Qty</th></tr><tr><td>Apple</td><td>3</td></tr></table>",
                ),
            ],
        );
        let md = convert_epub_to_markdown(
            book.to_str().unwrap(),
            dir.join("sample.md").to_str().unwrap(),
            false,
        )
        .unwrap();
        let _ = fs::remove_dir_all(&dir);
        let one = md.find("# Chapter One").expect(&md);
        let two = md.find("# Chapter Two").expect(&md);
        assert!(one < two, "{md}");
        assert!(
            !md.contains(
                "Chapter One

# Chapter One"
            ),
            "{md}"
        );
        assert!(md.contains("- first point"), "{md}");
        assert!(md.contains("`cargo build`"), "{md}");
        assert!(md.contains("let x = 1;\nlet y = 2;"), "{md}");
        assert!(
            md.contains(
                "| Name | Qty |
| --- | --- |
| Apple | 3 |"
            ),
            "{md}"
        );
    }
}

#[cfg(test)]
mod quoted_listing_tests {
    use super::apply_shared_book_markdown_repairs;

    #[test]
    fn a_listing_inside_a_blockquote_is_left_untouched() {
        let md = "> Note:
>
> ```
const items = [];
 /*
 * Collect every row.
 */
```

* a real bullet
";
        let out = apply_shared_book_markdown_repairs(md);
        assert!(out.contains("const items = [];"), "{out}");
        assert!(out.contains(" * Collect every row."), "{out}");
        assert!(out.contains("- a real bullet"), "{out}");
    }
}

#[cfg(test)]
mod citation_and_emphasis_tests {
    use super::{space_before_inline_emphasis, strip_empty_target_refs};

    #[test]
    fn bare_empty_citation_brackets_are_dropped() {
        let md = "AWS Aurora [], Azure SQL DB and Figure 5-3 []. Reads[]\n";
        let out = strip_empty_target_refs(md);
        assert!(!out.contains("[]"), "empty citations dropped: {out}");
        assert!(out.contains("AWS Aurora,"), "prose kept: {out}");
        assert!(out.contains("Figure 5-3."), "sentence kept: {out}");
    }

    #[test]
    fn go_slice_types_survive_the_empty_bracket_rule() {
        let md = "A []byte is a slice; []int and []string too.\n";
        let out = strip_empty_target_refs(md);
        assert!(out.contains("[]byte"), "slice type kept: {out}");
        assert!(out.contains("[]int"), "slice type kept: {out}");
    }

    #[test]
    fn emphasis_glued_to_the_previous_word_regains_its_space() {
        let md = "this type of use, known as*product analytics* or other\n";
        let out = space_before_inline_emphasis(md);
        assert!(
            out.contains("known as *product analytics*"),
            "space restored: {out}"
        );
    }

    #[test]
    fn arithmetic_and_code_are_not_treated_as_emphasis() {
        let arith = space_before_inline_emphasis("the area is 2*3*4 units\n");
        assert!(arith.contains("2*3*4"), "arithmetic untouched: {arith}");
        let code = space_before_inline_emphasis("call `a*b*c` here\n");
        assert!(code.contains("`a*b*c`"), "inline code untouched: {code}");
    }
}
