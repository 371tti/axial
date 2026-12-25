mod config;
mod editor;
mod layer;
pub mod pages;
mod panel;
mod theme;

use config::Config;
pub use panel::{preview, run};

pub use config::EXAMPLE;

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
        "info" => "Inspect a window, its seats, viewports and process",
        "blur" => "Background blur · blur [window] on | off | auto | 1px–512px",
        "on" => "Enable blur at the session radius, or set a radius such as 64px",
        "off" => "Disable background blur",
        "auto" => "Restore application blur or reset the session radius to 32 px",
        "settings" => "Edit appearance, motion, viewport and input",
        "reload" => "Reload the running session’s settings",
        "debug" | "damage" => "Toggle damage and redraw regions on this display",
        _ => return None,
    })
}

pub fn ui_style() -> Result<axial_management::UiStyle, Box<dyn std::error::Error>> {
    Ok(Config::load(None)?.style)
}

pub fn check_config(file: Option<&std::path::Path>) -> Result<(), Box<dyn std::error::Error>> {
    Config::load(file).map(drop)
}
