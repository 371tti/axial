// Pending damage uses two spaces until the commit fixes the viewport and transform.
// Keep one half-open box per space, independent of the number of client requests.
#[derive(Default)]
pub(super) struct Damage {
    surface: Option<[i32; 4]>,
    buffer: Option<[i32; 4]>,
}

fn union<T: Ord + Copy>(dst: &mut Option<[T; 4]>, [l, t, r, b]: [T; 4]) {
    *dst = Some(match *dst {
        None => [l, t, r, b],
        Some([x, y, u, v]) => [x.min(l), y.min(t), u.max(r), v.max(b)],
    });
}

impl Damage {
    pub fn add(&mut self, buffer: bool, x: i32, y: i32, w: i32, h: i32) {
        if w > 0 && h > 0 {
            union(
                if buffer {
                    &mut self.buffer
                } else {
                    &mut self.surface
                },
                [x, y, x.saturating_add(w), y.saturating_add(h)],
            );
        }
    }

    pub fn resolve(
        self,
        size: [u32; 2],
        ([w, h], inverted): ([u32; 2], bool),
        uv: [[f32; 2]; 4],
    ) -> Option<[u32; 4]> {
        let clip = |[x, y, r, b]: [i32; 4], [width, height]: [u32; 2]| {
            let x = x.max(0) as u32;
            let y = y.max(0) as u32;
            let r = (r.max(0) as u32).min(width);
            let b = (b.max(0) as u32).min(height);
            (x < r && y < b).then_some([x, y, r, b])
        };
        let mut rect = self
            .buffer
            .and_then(|r| clip(r, [w, h]))
            .map(|[l, t, r, b]| {
                if inverted {
                    [l, h - b, r, h - t]
                } else {
                    [l, t, r, b]
                }
            });
        if let Some([l, t, r, b]) = self.surface.and_then(|r| clip(r, size)) {
            // Buffer transforms are axis permutations and reflections. Opposite
            // corners suffice, including for a cropped and scaled source.
            let map = |x: u32, y: u32| {
                [0, 1].map(|i| {
                    (uv[0][i]
                        + (uv[1][i] - uv[0][i]) * (x as f32 / size[0] as f32)
                        + (uv[3][i] - uv[0][i]) * (y as f32 / size[1] as f32))
                        * [w, h][i] as f32
                })
            };
            let [x, y] = map(l, t);
            let [u, v] = map(r, b);
            let bounds = [
                x.min(u).floor() as i32,
                y.min(v).floor() as i32,
                x.max(u).ceil() as i32,
                y.max(v).ceil() as i32,
            ];
            if let Some(bounds) = clip(bounds, [w, h]) {
                union(&mut rect, bounds);
            }
        }
        rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_crop_and_inverted_buffer_damage_share_storage_coordinates() {
        let mut d = Damage::default();
        d.add(false, -1, 1, 3, 2);
        d.add(true, 14, 7, i32::MAX, 1);
        let uv = [[0.75, 0.25], [0.75, 0.75], [0.25, 0.75], [0.25, 0.25]];
        assert_eq!(d.resolve([4, 4], ([16, 8], true), uv), Some([6, 0, 16, 4]));
    }
}
