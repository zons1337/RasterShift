use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::Format;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Fast,
    #[default]
    Balanced,
    Smallest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct JpegOptions {
    pub quality: u8,
    pub progressive: bool,
    pub full_chroma: bool,
}

impl Default for JpegOptions {
    fn default() -> Self {
        Self {
            quality: 82,
            progressive: true,
            full_chroma: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebPOptions {
    pub lossless: bool,
    pub quality: u8,
    pub effort: Effort,
}

impl Default for WebPOptions {
    fn default() -> Self {
        Self {
            lossless: false,
            quality: 80,
            effort: Effort::Balanced,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PngOptions {
    pub effort: Effort,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BmpOptions {
    pub keep_transparency: bool,
}

impl Default for BmpOptions {
    fn default() -> Self {
        Self {
            keep_transparency: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SizeLimit {
    pub enabled: bool,
    pub kilobytes: u32,
}

impl Default for SizeLimit {
    fn default() -> Self {
        Self {
            enabled: false,
            kilobytes: 500,
        }
    }
}

impl SizeLimit {
    pub fn bytes(self) -> Option<u64> {
        self.enabled
            .then(|| u64::from(self.kilobytes.max(1)) * 1024)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResizeMode {
    #[default]
    Original,
    Percentage,
    Dimensions,
    Fit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dimension {
    #[default]
    Width,
    Height,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResizeOptions {
    pub mode: ResizeMode,
    pub percentage: u32,
    pub width: u32,
    pub height: u32,
    pub lock_aspect_ratio: bool,
    pub leading_dimension: Dimension,
    pub max_width: u32,
    pub max_height: u32,
    pub allow_upscaling: bool,
}

impl Default for ResizeOptions {
    fn default() -> Self {
        Self {
            mode: ResizeMode::Original,
            percentage: 50,
            width: 1920,
            height: 1080,
            lock_aspect_ratio: true,
            leading_dimension: Dimension::Width,
            max_width: 1920,
            max_height: 1920,
            allow_upscaling: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConversionOptions {
    pub format: Format,
    pub jpeg: JpegOptions,
    pub webp: WebPOptions,
    pub png: PngOptions,
    pub bmp: BmpOptions,
    pub size_limit: SizeLimit,
    pub background: [u8; 3],
    pub resize: ResizeOptions,
    pub strip_metadata: bool,
}

impl Default for ConversionOptions {
    fn default() -> Self {
        Self {
            format: Format::default(),
            jpeg: JpegOptions::default(),
            webp: WebPOptions::default(),
            png: PngOptions::default(),
            bmp: BmpOptions::default(),
            size_limit: SizeLimit::default(),
            background: [255, 255, 255],
            resize: ResizeOptions::default(),
            strip_metadata: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputDestination {
    #[default]
    BesideOriginal,
    CustomFolder,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputOptions {
    pub destination: OutputDestination,
    pub folder: Option<PathBuf>,
    pub prefix: String,
    pub suffix: String,
}
