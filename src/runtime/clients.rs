use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::{fs::MetadataExt, process::CommandExt},
    process::{Child, Command, Stdio},
};

use axial_wl::{CaptureSource, ClientRole, WaylandControl};
use nix::{libc, sys::signal::SigSet};

use super::notifications::Notifications;
use crate::Result;

#[derive(Default)]
enum RemoteDesktop {
    #[default]
    Off,
    Running(u32),
    Stopping(u32, Option<std::net::IpAddr>),
}

/// The startup command owns the session lifetime. Clients launched from
/// shortcuts can come and go independently.
pub(super) struct Clients {
    pub(super) greeter: bool,
    rd: RemoteDesktop,
    bell: Option<u32>,
    pub display: OsString,
    pub x11: Option<String>,
    mask: SigSet,
    im_module: Option<OsString>,
    running: Vec<Child>,
    launches: std::collections::HashMap<u32, usize>,
    shell: Option<u32>,
    shell_helpers: Vec<fs::Metadata>,
    settings: Option<fs::Metadata>,
    pub clipboard_helpers: Vec<fs::Metadata>,
    pub single_seat_apps: Vec<fs::Metadata>,
    pub startup: Option<u32>,
}

fn parent_pid(pid: u32) -> Option<u32> {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("PPid:"))?
        .trim()
        .parse()
        .ok()
}

impl Clients {
    pub fn new(display: OsString, mask: SigSet, im_module: Option<OsString>) -> Self {
        Self {
            greeter: false,
            display,
            x11: None,
            mask,
            im_module,
            running: Vec::new(),
            launches: Default::default(),
            rd: RemoteDesktop::Off,
            bell: None,
            shell: None,
            shell_helpers: Vec::new(),
            settings: std::env::current_exe()
                .ok()
                .and_then(|path| path.with_file_name("axial-ui").metadata().ok()),
            clipboard_helpers: Vec::new(),
            single_seat_apps: Vec::new(),
            startup: None,
        }
    }

    pub fn launch(&mut self, argv: &[OsString]) -> Result<u32> {
        self.spawn(self.command(argv)?)
    }

    pub(super) fn is_rd(&self, pid: u32) -> bool {
        matches!(self.rd, RemoteDesktop::Running(id) if id == pid)
    }

    pub(super) fn start_greeter(&mut self, argv: &[OsString]) -> Result<()> {
        let mut cmd = self.command(argv)?;
        cmd.env(
            "GREETD_SOCK",
            std::env::var_os("GREETD_SOCK").expect("validated greetd socket"),
        );
        self.startup = Some(self.spawn_service(cmd)?);
        Ok(())
    }

    fn terminate(&mut self, pid: u32) -> Result<()> {
        let i = self
            .running
            .iter()
            .position(|c| c.id() == pid)
            .expect("tracked service");
        self.running[i].kill()?;
        self.running.swap_remove(i).wait()?;
        Ok(())
    }

    // No local key may reach the UI while an RD viewer can still read frames.
    pub(super) fn stop_greeter_rd(&mut self) -> Result<()> {
        if let RemoteDesktop::Running(pid) | RemoteDesktop::Stopping(pid, _) =
            std::mem::take(&mut self.rd)
        {
            self.terminate(pid)?;
        }
        Ok(())
    }

    pub(super) fn stop_greeter(&mut self) -> Result<()> {
        if !self.greeter {
            return Ok(());
        }
        let rd = self.stop_greeter_rd();
        let ui = self
            .startup
            .take()
            .map_or(Ok(()), |pid| self.terminate(pid));
        match (rd, ui) {
            (Err(rd), Err(ui)) => {
                Err(format!("stopping greeter RD: {rd}, stopping UI: {ui}").into())
            }
            (rd, ui) => rd.and(ui),
        }
    }

