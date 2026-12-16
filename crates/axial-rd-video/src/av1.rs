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

// Our AV1 subset is one frame OBU per access unit, one key reference, no
// superres, segmentation or CDEF. The driver can override quantization and
// deblocking levels, so read them from the actual encoded header.
pub(crate) struct Header {
    pub inter: bool,
    pub filter: u32,
    pub reference_select: u32,
    pub high_precision: u32,
    pub motion_switch: u32,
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
    // At most 98 bits in the restricted, single-tile frame header.
    let mut prefix = [0u8; 16];
    let len = size.min(prefix.len());
    prefix[..len].copy_from_slice(&data[start..start + len]);
    let mut bits = u128::from_be_bytes(prefix);
    let mut n = 0usize;
    let mut read = |len: usize| {
        let x = (bits >> (128 - len)) as u32;
        bits <<= len;
        n += len;
        x
    };
    let inter = match read(4) {
        1 => false, // shown KEY
        3 => true,  // shown INTER
        _ => anyhow::bail!("expected a shown KEY or INTER frame"),
    };
    let mut filter = 0;
    let mut high_precision = 0;
    let mut motion_switch = 0;
    if inter {
        // Error resilient, no override, no refresh, all seven names refer to
        // the same keyframe, no render-size change.
        ensure!(
            read(3) == 4 && read(30) == 0,
            "unexpected AV1 inter references"
        );
        high_precision = read(1);
        filter = if read(1) == 1 { 4 } else { read(2) };
        motion_switch = read(1);
    } else {
        ensure!(read(3) == 0, "unexpected AV1 keyframe flags");
    }
    ensure!(read(4) == 4, "expected single-tile AV1 frame");
    let q = read(8) as u8;
    ensure!(
        q != 0 && read(6) == 0,
        "unexpected AV1 quantization or segmentation"
    );
    let mut levels = [read(6) as u8, read(6) as u8, 0, 0];
    if levels[0] != 0 || levels[1] != 0 {
        levels[2] = read(6) as u8;
        levels[3] = read(6) as u8;
    }
    let sharpness = read(3) as u8;
    ensure!(read(1) == 0, "unexpected loop filter deltas");
    let tx = 1 + read(1);
    let reference_select = if inter { read(1) } else { 0 };
    let reduced = read(1);
    if inter {
        ensure!(read(7) == 0, "AV1 global motion unsupported");
    }
    let offset = (start + n.div_ceil(8)) as u32;
    ensure!((offset as usize) < data.len(), "empty AV1 tile");
    Ok(Header {
        inter,
        filter,
        reference_select,
        high_precision,
        motion_switch,
        q,
        levels,
        sharpness,
        tx,
        reduced,
        offset,
    })
}
