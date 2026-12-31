use crate::Options;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertPaths {
    pub output_md: String,
    pub output_json: Option<String>,
    pub output_chunks: Option<String>,
    pub output_audit: Option<String>,
    pub output_compare: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConvertRequest {
    pub input: String,
    pub pdf_password: Option<String>,
    pub paths: ConvertPaths,
    pub options: Options,
}
