use super::{fix_hyphenation_text, normalize_spaces, tighten_punctuation_spacing};

pub fn render_markdown_table(grid: &[Vec<String>]) -> Vec<String> {
    if grid.is_empty() {
        return Vec::new();
    }
    let normalized_grid = normalize_markdown_table_grid(grid);
    let n_cols = normalized_grid
        .iter()
        .map(|row| row.len())
        .max()
        .unwrap_or(0);
    if n_cols == 0 {
        return Vec::new();
    }

    let alignments = {
        let inferred = infer_column_alignments(normalized_grid.as_slice());
        if inferred.len() == n_cols {
            inferred
        } else {
            vec!["left"; n_cols]
        }
    };
    let mut separator_line = String::new();
    separator_line.push('|');
    for align in &alignments {
        separator_line.push(' ');
        separator_line.push_str(match *align {
            "right" => "---:",
            "center" => ":---:",
            _ => ":---",
        });
        separator_line.push(' ');
        separator_line.push('|');
    }

    let mut lines = Vec::with_capacity(grid.len() + 2);
    lines.push(render_markdown_table_row(
        normalized_grid.first().unwrap(),
        n_cols,
    ));
    lines.push(separator_line);
    for row in normalized_grid.iter().skip(1) {
        lines.push(render_markdown_table_row(row, n_cols));
    }
    lines.push(String::new());
    lines
}

pub fn estimate_table_row_capacity(row: &[String], n_cols: usize) -> usize {
    let cell_bytes = row
        .iter()
        .take(n_cols)
        .map(|cell| cell.len().saturating_mul(2) + 2)
        .sum::<usize>();
    1 + n_cols.saturating_mul(3) + cell_bytes
}

fn infer_column_alignments(grid: &[Vec<String>]) -> Vec<&'static str> {
    if grid.len() < 2 {
        return Vec::new();
    }
    let n_cols = grid.first().map(|row| row.len()).unwrap_or(0);
    let mut alignments = Vec::with_capacity(n_cols);
    for col_idx in 0..n_cols {
        let mut numeric_count = 0usize;
        let mut total_count = 0usize;
        for row in grid.iter().skip(1) {
            let Some(cell) = row.get(col_idx) else {
                continue;
            };
            let cell = cell.trim();
            if cell.is_empty() {
                continue;
            }
            total_count += 1;
            if cell_looks_numeric_for_alignment(cell) {
                numeric_count += 1;
            }
        }
        if total_count > 0 && (numeric_count as f64 / total_count as f64) > 0.7 {
            alignments.push("right");
        } else {
            alignments.push("left");
        }
    }
    alignments
}

fn cell_looks_numeric_for_alignment(cell: &str) -> bool {
    let trimmed = cell.trim();
    if trimmed.is_empty() {
        return false;
    }

    let mut clean = String::with_capacity(trimmed.len());
    let mut saw_content = false;
    let mut skipped_sign = false;
    for ch in trimmed.chars() {
        match ch {
            ',' | '$' | '%' | '(' | ')' => {}
            '+' | '-' if !saw_content && !skipped_sign => {
                skipped_sign = true;
            }
            ch if ch.is_whitespace() && !saw_content => {}
            _ => {
                clean.push(ch);
                saw_content = true;
            }
        }
    }

    clean.trim().parse::<f64>().is_ok()
}

