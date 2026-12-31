use super::*;

#[test]
fn a_back_of_book_index_is_read_one_column_after_the_other() {
    let left = [
        "abstraction layers, 5, 38",
        "accessor methods, 112",
        "addition operator, 26",
        "aliases for modules, 152",
        "alice.py example, 197-199",
        "arguments, keyword, 134",
        "arithmetic rounding, 26",
        "assertion messages, 210",
    ];
    let right = [
        "bullets in a game, 246-252",
        "collision checks, 268",
        "deleting old bullets, 250",
        "firing more bullets, 249",
        "making larger bullets, 270",
        "settings for bullets, 247",
        "speeding up bullets, 271",
        "buttons that start, 280",
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, (l, r)) in left.iter().zip(right).enumerate() {
        let y = 700 - 11 * row;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm ({l}) Tj 1 0 0 1 300 {y} Tm ({r}) Tj "
        ));
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let entries: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert_eq!(entries.len(), left.len() + right.len(), "{entries:?}");
    let expected: Vec<&str> = left.iter().chain(&right).copied().collect();
    assert_eq!(entries, expected);
}

#[test]
fn an_index_set_with_page_numbers_apart_and_offset_columns_is_read_by_column() {
    let left = [
        ("accessibility, ", "59"),
        ("accidental complexity, ", "354"),
        ("accountability, ", "61"),
        ("achievability, ", "60"),
        ("ACID transactions, ", "132"),
        ("adaptability, ", "62"),
        ("administrators (network), ", "129"),
        ("ADR-tools, ", "285"),
    ];
    let right = [
        ("Ambulance pattern, ", "312"),
        ("analyzability, ", "62"),
        ("animations provided by tools, ", "321"),
        ("Apache Camel, ", "186"),
        ("Apache Ignite, ", "213"),
        ("Apache Kafka, ", "146"),
        ("Apache ODE, ", "186"),
        ("Apache Zookeeper, ", "157"),
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, ((lt, lp), (rt, rp))) in left.iter().zip(right).enumerate() {
        let y = 400.0 - 10.8 * row as f64;
        let side = y + 2.5;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm [({lt}) -20 ({lp})] TJ 1 0 0 1 260 {side} Tm [({rt}) -20 ({rp})] TJ "
        ));
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let text = text_of(pages);
    let position = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle} in {text}"))
    };
    assert!(
        position("ADR-tools") < position("Ambulance pattern"),
        "{text}"
    );
}

