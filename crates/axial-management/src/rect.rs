use serde::{Deserialize, Serialize};

/// Half-open World bounds. Both endpoints fit i64 and both spans fit u32.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "([i64; 2], [u32; 2])", into = "([i64; 2], [u32; 2])")]
pub struct Rect {
    lo: [i64; 2],
    hi: [i64; 2],
}

impl Rect {
    pub fn new(lo: [i64; 2], [w, h]: [u32; 2]) -> Option<Self> {
        if w == 0 || h == 0 {
            return None;
        }
        let hi = [lo[0].checked_add(w.into())?, lo[1].checked_add(h.into())?];
        Some(Self { lo, hi })
    }

    pub fn origin(self) -> [i64; 2] {
        self.lo
    }
    pub fn end(self) -> [i64; 2] {
        self.hi
    }
    pub fn size(self) -> [u32; 2] {
        [0, 1].map(|i| (self.hi[i] - self.lo[i]) as u32)
    }

    pub fn translated(self, [x, y]: [i64; 2]) -> Option<Self> {
        Self::new(
            [self.lo[0].checked_add(x)?, self.lo[1].checked_add(y)?],
            self.size(),
        )
    }

    pub fn aligned(self, grid: [u32; 2]) -> bool {
        (0..2).all(|i| {
            self.lo[i].rem_euclid(grid[i].into()) == 0 && self.size()[i].is_multiple_of(grid[i])
        })
    }

    fn margin(self, grid: [u32; 2]) -> [u32; 2] {
        [0, 1].map(|i| self.size()[i] % grid[i] / 2)
    }

    pub fn grid_origin(self, grid: [u32; 2]) -> [i64; 2] {
        let margin = self.margin(grid);
        [0, 1].map(|i| self.lo[i] + i64::from(margin[i]))
    }

    /// Center whole cells in this viewport. Client minima can extend the
    /// layout past the top or right edge, without moving its grid origin.
    pub fn grid_area(self, grid: [u32; 2], min_cells: [u32; 2]) -> Option<Self> {
        let size = self.size();
        let [w, h] = [0, 1].map(|i| (size[i] / grid[i]).max(min_cells[i]).checked_mul(grid[i]));
        Self::new(self.grid_origin(grid), [w?, h?])
    }

    /// Move by whole cells. Without a direction, prefer the nearest position
    /// with maximal overlap, even when the target is larger than the viewport.
    pub fn revealing(self, target: Rect, grid: [u32; 2], direction: Option<(usize, i8)>) -> Self {
        let origin = [0, 1].map(|i| {
            let g = i128::from(grid[i]);
            let low = i128::from(self.lo[i]);
            let high = i128::from(self.hi[i]);
            let a = i128::from(target.lo[i]) - low;
            let b = i128::from(target.hi[i]) - high;
            let ceil = |n: i128| (n + g - 1).div_euclid(g);
            let floor = |n: i128| n.div_euclid(g);
            let shift = if ceil(b) <= floor(a) {
                0.clamp(ceil(b), floor(a))
            } else if let Some((axis, sign)) = direction {
                if i != axis {
                    (a + b + g).div_euclid(2 * g)
                } else if sign > 0 {
                    ceil(b)
                } else {
                    floor(a)
                }
            } else if ceil(a) <= floor(b) {
                0.clamp(ceil(a), floor(b))
            } else {
                // Both ideal edges fall between the same two grid lines.
                let left = floor(a);
                let distance = a + b - 2 * left * g;
                left + i128::from(distance > g || distance == g && left < 0)
            };
            let first = ceil(i128::from(i64::MIN) - low);
            let last = floor(i128::from(i64::MAX) - high);
            (low + shift.clamp(first, last) * g) as i64
        });
        Self::new(origin, self.size()).expect("reveal clamps both edges to World bounds")
    }

    /// Nearest legal viewport origin, with ties toward positive coordinates.
    /// Work in doubled coordinates to preserve half pixels at either World limit.
    pub fn centered_on(self, target: Rect, grid: [u32; 2]) -> Self {
        Self::new(
            self.centered_origin(target, grid, self.margin(grid)),
            self.size(),
        )
        .expect("centered_origin clamps both edges to World bounds")
    }

