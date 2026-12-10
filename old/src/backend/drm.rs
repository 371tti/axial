//! Owns the libseat DRM device and its acquired Vulkan direct-display outputs.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    error::Error,
    os::fd::AsRawFd,
    path::PathBuf,
};

use smithay::{
    backend::{
        drm::{DrmDevice, DrmDeviceFd},
        session::{Session, libseat::LibSeatSession},
    },
    reexports::{
        drm::control::{self, Device as _},
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Transform},
};

use crate::{output::OutputInfo, vulkan::Vulkan};

pub struct DrmOutput {
    device: DrmDevice,
    vulkan: Vulkan,
    outputs: Vec<OutputInfo>,
    active: bool,
}

impl DrmOutput {
    pub fn new(session: &mut LibSeatSession, paths: &[PathBuf]) -> Result<Self, Box<dyn Error>> {
        Self::new_with_vulkan(session, paths, Vulkan::new)
    }

    #[cfg(feature = "debug-test")]
    pub fn new_for_self_test(
        session: &mut LibSeatSession,
        paths: &[PathBuf],
        validation_messages: crate::self_test::ValidationMessages,
    ) -> Result<Self, Box<dyn Error>> {
        Self::new_with_vulkan(session, paths, |paths| {
            Vulkan::new_for_self_test(paths, validation_messages)
        })
    }

    fn new_with_vulkan(
        session: &mut LibSeatSession,
        paths: &[PathBuf],
        create_vulkan: impl FnOnce(&[PathBuf]) -> Result<Vulkan, Box<dyn Error>>,
    ) -> Result<Self, Box<dyn Error>> {
        let layout = output_layout()?;
        let output_selection = output_selection()?;
        let global_max_refresh_hz = global_max_refresh_hz()?;
        let output_refresh_hz = output_refresh_hz()?;
        let mut vulkan = create_vulkan(paths)?;
        let fd = session.open(vulkan.drm_path(), OFlags::RDWR | OFlags::CLOEXEC)?;
        let drm_fd = DrmDeviceFd::new(DeviceFd::from(fd));
        let (device, _notifier) = DrmDevice::new(drm_fd, false)?;
        let mut outputs = Vec::new();
        let mut connected_names = BTreeSet::new();
        let mut next_x = 0;
        for connector in device.resource_handles()?.connectors() {
            let info = device.get_connector(*connector, false)?;
            if info.state() != control::connector::State::Connected || info.modes().is_empty() {
                continue;
            }
            let name = info.to_string();
            connected_names.insert(name.clone());
            if output_selection
                .as_ref()
                .is_some_and(|selected| !selected.contains(&name))
            {
                continue;
            }
            let (position, transform) = layout
                .get(&name)
                .copied()
                .unwrap_or(((next_x, 0), Transform::Normal));
            let max_refresh_hz = output_refresh_hz
                .get(&name)
                .copied()
                .or(global_max_refresh_hz);
            let output = vulkan.acquire_output(
                device.device_fd().as_raw_fd(),
                OutputInfo {
                    connector: u32::from(*connector),
                    name,
                    position,
                    transform,
                    size: (0, 0),
                    refresh: 0,
                },
                max_refresh_hz,
            )?;
            let logical = output.logical_size();
            next_x = next_x.max(position.0 + logical.0);
            log::info!(
                "using {}: scanout={}x{}, logical={}x{}, transform={:?} on {}",
                output.name,
                output.size.0,
                output.size.1,
                logical.0,
                logical.1,
                output.transform,
                vulkan.device_name()
            );
            outputs.push(output);
        }
        if let Some(selected) = &output_selection {
            let missing = selected
                .difference(&connected_names)
                .cloned()
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                return Err(format!(
                    "AXIAL_OUTPUTS names disconnected or unavailable connector(s): {}",
                    missing.join(", ")
                )
                .into());
            }
        }
        let unknown_refresh_caps = output_refresh_hz
            .keys()
            .filter(|name| !connected_names.contains(*name))
            .cloned()
            .collect::<Vec<_>>();
        if !unknown_refresh_caps.is_empty() {
            return Err(format!(
                "AXIAL_OUTPUT_REFRESH_HZ names disconnected or unavailable connector(s): {}",
                unknown_refresh_caps.join(", ")
            )
            .into());
        }
        if outputs.is_empty() {
            return Err("No connected DRM connector selected by AXIAL_OUTPUTS".into());
        }
        Ok(Self {
            device,
            vulkan,
            outputs,
            active: true,
        })
    }

    pub fn outputs(&self) -> &[OutputInfo] {
        &self.outputs
    }
    pub fn is_active(&self) -> bool {
        self.vulkan.is_active()
    }
    pub fn draw(&mut self, wm: &crate::wm::WindowManager) -> Result<(), Box<dyn Error>> {
        self.vulkan.draw(wm)
    }

    #[cfg(feature = "debug-test")]
    pub fn draw_self_test(
        &mut self,
        wm: &crate::wm::WindowManager,
    ) -> Result<Vec<crate::self_test::FrameCapture>, Box<dyn Error>> {
        self.vulkan.draw_self_test(wm)
    }

    #[cfg(feature = "debug-test")]
    pub fn take_validation_messages(&mut self) -> Vec<(&'static str, String)> {
        self.vulkan.take_validation_messages()
    }

    pub fn pause(&mut self) -> Result<(), Box<dyn Error>> {
        let result = self.vulkan.pause();
        if self.active {
            self.device.pause();
            self.active = false;
        }
        result
    }

    pub fn resume(&mut self) -> Result<(), Box<dyn Error>> {
        self.device.activate(false)?;
        self.active = true;
        self.outputs = self.vulkan.resume()?;
        Ok(())
    }
}

