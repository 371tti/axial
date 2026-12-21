use smallvec::SmallVec;

// Bound pending requests in each coordinate space. Excess requests enlarge
// the last rectangle. The committed extent determines the final clipping.
const MAX_REQUESTS: usize = 64;

#[derive(Default)]
pub(super) struct Pending(SmallVec<[[i32; 4]; 1]>);

impl Pending {
    pub fn add(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let (r, b) = (x.saturating_add(w), y.saturating_add(h));
        if self.0.len() < MAX_REQUESTS {
            self.0.push([x, y, r, b]);
        } else {
            let [l, t, u, v] = &mut self.0[MAX_REQUESTS - 1];
            *l = x.min(*l);
            *t = y.min(*t);
            *u = r.max(*u);
            *v = b.max(*v);
        }
    }

    pub fn clipped(self, size: [u32; 2]) -> impl Iterator<Item = [u32; 4]> {
        self.0.into_iter().filter_map(move |rect| clip(rect, size))
    }
}

fn clip([x, y, r, b]: [i32; 4], [width, height]: [u32; 2]) -> Option<[u32; 4]> {
    let x = x.max(0) as u32;
    let y = y.max(0) as u32;
    let r = (r.max(0) as u32).min(width);
    let b = (b.max(0) as u32).min(height);
    (x < r && y < b).then_some([x, y, r, b])
}

#[derive(Default)]
pub(super) struct Damage {
    surface: Pending,
    buffer: Pending,
}

impl Damage {
    pub fn add(&mut self, buffer: bool, x: i32, y: i32, w: i32, h: i32) {
        let pending = if buffer {
            &mut self.buffer
        } else {
            &mut self.surface
        };
        pending.add(x, y, w, h);
    }

    pub fn resolve(
        self,
        size: [u32; 2],
        ([w, h], inverted): ([u32; 2], bool),
        uv: [[f32; 2]; 4],
    ) -> SmallVec<[[u32; 4]; 1]> {
        let buffer = self.buffer.clipped([w, h]).map(|[l, t, r, b]| {
            if inverted {
                [l, h - b, r, h - t]
            } else {
                [l, t, r, b]
            }
        });
        let surface = self.surface.clipped(size).filter_map(|[l, t, r, b]| {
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
            clip(bounds, [w, h])
        });
        buffer.chain(surface).collect()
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
        assert_eq!(
            d.resolve([4, 4], ([16, 8], true), uv).as_slice(),
            &[[14, 0, 16, 1], [6, 2, 10, 4]]
        );
    }

    #[test]
    fn overflow_includes_late_requests_in_both_spaces() {
        let mut d = Damage::default();
        for i in 0..1000 {
            d.add(i % 2 == 0, i, i, 1, 1);
        }
        let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let boxes = d.resolve([1024; 2], ([1024; 2], false), uv);
        assert!(boxes.len() <= 2 * MAX_REQUESTS);
        for i in 0..1000 {
            assert!(
                boxes
                    .iter()
                    .any(|&[x, y, r, b]| x <= i && y <= i && i < r && i < b)
            );
        }
    }
}
