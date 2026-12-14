use axial_core::Camera;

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

pub(super) fn zoom(camera: &mut Camera, cursor: [f64; 2], scale: f64) {
    let factor = camera.scale.recip() - scale.recip();
    pan(camera, cursor.map(|p| p * factor));
    camera.scale = scale;
}

/// The position at 100% is authoritative. A wheel gesture at a fixed cursor
/// must never leave a fractional pan behind when Mod is released.
#[derive(Clone, Copy)]
pub(super) struct Viewport {
    pub normal: Camera,
    pub scale: f64,
    anchor: [f64; 2],
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            normal: Camera::default(),
            scale: 1.,
            anchor: [0.; 2],
        }
    }
}

impl Viewport {
    pub fn switch_camera(&mut self, camera: Camera) -> Camera {
        let previous = self.normal;
        self.normal = camera;
        self.scale = 1.;
        self.anchor = [0.; 2];
        previous
    }

    pub fn camera(self) -> Camera {
        let mut camera = self.normal;
        zoom(&mut camera, self.anchor, self.scale);
        camera
    }

    pub fn zoom_at(&mut self, cursor: [f64; 2], scale: f64) {
        let delta = [0, 1].map(|i| (cursor[i] - self.anchor[i]) * (self.scale.recip() - 1.));
        pan(&mut self.normal, delta);
        self.anchor = cursor;
        self.scale = scale;
    }
}

/// Always break ties in the same direction: carrying a window over zero must
/// leave an integral number of cells between it and the viewport.
pub(super) fn snap(value: i64, fraction: f64, step: u32) -> i64 {
    let step = i64::from(step);
    let r = value.rem_euclid(step);
    let up = (r as f64 + fraction) * 2. >= step as f64;
    let lower = i128::from(value) - i128::from(r);
    let upper = lower + i128::from(step);
    if (up && upper <= i128::from(i64::MAX)) || lower < i128::from(i64::MIN) {
        upper as i64
    } else {
        lower as i64
    }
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

#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub anchor: [i64; 2],
    pub fraction: [f64; 2],
    pub far_edge: [bool; 2],
    pub scale: f64,
}

impl Placement {
    pub fn origin(mut self, size: [u32; 2]) -> ([i64; 2], [f64; 2]) {
        self.reanchor(size, [false; 2]);
        (self.anchor, self.fraction)
    }

    // Keep the opposite edge fixed across late commits. Store its exact
    // world position: even an integer client size can have a fractional span.
    pub fn anchor_resize(&mut self, size: [u32; 2], edges: [i8; 2]) {
        self.reanchor(size, edges.map(|edge| edge < 0));
    }

    fn reanchor(&mut self, size: [u32; 2], far: [bool; 2]) {
        if far == self.far_edge {
            return;
        }
        let delta = [0, 1].map(|i| {
            let side = i8::from(far[i]) - i8::from(self.far_edge[i]);
            f64::from(side) * f64::from(size[i]) * self.scale
        });
        translate(&mut self.anchor, &mut self.fraction, delta);
        self.far_edge = far;
    }
}

pub(super) struct Resize {
    edges: [i8; 2],
    pub size: [u32; 2],
    pub active: bool,
    motion: GridMotion,
    limits: [[u32; 2]; 2],
}

impl Resize {
    pub fn new(size: [u32; 2], limits: [[u32; 2]; 2], edges: [i8; 2]) -> Self {
        Self {
            edges,
            size,
            active: false,
            motion: GridMotion::default(),
            limits,
        }
    }

    /// Client drags have explicit XDG edges. Mod locks each direction on the
    /// first raw movement, even when it is too small to cross a grid line.
    pub fn motion(
        &mut self,
        placement: &mut Placement,
        delta: [f64; 2],
        grid: [u32; 2],
        choose_edges: bool,
    ) -> Option<[u32; 2]> {
        if choose_edges {
            for (edge, d) in self.edges.iter_mut().zip(delta) {
                if *edge == 0 && d != 0. {
                    *edge = d.signum() as i8;
                }
            }
        }
        let movement = self.motion.advance(delta, grid);
        let before = self.size;
        for i in 0..2 {
            if movement[i] != 0 && self.edges[i] != 0 {
                self.step(placement, i, movement[i], grid[i]);
            }
        }
        (self.size != before).then_some(self.size)
    }

