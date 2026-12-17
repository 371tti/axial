#[derive(Clone, Copy, Default)]
pub enum KeyKind {
    #[default]
    Button,
    Toggle,
    Kanji,
}

impl KeyKind {
    pub fn transitions(self, down: bool) -> &'static [bool] {
        match self {
            // Both edges of a toggle represent a physical press.
            Self::Toggle => &[true, false],
            // A JIS mode key may deliver a make without a matching break.
            // Finish the tap on make, even if a break does arrive later.
            Self::Kanji if down => &[true, false],
            Self::Kanji => &[],
            Self::Button if down => &[true],
            Self::Button => &[false],
        }
    }
}

// DIPROP_SCANCODE returns Set 1 make bytes, first byte in the low octet.
pub fn evdev(scan: u32) -> Option<u16> {
    Some(match scan {
        // Set 1 shares its basic block with evdev. Extended keys do not.
        1..=83 | 86..=88 => scan,
        0x451de1 => 119, // Pause
        0x54 => 99,
        0x1ce0 => 96,
        0x1de0 => 97,
        0x35e0 => 98,
        0x37e0 => 99,
        0x38e0 => 100,
        0x47e0 => 102,
        0x48e0 => 103,
        0x49e0 => 104,
        0x4be0 => 105,
        0x4de0 => 106,
        0x4fe0 => 107,
        0x50e0 => 108,
        0x51e0 => 109,
        0x52e0 => 110,
        0x53e0 => 111,
        0x20e0 => 113,
        0x2ee0 => 114,
        0x30e0 => 115,
        0x5ee0 => 116,
        0x5fe0 => 142,
        0x63e0 => 143,
        0x0de0 => 117,
        0x33e0 => 121,
        0x46e0 => 119,
        0x45e0 => 69,
        0x5be0 => 125,
        0x5ce0 => 126,
        0x5de0 => 127,
        0x19e0 => 163,
        0x22e0 => 164,
        0x10e0 => 165,
        0x24e0 => 166,
        0x6ae0 => 158,
        0x69e0 => 159,
        0x67e0 => 173,
        0x68e0 => 128,
        0x65e0 => 217,
        0x66e0 => 156,
        0x32e0 => 172,
        0x6be0 => 157,
        0x21e0 => 140,
        0x6ce0 => 155,
        0x6de0 => 226,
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
fn jis_positions_reach_the_remote_xkb_keymap() {
    // Half/full width, ^, @, [, :, ], Ro and Yen.
    let scans = [0x29, 0x0d, 0x1a, 0x1b, 0x28, 0x2b, 0x73, 0x7d];
    assert_eq!(
        scans.map(evdev),
        [41, 13, 26, 27, 40, 43, 89, 124].map(Some)
    );
}

#[test]
fn extended_keys_keep_their_identity() {
    assert_eq!(
        [0x5be0, 0x5ce0, 0x47e0, 0x1c].map(evdev),
        [Some(125), Some(126), Some(102), Some(28)]
    );
    assert_eq!(
        [0x1d, 0x38e0, 0x01].map(evdev),
        [Some(29), Some(100), Some(1)]
    );
    assert_eq!(
        [0x47, 0x1ce0, 0x451de1, 0x45].map(evdev),
        [Some(71), Some(96), Some(119), Some(69)]
    );
}
