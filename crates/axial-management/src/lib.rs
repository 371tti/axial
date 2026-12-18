use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
pub mod keys;
mod length;
pub use length::Length;
mod rect;
pub use rect::Rect;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub id: u64,
    pub name: String,
    pub title: String,
    pub app: String,
    pub process: String,
    pub pid: Option<u32>,
    pub kind: String,
    pub tag: String,
    pub rect: Rect,
    #[serde(flatten)]
    pub limits: SizeLimits,
    pub minimized: bool,
}

/// Pixel limits normalized when reading XDG hints, including the protocol size cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizeLimits {
    pub min: [u32; 2],
    pub max: [u32; 2],
}

impl Default for SizeLimits {
    fn default() -> Self {
        Self {
            min: [1; 2],
            max: [i32::MAX as u32; 2],
        }
    }
}

impl SizeLimits {
    pub fn axis(self, i: usize) -> [u32; 2] {
        [self.min[i], self.max[i]]
    }

    pub fn minimum_cells(self, grid: [u32; 2]) -> [u32; 2] {
        [0, 1].map(|i| self.min[i].div_ceil(grid[i]).max(1))
    }

    pub fn accepts(self, rect: Rect) -> bool {
        (0..2).all(|i| (self.min[i]..=self.max[i]).contains(&rect.size()[i]))
    }

    pub fn full(self, view: Rect, grid: [u32; 2]) -> Option<Rect> {
        view.grid_area(grid, self.minimum_cells(grid))
            .filter(|&r| self.accepts(r))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub revision: u64,
    pub viewport: usize,
    pub view: Rect,
    pub grid: [u32; 2],
    pub windows: Vec<Window>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tile {
    pub id: Option<u64>,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub revision: u64,
    pub viewport: usize,
    pub view: Rect,
    pub destination: Option<Rect>,
    pub tiles: Vec<Tile>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Execution {
    pub plan: Plan,
    pub command: String,
    pub history_limit: usize,
}

/// sRGB colors shared by the WM and command panel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub background: [f64; 3],
    pub text: [f64; 3],
    pub accent: [f64; 3],
    pub selection: [f64; 3],
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Palette(Option<Palette>),
    Context {
        history: Vec<String>,
        recent: Vec<u64>,
    },
    State(State),
    Applied,
    Rejected(String),
}

pub fn send(mut writer: impl std::io::Write, value: &impl Serialize) -> std::io::Result<()> {
    serde_json::to_writer(&mut writer, value)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

pub fn decode_execution(line: &[u8]) -> std::io::Result<Execution> {
    Ok(serde_json::from_slice(line)?)
}

impl State {
    pub fn window(&self, id: u64) -> Option<&Window> {
        self.windows.iter().find(|w| w.id == id)
    }

    /// Check the whole transaction before the WM touches placement or stacking.
    pub fn validate(&self, plan: &Plan) -> Result<(), &'static str> {
        if (plan.revision, plan.viewport, plan.view) != (self.revision, self.viewport, self.view) {
            return Err("Windows changed. Review the new preview and press Enter again.");
        }
        // A camera move previews the original window, even if its size is off-grid.
        if let Some(dest) = plan.destination {
            let [Tile { id: Some(id), rect }] = plan.tiles.as_slice() else {
                return Err("Invalid camera movement");
            };
            if self.window(*id).ok_or("Window closed")?.rect != *rect
                || dest != self.view.revealing(*rect, self.grid, None)
            {
                return Err("Invalid camera movement");
            }
            return Ok(());
        }
        let mut ids = std::collections::HashSet::new();
        for &Tile { id, rect } in &plan.tiles {
            if !rect.aligned(self.grid) {
                return Err("Invalid grid rectangle");
            }
            let Some(id) = id else { continue };
            if !ids.insert(id) {
                return Err("Duplicate window");
            }
            if !self.window(id).ok_or("Window closed")?.limits.accepts(rect) {
                return Err("Window size outside client constraints");
            }
        }
        if ids.is_empty() {
            return Err("Select a window");
        }
        Ok(())
    }
}
