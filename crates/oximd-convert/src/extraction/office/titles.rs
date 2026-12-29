use std::cmp::Ordering;
use std::collections::HashMap;

use oximd_markdown::may_be_a_title;

use super::flow::{Item, LabelKind, Paragraph, Role};

const LARGER: f32 = 1.15;
const MOST_IN_A_ROW: usize = 3;
const DEEPEST_LEVEL: usize = 6;
const DEPTH_WITHOUT_A_NUMBER: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
struct Rank {
    smallness: f32,
    depth: usize,
}

/// Many documents set their titles by hand, in bold or in larger letters, without a heading style.
pub(super) fn find(items: &mut [Item]) {
    let is_styled = |item: &Item| {
        let paragraph = paragraph_of(item);
        paragraph.is_some_and(|paragraph| matches!(paragraph.role, Role::Heading(_)))
    };
    let places = items.iter().enumerate();
    let styled = places.filter(|(_, item)| is_styled(item));
    let styled: Vec<usize> = styled.map(|(at, _)| at).collect();
    match styled[..] {
        [] => set_levels(items, &set_by_hand(items)),
        [once] => find_beside(items, once),
        _ => find_the_name_of_the_document(items),
    }
}

/// A heading style used only once says little, for the other titles may be set by hand.
fn find_beside(items: &mut [Item], once: usize) {
    let role = set_role(items, once, Role::Text);
    let titles = set_by_hand(items);
    let places = || titles.iter().map(|&(at, _)| at);
    let Some(first) = places().find(|&at| at != once) else {
        set_role(items, once, role);
        return find_the_name_of_the_document(items);
    };
    if once < first && !places().any(|at| at == once) {
        set_role(items, once, Role::Title);
    }
    set_levels(items, &titles);
}

fn set_role(items: &mut [Item], at: usize, role: Role) -> Role {
    match &mut items[at] {
        Item::Paragraph(paragraph) => std::mem::replace(&mut paragraph.role, role),
        Item::Block(_) => role,
    }
}

fn set_by_hand(items: &[Item]) -> Vec<(usize, Rank)> {
    let body = usual_size(items);
    let mut titles: Vec<(usize, Rank)> = Vec::new();
    let mut waiting: Vec<(usize, Rank)> = Vec::new();
    let mut texts = 0;
    for (at, item) in items.iter().enumerate() {
        let paragraph = paragraph_of(item);
        if matches!(item, Item::Paragraph(_)) && paragraph.is_none() {
            continue;
        }
        if let Some(rank) = paragraph.and_then(|paragraph| rank_of(paragraph, body)) {
            waiting.push((at, rank));
            continue;
        }
        texts += 1;
        for same in waiting.chunk_by(|a, b| a.1 == b.1) {
            if same.len() <= MOST_IN_A_ROW {
                titles.extend(same);
            }
        }
        waiting.clear();
    }
    if titles.len() > texts {
        titles.clear();
    }
    titles
}

fn set_levels(items: &mut [Item], titles: &[(usize, Rank)]) {
    let mut ranks: Vec<Rank> = titles.iter().map(|&(_, rank)| rank).collect();
    ranks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    ranks.dedup();
    let has_title = items
        .iter()
        .filter_map(paragraph_of)
        .any(|paragraph| paragraph.role == Role::Title);
    for &(at, rank) in titles {
        let above = ranks.iter().take_while(|known| **known != rank).count();
        let level = above + 1 + usize::from(has_title);
        set_role(items, at, Role::Heading(level.min(DEEPEST_LEVEL)));
    }
}

fn find_the_name_of_the_document(items: &mut [Item]) {
    let body = usual_size(items);
    let paragraphs = || {
        let numbered = items.iter().enumerate();
        numbered.filter_map(|(at, item)| Some((at, paragraph_of(item)?)))
    };
    let largest = paragraphs().map(|(_, paragraph)| paragraph.size);
    let largest = largest.fold(body * LARGER, f32::max);
    let mut largest_ones = paragraphs().filter(|(_, paragraph)| paragraph.size == largest);
    let (Some((name, paragraph)), None) = (largest_ones.next(), largest_ones.next()) else {
        return;
    };
    let mut above = paragraphs().take_while(|&(at, _)| at < name);
    let is_the_name =
        rank_of(paragraph, body).is_some() && above.all(|(_, above)| above.role == Role::Text);
    if is_the_name {
        set_role(items, name, Role::Title);
    }
}

