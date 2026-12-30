mod common;

use std::fs;

use common::{
    convert, convert_into, file_names, format_of, half_transparent, open, options, photo, save,
    workspace,
};
use image::{DynamicImage, GenericImageView, ImageBuffer, Luma, Rgba};
use rastershift_core::{
    conversion::{PreviewFocus, PreviewScale, render_preview},
    errors::ConvertError,
    models::{
        ConversionNote, ConversionOptions, Effort, Format, JpegOptions, OutputDestination,
        OutputOptions, PngOptions, ResizeMode, ResizeOptions, SizeLimit, WebPOptions,
    },
    processing::CancelToken,
};

fn mean_difference(left: &DynamicImage, right: &DynamicImage) -> f64 {
    let (left, right) = (left.to_rgb8(), right.to_rgb8());
    let total: u64 = left
        .iter()
        .zip(right.iter())
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    total as f64 / left.len() as f64
}

#[test]
fn every_format_pair_converts() {
    let folder = workspace();
    let image = photo(97, 61);
    for from in Format::ALL {
        let source = save(
            folder.path(),
            &format!("{}.{}", from.name(), from.extension()),
            &image,
        );
        for to in Format::ALL {
            let report = convert(&source, &options(to)).unwrap();
            assert_eq!(format_of(&report.output), Some(to), "{from:?} to {to:?}");
            let output = open(&report.output);
            assert_eq!(output.dimensions(), (97, 61));
            assert!(
                mean_difference(&image, &output) < 6.0,
                "{from:?} to {to:?} changed the picture"
            );
            assert_eq!(report.output_size, report.output.metadata().unwrap().len());
        }
        assert!(source.exists());
    }
}

#[test]
fn lossless_outputs_are_pixel_exact() {
    let folder = workspace();
    let image = photo(120, 80);
    let source = save(folder.path(), "source.png", &image);
    for effort in [Effort::Fast, Effort::Balanced, Effort::Smallest] {
        let png = ConversionOptions {
            png: PngOptions { effort },
            ..options(Format::Png)
        };
        let webp = ConversionOptions {
            webp: WebPOptions {
                lossless: true,
                effort,
                ..WebPOptions::default()
            },
            ..options(Format::WebP)
        };
        for options in [png, webp, options(Format::Bmp)] {
            let output = open(&convert(&source, &options).unwrap().output);
            assert_eq!(output.to_rgb8(), image.to_rgb8());
        }
    }
}

#[test]
fn sixteen_bit_depth_survives_png_and_is_reported_elsewhere() {
    let folder = workspace();
    let image: DynamicImage =
        ImageBuffer::from_fn(40, 30, |x, y| Luma([(x * 1601 + y * 7) as u16])).into();
    let source = save(folder.path(), "deep.png", &image);

    let png = convert(&source, &options(Format::Png)).unwrap();
    assert_eq!(open(&png.output).to_luma16(), image.to_luma16());
    assert!(png.notes.is_empty());

    let jpeg = convert(&source, &options(Format::Jpeg)).unwrap();
    assert_eq!(jpeg.notes, [ConversionNote::BitDepthReduced]);
}

#[test]
fn quality_controls_file_size() {
    let folder = workspace();
    let source = save(folder.path(), "source.png", &photo(400, 300));
    let jpeg = |quality| {
        let options = ConversionOptions {
            jpeg: JpegOptions {
                quality,
                ..JpegOptions::default()
            },
            ..options(Format::Jpeg)
        };
        convert(&source, &options).unwrap().output_size
    };
    let webp = |quality| {
        let options = ConversionOptions {
            webp: WebPOptions {
                quality,
                ..WebPOptions::default()
            },
            ..options(Format::WebP)
        };
        convert(&source, &options).unwrap().output_size
    };
    assert!(jpeg(30) < jpeg(75) && jpeg(75) < jpeg(98));
    assert!(webp(30) < webp(75) && webp(75) < webp(98));
}

#[test]
fn transparency_is_preserved_where_supported() {
    let folder = workspace();
    let image = half_transparent(32, 16);
    let source = save(folder.path(), "alpha.png", &image);
    for format in [Format::Png, Format::WebP, Format::Bmp] {
        let report = convert(&source, &options(format)).unwrap();
        let output = open(&report.output).to_rgba8();
        assert_eq!(output.get_pixel(2, 8).0[3], 0, "{format:?}");
        assert_eq!(output.get_pixel(30, 8).0[3], 255, "{format:?}");
        assert!(report.notes.is_empty());
    }
}

