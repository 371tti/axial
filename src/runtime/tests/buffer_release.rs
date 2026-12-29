use super::*;
use axial_wl::BufferUpdate;
use std::mem::MaybeUninit;

struct Release(u32);

impl Dispatch<wl_callback::WlCallback, Release> for Client {
    fn event(
        client: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        id: &Release,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        assert!(matches!(
            event,
            wl_callback::Event::Done { callback_data: 0 }
        ));
        client.release_callbacks.push(id.0);
    }
}

fn next_attachment(server: &mut WaylandControl) -> BufferUpdate {
    std::iter::from_fn(|| server.next_event())
        .find_map(|event| match event {
            WlEvent::SurfaceCommitted(commit) => Some(commit.buffer),
            _ => None,
        })
        .expect("surface committed an attachment")
}

#[test]
fn shared_shm_finishes_each_commit_independently() -> Result<()> {
    let mut server = test_server("test")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let comp: wl_compositor::WlCompositor = peer.bind(7);
    let a = comp.create_surface(&qh, ());
    let b = comp.create_surface(&qh, ());
    comp.release();
    let shm: wl_shm::WlShm = peer.bind(1);
    let mut file = tempfile::tempfile()?;
    file.write_all(&[1, 2, 3, 4, 5, 6, 7, 8])?;
    let pool = shm.create_pool(file.as_fd(), 8, &qh, ());
    let buffer = |offset| pool.create_buffer(offset, 1, 1, 4, wl_shm::Format::Argb8888, &qh, ());
    let shared = buffer(4);
    a.get_release(&qh, Release(1));
    a.attach(Some(&buffer(0)), 0, 0);
    a.get_release(&qh, Release(2));
    a.attach(Some(&shared), 0, 0);
    a.frame(&qh, 9);
    a.commit();
    b.attach(Some(&shared), 0, 0);
    b.get_release(&qh, Release(3));
    b.commit();
    peer.sync(&mut server)?;
    assert!(peer.events.release_callbacks.is_empty());
    let first = next_attachment(&mut server);
    let second = next_attachment(&mut server);
    for (i, attachment) in [second, first].into_iter().enumerate() {
        let BufferUpdate::Content(shm) = attachment else {
            panic!("missing SHM content");
        };
        let mut dest = [MaybeUninit::uninit(); 4];
        assert_eq!(shm.copy_to(&[[0, 0, 1, 1]], &mut dest)?, [5, 6, 7, 8]);
        peer.sync(&mut server)?;
        assert_eq!(peer.events.release_callbacks, [3, 1, 2][..1 + i * 2]);
        assert_eq!(peer.events.releases, i);
        assert!(peer.events.frames.is_empty());
    }
    Ok(())
}

#[test]
fn synchronized_releases_follow_replacement_and_destruction() -> Result<()> {
    let mut server = test_server("test")?;
    let mut peer = Peer::connect(&mut server, None)?;
    let qh = peer.queue.handle();
    let comp: wl_compositor::WlCompositor = peer.bind(7);
    let subs: wl_subcompositor::WlSubcompositor = peer.bind(1);
    let single: WpSinglePixelBufferManagerV1 = peer.bind(1);
    let buffer = single.create_u32_rgba_buffer(0, 0, 0, u32::MAX, &qh, ());
    let parent = comp.create_surface(&qh, ());
    let child = comp.create_surface(&qh, ());
    let _role = subs.get_subsurface(&child, &parent, &qh, ());
    for id in [1, 2] {
        child.attach(Some(&buffer), 0, 0);
        child.get_release(&qh, Release(id));
        child.commit();
    }
    child.get_release(&qh, Release(3));
    parent.commit();
    peer.sync(&mut server)?;
    assert_eq!(peer.events.release_callbacks, [1]);
    let in_use = next_attachment(&mut server);

    child.attach(Some(&buffer), 0, 0);
    child.commit();
    child.get_release(&qh, Release(4));
    buffer.destroy();
    child.destroy();
    peer.sync(&mut server)?;
    assert_eq!(peer.events.release_callbacks, [1, 3]);
    drop(in_use);
    peer.sync(&mut server)?;
    assert_eq!(peer.events.release_callbacks, [1, 3, 2]);
    assert_eq!(peer.events.releases, 0);
    Ok(())
}

#[test]
fn release_requires_a_non_null_attachment_in_the_same_commit() -> Result<()> {
    let mut server = test_server("test")?;
    for detach in [false, true] {
        let peer = Peer::connect(&mut server, None)?;
        let qh = peer.queue.handle();
        let comp: wl_compositor::WlCompositor = peer.bind(7);
        let surface = comp.create_surface(&qh, ());
        let single: WpSinglePixelBufferManagerV1 = peer.bind(1);
        let buffer = single.create_u32_rgba_buffer(0, 0, 0, u32::MAX, &qh, ());
        surface.attach(Some(&buffer), 0, 0);
        if detach {
            surface.attach(None, 0, 0);
        } else {
            surface.commit();
        }
        surface.get_release(&qh, Release(1));
        surface.commit();
        peer.expect_error(
            &mut server,
            surface.id().protocol_id(),
            wl_surface::Error::NoBuffer as u32,
        )?;
    }
    Ok(())
}
