use anyhow::{Result, bail};
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::HWND, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

// Windows invokes the low-level callback on the installing event loop thread.
thread_local! { static VIEWER: Cell<HWND> = const { Cell::new(null_mut()) }; }

pub struct Grab(HHOOK);

impl Grab {
    pub fn new(window: &Window) -> Result<Self> {
        let RawWindowHandle::Win32(win) = window.window_handle()?.as_raw() else {
            bail!("expected a Win32 window")
        };
        let hook = unsafe {
            SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(shortcut),
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        if hook.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        VIEWER.set(win.hwnd.get() as HWND);
        Ok(Self(hook))
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        VIEWER.set(null_mut());
        unsafe {
            UnhookWindowsHookEx(self.0);
        }
    }
}

unsafe extern "system" fn shortcut(code: i32, w: usize, l: isize) -> isize {
    let hwnd = VIEWER.get();
    if code == HC_ACTION as i32 && !hwnd.is_null() && unsafe { GetForegroundWindow() } == hwnd {
        let key = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        // Deliver Ctrl, Alt, Windows, PrintScreen and media keys directly to
        // winit. The OS never combines them with the ordinary window input.
        if matches!(key.vkCode, 0xa2..=0xa5 | 0x5b..=0x5c | 0x2c | 0xa6..=0xb7) {
            let up = key.flags & LLKHF_UP != 0;
            let message = if up { WM_KEYUP } else { WM_KEYDOWN };
            let bits = 1
                | ((key.scanCode & 255) << 16)
                | ((key.flags & LLKHF_EXTENDED) << 24)
                | if up { 0xc0000000 } else { 0 };
            if unsafe { PostMessageW(hwnd, message, key.vkCode as usize, bits as isize) } != 0 {
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}
