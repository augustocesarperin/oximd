use oximd_tables::{PlacedText, Rule, Sheet, TableReader};

const SIZE: f64 = 10.0;

fn placed(text: &str, left: f64, baseline: f64) -> PlacedText {
    let width = text.chars().count() as f64 * SIZE * 0.5;
    PlacedText {
        bbox: (
            left,
            baseline - 0.76 * SIZE,
            left + width,
            baseline + 0.15 * SIZE,
        ),
        text: text.to_string(),
    }
}

fn sheet(texts: Vec<PlacedText>) -> Sheet {
    Sheet {
        width: 612.0,
        height: 792.0,
        texts,
        ..Sheet::default()
    }
}

fn read(sheet: &Sheet) -> Vec<Vec<Vec<String>>> {
    let tables = TableReader::built_in()
        .expect("model")
        .read(sheet)
        .expect("tables");
    let text = |texts: &Vec<usize>| {
        let words: Vec<&str> = texts
            .iter()
            .map(|&at| sheet.texts[at].text.as_str())
            .collect();
        words.join(" ")
    };
    tables
        .iter()
        .map(|table| {
            table
                .cells
                .iter()
                .map(|row| row.iter().map(text).collect())
                .collect()
        })
        .collect()
}

fn prose(from: f64) -> Vec<PlacedText> {
    (0..6)
        .map(|line| {
            placed(
                "The company kept its costs low over the whole year and paid back what it owed.",
                72.0,
                from + f64::from(line) * 13.0,
            )
        })
        .collect()
}

#[test]
fn a_heading_over_two_columns_makes_no_column_of_its_own() {
    let mut texts = prose(100.0);
    texts.push(placed("Years ended December 31", 330.0, 220.0));
    texts.push(placed("2025", 350.0, 236.0));
    texts.push(placed("2024", 440.0, 236.0));
    for (row, (name, new, old)) in [
        ("Net sales", "1,204", "1,115"),
        ("Cost of sales", "803", "764"),
        ("Research", "112", "98"),
        ("Operating income", "289", "253"),
    ]
    .into_iter()
    .enumerate()
    {
        let baseline = 254.0 + row as f64 * 15.0;
        texts.push(placed(name, 72.0, baseline));
        texts.push(placed(new, 370.0 - new.len() as f64 * 5.0, baseline));
        texts.push(placed(old, 460.0 - old.len() as f64 * 5.0, baseline));
    }
    texts.extend(prose(340.0));

    let tables = read(&sheet(texts));

    assert_eq!(
        tables,
        [[
            ["", "Years ended December 31", ""],
            ["", "2025", "2024"],
            ["Net sales", "1,204", "1,115"],
            ["Cost of sales", "803", "764"],
            ["Research", "112", "98"],
            ["Operating income", "289", "253"],
        ]]
    );
}

#[test]
fn prose_in_two_columns_is_no_table() {
    let line = "of the years that came before the war";
    let texts = (0..30)
        .flat_map(|row| {
            let baseline = 90.0 + f64::from(row) * 13.0;
            [placed(line, 72.0, baseline), placed(line, 320.0, baseline)]
        })
        .collect();

    assert!(read(&sheet(texts)).is_empty());
}

#[test]
fn a_list_with_hanging_marks_is_no_table() {
    let items = [
        "The class has a central purpose that its name describes well.",
        "Its interface keeps the details of the work out of sight.",
        "No other class has to know how the data inside is kept.",
        "What does not belong to the class has been moved out of it.",
        "The routines of the class are whole enough for what it does.",
        "It is small enough to be read and understood in one sitting.",
    ];
    let mut texts = prose(100.0);
    for (row, item) in items.into_iter().enumerate() {
        let baseline = 200.0 + row as f64 * 15.0;
        texts.push(placed("•", 72.0, baseline));
        texts.push(placed(item, 90.0, baseline));
    }
    texts.extend(prose(320.0));

    assert!(read(&sheet(texts)).is_empty());
}

#[test]
fn a_page_without_texts_has_no_table() {
    let across = vec![Rule {
        pos: 100.0,
        start: 72.0,
        end: 540.0,
    }];
    let empty = Sheet {
        across,
        ..sheet(Vec::new())
    };

    assert!(read(&empty).is_empty());
}
