//! Resolve input and rendering against the same pointer, including during capture.
use super::{Controls, CursorImageStatus, Runtime, WindowManager};
use crate::{
    Layout, Result,
    desktop::{Damage, Desktop},
    draw::{Cursor, CursorMotion, DrawList},
};
use axial_core::{Camera, WindowId};
use axial_wl::CaptureSource;
use std::time::Instant;

struct Pointer<'a> {
    viewport: usize,
    position: [f64; 2],
    image: &'a CursorImageStatus,
}

impl Controls {
    // The primary pointer lives on the desktop, even without a control socket.
    // Other seats are absent from the scene until assigned to a viewport.
    fn pointer<'a>(&'a self, desktop: &'a Desktop, index: usize) -> Option<Pointer<'a>> {
        if index == 0 {
            return Some(Pointer {
                viewport: desktop.active,
                position: desktop.pointer,
                image: &desktop.cursor,
            });
        }
        let seat = &self.seats[index];
        Some(Pointer {
            viewport: seat.viewport?,
            position: seat.pointer,
            image: &seat.cursor,
        })
    }
}

enum Projection<'a> {
    Display { now: Instant, moving: &'a mut bool },
    Capture(usize),
}

impl<W: WindowManager<crate::Snapshot>> Runtime<W> {
    fn assigned_pointer(&self, index: usize) -> Pointer<'_> {
        self.controls
            .pointer(&self.desktop, index)
            .unwrap_or_else(|| {
                panic!("Pointer input for seat {index} requires an assigned viewport")
            })
    }

    pub(in crate::runtime) fn seat_viewport(&self, index: usize) -> usize {
        self.assigned_pointer(index).viewport
    }

    pub(crate) fn input_target(&self) -> (usize, [f64; 2]) {
        let pointer = self.assigned_pointer(self.control.selected_seat());
        (pointer.viewport, pointer.position)
    }

    fn pointers(&self) -> impl Iterator<Item = (usize, Pointer<'_>)> + Clone {
        (0..self.inputs.len()).filter_map(|i| Some((i, self.controls.pointer(&self.desktop, i)?)))
    }

    pub(in crate::runtime) fn draw_lock(&self, output: usize) -> DrawList {
        let id = self.desktop.outputs[output].viewport;
        let pointers = self.physical_seats.iter().copied().filter_map(|index| {
            let pointer = self.assigned_pointer(index);
            (pointer.viewport == id).then_some(pointer.position)
        });
        self.desktop
            .draw_lock(self.control.lock_surface(output), pointers)
    }

    pub(crate) fn set_pointer(&mut self, position: [f64; 2]) {
        let index = self.control.selected_seat();
        let pointer = if index == 0 {
            &mut self.desktop.pointer
        } else {
            &mut self.controls.seats[index].pointer
        };
        if *pointer != position {
            self.desktop.dirty |= Damage::CURSOR;
        }
        *pointer = position;
    }

    pub(crate) fn render_layout(&self, id: usize, now: Instant) -> Layout {
        self.wm
            .layout(&self.desktop.view_for(&self.control, id), now)
    }

    pub(in crate::runtime) fn sync_decorations(&mut self, now: Instant) {
        // The selected Seat belongs to the current input dispatch. A frame
        // can be scheduled later, after that selection has been restored.
        let focused: Vec<_> = self
            .pointers()
            .filter_map(|(index, pointer)| {
                let root = self.control.keyboard_focus_for(index)?;
                Some((pointer.viewport, self.desktop.id(&root)?))
            })
            .collect();
        self.wm.sync_decorations(&focused, now);
    }

    pub(in crate::runtime) fn update_cursor_motions(&mut self, now: Instant) {
        for (index, input) in self.inputs.iter_mut().enumerate() {
            if let Some(pointer) = self.controls.pointer(&self.desktop, index) {
                CursorMotion::update(
                    &mut input.cursor_motion,
                    pointer.viewport,
                    pointer.position,
                    now,
                );
            } else {
                input.cursor_motion = None;
            }
        }
    }

    pub(in crate::runtime) fn draw_viewport(
        &self,
        layout: &Layout,
        id: usize,
        cursor: bool,
        now: Instant,
    ) -> Result<DrawList> {
        let mut moving = false;
        let camera_for = |source| {
            self.wm.render_camera(
                source,
                now,
                layout.render_camera,
                self.desktop.views[&id].size,
            )
        };
        let cursors = cursor.then(|| {
            self.cursors(
                id,
                layout.render_camera,
                Projection::Display {
                    now,
                    moving: &mut moving,
                },
            )
        });
        let mut list = self
            .desktop
            .draw_viewport(layout, id, cursors, camera_for)?;
        list.next_frame |= layout.next_frame;
        list.cursor_animation = moving;
        Ok(list)
    }

    fn cursors<'a>(
        &'a self,
        id: usize,
        camera: Camera,
        mut projection: Projection<'a>,
    ) -> impl Iterator<Item = Cursor<'a>> {
        let desktop = &self.desktop;
        let size = desktop.views[&id].size;
        let locked = self.control.locked();
        // A shared viewport has one image. Give its first seat (seat0 first)
        // the black pointer, independent of the most recent input event.
        let sources = self.pointers();
        let mut local = sources
            .clone()
            .filter_map(|(i, pointer)| (pointer.viewport == id).then_some(i));
        let own = local.next();
        let shared = local.next().is_some();
        sources.filter_map(move |(i, pointer)| {
            let Pointer {
                viewport: source_id,
                position,
                image,
            } = pointer;
            if matches!(projection, Projection::Capture(seat) if i != seat)
                || (locked && desktop.output_for(source_id).is_some())
                || matches!(image, CursorImageStatus::Hidden)
            {
                return None;
            }
            let position = match &mut projection {
                _ if source_id == id => position,
                // Cursor-only subscribers have no animation ticks after the last input event.
                Projection::Capture(_) => {
                    CursorMotion::project_point(position, self.wm.camera(source_id), camera)
                }
                Projection::Display { now, moving } => {
                    let (source, animating) = self.wm.render_camera(source_id, *now, camera, size);
                    let motion = self.inputs[i]
                        .cursor_motion
                        .expect("damage processing samples assigned pointers before drawing");
                    let (projected, changing) = motion.project(*now, source, camera, size);
                    **moving |= animating || changing;
                    if (0..2).any(|i| !(0.0..f64::from(size[i])).contains(&projected[i])) {
                        return None;
                    }
                    projected
                }
            };
            let tag = self
                .controls
                .seats
                .get(i)
                .and_then(|seat| seat.tag.as_ref());
            Some(Cursor {
                position,
                image,
                sprites: if Some(i) == own {
                    &desktop.local_cursors
                } else {
                    &desktop.views[&source_id].style.cursors
                },
                tag: tag.filter(|_| shared || source_id != id),
            })
        })
    }

    pub(in crate::runtime) fn capture_pointer(
        &self,
        source: CaptureSource,
        seat: usize,
        now: Instant,
    ) -> Result<Option<(axial_wl::CursorImage, DrawList)>> {
        let desktop = &self.desktop;
        let sprite = |cursor, size| {
            let image = desktop.cursor_image(cursor, size)?;
            if let Some((image, _)) = &image {
                self.renderer.validate_viewport(image.size)?;
            }
            Ok(image)
        };
        let id = match source {
            CaptureSource::Physical(i) => desktop.outputs[i].viewport,
            CaptureSource::Virtual(id) => id,
            CaptureSource::Window(window) => {
                if self.control.locked() {
                    return Ok(None);
                }
                let Some(Pointer {
                    viewport: id,
                    position: pointer,
                    image,
                }) = self.controls.pointer(desktop, seat)
                else {
                    return Ok(None);
                };
                let layout = self.render_layout(id, now);
                let Some(target) = desktop.windows().get(&WindowId(window)) else {
                    return Ok(None);
                };
                // Named sprites can straddle an edge. A client-provided
                // sprite must belong to the captured window.
                let grab =
                    matches!(image, CursorImageStatus::Named(_)).then(|| target.wl_surface());
                let Some(hit) = desktop.hit_on(&layout, grab, None, pointer, id, seat)? else {
                    return Ok(None);
                };
                let Some((position, size)) = desktop.window_pointer(WindowId(window), &hit) else {
                    return Ok(None);
                };
                return sprite(
                    Cursor {
                        position,
                        image,
                        sprites: &desktop.local_cursors,
                        tag: None,
                    },
                    size,
                );
            }
            CaptureSource::Cursor(_) => unreachable!("a pointer requires a window or viewport"),
        };
        let size = desktop.views[&id].size;
        let Some(cursor) = self
            .cursors(id, self.wm.camera(id), Projection::Capture(seat))
            .next()
        else {
            return Ok(None);
        };
        sprite(cursor, size)
    }
}
