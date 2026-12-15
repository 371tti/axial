use super::*;
use axial_management::Rect;
use std::cmp::Reverse;

// Use doubled centers and wide differences: the World can span the i64 range.
fn edge(r: Rect, axis: usize, side: i8) -> i128 {
    i128::from(r.origin[axis])
        + if side > 0 {
            i128::from(r.size[axis])
        } else {
            0
        }
}
fn center(r: Rect, axis: usize) -> i128 {
    edge(r, axis, -1) + edge(r, axis, 1)
}
fn overlaps(a: Rect, b: Rect, i: usize) -> bool {
    edge(a, i, -1) < edge(b, i, 1) && edge(b, i, -1) < edge(a, i, 1)
}

fn outward(distance: i128, grid: u32) -> i128 {
    let g = i128::from(grid);
    distance.signum() * ((distance.abs() + g - 1) / g) * g
}

fn boundary(
    source: Rect,
    targets: impl Iterator<Item = Rect>,
    axis: usize,
    dir: i8,
    moving: Option<i8>,
    grid: u32,
) -> Option<i64> {
    let start = edge(source, axis, moving.unwrap_or(dir));
    targets
        .filter(|&r| overlaps(source, r, 1 - axis))
        .flat_map(|r| {
            [dir, -dir]
                .into_iter()
                .take(if moving.is_some() { 2 } else { 1 })
                .map(move |side| edge(r, axis, side) - start)
        })
        .filter(|d| d.signum() == i128::from(dir))
        .min_by_key(|d| d.abs())
        .and_then(|d| {
            // Resize::step starts at the grid line behind the moving edge.
            // Measure to the outward target line even when the edge starts off grid.
            let distance = if moving.is_some() {
                let g = i128::from(grid);
                let sign = i128::from(dir);
                let base = (sign * start).div_euclid(g);
                let target = (sign * (start + d) + g - 1).div_euclid(g);
                (target - base) * g * sign
            } else {
                outward(d, grid)
            };
            i64::try_from(distance).ok()
        })
}

fn focus_rank(from: Rect, to: Rect, axis: usize, dir: i8) -> Option<(bool, i128, i128)> {
    let sign = i128::from(dir);
    if (center(to, axis) - center(from, axis)) * sign <= 0 {
        return None;
    }
    let cross = 1 - axis;
    Some((
        !overlaps(from, to, cross),
        ((edge(to, axis, -dir) - edge(from, axis, dir)) * sign).max(0),
        (center(to, cross) - center(from, cross)).abs(),
    ))
}

fn reveal(
    view: Rect,
    target: Rect,
    axis: usize,
    dir: i8,
    centered: bool,
    grid: [u32; 2],
) -> [i64; 2] {
    [0, 1].map(|i| {
        let g = i128::from(grid[i]);
        let delta = if centered {
            (center(target, i) - center(view, i) + g).div_euclid(2 * g) * g
        } else {
            let point = if axis == i {
                edge(target, i, dir)
            } else if edge(target, i, 1) <= edge(view, i, -1) {
                edge(target, i, -1)
            } else if edge(target, i, -1) >= edge(view, i, 1) {
                edge(target, i, 1)
            } else {
                return 0;
            };
            outward(
                point - point.clamp(edge(view, i, -1), edge(view, i, 1)),
                grid[i],
            )
        };
        delta.clamp(i64::MIN.into(), i64::MAX.into()) as i64
    })
}

