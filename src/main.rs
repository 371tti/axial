use std::{env, ffi::OsString, path::PathBuf, process::ExitCode, time::Duration};

use axial_core::Options;
use axial_wm::{AxialWm, DEFAULT_GRID};

const HELP: &str =
    "Usage: axial [--output NAME] [--hz HZ] [--duration SECONDS] [--mod KEY] [--grid WIDTHxHEIGHT] [-- COMMAND [ARG ...]]
       axial --probe /dev/dri/cardN [--output NAME] [--hz HZ]

Without --probe, run on an active TTY. Press Ctrl+Alt+Esc to exit.
--output    Select one connector, e.g. DP-5
--hz        Select the nearest advertised rate at the preferred resolution (within 0.5 Hz)
--duration  Exit automatically after this many seconds
--mod       Physical key used as Mod: super, leftsuper, rightsuper, home, capslock, or Linux evdev keycode
--grid      Fixed snap grid, e.g. 128x128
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
    let mut mod_key = env::var_os("AXIAL_MOD");
    let mut grid = env::var_os("AXIAL_GRID");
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
            Some("--mod") => mod_key = Some(value()?),
            Some("--grid") => grid = Some(value()?),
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
    let mod_key = mod_key
        .map(|value| parse_mod_key(&string(value, "--mod / AXIAL_MOD")?))
        .transpose()?
        .flatten();
    let grid = grid
        .map(|value| parse_grid(&string(value, "--grid / AXIAL_GRID")?))
        .transpose()?
        .unwrap_or(DEFAULT_GRID);
    axial_core::run(AxialWm::with_bindings(mod_key, grid), options)
}

fn string(value: OsString, option: &str) -> Result<String, String> {
    value
        .into_string()
        .map_err(|_| format!("{option} needs a UTF-8 value"))
}

fn parse_mod_key(value: &str) -> Result<Option<u32>, String> {
    let evdev = match value {
        "super" => return Ok(None),
        "leftsuper" => 125,
        "rightsuper" => 126,
        "home" => 102,
        "capslock" => 58,
        _ => value
            .parse::<u32>()
            .ok()
            .filter(|&code| (1..=0x2ff).contains(&code))
            .ok_or_else(|| "--mod needs super, leftsuper, rightsuper, home, capslock, or an evdev keycode from 1 to 767".to_string())?,
    };
    Ok(Some(evdev + 8))
}

fn parse_grid(value: &str) -> Result<[u32; 2], String> {
    let (width, height) = value
        .split_once('x')
        .ok_or_else(|| "--grid needs WIDTHxHEIGHT".to_string())?;
    let dimension = |part: &str| {
        part.parse::<u32>()
            .ok()
            .filter(|&n| n > 0 && n <= i32::MAX as u32)
    };
    match (dimension(width), dimension(height)) {
        (Some(width), Some(height)) => Ok([width, height]),
        _ => Err("--grid dimensions must be positive integers no greater than 2147483647".into()),
    }
}

fn positive(value: OsString, option: &str) -> Result<u32, String> {
    value
        .to_str()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("{option} needs a positive integer"))
}

#[cfg(test)]
mod tests {
    use super::{parse_grid, parse_mod_key};

    #[test]
    fn parses_mod_keys_as_evdev_plus_xkb_offset() {
        assert_eq!(parse_mod_key("super").unwrap(), None);
        assert_eq!(parse_mod_key("leftsuper").unwrap(), Some(133));
        assert_eq!(parse_mod_key("rightsuper").unwrap(), Some(134));
        assert_eq!(parse_mod_key("home").unwrap(), Some(110));
        assert_eq!(parse_mod_key("capslock").unwrap(), Some(66));
        assert_eq!(parse_mod_key("30").unwrap(), Some(38));
        assert!(parse_mod_key("0").is_err());
        assert!(parse_mod_key("768").is_err());
    }

    #[test]
    fn parses_positive_fixed_grid_dimensions() {
        assert_eq!(parse_grid("128x96").unwrap(), [128, 96]);
        assert_eq!(parse_grid("2147483647x1").unwrap(), [i32::MAX as u32, 1]);
        assert!(parse_grid("0x1").is_err());
        assert!(parse_grid("1x2147483648").is_err());
        assert!(parse_grid("1X2").is_err());
    }
}
