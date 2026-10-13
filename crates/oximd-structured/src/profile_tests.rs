use super::build_document_profile_from_structured_records;
use oximd_core::StructuredBlockRecord;

#[test]
fn profile_builder_picks_body_and_heading_sizes() {
    let pages = vec![vec![
        StructuredBlockRecord {
            text: "Body".to_string(),
            raw_lines: vec!["Body".to_string()],
            line_sizes: vec![11.0],
            ..Default::default()
        },
        StructuredBlockRecord {
            index: 1,
            text: "Heading".to_string(),
            raw_lines: vec!["Heading".to_string()],
            line_sizes: vec![18.0],
            ..Default::default()
        },
    ]];

    let profile = build_document_profile_from_structured_records(&pages, &[11.0], 3);
    let (body, headings) = (profile.body_size, profile.heading_sizes);
    assert_eq!(body, 18.0);
    assert!(headings.is_empty());
}

fn sized_block(text: &str, size: f64) -> StructuredBlockRecord {
    StructuredBlockRecord {
        index: 0,
        text: text.to_string(),
        raw_lines: vec![text.to_string()],
        line_sizes: vec![size],
        lines: Vec::new(),
        bbox: None,
        table_grid: None,
        table_type: None,
        table_score: 0.0,
        semantic_role: None,
    }
}

fn page(heading: (&str, f64)) -> Vec<StructuredBlockRecord> {
    vec![
        sized_block(heading.0, heading.1),
        sized_block(&"body text ".repeat(40), 10.0),
    ]
}

#[test]
fn nearby_sizes_are_one_heading_style() {
    let pages = vec![
        page(("Chapter One", 18.0)),
        page(("First section", 13.5)),
        page(("Chapter Two", 18.0)),
        page(("Second section", 14.0)),
    ];
    let profile = build_document_profile_from_structured_records(&pages, &[10.0], 3);
    let (body, headings) = (profile.body_size, profile.heading_sizes);
    assert_eq!(body, 10.0);
    assert_eq!(headings.len(), 2);
    assert_eq!(headings[0], 18.0);
    assert!((13.5..=14.0).contains(&headings[1]));
}

#[test]
fn a_size_used_on_one_page_ranks_no_heading_level() {
    let pages = vec![
        page(("The Book Title", 40.0)),
        page(("Chapter One", 30.0)),
        page(("Chapter Two", 30.0)),
    ];
    let profile = build_document_profile_from_structured_records(&pages, &[10.0], 3);
    assert_eq!(profile.heading_sizes, vec![30.0]);
}

#[test]
fn page_furniture_ranks_no_heading_level() {
    let pages: Vec<Vec<StructuredBlockRecord>> =
        [("i", "What You Need"), ("ii", "Book Source Code")]
            .into_iter()
            .map(|(glyph, title)| {
                let mut blocks = page((title, 28.0));
                blocks.push(StructuredBlockRecord {
                    semantic_role: Some("furniture".to_string()),
                    ..sized_block(glyph, 236.0)
                });
                blocks
            })
            .collect();
    let profile = build_document_profile_from_structured_records(&pages, &[10.0], 3);
    assert_eq!(profile.heading_sizes, vec![28.0]);
}

#[test]
fn a_size_on_two_pages_of_a_long_book_ranks_no_heading_level() {
    let mut pages: Vec<Vec<StructuredBlockRecord>> = (0..900)
        .map(|at| match at % 10 {
            0 => page(("Chapter Title", 18.0)),
            _ => page(("plain words of the body", 10.0)),
        })
        .collect();
    pages[3].push(sized_block("Figure label", 24.0));
    pages[7].push(sized_block("Figure label", 24.0));

    let profile = build_document_profile_from_structured_records(&pages, &[10.0], 4);

    assert_eq!(profile.heading_sizes, vec![18.0]);
}