    pub fn shortcut_dialog(
        &mut self,
        config: &std::path::Path,
        prompt: &axial_config::bindings::ShortcutPrompt,
    ) -> Result<u32> {
        use nix::sys::memfd::{MFdFlags, memfd_create};
        use std::io::Seek;
        // A pipe full of application-provided descriptions must not stall the compositor.
        let mut input = fs::File::from(memfd_create("axial-shortcuts", MFdFlags::MFD_CLOEXEC)?);
        serde_json::to_writer(&input, prompt)?;
        input.rewind()?;
        let mut cmd = self.command(&[
            std::env::current_exe()?.with_file_name("axial-ui").into(),
            "global-shortcuts".into(),
            config.into(),
        ])?;
        cmd.stdin(input);
        self.spawn_service(cmd)
    }

    pub fn dismiss_dialog(&mut self, pid: u32) {
        if let Some(child) = self.running.iter_mut().find(|child| child.id() == pid)
            && let Err(e) = child.kill()
        {
            eprintln!("axial: cannot close shortcut dialog: {e}");
        }
    }

    pub fn launch_for(&mut self, argv: &[OsString], control: &mut WaylandControl) -> Result<()> {
        self.spawn_for(self.command(argv)?, control)
    }

    fn spawn_for(&mut self, mut cmd: Command, control: &mut WaylandControl) -> Result<()> {
        cmd.env("XDG_ACTIVATION_TOKEN", control.launch_token());
        let pid = self.spawn(cmd)?;
        self.launches.insert(pid, control.selected_seat());
        control.note_launch();
        Ok(())
    }

    pub fn forget_seat(&mut self, seat: usize) {
        self.launches.retain(|_, source| *source != seat);
    }

    pub fn process_seat(&self, mut pid: u32, control: &WaylandControl) -> Option<usize> {
        // Stop at the compositor. Only live shortcuts and input delivered
        // to the client or its launcher are evidence of a launch destination.
        while pid > 1 && pid != std::process::id() {
            if let Some(index) = control.recent_input_seat(pid) {
                return Some(index);
            }
            if let Some(&index) = self.launches.get(&pid) {
                return Some(index);
            }
            pid = parent_pid(pid)?;
        }
        None
    }

    pub fn start_shell(&mut self, argv: &[OsString], helpers: Vec<fs::Metadata>) -> Result<()> {
        self.shell = Some(self.launch(argv)?);
        self.shell_helpers = helpers;
        Ok(())
    }

    pub fn role(&self, pid: u32) -> Option<ClientRole> {
        if self.greeter {
            return None;
        }
        if self.shell == Some(pid) {
            return Some(ClientRole::Shell);
        }
        let exe = fs::metadata(format!("/proc/{pid}/exe")).ok()?;
        let matches = |file: &fs::Metadata| file.dev() == exe.dev() && file.ino() == exe.ino();
        if self.settings.as_ref().is_some_and(matches) {
            return Some(ClientRole::Settings);
        }
        // A shell can also launch ordinary applications. Never trust the whole tree.
        if self.shell_helpers.iter().any(matches)
            && self
                .shell
                .is_some_and(|shell| parent_pid(pid) == Some(shell))
        {
            return Some(ClientRole::Shell);
        }
        // Clipboard providers can fork and outlive their caller.
        if self.clipboard_helpers.iter().any(matches) {
            return Some(ClientRole::Clipboard);
        }
        self.single_seat_apps
            .iter()
            .any(matches)
            .then_some(ClientRole::SingleSeat)
    }

    pub const BELL_PLAYER: &str = "/usr/bin/canberra-gtk-play";

    pub fn ring(&mut self) {
        if self.bell.is_none() {
            match self.launch(&[Self::BELL_PLAYER.into(), "--id=bell".into()]) {
                Ok(pid) => self.bell = Some(pid),
                Err(error) => eprintln!("system bell: {error}"),
            }
        }
    }

    // Wait for SIGCHLD before rebinding the port. Never wait on the WM thread
    // or signal a server launched outside this session.
    pub fn set_rd(&mut self, next: Option<std::net::IpAddr>, notifications: &mut Notifications) {
        let result = match self.rd {
            RemoteDesktop::Off => {
                let Some(bind) = next else { return };
                self.start_rd(bind).map(RemoteDesktop::Running)
            }
            RemoteDesktop::Running(pid) => {
                use nix::{
                    sys::signal::{Signal, kill},
                    unistd::Pid,
                };
                kill(Pid::from_raw(pid as i32), Signal::SIGTERM)
                    .map(|()| RemoteDesktop::Stopping(pid, next))
                    .map_err(Into::into)
            }
            RemoteDesktop::Stopping(pid, _) => Ok(RemoteDesktop::Stopping(pid, next)),
        };
        match result {
            Ok(state) => self.rd = state,
            Err(error) if self.greeter => eprintln!("axial: greeter remote desktop: {error}"),
            Err(error) => notifications.show("Remote desktop update failed", error.to_string()),
        }
    }

