use anti_webui::core::event::{Key, Modifiers, NamedKey};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Older,
    Newer,
    HistoryOlder,
    HistoryNewer,
    Next,
    Previous,
    Apply,
    Cancel,
    SelectAll,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    WordLeft,
    WordRight,
    Left,
    Right,
    Home,
    End,
    Backspace,
    Delete,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    font: Option<String>,
    history_limit: Option<usize>,
    preview: Option<bool>,
    completion: Option<bool>,
    palette_file: Option<PathBuf>,
    background: Option<[f64; 3]>,
    text: Option<[f64; 3]>,
    accent: Option<[f64; 3]>,
    selection: Option<[f64; 3]>,
    keys: HashMap<Action, String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Palette {
    background: Option<[f64; 3]>,
    text: Option<[f64; 3]>,
    accent: Option<[f64; 3]>,
    selection: Option<[f64; 3]>,
}

pub const EXAMPLE: &str = include_str!("../../../wmc.yaml");

pub struct Config {
    pub style: axial_management::UiStyle,
    pub history_limit: usize,
    pub preview: bool,
    pub completion: bool,
    pub desktop: Option<axial_management::Palette>,
    bindings: HashMap<(bool, bool, String), Action>,
    labels: HashMap<Action, String>,
}

type Error = Box<dyn std::error::Error>;

impl Config {
    pub fn load(file: Option<&Path>) -> Result<Self, Error> {
        let path = match file {
            Some(path) => path.to_owned(),
            None => dirs::config_dir()
                .ok_or("no configuration directory")?
                .join("axial/wmc.yaml"),
        };
        let user: Settings = match fs::read_to_string(&path) {
            Ok(text) => {
                serde_saphyr::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?
            }
            Err(e) if file.is_none() && e.kind() == std::io::ErrorKind::NotFound => {
                Settings::default()
            }
            Err(e) => return Err(format!("{}: {e}", path.display()).into()),
        };
        let palette = if let Some(name) = &user.palette_file {
            let palette = path
                .parent()
                .expect("the configuration file path must have a parent directory")
                .join(name);
            let text =
                fs::read_to_string(&palette).map_err(|e| format!("{}: {e}", palette.display()))?;
            serde_saphyr::from_str(&text).map_err(|e| format!("{}: {e}", palette.display()))?
        } else {
            Palette::default()
        };
        Self::build(user, palette).map_err(|e| format!("{}: {e}", path.display()).into())
    }

    pub fn defaults() -> Self {
        Self::build(Settings::default(), Palette::default()).expect("bundled wmc.yaml")
    }

    fn build(user: Settings, palette: Palette) -> Result<Self, Error> {
        let mut defaults: Settings = serde_saphyr::from_str(EXAMPLE)?;
        defaults.keys.extend(user.keys);
        let mut bindings = HashMap::new();
        for (&action, chord) in &defaults.keys {
            let mut parts = chord.split('+').map(str::trim);
            let key = parts
                .next_back()
                .expect("split always yields at least one field")
                .to_ascii_lowercase();
            let (mut ctrl, mut shift) = (false, false);
            for part in parts {
                match part.to_ascii_lowercase().as_str() {
                    "ctrl" if !ctrl => ctrl = true,
                    "shift" if !shift => shift = true,
                    _ => return Err(format!("invalid WMC modifier in {chord}").into()),
                }
            }
            if key.is_empty() || bindings.insert((ctrl, shift, key), action).is_some() {
                return Err(format!("empty or duplicate WMC key: {chord}").into());
            }
        }
        let color = |rgb: Option<[f64; 3]>| {
            if rgb.is_some_and(|rgb| rgb.iter().any(|v| !(0.0..=1.0).contains(v))) {
                return Err("WMC colors must contain RGB values in 0..=1");
            }
            Ok(rgb)
        };
        let font = user
            .font
            .or(defaults.font)
            .expect("bundled settings define font");
        if font.trim().is_empty() || font.contains(char::is_control) {
            return Err("invalid WMC font".into());
        }
        Ok(Self {
            history_limit: user
                .history_limit
                .or(defaults.history_limit)
                .expect("bundled settings define history_limit"),
            preview: user
                .preview
                .or(defaults.preview)
                .expect("bundled settings define preview"),
            completion: user
                .completion
                .or(defaults.completion)
                .expect("bundled settings define completion"),
            desktop: None,
            style: axial_management::UiStyle {
                font,
                background: color(user.background.or(palette.background))?,
                text: color(user.text.or(palette.text))?,
                accent: color(user.accent.or(palette.accent))?,
                selection: color(user.selection.or(palette.selection))?,
            },
            bindings,
            labels: defaults.keys,
        })
    }

    pub fn label(&self, action: Action) -> &str {
        match self.labels[&action].as_str() {
            "Return" => "Enter",
            "Escape" => "Esc",
            key => key,
        }
    }

    pub fn colors(&self) -> axial_management::Palette {
        self.style.colors(self.desktop)
    }

    pub fn action(&self, key: &Key, modifiers: Modifiers) -> Option<Action> {
        if modifiers.alt || modifiers.logo {
            return None;
        }
        let name = match key {
            Key::Character(s) => xkeysym::Keysym::from_char(s.chars().next()?)
                .name()?
                .strip_prefix("XK_")?
                .to_owned(),
            Key::Named(key) => match key {
                NamedKey::Enter => "Return".into(),
                NamedKey::F(n) => format!("F{n}"),
                NamedKey::PageDown => "Page_Down".into(),
                NamedKey::PageUp => "Page_Up".into(),
                other => format!("{other:?}").trim_start_matches("Arrow").to_owned(),
            },
            Key::Unidentified => return None,
        };
        let lookup = |ctrl, shift| {
            self.bindings
                .get(&(ctrl, shift, name.to_ascii_lowercase()))
                .copied()
        };
        let (ctrl, shift) = (modifiers.ctrl, modifiers.shift);
        if let Some(action) = lookup(ctrl, shift) {
            return Some(action);
        }
        use Action::*;
        if shift
            && let Some(a @ (Left | Right | WordLeft | WordRight | Home | End)) =
                lookup(ctrl, false)
        {
            return Some(a);
        }
        lookup(false, false).filter(|a| matches!(a, Backspace | Delete))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_desktop_colors_preserve_explicit_panel_overrides() {
        let local = Settings {
            accent: Some([1., 0., 0.]),
            ..Default::default()
        };
        let file = Palette {
            text: Some([0., 1., 0.]),
            ..Default::default()
        };
        let mut config =
            Config::build(local, file).expect("test configuration must build from valid settings");
        let fixed = config.colors();
        config.desktop = Some(axial_management::Palette {
            background: [1.; 3],
            text: [0.; 3],
            accent: [0., 0., 1.],
            selection: [0.5; 3],
        });
        assert_eq!(config.colors().accent, [1., 0., 0.]);
        assert_eq!(config.colors().text, [0., 1., 0.]);
        assert_eq!(config.colors().background, [1.; 3]);
        config.desktop = None;
        assert_eq!(config.colors(), fixed);
    }

    #[test]
    fn shift_tab_and_modified_navigation_use_the_configured_actions() {
        let c = Config::build(Settings::default(), Palette::default())
            .expect("test configuration must build from valid settings");
        let mut mods = Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            c.action(&Key::Named(NamedKey::Tab), mods),
            Some(Action::Previous)
        );
        mods.ctrl = true;
        assert_eq!(
            c.action(&Key::Named(NamedKey::ArrowLeft), mods),
            Some(Action::WordLeft)
        );
    }
}
