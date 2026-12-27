use oximd_core::StructuredBlockRecord;

use super::{SidewaysText, TextSpanOut, blocks_with_tables};
use crate::ruled_tables::{Bbox, PathCollector};
use crate::tables::{apply_tables_to_page, detect_tables_on_page};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextTurn {
    Level,
    Up,
    Down,
}

pub struct ReadText {
    pub text: String,
    pub left: f64,
    pub right: f64,
    pub baseline: f64,
    pub end_baseline: f64,
    pub size: f64,
    pub turn: TextTurn,
}

pub struct ReadPage {
    pub width: f64,
    pub height: f64,
    pub texts: Vec<ReadText>,
    pub rules: Vec<Bbox>,
}

pub fn lay_out_read_page(page: &ReadPage) -> Vec<StructuredBlockRecord> {
    let mut spans: Vec<TextSpanOut> = page
        .texts
        .iter()
        .enumerate()
        .map(|(seq, read)| TextSpanOut {
            text: read.text.clone(),
            x: read.left,
            ink_x: read.left,
            ink_end_x: read.right,
            leading_space: 0.0,
            y: page.height - read.baseline,
            level: page.height - read.baseline,
            end_x: read.right,
            end_y: page.height - read.end_baseline,
            sideways: match read.turn {
                TextTurn::Level => None,
                TextTurn::Up => Some(SidewaysText::RunsUp),
                TextTurn::Down => Some(SidewaysText::RunsDown),
            },
            size: read.size,
            callout: false,
            bold: false,
            italic: false,
            monospace: false,
            math: false,
            family: 0,
            unmapped_subset: None,
            invisible: false,
            clipped: false,
            mcid: None,
            seq,
            tex: None,
            blanks: Vec::new(),
        })
        .collect();
    let mut paths = PathCollector::default();
    for &(x0, y0, x1, y1) in &page.rules {
        paths.move_to((x0, page.height - y0));
        paths.line_to((x1, page.height - y1));
    }
    paths.stroke();
    let area = (0.0, 0.0, page.width, page.height);
    let (blocks, _) = blocks_with_tables(&mut spans, None, &paths, page.height, Some(area), &[]);
    let tables = detect_tables_on_page(&blocks);
    if tables.is_empty() {
        blocks
    } else {
        apply_tables_to_page(&blocks, &tables)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: f64 = 10.0;

    fn words(line: &str, left: f64, baseline: f64) -> Vec<ReadText> {
        let mut x = left;
        let count = line.split(' ').count();
        line.split(' ')
            .enumerate()
            .map(|(index, word)| {
                let width = word.chars().count() as f64 * SIZE * 0.5;
                let space = if index + 1 < count { " " } else { "" };
                let read = ReadText {
                    text: format!("{word}{space}"),
                    left: x,
                    right: x + width,
                    baseline,
                    end_baseline: baseline,
                    size: SIZE,
                    turn: TextTurn::Level,
                };
                x += width + SIZE * 0.15;
                read
            })
            .collect()
    }

    fn page(texts: Vec<ReadText>, rules: Vec<Bbox>) -> Vec<StructuredBlockRecord> {
        lay_out_read_page(&ReadPage {
            width: 600.0,
            height: 800.0,
            texts,
            rules,
        })
    }

    fn grid(blocks: &[StructuredBlockRecord]) -> Vec<Vec<String>> {
        blocks
            .iter()
            .find_map(|block| block.table_grid.clone())
            .unwrap_or_default()
    }

    #[test]
    fn words_a_reader_kept_apart_stay_apart_however_close_they_stand() {
        let blocks = page(words("A short line of text", 50.0, 100.0), Vec::new());

        assert_eq!(blocks[0].text, "A short line of text");
    }

    #[test]
    fn the_words_of_a_label_that_runs_up_the_page_read_as_one_text() {
        let mut texts = words("rate of the flow over the year", 100.0, 200.0);
        let label = words("Litres a minute", 0.0, 0.0);
        texts.extend(label.into_iter().map(|word| ReadText {
            left: 150.0,
            right: 150.0,
            baseline: 400.0 - word.left,
            end_baseline: 400.0 - word.right,
            turn: TextTurn::Up,
            ..word
        }));

        let blocks = page(texts, Vec::new());

        let label = blocks.iter().find(|block| block.text.contains("Litres"));
        assert_eq!(
            label.map(|block| block.text.as_str()),
            Some("Litres a minute")
        );
        assert_eq!(
            label.and_then(|block| block.bbox),
            Some((140.0, 332.0, 150.0, 400.0))
        );
    }

    #[test]
    fn two_columns_of_read_prose_come_one_after_the_other() {
        let mut texts = Vec::new();
        for row in 0..8 {
            let baseline = 100.0 + f64::from(row) * 12.0;
            texts.extend(words(
                &format!("left side runs on for line {row}"),
                50.0,
                baseline,
            ));
            texts.extend(words(
                &format!("right side runs on for line {row}"),
                320.0,
                baseline,
            ));
        }

        let text = page(texts, Vec::new())
            .iter()
            .map(|block| block.text.clone())
            .collect::<Vec<_>>()
            .join("\n");

        assert!(
            text.find("left side runs on for line 7") < text.find("right side runs on for line 0")
        );
    }

    #[test]
    fn rules_seen_on_the_image_shape_a_table() {
        let mut texts = Vec::new();
        for (row, (name, value)) in [("Item", "Note"), ("Bolt", "steel"), ("Washer", "brass")]
            .into_iter()
            .enumerate()
        {
            let baseline = 115.0 + row as f64 * 20.0;
            texts.extend(words(name, 55.0, baseline));
            texts.extend(words(value, 155.0, baseline));
        }
        let across = (0..4).map(|row| 100.0 + f64::from(row) * 20.0);
        let mut rules: Vec<Bbox> = across.map(|y| (50.0, y, 250.0, y)).collect();
        rules.extend([50.0, 150.0, 250.0].map(|x| (x, 100.0, x, 160.0)));

        let blocks = page(texts, rules);

        assert_eq!(
            grid(&blocks),
            [["Item", "Note"], ["Bolt", "steel"], ["Washer", "brass"]]
        );
    }

    #[test]
    fn rows_of_figures_without_rules_shape_a_table() {
        let mut texts = Vec::new();
        for (row, cells) in [
            ["North", "120", "14"],
            ["South", "980", "27"],
            ["West", "455", "31"],
        ]
        .into_iter()
        .enumerate()
        {
            for (column, cell) in cells.into_iter().enumerate() {
                texts.extend(words(
                    cell,
                    50.0 + column as f64 * 120.0,
                    100.0 + row as f64 * 14.0,
                ));
            }
        }

        assert_eq!(
            grid(&page(texts, Vec::new())),
            [
                ["North", "120", "14"],
                ["South", "980", "27"],
                ["West", "455", "31"]
            ]
        );
    }
}
