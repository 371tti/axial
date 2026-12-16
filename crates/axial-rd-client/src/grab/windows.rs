use crate::{scancode, viewer::ViewerEvent};
use anyhow::{Context, Result, bail};
use std::{cell::OnceCell, ptr::null_mut, sync::mpsc, thread};
use windows::{
    Win32::{
        Devices::HumanInterfaceDevice::{
            DIDATAFORMAT, DIRECTINPUT_VERSION, DISCL_FOREGROUND, DISCL_NONEXCLUSIVE,
            DISCL_NOWINKEY, DirectInput8Create, GUID_SysKeyboard, IDirectInput8W,
            IDirectInputDevice8W,
        },
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC_EX, MapVirtualKeyW},
            WindowsAndMessaging::*,
        },
    },
    core::Interface,
};
use winit::{
    event_loop::EventLoopProxy,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

// The SDK keyboard format references the key GUID from dxguid.
#[link(name = "dinput8", kind = "static")]
#[link(name = "dxguid", kind = "static")]
unsafe extern "C" {
    static c_dfDIKeyboard: DIDATAFORMAT;
}

struct Target {
    window: HWND,
    proxy: EventLoopProxy<ViewerEvent>,
}
thread_local! { static TARGET: OnceCell<Target> = const { OnceCell::new() }; }

pub struct Grab {
    owner: u32,
    hook: HHOOK,
    keyboard: IDirectInputDevice8W,
}

// DirectInput owns only the foreground shell policy. Never poll a second
// keyboard state: the hook below delivers all transitions in order.
fn inhibit_start(window: HWND) -> Result<IDirectInputDevice8W> {
    unsafe {
        let mut raw = null_mut();
        let module = HINSTANCE(GetModuleHandleW(None)?.0);
        DirectInput8Create(
            module,
            DIRECTINPUT_VERSION,
            &IDirectInput8W::IID,
            &mut raw,
            None,
        )?;
        let input = IDirectInput8W::from_raw(raw);
        let mut keyboard = None;
        input.CreateDevice(&GUID_SysKeyboard, &mut keyboard, None)?;
        let keyboard = keyboard.context("DirectInput keyboard unavailable")?;
        let mut format = c_dfDIKeyboard;
        keyboard.SetDataFormat(&mut format)?;
        keyboard.SetCooperativeLevel(
            window,
            DISCL_FOREGROUND | DISCL_NONEXCLUSIVE | DISCL_NOWINKEY,
        )?;
        keyboard.Acquire()?;
        Ok(keyboard)
    }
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
        let keyboard = inhibit_start(HWND(hwnd as _)).context("DirectInput NOWINKEY")?;
        let (tx, rx) = mpsc::sync_channel(1);
        // Install after acquisition so this hook sees both Windows keys.
        // Its thread must keep pumping messages even while the UI is busy.
        thread::Builder::new()
            .name("rd-keyboard".into())
            .spawn(move || {
                let mut msg = MSG::default();
                TARGET.with(|cell| {
                    cell.get_or_init(|| Target {
                        window: HWND(hwnd as _),
                        proxy: proxy.clone(),
                    });
                });
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    let hook = GetModuleHandleW(None).and_then(|module| {
                        SetWindowsHookExW(
                            WH_KEYBOARD_LL,
                            Some(shortcut),
                            Some(HINSTANCE(module.0)),
                            0,
                        )
                    });
                    let hook = match hook {
                        Ok(hook) => hook,
                        Err(e) => {
                            let _ = tx.send(Err(e));
                            return;
                        }
                    };
                    if tx
                        .send(Ok((GetCurrentThreadId(), hook.0 as isize)))
                        .is_err()
                    {
                        let _ = UnhookWindowsHookEx(hook);
                        return;
                    }
                    // This thread owns no windows. The hook runs inside GetMessageW.
                    loop {
                        match GetMessageW(&mut msg, None, 0, 0).0 {
                            0 => break,
                            -1 => {
                                let _ = proxy.send_event(ViewerEvent::Error(
                                    std::io::Error::last_os_error().into(),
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
            hook: HHOOK(hook as _),
            keyboard,
        })
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        unsafe {
            if let Err(e) = UnhookWindowsHookEx(self.hook) {
                eprintln!("Cannot release keyboard hook: {e}");
            }
            if let Err(e) = PostThreadMessageW(self.owner, WM_QUIT, WPARAM(0), LPARAM(0)) {
                eprintln!("Cannot stop keyboard thread: {e}");
            }
            if let Err(e) = self.keyboard.Unacquire() {
                eprintln!("Cannot release DirectInput keyboard: {e}");
            }
        }
    }
}

unsafe extern "system" fn shortcut(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && TARGET.with(|cell| {
            let Some(target) = cell.get() else {
                return false;
            };
            if unsafe { GetForegroundWindow() } != target.window
                || unsafe { IsIconic(target.window) }.as_bool()
            {
                return false;
            }
            let key = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
            // A device-specific scan can be missing or outside Set 1.
            // Use the OS mapping when available, but never let an unmapped
            // shortcut escape to the local shell during foreground capture.
            let code =
                scancode::evdev(key.vkCode, key.scanCode, key.flags.contains(LLKHF_EXTENDED))
                    .or_else(|| {
                        let scan = unsafe { MapVirtualKeyW(key.vkCode, MAPVK_VK_TO_VSC_EX) };
                        scancode::evdev(key.vkCode, scan, false)
                    });
            target
                .proxy
                .send_event(ViewerEvent::Key {
                    owner: unsafe { GetCurrentThreadId() },
                    code,
                    pressed: !key.flags.contains(LLKHF_UP),
                })
                .is_ok()
        })
    {
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}
