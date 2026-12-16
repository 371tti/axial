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
        // Use ordinary key messages even for Alt chords. SYSKEY messages
        // would let Windows close the viewer on Alt+F4. Input pairs presses
        // and releases and ignores duplicate downs from local key repeat.
        let scan = match key.vkCode {
            0x5b | 0x5c => 0x100 | key.vkCode,
            _ => (key.scanCode & 255) | ((key.flags & LLKHF_EXTENDED) << 8),
        };
        let up = key.flags & LLKHF_UP != 0;
        let message = if up { WM_KEYUP } else { WM_KEYDOWN };
        let bits = 1 | (scan << 16) | if up { 0xc0000000 } else { 0 };
        if unsafe { PostMessageW(hwnd, message, key.vkCode as usize, bits as isize) } != 0 {
            return 1;
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}
