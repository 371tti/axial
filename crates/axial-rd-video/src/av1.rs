use anyhow::{Context, Result, ensure};

pub(crate) fn validate_extent([width, height]: [u32; 2]) -> Result<()> {
    ensure!(
        width > 0
            && height > 0
            && width % 2 == 0
            && height % 2 == 0
            && width <= 4096
            && width.div_ceil(64) * height.div_ceil(64) <= 2304,
        "unsupported single-tile AV1 extent {width}x{height}"
    );
    Ok(())
}

// Our AV1 subset is one frame OBU per access unit, no inter references,
// superres, segmentation or CDEF. The driver can override quantization and
// deblocking levels, so read them from the actual encoded header.
pub(crate) struct Header {
    pub q: u8,
    pub levels: [u8; 4],
    pub sharpness: u8,
    pub tx: u32,
    pub reduced: u32,
    pub offset: u32,
}

pub(crate) fn header(data: &[u8]) -> Result<Header> {
    ensure!(
        data.first() == Some(&0x32),
        "expected AV1 frame OBU with size"
    );
    let mut size = 0;
    let mut start = 1;
    loop {
        ensure!(start <= 4, "invalid OBU size");
        let b = *data.get(start).context("truncated OBU size")?;
        size |= usize::from(b & 127) << (7 * (start - 1));
        start += 1;
        if b & 128 == 0 {
            break;
        }
    }
    ensure!(
        size + start == data.len() && size >= 8,
        "invalid AV1 frame length"
    );
    let mut bits = u64::from_be_bytes(data[start..start + 8].try_into()?);
    let mut n = 0usize;
    let mut read = |len: usize| {
        let x = (bits >> (64 - len)) as u8;
        bits <<= len;
        n += len;
        x
    };
    ensure!(
        read(8) == 0x10 && read(3) == 4,
        "expected single-tile AV1 keyframe"
    );
    let q = read(8);
    ensure!(
        q != 0 && read(6) == 0,
        "unexpected AV1 quantization or segmentation"
    );
    let mut levels = [read(6), read(6), 0, 0];
    if levels[0] != 0 || levels[1] != 0 {
        levels[2] = read(6);
        levels[3] = read(6);
    }
    let sharpness = read(3);
    ensure!(read(1) == 0, "unexpected loop filter deltas");
    let tx = 1 + read(1) as u32;
    let reduced = read(1) as u32;
    let offset = (start + n.div_ceil(8)) as u32;
    ensure!((offset as usize) < data.len(), "empty AV1 tile");
    Ok(Header {
        q,
        levels,
        sharpness,
        tx,
        reduced,
        offset,
    })
}
