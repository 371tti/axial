use crate::animation::ViewMotion;
use axial_core::Camera;
use axial_management::{Length, Rect, SizeLimits};

/// Keep the integral part separate even at world positions outside f64's exact range.
pub(super) fn translate(origin: &mut [i64; 2], fraction: &mut [f64; 2], delta: [f64; 2]) {
    for i in 0..2 {
        let amount = fraction[i] + delta[i];
        let whole = amount.floor();
        let next = i128::from(origin[i]).saturating_add(whole as i128);
        origin[i] = next.clamp(i64::MIN.into(), i64::MAX.into()) as i64;
        fraction[i] = if next == i128::from(origin[i]) {
            amount - whole
        } else {
            0.
        };
    }
}

pub(super) fn pan(camera: &mut Camera, delta: [f64; 2]) {
    translate(&mut camera.origin, &mut camera.fractional_offset, delta);
}

#[derive(Clone, Copy)]
pub(super) struct Viewport {
    pub rect: Rect,
    pub scale: f64,
    zoom_offset: [f64; 2],
    pub motion: Option<ViewMotion>,
}

impl Viewport {
    pub fn new(rect: Rect, grid: [u32; 2]) -> Self {
        let rect = rect.centered_on(rect, grid);
        Self {
            rect,
            scale: 1.,
            zoom_offset: [0.; 2],
            motion: None,
        }
    }

    pub fn normal(self) -> Camera {
        Camera {
            origin: [self.rect.origin()[0], self.rect.end()[1]],
            ..Camera::default()
        }
    }

    pub fn camera(self) -> Camera {
        let mut camera = self.normal();
        pan(&mut camera, self.zoom_offset);
        camera.scale = self.scale;
        camera
    }

    pub fn zoom_centered(&mut self, scale: f64) {
        self.zoom_offset = [0.; 2];
        self.scale = 1.;
        self.zoom_at(self.rect.size().map(|n| f64::from(n) / 2.), scale);
    }

    pub fn zoom_at(&mut self, cursor: [f64; 2], scale: f64) {
        // Wheel input starts from the current projection, even after a centered zoom.
        let factor = self.scale.recip() - scale.recip();
        self.zoom_offset[0] += cursor[0] * factor;
        self.zoom_offset[1] -= cursor[1] * factor;
        self.scale = scale;
    }
}

/// The largest grid rectangle inside the usable part of the viewport.
/// Work-area offsets are measured from the top left in screen coordinates.
fn usable(view: Rect, [x, y, w, h]: [i32; 4], grid: [u32; 2]) -> Option<Rect> {
    let lo = [
        view.origin()[0].checked_add(x.into())?,
        view.end()[1].checked_sub(i64::from(y) + i64::from(h))?,
    ];
    let area = Rect::new(lo, [w.try_into().ok()?, h.try_into().ok()?])?;
    let mut origin = [0; 2];
    let mut size = [0; 2];
    for i in 0..2 {
        let g = i64::from(grid[i]);
        origin[i] = lo[i].checked_add((-lo[i].rem_euclid(g)).rem_euclid(g))?;
        let end = area.end()[i].checked_sub(area.end()[i].rem_euclid(g))?;
        size[i] = (end - origin[i]).try_into().ok()?;
    }
    Rect::new(origin, size)
}

pub(super) fn initial_size(
    view: Rect,
    work_area: [i32; 4],
    committed: [u32; 2],
    limits: SizeLimits,
    grid: [u32; 2],
    requested: [Length; 2],
) -> (Rect, [u32; 2]) {
    let area = usable(view, work_area, grid).unwrap_or(view);
    let size = [0, 1].map(|i| {
        let [min, max] = limits.axis(i);
        let g = grid[i];
        let first = min.div_ceil(g);
        let last = max / g;
        if first > last {
            return committed[i].clamp(min, max);
        }
        let available = u128::from(area.size()[i] / g);
        let cells = requested[i]
            .cells(i, view.size(), grid)
            .unwrap_or(available);
        (cells.min(available) as u32).clamp(first, last) * g
    });
    (area, size)
}

pub(super) fn initial_rect(
    view: Rect,
    work_area: [i32; 4],
    committed: [u32; 2],
    limits: SizeLimits,
    grid: [u32; 2],
    requested: [Length; 2],
    cascade: usize,
) -> Rect {
    let (area, size) = initial_size(view, work_area, committed, limits, grid, requested);
    let shape = Rect::new([0; 2], size).expect("initial size respects positive client minima");
    let center = shape.centered_origin(area, grid, [0; 2]);
    let offset = [0, 1].map(|i| {
        let space = if i == 0 {
            area.end()[i] - center[i] - i64::from(size[i])
        } else {
            center[i] - area.origin()[i]
        };
        let step = i64::from(grid[i]);
        (space.max(0) / step).min(cascade as i64) * step
    });
    Rect::new([center[0] + offset[0], center[1] - offset[1]], size)
        .expect("cascade offset stays within available space")
}

