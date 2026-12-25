use anti_webui::core::event::{Key, Modifiers, NamedKey};
use axial_config::wmc::{Action, Config};

pub fn action(config: &Config, key: &Key, modifiers: Modifiers) -> Option<Action> {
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
    config.action(&name, modifiers.ctrl, modifiers.shift)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shift_tab_and_modified_navigation_use_the_configured_actions() {
        let c = Config::defaults();
        let mut mods = Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            action(&c, &Key::Named(NamedKey::Tab), mods),
            Some(Action::Previous)
        );
        mods.ctrl = true;
        assert_eq!(
            action(&c, &Key::Named(NamedKey::ArrowLeft), mods),
            Some(Action::WordLeft)
        );
    }
}
