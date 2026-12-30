use std::io::{self, Read, Seek, SeekFrom};

const MARKER_PREFIX: u8 = 0xFF;
const START_OF_IMAGE: u8 = 0xD8;
const END_OF_IMAGE: u8 = 0xD9;
const START_OF_SCAN: u8 = 0xDA;
const APP1: u8 = 0xE1;
const EXIF_HEADER: &[u8] = b"Exif\0\0";
const TAIL_BLOCK: u64 = 64 * 1024;

pub struct JpegHeader {
    pub width: u32,
    pub height: u32,
    pub components: u8,
    pub exif: Option<Vec<u8>>,
    scan_offset: u64,
}

pub fn read_header<R: Read + Seek>(reader: &mut R) -> io::Result<JpegHeader> {
    let mut start = [0; 2];
    reader.read_exact(&mut start)?;
    if start != [MARKER_PREFIX, START_OF_IMAGE] {
        return Err(invalid_data("missing start of image marker"));
    }

    let mut frame = None;
    let mut exif = None;
    loop {
        let marker = next_marker(reader)?;
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            continue;
        }
        if marker == END_OF_IMAGE {
            return Err(invalid_data("image contains no scan data"));
        }
        let length = usize::from(read_u16(reader)?)
            .checked_sub(2)
            .ok_or_else(|| invalid_data("invalid segment length"))?;

        if marker == START_OF_SCAN {
            let (width, height, components) =
                frame.ok_or_else(|| invalid_data("scan precedes frame header"))?;
            return Ok(JpegHeader {
                width,
                height,
                components,
                exif,
                scan_offset: reader.stream_position()?,
            });
        }
        if is_frame_header(marker) && length >= 6 {
            let mut data = [0; 6];
            reader.read_exact(&mut data)?;
            let height = u32::from(u16::from_be_bytes([data[1], data[2]]));
            let width = u32::from(u16::from_be_bytes([data[3], data[4]]));
            frame = Some((width, height, data[5]));
            skip(reader, length - data.len())?;
        } else if marker == APP1 && exif.is_none() {
            let mut segment = vec![0; length];
            reader.read_exact(&mut segment)?;
            exif = segment.strip_prefix(EXIF_HEADER).map(<[u8]>::to_vec);
        } else {
            skip(reader, length)?;
        }
    }
}

pub fn is_complete<R: Read + Seek>(reader: &mut R, header: &JpegHeader) -> io::Result<bool> {
    let mut end = reader.seek(SeekFrom::End(0))?;
    let mut block = Vec::new();
    while end > header.scan_offset + 1 {
        let start = end.saturating_sub(TAIL_BLOCK).max(header.scan_offset);
        reader.seek(SeekFrom::Start(start))?;
        block.clear();
        reader.by_ref().take(end - start).read_to_end(&mut block)?;
        if block
            .windows(2)
            .any(|pair| pair == [MARKER_PREFIX, END_OF_IMAGE])
        {
            return Ok(true);
        }
        if start == header.scan_offset {
            break;
        }
        end = start + 1;
    }
    Ok(false)
}

fn is_frame_header(marker: u8) -> bool {
    matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC)
}

fn next_marker<R: Read>(reader: &mut R) -> io::Result<u8> {
    while read_u8(reader)? != MARKER_PREFIX {}
    loop {
        match read_u8(reader)? {
            MARKER_PREFIX => {}
            0 => while read_u8(reader)? != MARKER_PREFIX {},
            marker => return Ok(marker),
        }
    }
}

fn read_u8<R: Read>(reader: &mut R) -> io::Result<u8> {
    let mut byte = [0];
    reader.read_exact(&mut byte)?;
    Ok(byte[0])
}

fn read_u16<R: Read>(reader: &mut R) -> io::Result<u16> {
    let mut bytes = [0; 2];
    reader.read_exact(&mut bytes)?;
    Ok(u16::from_be_bytes(bytes))
}

fn skip<R: Seek>(reader: &mut R, length: usize) -> io::Result<()> {
    let offset = i64::try_from(length).map_err(|_| invalid_data("invalid segment length"))?;
    reader.seek(SeekFrom::Current(offset)).map(|_| ())
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
