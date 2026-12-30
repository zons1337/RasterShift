use std::path::PathBuf;

use super::Format;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub file_size: u64,
    pub decoded_bytes: u64,
    pub animated: bool,
}

impl SourceInfo {
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversionNote {
    AnimationFlattened,
    TransparencyFlattened,
    ColorsConvertedToSrgb,
    ColorProfileDropped,
    MetadataNotPreserved,
    BitDepthReduced,
    UpscalingPrevented,
    SizeLimitNotReached,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversionReport {
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub original_size: u64,
    pub output_size: u64,
    pub reduced_quality: Option<u8>,
    pub notes: Vec<ConversionNote>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Decoding,
    Transforming,
    Encoding,
    Writing,
}

impl Stage {
    pub fn progress(self) -> f32 {
        match self {
            Self::Decoding => 0.05,
            Self::Transforming => 0.35,
            Self::Encoding => 0.5,
            Self::Writing => 0.95,
        }
    }
}
