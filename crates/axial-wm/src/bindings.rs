use std::collections::{BTreeMap, HashMap, HashSet};

use axial_core::InputDisposition;
use axial_management::WindowAction;
use serde::Deserialize;

use crate::keys::{ALT, CTRL, MOD, ModKey, keycode};
use crate::media::Media;

#[derive(serde::Serialize, Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum KeyAction {
    Media(Media),
    Launch(Vec<String>),
}

#[derive(serde::Serialize, Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shortcuts {
    #[serde(rename = "mod")]
    pub modifier: String,
    pub terminal: String,
    pub screenshot_editor: Vec<String>,
    pub commands: BTreeMap<String, Option<KeyAction>>,
    pub resize_full: String,
    pub close: String,
    pub force_close: String,
    pub minimize: String,
    pub restore: String,
    pub wmc: BTreeMap<String, String>,
    pub reset_view: String,
    pub zoom_in: String,
    pub zoom_out: String,
    pub pan: String,
    pub pan_boundary: String,
    pub carry: String,
    pub swap: String,
    pub resize: String,
    pub resize_boundary: String,
    pub carry_resize: String,
    pub focus: String,
    pub focus_visible: String,
    pub zoom: String,
    pub left: String,
    pub right: String,
    pub up: String,
    pub down: String,
}