    /// Snap the moving edge in world space, preserving the opposite edge
    /// even if the client initially chose an off-grid size.
    pub fn step(&mut self, placement: &mut Placement, axis: usize, movement: i64, grid: u32) {
        placement.anchor_resize(self.size, self.edges);
        let edge = f64::from(self.edges[axis]);
        let step = f64::from(grid);
        let scale = placement.scale;
        let phase =
            placement.anchor[axis].rem_euclid(i64::from(grid)) as f64 + placement.fraction[axis];
        let pos = edge * phase + f64::from(self.size[axis]) * scale;
        let shift = edge * movement as f64;
        // A scaled XDG size can represent a line only to half a client pixel.
        let base = if shift > 0. {
            ((pos + 0.5 * scale) / step).floor()
        } else {
            ((pos - 0.5 * scale) / step).ceil()
        };
        let size = ((base * step + shift - edge * phase) / scale).round() as u32;
        let [min, max] = self.limits[axis];
        let next = size.clamp(min, max);
        self.active |= self.size[axis] != next;
        self.size[axis] = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn grid_snap_preserves_carried_distance_across_zero_and_at_distant_coordinates() {
        for x in [-64, -(1 << 60) + 64, (1 << 60) + 63] {
            assert_eq!(snap(x + 256, 0., 128) - snap(x, 0., 128), 256);
        }
        assert_eq!(snap(-65, 0.99, 128), -128);
        assert_eq!(snap(-64, 0.01, 128), 0);
        assert_eq!(snap(i64::MAX, 0.9, 128), i64::MAX - 127);
        assert_eq!(snap(i64::MIN, 0., 3) % 3, 0);
    }

    #[test]
    fn live_resize_accumulates_per_axis_and_reverses_about_the_same_corner() {
        let mut p = Placement {
            anchor: [128, 240],
            fraction: [0.; 2],
            far_edge: [false; 2],
            scale: 1.,
        };
        let mut r = Resize::new([512, 384], [[1, 2048]; 2], [0, 0]);
        let grid = [128, 48];
        for _ in 0..127 {
            assert_eq!(r.motion(&mut p, [-0.5, 0.], grid, true), None);
        }
        assert!(!r.active);
        assert_eq!(r.motion(&mut p, [-1.5, 1.], grid, true), Some([640, 384]));
        assert_eq!(p.origin(r.size).0, [0, 240]);
        assert_eq!(r.motion(&mut p, [0., 23.], grid, true), Some([640, 432]));
        assert_eq!(r.motion(&mut p, [2., -1.], grid, true), Some([512, 384]));
        assert_eq!(r.motion(&mut p, [128., -96.], grid, true), Some([384, 288]));
        assert_eq!(p.origin(r.size).0, [256, 240]);
        assert_eq!(p.anchor, [640, 240]);
    }

    #[test]
    fn off_grid_width_snaps_the_moving_edge_and_respects_client_limits() {
        let mut p = Placement {
            anchor: [128, 256],
            fraction: [0.; 2],
            far_edge: [false; 2],
            scale: 1.,
        };
        let mut r = Resize::new([300, 223], [[200, 500], [216, 250]], [1, 0]);
        let grid = [128; 2];
        assert_eq!(r.motion(&mut p, [1., 900.], grid, false), None);
        assert_eq!(r.motion(&mut p, [63., 0.], grid, false), Some([384, 223]));
        assert_eq!(r.motion(&mut p, [128., 0.], grid, false), Some([500, 223]));
        assert_eq!(r.motion(&mut p, [-384., 0.], grid, false), Some([200, 223]));
        assert_eq!(r.motion(&mut p, [128., 0.], grid, false), Some([256, 223]));

        let mut left = Resize::new([300, 223], [[1, 1000]; 2], [0; 2]);
        assert_eq!(left.motion(&mut p, [-1., 0.], grid, true), None);
        assert_eq!(
            left.motion(&mut p, [-127., 0.], grid, true),
            Some([428, 223])
        );
        assert_eq!(p.origin(left.size).0, [0, 256]);
        assert_eq!(p.anchor, [428, 256]);
    }

    #[test]
    fn scaled_client_uses_the_same_world_grid_and_locks_before_threshold() {
        let mut p = Placement {
            anchor: [1 << 60, -(1 << 60)],
            fraction: [0.; 2],
            far_edge: [false; 2],
            scale: 0.5,
        };
        let mut r = Resize::new([512, 384], [[1, 2048]; 2], [0, 0]);
        let grid = [128, 64];
        assert_eq!(r.motion(&mut p, [-0.25, 0.], grid, true), None);
        assert_eq!(
            r.motion(&mut p, [128.25, -64.], grid, true),
            Some([256, 512])
        );
        assert_eq!(p.origin(r.size).0, [(1 << 60) + 128, -(1 << 60) - 64]);
    }
}
