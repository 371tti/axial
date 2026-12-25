use std::time::{Duration, Instant};

use axial_core::{
    BezierSample, Camera, DesktopView, Effect, LayoutItem, Outline, ShaderId, WindowPlacement,
    WindowSnapshot, WindowTransition, WmResponse,
};
use serde::Deserialize;

use crate::{
    AxialWm, Viewport, Window,
    geometry::{pan, translate},
};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AnimationConfig {
    pub duration_ms: u16,
    pub easing: [f32; 4],
    pub mod_zoom: f64,
    pub grid_opacity: f32,
}

impl Default for AnimationConfig {
    fn default() -> Self {
        Self {
            duration_ms: 150,
            easing: [0.25, 1., 0.5, 1.],
            mod_zoom: 0.90,
            grid_opacity: 0.06,
        }
    }
}

impl AnimationConfig {
    pub fn validate(self) -> Result<(), String> {
        if self.duration_ms > 2000 {
            return Err("animation.duration_ms must be between 0 and 2000".into());
        }
        let [x1, y1, x2, y2] = self.easing;
        if ![x1, x2].iter().all(|x| (0.0..=1.).contains(x)) || !y1.is_finite() || !y2.is_finite() {
            return Err(
                "animation.easing must be [x1, y1, x2, y2] with x in 0..=1 and finite y".into(),
            );
        }
        if !(0.05..=1.).contains(&self.mod_zoom) {
            return Err("animation.mod_zoom must be between 0.05 and 1".into());
        }
        if !(0.0..=1.).contains(&self.grid_opacity) {
            return Err("animation.grid_opacity must be between 0 and 1".into());
        }
        Ok(())
    }

    fn progress(self, start: Instant, now: Instant) -> f64 {
        let elapsed = now.saturating_duration_since(start);
        let duration = Duration::from_millis(self.duration_ms.into());
        if elapsed >= duration {
            return 1.;
        }
        elapsed.as_secs_f64() / duration.as_secs_f64()
    }

    pub fn sample(self, start: Instant, now: Instant) -> Option<BezierSample> {
        self.curve(self.progress(start, now))
    }

