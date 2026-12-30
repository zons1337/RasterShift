use std::path::Path;

use image::{DynamicImage, Rgba, RgbaImage};

use super::{color, convert_pixels, decode, estimate_memory, thumbnail::fit_within};
use crate::{
    errors::{ConvertError, Result},
    models::{ConversionNote, ConversionOptions},
    processing::CancelToken,
};

pub const MAX_PREVIEW_MEMORY: u64 = 1 << 30;

const CHECKER_SIZE: u32 = 8;
const CHECKER_SHADES: [u8; 2] = [0xff, 0xd6];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl From<DynamicImage> for Bitmap {
    fn from(image: DynamicImage) -> Self {
        Self {
            width: image.width(),
            height: image.height(),
            rgba: image.into_rgba8().into_raw(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewScale {
    #[default]
    Fit,
    Actual,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewFocus {
    pub x: f64,
    pub y: f64,
}

impl Default for PreviewFocus {
    fn default() -> Self {
        Self { x: 0.5, y: 0.5 }
    }
}

#[derive(Clone, Debug)]
pub struct Preview {
    pub width: u32,
    pub height: u32,
    pub original_size: u64,
    pub output_size: u64,
    pub reduced_quality: Option<u8>,
    pub notes: Vec<ConversionNote>,
    before: DynamicImage,
    after: DynamicImage,
}

pub fn render_preview(
    source: &Path,
    options: &ConversionOptions,
    cancel: &CancelToken,
) -> Result<Preview> {
    let info = decode::probe(source)?;
    if estimate_memory(&info, options) > MAX_PREVIEW_MEMORY {
        return Err(ConvertError::PreviewTooLarge);
    }
    let mut before = None;
    let converted = convert_pixels(source, options, cancel, &|_| {}, &mut |decoded| {
        before = Some(color::to_display(
            decoded.image.clone(),
            decoded.metadata.icc.as_deref(),
        ));
    })?;
    let output_size = converted.bytes.len() as u64;
    let (after, icc) = decode::decode_encoded(converted.bytes, options.format)?;
    cancel.check()?;
    Ok(Preview {
        width: converted.width,
        height: converted.height,
        original_size: converted.original_size,
        output_size,
        reduced_quality: converted.reduced_quality,
        notes: converted.notes,
        before: before.ok_or(ConvertError::Internal)?,
        after: color::to_display(after, icc.as_deref()),
    })
}

impl Preview {
    pub fn view(
        &self,
        scale: PreviewScale,
        viewport: (u32, u32),
        focus: PreviewFocus,
    ) -> Result<(Bitmap, Bitmap)> {
        let render = |image: &DynamicImage| {
            let visible = match scale {
                PreviewScale::Fit => fit_within(image, viewport.0, viewport.1)?,
                PreviewScale::Actual => {
                    let (width, height) = self.visible_size(viewport);
                    let x = offset(focus.x, self.width, width);
                    let y = offset(focus.y, self.height, height);
                    image.crop_imm(x, y, width, height)
                }
            };
            Ok(Bitmap::from(over_checkerboard(visible)))
        };
        Ok((render(&self.before)?, render(&self.after)?))
    }

    pub fn pan(
        &self,
        focus: PreviewFocus,
        viewport: (u32, u32),
        (x, y): (f64, f64),
    ) -> PreviewFocus {
        let (width, height) = self.visible_size(viewport);
        let moved = |focus: f64, distance: f64, full: u32, visible: u32| {
            let margin = f64::from(visible) / f64::from(full) / 2.0;
            (focus - distance / f64::from(full)).clamp(margin, 1.0 - margin)
        };
        PreviewFocus {
            x: moved(focus.x, x, self.width, width),
            y: moved(focus.y, y, self.height, height),
        }
    }

    pub fn exceeds(&self, viewport: (u32, u32)) -> bool {
        self.width > viewport.0 || self.height > viewport.1
    }

    fn visible_size(&self, viewport: (u32, u32)) -> (u32, u32) {
        (
            self.width.min(viewport.0.max(1)),
            self.height.min(viewport.1.max(1)),
        )
    }
}

fn offset(focus: f64, full: u32, visible: u32) -> u32 {
    let start = focus * f64::from(full) - f64::from(visible) / 2.0;
    start.round().clamp(0.0, f64::from(full - visible)) as u32
}

fn over_checkerboard(image: DynamicImage) -> DynamicImage {
    if !image.color().has_alpha() {
        return image;
    }
    let mut pixels: RgbaImage = image.into_rgba8();
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        let square = (x / CHECKER_SIZE + y / CHECKER_SIZE) % 2;
        let shade = CHECKER_SHADES[square as usize];
        let Rgba([red, green, blue, alpha]) = *pixel;
        *pixel = Rgba([
            color::blend(red, shade, alpha),
            color::blend(green, shade, alpha),
            color::blend(blue, shade, alpha),
            u8::MAX,
        ]);
    }
    DynamicImage::ImageRgba8(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(width: u32, height: u32) -> Preview {
        let image = DynamicImage::new_rgb8(width, height);
        Preview {
            width,
            height,
            original_size: 1,
            output_size: 1,
            reduced_quality: None,
            notes: Vec::new(),
            before: image.clone(),
            after: image,
        }
    }

    #[test]
    fn views_never_exceed_the_viewport() {
        let preview = preview(400, 100);
        let focus = PreviewFocus::default();
        let size = |scale, viewport| {
            let (before, after) = preview.view(scale, viewport, focus).unwrap();
            assert_eq!((before.width, before.height), (after.width, after.height));
            (after.width, after.height)
        };
        assert_eq!(size(PreviewScale::Fit, (200, 200)), (200, 50));
        assert_eq!(size(PreviewScale::Fit, (900, 900)), (400, 100));
        assert_eq!(size(PreviewScale::Actual, (200, 200)), (200, 100));
        assert_eq!(size(PreviewScale::Actual, (0, 0)), (1, 1));
    }

    #[test]
    fn panning_stops_at_the_edges() {
        let preview = preview(400, 100);
        let viewport = (200, 200);
        let start = PreviewFocus::default();
        let left = preview.pan(start, viewport, (5_000.0, 5_000.0));
        assert_eq!((left.x, left.y), (0.25, 0.5));
        let right = preview.pan(left, viewport, (-100.0, 0.0));
        assert_eq!(right.x, 0.5);
    }

    #[test]
    fn transparent_pixels_show_the_checkerboard() {
        let mut image = RgbaImage::new(16, 8);
        image.put_pixel(0, 0, Rgba([10, 20, 30, 255]));
        let shown = over_checkerboard(DynamicImage::ImageRgba8(image)).into_rgba8();
        assert_eq!(shown.get_pixel(0, 0).0, [10, 20, 30, 255]);
        assert_eq!(shown.get_pixel(1, 0).0, [0xff, 0xff, 0xff, 255]);
        assert_eq!(shown.get_pixel(8, 0).0, [0xd6, 0xd6, 0xd6, 255]);
    }
}
