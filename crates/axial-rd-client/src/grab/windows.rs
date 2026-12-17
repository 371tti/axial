use crate::{
    scancode::{self, KeyKind},
    viewer::ViewerEvent,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
    sync::Arc,
    thread,
};
use windows::{
    Win32::{
        Devices::HumanInterfaceDevice::*,
        Foundation::{HANDLE, HINSTANCE, HWND, WAIT_EVENT},
        System::{
            LibraryLoader::GetModuleHandleW,
            Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
        },
        UI::WindowsAndMessaging::GetForegroundWindow,
    },
    core::Interface,
};
use winit::{
    event_loop::EventLoopProxy,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

#[link(name = "dinput8", kind = "static")]
unsafe extern "C" {
    static c_dfDIKeyboard: DIDATAFORMAT;
}
// c_dfDIKeyboard references GUID_Key from the SDK's dxguid library.
#[link(name = "dxguid", kind = "static")]
unsafe extern "C" {}

const CAPACITY: usize = 256;

fn property(how: u32, object: u32, data: u32) -> DIPROPDWORD {
    DIPROPDWORD {
        diph: DIPROPHEADER {
            dwSize: size_of::<DIPROPDWORD>() as u32,
            dwHeaderSize: size_of::<DIPROPHEADER>() as u32,
            dwObj: object,
            dwHow: how,
        },
        dwData: data,
    }
}

#[derive(Clone, Copy, Default)]
struct Key {
    code: Option<u16>,
    kind: KeyKind,
}

// c_dfDIKeyboard has 256 optional offsets. Their physical positions depend
// on the keyboard, so resolve them once per grab, before reading any events.
fn keymap(keyboard: &IDirectInputDevice8W) -> Result<[Key; 256]> {
    let mut keys = [Key::default(); 256];
    // dinput.h encodes standard property IDs as pointer tags (MAKEDIPROP).
    let id = ptr::without_provenance(DIPROP_SCANCODE.to_u128() as usize);
    for (offset, key) in keys.iter_mut().enumerate() {
        let offset = offset as u32;
        let mut object = DIDEVICEOBJECTINSTANCEW {
            dwSize: size_of::<DIDEVICEOBJECTINSTANCEW>() as u32,
            ..Default::default()
        };
        match unsafe { keyboard.GetObjectInfo(&mut object, offset, DIPH_BYOFFSET) } {
            Ok(()) => {}
            Err(e) if e.code() == DIERR_OBJECTNOTFOUND || e.code().0 == DIERR_INVALIDPARAM => {
                continue;
            }
            Err(e) => return Err(e.into()),
        }
        key.kind = if object.dwType & DIDFT_BUTTON == DIDFT_TGLBUTTON {
            KeyKind::Toggle
        } else if offset == DIK_KANJI {
            KeyKind::Kanji
        } else {
            KeyKind::Button
        };
        // These named objects identify the physical keys even on devices
        // that cannot supply a PS/2 make code. Keep keypad keys distinct.
        key.code = match offset {
            DIK_KANJI => Some(41),
            DIK_LWIN => Some(125),
            DIK_RWIN => Some(126),
            DIK_HOME => Some(102),
            DIK_RETURN => Some(28),
            _ => None,
        };
        if key.code.is_some() {
            continue;
        }
        let mut scan = property(DIPH_BYOFFSET, offset, 0);
        match unsafe { keyboard.GetProperty(id, &mut scan.diph) } {
            Ok(()) => key.code = scancode::evdev(scan.dwData),
            // Some USB controls have no PS/2 make code.
            Err(e)
                if e.code() == DIERR_OBJECTNOTFOUND
                    || matches!(e.code().0, DIERR_INVALIDPARAM | DIERR_GENERIC) =>
            {
                continue;
            }
            Err(e) => return Err(e.into()),
        }
    }
    let has = |code| keys.iter().any(|k| k.code == Some(code));
    ensure!(
        has(1) && (has(29) || has(97)) && (has(56) || has(100)),
        "DirectInput cannot map Ctrl + Alt + Esc"
    );
    Ok(keys)
}

fn event() -> Result<OwnedHandle> {
    unsafe {
        Ok(OwnedHandle::from_raw_handle(
            CreateEventW(None, false, false, None)?.0,
        ))
    }
}

struct Signals {
    stop: OwnedHandle,
    input: OwnedHandle,
}

pub struct Grab {
    window: HWND,
    keyboard: IDirectInputDevice8W,
    keys: [Key; 256],
    signals: Arc<Signals>,
}

impl Grab {
    pub fn new(window: &Window, proxy: EventLoopProxy<ViewerEvent>) -> Result<Self> {
        let RawWindowHandle::Win32(win) = window.window_handle()?.as_raw() else {
            bail!("expected a Win32 window")
        };
        let window = HWND(win.hwnd.get() as _);
        let signals = Arc::new(Signals {
            stop: event()?,
            input: event()?,
        });
        let (keyboard, keys) = unsafe {
            let mut raw = ptr::null_mut();
            DirectInput8Create(
                HINSTANCE(GetModuleHandleW(None)?.0),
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
            keyboard
                .SetCooperativeLevel(window, DISCL_FOREGROUND | DISCL_EXCLUSIVE | DISCL_NOWINKEY)?;
            let keys = keymap(&keyboard)?;
            let mut buffer = property(DIPH_DEVICE, 0, CAPACITY as u32);
            let id = ptr::without_provenance(DIPROP_BUFFERSIZE.to_u128() as usize);
            keyboard.SetProperty(id, &mut buffer.diph)?;
            keyboard.SetEventNotification(HANDLE(signals.input.as_raw_handle()))?;
            keyboard.Acquire()?;
            (keyboard, keys)
        };
        let grab = Self {
            window,
            keyboard,
            keys,
            signals: signals.clone(),
        };
        // The UI thread owns and reads the device. Only the wait runs off-thread.
        thread::Builder::new()
            .name("rd-keyboard".into())
            .spawn(move || {
                let waits = [
                    HANDLE(signals.stop.as_raw_handle()),
                    HANDLE(signals.input.as_raw_handle()),
                ];
                loop {
                    match unsafe { WaitForMultipleObjects(&waits, false, INFINITE) } {
                        WAIT_EVENT(0) => break,
                        WAIT_EVENT(1) => {
                            if proxy.send_event(ViewerEvent::KeyboardReady).is_err() {
                                break;
                            }
                        }
                        _ => {
                            let _ = proxy.send_event(ViewerEvent::Error(
                                std::io::Error::last_os_error().into(),
                            ));
                            break;
                        }
                    }
                }
            })?;
        Ok(grab)
    }

    pub fn kanji_mode(&self) -> &'static str {
        let key = self.keys[DIK_KANJI as usize];
        match (key.code, key.kind) {
            (None, _) => "absent",
            (_, KeyKind::Toggle) => "toggle",
            _ => "button",
        }
    }

    pub fn read(&self) -> Result<impl Iterator<Item = (Option<u16>, &'static [bool])> + use<>> {
        let mut data = [DIDEVICEOBJECTDATA::default(); CAPACITY];
        let mut count = 0;
        if unsafe { GetForegroundWindow() } == self.window {
            count = CAPACITY as u32;
            // The generated wrapper erases the success code DI_BUFFEROVERFLOW.
            let result = unsafe {
                (self.keyboard.vtable().GetDeviceData)(
                    self.keyboard.as_raw(),
                    size_of::<DIDEVICEOBJECTDATA>() as u32,
                    data.as_mut_ptr(),
                    &mut count,
                    0,
                )
            };
            if matches!(result, DIERR_INPUTLOST | DIERR_NOTACQUIRED)
                && unsafe { GetForegroundWindow() } != self.window
            {
                count = 0;
            } else {
                result.ok()?;
                ensure!(
                    result.0 != DI_BUFFEROVERFLOW,
                    "DirectInput keyboard buffer overflow"
                );
            }
        }
        let keys = self.keys;
        Ok(data.into_iter().take(count as usize).map(move |event| {
            let key = keys[event.dwOfs as usize];
            (key.code, key.kind.transitions(event.dwData & 0x80 != 0))
        }))
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        unsafe {
            if let Err(e) = self.keyboard.Unacquire() {
                eprintln!("Cannot release keyboard: {e}");
            }
            if let Err(e) = self.keyboard.SetEventNotification(HANDLE::default()) {
                eprintln!("Cannot remove keyboard notification: {e}");
            }
            if let Err(e) = SetEvent(HANDLE(self.signals.stop.as_raw_handle())) {
                eprintln!("Cannot stop keyboard waiter: {e}");
            }
        }
    }
}
