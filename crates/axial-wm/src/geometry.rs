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
    pub motion: Option<ViewMotion>,
}

impl Viewport {
    pub fn new(rect: Rect, grid: [u32; 2]) -> Self {
        let rect = rect.centered_on(rect, grid);
        Self {
            rect,
            scale: 1.,
            motion: None,
        }
    }

    /// Test the destination against the normal view, independent of transient zoom.
    pub fn corners(self, window: Rect, grid: [u32; 2], radius: u8) -> axial_core::Corners {
        let area = self.rect.grid_area(grid, [0; 2]).unwrap_or(self.rect);
        let touches = |edge: fn(Rect) -> [i64; 2], i: usize| {
            let n = edge(window)[i];
            n == edge(area)[i] || n == edge(self.rect)[i]
        };
        let left = touches(Rect::origin, 0);
        let right = touches(Rect::end, 0);
        let top = touches(Rect::end, 1);
        let bottom = touches(Rect::origin, 1);
        axial_core::Corners {
            radius,
            rounded: [
                !(top && left),
                !(top && right),
                !(bottom && left),
                !(bottom && right),
            ],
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
        if self.scale != 1. {
            // Keep the same World point at the center of the output.
            let [w, h] = self.rect.size().map(f64::from);
            let offset = (1. - self.scale.recip()) * 0.5;
            pan(&mut camera, [w * offset, -h * offset]);
            camera.scale = self.scale;
        }
        camera
    }
}

pub(super) fn initial_size(
    view: Rect,
    committed: [u32; 2],
    limits: SizeLimits,
    grid: [u32; 2],
    requested: [Length; 2],
) -> [u32; 2] {
    let pixels = limits.requested_size(view, grid, requested);
    [0, 1].map(|i| {
        let [min, max] = limits.axis(i);
        let last = max / grid[i] * grid[i];
        if last < min {
            return committed[i].clamp(min, max);
        }
        pixels[i].min(last.into()) as u32
    })
}

pub(super) fn initial_rect(
    view: Rect,
    committed: [u32; 2],
    limits: SizeLimits,
    grid: [u32; 2],
    requested: [Length; 2],
    cascade: usize,
) -> Rect {
    let size = initial_size(view, committed, limits, grid, requested);
    let area = view.grid_area(grid, [0; 2]).unwrap_or(view);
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
    fn only_corners_shared_with_the_normal_view_stay_square() {
        let grid = [120, 135];
        let mut view = Viewport::new(
            Rect::new([-1100, -930], [1001, 801]).expect("viewport"),
            grid,
        );
        let area = view.rect.grid_area(grid, [0; 2]).expect("whole cells");
        let left = Rect::new(area.origin(), [480, area.size()[1]]).expect("left half");
        view.scale = 0.6;
        assert_eq!(view.corners(area, grid, 10).rounded, [false; 4]);
        assert_eq!(
            view.corners(left, grid, 10).rounded,
            [false, true, false, true]
        );
        let middle = left.translated([120, 0]).expect("inside");
        assert_eq!(view.corners(middle, grid, 10).rounded, [true; 4]);
        let top = left.translated([0, 135]).expect("one corner off screen");
        assert_eq!(view.corners(top, grid, 10).rounded, [true; 4]);
    }

    #[test]
    fn zoom_keeps_the_center_of_an_odd_sized_viewport_fixed() {
        let rect = Rect::new([1 << 60, -(1 << 60)], [801, 601]).expect("valid distant rectangle");
        let mut view = Viewport::new(rect, [1; 2]);
        let center = [rect.origin()[0] + 400, rect.origin()[1] + 300];
        for scale in [0.9, 0.05, 2.75, 20., 1.] {
            view.scale = scale;
            let [x, y] = view.camera().screen_position(center, [0.5; 2]);
            assert!((x - 400.5).abs() < 1e-8);
            assert!((y - 300.5).abs() < 1e-8);
        }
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
        let place =
            |requested, limits| initial_rect(view, [403, 206], limits, [120, 135], requested, 0);
        let normal = place([Vw(50), Vh(100)], SizeLimits::default());
        assert_eq!(normal.size(), [960, 1080]);
        assert_eq!(normal.origin(), [-1440, 0]);
        assert_eq!(
            place([Vw(75), Vh(50)], SizeLimits::default()).size(),
            [1440, 540]
        );
        assert_eq!(
            place([Cells(6), Full], SizeLimits::default()).size(),
            [720, 1080]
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
    fn startup_uses_the_same_full_grid_as_resize_even_with_odd_margins() {
        let grid = [120, 135];
        for size in [[3840, 2160], [2161, 3841]] {
            let view = Viewport::new(Rect::new([0, 0], size).expect("valid viewport"), grid).rect;
            let limits = SizeLimits::default();
            let full = limits.full(view, grid).expect("whole cells fit");
            let normal = initial_rect(
                view,
                [403, 206],
                limits,
                grid,
                [Length::Vw(50), Length::Vh(100)],
                5,
            );
            assert_eq!(normal.origin()[1], full.origin()[1]);
            assert_eq!(normal.end()[1], full.end()[1]);
            assert_eq!(normal.size()[0], full.size()[0] / 2);
        }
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
