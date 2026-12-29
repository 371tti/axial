use std::ffi::{CString, c_char, c_int};

const EV_KEY: c_int = 1;
#[link(name = "evdev")]
unsafe extern "C" {
    fn libevdev_event_code_from_name(event_type: c_int, name: *const c_char) -> c_int;
    fn libevdev_event_code_get_name(event_type: c_int, code: c_int) -> *const c_char;
}

pub fn key_name(code: u32) -> Option<&'static str> {
    // SAFETY: libevdev returns a static, NUL-terminated name or NULL.
    unsafe {
        let name = libevdev_event_code_get_name(EV_KEY, code.try_into().ok()?);
        if name.is_null() {
            return None;
        }
        std::ffi::CStr::from_ptr(name)
            .to_str()
            .ok()?
            .strip_prefix("KEY_")
    }
}

/// Convert a named keyboard key to its Linux evdev code.
pub fn named_key(value: &str) -> Result<u32, String> {
    let name = value.to_ascii_uppercase();
    let name = match name.strip_prefix("KEY_").unwrap_or(&name) {
        "RETURN" => "ENTER",
        "LEFTSUPER" => "LEFTMETA",
        "RIGHTSUPER" => "RIGHTMETA",
        "ESCAPE" => "ESC",
        name => name,
    };
    event_code(&format!("KEY_{name}"))
}

pub fn event_code(value: &str) -> Result<u32, String> {
    let name = CString::new(value).map_err(|_| "a key name cannot contain NUL")?;
    // SAFETY: the NUL-terminated name is valid throughout the lookup.
    let code = unsafe { libevdev_event_code_from_name(EV_KEY, name.as_ptr()) };
    if code <= 0 {
        return Err(format!("unknown key name {value:?}"));
    }
    Ok(code as u32)
}

// XKB uses evdev + 8. F11 and F12 follow the numeric keypad.
pub fn vt_number(code: u32) -> Option<i32> {
    match code {
        67..=76 => Some(code as i32 - 66),
        95..=96 => Some(code as i32 - 84),
        _ => None,
    }
}
