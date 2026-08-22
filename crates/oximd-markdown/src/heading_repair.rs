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

pub(crate) fn merge_adjacent_markdown_heading_label_runs(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::with_capacity(lines.len());
    let mut index = 0usize;
    let mut fences = CodeFences::default();
    let mut changed = false;

    while index < lines.len() {
        if fences.classify(lines[index]).is_code() {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        }
        let trimmed = lines[index].trim();

        let Some((level, body)) = parse_markdown_heading_line(trimmed) else {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        };

        let mut next_index = index + 1;
        while next_index < lines.len() && lines[next_index].trim().is_empty() {
            next_index += 1;
        }

        let Some(next_line) = lines.get(next_index).map(|line| line.trim()) else {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        };
        let Some((next_level, next_body)) = parse_markdown_heading_line(next_line) else {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        };
        if next_level != level {
            out.push(lines[index].to_string());
            index += 1;
            continue;
        }

        let first = normalize_heading_markdown(body);
        let second = normalize_heading_markdown(next_body);
        if should_merge_adjacent_heading_label_run(first.as_str(), second.as_str()) {
            out.push(format!(
                "{} {}",
                "#".repeat(level),
                normalize_heading_markdown(&format!("{first} {second}"))
            ));
            changed = true;
            index = next_index + 1;
            continue;
        }

        out.push(lines[index].to_string());
        index += 1;
    }

    if changed {
        collapse_markdown_blank_runs(&out.join("\n"))
    } else {
        text.to_string()
    }
}

fn should_merge_adjacent_heading_label_run(first: &str, second: &str) -> bool {
    let first_numbered = looks_numbered_heading(first) || looks_loose_numbered_heading(first);
    let second_numbered = looks_numbered_heading(second) || looks_loose_numbered_heading(second);

    !first_numbered && second_numbered && looks_short_heading_label(first)
}

fn looks_short_heading_label(text: &str) -> bool {
    let words = text.split_whitespace().count();
    if words == 0 || words > 4 || text.chars().count() > 56 {
        return false;
    }
    let mut letters = text.chars().filter(|ch| ch.is_alphabetic()).peekable();
    letters.peek().is_some() && letters.all(char::is_uppercase)
}

pub(crate) fn promote_bold_heading_leads(text: &str) -> String {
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
        let numbered = looks_numbered_heading(normalized_title.as_str())
            || looks_loose_numbered_heading(normalized_title.as_str());
        if !rest_starts_a_sentence && !numbered {
            out.push(raw_line.to_string());
            continue;
        }

        if !is_promotable_bold_heading(normalized_title.as_str()) {
            out.push(raw_line.to_string());
            continue;
        }

        let level = inferred_markdown_heading_level(normalized_title.as_str());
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
