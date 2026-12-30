use std::io::{self, Write};

use image::{DynamicImage, ExtendedColorType, GrayImage, RgbImage, codecs::bmp::BmpEncoder};
use jpeg_encoder::{ColorType as JpegColor, Encoder as JpegEncoder, SamplingFactor};
use oxipng::{BitDepth, ColorType as PngColor, Options as PngEncoderOptions, RawImage};
use webp::{Encoder as WebPEncoder, WebPConfig};

use super::{
    color,
    decode::{DecodedImage, Metadata},
    webp_container,
};
use crate::{
    errors::{ConvertError, Result},
    models::{ConversionNote, ConversionOptions, Effort, Format, JpegOptions, PngOptions},
    processing::CancelToken,
};

const XMP_JPEG_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const XMP_PNG_HEADER: &[u8] = b"XML:com.adobe.xmp\0\0\0\0\0";
const JPEG_XMP_SEGMENT: u8 = 1;
const CLOSE_ENOUGH_DIVISOR: u64 = 50;
const MAX_ESTIMATES: u32 = 4;

struct CancellableBuffer<'a> {
    bytes: Vec<u8>,
    cancel: &'a CancelToken,
}

impl Write for CancellableBuffer<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.cancel.check_io()?;
        self.bytes.extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub struct Encoded {
    pub bytes: Vec<u8>,
    pub reduced_quality: Option<u8>,
}

impl From<Vec<u8>> for Encoded {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            reduced_quality: None,
        }
    }
}

pub fn encode(
    decoded: DecodedImage,
    options: &ConversionOptions,
    cancel: &CancelToken,
    notes: &mut Vec<ConversionNote>,
) -> Result<Encoded> {
    let format = options.format;
    let managed = color::manage(decoded.image, decoded.metadata.icc, format);
    notes.extend(managed.note);

    let mut metadata = Metadata {
        icc: managed.icc,
        ..Metadata::default()
    };
    if !options.strip_metadata {
        let has_metadata = decoded.metadata.exif.is_some() || decoded.metadata.xmp.is_some();
        if decoded.metadata.has_iptc || (has_metadata && !format.supports_metadata()) {
            notes.push(ConversionNote::MetadataNotPreserved);
        }
        metadata.exif = decoded.metadata.exif;
        metadata.xmp = decoded.metadata.xmp;
    }

    let image = managed.image;
    if format != Format::Png && has_high_bit_depth(&image) {
        notes.push(ConversionNote::BitDepthReduced);
    }
    let limit = options.size_limit.bytes();
    let result = match format {
        Format::Png => encode_png(image, &options.png, &metadata).map(Encoded::from),
        Format::Jpeg => {
            let image = flatten(image, options.background, notes);
            let settings = &options.jpeg;
            encode_within(settings.quality, limit, cancel, notes, |quality, notes| {
                encode_jpeg(&image, quality, settings, &metadata, cancel, notes)
            })
        }
        Format::WebP => {
            let image = to_webp_pixels(image);
            if options.webp.lossless {
                encode_webp(&image, WebPMode::Lossless(options.webp.effort), &metadata)
                    .map(Encoded::from)
            } else {
                encode_within(options.webp.quality, limit, cancel, notes, |quality, _| {
                    encode_webp(&image, WebPMode::Lossy(quality), &metadata)
                })
            }
        }
        Format::Bmp => {
            let image = if options.bmp.keep_transparency {
                image
            } else {
                flatten(image, options.background, notes)
            };
            encode_bmp(image, cancel).map(Encoded::from)
        }
    };
    cancel.check()?;
    result
}

fn encode_within(
    quality: u8,
    limit: Option<u64>,
    cancel: &CancelToken,
    notes: &mut Vec<ConversionNote>,
    mut encode: impl FnMut(u8, &mut Vec<ConversionNote>) -> Result<Vec<u8>>,
) -> Result<Encoded> {
    let quality = quality.clamp(1, 100);
    let mut smallest = encode(quality, notes)?;
    let Some(limit) = limit.filter(|&limit| smallest.len() as u64 > limit) else {
        return Ok(smallest.into());
    };

    let mut smallest_quality = quality;
    let mut best: Option<Encoded> = None;
    let (mut low, mut high) = (1, quality - 1);
    let (mut below, mut above) = (None, (quality, smallest.len() as u64));
    let mut attempts = 0;
    while low <= high {
        cancel.check()?;
        let candidate = if attempts < MAX_ESTIMATES {
            estimate_quality(below, above, limit).clamp(low, high)
        } else {
            low + (high - low) / 2
        };
        attempts += 1;
        let bytes = encode(candidate, notes)?;
        let size = bytes.len() as u64;
        if size <= limit {
            best = Some(Encoded {
                bytes,
                reduced_quality: Some(candidate),
            });
            if size >= limit - limit / CLOSE_ENOUGH_DIVISOR {
                break;
            }
            below = Some((candidate, size));
            low = candidate + 1;
        } else {
            if bytes.len() < smallest.len() {
                (smallest, smallest_quality) = (bytes, candidate);
            }
            above = (candidate, size);
            high = candidate - 1;
        }
    }
    Ok(best.unwrap_or_else(|| {
        notes.push(ConversionNote::SizeLimitNotReached);
        Encoded {
            bytes: smallest,
            reduced_quality: (smallest_quality < quality).then_some(smallest_quality),
        }
    }))
}

