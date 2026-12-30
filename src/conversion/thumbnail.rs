use std::path::Path;

use fast_image_resize::FilterType;
use image::DynamicImage;

use super::{decode, preview::Bitmap, resize};
use crate::{
    errors::{ConvertError, Result},
    processing::CancelToken,
};

pub const MAX_THUMBNAIL_SOURCE_BYTES: u64 = 256 * 1024 * 1024;

pub fn render_thumbnail(
    path: &Path,
    max_width: u32,
    max_height: u32,
    cancel: &CancelToken,
) -> Result<Bitmap> {
    let info = decode::probe(path)?;
    if info.decoded_bytes > MAX_THUMBNAIL_SOURCE_BYTES {
        return Err(ConvertError::ImageTooLarge {
            width: info.width,
            height: info.height,
        });
    }
    let image = decode::decode(path, cancel)?.image;
    fit_within(&image, max_width, max_height).map(Bitmap::from)
}

pub fn fit_within(image: &DynamicImage, max_width: u32, max_height: u32) -> Result<DynamicImage> {
    let factor = (f64::from(max_width) / f64::from(image.width()))
        .min(f64::from(max_height) / f64::from(image.height()))
        .min(1.0);
    let scaled = |side: u32| ((f64::from(side) * factor).round() as u32).max(1);
    let (width, height) = (scaled(image.width()), scaled(image.height()));
    resize::resample(image, width, height, FilterType::Hamming)
}