fn output_selection() -> Result<Option<BTreeSet<String>>, Box<dyn Error>> {
    let value = match std::env::var("AXIAL_OUTPUTS") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut names = BTreeSet::new();
    for name in value.split(',').map(str::trim) {
        if name.is_empty() {
            return Err("AXIAL_OUTPUTS must be a comma-separated list of connector names".into());
        }
        if !names.insert(name.to_owned()) {
            return Err(format!("AXIAL_OUTPUTS contains duplicate connector {name}").into());
        }
    }
    Ok(Some(names))
}

fn global_max_refresh_hz() -> Result<Option<u32>, Box<dyn Error>> {
    let value = match std::env::var("AXIAL_MAX_REFRESH_HZ") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let hz = value.parse::<u32>()?;
    if hz == 0 {
        return Err("AXIAL_MAX_REFRESH_HZ must be greater than zero".into());
    }
    Ok(Some(hz))
}

fn output_refresh_hz() -> Result<BTreeMap<String, u32>, Box<dyn Error>> {
    let value = match std::env::var("AXIAL_OUTPUT_REFRESH_HZ") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.into()),
    };
    let mut refresh_caps = BTreeMap::new();
    for entry in value.split(';') {
        let (name, refresh) = entry
            .split_once('=')
            .ok_or("AXIAL_OUTPUT_REFRESH_HZ entries must be NAME=HZ separated by semicolons")?;
        let name = name.trim();
        if name.is_empty() {
            return Err("AXIAL_OUTPUT_REFRESH_HZ connector names must not be empty".into());
        }
        let hz = refresh.trim().parse::<u32>()?;
        if hz == 0 {
            return Err("AXIAL_OUTPUT_REFRESH_HZ values must be greater than zero".into());
        }
        if refresh_caps.insert(name.to_owned(), hz).is_some() {
            return Err(
                format!("AXIAL_OUTPUT_REFRESH_HZ contains duplicate connector {name}").into(),
            );
        }
    }
    Ok(refresh_caps)
}

impl Drop for DrmOutput {
    fn drop(&mut self) {
        let _ = self.pause();
    }
}

fn output_layout() -> Result<HashMap<String, ((i32, i32), Transform)>, Box<dyn Error>> {
    let mut layout = HashMap::new();
    let value = std::env::var("AXIAL_OUTPUT_LAYOUT").unwrap_or_default();
    for entry in value.split(';').filter(|entry| !entry.is_empty()) {
        let (name, coordinates) = entry
            .split_once('=')
            .ok_or("AXIAL_OUTPUT_LAYOUT entry must be NAME=X,Y,ROTATION")?;
        let values = coordinates.split(',').collect::<Vec<_>>();
        if name.is_empty() || values.len() != 3 {
            return Err("AXIAL_OUTPUT_LAYOUT entry must be NAME=X,Y,ROTATION".into());
        }
        let position = (values[0].parse::<i32>()?, values[1].parse::<i32>()?);
        let transform = match values[2].parse::<u16>()? {
            0 => Transform::Normal,
            90 => Transform::_90,
            180 => Transform::_180,
            270 => Transform::_270,
            _ => return Err("AXIAL_OUTPUT_LAYOUT rotation must be 0, 90, 180 or 270".into()),
        };
        layout.insert(name.to_owned(), (position, transform));
    }
    Ok(layout)
}
