//! Convert Axial's single frame OBU into a low-overhead AV1 temporal unit for MediaCodec.
use crate::av1;
use anyhow::{Result, ensure};

pub fn validate_size([width, height]: [u32; 2]) -> Result<()> {
    // The encoder signals level 5.1. Axial's single tile already limits width to 4096.
    ensure!(
        height <= 4352 && u64::from(width) * u64::from(height) <= 8_912_896,
        "AV1 extent {width}x{height} exceeds level 5.1"
    );
    av1::validate_extent([width, height])
}

/// Return the keyframe flag and a complete decoder input buffer.
pub fn access_unit(size: [u32; 2], frame: &[u8]) -> Result<(bool, Vec<u8>)> {
    let key = !av1::header(frame)?.inter;
    let mut unit = Vec::with_capacity(frame.len() + 18);
    unit.extend_from_slice(&[0x12, 0]); // Temporal delimiter
    if key {
        validate_size(size)?;
        sequence_header(&mut unit, size);
    }
    unit.extend_from_slice(frame);
    Ok((key, unit))
}

// AV1 §5.5. Match the Vulkan session in codec.rs, including the per-frame
// screen-content and motion settings that determine how to parse frame OBUs.
fn sequence_header(unit: &mut Vec<u8>, [width, height]: [u32; 2]) {
    let mut bits = 0u128;
    let mut len = 0u32;
    let mut write = |n: u32, value: u32| {
        len += n;
        bits |= u128::from(value) << (128 - len);
    };
    write(24, 0); // Main profile, no timing, one operating point
    write(5, 13); // Level 5.1
    write(1, 0); // Main tier
    let w = (width - 1).ilog2();
    let h = (height - 1).ilog2();
    write(4, w);
    write(4, h);
    write(w + 1, width - 1);
    write(h + 1, height - 1);
    write(9, 0); // No frame IDs, 64x64 superblocks, no intra filters or inter tools
    write(2, 0b11); // Select screen content tools and integer MV per frame
    write(3, 0); // No superres, CDEF or restoration
    write(3, 0b001); // 8-bit color with explicit description
    write(24, 0x010101); // BT.709 primaries, transfer and matrix
    write(5, 0); // Limited range, unknown chroma position, shared UV delta, no film grain
    write(1, 1); // Trailing one followed by zero padding
    let bytes = len.div_ceil(8) as u8;
    unit.extend_from_slice(&[0x0a, bytes]);
    unit.extend_from_slice(&bits.to_be_bytes()[..usize::from(bytes)]);
}

#[test]
fn only_keyframes_restore_the_sequence_header() -> Result<()> {
    // Shortened libaom frames with frame IDs removed and refresh flags cleared.
    // The 640x360 sequence ends exactly on a byte boundary.
    let key = [0x32, 8, 0x14, 0x10, 0xac, 0, 0, 0x14, 0, 0x25];
    let inter = [
        0x32, 14, 0x3b, 0, 0, 0, 0, 0x28, 0xd4, 0, 0x82, 0, 0, 0x80, 0, 0x99,
    ];
    let prefix = [
        0x12, 0, 0x0a, 13, 0, 0, 0, 0x6a, 0x62, 0x7f, 0xb3, 0x80, 0x30, 0x40, 0x40, 0x40, 0x41,
    ];
    assert_eq!(
        access_unit([640, 360], &key)?,
        (true, [&prefix[..], &key].concat())
    );
    assert_eq!(
        access_unit([640, 360], &inter)?,
        (false, [&[0x12, 0][..], &inter].concat())
    );
    Ok(())
}

#[test]
fn single_tile_extents_must_also_fit_the_signaled_level() {
    assert!(validate_size([4096, 2176]).is_ok());
    assert!(validate_size([4096, 2304]).is_err());
    assert!(validate_size([1080, 4354]).is_err());
}
