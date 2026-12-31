use super::*;

use oximd_core::{StructuredLineRecord, StructuredSpanRecord};

fn line_block(text: &str, top: f64, size: f64, monospace: bool) -> StructuredBlockRecord {
    StructuredBlockRecord {
        index: 0,
        text: text.to_string(),
        raw_lines: vec![text.to_string()],
        line_sizes: vec![size],
        lines: vec![StructuredLineRecord {
            text: text.to_string(),
            spans: vec![StructuredSpanRecord {
                text: text.to_string(),
                size,
                bold: false,
                italic: false,
                is_monospace: monospace,
                is_math: false,
                bbox: Some((72.0, top, 400.0, top + size)),
                tex: None,
            }],
            math_kind: None,
            math_tex: None,
        }],
        bbox: Some((72.0, top, 400.0, top + size)),
        ..Default::default()
    }
}

fn page(head: StructuredBlockRecord) -> StructuredPageRecord {
    vec![
        head,
        line_block(
            "Body text runs down the page in ordinary sentences.",
            120.0,
            10.0,
            false,
        ),
        line_block("More body text closes the page.", 700.0, 10.0, false),
    ]
}

fn roles(pages: &[StructuredPageRecord]) -> Vec<bool> {
    pages
        .iter()
        .map(|page| page[0].role == Some(BlockRole::Furniture))
        .collect()
}

fn reasons(pages: &[StructuredPageRecord]) -> Vec<Option<LeftOutReason>> {
    pages.iter().map(|page| page[0].left_out).collect()
}

fn body_page() -> StructuredPageRecord {
    page(line_block("", 40.0, 9.0, false)).split_off(1)
}

#[test]
fn a_line_alone_where_other_pages_have_text_is_not_a_page_edge() {
    let edge = |text: &str, top: f64| StructuredBlockRecord {
        role: Some(BlockRole::PageEdge),
        ..line_block(text, top, 9.0, false)
    };
    let mut pages = vec![page(edge("We get:", 120.0)), page(edge("42", 40.0))];
    let mut alone = vec![page(edge("Annual Report", 40.0))];
    let mut kept = alone.clone();

    settle_page_edges(&mut pages, true);
    settle_page_edges(&mut alone, true);
    settle_page_edges(&mut kept, false);

    assert_eq!(roles(&pages), [false, true]);
    assert_eq!(roles(&alone), [true]);
    assert_eq!(reasons(&alone), [Some(LeftOutReason::Margin)]);
    assert_eq!(kept[0][0].role, None);
}

#[test]
fn a_numbered_title_on_neighbouring_pages_is_not_a_page_number() {
    let chapter_on = |page: usize| match page {
        8 => Some(6),
        19 => Some(14),
        20 => Some(15),
        _ => None,
    };
    let mut pages: Vec<StructuredPageRecord> = (0..24)
        .map(|number| {
            let mut page = body_page();
            if let Some(chapter) = chapter_on(number) {
                let title = format!(
                    "Chapter {chapter} | Quotes From Pages {}-{}",
                    35 * chapter,
                    35 * chapter + 29
                );
                page.push(line_block(&title, 760.0, 10.0, false));
            }
            page
        })
        .collect();

    mark_repeated_page_furniture(&mut pages);

    let marked: Vec<bool> = pages
        .iter()
        .flatten()
        .filter(|block| block.text.starts_with("Chapter"))
        .map(|block| block.role == Some(BlockRole::Furniture))
        .collect();
    assert_eq!(marked, [false; 3]);
}

