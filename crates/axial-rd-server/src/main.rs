mod account;
mod capture;
mod desktop;

use anyhow::{Context, Result, ensure};
use axial_rd::protocol::{self as rd, Control, Login, Open, Reply, receive, send};
use clap::{Parser, Subcommand};
use quinn::{Connection, Endpoint, SendStream};
use serde::Deserialize;
use std::{
    fs, io,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{sync::Semaphore, time::timeout};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    port: u16,
    fps: u32,
    bitrate: u32,
    max_q_index: u32,
    stats: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            port: rd::PORT,
            fps: 30,
            bitrate: 5_000_000,
            max_q_index: 200,
            stats: false,
        }
    }
}

impl Config {
    fn load(file: Option<&Path>) -> Result<Self> {
        let path = match file {
            Some(path) => path.to_owned(),
            None => account::config_dir()?.join("rd.yaml"),
        };
        let config: Self = match fs::read_to_string(&path) {
            Ok(text) => {
                serde_saphyr::from_str(&text).with_context(|| path.display().to_string())?
            }
            Err(e) if file.is_none() && e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e).with_context(|| path.display().to_string()),
        };
        ensure!(
            config.port != 0,
            "{}: port must be 1..65535",
            path.display()
        );
        config
            .validate_video()
            .with_context(|| path.display().to_string())?;
        Ok(config)
    }

    fn validate_video(&self) -> Result<()> {
        ensure!((1..=240).contains(&self.fps), "fps must be 1..240");
        ensure!(
            (500_000..=500_000_000).contains(&self.bitrate),
            "bitrate must be 500K..500M bits/s"
        );
        ensure!(
            (1..=220).contains(&self.max_q_index),
            "max_q_index must be 1..220"
        );
        Ok(())
    }

    fn session(self, request: &Open) -> Result<Self> {
        let config = Self {
            bitrate: request.bitrate.unwrap_or(self.bitrate),
            fps: request.fps.unwrap_or(self.fps),
            max_q_index: request.max_q_index.unwrap_or(self.max_q_index),
            ..self
        };
        config.validate_video()?;
        Ok(config)
    }
}

struct Server {
    dir: PathBuf,
    auth: Arc<Semaphore>,
    greeter: Option<Semaphore>,
    config: Config,
}

// Give the peer a chance to receive the final error before dropping the connection.
async fn reject(tx: &mut SendStream, message: String) -> Result<()> {
    send(tx, &Reply::Error(message)).await?;
    tx.finish()?;
    let _ = timeout(Duration::from_secs(2), tx.stopped()).await;
    Ok(())
}

impl Server {
    async fn session(&self, connection: Connection) -> Result<()> {
        let (mut tx, mut rx) = timeout(Duration::from_secs(90), connection.accept_bi()).await??;
        let login: Login = timeout(Duration::from_secs(10), receive(&mut rx)).await??;
        let dir = self.dir.clone();
        let permit = self
            .auth
            .clone()
            .try_acquire_owned()
            .context("login rate limit")?;
        let (valid, permit) = tokio::task::spawn_blocking(move || {
            let valid = rd::valid_name(&login.user)
                && login.password.len() <= 1024
                && account::verify(&dir, login)?;
            Ok::<_, anyhow::Error>((valid, permit))
        })
        .await??;
        if !valid {
            tokio::time::sleep(Duration::from_secs(1)).await;
            return reject(&mut tx, "authentication failed".into()).await;
        }
        drop(permit);
        let views = tokio::task::spawn_blocking(desktop::list).await??;
        send(&mut tx, &Reply::Views(views)).await?;
        let request: Option<Open> = timeout(Duration::from_secs(60), receive(&mut rx)).await??;
        let Some(request) = request else {
            return Ok(());
        };
        let open = async {
            let config = self.config.session(&request)?;
            let greeter = desktop::reserve_greeter(self.greeter.as_ref(), &request.target)?;
            let (view, seat) = desktop::open(request).await?;
            Ok::<_, anyhow::Error>((greeter, config, view, seat))
        };
        let (greeter, config, view, mut seat) = match open.await {
            Ok(session) => session,
            Err(e) => return reject(&mut tx, e.to_string()).await,
        };
        let [width, height] = view.extent;
        send(
            &mut tx,
            &Reply::Opened {
                name: view.name.clone(),
                width,
                height,
                bitrate: config.bitrate,
                fps: config.fps,
                max_q_index: config.max_q_index,
            },
        )
        .await?;
        let (video, requests) = tokio::sync::mpsc::channel(4);
        let controls = async {
            loop {
                match receive(&mut rx).await? {
                    Control::Ping(token) => send(&mut tx, &Reply::Pong(token)).await?,
                    Control::Close => return Ok::<_, anyhow::Error>(()),
                    msg @ (Control::Refresh(_) | Control::KeyReady(_)) => {
                        video.try_send(msg).context("video control queue full")?;
                    }
                    Control::Pan { .. } | Control::Zoom { .. } | Control::Home
                        if greeter.is_some() => {}
                    input => {
                        let controller = seat.as_mut().context("read-only connection")?;
                        let text = matches!(input, Control::Text(_));
                        match controller.apply(input).await {
                            Err(e) if text && e.is::<axial_desktop::Rejected>() => {
                                send(&mut tx, &Reply::TextRejected(e.to_string())).await?;
                            }
                            result => result?,
                        }
                    }
                }
            }
        };
        let result = tokio::select! {
            result = controls => return result,
            result = stream(&connection, view, config, requests) => result,
        };
        if let Err(error) = &result {
            reject(&mut tx, format!("{error:#}")).await?;
        }
        result
    }
}