    fn start_rd(&mut self, bind: std::net::IpAddr) -> Result<u32> {
        let server = std::env::current_exe()?.with_file_name("axial-rd-server");
        let mut cmd = self.command(&[server.into(), bind.to_string().into()])?;
        if self.greeter {
            cmd.arg("--greeter");
        }
        self.spawn_service(cmd)
    }

    fn fcitx(method: &str) -> Command {
        let mut cmd = Command::new("gdbus");
        cmd.args([
            "call",
            "--session",
            "--dest",
            "org.fcitx.Fcitx5",
            "--object-path",
            "/controller",
            "--method",
            method,
        ])
        .stdout(Stdio::null());
        cmd
    }

    pub fn connect_xim(&mut self) -> Result<()> {
        // On our private bus, activation already starts Fcitx with DISPLAY.
        // Attach to an existing daemon only on a shared session bus.
        if std::env::var_os("AXIAL_PRIVATE_BUS").is_none()
            && self.im_module.as_deref() == Some(OsStr::new("fcitx"))
            && let Some(display) = &self.x11
        {
            let mut cmd = Self::fcitx("org.fcitx.Fcitx.Controller1.OpenX11Connection");
            cmd.arg(display);
            self.spawn(cmd)?;
        }
        Ok(())
    }

    /// Direct launches, the shell and private D-Bus activation share these defaults.
    pub fn session_environment(&self, cmd: &mut Command) {
        cmd.env("WAYLAND_DISPLAY", &self.display)
            .env("XDG_SESSION_TYPE", "wayland")
            .env("XDG_CURRENT_DESKTOP", "Axial");
        if self.greeter {
            cmd.env_remove("GREETD_SOCK")
                .env("QT_QPA_PLATFORM", "wayland")
                .env_remove("QT_QPA_PLATFORMTHEME")
                .env_remove("XAUTHORITY")
                .env_remove("XMODIFIERS")
                .env_remove("GTK_IM_MODULE")
                .env_remove("QT_IM_MODULE")
                .env_remove("QT_IM_MODULES");
            return;
        }
        cmd.env(
            "QT_QPA_PLATFORMTHEME",
            std::env::var_os("QT_QPA_PLATFORMTHEME").unwrap_or_else(|| "xdgdesktopportal".into()),
        );
        if let Some(x11) = &self.x11 {
            cmd.env("DISPLAY", x11);
            if let Some(module) = &self.im_module {
                let mut xim = OsString::from("@im=");
                xim.push(module);
                cmd.env("XMODIFIERS", xim);
            }
        }
        if let Some(module) = &self.im_module {
            cmd.env("QT_IM_MODULE", module);
            if module == "fcitx" {
                // Prefer seat-aware text-input-v3 on Wayland. Keep the Fcitx
                // module for Qt on X11 and XIM for other X11 applications.
                cmd.env("GTK_IM_MODULE", "")
                    .env("QT_IM_MODULES", "wayland;fcitx");
            } else {
                cmd.env("GTK_IM_MODULE", module);
            }
        }
    }

    fn spawn_service(&mut self, mut cmd: Command) -> Result<u32> {
        let parent = nix::unistd::getpid();
        // SAFETY: only prctl and getppid run here. Check for parent exit
        // between fork and installing the death signal.
        unsafe {
            cmd.pre_exec(move || {
                nix::sys::prctl::set_pdeathsig(nix::sys::signal::Signal::SIGTERM)?;
                if nix::unistd::getppid() != parent {
                    return Err(io::Error::from(io::ErrorKind::Interrupted));
                }
                Ok(())
            });
        }
        self.spawn(cmd)
    }

