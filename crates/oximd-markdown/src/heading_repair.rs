use super::{
    CodeFences, collapse_markdown_blank_runs, inferred_markdown_heading_level,
    is_promotable_bold_heading, looks_loose_numbered_heading, looks_numbered_heading,
    normalize_heading_markdown, parse_markdown_heading_line, split_leading_bold_heading,
};

pub(crate) fn normalize_markdown_heading_lines(text: &str) -> String {
    let mut changed = false;
    let mut fences = CodeFences::default();
    let lines = text
        .lines()
        .map(|line| {
            if fences.classify(line).is_code() {
                return line.to_string();
            }
            let trimmed = line.trim();

            let Some((level, body)) = parse_markdown_heading_line(trimmed) else {
                return line.to_string();
            };
            let heading = normalize_heading_markdown(body);
            let normalized = if heading.is_empty() {
                String::new()
            } else {
                format!("{} {}", "#".repeat(level), heading)
            };
            if normalized != trimmed {
                changed = true;
            }
            normalized
        })
        .collect::<Vec<_>>();

    if changed {
        lines.join("\n")
    } else {
        text.to_string()
    }
}

fn is_numbered(title: &str) -> bool {
    looks_numbered_heading(title) || looks_loose_numbered_heading(title)
}

fn step_of_numbered_headings(text: &str) -> usize {
    let mut found = [0usize; 6];
    for (level, title) in text.lines().filter_map(parse_markdown_heading_line) {
        let own_level = inferred_markdown_heading_level(title);
        if own_level < 3 && level >= own_level && is_numbered(title) {
            found[level - own_level] += 1;
        }
    }
    (0..found.len())
        .rev()
        .max_by_key(|&step| found[step])
        .unwrap_or(0)
}

pub(crate) fn promote_bold_heading_leads(text: &str) -> String {
    let step = step_of_numbered_headings(text);
    let mut out: Vec<String> = Vec::new();

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        let Some((title, rest)) = split_leading_bold_heading(trimmed) else {
            out.push(raw_line.to_string());
            continue;
        };
        let normalized_title = normalize_heading_markdown(&title);
        let rest_starts_a_sentence = rest
            .chars()
            .find(|ch| ch.is_alphabetic())
            .is_none_or(char::is_uppercase);
        if !rest_starts_a_sentence && !is_numbered(normalized_title.as_str()) {
            out.push(raw_line.to_string());
            continue;
        }

        if !is_promotable_bold_heading(normalized_title.as_str()) {
            out.push(raw_line.to_string());
            continue;
        }

        let level = (inferred_markdown_heading_level(normalized_title.as_str()) + step).min(6);
        out.push(format!("{} {}", "#".repeat(level), normalized_title));
        out.push(String::new());

        let rest = rest.trim();
        if !rest.is_empty() {
            out.push(rest.to_string());
            out.push(String::new());
        }
    }

    collapse_markdown_blank_runs(&out.join("\n"))
}
