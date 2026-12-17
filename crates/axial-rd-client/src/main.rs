#[cfg_attr(windows, path = "grab/windows.rs")]
#[cfg_attr(target_os = "linux", path = "grab/linux.rs")]
mod grab;
mod input;
#[cfg(any(windows, test))]
#[path = "grab/scancode.rs"]
mod scancode;
mod trust;
mod viewer;

use anyhow::{Context, Result, bail, ensure};
use axial_rd_protocol::{self as rd, Control, Login, Open, Reply, Selection, receive, send};
use clap::Parser;
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::{net::lookup_host, time::timeout};

#[derive(Parser)]
#[command(
    about = "Connect to an Axial session",
    version,
    after_help = "Ctrl+Alt+Esc releases input in fullscreen."
)]
struct Args {
    /// RD account and server, e.g. alice@192.168.1.10
    #[arg(value_name = "USER@HOST")]
    target: String,
    /// Server UDP port
    #[arg(short,long,default_value_t=rd::PORT,value_parser = clap::value_parser!(u16).range(1..))]
    port: u16,
    /// Remove this host's saved key without connecting
    #[arg(long, conflicts_with = "list")]
    forget: bool,
    /// List accessible viewports and exit
    #[arg(short, long)]
    list: bool,
    /// Share the selected camera instead of creating a new viewport
    #[arg(short, long, conflicts_with_all = ["list","forget","size"], help_heading="Viewport")]
    viewport: Option<String>,
    /// Pixel dimensions of the new viewport (default: local display size, 1920x1080 for headless --probe)
    #[arg(short,long,value_name="WIDTHxHEIGHT",value_parser=parse_size, conflicts_with_all = ["list","forget"], help_heading="Viewport")]
    size: Option<[u32; 2]>,
    /// Video target ceiling in bits/s, e.g. 50M or 8000K (500K..500M)
    #[arg(long, value_parser = parse_bitrate, conflicts_with_all = ["list", "forget"], help_heading="Video")]
    bitrate: Option<u32>,
    /// Maximum frames per second (1..240)
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=240), conflicts_with_all = ["list", "forget"], help_heading="Video")]
    fps: Option<u32>,
    /// AV1 quantizer ceiling (1..220). Lower values preserve detail but need bandwidth
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=220), conflicts_with_all = ["list", "forget"], help_heading="Video")]
    max_q_index: Option<u32>,
    /// Connect without reserving a keyboard or pointer
    #[arg(long, conflicts_with_all = ["list", "forget"], help_heading="Viewport")]
    view_only: bool,
    /// Report UDP and completed AV1 rates, incomplete frames, Q-index, RTT and input timing
    #[arg(long, conflicts_with_all = ["probe","list","forget"])]
    stats: bool,
    /// Check login, control RTT and GPU decoding of the first frame, then exit
    #[arg(long, conflicts_with_all = ["list", "forget"])]
    probe: bool,
}

fn parse_bitrate(text: &str) -> Result<u32, &'static str> {
    let (number, scale) = match text.as_bytes().last() {
        Some(b'k' | b'K') => (&text[..text.len() - 1], 1_000),
        Some(b'm' | b'M') => (&text[..text.len() - 1], 1_000_000),
        _ => (text, 1),
    };
    number
        .parse::<u32>()
        .ok()
        .and_then(|n| n.checked_mul(scale))
        .filter(|n| (500_000..=500_000_000).contains(n))
        .ok_or("expected 500K..500M bits/s, e.g. 50M")
}

fn parse_size(text: &str) -> Result<[u32; 2], String> {
    let (w, h) = text.split_once('x').ok_or("expected WIDTHxHEIGHT")?;
    let dim = |s: &str| {
        s.parse::<u32>()
            .ok()
            .filter(|&d| d > 0 && d % 2 == 0)
            .ok_or("expected positive even dimensions")
    };
    Ok([dim(w)?, dim(h)?])
}

async fn connect(host: &str, port: u16) -> Result<(quinn::Endpoint, quinn::Connection)> {
    let mut last = None;
    for addr in lookup_host((host, port)).await? {
        let bind: SocketAddr = if addr.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        }
        .parse()?;
        let mut endpoint = quinn::Endpoint::client(bind)?;
        endpoint.set_default_client_config(trust::tls()?);
        match timeout(
            Duration::from_secs(8),
            endpoint.connect(addr, rd::TLS_NAME)?,
        )
        .await
        {
            Ok(Ok(connection)) => return Ok((endpoint, connection)),
            Ok(Err(e)) => last = Some(format!("{addr}: {e}")),
            Err(_) => last = Some(format!("no response from {addr} over UDP")),
        }
    }
    bail!(
        "{}",
        last.unwrap_or_else(|| format!("no address for {host}"))
    )
}

