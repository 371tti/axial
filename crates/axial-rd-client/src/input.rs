use axial_rd_protocol::Control;
use std::collections::BTreeSet;
use winit::{
    event::{MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::PhysicalKey,
    platform::scancode::PhysicalKeyExtScancode,
};

fn key(key: PhysicalKey) -> Option<u16> {
    let scan = key.to_scancode()?;
    #[cfg(target_os = "windows")]
    let scan = match scan {
        // Set 1 shares its basic block with evdev. Extended keys do not.
        1..=83 | 86..=88 => scan,
        0xe045 => 69,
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
        0xe046 | 0xe11d45 => 119,
        0xe05b => 125,
        0xe05c => 126,
        0xe05d => 127,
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
        0x73 => 89,
        0x79 => 92,
        0x7b => 94,
        0x7d => 124,
        0xe0f2 => 122,
        0xe0f1 => 123,
        0x64..=0x6e => 183 + scan - 0x64,
        0x76 => 194,
        _ => return None,
    };
    (1..=767).contains(&scan).then_some(scan as u16)
}

#[derive(Default)]
pub struct Input {
    keys: BTreeSet<u16>,
    buttons: BTreeSet<u16>,
    wheel: [f64; 2],
}
impl Input {
    pub fn escape(&self, event: &WindowEvent) -> bool {
        matches!(event, WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
            if event.state.is_pressed() && !event.repeat && key(event.physical_key) == Some(1))
            && (self.keys.contains(&29) || self.keys.contains(&97))
            && (self.keys.contains(&56) || self.keys.contains(&100))
    }

    pub fn handle(
        &mut self,
        event: WindowEvent,
        source: [u32; 2],
        window: [u32; 2],
        mut send: impl FnMut(Control),
    ) {
        match event {
            WindowEvent::CursorMoved { position, .. } if !window.contains(&0) => {
                let coord = |value: f64, i: usize| {
                    ((value * source[i] as f64 / window[i] as f64) as u32).min(source[i] - 1)
                };
                send(Control::Pointer {
                    x: coord(position.x, 0),
                    y: coord(position.y, 1),
                });
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if !event.repeat => {
                let Some(code) = key(event.physical_key) else {
                    return;
                };
                let pressed = event.state.is_pressed();
                if if pressed {
                    self.keys.insert(code)
                } else {
                    self.keys.remove(&code)
                } {
                    send(Control::Key { code, pressed });
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let code = match button {
                    MouseButton::Left => 0x110,
                    MouseButton::Right => 0x111,
                    MouseButton::Middle => 0x112,
                    MouseButton::Back => 0x113,
                    MouseButton::Forward => 0x114,
                    _ => return,
                };
                let pressed = state.is_pressed();
                if if pressed {
                    self.buttons.insert(code)
                } else {
                    self.buttons.remove(&code)
                } {
                    send(Control::Button { code, pressed });
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x as f64, y as f64),
                    MouseScrollDelta::PixelDelta(p) => (p.x / 40., p.y / 40.),
                };
                self.wheel[0] -= dx;
                self.wheel[1] -= dy;
                let [x, y] = self.wheel.map(|d| d.clamp(-1000., 1000.) as i16);
                self.wheel = self.wheel.map(f64::fract);
                if x != 0 || y != 0 {
                    send(Control::Wheel { x, y });
                }
            }
            WindowEvent::Focused(false) => {
                for code in std::mem::take(&mut self.buttons) {
                    send(Control::Button {
                        code,
                        pressed: false,
                    });
                }
                for code in std::mem::take(&mut self.keys) {
                    send(Control::Key {
                        code,
                        pressed: false,
                    });
                }
                self.wheel = [0.; 2];
            }
            _ => {}
        }
    }
}
