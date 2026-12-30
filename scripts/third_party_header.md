# Third-party notices

RasterShift is distributed under the GNU General Public License, version 3 only. It includes the third-party components listed here, each under its own license. Where a component offers a choice of licenses, RasterShift uses it under a license compatible with GPL-3.0-only.

- **Slint** (all `slint` and `i-slint` packages) is used under GPL-3.0-only. The full text is in the [LICENSE](LICENSE) file. Copyright © SixtyFPS GmbH.
- **libwebp** is compiled into the application through `libwebp-sys` under the BSD 3-Clause license. Copyright © Google Inc.
- **Lucide** icons are included under the ISC license, with portions from Feather under the MIT license.
- **jpeg-encoder** contains code derived from libjpeg. This software is based in part on the work of the Independent JPEG Group.
- The **Rust standard library** is included under the MIT or Apache-2.0 license. Copyright © The Rust Project contributors.

## Corresponding source

The source code of RasterShift is in the repository this file belongs to, at the tag that matches the release. `Cargo.lock` records the exact version and checksum of every component below. The source of each component can be downloaded from its linked crates.io page, or all of them at once with `cargo vendor --locked`.
