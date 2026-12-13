use std::collections::{HashMap, HashSet};

use axial_core::InputDisposition;
use serde::Deserialize;

use crate::keys::{ALT, CTRL, MOD, ModKey, keycode};

#[derive(Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shortcuts {
    #[serde(rename = "mod")]
    pub modifier: String,
    pub terminal: String,
    pub close: String,
    pub minimize: String,
    pub restore: String,
    pub reset_view: String,
    pub pan: String,
    pub carry: String,
    pub resize: String,
    pub carry_resize: String,
    pub zoom: String,
    pub left: String,
    pub right: String,
    pub up: String,
    pub down: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            modifier: "Super".into(),
            terminal: "Home+Enter".into(),
            close: "Mod+Q".into(),
            minimize: "Mod+H".into(),
            restore: "Mod+Tab".into(),
            reset_view: "Mod+0".into(),
            pan: "Mod".into(),
            carry: "Mod+Ctrl".into(),
            resize: "Mod+Alt".into(),
            carry_resize: "Mod+Ctrl+Alt".into(),
            zoom: "Mod".into(),
            left: "Left".into(),
            right: "Right".into(),
            up: "Up".into(),
            down: "Down".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mode {
    Pan,
    Carry,
    Resize,
    CarryResize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Command {
    Terminal,
    Close,
    Minimize,
    Restore,
    ResetView,
    Step(Mode, usize, i8),
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct Chord {
    modifiers: u8,
    prefix: Option<u32>,
    key: u32,
}

pub(super) struct Bindings {
    main: ModKey,
    commands: HashMap<Chord, Command>,
    modes: HashMap<u8, Mode>,
    zoom: u8,
    held: HashSet<u32>,
    prefix: Option<u32>,
}

impl Bindings {
    pub fn new(s: Shortcuts) -> Result<Self, String> {
        let main = ModKey::parse(&s.modifier).map_err(|e| format!("shortcuts.mod: {e}"))?;
        let mut commands = HashMap::new();
        let mut modes = HashMap::new();
        let mut bind = |chord: Chord, command: Command, value: &str| {
            if chord.key == 9 && chord.modifiers & (CTRL | ALT) == CTRL | ALT {
                return Err("Ctrl+Alt+Esc is reserved to exit Axial".to_string());
            }
            if let Some(previous) = commands.insert(chord, command) {
                return Err(format!("shortcut {value:?} conflicts with {previous:?}"));
            }
            Ok(())
        };
        for (value, command) in [
            (&s.terminal, Command::Terminal),
            (&s.close, Command::Close),
            (&s.minimize, Command::Minimize),
            (&s.restore, Command::Restore),
            (&s.reset_view, Command::ResetView),
        ] {
            bind(parse_chord(value, main)?, command, value)?;
        }
        let directions = [
            (&s.left, 0, -1),
            (&s.right, 0, 1),
            (&s.up, 1, -1),
            (&s.down, 1, 1),
        ];
        for (value, mode) in [
            (&s.pan, Mode::Pan),
            (&s.carry, Mode::Carry),
            (&s.resize, Mode::Resize),
            (&s.carry_resize, Mode::CarryResize),
        ] {
            let modifiers = parse_mode(value, main)?;
            if let Some(previous) = modes.insert(modifiers, mode) {
                return Err(format!(
                    "shortcut {value:?} assigns both {previous:?} and {mode:?}"
                ));
            }
            if mode == Mode::CarryResize {
                continue; // Only relative mouse motion can combine the two operations.
            }
            for (name, axis, direction) in directions {
                let key = trigger(name, main)?;
                let chord = Chord {
                    modifiers,
                    prefix: None,
                    key,
                };
                bind(
                    chord,
                    Command::Step(mode, axis, direction),
                    &format!("{value}+{name}"),
                )?;
            }
        }
        for chord in commands.keys() {
            if let Some(key) = chord.prefix
                && commands.contains_key(&Chord {
                    key,
                    prefix: None,
                    ..*chord
                })
            {
                return Err("a shortcut prefix is already bound to a command".into());
            }
        }
        Ok(Self {
            main,
            commands,
            modes,
            zoom: parse_mode(&s.zoom, main)?,
            held: HashSet::new(),
            prefix: None,
        })
    }

    fn modifiers(&self) -> u8 {
        self.held
            .iter()
            .fold(0, |flags, &key| flags | self.main.modifier(key))
    }

    pub fn mode(&self) -> Option<Mode> {
        self.modes.get(&self.modifiers()).copied()
    }

    pub fn mod_held(&self) -> bool {
        self.modifiers() & MOD != 0
    }

    pub fn zoom(&self) -> bool {
        let modifiers = self.modifiers();
        self.zoom == modifiers || self.modes.contains_key(&modifiers)
    }

    pub fn key(
        &mut self,
        key: u32,
        pressed: bool,
        grabbed: bool,
    ) -> (InputDisposition, Option<Command>) {
        use InputDisposition::{Consume, ConsumeChord, DeferKey, Forward};
        let modifier = self.main.modifier(key);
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
        if !pressed || grabbed {
            return (Forward, None);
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
        if let Some(&command) = self.commands.get(&chord) {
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
            && let Some(&command) = self.commands.get(&Chord {
                prefix: None,
                ..chord
            })
        {
            return (Consume, Some(command));
        }
        if self
            .commands
            .keys()
            .any(|chord| chord.modifiers == modifiers && chord.prefix == Some(key))
        {
            self.prefix = Some(key);
            return (DeferKey, None);
        }
        (Forward, None)
    }
}

fn trigger(name: &str, main: ModKey) -> Result<u32, String> {
    let key = keycode(name.trim())?;
    if main.modifier(key) != 0 {
        return Err(format!("expected an ordinary key, found modifier {name:?}"));
    }
    Ok(key)
}

fn parse_chord(value: &str, main: ModKey) -> Result<Chord, String> {
    let mut parts = value.split('+').map(str::trim);
    let key = trigger(parts.next_back().unwrap(), main)?;
    let mut modifiers = 0;
    let mut prefix = None;
    for part in parts {
        let flag = if let Some(flag) = main.named_modifier(part) {
            flag
        } else {
            let code = keycode(part)?;
            if main.modifier(code) == MOD {
                MOD
            } else {
                if main.modifier(code) != 0 || code == key || prefix.replace(code).is_some() {
                    return Err(format!("invalid prefix in shortcut {value:?}"));
                }
                continue;
            }
        };
        if modifiers & flag != 0 {
            return Err(format!("repeated modifier in shortcut {value:?}"));
        }
        modifiers |= flag;
    }
    Ok(Chord {
        modifiers,
        prefix,
        key,
    })
}

fn parse_mode(value: &str, main: ModKey) -> Result<u8, String> {
    let mut modifiers = 0;
    for part in value.split('+') {
        let flag = main
            .named_modifier(part.trim())
            .ok_or_else(|| format!("mode {value:?} requires Mod, Super, Ctrl, Alt or Shift"))?;
        if modifiers & flag != 0 {
            return Err(format!("repeated modifier in mode {value:?}"));
        }
        modifiers |= flag;
    }
    Ok(modifiers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use InputDisposition::{Consume, ConsumeChord, DeferKey, Forward};

    #[test]
    fn home_alone_is_forwarded_but_home_enter_is_a_single_command() {
        let mut bindings = Bindings::new(Shortcuts::default()).unwrap();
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
                ..Default::default()
            })
            .unwrap();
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
            zoom: "Mod+Ctrl".into(),
            ..Default::default()
        })
        .unwrap();
        b.key(133, true, false);
        b.key(134, true, false);
        b.key(133, false, false);
        assert_eq!(b.key(24, true, false).1, Some(Command::Close));
        b.key(24, false, false);
        assert_eq!(b.key(114, true, false), (Forward, None));
        assert_eq!(
            b.key(46, true, false).1,
            Some(Command::Step(Mode::Pan, 0, 1))
        );
        b.key(62, true, false);
        assert_eq!(b.key(24, true, false).1, Some(Command::Terminal));
        assert_eq!(
            b.key(46, true, false).1,
            Some(Command::Step(Mode::Resize, 0, 1))
        );
        b.key(62, false, false);
        b.key(105, true, false);
        assert!(b.zoom());
        assert_eq!(b.mode(), Some(Mode::Carry));
        b.key(64, true, false);
        assert!(b.zoom());
        assert_eq!(b.mode(), Some(Mode::CarryResize));
        assert_eq!(b.key(46, true, false).1, None);
        b.key(134, false, false);
        assert_eq!(b.mode(), None);
    }

    #[test]
    fn conflicting_or_unreachable_assignments_are_errors() {
        for terminal in [
            "Mod",
            "Mod+Left",
            "Mod+Q",
            "Ctrl+Alt+Esc",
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
