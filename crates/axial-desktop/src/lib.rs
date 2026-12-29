//! Unix control endpoints only establish ownership. Frames use Wayland.
pub mod capture;

use anyhow::{Context, Result, bail, ensure};
use axial_management::control;
pub use control::CameraCommand;
use nix::sys::socket::{ControlMessageOwned, MsgFlags, recvmsg};
use std::{
    env,
    io::{BufRead, BufReader, IoSliceMut, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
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

fn request_fd(command: &str) -> Result<(OwnedFd, String)> {
    let mut socket = views()?;
    writeln!(socket, "{command}")?;
    let mut marker = [0u8];
    let mut iov = [IoSliceMut::new(&mut marker)];
    let mut ancillary = nix::cmsg_space!([i32; 1]);
    let msg = recvmsg::<()>(
        socket.as_raw_fd(),
        &mut iov,
        Some(&mut ancillary),
        MsgFlags::MSG_CMSG_CLOEXEC,
    )?;
    let fd = match msg.cmsgs()?.next() {
        Some(ControlMessageOwned::ScmRights(fds)) if fds.len() == 1 => {
            // SCM_RIGHTS transfers a fresh descriptor owned by this process.
            unsafe { OwnedFd::from_raw_fd(fds[0]) }
        }
        _ => {
            let mut reason = String::from_utf8(marker.to_vec())?;
            BufReader::new(socket).read_line(&mut reason)?;
            bail!(
                "{}",
                reason
                    .strip_prefix("ERR ")
                    .context("invalid viewport response")?
                    .trim_end()
            );
        }
    };
    ensure!(marker == *b"F", "invalid viewport response");
    let mut metadata = String::new();
    BufReader::new(socket).read_line(&mut metadata)?;
    Ok((fd, metadata))
}

pub fn mcp_session() -> Result<tokio::net::unix::pipe::Receiver> {
    let (fd, _) = request_fd("mcp")?;
    Ok(tokio::net::unix::pipe::Receiver::from_owned_fd(fd)?)
}

pub enum Creator {
    Mcp,
    Remote,
}

pub struct View {
    id: usize,
    generation: u64,
    pub name: String,
    pub extent: [u32; 2],
    display: UnixStream,
}

impl View {
    pub fn create(name: &str, [width, height]: [u32; 2], creator: Creator) -> Result<Self> {
        check_name(name)?;
        let tag = match creator {
            Creator::Mcp => "mcp",
            Creator::Remote => "rd",
        };
        Self::request(&format!("create {name} {width}x{height} {tag}"))
    }

    pub fn open(name: &str) -> Result<Self> {
        check_name(name)?;
        Self::request(&format!("open {name}"))
    }

    pub fn current() -> Result<Self> {
        Self::request("current")
    }

    fn request(command: &str) -> Result<Self> {
        let (fd, metadata) = request_fd(command)?;
        let display = UnixStream::from(fd);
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
            name: fields.next().context("missing viewport name")?.into(),
            extent: [w.parse()?, h.parse()?],
            display,
        })
    }
}

pub fn check_name(name: &str) -> Result<()> {
    ensure!(
        control::valid_name(name),
        "names must contain 1–32 ASCII letters, digits, '-' or '_'"
    );
    Ok(())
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
    pub name: String,
    stream: BufStream<tokio::net::UnixStream>,
    target: String,
}

pub struct SeatInfo {
    pub origin: [i64; 2],
    pub pointer: [f64; 2],
    pub scale: f64,
    pub focus: Option<u64>,
}

/// The compositor processed and rejected one command. The stream remains usable.
#[derive(Debug)]
pub struct Rejected(String);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Rejected {}

async fn exchange(
    stream: &mut BufStream<tokio::net::UnixStream>,
    mut cmd: String,
) -> Result<String> {
    ensure!(
        cmd.len() < control::LINE_LIMIT && !cmd.contains(['\n', '\r']),
        "expected a single short command"
    );
    cmd.push('\n');
    stream.write_all(cmd.as_bytes()).await?;
    stream.flush().await?;
    let mut reply = String::new();
    if stream.read_line(&mut reply).await? == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "seat connection closed",
        )
        .into());
    }
    ensure!(reply.ends_with('\n'), "incomplete seat reply");
    if let Some(reason) = reply.strip_prefix("ERR ") {
        return Err(Rejected(reason.trim_end().into()).into());
    }
    let body = reply.strip_prefix("OK ").context("invalid seat reply")?;
    Ok(body.trim_end().to_owned())
}

