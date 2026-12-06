use std::{error::Error, process::ExitCode};

use mimalloc::MiMalloc;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

mod backend;
mod handlers;
mod output;
mod render;
#[cfg(feature = "debug-test")]
mod self_test;
mod state;
mod vulkan;
mod wm;

fn main() -> ExitCode {
    #[cfg(feature = "debug-test")]
    let self_test = match self_test::Config::parse(std::env::args_os().skip(1)) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("self-test CLI error: {error}");
            return ExitCode::from(2);
        }
    };
    #[cfg(not(feature = "debug-test"))]
    if std::env::args_os().len() > 1 {
        eprintln!(
            "Axial does not accept CLI options; rebuild with --features debug-test for self-test"
        );
        return ExitCode::from(2);
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    #[cfg(feature = "debug-test")]
    if let Some(config) = self_test {
        log::info!("starting feature-gated rendering self-test");
        let mut session = self_test::Session::new(config);
        let backend_error = backend::run_self_test(&mut session)
            .err()
            .map(|error| error.to_string());
        let exit_code = session.finish(backend_error);
        return ExitCode::from(exit_code);
    }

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
