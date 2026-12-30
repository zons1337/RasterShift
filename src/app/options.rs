use std::path::PathBuf;

use rastershift_core::{
    conversion,
    models::{
        BmpOptions, ConversionOptions, Dimension, JpegOptions, OutputDestination, OutputOptions,
        PngOptions, ResizeOptions, SizeLimit, WebPOptions,
    },
    settings::Settings,
};
use slint::{Color, ComponentHandle, Global};

use crate::ui::{MainWindow, Options, Preferences, Strings, Theme};

pub fn show(window: &MainWindow, settings: &Settings) {
    let ui = Options::get(window);
    let conversion = &settings.conversion;
    ui.set_format(conversion.format.into());
    ui.set_jpeg_quality(conversion.jpeg.quality.into());
    ui.set_jpeg_progressive(conversion.jpeg.progressive);
    ui.set_jpeg_full_chroma(conversion.jpeg.full_chroma);
    ui.set_webp_lossless(conversion.webp.lossless);
    ui.set_webp_quality(conversion.webp.quality.into());
    ui.set_webp_effort(conversion.webp.effort.into());
    ui.set_png_effort(conversion.png.effort.into());
    ui.set_bmp_transparency(conversion.bmp.keep_transparency);
    ui.set_strip_metadata(conversion.strip_metadata);
    ui.set_size_limited(conversion.size_limit.enabled);
    ui.set_size_limit(to_ui(conversion.size_limit.kilobytes));
    show_background(&ui, conversion.background);

    let resize = &conversion.resize;
    ui.set_resize(resize.mode.into());
    ui.set_percentage(to_ui(resize.percentage));
    ui.set_width(to_ui(resize.width));
    ui.set_height(to_ui(resize.height));
    ui.set_lock_ratio(resize.lock_aspect_ratio);
    ui.set_height_leads(resize.leading_dimension == Dimension::Height);
    ui.set_max_width(to_ui(resize.max_width));
    ui.set_max_height(to_ui(resize.max_height));
    ui.set_allow_upscaling(resize.allow_upscaling);

    let output = &settings.output;
    ui.set_custom_folder(output.destination == OutputDestination::CustomFolder);
    ui.set_prefix(output.prefix.as_str().into());
    ui.set_suffix(output.suffix.as_str().into());
    show_output(window, settings);

    let preferences = Preferences::get(window);
    preferences.set_language(settings.language.into());
    preferences.set_performance(settings.performance.into());
    preferences.set_include_subfolders(settings.include_subfolders);
    window.global::<Theme>().set_mode(settings.theme.into());
}

pub fn show_output(window: &MainWindow, settings: &Settings) {
    let ui = Options::get(window);
    let folder = settings.output.folder.as_deref();
    ui.set_folder(
        folder
            .map(|folder| folder.to_string_lossy().into_owned())
            .unwrap_or_default()
            .into(),
    );
    let stem = Strings::get(window).get_example_stem();
    let preview =
        conversion::file_name_preview(&stem, &settings.output, settings.conversion.format);
    ui.set_name_preview(preview.into());
}

pub fn read(window: &MainWindow, folder: Option<PathBuf>) -> Settings {
    let ui = Options::get(window);
    let preferences = Preferences::get(window);
    let background = ui.get_background();
    Settings {
        language: preferences.get_language().into(),
        theme: window.global::<Theme>().get_mode().into(),
        performance: preferences.get_performance().into(),
        include_subfolders: preferences.get_include_subfolders(),
        conversion: ConversionOptions {
            format: ui.get_format().into(),
            jpeg: JpegOptions {
                quality: to_quality(ui.get_jpeg_quality()),
                progressive: ui.get_jpeg_progressive(),
                full_chroma: ui.get_jpeg_full_chroma(),
            },
            webp: WebPOptions {
                lossless: ui.get_webp_lossless(),
                quality: to_quality(ui.get_webp_quality()),
                effort: ui.get_webp_effort().into(),
            },
            png: PngOptions {
                effort: ui.get_png_effort().into(),
            },
            bmp: BmpOptions {
                keep_transparency: ui.get_bmp_transparency(),
            },
            size_limit: SizeLimit {
                enabled: ui.get_size_limited(),
                kilobytes: to_positive(ui.get_size_limit()),
            },
            background: [background.red(), background.green(), background.blue()],
            resize: ResizeOptions {
                mode: ui.get_resize().into(),
                percentage: to_positive(ui.get_percentage()),
                width: to_positive(ui.get_width()),
                height: to_positive(ui.get_height()),
                lock_aspect_ratio: ui.get_lock_ratio(),
                leading_dimension: if ui.get_height_leads() {
                    Dimension::Height
                } else {
                    Dimension::Width
                },
                max_width: to_positive(ui.get_max_width()),
                max_height: to_positive(ui.get_max_height()),
                allow_upscaling: ui.get_allow_upscaling(),
            },
            strip_metadata: ui.get_strip_metadata(),
        },
        output: OutputOptions {
            destination: if ui.get_custom_folder() {
                OutputDestination::CustomFolder
            } else {
                OutputDestination::BesideOriginal
            },
            folder,
            prefix: ui.get_prefix().into(),
            suffix: ui.get_suffix().into(),
        },
    }
}

pub fn show_background(ui: &Options, [red, green, blue]: [u8; 3]) {
    ui.set_background(Color::from_rgb_u8(red, green, blue));
    ui.set_background_code(format!("#{red:02X}{green:02X}{blue:02X}").into());
}

pub fn parse_color(code: &str) -> Option<[u8; 3]> {
    let digits = code.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [_, red, green, blue] = value.to_be_bytes();
    Some([red, green, blue])
}

fn to_ui(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn to_positive(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(1).max(1)
}

fn to_quality(value: i32) -> u8 {
    value.clamp(1, 100) as u8
}

#[cfg(test)]
mod tests {
    use super::parse_color;

    #[test]
    fn color_codes_are_validated() {
        assert_eq!(parse_color("#1C1c1E"), Some([0x1C, 0x1C, 0x1E]));
        assert_eq!(parse_color("ffffff"), Some([255, 255, 255]));
        assert_eq!(parse_color("#fff"), None);
        assert_eq!(parse_color("#ğ1234"), None);
        assert_eq!(parse_color("+12345"), None);
    }
}
