use rastershift_core::{
    errors::ConvertError,
    models::{ConversionNote, Effort, Format, ItemStatus, ResizeMode},
    processing::PerformanceMode,
    settings::{Language, Theme},
};

use crate::ui::{
    EffortChoice, FailureKind, FormatChoice, ItemState, LanguageMode, NoteKind, PerformanceChoice,
    ResizeChoice, ThemeMode,
};

macro_rules! map_choices {
    ($core:ty, $ui:ty, { $($core_variant:ident => $ui_variant:ident),+ $(,)? }) => {
        impl From<$core> for $ui {
            fn from(value: $core) -> Self {
                match value {
                    $(<$core>::$core_variant => Self::$ui_variant),+
                }
            }
        }

        impl From<$ui> for $core {
            fn from(value: $ui) -> Self {
                match value {
                    $(<$ui>::$ui_variant => Self::$core_variant),+
                }
            }
        }
    };
}

map_choices!(Format, FormatChoice, { Png => Png, Jpeg => Jpeg, WebP => Webp, Bmp => Bmp });
map_choices!(Effort, EffortChoice, { Fast => Fast, Balanced => Balanced, Smallest => Smallest });
map_choices!(ResizeMode, ResizeChoice, {
    Original => Original,
    Percentage => Percentage,
    Dimensions => Dimensions,
    Fit => Fit,
});
map_choices!(Theme, ThemeMode, { System => System, Light => Light, Dark => Dark });
map_choices!(Language, LanguageMode, { System => System, English => English, Turkish => Turkish });
map_choices!(PerformanceMode, PerformanceChoice, {
    Balanced => Balanced,
    LowResource => LowResource,
});

impl From<&ItemStatus> for ItemState {
    fn from(status: &ItemStatus) -> Self {
        match status {
            ItemStatus::Ready => Self::Ready,
            ItemStatus::Waiting => Self::Waiting,
            ItemStatus::Converting(_) => Self::Converting,
            ItemStatus::Completed(_) => Self::Completed,
            ItemStatus::Failed(_) => Self::Failed,
            ItemStatus::Cancelled => Self::Cancelled,
        }
    }
}

impl From<ConversionNote> for NoteKind {
    fn from(note: ConversionNote) -> Self {
        match note {
            ConversionNote::AnimationFlattened => Self::AnimationFlattened,
            ConversionNote::TransparencyFlattened => Self::TransparencyFlattened,
            ConversionNote::ColorsConvertedToSrgb => Self::ColorsConverted,
            ConversionNote::ColorProfileDropped => Self::ProfileDropped,
            ConversionNote::MetadataNotPreserved => Self::MetadataNotPreserved,
            ConversionNote::BitDepthReduced => Self::BitDepthReduced,
            ConversionNote::UpscalingPrevented => Self::UpscalingPrevented,
            ConversionNote::SizeLimitNotReached => Self::SizeLimitNotReached,
        }
    }
}

pub fn describe_failure(error: &ConvertError) -> (FailureKind, String) {
    let kind = match error {
        ConvertError::SourceMissing => FailureKind::SourceMissing,
        ConvertError::SourceUnreadable(_) => FailureKind::SourceUnreadable,
        ConvertError::UnsupportedFormat => FailureKind::UnsupportedFormat,
        ConvertError::Corrupted(_) => FailureKind::Corrupted,
        ConvertError::FileTooLarge { .. } => FailureKind::FileTooLarge,
        ConvertError::ImageTooLarge { .. } => FailureKind::ImageTooLarge,
        ConvertError::DimensionsUnsupported { .. } => FailureKind::DimensionsUnsupported,
        ConvertError::PreviewTooLarge => FailureKind::PreviewTooLarge,
        ConvertError::OutputUnavailable(_) => FailureKind::OutputUnavailable,
        ConvertError::OutputDenied => FailureKind::OutputDenied,
        ConvertError::DiskFull => FailureKind::DiskFull,
        ConvertError::Encoding(_) => FailureKind::Encoding,
        ConvertError::Internal | ConvertError::Cancelled => FailureKind::Internal,
    };
    let value = match error {
        ConvertError::ImageTooLarge { width, height } => format!("{width} × {height}"),
        ConvertError::DimensionsUnsupported { max, .. } => max.to_string(),
        _ => String::new(),
    };
    (kind, value)
}
