use super::{Damage, Result, Runtime, WindowManager};
use axial_config::appearance::Appearance;
use calloop::{EventLoop, channel};

pub(super) fn subscribe<W: WindowManager<crate::Snapshot>>(
    events: &EventLoop<'_, Runtime<W>>,
    x11: bool,
) -> Result<()> {
    let (tx, rx) = channel::sync_channel(1);
    events.handle().insert_source(rx, |event, _, rt| {
        rt.wake |= super::Wake::CONTROL;
        if let channel::Event::Msg((settings, theme)) = event {
            rt.control.set_x11_theme(theme);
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
            if let Err(e) = Appearance::watch(x11, |appearance, gtk| {
                let theme = if x11 {
                    x11_theme(gtk, appearance.light)
                } else {
                    None
                };
                tx.send((appearance, theme)).is_ok()
            }) {
                eprintln!("axial: appearance notifications unavailable: {e}");
            }
        })?;
    Ok(())
}

// GTK 3 on X11 reads a concrete theme name. Preserve custom themes unless
// the requested variant exists. Adwaita is built into GTK itself.
fn x11_theme(name: Option<String>, light: Option<bool>) -> Option<String> {
    let Some(light) = light else { return name };
    let name = name.unwrap_or_else(|| "Adwaita".into());
    if matches!(name.as_str(), "Adwaita" | "Adwaita-dark") {
        return Some(if light { "Adwaita" } else { "Adwaita-dark" }.into());
    }
    if name.contains('/') {
        return Some(name);
    }
    let dirs =
        std::env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let installed = |variant: &str| {
        dirs::data_dir()
            .into_iter()
            .chain(std::env::split_paths(&dirs))
            .any(|root| {
                root.join("themes")
                    .join(variant)
                    .join("gtk-3.0/gtk.css")
                    .is_file()
            })
    };
    let suffixes = ["-dark", "-Dark"];
    if let Some(base) = suffixes.iter().find_map(|s| name.strip_suffix(s)) {
        if light && installed(base) {
            return Some(base.to_owned());
        }
    } else if !light {
        for suffix in suffixes {
            let dark = format!("{name}{suffix}");
            if installed(&dark) {
                return Some(dark);
            }
        }
    }
    Some(name)
}
