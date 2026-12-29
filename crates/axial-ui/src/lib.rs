mod config;
mod editor;
mod layer;
pub mod pages;
mod panel;
mod theme;

pub use panel::{preview, run};

pub fn command_help(verb: &str) -> Option<&'static str> {
    Some(match verb {
        "call" => "Bring windows here and arrange them",
        "move" => "Move the viewport to a window",
        "place" => "Position a window at World coordinates X Y",
        "resize" => "Set width and optional height, or use full",
        "maximize" => "Toggle maximization",
        "fullscreen" => "Toggle fullscreen",
        "minimize" => "Hide a window",
        "restore" => "Show a window or restore its size",
        "close" => "Ask a window to close",
        "disconnect" => "Disconnect the client and all its windows",
        "kill" => "Terminate the client and all its windows",
        "info" => "Inspect a window or view live rendering statistics",
        "stats" => "Live rendering statistics · info stats [viewport:name]",
        "blur" => "Background blur · blur [window] on | off | auto | 1px–512px",
        "priority" => "Scheduling priority · window or viewport[:name] · integer or auto",
        "viewport" => "Use the current viewport",
        "on" => "Enable blur at the session radius, or set a radius such as 64px",
        "off" => "Disable background blur",
        "auto" => "Restore application blur or reset the session radius to 32 px",
        "settings" => "Edit appearance, motion, viewport and input",
        "reload" => "Reload the running session’s settings",
        "debug" | "damage" => "Toggle damage and redraw regions on this display",
        _ => return None,
    })
}

/// Run the matching compositor without opening a session, even outside Axial.
pub fn query_axial(
    args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
) -> std::io::Result<Vec<u8>> {
    let exe = std::env::current_exe()?.with_file_name("axial");
    let output = std::process::Command::new(&exe)
        .args(args)
        .env_remove("AXIAL_MOD")
        .env_remove("AXIAL_GRID")
        .output()
        .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", exe.display())))?;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "{} ({}): {}",
            exe.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}