#[test]
fn titles_numbered_one_after_another_at_the_top_of_pages_are_not_furniture() {
    let mut pages: Vec<StructuredPageRecord> = (0..40)
        .map(|number| {
            let mut page = body_page();
            if number % 4 == 0 {
                let chapter = number / 4 + 1;
                let title = format!(
                    "Chapter {chapter} | Quotes From Pages {}-{}",
                    37 * chapter,
                    37 * chapter + 30
                );
                page.insert(0, line_block(&title, 40.0, 9.0, false));
            }
            page
        })
        .collect();

    mark_repeated_page_furniture(&mut pages);

    let titles: Vec<&StructuredBlockRecord> = pages
        .iter()
        .flatten()
        .filter(|block| block.text.starts_with("Chapter"))
        .collect();
    assert_eq!(titles.len(), 10);
    assert!(
        titles
            .iter()
            .all(|block| block.role != Some(BlockRole::Furniture))
    );
}

#[test]
fn a_running_head_that_carries_the_page_number_is_still_furniture() {
    let mut pages: Vec<StructuredPageRecord> = (0..40)
        .map(|number| {
            page(line_block(
                &format!("raywenderlich.com {}", number + 3),
                40.0,
                9.0,
                false,
            ))
        })
        .collect();

    mark_repeated_page_furniture(&mut pages);

    assert!(roles(&pages).iter().all(|marked| *marked));
}

#[test]
fn a_section_running_head_on_a_few_pages_is_furniture() {
    let mut pages: Vec<StructuredPageRecord> = (0..40)
        .map(|number| {
            let head = if (10..13).contains(&number) {
                format!("Item 3: Tell Bytes From Text {}", 2 * number + 1)
            } else {
                format!("Other Running Head {number}")
            };
            page(line_block(&head, 40.0, 9.0, false))
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages[10..13]).iter().all(|marked| *marked));
}

#[test]
fn a_chapter_number_set_large_mid_page_is_not_a_page_number() {
    let mut page = vec![
        line_block("II", 144.0, 24.8, false),
        line_block("Of the book.", 189.0, 17.2, false),
        line_block(
            "Now that I have explained the title, I go on.",
            242.0,
            12.0,
            false,
        ),
        line_block("A small 14", 300.0, 12.0, false),
        line_block("150", 400.0, 12.0, false),
        line_block(
            "The rest of the page runs on in plain prose.",
            700.0,
            12.0,
            false,
        ),
        line_block("14", 760.0, 12.0, false),
    ];
    mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
    let furniture: Vec<&str> = page
        .iter()
        .filter(|block| block.role == Some(BlockRole::Furniture))
        .map(|block| block.text.as_str())
        .collect();
    assert_eq!(furniture, vec!["14"]);
}

#[test]
fn a_page_number_has_a_dash_on_both_sides_or_on_none() {
    let mut page = body_page();
    for (text, top) in [
        ("\u{2013} CLI", 730.0),
        ("\u{2013} 12 \u{2013}", 745.0),
        ("- xi -", 760.0),
    ] {
        page.push(line_block(text, top, 10.0, false));
    }
    mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
    let reasons: Vec<_> = page.iter().map(|block| block.left_out).collect();
    let number = Some(LeftOutReason::PageNumber);
    assert_eq!(reasons, [None, None, None, number, number]);
}

#[test]
fn detached_subscripts_do_not_turn_into_footnotes() {
    let mut page = body_page();
    for text in ["1", "0 0 0"] {
        let mut script = line_block(text, 320.0, 7.0, false);
        script.role = Some(BlockRole::Footnote);
        page.push(script);
    }
    page.push(line_block("2024", 480.0, 10.0, false));
    leave_out_detached_scripts(std::slice::from_mut(&mut page));
    let reasons: Vec<_> = page.iter().map(|block| block.left_out).collect();
    let script = Some(LeftOutReason::DetachedScript);
    assert_eq!(reasons, [None, None, script, script, None]);
}

