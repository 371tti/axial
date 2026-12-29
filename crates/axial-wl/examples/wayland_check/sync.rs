use super::*;
use drm::control::Device;
use std::{
    fs::OpenOptions,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::fs::MetadataExt,
    },
};
use wayland_client::{EventQueue, globals::GlobalList, protocol::wl_callback};
use wayland_protocols::wp::{
    linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_feedback_v1 as feedback,
        zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1 as Dmabuf,
    },
    linux_drm_syncobj::v1::client::{
        wp_linux_drm_syncobj_manager_v1::WpLinuxDrmSyncobjManagerV1 as Manager,
        wp_linux_drm_syncobj_surface_v1::WpLinuxDrmSyncobjSurfaceV1 as SyncSurface,
        wp_linux_drm_syncobj_timeline_v1::WpLinuxDrmSyncobjTimelineV1 as Timeline,
    },
};
delegate_noop!(Client: ignore Dmabuf);
delegate_noop!(Client: ignore params::ZwpLinuxBufferParamsV1);
delegate_noop!(Client: ignore Manager);
delegate_noop!(Client: ignore Timeline);
delegate_noop!(Client: ignore SyncSurface);
impl Dispatch<wl_callback::WlCallback, usize> for Client {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        assert!(matches!(
            event,
            wl_callback::Event::Done { callback_data: 0 }
        ));
        assert!(std::mem::take(&mut state.busy[*index]));
    }
}

impl Dispatch<feedback::ZwpLinuxDmabufFeedbackV1, ()> for Client {
    fn event(
        state: &mut Self,
        _: &feedback::ZwpLinuxDmabufFeedbackV1,
        event: feedback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let feedback::Event::MainDevice { device } = event {
            state.node = Some(u64::from_ne_bytes(device.try_into().expect("dev_t")));
        }
    }
}

struct Card(std::fs::File);
impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
impl drm::Device for Card {}
impl Device for Card {}

pub fn exercise(
    globals: &GlobalList,
    mut queue: EventQueue<Client>,
    client: &mut Client,
    surface: &WlSurface,
    destroy: Option<(xdg_surface::XdgSurface, XdgToplevel)>,
) -> Result<()> {
    let qh = queue.handle();
    if !globals
        .contents()
        .clone_list()
        .iter()
        .any(|g| g.interface == "wp_linux_drm_syncobj_manager_v1")
    {
        println!("unsupported");
        return Ok(());
    }
    let manager: Manager = globals.bind(&qh, 1..=1, ())?;
    let dma: Dmabuf = globals.bind(&qh, 4..=4, ())?;
    let feedback = dma.get_default_feedback(&qh, ());
    queue.roundtrip(client)?;
    feedback.destroy();
    let node = client.node.ok_or("missing DMA-BUF main device")?;
    let path = std::path::PathBuf::from(format!("/dev/dri/renderD{}", libc::minor(node)));
    let file = OpenOptions::new().read(true).write(true).open(&path)?;
    assert_eq!(file.metadata()?.rdev(), node);
    let gpu = gbm::Device::new(Card(file))?;
    let mut renderer = axial_renderer::Renderer::new(W as u32, H as u32, Some(&path))?;
    let bo = gpu.create_buffer_object_with_modifiers2::<()>(
        W as u32,
        H as u32,
        gbm::Format::Xrgb8888,
        renderer
            .capture_modifiers()
            .iter()
            .copied()
            .map(gbm::Modifier::from),
        gbm::BufferObjectFlags::RENDERING,
    )?;
    paint(&mut renderer, &bo)?;
    let params = dma.create_params(&qh, ());
    let modifier: u64 = bo.modifier().into();
    params.add(
        bo.fd()?.as_fd(),
        0,
        bo.offset(0),
        bo.stride(),
        (modifier >> 32) as u32,
        modifier as u32,
    );
    let green = params.create_immed(
        W,
        H,
        gbm::Format::Xrgb8888 as u32,
        params::Flags::empty(),
        &qh,
        (),
    );
    let sync = manager.get_surface(surface, &qh, ());
    let acquire = gpu.create_syncobj(false)?;
    // Independent timelines: a later signal must not mask a missing release.
    let releases = [
        gpu.create_syncobj(false)?,
        gpu.create_syncobj(false)?,
        gpu.create_syncobj(false)?,
    ];
    let import = |handle| -> Result<Timeline> {
        Ok(manager.import_timeline(gpu.syncobj_to_fd(handle, false)?.as_fd(), &qh, ()))
    };
    let a = import(acquire)?;
    let released = || -> Result<[u64; 3]> {
        let mut points = [0; 3];
        gpu.syncobj_timeline_query(&releases, &mut points, false)?;
        Ok(points)
    };
    for (idx, handle) in releases.iter().enumerate() {
        let point = idx as u32 + 1;
        sync.set_acquire_point(&a, 0, point);
        sync.set_release_point(&import(*handle)?, 0, 1);
        surface.attach(Some(&green), 0, 0);
        client.busy.push(true);
        surface.get_release(&qh, idx);
        surface.damage_buffer(0, 0, W, H);
        surface.commit();
        queue.roundtrip(client)?;
        if idx == 2 {
            // Leave a third commit blocked at teardown.
            assert_eq!(released()?, [1, 0, 0]);
            assert_eq!(client.busy, [false, true, true]);
            break;
        }
        checkpoint("waiting")?;
        assert_eq!(released()?, [0, 0, 0]);
        assert!(client.busy.iter().all(|busy| *busy));
        gpu.syncobj_timeline_signal(&[acquire], &[point.into()])?;
        if idx == 1 {
            gpu.syncobj_timeline_wait(&releases[..1], &[1], i64::MAX, true, true, false)?;
        }
        checkpoint("ready")?;
        assert_eq!(released()?, [idx as u64, 0, 0]);
    }
    let queue = if let Some((shell, top)) = destroy {
        top.destroy();
        shell.destroy();
        surface.destroy();
        queue.roundtrip(client)?;
        Some(queue)
    } else {
        drop(queue);
        None
    };
    checkpoint("destroyed")?;
    gpu.syncobj_timeline_wait(&releases, &[1; 3], i64::MAX, true, true, false)?;
    if let Some(mut queue) = queue {
        queue.roundtrip(client)?;
        assert_eq!(client.busy, [false; 3]);
    }
    eprintln!("released at teardown: {:?}", released()?);
    Ok(())
}

// Not all render nodes support CPU mapping. Finish the producer write before
// withholding the acquire point, so stale reads are visible deterministically.
fn paint(renderer: &mut axial_renderer::Renderer, bo: &gbm::BufferObject<()>) -> Result<()> {
    use axial_renderer::{Composition, Content, DmabufInfo, DrawItem};
    let size = [W as u32, H as u32];
    let image = renderer.import_dmabuf(DmabufInfo {
        fd: bo.fd()?,
        size,
        format: gbm::Format::Xrgb8888 as u32,
        modifier: bo.modifier().into(),
        pitch: bo.stride(),
        offset: bo.offset(0),
    })?;
    let dst = image.attach(std::sync::Arc::new(bo.fd()?), false, None);
    let id = renderer.create_offscreen(size)?;
    let items = [DrawItem::new(
        [0., 0., W as f32, H as f32],
        Content::Solid([0., 1., 0., 1.]),
    )];
    let mut scene = Composition::default();
    let frame = renderer.prepare(&mut scene, id, &items, None);
    renderer.render_to_dmabuf(frame, 0., dst, &[[0, 0, size[0], size[1]]])?;
    while renderer.poll_completion()?.is_none() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    Ok(())
}
