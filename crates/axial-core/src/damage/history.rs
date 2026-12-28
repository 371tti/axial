use super::Region;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU64, Ordering},
};

// Identities are unique across sources and branches (including SHM snapshots).
// Only rectangles are retained. A slow consumer outside this window repaints in full.
fn generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
pub struct History {
    pub(super) revision: u64,
    changes: VecDeque<(u64, Region)>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            revision: generation(),
            changes: VecDeque::new(),
        }
    }
}

impl History {
    pub fn advance(&mut self, change: Region) {
        if self.changes.len() == 8 {
            self.changes.pop_front();
        }
        self.changes.push_back((self.revision, change));
        self.revision = generation();
    }

    pub(super) fn since(&self, revision: u64) -> Option<impl Iterator<Item = &Region>> {
        let start = if self.revision == revision {
            self.changes.len()
        } else {
            self.changes.iter().position(|(id, _)| *id == revision)?
        };
        Some(self.changes.range(start..).map(|(_, region)| region))
    }

    pub fn next(&self, damage: Region) -> Self {
        let mut next = self.clone();
        next.advance(damage);
        next
    }
}
