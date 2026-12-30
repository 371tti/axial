//! Resolve a physical event once, before WM shortcuts, grabs or Wayland projection.
use super::*;
use axial_config::PhysicalSeat;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Press {
    Key(u32),
    Button(u32),
    Gesture,
}

struct DeviceState {
    paths: Vec<String>,
    targets: Vec<usize>,
    seat: usize,
    held: Vec<Press>,
}

impl DeviceState {
    fn bind(&mut self, targets: &HashMap<String, Vec<usize>>) {
        self.targets = self
            .paths
            .iter()
            .find_map(|p| targets.get(p))
            .cloned()
            .unwrap_or_else(|| vec![0]);
        self.seat = self.targets[0];
    }
}

#[derive(Default)]
pub(crate) struct DeviceRoutes {
    targets: HashMap<String, Vec<usize>>,
    devices: HashMap<String, DeviceState>,
    recent: Vec<usize>,
}

impl DeviceRoutes {
    pub(crate) fn configure<'a>(&mut self, seats: impl Iterator<Item = (usize, &'a PhysicalSeat)>) {
        self.targets.clear();
        let mut active = Vec::new();
        for (index, seat) in seats {
            active.push(index);
            for path in &seat.devices {
                self.targets.entry(path.clone()).or_default().push(index);
            }
        }
        self.recent.retain(|i| active.contains(i));
        for device in self.devices.values_mut() {
            device.bind(&self.targets);
        }
    }

    fn add(&mut self, name: &str, paths: Vec<String>) {
        let mut device = DeviceState {
            paths,
            targets: Vec::new(),
            seat: 0,
            held: Vec::new(),
        };
        device.bind(&self.targets);
        self.devices.insert(name.to_owned(), device);
    }

    pub(crate) fn cycle(&mut self, seat: usize, key: u32) -> Option<usize> {
        let keyboard = self
            .devices
            .values()
            .find(|d| d.seat == seat && d.held.contains(&Press::Key(key)))?;
        let seats = &keyboard.targets;
        if seats.len() == 1 {
            return None;
        }
        let current = seats
            .iter()
            .position(|i| self.recent.first() == Some(i))
            .or_else(|| seats.iter().position(|&i| i == seat))?;
        let next = seats[(current + 1) % seats.len()];
        self.activate(next);
        Some(next)
    }

    fn activate(&mut self, seat: usize) {
        self.recent.retain(|&i| i != seat);
        self.recent.insert(0, seat);
    }

    pub(crate) fn clear(&mut self) {
        self.devices.clear();
        self.recent.clear();
    }

    pub(crate) fn idle(&self) -> bool {
        self.devices.values().all(|d| d.held.is_empty())
    }

    fn held(&self, seat: usize, press: Press) -> bool {
        self.devices
            .values()
            .any(|d| d.seat == seat && d.held.contains(&press))
    }

    // A shared device follows the last intentional action among its allowed seats.
    // Keep a whole chord, drag or gesture together even if another mouse clicks.
    fn route(&mut self, name: &str, change: Option<(Press, bool)>) -> Option<usize> {
        let device = self.devices.get_mut(name)?;
        let fresh = device.held.is_empty();
        if fresh && device.targets.len() > 1 {
            device.seat = self
                .recent
                .iter()
                .find(|i| device.targets.contains(i))
                .copied()
                .unwrap_or(device.targets[0]);
        }
        let seat = device.seat;
        if let Some((press, down)) = change {
            if down {
                if device.held.contains(&press) {
                    return None;
                }
                device.held.push(press);
                if fresh && press != Press::Gesture {
                    self.activate(seat);
                }
                // libinput counts presses per logical seat. Our seat can change, so
                // aggregate here instead, after choosing a destination.
                if press != Press::Gesture
                    && self
                        .devices
                        .iter()
                        .any(|(id, d)| id != name && d.seat == seat && d.held.contains(&press))
                {
                    return None;
                }
            } else {
                let index = device.held.iter().position(|&p| p == press)?;
                device.held.swap_remove(index);
                if press != Press::Gesture && self.held(seat, press) {
                    return None;
                }
            }
        }
        Some(seat)
    }
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    pub(crate) fn physical_event(&mut self, input: InputEvent<LibinputInputBackend>) -> Result<()> {
        let (device, change) = match &input {
            InputEvent::DeviceAdded { device } => {
                let name = device.sysname();
                let paths = match axial_config::input_paths(name) {
                    Ok(path) => path,
                    Err(e) => {
                        eprintln!("axial: cannot identify {name}: {e}");
                        return Ok(());
                    }
                };
                self.routes.add(name, paths);
                return Ok(());
            }
            InputEvent::DeviceRemoved { device } => {
                if let Some(state) = self.routes.devices.remove(device.sysname()) {
                    self.with_seat(state.seat, |rt| -> Result<()> {
                        let time = smithay::utils::Clock::<smithay::utils::Monotonic>::new()
                            .now()
                            .as_millis();
                        for press in state.held {
                            match press {
                                Press::Gesture => {
                                    if rt.end_gesture(device) {
                                        rt.control.cancel_gestures(time);
                                    }
                                }
                                _ if rt.routes.held(state.seat, press) => (),
                                Press::Key(code) => {
                                    rt.key(code.into(), KeyState::Released, time)?
                                }
                                Press::Button(code) => rt.button(code, false, time)?,
                            }
                        }
                        Ok(())
                    })?;
                    self.drain_wayland()?;
                }
                return Ok(());
            }
            InputEvent::Keyboard { event } => (
                event.device(),
                Some((
                    Press::Key(event.key_code().raw()),
                    event.state() == KeyState::Pressed,
                )),
            ),
            InputEvent::PointerButton { event } => (
                event.device(),
                Some((
                    Press::Button(event.button_code()),
                    event.state() == ButtonState::Pressed,
                )),
            ),
            InputEvent::PointerMotion { event } => (event.device(), None),
            InputEvent::PointerMotionAbsolute { event } => (event.device(), None),
            InputEvent::PointerAxis { event } => (event.device(), None),
            InputEvent::GestureSwipeBegin { event } => {
                (event.device(), Some((Press::Gesture, true)))
            }
            InputEvent::GestureSwipeUpdate { event } => (event.device(), None),
            InputEvent::GestureSwipeEnd { event } => {
                (event.device(), Some((Press::Gesture, false)))
            }
            InputEvent::GesturePinchBegin { event } => {
                (event.device(), Some((Press::Gesture, true)))
            }
            InputEvent::GesturePinchUpdate { event } => (event.device(), None),
            InputEvent::GesturePinchEnd { event } => {
                (event.device(), Some((Press::Gesture, false)))
            }
            InputEvent::GestureHoldBegin { event } => {
                (event.device(), Some((Press::Gesture, true)))
            }
            InputEvent::GestureHoldEnd { event } => (event.device(), Some((Press::Gesture, false))),
            _ => return Ok(()),
        };
        // Keep tracking device hotplug but never mix a physical key release
        // with a press owned by the remote login connection.
        if self.is_greeter() {
            let escape = change == Some((Press::Key(9), true));
            if self.greeter_remote_input() {
                // A local Escape can reclaim a terminal left under remote control.
                self.stop |= escape;
                return Ok(());
            }
            if escape && self.inputs[0].ctrl_alt() {
                self.stop = true;
                return Ok(());
            }
            if matches!(change, Some((Press::Key(_) | Press::Button(_), true))) {
                self.claim_local_greeter()?;
            }
        }
        if let Some(index) = self.routes.route(device.sysname(), change) {
            self.with_seat(index, |rt| rt.input_event(input))?;
            self.drain_wayland()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Press::{Button, Key};

    fn seat(name: &str, devices: &[&str]) -> PhysicalSeat {
        PhysicalSeat {
            name: name.into(),
            devices: devices.iter().map(|p| p.to_string()).collect(),
        }
    }

    #[test]
    fn shared_keyboard_follows_clicks_only_between_chords() {
        let mut r = DeviceRoutes::default();
        let seats = [
            seat("Desk", &["kbd"]),
            seat("Guest", &["kbd", "mouse"]),
            seat("Other", &["other"]),
        ];
        r.configure([0, 4, 1].into_iter().zip(&seats));
        for name in ["kbd", "mouse", "other"] {
            r.add(name, vec![name.into()]);
        }
        assert_eq!(r.route("mouse", None), Some(4));
        assert_eq!(r.route("kbd", Some((Key(37), true))), Some(0));
        assert_eq!(r.route("mouse", Some((Button(272), true))), Some(4));
        assert_eq!(r.route("kbd", Some((Key(38), true))), Some(0));
        assert_eq!(r.route("kbd", Some((Key(38), false))), Some(0));
        assert_eq!(r.route("kbd", Some((Key(37), false))), Some(0));
        assert_eq!(r.route("other", Some((Button(272), true))), Some(1));
        assert_eq!(r.route("kbd", Some((Key(38), true))), Some(4));
    }

    #[test]
    fn explicit_switch_preserves_releases_and_active_drags() {
        let mut r = DeviceRoutes::default();
        let seats = [
            seat("Desk", &["kbd", "mouse"]),
            seat("Guest", &["kbd", "mouse"]),
        ];
        r.configure(seats.iter().enumerate());
        r.add("kbd", vec!["kbd".into()]);
        r.add("mouse", vec!["mouse".into()]);
        assert_eq!(r.route("mouse", Some((Button(272), true))), Some(0));
        assert_eq!(r.route("kbd", Some((Key(72), true))), Some(0));
        assert_eq!(r.cycle(0, 72), Some(1));
        assert_eq!(r.route("kbd", Some((Key(72), false))), Some(0));
        assert_eq!(r.route("mouse", None), Some(0));
        assert_eq!(r.route("mouse", Some((Button(272), false))), Some(0));
        assert!(r.idle());
        assert_eq!(r.route("mouse", None), Some(1));
        assert_eq!(r.route("kbd", Some((Key(38), true))), Some(1));
    }

    #[test]
    fn rebind_connected_devices_and_count_identical_keys_per_destination() {
        let mut r = DeviceRoutes::default();
        r.add("first", vec!["a".into()]);
        r.add("second", vec!["b".into()]);
        let down = Some((Key(38), true));
        let up = Some((Key(38), false));
        assert_eq!(r.route("first", down), Some(0));
        assert_eq!(r.route("second", down), None);
        assert_eq!(r.route("first", up), None);
        assert!(!r.idle());
        assert_eq!(r.route("second", up), Some(0));
        let seats = [seat("Desk", &[]), seat("Guest", &["b"])];
        r.configure(seats.iter().enumerate());
        assert_eq!(r.route("first", down), Some(0));
        assert_eq!(r.route("second", down), Some(1));
        assert_eq!(r.route("first", up), Some(0));
        assert_eq!(r.route("second", up), Some(1));
    }
}