fn estimate_quality(below: Option<(u8, u64)>, above: (u8, u64), limit: u64) -> u8 {
    let aim = (limit - limit / CLOSE_ENOUGH_DIVISOR / 2) as f64;
    let (high_quality, high_size) = (f64::from(above.0), above.1 as f64);
    let estimate = match below {
        Some((quality, size)) => {
            let (quality, size) = (f64::from(quality), size.max(1) as f64);
            let position = (aim / size).ln() / (high_size / size).ln();
            quality + (high_quality - quality) * position
        }
        None => high_quality * aim / high_size,
    };
    estimate.round().clamp(1.0, 100.0) as u8
}

fn encode_png(image: DynamicImage, options: &PngOptions, metadata: &Metadata) -> Result<Vec<u8>> {
    let (width, height) = (image.width(), image.height());
    let gray = PngColor::Grayscale {
        transparent_shade: None,
    };
    let rgb = PngColor::RGB {
        transparent_color: None,
    };
    let (color, depth, data) = match image {
        DynamicImage::ImageLuma8(image) => (gray, BitDepth::Eight, image.into_raw()),
        DynamicImage::ImageLumaA8(image) => {
            (PngColor::GrayscaleAlpha, BitDepth::Eight, image.into_raw())
        }
        DynamicImage::ImageRgb8(image) => (rgb, BitDepth::Eight, image.into_raw()),
        DynamicImage::ImageLuma16(image) => (gray, BitDepth::Sixteen, big_endian(&image)),
        DynamicImage::ImageLumaA16(image) => (
            PngColor::GrayscaleAlpha,
            BitDepth::Sixteen,
            big_endian(&image),
        ),
        DynamicImage::ImageRgb16(image) => (rgb, BitDepth::Sixteen, big_endian(&image)),
        DynamicImage::ImageRgba16(image) => (PngColor::RGBA, BitDepth::Sixteen, big_endian(&image)),
        other => (
            PngColor::RGBA,
            BitDepth::Eight,
            other.into_rgba8().into_raw(),
        ),
    };

    let mut raw =
        RawImage::new(width, height, color, depth, data).map_err(|error| encoding_error(&error))?;
    if let Some(icc) = &metadata.icc {
        raw.add_icc_profile(icc);
    }
    if let Some(exif) = &metadata.exif {
        raw.add_png_chunk(*b"eXIf", exif.clone());
    }
    if let Some(xmp) = &metadata.xmp {
        raw.add_png_chunk(*b"iTXt", [XMP_PNG_HEADER, xmp].concat());
    }
    let preset = match options.effort {
        Effort::Fast => 0,
        Effort::Balanced => 2,
        Effort::Smallest => 4,
    };
    raw.create_optimized_png(&PngEncoderOptions::from_preset(preset))
        .map_err(|error| encoding_error(&error))
}

fn encode_jpeg(
    image: &DynamicImage,
    quality: u8,
    options: &JpegOptions,
    metadata: &Metadata,
    cancel: &CancelToken,
    notes: &mut Vec<ConversionNote>,
) -> Result<Vec<u8>> {
    let mut buffer = CancellableBuffer {
        bytes: Vec::new(),
        cancel,
    };
    let mut encoder = JpegEncoder::new(&mut buffer, quality);
    encoder.set_progressive(options.progressive);
    encoder.set_optimized_huffman_tables(true);
    encoder.set_sampling_factor(if options.full_chroma {
        SamplingFactor::R_4_4_4
    } else {
        SamplingFactor::R_4_2_0
    });
    if let Some(icc) = &metadata.icc
        && encoder.add_icc_profile(icc).is_err()
        && !notes.contains(&ConversionNote::ColorProfileDropped)
    {
        notes.push(ConversionNote::ColorProfileDropped);
    }
    let exif_kept = metadata
        .exif
        .as_ref()
        .is_none_or(|exif| encoder.add_exif_metadata(exif).is_ok());
    let xmp_kept = metadata.xmp.as_ref().is_none_or(|xmp| {
        encoder
            .add_app_segment(JPEG_XMP_SEGMENT, [XMP_JPEG_HEADER, xmp].concat())
            .is_ok()
    });
    if !(exif_kept && xmp_kept) && !notes.contains(&ConversionNote::MetadataNotPreserved) {
        notes.push(ConversionNote::MetadataNotPreserved);
    }

    let (color, data) = match image {
        DynamicImage::ImageLuma8(image) => (JpegColor::Luma, image.as_raw().as_slice()),
        DynamicImage::ImageRgb8(image) => (JpegColor::Rgb, image.as_raw().as_slice()),
        _ => return Err(ConvertError::Internal),
    };
    let max = Format::Jpeg.max_dimension();
    let unsupported = |_| ConvertError::DimensionsUnsupported {
        format: Format::Jpeg,
        max,
    };
    let width = u16::try_from(image.width()).map_err(unsupported)?;
    let height = u16::try_from(image.height()).map_err(unsupported)?;
    encoder
        .encode(data, width, height, color)
        .map_err(|error| encoding_error(&error))?;
    Ok(buffer.bytes)
}

