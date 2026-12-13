// Smithay exposes physical XKB keycodes (Linux evdev + 8).
const SUPER_LEFT: u32 = 133;
const SUPER_RIGHT: u32 = 134;

#[derive(Default)]
pub(super) struct Keys {
    physical: Option<u32>,
    main: [bool; 2],
    ctrl: [bool; 2],
    alt: [bool; 2],
}

impl Keys {
    pub fn new(physical: Option<u32>) -> Self {
        Self {
            physical,
            ..Self::default()
        }
    }

    pub fn active(&self) -> bool {
        self.main.contains(&true)
    }

    pub fn ctrl(&self) -> bool {
        self.ctrl.contains(&true)
    }

    pub fn alt(&self) -> bool {
        self.alt.contains(&true)
    }

    pub fn update(&mut self, key: u32, pressed: bool) -> bool {
        let slot = match key {
            k if self.physical == Some(k) => &mut self.main[0],
            SUPER_LEFT | SUPER_RIGHT if self.physical.is_none() => {
                &mut self.main[(key - SUPER_LEFT) as usize]
            }
            37 => &mut self.ctrl[0],
            105 => &mut self.ctrl[1],
            64 => &mut self.alt[0],
            108 => &mut self.alt[1],
            _ => return false,
        };
        *slot = pressed;
        true
    }
}

pub(super) fn arrow(key: u32) -> Option<(usize, i8)> {
    match key {
        113 => Some((0, -1)),
        114 => Some((0, 1)),
        111 => Some((1, -1)),
        116 => Some((1, 1)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_side_keeps_the_modifier_active_until_both_are_up() {
        let mut keys = Keys::default();
        for key in [37, 64, SUPER_RIGHT, SUPER_LEFT, 105, 108] {
            keys.update(key, true);
        }
        for key in [SUPER_RIGHT, 37, 108] {
            keys.update(key, false);
        }
        assert!(keys.active() && keys.ctrl() && keys.alt());
        keys.update(105, false);
        assert!(keys.active() && !keys.ctrl() && keys.alt());
        keys.update(SUPER_LEFT, false);
        assert!(!keys.active());
    }

    #[test]
    fn a_custom_key_replaces_both_super_keys_and_can_be_one_side_of_ctrl() {
        let mut keys = Keys::new(Some(37));
        assert!(!keys.update(SUPER_LEFT, true));
        assert!(!keys.update(SUPER_RIGHT, true));
        keys.update(37, true);
        assert!(keys.active() && !keys.ctrl());
        keys.update(105, true);
        assert!(keys.active() && keys.ctrl());
    }
}
