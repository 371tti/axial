//! greetd owns authentication and starts a fresh session under the selected UID.
use std::{
    env,
    ffi::OsString,
    fs,
    net::IpAddr,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::PathBuf,
};

use axial_config::{Config, Ime, KeyboardConfig, Length};
use clap::Args;

use crate::{
    Result, config,
    output::OutputConfig,
    runtime::{self, Options},
};

#[derive(Args)]
pub(super) struct Greeter {
    /// Listen for authenticated RD connections to the login screen (disabled by default)
    #[arg(long, value_name = "IP")]
    rd: Option<IpAddr>,
    /// XKB keyboard layout for the login screen
    #[arg(long, default_value = "jp")]
    layout: String,
    /// XKB keyboard model
    #[arg(long, default_value = "jp106")]
    model: String,
    /// Select a DRM connector instead of automatic output discovery
    #[arg(long, conflicts_with = "headless")]
    output: Option<String>,
    /// Require this Vulkan GPU
    #[arg(long)]
    gpu: Option<PathBuf>,
    /// Host the login screen on a virtual display
    #[arg(long, value_name = "WIDTHxHEIGHT", value_parser = crate::parse_size)]
    headless: Option<[u32; 2]>,
    /// Foreground greeter command, including its arguments
    #[arg(last = true, required = true, value_name = "COMMAND")]
    command: Vec<OsString>,
}

impl Greeter {
    pub fn run(self) -> Result<()> {
        let uid = nix::unistd::geteuid();
        if uid.is_root() {
            return Err("run the greeter as a dedicated unprivileged user".into());
        }
        let socket = env::var_os("GREETD_SOCK").ok_or("greetd must supply GREETD_SOCK")?;
        if !fs::metadata(&socket)
            .map_err(|e| format!("GREETD_SOCK: {e}"))?
            .file_type()
            .is_socket()
        {
            return Err("GREETD_SOCK must point to the greetd Unix socket".into());
        }
        let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or("missing XDG_RUNTIME_DIR")?;
        let dir = fs::symlink_metadata(runtime)?;
        if !dir.is_dir() || dir.uid() != uid.as_raw() || dir.mode() & 0o077 != 0 {
            return Err("the greeter needs a private XDG_RUNTIME_DIR owned by its user".into());
        }

        // Never load the desktop's config, command bindings, shaders or session helpers.
        let config = Config {
            keyboard: KeyboardConfig {
                layout: self.layout,
                model: self.model,
                ..Default::default()
            },
            gpu: self.gpu,
            ime: Ime::Inherit,
            initial_size: [Length::Vw(100), Length::Vh(100)],
            capture: self.rd.is_some(),
            rd_server: self.rd,
            mcp: false,
            preallocated_seats: 0,
            ..Default::default()
        };
        let mut options = Options {
            greeter: true,
            command: self.command,
            output: self.output.map(OutputConfig::new),
            headless: self.headless,
            ..Default::default()
        };
        let candidate = config::apply(config, &mut options)?;
        crate::check_keymap(&options.keyboard)?;
        options.shaders = candidate.shaders;
        runtime::run(candidate.wm, options, None, |_, _| {
            unreachable!("greeter configuration is fixed")
        })
    }
}
