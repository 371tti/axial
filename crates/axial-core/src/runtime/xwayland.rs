//! Reserve both local X11 transports before launching any clients. Xwayland
//! accepts pending connections itself, including the one that wakes Axial.
use std::{
    fs::{self, File},
    io::{self, Write},
    os::{
        fd::AsRawFd,
        linux::net::SocketAddrExt,
        unix::{
            net::{SocketAddr, UnixListener},
            process::CommandExt,
        },
    },
    process::Command,
    sync::Arc,
};

use nix::fcntl::{FcntlArg, FdFlag, fcntl};
use nix::unistd::{AccessFlags, access};

pub(super) struct Satellite {
    pub display: String,
    pub sockets: [Arc<UnixListener>; 2],
    path: String,
    lock: String,
}

impl Satellite {
    pub fn bind() -> io::Result<Self> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        for program in ["xwayland-satellite", "Xwayland"] {
            if !std::env::split_paths(&path).any(|dir| {
                let file = dir.join(program);
                file.is_file() && access(&file, AccessFlags::X_OK).is_ok()
            }) {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{program} not found in PATH"),
                ));
            }
        }
        for number in 0..64 {
            let path = format!("/tmp/.X11-unix/X{number}");
            let addr = SocketAddr::from_abstract_name(path.as_bytes())?;
            let abstract_socket = match UnixListener::bind_addr(&addr) {
                Ok(socket) => socket,
                Err(e) if e.kind() == io::ErrorKind::AddrInUse => continue,
                Err(e) => return Err(e),
            };
            let lock = format!("/tmp/.X{number}-lock");
            let mut file = match File::create_new(&lock) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            };
            // Never unlink a socket that an existing X server may still own.
            let socket = match writeln!(file, "{:>10}", std::process::id())
                .and_then(|_| UnixListener::bind(&path))
            {
                Ok(socket) => socket,
                Err(e) => {
                    fs::remove_file(lock)?;
                    if e.kind() == io::ErrorKind::AddrInUse {
                        continue;
                    }
                    return Err(e);
                }
            };
            return Ok(Self {
                display: format!(":{number}"),
                sockets: [Arc::new(abstract_socket), Arc::new(socket)],
                path,
                lock,
            });
        }
        Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            "no free X11 display",
        ))
    }

    pub fn configure(&self, cmd: &mut Command) {
        cmd.arg(&self.display).env_remove("DISPLAY");
        for socket in &self.sockets {
            let socket = socket.clone();
            cmd.arg("-listenfd").arg(socket.as_raw_fd().to_string());
            // SAFETY: fcntl is async-signal-safe. Only the satellite child
            // inherits the listener, which the captured Arc keeps alive.
            unsafe {
                cmd.pre_exec(move || {
                    fcntl(&*socket, FcntlArg::F_SETFD(FdFlag::empty()))?;
                    Ok(())
                });
            }
        }
    }
}

impl Drop for Satellite {
    fn drop(&mut self) {
        for path in [&self.path, &self.lock] {
            if let Err(e) = fs::remove_file(path)
                && e.kind() != io::ErrorKind::NotFound
            {
                eprintln!("axial: removing {path}: {e}");
            }
        }
    }
}
