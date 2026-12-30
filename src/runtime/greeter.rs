//! The login attempt owns its UI and optional RD server. Neither process
//! participates in the desktop's launch tracking or live RD reconfiguration.
use super::{Clients, Result, control::GreeterSeat, finish};
use std::{
    ffi::OsString,
    net::IpAddr,
    process::{Child, Command},
};

pub(crate) struct Greeter {
    ui: Child,
    rd: Option<Child>,
    bind: Option<IpAddr>,
    headless: bool,
    pub(super) seat: GreeterSeat,
}

fn login_environment(cmd: &mut Command) {
    cmd.env_remove("GREETD_SOCK")
        .env("QT_QPA_PLATFORM", "wayland")
        .env_remove("QT_QPA_PLATFORMTHEME")
        .env_remove("XAUTHORITY")
        .env_remove("XMODIFIERS")
        .env_remove("GTK_IM_MODULE")
        .env_remove("QT_IM_MODULE")
        .env_remove("QT_IM_MODULES");
}

fn terminate(child: &mut Child) -> Result<()> {
    child.kill()?;
    child.wait()?;
    Ok(())
}

impl Greeter {
    pub(super) fn start(
        clients: &Clients,
        argv: &[OsString],
        socket: OsString,
        bind: Option<IpAddr>,
        headless: bool,
    ) -> Result<Self> {
        let mut cmd = clients.command(argv)?;
        login_environment(&mut cmd);
        cmd.env("GREETD_SOCK", socket);
        Ok(Self {
            ui: clients.spawn_service(cmd)?,
            rd: None,
            bind,
            headless,
            seat: GreeterSeat::default(),
        })
    }

    pub(super) fn owns_rd(&self, pid: u32) -> bool {
        self.rd.as_ref().is_some_and(|rd| rd.id() == pid)
    }

    pub(super) fn resume(&mut self, clients: &Clients) -> Result<()> {
        let Some(bind) = self.bind else { return Ok(()) };
        if self.rd.is_none() && self.seat.can_open() {
            let server = clients.rd_command(bind).and_then(|mut cmd| {
                login_environment(&mut cmd);
                cmd.arg("--greeter");
                clients.spawn_service(cmd)
            });
            match server {
                Ok(child) => self.rd = Some(child),
                Err(error) if self.headless => return Err(error),
                Err(error) => eprintln!("axial: greeter remote desktop: {error}"),
            }
        }
        Ok(())
    }

    fn stop_rd(&mut self) -> Result<()> {
        if let Some(rd) = &mut self.rd {
            terminate(rd)?;
            self.rd = None;
        }
        Ok(())
    }

    pub(super) fn suspend(&mut self) -> Result<bool> {
        self.stop_rd()?;
        // Invalidate commands queued before SIGCHLD or the socket's EOF.
        Ok(self.seat.disconnect_requires_restart())
    }

    pub(crate) fn remote_input(&self) -> bool {
        matches!(self.seat, GreeterSeat::Attached { .. })
    }

    pub(crate) fn take_local(&mut self) -> Result<()> {
        // Stop even a view-only stream before the first local key reaches the UI.
        self.stop_rd()?;
        self.seat = GreeterSeat::Local;
        Ok(())
    }

    pub(super) fn exited(&mut self) -> Result<bool> {
        if self.ui.try_wait()?.is_some() {
            return Ok(true);
        }
        if let Some(rd) = &mut self.rd
            && let Some(status) = rd.try_wait()?
        {
            self.rd = None;
            // A physical login remains usable without RD. Headless RD has no other input path.
            if self.headless {
                return Err(format!("greeter remote desktop exited with {status}").into());
            }
            eprintln!("axial: greeter remote desktop exited with {status}");
        }
        Ok(false)
    }

    pub(super) fn shutdown(&mut self) -> Result<()> {
        // Report the UI exit status only after the compositor has drained pending frames.
        let rd = self.stop_rd();
        let ui = match self.ui.try_wait() {
            Ok(Some(status)) if status.success() => Ok(()),
            Ok(Some(status)) => Err(format!("greeter exited with {status}").into()),
            Ok(None) => terminate(&mut self.ui),
            Err(error) => Err(error.into()),
        };
        finish(ui, rd, "greeter RD")
    }
}

#[test]
fn rd_failure_ends_only_a_headless_login() -> Result<()> {
    use nix::sys::wait::{WaitPidFlag, waitpid};
    for headless in [false, true] {
        let mut server = Command::new("/bin/false").spawn()?;
        server.wait()?;
        let mut login = Greeter {
            ui: Command::new("/bin/sleep").arg("10").spawn()?,
            rd: Some(server),
            bind: Some(std::net::Ipv4Addr::LOCALHOST.into()),
            headless,
            seat: GreeterSeat::default(),
        };
        let pid = nix::unistd::Pid::from_raw(login.ui.id() as i32);
        let result = login.exited();
        login.shutdown()?;
        assert_eq!(
            waitpid(pid, Some(WaitPidFlag::WNOHANG)),
            Err(nix::errno::Errno::ECHILD)
        );
        if headless {
            assert!(result.is_err());
        } else {
            assert!(!result?);
        }
    }
    Ok(())
}
