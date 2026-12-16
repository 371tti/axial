use axial_rd_protocol::Control;
use std::collections::BTreeSet;
use winit::event::{MouseButton, MouseScrollDelta, WindowEvent};

#[derive(Default)]
pub struct Input {
    keys: BTreeSet<u16>,
    buttons: BTreeSet<u16>,
    wheel: [f64; 2],
}
impl Input {
    pub fn escape(&self, code: u16, pressed: bool) -> bool {
        code == 1
            && pressed
            && (self.keys.contains(&29) || self.keys.contains(&97))
            && (self.keys.contains(&56) || self.keys.contains(&100))
    }

    pub fn key(&mut self, code: u16, pressed: bool) -> Option<Control> {
        change(&mut self.keys, code, pressed).then_some(Control::Key { code, pressed })
    }

    pub fn release(&mut self) -> impl Iterator<Item = Control> + use<> {
        let Self { buttons, keys, .. } = std::mem::take(self);
        buttons
            .into_iter()
            .map(|code| Control::Button {
                code,
                pressed: false,
            })
            .chain(keys.into_iter().map(|code| Control::Key {
                code,
                pressed: false,
            }))
    }

    pub fn handle(&mut self, event: WindowEvent) -> Option<Control> {
        match event {
            WindowEvent::MouseInput { state, button, .. } => {
                let code = match button {
                    MouseButton::Left => 0x110,
                    MouseButton::Right => 0x111,
                    MouseButton::Middle => 0x112,
                    MouseButton::Back => 0x113,
                    MouseButton::Forward => 0x114,
                    _ => return None,
                };
                let pressed = state.is_pressed();
                change(&mut self.buttons, code, pressed)
                    .then_some(Control::Button { code, pressed })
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
                (x != 0 || y != 0).then_some(Control::Wheel { x, y })
            }
            _ => None,
        }
    }
}

fn change(held: &mut BTreeSet<u16>, code: u16, pressed: bool) -> bool {
    if pressed {
        held.insert(code)
    } else {
        held.remove(&code)
    }
}

#[test]
fn local_escape_and_focus_loss_release_both_sides_of_modifiers() {
    for (ctrl, alt) in [(29, 56), (97, 100)] {
        let mut input = Input::default();
        assert!(input.key(ctrl, true).is_some());
        assert!(input.key(ctrl, true).is_none());
        assert!(!input.escape(1, true));
        input.key(alt, true);
        assert!(input.escape(1, true));
        assert_eq!(input.release().count(), 2);
        assert!(!input.escape(1, true));
    }
}
