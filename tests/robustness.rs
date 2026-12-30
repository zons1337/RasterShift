mod common;

use std::fs;

use common::{convert, convert_into, file_names, options, photo, save, workspace};
use rastershift_core::{
    conversion,
    errors::ConvertError,
    models::{Format, OutputDestination, OutputOptions, ResizeMode, ResizeOptions},
};

#[test]
fn contents_decide_the_format_instead_of_the_extension() {
    let folder = workspace();
    let png = save(folder.path(), "real.png", &photo(24, 24));
    let disguised = folder.path().join("disguised.jpg");
    fs::rename(png, &disguised).unwrap();
    assert_eq!(conversion::probe(&disguised).unwrap().format, Format::Png);
    assert!(convert(&disguised, &options(Format::WebP)).is_ok());
}

#[test]
fn unsupported_files_are_rejected() {
    let folder = workspace();
    for (name, bytes) in [
        (
            "notes.png",
            b"plain text pretending to be an image".as_slice(),
        ),
        ("empty.jpg", b""),
        ("clip.gif", b"GIF89a\x01\0\x01\0\0\0\0"),
    ] {
        let path = folder.path().join(name);
        fs::write(&path, bytes).unwrap();
        assert!(
            matches!(
                conversion::probe(&path),
                Err(ConvertError::UnsupportedFormat)
            ),
            "{name}"
        );
    }
}

#[test]
fn truncated_images_fail_without_leaving_output() {
    for format in Format::ALL {
        let folder = workspace();
        let name = format!("cut.{}", format.extension());
        let source = save(folder.path(), &name, &photo(200, 150));
        let bytes = fs::read(&source).unwrap();
        fs::write(&source, &bytes[..bytes.len() / 2]).unwrap();
        let result = convert(&source, &options(Format::Png));
        assert!(
            matches!(result, Err(ConvertError::Corrupted(_))),
            "{format:?}: {result:?}"
        );
        assert_eq!(file_names(folder.path()), [name]);
    }
}

#[test]
fn damaged_bytes_never_panic() {
    let folder = workspace();
    for format in Format::ALL {
        let name = format!("source.{}", format.extension());
        let bytes = fs::read(save(folder.path(), &name, &photo(48, 48))).unwrap();
        let path = folder.path().join("damaged");
        for step in 0..60 {
            let mut damaged = bytes.clone();
            for offset in (step..damaged.len()).step_by(61) {
                damaged[offset] = damaged[offset].wrapping_mul(31).wrapping_add(17);
            }
            damaged[..12].copy_from_slice(&bytes[..12]);
            fs::write(&path, damaged).unwrap();
            let _ = conversion::probe(&path);
            if let Ok(report) = convert(&path, &options(Format::Bmp)) {
                fs::remove_file(report.output).unwrap();
            }
        }
    }
}

#[test]
fn decompression_bombs_are_refused_before_allocation() {
    let folder = workspace();
    let source = save(folder.path(), "bomb.bmp", &photo(8, 8));
    let mut bytes = fs::read(&source).unwrap();
    bytes[18..22].copy_from_slice(&60_000u32.to_le_bytes());
    bytes[22..26].copy_from_slice(&60_000u32.to_le_bytes());
    fs::write(&source, bytes).unwrap();
    assert!(matches!(
        conversion::probe(&source),
        Err(ConvertError::ImageTooLarge {
            width: 60_000,
            height: 60_000
        })
    ));
}

#[test]
fn oversized_targets_are_refused() {
    let folder = workspace();
    let source = save(folder.path(), "small.png", &photo(100, 100));
    let with_width = |format, width| {
        let mut options = options(format);
        options.resize = ResizeOptions {
            mode: ResizeMode::Dimensions,
            width,
            height: 10,
            lock_aspect_ratio: false,
            allow_upscaling: true,
            ..ResizeOptions::default()
        };
        convert(&source, &options)
    };
    assert!(matches!(
        with_width(Format::WebP, 16_384),
        Err(ConvertError::DimensionsUnsupported { max: 16_383, .. })
    ));
    assert!(matches!(
        with_width(Format::Jpeg, 65_536),
        Err(ConvertError::DimensionsUnsupported { max: 65_535, .. })
    ));
    assert!(matches!(
        with_width(Format::Png, 100_000_000),
        Err(ConvertError::ImageTooLarge { .. })
    ));
}

#[test]
fn missing_sources_and_folders_are_reported() {
    let folder = workspace();
    let missing = folder.path().join("missing.png");
    assert!(matches!(
        convert(&missing, &options(Format::Png)),
        Err(ConvertError::SourceMissing)
    ));

    let source = save(folder.path(), "photo.png", &photo(10, 10));
    let blocked = OutputOptions {
        destination: OutputDestination::CustomFolder,
        folder: Some(source.clone()),
        ..OutputOptions::default()
    };
    assert!(matches!(
        convert_into(&source, &options(Format::Png), &blocked),
        Err(ConvertError::OutputUnavailable(_))
    ));
}

#[cfg(windows)]
mod windows {
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt, path::Path, process::Command};

    use super::*;

    const EVERYONE: &str = "*S-1-1-0";

    fn icacls(folder: &Path, arguments: &[&str]) {
        let status = Command::new("icacls")
            .arg(folder)
            .args(arguments)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn denied_output_folders_are_reported() {
        let folder = workspace();
        let source = save(folder.path(), "photo.png", &photo(10, 10));
        let denied = folder.path().join("denied");
        fs::create_dir(&denied).unwrap();
        icacls(&denied, &["/deny", &format!("{EVERYONE}:(WD,AD)")]);
        let output = OutputOptions {
            destination: OutputDestination::CustomFolder,
            folder: Some(denied.clone()),
            ..OutputOptions::default()
        };
        let result = convert_into(&source, &options(Format::Png), &output);
        icacls(&denied, &["/remove:d", EVERYONE]);
        assert!(
            matches!(result, Err(ConvertError::OutputDenied)),
            "{result:?}"
        );
        assert!(file_names(&denied).is_empty());
    }

    #[test]
    fn locked_sources_are_reported() {
        let folder = workspace();
        let source = save(folder.path(), "photo.png", &photo(10, 10));
        let _lock = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&source)
            .unwrap();
        assert!(matches!(
            conversion::probe(&source),
            Err(ConvertError::SourceUnreadable(_))
        ));
    }
}
