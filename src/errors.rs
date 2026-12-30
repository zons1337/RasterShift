use std::io;

use image::ImageError;
use thiserror::Error;

use crate::models::Format;

pub type Result<T> = std::result::Result<T, ConvertError>;

#[derive(Debug, Error)]
pub enum ConvertError {
    #[error("the source file no longer exists")]
    SourceMissing,
    #[error("the source file cannot be read: {0}")]
    SourceUnreadable(#[source] io::Error),
    #[error("the file is not a supported image")]
    UnsupportedFormat,
    #[error("the image data is damaged: {0}")]
    Corrupted(String),
    #[error("the file is larger than the supported limit ({size} bytes)")]
    FileTooLarge { size: u64 },
    #[error("the image is too large to process safely ({width} x {height})")]
    ImageTooLarge { width: u32, height: u32 },
    #[error("{format:?} images cannot exceed {max} pixels per side")]
    DimensionsUnsupported { format: Format, max: u32 },
    #[error("the image is too large to preview")]
    PreviewTooLarge,
    #[error("the output folder is not accessible: {0}")]
    OutputUnavailable(#[source] io::Error),
    #[error("writing to the output folder was denied")]
    OutputDenied,
    #[error("there is not enough free disk space")]
    DiskFull,
    #[error("the image could not be encoded: {0}")]
    Encoding(String),
    #[error("the conversion stopped unexpectedly")]
    Internal,
    #[error("the conversion was cancelled")]
    Cancelled,
}

impl ConvertError {
    pub fn from_source_io(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::SourceMissing,
            io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData => {
                Self::Corrupted(error.to_string())
            }
            _ => Self::SourceUnreadable(error),
        }
    }

    pub fn from_output_io(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                Self::OutputDenied
            }
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::DiskFull,
            _ => Self::OutputUnavailable(error),
        }
    }

    pub fn from_decoder(error: ImageError, width: u32, height: u32) -> Self {
        match error {
            ImageError::Limits(_) => Self::ImageTooLarge { width, height },
            ImageError::Unsupported(_) => Self::UnsupportedFormat,
            ImageError::IoError(error) => Self::from_source_io(error),
            other => Self::Corrupted(other.to_string()),
        }
    }
}