impl AxialWm {
    pub(super) fn step(
        &mut self,
        mode: Mode,
        desktop: &DesktopView,
        axis: usize,
        dir: i8,
        shift: bool,
        actions: &mut Vec<Action>,
    ) {
        let focus = self.focused(desktop);
        let grid = self.grid[axis];
        let step = i64::from(dir) * i64::from(grid);
        if !shift && matches!(mode, Mode::Pan | Mode::Carry) {
            let mut delta = [0; 2];
            delta[axis] = step;
            self.move_view(
                desktop,
                delta,
                focus.filter(|_| mode == Mode::Carry),
                actions,
            );
            return;
        }
        let camera = self.view.normal;
        let view = Rect {
            origin: camera.origin,
            size: desktop.output_size,
        };
        let windows = || {
            self.windows
                .iter()
                .filter(|w| !w.minimized && !w.fills())
                .filter_map(|w| Some((w.id, w.world_rect(desktop, camera)?)))
        };
        let source = focus.and_then(|id| {
            self.windows
                .iter()
                .find(|w| w.id == id)?
                .world_rect(desktop, camera)
        });
        if mode == Mode::CarryResize {
            let from = source.unwrap_or_else(|| Rect {
                origin: [0, 1].map(|i| view.origin[i].saturating_add((view.size[i] / 2).into())),
                size: [1; 2],
            });
            if let Some((_, id, target)) = windows()
                .enumerate()
                .filter_map(|(z, (id, r))| {
                    let rank = focus_rank(from, r, axis, dir)?;
                    Some(((rank, Reverse(z), id.get()), id, r))
                })
                .min_by_key(|entry| entry.0)
            {
                let delta = reveal(view, target, axis, dir, shift, self.grid);
                self.move_view(desktop, delta, None, actions);
                self.raise(id, desktop, actions);
            }
            return;
        }
        let carry = mode == Mode::Carry;
        if mode == Mode::Resize && focus.is_none() {
            return;
        }
        let resize_id = focus.filter(|_| mode == Mode::Resize);
        let mut edges = resize_id.map_or([0; 2], |id| {
            self.windows.iter().find(|w| w.id == id).unwrap().key_edges
        });
        if edges[axis] == 0 {
            edges[axis] = dir
        }
        let distance = if shift {
            let pan = mode == Mode::Pan;
            let Some(reference) = (if pan { Some(view) } else { source }) else {
                return;
            };
            let targets = windows()
                .filter(|(id, _)| pan || Some(*id) != focus)
                .map(|(_, r)| r)
                .chain((!pan).then_some(view))
                .chain(desktop.other_outputs().map(|(c, size)| Rect {
                    origin: c.origin,
                    size,
                }));
            let Some(d) = boundary(
                reference,
                targets,
                axis,
                dir,
                resize_id.map(|_| edges[axis]),
                grid,
            ) else {
                return;
            };
            d
        } else {
            step
        };
        if let Some(id) = resize_id {
            let Some(size) = self
                .gesture
                .resize
                .as_ref()
                .map(|r| r.size)
                .or_else(|| requested_size(desktop, id))
            else {
                return;
            };
            let mut r = Resize::new(size, desktop.size_limits(id).unwrap(), edges);
            let mut placement = self.window(id).placement;
            r.step(&mut placement, axis, distance, grid);
            if !r.active {
                return;
            }
            self.start_window(id, desktop, actions);
            let w = self.window(id);
            w.placement = placement;
            w.key_edges = edges;
            if let Some(mouse) = &mut self.gesture.resize {
                mouse.size = r.size;
                mouse.active = false;
            }
            actions.push(resize(id, r.size, false));
            return;
        }
        let mut delta = [0; 2];
        delta[axis] = distance;
        let mut swap = None;
        if carry && let (Some(id), Some(rect)) = (focus, source) {
            let mut moved = rect;
            moved.origin[axis] = rect.origin[axis].saturating_add(distance);
            if let Some((other, target)) = windows()
                .rev()
                .find(|(other, t)| *other != id && overlaps(moved, *t, 0) && overlaps(moved, *t, 1))
            {
                delta = [0, 1].map(|i| {
                    snap(
                        target.origin[i].saturating_sub(rect.origin[i]),
                        0.,
                        self.grid[i],
                    )
                });
                swap = Some(other);
            }
        }
        self.move_view(desktop, delta, focus.filter(|_| carry), actions);
        if let Some(id) = swap {
            self.move_window(id, delta.map(i64::saturating_neg));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: i64, y: i64, w: u32, h: u32) -> Rect {
        Rect {
            origin: [x, y],
            size: [w, h],
        }
    }

    #[test]
    fn boundary_uses_facing_edge_for_pan_but_both_edges_for_resize() {
        let a = rect(0, 0, 110, 100);
        let targets = [rect(120, 100, 10, 100), rect(170, 50, 80, 100)];
        assert_eq!(boundary(a, targets.into_iter(), 0, 1, None, 50), Some(150));
        assert_eq!(
            boundary(a, targets.into_iter(), 0, 1, Some(1), 50),
            Some(100)
        );
        assert_eq!(boundary(a, targets.into_iter(), 1, -1, None, 50), None);
    }

    #[test]
    fn focus_prefers_an_aligned_window_and_reveals_only_the_required_edge() {
        let view = rect(0, 0, 800, 600);
        let a = rect(200, 200, 200, 200);
        let aligned = rect(650, 200, 230, 200);
        assert!(focus_rank(a, aligned, 0, 1) < focus_rank(a, rect(401, 0, 100, 100), 0, 1));
        assert_eq!(focus_rank(a, aligned, 0, -1), None);
        assert_eq!(reveal(view, aligned, 0, 1, false, [100; 2]), [100, 0]);
        assert_eq!(reveal(view, aligned, 0, 1, true, [100; 2]), [400, 0]);
        assert_eq!(
            reveal(view, rect(100, -170, 200, 100), 1, -1, false, [100; 2]),
            [0, -200]
        );
    }
}
