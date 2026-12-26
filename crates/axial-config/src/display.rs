//! Snapshot used by the Settings GPU picker. Discovery stays in the compositor.
use serde::{Deserialize, Serialize};
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// Native panel order before applying the output transform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Subpixel {
    Rgb,
    Bgr,
    Vrgb,
    Vbgr,
    None,
}

#[derive(Serialize, Deserialize)]
pub struct DisplayChoices {
    pub ports: Result<Vec<DisplayChoice>, String>,
    pub gpus: Result<Vec<GpuChoice>, String>,
}

#[derive(Serialize, Deserialize)]
pub struct DisplayChoice {
    pub name: String,
    pub qualified: String,
    /// Preferred width, height and refresh in mHz, or the DRM mode error.
    pub mode: Result<[u32; 3], String>,
    pub refresh_rates: Vec<u32>,
}

impl DisplayChoice {
    pub fn matches(&self, name: &str) -> bool {
        self.name == name || self.qualified == name
    }
}

/// An editable render adapter, independent of the Vulkan instance used for discovery.
#[derive(Serialize, Deserialize)]
pub struct GpuChoice {
    pub name: String,
    pub description: String,
    pub ports: Vec<String>,
    pub path: PathBuf,
    pub nodes: [Option<u64>; 2],
}

impl GpuChoice {
    pub fn matches(&self, path: &Path) -> bool {
        path.metadata()
            .is_ok_and(|m| self.nodes.contains(&Some(m.rdev())))
    }
}
