use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Heading,
    #[default]
    Paragraph,
    List,
    Table,
    Code,
    Caption,
    Footnote,
    Math,
    #[serde(rename = "furniture_like")]
    Furniture,
}

impl BlockKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Heading => "heading",
            Self::Paragraph => "paragraph",
            Self::List => "list",
            Self::Table => "table",
            Self::Code => "code",
            Self::Caption => "caption",
            Self::Footnote => "footnote",
            Self::Math => "math",
            Self::Furniture => "furniture_like",
        }
    }
}

impl fmt::Display for BlockKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::BlockKind;

    #[test]
    fn serializes_as_its_name() {
        for kind in [
            BlockKind::Heading,
            BlockKind::Paragraph,
            BlockKind::List,
            BlockKind::Table,
            BlockKind::Code,
            BlockKind::Caption,
            BlockKind::Footnote,
            BlockKind::Math,
            BlockKind::Furniture,
        ] {
            let json = serde_json::to_string(&kind).unwrap();
            assert_eq!(json, format!("\"{kind}\""));
        }
    }
}
