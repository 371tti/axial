pub(super) use axial_management::keys::event_code;
pub const MOD: u8 = 1;
pub(super) const CTRL: u8 = 2;
pub(super) const ALT: u8 = 4;
pub(super) const SHIFT: u8 = 8;
pub(super) const SUPER: u8 = 16;

const XKB_OFFSET: u32 = 8;

/// None selects both Super keys. When a single modifier key is remapped,
/// its counterpart remains available for the original modifier.
#[derive(Clone, Copy)]
pub struct ModKey(Option<u32>);

impl ModKey {
    pub fn parse(name: &str) -> Result<Self, String> {
        if name.eq_ignore_ascii_case("super") {
            return Ok(Self(None));
        }
        Ok(Self(Some(match name.parse() {
            Ok(code) => evdev(code)?,
            Err(_) => keycode(name)?,
        })))
    }

    pub fn modifier(self, key: u32) -> u8 {
        match key {
            k if self.0 == Some(k) => MOD,
            133 | 134 if self.0.is_none() => MOD,
            133 | 134 => SUPER,
            37 | 105 => CTRL,
            64 | 108 => ALT,
            50 | 62 => SHIFT,
            _ => 0,
        }
    }

    pub fn named_modifier(self, token: &str) -> Option<u8> {
        match token.to_ascii_lowercase().as_str() {
            "mod" => Some(MOD),
            "super" if self.0.is_none() => Some(MOD),
            "super" => Some(SUPER),
            "ctrl" | "control" => Some(CTRL),
            "alt" => Some(ALT),
            "shift" => Some(SHIFT),
            _ => None,
        }
    }

    /// Canonical spelling for a recorded Linux key, including a remapped Mod.
    pub fn recorded_key(self, code: u32) -> Option<&'static str> {
        match self.modifier(code + XKB_OFFSET) {
            MOD => Some("Mod"),
            CTRL => Some("Ctrl"),
            ALT => Some("Alt"),
            SHIFT => Some("Shift"),
            SUPER => Some("Super"),
            _ => axial_management::keys::key_name(code),
        }
    }
}

fn evdev(code: u32) -> Result<u32, String> {
    if !(1..=0x2ff).contains(&code) {
        return Err("evdev keycode must be between 1 and 767".into());
    }
    Ok(code + XKB_OFFSET)
}

pub(super) fn keycode(value: &str) -> Result<u32, String> {
    // A single digit is the number row, e.g. Mod+0.
    if value.len() > 1
        && let Ok(code) = value.parse()
    {
        return evdev(code);
    }
    evdev(axial_management::keys::named_key(value)?)
}