async fn stream(
    conn: &Connection,
    view: desktop::View,
    config: Config,
    mut requests: tokio::sync::mpsc::Receiver<Control>,
) -> Result<()> {
    let (mut capture, mut encoder) =
        tokio::task::spawn_blocking(move || capture::open(view)).await??;
    let mut sender = rd::video::Sender::new(conn.datagram_send_buffer_space(), config.bitrate);
    let mut id = 0;
    let mut pending_key = None;
    let mut since_key = 0;
    let mut report = std::time::Instant::now();
    let mut sent = 0;
    let mut prev = conn.stats();
    let mut frame = Vec::new();
    let interval = Duration::from_secs_f64(1. / config.fps as f64);
    let mut deadline = tokio::time::Instant::now();
    loop {
        let delay = tokio::time::sleep_until(deadline);
        let next = async {
            delay.await;
            capture.next().await
        };
        tokio::pin!(next);
        // One early retry repairs a lost reference without waiting for the
        // viewer's one-second idle refresh. Subsequent refreshes can change MTU.
        let mut retry_key = pending_key.is_some();
        let retry_at =
            tokio::time::Instant::now() + (conn.rtt() * 4).max(Duration::from_millis(100));
        loop {
            tokio::select! {
                result = &mut next, if pending_key.is_none() => { result?; break; }
                _ = tokio::time::sleep_until(retry_at), if retry_key && pending_key.is_some() => {
                    retry_key = false;
                    sender.transmit(conn, id, &frame).await?;
                }
                Some(request) = requests.recv() => match request {
                    Control::KeyReady(ready) if pending_key.is_some_and(|first| (first..=id).contains(&ready)) => {
                        pending_key = None;
                    }
                    Control::Refresh(last) if last < id => {
                        id += 1;
                        sender.transmit(conn, id, &frame).await?;
                    }
                    _ => {}
                }
            }
        }
        // Only keys become references. A dropped prediction never breaks the next one.
        let key = since_key == 0;
        since_key = (since_key + 1) % 120;
        let start = tokio::time::Instant::now();
        let bitrate = sender.bitrate;
        (encoder, frame) = tokio::task::spawn_blocking(move || {
            let data = encoder.frame(key, bitrate, config.fps, config.max_q_index)?;
            Ok::<_, anyhow::Error>((encoder, data))
        })
        .await??;
        id += 1;
        if key {
            // Do not let the latest-frame mailbox overwrite an undecoded reference.
            pending_key = Some(id);
        }
        sent += u64::from(sender.transmit(conn, id, &frame).await?);
        if config.stats && report.elapsed() >= Duration::from_secs(1) {
            use nix::sys::{
                resource::{UsageWho, getrusage},
                time::TimeValLike,
            };
            let cpu = getrusage(UsageWho::RUSAGE_SELF)?;
            let stats = conn.stats();
            let elapsed = report.elapsed().as_secs_f64();
            let queued = sender.queued;
            eprintln!(
                "RD {}  {:.1} fps  target={:.2} Mbps  UDP={:.2} Mbps  lost={}  dropped={}  queue={} B (~{:.1} ms)  RTT={:.1} ms  server CPU={} ms",
                conn.remote_address(),
                sent as f64 / elapsed,
                sender.bitrate as f64 / 1e6,
                (stats.udp_tx.bytes - prev.udp_tx.bytes) as f64 * 8e-6 / elapsed,
                stats.path.lost_packets - prev.path.lost_packets,
                sender.dropped,
                queued,
                queued as f64 * 8000. / sender.bitrate as f64,
                conn.rtt().as_secs_f64() * 1000.,
                (cpu.user_time() + cpu.system_time()).num_milliseconds()
            );
            prev = stats;
            report = std::time::Instant::now();
            sent = 0;
        }
        // At the quality limit, spend more time per frame instead of degrading detail.
        let budget = |rate: u32| Duration::from_secs_f64(frame.len() as f64 * 8. / rate as f64);
        // A temporarily reduced target must not postpone the next recovery
        // check by seconds. Always respect the configured session limit.
        let adaptive = budget(bitrate).min(Duration::from_millis(250));
        deadline = start + interval.max(budget(config.bitrate)).max(adaptive);
    }
}