    fn command(&self, argv: &[OsString]) -> Result<Command> {
        let (program, args) = argv.split_first().ok_or("missing client command")?;
        let mut cmd = Command::new(program);
        cmd.args(args)
            .env_remove("AXIAL_PRIVATE_BUS")
            .env_remove("XDG_ACTIVATION_TOKEN")
            .env_remove("DESKTOP_STARTUP_ID")
            .env_remove("VSCODE_IPC_HOOK_CLI")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY");
        self.session_environment(&mut cmd);
        Ok(cmd)
    }

    pub fn management(
        &mut self,
        initial: &str,
        output: &str,
        socket: std::os::fd::OwnedFd,
    ) -> Result<(u32, std::process::ChildStdin, std::process::ChildStdout)> {
        let mut cmd = self.command(&[
            std::env::current_exe()?.with_file_name("axial-ui").into(),
            "panel".into(),
            "--initial".into(),
            initial.into(),
            "--output".into(),
            output.into(),
        ])?;
        use std::os::fd::AsRawFd;
        let fd = socket.as_raw_fd();
        cmd.env("WAYLAND_SOCKET", fd.to_string());
        // SAFETY: fcntl is async-signal-safe. Only the child inherits this
        // connection. The parent keeps the fd alive through spawn.
        unsafe {
            cmd.pre_exec(move || {
                nix::fcntl::fcntl(
                    &socket,
                    nix::fcntl::FcntlArg::F_SETFD(nix::fcntl::FdFlag::empty()),
                )?;
                Ok(())
            });
        }
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped());
        let pid = self.spawn(cmd)?;
        let child = self
            .running
            .last_mut()
            .expect("spawned panel process is retained by the client manager");
        Ok((
            pid,
            child.stdin.take().expect("panel child stdin must be piped"),
            child
                .stdout
                .take()
                .expect("panel child stdout must be piped"),
        ))
    }

    pub fn screenshot(
        &mut self,
        control: &mut WaylandControl,
        source: CaptureSource,
        editor: &[OsString],
    ) -> Result<()> {
        let (socket, name) = control.viewport_socket(source)?;
        // Only this child receives the pre-authorized connection.
        let mut cmd = Command::new("/usr/bin/grim");
        cmd.arg("-o")
            .arg(name)
            .env("WAYLAND_SOCKET", "0")
            .stdin(socket);
        if editor.is_empty() {
            self.spawn(cmd)?;
            return Ok(());
        }
        // The editor receives the PNG, never the privileged Wayland socket.
        let mut viewer = self.command(editor)?;
        let (reader, writer) = io::pipe()?;
        cmd.arg("-").stdout(writer);
        self.spawn(cmd)?;
        viewer.stdin(reader);
        self.spawn_for(viewer, control)
    }

    pub fn connect_input_method(
        &mut self,
        control: &mut WaylandControl,
        index: usize,
    ) -> Result<()> {
        if self.im_module.as_deref() != Some(OsStr::new("fcitx")) {
            return Ok(());
        }
        // gdbus sends descriptor 0 as a Unix FD. The session bus activates
        // Fcitx5 if necessary and leaves other desktops' connections intact.
        let mut cmd = Self::fcitx("org.fcitx.Fcitx.Controller1.OpenWaylandConnectionSocket");
        cmd.arg("0").stdin(control.input_method_socket(index)?);
        self.spawn(cmd)?;
        Ok(())
    }

    fn spawn(&mut self, mut cmd: Command) -> Result<u32> {
        let mask = self.mask;
        // SAFETY: only Linux priority syscalls and signal mask restoration after fork.
        unsafe {
            cmd.pre_exec(move || {
                // Keep the compositor's CPU boost out of terminals and their jobs.
                if libc::getpriority(libc::PRIO_PROCESS, 0) < 0
                    && libc::setpriority(libc::PRIO_PROCESS, 0, 0) != 0
                {
                    return Err(io::Error::last_os_error());
                }
                mask.thread_set_mask().map_err(io::Error::from)
            });
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("launching {:?}: {e}", cmd.get_program()))?;
        let pid = child.id();
        self.running.push(child);
        Ok(pid)
    }

    /// One SIGCHLD can represent the exit of more than one child.
    pub fn reap(
        &mut self,
        notifications: &mut Notifications,
        mut dialog: impl FnMut(u32, std::process::ExitStatus) -> bool,
    ) -> Result<bool> {
        let mut stop = false;
        for i in (0..self.running.len()).rev() {
            if let Some(status) = self.running[i].try_wait()? {
                let pid = self.running.swap_remove(i).id();
                if dialog(pid, status) {
                    continue;
                }
                match self.rd {
                    RemoteDesktop::Stopping(id, next) if id == pid => {
                        self.rd = RemoteDesktop::Off;
                        self.set_rd(next, notifications);
                        continue;
                    }
                    RemoteDesktop::Running(id) if id == pid => {
                        self.rd = RemoteDesktop::Off;
                        if self.greeter {
                            eprintln!("axial: greeter remote desktop exited with {status}");
                        } else {
                            notifications.show("Remote desktop stopped", format!("Server exited with {status}. Check the account, address and session log."));
                        }
                        continue;
                    }
                    _ => {}
                }
                self.launches.remove(&pid);
                if Some(pid) == self.bell {
                    self.bell = None;
                }
                if Some(pid) == self.shell {
                    self.shell = None;
                }
                if Some(pid) == self.startup {
                    self.startup = None;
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
    fn greeter_shutdown_reaps_only_the_greeter_and_its_rd_server() -> Result<()> {
        use nix::sys::wait::{WaitPidFlag, waitpid};
        let mut clients = Clients::new(OsString::new(), SigSet::thread_get_mask()?, None);
        clients.greeter = true;
        let sleep = ["/bin/sleep".into(), "10".into()];
        let greeter = clients.launch(&sleep)?;
        clients.startup = Some(greeter);
        let rd = clients.launch(&sleep)?;
        clients.rd = RemoteDesktop::Running(rd);
        let other = clients.launch(&["/bin/true".into()])?;
        clients.stop_greeter()?;
        clients.stop_greeter()?;
        for pid in [greeter, rd] {
            assert_eq!(
                waitpid(
                    nix::unistd::Pid::from_raw(pid as i32),
                    Some(WaitPidFlag::WNOHANG)
                ),
                Err(nix::errno::Errno::ECHILD),
            );
        }
        assert!(!clients.is_rd(rd));
        assert_eq!(clients.running.len(), 1);
        assert_eq!(clients.running[0].id(), other);
        assert!(clients.running[0].wait()?.success());
        Ok(())
    }

    #[test]
    fn shell_helper_requires_both_the_executable_and_direct_parent() -> Result<()> {
        let mut clients = Clients::new(OsString::new(), SigSet::thread_get_mask()?, None);
        let pid = std::process::id();
        clients.shell = Some(nix::unistd::getppid().as_raw() as u32);
        clients.shell_helpers.push(fs::metadata("/bin/sh")?);
        assert_eq!(clients.role(pid), None);
        clients.shell_helpers.push(fs::metadata("/proc/self/exe")?);
        assert_eq!(clients.role(pid), Some(ClientRole::Shell));
        clients.shell = Some(0);
        assert_eq!(clients.role(pid), None);
        clients.shell = None;
        assert_eq!(clients.role(pid), None);
        clients
            .single_seat_apps
            .push(fs::metadata("/proc/self/exe")?);
        assert_eq!(clients.role(pid), Some(ClientRole::SingleSeat));
        clients
            .clipboard_helpers
            .push(fs::metadata("/proc/self/exe")?);
        assert_eq!(clients.role(pid), Some(ClientRole::Clipboard));
        Ok(())
    }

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
               test "$XDG_CURRENT_DESKTOP" = Axial &&
               test -z "${VSCODE_IPC_HOOK_CLI+x}${XDG_ACTIVATION_TOKEN+x}" &&
               test "$GTK_IM_MODULE:$QT_IM_MODULE:$QT_IM_MODULES" = ":fcitx:wayland;fcitx" &&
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
        assert!(!clients.reap(&mut Notifications::default(), |_, _| false)?);
        assert!(clients.running.is_empty());

        clients.startup = Some(clients.launch(&command)?);
        clients.running[0].wait()?;
        assert!(clients.reap(&mut Notifications::default(), |_, _| false)?);
        Ok(())
    }
}
