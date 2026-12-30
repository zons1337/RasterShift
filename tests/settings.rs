use std::fs;

use rastershift_core::{
    models::{Format, OutputDestination, ResizeMode, SizeLimit},
    processing::PerformanceMode,
    settings::{Language, Settings, SettingsStore, Theme},
};

#[test]
fn settings_survive_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(&folder.path().join("yapılandırma"));
    let mut settings = Settings {
        language: Language::Turkish,
        theme: Theme::Dark,
        performance: PerformanceMode::LowResource,
        include_subfolders: false,
        ..Settings::default()
    };
    settings.conversion.format = Format::Jpeg;
    settings.conversion.jpeg.quality = 61;
    settings.conversion.size_limit = SizeLimit {
        enabled: true,
        kilobytes: 350,
    };
    settings.conversion.resize.mode = ResizeMode::Fit;
    settings.output.destination = OutputDestination::CustomFolder;
    settings.output.folder = Some(folder.path().join("çıktı"));
    store.save(&settings).unwrap();
    store.save(&settings).unwrap();
    assert_eq!(store.load(), settings);
}

#[test]
fn damaged_or_missing_settings_fall_back_to_defaults() {
    let folder = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(folder.path());
    assert_eq!(store.load(), Settings::default());
    fs::write(folder.path().join("settings.json"), "{ not json").unwrap();
    assert_eq!(store.load(), Settings::default());
}

#[test]
fn settings_from_other_versions_keep_known_values() {
    let folder = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(folder.path());
    fs::write(
        folder.path().join("settings.json"),
        r#"{ "theme": "light", "unknown": 1, "conversion": { "format": "png" } }"#,
    )
    .unwrap();
    let settings = store.load();
    assert_eq!(settings.theme, Theme::Light);
    assert_eq!(settings.conversion.format, Format::Png);
    assert_eq!(settings.conversion.jpeg.quality, 82);
    assert_eq!(settings.conversion.size_limit, SizeLimit::default());
}
