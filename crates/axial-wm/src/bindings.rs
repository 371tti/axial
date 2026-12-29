pub(super) use axial_config::bindings::{Command, Mode, Step};
use axial_config::{
    KeyAction, Media, Shortcuts,
    bindings::{Chord, Keymap},
    keys::MOD,
};
use axial_core::InputDisposition;
use std::collections::HashSet;

pub fn repeat(command: &Command) -> Option<InputDisposition> {
    match command {
        Command::Step(_, axis, _) => Some(InputDisposition::RepeatDirection(*axis)),
        Command::Zoom(_)
        | Command::Custom(KeyAction::Media(Media::VolumeUp | Media::VolumeDown)) => {
            Some(InputDisposition::Repeat)
        }
        _ => None,
    }
}

#[derive(Clone)]
pub(super) struct Bindings {
    pub(super) map: std::rc::Rc<Keymap>,
    held: HashSet<u32>,
    prefix: Option<u32>,
}

impl Bindings {
    pub fn new(s: Shortcuts) -> Result<Self, String> {
        Ok(Self {
            map: std::rc::Rc::new(Keymap::new(s)?),
            held: HashSet::new(),
            prefix: None,
        })
    }
    pub(super) fn modifiers(&self) -> u8 {
        self.held
            .iter()
            .fold(0, |flags, &key| flags | self.map.main.modifier(key))
    }

    pub fn button(&self, button: u32) -> Option<KeyAction> {
        self.map.buttons.get(&(self.modifiers(), button)).cloned()
    }

    pub fn mode(&self) -> Option<Mode> {
        self.map.modes.get(&self.modifiers()).copied()
    }

    pub fn mod_held(&self) -> bool {
        self.modifiers() & MOD != 0
    }

    pub fn zoom(&self) -> bool {
        let modifiers = self.modifiers();
        self.map.zoom == modifiers || self.map.modes.contains_key(&modifiers)
    }

