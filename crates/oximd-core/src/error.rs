use std::fmt;
use std::io;
use std::path::PathBuf;

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    NotFound(PathBuf),
    Io(io::Error),
    NotPdf,
    PasswordRequired,
    WrongPassword,
    UnsupportedEncryption,
    Damaged(String),
    MissingTool(&'static str),
    Ocr(String),
    Conversion(String),
}

impl Error {
    pub fn launching(tool: &'static str, err: io::Error) -> Self {
        if err.kind() == io::ErrorKind::NotFound {
            Self::MissingTool(tool)
        } else {
            Self::Io(err)
        }
    }

    pub fn opening(path: impl Into<PathBuf>, err: io::Error) -> Self {
        if err.kind() == io::ErrorKind::NotFound {
            Self::NotFound(path.into())
        } else {
            Self::Io(err)
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "input_not_found",
            Self::Io(err) if err.kind() == io::ErrorKind::PermissionDenied => "permission_denied",
            Self::Io(_) => "io_error",
            Self::NotPdf => "not_a_pdf",
            Self::PasswordRequired | Self::WrongPassword => "encrypted_pdf",
            Self::UnsupportedEncryption => "unsupported_encryption",
            Self::Damaged(_) => "damaged_pdf",
            Self::MissingTool(_) => "external_tool_missing",
            Self::Ocr(_) => "ocr_failure",
            Self::Conversion(_) => "conversion_failure",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => write!(f, "file not found: {}", path.display()),
            Self::Io(err) => err.fmt(f),
            Self::NotPdf => {
                f.write_str("the file is not a PDF, Word, Excel, PowerPoint, EPUB or HTML document, nor a picture")
            }
            Self::PasswordRequired => f.write_str("the PDF is encrypted and needs a password"),
            Self::WrongPassword => f.write_str("the password does not open this PDF"),
            Self::UnsupportedEncryption => {
                f.write_str("the PDF uses an encryption scheme that cannot be read")
            }
            Self::Damaged(detail) => write!(f, "the PDF is damaged beyond repair: {detail}"),
            Self::MissingTool(tool) => write!(f, "{tool} is not installed or not on PATH"),
            Self::Ocr(detail) => write!(f, "OCR failed: {detail}"),
            Self::Conversion(detail) => f.write_str(detail),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<String> for Error {
    fn from(detail: String) -> Self {
        Self::Conversion(detail)
    }
}

impl From<&str> for Error {
    fn from(detail: &str) -> Self {
        Self::Conversion(detail.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_stable_and_permission_errors_are_told_apart() {
        let denied = Error::from(io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(denied.kind(), "permission_denied");
        assert_eq!(Error::from(io::Error::other("disk")).kind(), "io_error");
        assert_eq!(Error::PasswordRequired.kind(), "encrypted_pdf");
        assert_eq!(Error::from("boom").to_string(), "boom");
    }
}
