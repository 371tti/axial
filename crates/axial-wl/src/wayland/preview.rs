//! Only the settings client that started a preview can confirm it.
//! The compositor owns the deadline even if the settings process stalls.
use super::{
    ClientRole, ClientState, ProtocolState, WaylandControl, WlEvent,
    layout::{Placement, Proposal},
};
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId,
};
use std::{
    os::fd::OwnedFd,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

mod wire {
    use smithay::reexports::wayland_protocols_wlr::output_management::v1::server::__interfaces::*;
    use smithay::reexports::{
        wayland_protocols_wlr::output_management::v1::server::zwlr_output_configuration_v1,
        wayland_server,
    };
    use wayland_server::backend as wayland_backend;
    wayland_scanner::generate_interfaces!("axial-settings-v1.xml");
    wayland_scanner::generate_server_code!("axial-settings-v1.xml");
}
pub(super) use wire::axial_settings_v1::AxialSettingsV1 as Editor;
use wire::axial_settings_v1::Request;

const PREVIEW: Duration = Duration::from_secs(15);

struct Trial {
    owner: Editor,
    until: Instant,
    change: TrialChange,
}

enum TrialChange {
    Layout {
        before: Vec<(usize, Placement)>,
        after: Vec<(usize, Placement)>,
    },
    Schedule,
    Saving,
}

#[derive(Default)]
pub(super) struct Preview {
    trial: Option<Trial>,
    pending: Option<(Editor, OwnedFd)>,
    config: Option<PathBuf>,
    capture: bool,
    connectors: Vec<String>,
}

impl Preview {
    pub(super) fn blocks_layout(&self, trial: bool) -> bool {
        if trial {
            self.busy()
        } else {
            matches!(
                self.trial.as_ref().map(|t| &t.change),
                Some(TrialChange::Layout { .. })
            )
        }
    }

    pub(super) fn start_layout(
        &mut self,
        owner: Editor,
        before: Vec<(usize, Placement)>,
        after: Vec<(usize, Placement)>,
    ) {
        self.start(owner, TrialChange::Layout { before, after });
    }

    fn busy(&self) -> bool {
        self.trial.is_some() || self.pending.is_some()
    }

    fn start(&mut self, owner: Editor, change: TrialChange) {
        owner.started(PREVIEW.as_secs() as u32);
        self.trial = Some(Trial {
            owner,
            until: Instant::now() + PREVIEW,
            change,
        });
    }
}

impl ProtocolState {
    // Roll back before the output indices change, even when the client is gone.
    pub(super) fn cancel_preview(&mut self) {
        if let Some((owner, _)) = self.preview.pending.take() {
            owner.failed("Preview cancelled.".into());
        }
        if let Some(trial) = self.preview.trial.take() {
            if let TrialChange::Layout { before, .. } = &trial.change {
                self.apply_layout(before);
            }
            if !matches!(trial.change, TrialChange::Saving) && trial.owner.is_alive() {
                trial.owner.reverted();
            }
        }
    }
}

// The compositor must never block on a client's pipe or read a changing file.
fn read_schedule<T: serde::de::DeserializeOwned>(
    fd: OwnedFd,
) -> Result<T, Box<dyn std::error::Error>> {
    use nix::fcntl::{FcntlArg, SealFlag, fcntl};
    use std::os::unix::fs::FileExt;
    let seals = SealFlag::from_bits_retain(fcntl(&fd, FcntlArg::F_GET_SEALS)?);
    if !seals.contains(SealFlag::F_SEAL_WRITE | SealFlag::F_SEAL_GROW | SealFlag::F_SEAL_SHRINK) {
        return Err("Scheduling preview requires a sealed file.".into());
    }
    let file = std::fs::File::from(fd);
    let size = file.metadata()?.len();
    if size > 1024 * 1024 {
        return Err("Scheduling preview exceeds 1 MiB.".into());
    }
    let mut bytes = vec![0; size as usize];
    file.read_exact_at(&mut bytes, 0)?;
    Ok(serde_json::from_slice(&bytes)?)
}

impl WaylandControl {
    pub fn enable_settings(&mut self, config: PathBuf, connectors: Vec<String>, capture: bool) {
        self.state.preview.config = Some(config.canonicalize().unwrap_or(config));
        self.state.preview.connectors = connectors;
        self.state.preview.capture = capture;
        self.state
            .display
            .create_global::<ProtocolState, Editor, _>(1, ());
    }

    pub fn preview_deadline(&self) -> Option<Instant> {
        self.state.preview.trial.as_ref().map(|t| t.until)
    }

    pub fn expire_preview(&mut self, now: Instant) {
        if self.preview_deadline().is_some_and(|until| now >= until) {
            self.state.cancel_preview();
        }
    }

    pub fn testing_schedule(&self) -> bool {
        matches!(
            self.state.preview.trial.as_ref().map(|t| &t.change),
            Some(TrialChange::Schedule | TrialChange::Saving)
        )
    }

    pub fn start_schedule_preview<T: serde::de::DeserializeOwned>(&mut self) -> Option<T> {
        let (owner, file) = self.state.preview.pending.take()?;
        match read_schedule(file) {
            Ok(next) => {
                self.state.preview.start(owner, TrialChange::Schedule);
                Some(next)
            }
            Err(message) => {
                owner.failed(message.to_string());
                None
            }
        }
    }

    pub fn cancel_schedule_preview(&mut self) {
        if self.testing_schedule() || self.state.preview.pending.is_some() {
            self.state.cancel_preview();
        }
    }
}

bind_global!(Editor, |client| client
    .get_data::<ClientState>()
    .is_some_and(|s| s.role.get() == Some(&ClientRole::Settings)));

impl Dispatch<Editor, ()> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        owner: &Editor,
        request: Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let preview = &mut state.preview;
        match request {
            Request::Inspect { path } => {
                if preview
                    .config
                    .as_ref()
                    .is_some_and(|p| p.as_os_str().as_encoded_bytes() == path)
                {
                    owner.current(preview.capture.into());
                    for name in &preview.connectors {
                        owner.connector(name.clone());
                    }
                }
            }
            Request::PreviewLayout { configuration } => {
                let mut p = configuration
                    .data::<Mutex<Proposal>>()
                    .expect("output proposal")
                    .lock()
                    .expect("shared state mutex is not poisoned");
                p.preview = Some(owner.clone());
            }
            Request::PreviewSchedule { settings } => {
                if preview.busy() || state.lock.is_some() {
                    owner.failed("Unlock the session and finish any other preview first.".into());
                } else {
                    preview.pending = Some((owner.clone(), settings));
                }
            }
            Request::Keep => {
                let Some(trial) = preview.trial.take_if(|t| &t.owner == owner) else {
                    return;
                };
                if Instant::now() >= trial.until {
                    preview.trial = Some(trial);
                    state.cancel_preview();
                    return;
                }
                match &trial.change {
                    TrialChange::Layout { before, after } => {
                        if let Err(e) = state.layout.save(&state.outputs, after) {
                            state.apply_layout(before);
                            owner.failed(format!("Layout restored. Could not save changes. {e}"));
                            return;
                        }
                    }
                    TrialChange::Schedule | TrialChange::Saving => {
                        // Keep the preview live while the editor validates and replaces config.yaml.
                        preview.trial = Some(Trial {
                            change: TrialChange::Saving,
                            ..trial
                        });
                    }
                }
                owner.kept();
            }
            Request::Revert => state.end_preview(owner),
            Request::Destroy => (),
        }
    }

    fn destroyed(state: &mut Self, _: ClientId, owner: &Editor, _: &()) {
        state.end_preview(owner);
    }
}

impl ProtocolState {
    fn end_preview(&mut self, owner: &Editor) {
        if let Some(t) = self.preview.trial.as_ref().filter(|t| &t.owner == owner) {
            if matches!(t.change, TrialChange::Saving) {
                // The file is authoritative even if the save failed or no watch is available.
                self.events.push_back(WlEvent::ReloadSettings);
                return;
            }
        } else if !self
            .preview
            .pending
            .as_ref()
            .is_some_and(|(o, _)| o == owner)
        {
            return;
        }
        self.cancel_preview();
    }
}
