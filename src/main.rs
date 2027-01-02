mod config;
mod desktop;
mod diagnostics;
mod draw;
mod greeter;
mod input;
mod output;
mod runtime;
mod stats;

use std::{env, error::Error, ffi::OsString, path::PathBuf, process::ExitCode, time::Duration};

use axial_config::{Config, wmc};
use axial_wl::check_keymap;
use clap::{Parser, Subcommand};
use desktop::Snapshot;
use output::{OutputConfig, display_choices, list_gpus, probe};
use runtime::Options;

type WindowSnapshot = axial_wm::WindowSnapshot<Snapshot>;
type Layout = axial_wm::Layout<Snapshot>;
type LayoutItem = axial_wm::LayoutItem<Snapshot>;
type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

#[derive(Parser)]
#[command(group = clap::ArgGroup::new("session").multiple(true), version = diagnostics::version(), about = "Start an Axial Wayland session", args_conflicts_with_subcommands = true,
    after_help = "Home+Enter opens a terminal by default. Ctrl+Alt+F1..F12 switches VT. Ctrl+Alt+Esc exits.")]
struct Args {
    #[command(subcommand)]
    operation: Option<Operation>,
    /// Override config.yaml for this session
    #[arg(long, value_name = "FILE", conflicts_with = "probe")]
    config: Option<PathBuf>,
    /// Validate the configuration without opening a display
    #[arg(long, conflicts_with_all = ["probe", "session", "output", "hz"])]
    check_config: bool,
    /// Print the annotated default YAML
    #[arg(long, exclusive = true)]
    print_config: bool,
    /// Override the WM modifier (AXIAL_MOD)
    #[arg(long = "mod", value_name = "KEY", conflicts_with = "probe")]
    modifier: Option<String>,
    /// Override the snap grid (AXIAL_GRID)
    #[arg(long, value_name = "WIDTHxHEIGHT", value_parser = parse_size, conflicts_with = "probe")]
    grid: Option<[u32; 2]>,

    /// Check DRM framebuffer allocation without changing the display
    #[arg(
        long,
        value_name = "DEVICE",
        conflicts_with = "session",
        help_heading = "Display"
    )]
    probe: Option<PathBuf>,
    /// Select the main connector, e.g. DP-1 or card2-DP-1 (default: automatic layout)
    #[arg(
        long,
        value_name = "NAME",
        conflicts_with = "headless",
        help_heading = "Display"
    )]
    output: Option<String>,
    /// Add a connector at a World origin (repeatable)
    #[arg(long, value_names = ["NAME", "HZ", "X", "Y"], num_args = 4, allow_negative_numbers = true,
        group = "session", conflicts_with = "headless", help_heading = "Display")]
    secondary: Vec<String>,
    /// Run offscreen without a TTY (default 60 Hz)
    #[arg(long, value_name = "WIDTHxHEIGHT", value_parser = parse_size, group = "session", help_heading = "Display")]
    headless: Option<[u32; 2]>,
    /// Require this Vulkan GPU (DRM card or render node)
    #[arg(
        long,
        value_name = "NODE",
        conflicts_with = "check_config",
        help_heading = "Display"
    )]
    gpu: Option<PathBuf>,
    /// List Vulkan render candidates and connected DRM outputs without modesetting
    #[arg(long, exclusive = true, help_heading = "Display")]
    list_gpus: bool,
    #[arg(long, hide = true, exclusive = true)]
    display_choices: bool,
    /// Refresh rate of the primary output
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..), help_heading = "Display")]
    hz: Option<u32>,

    /// Enable local capture sockets
    #[arg(long, conflicts_with_all = ["no_capture", "probe"], help_heading = "Access")]
    capture: bool,
    /// Disable local capture sockets
    #[arg(long, conflicts_with = "probe", help_heading = "Access")]
    no_capture: bool,
    /// Enable Wayland capture for grim and xdg-desktop-portal-wlr
    #[arg(long, group = "session", help_heading = "Access")]
    screencopy: bool,
    /// Create a named Seat and Viewport (repeatable). seat0 input requires --headless
    #[arg(long, value_name = "NAME", group = "session", help_heading = "Access")]
    agent: Vec<String>,

    /// Overlay per-Viewport timing and redraw counters
    #[arg(
        long,
        conflicts_with = "stats_csv",
        group = "session",
        help_heading = "Diagnostics"
    )]
    stats: bool,
    /// Write wakeups, frame timings and PageFlip events to a new CSV file
    #[arg(
        long,
        value_name = "FILE",
        group = "session",
        help_heading = "Diagnostics"
    )]
    stats_csv: Option<PathBuf>,
    /// Exit after this many seconds
    #[arg(long, value_name = "SECONDS", value_parser = clap::value_parser!(u32).range(1..), group = "session", help_heading = "Diagnostics")]
    duration: Option<u32>,
    /// Launch a Wayland client and exit when it finishes
    #[arg(last = true, group = "session", value_name = "COMMAND")]
    command: Vec<OsString>,
}

