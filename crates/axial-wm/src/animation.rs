use std::time::{Duration, Instant};

use axial_core::{
    BezierSample, Camera, DesktopView, Effect, LayoutItem, ShaderId, WindowPlacement,
    WindowTransition,
};
use serde::Deserialize;

use crate::{
    AxialWm, Viewport, Window, fit,
    geometry::{pan, translate},
};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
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
    pub(super) fn validate(self) -> Result<(), String> {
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

    fn sample(self, start: Instant, now: Instant) -> Option<BezierSample> {
        let elapsed = now.saturating_duration_since(start);
        let duration = Duration::from_millis(self.duration_ms.into());
        if elapsed >= duration {
            return None;
        }
        let [x1, y1, x2, y2] = self.easing;
        // Solve x(t) once per active transition. Bisection also handles zero
        // derivatives at the endpoints and at t=0.5 for x1=1, x2=0.
        let time = elapsed.as_secs_f64() / duration.as_secs_f64();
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
    pan(&mut from, delta.map(|d| -d * t / scale));
    from.scale = scale;
    from
}

impl AxialWm {
    pub(super) fn view_at(&self, now: Instant) -> (Camera, f32, bool) {
        let Some(m) = &self.view_motion else {
            return (self.view.camera(), 0., false);
        };
        let Some(mut curve) = self.animation.sample(m.start, now) else {
            return (self.view.camera(), m.grid_to, false);
        };
        constrain_scale(&mut curve, m.from.scale, self.view.scale);
        let t = curve.value();
        let opacity = (m.grid_from + (m.grid_to - m.grid_from) * t).clamp(0., 1.);
        (
            camera_at(m.from, self.view.camera(), f64::from(t)),
            opacity,
            m.grid_from > 0. || m.grid_to > 0.,
        )
    }

    /// Capture only numeric geometry. Buffers keep their normal commit lifetime.
    pub(super) fn start_view(&mut self, desktop: &DesktopView<'_>) {
        let now = Instant::now();
        let (from, grid_from, _) = self.view_at(now);
        self.view_motion = Some(ViewMotion {
            start: now,
            from,
            grid_from,
            grid_to: if self.bindings.mod_held() { 1. } else { 0. },
        });
        for window in &mut self.windows {
            if window.visible(self.animation, now) {
                window.retarget(desktop, self.view, self.animation, now);
            }
        }
    }

    pub(super) fn grid_guide(&self, camera: Camera, output: [u32; 2], opacity: f32) -> LayoutItem {
        let alpha = opacity * self.animation.grid_opacity;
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
            (nearest as f64 + camera.fractional_offset[i]) * camera.scale
        });
        LayoutItem::Guide {
            rect: [0., 0., f64::from(output[0]), f64::from(output[1])],
            color: [0.28 * alpha, 0.55 * alpha, 0.92 * alpha, alpha],
            effect: Effect {
                shader: ShaderId::custom(1),
                parameters: [phase[0], phase[1], pitch[0], pitch[1]].map(|n| n as f32),
                ..Effect::default()
            },
        }
    }
}

/// Project the 100% viewport about the pointer, just like releasing Mod.
/// The outline stays in screen space while the world pans underneath.
pub(super) fn viewport_frame(
    normal: Camera,
    camera: Camera,
    output: [u32; 2],
    opacity: f32,
    items: &mut Vec<LayoutItem>,
) {
    let rectangles = viewport_outline(normal, camera, output);
    for rect in rectangles {
        items.push(LayoutItem::Guide {
            rect,
            color: [0.35 * opacity, 0.68 * opacity, opacity, opacity],
            effect: Effect::default(),
        });
    }
}

fn viewport_outline(normal: Camera, camera: Camera, output: [u32; 2]) -> [[f64; 4]; 4] {
    let [x, y] = camera.screen_position(normal.origin, normal.fractional_offset);
    let [w, h] = output.map(|n| f64::from(n) * camera.scale / normal.scale);
    let line = 2_f64.min(w / 2.).min(h / 2.);
    [
        [x, y, w, line],
        [x, y + h - line, w, line],
        [x, y + line, line, h - 2. * line],
        [x + w - line, y + line, line, h - 2. * line],
    ]
}

pub(super) struct WindowMotion {
    start: Instant,
    from: [f64; 4],
    opacity: f32,
}

impl Window {
    pub(super) fn target(
        &self,
        desktop: &DesktopView<'_>,
        view: Viewport,
    ) -> Option<(WindowPlacement, [f64; 4])> {
        let committed = desktop.window(self.id)?.size?;
        let size = desktop.pending_size(self.id).unwrap_or(committed);
        let (mut origin, mut fractional_offset, mut scale) = if self.fills() {
            let (offset, area) = crate::work_area(desktop, self.fullscreen);
            let mut camera = view.normal;
            pan(&mut camera, offset.map(f64::from));
            (camera.origin, camera.fractional_offset, fit(area, size))
        } else {
            let (origin, fraction) = self.placement.origin(size);
            (origin, fraction, self.placement.scale)
        };
        if self.minimized {
            translate(
                &mut origin,
                &mut fractional_offset,
                size.map(|n| f64::from(n) * scale * 0.05),
            );
            scale *= 0.9;
        }
        // An XDG configure is asynchronous. Stretch only until its buffer arrives.
        let placement = WindowPlacement {
            window: self.id,
            accepts_input: !self.minimized,
            origin,
            fractional_offset,
            scale: [0, 1].map(|i| scale * (f64::from(size[i]) / f64::from(committed[i]))),
            transition: None,
            effect: Effect::default(),
        };
        let rect = placement.target_rect(view.camera(), committed);
        Some((placement, rect))
    }