#[test]
fn a_number_as_large_as_the_text_is_no_script_even_inside_a_paragraph() {
    let mut page = body_page();
    page[0].bbox = Some((72.0, 120.0, 400.0, 660.0));
    for (text, size, role) in [
        ("19", 10.0, None),
        ("2", 8.1, None),
        ("13", 8.0, Some(BlockRole::Code)),
    ] {
        let mut number = line_block(text, 320.0, size, false);
        number.role = role;
        page.push(number);
    }
    mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
    leave_out_detached_scripts(std::slice::from_mut(&mut page));
    let reasons: Vec<_> = page.iter().map(|block| block.left_out).collect();
    let script = Some(LeftOutReason::DetachedScript);
    assert_eq!(reasons, [None, None, None, script, None]);
}

#[test]
fn a_letter_heading_an_index_group_mid_page_is_not_a_page_number() {
    let mut page = vec![
        line_block("bootstrap, 339, 340", 100.0, 9.0, false),
        line_block("C", 380.0, 9.0, false),
        line_block("Cargo, 7, 8, 34, 179, 183", 400.0, 9.0, false),
        line_block("Cart-pole problem, 128", 700.0, 9.0, false),
        line_block("v", 760.0, 9.0, false),
    ];
    mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
    let furniture: Vec<&str> = page
        .iter()
        .filter(|block| block.role == Some(BlockRole::Furniture))
        .map(|block| block.text.as_str())
        .collect();
    assert_eq!(furniture, vec!["v"]);
}

#[test]
fn a_sub_entry_repeated_at_the_foot_of_index_pages_is_not_a_running_footer() {
    let mut pages: Vec<StructuredPageRecord> = (0..6)
        .map(|page| {
            let mut blocks: Vec<StructuredBlockRecord> = (0..10)
                .map(|row| {
                    let entry = format!("entry {page}-{row}, {}", 100 + row);
                    line_block(&entry, 80.0 + 60.0 * row as f64, 9.0, false)
                })
                .collect();
            let reference = [205, 863, 531, 188, 475, 1050][page];
            blocks.push(line_block(
                &format!("prototype, {reference}"),
                760.0,
                9.0,
                false,
            ));
            blocks
        })
        .collect();
    mark_repeated_page_furniture(pages.as_mut_slice());
    let furniture: Vec<&str> = pages
        .iter()
        .flatten()
        .filter(|block| block.role == Some(BlockRole::Furniture))
        .map(|block| block.text.as_str())
        .collect();
    assert!(furniture.is_empty(), "{furniture:?}");
}

#[test]
fn index_parts_at_the_page_edge_or_after_an_open_entry_are_not_page_numbers() {
    let mut page = vec![
        line_block("V", 30.0, 9.0, false),
        line_block(
            "visibility, used to check page layout, 131",
            50.0,
            9.0,
            false,
        ),
        line_block("I", 60.0, 9.0, false),
        line_block("\"-ilities\", 4", 75.0, 9.0, false),
        line_block("functional, 32, 49, 62, 75, 108,", 300.0, 9.0, false),
        line_block("110", 312.0, 9.0, false),
        line_block("interface, 75", 324.0, 9.0, false),
        line_block("X", 740.0, 9.0, false),
        line_block("xi", 760.0, 9.0, false),
    ];
    mark_standalone_page_number_blocks(std::slice::from_mut(&mut page));
    let furniture: Vec<&str> = page
        .iter()
        .filter(|block| block.role == Some(BlockRole::Furniture))
        .map(|block| block.text.as_str())
        .collect();
    assert_eq!(furniture, vec!["X", "xi"]);
}

#[test]
fn a_front_matter_head_numbered_in_roman_is_furniture() {
    let numerals = "xiv xv xvi xvii xviii xix xx xxi xxii xxiii xxiv xxv";
    let mut pages: Vec<StructuredPageRecord> = numerals
        .split(' ')
        .enumerate()
        .map(|(number, numeral)| {
            let head = match number % 2 {
                0 => format!("{numeral} Foreword"),
                _ => format!("Foreword {numeral}"),
            };
            page(line_block(&head, 40.0, 9.0, false))
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| *marked));
}

