mod config;
mod editor;
mod layer;
pub mod pages;
mod panel;
mod theme;

use config::Config;
pub use panel::{preview, run};

pub use config::EXAMPLE;

pub fn ui_style() -> Result<axial_management::UiStyle, Box<dyn std::error::Error>> {
    Ok(Config::load(None)?.style)
}

pub fn check_config(file: Option<&std::path::Path>) -> Result<(), Box<dyn std::error::Error>> {
    Config::load(file).map(drop)
}
