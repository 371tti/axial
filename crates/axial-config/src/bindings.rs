use std::collections::{BTreeMap, HashMap, HashSet, hash_map::Entry};

use crate::keys::{ALT, CTRL, MOD, ModKey, keycode};
use axial_management::WindowAction;
use serde::Deserialize;

#[derive(serde::Serialize, Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    VolumeUp,
    VolumeDown,
    Mute,
    MicMute,
    PlayPause,
    Play,
    Pause,
    Next,
    Previous,
    Stop,
}

#[derive(serde::Serialize, Clone, Debug, Eq, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum KeyAction {
    Media(Media),
    Launch(Vec<String>),
}

/// A user-approved portal action. The application supplies neither the Seat
/// nor the final key combination.
#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalShortcut {
    pub app: String,
    pub id: String,
    pub description: String,
    pub seats: Vec<String>,
    pub trigger: String,
}

#[derive(serde::Serialize, Deserialize)]
pub struct ShortcutPrompt {
    pub app: String,
    pub seats: Vec<String>,
    pub actions: Vec<ShortcutAction>,
}

#[derive(serde::Serialize, Deserialize, Clone)]
pub struct ShortcutAction {
    pub id: String,
    pub description: String,
    pub preferred: Option<String>,
}

#[derive(serde::Serialize, Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shortcuts {
    #[serde(rename = "mod")]
    pub modifier: String,
    pub terminal: String,
    pub next_seat: String,
    pub screenshot_editor: Vec<String>,
    pub commands: BTreeMap<String, Option<KeyAction>>,
    pub global: Vec<GlobalShortcut>,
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
            next_seat: "Mod+F6".into(),
            screenshot_editor: Vec::new(),
            global: Vec::new(),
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
pub enum Mode {
    Pan,
    Carry,
    Resize,
    CarryResize,
}

/// Keyboard operations are resolved at binding time, independently of mouse modes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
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
pub enum Command {
    Terminal,
    NextSeat,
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Chord {
    pub modifiers: u8,
    pub prefix: Option<u32>,
    pub key: u32,
}

impl Command {
    fn label(&self) -> &'static str {
        match self {
            Command::Terminal => "the terminal",
            Command::NextSeat => "switching seats",
            Command::Screenshot(_) => "screenshots",
            Command::Custom(KeyAction::Launch(_)) => "an application launcher",
            Command::Custom(KeyAction::Media(_)) => "a media control",
            Command::Management(_) => "the command palette",
            Command::ResizeFull => "filling the viewport",
            Command::ForceClose { .. } | Command::Window(WindowAction::Close(_)) => {
                "closing a window"
            }
            Command::Window(WindowAction::Minimize) => "minimizing a window",
            Command::Window(WindowAction::Restore) => "restoring a window",
            Command::ResetView => "resetting the viewport",
            Command::Zoom(_) => "zooming",
            _ => "a window or viewport action",
        }
    }
}

pub struct Keymap {
    pub main: ModKey,
    pub global: Vec<(Chord, GlobalShortcut)>,
    pub commands: HashMap<Chord, Command>,
    pub hardware: HashMap<u32, Media>,
    pub buttons: HashMap<(u8, u32), KeyAction>,
    pub modes: HashMap<u8, Mode>,
    pub zoom: u8,
}

impl Keymap {
    pub fn new(s: Shortcuts) -> Result<Self, String> {
        let main = ModKey::parse(&s.modifier).map_err(|e| format!("shortcuts.mod: {e}"))?;
        let mut commands = HashMap::new();
        let mut modes = HashMap::new();
        let mut bind = |chord: Chord, command: Command, value: &str| {
            check_reserved(chord, value)?;
            if let Some(previous) = commands.insert(chord, command) {
                let owner = previous.label();
                return Err(format!("{value} is already assigned to {owner}."));
            }
            Ok(())
        };
        for (value, command) in [
            (&s.terminal, Command::Terminal),
            (&s.next_seat, Command::NextSeat),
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
        let mut map = Self {
            main,
            global: Vec::new(),
            commands,
            hardware,
            buttons,
            modes,
            zoom: parse_mode(&s.zoom, main)?,
        };
        let chords = map
            .global_chords(&s.global)
            .collect::<Result<Vec<_>, _>>()?;
        map.global = chords.into_iter().zip(s.global).collect();
        Ok(map)
    }

    /// Check a complete set of grants in order. The settings editor can
    /// show each conflict on its own row, using the same rules as a reload.
    pub fn global_chords(
        &self,
        grants: &[GlobalShortcut],
    ) -> impl Iterator<Item = Result<Chord, String>> {
        let mut assigned = HashMap::new();
        let mut actions = HashSet::new();
        grants.iter().map(move |grant| {
            let key = &grant.trigger;
            if key.trim().is_empty() {
                return Err("Record or type a shortcut.".into());
            }
            let chord = parse_chord(key, self.main)?;
            if grant.app.trim().is_empty()
                || grant.id.trim().is_empty()
                || grant.seats.is_empty()
                || [&grant.app, &grant.id, &grant.description]
                    .iter()
                    .any(|s| s.contains(char::is_control))
            {
                return Err("A global shortcut needs an app ID, action ID and seat name.".into());
            }
            if chord.prefix.is_some() {
                return Err(format!("{key} must use modifiers and one key."));
            }
            check_reserved(chord, key)?;
            if let Some(action) = self.commands.get(&chord) {
                return Err(format!(
                    "{key} is assigned to both {} in Axial and {} · {}.",
                    action.label(),
                    grant.app,
                    grant.id
                ));
            }
            if self.hardware.contains_key(&chord.key)
                || self
                    .commands
                    .keys()
                    .any(|c| c.modifiers == chord.modifiers && c.prefix == Some(chord.key))
            {
                return Err(format!("{key} is already used by Axial."));
            }
            for seat in &grant.seats {
                if !axial_management::control::valid_name(
                    seat.strip_prefix("virtual:").unwrap_or(seat),
                ) {
                    return Err(format!("Invalid global shortcut seat {seat:?}."));
                }
                match assigned.entry((seat, chord)) {
                    Entry::Occupied(entry) => {
                        let (app, id) = entry.get();
                        return Err(format!("{key} is already used by {app} · {id} on {seat}."));
                    }
                    Entry::Vacant(entry) => {
                        entry.insert((&grant.app, &grant.id));
                    }
                }
            }
            if !actions.insert((&grant.app, &grant.id)) {
                return Err(format!(
                    "{} already has an assignment for {}.",
                    grant.app, grant.id
                ));
            }
            Ok(chord)
        })
    }
}

fn check_reserved(chord: Chord, name: &str) -> Result<(), String> {
    if chord.modifiers & (CTRL | ALT) == CTRL | ALT {
        if chord.key == 9 {
            return Err("Ctrl+Alt+Esc is reserved to exit Axial".to_string());
        }
        if axial_management::keys::vt_number(chord.key).is_some() {
            return Err(format!("{name} is reserved for VT switching"));
        }
    }
    Ok(())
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
            .expect("splitting a shortcut on '+' always yields a trigger field"),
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
