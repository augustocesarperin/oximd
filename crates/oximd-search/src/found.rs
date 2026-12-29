use std::path::Path;

use crate::quotes::Checked;
use crate::search::{Findings, Hit};
use crate::skill::{Skill, count_of};

#[derive(Debug, Clone, Copy)]
pub struct Guide {
    pub to_read: &'static str,
    pub to_convert: &'static str,
}

pub(super) fn told(findings: &Findings, path: &Path, not_converted: usize, guide: Guide) -> String {
    let is_a_folder = path.is_dir();
    let mut answer = vec![summary_of(findings, path, not_converted, guide)];
    let hits = findings.hits.iter().zip(1..);
    answer.extend(hits.map(|(hit, number)| {
        let document = is_a_folder.then(|| format!("{}, ", path.join(&hit.name).display()));
        format!("{number}. {}{}", document.unwrap_or_default(), place(hit))
    }));
    answer.join("\n\n")
}

fn summary_of(findings: &Findings, path: &Path, not_converted: usize, guide: Guide) -> String {
    let where_to = path.display();
    let mut summary = if findings.hits.is_empty() {
        format!("Nothing found in {where_to}.")
    } else {
        format!("Best places in {where_to}. {}", guide.to_read)
    };
    if !findings.nowhere.is_empty() {
        let words = findings.nowhere.join(", ");
        summary.push_str(&format!(" Found nowhere: {words}."));
    }
    summary.push_str(&note_of_the_not_converted(not_converted, guide));
    summary
}

fn note_of_the_not_converted(count: usize, guide: Guide) -> String {
    if count == 0 {
        return String::new();
    }
    let how = guide.to_convert;
    let which = match count {
        1 => "it: 1 document".to_owned(),
        _ => format!("them: {count} documents"),
    };
    format!(" Not searched, for want of Markdown beside {which}; {how}")
}

fn place(hit: &Hit) -> String {
    let page = hit
        .page
        .map_or_else(String::new, |page| format!("Page {page}: "));
    let pictures = match hit.pictures {
        0 => String::new(),
        1 => ", 1 picture".to_owned(),
        count => format!(", {count} pictures"),
    };
    format!(
        "line {}: {} ({} tokens{pictures})\n{page}{}",
        hit.line, hit.titles, hit.tokens, hit.passage
    )
}

pub(super) fn told_of_quote(
    checked: &[Option<Checked>],
    quote: &str,
    path: &Path,
    not_converted: usize,
    guide: Guide,
) -> String {
    let plain = |text: &str| {
        let text = text.replace(['*', '`', '\\'], "");
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let quote = plain(quote);
    let told = |checked: &Option<Checked>| {
        let Some(it) = checked else {
            let note = note_of_the_not_converted(not_converted, guide);
            return format!("Not in {}, nor anything near it.{note}", path.display());
        };
        let document = if path.is_dir() {
            path.join(&it.name)
        } else {
            path.to_path_buf()
        };
        let page = it
            .page
            .map_or_else(String::new, |page| format!(", page {page}"));
        let place = format!(
            "{}, line {}{page}: {}",
            document.display(),
            it.line,
            it.titles
        );
        let as_it_stands = &it.as_it_stands;
        if !it.is_word_for_word {
            format!("Not word for word. The nearest is in {place}\n{as_it_stands}")
        } else if quote.contains(&plain(as_it_stands)) {
            format!("Word for word in {place}")
        } else {
            format!("Word for word in {place}\nAs it stands: {as_it_stands}")
        }
    };
    match checked {
        [] => "The quote has no words to look for.".to_owned(),
        [only] => told(only),
        pieces => {
            let pieces = pieces.iter().zip(1..);
            let told: Vec<String> = pieces
                .map(|(piece, number)| format!("{number}. {}", told(piece)))
                .collect();
            told.join("\n\n")
        }
    }
}

pub(super) fn told_of_skill(
    skill: &Skill,
    library: &Path,
    folder: &Path,
    not_converted: usize,
    guide: Guide,
) -> String {
    let note = note_of_the_not_converted(not_converted, guide);
    if skill.texts == 0 {
        return format!(
            "No Markdown to make a skill of in {}.{note}",
            library.display()
        );
    }
    let count = count_of(skill.texts);
    let file = folder.join("SKILL.md");
    format!("Wrote {}, a skill for {count}.{note}", file.display())
}
