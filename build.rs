use std::{env, error::Error};

use slint_build::{CompilerConfiguration, DefaultTranslationContext};

const TRANSLATIONS: &str = "ui/i18n";
const ICON: &str = "assets/branding/rastershift.ico";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed={TRANSLATIONS}");
    let configuration = CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations(TRANSLATIONS)
        .with_default_translation_context(DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/main.slint", configuration)?;

    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|target| target == "windows") {
        println!("cargo:rerun-if-changed={ICON}");
        println!("cargo:rerun-if-changed=assets/windows/rastershift.manifest");
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set_manifest_file("assets/windows/rastershift.manifest")
            .set("ProductName", "RasterShift")
            .set("FileDescription", "RasterShift")
            .set("CompanyName", "zons1337")
            .set("LegalCopyright", "Copyright (C) 2026 zons1337")
            .set("OriginalFilename", "rastershift.exe")
            .compile()?;
    }
    Ok(())
}