fn book_with_front_matter(heads: &[&str]) -> Vec<StructuredPageRecord> {
    let front = heads.iter().map(|head| line_block(head, 58.0, 9.0, false));
    let chapters = (1..=30).map(|number| {
        let head = format!("Chapter Title {number}");
        line_block(&head, 40.0, 9.0, false)
    });
    front
        .chain(chapters)
        .enumerate()
        .map(|(index, head)| page_of_its_own(index, head))
        .collect()
}

#[test]
fn page_numbers_in_small_roman_go_up_with_the_pages_of_the_front_matter() {
    let heads = ["iv Contents", "Contents v", "vi Preface", "Thanks vii"];
    let bracketed = ["[ ii ]", "[ iii ]", "[ iv ]", "[ v ]", "[ vi ]"];
    for front in [&heads[..], &bracketed[..]] {
        let mut pages = book_with_front_matter(front);
        mark_repeated_page_furniture(&mut pages);
        assert!(roles(&pages).iter().all(|marked| *marked), "{front:?}");
    }
}

#[test]
fn roman_numerals_that_do_not_go_up_with_the_pages_are_text() {
    let front = [
        "i. The Field",
        "iii. The River",
        "iv. The Mill",
        "ix. The Road",
    ];
    let mut pages = book_with_front_matter(&front);
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(reasons(&pages)[..4], [None; 4]);
}

#[test]
fn a_numbered_head_that_a_scan_shows_at_many_heights_is_told_by_its_words() {
    let mut pages: Vec<StructuredPageRecord> = (0..8)
        .map(|index| {
            let head = match index % 2 {
                0 => format!("{} THE MILL", index + 1),
                _ => format!("THE RIVER {}", index + 1),
            };
            let top = 20.0 + 9.0 * (index * 3 % 8) as f64;
            page_of_its_own(index, line_block(&head, top, 10.0, false))
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(roles(&pages), [true; 8]);
}

#[test]
fn a_head_carrying_the_page_number_is_furniture_whatever_its_title() {
    let mut pages: Vec<StructuredPageRecord> = (0..40)
        .map(|number| {
            let head = match number % 2 {
                0 => format!("{} | Chapter {}: Shapes", number + 12, number / 10 + 1),
                _ => format!("Section {number} Title | {}", number + 12),
            };
            page(line_block(&head, 40.0, 9.0, false))
        })
        .collect();
    pages[5] = page(line_block("Shapes in Motion | 17", 40.0, 9.0, false));
    pages[5][1] = line_block("Chapter 17 opens here.", 40.0, 9.0, false);
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| *marked));
    assert_eq!(reasons(&pages)[5], Some(LeftOutReason::NumberedEdge));
    assert_eq!(pages[5][1].role, None);
}

fn page_of_its_own(index: usize, head: StructuredBlockRecord) -> StructuredPageRecord {
    let subject = distinct_line(index);
    let line = |rest: &str, top| line_block(&format!("{subject} {rest}"), top, 10.0, false);
    vec![
        head,
        line("crosses the field before the rain.", 120.0),
        line("rests there until the evening.", 700.0),
    ]
}

fn numbered_chapters(title_size: f64) -> Vec<StructuredPageRecord> {
    ["Ground", "Water", "Stone", "Timber", "Tools", "Labour"]
        .iter()
        .enumerate()
        .map(|(index, title)| {
            let title = format!("{} {title}", index + 1);
            page_of_its_own(index, line_block(&title, 40.0, title_size, false))
        })
        .collect()
}

#[test]
fn a_line_with_the_number_of_its_page_at_a_height_of_its_own_stays() {
    let mut pages: Vec<StructuredPageRecord> = (0..24)
        .map(|index| {
            let head = format!("The Mill on the River {}", index + 1);
            page_of_its_own(index, line_block(&head, 40.0, 9.0, false))
        })
        .collect();
    pages[9][0] = line_block("Question 10", 58.0, 10.0, false);
    mark_repeated_page_furniture(&mut pages);
    let mut expected = [Some(LeftOutReason::NumberedEdge); 24];
    expected[9] = None;
    assert_eq!(reasons(&pages), expected);
}

