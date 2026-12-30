mod color;
mod decode;
mod encode;
mod jpeg_header;
mod output;
mod preview;
mod resize;
mod thumbnail;
mod webp_container;

use std::path::Path;

pub use decode::{MAX_DECODED_BYTES, MAX_FILE_SIZE, probe};
pub use output::{file_name_preview, resolve_directory, sanitize_affix};
pub use preview::{
    Bitmap, MAX_PREVIEW_MEMORY, Preview, PreviewFocus, PreviewScale, render_preview,
};
pub use resize::target_dimensions;
pub use thumbnail::{MAX_THUMBNAIL_SOURCE_BYTES, render_thumbnail};

use decode::DecodedImage;

use crate::{
    errors::{ConvertError, Result},
    models::{
        ConversionNote, ConversionOptions, ConversionReport, Format, OutputOptions, SourceInfo,
        Stage,
    },
    processing::CancelToken,
};

pub fn estimate_memory(info: &SourceInfo, options: &ConversionOptions) -> u64 {
    let (width, height) = target_dimensions(&options.resize, info.width, info.height).size;
    let bytes_per_pixel = (info.decoded_bytes / info.pixels().max(1)).max(4);
    let target_bytes = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(bytes_per_pixel);
    info.file_size
        .saturating_add(info.decoded_bytes)
        .saturating_add(target_bytes.saturating_mul(2))
}

struct ConvertedPixels {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
    original_size: u64,
    reduced_quality: Option<u8>,
    notes: Vec<ConversionNote>,
}

pub fn convert_file(
    source: &Path,
    options: &ConversionOptions,
    output: &OutputOptions,
    cancel: &CancelToken,
    on_stage: &dyn Fn(Stage),
) -> Result<ConversionReport> {
    let directory = resolve_directory(source, output)?;
    let stem = output::output_stem(source, output);

    let converted = convert_pixels(source, options, cancel, on_stage, &mut |_| {})?;

    cancel.check()?;
    on_stage(Stage::Writing);
    let path = output::write_unique(
        &directory,
        &stem,
        options.format.extension(),
        &converted.bytes,
        cancel,
    )?;

    Ok(ConversionReport {
        output: path,
        width: converted.width,
        height: converted.height,
        original_size: converted.original_size,
        output_size: converted.bytes.len() as u64,
        reduced_quality: converted.reduced_quality,
        notes: converted.notes,
    })
}

fn convert_pixels(
    source: &Path,
    options: &ConversionOptions,
    cancel: &CancelToken,
    on_stage: &dyn Fn(Stage),
    inspect: &mut dyn FnMut(&DecodedImage),
) -> Result<ConvertedPixels> {
    on_stage(Stage::Decoding);
    let mut decoded = decode::decode(source, cancel)?;
    let original_size = decoded.info.file_size;
    let mut notes = Vec::new();
    if decoded.info.animated {
        notes.push(ConversionNote::AnimationFlattened);
    }

    cancel.check()?;
    on_stage(Stage::Transforming);
    let target = target_dimensions(&options.resize, decoded.info.width, decoded.info.height);
    if target.upscaling_prevented {
        notes.push(ConversionNote::UpscalingPrevented);
    }
    let (width, height) = target.size;
    ensure_encodable(options.format, width, height, &decoded.info)?;
    decoded.image = resize::resize(decoded.image, width, height)?;
    inspect(&decoded);

    cancel.check()?;
    on_stage(Stage::Encoding);
    let encoded = encode::encode(decoded, options, cancel, &mut notes)?;
    Ok(ConvertedPixels {
        bytes: encoded.bytes,
        width,
        height,
        original_size,
        reduced_quality: encoded.reduced_quality,
        notes,
    })
}

fn ensure_encodable(format: Format, width: u32, height: u32, info: &SourceInfo) -> Result<()> {
    let max = format.max_dimension();
    if width > max || height > max {
        return Err(ConvertError::DimensionsUnsupported { format, max });
    }
    let bytes_per_pixel = (info.decoded_bytes / info.pixels().max(1)).max(4);
    let within_limit = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(bytes_per_pixel))
        .is_some_and(|bytes| bytes <= MAX_DECODED_BYTES);
    if within_limit {
        Ok(())
    } else {
        Err(ConvertError::ImageTooLarge { width, height })
    }
}