pub(super) fn heads(paragraph: &Paragraph, largest_below: f32) -> bool {
    paragraph.size >= largest_below && rank_of(paragraph, largest_below).is_some()
}

fn paragraph_of(item: &Item) -> Option<&Paragraph> {
    match item {
        Item::Paragraph(paragraph) if !paragraph.text.is_blank() => Some(paragraph),
        _ => None,
    }
}

fn usual_size(items: &[Item]) -> f32 {
    let mut letters: HashMap<u32, usize> = HashMap::new();
    for paragraph in items.iter().filter_map(paragraph_of) {
        *letters.entry(paragraph.size.to_bits()).or_default() +=
            paragraph.text.plain().chars().count();
    }
    let most = letters
        .into_iter()
        .max_by_key(|&(size, letters)| (letters, size));
    most.map_or(0.0, |(size, _)| f32::from_bits(size))
}

fn rank_of(paragraph: &Paragraph, body: f32) -> Option<Rank> {
    let stands_out = paragraph.is_bold || paragraph.size >= body * LARGER;
    if paragraph.role != Role::Text || !stands_out || !paragraph.text.is_text_only() {
        return None;
    }
    let text = paragraph.text.plain();
    let text = text.trim();
    let (typed, name) = split_number(text);
    let depth = match &paragraph.label {
        None => typed,
        Some(label) => match label.kind {
            LabelKind::Number(_) | LabelKind::Address => split_number(&label.text).0.max(1),
            LabelKind::Bullet | LabelKind::Letter => return None,
        },
    };
    let has_letters = name.chars().filter(|ch| ch.is_alphabetic()).count() > 1;
    let is_a_remark = name.starts_with('(') && name.ends_with(')');
    if !has_letters || is_a_remark || name.ends_with(':') || !may_be_a_title(name) {
        return None;
    }
    let is_in_capitals = !name.contains(char::is_lowercase);
    let depth = match depth {
        0 if is_in_capitals => 1,
        0 => DEPTH_WITHOUT_A_NUMBER,
        depth => depth,
    };
    Some(Rank {
        smallness: -paragraph.size,
        depth,
    })
}