#[test]
fn a_numbered_title_stays_where_the_page_has_its_number_elsewhere() {
    let mut pages = numbered_chapters(12.0);
    for (index, page) in pages.iter_mut().enumerate() {
        page.push(line_block(&(index + 1).to_string(), 760.0, 9.0, false));
    }
    mark_repeated_page_furniture(&mut pages);
    let page_numbers = pages.iter().map(|page| page.last().unwrap().left_out);
    assert_eq!(reasons(&pages), [None; 6]);
    assert!(page_numbers.eq([Some(LeftOutReason::PageNumber); 6]));
}

#[test]
fn a_numbered_title_set_large_is_not_the_page_number() {
    let mut pages = numbered_chapters(16.0);
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(reasons(&pages), [None; 6]);
}

#[test]
fn a_code_that_ends_in_the_number_of_its_page_does_not_make_the_footer_a_title() {
    let mut pages: Vec<StructuredPageRecord> = (0..6)
        .map(|index| {
            let footer = format!("The Mill on the River {}", index + 1);
            page_of_its_own(index, line_block(&footer, 760.0, 9.0, false))
        })
        .collect();
    for (index, page) in pages.iter_mut().enumerate() {
        let code = format!("*R022{index}**{}*", index + 1);
        page.push(line_block(&code, 24.0, 9.0, false));
    }
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(reasons(&pages), [Some(LeftOutReason::NumberedEdge); 6]);
}

#[test]
fn the_last_row_of_a_table_is_not_set_apart_as_the_page_number() {
    let mut pages: Vec<StructuredPageRecord> = (0..6)
        .map(|index| {
            let number = line_block(&(index + 41).to_string(), 715.0, 10.0, false);
            let mut table = line_block("Rooms", 700.0, 10.0, false);
            table.table_grid = Some(vec![vec!["Rooms".into()], vec![number.text.clone()]]);
            table.raw_lines.extend(number.raw_lines);
            table.line_sizes.extend(number.line_sizes);
            table.lines.extend(number.lines);
            vec![line_block(&distinct_line(index), 40.0, 10.0, false), table]
        })
        .collect();
    let before = pages.clone();

    mark_repeated_page_furniture(&mut pages);

    assert_eq!(pages, before);
}

#[test]
fn a_book_that_leaves_out_its_blank_pages_is_numbered_in_stretches() {
    let mut pages: Vec<StructuredPageRecord> = (0..24)
        .map(|index| {
            let number = index + if index < 12 { 1 } else { 3 };
            let mut page = text_between(index, 40.0, 600.0);
            page.push(line_block(&number.to_string(), 700.0, 10.0, false));
            page
        })
        .collect();

    mark_repeated_page_furniture(&mut pages);

    let numbers: Vec<_> = pages
        .iter()
        .map(|page| page[page.len() - 1].left_out)
        .collect();
    assert_eq!(numbers, [Some(LeftOutReason::PageNumber); 24]);
}

#[test]
fn numbers_that_do_not_follow_the_pages_give_no_page_offset() {
    let pages: Vec<StructuredPageRecord> = (0..40)
        .map(|number| {
            page(line_block(
                &format!("Notes | {}", number * 7 % 13),
                40.0,
                9.0,
                false,
            ))
        })
        .collect();
    let geometries: Vec<_> = pages.iter().map(|page| page_band_geometry(page)).collect();
    assert_eq!(page_numbers(&pages, &geometries), [None; 40]);
}

