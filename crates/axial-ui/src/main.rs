use axial_config::{Config, edit, user_path};
use axial_ui::pages::{self, Page};
use clap::Parser;
use std::{
    error::Error,
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(version)]
enum Operation {
    Info {
        #[arg(long)]
        config: Option<PathBuf>,
    },
    Settings {
        #[arg(long)]
        config: Option<PathBuf>,
    },
    #[command(hide = true)]
    GlobalShortcuts { config: PathBuf },
    #[command(hide = true)]
    Panel {
        #[arg(long, allow_hyphen_values = true)]
        initial: String,
        #[arg(long)]
        output: String,
    },
}

fn validate(path: &Path) -> Result<(), Box<dyn Error>> {
    axial_ui::query_axial([
        "--check-config".as_ref(),
        "--config".as_ref(),
        path.as_os_str(),
    ])?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let (page, path) = match Operation::parse() {
        Operation::Info { config } => (Page::Info, config),
        Operation::Settings { config } => (Page::Appearance, config),
        Operation::GlobalShortcuts { config } => {
            let prompt = serde_json::from_reader(std::io::stdin().lock())?;
            let original = edit::update(validate, &config, None)?;
            if !pages::global_shortcuts(prompt, original, move |change| {
                edit::update(validate, &config, change).map_err(|e| e.to_string())
            })? {
                std::process::exit(2);
            }
            return Ok(());
        }
        Operation::Panel { initial, output } => return axial_ui::run(initial, output),
    };
    let path = path.or_else(user_path).ok_or("Cannot locate config.yaml")?;
    pages::run(
        page,
        std::path::absolute(&path)?,
        Config::default(),
        move |change| edit::update(validate, &path, change).map_err(|e| e.to_string()),
    )
}