/// The depth of the number a title begins with, as 2 in "3.1 Scope", and the title after it.
fn split_number(text: &str) -> (usize, &str) {
    let name = text.trim_start_matches(|ch: char| ch.is_ascii_digit() || ch == '.');
    let number = &text[..text.len() - name.len()];
    let name = name.trim_start_matches([')', '-', '–', '—']);
    let depth = number.split('.').filter(|part| !part.is_empty()).count();
    let is_a_number = number.starts_with(|ch: char| ch.is_ascii_digit())
        && (name.is_empty() || name.starts_with(char::is_whitespace));
    if is_a_number {
        (depth, name.trim_start())
    } else {
        (0, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::office::text::Look;

    const SENTENCE: &str = "This is a sentence that says something about the matter at hand.";

    fn set(size: f32, is_bold: bool, text: &str) -> Item {
        let mut paragraph = Paragraph {
            size,
            is_bold,
            ..Paragraph::default()
        };
        paragraph.text.push(text, Look::default(), None);
        Item::Paragraph(paragraph)
    }

    fn styled(size: f32, text: &str) -> Item {
        let mut items = [set(size, false, text)];
        set_role(&mut items, 0, Role::Heading(1));
        let [heading] = items;
        heading
    }

    fn roles(mut items: Vec<Item>) -> Vec<Role> {
        find(&mut items);
        let roles = items.iter().filter_map(paragraph_of);
        roles.map(|paragraph| paragraph.role).collect()
    }

    #[test]
    fn titles_set_by_hand_take_their_level_from_size_and_number() {
        let found = roles(vec![
            set(32.0, true, "Annual report"),
            set(22.0, false, SENTENCE),
            set(22.0, true, "1. Scope"),
            set(22.0, true, "1.1 What is covered"),
            set(22.0, false, SENTENCE),
            set(22.0, true, "2. Results"),
            set(22.0, false, SENTENCE),
            set(22.0, true, "Name of the applicant:"),
            set(22.0, false, SENTENCE),
            set(22.0, true, "(Name of the applicant)"),
            set(22.0, false, SENTENCE),
        ]);
        let expected = [
            Role::Heading(1),
            Role::Text,
            Role::Heading(2),
            Role::Heading(3),
            Role::Text,
            Role::Heading(2),
            Role::Text,
            Role::Text,
            Role::Text,
            Role::Text,
            Role::Text,
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn bold_lines_one_after_the_other_or_everywhere_are_not_titles() {
        let mut list: Vec<Item> = ["One name", "Two names", "Three names", "Four names"]
            .map(|name| set(22.0, true, name))
            .into();
        list.push(set(22.0, false, SENTENCE));
        assert!(roles(list).iter().all(|role| *role == Role::Text));
        let signed = vec![set(22.0, false, SENTENCE), set(22.0, true, "Ana Souza")];
        assert_eq!(roles(signed), [Role::Text, Role::Text]);
        let shouted = vec![set(22.0, true, SENTENCE), set(22.0, true, SENTENCE)];
        assert_eq!(roles(shouted), [Role::Text, Role::Text]);
    }

    #[test]
    fn a_document_with_heading_styles_keeps_them_and_only_its_name_is_looked_for() {
        let items = vec![
            styled(28.0, "Scope"),
            set(22.0, true, "Bold line"),
            set(22.0, false, SENTENCE),
            styled(28.0, "Results"),
            set(22.0, false, SENTENCE),
            set(40.0, true, "Large line"),
        ];
        let (text, heading) = (Role::Text, Role::Heading(1));
        assert_eq!(roles(items), [heading, text, text, heading, text, text]);
        let named = vec![
            set(22.0, false, "Department of works"),
            set(40.0, false, "Annual report"),
            styled(28.0, "Scope"),
            set(22.0, false, SENTENCE),
            styled(28.0, "Results"),
        ];
        let found = [text, Role::Title, heading, text, heading];
        assert_eq!(roles(named), found);
    }

    #[test]
    fn a_heading_style_used_once_does_not_hide_the_titles_set_by_hand() {
        let (text, heading) = (Role::Text, Role::Heading(1));
        let among_them = vec![
            set(22.0, true, "1. Scope"),
            set(22.0, false, SENTENCE),
            styled(22.0, "Number of each type:"),
            set(22.0, false, SENTENCE),
            set(22.0, true, "2. Results"),
            set(22.0, false, SENTENCE),
        ];
        let found = [heading, text, text, text, heading, text];
        assert_eq!(roles(among_them), found);
        let above_them = vec![
            styled(22.0, "Annual report"),
            set(22.0, false, SENTENCE),
            set(22.0, true, "Scope"),
            set(22.0, false, SENTENCE),
        ];
        let found = [Role::Title, text, Role::Heading(2), text];
        assert_eq!(roles(above_them), found);
        let alone = vec![styled(22.0, "Scope"), set(22.0, false, SENTENCE)];
        assert_eq!(roles(alone), [heading, text]);
    }

    #[test]
    fn a_number_is_parted_from_the_name_of_the_title() {
        assert_eq!(split_number("3.1 Scope"), (2, "Scope"));
        assert_eq!(split_number("4) Scope"), (1, "Scope"));
        assert_eq!(split_number("1.1.1."), (3, ""));
        assert_eq!(split_number("2024budget"), (0, "2024budget"));
        assert_eq!(split_number("...and more"), (0, "...and more"));
    }
}
