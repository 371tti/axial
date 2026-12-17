use super::*;
use axial_management::Rect;
use std::cmp::Reverse;

// Use doubled centers and wide differences: the World can span the i64 range.
fn edge(r: Rect, axis: usize, side: i8) -> i128 {
    i128::from(if side > 0 {
        r.end()[axis]
    } else {
        r.origin()[axis]
    })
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
            // Resize starts at the grid line behind the moving edge.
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

// Between consecutive vertical edges the covering rectangles never change.
// Each such strip must be covered continuously from bottom to top.
fn covered(target: Rect, front: impl Iterator<Item = Rect>) -> bool {
    let mut covers: Vec<_> = front
        .filter(|&r| overlaps(target, r, 0) && overlaps(target, r, 1))
        .collect();
    covers.sort_unstable_by_key(|r| r.origin()[1]);
    let [left, bottom] = target.origin();
    let [right, top] = target.end();
    let mut x = left;
    while x < right {
        let mut y = bottom;
        let mut next = right;
        for r in &covers {
            if r.origin()[0] <= x && x < r.end()[0] && r.origin()[1] <= y {
                next = next.min(r.end()[0]);
                y = y.max(r.end()[1]);
                if y >= top {
                    break;
                }
            }
        }
        if y < top {
            return false;
        }
        x = next;
    }
    true
}

fn reveal(view: Rect, target: Rect, axis: usize, dir: i8, grid: [u32; 2]) -> [i64; 2] {
    [0, 1].map(|i| {
        let low = edge(view, i, -1);
        let high = edge(view, i, 1);
        let g = i128::from(grid[i]);
        // The high edge sets the minimum shift in cells, the low edge the maximum.
        let min = (edge(target, i, 1) - high + g - 1).div_euclid(g);
        let max = (edge(target, i, -1) - low).div_euclid(g);
        let shift = if min <= max {
            0.clamp(min, max)
        } else if i != axis {
            (center(target, i) - center(view, i) + g).div_euclid(2 * g)
        } else if dir > 0 {
            min
        } else {
            max
        };
        let first = (i128::from(i64::MIN) - low + g - 1).div_euclid(g);
        let last = (i128::from(i64::MAX) - high).div_euclid(g);
        (low + shift.clamp(first, last) * g) as i64
    })
}

impl AxialWm {
    fn reveal_window(
        &mut self,
        desktop: &DesktopView,
        target: Rect,
        axis: usize,
        dir: i8,
        actions: &mut Vec<Action>,
    ) {
        let view = self.viewport(desktop.viewport);
        let origin = reveal(view, target, axis, dir, self.grid);
        if view.origin() != origin {
            self.start_view(desktop).rect = Rect::new(origin, view.size()).unwrap();
            actions.push(Action::Redraw);
        }
    }

    pub(super) fn focus_direction(
        &mut self,
        desktop: &DesktopView,
        axis: usize,
        dir: i8,
        visible_only: bool,
        actions: &mut Vec<Action>,
    ) {
        let view = self.viewport(desktop.viewport);
        let from = desktop
            .focused_window
            .map_or(view, |id| self.window(id).rect);
        let mut candidates: Vec<_> = self
            .windows
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.minimized && !w.fills())
            .filter_map(|(z, w)| Some((focus_rank(from, w.rect, axis, dir)?, Reverse(z), w.id)))
            .collect();
        candidates.sort_unstable_by_key(|&(rank, z, id)| (rank, z, id.get()));
        for (_, Reverse(z), id) in candidates {
            let target = self.windows[z].rect;
            if visible_only
                && covered(
                    target,
                    self.windows[z + 1..]
                        .iter()
                        .filter(|w| !w.minimized)
                        .map(|w| w.rect),
                )
            {
                continue;
            }
            self.reveal_window(desktop, target, axis, dir, actions);
            self.raise(id, desktop, actions);
            break;
        }
    }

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
        let view = self.viewport(desktop.viewport);
        let windows = || {
            self.windows
                .iter()
                .filter(|w| !w.minimized && !w.fills())
                .map(|w| (w.id, w.rect))
        };
        let source = focus.map(|id| self.windows.iter().find(|w| w.id == id).unwrap().rect);
        let carry = mode == Mode::Carry;
        if mode == Mode::Resize && focus.is_none() {
            return;
        }
        let resize_id = focus.filter(|_| mode == Mode::Resize);
        let mut edges = resize_id.map_or([0; 2], |id| {
            self.seats[desktop.seat]
                .key_edges
                .get(&id)
                .copied()
                .unwrap_or_default()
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
                .chain(desktop.other_viewports().map(|id| self.viewport(id)));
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
            let rect = self.window(id).rect;
            let next = geometry::resized(
                rect,
                axis,
                edges[axis],
                distance,
                grid,
                desktop.size_limits(id).unwrap()[axis],
            );
            if next == rect {
                return;
            }
            self.start_window(id, actions);
            let w = self.window(id);
            w.rect = next;
            self.seats[desktop.seat].key_edges.insert(id, edges);
            actions.push(resize(id, next.size(), false));
            return;
        }
        let mut delta = [0; 2];
        delta[axis] = distance;
        if carry && let (Some(id), Some(rect)) = (focus, source) {
            let Some(moved) = rect.translated(delta) else {
                return;
            };
            if let Some((other, target)) = windows()
                .rev()
                .find(|(other, t)| *other != id && overlaps(moved, *t, 0) && overlaps(moved, *t, 1))
            {
                let (Some(next), Some(back)) = (
                    Rect::new(target.origin(), rect.size()),
                    Rect::new(rect.origin(), target.size()),
                ) else {
                    return;
                };
                self.start_window(id, actions);
                self.window(id).rect = next;
                self.start_window(other, actions);
                self.window(other).rect = back;
                self.reveal_window(desktop, next, axis, dir, actions);
                return;
            }
        }
        self.move_view(desktop, delta, focus.filter(|_| carry), actions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: i64, y: i64, w: u32, h: u32) -> Rect {
        Rect::new([x, y], [w, h]).unwrap()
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
    fn focus_prefers_an_aligned_window() {
        let a = rect(200, 200, 200, 200);
        let aligned = rect(650, 200, 230, 200);
        assert!(focus_rank(a, aligned, 0, 1) < focus_rank(a, rect(401, 0, 100, 100), 0, 1));
        assert_eq!(focus_rank(a, aligned, 0, -1), None);
    }

    #[test]
    fn reveal_keeps_a_visible_window_still_and_fits_both_axes_in_whole_steps() {
        let view = rect(0, 0, 800, 600);
        assert_eq!(reveal(view, rect(500, 0, 300, 600), 0, 1, [100; 2]), [0, 0]);
        assert_eq!(
            reveal(view, rect(900, 600, 250, 300), 0, 1, [100; 2]),
            [400, 300]
        );
        assert_eq!(
            reveal(view, rect(-1, -170, 200, 200), 0, 1, [120, 135]),
            [-120, -270]
        );
    }

    #[test]
    fn reveal_prefers_the_requested_edge_and_centers_an_oversized_cross_axis() {
        let view = rect(0, 0, 800, 600);
        let target = rect(-200, 100, 1200, 1000);
        assert_eq!(reveal(view, target, 0, 1, [100; 2]), [200, 300]);
        assert_eq!(reveal(view, target, 0, -1, [100; 2]), [-200, 300]);
        let off_grid = rect(50, 0, 800, 600);
        assert_eq!(reveal(view, off_grid, 0, 1, [100; 2]), [100, 0]);
        assert_eq!(reveal(view, off_grid, 0, -1, [100; 2]), [0, 0]);
    }

    #[test]
    fn adjacent_occluders_hide_a_window_but_a_pixel_gap_keeps_it_visible() {
        let target = rect(-50, -50, 100, 100);
        let front = [
            rect(-50, -50, 40, 100),
            rect(-10, -50, 60, 50),
            rect(-10, 0, 60, 50),
        ];
        assert!(covered(target, front.into_iter()));
        assert!(!covered(
            target,
            [front[0], front[1], rect(-10, 1, 60, 50)].into_iter()
        ));
    }
}
