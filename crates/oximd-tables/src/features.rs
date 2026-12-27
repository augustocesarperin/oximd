use oximd_core::Bbox;

use crate::{Rule, Sheet};

pub(crate) const FEATURES: usize = 26;
pub(crate) const LETTER_GROUPS: usize = 4096;
const MAX_GROUPS_OF_A_TEXT: usize = 64;
const PIXELS_PER_POINT: f64 = 200.0 / 72.0;
const NEAR_AND_FAR: [f64; 2] = [0.8, 2.0];
const MIN_RULE_SHARE: f64 = 1.0 / 40.0;

pub(crate) fn of_sheet(sheet: &Sheet) -> Vec<[f32; FEATURES]> {
    let mut heights: Vec<f64> = sheet.texts.iter().map(|text| height(text.bbox)).collect();
    heights.sort_by(f64::total_cmp);
    let usual_height = match heights.len() {
        0 => 1.0,
        count if count % 2 == 1 => heights[count / 2],
        count => (heights[count / 2 - 1] + heights[count / 2]) / 2.0,
    };
    let long = |rules: &[Rule], side: f64| -> Vec<Rule> {
        let kept = rules
            .iter()
            .filter(|rule| rule.end - rule.start >= side * MIN_RULE_SHARE);
        kept.copied().collect()
    };
    let across = long(&sheet.across, sheet.width);
    let down = long(&sheet.down, sheet.height);
    sheet
        .texts
        .iter()
        .map(|text| {
            let mut told = [0.0; FEATURES];
            told[..18].copy_from_slice(&place_and_writing(
                text.bbox,
                &text.text,
                (sheet.width, sheet.height),
                usual_height,
            ));
            told[18..].copy_from_slice(&rules_beside(text.bbox, &across, &down));
            told
        })
        .collect()
}

fn height(bbox: Bbox) -> f64 {
    bbox.3 - bbox.1
}

fn place_and_writing(
    (x0, y0, x1, y1): Bbox,
    text: &str,
    (width, height): (f64, f64),
    usual_height: f64,
) -> [f32; 18] {
    let text = text.trim();
    let count = text.chars().count().max(1) as f64;
    let share = |is: fn(char) -> bool| text.chars().filter(|&ch| is(ch)).count() as f64 / count;
    let flag = f64::from;
    let first = text.chars().next();
    let last = text.chars().last();
    let tall = ((y1 - y0) * PIXELS_PER_POINT).max(1.0);
    let wide = ((x1 - x0) * PIXELS_PER_POINT).max(1.0);
    [
        x0 / width,
        y0 / height,
        x1 / width,
        y1 / height,
        (x0 + x1) / 2.0 / width,
        (y0 + y1) / 2.0 / height,
        (tall / (usual_height * PIXELS_PER_POINT)).ln(),
        (wide / tall).ln() / 4.0,
        (x1 - x0) / width,
        (y1 - y0) / height * 10.0,
        count.ln() / 5.0,
        share(|ch| ch.is_ascii_digit()),
        flag(first.is_some_and(|ch| "-•·*–—▪◦●□☐".contains(ch))),
        flag(last == Some('-')),
        flag(last.is_some_and(|ch| ".!?".contains(ch))),
        flag(first.is_some_and(char::is_uppercase)),
        flag(last == Some(':')),
        share(char::is_uppercase),
    ]
    .map(|value| value as f32)
}

fn rules_beside((x0, y0, x1, y1): Bbox, across: &[Rule], down: &[Rule]) -> [f32; 8] {
    let tall = y1 - y0;
    let mut told = [0.0; 8];
    for (index, reach) in NEAR_AND_FAR.into_iter().enumerate() {
        let far = reach * tall;
        let sides = [
            covered(across, (y0 - far, y0), (x0, x1)),
            covered(across, (y1, y1 + far), (x0, x1)),
            covered(down, (x0 - far, x0), (y0, y1)),
            covered(down, (x1, x1 + far), (y0, y1)),
        ];
        told[index * 4..index * 4 + 4].copy_from_slice(&sides);
    }
    told
}

fn covered(rules: &[Rule], strip: (f64, f64), (start, end): (f64, f64)) -> f32 {
    if end <= start {
        return 0.0;
    }
    let mut runs: Vec<(f64, f64)> = rules
        .iter()
        .filter(|rule| strip.0 <= rule.pos && rule.pos <= strip.1)
        .map(|rule| (rule.start.max(start), rule.end.min(end)))
        .filter(|run| run.1 > run.0)
        .collect();
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut length, mut reach) = (0.0, start);
    for (from, to) in runs {
        length += (to - from.max(reach)).max(0.0);
        reach = reach.max(to);
    }
    (length / (end - start)) as f32
}

pub(crate) fn letter_groups(text: &str) -> Vec<usize> {
    let letters: Vec<char> = format!("^{}$", text.trim().to_lowercase())
        .chars()
        .collect();
    let groups = letters
        .len()
        .saturating_sub(2)
        .clamp(1, MAX_GROUPS_OF_A_TEXT);
    (0..groups)
        .map(|at| {
            let group: String = letters[at..(at + 3).min(letters.len())].iter().collect();
            crc32fast::hash(group.as_bytes()) as usize % LETTER_GROUPS
        })
        .collect()
}
