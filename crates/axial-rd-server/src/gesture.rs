//! Convert cumulative video-space touch gestures into existing Seat commands.
use anyhow::{Context, Result};
use axial_desktop::{CameraCommand, Seat};
use axial_management::{Rect, control::Windows};

pub struct Camera {
    anchor: [f64; 2],
    grid: [u32; 2],
    start_scale: f64,
    scale: f64,
    moved: [i64; 2],
}

impl Camera {
    pub fn new(at: [f64; 2], extent: [u32; 2], grid: [u32; 2], scale: f64) -> Self {
        Self {
            anchor: [0, 1].map(|i| at[i] - f64::from(extent[i]) / 2.),
            grid,
            start_scale: scale,
            scale,
            moved: [0; 2],
        }
    }

    // Axial zooms around the center. Pan by the difference so the point under
    // the fingers follows their midpoint, to the nearest grid cell.
    fn displacement(&self, delta: [f64; 2], scale: f64) -> [i64; 2] {
        [0, 1].map(|i| {
            let world = self.anchor[i] / self.start_scale - (self.anchor[i] + delta[i]) / scale;
            let cell = f64::from(self.grid[i]);
            let snapped = (world / cell).round() * cell;
            (if i == 0 { snapped } else { -snapped }) as i64
        })
    }

    pub async fn transform(&mut self, seat: &mut Seat, delta: [f64; 2], factor: f64) -> Result<()> {
        let scale = (self.start_scale * factor).clamp(0.05, 20.);
        let moved = self.displacement(delta, scale);
        if moved != self.moved {
            let pan = [0, 1].map(|i| moved[i] - self.moved[i]);
            seat.set_camera(CameraCommand::Pan(pan)).await?;
            self.moved = moved;
        }
        if scale != self.scale {
            seat.set_camera(CameraCommand::Zoom(scale)).await?;
            self.scale = scale;
        }
        Ok(())
    }
}

pub struct Window {
    id: u64,
    rect: Rect,
    scale: f64,
    grid: [u32; 2],
    min: [u32; 2],
    max: [u32; 2],
    moved: [i64; 2],
    size: [u32; 2],
}

impl Window {
    pub fn pick(scene: Windows, at: [f64; 2], scale: f64) -> Option<Self> {
        let center = scene.view.size().map(|n| f64::from(n) / 2.);
        let point = [0, 1].map(|i| center[i] + (at[i] - center[i]) / scale);
        // The list is back to front. Compare relative coordinates so that
        // a distant World origin never costs precision within the viewport.
        let hit = scene.windows.into_iter().rev().find(|win| {
            let top_left = [
                i128::from(win.rect.origin()[0]) - i128::from(scene.view.origin()[0]),
                i128::from(scene.view.end()[1]) - i128::from(win.rect.end()[1]),
            ];
            !win.minimized
                && (0..2).all(|i| {
                    let local = point[i] - top_left[i] as f64;
                    (0. ..f64::from(win.rect.size()[i])).contains(&local)
                })
        })?;
        Some(Self {
            id: hit.id,
            rect: hit.rect,
            scale,
            grid: scene.grid,
            min: hit.limits.minimum_cells(scene.grid),
            max: [0, 1].map(|i| hit.limits.max[i] / scene.grid[i]),
            moved: [0; 2],
            size: hit.rect.size(),
        })
    }

    // Only numeric arguments and the ID selected on the host enter WMC.
    pub fn place(&mut self, [x, y]: [f64; 2]) -> Result<Option<String>> {
        let movement = [0, 1].map(|i| {
            let cell = f64::from(self.grid[i]);
            (([x, -y][i] / self.scale / cell).round() * cell) as i64
        });
        if movement == self.moved {
            return Ok(None);
        }
        let rect = self.rect.translated(movement).context("World overflow")?;
        self.moved = movement;
        let [x, y] = rect.origin();
        Ok(Some(format!("place #{} {x} {y}", self.id)))
    }

    pub fn resize(&mut self, delta: [f64; 2]) -> Option<String> {
        let size = [0, 1].map(|i| {
            let px = f64::from(self.rect.size()[i]) + delta[i] / self.scale;
            let cells = (px / f64::from(self.grid[i])).round() as u32;
            // Let WMC report impossible constraints (e.g. a fixed-size app).
            cells.min(self.max[i]).max(self.min[i]) * self.grid[i]
        });
        if size == self.size {
            return None;
        }
        self.size = size;
        let [width, height] = size;
        Some(format!("resize #{} {width}px {height}px", self.id))
    }
}

pub enum Gesture {
    Viewport(Camera),
    Window(Window),
    // A touch on empty space or a rejected WMC must not pick a second window.
    Ignored,
}

#[cfg(test)]
mod tests {
    use super::*;
    use axial_management::{SizeLimits, control};

    #[test]
    fn off_center_pinch_and_pan_keep_the_world_point_between_the_fingers() {
        // The initial point is (200, 100) World px above/right of center.
        // At 3x the new midpoint is (100, 50) World px from the new center.
        let camera = Camera::new([1040., 160.], [1280, 720], [20, 10], 2.);
        assert_eq!(camera.displacement([-100., 50.], 3.), [100, 50]);
        assert_eq!(camera.displacement([19., 9.], 2.), [0, 0]);
        assert_eq!(camera.displacement([22., 11.], 2.), [-20, 10]);
    }

    #[test]
    fn a_zoomed_drag_targets_the_front_visible_window_and_respects_its_limits() {
        let origin = i64::MAX - 4095;
        let window = |id, x, minimized| control::Window {
            id,
            minimized,
            app: String::new(),
            title: String::new(),
            rect: Rect::new([origin + x, 320], [192, 160]).expect("window"),
            limits: SizeLimits {
                min: [96, 80],
                max: [320, 240],
            },
        };
        let scene = Windows {
            view: Rect::new([origin, 0], [1280, 720]).expect("viewport"),
            grid: [96, 80],
            windows: vec![
                window(1, 480, false),
                window(2, 576, false),
                window(3, 576, true),
            ],
        };
        // At 2x the point is (600, 400) relative to the World origin of this view.
        let mut target = Window::pick(scene, [560., 280.], 2.).expect("front window");
        assert_eq!(target.place([95., 0.]).expect("small move"), None);
        let expected = format!("place #2 {} 240", origin + 672);
        assert_eq!(target.place([195., 155.]).expect("move"), Some(expected));
        assert_eq!(target.place([196., 155.]).expect("same cell"), None);
        assert_eq!(
            target.resize([400., -500.]).as_deref(),
            Some("resize #2 288px 80px")
        );
    }
}
