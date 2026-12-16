//! dxva.h structures omitted by windows-rs. Only the fields used by our
//! single-tile, 8-bit keyframes are populated. Pod rejects implicit padding.
use crate::av1::Header;
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Reference {
    dimensions: [u32; 2],
    motion: [i32; 6],
    flags: u8,
    index: u8,
    reserved: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct Picture {
    size: [u32; 2],
    max_size: [u32; 2],
    texture_index: u8,
    superres_denom: u8,
    bit_depth: u8,
    profile: u8,
    columns: u8,
    rows: u8,
    context_update_id: u16,
    widths: [u16; 64],
    heights: [u16; 64],
    coding: u32,
    format: u8,
    primary_ref_frame: u8,
    order_hint: u8,
    order_hint_bits: u8,
    references: [Reference; 7],
    reference_map: [u8; 8],
    filter_levels: [u8; 4],
    sharpness: u8,
    filter_control: u8,
    reference_deltas: [i8; 8],
    mode_deltas: [i8; 2],
    delta_lf_res: u8,
    restoration_type: [u8; 3],
    restoration_log2: [u16; 3],
    reserved_filter: u16,
    quantization_flags: u8,
    base_qindex: u8,
    deltas: [i8; 5],
    matrices: [u8; 3],
    reserved_quantization: u16,
    cdef: [u8; 17],
    interpolation_filter: u8,
    segmentation: [u8; 140],
    film_grain: [u8; 158],
    reserved: u32,
    feedback: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct Tile {
    offset: u32,
    size: u32,
    row: u16,
    column: u16,
    reserved: u16,
    anchor_frame: u8,
    reserved_byte: u8,
}

const _: () = {
    assert!(size_of::<Picture>() == 912);
    assert!(std::mem::offset_of!(Picture, coding) == 280);
    assert!(std::mem::offset_of!(Picture, base_qindex) == 577);
    assert!(size_of::<Tile>() == 16);
};

pub(super) fn parameters(size: [u32; 2], h: Header, bytes: u32) -> (Picture, Tile) {
    const INTEGER_MV: u32 = 1 << 8;
    const UPDATE_REFS: u32 = 1 << 26;
    let mut pic = Picture {
        size,
        max_size: size,
        superres_denom: 8,
        bit_depth: 8,
        columns: 1,
        rows: 1,
        coding: INTEGER_MV | (h.reduced << 20) | (h.tx << 22) | UPDATE_REFS,
        format: (1 << 2) | (1 << 4) | (1 << 5), // show_frame, subsampling_x/y
        primary_ref_frame: 7,
        references: [Reference {
            index: 0xff,
            motion: [0, 0, 1 << 16, 0, 0, 1 << 16],
            ..Reference::zeroed()
        }; 7],
        reference_map: [0xff; 8],
        filter_levels: h.levels,
        sharpness: h.sharpness,
        reference_deltas: [1, 0, 0, 0, -1, 0, -1, -1],
        restoration_log2: [8; 3],
        base_qindex: h.q,
        matrices: [0xff; 3],
        ..Picture::zeroed()
    };
    pic.widths[0] = size[0].div_ceil(64) as u16;
    pic.heights[0] = size[1].div_ceil(64) as u16;
    let tile = Tile {
        offset: h.offset,
        size: bytes - h.offset,
        anchor_frame: 0xff,
        ..Tile::zeroed()
    };
    (pic, tile)
}
