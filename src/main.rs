mod config;

use std::{env, ffi::OsString, path::PathBuf, process::ExitCode, time::Duration};

use axial_core::Options;
use config::Config;

const HELP: &str =
    "Usage: axial [--config FILE] [--output NAME | --headless WIDTHxHEIGHT] [--agent NAME] [--stats | --stats-csv FILE] [--capture | --no-capture] [--screencopy] [--hz HZ] [--duration SECONDS] [--mod KEY] [--grid WIDTHxHEIGHT] [-- COMMAND [ARG ...]]
       axial --check-config [--config FILE]
       axial --print-config
       axial --probe /dev/dri/cardN [--output NAME] [--hz HZ]

Run a session on an active TTY. Press Home+Enter for a terminal (default), Ctrl+Alt+F1..F12 to switch TTY, Ctrl+Alt+Esc to exit.
--config FILE   Read this YAML file instead of $XDG_CONFIG_HOME/axial/config.yaml
--check-config  Validate the settings without taking over a display
--print-config  Print the annotated default configuration
--headless  Use a Vulkan offscreen display without a TTY (default 60 Hz)
--screencopy   Enable Wayland output sharing for xdg-desktop-portal-wlr
--stats     Show per-viewport frame counters, timings and redraw reasons
--stats-csv FILE   Write per-frame timings to a new CSV file without the overlay
--capture   Expose local primary capture and per-viewport Wayland capture sockets (default)
--no-capture   Disable these local capture sockets
--agent     Add a named Wayland seat and viewport with a local control socket (repeatable)
--secondary NAME HZ X Y   Additional connector, refresh and world origin (repeatable)
--output    Select one connector, e.g. DP-5. With no output or rate options, use all available connectors on one card at their highest resolution and refresh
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
    if matches!(
        env::args_os().nth(1).as_deref().and_then(|s| s.to_str()),
        Some("--wmc")
    ) {
        return axial_wmc_ui::run();
    }
    let mut options = Options::default();
    let mut mod_key = env::var_os("AXIAL_MOD");
    let mut grid = env::var_os("AXIAL_GRID");
    let mut capture = None;
    let mut probe = None;
    let mut config = None;
    let mut check = false;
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
            Some("--print-config") => {
                print!("{}", config::EXAMPLE);
                return Ok(());
            }
            Some("--config") => config = Some(PathBuf::from(value()?)),
            Some("--check-config") => check = true,
            Some("--probe") => probe = Some(PathBuf::from(value()?)),
            Some("--headless") => {
                options.headless = Some(parse_size(&string(value()?, "--headless")?)?);
            }
            Some("--agent") => options.agents.push(string(value()?, "--agent")?),
            Some("--screencopy") => options.screencopy = true,
            Some("--stats") => options.stats = true,
            Some("--stats-csv") => options.stats_csv = Some(value()?.into()),
            Some("--capture") => capture = Some(true),
            Some("--no-capture") => capture = Some(false),
            Some("--secondary") => {
                let name = string(value()?, "--secondary")?;
                let hz = positive(value()?, "--secondary")?;
                let x = string(value()?, "--secondary")?.parse()?;
                let y = string(value()?, "--secondary")?.parse()?;
                options.secondary.push((name, hz, [x, y]));
            }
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
    if options.stats && options.stats_csv.is_some() {
        return Err("choose either --stats or --stats-csv".into());
    }
    if (options.headless.is_some()
        || !options.secondary.is_empty()
        || options.stats
        || options.stats_csv.is_some()
        || capture.is_some()
        || options.screencopy
        || !options.agents.is_empty())
        && (check || probe.is_some())
    {
        return Err("session options cannot be combined with --probe or --check-config".into());
    }
    if let Some(path) = probe {
        if !options.command.is_empty() || options.duration.is_some() || check || config.is_some() {
            return Err(
                "--probe cannot be combined with --config, --check-config, --duration or a command"
                    .into(),
            );
        }
        return axial_core::probe(&path, options.output.as_deref(), options.hz);
    }
    if check
        && (!options.command.is_empty()
            || options.duration.is_some()
            || options.output.is_some()
            || options.hz.is_some())
    {
        return Err("--check-config cannot be combined with a session or client command".into());
    }
    let explicit = config.is_some();
    let path = config.or_else(config::user_path);
    let grid = grid
        .map(|v| parse_size(&string(v, "--grid / AXIAL_GRID")?))
        .transpose()?;
    let mod_key = mod_key
        .map(|v| string(v, "--mod / AXIAL_MOD"))
        .transpose()?;
    let load = |required| -> Result<_, Box<dyn std::error::Error>> {
        let (mut config, label) = Config::load(path.as_deref(), required)?;
        if let Some(enabled) = capture {
            config.capture = enabled;
        }
        if let Some(size) = grid {
            config.grid = size;
        }
        if let Some(key) = &mod_key {
            config.shortcuts.modifier.clone_from(key);
        }
        Ok((config, label))
    };
    let (config, label) = load(explicit)?;
    let wm = config
        .clone()
        .apply(&mut options)
        .map_err(|e| format!("{label}: {e}"))?;
    if check {
        options
            .keyboard
            .check_keymap()
            .map_err(|e| format!("{label}: {e}"))?;
        println!("Configuration OK ({label})");
        return Ok(());
    }
    axial_core::run(wm, options, path.as_deref(), |wm| {
        let (next, _) = load(true)?;
        next.reload(&config, wm)
    })
}

fn string(value: OsString, option: &str) -> Result<String, String> {
    value
        .into_string()
        .map_err(|_| format!("{option} needs a UTF-8 value"))
}

fn parse_size(value: &str) -> Result<[u32; 2], String> {
    let (width, height) = value
        .split_once('x')
        .ok_or_else(|| "expected WIDTHxHEIGHT".to_string())?;
    let dimension = |part: &str| {
        part.parse::<u32>()
            .ok()
            .filter(|&n| n > 0 && n <= i32::MAX as u32)
    };
    match (dimension(width), dimension(height)) {
        (Some(width), Some(height)) => Ok([width, height]),
        _ => Err("dimensions must be positive integers no greater than 2147483647".into()),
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
    use super::parse_size;

    #[test]
    fn parses_positive_fixed_grid_dimensions() {
        assert_eq!(parse_size("128x96").unwrap(), [128, 96]);
        assert_eq!(parse_size("2147483647x1").unwrap(), [i32::MAX as u32, 1]);
        assert!(parse_size("0x1").is_err());
        assert!(parse_size("1x2147483648").is_err());
        assert!(parse_size("1X2").is_err());
    }
}