impl Seat {
    pub async fn claim(owner: &str, view: &View) -> Result<Self> {
        check_name(owner)?;
        let mut stream = BufStream::new(
            tokio::net::UnixStream::connect(socket("pool")?)
                .await
                .context("no spare seat socket")?,
        );
        let version = exchange(&mut stream, "api".into())
            .await
            .context("cannot identify Axial Control API")?;
        ensure!(
            version == control::VERSION,
            "unsupported Axial Control API {version}, expected {}",
            control::VERSION
        );
        exchange(&mut stream, format!("claim {owner}"))
            .await
            .context("cannot claim seat; check the name and spare seat availability")?;
        let mut seat = Self {
            name: owner.to_owned(),
            stream,
            target: format!("target {} {}", view.id, view.generation),
        };
        seat.command(format!("attach {}", view.name)).await?;
        Ok(seat)
    }

    async fn command(&mut self, cmd: impl std::fmt::Display) -> Result<String> {
        exchange(&mut self.stream, format!("{} {cmd}", self.target)).await
    }

    pub async fn info(&mut self) -> Result<SeatInfo> {
        let reply = self.command("info").await?;
        let fields: Vec<_> = reply.split_ascii_whitespace().collect();
        let [_, _, x, y, left, bottom, scale, focus] = fields.as_slice() else {
            bail!("invalid seat info");
        };
        let focus = focus.parse()?;
        Ok(SeatInfo {
            origin: [left.parse()?, bottom.parse()?],
            pointer: [x.parse()?, y.parse()?],
            scale: scale.parse()?,
            focus: (focus != 0).then_some(focus),
        })
    }

    pub async fn camera(&mut self, command: CameraCommand) -> Result<SeatInfo> {
        self.set_camera(command).await?;
        self.info().await
    }

    pub async fn set_camera(&mut self, command: CameraCommand) -> Result<()> {
        let cmd = match command {
            CameraCommand::View([x, y]) => format!("view {x} {y}"),
            CameraCommand::Pan([x, y]) => format!("pan {x} {y}"),
            CameraCommand::Zoom(scale) => format!("zoom {scale}"),
        };
        self.command(cmd).await?;
        Ok(())
    }

    pub async fn viewports(&mut self) -> Result<Vec<control::ViewportInfo>> {
        let reply = self.command("viewports").await?;
        Ok(serde_json::from_str(&reply)?)
    }

    pub async fn windows(&mut self) -> Result<control::Windows> {
        let reply = self.command("windows").await?;
        Ok(serde_json::from_str(&reply)?)
    }

    pub async fn wmc(&mut self, command: &str) -> Result<control::WmcResult> {
        let reply = self.command(format!("wmc {command}")).await?;
        Ok(serde_json::from_str(&reply)?)
    }

    pub async fn text(&mut self, text: &str) -> Result<()> {
        ensure!(
            control::valid_text(text),
            "expected 1–4000 UTF-8 bytes without NUL"
        );
        self.command(format!("text {}", serde_json::to_string(text)?))
            .await?;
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
        self.command(cmd).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_a_complete_rejection_keeps_the_seat_usable() -> Result<()> {
        let (client, mut server) = tokio::net::UnixStream::pair()?;
        let mut seat = Seat {
            name: "remote".into(),
            stream: BufStream::new(client),
            target: "target 2 3".into(),
        };
        server
            .write_all(b"ERR no input field\nOK \nERR partial")
            .await?;
        server.shutdown().await?;

        let rejected = seat
            .text("日本語\ninfo")
            .await
            .expect_err("field should reject text");
        assert!(rejected.is::<Rejected>());
        seat.text("確定").await?;
        let lost = seat
            .text("送信中")
            .await
            .expect_err("truncated reply should fail");
        assert!(!lost.is::<Rejected>());

        let mut request = String::new();
        tokio::io::BufReader::new(server)
            .read_line(&mut request)
            .await?;
        assert_eq!(request, "target 2 3 text \"日本語\\ninfo\"\n");
        Ok(())
    }
}
