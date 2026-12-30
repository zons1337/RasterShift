const RIFF_HEADER_LENGTH: usize = 12;
const CHUNK_HEADER_LENGTH: usize = 8;
const FLAG_ICC: u8 = 0x20;
const FLAG_ALPHA: u8 = 0x10;
const FLAG_EXIF: u8 = 0x08;
const FLAG_XMP: u8 = 0x04;

struct Chunk<'a> {
    kind: [u8; 4],
    payload: &'a [u8],
}

pub fn embed_metadata(
    encoded: &[u8],
    width: u32,
    height: u32,
    icc: Option<&[u8]>,
    exif: Option<&[u8]>,
    xmp: Option<&[u8]>,
) -> Option<Vec<u8>> {
    let chunks = parse_chunks(encoded)?;
    let mut flags = 0;
    if chunks.iter().any(has_alpha) {
        flags |= FLAG_ALPHA;
    }
    for (payload, flag) in [(icc, FLAG_ICC), (exif, FLAG_EXIF), (xmp, FLAG_XMP)] {
        if payload.is_some() {
            flags |= flag;
        }
    }

    let mut header = [0; 10];
    header[0] = flags;
    header[4..7].copy_from_slice(&width.checked_sub(1)?.to_le_bytes()[..3]);
    header[7..10].copy_from_slice(&height.checked_sub(1)?.to_le_bytes()[..3]);

    let mut body = Vec::with_capacity(encoded.len() + 1024);
    body.extend_from_slice(b"WEBP");
    append_chunk(&mut body, *b"VP8X", &header)?;
    if let Some(icc) = icc {
        append_chunk(&mut body, *b"ICCP", icc)?;
    }
    for chunk in chunks.iter().filter(|chunk| &chunk.kind != b"VP8X") {
        append_chunk(&mut body, chunk.kind, chunk.payload)?;
    }
    if let Some(exif) = exif {
        append_chunk(&mut body, *b"EXIF", exif)?;
    }
    if let Some(xmp) = xmp {
        append_chunk(&mut body, *b"XMP ", xmp)?;
    }

    let mut file = Vec::with_capacity(body.len() + CHUNK_HEADER_LENGTH);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&u32::try_from(body.len()).ok()?.to_le_bytes());
    file.append(&mut body);
    Some(file)
}

fn parse_chunks(encoded: &[u8]) -> Option<Vec<Chunk<'_>>> {
    if encoded.get(..4)? != b"RIFF" || encoded.get(8..RIFF_HEADER_LENGTH)? != b"WEBP" {
        return None;
    }
    let mut chunks = Vec::new();
    let mut rest = &encoded[RIFF_HEADER_LENGTH..];
    while rest.len() >= CHUNK_HEADER_LENGTH {
        let kind = rest[..4].try_into().ok()?;
        let length = u32::from_le_bytes(rest[4..CHUNK_HEADER_LENGTH].try_into().ok()?) as usize;
        let end = CHUNK_HEADER_LENGTH.checked_add(length)?;
        chunks.push(Chunk {
            kind,
            payload: rest.get(CHUNK_HEADER_LENGTH..end)?,
        });
        rest = rest.get(end + length % 2..).unwrap_or_default();
    }
    Some(chunks)
}

fn has_alpha(chunk: &Chunk) -> bool {
    match &chunk.kind {
        b"ALPH" => true,
        b"VP8L" => chunk.payload.get(4).is_some_and(|byte| byte & 0x10 != 0),
        _ => false,
    }
}

fn append_chunk(target: &mut Vec<u8>, kind: [u8; 4], payload: &[u8]) -> Option<()> {
    target.extend_from_slice(&kind);
    target.extend_from_slice(&u32::try_from(payload.len()).ok()?.to_le_bytes());
    target.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        target.push(0);
    }
    Some(())
}
