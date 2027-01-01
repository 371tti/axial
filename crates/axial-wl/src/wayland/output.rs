//! Desktop output publication and the lifetime of physical connectors.
use super::{
    CaptureSource, DisplayHandle, GlobalId, ProtocolState, WaylandControl, layout, surface,
};
use smithay::{
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    utils::Transform,
};
use std::error::Error;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OutputMode {
    pub width: u32,
    pub height: u32,
    pub refresh_millihz: u32,
    pub subpixel: Subpixel,
}

impl OutputMode {
    pub const fn new(width: u32, height: u32, refresh_millihz: u32) -> Self {
        Self {
            width,
            height,
            refresh_millihz,
            subpixel: Subpixel::Unknown,
        }
    }

    pub(super) fn create(
        self,
        name: &str,
        model: &str,
        position: (i32, i32),
        transform: Transform,
    ) -> Result<Output, Box<dyn Error>> {
        let width: i32 = self.width.try_into()?;
        let height: i32 = self.height.try_into()?;
        let refresh: i32 = self.refresh_millihz.try_into()?;
        if width <= 0 || height <= 0 || refresh <= 0 {
            return Err("Wayland output mode must be positive".into());
        }
        let output = Output::new(
            name.to_owned(),
            PhysicalProperties {
                serial_number: String::new(),
                size: (0, 0).into(),
                subpixel: self.subpixel,
                make: "Axial".into(),
                model: model.to_owned(),
            },
        );
        let mode = Mode {
            size: (width, height).into(),
            refresh,
        };
        output.set_preferred(mode);
        output.change_current_state(
            Some(mode),
            Some(transform),
            Some(Scale::Integer(1)),
            Some(position.into()),
        );
        Ok(output)
    }
}

// The connector index survives hotplug. Keep its last placement and any
// outstanding feedback until Runtime retires the submission or flip.
pub(super) struct PhysicalOutput {
    pub(super) monitor: Output,
    global: Option<GlobalId>,
    pub(super) frames: surface::Frames,
}

impl PhysicalOutput {
    pub(super) fn new(display: &DisplayHandle, monitor: Output) -> Self {
        Self {
            global: Some(monitor.create_global::<ProtocolState>(display)),
            monitor,
            frames: Default::default(),
        }
    }

    pub(super) fn connected(&self) -> Option<&Output> {
        self.global.as_ref().map(|_| &self.monitor)
    }
}

pub(super) fn connected(outputs: &[PhysicalOutput]) -> impl Iterator<Item = (usize, &Output)> {
    outputs
        .iter()
        .enumerate()
        .filter_map(|(i, o)| Some((i, o.connected()?)))
}

impl ProtocolState {
    pub(super) fn desktop_outputs(&self) -> impl Iterator<Item = &Output> {
        self.outputs
            .iter()
            .filter_map(PhysicalOutput::connected)
            .chain(self.viewport_outputs.values().map(|(output, _)| output))
    }

    pub(super) fn monitor(&self, source: CaptureSource) -> Option<&Output> {
        match source {
            CaptureSource::Physical(i) => self.outputs[i].connected(),
            CaptureSource::Virtual(i) => Some(&self.viewport_outputs[&i].0),
            CaptureSource::Window(_) | CaptureSource::Cursor(_) => None,
        }
    }

    #[cfg(axial_smithay)]
    pub(super) fn retire_output(&mut self, global: GlobalId) {
        self.retired_outputs.retire(&self.display, global);
    }

    #[cfg(not(axial_smithay))]
    pub(super) fn retire_output(&mut self, global: GlobalId) {
        // A client may have already sent wl_registry.bind before receiving
        // global_remove. Keep that bind valid while the notification travels.
        self.display.disable_global::<Self>(global.clone());
        self.retired_outputs.push_back((
            std::time::Instant::now() + std::time::Duration::from_secs(5),
            global,
        ));
    }
}

impl WaylandControl {
    pub fn primary_output_name(&self) -> String {
        self.state.outputs[0].monitor.name()
    }

    pub fn add_output(&mut self, name: &str, mode: OutputMode) -> Result<usize, Box<dyn Error>> {
        let state = &mut self.state;
        state.cancel_preview();
        let index = state.outputs.len();
        let position = if let Some(pos) = state.layout.position(name) {
            pos
        } else {
            let x = connected(&state.outputs)
                .map(|(_, o)| {
                    i64::from(o.current_location().x) + i64::from(layout::logical_size(o).w)
                })
                .max()
                .unwrap_or(0);
            (x.try_into()?, 0)
        };
        let monitor = mode.create(name, name, position, state.layout.orientation(name))?;
        state
            .outputs
            .push(PhysicalOutput::new(&state.display, monitor));
        state.publish_capture(CaptureSource::Physical(index));
        state.layout_changed(index);
        Ok(index)
    }

