use super::*;
use bindings::Step;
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
                geometry::grid_line(start + d, dir, grid) - geometry::grid_line(start, -dir, grid)
            } else {
                geometry::grid_line(d, dir, grid)
            };
            i64::try_from(distance).ok()
        })
}

// A side can be formed by several touching or overlapping window edges.
fn spans(lo: i64, hi: i64, edges: impl Iterator<Item = (i64, i64)>) -> bool {
    let mut edges: Vec<_> = edges.collect();
    edges.sort_unstable();
    let mut end = lo;
    for (a, b) in edges {
        if a > end {
            return false;
        }
        end = end.max(b);
    }
    end == hi
}

struct BoundaryCarry {
    target: Rect,
    group: Vec<(usize, Rect)>,
}

// Sweep the leading edge outwards. A cut is possible only when every
// window we have entered has also ended, and the entire perimeter is lined.
fn boundary_carry(
    source: Rect,
    windows: impl Iterator<Item = (usize, Rect)>,
    axis: usize,
    dir: i8,
    grid: u32,
) -> Option<BoundaryCarry> {
    let cross = 1 - axis;
    let lo = source.origin()[cross];
    let hi = source.end()[cross];
    let sign = i128::from(dir);
    let start = edge(source, axis, dir);
    let near = |r| (edge(r, axis, -dir) - start) * sign;
    let far = |r| (edge(r, axis, dir) - start) * sign;
    let width = source.size()[axis];
    let mut strip: Vec<_> = windows
        .filter(|&(_, r)| overlaps(source, r, cross) && far(r) > -i128::from(width))
        .collect();
    let outer = strip.iter().map(|&(_, r)| far(r)).max()?;
    strip.sort_unstable_by_key(|&(_, r)| near(r));

    // Track uninterrupted coverage of both sides parallel to travel.
    let (mut lower, mut upper, mut end) = (0, 0, 0);
    for (i, &(_, r)) in strip.iter().enumerate() {
        let a = r.origin()[cross];
        let b = r.end()[cross];
        if near(r) < 0 || a < lo || b > hi || near(r) > lower.min(upper) {
            break;
        }
        end = end.max(far(r));
        if a == lo {
            lower = lower.max(far(r));
        }
        if b == hi {
            upper = upper.max(far(r));
        }
        if lower != end
            || upper != end
            || strip.get(i + 1).is_some_and(|&(_, next)| near(next) < end)
        {
            continue;
        }
        let region = &strip[..=i];
        let lined = |side: i8, at: i128| {
            spans(
                lo,
                hi,
                region
                    .iter()
                    .filter(|&&(_, r)| edge(r, axis, side) == at)
                    .map(|&(_, r)| (r.origin()[cross], r.end()[cross])),
            )
        };
        if !lined(-dir, start) {
            break;
        }
        if !lined(dir, start + sign * end) {
            continue;
        }
        // Both translations must preserve the grid and every internal offset.
        if !width.is_multiple_of(grid) || end % i128::from(grid) != 0 {
            break;
        }
        let mut forward = [0; 2];
        forward[axis] = i64::try_from(sign * end).ok()?;
        let mut back = [0; 2];
        back[axis] = -i64::from(dir) * i64::from(width);
        let group = region
            .iter()
            .map(|&(index, r)| Some((index, r.translated(back)?)))
            .collect::<Option<_>>()?;
        return Some(BoundaryCarry {
            target: source.translated(forward)?,
            group,
        });
    }
    // Clear the whole row or column, including windows underneath the source.
    let mut delta = [0; 2];
    delta[axis] = i64::try_from(geometry::grid_line(
        sign * (outer + i128::from(width)),
        dir,
        grid,
    ))
    .ok()?;
    Some(BoundaryCarry {
        target: source.translated(delta)?,
        group: Vec::new(),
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
            self.start_view(desktop).rect =
                Rect::new(origin, view.size()).expect("reveal clamps the viewport to World bounds");
            actions.push(Action::Redraw);
        }
    }

    fn neighbors(&self, exclude: Option<usize>) -> impl Iterator<Item = (usize, Rect)> {
        self.windows
            .iter()
            .enumerate()
            .filter(move |(i, w)| w.movable() && Some(*i) != exclude)
            .map(|(i, w)| (i, w.rect))
    }

    fn focus_target(&self, from: Rect, axis: usize, dir: i8, visible_only: bool) -> Option<usize> {
        // Stacking indices are unique, so an exact rank tie always goes to the front.
        let ranked = self
            .neighbors(None)
            .filter_map(|(z, rect)| Some((focus_rank(from, rect, axis, dir)?, Reverse(z))));
        if !visible_only {
            return ranked.min().map(|(_, Reverse(z))| z);
        }
        // Only compute occlusion for candidates closer than the first visible one.
        let mut candidates: Vec<_> = ranked.collect();
        candidates.sort_unstable();
        candidates.into_iter().find_map(|(_, Reverse(z))| {
            let front = self.windows[z + 1..]
                .iter()
                .filter(|w| !w.minimized)
                .map(|w| w.rect);
            (!covered(self.windows[z].rect, front)).then_some(z)
        })
    }

    pub(super) fn step(
        &mut self,
        step: Step,
        desktop: &DesktopView,
        axis: usize,
        dir: i8,
        actions: &mut Vec<Action>,
    ) {
        let grid = self.grid[axis];
        let unit = i64::from(dir) * i64::from(grid);
        let view = self.viewport(desktop.viewport);
        let distance = |resize: Option<(usize, i8)>| {
            let targets = self
                .neighbors(resize.map(|(i, _)| i))
                .map(|(_, r)| r)
                .chain(resize.map(|_| view))
                .chain(desktop.other_viewports().map(|id| self.viewport(id)));
            let source = resize.map_or(view, |(i, _)| self.windows[i].rect);
            boundary(
                source,
                targets,
                axis,
                dir,
                resize.map(|(_, edge)| edge),
                grid,
            )
        };
        match step {
            Step::Focus | Step::FocusVisible => {
                let from = desktop
                    .focused_window
                    .map_or(view, |id| self.window(id).rect);
                if let Some(i) = self.focus_target(from, axis, dir, step == Step::FocusVisible) {
                    let Window { id, rect, .. } = self.windows[i];
                    self.reveal_window(desktop, rect, axis, dir, actions);
                    self.raise(id, desktop, actions);
                }
            }
            Step::Pan | Step::Carry | Step::PanBoundary => {
                let mut delta = [0; 2];
                delta[axis] = if step == Step::PanBoundary {
                    let Some(d) = distance(None) else {
                        return;
                    };
                    d
                } else {
                    unit
                };
                let carry = self
                    .focused_index(desktop)
                    .filter(|_| step == Step::Carry)
                    .map(|i| self.windows[i].id);
                self.move_view(desktop, delta, carry, actions);
            }
            Step::Swap => {
                let Some(i) = self.focused_index(desktop) else {
                    return;
                };
                let Some(plan) = boundary_carry(
                    self.windows[i].rect,
                    self.neighbors(Some(i)),
                    axis,
                    dir,
                    grid,
                ) else {
                    return;
                };
                let now = Instant::now();
                for (index, next) in std::iter::once((i, plan.target)).chain(plan.group) {
                    let window = &mut self.windows[index];
                    window.retarget(self.animation, now);
                    window.rect = next;
                }
                actions.push(Action::Redraw);
                self.reveal_window(desktop, plan.target, axis, dir, actions);
            }
            Step::Resize | Step::ResizeBoundary => {
                let Some(i) = self.focused_index(desktop) else {
                    return;
                };
                let Window { id, rect, .. } = self.windows[i];
                let held = self.seats[desktop.seat]
                    .key_edges
                    .get(&id)
                    .map_or(0, |e| e[axis]);
                let edge = if held == 0 { dir } else { held };
                let delta = if step == Step::ResizeBoundary {
                    let Some(d) = distance(Some((i, edge))) else {
                        return;
                    };
                    d
                } else {
                    unit
                };
                let limits = desktop
                    .size_limits(id)
                    .expect("resize target belongs to the desktop");
                let next = geometry::resized(rect, axis, edge, delta, grid, limits.axis(axis));
                if next != rect {
                    self.place(id, next, resizing(false), actions);
                    self.seats[desktop.seat].key_edges.entry(id).or_default()[axis] = edge;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: i64, y: i64, w: u32, h: u32) -> Rect {
        Rect::new([x, y], [w, h]).expect("valid navigation test rectangle")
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
    fn swap_exchanges_the_first_complete_column_and_is_reversible() {
        let source = rect(-60, 0, 60, 80);
        let row = [rect(0, 0, 40, 30), rect(0, 30, 40, 50), rect(40, 0, 70, 80)];
        let mut plan = boundary_carry(source, row.into_iter().enumerate(), 0, 1, 10)
            .expect("complete adjacent column is swappable");
        assert_eq!(plan.target, rect(-20, 0, 60, 80));
        plan.group.sort_unstable_by_key(|&(i, _)| i);
        assert_eq!(
            plan.group,
            [(0, rect(-60, 0, 40, 30)), (1, rect(-60, 30, 40, 50))]
        );
        let back = boundary_carry(plan.target, plan.group.into_iter(), 0, -1, 10)
            .expect("reverse swap is possible");
        assert_eq!(back.target, source);
        for (i, r) in back.group {
            assert_eq!(r, row[i]);
        }
    }

    #[test]
    fn swap_skips_a_partial_seam_and_preserves_the_group_layout() {
        let source = rect(0, -20, 60, 20);
        let column = [rect(0, 0, 20, 10), rect(0, 10, 20, 20), rect(20, 0, 40, 30)];
        let plan = boundary_carry(source, column.into_iter().enumerate(), 1, 1, 10)
            .expect("full horizontal boundary is reachable");
        assert_eq!(plan.target, rect(0, 10, 60, 20));
        assert_eq!(plan.group.len(), 3);
        for (i, r) in plan.group {
            assert_eq!(
                r,
                column[i]
                    .translated([0, -20])
                    .expect("swapped group fits below the source")
            );
        }
    }

    #[test]
    fn swap_requires_the_whole_perimeter_but_allows_an_interior_gap() {
        let source = rect(0, 40, 60, 20);
        let mut below = [
            rect(0, 0, 10, 40),
            rect(50, 0, 10, 40),
            rect(10, 0, 40, 10),
            rect(10, 30, 40, 10),
        ];
        let down = |windows: [Rect; 4]| {
            boundary_carry(source, windows.into_iter().enumerate(), 1, -1, 10)
                .expect("window can move down")
        };
        assert_eq!(down(below).group.len(), 4);
        below[0] = rect(0, 0, 10, 39);
        let plan = down(below);
        assert!(plan.group.is_empty());
        assert_eq!(plan.target, rect(0, -20, 60, 20));
    }

    #[test]
    fn overlapping_window_clears_the_entire_row_in_one_step() {
        let source = rect(10, 10, 40, 40);
        let row = [
            rect(0, 0, 30, 60),
            rect(30, 0, 63, 60),
            rect(1000, 50, 10, 40),
        ];
        for (dir, x) in [(1, 100), (-1, -40)] {
            let plan = boundary_carry(source, row.into_iter().enumerate(), 0, dir, 10)
                .expect("overlapping window can leave the row");
            assert_eq!(plan.target, rect(x, 10, 40, 40));
            assert!(plan.group.is_empty());
        }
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
