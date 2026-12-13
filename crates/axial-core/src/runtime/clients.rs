use std::{
    ffi::{OsStr, OsString},
    io,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

use axial_wl::WaylandControl;
use nix::sys::signal::SigSet;

use crate::Result;

/// The startup command owns the session lifetime. Clients launched from
/// shortcuts can come and go independently.
pub(super) struct Clients {
    pub display: OsString,
    mask: SigSet,
    im_module: Option<OsString>,
    profiles: PathBuf,
    running: Vec<Child>,
    pub startup: Option<u32>,
}

impl Clients {
    pub fn new(
        display: OsString,
        mask: SigSet,
        im_module: Option<OsString>,
        profiles: PathBuf,
    ) -> Self {
        Self {
            display,
            mask,
            im_module,
            profiles,
            running: Vec::new(),
            startup: None,
        }
    }

    pub fn launch(&mut self, argv: &[OsString]) -> Result<u32> {
        let (program, args) = argv.split_first().ok_or("missing client command")?;
        // Single-instance apps otherwise hand launches to another desktop.
        // VS Code only honors VSCODE_PORTABLE if the directory already exists.
        let code = self.profiles.join("code");
        std::fs::create_dir_all(&code)?;
        let mut cmd = Command::new(program);
        cmd.args(args)
            .env("WAYLAND_DISPLAY", &self.display)
            .env("XDG_SESSION_TYPE", "wayland")
            .env("VSCODE_PORTABLE", code)
            .env("CHROME_CONFIG_HOME", &self.profiles)
            .env_remove("VSCODE_IPC_HOOK_CLI")
            .env_remove("CHROME_USER_DATA_DIR")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY");
        if let Some(module) = &self.im_module {
            cmd.env("GTK_IM_MODULE", module).env("QT_IM_MODULE", module);
        }
        self.spawn(cmd)
    }

    pub fn connect_input_method(&mut self, control: &mut WaylandControl) -> Result<()> {
        if self.im_module.as_deref() != Some(OsStr::new("fcitx")) {
            return Ok(());
        }
        // gdbus sends descriptor 0 as a Unix FD. The session bus activates
        // Fcitx5 if necessary and leaves other desktops' connections intact.
        let mut cmd = Command::new("gdbus");
        cmd.args([
            "call",
            "--session",
            "--dest",
            "org.fcitx.Fcitx5",
            "--object-path",
            "/controller",
            "--method",
            "org.fcitx.Fcitx.Controller1.OpenWaylandConnectionSocket",
            "0",
        ])
        .stdin(control.input_method_socket()?)
        .stdout(Stdio::null());
        self.spawn(cmd)?;
        Ok(())
    }

    fn spawn(&mut self, mut cmd: Command) -> Result<u32> {
        let mask = self.mask;
        // SAFETY: the only operation after fork is restoring the POSIX signal mask.
        unsafe {
            cmd.pre_exec(move || mask.thread_set_mask().map_err(io::Error::from));
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("launching {:?}: {e}", cmd.get_program()))?;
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
        let profiles = tempfile::tempdir()?;
        let mut clients = Clients::new(
            "wayland-axial-test".into(),
            SigSet::thread_get_mask()?,
            Some("fcitx".into()),
            profiles.path().to_owned(),
        );
        let command = [
            "/bin/sh".into(),
            "-c".into(),
            r#"test "$WAYLAND_DISPLAY" = wayland-axial-test &&
               test "$XDG_SESSION_TYPE" = wayland &&
               test -z "${DISPLAY+x}${WAYLAND_SOCKET+x}" &&
               test -d "$VSCODE_PORTABLE" && test "$VSCODE_PORTABLE" = "$CHROME_CONFIG_HOME/code" &&
               test -z "${VSCODE_IPC_HOOK_CLI+x}${CHROME_USER_DATA_DIR+x}" &&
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
