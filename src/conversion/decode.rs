use std::{
    fs::File,
    io::{BufRead, BufReader, Cursor, Read, Seek, SeekFrom},
    path::Path,
};

use image::{
    DynamicImage, ImageDecoder, ImageError, Limits,
    codecs::{bmp::BmpDecoder, jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder},
    metadata::Orientation,
};

use super::jpeg_header::{self, JpegHeader};
use crate::{
    errors::{ConvertError, Result},
    models::{Format, SourceInfo},
    processing::CancelToken,
};

pub const MAX_FILE_SIZE: u64 = 1 << 30;
pub const MAX_DECODED_BYTES: u64 = 1 << 30;

const READ_BUFFER: usize = 64 * 1024;
const EXIF_HEADER: &[u8] = b"Exif\0\0";

pub struct DecodedImage {
    pub image: DynamicImage,
    pub info: SourceInfo,
    pub metadata: Metadata,
}

#[derive(Debug, Default)]
pub struct Metadata {
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
    pub xmp: Option<Vec<u8>>,
    pub has_iptc: bool,
}

struct OpenedImage {
    decoder: Box<dyn ImageDecoder>,
    animated: bool,
}

struct CancellableFile {
    file: File,
    cancel: CancelToken,
}

impl Read for CancellableFile {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.cancel.check_io()?;
        self.file.read(buffer)
    }
}

impl Seek for CancellableFile {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(position)
    }
}

pub fn probe(path: &Path) -> Result<SourceInfo> {
    let (mut reader, format, file_size) = open_source(path, &CancelToken::default())?;
    match format {
        Format::Jpeg => {
            let header =
                jpeg_header::read_header(&mut reader).map_err(ConvertError::from_source_io)?;
            jpeg_info(&header, file_size)
        }
        _ => {
            let mut opened = open_decoder(reader, format)?;
            let orientation = opened
                .decoder
                .exif_metadata()
                .ok()
                .flatten()
                .map_or(Orientation::NoTransforms, |exif| orientation_of(&exif));
            describe(&opened, format, file_size, orientation)
        }
    }
}

pub fn decode(path: &Path, cancel: &CancelToken) -> Result<DecodedImage> {
    decode_source(path, cancel).map_err(|error| {
        if cancel.is_cancelled() {
            ConvertError::Cancelled
        } else {
            error
        }
    })
}

pub fn decode_encoded(bytes: Vec<u8>, format: Format) -> Result<(DynamicImage, Option<Vec<u8>>)> {
    let mut opened = open_decoder(Cursor::new(bytes), format)?;
    let icc = opened.decoder.icc_profile().ok().flatten();
    let (width, height) = opened.decoder.dimensions();
    let image = DynamicImage::from_decoder(opened.decoder)
        .map_err(|error| ConvertError::from_decoder(error, width, height))?;
    Ok((image, icc))
}

fn decode_source(path: &Path, cancel: &CancelToken) -> Result<DecodedImage> {
    let (mut reader, format, file_size) = open_source(path, cancel)?;
    if format == Format::Jpeg {
        let header = jpeg_header::read_header(&mut reader).map_err(ConvertError::from_source_io)?;
        jpeg_info(&header, file_size)?;
        if !jpeg_header::is_complete(&mut reader, &header).map_err(ConvertError::from_source_io)? {
            return Err(ConvertError::Corrupted("the file is truncated".into()));
        }
        reader.rewind().map_err(ConvertError::from_source_io)?;
    }

    let mut opened = open_decoder(reader, format)?;
    let mut metadata = read_metadata(opened.decoder.as_mut());
    let orientation = metadata
        .exif
        .as_deref()
        .map_or(Orientation::NoTransforms, orientation_of);
    let info = describe(&opened, format, file_size, orientation)?;

    let (width, height) = (info.width, info.height);
    let mut image = DynamicImage::from_decoder(opened.decoder)
        .map_err(|error| ConvertError::from_decoder(error, width, height))?;
    if orientation != Orientation::NoTransforms {
        image.apply_orientation(orientation);
        metadata.reset_orientation();
    }
    Ok(DecodedImage {
        image,
        info,
        metadata,
    })
}

fn open_source(
    path: &Path,
    cancel: &CancelToken,
) -> Result<(BufReader<CancellableFile>, Format, u64)> {
    let file = File::open(path).map_err(ConvertError::from_source_io)?;
    let attributes = file.metadata().map_err(ConvertError::from_source_io)?;
    if !attributes.is_file() {
        return Err(ConvertError::UnsupportedFormat);
    }
    let size = attributes.len();
    if size > MAX_FILE_SIZE {
        return Err(ConvertError::FileTooLarge { size });
    }
    let mut reader = BufReader::with_capacity(
        READ_BUFFER,
        CancellableFile {
            file,
            cancel: cancel.clone(),
        },
    );
    let signature = reader.fill_buf().map_err(ConvertError::from_source_io)?;
    let format = Format::from_signature(signature).ok_or(ConvertError::UnsupportedFormat)?;
    Ok((reader, format, size))
}

