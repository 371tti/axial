//! The settings and information launchers share one window per Wayland display.
use super::{Page, Signal, ui_channel};
use nix::{
    sys::socket::{getsockopt, sockopt::PeerCredentials},
    unistd::Uid,
};
use std::{
    io::{self, Read, Write},
    os::{
        linux::net::SocketAddrExt,
        unix::{
            ffi::OsStrExt,
            fs::MetadataExt,
            net::{SocketAddr, UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) struct Instance {
    listener: UnixListener,
    config: PathBuf,
}

// Abstract sockets have no filesystem permissions. Check both endpoints.
fn same_user(stream: &UnixStream) -> io::Result<()> {
    if getsockopt(stream, PeerCredentials)?.uid() != Uid::effective().as_raw() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

pub(super) fn open(page: Page, path: &Path) -> io::Result<Option<Instance>> {
    let display = std::env::var_os("WAYLAND_DISPLAY").unwrap_or_else(|| "wayland-0".into());
    let socket = dirs::runtime_dir()
        .ok_or_else(|| io::Error::other("Missing XDG_RUNTIME_DIR"))?
        .join(display)
        .metadata()?;
    // An abstract socket disappears with the process, including after a crash.
    let name = format!(
        "axial-settings-{}-{}-{}",
        Uid::effective(),
        socket.dev(),
        socket.ino()
    );
    let address = SocketAddr::from_abstract_name(name)?;
    match UnixListener::bind_addr(&address) {
        Ok(listener) => Ok(Some(Instance {
            listener,
            config: path.into(),
        })),
        Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
            let mut existing = UnixStream::connect_addr(&address)?;
            same_user(&existing)?;
            existing.set_read_timeout(Some(Duration::from_secs(5)))?;
            existing.write_all(&[u8::from(page == Page::Info)])?;
            existing.write_all(path.as_os_str().as_bytes())?;
            existing.shutdown(std::net::Shutdown::Write)?;
            let mut reply = [0];
            existing.read_exact(&mut reply)?;
            if reply != [1] {
                return Err(io::Error::other(
                    "Close Axial Settings before editing another file",
                ));
            }
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

impl Instance {
    pub(super) fn listen(self, page: Signal<Page>) {
        let select = ui_channel(move |info| {
            if info {
                page.set(Page::Info);
            } else if page.get_untracked() == Page::Info {
                page.set(Page::Appearance);
            }
        });
        std::thread::spawn(move || {
            for connection in self.listener.incoming() {
                match connection.and_then(|stream| self.request(stream)) {
                    Ok(Some(info)) => select.send(info),
                    Ok(None) => (),
                    Err(e) => eprintln!("axial settings: {e}"),
                }
            }
        });
    }

    fn request(&self, mut stream: UnixStream) -> io::Result<Option<bool>> {
        same_user(&stream)?;
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        let mut info = [0];
        stream.read_exact(&mut info)?;
        let config = self.config.as_os_str().as_bytes();
        let mut path = Vec::new();
        (&stream)
            .take(config.len() as u64 + 1)
            .read_to_end(&mut path)?;
        let same = info[0] <= 1 && path == config;
        stream.write_all(&[u8::from(same)])?;
        Ok(same.then_some(info == [1]))
    }
}