    pub fn key(
        &mut self,
        key: u32,
        pressed: bool,
        grabbed: bool,
    ) -> (InputDisposition, Option<Command>) {
        use InputDisposition::{Consume, ConsumeChord, DeferKey, Forward};
        let modifier = self.map.main.modifier(key);
        if modifier != 0 {
            if pressed && !(grabbed && modifier == MOD) {
                self.held.insert(key);
            } else if !pressed {
                self.held.remove(&key);
            }
        }
        if grabbed || self.prefix == Some(key) || modifier != 0 {
            self.prefix = None;
        }
        // Core pairs releases with the original press, even across focus or grab changes.
        if !pressed {
            // A directional shortcut can use modifiers other than Mod.
            if modifier != 0 && (self.held.is_empty() || modifier == MOD && !self.mod_held()) {
                return (InputDisposition::EndDirections, None);
            }
            return (Forward, None);
        }
        let hardware = self
            .map
            .hardware
            .get(&key)
            .map_or((Forward, None), |&action| {
                (Consume, Some(Command::Custom(KeyAction::Media(action))))
            });
        if grabbed {
            return hardware;
        }
        if modifier != 0 {
            return (if modifier == MOD { Consume } else { Forward }, None);
        }
        let modifiers = self.modifiers();
        let chord = Chord {
            modifiers,
            prefix: self.prefix,
            key,
        };
        if let Some(command) = self.map.commands.get(&chord).cloned() {
            return (
                if chord.prefix.is_some() {
                    ConsumeChord
                } else {
                    Consume
                },
                Some(command),
            );
        }
        self.prefix = None;
        if chord.prefix.is_some()
            && let Some(command) = self
                .map
                .commands
                .get(&Chord {
                    prefix: None,
                    ..chord
                })
                .cloned()
        {
            return (Consume, Some(command));
        }
        if self
            .map
            .commands
            .keys()
            .any(|chord| chord.modifiers == modifiers && chord.prefix == Some(key))
        {
            self.prefix = Some(key);
            return (DeferKey, None);
        }
        hardware
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use InputDisposition::{Consume, ConsumeChord, DeferKey, Forward};
    use axial_management::WindowAction;
    use std::collections::BTreeMap;

    #[test]
    fn home_alone_is_forwarded_but_home_enter_is_a_single_command() {
        let mut bindings = Bindings::new(Shortcuts::default()).expect("valid default shortcuts");
        assert_eq!(bindings.key(110, true, false), (DeferKey, None));
        assert_eq!(bindings.key(110, false, false), (Forward, None));
        assert_eq!(bindings.key(36, true, false), (Forward, None));
        bindings.key(36, false, false);
        bindings.key(110, true, false);
        assert_eq!(
            bindings.key(36, true, false),
            (ConsumeChord, Some(Command::Terminal))
        );
        bindings.key(110, false, false);
        assert_eq!(bindings.key(36, false, false).1, None);
        assert_eq!(bindings.key(110, true, true), (Forward, None));
        assert_eq!(bindings.key(36, true, true), (Forward, None));
    }

    #[test]
    fn physical_home_can_also_be_mod_without_losing_the_launch_chord() {
        for modifier in ["home", "102"] {
            let mut b = Bindings::new(Shortcuts {
                modifier: modifier.into(),
                commands: BTreeMap::new(), // Home+Enter is also Mod+Enter here.
                ..Default::default()
            })
            .expect("Home is a valid Mod key");
            b.key(110, true, false);
            assert_eq!(b.mode(), Some(Mode::Pan));
            assert_eq!(b.key(36, true, false), (Consume, Some(Command::Terminal)));
        }
    }

    #[test]
    fn remapped_shortcuts_honor_both_modifier_sides_and_exact_matches() {
        let mut b = Bindings::new(Shortcuts {
            terminal: "Mod+Shift+Q".into(),
            right: "L".into(),
            resize: "Mod+Shift".into(),
            pan_boundary: "Mod+Alt".into(),
            zoom: "Mod+Ctrl".into(),
            ..Default::default()
        })
        .expect("valid remapped shortcuts");
        b.key(133, true, false);
        b.key(134, true, false);
        b.key(133, false, false);
        assert_eq!(
            b.key(24, true, false).1,
            Some(Command::ForceClose {
                request_close: true
            })
        );
        b.key(24, false, false);
        assert_eq!(b.key(114, true, false), (Forward, None));
        assert_eq!(
            b.key(46, true, false).1,
            Some(Command::Step(Step::Pan, 0, 1))
        );
        b.key(62, true, false);
        assert_eq!(b.key(24, true, false).1, Some(Command::Terminal));
        assert_eq!(
            b.key(46, true, false).1,
            Some(Command::Step(Step::Resize, 0, 1))
        );
        b.key(62, false, false);
        b.key(105, true, false);
        assert!(b.zoom());
        assert_eq!(b.mode(), Some(Mode::Carry));
        b.key(64, true, false);
        assert!(b.zoom());
        assert_eq!(b.mode(), Some(Mode::CarryResize));
        assert_eq!(
            b.key(46, true, false).1,
            Some(Command::Step(Step::Focus, 0, 1))
        );
        b.key(134, false, false);
        assert_eq!(b.mode(), None);
    }

    #[test]
    fn boundary_actions_are_explicit_and_do_not_reserve_shift_combinations() {
        let mut b = Bindings::new(Shortcuts {
            pan_boundary: "Ctrl".into(),
            swap: "Alt".into(),
            resize_boundary: "Ctrl+Alt".into(),
            terminal: "Mod+Shift+Right".into(),
            ..Default::default()
        })
        .expect("the old Shift shortcuts are free");
        for (keys, step) in [
            (&[37][..], Step::PanBoundary),
            (&[64][..], Step::Swap),
            (&[37, 64][..], Step::ResizeBoundary),
        ] {
            for &key in keys {
                b.key(key, true, false);
            }
            assert_eq!(b.key(114, true, false).1, Some(Command::Step(step, 0, 1)));
            b.key(114, false, false);
            for (i, &key) in keys.iter().enumerate() {
                let ended = b.key(key, false, false).0 == InputDisposition::EndDirections;
                assert_eq!(ended, i + 1 == keys.len());
            }
        }
        b.key(133, true, false);
        b.key(50, true, false);
        assert_eq!(b.key(114, true, false).1, Some(Command::Terminal));
        assert_eq!(b.key(113, true, false), (Forward, None));
    }

    #[test]
    fn direction_focus_is_independent_of_mouse_carry_resize() {
        let mut b = Bindings::new(Shortcuts {
            carry_resize: "Mod+Alt+Shift".into(),
            ..Default::default()
        })
        .expect("valid carry-resize binding");
        for key in [133, 37, 64] {
            b.key(key, true, false);
        }
        for (key, axis, direction) in [(113, 0, -1), (114, 0, 1), (111, 1, 1), (116, 1, -1)] {
            assert_eq!(
                b.key(key, true, false).1,
                Some(Command::Step(Step::Focus, axis, direction))
            );
            b.key(key, false, false);
            b.key(62, true, false);
            assert_eq!(
                b.key(key, true, false).1,
                Some(Command::Step(Step::FocusVisible, axis, direction))
            );
            b.key(key, false, false);
            b.key(62, false, false);
        }
    }

    #[test]
    fn separate_force_close_only_arms_the_hold() {
        let mut b = Bindings::new(Shortcuts {
            force_close: "Mod+X".into(),
            ..Default::default()
        })
        .expect("separate shortcuts");
        b.key(133, true, false);
        assert_eq!(
            b.key(24, true, false).1,
            Some(Command::Window(WindowAction::Close(
                axial_management::CloseMode::Request
            )))
        );
        b.key(24, false, false);
        assert_eq!(
            b.key(53, true, false).1,
            Some(Command::ForceClose {
                request_close: false
            })
        );
    }

    #[test]
    fn conflicting_or_unreachable_assignments_are_errors() {
        for terminal in [
            "Mod",
            "Mod+Left",
            "Mod+Shift+Right",
            "Mod+Ctrl+Shift+Up",
            "Mod+Alt+Shift+Down",
            "Mod+Q",
            "Ctrl+Alt+Esc",
            "Ctrl+Alt+F1",
            "Ctrl+Alt+F11",
            "Ctrl+Alt+F12",
            "Home+Home",
            "Mod+NotAKey",
            "Mod+\0",
        ] {
            assert!(
                Bindings::new(Shortcuts {
                    terminal: terminal.into(),
                    ..Default::default()
                })
                .is_err(),
                "accepted {terminal:?}"
            );
        }
        assert!(
            Bindings::new(Shortcuts {
                resize: "Ctrl+Mod".into(),
                ..Default::default()
            })
            .is_err()
        );
    }
}