#[derive(Clone, Copy)]
enum WebPMode {
    Lossy(u8),
    Lossless(Effort),
}

fn to_webp_pixels(image: DynamicImage) -> DynamicImage {
    if image.color().has_alpha() {
        DynamicImage::ImageRgba8(image.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(image.into_rgb8())
    }
}

fn encode_webp(image: &DynamicImage, mode: WebPMode, metadata: &Metadata) -> Result<Vec<u8>> {
    let (width, height) = (image.width(), image.height());
    let mut config = WebPConfig::new().map_err(|()| ConvertError::Internal)?;
    match mode {
        WebPMode::Lossless(effort) => {
            config.lossless = 1;
            config.exact = 1;
            (config.method, config.quality) = match effort {
                Effort::Fast => (1, 40.0),
                Effort::Balanced => (4, 75.0),
                Effort::Smallest => (6, 100.0),
            };
        }
        WebPMode::Lossy(quality) => {
            config.quality = f32::from(quality);
            config.method = 4;
        }
    }

    let encoded = match image {
        DynamicImage::ImageRgb8(image) => {
            WebPEncoder::from_rgb(image, width, height).encode_advanced(&config)
        }
        DynamicImage::ImageRgba8(image) => {
            WebPEncoder::from_rgba(image, width, height).encode_advanced(&config)
        }
        _ => return Err(ConvertError::Internal),
    }
    .map_err(|error| ConvertError::Encoding(format!("{error:?}")))?;

    if metadata.icc.is_none() && metadata.exif.is_none() && metadata.xmp.is_none() {
        return Ok(encoded.to_vec());
    }
    webp_container::embed_metadata(
        &encoded,
        width,
        height,
        metadata.icc.as_deref(),
        metadata.exif.as_deref(),
        metadata.xmp.as_deref(),
    )
    .ok_or_else(|| ConvertError::Encoding("the WebP container could not be assembled".into()))
}

fn encode_bmp(image: DynamicImage, cancel: &CancelToken) -> Result<Vec<u8>> {
    let (width, height) = (image.width(), image.height());
    let (color, data) = match image {
        DynamicImage::ImageLuma8(image) => (ExtendedColorType::L8, image.into_raw()),
        image if image.color().has_alpha() => {
            (ExtendedColorType::Rgba8, image.into_rgba8().into_raw())
        }
        image => (ExtendedColorType::Rgb8, image.into_rgb8().into_raw()),
    };
    let mut buffer = CancellableBuffer {
        bytes: Vec::with_capacity(data.len()),
        cancel,
    };
    BmpEncoder::new(&mut buffer)
        .encode(&data, width, height, color)
        .map_err(|error| encoding_error(&error))?;
    Ok(buffer.bytes)
}

fn flatten(
    image: DynamicImage,
    background: [u8; 3],
    notes: &mut Vec<ConversionNote>,
) -> DynamicImage {
    if !image.color().has_alpha() {
        return if image.color().has_color() {
            DynamicImage::ImageRgb8(image.into_rgb8())
        } else {
            DynamicImage::ImageLuma8(image.into_luma8())
        };
    }

    let (width, height) = (image.width(), image.height());
    if !image.color().has_color() {
        let source = image.to_luma_alpha8();
        if source.pixels().all(|pixel| pixel.0[1] == u8::MAX) {
            return DynamicImage::ImageLuma8(GrayImage::from_fn(width, height, |x, y| {
                image::Luma([source.get_pixel(x, y).0[0]])
            }));
        }
    }

    let source = image.into_rgba8();
    let mut transparent = false;
    let mut target = RgbImage::new(width, height);
    for (from, to) in source.pixels().zip(target.pixels_mut()) {
        let [red, green, blue, alpha] = from.0;
        transparent |= alpha != u8::MAX;
        for (channel, (value, backdrop)) in
            to.0.iter_mut()
                .zip([red, green, blue].into_iter().zip(background))
        {
            *channel = color::blend(value, backdrop, alpha);
        }
    }
    if transparent {
        notes.push(ConversionNote::TransparencyFlattened);
    }
    DynamicImage::ImageRgb8(target)
}

fn has_high_bit_depth(image: &DynamicImage) -> bool {
    image.color().bytes_per_pixel() / image.color().channel_count() > 1
}

fn big_endian(samples: &[u16]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|sample| sample.to_be_bytes())
        .collect()
}

fn encoding_error(error: &dyn std::fmt::Display) -> ConvertError {
    ConvertError::Encoding(error.to_string())
}
