//! One pool connection per TCP session. Closing it releases keys, seat and viewport.
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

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
    writeln!(peer.get_mut(), "OK {w} {h}")?;
    loop {
        let request = line(&mut peer)?;
        match request.as_str() {
            "quit" => return Ok(()),
            "ping" => (),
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
        writeln!(peer.get_mut(), "OK")?;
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
