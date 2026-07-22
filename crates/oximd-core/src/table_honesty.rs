use serde::{Deserialize, Serialize};

pub const TABLE_HONESTY_SCHEMA_VERSION: &str = "oximd.table_honesty.v1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct TableHonestyAuditOut {
    pub schema_version: String,
    pub grid_blocks: usize,
    pub grid_rows: usize,
    #[serde(default)]
    pub prose_column_demotions: usize,
    #[serde(default)]
    pub code_like_demotions: usize,
    #[serde(default)]
    pub md_pipe_rows: Option<usize>,
    #[serde(default)]
    pub large_document_scale: bool,
}

pub fn empty_table_honesty_audit(large_document_scale: bool) -> TableHonestyAuditOut {
    TableHonestyAuditOut {
        schema_version: TABLE_HONESTY_SCHEMA_VERSION.to_string(),
        grid_blocks: 0,
        grid_rows: 0,
        prose_column_demotions: 0,
        code_like_demotions: 0,
        md_pipe_rows: None,
        large_document_scale,
    }
}

pub fn count_markdown_pipe_rows(markdown: &str) -> usize {
    let mut in_fence = false;
    let mut count = 0usize;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() >= 3 {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_row_count_skips_prose() {
        let md = "# Title\n\nhello\n| a | b |\n| --- | --- |\n| 1 | 2 |\nplain\n";
        assert_eq!(count_markdown_pipe_rows(md), 3);
    }

    #[test]
    fn pipe_row_count_skips_fenced_code() {
        let md = "# T\n\n```\n| not | a | table |\n```\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n";
        assert_eq!(count_markdown_pipe_rows(md), 3);
    }
}