    pub fn disconnect_output(&mut self, index: usize) {
        self.state.cancel_preview();
        if let Some(lock) = &mut self.state.lock {
            lock.disconnect(index);
        }
        let connector = &mut self.state.outputs[index];
        let global = connector
            .global
            .take()
            .expect("output global is registered before removal");
        let monitor = connector.monitor.clone();
        let source = CaptureSource::Physical(index);
        self.leave_output(source, &monitor);
        self.state.stop_source(source);
        self.state.workspace_leave_output(&monitor);
        self.state.retire_output(global);
        self.state.close_layers(&monitor);
        self.state.layout_changed(index);
    }

    pub fn reconnect_output(
        &mut self,
        index: usize,
        mode: OutputMode,
    ) -> Result<(), Box<dyn Error>> {
        let state = &mut self.state;
        state.cancel_preview();
        let connector = &mut state.outputs[index];
        let previous = &connector.monitor;
        let name = previous.name();
        let monitor = mode.create(
            &name,
            &name,
            previous.current_location().into(),
            previous.current_transform(),
        )?;
        assert!(
            connector.global.is_none(),
            "cannot reconnect published output {index}"
        );
        connector.global = Some(monitor.create_global::<ProtocolState>(&state.display));
        connector.monitor = monitor;
        state.publish_capture(CaptureSource::Physical(index));
        state.layout_changed(index);
        Ok(())
    }

    pub fn publish_viewport(&mut self, index: usize, name: &str, [w, h]: [u32; 2]) {
        let mode = OutputMode::new(w, h, self.output_refresh_millihz(0));
        let output = mode
            .create(
                &format!("Axial-view-{name}"),
                &format!("Viewport {name}"),
                (0, 0),
                Transform::Normal,
            )
            .expect("viewport has a valid output mode");
        let state = &mut self.state;
        assert!(
            !state.viewport_outputs.contains_key(&index),
            "virtual output for viewport {index} was already published"
        );
        let global = output.create_global::<ProtocolState>(&state.display);
        state.viewport_outputs.insert(index, (output, global));
        state.publish_capture(CaptureSource::Virtual(index));
        state.desktop_changed();
    }

    pub fn unpublish_viewport(&mut self, index: usize) {
        let source = CaptureSource::Virtual(index);
        if let Some((output, global)) = self.state.viewport_outputs.remove(&index) {
            self.leave_output(source, &output);
            self.state.workspace_leave_output(&output);
            self.state.close_layers(&output);
            self.state.retire_output(global);
            self.state.desktop_changed();
        }
        self.state.stop_source(source);
    }

    /// Release retired globals even if no Wayland client sends another request.
    #[cfg(axial_smithay)]
    pub fn expire_outputs(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        // Retiring a global can disconnect a client outside request dispatch.
        // Run the destructors even when no more socket events are forthcoming.
        if !self.state.retired_outputs.dead.is_empty() {
            let dead = std::mem::take(&mut self.state.retired_outputs.dead);
            self.clients.retain(|client| !dead.contains(client));
            for client in dead {
                self.finish_disconnect(client);
            }
            if !self.state.events.is_empty() {
                return Some(now);
            }
        }
        self.state.retired_outputs.expire(&self.state.display, now)
    }

    #[cfg(not(axial_smithay))]
    pub fn expire_outputs(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        while let Some((_, global)) = self
            .state
            .retired_outputs
            .pop_front_if(|(deadline, _)| *deadline <= now)
        {
            self.state.display.remove_global::<ProtocolState>(global);
        }
        self.state.retired_outputs.front().map(|&(at, _)| at)
    }
}

#[test]
fn outputs_expire_without_client_traffic() -> Result<(), Box<dyn Error>> {
    let mut wl = WaylandControl::for_test()?;
    wl.publish_viewport(1, "scratch", [100, 80]);
    let output = wl.state.viewport_outputs[&1].1.clone();
    let handle = wl.display_handle().backend_handle();
    let before = std::time::Instant::now();
    wl.unpublish_viewport(1);
    #[cfg(axial_smithay)]
    assert_eq!(wl.expire_outputs(before), None);
    #[cfg(not(axial_smithay))]
    {
        let deadline = wl.expire_outputs(before).expect("bind grace period");
        assert!(deadline >= before + std::time::Duration::from_secs(5));
        assert!(handle.global_info(output.clone())?.disabled);
        assert_eq!(
            wl.expire_outputs(deadline + std::time::Duration::from_secs(1)),
            None
        );
    }
    assert!(handle.global_info(output).is_err());
    Ok(())
}
