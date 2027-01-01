use axial_config::user_path;
use axial_ui::pages::{self, Page};
use clap::Parser;
use std::{error::Error, path::PathBuf};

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

fn main() -> Result<(), Box<dyn Error>> {
    let (page, path) = match Operation::parse() {
        Operation::Info { config } => (Page::Info, config),
        Operation::Settings { config } => (Page::Appearance, config),
        Operation::GlobalShortcuts { config } => {
            let prompt = serde_json::from_reader(std::io::stdin().lock())?;
            if !pages::global_shortcuts(prompt, config)? {
                std::process::exit(2);
            }
            return Ok(());
        }
        Operation::Panel { initial, output } => return axial_ui::run(initial, output),
    };
    let path = path.or_else(user_path).ok_or("Cannot locate config.yaml")?;
    pages::run(page, std::path::absolute(path)?)
}
