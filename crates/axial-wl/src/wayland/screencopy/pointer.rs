//! Only the image uses a copy slot. Motion and visibility are protocol events.
use super::*;
use smithay::{
    input::pointer::PointerHandle,
    reexports::wayland_server::{Weak as WeakResource, protocol::wl_pointer::WlPointer},
};

#[derive(Clone, Copy)]
pub struct CursorImage {
    pub position: [i32; 2],
    pub hotspot: [i32; 2],
    pub size: [u32; 2],
}

pub(super) struct Stream {
    source: CaptureSource,
    pointer: PointerHandle<ProtocolState>,
    cursor: WeakResource<Cursor>,
    capture: std::sync::Weak<Capture>,
    image: Option<CursorImage>,
}

impl Stream {
    // A hotspot takes effect on the next ready event. Don't send a change
    // while an older sprite is being read back.
    pub(super) fn begin_copy(&self) {
        if let Ok(cursor) = self.cursor.upgrade() {
            let [x, y] = self
                .image
                .expect("cursor copy started without a visible sprite")
                .hotspot;
            cursor.hotspot(x, y);
        }
    }
}

pub(super) struct Metadata {
    capture: Arc<Capture>,
    used: AtomicBool,
}

impl ProtocolState {
    pub(super) fn new_cursor(
        &mut self,
        init: &mut DataInit<'_, Self>,
        cursor: New<Cursor>,
        source: Option<&SourceBinding>,
        pointer: WlPointer,
    ) {
        let parent = self.copies.resolve(source).and_then(|(binding, _)| {
            Some((binding.source, PointerHandle::from_resource(&pointer)?))
        });
        let binding = parent.as_ref().map(|_| {
            self.copies.next_generation += 1;
            let id = CaptureSource::Cursor(self.copies.next_generation);
            let target = self
                .copies
                .targets
                .entry(id)
                .or_insert_with(|| CaptureTarget {
                    generation: self.copies.next_generation,
                    ..Default::default()
                });
            SourceBinding::new(id, &target.viewers)
        });
        let capture = Capture::new(binding, false);
        let cursor = init.init(
            cursor,
            Metadata {
                capture: capture.clone(),
                used: AtomicBool::new(false),
            },
        );
        if let (Some(binding), Some((source, pointer))) = (&capture.binding, parent) {
            self.copies.cursors.insert(
                binding.source,
                Stream {
                    source,
                    pointer,
                    cursor: cursor.downgrade(),
                    capture: Arc::downgrade(&capture),
                    image: None,
                },
            );
            self.copies.refresh_cursors = true;
        }
    }

    pub(super) fn stop_cursors(&mut self, source: CaptureSource) {
        if let Some(stream) = self.copies.cursors.remove(&source) {
            if stream.image.is_some()
                && let Ok(cursor) = stream.cursor.upgrade()
            {
                cursor.leave();
            }
            return;
        }
        let children: Vec<_> = self
            .copies
            .cursors
            .iter()
            .filter_map(|(&id, s)| (s.source == source).then_some(id))
            .collect();
        for id in children {
            self.stop_source(id);
        }
    }
}

impl Dispatch<Cursor, Metadata> for ProtocolState {
    fn request(
        state: &mut Self,
        _: &Client,
        cursor: &Cursor,
        req: cursor::Request,
        data: &Metadata,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let cursor::Request::GetCaptureSession { session } = req {
            if data.used.swap(true, Relaxed) {
                cursor.post_error(cursor::Error::DuplicateSession, "duplicate cursor session");
                return;
            }
            state.new_capture(init, session, data.capture.clone());
        }
    }
}

impl WaylandControl {
    pub fn stop_cursor_stream(&mut self, id: CaptureSource) {
        self.state.stop_source(id);
    }

    /// Resolve the requested wl_pointer to its actual seat, independent of input routing.
    pub fn cursor_streams(&mut self, changed: bool) -> Vec<(CaptureSource, CaptureSource, usize)> {
        let copies = &mut self.state.copies;
        if copies.cursors.is_empty() {
            return Vec::new();
        }
        let refresh = std::mem::take(&mut copies.refresh_cursors) || changed;
        let mut streams = Vec::new();
        copies.cursors.retain(|&id, stream| {
            if stream.capture.strong_count() == 0 {
                copies.targets.remove(&id);
                return false;
            }
            if refresh
                || copies
                    .pending
                    .iter()
                    .any(|r| r.binding.source == id && r.ready_to_copy())
            {
                let seat = self
                    .inputs
                    .iter()
                    .position(|s| s.get_pointer().as_ref() == Some(&stream.pointer))
                    .expect("cursor capture refers to an unregistered seat pointer");
                streams.push((id, stream.source, seat));
            }
            true
        });
        streams
    }

    pub fn update_cursor_stream(
        &mut self,
        id: CaptureSource,
        image: Option<CursorImage>,
        changed: bool,
    ) {
        let copies = &mut self.state.copies;
        let stream = copies
            .cursors
            .get_mut(&id)
            .expect("cursor update has no subscribed capture stream");
        let old = std::mem::replace(&mut stream.image, image);
        let cursor = stream.cursor.upgrade().ok();
        let capture = stream
            .capture
            .upgrade()
            .expect("cursor stream lost both the cursor and the copy session during update");
        let Some(image) = image else {
            if old.is_some()
                && let Some(cursor) = cursor
            {
                cursor.leave();
            }
            capture.dirty.store(false, Relaxed);
            return;
        };
        let hotspot = old.is_none_or(|p| p.hotspot != image.hotspot);
        if let Some(cursor) = cursor {
            if old.is_none() {
                cursor.enter();
            }
            if old.is_none_or(|p| p.position != image.position) {
                cursor.position(image.position[0], image.position[1]);
            }
        }
        if changed || hotspot {
            capture.dirty.store(true, Relaxed);
        }
        copies.resize(id, image.size);
    }
}
