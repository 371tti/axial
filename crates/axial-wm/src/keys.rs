use std::ffi::{CString, c_char, c_int};

pub(super) const MOD: u8 = 1;
pub(super) const CTRL: u8 = 2;
pub(super) const ALT: u8 = 4;
pub(super) const SHIFT: u8 = 8;
pub(super) const SUPER: u8 = 16;

const EV_KEY: c_int = 1;
const XKB_OFFSET: u32 = 8;

#[link(name = "evdev")]
unsafe extern "C" {
    fn libevdev_event_code_from_name(event_type: c_int, name: *const c_char) -> c_int;
}

/// None selects both Super keys. When a single modifier key is remapped,
/// its counterpart remains available for the original modifier.
#[derive(Clone, Copy)]
pub(super) struct ModKey(Option<u32>);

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
    let name = value.to_ascii_uppercase();
    let name = match name.strip_prefix("KEY_").unwrap_or(&name) {
        "RETURN" => "ENTER",
        "LEFTSUPER" => "LEFTMETA",
        "RIGHTSUPER" => "RIGHTMETA",
        "ESCAPE" => "ESC",
        name => name,
    };
    evdev(event_code(&format!("KEY_{name}"))?)
}

pub(super) fn event_code(value: &str) -> Result<u32, String> {
    let name = CString::new(value).map_err(|_| "a key name cannot contain NUL")?;
    // SAFETY: the NUL-terminated name is valid throughout the lookup.
    let code = unsafe { libevdev_event_code_from_name(EV_KEY, name.as_ptr()) };
    if code <= 0 {
        return Err(format!("unknown key name {value:?}"));
    }
    Ok(code as u32)
}
