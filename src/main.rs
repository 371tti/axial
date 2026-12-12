use std::{env, ffi::OsString, path::PathBuf, process::ExitCode, time::Duration};

use axial_core::Options;
use axial_wm::AxialWm;

const HELP: &str =
    "Usage: axial [--output NAME] [--hz HZ] [--duration SECONDS] [-- COMMAND [ARG ...]]
       axial --probe /dev/dri/cardN [--output NAME] [--hz HZ]

Without --probe, run on an active TTY. Press Ctrl+Alt+Esc to exit.
--output    Select one connector, e.g. DP-5
--hz        Select the nearest advertised rate at the preferred resolution (within 0.5 Hz)
--duration  Exit automatically after this many seconds
--probe     Render and register two DRM framebuffers without changing the display
--          Launch a Wayland client and exit when it finishes";

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("axial: {e}");
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<(), Box<dyn std::error::Error>> {
    let mut options = Options::default();
    let mut probe = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("missing value for {}", arg.to_string_lossy()))
        };
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return Ok(());
            }
            Some("--probe") => probe = Some(PathBuf::from(value()?)),
            Some("--output") => {
                options.output = Some(
                    value()?
                        .into_string()
                        .map_err(|_| "invalid connector name")?,
                );
            }
            Some("--hz") => options.hz = Some(positive(value()?, "--hz")?),
            Some("--duration") => {
                options.duration = Some(Duration::from_secs(
                    positive(value()?, "--duration")?.into(),
                ));
            }
            Some("--") => {
                options.command = args.collect();
                if options.command.is_empty() {
                    return Err("expected a client command after --".into());
                }
                break;
            }
            _ => return Err(format!("unknown argument {arg:?}, use --help for usage").into()),
        }
    }
    if let Some(path) = probe {
        if !options.command.is_empty() || options.duration.is_some() {
            return Err("--probe does not start a session or take a duration or command".into());
        }
        return axial_core::probe(&path, options.output.as_deref(), options.hz);
    }
    axial_core::run(AxialWm::new(), options)
}

fn positive(value: OsString, option: &str) -> Result<u32, String> {
    value
        .to_str()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("{option} needs a positive integer"))
}
