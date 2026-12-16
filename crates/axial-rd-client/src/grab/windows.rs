use crate::{scancode, viewer::ViewerEvent};
use anyhow::{Result, bail};
use std::{cell::OnceCell, io, ptr::null_mut, sync::mpsc, thread};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{
        Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC_EX, MapVirtualKeyW},
        WindowsAndMessaging::*,
    },
};
use winit::{
    event_loop::EventLoopProxy,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

struct Target {
    window: HWND,
    proxy: EventLoopProxy<ViewerEvent>,
}
thread_local! { static TARGET: OnceCell<Target> = const { OnceCell::new() }; }

pub struct Grab {
    owner: u32,
    hook: HHOOK,
}

impl Grab {
    pub fn owner(&self) -> u32 {
        self.owner
    }

    pub fn new(window: &Window, proxy: EventLoopProxy<ViewerEvent>) -> Result<Self> {
        let RawWindowHandle::Win32(win) = window.window_handle()?.as_raw() else {
            bail!("expected a Win32 window")
        };
        let hwnd = win.hwnd.get();
        let (tx, rx) = mpsc::sync_channel(1);
        // Windows silently removes a slow low-level hook. Its installing
        // thread must keep pumping messages even while the UI is busy.
        thread::Builder::new()
            .name("rd-keyboard".into())
            .spawn(move || {
                let mut msg = MSG::default();
                TARGET.with(|t| {
                    t.set(Target {
                        window: hwnd as HWND,
                        proxy: proxy.clone(),
                    })
                    .ok()
                });
                unsafe {
                    PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                    let hook = SetWindowsHookExW(
                        WH_KEYBOARD_LL,
                        Some(shortcut),
                        GetModuleHandleW(std::ptr::null()),
                        0,
                    );
                    if hook.is_null() {
                        let _ = tx.send(Err(io::Error::last_os_error()));
                        return;
                    }
                    if tx.send(Ok((GetCurrentThreadId(), hook as isize))).is_err() {
                        UnhookWindowsHookEx(hook);
                        return;
                    }
                    // The hook runs inside GetMessageW. This thread owns no windows.
                    loop {
                        match GetMessageW(&mut msg, null_mut(), 0, 0) {
                            0 => break,
                            -1 => {
                                let _ = proxy.send_event(ViewerEvent::Error(
                                    io::Error::last_os_error().into(),
                                ));
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            })?;
        let (owner, hook) = rx.recv()??;
        Ok(Self {
            owner,
            hook: hook as HHOOK,
        })
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        unsafe {
            if UnhookWindowsHookEx(self.hook) == 0 {
                eprintln!(
                    "Cannot release keyboard hook: {}",
                    io::Error::last_os_error()
                );
            }
            if PostThreadMessageW(self.owner, WM_QUIT, 0, 0) == 0 {
                eprintln!(
                    "Cannot stop keyboard thread: {}",
                    io::Error::last_os_error()
                );
            }
        }
    }
}

unsafe extern "system" fn shortcut(code: i32, w: usize, l: isize) -> isize {
    if code == HC_ACTION as i32
        && TARGET.with(|cell| {
            let Some(target) = cell.get() else {
                return false;
            };
            if unsafe { GetForegroundWindow() } != target.window
                || unsafe { IsIconic(target.window) } != 0
            {
                return false;
            }
            let key = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
            let scan = if key.scanCode == 0 {
                unsafe { MapVirtualKeyW(key.vkCode, MAPVK_VK_TO_VSC_EX) }
            } else {
                key.scanCode
            };
            let Some(code) = scancode::evdev(key.vkCode, scan, key.flags & LLKHF_EXTENDED != 0)
            else {
                return false;
            };
            target
                .proxy
                .send_event(ViewerEvent::Key {
                    owner: unsafe { GetCurrentThreadId() },
                    code,
                    pressed: key.flags & LLKHF_UP == 0,
                })
                .is_ok()
        })
    {
        return 1;
    }
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}
