//! A scoped capture connection has no window and may expose several Seats.
use super::*;
use std::os::unix::fs::FileExt;
use wayland_client::{
    EventQueue, WEnum,
    globals::GlobalList,
    protocol::{wl_output::WlOutput, wl_pointer::WlPointer},
};
use wayland_protocols::ext::{
    image_capture_source::v1::client::{
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1 as Sources,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_cursor_session_v1 as cursor,
        ext_image_copy_capture_frame_v1 as frame,
        ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1 as Manager,
        ext_image_copy_capture_session_v1 as session,
    },
};

delegate_noop!(Client: ignore WlOutput);
delegate_noop!(Client: ignore WlPointer);
delegate_noop!(Client: ignore Sources);
delegate_noop!(Client: ignore ExtImageCaptureSourceV1);
delegate_noop!(Client: ignore Manager);

#[derive(Default)]
pub struct State {
    inside: bool,
    position: Option<[i32; 2]>,
    hotspot: Option<[i32; 2]>,
    size: Option<[u32; 2]>,
    argb: bool,
    done: bool,
    ready: bool,
}

impl Dispatch<cursor::ExtImageCopyCaptureCursorSessionV1, ()> for Client {
    fn event(
        client: &mut Self,
        _: &cursor::ExtImageCopyCaptureCursorSessionV1,
        event: cursor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let s = &mut client.cursor;
        match event {
            cursor::Event::Enter => assert!(!std::mem::replace(&mut s.inside, true)),
            cursor::Event::Leave => assert!(std::mem::take(&mut s.inside)),
            cursor::Event::Position { x, y } => {
                assert!(s.inside, "position outside the source");
                s.position = Some([x, y]);
            }
            cursor::Event::Hotspot { x, y } => {
                assert!(s.inside, "hotspot outside the source");
                s.hotspot = Some([x, y]);
            }
            _ => unreachable!(),
        }
    }
}

impl Dispatch<session::ExtImageCopyCaptureSessionV1, ()> for Client {
    fn event(
        client: &mut Self,
        _: &session::ExtImageCopyCaptureSessionV1,
        event: session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let s = &mut client.cursor;
        match event {
            session::Event::BufferSize { width, height } => s.size = Some([width, height]),
            session::Event::ShmFormat {
                format: WEnum::Value(Format::Argb8888),
            } => s.argb = true,
            session::Event::Done => s.done = true,
            session::Event::Stopped => panic!("cursor session stopped"),
            _ => {}
        }
    }
}

impl Dispatch<frame::ExtImageCopyCaptureFrameV1, ()> for Client {
    fn event(
        client: &mut Self,
        _: &frame::ExtImageCopyCaptureFrameV1,
        event: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            frame::Event::Ready => {
                assert!(client.cursor.hotspot.is_some(), "missing initial hotspot");
                assert!(
                    !std::mem::replace(&mut client.cursor.ready, true),
                    "moving a pointer should not produce another cursor image"
                );
            }
            frame::Event::Failed { reason } => panic!("cursor capture failed: {reason:?}"),
            _ => {}
        }
    }
}

pub fn exercise(
    globals: &GlobalList,
    mut queue: EventQueue<Client>,
    client: &mut Client,
) -> Result<()> {
    let qh = queue.handle();
    let seats: Vec<(u32, wl_seat::WlSeat)> = globals
        .contents()
        .clone_list()
        .into_iter()
        .filter(|g| g.interface == "wl_seat")
        .map(|g| (g.name, globals.registry().bind(g.name, 5, &qh, g.name)))
        .collect();
    queue.roundtrip(client)?;
    let (_, seat) = seats
        .iter()
        .find(|(id, _)| client.seats[id] == "alice")
        .ok_or("no alice Seat")?;
    let pointer = seat.get_pointer(&qh, ());
    let output: WlOutput = globals.bind(&qh, 1..=4, ())?;
    let sources: Sources = globals.bind(&qh, 1..=1, ())?;
    let manager: Manager = globals.bind(&qh, 1..=1, ())?;
    let source = sources.create_source(&output, &qh, ());
    let cursor = manager.create_pointer_cursor_session(&source, &pointer, &qh, ());
    let session = cursor.get_capture_session(&qh, ());
    source.destroy();
    while !client.cursor.done {
        queue.blocking_dispatch(client)?;
    }
    assert!(client.cursor.argb);
    let [w, h] = client.cursor.size.ok_or("missing SHM size")?;
    let (w, h) = (i32::try_from(w)?, i32::try_from(h)?);
    let size = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .ok_or("cursor SHM size overflow")?;
    let mut file = tempfile::tempfile()?;
    let mut pixels = vec![0x53; size as usize];
    file.write_all(&pixels)?;
    let shm: WlShm = globals.bind(&qh, 1..=1, ())?;
    let pool = shm.create_pool(file.as_fd(), size, &qh, ());
    let buffer = pool.create_buffer(0, w, h, w * 4, Format::Argb8888, &qh, ());
    pool.destroy();
    let frame = session.create_frame(&qh, ());
    frame.attach_buffer(&buffer);
    frame.damage_buffer(0, 0, w, h);
    frame.capture();
    while !client.cursor.ready {
        queue.blocking_dispatch(client)?;
    }
    frame.destroy();
    let [x, y] = client.cursor.hotspot.ok_or("missing hotspot at ready")?;
    assert!((0..w).contains(&x) && (0..h).contains(&y));
    file.read_exact_at(&mut pixels, 0)?;
    let pixels = pixels.as_chunks::<4>().0;
    assert!(pixels.contains(&[0; 4]), "no transparent background");
    assert!(pixels.iter().any(|px| px[3] == 255), "no opaque pointer");

    // Reuse the valid image without damage. The next frame must stay pending.
    let next = session.create_frame(&qh, ());
    next.attach_buffer(&buffer);
    next.capture();
    queue.roundtrip(client)?;
    for _ in 0..2 {
        let [x, y] = loop {
            if let Some(position) = client.cursor.position.take() {
                break position;
            }
            queue.blocking_dispatch(client)?;
        };
        assert!(client.cursor.inside);
        checkpoint(&format!("{x} {y}"))?;
    }
    // Projection from a different viewport can change the sprite and size.
    // Keep the metadata subscription but cancel the old image request.
    queue.roundtrip(client)?;
    next.destroy();
    queue.roundtrip(client)?;
    checkpoint("switch")?;
    while client.cursor.inside {
        queue.blocking_dispatch(client)?;
        if let Some([x, y]) = client.cursor.position.take() {
            println!("{x} {y}");
        }
    }
    session.destroy();
    cursor.destroy();
    queue.roundtrip(client)?;
    Ok(())
}
