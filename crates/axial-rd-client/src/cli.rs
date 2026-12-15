use clap::Parser;
use std::net::{IpAddr, SocketAddr};

/// View and control an Axial viewport in full screen over unencrypted TCP and UDP.
#[derive(Parser)]
#[command(
    version,
    after_help = "\
Examples:
  axial-rd-client
  axial-rd-client workstation --fps 60 --bitrate 12000
  axial-rd-client workstation --resolution 1920x1080
  axial-rd-client [::1]:7410 --stats

Shortcuts:
  Ctrl+Shift+Esc          Disconnect
  Ctrl+Shift+PgUp/PgDown  Adjust bitrate by 1000 kbps

Use only on trusted networks."
)]
pub struct Options {
    /// Open the interactive prompt (automatic with no arguments in a terminal)
    #[arg(short, long)]
    pub interactive: bool,

    /// Server address (default port 7410)
    #[arg(value_name = "HOST[:PORT]", default_value = "127.0.0.1", value_parser = endpoint)]
    pub addr: String,

    /// Target frame rate (1–120)
    #[arg(short, long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..=120))]
    pub fps: u32,

    /// AV1 bitrate (100–100000 kbps, default auto up to 12000)
    #[arg(short, long, value_name = "KBPS", value_parser = clap::value_parser!(u32).range(100..=100000))]
    pub bitrate: Option<u32>,

    /// Keyframe interval (1–600 frames)
    #[arg(short, long, default_value_t = 60, value_parser = clap::value_parser!(u32).range(1..=600))]
    pub gop: u32,

    /// Requested viewport resolution (64–8192 per side, at most 16,777,216 pixels)
    #[arg(long, value_name = "WIDTHxHEIGHT", value_parser = resolution)]
    pub resolution: Option<(u32, u32)>,

    /// Measure client display cadence and disconnect after 1–300 seconds
    #[arg(long, value_name = "SECONDS", conflicts_with = "interactive", value_parser = clap::value_parser!(u32).range(1..=300))]
    pub benchmark: Option<u32>,

    /// Print displayed FPS and frame count every second
    #[arg(short, long)]
    pub stats: bool,
}

pub(super) fn resolution(value: &str) -> Result<(u32, u32), &'static str> {
    let (width, height) = value
        .split_once(['x', 'X'])
        .ok_or("expected WIDTHxHEIGHT, e.g. 1920x1080")?;
    let (width, height) = (width.parse::<u32>().ok(), height.parse::<u32>().ok());
    let (Some(width), Some(height)) = (width, height) else {
        return Err("expected WIDTHxHEIGHT, e.g. 1920x1080");
    };
    if !(64..=8192).contains(&width)
        || !(64..=8192).contains(&height)
        || width % 2 != 0
        || height % 2 != 0
        || u64::from(width) * u64::from(height) > 16_777_216
    {
        return Err("resolution dimensions must be even and 64–8192, with at most 16777216 pixels");
    }
    Ok((width, height))
}

pub(super) fn endpoint(value: &str) -> Result<String, &'static str> {
    if let Ok(ip) = value.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, 7410).to_string());
    }
    let (host, port) = value.rsplit_once(':').unwrap_or((value, "7410"));
    if host.is_empty()
        || host.contains(|c: char| c.is_whitespace() || c.is_control())
        || (host.contains(':') && value.parse::<SocketAddr>().is_err())
        || !matches!(port.parse::<u16>(), Ok(1..))
    {
        return Err("expected HOST or HOST:PORT (1–65535), e.g. workstation:7410 or [::1]:7410");
    }
    Ok(format!("{host}:{port}"))
}
