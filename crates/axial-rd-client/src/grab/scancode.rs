// Windows Set 1 to Linux evdev. Some keyboards send no scan for system keys.
pub fn evdev(vk: u32, scan: u32, extended: bool) -> Option<u16> {
    let scan = match vk {
        0x13 => 0xe11d45, // Pause and NumLock can share scan 0x45
        0x2c => 0xe037,   // PrintScreen
        // Firmware and remappers may omit E0 or report a keypad scan for Home.
        0x21 => return Some(104), // Page Up
        0x22 => return Some(109), // Page Down
        0x23 => return Some(107), // End
        0x24 => return Some(102), // Home
        0x25 => return Some(105), // Left
        0x26 => return Some(103), // Up
        0x27 => return Some(106), // Right
        0x28 => return Some(108), // Down
        0x2d => return Some(110), // Insert
        0x2e => return Some(111), // Delete
        0x5b => return Some(125),
        0x5c => return Some(126),
        0x5d => return Some(127),
        _ if extended && scan <= 0xff => 0xe000 | scan,
        _ => scan,
    };
    Some(match scan {
        // Set 1 shares its basic block with evdev. Extended keys do not.
        1..=83 | 86..=88 => scan,
        0xe045 => 69,
        0x54 => 99,
        0xe01c => 96,
        0xe01d => 97,
        0xe035 => 98,
        0xe037 => 99,
        0xe038 => 100,
        0xe047 => 102,
        0xe048 => 103,
        0xe049 => 104,
        0xe04b => 105,
        0xe04d => 106,
        0xe04f => 107,
        0xe050 => 108,
        0xe051 => 109,
        0xe052 => 110,
        0xe053 => 111,
        0xe020 => 113,
        0xe02e => 114,
        0xe030 => 115,
        0xe05e => 116,
        0xe05f => 142,
        0xe063 => 143,
        0x59 => 117,
        0xe046 | 0xe11d | 0xe11d45 => 119,
        0x5b | 0xe05b => 125,
        0x5c | 0xe05c => 126,
        0x5d | 0xe05d => 127,
        0xe019 => 163,
        0xe022 => 164,
        0xe010 => 165,
        0xe024 => 166,
        0xe06a => 158,
        0xe069 => 159,
        0xe067 => 173,
        0xe068 => 128,
        0xe065 => 217,
        0xe066 => 156,
        0xe032 => 172,
        0xe06b => 157,
        0xe021 => 140,
        0xe06c => 155,
        0xe06d => 226,
        0x70 => 93,
        0x7e => 121,
        0x73 => 89,
        0x79 => 92,
        0x7b => 94,
        0x7d => 124,
        0xe0f2 => 122,
        0xe0f1 => 123,
        0x64..=0x6e => 183 + scan - 0x64,
        0x76 => 194,
        _ => return None,
    } as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguish_extended_keys_and_scanless_system_keys() {
        assert_eq!(evdev(0x5b, 0, false), Some(125));
        assert_eq!(evdev(0x5c, 0x5c, true), Some(126));
        assert_eq!(evdev(0, 0x5b, false), Some(125));
        assert_eq!(evdev(0x24, 0x47, false), Some(102));
        assert_eq!(evdev(0x25, 0x4b, false), Some(105));
        assert_eq!(evdev(0x27, 0, false), Some(106));
        assert_eq!(evdev(0x67, 0x47, false), Some(71));
        assert_eq!(evdev(0x0d, 0x1c, false), Some(28));
        assert_eq!(evdev(0x13, 0x45, false), Some(119));
        assert_eq!(evdev(0x90, 0x45, true), Some(69));
        assert_eq!(evdev(0xa3, 0x1d, true), Some(97));
        assert_eq!(evdev(0xa2, 0x1d, false), Some(29));
        assert_eq!(evdev(0x25, 0x4b, true), Some(105));
        assert_eq!(evdev(0x64, 0x4b, false), Some(75));
    }
}
