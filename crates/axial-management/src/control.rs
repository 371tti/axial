//! Local Control API. Only the fields selected here cross the socket to scripts and MCP.
use super::{Plan, Rect, State, Tile};
use serde::{Deserialize, Serialize};

/// Major version of the stable wire contract, independent of the package version.
pub const VERSION: &str = "1";

// A byte can expand to six bytes in a JSON string. Include the target header.
pub const LINE_LIMIT: usize = 6 * 4000 + 128;

pub fn valid_text(text: &str) -> bool {
    (1..=4000).contains(&text.len()) && !text.contains('\0')
}

pub fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Camera metadata only. No Seat state or capture authority is included.
#[derive(Serialize, Deserialize)]
pub struct ViewportInfo {
    pub name: String,
    pub physical: bool,
    pub size: [u32; 2],
    pub origin: [i64; 2],
    pub zoom: f64,
    /// [[left, bottom], [width, height]] in World coordinates at the target zoom.
    pub visible: [[f64; 2]; 2],
}

#[derive(Serialize, Deserialize)]
pub struct Windows {
    view: Rect,
    grid: [u32; 2],
    windows: Vec<Window>,
}

#[derive(Serialize, Deserialize)]
struct Window {
    id: u64,
    app: String,
    title: String,
    rect: Rect,
    minimized: bool,
    min: [u32; 2],
    max: [u32; 2],
}

impl From<State> for Windows {
    fn from(state: State) -> Self {
        Self {
            view: state.view,
            grid: state.grid,
            windows: state
                .windows
                .into_iter()
                .map(|w| Window {
                    id: w.id,
                    app: w.app,
                    title: w.title,
                    rect: w.rect,
                    minimized: w.minimized,
                    min: w.limits.min,
                    max: w.limits.max,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct WmcResult {
    destination: Option<Rect>,
    tiles: Vec<Tile>,
}

impl From<Plan> for WmcResult {
    fn from(plan: Plan) -> Self {
        Self {
            destination: plan.destination(),
            tiles: plan.tiles,
        }
    }
}