#[test]
fn jpeg_uses_the_selected_background() {
    let folder = workspace();
    let source = save(folder.path(), "alpha.png", &half_transparent(64, 32));
    let options = ConversionOptions {
        background: [0, 200, 0],
        jpeg: JpegOptions {
            quality: 100,
            full_chroma: true,
            ..JpegOptions::default()
        },
        ..options(Format::Jpeg)
    };
    let report = convert(&source, &options).unwrap();
    let [red, green, blue] = open(&report.output).to_rgb8().get_pixel(4, 16).0;
    assert!(red < 6 && green.abs_diff(200) < 6 && blue < 6);
    assert_eq!(report.notes, [ConversionNote::TransparencyFlattened]);
}

#[test]
fn resizing_does_not_bleed_colors_from_transparent_pixels() {
    let folder = workspace();
    let source = save(folder.path(), "alpha.png", &half_transparent(200, 40));
    let options = ConversionOptions {
        resize: ResizeOptions {
            mode: ResizeMode::Percentage,
            percentage: 33,
            ..ResizeOptions::default()
        },
        ..options(Format::Png)
    };
    let output = open(&convert(&source, &options).unwrap().output).to_rgba8();
    for Rgba([red, _, _, alpha]) in output.pixels() {
        assert!(*alpha == 0 || *red < 8, "red fringe with alpha {alpha}");
    }
}

#[test]
fn aspect_ratio_is_kept_when_fitting() {
    let folder = workspace();
    let source = save(folder.path(), "wide.png", &photo(300, 100));
    let options = ConversionOptions {
        resize: ResizeOptions {
            mode: ResizeMode::Fit,
            max_width: 150,
            max_height: 150,
            ..ResizeOptions::default()
        },
        ..options(Format::WebP)
    };
    let report = convert(&source, &options).unwrap();
    assert_eq!((report.width, report.height), (150, 50));
    assert_eq!(open(&report.output).dimensions(), (150, 50));
}

#[test]
fn growing_files_are_reported_honestly() {
    let folder = workspace();
    let source = save(folder.path(), "small.webp", &photo(200, 200));
    let report = convert(&source, &options(Format::Bmp)).unwrap();
    assert!(report.output_size > report.original_size);
}

#[test]
fn duplicate_names_receive_a_number() {
    let folder = workspace();
    let source = save(folder.path(), "photo.png", &photo(20, 20));
    let original = std::fs::read(&source).unwrap();
    convert(&source, &options(Format::Png)).unwrap();
    convert(&source, &options(Format::Png)).unwrap();
    assert_eq!(
        file_names(folder.path()),
        ["photo (1).png", "photo (2).png", "photo.png"]
    );
    assert_eq!(std::fs::read(&source).unwrap(), original);
}

#[test]
fn unicode_names_and_affixes_are_supported() {
    let folder = workspace();
    let nested = folder.path().join("Tatil Fotoğrafları 写真");
    std::fs::create_dir(&nested).unwrap();
    let source = save(&nested, "İstanbul gün batımı ☀.png", &photo(20, 20));
    let output = OutputOptions {
        destination: OutputDestination::CustomFolder,
        folder: Some(folder.path().join("çıktı").join("yeni")),
        prefix: "küçük-".into(),
        suffix: "-ığ".into(),
    };
    let report = convert_into(&source, &options(Format::Jpeg), &output).unwrap();
    assert_eq!(
        report.output,
        folder
            .path()
            .join("çıktı")
            .join("yeni")
            .join("küçük-İstanbul gün batımı ☀-ığ.jpg")
    );
    assert!(report.output.exists());
}

fn textured(width: u32, height: u32) -> DynamicImage {
    let mut state = 0x2545_f491_u32;
    ImageBuffer::from_fn(width, height, |x, y| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let noise = state % 64;
        Rgba([
            (x * 180 / width + noise) as u8,
            (y * 180 / height + noise) as u8,
            (96 + noise) as u8,
            255,
        ])
    })
    .into()
}

fn limited(format: Format, kilobytes: u32) -> ConversionOptions {
    ConversionOptions {
        size_limit: SizeLimit {
            enabled: true,
            kilobytes,
        },
        ..options(format)
    }
}

