use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DEFAULT_CHUNK_MAX_TOKENS: usize = 700;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownChoice(&'static [&'static str]);

impl fmt::Display for UnknownChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "choose from: {}", self.0.join(", "))
    }
}

impl std::error::Error for UnknownChoice {}

macro_rules! choice {
    ($choice:ident { $($(#[$default:meta])? $value:ident = $name:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
        pub enum $choice {
            $($(#[$default])? #[serde(rename = $name)] $value),+
        }

        impl $choice {
            pub const ALL: &'static [Self] = &[$(Self::$value),+];
            pub const NAMES: &'static [&'static str] = &[$($name),+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$value => $name),+
                }
            }
        }

        impl fmt::Display for $choice {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl FromStr for $choice {
            type Err = UnknownChoice;

            fn from_str(name: &str) -> Result<Self, UnknownChoice> {
                match name.trim().to_ascii_lowercase().as_str() {
                    $($name => Ok(Self::$value),)+
                    _ => Err(UnknownChoice(Self::NAMES)),
                }
            }
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Standard,
    Clean,
    Fast,
}

choice!(OcrMode {
    Off = "off",
    #[default]
    Auto = "auto",
    Pictures = "pictures",
    Force = "force",
});

choice!(OcrBackend {
    #[default]
    Auto = "auto",
    Tesseract = "tesseract",
});

impl OcrMode {
    pub fn reads_pages(self) -> bool {
        self != Self::Off
    }

    pub fn reads_pictures(self) -> bool {
        matches!(self, Self::Pictures | Self::Force)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Options {
    pub mode: Mode,
    pub ai_rag: bool,
    pub ocr_mode: OcrMode,
    pub ocr_backend: OcrBackend,
    pub ocr_language: Option<String>,
    pub keep_headers_footers: bool,
    pub mark_pages: bool,
    pub export_images: bool,
    pub export_json: bool,
    pub export_chunks: bool,
    pub export_audit: bool,
    pub compare: bool,
    pub chunk_max_tokens: usize,
    pub strict_quality: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            ai_rag: false,
            ocr_mode: OcrMode::default(),
            ocr_backend: OcrBackend::default(),
            ocr_language: None,
            keep_headers_footers: false,
            mark_pages: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            export_audit: false,
            compare: false,
            chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            strict_quality: false,
        }
    }
}

impl Options {
    pub fn of(mode: Mode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }

    pub fn is_fast(&self) -> bool {
        self.mode == Mode::Fast
    }

    pub fn tidies_the_text(&self) -> bool {
        self.ai_rag || self.mode == Mode::Clean
    }

    pub fn cache_key(&self) -> Result<String, String> {
        let encoded = serde_json::to_vec(self).map_err(|err| err.to_string())?;
        let digest = Sha256::digest(&encoded);
        Ok(digest[..8]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    }
}
