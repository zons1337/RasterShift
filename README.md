<img src="assets/branding/rastershift.png" width="128" height="128" alt="">

# RasterShift

A native Windows app that converts and compresses images in batches. Everything runs on your computer.

[Website](https://rastershift.vercel.app) · [Download](../../releases/latest)

## Screenshots

![A finished batch in the dark theme](docs/screenshots/dark.png)

![A before and after preview with a file size limit](docs/screenshots/preview.png)

![Selected files and JPEG options in the light theme](docs/screenshots/light.png)

## Features

- Convert single files, a selection, or whole folders, with drag and drop
- See the original size, final size and real difference for every file, including when a file grows
- Compare before and after with a draggable divider and see the exact final size before converting
- Lossy and lossless compression with quality and effort controls
- Set a maximum file size for JPEG and lossy WebP, and quality is lowered only as far as needed
- Resize by percentage, by exact dimensions or to fit within limits, with optional enlarging
- Choose the color that replaces transparent areas when the output format has no transparency
- Remove EXIF, GPS and XMP data, or keep it where the format allows
- Correct orientation and color profiles, with a note on any file that loses information
- Save next to the originals or in another folder, with an optional prefix and suffix
- Existing files are never overwritten. A number is added to the new name instead
- Cancel at any time and retry failed files
- English and Turkish, with light and dark themes

## Supported formats

| Format | Input | Output | Output options |
| --- | :---: | :---: | --- |
| PNG | Yes | Yes | Lossless with three effort levels |
| JPEG | Yes | Yes | Quality, maximum size, progressive loading, 4:2:0 or 4:4:4 color |
| WebP | Yes | Yes | Lossy with quality and maximum size, or lossless with three effort levels |
| BMP | Yes | Yes | With or without transparency |

Files are recognized by their contents, not by their extension.

- Animated PNG and WebP files can be read, but only the first frame is saved. The app asks before converting them.
- BMP files cannot store EXIF or XMP data. Colors are converted to sRGB for this format.
- 16-bit color is kept only when converting PNG to PNG.
- Files and decoded images are limited to 1 GiB each.
- A file that cannot reach the chosen maximum size is still converted, with a note. Its dimensions are never changed to make it fit.
- Very large images, from roughly 90 megapixels, can be converted but not previewed.

## Installation

RasterShift runs on 64-bit Windows 10 and Windows 11.

1. Download the `.zip` file from the [Releases](../../releases) page.
2. Extract it to any folder.
3. Run `RasterShift.exe`.

The app is portable and needs no installer. The executable is not digitally signed, so Windows may show a warning the first time it runs.

To check the download, compare its hash with the published `.sha256` file:

```powershell
Get-FileHash .\RasterShift-0.2.0-windows-x64.zip -Algorithm SHA256
```

Settings are stored in `%APPDATA%\zons1337\RasterShift`. Delete that folder to remove them.

## Usage

1. Add files or folders with the toolbar, or drop them on the window.
2. Choose the output format, compression, size and folder in the right panel.
3. Select the eye icon next to a file to compare it before and after. Drag the divider, and choose **Actual size** to check details.
4. Select **Convert all**, or select some files first and use **Convert selected**.

| Shortcut | Action |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>O</kbd> | Add files |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>O</kbd> | Add a folder |
| <kbd>Ctrl</kbd> + <kbd>Enter</kbd> | Convert |
| <kbd>Esc</kbd> | Cancel the conversion |
| <kbd>Delete</kbd> | Remove the selected files from the list |
| <kbd>F3</kbd> | Preview the focused file |
| <kbd>Enter</kbd> | Show the converted file in its folder |

Removing a file from the list never deletes it from the disk.

## Building from source

You need:

- [Rust](https://rustup.rs). The version in `rust-toolchain.toml` is installed automatically.
- Visual Studio 2022 or its Build Tools, with the **Desktop development with C++** workload

```powershell
cargo build --release --locked
```

The executable is created at `target\release\rastershift.exe`. To create the portable package and its checksum in `dist`:

```powershell
.\scripts\package.ps1
```

## Performance and privacy

These figures were measured with the 0.1.0 release build on Windows 11, an Intel Core i5-12400F and 16 GB of memory.

| Measurement | Result |
| --- | --- |
| First launch until the window responds | 0.37 s |
| Repeated launches until the window responds | 56–66 ms |
| Memory when idle | 27 MB |
| Memory when idle with 150 files listed | 29 MB |
| Processor use when idle | Below 0.1% |
| 150 PNG and JPEG images of 4–8 megapixels to WebP, quality 80 | 11.1 s |
| Peak memory during that batch | 375 MB |

Memory is the working set. Results depend on the hardware and the images.

The **Low resource** mode converts one image at a time with background priority. It is slower and leaves the computer free for other work.

RasterShift has no accounts, ads or telemetry and makes no network requests. The **Website** button opens a page in your browser only when you select it.

## Contributing

Bug reports and pull requests are welcome. Before opening a pull request, run:

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

- Interface text belongs in `ui/i18n/strings.slint`, with its Turkish translation in `ui/i18n/tr/LC_MESSAGES/rastershift.po`.
- After changing a dependency, run `python scripts/third_party_notices.py` to update the license notices.

## License

Copyright © 2026 [zons1337](https://zons1337.com)

RasterShift is free software under the [GNU General Public License, version 3 only](LICENSE).

## Built With & Dependencies

| Project | Purpose | License |
| --- | --- | --- |
| [Rust](https://www.rust-lang.org) | Programming language and standard library | MIT or Apache-2.0 |
| [Slint](https://github.com/slint-ui/slint) (`slint`, `slint-build`) | User interface and its build step | GPL-3.0-only |
| [image](https://github.com/image-rs/image) | Decoding and pixel handling | MIT or Apache-2.0 |
| [oxipng](https://github.com/oxipng/oxipng) | PNG compression | MIT |
| [jpeg-encoder](https://github.com/vstroebel/jpeg-encoder) | JPEG compression | (MIT or Apache-2.0) and IJG |
| [webp](https://github.com/jaredforth/webp) | WebP compression through [libwebp](https://chromium.googlesource.com/webm/libwebp) | MIT or Apache-2.0, libwebp BSD-3-Clause |
| [fast_image_resize](https://github.com/cykooz/fast_image_resize) | Resizing | MIT or Apache-2.0 |
| [moxcms](https://github.com/awxkee/moxcms) | Color profile conversion | BSD-3-Clause or Apache-2.0 |
| [rfd](https://github.com/PolyMeilex/rfd) | Windows file dialogs | MIT |
| [serde](https://github.com/serde-rs/serde) and [serde_json](https://github.com/serde-rs/json) | Settings file | MIT or Apache-2.0 |
| [directories](https://github.com/soc/directories-rs) | Settings location | MIT or Apache-2.0 |
| [tempfile](https://github.com/Stebalien/tempfile) | Safe writing of output files | MIT or Apache-2.0 |
| [thiserror](https://github.com/dtolnay/thiserror) | Error types | MIT or Apache-2.0 |
| [sys-locale](https://github.com/1Password/sys-locale) | System language detection | MIT or Apache-2.0 |
| [windows-sys](https://github.com/microsoft/windows-rs) | Windows API bindings | MIT or Apache-2.0 |
| [winresource](https://github.com/BenjaminRi/winresource) | Icon and version details of the executable (build only) | MIT |
| [Lucide](https://lucide.dev) | Interface icons | ISC, portions MIT |

All direct and indirect components, with their license texts, are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
