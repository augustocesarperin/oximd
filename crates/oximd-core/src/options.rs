use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DEFAULT_CHUNK_MAX_CHARS: usize = 3_200;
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
    ($choice:ident { $($(#[$default:meta])? $value:ident = $name:literal $(| $alias:literal)*),+ $(,)? }) => {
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
                    $($name $(| $alias)* => Ok(Self::$value),)+
                    _ => Err(UnknownChoice(Self::NAMES)),
                }
            }
        }
    };
}

choice!(Mode {
    #[default]
    Standard = "standard",
    Clean = "clean" | "ai",
    Fast = "fast",
});

choice!(OcrMode {
    #[default]
    Off = "off",
    Glyphs = "glyphs",
    Auto = "auto",
    Force = "force",
});

choice!(OcrBackend {
    #[default]
    Auto = "auto",
    Tesseract = "tesseract",
});

choice!(Profile {
    Fast = "fast",
    #[default]
    Quality = "quality",
});

choice!(ContentMode {
    #[default]
    Preserve = "preserve",
    Smart = "smart",
    Llm = "llm",
});

impl OcrMode {
    pub fn reads_pages(self) -> bool {
        matches!(self, Self::Auto | Self::Force)
    }
}

impl ContentMode {
    pub fn tidies_the_text(self) -> bool {
        self != Self::Preserve
    }

    pub fn keeps_contents_pages(self) -> bool {
        self != Self::Llm
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Options {
    pub ocr_mode: OcrMode,
    pub ocr_backend: OcrBackend,
    pub ocr_language: Option<String>,
    pub tesseract_data_dir: Option<String>,
    pub profile: Profile,
    pub content_mode: ContentMode,
    pub preview_only: bool,
    pub caps_to_headings: bool,
    pub defragment_short: bool,
    pub heading_size_ratio: f64,
    pub orphan_max_len: usize,
    pub remove_headers_footers: bool,
    pub insert_page_breaks: bool,
    pub export_images: bool,
    pub export_json: bool,
    pub export_chunks: bool,
    pub export_audit: bool,
    pub strict_quality: bool,
    pub quality_notice: bool,
    pub chunk_max_chars: usize,
    pub chunk_max_tokens: usize,
    pub chunk_merge_peers: bool,
    pub ai_rag: bool,
    pub strict_embed: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ocr_mode: OcrMode::default(),
            ocr_backend: OcrBackend::default(),
            ocr_language: None,
            tesseract_data_dir: None,
            profile: Profile::default(),
            content_mode: ContentMode::default(),
            preview_only: false,
            caps_to_headings: true,
            defragment_short: true,
            heading_size_ratio: 1.15,
            orphan_max_len: 45,
            remove_headers_footers: true,
            insert_page_breaks: false,
            export_images: false,
            export_json: false,
            export_chunks: false,
            export_audit: false,
            strict_quality: false,
            quality_notice: false,
            chunk_max_chars: DEFAULT_CHUNK_MAX_CHARS,
            chunk_max_tokens: DEFAULT_CHUNK_MAX_TOKENS,
            chunk_merge_peers: true,
            ai_rag: false,
            strict_embed: false,
        }
    }
}

impl Options {
    pub fn of(mode: Mode) -> Self {
        let (profile, content_mode) = match mode {
            Mode::Standard => (Profile::Quality, ContentMode::Preserve),
            Mode::Clean => (Profile::Quality, ContentMode::Smart),
            Mode::Fast => (Profile::Fast, ContentMode::Preserve),
        };
        Self {
            profile,
            content_mode,
            ..Self::default()
        }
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