#[test]
fn an_index_entry_whose_page_number_wraps_onto_an_indented_line_stays_one_block() {
    let left: [(f64, &str); 8] = [
        (72.0, "alternative constructor for, 251"),
        (72.0, "classmethod vs. staticmethod decorators,"),
        (84.0, "252"),
        (72.0, "formatted displays, 253"),
        (72.0, "functional, 32, 49, 62, 75, 108,"),
        (84.0, "110"),
        (72.0, "overriding class attributes, 267"),
        (72.0, "private attributes, 262"),
    ];
    let right = [
        "Ambulance pattern, 312",
        "analyzability, 62",
        "animations provided by tools, 321",
        "Apache Camel, 186",
        "Apache Ignite, 213",
        "Apache Kafka, 146",
        "Apache ODE, 186",
        "Apache Zookeeper, 157",
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, ((x, entry), other)) in left.iter().zip(right).enumerate() {
        let y = 700.0 - 10.8 * row as f64;
        stream.push_str(&format!(
            "1 0 0 1 {x} {y} Tm ({entry}) Tj 1 0 0 1 300 {y} Tm ({other}) Tj "
        ));
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert!(
        blocks.contains(&"classmethod vs. staticmethod decorators,\n252"),
        "{blocks:?}"
    );
    assert!(blocks.contains(&"formatted displays, 253"), "{blocks:?}");
    assert!(
        blocks.contains(&"functional, 32, 49, 62, 75, 108,\n110"),
        "{blocks:?}"
    );
}

#[test]
fn an_index_set_in_three_columns_is_read_one_column_after_the_other() {
    let columns = [
        [
            "checklists for it, 484",
            "coding standards, 483",
            "comparison of kinds, 495",
            "costs of defects, 490",
            "egos of programmers, 490",
            "formal inspections, 491",
        ],
        [
            "definition of terms, 485",
            "layout with braces, 738",
            "nested too deeply, 333",
            "rewriting a routine, 437",
            "testing by units, 512",
            "tracing with a log, 523",
        ],
        [
            "Pareto Principle, 592",
            "passing parameters, 333",
            "patterns of design, 103",
            "peer reviews, 480",
            "performance goals, 587",
            "pointers to nothing, 323",
        ],
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for row in 0..6 {
        let y = 700.0 - 10.8 * row as f64;
        for (column, entries) in columns.iter().enumerate() {
            let x = 72.0 + 142.0 * column as f64;
            stream.push_str(&format!("1 0 0 1 {x} {y} Tm ({}) Tj ", entries[row]));
        }
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    let expected: Vec<&str> = columns.iter().flatten().copied().collect();
    assert_eq!(blocks, expected);
}

#[test]
fn an_index_column_full_of_cross_references_is_still_split_from_its_neighbour() {
    let first: [(f64, &str); 10] = [
        (72.0, "objects, 85"),
        (80.0, "classes and, 86"),
        (80.0, "identifying, 88. See"),
        (88.0, "also inheritance"),
        (72.0, "offensive programming, 206"),
        (72.0, "operating systems"),
        (80.0, "costs of, 590. See"),
        (88.0, "also performance"),
        (72.0, "optimization, 840"),
        (72.0, "oracles, software, 851"),
    ];
    let second = [
        "definition of, 485",
        "layout with braces, 738",
        "nested too deeply, 333",
        "rewriting a loop, 437",
        "testing by units, 512",
        "timing of runs, 515",
        "tracing with a log, 523",
        "tuning for speed, 587",
        "typing of names, 590",
        "unrolling of loops, 618",
    ];
    let third = [
        "Pareto Principle, 592",
        "passing parameters, 333",
        "patterns of design, 103",
        "peer reviews, 480",
        "performance goals, 587",
        "pointers to data, 323",
        "portability of code, 98",
        "postconditions, 221",
        "precedence of signs, 734",
        "preconditions, 221",
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, ((x, entry), (middle, last))) in
        first.iter().zip(second.iter().zip(third)).enumerate()
    {
        let y = 700.0 - 10.8 * row as f64;
        stream.push_str(&format!(
            "1 0 0 1 {x} {y} Tm ({entry}) Tj 1 0 0 1 214 {y} Tm ({middle}) Tj 1 0 0 1 356 {y} Tm ({last}) Tj "
        ));
    }
    stream.push_str("ET");
    let text = extract_stream(stream.as_bytes())[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle}: {text}"))
    };
    assert!(
        at("oracles, software, 851") < at("definition of, 485"),
        "{text}"
    );
    assert!(
        at("unrolling of loops, 618") < at("Pareto Principle, 592"),
        "{text}"
    );
}

#[test]
fn an_index_whose_letters_are_kerned_apart_is_still_read_by_column() {
    let left = [
        "abstract classes, 86",
        "access routines, 340",
        "accuracy of numbers, 464",
        "Ada, a language, 63",
        "adaptability, 464",
        "aliasing of names, 336",
    ];
    let right = [
        "parameters by name, 179",
        "parentheses, extra, 737",
        "Pareto Principle, 592",
        "passing parameters, 333",
        "patterns of design, 103",
        "peer reviews, 480",
    ];
    let kerned = |entry: &str| {
        entry
            .chars()
            .map(|ch| format!("({ch})"))
            .collect::<Vec<_>>()
            .join(" 12 ")
    };
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, (entry, other)) in left.iter().zip(right).enumerate() {
        let y = 700.0 - 10.8 * row as f64;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm ({entry}) Tj 1 0 0 1 300 {y} Tm [{}] TJ ",
            kerned(other)
        ));
    }
    stream.push_str("ET");
    let text = extract_stream(stream.as_bytes())[0]
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle}: {text}"))
    };
    assert!(
        at("aliasing of names, 336") < at("parameters by name, 179"),
        "{text}"
    );
}

