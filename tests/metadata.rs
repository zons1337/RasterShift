mod common;

use std::{
    fs,
    path::{Path, PathBuf},
};

use common::{convert, embedded_metadata, half_transparent, open, options, photo, save, workspace};
use image::{DynamicImage, GenericImageView, ImageBuffer, Rgb, metadata::Orientation};
use moxcms::ColorProfile;
use rastershift_core::{
    conversion,
    models::{ConversionNote, ConversionOptions, Format},
};

const GPS_MARKER: &[u8] = b"41-00-49-N";
const XMP: &[u8] = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><r tiff:Orientation=\"6\"/></x:xmpmeta>";

fn exif(orientation: u16) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(b"II*\0");
    data.extend_from_slice(&8u32.to_le_bytes());
    data.extend_from_slice(&2u16.to_le_bytes());
    data.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0]);
    data.extend_from_slice(&u32::from(orientation).to_le_bytes());
    data.extend_from_slice(&[0x25, 0x88, 4, 0, 1, 0, 0, 0]);
    data.extend_from_slice(&38u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&[0x1D, 0, 2, 0]);
    data.extend_from_slice(&(GPS_MARKER.len() as u32).to_le_bytes());
    data.extend_from_slice(&56u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(GPS_MARKER);
    data
}

fn left_red_right_blue() -> DynamicImage {
    ImageBuffer::from_fn(64, 32, |x, _| {
        if x < 32 {
            Rgb([230u8, 20, 20])
        } else {
            Rgb([20, 20, 230])
        }
    })
    .into()
}

fn tagged_jpeg(folder: &Path, image: &DynamicImage, icc: Option<&[u8]>) -> PathBuf {
    let path = folder.join("camera.jpg");
    let mut bytes = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut bytes, 95);
    encoder.add_exif_metadata(&exif(6)).unwrap();
    encoder
        .add_app_segment(1, [b"http://ns.adobe.com/xap/1.0/\0", XMP].concat())
        .unwrap();
    if let Some(icc) = icc {
        encoder.add_icc_profile(icc).unwrap();
    }
    encoder
        .encode(
            image.to_rgb8().as_raw(),
            image.width() as u16,
            image.height() as u16,
            jpeg_encoder::ColorType::Rgb,
        )
        .unwrap();
    fs::write(&path, bytes).unwrap();
    path
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}

#[test]
fn orientation_is_applied_once_for_every_format() {
    let folder = workspace();
    let source = tagged_jpeg(folder.path(), &left_red_right_blue(), None);
    let info = conversion::probe(&source).unwrap();
    assert_eq!((info.width, info.height), (32, 64));

    for format in Format::ALL {
        let report = convert(&source, &options(format)).unwrap();
        let output = open(&report.output);
        assert_eq!(output.dimensions(), (32, 64), "{format:?}");
        let [top_red, _, top_blue] = output.to_rgb8().get_pixel(16, 8).0;
        assert!(top_red > 180 && top_blue < 80, "{format:?}");

        let metadata = embedded_metadata(&report.output);
        if let Some(exif) = metadata.exif {
            assert_eq!(
                Orientation::from_exif_chunk(&exif),
                Some(Orientation::NoTransforms)
            );
        }
        if let Some(xmp) = metadata.xmp {
            assert!(contains(&xmp, b"tiff:Orientation=\"1\""));
        }
    }
}

#[test]
fn metadata_is_kept_where_the_format_allows_it() {
    let folder = workspace();
    let source = tagged_jpeg(folder.path(), &photo(64, 48), None);
    for format in [Format::Jpeg, Format::Png, Format::WebP] {
        let report = convert(&source, &options(format)).unwrap();
        let metadata = embedded_metadata(&report.output);
        assert!(contains(&metadata.exif.unwrap(), GPS_MARKER), "{format:?}");
        assert!(metadata.xmp.is_some(), "{format:?}");
        assert!(report.notes.is_empty(), "{format:?}");
    }
    let bmp = convert(&source, &options(Format::Bmp)).unwrap();
    assert_eq!(bmp.notes, [ConversionNote::MetadataNotPreserved]);
}

