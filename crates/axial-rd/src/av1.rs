use anyhow::{Context, Result, ensure};

pub fn validate_extent([width, height]: [u32; 2]) -> Result<()> {
    ensure!(
        width > 0
            && height > 0
            && width % 2 == 0
            && height % 2 == 0
            && width <= 4096
            && width.div_ceil(64).saturating_mul(height.div_ceil(64)) <= 2304,
        "unsupported single-tile AV1 extent {width}x{height}"
    );
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub(crate) const REF_DELTAS: [i8; 8] = [1, 0, 0, 0, -1, 0, -1, -1];

// Our AV1 subset is one frame OBU per access unit, one key reference, no
// superres, segmentation or CDEF. The driver can override quantization and
// deblocking levels, so read them from the actual encoded header.
#[cfg_attr(target_os = "android", allow(dead_code))] // MediaCodec consumes the full OBU.
pub(crate) struct Header {
    pub inter: bool,
    pub screen: u32,
    pub integer_mv: u32,
    pub intrabc: u32,
    pub filter: u32,
    pub reference_select: u32,
    pub high_precision: u32,
    pub motion_switch: u32,
    pub q: u8,
    pub levels: [u8; 4],
    pub sharpness: u8,
    pub filter_deltas: u32,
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
    // The restricted single-tile header fits in 128 bits.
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
    // Error resilience is implicit for shown keys. CDF updates are enabled.
    if inter {
        ensure!(read(1) == 1, "expected error-resilient AV1 frame");
    }
    ensure!(read(1) == 0, "expected AV1 CDF updates");
    // Both screen content and integer motion use per-frame selection.
    let screen = read(1);
    let force_integer = if screen != 0 { read(1) } else { 0 };
    let integer_mv = if inter { force_integer } else { 1 };
    let mut intrabc = 0;
    let mut filter = 0;
    let mut high_precision = 0;
    let mut motion_switch = 0;
    if inter {
        // Error resilient, no override, no refresh, all seven names refer to
        // the same keyframe, no render-size change.
        ensure!(read(31) == 0, "unexpected AV1 inter references");
        if integer_mv == 0 {
            high_precision = read(1);
        }
        filter = if read(1) == 1 { 4 } else { read(2) };
        motion_switch = read(1);
    } else {
        ensure!(read(2) == 0, "unexpected AV1 keyframe size");
        if screen != 0 {
            intrabc = read(1);
        }
    }
    ensure!(read(4) == 4, "expected single-tile AV1 frame");
    let q = read(8) as u8;
    ensure!(
        q != 0 && read(6) == 0,
        "unexpected AV1 quantization or segmentation"
    );
    // Intra block copy omits loop_filter_params entirely.
    let mut levels = [0; 4];
    let mut sharpness = 0;
    let mut filter_deltas = 0;
    if intrabc == 0 {
        levels[0] = read(6) as u8;
        levels[1] = read(6) as u8;
        if levels[0] != 0 || levels[1] != 0 {
            levels[2] = read(6) as u8;
            levels[3] = read(6) as u8;
        }
        sharpness = read(3) as u8;
        filter_deltas = read(1);
        if filter_deltas != 0 {
            ensure!(read(1) == 0, "custom loop filter deltas unsupported");
        }
    }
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
        screen,
        integer_mv,
        intrabc,
        filter,
        reference_select,
        high_precision,
        motion_switch,
        q,
        levels,
        sharpness,
        filter_deltas,
        tx,
        reduced,
        offset,
    })
}

#[test]
fn oversized_viewport_cannot_wrap_the_tile_count() {
    assert!(validate_extent([4096, u32::MAX - 1]).is_err());
}

#[test]
fn screen_keyframes_locate_the_tile_with_and_without_intra_block_copy() {
    // libaom screen-content key headers, shortened to eight payload bytes.
    // IntraBC skips the loop filter, changing the tile offset.
    for (payload, ibc, offset) in [
        ([0x14, 0x10, 0x74, 0, 0, 0x14, 0x31, 0xee], 0, 8),
        ([0x14, 0x50, 0x74, 0x08, 0x2e, 0xad, 0xf3, 0xdd], 1, 6),
    ] {
        let frame = [&[0x32, 8][..], &payload].concat();
        let h = header(&frame).expect("valid screen-content keyframe header");
        assert_eq!((h.screen, h.integer_mv, h.intrabc), (1, 1, ibc));
        assert_eq!((h.q, h.offset), (29, offset));
    }
}
