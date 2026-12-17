use std::collections::{BTreeMap, HashMap, HashSet};

use axial_core::InputDisposition;
use serde::Deserialize;

use crate::keys::{ALT, CTRL, MOD, ModKey, SHIFT, keycode};
use crate::media::Media;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum KeyAction {
    Media(Media),
    Launch(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shortcuts {
    #[serde(rename = "mod")]
    pub modifier: String,
    pub terminal: String,
    pub commands: BTreeMap<String, Option<KeyAction>>,
    pub close: String,
    pub minimize: String,
    pub restore: String,
    pub wmc: BTreeMap<String, String>,
    pub reset_view: String,
    pub pan: String,
    pub carry: String,
    pub resize: String,
    pub carry_resize: String,
    pub focus: String,
    pub focus_visible: String,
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
            commands: BTreeMap::from([(
                "Mod+Enter".into(),
                Some(KeyAction::Launch(vec!["alacritty".into()])),
            )]),
            close: "Mod+Q".into(),
            minimize: "Mod+H".into(),
            restore: "Mod+Tab".into(),
            wmc: BTreeMap::from([
                ("Mod+M".into(), "move ".into()),
                ("Mod+C".into(), "call ".into()),
                ("Ctrl+Slash".into(), String::new()),
            ]),
            reset_view: "Mod+0".into(),
            pan: "Mod".into(),
            carry: "Mod+Ctrl".into(),
            resize: "Mod+Alt".into(),
            carry_resize: "Mod+Ctrl+Alt".into(),
            focus: "Mod+Ctrl+Alt".into(),
            focus_visible: "Mod+Ctrl+Alt+Shift".into(),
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Command {
    Terminal,
    Screenshot,
    Custom(KeyAction),
    Close,
    Minimize,
    Restore,
    Management(String),
    ResetView,
    Step(Mode, usize, i8, bool),
    Focus(usize, i8, bool),
}

impl Command {
    pub fn repeat(&self) -> Option<InputDisposition> {
        match self {
            Self::Step(_, axis, ..) | Self::Focus(axis, ..) => {
                Some(InputDisposition::RepeatDirection(*axis))
            }
            Self::Custom(KeyAction::Media(Media::VolumeUp | Media::VolumeDown)) => {
                Some(InputDisposition::Repeat)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct Chord {
    modifiers: u8,
    prefix: Option<u32>,
    key: u32,
}

struct Keymap {
    main: ModKey,
    commands: HashMap<Chord, Command>,
    hardware: HashMap<u32, Media>,
    buttons: HashMap<(u8, u32), KeyAction>,
    modes: HashMap<u8, Mode>,
    zoom: u8,
}

#[derive(Clone)]
pub(super) struct Bindings {
    map: std::rc::Rc<Keymap>,
    held: HashSet<u32>,
    prefix: Option<u32>,
}

impl Bindings {
    pub fn new(s: Shortcuts) -> Result<Self, String> {
        let main = ModKey::parse(&s.modifier).map_err(|e| format!("shortcuts.mod: {e}"))?;
        let mut commands = HashMap::new();
        let mut modes = HashMap::new();
        let mut bind = |chord: Chord, command: Command, value: &str| {
            if chord.modifiers & (CTRL | ALT) == CTRL | ALT {
                if chord.key == 9 {
                    return Err("Ctrl+Alt+Esc is reserved to exit Axial".to_string());
                }
                if axial_core::vt_number(chord.key).is_some() {
                    return Err(format!("{value} is reserved for VT switching"));
                }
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
        for (chord, initial) in s.wmc {
            if initial.contains(char::is_control) {
                return Err("WMC initial input must be a single line".into());
            }
            bind(
                parse_chord(&chord, main)?,
                Command::Management(initial),
                &chord,
            )?;
        }
        let mut overrides = HashSet::new();
        let mut buttons = HashMap::new();
        for (key, action) in s.commands {
            if let Some(KeyAction::Launch(argv)) = &action
                && (argv.first().is_none_or(|s| s.trim().is_empty())
                    || argv.iter().any(|s| s.contains('\0')))
            {
                return Err(format!(
                    "shortcuts.commands.{key} needs an executable and optional arguments"
                ));
            }
            let (mods, name) = key.rsplit_once('+').unwrap_or(("", &key));
            let name = name.trim().to_ascii_uppercase();
            if name.starts_with("BTN_") {
                let modifiers = if mods.is_empty() {
                    0
                } else {
                    parse_mode(mods, main)?
                };
                let button = crate::keys::event_code(&name)?;
                if let Some(action) = action
                    && buttons.insert((modifiers, button), action).is_some()
                {
                    return Err(format!("duplicate button shortcut {key:?}"));
                }
                continue;
            }
            let chord = parse_chord(&key, main)?;
            if !overrides.insert(chord) {
                return Err(format!("duplicate shortcut {key:?}"));
            }
            if let Some(action) = action {
                bind(chord, Command::Custom(action), &key)?;
            }
        }
        // PC Print Screen normally sends KEY_SYSRQ. Some HID keyboards use KEY_PRINT.
        for name in ["SysRq", "Print"] {
            let key = keycode(name)?;
            let chord = Chord {
                modifiers: 0,
                prefix: None,
                key,
            };
            if main.modifier(key) == 0 && !overrides.contains(&chord) {
                bind(chord, Command::Screenshot, name)?;
            }
        }
        let directions = [
            (&s.left, 0, -1),
            (&s.right, 0, 1),
            (&s.up, 1, 1),
            (&s.down, 1, -1),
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
        }
        let focus = [
            parse_mode(&s.focus, main)?,
            parse_mode(&s.focus_visible, main)?,
        ];
        for (name, axis, direction) in directions {
            let key = trigger(name, main)?;
            for (index, modifiers) in focus.into_iter().enumerate() {
                bind(
                    Chord {
                        modifiers,
                        prefix: None,
                        key,
                    },
                    Command::Focus(axis, direction, index == 1),
                    name,
                )?;
            }
        }
        for (&modifiers, &mode) in &modes {
            if mode == Mode::CarryResize {
                continue;
            }
            for (name, axis, direction) in directions {
                let key = trigger(name, main)?;
                for shifted in [false, true] {
                    // An explicitly assigned Shift chord owns its arrows.
                    if shifted
                        && (focus.contains(&(modifiers | SHIFT))
                            || modes
                                .get(&(modifiers | SHIFT))
                                .is_some_and(|m| *m != Mode::CarryResize))
                    {
                        continue;
                    }
                    let chord = Chord {
                        modifiers: modifiers | if shifted { SHIFT } else { 0 },
                        prefix: None,
                        key,
                    };
                    bind(
                        chord,
                        Command::Step(mode, axis, direction, shifted),
                        &format!("{mode:?}+{}{name}", if shifted { "Shift+" } else { "" }),
                    )?;
                }
            }
        }
        // Dedicated hardware keys remain available during grabs and with modifiers.
        let mut hardware = HashMap::new();
        for (name, action) in [
            ("VolumeUp", Media::VolumeUp),
            ("VolumeDown", Media::VolumeDown),
            ("Mute", Media::Mute),
            ("MicMute", Media::MicMute),
            ("PlayPause", Media::PlayPause),
            ("NextSong", Media::Next),
            ("PreviousSong", Media::Previous),
            ("StopCD", Media::Stop),
            ("Play", Media::Play),
            ("PlayCD", Media::Play),
            ("PauseCD", Media::Pause),
        ] {
            let key = keycode(name)?;
            let chord = Chord {
                modifiers: 0,
                prefix: None,
                key,
            };
            if main.modifier(key) == 0
                && !overrides.contains(&chord)
                && !commands.contains_key(&chord)
            {
                hardware.insert(key, action);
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
            map: std::rc::Rc::new(Keymap {
                main,
                commands,
                hardware,
                buttons,
                modes,
                zoom: parse_mode(&s.zoom, main)?,
            }),
            held: HashSet::new(),
            prefix: None,
        })
    }

    fn modifiers(&self) -> u8 {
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
                commands: BTreeMap::new(), // Home+Enter is also Mod+Enter here.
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
            Some(Command::Step(Mode::Pan, 0, 1, false))
        );
        b.key(62, true, false);
        assert_eq!(b.key(24, true, false).1, Some(Command::Terminal));
        assert_eq!(
            b.key(46, true, false).1,
            Some(Command::Step(Mode::Resize, 0, 1, false))
        );
        b.key(62, false, false);
        b.key(105, true, false);
        assert!(b.zoom());
        assert_eq!(b.mode(), Some(Mode::Carry));
        b.key(64, true, false);
        assert!(b.zoom());
        assert_eq!(b.mode(), Some(Mode::CarryResize));
        assert_eq!(b.key(46, true, false).1, Some(Command::Focus(0, 1, false)));
        b.key(134, false, false);
        assert_eq!(b.mode(), None);
    }

    #[test]
    fn direction_focus_is_independent_of_mouse_carry_resize() {
        let mut b = Bindings::new(Shortcuts {
            carry_resize: "Mod+Alt+Shift".into(),
            ..Default::default()
        })
        .unwrap();
        for key in [133, 37, 64] {
            b.key(key, true, false);
        }
        for (key, axis, direction) in [(113, 0, -1), (114, 0, 1), (111, 1, 1), (116, 1, -1)] {
            assert_eq!(
                b.key(key, true, false).1,
                Some(Command::Focus(axis, direction, false))
            );
            b.key(key, false, false);
            b.key(62, true, false);
            assert_eq!(
                b.key(key, true, false).1,
                Some(Command::Focus(axis, direction, true))
            );
            b.key(key, false, false);
            b.key(62, false, false);
        }
    }

    #[test]
    fn conflicting_or_unreachable_assignments_are_errors() {
        for terminal in [
            "Mod",
            "Mod+Left",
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
