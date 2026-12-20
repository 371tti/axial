//! XDG Settings portal. Activation and D-Bus round trips must not block Wayland.
use std::{collections::HashMap, time::Duration};

use calloop::{EventLoop, channel};
use dbus::{
    arg::{PropMap, prop_cast},
    blocking::Connection,
};

use super::{Damage, Result, Runtime, WindowManager};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Appearance {
    /// None means the desktop has no preference.
    pub light: Option<bool>,
    pub accent: Option<[f64; 3]>,
    pub high_contrast: bool,
}

impl Appearance {
    fn read_from(bus: &Connection) -> Result<Self> {
        let portal = bus.with_proxy(PORTAL, PATH, Duration::from_secs(5));
        let (groups,): (HashMap<String, PropMap>,) =
            portal.method_call(SETTINGS, "ReadAll", (vec![APPEARANCE],))?;
        Ok(groups.get(APPEARANCE).map(Self::parse).unwrap_or_default())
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
    pub fn watch(mut receive: impl FnMut(Self) -> bool) -> Result<()> {
        let bus = Connection::new_session()?;
        bus.add_match_no_cb(&format!(
        "type='signal',sender='{PORTAL}',path='{PATH}',interface='{SETTINGS}',member='SettingChanged',arg0='{APPEARANCE}'"
    ))?;
        bus.add_match_no_cb(&format!(
        "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{PORTAL}'"
    ))?;
        // Subscribe before reading. Re-read the whole group so a burst of signals
        // or a new portal owner cannot mix values from different snapshots.
        loop {
            match Appearance::read_from(&bus) {
                Ok(appearance) => {
                    if !receive(appearance) {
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
}

pub(super) fn subscribe<W: WindowManager>(events: &EventLoop<'_, Runtime<W>>) -> Result<()> {
    let (tx, rx) = channel::sync_channel(1);
    events.handle().insert_source(rx, |event, _, rt| {
        rt.wake |= super::Wake::CONTROL;
        if let channel::Event::Msg(settings) = event {
            let previous = rt.wm.palette();
            rt.wm.appearance_changed(settings);
            if rt.wm.palette() != previous {
                rt.process(Runtime::refresh_view_styles);
                rt.desktop.dirty |= Damage::WM;
                rt.management.changed = true;
            }
        }
    })?;
    std::thread::Builder::new()
        .name("xdg-appearance".into())
        .spawn(move || {
            if let Err(e) = Appearance::watch(|appearance| tx.send(appearance).is_ok()) {
                eprintln!("axial: appearance notifications unavailable: {e}");
            }
        })?;
    Ok(())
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
