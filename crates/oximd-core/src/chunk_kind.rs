use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChunkKind {
    #[default]
    SectionText,
    List,
    Caption,
    Footnote,
    Code,
    Table,
}

impl ChunkKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SectionText => "section_text",
            Self::List => "list",
            Self::Caption => "caption",
            Self::Footnote => "footnote",
            Self::Code => "code",
            Self::Table => "table",
        }
    }

    pub const fn is_atomic(self) -> bool {
        matches!(self, Self::Code | Self::Table)
    }
}

impl fmt::Display for ChunkKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::ChunkKind;

    #[test]
    fn serializes_as_its_name() {
        for kind in [
            ChunkKind::SectionText,
            ChunkKind::List,
            ChunkKind::Caption,
            ChunkKind::Footnote,
            ChunkKind::Code,
            ChunkKind::Table,
        ] {
            let json = serde_json::to_string(&kind).unwrap();
            assert_eq!(json, format!("\"{kind}\""));
        }
    }
}
