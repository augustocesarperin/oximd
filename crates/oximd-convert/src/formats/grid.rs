const SMALL_GRID: usize = 1 << 16;
const MAX_GRID_TO_CELLS: usize = 64;

pub(crate) struct Cell {
    pub(crate) text: String,
    pub(crate) across: usize,
    pub(crate) down: usize,
}

pub(crate) fn grid_of(rows: &[Vec<Cell>]) -> Option<Vec<Vec<String>>> {
    let cells: usize = rows.iter().map(Vec::len).sum();
    let most = SMALL_GRID.max(cells * MAX_GRID_TO_CELLS);
    let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows.len());
    let mut covered: Vec<usize> = Vec::new();
    for row in rows {
        let mut line: Vec<String> = Vec::new();
        for cell in row {
            while let Some(rows) = covered.get_mut(line.len()).filter(|rows| **rows > 0) {
                *rows -= 1;
                line.push(String::new());
            }
            let start = line.len();
            line.push(cell.text.clone());
            line.resize(start + cell.across, String::new());
            covered.resize(covered.len().max(line.len()), 0);
            covered[start..line.len()].fill(cell.down - 1);
            if covered.len() * rows.len() > most {
                return None;
            }
        }
        for rows in &mut covered[line.len()..] {
            *rows = rows.saturating_sub(1);
        }
        grid.push(line);
    }
    grid.retain(|line| line.iter().any(|text| !text.is_empty()));
    for line in &mut grid {
        line.resize(covered.len(), String::new());
    }
    let is_used: Vec<bool> = (0..covered.len())
        .map(|column| grid.iter().any(|line| !line[column].is_empty()))
        .collect();
    for line in &mut grid {
        let mut is_used = is_used.iter();
        line.retain(|_| is_used.next() == Some(&true));
    }
    Some(grid)
}