    /// Align the grid intersection at the lower-left inset of this rectangle.
    pub fn centered_origin(self, target: Rect, grid: [u32; 2], inset: [u32; 2]) -> [i64; 2] {
        [0, 1].map(|i| {
            let g = i128::from(grid[i]);
            let size = i128::from(self.size()[i]);
            let margin = i128::from(inset[i]);
            let center = i128::from(target.lo[i]) + i128::from(target.hi[i]);
            let cell = (center - size + 2 * margin + g).div_euclid(2 * g);
            let min = (i128::from(i64::MIN) + margin + g - 1).div_euclid(g);
            let max = (i128::from(i64::MAX) - size + margin).div_euclid(g);
            (cell.clamp(min, max) * g - margin) as i64
        })
    }
}

impl Default for Rect {
    fn default() -> Self {
        Self {
            lo: [0; 2],
            hi: [1; 2],
        }
    }
}

impl TryFrom<([i64; 2], [u32; 2])> for Rect {
    type Error = &'static str;
    fn try_from((origin, size): ([i64; 2], [u32; 2])) -> Result<Self, Self::Error> {
        Self::new(origin, size).ok_or("empty or overflowing World rectangle")
    }
}

impl From<Rect> for ([i64; 2], [u32; 2]) {
    fn from(r: Rect) -> Self {
        (r.origin(), r.size())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_alignment_at_both_world_limits_preserves_the_entire_extent() {
        let grid = [120, 135];
        let view = Rect::new([0, 0], [2161, 3841]).expect("valid portrait viewport");
        for limit in [i64::MIN, i64::MAX - 1] {
            let target = Rect::new([limit; 2], [1; 2]).expect("one pixel at the World limit");
            let aligned = view.centered_on(target, grid);
            assert_eq!(aligned.centered_on(aligned, grid), aligned);
            let [x, y] = aligned
                .grid_area(grid, [1, 1])
                .expect("aligned viewport contains whole cells")
                .origin();
            assert_eq!([x % 120, y % 135], [0, 0]);
        }
    }

    #[test]
    fn reject_invalid_geometry_at_the_ipc_boundary() {
        for json in ["[[0,0],[0,1]]", "[[0,9223372036854775807],[1,1]]"] {
            assert!(serde_json::from_str::<Rect>(json).is_err());
        }
    }
    fn rect(x: i64, y: i64, w: u32, h: u32) -> Rect {
        Rect::new([x, y], [w, h]).expect("test rectangle")
    }

    #[test]
    fn reveal_keeps_a_visible_window_still_and_fits_both_axes_in_whole_steps() {
        let view = rect(0, 0, 800, 600);
        assert_eq!(
            view.revealing(rect(500, 0, 300, 600), [100; 2], Some((0, 1)))
                .origin(),
            [0, 0]
        );
        assert_eq!(
            view.revealing(rect(900, 600, 250, 300), [100; 2], Some((0, 1)))
                .origin(),
            [400, 300]
        );
        assert_eq!(
            view.revealing(rect(-1, -170, 200, 200), [120, 135], Some((0, 1)))
                .origin(),
            [-120, -270]
        );
    }

    #[test]
    fn reveal_prefers_the_requested_edge_and_centers_an_oversized_cross_axis() {
        let view = rect(0, 0, 800, 600);
        let target = rect(-200, 100, 1200, 1000);
        assert_eq!(
            view.revealing(target, [100; 2], Some((0, 1))).origin(),
            [200, 300]
        );
        assert_eq!(
            view.revealing(target, [100; 2], Some((0, -1))).origin(),
            [-200, 300]
        );
        let off_grid = rect(50, 0, 800, 600);
        assert_eq!(
            view.revealing(off_grid, [100; 2], Some((0, 1))).origin(),
            [100, 0]
        );
        assert_eq!(
            view.revealing(off_grid, [100; 2], Some((0, -1))).origin(),
            [0, 0]
        );
    }

    #[test]
    fn undirected_focus_maximizes_overlap_then_minimizes_travel() {
        let view = rect(0, 0, 800, 600);
        let reveal = |target| view.revealing(target, [100; 2], None).origin();
        assert_eq!(reveal(rect(-300, -100, 1200, 800)), [0, 0]);
        assert_eq!(reveal(rect(135, -340, 1200, 800)), [200, -200]);
        assert_eq!(reveal(rect(-80, 50, 800, 600)), [-100, 0]);
    }
}