fn open_decoder(reader: impl BufRead + Seek + 'static, format: Format) -> Result<OpenedImage> {
    let opened = match format {
        Format::Png => PngDecoder::with_limits(reader, decoder_limits()).and_then(|decoder| {
            let animated = decoder.is_apng()?;
            Ok(OpenedImage {
                decoder: Box::new(decoder),
                animated,
            })
        }),
        Format::Jpeg => JpegDecoder::new(reader).map(static_image),
        Format::Bmp => BmpDecoder::new(reader).map(static_image),
        Format::WebP => WebPDecoder::new(reader).map(|decoder| {
            let animated = decoder.has_animation();
            OpenedImage {
                decoder: Box::new(decoder),
                animated,
            }
        }),
    };
    opened
        .and_then(|mut opened| {
            opened.decoder.set_limits(decoder_limits())?;
            Ok(opened)
        })
        .map_err(|error: ImageError| ConvertError::from_decoder(error, 0, 0))
}

fn static_image(decoder: impl ImageDecoder + 'static) -> OpenedImage {
    OpenedImage {
        decoder: Box::new(decoder),
        animated: false,
    }
}

fn decoder_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    limits
}

fn describe(
    opened: &OpenedImage,
    format: Format,
    file_size: u64,
    orientation: Orientation,
) -> Result<SourceInfo> {
    let (width, height) = opened.decoder.dimensions();
    let bytes_per_pixel = u64::from(opened.decoder.color_type().bytes_per_pixel());
    let (width, height) = oriented(width, height, orientation);
    Ok(SourceInfo {
        format,
        width,
        height,
        file_size,
        decoded_bytes: checked_decoded_bytes(width, height, bytes_per_pixel)?,
        animated: opened.animated,
    })
}

fn jpeg_info(header: &JpegHeader, file_size: u64) -> Result<SourceInfo> {
    let orientation = header
        .exif
        .as_deref()
        .map_or(Orientation::NoTransforms, orientation_of);
    let (width, height) = oriented(header.width, header.height, orientation);
    let bytes_per_pixel = if header.components == 1 { 1 } else { 3 };
    Ok(SourceInfo {
        format: Format::Jpeg,
        width,
        height,
        file_size,
        decoded_bytes: checked_decoded_bytes(width, height, bytes_per_pixel)?,
        animated: false,
    })
}

fn checked_decoded_bytes(width: u32, height: u32, bytes_per_pixel: u64) -> Result<u64> {
    if width == 0 || height == 0 {
        return Err(ConvertError::Corrupted("the image has no pixels".into()));
    }
    u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(bytes_per_pixel))
        .filter(|&bytes| bytes <= MAX_DECODED_BYTES)
        .ok_or(ConvertError::ImageTooLarge { width, height })
}

fn oriented(width: u32, height: u32, orientation: Orientation) -> (u32, u32) {
    match orientation {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (height, width),
        _ => (width, height),
    }
}

fn orientation_of(exif: &[u8]) -> Orientation {
    Orientation::from_exif_chunk(exif).unwrap_or(Orientation::NoTransforms)
}

fn read_metadata(decoder: &mut dyn ImageDecoder) -> Metadata {
    Metadata {
        icc: decoder.icc_profile().ok().flatten(),
        exif: decoder.exif_metadata().ok().flatten().map(|exif| {
            match exif.strip_prefix(EXIF_HEADER) {
                Some(stripped) => stripped.to_vec(),
                None => exif,
            }
        }),
        xmp: decoder.xmp_metadata().ok().flatten(),
        has_iptc: decoder.iptc_metadata().is_ok_and(|iptc| iptc.is_some()),
    }
}

impl Metadata {
    fn reset_orientation(&mut self) {
        if let Some(exif) = &mut self.exif {
            let _ = Orientation::remove_from_exif_chunk(exif);
        }
        if let Some(xmp) = &mut self.xmp {
            reset_xmp_orientation(xmp);
        }
    }
}

fn reset_xmp_orientation(xmp: &mut [u8]) {
    for tag in [b"tiff:Orientation=\"".as_slice(), b"tiff:Orientation>"] {
        let mut start = 0;
        while let Some(offset) = xmp[start..]
            .windows(tag.len())
            .position(|window| window == tag)
        {
            let value = start + offset + tag.len();
            if let Some(digit) = xmp.get_mut(value).filter(|byte| byte.is_ascii_digit()) {
                *digit = b'1';
            }
            start = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::reset_xmp_orientation;

    #[test]
    fn resets_orientation_in_both_xmp_notations() {
        let mut xmp = b"<a tiff:Orientation=\"6\"/><tiff:Orientation>8</tiff:Orientation>".to_vec();
        reset_xmp_orientation(&mut xmp);
        assert_eq!(
            xmp,
            b"<a tiff:Orientation=\"1\"/><tiff:Orientation>1</tiff:Orientation>"
        );
    }
}
