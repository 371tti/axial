use super::*;
use drm::control::Device;
use std::{
    fs::OpenOptions,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::fs::MetadataExt,
    },
};
use wayland_client::{EventQueue, globals::GlobalList};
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
    paint_and_check_leases(&mut renderer, &bo)?;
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
        gpu.create_syncobj(false)?,
    ];
    let import = |handle| -> Result<Timeline> {
        Ok(manager.import_timeline(gpu.syncobj_to_fd(handle, false)?.as_fd(), &qh, ()))
    };
    let a = import(acquire)?;
    let released = || -> Result<[u64; 4]> {
        let mut points = [0; 4];
        gpu.syncobj_timeline_query(&releases, &mut points, false)?;
        Ok(points)
    };
    let mut commit = |index: usize| -> Result<()> {
        sync.set_acquire_point(&a, 0, index as u32 + 1);
        sync.set_release_point(&import(releases[index])?, 0, 1);
        surface.attach(Some(&green), 0, 0);
        surface.damage_buffer(0, 0, W, H);
        surface.commit();
        queue.roundtrip(client)?;
        Ok(())
    };
    commit(0)?;
    checkpoint("waiting")?;
    assert_eq!(released()?, [0; 4]);
    gpu.syncobj_timeline_signal(&[acquire], &[1])?;
    checkpoint("ready")?;

    // Two reattaches become ready together. Only the last can reach the
    // next frame, but each commit owns a separate release point.
    commit(1)?;
    commit(2)?;
    checkpoint("waiting")?;
    assert_eq!(released()?, [0; 4]);
    gpu.syncobj_timeline_signal(&[acquire], &[3])?;
    gpu.syncobj_timeline_wait(&releases[..2], &[1; 2], i64::MAX, true, true, false)?;
    checkpoint("ready")?;

    // The displayed and blocked commits both survive until teardown.
    commit(3)?;
    assert_eq!(released()?, [1, 1, 0, 0]);
    if let Some((shell, top)) = destroy {
        top.destroy();
        shell.destroy();
        surface.destroy();
        queue.roundtrip(client)?;
    } else {
        drop(queue);
    }
    checkpoint("destroyed")?;
    gpu.syncobj_timeline_wait(&releases, &[1; 4], i64::MAX, true, true, false)?;
    eprintln!("released at teardown: {:?}", released()?);
    Ok(())
}

// Not all render nodes support CPU mapping. Finish the producer write before
// withholding the acquire point, so stale reads are visible deterministically.
fn paint_and_check_leases(
    renderer: &mut axial_renderer::Renderer,
    bo: &gbm::BufferObject<()>,
) -> Result<()> {
    use axial_renderer::{Composition, Content, DmabufInfo, DrawItem};
    use std::sync::Arc;
    let size = [W as u32, H as u32];
    let image = renderer.import_dmabuf(DmabufInfo {
        fd: bo.fd()?,
        size,
        format: gbm::Format::Xrgb8888 as u32,
        modifier: bo.modifier().into(),
        pitch: bo.stride(),
        offset: bo.offset(0),
    })?;
    let dst = image.attach(Arc::new(bo.fd()?), false, None);
    let id = renderer.create_offscreen(size)?;
    let items = [DrawItem::new(
        [0., 0., W as f32, H as f32],
        Content::Solid([0., 1., 0., 1.]),
    )];
    let mut scene = Composition::default();
    let frame = scene.prepare(renderer, id, &items, None);
    renderer.render_to_dmabuf(frame, 0., dst, [0, 0, size[0], size[1]])?;
    let wait = |renderer: &mut axial_renderer::Renderer| -> Result<()> {
        while renderer.poll_completion()?.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Ok(())
    };
    wait(renderer)?;

    // The two visible aliases share a descriptor but must retain both leases
    // after the client drops them. The third lies entirely outside the target.
    let leases = [Arc::new(bo.fd()?), Arc::new(bo.fd()?), Arc::new(bo.fd()?)];
    let held = leases.each_ref().map(Arc::downgrade);
    let half = W as f32 / 2.;
    let items = [0, 1, 2].map(|i| {
        let texture = image.attach(leases[i].clone(), i != 1, None);
        DrawItem::new(
            [i as f32 * half, 0., half, H as f32],
            Content::Texture(texture, 1.),
        )
    });
    renderer.render(scene.prepare(renderer, id, &items, None), 0.)?;
    drop((items, leases));
    let live = || held.each_ref().map(|lease| lease.upgrade().is_some());
    assert_eq!(live(), [true, true, false]);
    wait(renderer)?;
    assert_eq!(live(), [false; 3]);
    Ok(())
}
