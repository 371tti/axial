//! One pool connection per TCP session. Closing it releases keys, seat and viewport.
mod convert;
mod lan;
mod shared;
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
    fn open(resolution: &str) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let dir = env::var_os("XDG_RUNTIME_DIR")
            .ok_or_else(|| io::Error::other("missing XDG_RUNTIME_DIR"))?;
        let socket = UnixStream::connect(PathBuf::from(dir).join("axial-pool.sock"))?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        socket.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut seat = Self(BufReader::new(socket));
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        seat.command(&format!(
            "session rd-{}-{id}{resolution}",
            std::process::id()
        ))?;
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

fn valid_size(value: &str) -> bool {
    let Some((w, h)) = value.split_once('x') else {
        return false;
    };
    let (Ok(w @ 64..=8192), Ok(h @ 64..=8192)) = (w.parse::<u32>(), h.parse::<u32>()) else {
        return false;
    };
    (w | h) & 1 == 0 && w * h <= 16_777_216
}

fn serve(
    socket: TcpStream,
    lan: std::sync::Arc<lan::Lan>,
    handshake: std::sync::Arc<()>,
) -> io::Result<()> {
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_secs(15)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut peer = BufReader::new(socket);
    let hello = line(&mut peer)?;
    let Some(resolution) = hello.strip_prefix("AXIAL-RD/3") else {
        writeln!(peer.get_mut(), "ERR expected AXIAL-RD/3")?;
        return Err(io::ErrorKind::InvalidData.into());
    };
    if !resolution.is_empty() && !resolution.strip_prefix(' ').is_some_and(valid_size) {
        writeln!(peer.get_mut(), "ERR invalid resolution")?;
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let destination = lan.negotiate(&mut peer)?;
    let mut seat = match Session::open(resolution) {
        Ok(s) => s,
        Err(e) => {
            writeln!(
                peer.get_mut(),
                "ERR session unavailable; check Axial and free preallocated_seats"
            )?;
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
    eprintln!("axial-rd: connected {destination} · {w}x{h}");
    writeln!(control, "OK {w} {h}")?;
    let (tx, rx) = mpsc::sync_channel(32);
    std::thread::Builder::new().spawn(move || {
        while let Ok(request) = line(&mut peer) {
            if tx.send(request).is_err() {
                break;
            }
        }
    })?;
    let result = run(
        &mut control,
        &mut seat,
        rx,
        &lan.socket,
        destination,
        [width, height],
    );
    let _ = control.shutdown(std::net::Shutdown::Both);
    result
}

fn run(
    control: &mut TcpStream,
    seat: &mut Session,
    rx: mpsc::Receiver<String>,
    udp: &std::net::UdpSocket,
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
            stream = None;
            match Video::start(
                seat,
                udp.try_clone()?,
                destination,
                size,
                generation,
                settings,
            ) {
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
    let mut args = env::args().skip(1);
    let addr = args.next().unwrap_or_else(|| "127.0.0.1".into());
    if matches!(addr.as_str(), "--help" | "-h") {
        println!(
            "Usage: axial-rd-server [IP[:PORT]]\nLocal: 127.0.0.1:7410 (default)\nLAN:   axial-rd-server 0.0.0.0  (TCP + UDP, unencrypted)"
        );
        return Ok(());
    }
    if args.next().is_some() {
        return Err(io::Error::other("usage: axial-rd-server [IP[:PORT]]"));
    }
    let addr = addr
        .parse::<std::net::IpAddr>()
        .map(|ip| std::net::SocketAddr::new(ip, 7410).to_string())
        .unwrap_or(addr);
    let listener = TcpListener::bind(addr)?;
    let bound = listener.local_addr()?;
    let lan = std::sync::Arc::new(lan::Lan::bind(bound)?);
    eprintln!("axial-rd-server TCP + UDP {bound} (unencrypted, trusted networks only)");
    if bound.ip().is_unspecified() {
        for interface in if_addrs::get_if_addrs()? {
            let ip = interface.ip();
            if ip.is_ipv4() == bound.is_ipv4() && !ip.is_loopback() {
                eprintln!(
                    "  {}  →  axial-rd-client {}",
                    interface.name,
                    std::net::SocketAddr::new(ip, bound.port())
                );
            }
        }
    }
    if env::var_os("XDG_RUNTIME_DIR")
        .is_none_or(|dir| !PathBuf::from(dir).join("axial-pool.sock").exists())
    {
        eprintln!("Axial pool unavailable. Start Axial as this user with preallocated_seats >= 1.");
    }
    // Established sessions are bounded by the compositor's seat pool.
    let handshakes = std::sync::Arc::new(());
    for socket in listener.incoming() {
        let socket = socket?;
        if std::sync::Arc::strong_count(&handshakes) > 16 {
            continue;
        }
        let handshake = handshakes.clone();
        let lan = lan.clone();
        std::thread::Builder::new().spawn(move || {
            if let Err(e) = serve(socket, lan, handshake) {
                eprintln!("axial-rd: {e}");
            }
        })?;
    }
    Ok(())
}