async fn reply(rx: &mut quinn::RecvStream) -> Result<Reply> {
    match timeout(Duration::from_secs(15), receive(rx)).await?? {
        Reply::Error(e) => bail!("server: {e}"),
        other => Ok(other),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let (user, host) = args.target.split_once('@').context("expected USER@HOST")?;
    ensure!(rd::valid_name(user), "invalid username");
    ensure!(!host.is_empty(), "expected USER@HOST");
    let key = trust::HostKey::new(host, args.port)?;
    if args.forget {
        return key.forget();
    }
    if !args.list {
        axial_rd_video::Decoder::check()?;
    }
    let (endpoint, connection) = connect(host, args.port).await?;
    key.verify(&connection)?;
    let password = rpassword::prompt_password(format!("{} password: ", args.target))?;
    let (mut tx, mut rx) = connection.open_bi().await?;
    send(
        &mut tx,
        &Login {
            user: user.into(),
            password,
        },
    )
    .await?;
    let Reply::Views(views) = reply(&mut rx).await? else {
        bail!("unexpected login response")
    };
    if args.list {
        send(&mut tx, &Option::<Open>::None).await?;
        for name in views {
            println!("{name}");
        }
    } else {
        let mut display = None;
        let target = if let Some(name) = args.viewport {
            ensure!(
                views.contains(&name),
                "unknown viewport {name}. Available: {}",
                views.join(", ")
            );
            Selection::Share(name)
        } else {
            let [width, height] = match args.size {
                Some(size) => size,
                None if args.probe => [1920, 1080],
                None => display.insert(viewer::Display::detect()?).size()?,
            };
            Selection::Create { width, height }
        };
        send(
            &mut tx,
            &Some(Open {
                target,
                view_only: args.view_only,
                bitrate: args.bitrate,
                fps: args.fps,
                max_q_index: args.max_q_index,
            }),
        )
        .await?;
        let Reply::Opened {
            name,
            width,
            height,
            bitrate,
            fps,
            max_q_index,
        } = reply(&mut rx).await?
        else {
            bail!("unexpected open response")
        };
        println!(
            "{name}  {width}×{height}  {}",
            if args.view_only {
                "view only"
            } else {
                "interactive"
            }
        );
        println!(
            "AV1  target ceiling {} Mbps  up to {fps} fps  Q-index ≤ {max_q_index}",
            bitrate as f64 / 1_000_000.
        );
        if args.probe {
            let start = Instant::now();
            send(&mut tx, &Control::Ping(0)).await?;
            let Reply::Pong(0) = reply(&mut rx).await? else {
                bail!("unexpected probe response")
            };
            println!(
                "Control RTT  {:.2} ms",
                start.elapsed().as_secs_f64() * 1000.
            );
            let mut video = rd::video::Receiver::default();
            let first=timeout(Duration::from_secs(8),async{
                let status=reply(&mut rx);
                tokio::pin!(status);
                let mut retry=tokio::time::interval(Duration::from_secs(1));
                retry.tick().await;
                loop{
                    tokio::select!{
                        _=retry.tick()=>send(&mut tx,&Control::Refresh(0)).await?,
                        msg=&mut status=>bail!("unexpected message: {:?}",msg?),
                        data=connection.read_datagram()=>{
                            retry.reset();
                            if let Some((_,unit))=video.push(&data?)?{return Ok::<_,anyhow::Error>(unit)}
                        }
                    }
                }
            }).await.context("no complete video frame")??;
            axial_rd_video::Decoder::probe([width, height], &first)?;
            println!(
                "AV1  {} bytes  GPU decode + conversion complete",
                first.len()
            );
        } else {
            tx = viewer::run(
                display,
                connection.clone(),
                tx,
                rx,
                [width, height],
                !args.view_only,
                args.stats,
            )
            .await?;
        }
        send(&mut tx, &Control::Close).await?;
    }
    tx.finish()?;
    let _ = timeout(Duration::from_secs(1), tx.stopped()).await;
    connection.close(0u32.into(), b"done");
    endpoint.wait_idle().await;
    Ok(())
}