#[test]
fn a_running_head_over_a_page_of_small_type_is_furniture() {
    let head = || line_block("The Mill on the River", 40.0, 9.0, false);
    let mut pages: Vec<StructuredPageRecord> = (0..8).map(|_| page(head())).collect();
    pages[3] = vec![head()];
    pages[3].extend((0..12).map(|row| {
        let entry = format!("{} {}", 1040 + row, 17 * row);
        line_block(&entry, 120.0 + 45.0 * row as f64, 6.0, false)
    }));
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(roles(&pages), [true; 8]);
}

#[test]
fn a_line_repeated_at_different_heights_is_kept() {
    let mut pages: Vec<StructuredPageRecord> = (0..40)
        .map(|number| {
            let top = if number < 3 {
                30.0 + 20.0 * number as f64
            } else {
                40.0
            };
            let text = if number < 3 {
                "Source: survey of owners".to_string()
            } else {
                format!("Distinct head {number}")
            };
            page(line_block(&text, top, 9.0, false))
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages[..3]).iter().all(|marked| !*marked));
}

#[test]
fn code_at_the_top_of_pages_is_never_furniture() {
    let mut pages: Vec<StructuredPageRecord> = (0..40)
        .map(|_| page(line_block("return result;", 40.0, 9.0, true)))
        .collect();
    pages.extend((0..40).map(|_| page(line_block("}", 40.0, 9.0, false))));
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| !*marked));
}

fn distinct_line(index: usize) -> String {
    let colors = ["red", "green", "blue", "gold", "gray", "pink"];
    let animals = ["fox", "owl", "elk", "bee", "cod", "yak"];
    format!("The {} {}", colors[index % 6], animals[index / 6 % 6])
}

fn body_pages(insert: &str, size: f64, count: usize) -> Vec<StructuredPageRecord> {
    (0..count)
        .map(|index| {
            let text = if index % 2 == 0 {
                insert.to_string()
            } else {
                distinct_line(index)
            };
            page(line_block(&text, 400.0, size, false))
        })
        .collect()
}

fn text_between(index: usize, top: f64, bottom: f64) -> StructuredPageRecord {
    (0..)
        .map(|row| top + 15.0 * f64::from(row))
        .take_while(|top| top + 10.0 <= bottom)
        .map(|top| {
            let line = format!("{} passes the gate.", distinct_line(index));
            line_block(&line, top, 10.0, false)
        })
        .collect()
}

fn left_out_in<'a>(pages: &'a [StructuredPageRecord], text: &str) -> Vec<&'a str> {
    let blocks = pages.iter().flatten();
    blocks
        .filter(|block| block.left_out.is_some() && block.text.contains(text))
        .map(|block| block.text.as_str())
        .collect()
}