impl Shortcuts {
    pub fn validate(&self) -> Result<(), String> {
        Keymap::new(self.clone()).map(drop)
    }
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            modifier: "Super".into(),
            terminal: "Home+Enter".into(),
            screenshot_editor: Vec::new(),
            commands: BTreeMap::from([(
                "Mod+Enter".into(),
                Some(KeyAction::Launch(vec!["alacritty".into()])),
            )]),
            resize_full: "Mod+F".into(),
            close: "Mod+Q".into(),
            force_close: "Mod+Q".into(),
            minimize: "Mod+H".into(),
            restore: "Mod+Tab".into(),
            wmc: BTreeMap::from([
                ("Mod+M".into(), "move ".into()),
                ("Mod+C".into(), "call ".into()),
                ("Mod+Slash".into(), String::new()),
            ]),
            reset_view: "Mod+0".into(),
            zoom_in: "Mod+PageUp".into(),
            zoom_out: "Mod+PageDown".into(),
            pan: "Mod".into(),
            pan_boundary: "Mod+Shift".into(),
            carry: "Mod+Ctrl".into(),
            swap: "Mod+Ctrl+Shift".into(),
            resize: "Mod+Alt".into(),
            resize_boundary: "Mod+Alt+Shift".into(),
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

/// Keyboard operations are resolved at binding time, independently of mouse modes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Step {
    Pan,
    PanBoundary,
    Carry,
    Swap,
    Resize,
    ResizeBoundary,
    Focus,
    FocusVisible,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Command {
    Terminal,
    Screenshot(Vec<String>),
    Custom(KeyAction),
    Window(WindowAction),
    ResizeFull,
    ForceClose { request_close: bool },
    Management(String),
    ResetView,
    Zoom(i8),
    Step(Step, usize, i8),
}

impl Command {
    pub fn repeat(&self) -> Option<InputDisposition> {
        match self {
            Self::Step(_, axis, _) => Some(InputDisposition::RepeatDirection(*axis)),
            Self::Zoom(_) | Self::Custom(KeyAction::Media(Media::VolumeUp | Media::VolumeDown)) => {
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

pub(super) struct Keymap {
    prefixes: HashSet<(u8, u32)>,
    main: ModKey,
    commands: HashMap<Chord, Command>,
    hardware: HashMap<u32, Media>,
    buttons: HashMap<(u8, u32), KeyAction>,
    modes: HashMap<u8, Mode>,
    zoom: u8,
}

/// A new seat always starts with no physical keys down.
#[derive(Default)]
pub(super) struct Keys {
    held: HashMap<u32, u8>,
    prefix: Option<u32>,
}

impl Keymap {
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
                let owner = match previous {
                    Command::Terminal => "the terminal",
                    Command::Screenshot(_) => "screenshots",
                    Command::Custom(_) => "a launch or media shortcut",
                    Command::Management(_) => "the command palette",
                    _ => "a window or viewport action",
                };
                return Err(format!("{value} is already assigned to {owner}."));
            }
            Ok(())
        };
        for (value, command) in [
            (&s.terminal, Command::Terminal),
            (&s.resize_full, Command::ResizeFull),
            (&s.minimize, Command::Window(WindowAction::Minimize)),
            (&s.restore, Command::Window(WindowAction::Restore)),
            (&s.reset_view, Command::ResetView),
        ] {
            bind(parse_chord(value, main)?, command, value)?;
        }
        for (value, step) in [(&s.zoom_in, 1), (&s.zoom_out, -1)] {
            let chord = parse_chord(value, main)?;
            if chord.modifiers & MOD == 0 {
                return Err(format!("{value} must include Mod for temporary zoom"));
            }
            bind(chord, Command::Zoom(step), value)?;
        }
        let close = parse_chord(&s.close, main)?;
        let force = parse_chord(&s.force_close, main)?;
        if close != force {
            bind(
                close,
                Command::Window(WindowAction::Close(axial_management::CloseMode::Request)),
                &s.close,
            )?;
        }
        bind(
            force,
            Command::ForceClose {
                request_close: close == force,
            },
            &s.force_close,
        )?;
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
        if s.screenshot_editor
            .first()
            .is_some_and(|arg| arg.trim().is_empty())
            || s.screenshot_editor.iter().any(|arg| arg.contains('\0'))
        {
            return Err("shortcuts.screenshot_editor needs a valid command or []".into());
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
                bind(
                    chord,
                    Command::Screenshot(s.screenshot_editor.clone()),
                    name,
                )?;
            }
        }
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
        let directions = [
            (&s.left, trigger(&s.left, main)?, 0, -1),
            (&s.right, trigger(&s.right, main)?, 0, 1),
            (&s.up, trigger(&s.up, main)?, 1, 1),
            (&s.down, trigger(&s.down, main)?, 1, -1),
        ];
        for (value, step) in [
            (&s.pan, Step::Pan),
            (&s.pan_boundary, Step::PanBoundary),
            (&s.carry, Step::Carry),
            (&s.swap, Step::Swap),
            (&s.resize, Step::Resize),
            (&s.resize_boundary, Step::ResizeBoundary),
            (&s.focus, Step::Focus),
            (&s.focus_visible, Step::FocusVisible),
        ] {
            let modifiers = parse_mode(value, main)?;
            for (name, key, axis, direction) in directions {
                let chord = Chord {
                    modifiers,
                    prefix: None,
                    key,
                };
                bind(
                    chord,
                    Command::Step(step, axis, direction),
                    &format!("{value}+{name}"),
                )?;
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
        let mut prefixes = HashSet::new();
        for chord in commands.keys() {
            if let Some(key) = chord.prefix {
                if commands.contains_key(&Chord {
                    key,
                    prefix: None,
                    ..*chord
                }) {
                    return Err("a shortcut prefix is already bound to a command".into());
                }
                prefixes.insert((chord.modifiers, key));
            }
        }
        Ok(Self {
            main,
            commands,
            prefixes,
            hardware,
            buttons,
            modes,
            zoom: parse_mode(&s.zoom, main)?,
        })
    }
}

impl Keys {
    fn modifiers(&self) -> u8 {
        self.held.values().fold(0, |flags, flag| flags | flag)
    }

    pub fn button(&self, map: &Keymap, button: u32) -> Option<KeyAction> {
        map.buttons.get(&(self.modifiers(), button)).cloned()
    }

    pub fn mode(&self, map: &Keymap) -> Option<Mode> {
        map.modes.get(&self.modifiers()).copied()
    }

    pub fn mod_held(&self) -> bool {
        self.modifiers() & MOD != 0
    }

    pub fn zoom(&self, map: &Keymap) -> bool {
        let modifiers = self.modifiers();
        map.zoom == modifiers || map.modes.contains_key(&modifiers)
    }

    pub fn key(
        &mut self,
        map: &Keymap,
        key: u32,
        pressed: bool,
        grabbed: bool,
    ) -> (InputDisposition, Option<Command>) {
        use InputDisposition::{Consume, ConsumeChord, DeferKey, Forward};
        let modifier = map.main.modifier(key);
        if modifier != 0 {
            if pressed && !(grabbed && modifier == MOD) {
                self.held.insert(key, modifier);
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
        let hardware = || {
            map.hardware.get(&key).map_or((Forward, None), |&action| {
                (Consume, Some(Command::Custom(KeyAction::Media(action))))
            })
        };
        if grabbed {
            return hardware();
        }
        if modifier != 0 {
            return (if modifier == MOD { Consume } else { Forward }, None);
        }
        let modifiers = self.modifiers();
        let command = |prefix| {
            map.commands
                .get(&Chord {
                    modifiers,
                    prefix,
                    key,
                })
                .cloned()
        };
        if self.prefix.is_some()
            && let Some(action) = command(self.prefix)
        {
            return (ConsumeChord, Some(action));
        }
        self.prefix = None;
        if let Some(action) = command(None) {
            return (Consume, Some(action));
        }
        if map.prefixes.contains(&(modifiers, key)) {
            self.prefix = Some(key);
            return (DeferKey, None);
        }
        hardware()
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
    let key = trigger(
        parts
            .next_back()
            .expect("split always yields at least one field"),
        main,
    )?;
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
        let mut bindings = Keys::default();
        let map = Keymap::new(Shortcuts::default()).expect("valid default shortcuts");
        assert_eq!(bindings.key(&map, 110, true, false), (DeferKey, None));
        assert_eq!(bindings.key(&map, 110, false, false), (Forward, None));
        assert_eq!(bindings.key(&map, 36, true, false), (Forward, None));
        bindings.key(&map, 36, false, false);
        bindings.key(&map, 110, true, false);
        assert_eq!(
            bindings.key(&map, 36, true, false),
            (ConsumeChord, Some(Command::Terminal))
        );
        bindings.key(&map, 110, false, false);
        assert_eq!(bindings.key(&map, 36, false, false).1, None);
        assert_eq!(bindings.key(&map, 110, true, true), (Forward, None));
        assert_eq!(bindings.key(&map, 36, true, true), (Forward, None));
    }

    #[test]
    fn physical_home_can_also_be_mod_without_losing_the_launch_chord() {
        for modifier in ["home", "102"] {
            let mut b = Keys::default();
            let map = Keymap::new(Shortcuts {
                modifier: modifier.into(),
                commands: BTreeMap::new(), // Home+Enter is also Mod+Enter here.
                ..Default::default()
            })
            .expect("Home is a valid Mod key");
            b.key(&map, 110, true, false);
            assert_eq!(b.mode(&map), Some(Mode::Pan));
            assert_eq!(
                b.key(&map, 36, true, false),
                (Consume, Some(Command::Terminal))
            );
        }
    }

    #[test]
    fn remapped_shortcuts_honor_both_modifier_sides_and_exact_matches() {
        let mut b = Keys::default();
        let map = Keymap::new(Shortcuts {
            terminal: "Mod+Shift+Q".into(),
            right: "L".into(),
            resize: "Mod+Shift".into(),
            pan_boundary: "Mod+Alt".into(),
            zoom: "Mod+Ctrl".into(),
            ..Default::default()
        })
        .expect("valid remapped shortcuts");
        b.key(&map, 133, true, false);
        b.key(&map, 134, true, false);
        b.key(&map, 133, false, false);
        assert_eq!(
            b.key(&map, 24, true, false).1,
            Some(Command::ForceClose {
                request_close: true
            })
        );
        b.key(&map, 24, false, false);
        assert_eq!(b.key(&map, 114, true, false), (Forward, None));
        assert_eq!(
            b.key(&map, 46, true, false).1,
            Some(Command::Step(Step::Pan, 0, 1))
        );
        b.key(&map, 62, true, false);
        assert_eq!(b.key(&map, 24, true, false).1, Some(Command::Terminal));
        assert_eq!(
            b.key(&map, 46, true, false).1,
            Some(Command::Step(Step::Resize, 0, 1))
        );
        b.key(&map, 62, false, false);
        b.key(&map, 105, true, false);
        assert!(b.zoom(&map));
        assert_eq!(b.mode(&map), Some(Mode::Carry));
        b.key(&map, 64, true, false);
        assert!(b.zoom(&map));
        assert_eq!(b.mode(&map), Some(Mode::CarryResize));
        assert_eq!(
            b.key(&map, 46, true, false).1,
            Some(Command::Step(Step::Focus, 0, 1))
        );
        b.key(&map, 134, false, false);
        assert_eq!(b.mode(&map), None);
    }

    #[test]
    fn boundary_actions_are_explicit_and_do_not_reserve_shift_combinations() {
        let mut b = Keys::default();
        let map = Keymap::new(Shortcuts {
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
                b.key(&map, key, true, false);
            }
            assert_eq!(
                b.key(&map, 114, true, false).1,
                Some(Command::Step(step, 0, 1))
            );
            b.key(&map, 114, false, false);
            for (i, &key) in keys.iter().enumerate() {
                let ended = b.key(&map, key, false, false).0 == InputDisposition::EndDirections;
                assert_eq!(ended, i + 1 == keys.len());
            }
        }
        b.key(&map, 133, true, false);
        b.key(&map, 50, true, false);
        assert_eq!(b.key(&map, 114, true, false).1, Some(Command::Terminal));
        assert_eq!(b.key(&map, 113, true, false), (Forward, None));
    }

    #[test]
    fn direction_focus_is_independent_of_mouse_carry_resize() {
        let mut b = Keys::default();
        let map = Keymap::new(Shortcuts {
            carry_resize: "Mod+Alt+Shift".into(),
            ..Default::default()
        })
        .expect("valid carry-resize binding");
        for key in [133, 37, 64] {
            b.key(&map, key, true, false);
        }
        for (key, axis, direction) in [(113, 0, -1), (114, 0, 1), (111, 1, 1), (116, 1, -1)] {
            assert_eq!(
                b.key(&map, key, true, false).1,
                Some(Command::Step(Step::Focus, axis, direction))
            );
            b.key(&map, key, false, false);
            b.key(&map, 62, true, false);
            assert_eq!(
                b.key(&map, key, true, false).1,
                Some(Command::Step(Step::FocusVisible, axis, direction))
            );
            b.key(&map, key, false, false);
            b.key(&map, 62, false, false);
        }
    }

    #[test]
    fn separate_force_close_only_arms_the_hold() {
        let mut b = Keys::default();
        let map = Keymap::new(Shortcuts {
            force_close: "Mod+X".into(),
            ..Default::default()
        })
        .expect("separate shortcuts");
        b.key(&map, 133, true, false);
        assert_eq!(
            b.key(&map, 24, true, false).1,
            Some(Command::Window(WindowAction::Close(
                axial_management::CloseMode::Request
            )))
        );
        b.key(&map, 24, false, false);
        assert_eq!(
            b.key(&map, 53, true, false).1,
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
                Keymap::new(Shortcuts {
                    terminal: terminal.into(),
                    ..Default::default()
                })
                .is_err(),
                "accepted {terminal:?}"
            );
        }
        assert!(
            Keymap::new(Shortcuts {
                resize: "Ctrl+Mod".into(),
                ..Default::default()
            })
            .is_err()
        );
    }
}
