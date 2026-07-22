use oximd_core::StructuredBlockInput;
use rayon::prelude::*;

#[derive(Debug, Clone)]
pub struct NativeTable {
    pub bbox: Option<(f64, f64, f64, f64)>,
    pub cells: Vec<Vec<String>>,
    pub score: f64,
}

pub fn extract_tables_from_pages(
    pages: &[Vec<StructuredBlockInput>],
) -> Vec<(usize, Vec<NativeTable>)> {
    pages
        .par_iter()
        .enumerate()
        .filter_map(|(page_index, page)| {
            let tables = detect_tables_on_page(page);
            if tables.is_empty() {
                None
            } else {
                Some((page_index, tables))
            }
        })
        .collect()
}

pub fn detect_tables_on_page(page: &[StructuredBlockInput]) -> Vec<NativeTable> {
    let mut cells: Vec<(f64, f64, f64, f64, String)> = Vec::new();
    for block in page {
        let text = block.1.trim();
        if text.is_empty() || text.chars().count() > 96 {
            continue;
        }
        let Some((x0, y0, x1, y1)) = block.5 else {
            continue;
        };
        if (y1 - y0).abs() > 48.0 {
            continue;
        }
        cells.push((x0, y0, x1, y1, text.to_string()));
    }
    if cells.len() < 6 {
        return Vec::new();
    }
    cells.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
    });
    let mut ys: Vec<f64> = cells.iter().map(|c| c.1).collect();
    ys.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let mut row_ys: Vec<f64> = Vec::new();
    for y in ys {
        if row_ys
            .last()
            .map(|prev| (prev - y).abs() > 6.0)
            .unwrap_or(true)
        {
            row_ys.push(y);
        }
    }
    if row_ys.len() < 2 {
        return Vec::new();
    }
    let mut xs: Vec<f64> = cells.iter().map(|c| c.0).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut col_xs: Vec<f64> = Vec::new();
    for x in xs {
        if col_xs
            .last()
            .map(|prev| (x - prev).abs() > 18.0)
            .unwrap_or(true)
        {
            col_xs.push(x);
        }
    }
    if col_xs.len() < 2 {
        return Vec::new();
    }
    let mut grid: Vec<Vec<String>> = vec![vec![String::new(); col_xs.len()]; row_ys.len()];
    let mut bbox: Option<(f64, f64, f64, f64)> = None;
    let mut filled = 0usize;
    for (x0, y0, x1, y1, text) in &cells {
        let row = row_ys
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (*a - *y0)
                    .abs()
                    .partial_cmp(&(*b - *y0).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(0);
        let col = col_xs
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (*a - *x0)
                    .abs()
                    .partial_cmp(&(*b - *x0).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(0);
        if grid[row][col].is_empty() {
            grid[row][col] = text.clone();
            filled += 1;
        }
        bbox = Some(match bbox {
            Some((a0, b0, a1, b1)) => (a0.min(*x0), b0.min(*y0), a1.max(*x1), b1.max(*y1)),
            None => (*x0, *y0, *x1, *y1),
        });
    }
    let density = filled as f64 / (row_ys.len() * col_xs.len()) as f64;
    if density < 0.35 {
        return Vec::new();
    }
    vec![NativeTable {
        bbox,
        cells: grid,
        score: density,
    }]
}

pub fn apply_tables_to_page(
    page: &[StructuredBlockInput],
    tables: &[NativeTable],
) -> Vec<StructuredBlockInput> {
    if tables.is_empty() {
        return page.to_vec();
    }
    let mut out = page.to_vec();
    for table in tables {
        let text = table
            .cells
            .iter()
            .map(|row| row.join(" | "))
            .collect::<Vec<_>>()
            .join("\n");
        out.push(
            oximd_core::StructuredBlockRecord {
                index: out.len(),
                text,
                raw_lines: table.cells.iter().map(|row| row.join(" | ")).collect(),
                line_sizes: vec![11.0; table.cells.len()],
                lines: Vec::new(),
                bbox: table.bbox,
                table_grid: Some(table.cells.clone()),
                table_type: Some("spatial".to_string()),
                table_score: table.score,
                semantic_role: Some("table".to_string()),
            }
            .to_wire(),
        );
    }
    out
}
