use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub origin: [i64; 2],
    pub size: [u32; 2],
}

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
    pub min: [u32; 2],
    pub max: [u32; 2],
    pub minimized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub revision: u64,
    pub viewport: usize,
    pub view: Rect,
    pub zoom: f64,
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
    pub destination: Option<[i64; 2]>,
    pub tiles: Vec<Tile>,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    State(State),
    Applied,
    Rejected(String),
}

pub fn send(mut writer: impl std::io::Write, value: &impl Serialize) -> std::io::Result<()> {
    serde_json::to_writer(&mut writer, value)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

pub fn decode_plan(line: &[u8]) -> std::io::Result<Plan> {
    Ok(serde_json::from_slice(line)?)
}

impl State {
    /// Check the whole transaction before the WM touches placement or stacking.
    pub fn validate(&self, plan: &Plan) -> Result<(), &'static str> {
        if (plan.revision, plan.viewport, plan.view) != (self.revision, self.viewport, self.view) {
            return Err("Windows changed. Review the new preview and press Enter again.");
        }
        let aligned = |i: usize, x: i64| x.rem_euclid(self.grid[i].into()) == 0;
        let mut ids = std::collections::HashSet::new();
        for tile in &plan.tiles {
            let rect = tile.rect;
            let window = if let Some(id) = tile.id {
                if !ids.insert(id) {
                    return Err("Duplicate window");
                }
                Some(
                    self.windows
                        .iter()
                        .find(|w| w.id == id)
                        .ok_or("Window closed")?,
                )
            } else {
                None
            };
            if let Some(dest) = plan.destination {
                if plan.tiles.len() != 1
                    || window.is_none_or(|w| w.rect != rect)
                    || (0..2).any(|i| {
                        !aligned(i, dest[i])
                            || dest[i].checked_add(self.view.size[i].into()).is_none()
                    })
                {
                    return Err("Invalid camera movement");
                }
                continue;
            }
            for i in 0..2 {
                let size = rect.size[i];
                if !aligned(i, rect.origin[i])
                    || size == 0
                    || !size.is_multiple_of(self.grid[i])
                    || rect.origin[i].checked_add(size.into()).is_none()
                {
                    return Err("Invalid grid rectangle");
                }
                if let Some(w) = window
                    && (size > i32::MAX as u32
                        || size < w.min[i]
                        || (w.max[i] != 0 && size > w.max[i]))
                {
                    return Err("Window size outside client constraints");
                }
            }
        }
        if ids.is_empty() {
            return Err("Select a window");
        }
        Ok(())
    }
}
