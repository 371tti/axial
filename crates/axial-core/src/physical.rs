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
    let Some(primary) = seats.first() else {
        return Err("physical_seats requires a primary seat".into());
    };
    if !primary.devices.is_empty() {
        return Err(
            "The first seat receives all unassigned devices. Omit its devices list.".into(),
        );
    }
    let mut names = HashSet::new();
    let mut devices = HashSet::new();
    for (i, seat) in seats.iter().enumerate() {
        let name = &seat.name;
        if !axial_management::control::valid_name(name)
            || name.starts_with("reserved-")
            || (i != 0 && name == "seat0")
            || !names.insert(name)
        {
            return Err(format!("Invalid, reserved or duplicate seat name {name:?}"));
        }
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

fn device_path(device: &udev::Device) -> Option<&str> {
    device
        .property_value("DEVLINKS")?
        .to_str()?
        .split_ascii_whitespace()
        .filter_map(device_key)
        .min()
        .map(|(_, path)| path)
}

pub fn input_devices() -> std::io::Result<BTreeMap<String, String>> {
    let mut devices = udev::Enumerator::new()?;
    devices.match_subsystem("input")?;
    let mut names = BTreeMap::new();
    for device in devices.scan_devices()? {
        if ![
            "ID_INPUT_KEY",
            "ID_INPUT_KEYBOARD",
            "ID_INPUT_MOUSE",
            "ID_INPUT_TOUCHPAD",
            "ID_INPUT_POINTINGSTICK",
        ]
        .iter()
        .any(|key| device.property_value(key).is_some())
        {
            continue;
        }
        if let Some(path) = device_path(&device) {
            let name = device
                .attribute_value("device/name")
                .unwrap_or(device.sysname());
            names.insert(path.to_owned(), name.to_string_lossy().into_owned());
        }
    }
    Ok(names)
}

pub(super) fn assignment(seats: &[PhysicalSeat], sysname: &str) -> std::io::Result<usize> {
    let device = udev::Device::from_subsystem_sysname("input".into(), sysname.into())?;
    let Some(path) = device_path(&device) else {
        return Ok(0);
    };
    Ok(seats
        .iter()
        .position(|seat| seat.devices.iter().any(|d| d == path))
        .unwrap_or(0))
}
