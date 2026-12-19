use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
pub mod keys;
// A byte can expand to six bytes in a JSON string. Include the target header.
pub const SEAT_LINE_LIMIT: usize = 6 * 4000 + 128;

pub fn valid_text(text: &str) -> bool {
    (1..=4000).contains(&text.len()) && !text.contains('\0')
}

mod length;
pub use length::Length;
mod window;
pub use window::{CloseMode, Fill, WindowAction, WindowChange};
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
    pub fill: Option<Fill>,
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
    pub kind: PlanKind,
    pub tiles: Vec<Tile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanKind {
    Layout,
    Place,
    Move(Rect),
    Window(WindowAction),
}

impl Plan {
    pub fn destination(&self) -> Option<Rect> {
        match self.kind {
            PlanKind::Move(rect) => Some(rect),
            _ => None,
        }
    }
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

impl Default for Palette {
    fn default() -> Self {
        Self {
            background: [0.047, 0.063, 0.094],
            text: [0.95, 0.97, 1.0],
            accent: [0.43, 0.84, 0.98],
            selection: [0.18, 0.35, 0.62],
        }
    }
}

/// Explicit UI settings take precedence over the current desktop palette.
#[derive(Debug, PartialEq)]
pub struct UiStyle {
    pub font: String,
    pub background: Option<[f64; 3]>,
    pub text: Option<[f64; 3]>,
    pub accent: Option<[f64; 3]>,
    pub selection: Option<[f64; 3]>,
}

impl Default for UiStyle {
    fn default() -> Self {
        Self {
            font: "Sans".into(),
            background: None,
            text: None,
            accent: None,
            selection: None,
        }
    }
}

impl UiStyle {
    pub fn colors(&self, desktop: Option<Palette>) -> Palette {
        let base = desktop.unwrap_or_default();
        Palette {
            background: self.background.unwrap_or(base.background),
            text: self.text.unwrap_or(base.text),
            accent: self.accent.unwrap_or(base.accent),
            selection: self.selection.unwrap_or(base.selection),
        }
    }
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

    pub fn action_rect(&self, w: &Window, action: WindowAction) -> Result<Rect, &'static str> {
        action
            .change(w.fill, w.minimized)
            .target(w.fill, w.rect, || w.limits.full(self.view, self.grid))
            .map(|(rect, _)| rect)
            .ok_or("Window cannot fill this viewport")
    }

    /// Check the whole transaction before the WM touches placement or stacking.
    pub fn validate(&self, plan: &Plan) -> Result<(), &'static str> {
        if (plan.revision, plan.viewport, plan.view) != (self.revision, self.viewport, self.view) {
            return Err("Windows changed. Review the new preview and press Enter again.");
        }
        if plan.kind != PlanKind::Layout {
            let [Tile { id: Some(id), rect }] = plan.tiles.as_slice() else {
                return Err("Expected one window");
            };
            let w = self.window(*id).ok_or("Window closed")?;
            match plan.kind {
                PlanKind::Move(dest) => {
                    return (*rect == w.rect
                        && dest == self.view.revealing(w.rect, self.grid, None))
                    .then_some(())
                    .ok_or("Invalid camera movement");
                }
                PlanKind::Window(action) => {
                    return (*rect == self.action_rect(w, action)?)
                        .then_some(())
                        .ok_or("Invalid window operation");
                }
                _ => {
                    if let Some(fill) = w.fill
                        && (rect.size() != w.rect.size() || fill.moved(w.rect, *rect).is_none())
                    {
                        return Err("Invalid move of a maximized or fullscreen window");
                    }
                }
            }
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