/// Quantize the total displacement, not each individual device sample.
#[derive(Default)]
pub(super) struct GridMotion {
    remainder: [f64; 2],
}

impl GridMotion {
    pub fn advance(&mut self, delta: [f64; 2], grid: [u32; 2]) -> [i64; 2] {
        [0, 1].map(|i| {
            let step = f64::from(grid[i]);
            let total = self.remainder[i] + delta[i];
            let movement = (total / step + 0.5).floor() * step;
            self.remainder[i] = total - movement;
            movement as i64
        })
    }
}

#[derive(Default)]
pub(super) struct Resize {
    pub edges: [i8; 2],
    pub active: bool,
    motion: GridMotion,
}

impl Resize {
    pub fn new(edges: [i8; 2]) -> Self {
        Self {
            edges,
            ..Default::default()
        }
    }
    pub fn motion(
        &mut self,
        mut rect: Rect,
        delta: [f64; 2],
        grid: [u32; 2],
        limits: SizeLimits,
        choose_edges: bool,
    ) -> Rect {
        if choose_edges {
            for (edge, d) in self.edges.iter_mut().zip(delta) {
                if *edge == 0 && d != 0. {
                    *edge = d.signum() as i8;
                }
            }
        }
        let movement = self.motion.advance(delta, grid);
        for i in 0..2 {
            if movement[i] != 0 && self.edges[i] != 0 {
                let next = resized(rect, i, self.edges[i], movement[i], grid[i], limits.axis(i));
                self.active |= next != rect;
                rect = next;
            }
        }
        rect
    }
}

/// First grid line at or beyond a coordinate, in the requested direction.
pub(super) fn grid_line(x: i128, dir: i8, grid: u32) -> i128 {
    let sign = i128::from(dir);
    let g = i128::from(grid);
    sign * (sign * x + g - 1).div_euclid(g) * g
}

