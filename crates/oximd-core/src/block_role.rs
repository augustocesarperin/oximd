use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockRole {
    Heading(u8),
    Paragraph,
    List,
    Table,
    TableCell,
    Code,
    ListingSource,
    Caption,
    Footnote,
    Math,
    Byline,
    Affiliation,
    FigureText,
    DiagramLabels,
    PageEdge,
    Furniture,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoTitle {
    PartOfAText,
    DrawingLabel,
}
