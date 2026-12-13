use std::{
    ffi::OsString,
    io,
    os::unix::process::CommandExt,
    process::{Child, Command},
};

use nix::sys::signal::SigSet;

use crate::Result;

/// The startup command owns the session lifetime. Clients launched from
/// shortcuts can come and go independently.
pub(super) struct Clients {
    pub display: OsString,
    mask: SigSet,
    im_module: Option<OsString>,
    running: Vec<Child>,
    pub startup: Option<u32>,
}

impl Clients {
    pub fn new(display: OsString, mask: SigSet, im_module: Option<OsString>) -> Self {
        Self {
            display,
            mask,
            im_module,
            running: Vec::new(),
            startup: None,
        }
    }

    pub fn launch(&mut self, argv: &[OsString]) -> Result<u32> {
        let (program, args) = argv.split_first().ok_or("missing client command")?;
        let mut cmd = Command::new(program);
        cmd.args(args)
            .env("WAYLAND_DISPLAY", &self.display)
            .env("XDG_SESSION_TYPE", "wayland")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY");
        if let Some(module) = &self.im_module {
            cmd.env("GTK_IM_MODULE", module).env("QT_IM_MODULE", module);
        }
        let mask = self.mask;
        // SAFETY: the only operation after fork is restoring the POSIX signal mask.
        unsafe {
            cmd.pre_exec(move || mask.thread_set_mask().map_err(io::Error::from));
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("launching {program:?}: {e}"))?;
        let pid = child.id();
        self.running.push(child);
        Ok(pid)
    }

    /// One SIGCHLD can represent the exit of more than one child.
    pub fn reap(&mut self) -> Result<bool> {
        let mut stop = false;
        for i in (0..self.running.len()).rev() {
            if let Some(status) = self.running[i].try_wait()? {
                let pid = self.running.swap_remove(i).id();
                if Some(pid) == self.startup {
                    if !status.success() {
                        return Err(format!("startup client exited with {status}").into());
                    }
                    stop = true;
                } else if !status.success() {
                    eprintln!("client {pid} exited with {status}");
                }
            }
        }
        Ok(stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_startup_command_owns_the_session_and_clients_get_the_input_environment()
    -> Result<()> {
        let mut clients = Clients::new(
            "wayland-axial-test".into(),
            SigSet::thread_get_mask()?,
            Some("fcitx".into()),
        );
        let command = [
            "/bin/sh".into(),
            "-c".into(),
            r#"test "$WAYLAND_DISPLAY" = wayland-axial-test &&
               test "$XDG_SESSION_TYPE" = wayland &&
               test -z "${DISPLAY+x}${WAYLAND_SOCKET+x}" &&
               test "$GTK_IM_MODULE:$QT_IM_MODULE" = fcitx:fcitx &&
               test "$1" = 'one argument'"#
                .into(),
            "client".into(),
            "one argument".into(),
        ];
        clients.launch(&command)?;
        clients.launch(&command)?;
        for child in &mut clients.running {
            assert!(child.wait()?.success());
        }
        assert!(!clients.reap()?);
        assert!(clients.running.is_empty());

        clients.startup = Some(clients.launch(&command)?);
        clients.running[0].wait()?;
        assert!(clients.reap()?);
        Ok(())
    }
}