#[test]
fn an_index_entry_keeps_its_wrapped_page_number_set_in_another_font() {
    let left: [(&str, f64, f64, &str); 10] = [
        ("F1", 9.0, 72.0, "special characters, 211"),
        ("F1", 9.0, 72.0, "specification, architectural, 43"),
        ("F3", 7.5, 72.0, "functional, 32, 49, 62, 75, 108,"),
        ("F1", 9.0, 84.0, "110"),
        ("F1", 9.0, 72.0, "interface of a module, 75"),
        ("F2", 11.0, 72.0, "T"),
        ("F1", 9.0, 72.0, "tables of decisions, 12"),
        ("F1", 9.0, 72.0, "technical debt, 14, 210"),
        ("F1", 9.0, 72.0, "technology radar, 305"),
        ("F1", 9.0, 72.0, "testability of parts, 81"),
    ];
    let right = [
        "Ambulance pattern, 312",
        "analyzability, 62",
        "animations provided by tools, 321",
        "Apache Camel, 186",
        "Apache Ignite, 213",
        "Apache Kafka, 146",
        "Apache ODE, 186",
        "Apache Zookeeper, 157",
        "application services, 131",
        "architecture by teams, 94",
    ];
    let mut stream = String::from("BT ");
    for (row, ((font, size, x, entry), other)) in left.iter().zip(right).enumerate() {
        let y = 700.0 - 10.8 * row as f64;
        stream.push_str(&format!(
            "/{font} {size} Tf 1 0 0 1 {x} {y} Tm ({entry}) Tj /F1 9 Tf 1 0 0 1 320 {y} Tm ({other}) Tj "
        ));
    }
    stream.push_str("ET");
    let pages = extract_stream(stream.as_bytes());
    let blocks: Vec<&str> = pages[0].iter().map(|block| block.text.as_str()).collect();
    assert!(
        blocks.contains(&"functional, 32, 49, 62, 75, 108,\n110"),
        "{blocks:?}"
    );
    assert!(blocks.contains(&"interface of a module, 75"), "{blocks:?}");
    assert!(blocks.contains(&"T"), "{blocks:?}");
}

#[test]
fn equations_side_by_side_ending_in_small_numbers_are_not_an_index() {
    let rows = [
        ("R1: A + B -> C, 1", "R5: A + D -> B, 2"),
        ("R2: A + C -> D, 2", "R6: B + C -> A, 1"),
        ("R3: B + C -> A, 1", "R7: C + D -> B, 2"),
        ("R4: C + D -> B, 2", "R8: D + A -> C, 1"),
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, (left, right)) in rows.iter().enumerate() {
        let y = 700 - 11 * row;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm ({left}) Tj 1 0 0 1 200 {y} Tm ({right}) Tj "
        ));
    }
    stream.push_str("ET");
    let blocks: Vec<String> = extract_stream(stream.as_bytes())[0]
        .iter()
        .map(|block| block.text.clone())
        .collect();
    assert!(
        blocks.iter().all(|block| !block.starts_with("R5")),
        "{blocks:?}"
    );
}

#[test]
fn a_table_whose_rows_end_in_figures_is_not_read_as_an_index() {
    let rows = [
        ("ADDPS x,x", "1 3 0.5"),
        ("ANDPS x,x", "1 1 0.33"),
        ("CMPPS x,x", "1 4 0.5"),
        ("DIVPS x,x", "1 11 4"),
        ("MAXPS x,x", "1 4 1"),
        ("MULPS x,x", "1 4 0.5"),
    ];
    let mut stream = String::from("BT /F1 9 Tf ");
    for (row, (name, figures)) in rows.iter().enumerate() {
        let y = 700 - 11 * row;
        stream.push_str(&format!(
            "1 0 0 1 72 {y} Tm ({name}) Tj 1 0 0 1 300 {y} Tm ({figures}) Tj "
        ));
    }
    stream.push_str("ET");
    let text = text_of(extract_stream(stream.as_bytes()));
    assert!(
        text.replace(" | ", " ").contains("ADDPS x,x 1 3 0.5"),
        "{text}"
    );
}

#[test]
fn index_columns_are_not_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (heap 36) Tj 150 0 Td (literal 82, 84) Tj           -150 -14 Td (iterator 12-14) Tj 150 0 Td (macro 90) Tj           -150 -14 Td (lifetime 51, 58) Tj 150 0 Td (module 7) Tj ET",
    );
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}

#[test]
fn index_letter_headings_do_not_make_it_a_table() {
    let pages = extract_stream(
        b"BT /F1 10 Tf 72 700 Td (G) Tj 150 0 Td (hash map, 88) Tj           -150 -14 Td (generics, 120) Tj 150 0 Td (heap, 36) Tj           -150 -14 Td (glob imports, 75) Tj 150 0 Td (hygiene, 301) Tj           -150 -14 Td (graph, 64) Tj 150 0 Td (hyper, 210) Tj ET",
    );
    assert!(crate::detect_tables_on_page(&pages[0]).is_empty());
}