#[test]
fn size_limit_lowers_quality_only_as_far_as_needed() {
    let folder = workspace();
    let source = save(folder.path(), "texture.png", &textured(480, 320));
    for format in [Format::Jpeg, Format::WebP] {
        let unlimited = convert(&source, &options(format)).unwrap();
        assert_eq!(unlimited.reduced_quality, None);

        let kilobytes = (unlimited.output_size / 2 / 1024) as u32;
        let report = convert(&source, &limited(format, kilobytes)).unwrap();
        let limit = u64::from(kilobytes) * 1024;
        let quality = report.reduced_quality.unwrap();
        assert!(quality < 80, "{format:?} used quality {quality}");
        assert!(report.output_size <= limit);
        assert!(report.notes.is_empty());
        assert_eq!(report.output_size, report.output.metadata().unwrap().len());

        let step_up = ConversionOptions {
            jpeg: JpegOptions {
                quality: quality + 4,
                ..JpegOptions::default()
            },
            webp: WebPOptions {
                quality: quality + 4,
                ..WebPOptions::default()
            },
            ..options(format)
        };
        let better = convert(&source, &step_up).unwrap();
        assert!(better.output_size > limit - limit / 20, "{format:?}");
    }
}

#[test]
fn size_limit_leaves_smaller_files_and_lossless_formats_alone() {
    let folder = workspace();
    let source = save(folder.path(), "texture.png", &textured(200, 160));
    for format in [Format::Jpeg, Format::WebP] {
        let plain = convert(&source, &options(format)).unwrap();
        let report = convert(&source, &limited(format, 10_000)).unwrap();
        assert_eq!(report.reduced_quality, None);
        assert_eq!(report.output_size, plain.output_size);
    }
    let lossless = ConversionOptions {
        webp: WebPOptions {
            lossless: true,
            ..WebPOptions::default()
        },
        ..limited(Format::WebP, 1)
    };
    for options in [lossless, limited(Format::Png, 1), limited(Format::Bmp, 1)] {
        let report = convert(&source, &options).unwrap();
        assert!(report.output_size > 1024);
        assert_eq!(report.reduced_quality, None);
        assert!(report.notes.is_empty());
    }
}

#[test]
fn unreachable_size_limit_is_reported() {
    let folder = workspace();
    let source = save(folder.path(), "texture.png", &textured(900, 700));
    for format in [Format::Jpeg, Format::WebP] {
        let report = convert(&source, &limited(format, 1)).unwrap();
        assert!(report.output_size > 1024);
        assert!(report.reduced_quality.is_some_and(|quality| quality <= 2));
        assert_eq!(report.notes, [ConversionNote::SizeLimitNotReached]);
    }
}

#[test]
fn previews_match_the_converted_file_and_write_nothing() {
    let folder = workspace();
    let source = save(folder.path(), "texture.png", &textured(300, 200));
    for format in Format::ALL {
        let options = ConversionOptions {
            resize: ResizeOptions {
                mode: ResizeMode::Percentage,
                percentage: 50,
                ..ResizeOptions::default()
            },
            ..limited(format, 8)
        };
        let preview = render_preview(&source, &options, &CancelToken::default()).unwrap();
        assert_eq!(file_names(folder.path()), ["texture.png"]);

        let report = convert(&source, &options).unwrap();
        assert_eq!((preview.width, preview.height), (150, 100));
        assert_eq!(preview.original_size, report.original_size);
        assert_eq!(preview.output_size, report.output_size);
        assert_eq!(preview.reduced_quality, report.reduced_quality);
        assert_eq!(preview.notes, report.notes);

        let (_, after) = preview
            .view(PreviewScale::Actual, (150, 100), PreviewFocus::default())
            .unwrap();
        assert_eq!(after.rgba, open(&report.output).into_rgba8().into_raw());
        fs::remove_file(report.output).unwrap();
    }
}

#[test]
fn oversized_previews_are_refused() {
    let folder = workspace();
    let source = save(folder.path(), "small.png", &photo(200, 200));
    let options = ConversionOptions {
        resize: ResizeOptions {
            mode: ResizeMode::Dimensions,
            width: 16_000,
            lock_aspect_ratio: true,
            allow_upscaling: true,
            ..ResizeOptions::default()
        },
        ..options(Format::Png)
    };
    let result = render_preview(&source, &options, &CancelToken::default());
    assert!(matches!(result, Err(ConvertError::PreviewTooLarge)));
}
