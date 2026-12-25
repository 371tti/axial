use super::{Damage, Result, Runtime, WindowManager};
pub use axial_config::appearance::Appearance;
use calloop::{EventLoop, channel};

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
