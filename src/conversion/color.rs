use image::{DynamicImage, ImageBuffer};
use moxcms::{ColorProfile, Layout, TransformOptions};

use crate::models::{ConversionNote, Format};

const RGB_SPACE: &[u8] = b"RGB ";
const GRAY_SPACE: &[u8] = b"GRAY";

pub struct ColorManaged {
    pub image: DynamicImage,
    pub icc: Option<Vec<u8>>,
    pub note: Option<ConversionNote>,
}

pub fn manage(image: DynamicImage, icc: Option<Vec<u8>>, format: Format) -> ColorManaged {
    let Some(icc) = icc else {
        return ColorManaged {
            image,
            icc: None,
            note: None,
        };
    };
    let is_gray = !image.color().has_color();
    if !describes(&icc, &image) {
        return ColorManaged {
            image,
            icc: None,
            note: Some(ConversionNote::ColorProfileDropped),
        };
    }

    let can_embed = match format {
        Format::Png => true,
        Format::Jpeg => !(is_gray && image.color().has_alpha()),
        Format::WebP => !is_gray,
        Format::Bmp => false,
    };
    if can_embed {
        return ColorManaged {
            image,
            icc: Some(icc),
            note: None,
        };
    }
    match convert_to_srgb(&image, &icc) {
        Some(converted) => ColorManaged {
            image: converted,
            icc: None,
            note: Some(ConversionNote::ColorsConvertedToSrgb),
        },
        None => ColorManaged {
            image,
            icc: None,
            note: Some(ConversionNote::ColorProfileDropped),
        },
    }
}

pub fn to_display(image: DynamicImage, icc: Option<&[u8]>) -> DynamicImage {
    let image = icc
        .filter(|icc| describes(icc, &image))
        .and_then(|icc| convert_to_srgb(&image, icc))
        .unwrap_or(image);
    match (image.color().has_alpha(), image.color().has_color()) {
        (true, _) => DynamicImage::ImageRgba8(image.into_rgba8()),
        (false, true) => DynamicImage::ImageRgb8(image.into_rgb8()),
        (false, false) => DynamicImage::ImageLuma8(image.into_luma8()),
    }
}

pub fn blend(value: u8, backdrop: u8, alpha: u8) -> u8 {
    let alpha = u32::from(alpha);
    let sum = u32::from(value) * alpha + u32::from(backdrop) * (255 - alpha);
    ((sum + 127) / 255) as u8
}

fn describes(icc: &[u8], image: &DynamicImage) -> bool {
    let expected_space = if image.color().has_color() {
        RGB_SPACE
    } else {
        GRAY_SPACE
    };
    icc.get(16..20) == Some(expected_space)
}

fn convert_to_srgb(image: &DynamicImage, icc: &[u8]) -> Option<DynamicImage> {
    let (width, height) = (image.width(), image.height());
    let converted = match image {
        DynamicImage::ImageLuma8(source) => DynamicImage::ImageRgb8(ImageBuffer::from_raw(
            width,
            height,
            transform_8bit(source, icc, Layout::Gray, Layout::Rgb)?,
        )?),
        DynamicImage::ImageLumaA8(source) => DynamicImage::ImageRgba8(ImageBuffer::from_raw(
            width,
            height,
            transform_8bit(source, icc, Layout::GrayAlpha, Layout::Rgba)?,
        )?),
        DynamicImage::ImageRgb8(source) => DynamicImage::ImageRgb8(ImageBuffer::from_raw(
            width,
            height,
            transform_8bit(source, icc, Layout::Rgb, Layout::Rgb)?,
        )?),
        DynamicImage::ImageRgba8(source) => DynamicImage::ImageRgba8(ImageBuffer::from_raw(
            width,
            height,
            transform_8bit(source, icc, Layout::Rgba, Layout::Rgba)?,
        )?),
        DynamicImage::ImageLuma16(source) => DynamicImage::ImageRgb16(ImageBuffer::from_raw(
            width,
            height,
            transform_16bit(source, icc, Layout::Gray, Layout::Rgb)?,
        )?),
        DynamicImage::ImageLumaA16(source) => DynamicImage::ImageRgba16(ImageBuffer::from_raw(
            width,
            height,
            transform_16bit(source, icc, Layout::GrayAlpha, Layout::Rgba)?,
        )?),
        DynamicImage::ImageRgb16(source) => DynamicImage::ImageRgb16(ImageBuffer::from_raw(
            width,
            height,
            transform_16bit(source, icc, Layout::Rgb, Layout::Rgb)?,
        )?),
        DynamicImage::ImageRgba16(source) => DynamicImage::ImageRgba16(ImageBuffer::from_raw(
            width,
            height,
            transform_16bit(source, icc, Layout::Rgba, Layout::Rgba)?,
        )?),
        _ => return None,
    };
    Some(converted)
}

fn transform_8bit(source: &[u8], icc: &[u8], from: Layout, to: Layout) -> Option<Vec<u8>> {
    let profile = ColorProfile::new_from_slice(icc).ok()?;
    let transform = profile
        .create_transform_8bit(
            from,
            &ColorProfile::new_srgb(),
            to,
            TransformOptions::default(),
        )
        .ok()?;
    let mut target = vec![0; source.len() / from.channels() * to.channels()];
    transform.transform(source, &mut target).ok()?;
    Some(target)
}

fn transform_16bit(source: &[u16], icc: &[u8], from: Layout, to: Layout) -> Option<Vec<u16>> {
    let profile = ColorProfile::new_from_slice(icc).ok()?;
    let transform = profile
        .create_transform_16bit(
            from,
            &ColorProfile::new_srgb(),
            to,
            TransformOptions::default(),
        )
        .ok()?;
    let mut target = vec![0; source.len() / from.channels() * to.channels()];
    transform.transform(source, &mut target).ok()?;
    Some(target)
}