    fn curve(self, time: f64) -> Option<BezierSample> {
        if time == 1. {
            return None;
        }
        let [x1, y1, x2, y2] = self.easing;
        // Solve x(t) once per active transition. Bisection also handles zero
        // derivatives at the endpoints and at t=0.5 for x1=1, x2=0.
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..24 {
            let t = (lo + hi) * 0.5;
            let s = 1. - t;
            let x = 3. * s * t * (s * f64::from(x1) + t * f64::from(x2)) + t * t * t;
            if x == time {
                lo = t;
                break;
            } else if x < time {
                lo = t;
            } else {
                hi = t;
            }
        }
        Some(BezierSample {
            t: lo as f32,
            y: [y1, y2],
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Blend {
    pub progress: f32,
    pub amount: f32,
    pub active: bool,
}

impl Blend {
    pub const OFF: Self = Self {
        progress: 1.,
        amount: 0.,
        active: false,
    };

    pub fn colors(self, base: [f32; 4], accent: [f32; 4]) -> axial_core::Decoration {
        axial_core::Decoration {
            base,
            accent,
            progress: self.progress,
            motion_progress: 1.,
            amount: self.amount,
            active: self.active,
        }
    }
}

// Keep only focused pairs and the outgoing edge of a focus change.
pub(super) struct Focus {
    start: Instant,
    from: f32,
    active: bool,
}

impl Focus {
    pub fn new(start: Instant) -> Self {
        Self {
            start,
            from: 0.,
            active: true,
        }
    }

    pub fn at(&self, config: AnimationConfig, now: Instant) -> Blend {
        let to = f32::from(self.active);
        let progress = if self.from == to {
            1.
        } else {
            config.progress(self.start, now)
        };
        let amount = config.curve(progress).map_or(to, |curve| {
            (self.from + (to - self.from) * curve.value()).clamp(0., 1.)
        });
        Blend {
            progress: progress as f32,
            amount,
            active: self.active,
        }
    }

    pub fn retarget(&mut self, active: bool, config: AnimationConfig, now: Instant) {
        if self.active != active {
            self.from = self.at(config, now).amount;
            self.start = now;
            self.active = active;
        }
    }

    pub fn expired(&self, config: AnimationConfig, now: Instant) -> bool {
        !self.active && config.progress(self.start, now) == 1.
    }

    pub fn finish(&mut self) -> bool {
        self.from = 1.;
        self.active
    }
}

// Bézier ordinates can overshoot. Keep both control extents positive so
// scaling never crosses zero, even when zooming between the two extremes.
fn constrain_scale(curve: &mut BezierSample, from: f64, to: f64) {
    if from == to {
        return;
    }
    let limit = ((from.min(to) * 0.05 - from) / (to - from)) as f32;
    for y in &mut curve.y {
        *y = if from > to {
            y.min(limit)
        } else {
            y.max(limit)
        };
    }
}

#[derive(Clone, Copy)]
pub(super) struct ViewMotion {
    start: Instant,
    from: Camera,
    grid_from: f32,
    grid_to: f32,
}

// A screen-space lerp of two projections weights each world origin by its zoom.
// This keeps a zoom anchor stationary, even when the world origin exceeds 2^53.
fn camera_at(mut from: Camera, to: Camera, t: f64) -> Camera {
    let scale = from.scale + (to.scale - from.scale) * t;
    let delta = to.screen_position(from.origin, from.fractional_offset);
    pan(&mut from, [-delta[0] * t / scale, delta[1] * t / scale]);
    from.scale = scale;
    from
}

impl Viewport {
    pub(super) fn observed_at(
        self,
        config: AnimationConfig,
        now: Instant,
        observer: Camera,
        size: [u32; 2],
    ) -> (Camera, bool) {
        let (camera, _, motion) = self.at(config, now);
        // In the moving camera the observer's edges follow the same Bézier as windows.
        let moving = motion.is_some_and(|(from, easing)| {
            let to = self.camera();
            from != to
                && crosses_output(
                    WindowTransition {
                        from: from.viewport_rect(observer, size),
                        easing,
                    },
                    to.viewport_rect(observer, size),
                    self.rect.size(),
                )
        });
        (camera, moving)
    }

    pub(super) fn at(
        self,
        config: AnimationConfig,
        now: Instant,
    ) -> (Camera, Blend, Option<(Camera, BezierSample)>) {
        let Some(m) = self.motion else {
            return (self.camera(), Blend::OFF, None);
        };
        let progress = config.progress(m.start, now);
        let mut guides = Blend {
            progress: progress as f32,
            amount: m.grid_to,
            active: m.grid_to == 1.,
        };
        let Some(mut curve) = config.curve(progress) else {
            return (self.camera(), guides, None);
        };
        constrain_scale(&mut curve, m.from.scale, self.scale);
        let t = curve.value();
        guides.amount = (m.grid_from + (m.grid_to - m.grid_from) * t).clamp(0., 1.);
        (
            camera_at(m.from, self.camera(), f64::from(t)),
            guides,
            Some((m.from, curve)),
        )
    }
}

impl AxialWm {
    pub(super) fn start_view(
        &mut self,
        desktop: &DesktopView<'_>,
        out: &mut WmResponse,
    ) -> &mut Viewport {
        out.redraw = true;
        let now = Instant::now();
        let view = self
            .views
            .get_mut(&desktop.viewport)
            .expect("active viewport is registered");
        let (from, grid_from, _) = view.at(self.animation, now);
        view.motion = Some(ViewMotion {
            start: now,
            from,
            grid_from: grid_from.amount,
            grid_to: if self
                .seats
                .iter()
                .any(|s| s.mod_view == Some(desktop.viewport))
            {
                1.
            } else {
                0.
            },
        });
        view
    }

    pub(super) fn grid_guide(&self, camera: Camera, output: [u32; 2], guides: Blend) -> LayoutItem {
        let pitch = self.grid.map(|n| f64::from(n) * camera.scale);
        let phase = [0, 1].map(|i| {
            // Choose the nearest line before converting the phase to f32.
            let step = i64::from(self.grid[i]);
            let offset = camera.origin[i].rem_euclid(step);
            let nearest = if offset > step / 2 {
                offset - step
            } else {
                offset
            };
            (nearest as f64 + camera.fractional_offset[i])
                * camera.scale
                * if i == 0 { 1. } else { -1. }
        });
        LayoutItem::Guide {
            rect: [0., 0., f64::from(output[0]), f64::from(output[1])],
            decoration: guides.colors(
                [0.; 4],
                tint(
                    self.accent().unwrap_or([0.28, 0.55, 0.92]),
                    self.animation.grid_opacity,
                ),
            ),
            effect: Effect {
                shader: ShaderId::custom(1),
                parameters: [phase[0], phase[1], pitch[0], pitch[1]].map(|n| n as f32),
                ..Effect::default()
            },
        }
    }
}

pub(super) fn tint([r, g, b]: [f32; 3], alpha: f32) -> [f32; 4] {
    [r * alpha, g * alpha, b * alpha, alpha]
}

/// The local guide stays in screen space even while the camera pans.
pub(super) fn viewport_frame(
    scale: f64,
    output: [u32; 2],
    outline: Outline,
    items: &mut Vec<LayoutItem>,
) {
    let [w, h] = output.map(f64::from);
    let margin = (1. - scale) * 0.5;
    for rect in outline.rectangles([w * margin, h * margin, w * scale, h * scale], 0.) {
        items.push(LayoutItem::Guide {
            rect,
            decoration: outline.decoration,
            effect: Effect {
                shader: outline.shader,
                ..Effect::default()
            },
        });
    }
}

/// A sampled World rectangle. Keep subpixel offsets separate from large origins.
#[derive(Clone, Copy)]
struct Sample {
    origin: [i64; 2],
    fraction: [f64; 2],
    size: [f64; 2],
    opacity: f32,
}

impl Sample {
    // Both endpoints use the same occupied fraction of the WM rectangle.
    // While a resize is outstanding, reserve the whole requested frame.
    fn content_size(self, requested: [u32; 2], content: [u32; 2]) -> [f64; 2] {
        [0, 1].map(|i| {
            let occupied = f64::from(content[i].min(requested[i])) / f64::from(requested[i]);
            self.size[i] * occupied
        })
    }

    fn toward(mut self, target: Self, t: f32) -> Self {
        let delta = [0, 1].map(|i| {
            let d = i128::from(target.origin[i]) - i128::from(self.origin[i]);
            (d as f64 + target.fraction[i] - self.fraction[i]) * f64::from(t)
        });
        translate(&mut self.origin, &mut self.fraction, delta);
        for i in 0..2 {
            self.size[i] += (target.size[i] - self.size[i]) * f64::from(t);
        }
        self.opacity = (self.opacity + (target.opacity - self.opacity) * t).clamp(0., 1.);
        self
    }
}

pub(super) struct Closing {
    pub window: Window,
    pub snapshot: WindowSnapshot,
    pub index: usize,
    pub until: Instant,
}

impl AxialWm {
    pub(super) fn animate_close(
        &mut self,
        mut window: Window,
        index: usize,
        desktop: &DesktopView,
    ) {
        if window.minimized || self.animation.duration_ms == 0 {
            return;
        }
        let Some(snapshot) = desktop.take_window_snapshot(window.id) else {
            return;
        };
        let now = Instant::now();
        // Reverse the map transition from its current sample, even mid-open.
        window.retarget(self.animation, now);
        window.minimized = true;
        for corners in window.corners.values_mut() {
            corners.retarget([0; 4], self.animation, now);
        }
        let until = now + Duration::from_millis(self.animation.duration_ms.into());
        let slot = self.closing.partition_point(|c| c.index <= index);
        self.closing.insert(
            slot,
            Closing {
                window,
                snapshot,
                index,
                until,
            },
        );
    }
}

pub(super) struct WindowMotion {
    start: Instant,
    from: Sample,
}

// A window can touch a corner of one viewport while floating inside another.
pub(super) struct CornerMotion {
    start: Instant,
    from: [f32; 4],
    target: [u8; 4],
}

impl CornerMotion {
    fn sample(&self, config: AnimationConfig, now: Instant) -> Option<[f32; 4]> {
        let target = self.target.map(f32::from);
        if self.from == target {
            return None;
        }
        let amount = config.sample(self.start, now)?.value().clamp(0., 1.);
        Some(std::array::from_fn(|i| {
            self.from[i] + (target[i] - self.from[i]) * amount
        }))
    }

    fn retarget(&mut self, target: [u8; 4], config: AnimationConfig, now: Instant) {
        if self.target != target {
            self.from = self
                .sample(config, now)
                .unwrap_or_else(|| self.target.map(f32::from));
            self.target = target;
            self.start = now;
        }
    }
}

impl Window {
    pub(super) fn corner_target(&self, view: Viewport, grid: [u32; 2], radius: u8) -> [u8; 4] {
        if self.minimized || self.fullscreen() || radius == 0 {
            [0; 4]
        } else {
            view.corners(self.rect, grid, radius)
        }
    }

    pub(super) fn sync_corners(
        &mut self,
        id: usize,
        target: [u8; 4],
        config: AnimationConfig,
        now: Instant,
    ) {
        if config.duration_ms == 0 {
            return;
        }
        self.corners
            .entry(id)
            .and_modify(|state| state.retarget(target, config, now))
            .or_insert_with(|| {
                // An existing window seen by a new camera is already open.
                let opening = self.motion.as_ref().filter(|m| m.from.opacity == 0.);
                CornerMotion {
                    start: opening.map_or(now, |m| m.start),
                    from: if opening.is_some() {
                        [0.; 4]
                    } else {
                        target.map(f32::from)
                    },
                    target,
                }
            });
    }

    fn target(&self) -> Sample {
        let mut sample = Sample {
            origin: [self.rect.origin()[0], self.rect.end()[1]],
            fraction: [0.; 2],
            size: self.rect.size().map(f64::from),
            opacity: if self.minimized { 0. } else { 1. },
        };
        if self.minimized {
            let [w, h] = sample.size;
            translate(
                &mut sample.origin,
                &mut sample.fraction,
                [w * 0.05, -h * 0.05],
            );
            sample.size = sample.size.map(|n| n * 0.9);
        }
        sample
    }

    fn transition(
        &self,
        config: AnimationConfig,
        now: Instant,
        target: Sample,
    ) -> Option<(Sample, BezierSample, f32)> {
        let motion = self.motion.as_ref()?;
        let progress = config.progress(motion.start, now);
        let mut easing = config.curve(progress)?;
        for i in 0..2 {
            constrain_scale(&mut easing, motion.from.size[i], target.size[i]);
        }
        Some((motion.from, easing, progress as f32))
    }

    pub(super) fn retarget(&mut self, config: AnimationConfig, now: Instant) {
        let target = self.target();
        let from = self
            .transition(config, now, target)
            .map_or(target, |(from, easing, _)| {
                from.toward(target, easing.value())
            });
        self.motion = (config.duration_ms != 0).then_some(WindowMotion { start: now, from });
    }

    pub(super) fn layout(
        &self,
        desktop: &DesktopView<'_>,
        camera: Camera,
        wm: &AxialWm,
        outline: Option<Outline>,
        now: Instant,
        snapshot: Option<&WindowSnapshot>,
    ) -> Option<(WindowPlacement, bool)> {
        let config = wm.animation;
        let target = self.target();
        let transition = self.transition(config, now, target);
        if self.minimized && transition.is_none_or(|(from, ..)| from.opacity == 0.) {
            return None;
        }
        let requested = self.rect.size();
        let (geometry, content) = if let Some(snapshot) = snapshot {
            (snapshot.geometry, snapshot.geometry.size())
        } else {
            let geometry = desktop.window_geometry(self.id)?;
            (
                geometry,
                desktop.configured_size(self.id).unwrap_or(geometry.size()),
            )
        };
        let corners = axial_core::Corners {
            target: self.corner_target(wm.views[&desktop.viewport], wm.grid, wm.corner_radius),
            animated: self
                .corners
                .get(&desktop.viewport)
                .and_then(|c| c.sample(config, now)),
        };
        let mut placement = WindowPlacement {
            geometry,
            window: self.id,
            accepts_input: !self.minimized,
            scale_to_fit: snapshot.is_some(),
            outline,
            corners,
            origin: target.origin,
            fractional_offset: target.fraction,
            size: target.content_size(requested, content),
            transition: None,
            effect: Effect::default(),
        };
        let end = placement.target_rect(camera);
        let [x, y, w, h] = end;
        let rounding = placement.corners.animated.is_some()
            && x < f64::from(desktop.output_size[0])
            && x + w > 0.
            && y < f64::from(desktop.output_size[1])
            && y + h > 0.;
        let Some((from, easing, progress)) = transition else {
            return Some((placement, rounding));
        };
        let [x, y] = camera.screen_position(from.origin, from.fraction);
        let [w, h] = from
            .content_size(requested, content)
            .map(|n| n * camera.scale);
        let t = WindowTransition {
            from: [x, y, w, h],
            easing,
        };
        if from.opacity != target.opacity {
            placement.scale_to_fit = true;
            placement.effect.shader = ShaderId::custom(0);
            placement.effect.parameters = [from.opacity, target.opacity, 0., 0.];
        } else if t.from == end {
            return Some((placement, rounding));
        }
        if let Some(outline) = &mut placement.outline {
            let d = &mut outline.decoration;
            d.motion_progress = progress;
            if from.opacity != target.opacity {
                let opacity =
                    (from.opacity + (target.opacity - from.opacity) * easing.value()).clamp(0., 1.);
                d.base = d.base.map(|c| c * opacity);
                d.accent = d.accent.map(|c| c * opacity);
            }
        }
        placement.transition = Some(t);
        Some((placement, crosses_output(t, end, desktop.output_size)))
    }
}

fn crosses_output(motion: WindowTransition, target: [f64; 4], output: [u32; 2]) -> bool {
    // Split the Bézier at the current parameter. The remaining control points
    // bound even a window that only enters the output during an overshoot.
    let BezierSample { t, y: [a, b] } = motion.easing;
    let s = 1. - t;
    let p2 = s * b + t;
    let p1 = s * (s * a + t * b) + t * p2;
    let p0 = motion.easing.value();
    let lo = f64::from(p0.min(p1).min(p2).min(1.));
    let hi = f64::from(p0.max(p1).max(p2).max(1.));
    let at = |i: usize, p: f64| motion.from[i] + (target[i] - motion.from[i]) * p;
    [0, 1].into_iter().all(|i| {
        at(i, lo).min(at(i, hi)) < f64::from(output[i])
            && (at(i, lo) + at(i + 2, lo)).max(at(i, hi) + at(i + 2, hi)) > 0.
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_corners_can_reverse_mid_flight_without_a_jump() {
        let start = Instant::now();
        let config = AnimationConfig {
            duration_ms: 100,
            easing: [0., 0., 1., 1.],
            ..Default::default()
        };
        let mut motion = CornerMotion {
            start,
            from: [0., 9., 0., 9.],
            target: [9, 0, 9, 0],
        };
        let mid = start + Duration::from_millis(50);
        // A repeated layout must not restart an unchanged transition.
        motion.retarget(motion.target, config, mid);
        let sample = motion.sample(config, mid);
        assert_eq!(sample, Some([4.5; 4]));
        motion.retarget([0, 9, 0, 9], config, mid);
        assert_eq!(motion.sample(config, mid), sample);
        assert_eq!(
            motion.sample(config, mid + Duration::from_millis(50)),
            Some([2.25, 6.75, 2.25, 6.75])
        );
        assert_eq!(
            motion.sample(config, mid + Duration::from_millis(100)),
            None
        );
        assert_eq!(
            motion.sample(
                AnimationConfig {
                    duration_ms: 0,
                    ..config
                },
                mid
            ),
            None
        );
    }

    #[test]
    fn focus_reversal_keeps_the_visible_mix_and_restarts_linear_progress() {
        let start = Instant::now();
        let config = AnimationConfig {
            duration_ms: 1000,
            easing: [0., 1., 0., 1.],
            ..Default::default()
        };
        let mut focus = Focus::new(start);
        let now = start + Duration::from_millis(125);
        let before = focus.at(config, now);
        assert_eq!((before.progress, before.amount), (0.125, 0.875));
        focus.retarget(false, config, now);
        let after = focus.at(config, now);
        assert_eq!((after.progress, after.amount), (0., before.amount));
        assert!(!after.active);
        let end = now + Duration::from_secs(1);
        assert!(focus.expired(config, end));
        let last = focus.at(config, end);
        assert_eq!((last.progress, last.amount), (1., 0.));
    }

    #[test]
    fn elapsed_time_selects_x_instead_of_the_curve_parameter() {
        let start = Instant::now();
        let mut config = AnimationConfig {
            duration_ms: 1000,
            ..Default::default()
        };
        // x(t) = t^3. At 125 ms t is 1/2 and y(t) = 7/8.
        config.easing = [0., 1., 0., 1.];
        let now = start + Duration::from_millis(125);
        assert_eq!(
            config
                .sample(start, now)
                .expect("curve is active at 125 ms")
                .value(),
            0.875
        );
        config.easing = [0., 0., 1., 1.];
        assert!(
            (config
                .sample(start, now)
                .expect("linear animation is active at 125 ms")
                .value()
                - 0.125)
                .abs()
                < 1e-6
        );
        config.easing = [1., 0., 0., 1.];
        let mid = start + Duration::from_millis(500);
        assert_eq!(
            config
                .sample(start, mid)
                .expect("animation is active at its midpoint")
                .value(),
            0.5
        );
        assert!(
            config
                .sample(start, start + Duration::from_secs(1))
                .is_none()
        );
        config.duration_ms = 0;
        assert!(config.sample(start, start).is_none());
    }

    #[test]
    fn overshoot_can_enter_the_screen_and_never_inverts_an_extreme_zoom() {
        let mut motion = WindowTransition {
            from: [200., 0., 20., 20.],
            easing: BezierSample {
                t: 0.,
                y: [1.56, 1.],
            },
        };
        let target = [104., 0., 20., 20.];
        assert!(crosses_output(motion, target, [100, 100]));
        motion.easing.t = 0.5;
        assert!(motion.sample(target)[0] < 100.);
        motion.easing.t = 0.99;
        assert!(!crosses_output(motion, target, [100, 100]));
        for (from, to) in [(20., 0.05), (0.05, 20.)] {
            let mut curve = BezierSample {
                t: 0.,
                y: [-0.5, 1.5],
            };
            constrain_scale(&mut curve, from, to);
            for step in 0..=100 {
                curve.t = step as f32 / 100.;
                assert!(from + (to - from) * f64::from(curve.value()) > 0.);
            }
        }
    }

    #[test]
    fn reanchored_camera_and_grid_follow_the_same_screen_path_as_vertices() {
        let mut view = Viewport::new(
            axial_management::Rect::new([1 << 60, -(1 << 60) - 1080], [1920, 1080])
                .expect("valid distant viewport"),
            [1; 2],
        );
        let point = [(1 << 60) + 256, -(1 << 60) + 512];
        let normal = view.camera();
        view.scale = 0.9;
        let middle = camera_at(normal, view.camera(), 0.7);
        view.rect = view
            .rect
            .translated([128, 0])
            .expect("pan stays within World bounds");
        view.scale = 2.75;
        let end = view.camera();
        let project = |camera: Camera| camera.screen_position(point, [0.; 2]);
        let a = project(middle);
        let b = project(end);
        for t in [0., 0.2, 0.8, 1., 1.05] {
            let pos = project(camera_at(middle, end, t));
            for i in 0..2 {
                assert!((pos[i] - (a[i] + t * (b[i] - a[i]))).abs() < 1e-8);
            }
        }
        view.scale = 1.;
        assert_eq!(view.camera().origin, [(1 << 60) + 128, -(1 << 60)]);
        assert_eq!(view.camera().fractional_offset, [0.; 2]);
    }

    #[test]
    fn a_peer_tracks_a_crossing_camera_even_before_the_frame_enters_its_view() {
        let start = Instant::now();
        let config = AnimationConfig {
            duration_ms: 100,
            easing: [0., 0., 1., 1.],
            ..Default::default()
        };
        let size = [100, 80];
        let mut view = Viewport::new(
            axial_management::Rect::new([200, -80], size).expect("valid viewport"),
            [1; 2],
        );
        view.scale = 2.;
        let from = Camera {
            origin: [-400, 0],
            ..Camera::default()
        };
        view.motion = Some(ViewMotion {
            start,
            from,
            grid_from: 0.,
            grid_to: 1.,
        });
        let observe = |ms, observer| {
            view.observed_at(config, start + Duration::from_millis(ms), observer, size)
        };
        let here = Camera::default();
        assert_eq!(observe(0, here), (from, true));
        let (mid, moving) = observe(50, here);
        assert!(moving);
        assert_eq!(mid, view.at(config, start + Duration::from_millis(50)).0);
        assert_eq!(mid.scale, 1.5);
        assert!(
            !observe(
                0,
                Camera {
                    origin: [0, 500],
                    ..here
                }
            )
            .1
        );
        assert_eq!(observe(100, here), (view.camera(), false));
    }

    #[test]
    fn viewport_outline_stays_centered_during_pan_and_zoom() {
        let from = Camera::default();
        let to = Camera {
            origin: [240, -160],
            scale: 0.5,
            ..from
        };
        let outline = Outline {
            decoration: axial_core::Decoration::solid([1.; 4]),
            shader: ShaderId::custom(1),
        };
        for (t, expected) in [
            (0., [0., 0., 960., 640.]),
            (0.5, [120., 80., 720., 480.]),
            (1., [240., 160., 480., 320.]),
        ] {
            let mut items = Vec::new();
            viewport_frame(
                camera_at(from, to, t).scale,
                [960, 640],
                outline,
                &mut items,
            );
            let [LayoutItem::Guide { rect, .. }] = items.as_slice() else {
                panic!("expected a single custom outline");
            };
            assert_eq!(*rect, expected);
        }
    }
}