#[derive(Parser)]
#[command(
    version,
    about = "Serve the current Axial session over QUIC",
    args_conflicts_with_subcommands = true
)]
struct Args {
    #[command(subcommand)]
    operation: Option<Operation>,
    /// Listen address (default: 127.0.0.1). Use 0.0.0.0 for all IPv4 interfaces
    #[arg(value_name = "IP", conflicts_with = "check_config")]
    address: Option<IpAddr>,
    /// Share the login screen with one authenticated viewer at a time
    #[arg(long, conflicts_with = "check_config")]
    greeter: bool,
    /// Override rd.yaml without moving credentials or keys
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Validate server settings without connecting to Axial or opening a port
    #[arg(long)]
    check_config: bool,
    /// Print the annotated default YAML
    #[arg(long, exclusive = true)]
    print_config: bool,
}

#[derive(Subcommand)]
enum Operation {
    /// Register the account or change its password
    Passwd { user: String },
}

const EXAMPLE: &str = include_str!("../../../rd.yaml");

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if let Some(Operation::Passwd { user }) = args.operation {
        return account::passwd(&account::private_dir()?, &user);
    }
    if args.print_config {
        print!("{EXAMPLE}");
        return Ok(());
    }
    let config = Config::load(args.config.as_deref())?;
    if args.check_config {
        println!("RD configuration OK");
        return Ok(());
    }
    let address = args
        .address
        .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    let dir = account::private_dir()?;
    ensure!(
        dir.join("account").try_exists()?,
        "first run axial-rd-server passwd USER"
    );
    desktop::list()?;
    axial_rd::Encoder::check()?;
    let endpoint = Endpoint::server(account::tls(&dir)?, (address, config.port).into())?;
    println!("Axial RD listening on {}", endpoint.local_addr()?);
    let server = Arc::new(Server {
        dir,
        auth: Arc::new(Semaphore::new(2)),
        greeter: args.greeter.then(|| Semaphore::new(1)),
        config,
    });
    while let Some(incoming) = endpoint.accept().await {
        let server = server.clone();
        tokio::spawn(async move {
            let peer = incoming.remote_address();
            let result = async { server.session(incoming.await?).await }.await;
            if let Err(e) = result {
                eprintln!("RD {peer}: {e:#}");
            }
        });
    }
    Ok(())
}

#[test]
fn documented_rd_defaults_match_the_server() {
    let config: Config =
        serde_saphyr::from_str(EXAMPLE).expect("bundled RD configuration must parse");
    assert_eq!(config, Config::default());
}
