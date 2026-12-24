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
    let span = i128::from(width);
    let mut strip = Vec::new();
    let mut corner = None;
    for (i, r) in windows {
        let ahead = far(r);
        if ahead <= -span {
            continue;
        }
        if overlaps(source, r, cross) {
            strip.push((i, r));
        } else if (r.end()[cross] == lo || r.origin()[cross] == hi) && near(r) <= 0 {
            // From a single shared corner, slide back to the first aligned edge.
            let distance = if near(r) == 0 {
                span.min(ahead)
            } else if ahead > 0 {
                ahead
            } else {
                ahead + span
            };
            corner = Some(corner.map_or(distance, |d: i128| d.min(distance)));
        }
    }
    strip.sort_unstable_by_key(|&(_, r)| near(r));
    let mut distance = strip.first().map(|&(_, r)| near(r)).or(corner)?;
    if distance < 0 {
        // Clear overlapping windows until the whole source fits at a grid stop.
        distance = 0;
        for &(_, r) in &strip {
            if near(r) >= distance {
                break;
            }
            distance = distance.max(geometry::grid_line(far(r) + span, 1, grid));
        }
    }
    if distance != 0 {
        let cells = distance / i128::from(grid);
        if cells == 0 {
            return None;
        }
        let mut delta = [0; 2];
        delta[axis] = i64::try_from(sign * cells * i128::from(grid)).ok()?;
        return Some(BoundaryCarry {
            target: source.translated(delta)?,
            group: Vec::new(),
        });
    }

    // Track uninterrupted coverage of both sides parallel to travel.
    let (mut lower, mut upper, mut end) = (0, 0, 0);
    for (i, &(_, r)) in strip.iter().enumerate() {
        let a = r.origin()[cross];
        let b = r.end()[cross];
        if a < lo || b > hi || near(r) > lower.min(upper) {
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
    None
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

impl AxialWm {
    pub(super) fn reveal_window(
        &mut self,
        desktop: &DesktopView,
        target: Rect,
        direction: Option<(usize, i8)>,
        actions: &mut Vec<Action>,
    ) {
        let view = self.viewport(desktop.viewport);
        let next = view.revealing(target, self.grid, direction);
        if view != next {
            self.start_view(desktop).rect = next;
            actions.push(Action::Redraw);
        }
    }

    fn neighbors(&self, exclude: Option<usize>) -> impl Iterator<Item = (usize, Rect)> {
        self.windows
            .iter()
            .enumerate()
            .filter(move |(i, w)| w.normal() && Some(*i) != exclude)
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
                    self.activate(
                        self.windows[i].id,
                        desktop,
                        Activation::Direction(axis, dir),
                        actions,
                    );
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
                let carry = desktop.focused_window.filter(|_| step == Step::Carry);
                self.move_view(desktop, delta, carry, actions);
            }
            Step::Swap => {
                let Some(i) = self.focused_normal_index(desktop) else {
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
                    assert!(
                        window.reposition(next, self.animation, now),
                        "swap only moves normal windows"
                    );
                }
                actions.push(Action::Redraw);
                self.reveal_window(desktop, plan.target, Some((axis, dir)), actions);
            }
            Step::Resize | Step::ResizeBoundary => {
                let Some(i) = self.focused_normal_index(desktop) else {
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
        let down =
            |windows: [Rect; 4]| boundary_carry(source, windows.into_iter().enumerate(), 1, -1, 10);
        assert_eq!(down(below).expect("complete perimeter").group.len(), 4);
        below[0] = rect(0, 0, 10, 39);
        assert!(down(below).is_none());
    }

    #[test]
    fn swap_stops_at_the_first_gap_then_requires_a_complete_neighbor() {
        let source = rect(-40, 0, 20, 20);
        let neighbor = rect(0, 0, 40, 20);
        let step = |r, next| {
            boundary_carry(
                r,
                [(0, rect(70, 0, 20, 20)), (1, next)].into_iter(),
                0,
                1,
                10,
            )
        };
        let plan = step(source, neighbor).expect("close gap");
        assert!(plan.group.is_empty());
        assert_eq!(plan.target, rect(-20, 0, 20, 20));
        let swap = step(plan.target, neighbor).expect("swap after contact");
        assert_eq!(swap.target, rect(20, 0, 20, 20));
        assert_eq!(swap.group, [(1, rect(-20, 0, 40, 20))]);
        assert!(step(plan.target, rect(0, 0, 20, 10)).is_none());
    }

    #[test]
    fn swap_leaves_an_overlap_at_the_first_gap_that_fits_on_the_grid() {
        let source = rect(0, 0, 20, 20);
        let row = [
            rect(90, 0, 20, 20),
            rect(0, 0, 23, 20),
            rect(45, 10, 18, 20),
        ];
        let plan = boundary_carry(source, row.into_iter().enumerate(), 0, 1, 10)
            .expect("the first gap is too small after snapping, the next fits exactly");
        assert_eq!(plan.target, rect(70, 0, 20, 20));
        assert!(plan.group.is_empty());
    }

    #[test]
    fn side_steps_keep_internal_corners_and_allow_perpendicular_swap() {
        for (axis, dir) in [(0, 1), (0, -1), (1, 1), (1, -1)] {
            let tile = |start: i64, span: u32, side: i64| {
                let start = if dir > 0 {
                    start
                } else {
                    -start - i64::from(span)
                };
                if axis == 0 {
                    rect(start, side, span, 20)
                } else {
                    rect(side, start, 20, span)
                }
            };
            let b = tile(0, 40, 0);
            let a = tile(40, 20, 0);
            let step = |r, i, d| boundary_carry(r, [b, a].into_iter().enumerate(), i, d, 10);
            let mut c = tile(-20, 20, 20);
            for x in [0, 20, 40, 60] {
                let plan = step(c, axis, dir).expect("next side corner");
                assert!(plan.group.is_empty());
                c = plan.target;
                assert_eq!(c, tile(x, 20, 20));
                if x == 40 {
                    let swap = step(c, 1 - axis, -1).expect("C swaps with A");
                    assert_eq!(swap.target, a);
                    assert_eq!(swap.group, [(1, c)]);
                }
            }
            assert!(step(c, axis, dir).is_none());
            assert_eq!(
                step(c, axis, -dir).expect("return along A").target,
                tile(40, 20, 20)
            );
            assert_eq!(
                step(c, 1 - axis, -1).expect("turn around A").target,
                tile(60, 20, 0)
            );
            let plan = step(tile(10, 20, 0), axis, dir).expect("clear B and A");
            assert_eq!(plan.target, tile(60, 20, 0));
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
