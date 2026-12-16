mod account;
mod desktop;

use anyhow::{Context, Result, bail, ensure};
use axial_rd_protocol::{self as rd, Control, Login, Open, Reply, receive, send};
use quinn::{Connection, Endpoint};
use serde::Deserialize;
use std::{env, fs, io, net::IpAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::{sync::Semaphore, time::timeout};

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    port: u16,
    fps: u32,
    bitrate: u32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            port: rd::PORT,
            fps: 60,
            bitrate: 12_000_000,
        }
    }
}

impl Config {
    fn load() -> Result<Self> {
        let path = account::config_dir()?.join("rd.yaml");
        let config: Self = match fs::read_to_string(path) {
            Ok(text) => serde_saphyr::from_str(&text)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.into()),
        };
        ensure!(
            config.port != 0
                && (1..=240).contains(&config.fps)
                && (500_000..=500_000_000).contains(&config.bitrate),
            "invalid port, fps or bitrate in rd.yaml"
        );
        Ok(config)
    }
}

struct Server {
    dir: PathBuf,
    auth: Arc<Semaphore>,
    config: Config,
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
            send(&mut tx, &Reply::Error("authentication failed".into())).await?;
            tx.finish()?;
            let _ = timeout(Duration::from_secs(2), tx.stopped()).await;
            return Ok(());
        }
        drop(permit);
        let views = tokio::task::spawn_blocking(desktop::list).await??;
        send(&mut tx, &Reply::Views(views)).await?;
        let request: Option<Open> = timeout(Duration::from_secs(60), receive(&mut rx)).await??;
        let Some(request) = request else {
            return Ok(());
        };
        let (view, mut seat) = match desktop::open(request).await {
            Ok(pair) => pair,
            Err(e) => {
                send(&mut tx, &Reply::Error(e.to_string())).await?;
                tx.finish()?;
                let _ = timeout(Duration::from_secs(2), tx.stopped()).await;
                return Ok(());
            }
        };
        let [width, height] = view.extent;
        send(
            &mut tx,
            &Reply::Opened {
                name: view.name.clone(),
                width,
                height,
            },
        )
        .await?;
        let _video = (&self.config, &view.display);
        loop {
            match receive(&mut rx).await? {
                Control::Ping(token) => send(&mut tx, &Reply::Pong(token)).await?,
                Control::Close => return Ok(()),
                Control::Refresh => {}
                input => {
                    seat.as_mut()
                        .context("read-only connection")?
                        .input(input)
                        .await?
                }
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let address: IpAddr = match args.as_slice() {
        [cmd, user] if cmd == "passwd" => return account::passwd(&account::private_dir()?, user),
        [host] if host == "--help" || host == "-h" => {
            println!("axial-rd-server [IP]\naxial-rd-server passwd USER");
            return Ok(());
        }
        [] => "127.0.0.1".parse()?,
        [host] => host.parse().context("expected a bind IP address")?,
        _ => bail!("usage: axial-rd-server [IP] | passwd USER"),
    };
    let dir = account::private_dir()?;
    ensure!(
        dir.join("account").try_exists()?,
        "first run axial-rd-server passwd USER"
    );
    let config = Config::load()?;
    desktop::list()?;
    let endpoint = Endpoint::server(account::tls(&dir)?, (address, config.port).into())?;
    println!("Axial RD listening on {}", endpoint.local_addr()?);
    let server = Arc::new(Server {
        dir,
        auth: Arc::new(Semaphore::new(2)),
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
