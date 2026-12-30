use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions as ResampleOptions, Resizer};
use image::DynamicImage;

use crate::{
    errors::{ConvertError, Result},
    models::{Dimension, ResizeMode, ResizeOptions},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetDimensions {
    pub size: (u32, u32),
    pub upscaling_prevented: bool,
}

pub fn target_dimensions(options: &ResizeOptions, width: u32, height: u32) -> TargetDimensions {
    let source = (f64::from(width), f64::from(height));
    let requested = requested_size(options, source);
    let limit = if options.allow_upscaling {
        1.0
    } else {
        (source.0 / requested.0)
            .min(source.1 / requested.1)
            .min(1.0)
    };
    TargetDimensions {
        size: (
            to_pixels(requested.0 * limit),
            to_pixels(requested.1 * limit),
        ),
        upscaling_prevented: limit < 1.0 && options.mode != ResizeMode::Fit,
    }
}

fn requested_size(options: &ResizeOptions, (width, height): (f64, f64)) -> (f64, f64) {
    let target_width = f64::from(options.width.max(1));
    let target_height = f64::from(options.height.max(1));
    match options.mode {
        ResizeMode::Original => (width, height),
        ResizeMode::Percentage => {
            let factor = f64::from(options.percentage.max(1)) / 100.0;
            (width * factor, height * factor)
        }
        ResizeMode::Dimensions if !options.lock_aspect_ratio => (target_width, target_height),
        ResizeMode::Dimensions => match options.leading_dimension {
            Dimension::Width => (target_width, height * target_width / width),
            Dimension::Height => (width * target_height / height, target_height),
        },
        ResizeMode::Fit => {
            let factor = (f64::from(options.max_width.max(1)) / width)
                .min(f64::from(options.max_height.max(1)) / height);
            (width * factor, height * factor)
        }
    }
}

fn to_pixels(value: f64) -> u32 {
    value.round().clamp(1.0, f64::from(u32::MAX)) as u32
}

pub fn resize(image: DynamicImage, width: u32, height: u32) -> Result<DynamicImage> {
    if (image.width(), image.height()) == (width, height) {
        return Ok(image);
    }
    let shrinking = width <= image.width() && height <= image.height();
    let filter = if shrinking {
        FilterType::Lanczos3
    } else {
        FilterType::CatmullRom
    };
    resample(&image, width, height, filter)
}

pub fn resample(
    image: &DynamicImage,
    width: u32,
    height: u32,
    filter: FilterType,
) -> Result<DynamicImage> {
    let mut target = DynamicImage::new(width, height, image.color());
    let options = ResampleOptions::new().resize_alg(ResizeAlg::Convolution(filter));
    Resizer::new()
        .resize(image, &mut target, &options)
        .map_err(|error| ConvertError::Encoding(error.to_string()))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(options: ResizeOptions, width: u32, height: u32) -> (u32, u32) {
        target_dimensions(&options, width, height).size
    }

    #[test]
    fn percentage_scales_both_sides() {
        let options = ResizeOptions {
            mode: ResizeMode::Percentage,
            percentage: 25,
            ..ResizeOptions::default()
        };
        assert_eq!(size(options, 4000, 3000), (1000, 750));
    }

    #[test]
    fn locked_ratio_follows_the_leading_dimension() {
        let options = ResizeOptions {
            mode: ResizeMode::Dimensions,
            width: 800,
            height: 100,
            ..ResizeOptions::default()
        };
        assert_eq!(size(options.clone(), 1600, 900), (800, 450));
        let by_height = ResizeOptions {
            leading_dimension: Dimension::Height,
            ..options
        };
        assert_eq!(size(by_height, 1600, 900), (178, 100));
    }

    #[test]
    fn fit_respects_both_limits() {
        let options = ResizeOptions {
            mode: ResizeMode::Fit,
            max_width: 1000,
            max_height: 500,
            ..ResizeOptions::default()
        };
        assert_eq!(size(options.clone(), 2000, 2000), (500, 500));
        assert_eq!(size(options, 4000, 1000), (1000, 250));
    }

    #[test]
    fn upscaling_requires_permission() {
        let options = ResizeOptions {
            mode: ResizeMode::Percentage,
            percentage: 200,
            ..ResizeOptions::default()
        };
        let limited = target_dimensions(&options, 100, 50);
        assert_eq!(limited.size, (100, 50));
        assert!(limited.upscaling_prevented);
        let allowed = ResizeOptions {
            allow_upscaling: true,
            ..options
        };
        assert_eq!(size(allowed, 100, 50), (200, 100));
    }

    #[test]
    fn extreme_ratios_never_collapse_to_zero() {
        let options = ResizeOptions {
            mode: ResizeMode::Fit,
            max_width: 10,
            max_height: 10,
            ..ResizeOptions::default()
        };
        assert_eq!(size(options, 10_000, 1), (10, 1));
    }
}
