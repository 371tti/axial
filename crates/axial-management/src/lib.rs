use serde::{Deserialize, Serialize};

pub mod command;
pub mod control;
#[cfg(target_os = "linux")]
pub mod keys;

mod input;
pub use input::{Decorations, KeyboardConfig};
mod length;
pub use length::Length;
mod window;
pub use window::{CloseMode, Fill, WindowAction, WindowChange};
mod position;
pub use position::InitialPosition;
mod rect;
pub use rect::Rect;

/// Host defaults only. Input and display permissions are always explicit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpDefaults {
    pub cursor_duration_ms: u16,
    pub idle_timeout_secs: u32,
}

impl Default for McpDefaults {
    fn default() -> Self {
        Self {
            cursor_duration_ms: 0,
            idle_timeout_secs: 300,
        }
    }
}

impl McpDefaults {
    pub fn validate(self) -> Result<(), &'static str> {
        if self.cursor_duration_ms > 1000 {
            return Err("mcp_defaults.cursor_duration_ms must be 0 to 1000");
        }
        if self.idle_timeout_secs == 0 {
            return Err("mcp_defaults.idle_timeout_secs must be at least 1");
        }
        Ok(())
    }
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
    /// Transient parent and whether the parent must yield focus to this window.
    pub parent: Option<(u64, bool)>,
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub revision: u64,
    pub viewport: usize,
    pub viewports: Vec<(usize, String)>,
    pub view: Rect,
    pub grid: [u32; 2],
    pub initial_position: InitialPosition,
    pub windows: Vec<Window>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tile {
    pub id: Option<u64>,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub revision: u64,
    pub view: Rect,
    pub kind: PlanKind,
    pub tiles: Vec<Tile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanKind {
    Layout,
    Place,
    Move(Rect),
    Window(WindowAction),
    Session(SessionCommand),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionCommand {
    Info(u64),
    Stats(usize),
    Blur(Option<u64>, BlurMode),
    WindowPriority(u64, Option<i32>),
    ViewportPriority(usize, Option<i32>),
    Settings,
    Reload,
    DebugDamage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlurMode {
    Auto,
    Off,
    On,
    Radius(u16),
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
pub enum PanelRequest {
    Execute(Execution),
    StopStats,
    Cancel,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Execution {
    pub revision: u64,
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
pub enum InputOwner {
    Text(String),
    Keyboard(String),
    Pointer(String),
    Both(String),
}

/// One read-only snapshot for the local panel. Changes to input routing and
/// client resources do not invalidate placement previews.
#[derive(Debug, Serialize, Deserialize)]
pub struct WindowInfo {
    pub window: Window,
    pub executable: Option<String>,
    pub viewports: Vec<String>,
    pub focused_by: Vec<String>,
    pub xwayland: bool,
    pub single_seat: bool,
    pub input_owner: Option<InputOwner>,
    pub client_windows: usize,
    pub client_surfaces: usize,
    pub buffer_size: Option<[u32; 2]>,
}

/// One viewport's lifetime counters and the last complete sampling interval.
/// Statistics never participate in layout revisions.
#[derive(Debug, Serialize, Deserialize)]
pub struct ViewportStats {
    pub viewport: usize,
    pub name: String,
    pub size: [u32; 2],
    pub refresh_millihz: Option<u32>,
    pub submitted: u64,
    pub completed: u64,
    pub discarded: u64,
    pub presented: Option<u64>,
    pub last_flip_ms: Option<f64>,
    pub last_latency_ms: Option<f64>,
    pub sample: Option<StatsSample>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StatsSample {
    pub seconds: f64,
    pub frames: u64,
    pub timing: Option<FrameStats>,
}

/// Durations are elapsed milliseconds per completed composition.
#[derive(Debug, Serialize, Deserialize)]
pub struct FrameStats {
    pub layout_ms: f64,
    pub list_ms: f64,
    pub record_ms: f64,
    pub submit_ms: f64,
    pub gpu_ms: Option<f64>,
    pub gpu_p95_ms: Option<f64>,
    pub redraw_percent: f64,
    pub draw_calls: f64,
    pub replayed: u64,
    pub upload_bytes: u64,
    pub copy_bytes: u64,
    pub reasons: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Palette(Option<Palette>),
    Context {
        history: Vec<String>,
        recent: Vec<u64>,
    },
    State(State),
    Info(Box<WindowInfo>),
    Stats {
        report: Box<ViewportStats>,
        periodic: bool,
    },
    StatsStopped {
        viewport: usize,
        reason: String,
    },
    Applied,
    Rejected(String),
}

pub fn send(mut writer: impl std::io::Write, value: &impl Serialize) -> std::io::Result<()> {
    serde_json::to_writer(&mut writer, value)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

impl State {
    pub fn window(&self, id: u64) -> Option<&Window> {
        self.windows.iter().find(|w| w.id == id)
    }

    pub fn action_rect(&self, w: &Window, action: WindowAction) -> Result<Rect, &'static str> {
        if action == WindowAction::Restore && w.minimized {
            let rect = self.initial_position.place(
                self.view,
                self.grid,
                w.rect.size(),
                w.parent.is_some(),
                self.windows.iter().filter(|w| !w.minimized).map(|w| w.rect),
            );
            if w.fill
                .is_some_and(|fill| fill.moved(w.rect, rect).is_none())
            {
                return Err("Restore rectangle outside World");
            }
            return Ok(rect);
        }
        action
            .change(w.fill, w.minimized)
            .target(w.fill, w.rect, || w.limits.full(self.view, self.grid))
            .map(|(rect, _)| rect)
            .ok_or("Window cannot fill this viewport")
    }
}

/// Back-to-front transient family and the topmost modal descendant.
/// Each window supplies at most one parent. Ignoring the root's parent keeps
/// the group unique even when a client supplies a cycle.
pub fn activation_group<I: Copy + Eq + std::hash::Hash>(
    id: I,
    links: impl Iterator<Item = (I, I, bool)>,
) -> (Vec<I>, I) {
    let mut children = std::collections::HashMap::<_, Vec<_>>::new();
    for (parent, child, modal) in links {
        if child != id {
            children.entry(parent).or_default().push((child, modal));
        }
    }
    let mut focus = id;
    let mut group = vec![id];
    let mut i = 0;
    while i < group.len() {
        let parent = group[i];
        if let Some(kids) = children.remove(&parent) {
            if focus == parent
                && let Some(&(modal, _)) = kids.iter().rev().find(|(_, modal)| *modal)
            {
                focus = modal;
            }
            group.extend(kids.into_iter().map(|(child, _)| child));
        }
        i += 1;
    }
    (group, focus)
}

#[test]
fn cyclic_parents_raise_each_window_once_and_keep_the_modal_on_top() {
    let links = [(3, 1, true), (1, 2, false), (1, 3, true)];
    assert_eq!(activation_group(1, links.into_iter()), (vec![1, 2, 3], 3));
}
