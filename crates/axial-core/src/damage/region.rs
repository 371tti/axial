use super::DrawMask;
use smallvec::{SmallVec, smallvec};

pub const COPY_RECTS: usize = 16;

// Half-open pixel bounds, logical until the final rotation. Each bit of a draw mask names one
// disjoint area. Coalesce overlaps before recording so alpha is applied once.
#[derive(Clone, Copy, PartialEq)]
pub struct Area(pub [u32; 4]);

impl Area {
    pub(super) fn new([l, t, r, b]: [u32; 4]) -> Option<Self> {
        (l < r && t < b).then_some(Self([l, t, r, b]))
    }

    pub fn union(self, other: Self) -> Self {
        let [l, t, r, b] = self.0;
        let [x, y, u, v] = other.0;
        Self([l.min(x), t.min(y), r.max(u), b.max(v)])
    }

    pub fn intersects(self, other: Self) -> bool {
        let [l, t, r, b] = self.0;
        let [x, y, u, v] = other.0;
        l < u && x < r && t < v && y < b
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let [l, t, r, b] = self.0;
        let [x, y, u, v] = other.0;
        Self::new([l.max(x), t.max(y), r.min(u), b.min(v)])
    }

    pub fn pixels(self) -> u64 {
        let [l, t, r, b] = self.0;
        u64::from(r - l) * u64::from(b - t)
    }

    pub fn quad(self) -> [f32; 4] {
        let [l, t, r, b] = self.0;
        [l, t, r - l, b - t].map(|v| v as f32)
    }
}

#[derive(Default, Clone)]
pub struct Region(pub(super) SmallVec<[[u32; 4]; 1]>);

impl Region {
    pub fn rects(&self) -> &[[u32; 4]] {
        &self.0
    }
    pub fn into_rects(self) -> SmallVec<[[u32; 4]; 1]> {
        self.0
    }

    /// Append to a packed transfer, preserving every existing byte offset.
    pub fn append_disjoint(&mut self, area: Area) {
        debug_assert!(self.0.len() < COPY_RECTS && self.iter().all(|r| !r.intersects(area)));
        self.0.push(area.0);
    }

    pub fn new(rects: &[[u32; 4]]) -> Self {
        let mut region = Self(SmallVec::with_capacity(rects.len().min(COPY_RECTS)));
        region.extend_copy(rects);
        region
    }

    pub fn full(size: [u32; 2]) -> Self {
        Self(smallvec![[0, 0, size[0], size[1]]])
    }

    // SHM uploads and capture copies use the same half-open pixel bounds.
    pub fn checked(rects: &[[u32; 4]], size: [u32; 2]) -> Result<Self, &'static str> {
        if rects.is_empty()
            || rects
                .iter()
                .any(|&[x, y, r, b]| x >= r || y >= b || r > size[0] || b > size[1])
        {
            return Err("invalid pixel copy region");
        }
        Ok(Self::new(rects))
    }

    pub fn extend_copy(&mut self, rects: &[[u32; 4]]) {
        for &rect in rects {
            self.include_up_to(Area(rect), COPY_RECTS, false);
        }
    }

    pub fn byte_len(&self) -> usize {
        self.iter().map(|area| area.pixels() as usize * 4).sum()
    }

    pub fn iter(&self) -> impl Iterator<Item = Area> + '_ {
        self.0.iter().copied().map(Area)
    }

    pub(super) fn intersects(&self, area: Area) -> bool {
        self.iter().any(|part| part.intersects(area))
    }

    pub fn include(&mut self, next: Area) {
        self.include_up_to(next, DrawMask::BITS as usize, true);
    }

    // False means some covered pixels had to be retained at the fragment limit.
    pub(super) fn subtract(&mut self, cover: Area) -> bool {
        let mut exact = true;
        // Temporary visibility can have more pieces than the final scissor mask.
        for i in (0..self.0.len()).rev() {
            if let Some(hit) = Area(self.0[i]).intersection(cover) {
                exact &= self.cut(i, hit, 64);
            }
        }
        exact
    }

    // At capacity keep the original rectangle so no visible pixel is lost.
    fn cut(&mut self, i: usize, Area([l, t, r, b]): Area, limit: usize) -> bool {
        let [x, y, u, v] = self.0[i];
        let pieces = [[x, y, u, t], [x, b, u, v], [x, t, l, b], [r, t, u, b]]
            .into_iter()
            .filter_map(Area::new);
        let n = self.0.len();
        if n + 3 > limit && n - 1 + pieces.clone().count() > limit {
            return false;
        }
        self.0.swap_remove(i);
        for piece in pieces {
            self.0.push(piece.0);
        }
        true
    }

    pub(super) fn include_up_to(&mut self, mut next: Area, limit: usize, split: bool) {
        'retry: loop {
            // At capacity, merge into the area that adds the fewest undamaged pixels.
            // The enlarged box may overlap other areas, so check again.
            let mut cheapest = (u64::MAX, 0);
            for i in 0..self.0.len() {
                let area = Area(self.0[i]);
                let merged = area.union(next);
                if merged == area {
                    return;
                }
                let cost = merged.pixels() - area.pixels();
                if let Some(hit) = area.intersection(next) {
                    // Don't fill a hidden corner when the box would cost more
                    // than both strips. Reserve one slot for the incoming area.
                    if split && cost > next.pixels() && self.cut(i, hit, limit - 1) {
                        continue 'retry;
                    }
                } else if cost != next.pixels() {
                    cheapest = cheapest.min((cost, i));
                    continue;
                }
                cheapest = (0, i);
                break;
            }
            if cheapest.0 != 0 && self.0.len() < limit {
                self.0.push(next.0);
                return;
            }
            next = next.union(Area(self.0.swap_remove(cheapest.1)));
        }
    }
}

pub fn bounds(size: [u32; 2], [x, y, w, h]: [f32; 4]) -> Option<Area> {
    Area::new([
        x.floor() as u32,
        y.floor() as u32,
        ((x + w).ceil() as u32).min(size[0]),
        ((y + h).ceil() as u32).min(size[1]),
    ])
}
