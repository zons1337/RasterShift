#![allow(dead_code)]

use std::{
    fs,
    path::{Path, PathBuf},
};

use image::{DynamicImage, ImageBuffer, ImageDecoder, ImageReader, Rgb, Rgba};
use rastershift_core::{
    conversion,
    errors::Result,
    models::{ConversionOptions, ConversionReport, Format, OutputOptions},
    processing::CancelToken,
};
use tempfile::TempDir;

pub fn workspace() -> TempDir {
    tempfile::tempdir().expect("temporary folder")
}

pub fn photo(width: u32, height: u32) -> DynamicImage {
    ImageBuffer::from_fn(width, height, |x, y| {
        let wave = ((f64::from(x) * 0.07).sin() * 40.0 + (f64::from(y) * 0.05).cos() * 40.0) as i32;
        let channel = |base: u32| (base as i32 + wave).clamp(0, 255) as u8;
        Rgb([
            channel(x * 200 / width),
            channel(y * 200 / height),
            channel(120),
        ])
    })
    .into()
}

pub fn half_transparent(width: u32, height: u32) -> DynamicImage {
    ImageBuffer::from_fn(width, height, |x, _| {
        if x < width / 2 {
            Rgba([255u8, 0, 0, 0])
        } else {
            Rgba([0, 0, 255, 255])
        }
    })
    .into()
}

pub fn save(folder: &Path, name: &str, image: &DynamicImage) -> PathBuf {
    let path = folder.join(name);
    image.save(&path).expect("fixture is written");
    path
}

pub fn options(format: Format) -> ConversionOptions {
    ConversionOptions {
        format,
        ..ConversionOptions::default()
    }
}

pub fn convert(source: &Path, options: &ConversionOptions) -> Result<ConversionReport> {
    convert_into(source, options, &OutputOptions::default())
}

pub fn convert_into(
    source: &Path,
    options: &ConversionOptions,
    output: &OutputOptions,
) -> Result<ConversionReport> {
    conversion::convert_file(source, options, output, &CancelToken::default(), &|_| {})
}

pub fn open(path: &Path) -> DynamicImage {
    ImageReader::open(path)
        .expect("output exists")
        .with_guessed_format()
        .expect("output is readable")
        .decode()
        .expect("output decodes")
}

pub struct EmbeddedMetadata {
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
    pub xmp: Option<Vec<u8>>,
}

pub fn embedded_metadata(path: &Path) -> EmbeddedMetadata {
    let mut decoder = ImageReader::open(path)
        .expect("output exists")
        .with_guessed_format()
        .expect("output is readable")
        .into_decoder()
        .expect("output has a valid header");
    EmbeddedMetadata {
        icc: decoder.icc_profile().expect("valid profile"),
        exif: decoder.exif_metadata().expect("valid exif"),
        xmp: decoder.xmp_metadata().expect("valid xmp"),
    }
}

pub fn format_of(path: &Path) -> Option<Format> {
    Format::from_signature(&fs::read(path).expect("output exists"))
}

pub fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .expect("folder exists")
        .map(|entry| {
            entry
                .expect("entry is readable")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}
