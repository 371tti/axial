use std::{
    collections::HashMap,
    io::{self, Write},
    net::{IpAddr, SocketAddr, TcpStream, UdpSocket},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

fn code() -> io::Result<String> {
    let bytes = getrandom::u64().map_err(|e| io::Error::other(e.to_string()))?;
    Ok(format!("{bytes:016x}"))
}

// Only authenticated TCP peers can register a video destination. Learn the UDP
// source port from the probe, never from a caller-supplied forwarding address.
type Pending = HashMap<(IpAddr, String), mpsc::SyncSender<SocketAddr>>;

pub struct Lan {
    pub socket: UdpSocket,
    pending: Arc<Mutex<Pending>>,
    token: Option<String>,
}

impl Lan {
    pub fn bind(addr: SocketAddr) -> io::Result<Self> {
        let socket = UdpSocket::bind(addr)?;
        socket.set_write_timeout(Some(Duration::from_secs(1)))?;
        let token = if addr.ip().is_loopback() {
            None
        } else {
            match std::env::var("AXIAL_RD_TOKEN") {
                Ok(s)
                    if (12..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic()) =>
                {
                    Some(s)
                }
                Err(std::env::VarError::NotPresent) => {
                    let key = code()?;
                    eprintln!("接続コード（起動ごとに変更）: {key}");
                    Some(key)
                }
                _ => {
                    return Err(io::Error::other(
                        "AXIAL_RD_TOKEN must contain 12–128 printable ASCII characters without spaces",
                    ));
                }
            }
        };
        let pending = Arc::new(Mutex::new(Pending::new()));
        let probes = pending.clone();
        let udp = socket.try_clone()?;
        std::thread::Builder::new()
            .name("rd-probe".into())
            .spawn(move || {
                let mut buf = [0; 17];
                loop {
                    match udp.recv_from(&mut buf) {
                        Ok((16, from)) => {
                            if let Ok(id) = std::str::from_utf8(&buf[..16])
                                && let Some(tx) =
                                    probes.lock().unwrap().remove(&(from.ip(), id.to_owned()))
                            {
                                let _ = tx.send(from);
                            }
                        }
                        Ok(_) => (),
                        Err(e) => eprintln!("axial-rd UDP: {e}"),
                    }
                }
            })?;
        Ok(Self {
            socket,
            pending,
            token,
        })
    }

    pub fn negotiate(&self, peer: &mut std::io::BufReader<TcpStream>) -> io::Result<SocketAddr> {
        if let Some(token) = &self.token {
            peer.get_ref()
                .set_read_timeout(Some(Duration::from_secs(90)))?;
            writeln!(peer.get_mut(), "OK AUTH")?;
            if super::line(peer)? != *token {
                writeln!(peer.get_mut(), "ERR incorrect connection code")?;
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            peer.get_ref()
                .set_read_timeout(Some(Duration::from_secs(15)))?;
        }
        let id = code()?;
        let ip = peer.get_ref().peer_addr()?.ip();
        let tcp = peer.get_mut();
        let (tx, rx) = mpsc::sync_channel(1);
        let key = (ip, id.clone());
        self.pending.lock().unwrap().insert(key.clone(), tx);
        let sent = writeln!(tcp, "OK UDP {id}");
        let result = sent.and_then(|_| {
            rx.recv_timeout(Duration::from_secs(4))
                .map_err(|_| io::Error::other("UDP probe timeout"))
        });
        self.pending.lock().unwrap().remove(&key);
        if result.is_err() {
            writeln!(
                tcp,
                "ERR UDP probe failed; allow UDP on the server listening port"
            )?;
        }
        result
    }
}
