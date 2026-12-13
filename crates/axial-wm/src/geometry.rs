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

    pub fn snap(&mut self, size: [u32; 2], grid: [u32; 2], moved: [bool; 2]) {
        let far = self.far_edge;
        self.reanchor(size, [false; 2]);
        for i in 0..2 {
            if moved[i] {
                self.anchor[i] = snap(self.anchor[i], self.fraction[i], grid[i]);
                self.fraction[i] = 0.;
            }
        }
        self.reanchor(size, far);
    }
}

pub(super) struct Resize {
    pub edges: [i8; 2],
    initial: [u32; 2],
    desired: [f64; 2],
    limits: [[u32; 2]; 2],
}

impl Resize {
    pub fn new(size: [u32; 2], limits: [[u32; 2]; 2], edges: [i8; 2]) -> Self {
        Self {
            edges,
            initial: size,
            desired: size.map(f64::from),
            limits,
        }
    }

    pub fn size(&self) -> [u32; 2] {
        self.desired.map(|n| n.round() as u32)
    }

    /// Client drags have explicit XDG edges; Mod resizes discover each edge independently.
    pub fn motion(
        &mut self,
        placement: &mut Placement,
        delta: [f64; 2],
        choose_edges: bool,
    ) -> Option<[u32; 2]> {
        let before = self.size();
        for (i, d) in delta.into_iter().enumerate() {
            if d == 0. {
                continue;
            }
            if self.edges[i] == 0 && choose_edges {
                self.edges[i] = d.signum() as i8;
                placement.anchor_resize(before, self.edges);
            }
            if self.edges[i] != 0 {
                let [min, max] = self.limits[i];
                let n = self.desired[i] + d * f64::from(self.edges[i]) / placement.scale;
                self.desired[i] = n.clamp(f64::from(min), f64::from(max));
            }
        }
        let size = self.size();
        (size != before).then_some(size)
    }

    pub fn changed(&self, i: usize) -> bool {
        self.size()[i] != self.initial[i]
    }

    pub fn finish(&self, grid: [u32; 2]) -> [u32; 2] {
        let size = self.size();
        [0, 1].map(|i| {
            if size[i] == self.initial[i] {
                return size[i];
            }
            let [min, max] = self.limits[i];
            let step = grid[i];
            let lo = min.div_ceil(step);
            let hi = max / step;
            if lo > hi {
                // A client's allowed interval need not contain a grid line.
                return size[i];
            }
            ((self.desired[i] / f64::from(step)).round() as u32).clamp(lo, hi) * step
        })
    }

    pub fn keyboard(&self, axis: usize, direction: i8, step: u32) -> [u32; 2] {
        let mut size = self.size();
        let n = size[axis];
        let [min, max] = self.limits[axis];
        // Move to the next grid line even when the initial client size is off-grid.
        let next = if direction > 0 {
            (n / step + 1) * step
        } else {
            ((n - 1) / step) * step
        };
        size[axis] = next.clamp(min, max);
        size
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
    fn mouse_resize_locks_each_axis_on_its_first_nonzero_motion() {
        let mut p = Placement {
            anchor: [128, 256],
            fraction: [0.; 2],
            far_edge: [false; 2],
            scale: 1.,
        };
        let mut r = Resize::new([512, 384], [[1, 2048]; 2], [0, 0]);
        assert_eq!(r.motion(&mut p, [-0.125, 0.], true), None);
        assert_eq!(r.motion(&mut p, [-77., 41.], true), Some([589, 425]));
        assert_eq!(p.origin([512, 384]).0, [128, 256]);
        assert_eq!(p.origin([589, 425]).0, [51, 256]);
        assert_eq!(r.motion(&mut p, [187., -111.], true), Some([402, 314]));
        assert_eq!(p.origin([402, 314]).0, [238, 256]);
        let snapped = r.finish([128, 128]);
        assert_eq!(snapped, [384, 256]);
        assert_eq!(p.origin(snapped).0, [256, 256]);
    }

    #[test]
    fn untouched_axes_and_client_limits_take_precedence_over_the_grid() {
        let mut p = Placement {
            anchor: [0, 0],
            fraction: [0.; 2],
            far_edge: [false; 2],
            scale: 1.,
        };
        let mut r = Resize::new([300, 223], [[200, 500], [216, 250]], [0; 2]);
        assert_eq!(r.keyboard(0, 1, 128), [384, 223]);
        assert_eq!(r.keyboard(0, -1, 128), [256, 223]);
        assert_eq!(r.motion(&mut p, [900., 0.], true), Some([500, 223]));
        assert_eq!(r.finish([128; 2]), [384, 223]);
        assert_eq!(r.motion(&mut p, [-5., -50.], true), Some([495, 250]));
        assert_eq!(r.finish([128; 2]), [384, 250]);
    }
}