#[test]
fn a_title_that_comes_back_with_text_above_and_below_it_stays() {
    let mut pages: Vec<StructuredPageRecord> = (0..12)
        .map(|index| match index {
            4 | 5 | 9 => {
                let mut page = text_between(index, 40.0, 70.0);
                page.push(line_block("Quick Summary", 80.0, 12.0, false));
                page.extend(text_between(index, 100.0, 700.0));
                page
            }
            _ => text_between(index, 110.0, 700.0),
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(left_out_in(&pages, "Summary"), Vec::<&str>::new());
}

#[test]
fn a_title_that_comes_back_at_a_height_with_text_on_other_pages_stays() {
    let title_on = |index: usize| match index {
        2 | 6 | 11 => Some("Case History"),
        _ => None,
    };
    let mut pages: Vec<StructuredPageRecord> = (0..16)
        .map(|index| match title_on(index) {
            Some(title) => {
                let mut page = vec![line_block(title, 60.0, 10.0, false)];
                page.extend(text_between(index, 80.0, 700.0));
                page
            }
            None => text_between(index, 60.0, 700.0),
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(left_out_in(&pages, "Case"), Vec::<&str>::new());
}

#[test]
fn a_head_page_after_page_is_furniture_where_other_pages_have_text() {
    let mut pages: Vec<StructuredPageRecord> = (0..20)
        .map(|index| match index {
            0..8 => text_between(index, 40.0, 700.0),
            _ => {
                let mut page = vec![line_block("The Mill on the River", 40.0, 9.0, false)];
                page.extend(text_between(index, 80.0, 700.0));
                page
            }
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(left_out_in(&pages, "Mill").len(), 12);
}

fn bold(mut block: StructuredBlockRecord) -> StructuredBlockRecord {
    for span in block.lines.iter_mut().flat_map(|line| &mut line.spans) {
        span.bold = true;
    }
    block
}

fn page_titled(index: usize, title: StructuredBlockRecord, gap: f64) -> StructuredPageRecord {
    let text_top = title.bbox.map_or(0.0, |(_, _, _, bottom)| bottom + gap);
    let mut page = vec![title];
    page.extend(text_between(index, text_top, 700.0));
    page
}

#[test]
fn a_question_in_bold_right_above_its_text_stays_on_every_page() {
    let exam_with = |title: fn(StructuredBlockRecord) -> StructuredBlockRecord| {
        let mut pages: Vec<StructuredPageRecord> = (0..24)
            .map(|index| {
                let question = format!("Question {}", index + 9);
                let question = title(line_block(&question, 40.0, 10.0, false));
                let mut page = page_titled(index, question, 6.0);
                page.push(line_block(&(index + 1).to_string(), 760.0, 9.0, false));
                page
            })
            .collect();
        mark_repeated_page_furniture(&mut pages);
        left_out_in(&pages, "Question").len()
    };
    assert_eq!(exam_with(bold), 0);
    assert_eq!(exam_with(|question| question), 24);
}

#[test]
fn a_title_in_bold_that_opens_pages_far_apart_stays() {
    let mut pages: Vec<StructuredPageRecord> = (0..24)
        .map(|index| match index {
            3 | 9 | 15 | 21 => {
                let title = bold(line_block("A Talk With", 40.0, 13.0, false));
                page_titled(index, title, 25.0)
            }
            _ => text_between(index, 90.0, 700.0),
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(left_out_in(&pages, "Talk"), Vec::<&str>::new());
}

#[test]
fn a_head_in_bold_page_after_page_is_furniture_however_close_to_the_text() {
    let head = || bold(line_block("The Mill on the River", 40.0, 10.0, false));
    let mut pages: Vec<StructuredPageRecord> = (0..12)
        .map(|index| page_titled(index, head(), 6.0))
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(left_out_in(&pages, "Mill").len(), 12);
}

fn heads_under(line_above: impl Fn(usize) -> StructuredBlockRecord) -> Vec<StructuredPageRecord> {
    (0..12)
        .map(|index| {
            let head = line_block("The Mill on the River", 40.0, 9.0, false);
            let mut page = vec![line_above(index), head];
            page.extend(text_between(index, 80.0, 700.0));
            page
        })
        .collect()
}

#[test]
fn a_line_higher_up_in_another_column_puts_no_head_inside_the_text() {
    let mut pages = heads_under(|index| StructuredBlockRecord {
        bbox: Some((420.0, 20.0, 520.0, 29.0)),
        ..line_block(&distinct_line(index), 20.0, 9.0, false)
    });
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(left_out_in(&pages, "Mill").len(), 12);
}

#[test]
fn a_line_without_words_puts_no_head_inside_the_text() {
    let hour = |index: usize| format!("{}:{:02}", 8 + index / 5, 7 * index % 60);
    let mut pages = heads_under(|index| line_block(&hour(index), 20.0, 9.0, false));
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(left_out_in(&pages, "Mill").len(), 12);
}

#[test]
fn the_labels_of_a_form_filled_again_on_every_page_stay() {
    let mut pages: Vec<StructuredPageRecord> = (0..14)
        .map(|index| {
            let mut page = text_between(index, 40.0, 300.0);
            page.push(line_block("Work done", 320.0, 10.0, false));
            page.extend(text_between(index + 14, 340.0, 480.0));
            let request = "Please pay within thirty days of the date above.";
            page.push(line_block(request, 500.0, 10.0, false));
            page.extend(text_between(index + 28, 520.0, 700.0));
            page
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(left_out_in(&pages, ""), Vec::<&str>::new());
}

#[test]
fn a_line_alone_on_its_page_is_furniture_only_word_for_word() {
    let mut pages: Vec<StructuredPageRecord> = (0..24)
        .map(|index| match index {
            3 | 11 | 17 | 23 => {
                vec![line_block("This page is left blank", 300.0, 10.0, false)]
            }
            5..=8 => {
                let caption = format!("Figure 3-{}. The mill at work", index - 4);
                vec![line_block(&caption, 500.0, 10.0, false)]
            }
            _ => text_between(index, 40.0, 700.0),
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert_eq!(left_out_in(&pages, "blank").len(), 4);
    assert_eq!(left_out_in(&pages, "Figure"), Vec::<&str>::new());
}

#[test]
fn a_changing_link_does_not_make_a_repeated_footer_a_series_of_titles() {
    let mut pages: Vec<_> = (0..16)
        .map(|index| {
            let footer = format!("Press 2024 https://example.org/book/{}", 3 * index);
            let mut page = body_page();
            page.push(line_block(&footer, 765.0, 8.0, false));
            page
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(
        pages
            .iter()
            .all(|page| page.last().unwrap().role == Some(BlockRole::Furniture))
    );
}

#[test]
fn a_year_in_every_title_does_not_hide_a_numbered_series() {
    let mut pages: Vec<_> = (0..16)
        .map(|index| {
            let title = format!("Experiment {} in 2024", 7 * index + 1);
            page(line_block(&title, 40.0, 10.0, false))
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| !*marked));
}

#[test]
fn numbered_captions_in_the_body_are_not_running_heads() {
    let mut pages: Vec<_> = (0..16)
        .map(|index| {
            let caption = format!("Figura 4.{} – Medidas da amostra {}", index + 1, index / 2);
            page(line_block(&caption, 400.0, 10.0, false))
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| !*marked));
}

#[test]
fn repeated_text_that_moves_with_the_body_stays_in_place() {
    let mut pages: Vec<_> = (0..16)
        .map(|index| {
            page(line_block(
                "Measurements taken at the end of the trial.",
                200.0 + index as f64 * 20.0,
                10.0,
                false,
            ))
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| !*marked));
}

#[test]
fn a_short_heading_repeated_in_every_chapter_stays() {
    let mut pages: Vec<StructuredPageRecord> = (0..24)
        .map(|index| {
            let text = if index % 4 == 0 {
                "Exercises".to_string()
            } else {
                distinct_line(index)
            };
            page(line_block(&text, 400.0, 10.0, false))
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| !*marked));
}

#[test]
fn a_short_stamp_on_every_page_is_furniture() {
    let mut pages: Vec<StructuredPageRecord> = (0..12)
        .map(|_| page(line_block("Review Copy", 400.0, 24.0, false)))
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| *marked));
}

#[test]
fn a_sentence_repeated_on_a_few_pages_stays() {
    let mut pages = body_pages("Download the companion app to keep reading", 10.0, 8);
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| !*marked));
}

#[test]
fn a_large_insert_at_the_same_height_is_furniture() {
    let mut pages = body_pages(
        "Install the companion app to unlock the full text",
        24.0,
        16,
    );
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().step_by(2).all(|marked| *marked));
}

#[test]
fn a_large_line_repeated_at_varying_heights_stays() {
    let mut pages: Vec<StructuredPageRecord> = (0..16)
        .map(|index| {
            page(line_block(
                "Putting the pieces of this chapter together",
                200.0 + index as f64 * 30.0,
                24.0,
                false,
            ))
        })
        .collect();
    mark_repeated_page_furniture(&mut pages);
    assert!(roles(&pages).iter().all(|marked| !*marked));
}
