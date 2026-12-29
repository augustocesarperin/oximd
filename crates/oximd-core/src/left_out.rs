use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOutReason {
    PageNumber,
    NumberedEdge,
    RepeatedLine,
    RunningTitle,
    Margin,
    DetachedScript,
    Hidden,
}

impl LeftOutReason {
    pub fn explains_missing_words(self) -> bool {
        !matches!(self, Self::DetachedScript | Self::Hidden)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeftOutLine {
    pub page: usize,
    pub text: String,
    pub reason: LeftOutReason,
}
