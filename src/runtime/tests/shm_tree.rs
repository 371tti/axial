use super::*;

#[test]
#[ignore = "requires Vulkan 1.3, no active display required"]
fn shm_tree_pixels_hit_testing_and_presentation() -> Result<()> {
    const FIRST: RenderTargetId = RenderTargetId::FIRST;
    const SECOND: RenderTargetId = RenderTargetId::SECOND;
    fn placement(items: &mut [LayoutItem]) -> &mut WindowPlacement {
        let LayoutItem::Window(window) = &mut items[0] else {
            panic!("expected a mapped window")
        };
        window
    }
    fn at(frame: &[u8], x: usize, y: usize) -> [u8; 4] {
        frame.as_chunks::<4>().0[y * MODE.width as usize + x]
    }
    let mut scene = Composition::default();
    let mut render = |gpu: &mut Renderer, target, items: &[DrawItem]| {
        gpu.render_offscreen(&mut scene, target, items, 0.)
    };
    let size = [MODE.width, MODE.height];
    let mut control = test_server("DP-5-Viewport")?;
    control.enable_background_effect();
    let dir = tempfile::tempdir()?;
    let socket = dir.path().join("wayland");
    let clients = ListeningSocket::bind_absolute(socket.clone())?;
    let mut server = Runtime::new(
        FixedLayout::default(),
        Renderer::new(size[0], size[1], None)?,
        axial_management::Rect::new([0; 2], size).expect("valid test viewport"),
        ViewportIcon::Virtual,
        control,
        Input::new(600, 25),
        Clients::new(
            socket.clone().into_os_string(),
            SigSet::thread_get_mask()?,
            None,
        ),
    )?;
    let mut event_loop = EventLoop::<Runtime<FixedLayout>>::try_new()?;
    server.register_wayland(&event_loop, clients)?;
    let conn = Connection::from_socket(UnixStream::connect(socket)?)?;
    let mut queue = conn.new_event_queue::<Client>();
    let qh = queue.handle();
    let mut client = Client::default();
    let mut sync = |client: &mut Client, rt: &mut Runtime<FixedLayout>| -> Result<()> {
        client.synced = false;
        conn.display().sync(&qh, 0);
        conn.flush()?;
        let until = Instant::now() + Duration::from_secs(3);
        while !client.synced {
            if Instant::now() > until {
                return Err("private Wayland roundtrip timed out".into());
            }
            event_loop.dispatch(Some(Duration::from_millis(2)), rt)?;
            if let Some(error) = rt.error.take() {
                return Err(error);
            }
            rt.control.flush()?;
            if let Some(reader) = conn.prepare_read() {
                match reader.read() {
                    Err(WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                    result => {
                        result?;
                    }
                }
            }
            queue.dispatch_pending(client)?;
        }
        Ok(())
    };
    let registry = conn.display().get_registry(&qh, ());
    sync(&mut client, &mut server)?;
    let comp: wl_compositor::WlCompositor =
        registry.bind(client.globals["wl_compositor"], 5, &qh, ());
    let subs: wl_subcompositor::WlSubcompositor =
        registry.bind(client.globals["wl_subcompositor"], 1, &qh, ());
    let shm: wl_shm::WlShm = registry.bind(client.globals["wl_shm"], 1, &qh, ());
    let seat: wl_seat::WlSeat = registry.bind(client.globals["wl_seat"], 5, &qh, ());
    let _keyboard = seat.get_keyboard(&qh, ());
    let pointer = seat.get_pointer(&qh, ());
    let manager: ZwpRelativePointerManagerV1 = registry.bind(
        client.globals["zwp_relative_pointer_manager_v1"],
        1,
        &qh,
        (),
    );
    let _relative = manager.get_relative_pointer(&pointer, &qh, ());
    let xdg: xdg_wm_base::XdgWmBase = registry.bind(client.globals["xdg_wm_base"], 1, &qh, ());
    let root = comp.create_surface(&qh, ());
    let shell = xdg.get_xdg_surface(&root, &qh, ());
    let top = shell.get_toplevel(&qh, ());
    top.set_max_size(1, 1);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(client.configured);

    // The size limit applies per image, including the last image in a grown pool.
    const IMAGE: i32 = 3840 * 2160 * 4;
    for initial in [IMAGE, 3 * IMAGE] {
        let file = tempfile::tempfile()?;
        file.set_len(initial as u64)?;
        let pool = shm.create_pool(file.as_fd(), initial, &qh, ());
        for offset in [0, IMAGE, 2 * IMAGE] {
            if offset == IMAGE && initial == IMAGE {
                sync(&mut client, &mut server)?;
                file.set_len((3 * IMAGE) as u64)?;
                pool.resize(3 * IMAGE);
            }
            let buffer = pool.create_buffer(
                offset,
                3840,
                2160,
                3840 * 4,
                wl_shm::Format::Xrgb8888,
                &qh,
                (),
            );
            buffer.destroy();
        }
        pool.destroy();
        sync(&mut client, &mut server)?;
    }

    let child = comp.create_surface(&qh, ());
    let role = subs.get_subsurface(&child, &root, &qh, ());
    role.set_position(2, 1);
    let mut file = tempfile::tempfile()?;
    // Deliberately pad each row and put both buffers at nonzero offsets.
    let mut data = vec![0x71; 240];
    for row in 0..6 {
        let p = row * 36 + 4;
        data[p..p + 32].copy_from_slice(&[0, 0, 255, 0].repeat(8));
    }
    data[220..228].copy_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255]);
    file.write_all(&data)?;
    let pool = shm.create_pool(file.as_fd(), 240, &qh, ());
    let red = pool.create_buffer(4, 8, 6, 36, wl_shm::Format::Xrgb8888, &qh, ());
    let pair = pool.create_buffer(220, 2, 1, 8, wl_shm::Format::Argb8888, &qh, ());
    child.set_buffer_transform(wayland_client::protocol::wl_output::Transform::_90);
    child.attach(Some(&pair), 0, 0);
    child.frame(&qh, 1);
    child.commit();
    sync(&mut client, &mut server)?;
    assert!(server.desktop.surfaces.is_empty());
    assert_eq!(client.releases, 0);

    // The new minimum temporarily exceeds the old maximum, but this commit
    // resets the width limit and sets a valid height limit.
    top.set_min_size(2, 0);
    top.set_max_size(0, 3);
    shell.set_window_geometry(1, 0, 3, 3);
    root.set_buffer_scale(2);
    root.attach(Some(&red), 0, 0);
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(client.releases, 2);
    let mut layout = server
        .wm
        .layout(&server.desktop.view(&server.control), Instant::now());
    let list = server.desktop.draw(&layout)?;
    assert_eq!(list.surfaces.normal.len(), 2);
    file.write_all_at(&[0; 240], 0)?;
    let pixels = render(&mut server.renderer, FIRST, &list.items)?;
    assert_eq!(at(&pixels, 3, 6), [0, 0, 255, 255]);
    assert_eq!(at(&pixels, 12, 11), [0, 255, 0, 255]);
    assert_eq!(at(&pixels, 12, 15), [255, 0, 0, 255]);
    // Shrink the frame horizontally and grow it vertically before a commit.
    // At 2x camera zoom the rotated child's first row stays two pixels high.
    // Only the last row extends, and the extension is not an input surface.
    let w = placement(&mut layout.items);
    w.scale_to_fit = false;
    let previous = std::mem::replace(&mut w.size, [1., 7.]);
    // Halfway from 6x6 to 2x14, the visible frame is 4x10.
    w.transition = Some(WindowTransition {
        from: [7., 6., 6., 6.],
        easing: BezierSample {
            t: 0.5,
            y: [0., 1.],
        },
    });
    let resized = render(
        &mut server.renderer,
        FIRST,
        &server.desktop.draw(&layout)?.items,
    )?;
    assert_eq!(at(&resized, 9, 9), [0, 255, 0, 255]);
    assert_eq!(at(&resized, 9, 10), [255, 0, 0, 255]);
    assert_eq!(at(&resized, 9, 15), [255, 0, 0, 255]);
    assert_eq!(at(&resized, 11, 9), [0, 0, 0, 255]);
    assert!(server.desktop.hit_at(&layout, None, [8., 15.])?.is_none());
    let w = placement(&mut layout.items);
    w.scale_to_fit = true;
    w.size = previous;
    w.transition = None;
    // The focus ring follows XDG geometry, including its offset from the
    // buffer. The covered edge still belongs to the same input surface.
    let edge = [8., 7.];
    let hit = server
        .desktop
        .hit_on(&layout, None, None, edge, 0, 0)?
        .expect("test pointer position intersects a window");
    let w = placement(&mut layout.items);
    w.outline = Some(Outline {
        decoration: Decoration::solid([1.; 4]),
        shader: ShaderId::DEFAULT,
    });
    let framed = server.desktop.draw(&layout)?;
    let frame = render(&mut server.renderer, FIRST, &framed.items)?;
    assert_eq!(at(&frame, 8, 7), [255; 4]);
    assert_eq!(at(&frame, 6, 7), at(&pixels, 6, 7));
    assert!(server.desktop.hit_on(&layout, None, None, edge, 0, 0)? == Some(hit.clone()));
    let w = placement(&mut layout.items);
    // The child and root share one frame. Only the top left is rounded.
    w.size = [12., 12.];
    w.corners = Corners {
        target: [10, 0, 0, 0],
        animated: None,
    };
    let corner = [7.5, 6.5];
    assert!(server.desktop.hit_at(&layout, None, corner)?.is_none());
    assert!(
        server
            .desktop
            .hit_at(&layout, Some(&hit.surface), corner)?
            .is_some()
    );
    assert!(server.desktop.hit_at(&layout, None, [30.5, 6.5])?.is_some());
    let rounded = render(
        &mut server.renderer,
        FIRST,
        &server.desktop.draw(&layout)?.items,
    )?;
    assert_eq!(at(&rounded, 7, 6), [0, 0, 0, 255]);
    assert_eq!(at(&rounded, 10, 9), [255; 4]); // On the arc, outside the old 2 px strips.
    assert_eq!(at(&rounded, 30, 6), [255; 4]);

    // A radius-only update changes the rendered corners, not the input outline.
    let w = placement(&mut layout.items);
    w.corners.animated = Some([1.75, 10., 10., 0.]);
    assert!(server.desktop.hit_at(&layout, None, corner)?.is_none());
    assert!(server.desktop.hit_at(&layout, None, [30.5, 6.5])?.is_some());
    let animated = render(
        &mut server.renderer,
        FIRST,
        &server.desktop.draw(&layout)?.items,
    )?;
    // A 1.75 px arc partially covers the first pixel, even with the border on.
    assert!((1..255).contains(&at(&animated, 7, 6)[0]));
    assert_eq!(at(&animated, 30, 6), [0, 0, 0, 255]);
    assert_eq!(at(&animated, 7, 29), [0, 0, 0, 255]);
    assert_eq!(at(&animated, 30, 29), [255; 4]);
    let w = placement(&mut layout.items);
    w.corners.animated = None;

    // A custom border must reach both the toplevel and a peer viewport.
    let shader_path = dir.path().join("border.slang");
    std::fs::write(
        &shader_path,
        "float4 decorate(Decoration d) { return d.edgeDistance() < 2.0 ? float4(0,1,1,1) : 0.0; }",
    )?;
    let shader = server
        .renderer
        .register_shader(&ShaderSource::decoration(&shader_path)?)?;
    let w = placement(&mut layout.items);
    w.outline.as_mut().expect("test outline").shader = shader;
    let other = server
        .desktop
        .insert_viewport(server.desktop.prepare_viewport(
            &server.renderer,
            "peer".into(),
            size,
            ViewportIcon::Remote,
            server.wm.label_style(),
        )?);
    layout.overview = true;
    layout.overview_border.shader = shader;
    let mut peer_camera = layout.render_camera;
    peer_camera.origin[0] += 20;
    let items = server
        .desktop
        .draw_viewport(
            &layout,
            0,
            None::<std::iter::Empty<crate::draw::Cursor<'_>>>,
            |_| (peer_camera, false),
        )?
        .items;
    let custom = render(&mut server.renderer, FIRST, &items)?;
    assert_eq!(at(&custom, 7, 6), [0, 0, 0, 255]);
    assert_eq!(at(&custom, 10, 9), [255, 255, 0, 255]);
    assert_eq!(at(&custom, 60, 63), [255, 255, 0, 255]);
    server.desktop.views.remove(&other);
    layout.overview = false;
    let w = placement(&mut layout.items);
    w.corners = Default::default();
    w.size = previous;
    w.outline = None;
    // A window copy is clipped to its own geometry, independent of the camera.
    let id = server
        .desktop
        .windows()
        .keys()
        .copied()
        .next()
        .expect("test server has a mapped window");
    let (window, size) = server.desktop.draw_window(id, None)?;
    assert_eq!(size, [3, 3]);
    let target = server.offscreen_target(CaptureSource::Window(id.get()), size)?;
    let capture =
        server
            .renderer
            .render_offscreen(&mut Composition::default(), target, &window.items, 0.)?;
    let pixels = capture.as_chunks::<4>().0;
    assert_eq!(pixels[0], [0, 0, 255, 255]);
    assert_eq!(pixels[4], [0, 255, 0, 255]);
    assert_eq!(pixels[7], [255, 0, 0, 255]);

    // A rotated ARGB child covers an updating strip. Region-only commits
    // (including removal) must take effect with the parent, in surface space.
    let region = comp.create_region(&qh, ());
    region.add(0, 0, 1, 2);
    let check = |rt: &Runtime<FixedLayout>, expected: &[[u32; 4]]| -> Result<()> {
        let mut composition = Composition::default();
        let mut items = rt.desktop.draw(&layout)?.items;
        items[0] = DrawItem::new(items[1].rect, Content::Solid([1.; 4]));
        let from = rt
            .renderer
            .prepare(&mut composition, FIRST, &items, None)
            .changes()
            .revision();
        items[0].content = Content::Solid([0., 0., 0., 1.]);
        let frame = rt.renderer.prepare(&mut composition, FIRST, &items, None);
        assert_eq!(frame.changes().damage(Some(from)).rects(), expected);
        Ok(())
    };
    child.set_opaque_region(Some(&region));
    child.commit();
    sync(&mut client, &mut server)?;
    check(&server, &[[11, 10, 15, 18]])?;
    root.commit();
    sync(&mut client, &mut server)?;
    check(&server, &[])?;
    region.subtract(0, 1, 1, 1);
    child.set_opaque_region(Some(&region));
    region.destroy();
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    check(&server, &[[11, 14, 15, 18]])?;
    child.set_opaque_region(None);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    check(&server, &[[11, 10, 15, 18]])?;

    // Two opaque areas together hide the entire tree. Leaving a strip visible
    // must restore inhibition, independently of the render list.
    for left in [0., 12.] {
        layout.items.push(LayoutItem::Guide {
            rect: [left, 0., 12., 48.],
            decoration: Decoration::solid([1.; 4]),
            effect: Default::default(),
        });
    }
    assert!(!server.desktop.inhibitor_visible(&layout, 0, |_| true)?);
    layout.items.pop();
    assert!(server.desktop.inhibitor_visible(&layout, 0, |_| true)?);
    layout.items.pop();

    fn blurs(items: &[DrawItem]) -> impl Iterator<Item = (u16, &[[f32; 4]])> {
        items.iter().filter_map(|item| match &item.content {
            Content::Blur(rects, radius) => Some((*radius, rects.as_ref())),
            _ => None,
        })
    }
    let child_blur = [(32, &[[11., 10., 4., 4.]][..])];
    // Surface effects on a synchronized child wait for its parent, including
    // commits without a new attachment. Destroying the region must not erase it.
    let alpha: WpAlphaModifierV1 =
        registry.bind(client.globals["wp_alpha_modifier_v1"], 1, &qh, ());
    let opacity = alpha.get_surface(&child, &qh, ());
    let effects: ExtBackgroundEffectManagerV1 = registry.bind(
        client.globals["ext_background_effect_manager_v1"],
        1,
        &qh,
        (),
    );
    let effect = effects.get_background_effect(&child, &qh, ());
    let region = comp.create_region(&qh, ());
    region.add(-1, -1, 2, 3);
    region.subtract(0, 1, 1, 1);
    effect.set_blur_region(Some(&region));
    region.destroy();
    opacity.set_multiplier(0);
    child.commit();
    sync(&mut client, &mut server)?;
    assert!(blurs(&server.desktop.draw(&layout)?.items).next().is_none());
    root.commit();
    sync(&mut client, &mut server)?;
    let modified = server.desktop.draw(&layout)?;
    assert_eq!(blurs(&modified.items).collect::<Vec<_>>(), child_blur);
    // A forced window backdrop replaces the child's region. Pausing all blur
    // must preserve both the override and the client's committed state.
    use axial_management::BlurMode::*;
    for (target, mode, expected) in [
        (None, Radius(3), vec![3]),
        (Some(id), Radius(512), vec![512]),
        (None, Off, vec![]),
        (None, On, vec![512]),
        (Some(id), Off, vec![]),
        (Some(id), Auto, vec![3]),
        (None, Auto, vec![32]),
    ] {
        server.desktop.blur.set(target, mode);
        let list = server.desktop.draw(&layout)?;
        let radii: Vec<_> = blurs(&list.items).map(|(radius, _)| radius).collect();
        assert_eq!(radii, expected);
    }
    let image = render(&mut server.renderer, SECOND, &modified.items)?;
    // With the child transparent, the default 32 px kernel reaches beyond
    // the small red parent. Only the requested 4x4 region is blurred.
    let [b, g, r, a] = at(&image, 12, 11);
    assert_eq!([b, g, a], [0, 0, 255]);
    assert!((1..255).contains(&r));
    assert_eq!(at(&image, 10, 11), [0, 0, 255, 255]);
    effect.destroy();
    opacity.destroy();
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(blurs(&server.desktop.draw(&layout)?.items).next().is_none());
    // KDE snapshots the region at set_region, and release keeps the committed effect.
    let kde: OrgKdeKwinBlurManager =
        registry.bind(client.globals["org_kde_kwin_blur_manager"], 1, &qh, ());
    let blur = kde.create(&child, &qh, ());
    let region = comp.create_region(&qh, ());
    region.add(0, 0, 1, 1);
    blur.set_region(Some(&region));
    region.destroy();
    blur.commit();
    blur.release();
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    let panel = server.desktop.draw(&layout)?;
    assert_eq!(blurs(&panel.items).collect::<Vec<_>>(), child_blur);
    kde.unset(&child);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(blurs(&server.desktop.draw(&layout)?.items).next().is_none());
    // A viewport-only commit crops the rotated child in logical coordinates.
    // Scale the green half to cover both rows without another buffer attach.
    let viewporter: WpViewporter = registry.bind(client.globals["wp_viewporter"], 1, &qh, ());
    let viewport = viewporter.get_viewport(&child, &qh, ());
    viewport.set_source(0., 0., 1., 1.);
    viewport.set_destination(2, 2);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    let cropped = server.desktop.draw(&layout)?;
    let image = render(&mut server.renderer, SECOND, &cropped.items)?;
    assert_eq!(at(&image, 17, 15), [0, 255, 0, 255]);
    assert!(
        server
            .desktop
            .hit_at(&layout, None, [17., 15.])?
            .expect("test point lands within the rendered scene")
            .surface
            .id()
            .protocol_id()
            == child.id().protocol_id()
    );
    // The extended bottom edge must still sample green, not the adjacent
    // blue texel outside the rotated wp_viewport source.
    let w = placement(&mut layout.items);
    w.scale_to_fit = false;
    let image = render(
        &mut server.renderer,
        SECOND,
        &server.desktop.draw(&layout)?.items,
    )?;
    assert_eq!(at(&image, 17, 17), [0, 255, 0, 255]);
    let w = placement(&mut layout.items);
    w.scale_to_fit = true;
    viewport.destroy();
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;

    let single: WpSinglePixelBufferManagerV1 = registry.bind(
        client.globals["wp_single_pixel_buffer_manager_v1"],
        1,
        &qh,
        (),
    );
    let blue = single.create_u32_rgba_buffer(0, 0, u32::MAX, u32::MAX, &qh, ());
    child.attach(Some(&blue), 0, 0);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(client.releases, 3);
    let image = render(
        &mut server.renderer,
        SECOND,
        &server.desktop.draw(&layout)?.items,
    )?;
    assert_eq!(at(&image, 12, 11), [255, 0, 0, 255]);
    blue.destroy();
    file.write_all_at(&data[220..228], 220)?;
    child.attach(Some(&pair), 0, 0);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;

    // A WM gesture gets the full relative motion even beyond the output
    // edge. Only forwarded motion updates the cursor and the client.
    server.motion([12., 15.], None, 1)?;
    let delta = [190.25, -44.75];
    let raw = (delta[0], delta[1]).into();
    server.motion(
        [202.25, -29.75],
        Some(smithay::input::pointer::RelativeMotionEvent {
            delta: raw,
            delta_unaccel: raw,
            utime: 2000,
        }),
        2,
    )?;
    sync(&mut client, &mut server)?;
    assert!(client.relative.is_empty());
    server
        .control
        .pointer_relative_motion(&smithay::input::pointer::RelativeMotionEvent {
            delta: (1., 2.).into(),
            delta_unaccel: (3., 4.).into(),
            utime: 3000,
        });
    sync(&mut client, &mut server)?;
    assert_eq!(client.relative, [[1., 2., 3., 4.]]);
    assert_eq!(server.wm.relative_motion, Some(delta));
    assert_eq!(server.desktop.pointer, [12., 15.]);
    let hit = server
        .desktop
        .hit(&layout, None)?
        .expect("test pointer position intersects a window");
    let hit_window = hit.window.expect("subsurface hit belongs to the toplevel");
    assert_eq!(hit.surface.id().protocol_id(), child.id().protocol_id());
    assert_eq!(hit.local, [0.25, 1.25]);
    assert_eq!(server.control.pointer_focus().as_ref(), Some(&hit.surface));
    assert_eq!(
        server.desktop.view(&server.control).size_limits(hit_window),
        Some(axial_management::SizeLimits {
            min: [2, 1],
            max: [i32::MAX as u32, 3]
        })
    );

    // Surface-local coordinates on a magnified subsurface. A button grab
    // preserves focus, but must not authorize an out-of-bounds warp.
    let warp: WpPointerWarpV1 = registry.bind(client.globals["wp_pointer_warp_v1"], 1, &qh, ());
    let serial = client
        .pointer_enter
        .expect("test client must have entered the pointer surface");
    server.button(272, true, 3)?;
    warp.warp_pointer(&child, &pointer, 0.5, 0.5, serial);
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.pointer, [13., 12.]);
    warp.warp_pointer(&child, &pointer, 0., 2., serial);
    warp.warp_pointer(&child, &pointer, 0., 1., serial.wrapping_sub(1));
    warp.warp_pointer(&root, &pointer, 1., 1., serial);
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.pointer, [13., 12.]);
    let region = comp.create_region(&qh, ());
    region.add(0, 0, 1, 1);
    child.set_input_region(Some(&region));
    child.commit();
    root.commit();
    warp.warp_pointer(&child, &pointer, 0.5, 1.5, serial);
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.pointer, [13., 12.]);
    child.set_input_region(None);
    child.commit();
    root.commit();
    sync(&mut client, &mut server)?;
    server.button(272, false, 4)?;
    server.motion([12., 15.], None, 5)?;

    // At 7/8 progress both paths give [11, 8, 15, 12], even when neither
    // endpoint fits in f32 with pixel precision. The rotated child starts
    // at (16, 12), scaled by (5, 4).
    for distance in [1 << 27, 0] {
        let w = placement(&mut layout.items);
        layout.render_camera.origin[0] += distance;
        w.transition = Some(WindowTransition {
            from: [39. + 14. * distance as f64, 22., 36., 12.],
            easing: BezierSample {
                t: 0.5,
                y: [1., 1.],
            },
        });
        // A transition never moves the hit target away from its destination.
        server.desktop.pointer = [12., 15.];
        assert!(server.desktop.hit(&layout, None)?.as_ref() == Some(&hit));
        server.desktop.pointer = [88., 58.];
        let animated = server.desktop.draw(&layout)?;
        let pixels = render(&mut server.renderer, FIRST, &animated.items)?;
        let row = &pixels.as_chunks::<4>().0[17 * 96..];
        assert_eq!(row[15..=16], [[0, 0, 255, 255], [255, 0, 0, 255]]);
        assert_eq!(row[20..=21], [[255, 0, 0, 255], [0, 0, 255, 255]]);
        assert_eq!(row[25..=26], [[0, 0, 255, 255], [0, 0, 0, 255]]);
        layout.render_camera.origin[0] -= distance;
    }

    // A new XDG geometry at the same progress must leave the right edge at 26.
    shell.set_window_geometry(0, 0, 4, 3);
    root.commit();
    sync(&mut client, &mut server)?;
    let w = placement(&mut layout.items);
    w.geometry = server
        .desktop
        .view(&server.control)
        .window_geometry(hit_window)
        .expect("mapped window");
    let animated = server.desktop.draw(&layout)?;
    let pixels = render(&mut server.renderer, FIRST, &animated.items)?;
    let row = &pixels.as_chunks::<4>().0[17 * 96..];
    assert_eq!(row[25..=26], [[0, 0, 255, 255], [0, 0, 0, 255]]);
    shell.set_window_geometry(1, 0, 3, 3);
    root.commit();
    sync(&mut client, &mut server)?;

    // A minimizing window remains visible without receiving new clicks.
    let w = placement(&mut layout.items);
    w.geometry = server
        .desktop
        .view(&server.control)
        .window_geometry(hit_window)
        .expect("mapped window");
    w.accepts_input = false;
    w.transition = None;
    server.desktop.pointer = [12., 15.];
    assert!(server.desktop.hit(&layout, None)?.is_none());
    assert!(server.desktop.hit(&layout, Some(&hit.surface))?.as_ref() == Some(&hit));
    let w = placement(&mut layout.items);
    w.accepts_input = true;

    // Guides (including the viewport outline) are never input targets.
    layout.items.push(LayoutItem::Guide {
        rect: [0., 0., 96., 48.],
        decoration: Decoration::solid([1.; 4]),
        effect: Default::default(),
    });
    assert!(server.desktop.hit(&layout, None)?.as_ref() == Some(&hit));
    layout.items.pop();

    let target = |rt: &Runtime<FixedLayout>| {
        let layout = rt.wm.layout(&rt.desktop.view(&rt.control), Instant::now());
        rt.desktop
            .hit(&layout, None)
            .expect("test layout hit testing succeeds")
            .expect("test point intersects a surface")
            .surface
            .id()
            .protocol_id()
    };
    // Switching a top bar from solid to islands changes only its input region.
    // A hole must expose the same client underneath without moving the pointer.
    {
        use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{
            Layer, ZwlrLayerShellV1,
        };
        let manager: ZwlrLayerShellV1 =
            registry.bind(client.globals["zwlr_layer_shell_v1"], 1, &qh, ());
        let bar = comp.create_surface(&qh, ());
        let layer = manager.get_layer_surface(&bar, None, Layer::Top, "bar".into(), &qh, ());
        layer.set_anchor(layer_surface::Anchor::Top);
        layer.set_size(96, 24);
        bar.commit();
        sync(&mut client, &mut server)?;
        let viewport = viewporter.get_viewport(&bar, &qh, ());
        viewport.set_destination(96, 24);
        let pixel = single.create_u32_rgba_buffer(0, 0, 0, 0, &qh, ());
        bar.attach(Some(&pixel), 0, 0);
        bar.commit();
        sync(&mut client, &mut server)?;
        assert_eq!(target(&server), bar.id().protocol_id());
        let islands = comp.create_region(&qh, ());
        islands.add(0, 0, 96, 24);
        islands.subtract(8, 0, 16, 24);
        bar.set_input_region(Some(&islands));
        islands.destroy();
        bar.commit();
        sync(&mut client, &mut server)?;
        assert_eq!(target(&server), child.id().protocol_id());
        server.desktop.pointer = [24., 15.];
        assert_eq!(target(&server), bar.id().protocol_id());
        server.desktop.pointer = [12., 15.];
        bar.set_input_region(None);
        bar.commit();
        sync(&mut client, &mut server)?;
        assert_eq!(target(&server), bar.id().protocol_id());
        layer.destroy();
        viewport.destroy();
        bar.destroy();
        pixel.destroy();
        sync(&mut client, &mut server)?;
    }

    // Stacking and position are parent state, even for a desynchronized child.
    role.place_below(&root);
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());
    let behind = server.desktop.draw(&layout)?;
    let pixels = render(
        &mut server.renderer,
        FIRST,
        &behind.items[..behind.cursor_start.expect("cursor layer")],
    )?;
    // Inspect stacking independently of the pointer shape at this hotspot.
    assert_eq!(at(&pixels, 12, 14), [0, 0, 255, 255]);
    drop(behind);
    role.place_above(&root);
    root.commit();
    role.set_desync();
    role.set_position(8, 1);
    child.offset(100, 50); // ignored for wl_subsurface
    child.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());
    role.set_sync();
    role.set_position(2, 1);
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());

    // A geometry-only change moves the local origin without a new buffer.
    server.desktop.dirty = Damage::empty();
    shell.set_window_geometry(0, 0, 4, 3);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(!server.desktop.dirty.is_empty());
    assert_eq!(target(&server), root.id().protocol_id());
    shell.set_window_geometry(1, 0, 3, 3);
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());

    // Change only the child's input region while the pointer stays put.
    server.refresh_pointer(&layout)?;
    server.desktop.dirty = Damage::empty();
    let empty = comp.create_region(&qh, ());
    child.set_input_region(Some(&empty));
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());
    child.commit();
    sync(&mut client, &mut server)?;
    assert!(server.desktop.dirty.is_empty());
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(!server.desktop.dirty.is_empty());
    server.refresh_pointer(&layout)?;
    let focus = server
        .control
        .pointer_focus()
        .expect("test pointer focus must be established");
    assert_eq!(focus.id().protocol_id(), root.id().protocol_id());

    // Desynchronizing publishes cached changes, but not later pending requests.
    child.set_input_region(None);
    child.commit();
    child.set_input_region(Some(&empty));
    role.set_desync();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), child.id().protocol_id());
    child.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());

    // Cursor offsets change the hotspot for the whole tree, independently
    // of the zoomed window beneath it and of the current cursor buffer.
    let serial = client
        .pointer_enter
        .expect("test client must have entered the pointer surface");
    let shapes: WpCursorShapeManagerV1 =
        registry.bind(client.globals["wp_cursor_shape_manager_v1"], 1, &qh, ());
    let device = shapes.get_pointer(&pointer, &qh, ());
    device.set_shape(serial, Shape::Text);
    sync(&mut client, &mut server)?;
    assert!(matches!(
        server.desktop.cursor,
        smithay::input::pointer::CursorImageStatus::Named(
            smithay::input::pointer::CursorIcon::Text
        )
    ));
    let cursor = comp.create_surface(&qh, ());
    let badge = comp.create_surface(&qh, ());
    let badge_role = subs.get_subsurface(&badge, &cursor, &qh, ());
    badge_role.set_position(0, 1);
    file.write_all_at(&[255, 0, 0, 255, 0, 255, 0, 255], 220)?;
    badge.attach(Some(&pair), 0, 0);
    badge.commit();
    pointer.set_cursor(serial, Some(&cursor), 1, 0);
    cursor.offset(2, -1);
    cursor.attach(Some(&pair), 0, 0);
    cursor.commit();
    sync(&mut client, &mut server)?;
    let mut check_cursor = |rt: &mut Runtime<FixedLayout>, x, y| -> Result<()> {
        let items = rt.desktop.draw(&layout)?.items;
        let pixels = render(&mut rt.renderer, FIRST, &items)?;
        for row in [y, y + 1] {
            assert_eq!(at(&pixels, x, row), [0, 255, 0, 255]);
        }
        Ok(())
    };
    check_cursor(&mut server, 14usize, 14usize)?;
    cursor.attach(None, 0, 0);
    cursor.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.draw(&layout)?.surfaces.normal.len(), 2);
    cursor.attach(Some(&pair), 0, 0);
    cursor.commit();
    sync(&mut client, &mut server)?;
    check_cursor(&mut server, 14, 14)?;
    pointer.set_cursor(serial, Some(&cursor), 0, 0);
    pointer.set_cursor(serial.wrapping_sub(1), None, 0, 0);
    sync(&mut client, &mut server)?;
    check_cursor(&mut server, 13, 15)?;
    pointer.set_cursor(serial, None, 0, 0);
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.draw(&layout)?.items.len(), 2);
    pointer.set_cursor(serial, Some(&cursor), 0, 0);
    cursor.destroy();
    badge_role.destroy();
    badge.destroy();
    sync(&mut client, &mut server)?;
    assert_eq!(server.desktop.draw(&layout)?.items.len(), 3);

    // A key-triggered menu uses the serial actually delivered to this client.
    server.focus(Some(hit_window))?;
    assert_eq!(
        server.desktop.view(&server.control).focused_window,
        Some(hit_window)
    );
    server.control.keyboard_input(
        38_u32.into(),
        smithay::backend::input::KeyState::Pressed,
        11,
    );
    sync(&mut client, &mut server)?;
    // An unrelated render before the request cannot change the menu constraints.
    let mut other = server
        .wm
        .layout(&server.desktop.view(&server.control), Instant::now());
    other.render_camera.origin[0] += 5000;
    server.desktop.draw(&other)?;
    let positioner = xdg.create_positioner(&qh, ());
    positioner.set_size(1, 1);
    positioner.set_anchor_rect(0, 0, 1, 1);
    let menu = comp.create_surface(&qh, ());
    let menu_shell = xdg.get_xdg_surface(&menu, &qh, ());
    let popup = menu_shell.get_popup(Some(&shell), &positioner, &qh, ());
    popup.grab(
        &seat,
        client
            .key_serial
            .expect("test client must have a valid keyboard serial"),
    );
    menu.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(client.popup_position, Some([9, 5]));
    assert!(server.control.pointer_is_grabbed() && server.control.keyboard_is_grabbed());
    assert_eq!(
        server
            .control
            .keyboard_focus()
            .expect("popup grab must focus the keyboard")
            .id()
            .protocol_id(),
        menu.id().protocol_id()
    );
    popup.destroy();
    menu_shell.destroy();
    menu.destroy();
    sync(&mut client, &mut server)?;
    assert!(!server.control.pointer_is_grabbed() && !server.control.keyboard_is_grabbed());
    assert_eq!(server.control.keyboard_focus(), Some(focus.clone()));
    server.control.keyboard_input(
        38_u32.into(),
        smithay::backend::input::KeyState::Released,
        90,
    );
    sync(&mut client, &mut server)?;
    assert_eq!(
        client.keys,
        [
            (30, wl_keyboard::KeyState::Pressed),
            (30, wl_keyboard::KeyState::Released)
        ]
    );

    let activation: XdgActivationV1 =
        registry.bind(client.globals["xdg_activation_v1"], 1, &qh, ());
    // A tab change can reactivate the focused toplevel. Only a genuine
    // focus change should reach the WM and trigger viewport centering.
    for (valid, focused, count) in [(false, false, 0), (true, true, 0), (true, false, 1)] {
        server.control.keyboard_input(
            38_u32.into(),
            smithay::backend::input::KeyState::Pressed,
            91,
        );
        sync(&mut client, &mut server)?;
        let serial = if valid {
            client
                .key_serial
                .expect("test client must have a valid keyboard serial")
        } else {
            0
        };
        server.control.keyboard_input(
            38_u32.into(),
            smithay::backend::input::KeyState::Released,
            92,
        );
        let token = activation.get_activation_token(&qh, ());
        token.set_serial(serial, &seat);
        token.set_surface(&root);
        token.commit();
        sync(&mut client, &mut server)?;
        let value = client
            .token
            .take()
            .expect("accepted activation token is consumed exactly once");
        if !focused {
            server.control.focus(None);
        }
        activation.activate(value.clone(), &root);
        sync(&mut client, &mut server)?;
        assert_eq!(server.wm.activations, count);
        // Even a no-op consumes the token. Replaying after focus leaves must fail.
        server.control.focus(None);
        activation.activate(value, &root);
        sync(&mut client, &mut server)?;
        assert_eq!(server.wm.activations, count);
        server.control.focus(Some(focus.clone()));
    }

    // Repeated keyboard resizes must accumulate across both unacknowledged
    // configures and the gap between ack and buffer commit.
    server.control.configure(
        server.desktop.toplevel(hit_window)?,
        Some([5, 3]),
        None,
        None,
        Some(true),
    )?;
    server.control.configure(
        server.desktop.toplevel(hit_window)?,
        Some([6, 3]),
        None,
        None,
        Some(false),
    )?;
    assert_eq!(
        server
            .desktop
            .view(&server.control)
            .configured_size(hit_window),
        Some([6, 3])
    );
    sync(&mut client, &mut server)?;
    sync(&mut client, &mut server)?;
    assert_eq!(
        server
            .desktop
            .view(&server.control)
            .configured_size(hit_window),
        Some([6, 3])
    );
    let begin = |server: &mut Runtime<FixedLayout>, surfaces| {
        server
            .control
            .begin_frame(CaptureSource::Physical(0), surfaces);
    };
    begin(&mut server, list.surfaces.clone());
    let pending =
        |control: &WaylandControl| control.pending_callbacks(&list.surfaces).next().is_some();
    let notify = |control: &mut WaylandControl| {
        for s in &list.surfaces.normal {
            control.finish_idle_callbacks(s);
        }
    };
    notify(&mut server.control);
    server.desktop.dirty = Damage::empty();
    root.frame(&qh, 2);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(server.desktop.dirty.is_empty());
    assert_eq!(
        server
            .desktop
            .view(&server.control)
            .configured_size(hit_window),
        None
    );
    // Focus-only configures must not stretch the 3x3 client back to 6x3.
    server.focus(None)?;
    assert_eq!(
        server.desktop.view(&server.control).configured_size(id),
        None
    );
    server.focus(Some(id))?;
    server
        .control
        .finish_frame(0, Some(std::time::Duration::from_millis(123)));
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1]);
    // A window copy cannot consume the callbacks reserved by the physical output.
    server
        .control
        .begin_frame(CaptureSource::Window(id.get()), list.surfaces.clone());
    assert!(pending(&server.control));
    begin(&mut server, list.surfaces.clone());
    server.control.finish_frame(0, None);
    assert!(pending(&server.control));
    begin(&mut server, Default::default());
    server
        .control
        .finish_frame(0, Some(std::time::Duration::from_millis(124)));
    assert!(pending(&server.control));
    begin(&mut server, list.surfaces.clone());
    server
        .control
        .finish_frame(0, Some(std::time::Duration::from_millis(125)));
    notify(&mut server.control);
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1, 2]);

    // An unchanged front can stay on screen even if the back image is stale.
    // Requesting presentation for the same pixels must still reach a real flip.
    let wait_gpu = |renderer: &mut Renderer| -> Result<()> {
        let until = Instant::now() + Duration::from_secs(3);
        while renderer.poll_completion()?.is_none() {
            if Instant::now() > until {
                return Err("GPU timeout".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    };
    let submit = |rt: &mut Runtime<FixedLayout>, target, front| {
        let mut copy = rt
            .control
            .begin_copy(CaptureSource::Physical(0), CapturePass::Display);
        rt.submit_image(&mut copy, target, &list, 0., false, front)
    };
    let [front, back] = TARGETS;
    assert!(submit(&mut server, front, None)?);
    wait_gpu(&mut server.renderer)?;
    assert!(!submit(&mut server, back, Some(Front::Reuse(front)))?);

    // A superseded commit is discarded even if its replacement has no feedback.
    let clock: WpPresentation = registry.bind(client.globals["wp_presentation"], 2, &qh, ());
    clock.feedback(&root, &qh, 1);
    root.commit();
    root.commit();
    clock.feedback(&root, &qh, 2);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(submit(&mut server, back, Some(Front::Reuse(front)))?);
    wait_gpu(&mut server.renderer)?;
    begin(&mut server, list.surfaces.clone());
    server.control.queue_flip(0);
    server
        .control
        .finish_frame(0, Some(Duration::from_millis(126)));
    sync(&mut client, &mut server)?;
    assert_eq!(client.feedback, [(1, None)]);
    server
        .control
        .finish_flip(0, Duration::new(3, 127_123_456), 42);
    sync(&mut client, &mut server)?;
    assert_eq!(client.feedback, [(1, None), (2, Some((127_123_456, 42)))]);
    // A zero thumbnail rate withholds only frame callbacks. Returning to the
    // normal view releases the callback without requiring a new client commit.
    root.frame(&qh, 3);
    clock.feedback(&root, &qh, 3);
    root.commit();
    sync(&mut client, &mut server)?;
    let preview = HashSet::from([list
        .surfaces
        .normal
        .iter()
        .find(|s| server.desktop.id(s) == hit.window)
        .expect("hit window is visible in the preview")
        .clone()]);
    begin(
        &mut server,
        axial_wl::FrameSurfaces {
            previews: preview,
            ..Default::default()
        },
    );
    server
        .control
        .finish_frame(0, Some(Duration::from_millis(3001)));
    sync(&mut client, &mut server)?;
    assert_eq!(client.feedback.last(), Some(&(3, Some((1_000_000, 0)))));
    assert_eq!(client.last_refresh_ns, 16_666_666);
    let mut screens = [Screen::new(MODE, TARGETS)];
    screens[0].dirty = false;
    // Use a slow synthetic clock so the real Wayland round trip is well
    // inside one opportunity even with validation and a busy test host.
    screens[0].clock = schedule::FrameClock::new(1000);
    let start = Instant::now();
    let margin = Duration::from_micros(100);
    screens[0].clock.presented(start);
    let deadline = screens[0]
        .clock
        .opportunity(start, margin)
        .expect("synchronized clock")
        .at;
    assert_eq!(
        server.dispatch_callbacks(&screens, start, true, margin, &[]),
        None
    );
    assert!(pending(&server.control));
    begin(&mut server, list.surfaces.clone());
    server
        .control
        .finish_frame(0, Some(Duration::from_millis(3002)));
    assert_eq!(
        server.dispatch_callbacks(&screens, start, true, margin, &[]),
        None
    );
    assert!(!pending(&server.control));
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1, 2, 3]);

    // A callback-only commit uses the next opportunity even with a flip
    // outstanding. Neither new pixels nor presentation feedback are needed.
    root.frame(&qh, 4);
    root.commit();
    sync(&mut client, &mut server)?;
    screens[0].flip = Some(Flip {
        deadline: Some(deadline + FRAME_TIMEOUT),
        presentation: Some(Presentation {
            timing: None,
            lock: None,
            readback: None,
        }),
    });
    assert_eq!(
        server.dispatch_callbacks(
            &screens,
            deadline - Duration::from_nanos(1),
            true,
            margin,
            &[]
        ),
        Some(deadline)
    );
    server.dispatch_callbacks(&screens, deadline, true, margin, &[]);
    screens[0].flip = None;
    assert!(!screens[0].dirty && !pending(&server.control));
    server.dispatch_callbacks(
        &screens,
        deadline + Duration::from_millis(30),
        true,
        margin,
        &[],
    );
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1, 2, 3, 4]);
    assert_eq!(client.feedback.len(), 3);

    // Replace the same buffer ID while a submission still samples the old texture.
    server.renderer.render(
        server
            .renderer
            .prepare(&mut Composition::default(), SECOND, &list.items, None),
        0.,
    )?;
    drop(list);
    let released = client.releases;
    root.frame(&qh, 5);
    root.attach(Some(&red), 0, 0);
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(client.releases, released + 1);
    wait_gpu(&mut server.renderer)?;
    let list = server.desktop.draw(&layout)?;
    let pixels = render(&mut server.renderer, FIRST, &list.items)?;
    assert_eq!(at(&pixels, 3, 6), [0, 0, 0, 255]);

    // The first attachment following callback 4 must actually feed the planner.
    // Missing the sample would send callback 5 immediately. Missing its timer
    // would defer it again when the wake arrives beyond image selection.
    begin(&mut server, list.surfaces.clone());
    server
        .control
        .finish_frame(0, Some(Duration::from_millis(3003)));
    server.scheduling.mode = ClientScheduling::Hybrid;
    let next = deadline + 2 * screens[0].clock.period();
    screens[0].clock.presented(next);
    let q = screens[0]
        .clock
        .opportunity(next, margin)
        .expect("next tick")
        .at;
    let timer = server
        .dispatch_callbacks(&screens, next, true, margin, &[])
        .expect("timed response");
    assert!(next < timer && timer <= q - margin);
    assert!(
        server
            .control
            .pending_callbacks(&list.surfaces)
            .next()
            .is_some()
    );
    server.dispatch_callbacks(&screens, q + margin, true, margin, &[]);
    sync(&mut client, &mut server)?;
    assert_eq!(client.frames, [1, 2, 3, 4, 5]);

    // A desynchronized buffer can be ready before the parent adds the child.
    let overlay = comp.create_surface(&qh, ());
    let overlay_role = subs.get_subsurface(&overlay, &root, &qh, ());
    overlay_role.set_desync();
    overlay.attach(Some(&red), 0, 0);
    overlay.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());
    root.commit();
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), overlay.id().protocol_id());
    role.place_below(&overlay);
    overlay_role.destroy();
    root.commit(); // The reference surface still exists but is no longer a sibling.
    sync(&mut client, &mut server)?;
    assert_eq!(target(&server), root.id().protocol_id());
    let before = server.desktop.draw(&layout)?;
    let pixels = render(&mut server.renderer, FIRST, &before.items)?;
    root.attach(None, 0, 0);
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(server.desktop.draw(&layout)?.surfaces.normal.is_empty());

    // The detached tree still renders the same pixels but cannot receive
    // input, frame callbacks or presentation feedback.
    let LayoutItem::Window(w) = layout.items.remove(0) else {
        unreachable!()
    };
    layout.items.push(LayoutItem::Snapshot(
        w,
        server
            .wm
            .closed
            .take()
            .expect("closed window snapshot is available to the layout test"),
    ));
    let after = server.desktop.draw(&layout)?;
    assert!(after.surfaces == Default::default());
    assert!(server.desktop.hit(&layout, None)?.is_none());
    assert_eq!(pixels, render(&mut server.renderer, FIRST, &after.items)?);

    // Remapping requires a fresh configure. Reject a synchronized child whose
    // legal SHM buffer is wider than the physical device can sample.
    client.configured = false;
    root.commit();
    sync(&mut client, &mut server)?;
    assert!(client.configured);
    let wide = tempfile::tempfile()?;
    const WIDTH: i32 = 1 << 20;
    wide.set_len((WIDTH * 4) as u64)?;
    let pool = shm.create_pool(wide.as_fd(), WIDTH * 4, &qh, ());
    let buffer = pool.create_buffer(0, WIDTH, 1, WIDTH * 4, wl_shm::Format::Xrgb8888, &qh, ());
    role.set_sync();
    child.attach(Some(&buffer), 0, 0);
    child.commit();
    sync(&mut client, &mut server)?;
    let rejected = server.desktop.windows()[&id].wl_surface().clone();
    assert_eq!(server.desktop.id(&rejected), Some(id));
    root.attach(Some(&red), 0, 0);
    root.commit();
    conn.flush()?;
    event_loop.dispatch(Some(Duration::from_secs(1)), &mut server)?;
    if let Some(error) = server.error.take() {
        return Err(error);
    }
    assert!(server.desktop.windows().is_empty());
    assert!(server.desktop.id(&rejected).is_none());
    assert!(server.desktop.surfaces.is_empty());
    // The renderer is still usable after the failed allocation.
    render(&mut server.renderer, FIRST, &list.items)?;
    Ok(())
}
