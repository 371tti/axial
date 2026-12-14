//! One pool connection per TCP session. Closing it releases keys, seat and viewport.
mod video;
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    sync::mpsc,
    time::{Duration, Instant},
};
use video::Video;

fn line(reader: &mut impl BufRead) -> io::Result<String> {
    let mut text = String::new();
    reader.take(256).read_line(&mut text)?;
    if !text.ends_with('\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    text.pop();
    Ok(text)
}

struct Session(BufReader<UnixStream>);

impl Session {
    fn open() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let dir = env::var_os("XDG_RUNTIME_DIR")
            .ok_or_else(|| io::Error::other("missing XDG_RUNTIME_DIR"))?;
        let socket = UnixStream::connect(PathBuf::from(dir).join("axial-pool.sock"))?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        socket.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut seat = Self(BufReader::new(socket));
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        seat.command(&format!("session rd-{}-{id}", std::process::id()))?;
        Ok(seat)
    }

    fn command(&mut self, command: &str) -> io::Result<String> {
        writeln!(self.0.get_mut(), "{command}")?;
        let reply = line(&mut self.0)?;
        reply
            .strip_prefix("OK ")
            .map(str::to_owned)
            .ok_or_else(|| io::Error::other(reply))
    }
}

fn serve(socket: TcpStream, handshake: std::sync::Arc<()>) -> io::Result<()> {
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_secs(15)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut peer = BufReader::new(socket);
    if line(&mut peer)? != "AXIAL-RD/1" {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut seat = match Session::open() {
        Ok(s) => s,
        Err(e) => {
            writeln!(peer.get_mut(), "ERR session unavailable")?;
            return Err(e);
        }
    };
    drop(handshake);
    let info = seat.command("info")?;
    let mut fields = info.split_ascii_whitespace();
    let (Some(w), Some(h)) = (fields.next(), fields.next()) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let (Ok(width), Ok(height)) = (w.parse(), h.parse()) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let mut control = peer.get_ref().try_clone()?;
    let destination = control.peer_addr()?;
    writeln!(control, "OK {w} {h}")?;
    let (tx, rx) = mpsc::sync_channel(32);
    std::thread::Builder::new().spawn(move || {
        while let Ok(request) = line(&mut peer) {
            if tx.send(request).is_err() {
                break;
            }
        }
    })?;
    let result = run(&mut control, &mut seat, rx, destination, [width, height]);
    let _ = control.shutdown(std::net::Shutdown::Both);
    result
}

fn run(
    control: &mut TcpStream,
    seat: &mut Session,
    rx: mpsc::Receiver<String>,
    destination: std::net::SocketAddr,
    size: [usize; 2],
) -> io::Result<()> {
    let mut stream: Option<Video> = None;
    let mut generation = 0u32;
    loop {
        let timeout = if let Some(video) = &mut stream {
            if Instant::now() >= video.next {
                video.capture(seat)?;
            }
            video.next.saturating_duration_since(Instant::now())
        } else {
            Duration::from_secs(15)
        };
        let request = match rx.recv_timeout(timeout) {
            Ok(request) => request,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        };
        if let Some(settings) = request.strip_prefix("video ") {
            generation += 1;
            match Video::start(destination, size, generation, settings) {
                Ok(video) => {
                    stream = Some(video);
                    writeln!(control, "OK {generation}")?;
                }
                Err(e) => writeln!(control, "ERR {e}")?,
            }
            continue;
        }
        match request.as_str() {
            "quit" => return Ok(()),
            "ping" => (),
            "stop" => stream = None,
            _ => {
                // Never expose the local management or capture commands to the network.
                let mut args = request.split_ascii_whitespace();
                match (args.next(), args.next(), args.next(), args.next()) {
                    (Some(op @ ("move" | "key" | "button" | "scroll")), Some(a), Some(b), None) => {
                        seat.command(&format!("{op} {a} {b}"))?;
                    }
                    _ => return Err(io::ErrorKind::InvalidData.into()),
                }
            }
        }
        writeln!(control, "OK")?;
    }
}

fn main() -> io::Result<()> {
    let addr = env::args()
        .nth(1)
        .unwrap_or_else(|| "127.0.0.1:7410".into());
    let listener = TcpListener::bind(addr)?;
    eprintln!(
        "axial-rd-server listening on {} (unencrypted, trusted networks only)",
        listener.local_addr()?
    );
    // Established sessions are bounded by the compositor's seat pool.
    let handshakes = std::sync::Arc::new(());
    for socket in listener.incoming() {
        let socket = socket?;
        if std::sync::Arc::strong_count(&handshakes) > 16 {
            continue;
        }
        let handshake = handshakes.clone();
        std::thread::Builder::new().spawn(move || {
            if let Err(e) = serve(socket, handshake) {
                eprintln!("axial-rd: {e}");
            }
        })?;
    }
    Ok(())
}
