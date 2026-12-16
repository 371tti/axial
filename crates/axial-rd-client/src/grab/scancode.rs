// c_dfDIKeyboard offsets (DIK_*). Extended keys use the high bit.
pub fn evdev(scan: u32) -> Option<u16> {
    Some(match scan {
        // Set 1 shares its basic block with evdev. Extended keys do not.
        1..=83 | 86..=88 => scan,
        0xc5 => 119,
        0x54 => 99,
        0x9c => 96,
        0x9d => 97,
        0xb5 => 98,
        0xb7 => 99,
        0xb8 => 100,
        0xc7 => 102,
        0xc8 => 103,
        0xc9 => 104,
        0xcb => 105,
        0xcd => 106,
        0xcf => 107,
        0xd0 => 108,
        0xd1 => 109,
        0xd2 => 110,
        0xd3 => 111,
        0xa0 => 113,
        0xae => 114,
        0xb0 => 115,
        0xde => 116,
        0xdf => 142,
        0xe3 => 143,
        0x8d => 117,
        0xb3 => 121,
        0xc6 => 119,
        0x5b | 0xdb => 125,
        0x5c | 0xdc => 126,
        0x5d | 0xdd => 127,
        0x99 => 163,
        0xa2 => 164,
        0x90 => 165,
        0xa4 => 166,
        0xea => 158,
        0xe9 => 159,
        0xe7 => 173,
        0xe8 => 128,
        0xe5 => 217,
        0xe6 => 156,
        0xb2 => 172,
        0xeb => 157,
        0xa1 => 140,
        0xec => 155,
        0xed => 226,
        0x70 => 93,
        0x7e => 121,
        0x73 => 89,
        0x79 => 92,
        0x7b => 94,
        0x7d => 124,
        0xf2 => 122,
        0xf1 => 123,
        0x64..=0x6e => 183 + scan - 0x64,
        0x76 => 194,
        _ => return None,
    } as u16)
}

#[test]
fn shortcut_keys_keep_their_identity_in_the_directinput_buffer() {
    assert_eq!(
        [0xdb, 0xdc, 0xc7, 0x1c].map(evdev),
        [Some(125), Some(126), Some(102), Some(28)]
    );
    assert_eq!(
        [0x1d, 0xb8, 0x01].map(evdev),
        [Some(29), Some(100), Some(1)]
    );
    assert_eq!(
        [0x47, 0x9c, 0xc5, 0x45].map(evdev),
        [Some(71), Some(96), Some(119), Some(69)]
    );
}
