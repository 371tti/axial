use std::{error::Error, process::ExitCode};

use mimalloc::MiMalloc;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

mod backend;
mod handlers;
mod output;
mod render;
mod state;
mod vulkan;
mod wm;

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    log::info!("Axial starting");
    match backend::run() {
        Ok(()) => {
            log::info!("Axial stopped");
            ExitCode::SUCCESS
        }
        Err(error) => {
            let mut cause: &dyn Error = error.as_ref();
            log::error!("Axial stopped with an error: {cause}");
            while let Some(source) = cause.source() {
                log::error!("caused by: {source}");
                cause = source;
            }
            ExitCode::FAILURE
        }
    }
}
