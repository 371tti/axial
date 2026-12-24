use std::collections::{BTreeMap, HashSet};

use smithay::reexports::udev;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicalSeat {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<String>,
}

impl Default for PhysicalSeat {
    fn default() -> Self {
        Self {
            name: "seat0".into(),
            devices: Vec::new(),
        }
    }
}

pub fn validate_physical_seats(seats: &[PhysicalSeat]) -> Result<(), String> {
    if seats.is_empty() {
        return Err("physical_seats requires a primary seat".into());
    }
    let mut names = HashSet::new();
    for (i, seat) in seats.iter().enumerate() {
        let name = &seat.name;
        if !axial_management::control::valid_name(name)
            || name.starts_with("reserved-")
            || (i != 0 && name == "seat0")
            || !names.insert(name)
        {
            return Err(format!("Invalid, reserved or duplicate seat name {name:?}"));
        }
        let mut devices = HashSet::new();
        for path in &seat.devices {
            if device_key(path).is_none() || !devices.insert(path) {
                return Err(format!("Invalid or duplicate input device {path:?}"));
            }
        }
    }
    Ok(())
}

// Prefer a physical port over a product ID shared by identical keyboards.
fn device_key(path: &str) -> Option<(usize, &str)> {
    ["/dev/input/by-path/", "/dev/input/by-id/"]
        .into_iter()
        .enumerate()
        .find_map(|(rank, prefix)| {
            let file = path.strip_prefix(prefix)?;
            (file.contains("-event") && !file.contains(['/', '\0'])).then_some((rank, path))
        })
}

fn device_paths(device: &udev::Device) -> Vec<String> {
    let mut paths: Vec<_> = device
        .property_value("DEVLINKS")
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .split_ascii_whitespace()
        .filter_map(device_key)
        .collect();
    paths.sort_unstable();
    paths.into_iter().map(|(_, path)| path.to_owned()).collect()
}

#[derive(Clone, Default)]
pub struct InputDevice {
    pub name: String,
    pub paths: Vec<String>,
    pub keyboard: bool,
    pub pointer: bool,
}

pub fn input_devices(seats: &[PhysicalSeat]) -> std::io::Result<Vec<InputDevice>> {
    let assigned: HashSet<_> = seats.iter().flat_map(|s| &s.devices).collect();
    let mut devices = udev::Enumerator::new()?;
    devices.match_subsystem("input")?;
    let mut groups = BTreeMap::<String, InputDevice>::new();
    for device in devices.scan_devices()? {
        let links = device_paths(&device);
        let Some(path) = links
            .iter()
            .find(|p| assigned.contains(*p))
            .or_else(|| links.first())
        else {
            continue;
        };
        let has = |key: &str| device.property_value(key).is_some();
        let keyboard = has("ID_INPUT_KEYBOARD");
        let pointer =
            has("ID_INPUT_MOUSE") || has("ID_INPUT_TOUCHPAD") || has("ID_INPUT_POINTINGSTICK");
        if !(keyboard || pointer || has("ID_INPUT_KEY")) {
            continue;
        }
        // A keyboard's media keys and pointer can be separate event nodes.
        let group = device
            .property_value("LIBINPUT_DEVICE_GROUP")
            .and_then(|v| v.to_str())
            .unwrap_or(path);
        let entry = groups.entry(group.to_owned()).or_default();
        let name = device
            .attribute_value("device/name")
            .unwrap_or(device.sysname())
            .to_string_lossy();
        if entry.name.is_empty() || name.len() < entry.name.len() {
            entry.name = name.into_owned();
        }
        entry.keyboard |= keyboard;
        entry.pointer |= pointer;
        // Consumer and system keys may advertise the exact same event link.
        if !entry.paths.contains(path) {
            entry.paths.push(path.clone());
        }
    }
    let mut devices: Vec<_> = groups.into_values().collect();
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(devices)
}

pub(super) fn input_paths(sysname: &str) -> std::io::Result<Vec<String>> {
    let device = udev::Device::from_subsystem_sysname("input".into(), sysname.into())?;
    Ok(device_paths(&device))
}
