use super::Rect;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InitialPosition {
    Center,
    #[default]
    Cascade,
    Avoid,
}

impl InitialPosition {
    pub fn place(
        self,
        view: Rect,
        grid: [u32; 2],
        size: [u32; 2],
        transient: bool,
        windows: impl Iterator<Item = Rect>,
    ) -> Rect {
        let area = view.grid_area(grid, [0; 2]).unwrap_or(view);
        let shape = Rect::new([0; 2], size)
            .expect("initial placement requires nonzero window width and height");
        let origin = shape.centered_origin(area, grid, [0; 2]);
        let center = Rect::new(origin, size)
            .expect("centered_origin keeps the initial window within World bounds");
        if transient || self == Self::Center {
            return center;
        }
        let visible = windows.filter(|r| {
            (0..2).all(|i| r.origin()[i] < area.end()[i] && area.origin()[i] < r.end()[i])
        });
        let count = if self == Self::Avoid {
            let mut occupied: Vec<_> = visible.collect();
            if let Some(free) = vacant(area, grid, size, &mut occupied) {
                return free;
            }
            occupied.len()
        } else {
            visible.count()
        };
        let [gx, gy] = grid.map(i64::from);
        let right = (area.end()[0] - center.end()[0]).max(0) / gx;
        let down = (origin[1] - area.origin()[1]).max(0) / gy;
        let step = count as i64 % (right.max(down) + 1);
        center
            .translated([step.min(right) * gx, -step.min(down) * gy])
            .expect("cascade stays within the available space")
    }
}

// Scan top to bottom, then left to right. An opening can only begin at
// the top or just below a blocker. Skip occupied columns in one step.
fn vacant(area: Rect, grid: [u32; 2], size: [u32; 2], occupied: &mut [Rect]) -> Option<Rect> {
    let [gx, gy] = grid.map(i64::from);
    let [width, height] = size.map(i64::from);
    let [left, bottom] = area.origin();
    let [right, top] = area.end();
    let mut rows = vec![top];
    rows.extend(occupied.iter().map(|r| r.origin()[1]));
    rows.sort_unstable();
    rows.dedup();
    occupied.sort_unstable_by_key(|r| r.origin()[0]);
    'row: for ceiling in rows.into_iter().rev() {
        if ceiling - bottom < height {
            break;
        }
        let y = bottom + (ceiling - bottom - height) / gy * gy;
        let mut x = left;
        for r in occupied.iter() {
            if r.origin()[0] - x >= width {
                break;
            }
            if r.end()[0] > x && r.origin()[1] < y + height && r.end()[1] > y {
                let cells = (r.end()[0] - left + gx - 1) / gx;
                if cells * gx > right - left - width {
                    continue 'row;
                }
                x = left + cells * gx;
            }
        }
        if right - x >= width {
            return Rect::new([x, y], size);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vacant_matches_grid_search_across_clipped_and_off_grid_obstacles() {
        let area = Rect::new([-60, -20], [80, 60]).expect("viewport");
        let obstacles = [
            ([-67, 12], [19, 40]),
            ([-39, -10], [16, 34]),
            ([-40, -10], [50, 20]),
            ([-12, 22], [38, 18]),
            ([-60, -21], [14, 24]),
            ([-16, -25], [40, 60]),
        ];
        for mask in 0..1 << obstacles.len() {
            let mut occupied: Vec<_> = obstacles
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, &(xy, wh))| Rect::new(xy, wh).expect("blocker"))
                .collect();
            for size in [[20, 10], [17, 23], [40, 60], [80, 60], [90, 40]] {
                let expected = (-2..4)
                    .rev()
                    .flat_map(|row| (-6..2).map(move |column| [10 * column, 10 * row]))
                    .filter_map(|p| Rect::new(p, size))
                    .find(|r| {
                        r.end()[0] <= 20
                            && r.end()[1] <= 40
                            && occupied.iter().all(|w| {
                                (0..2).any(|i| {
                                    r.end()[i] <= w.origin()[i] || w.end()[i] <= r.origin()[i]
                                })
                            })
                    });
                assert_eq!(vacant(area, [10, 10], size, &mut occupied), expected);
            }
        }
    }
}