fn push_normalized_escaped_markdown(out: &mut String, text: &str) {
    let raw = text.trim();
    if matches!(raw, "|" | "||" | "¦") {
        return;
    }
    if raw.is_ascii()
        && !raw.bytes().any(|byte| {
            matches!(
                byte,
                b'\\' | b'`' | b'*' | b'_' | b'{' | b'[' | b'}' | b']' | b'<' | b'>' | b'|'
            )
        })
    {
        out.push_str(raw);
        return;
    }
    for ch in raw.chars() {
        match ch {
            '\u{2018}' | '\u{2019}' => out.push('\''),
            '\u{201c}' | '\u{201d}' => out.push('"'),
            '\u{2013}' | '\u{2014}' => out.push('-'),
            '\u{2026}' => out.push_str("..."),
            '\\' | '`' | '*' | '_' | '{' | '[' | '}' | ']' | '<' | '>' | '|' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
}

fn normalize_markdown_table_grid(grid: &[Vec<String>]) -> Vec<Vec<String>> {
    let n_cols = grid.iter().map(|row| row.len()).max().unwrap_or(0);
    if n_cols == 0 {
        return Vec::new();
    }

    let mut normalized: Vec<Vec<String>> = grid
        .iter()
        .map(|row| {
            let mut padded = row.clone();
            padded.resize(n_cols, String::new());
            padded
        })
        .collect();

    if let Some(header) = normalized.first_mut() {
        for col_idx in 0..header.len() {
            if header[col_idx].trim().is_empty() && col_idx > 0 {
                header[col_idx] = header[col_idx - 1].clone();
            }
        }
    }

    normalized
}

fn push_markdown_table_cell(out: &mut String, text: &str) {
    let normalized_breaks = text
        .replace("<br />", "\n")
        .replace("<br/>", "\n")
        .replace("<br>", "\n");
    let normalized_breaks = fix_hyphenation_text(&normalized_breaks);
    let segments: Vec<String> = normalized_breaks
        .lines()
        .map(|segment| {
            repair_markdown_table_cell_overrepairs(
                normalize_spaces(&tighten_punctuation_spacing(segment)).as_str(),
            )
        })
        .filter(|segment| !segment.trim().is_empty())
        .collect();

    if segments.is_empty() {
        return;
    }

    for (index, segment) in segments.iter().enumerate() {
        if index > 0 {
            out.push_str("<br>");
        }
        push_normalized_escaped_markdown(out, segment);
    }
}

fn render_markdown_table_row(row: &[String], n_cols: usize) -> String {
    let mut out = String::new();
    out.push('|');
    for col_idx in 0..n_cols {
        out.push(' ');
        if let Some(cell) = row.get(col_idx) {
            push_markdown_table_cell(&mut out, cell);
        }
        out.push(' ');
        out.push('|');
    }
    out
}

pub(crate) fn repair_markdown_table_cell_overrepairs(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return String::new();
    }

    if tokens.len() == 2 && looks_like_split_titlecase_table_cell(tokens[0], tokens[1]) {
        return format!("{}{}", tokens[0], tokens[1]);
    }

    tokens.join(" ")
}

fn looks_like_split_titlecase_table_cell(left: &str, right: &str) -> bool {
    if !(2..=12).contains(&left.chars().count()) || right.chars().count() != 1 {
        return false;
    }
    let mut left_chars = left.chars();
    let Some(first) = left_chars.next() else {
        return false;
    };
    first.is_ascii_uppercase()
        && left_chars.all(|ch| ch.is_ascii_lowercase())
        && right.chars().all(|ch| ch.is_ascii_lowercase())
}

pub(crate) enum BoxDrawingPiece {
    Prose(Vec<String>),
    Table(Vec<Vec<String>>),
}

const BOX_VERTICAL: char = '│';

fn is_box_ruler_line(text: &str) -> bool {
    let mut seen_horizontal = false;
    for ch in text.chars() {
        match ch {
            '═' | '─' | '━' | '╪' | '┼' | '╬' | '┬' | '┴' | '╤' | '╧' | '╞' | '╡' | '├' | '┤'
            | '┌' | '┐' | '└' | '┘' | '╔' | '╗' | '╚' | '╝' | '╠' | '╣' | '╦' | '╩' | '+' | '-'
            | '=' => seen_horizontal = true,
            BOX_VERTICAL | '║' => {}
            c if c.is_whitespace() => {}
            _ => return false,
        }
    }
    seen_horizontal
}

fn box_row_cells(text: &str) -> Option<Vec<String>> {
    if !text.contains(BOX_VERTICAL) || is_box_ruler_line(text) {
        return None;
    }
    let trimmed = text.trim_matches(|c: char| c == '║' || c.is_whitespace());
    let mut cells: Vec<String> = trimmed
        .split(BOX_VERTICAL)
        .map(|cell| cell.trim().to_string())
        .collect();
    while cells.first().is_some_and(|cell| cell.is_empty()) {
        cells.remove(0);
    }
    while cells.last().is_some_and(|cell| cell.is_empty()) {
        cells.pop();
    }
    if cells.is_empty() {
        return None;
    }
    Some(cells)
}

pub(crate) fn extract_box_drawing_table_pieces(
    rendered_lines: &[String],
) -> Option<Vec<BoxDrawingPiece>> {
    let mut pieces: Vec<BoxDrawingPiece> = Vec::new();
    let mut prose: Vec<String> = Vec::new();
    let mut run_rows: Vec<Vec<String>> = Vec::new();
    let mut run_lines: Vec<String> = Vec::new();
    let mut found_table = false;

    let flush_run = |run_rows: &mut Vec<Vec<String>>,
                     run_lines: &mut Vec<String>,
                     prose: &mut Vec<String>,
                     pieces: &mut Vec<BoxDrawingPiece>,
                     found_table: &mut bool| {
        let multi_cell_rows = run_rows.iter().filter(|row| row.len() >= 2).count();
        if run_rows.len() >= 2 && multi_cell_rows >= 2 {
            if !prose.is_empty() {
                pieces.push(BoxDrawingPiece::Prose(std::mem::take(prose)));
            }
            pieces.push(BoxDrawingPiece::Table(std::mem::take(run_rows)));
            *found_table = true;
        } else {
            prose.append(run_lines);
            run_rows.clear();
        }
        run_lines.clear();
    };

    for line in rendered_lines {
        if let Some(cells) = box_row_cells(line) {
            run_rows.push(cells);
            run_lines.push(line.clone());
        } else if is_box_ruler_line(line) && !run_rows.is_empty() {
            run_lines.push(line.clone());
        } else {
            flush_run(
                &mut run_rows,
                &mut run_lines,
                &mut prose,
                &mut pieces,
                &mut found_table,
            );
            prose.push(line.clone());
        }
    }
    flush_run(
        &mut run_rows,
        &mut run_lines,
        &mut prose,
        &mut pieces,
        &mut found_table,
    );
    if !prose.is_empty() {
        pieces.push(BoxDrawingPiece::Prose(prose));
    }

    if found_table { Some(pieces) } else { None }
}

#[cfg(test)]
mod box_drawing_tests {
    use super::*;

    fn lines(items: &[&str]) -> Vec<String> {
        items.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn psql_result_set_becomes_table_with_surrounding_prose() {
        let input = lines(&[
            "Here's the result of our query:",
            "date │ shares │ trades",
            "════════════╪═════════════════╪═════════════",
            "2017-02-01 │ 1,161,001,502 │ 5,217,859",
            "2017-02-02 │ 1,128,144,760 │ 4,586,343",
            "(2 rows)",
        ]);
        let pieces = extract_box_drawing_table_pieces(&input).expect("table run expected");
        assert_eq!(pieces.len(), 3);
        match &pieces[0] {
            BoxDrawingPiece::Prose(p) => {
                assert_eq!(p, &lines(&["Here's the result of our query:"]))
            }
            BoxDrawingPiece::Table(_) => panic!("expected leading prose"),
        }
        match &pieces[1] {
            BoxDrawingPiece::Table(grid) => {
                assert_eq!(grid.len(), 3, "ruler dropped, three data/header rows");
                assert_eq!(grid[0], vec!["date", "shares", "trades"]);
                assert_eq!(grid[1], vec!["2017-02-01", "1,161,001,502", "5,217,859"]);
            }
            BoxDrawingPiece::Prose(_) => panic!("expected table run"),
        }
        match &pieces[2] {
            BoxDrawingPiece::Prose(p) => assert_eq!(p, &lines(&["(2 rows)"])),
            BoxDrawingPiece::Table(_) => panic!("expected trailing prose"),
        }
    }

    #[test]
    fn prose_without_box_drawing_returns_none() {
        let input = lines(&[
            "Ordinary paragraph text without any table content.",
            "A second line of the same paragraph.",
        ]);
        assert!(extract_box_drawing_table_pieces(&input).is_none());
    }

    #[test]
    fn single_box_row_is_not_a_table() {
        let input = lines(&[
            "The prompt shows date │ value pairs in its output.",
            "Normal prose continues here afterwards.",
        ]);
        assert!(extract_box_drawing_table_pieces(&input).is_none());
    }

    #[test]
    fn bordered_diagram_column_is_not_a_table() {
        let input = lines(&["│ box │", "│ art │"]);
        assert!(
            extract_box_drawing_table_pieces(&input).is_none(),
            "single-column bordered lines must not become a table"
        );
    }

    #[test]
    fn empty_interior_cells_are_preserved() {
        let input = lines(&[
            "code │ position │ note",
            "══════╪══════════╪══════",
            "MSC │ 1 │ winner",
            "HAM │ │ ¤",
        ]);
        let pieces = extract_box_drawing_table_pieces(&input).expect("table expected");
        let grid = pieces
            .iter()
            .find_map(|p| match p {
                BoxDrawingPiece::Table(g) => Some(g),
                BoxDrawingPiece::Prose(_) => None,
            })
            .expect("grid");
        assert_eq!(grid[2], vec!["HAM", "", "¤"]);
    }
}
