//! Unix control endpoints only establish ownership. Frames use Wayland.
pub mod capture;

use anyhow::{Context, Result, bail, ensure};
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

pub fn owner(prefix: &str) -> String {
    use rand_core::RngCore;
    format!("{prefix}-{:016x}", rand_core::OsRng.next_u64())
}

pub struct View {
    id: usize,
    generation: u64,
    pub name: String,
    pub extent: [u32; 2],
    display: UnixStream,
}

impl View {
    pub fn open(name: String, create: Option<[u32; 2]>) -> Result<Self> {
        ensure!(
            !name.is_empty()
                && name.len() <= 32
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
            "invalid viewport name"
        );
        let mut socket = views()?;
        if let Some([width, height]) = create {
            writeln!(socket, "create {name} {width}x{height}")?;
        } else {
            writeln!(socket, "open {name}")?;
        }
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
        ensure!(marker == *b"F", "invalid viewport response");
        let mut metadata = String::new();
        BufReader::new(socket).read_line(&mut metadata)?;
        let mut fields = metadata.split_ascii_whitespace();
        let id = fields.next().context("missing viewport ID")?.parse()?;
        let (w, h) = fields
            .nth(1)
            .and_then(|size| size.split_once('x'))
            .context("missing viewport size")?;
        let generation = fields
            .next()
            .context("missing capture generation")?
            .parse()?;
        Ok(Self {
            id,
            generation,
            name,
            extent: [w.parse()?, h.parse()?],
            display,
        })
    }
}

#[derive(Clone, Copy)]
pub enum Input {
    Move(u32, u32),
    Motion(f64, f64),
    Key(u32, bool),
    Button(u16, bool),
    Scroll(i16, i16),
}

pub struct Seat {
    stream: BufStream<tokio::net::UnixStream>,
    target: String,
}

impl Seat {
    pub async fn claim(owner: &str, view: &View) -> Result<Self> {
        ensure!(!owner.chars().any(char::is_whitespace), "invalid seat name");
        let mut seat = Self {
            stream: BufStream::new(
                tokio::net::UnixStream::connect(socket("pool")?)
                    .await
                    .context("no spare seat socket")?,
            ),
            target: format!("target {} {}", view.id, view.generation),
        };
        seat.command(format!("claim {owner}"))
            .await
            .context("no spare seat")?;
        seat.command(format!("{} attach {}", seat.target, view.name))
            .await?;
        Ok(seat)
    }

    async fn command(&mut self, mut cmd: String) -> Result<()> {
        cmd.push('\n');
        self.stream.write_all(cmd.as_bytes()).await?;
        self.stream.flush().await?;
        let mut reply = String::new();
        ensure!(
            self.stream.read_line(&mut reply).await? != 0,
            "seat connection closed"
        );
        ensure!(
            reply.starts_with("OK"),
            "input rejected: {}",
            reply.trim_end()
        );
        Ok(())
    }

    pub async fn input(&mut self, event: Input) -> Result<()> {
        let state = |pressed: bool| if pressed { "down" } else { "up" };
        let cmd = match event {
            Input::Motion(dx, dy) => format!("motion {dx} {dy}"),
            Input::Move(x, y) => format!("move {x} {y}"),
            Input::Button(code, pressed) => format!("button {code} {}", state(pressed)),
            Input::Key(code, pressed) => format!("key {code} {}", state(pressed)),
            Input::Scroll(x, y) => format!("scroll {x} {y}"),
        };
        self.command(format!("{} {cmd}", self.target)).await
    }
}
