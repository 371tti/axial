//! Unix control endpoints only establish ownership. Frames use Wayland.
use anyhow::{Context, Result, bail, ensure};
use axial_rd_protocol::{self as rd, Control, Open, Selection};
use nix::sys::socket::{ControlMessageOwned, MsgFlags, recvmsg};
use std::{
    env,
    io::{BufRead, BufReader, IoSliceMut, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufStream};

fn socket(name: &str) -> Result<PathBuf> {
    Ok(
        PathBuf::from(env::var_os("XDG_RUNTIME_DIR").context("missing XDG_RUNTIME_DIR")?)
            .join(format!("axial-{name}.sock")),
    )
}

fn views() -> Result<UnixStream> {
    let stream = UnixStream::connect(socket("views")?).context("run Axial with --capture")?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    Ok(stream)
}

pub fn list() -> Result<Vec<String>> {
    let mut stream = views()?;
    writeln!(stream, "list")?;
    let mut result = String::new();
    BufReader::new(stream).read_line(&mut result)?;
    Ok(result
        .strip_prefix("OK ")
        .context("viewport list unavailable")?
        .split_ascii_whitespace()
        .map(str::to_owned)
        .collect())
}

pub struct View {
    pub name: String,
    pub extent: [u32; 2],
    pub display: UnixStream,
}

impl View {
    pub fn open(target: Selection, owner: &str) -> Result<Self> {
        let mut socket = views()?;
        let name = match target {
            Selection::Create { width, height } => {
                ensure!(
                    width > 0 && height > 0 && width % 2 == 0 && height % 2 == 0,
                    "NV12 requires positive, even dimensions"
                );
                writeln!(socket, "create {owner} {width}x{height}")?;
                owner.to_owned()
            }
            Selection::Share(name) => {
                ensure!(rd::valid_name(&name), "invalid viewport name");
                writeln!(socket, "open {name}")?;
                name
            }
        };
        let mut marker = [0u8];
        let mut iov = [IoSliceMut::new(&mut marker)];
        let mut ancillary = nix::cmsg_space!([i32; 1]);
        let msg = recvmsg::<()>(
            socket.as_raw_fd(),
            &mut iov,
            Some(&mut ancillary),
            MsgFlags::MSG_CMSG_CLOEXEC,
        )?;
        let display = match msg.cmsgs()?.next() {
            Some(ControlMessageOwned::ScmRights(fds)) if fds.len() == 1 => {
                // SCM_RIGHTS transfers a fresh descriptor owned by this process.
                unsafe { UnixStream::from_raw_fd(fds[0]) }
            }
            _ => bail!("viewport was rejected or disappeared"),
        };
        ensure!(marker == [b'F'], "invalid viewport response");
        let mut metadata = String::new();
        BufReader::new(socket).read_line(&mut metadata)?;
        let (w, h) = metadata
            .split_ascii_whitespace()
            .nth(2)
            .and_then(|e| e.split_once('x'))
            .context("invalid viewport dimensions")?;
        let extent = [w.parse()?, h.parse()?];
        ensure!(
            extent.iter().all(|n| n % 2 == 0),
            "NV12 requires even viewport dimensions"
        );
        Ok(Self {
            name,
            extent,
            display,
        })
    }
}

pub struct Seat(BufStream<tokio::net::UnixStream>);
impl Seat {
    pub async fn claim(owner: &str, name: &str) -> Result<Self> {
        let mut seat = Self(BufStream::new(
            tokio::net::UnixStream::connect(socket("pool")?).await?,
        ));
        seat.command(format!("claim {owner}"))
            .await
            .context("no spare seat")?;
        seat.command(format!("attach {name}")).await?;
        Ok(seat)
    }

    async fn command(&mut self, mut cmd: String) -> Result<()> {
        cmd.push('\n');
        self.0.write_all(cmd.as_bytes()).await?;
        self.0.flush().await?;
        let mut reply = String::new();
        ensure!(
            self.0.read_line(&mut reply).await? != 0,
            "seat connection closed"
        );
        ensure!(
            reply.starts_with("OK"),
            "input rejected: {}",
            reply.trim_end()
        );
        Ok(())
    }

    pub async fn input(&mut self, event: Control) -> Result<()> {
        let state = |pressed: bool| if pressed { "down" } else { "up" };
        let cmd = match event {
            Control::Motion { dx, dy } => format!("motion {dx} {dy}"),
            Control::Button { code, pressed } => format!("button {code} {}", state(pressed)),
            Control::Key { code, pressed } => format!("key {code} {}", state(pressed)),
            Control::Wheel { x, y } => format!("scroll {x} {y}"),
            _ => bail!("invalid input"),
        };
        self.command(cmd).await
    }
}

pub async fn open(request: Open) -> Result<(View, Option<Seat>)> {
    use rand_core::RngCore;
    let owner = format!("remote-{:016x}", rand_core::OsRng.next_u64());
    let name = owner.clone();
    let view = tokio::task::spawn_blocking(move || View::open(request.target, &name)).await??;
    let seat = if request.view_only {
        None
    } else {
        Some(Seat::claim(&owner, &view.name).await?)
    };
    Ok((view, seat))
}