#[test]
fn stripping_removes_exif_gps_and_xmp_but_keeps_the_profile() {
    let folder = workspace();
    let profile = ColorProfile::new_display_p3().encode().unwrap();
    let source = tagged_jpeg(folder.path(), &photo(64, 48), Some(&profile));
    for format in [Format::Jpeg, Format::Png, Format::WebP] {
        let options = ConversionOptions {
            strip_metadata: true,
            ..options(format)
        };
        let report = convert(&source, &options).unwrap();
        let metadata = embedded_metadata(&report.output);
        assert!(
            metadata.exif.is_none() && metadata.xmp.is_none(),
            "{format:?}"
        );
        assert_eq!(metadata.icc.as_ref(), Some(&profile), "{format:?}");
        let bytes = fs::read(&report.output).unwrap();
        assert!(!contains(&bytes, GPS_MARKER), "{format:?}");
        assert_eq!(open(&report.output).dimensions(), (48, 64));
    }
}

#[test]
fn colors_are_converted_when_a_profile_cannot_be_embedded() {
    let folder = workspace();
    let profile = ColorProfile::new_display_p3().encode().unwrap();
    let green: DynamicImage = ImageBuffer::from_pixel(32, 32, Rgb([120u8, 200, 90])).into();
    let source = tagged_jpeg(folder.path(), &green, Some(&profile));
    let options = ConversionOptions {
        strip_metadata: true,
        ..options(Format::Bmp)
    };
    let report = convert(&source, &options).unwrap();
    assert_eq!(report.notes, [ConversionNote::ColorsConvertedToSrgb]);
    let [red, green, _] = open(&report.output).to_rgb8().get_pixel(16, 16).0;
    assert!(
        red < 112,
        "red should drop outside of Display P3, got {red}"
    );
    assert!(green >= 200, "green should not drop, got {green}");
}

#[test]
fn mismatched_profiles_are_dropped_and_reported() {
    let folder = workspace();
    let gray = ColorProfile::new_gray_with_gamma(2.2).encode().unwrap();
    let source = tagged_jpeg(folder.path(), &photo(32, 32), Some(&gray));
    let report = convert(&source, &options(Format::Png)).unwrap();
    assert_eq!(report.notes, [ConversionNote::ColorProfileDropped]);
    assert!(embedded_metadata(&report.output).icc.is_none());
}

#[test]
fn webp_keeps_transparency_next_to_metadata() {
    let folder = workspace();
    let png = save(folder.path(), "alpha.png", &half_transparent(32, 32));
    let mut bytes = fs::read(&png).unwrap();
    let exif = exif(1);
    let mut chunk = (exif.len() as u32).to_be_bytes().to_vec();
    chunk.extend_from_slice(b"eXIf");
    chunk.extend_from_slice(&exif);
    let checksum = crc32(&chunk[4..]);
    chunk.extend_from_slice(&checksum.to_be_bytes());
    bytes.splice(33..33, chunk);
    fs::write(&png, bytes).unwrap();

    for lossless in [false, true] {
        let mut options = options(Format::WebP);
        options.webp.lossless = lossless;
        let report = convert(&png, &options).unwrap();
        assert!(embedded_metadata(&report.output).exif.is_some());
        let output = open(&report.output).to_rgba8();
        assert_eq!(output.get_pixel(2, 2).0[3], 0);
        assert_eq!(output.get_pixel(30, 2).0[3], 255);
    }
}

#[test]
fn animations_are_detected_and_reported() {
    let folder = workspace();
    let config = webp::WebPConfig::new().unwrap();
    let first = photo(40, 40).to_rgba8();
    let second = half_transparent(40, 40).to_rgba8();
    let mut encoder = webp::AnimEncoder::new(40, 40, &config);
    encoder.add_frame(webp::AnimFrame::from_rgba(&first, 40, 40, 0));
    encoder.add_frame(webp::AnimFrame::from_rgba(&second, 40, 40, 100));
    let source = folder.path().join("animated.webp");
    fs::write(&source, &*encoder.encode()).unwrap();

    assert!(conversion::probe(&source).unwrap().animated);
    let report = convert(&source, &options(Format::Png)).unwrap();
    assert_eq!(report.notes, [ConversionNote::AnimationFlattened]);
    let still = save(folder.path(), "still.png", &photo(40, 40));
    assert!(!conversion::probe(&still).unwrap().animated);
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg())
        })
    })
}
