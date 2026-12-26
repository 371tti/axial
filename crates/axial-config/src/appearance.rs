//! XDG Settings portal. Activation and D-Bus round trips must not block Wayland.
use std::{collections::HashMap, time::Duration};

use dbus::{
    arg::{PropMap, prop_cast},
    blocking::Connection,
};

use axial_management::Palette;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";
const INTERFACE: &str = "org.gnome.desktop.interface";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Appearance {
    /// None means the desktop has no preference.
    pub light: Option<bool>,
    pub accent: Option<[f64; 3]>,
    pub high_contrast: bool,
}

impl Appearance {
    pub fn fixed(accent: Option<[f64; 3]>) -> Self {
        Self {
            accent,
            ..Self::default()
        }
    }

    fn read_from(bus: &Connection, namespaces: &[&str]) -> Result<(Self, Option<String>)> {
        let portal = bus.with_proxy(PORTAL, PATH, Duration::from_secs(5));
        let (groups,): (HashMap<String, PropMap>,) =
            portal.method_call(SETTINGS, "ReadAll", (namespaces,))?;
        let theme = groups
            .get(INTERFACE)
            .and_then(|props| prop_cast::<String>(props, "gtk-theme"))
            .filter(|s| !s.is_empty())
            .cloned();
        Ok((
            groups.get(APPEARANCE).map(Self::parse).unwrap_or_default(),
            theme,
        ))
    }

    fn parse(values: &PropMap) -> Self {
        let accent = values.get("accent-color").and_then(|v| {
            if &*v.0.signature() != "(ddd)" {
                return None;
            }
            let mut rgb = v.0.as_iter()?;
            let mut channel = || rgb.next()?.as_f64().filter(|x| (0.0..=1.0).contains(x));
            Some([channel()?, channel()?, channel()?])
        });
        Self {
            light: match prop_cast::<u32>(values, "color-scheme") {
                Some(1) => Some(false),
                Some(2) => Some(true),
                _ => None,
            },
            accent,
            high_contrast: prop_cast::<u32>(values, "contrast") == Some(&1),
        }
    }

    /// Observe desktop colors off the UI thread until the receiver goes away.
    pub fn watch(
        include_gtk: bool,
        mut receive: impl FnMut(Self, Option<String>) -> bool,
    ) -> Result<()> {
        let bus = Connection::new_session()?;
        let changed = format!(
            "type='signal',sender='{PORTAL}',path='{PATH}',interface='{SETTINGS}',member='SettingChanged'"
        );
        bus.add_match_no_cb(&format!("{changed},arg0='{APPEARANCE}'"))?;
        let mut namespaces = vec![APPEARANCE];
        if include_gtk {
            bus.add_match_no_cb(&format!("{changed},arg0='{INTERFACE}',arg1='gtk-theme'"))?;
            namespaces.push(INTERFACE);
        }
        bus.add_match_no_cb(&format!(
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{PORTAL}'"
        ))?;
        // Subscribe before reading. Re-read the whole group so a burst of signals
        // or a new portal owner cannot mix values from different snapshots.
        loop {
            match Appearance::read_from(&bus, &namespaces) {
                Ok((appearance, theme)) => {
                    if !receive(appearance, theme) {
                        return Ok(());
                    }
                }
                Err(e) => eprintln!("axial: reading desktop appearance: {e}"),
            }
            let channel = bus.channel();
            loop {
                let mut changed = false;
                while let Some(msg) = channel.pop_message() {
                    changed |= match msg.member().as_deref() {
                        Some("SettingChanged") => true,
                        Some("NameOwnerChanged") => msg
                            .get3::<&str, &str, &str>()
                            .2
                            .is_some_and(|owner| !owner.is_empty()),
                        _ => false,
                    };
                }
                if changed {
                    break;
                }
                channel
                    .read_write(None)
                    .map_err(|_| "session bus disconnected")?;
            }
        }
    }

    pub fn palette(self) -> Option<Palette> {
        if self == Appearance::default() {
            return None;
        }
        let light = self.light.unwrap_or(false);
        let (background, text) = match (light, self.high_contrast) {
            (false, false) => ([0.07, 0.08, 0.10], [0.94, 0.95, 0.97]),
            (true, false) => ([0.97, 0.98, 0.99], [0.08, 0.10, 0.14]),
            (false, true) => ([0.; 3], [1.; 3]),
            (true, true) => ([1.; 3], [0.; 3]),
        };
        let accent = self.accent.unwrap_or(if light {
            [0.04, 0.32, 0.70]
        } else {
            [0.43, 0.84, 0.98]
        });
        // The portal supplies no selection color. Keep text legible over the tint.
        let selection = std::array::from_fn(|i| background[i] * 0.72 + accent[i] * 0.28);

        Some(Palette {
            background,
            text,
            accent,
            selection,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbus::arg::Variant;

    #[test]
    fn invalid_portal_accent_does_not_discard_other_preferences() {
        let mut values = PropMap::new();
        values.insert("color-scheme".into(), Variant(Box::new(2_u32)));
        values.insert("contrast".into(), Variant(Box::new(1_u32)));
        for (red, expected) in [
            (0., Some([0., 0.5, 1.])),
            (-1., None),
            (1.1, None),
            (f64::NAN, None),
        ] {
            values.insert("accent-color".into(), Variant(Box::new((red, 0.5, 1.))));
            assert_eq!(
                Appearance::parse(&values),
                Appearance {
                    light: Some(true),
                    high_contrast: true,
                    accent: expected
                }
            );
        }
    }
}