/// Always read the fixed edge from the latest target, even mid-gesture.
pub(super) fn resized(
    rect: Rect,
    axis: usize,
    edge: i8,
    movement: i64,
    grid: u32,
    [min, max]: [u32; 2],
) -> Rect {
    // A client with a maximum below one cell cannot resize along this axis.
    if max < grid {
        return rect;
    }
    let min = min.max(grid);
    let mut origin = rect.origin();
    let mut size = rect.size();
    let (moving, fixed) = if edge > 0 {
        (rect.end()[axis], origin[axis])
    } else {
        (origin[axis], rect.end()[axis])
    };
    let base = grid_line(moving.into(), -movement.signum() as i8, grid);
    let next = base + i128::from(movement);
    let span = (i128::from(edge) * (next - i128::from(fixed))).clamp(min.into(), max.into());
    size[axis] = span as u32;
    if edge < 0 {
        let Some(lo) = fixed.checked_sub(span as i64) else {
            return rect;
        };
        origin[axis] = lo;
    }
    Rect::new(origin, size).unwrap_or(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_keeps_the_center_fixed_then_the_wheel_keeps_the_pointer_fixed() {
        let rect = Rect::new([1 << 60, -(1 << 60)], [801, 601]).expect("valid distant rectangle");
        let mut view = Viewport::new(rect, [1; 2]);
        let center = [rect.origin()[0] + 400, rect.origin()[1] + 300];
        view.zoom_centered(0.5);
        assert_eq!(
            view.camera().screen_position(center, [0.5; 2]),
            [400.5, 300.5]
        );
        let point = rect
            .translated([-400, -300])
            .expect("translation stays within World bounds")
            .origin();
        let cursor = view.camera().screen_position(point, [0.; 2]);
        for scale in [1., 2.75] {
            view.zoom_at(cursor, scale);
            let after = view.camera().screen_position(point, [0.; 2]);
            for i in 0..2 {
                assert!((after[i] - cursor[i]).abs() < 1e-8);
            }
        }
        view.zoom_centered(1.);
        assert_eq!(view.camera().origin, view.normal().origin);
        assert_eq!(view.camera().fractional_offset, [0.; 2]);
    }

    #[test]
    fn grid_motion_accumulates_small_samples_and_keeps_the_remainder_on_reversal() {
        let mut motion = GridMotion::default();
        let grid = [128, 48];
        for _ in 0..127 {
            assert_eq!(motion.advance([0.5, 0.], grid), [0, 0]);
        }
        assert_eq!(motion.advance([0.5, -25.], grid), [128, -48]);
        assert_eq!(motion.advance([0., 0.], grid), [0, 0]);
        assert_eq!(motion.advance([-1., 2.], grid), [-128, 48]);
        assert_eq!(motion.advance([256., -144.], grid), [256, -144]);
    }

    #[test]
    fn resizing_after_another_seat_moves_the_window_keeps_the_new_fixed_edge() {
        let mut drag = Resize::default();
        let limits = SizeLimits {
            min: [1; 2],
            max: [2000; 2],
        };
        let r = Rect::new([128, 240], [512, 384]).expect("valid resize target");
        let r = drag.motion(r, [-65., 0.], [128, 48], limits, true);
        assert_eq!(r.origin(), [0, 240]);
        let moved = r
            .translated([256, -480])
            .expect("carried window stays within World bounds");
        let smaller = drag.motion(moved, [128., 25.], [128, 48], limits, true);
        assert_eq!(smaller.origin(), [384, -240]);
        assert_eq!(smaller.end(), [896, 192]);
    }

    #[test]
    fn startup_size_uses_the_launch_viewport_and_preserves_fixed_axes() {
        let view = Rect::new([-1920, 0], [1920, 1080]).expect("valid viewport");
        use Length::*;
        let place = |requested, limits| {
            initial_rect(
                view,
                [0, 32, 1920, 1048],
                [403, 206],
                limits,
                [120, 135],
                requested,
                0,
            )
        };
        let normal = place([Vw(50), Vh(100)], SizeLimits::default());
        assert_eq!(normal.size(), [960, 945]);
        assert_eq!(normal.origin(), [-1440, 0]);
        assert_eq!(
            place([Vw(75), Vh(50)], SizeLimits::default()).size(),
            [1440, 540]
        );
        assert_eq!(
            place([Cells(6), Full], SizeLimits::default()).size(),
            [720, 945]
        );
        assert_eq!(
            place([Pixels(780), Cells(0)], SizeLimits::default()).size(),
            [840, 135]
        );
        assert_eq!(
            place([Vh(50), Vw(25)], SizeLimits::default()).size(),
            [600, 540]
        );
        let fixed = SizeLimits {
            min: [403, 206],
            max: [403, 206],
        };
        assert_eq!(place([Vw(50), Vh(100)], fixed).size(), [403, 206]);
        let limited = SizeLimits {
            min: [1000, 206],
            max: [1500, 206],
        };
        assert_eq!(place([Vw(50), Vh(100)], limited).size(), [1080, 206]);
    }

    #[test]
    fn odd_margins_and_panel_are_outside_usable_grid() {
        let grid = [120, 135];
        let view = Viewport::new(
            Rect::new([0, 0], [2161, 3841]).expect("valid portrait viewport"),
            grid,
        );
        assert_eq!(view.rect.origin(), [0, -30]);
        assert_eq!(
            usable(view.rect, [0, 0, 2161, 3841], grid)
                .expect("whole cells fit inside the viewport"),
            Rect::new([0, 0], [2160, 3780]).expect("valid inset grid")
        );
        assert_eq!(
            usable(view.rect, [0, 32, 2161, 3809], grid)
                .expect("panel leaves room for the grid")
                .end(),
            [2160, 3645]
        );
    }

    #[test]
    fn shrinking_past_the_fixed_edge_stops_at_one_cell() {
        let r = Rect::new([-240, -270], [240, 270]).expect("valid two-cell window");
        let r = resized(r, 0, -1, 480, 120, [1, 2000]);
        let r = resized(r, 1, 1, -540, 135, [1, 2000]);
        assert_eq!(
            r,
            Rect::new([-120, -270], [120, 135]).expect("valid one-cell window")
        );
        assert_eq!(resized(r, 0, -1, 120, 120, [1, 2000]), r);
    }

    #[test]
    fn off_grid_resize_snaps_in_both_directions_and_respects_limits() {
        let r = Rect::new([128, 256], [300, 223]).expect("valid off-grid window");
        assert_eq!(resized(r, 0, 1, 128, 128, [200, 500]).size()[0], 384);
        assert_eq!(resized(r, 0, 1, -128, 128, [200, 500]).size()[0], 256);
        assert_eq!(resized(r, 0, 1, 384, 128, [200, 500]).size()[0], 500);
        assert_eq!(resized(r, 0, -1, -128, 128, [200, 500]).end(), r.end());
    }

    #[test]
    fn panning_keeps_subpixel_motion_even_far_from_zero() {
        let mut camera = Camera {
            origin: [1 << 60, -(1 << 60)],
            fractional_offset: [0.25, 0.75],
            scale: 1.,
        };
        for _ in 0..10_000 {
            pan(&mut camera, [0.0001, -0.0001]);
        }
        assert_eq!(camera.origin, [(1 << 60) + 1, -(1 << 60) - 1]);
        let point = [(1 << 60) + 400, -(1 << 60) + 200];
        let cursor = camera.screen_position(point, [0.; 2]);
        assert!((cursor[0] - 398.75).abs() < 1e-8);
        assert!((cursor[1] + 200.25).abs() < 1e-8);
    }

    #[test]
    fn panning_clamps_only_at_world_limits() {
        let mut camera = Camera {
            origin: [1, -1],
            ..Camera::default()
        };
        pan(&mut camera, [i64::MAX as f64, i64::MIN as f64]);
        assert_eq!(camera.origin, [i64::MAX, i64::MIN]);
    }
}