#[derive(Subcommand)]
enum Operation {
    /// Show local diagnostics to review before sharing a bug report
    Report {
        /// Save to a new, private text file instead of stdout
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    /// Host a foreground login screen as greetd's unprivileged default session
    Greeter(greeter::GreeterArgs),
    /// About Axial and the project
    Info {
        #[arg(long, value_name = "FILE")]
        config: Option<PathBuf>,
    },
    /// Edit appearance, motion, viewport and keyboard settings
    Settings {
        #[arg(long, value_name = "FILE")]
        config: Option<PathBuf>,
    },
    /// Inspect the WMC command panel settings
    #[command(arg_required_else_help = true)]
    Wmc {
        /// Validate wmc.yaml and its palette without launching the panel
        #[arg(long, required_unless_present = "print_config")]
        check_config: bool,
        /// Print the annotated default YAML
        #[arg(long, exclusive = true)]
        print_config: bool,
        /// Override wmc.yaml
        #[arg(long, value_name = "FILE")]
        config: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("axial: {e}");
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<()> {
    let args = Args::parse();
    match args.operation {
        Some(Operation::Report { output }) => return diagnostics::report(output.as_deref()),
        Some(Operation::Greeter(greeter)) => return greeter.run(),
        Some(Operation::Info { .. } | Operation::Settings { .. }) => {
            use std::os::unix::process::CommandExt;
            let ui = env::current_exe()?.with_file_name("axial-ui");
            let error = std::process::Command::new(&ui)
                .args(env::args_os().skip(1))
                .exec();
            return Err(format!("{}: {error}", ui.display()).into());
        }
        Some(Operation::Wmc {
            print_config,
            config,
            ..
        }) => {
            if print_config {
                print!("{}", wmc::EXAMPLE);
            } else {
                wmc::Config::load(config.as_deref())?;
                println!("WMC configuration OK");
            }
            return Ok(());
        }
        None => {}
    }
    if args.print_config {
        print!("{}", axial_config::EXAMPLE);
        return Ok(());
    }
    if args.display_choices {
        serde_json::to_writer(std::io::stdout().lock(), &display_choices())?;
        return Ok(());
    }
    if args.list_gpus {
        return list_gpus();
    }
    if let Some(path) = args.probe {
        return probe(&path, args.gpu.as_deref(), args.output.as_deref(), args.hz);
    }

    let mut options = Options {
        headless: args.headless,
        gpu: args.gpu,
        hz: args.hz,
        output: args.output.map(OutputConfig::new),
        agents: args.agent,
        stats: args.stats,
        stats_csv: args.stats_csv,
        screencopy: args.screencopy,
        duration: args.duration.map(|n| Duration::from_secs(n.into())),
        command: args.command,
        ..Default::default()
    };
    for [name, hz, x, y] in args.secondary.as_chunks::<4>().0 {
        let hz = hz
            .parse::<std::num::NonZeroU32>()
            .map_err(|_| "--secondary needs a positive refresh rate")?;
        let coordinate = |s: &String| {
            s.parse()
                .map_err(|_| "--secondary expects integer World coordinates")
        };
        options.secondary.push(OutputConfig {
            hz: Some(hz),
            origin: Some([coordinate(x)?, coordinate(y)?]),
            ..OutputConfig::new(name.clone())
        });
    }
    let explicit = args.config.is_some();
    let path = args.config.or_else(axial_config::user_path);
    let grid = match args.grid {
        Some(size) => Some(size),
        None => environment("AXIAL_GRID")?
            .as_deref()
            .map(parse_size)
            .transpose()?,
    };
    let mod_key = match args.modifier {
        Some(key) => Some(key),
        None => environment("AXIAL_MOD")?,
    };
    let load = |required| -> Result<_> {
        let (mut config, label) = Config::load(path.as_deref(), required)?;
        if args.capture || args.no_capture {
            config.capture = args.capture;
        }
        if let Some(size) = grid {
            config.grid = size;
        }
        if let Some(key) = &mod_key {
            config.shortcuts.modifier.clone_from(key);
        }
        Ok((config, label))
    };
    if !args.check_config {
        diagnostics::install_panic_hook(options.headless.is_some());
    }
    // YAML and shader diagnostics can include arbitrary source lines. Keep them on stderr.
    let config_failed = || {
        if !args.check_config {
            diagnostics::session_error(
                "Configuration failed. Run axial --check-config for details.",
            );
        }
    };
    let (mut config, label) = load(explicit).inspect_err(|_| config_failed())?;
    let use_saved_outputs = options.use_saved_outputs();
    let config::Candidate { mut wm, shaders } = config::apply(&config, &mut options)
        .inspect_err(|_| config_failed())
        .map_err(|e| format!("{label}: {e}"))?;
    if args.check_config {
        check_keymap(&options.keyboard).map_err(|e| format!("{label}: {e}"))?;
        println!("Configuration OK ({label})");
        return Ok(());
    }
    match wmc::Config::load(None).map(|c| c.style) {
        Ok(style) => wm.ui_style = style,
        Err(e) => eprintln!("axial: keeping current label style: {e}"),
    }
    options.shaders = shaders;
    runtime::run(
        wm,
        options,
        runtime::Startup::Desktop {
            path: path.as_deref(),
            reload: &mut |wm, live| {
                let (next, _) = load(explicit)?;
                let (mut effective, candidate, mut report) =
                    config::prepare(&config, next, live.shaders, use_saved_outputs)?;
                if effective.physical_seats != config.physical_seats
                    && !live.plan_physical_seats(&effective.physical_seats)?
                {
                    effective.physical_seats.clone_from(&config.physical_seats);
                    report.changed.retain(|&key| key != "physical_seats");
                    report.restart.push("physical_seats");
                }
                if !report.changed.is_empty() {
                    live.install(&config.keyboard, &effective.keyboard, candidate.shaders)?;
                    wm.reconfigure(candidate.wm);
                    config = effective;
                }
                report.warning = match wmc::Config::load(None).map(|c| c.style) {
                    Ok(style) => {
                        if style != wm.ui_style {
                            report.changed.push("wmc.yaml (labels)");
                            wm.ui_style = style;
                        }
                        None
                    }
                    Err(e) => Some(format!("Keeping current label style: {e}")),
                };
                Ok(report)
            },
        },
    )
    .inspect_err(|error| diagnostics::session_error(error))
}

fn environment(name: &str) -> Result<Option<String>, String> {
    env::var_os(name)
        .map(|v| v.into_string().map_err(|_| format!("{name} must be UTF-8")))
        .transpose()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_flags_do_not_leak_into_other_modes_or_the_child_command() {
        let args = Args::try_parse_from([
            "axial",
            "--secondary",
            "DP-1",
            "60",
            "-120",
            "0",
            "--duration",
            "5",
            "--",
            "app",
            "--config",
            "other",
        ])
        .expect("session options and child arguments should parse");
        assert_eq!(args.secondary, ["DP-1", "60", "-120", "0"]);
        assert_eq!(args.command, ["app", "--config", "other"]);
        assert!(Args::try_parse_from(["axial", "--probe", "card", "--agent", "alice"]).is_err());
        assert!(Args::try_parse_from(["axial", "--check-config", "--", "app"]).is_err());
    }

    #[test]
    fn parses_positive_fixed_grid_dimensions() {
        assert_eq!(
            parse_size("128x96").expect("valid grid dimensions"),
            [128, 96]
        );
        assert_eq!(
            parse_size("2147483647x1").expect("maximum grid width is valid"),
            [i32::MAX as u32, 1]
        );
        assert!(parse_size("0x1").is_err());
        assert!(parse_size("1x2147483648").is_err());
        assert!(parse_size("1X2").is_err());
    }
}