    fn opacity(&self) -> f32 {
        if self.minimized { 0. } else { 1. }
    }

    fn visible(&self, config: AnimationConfig, now: Instant) -> bool {
        !self.minimized
            || self.motion.as_ref().is_some_and(|m| {
                m.opacity > 0.
                    && now.saturating_duration_since(m.start)
                        < Duration::from_millis(config.duration_ms.into())
            })
    }

    fn transition(
        &self,
        config: AnimationConfig,
        now: Instant,
        target: [f64; 4],
    ) -> Option<(WindowTransition, f32)> {
        let motion = self.motion.as_ref()?;
        let mut easing = config.sample(motion.start, now)?;
        constrain_scale(&mut easing, motion.from[2], target[2]);
        constrain_scale(&mut easing, motion.from[3], target[3]);
        Some((
            WindowTransition {
                from: motion.from,
                easing,
            },
            motion.opacity,
        ))
    }

    pub(super) fn retarget(
        &mut self,
        desktop: &DesktopView<'_>,
        view: Viewport,
        config: AnimationConfig,
        now: Instant,
    ) {
        if config.duration_ms == 0 {
            return;
        }
        let Some((_, rect)) = self.target(desktop, view) else {
            return;
        };
        let (from, opacity) =
            self.transition(config, now, rect)
                .map_or((rect, self.opacity()), |(t, alpha)| {
                    let opacity = alpha + (self.opacity() - alpha) * t.easing.value();
                    (t.sample(rect), opacity.clamp(0., 1.))
                });
        self.motion = Some(WindowMotion {
            start: now,
            from,
            opacity,
        });
    }

    pub(super) fn layout(
        &self,
        desktop: &DesktopView<'_>,
        view: Viewport,
        config: AnimationConfig,
        now: Instant,
    ) -> Option<(WindowPlacement, bool)> {
        if !self.visible(config, now) {
            return None;
        }
        let (mut placement, target) = self.target(desktop, view)?;
        let Some((t, alpha)) = self.transition(config, now, target) else {
            return Some((placement, false));
        };
        if alpha != self.opacity() {
            placement.effect.shader = ShaderId::custom(0);
            placement.effect.parameters = [alpha, self.opacity(), 0., 0.];
        } else if t.from == target {
            return Some((placement, false));
        }
        placement.transition = Some(t);
        Some((placement, crosses_output(t, target, desktop.output_size)))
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
    fn elapsed_time_selects_x_instead_of_the_curve_parameter() {
        let start = Instant::now();
        let mut config = AnimationConfig {
            duration_ms: 1000,
            ..Default::default()
        };
        // x(t) = t^3. At 125 ms t is 1/2 and y(t) = 7/8.
        config.easing = [0., 1., 0., 1.];
        let now = start + Duration::from_millis(125);
        assert_eq!(config.sample(start, now).unwrap().value(), 0.875);
        config.easing = [0., 0., 1., 1.];
        assert!((config.sample(start, now).unwrap().value() - 0.125).abs() < 1e-6);
        config.easing = [1., 0., 0., 1.];
        let mid = start + Duration::from_millis(500);
        assert_eq!(config.sample(start, mid).unwrap().value(), 0.5);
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
        let mut view = Viewport::default();
        view.normal.origin = [1 << 60, -(1 << 60)];
        let point = [(1 << 60) + 256, -(1 << 60) + 512];
        let cursor = [1919.75, 1080.25];
        let normal = view.camera();
        view.zoom_at(cursor, 0.9);
        let middle = camera_at(normal, view.camera(), 0.7);
        view.normal.origin[0] += 128;
        view.zoom_at(cursor, 2.75);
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
        view.zoom_at(cursor, 1.);
        assert_eq!(view.camera().origin, [(1 << 60) + 128, -(1 << 60)]);
        assert_eq!(view.camera().fractional_offset, [0.; 2]);
    }

    #[test]
    fn viewport_outline_tracks_the_normal_view_under_zoom_and_pan() {
        let normal = Camera {
            origin: [100, -50],
            fractional_offset: [0.5, 0.25],
            scale: 1.,
        };
        let cursor = [320., 240.];
        let mut view = Viewport::default();
        view.normal = normal;
        view.zoom_at(cursor, 0.9);
        let camera = view.camera();
        let outline = viewport_outline(normal, camera, [960, 640]);
        assert!((outline[0][0] - 32.).abs() < 1e-9);
        assert!((outline[0][1] - 24.).abs() < 1e-9);
        assert_eq!(&outline[0][2..], [864., 2.]);
        assert!((outline[1][0] - 32.).abs() < 1e-9);
        assert!((outline[1][1] - 598.).abs() < 1e-9);
        assert_eq!(&outline[1][2..], [864., 2.]);
        assert!((outline[2][0] - 32.).abs() < 1e-9);
        assert!((outline[2][1] - 26.).abs() < 1e-9);
        assert_eq!(&outline[2][2..], [2., 572.]);
        assert_eq!(outline[3][0], 894.);
        assert!((outline[3][1] - 26.).abs() < 1e-9);
        assert_eq!(&outline[3][2..], [2., 572.]);

        let mut panned = normal;
        pan(&mut panned, [40., 24.]);
        view.normal = panned;
        view.zoom_at(cursor, 0.9);
        let camera = view.camera();
        let outline = viewport_outline(panned, camera, [960, 640]);
        assert!((outline[0][0] - 32.).abs() < 1e-9);
        assert!((outline[0][1] - 24.).abs() < 1e-9);
        assert_eq!(&outline[0][2..], [864., 2.]);
    }
}
