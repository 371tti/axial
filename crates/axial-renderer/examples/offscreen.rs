//! Run with VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LAYER_VALIDATE_SYNC=1.
//! No Wayland connection, DRM master or display changes are needed.

use std::{error::Error, rc::Rc};

use axial_renderer::{
    BezierSample, Composition, Content, Decoration, DrawItem, DrawMode, FADE_SHADER, FULL_UV as UV,
    Frame, GRID_SHADER, RenderTargetId, Renderer, ShaderSource, SubmissionTime, TextureFormat,
    TextureRef, Transition, damage::DrawMask,
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;
const FIRST: RenderTargetId = RenderTargetId::FIRST;
const SECOND: RenderTargetId = RenderTargetId::SECOND;

fn quad(texture: TextureRef, x: f32) -> DrawItem {
    DrawItem::new([x, 0., 1920., 2160.], Content::Texture(texture, 1.))
}

fn main() -> Result {
    let mut source_state = Composition::default();
    check_damage()?;
    let mut renderer = Renderer::new(3840, 2160, None)?;
    let shader = renderer.register_shader(&FADE_SHADER)?;
    let grid_shader = renderer.register_shader(&GRID_SHADER)?;
    let background = renderer.upload_texture(
        2,
        2,
        TextureFormat::Xrgb8888,
        &[0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 128, 128, 128, 0],
    )?;
    let overlay = renderer.upload_texture(
        2,
        2,
        TextureFormat::Argb8888Premultiplied,
        &[
            255, 255, 255, 0, 128, 0, 0, 128, 0, 0, 64, 128, 73, 21, 96, 255,
        ],
    )?;
    let mut items = [
        quad(Rc::clone(&background), 0.),
        DrawItem {
            uv: [UV[1], UV[0], UV[3], UV[2]],
            ..quad(background, 1920.)
        },
        quad(overlay, 0.),
        DrawItem {
            shader,
            parameters: [0.5, 1., 0., 0.],
            transition: Some(Transition {
                from: [2880., 0., 960., 1080.],
                easing: BezierSample { t: 0., y: [1., 1.] },
            }),
            ..DrawItem::new([2880., 0., 960., 1080.], Content::Solid([1.; 4]))
        },
    ];

    // Check the stored BGRA bytes, including the last scanline. The bottom-left
    // red component is sRGB(linear(64 / 128) * 128 / 255) = 92 / 255.
    let mut colors = [
        [[0u8, 0, 255], [188, 187, 0], [0, 255, 0], [188, 188, 255]],
        [[187, 0, 92], [73, 21, 96], [128; 3], [255, 0, 0]],
    ];
    for frame in 0..2 {
        let pixels = renderer.render_offscreen(&mut source_state, FIRST, &items, frame as f32)?;
        assert_eq!(pixels.len(), 3840 * 2160 * 4);
        for (i, &[b, g, r, a]) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 3840, i / 3840);
            let expected = colors[y / 1080][x / 960];
            // Allow one code point for the hardware sRGB encoding and blending.
            if a != 255
                || b.abs_diff(expected[0]) > 1
                || g.abs_diff(expected[1]) > 1
                || r.abs_diff(expected[2]) > 1
            {
                return Err(format!(
                    "frame {frame} at ({x}, {y}): expected opaque BGR {expected:?}, got [{b}, {g}, {r}, {a}]"
                ).into());
            }
        }
        // Reuse the same uploaded textures and target, reaching the final animation state.
        items[3].transition = None;
        colors[0][3] = [255; 3];
    }

    // A half-opacity white surface over black should produce sRGB 188. Blur only
    // the top part of the edge, then snapshot again for a second region.
    let white = renderer.upload_texture(1, 1, TextureFormat::Xrgb8888, &[255; 4])?;
    let effects = [
        DrawItem {
            content: Content::Texture(white.clone(), 0.5),
            ..quad(white.clone(), 0.)
        },
        DrawItem {
            content: Content::Blur([[1916., 0., 8., 8.]].into(), 2),
            ..quad(white.clone(), 0.)
        },
        DrawItem {
            content: Content::Blur([[1916., 8., 8., 8.]].into(), 2),
            ..quad(white, 0.)
        },
    ];
    let pixels = renderer.render_offscreen(&mut source_state, FIRST, &effects, 0.)?;
    let red = |x: usize, y: usize| pixels[(y * 3840 + x) * 4 + 2];
    assert!(red(1919, 16).abs_diff(188) <= 1);
    assert_eq!(red(1920, 16), 0);
    for y in [0, 12] {
        assert!(red(1919, y).abs_diff(156) <= 1);
        assert!(red(1920, y).abs_diff(113) <= 1);
    }

    // A sharp step must spread in both directions without changing the
    // uniform areas, including at maximum radius and on odd crop boundaries.
    for radius in [4, 5, 32, 129, 512] {
        let rect = [799., 401., 2241., 1111.];
        let layers = [
            DrawItem::new([0., 0., 1920., 2160.], Content::Solid([1.; 4])),
            DrawItem::new(rect, Content::Blur([rect].into(), radius)),
        ];
        let pixels = renderer.render_offscreen(&mut source_state, FIRST, &layers, 0.)?;
        let row = &pixels.as_chunks::<4>().0[1080 * 3840..1081 * 3840];
        assert!(row.windows(2).all(|p| p[0][0] >= p[1][0]));
        let d = usize::from(radius / 2);
        assert_eq!(row[800], [255; 4]);
        assert!(row[1919 - d][0] < 255 && row[1920 + d][0] > 0);
        assert_eq!(row[3039], [0, 0, 0, 255]);
        assert_eq!(pixels.as_chunks::<4>().0[400 * 3840 + 1920], [0, 0, 0, 255]);
    }

    // A transition interpolates the source rectangle to rect using eased progress.
    for (progress, control_y, [x, y, w, h]) in [
        (0., [1., 1.], [400usize, 200, 1000, 200]),
        (0.5, [1., 1.], [1100, 550, 650, 550]),
        (0.5, [0., 0.5], [650, 325, 875, 325]),
        (0.5, [1.5, 1.5], [1400, 700, 500, 700]),
        (1., [0., 0.5], [1200, 600, 600, 600]),
    ] {
        let item = DrawItem {
            transition: Some(Transition {
                from: [400., 200., 1000., 200.],
                easing: BezierSample {
                    t: progress,
                    y: control_y,
                },
            }),
            ..DrawItem::new([1200., 600., 600., 600.], Content::Solid([1.; 4]))
        };
        let pixels = renderer.render_offscreen(&mut source_state, FIRST, &[item], progress)?;
        let sample = |x: usize, y: usize| pixels.as_chunks::<4>().0[y * 3840 + x];
        let (cx, cy) = (x + w / 2, y + h / 2);
        for (px, py) in [(x, cy), (x + w - 1, cy), (cx, y), (cx, y + h - 1)] {
            assert_eq!(
                sample(px, py),
                [255; 4],
                "inside at {px},{py}, t={progress}"
            );
        }
        for (px, py) in [(x - 1, cy), (x + w, cy), (cx, y - 1), (cx, y + h)] {
            assert_eq!(
                sample(px, py),
                [0, 0, 0, 255],
                "outside at {px},{py}, t={progress}"
            );
        }
    }

    // The brighter intersections and thin lines must track independent pitches.
    let grid = DrawItem {
        shader: grid_shader,
        parameters: [4., -8., 64., 48.],
        ..DrawItem::new(
            [0., 0., 3840., 2160.],
            Content::Decoration(Decoration::solid([0.018, 0.033, 0.055, 0.06])),
        )
    };
    let pixels = renderer.render_offscreen(&mut source_state, FIRST, &[grid], 0.)?;
    let blue = |x: usize, y: usize| pixels[(y * 3840 + x) * 4];
    assert_eq!(blue(61, 24), 0);
    assert_eq!(blue(20, 57), 0);
    assert!(blue(60, 24) > 0 && blue(20, 56) > 0);
    assert!(blue(60, 56) > blue(60, 24) && blue(60, 56) < 80);

    // The submission must own all textures even as the scene disappears.
    renderer.render(
        renderer.prepare(&mut source_state, SECOND, &items, None),
        2.,
    )?;
    drop(items);
    drop(renderer);
    println!("offscreen: 3840×2160 BGRA8 composition, animated bounds and grid matched");
    Ok(())
}

fn readback(renderer: &mut Renderer) -> Result<axial_renderer::Readback> {
    loop {
        if let Some(done) = renderer.poll_completion()? {
            return Ok(done.readback.expect("readback requested"));
        }
        std::thread::yield_now();
    }
}

fn read_pixels(renderer: &mut Renderer, frame: Frame<'_>) -> Result<Vec<u8>> {
    renderer.read_regions(frame, 0., None)?;
    let done = readback(renderer)?;
    renderer.with_readback(done, |_, parts| parts[0].1.to_vec())
}

struct Repaint<'a> {
    gpu: &'a mut Renderer,
    scene: Composition,
    reference: RenderTargetId,
    reference_scene: Composition,
}

impl Repaint<'_> {
    #[track_caller]
    fn check(&mut self, target: RenderTargetId, items: &[DrawItem]) -> Result<SubmissionTime> {
        let actual = self
            .gpu
            .render_offscreen(&mut self.scene, target, items, 0.)?;
        self.compare(&actual, items)
    }

    // Repaint every layer on a third image. Neither partial target is invalidated,
    // and a bad visibility mask cannot also suppress the reference draw.
    #[track_caller]
    fn compare(&mut self, actual: &[u8], items: &[DrawItem]) -> Result<SubmissionTime> {
        let timing = self.gpu.timing().expect("timing enabled");
        let mut full = self
            .gpu
            .prepare(&mut self.reference_scene, self.reference, items, None);
        full.mode = DrawMode::Full;
        let expected = read_pixels(self.gpu, full)?;
        assert_eq!(
            self.gpu.timing().expect("reference timing").redraw_pixels,
            expected.len() as u64 / 4
        );
        assert_eq!(actual.len(), expected.len());
        if let Some(byte) = actual.iter().zip(&expected).position(|(a, b)| a != b) {
            panic!(
                "partial repaint differs at byte {byte}, {:?}, frame {}: {} != {}",
                self.gpu.rotation(self.reference),
                timing.frame_id,
                actual[byte],
                expected[byte]
            );
        }
        Ok(timing)
    }
}

fn check_occlusion(test: &mut Repaint) -> Result {
    // The foreground uses alpha-capable buffers and declares an opaque interior.
    let front =
        test.gpu
            .upload_texture(1, 1, TextureFormat::Argb8888Premultiplied, &[0, 0, 0, 255])?;
    let mut items = vec![
        DrawItem::new([40., 12., 2., 16.], Content::Solid([1.; 4])),
        DrawItem {
            opaque: Some([[0., 0., 1., 1.]].into()),
            ..DrawItem::new([40., 8., 30., 24.], Content::Texture(front, 1.))
        },
    ];

    test.check(FIRST, &items)?;
    items[0].content = Content::Solid([1., 0., 0., 1.]);
    assert_eq!(test.check(FIRST, &items)?.redraw_pixels, 0);
    test.check(SECOND, &items)?;
    items[0].rect[0] = 48.;
    assert_eq!(test.check(FIRST, &items)?.redraw_pixels, 0);
    items[0].rect[0] = 39.;
    assert_eq!(test.check(SECOND, &items)?.redraw_pixels, 16);
    items[0].rect[0] = 40.;
    assert_eq!(test.check(SECOND, &items)?.redraw_pixels, 16);
    items[1].rect[0] += 4.; // Reveal the latest hidden edit.
    test.check(FIRST, &items)?;

    // The earlier blur still reads two pixels behind the cover.
    items[1].rect[0] = 40.;
    let strip = [-2., 12., 42., 16.];
    items.insert(1, DrawItem::new(strip, Content::Blur([strip].into(), 2)));
    test.check(FIRST, &items)?;
    items[0].content = Content::Solid([0., 0., 1., 1.]);
    assert!(test.check(FIRST, &items)?.redraw_pixels > 0);
    test.check(FIRST, &items[..1])?;

    // Two updates cross at the exposed corner of an opaque window. Combining
    // the top and left strips must not repaint the window between them.
    let mut items = [
        DrawItem::new([0., 0., 90., 80.], Content::Solid([1.; 4])),
        DrawItem::new([0., 0., 20., 80.], Content::Solid([0.; 4])),
        DrawItem::new([20., 20., 70., 60.], Content::Solid([1.; 4])),
    ];
    test.check(FIRST, &items)?;
    items[0].content = Content::Solid([0., 0., 1., 1.]);
    items[1].content = Content::Solid([0.5, 0., 0., 0.5]);
    assert_eq!(test.check(FIRST, &items)?.redraw_pixels, 90 * 20 + 20 * 60);
    Ok(())
}

fn check_order(test: &mut Repaint) -> Result {
    let red = || Content::Solid([0.5, 0., 0., 0.5]);
    let blue = || Content::Solid([0., 0., 0.5, 0.5]);
    let mut items = vec![
        DrawItem::new([4., 4., 16., 16.], red()),
        DrawItem::new([5., 6., 3., 2.], blue()),
        DrawItem::new([14., 7., 18., 8.], blue()),
        DrawItem::new([40., 7., 4., 5.], red()),
        DrawItem::new([80., 55., 3., 3.], red()),
        DrawItem::new([80., 55., 3., 3.], blue()),
    ];
    test.check(FIRST, &items)?;
    test.check(SECOND, &items)?;

    // Raise two quads together and recolor a quad in the other block.
    items[..4].rotate_left(2);
    items[1].content = blue();
    assert_eq!(test.check(FIRST, &items)?.redraw_pixels, 6 * 8 + 4 * 5);
    // The older target also needs the previous change. Identical rectangles
    // do not make the two translucent layers interchangeable.
    items.swap(4, 5);
    assert_eq!(
        test.check(SECOND, &items)?.redraw_pixels,
        6 * 8 + 4 * 5 + 3 * 3
    );
    items.swap(0, 1);
    assert_eq!(test.check(SECOND, &items)?.redraw_pixels, 0);

    // A changed tail must not hide an insertion earlier in the list.
    items[5].content = blue();
    items.insert(1, DrawItem::new([64., 8., 5., 5.], red()));
    assert_eq!(test.check(SECOND, &items)?.redraw_pixels, 5 * 5 + 3 * 3);
    Ok(())
}

// Walk one small window across two buffers, then capture the last marks on
// a third image. Neither erasure nor a screenshot may feed the next revision.
fn check_debug_damage(renderer: &mut Renderer) -> Result {
    let ids = [FIRST, SECOND];
    let mut scene = Composition::default();
    let mut items = [DrawItem::new(
        [0., 0., 12., 12.],
        Content::Solid([0., 0., 0., 1.]),
    )];
    for id in ids {
        renderer.render_offscreen(&mut scene, id, &items, 0.)?;
    }
    for step in 1..=4 {
        items[0].rect[0] = (step * 20) as f32;
        let mut frame = renderer.prepare(&mut scene, ids[step % 2], &items, None);
        frame.mode = DrawMode::Damage(ids[1 - step % 2]);
        renderer.render(frame, 0.)?;
        while renderer.poll_completion()?.is_none() {
            std::thread::yield_now();
        }
    }
    let capture = renderer.create_offscreen([147, 103])?;
    let mut frame = renderer.prepare(&mut scene, capture, &items, None);
    frame.mode = DrawMode::Damage(ids[0]);
    let copy = read_pixels(renderer, frame)?;
    let at = |x: usize| copy.as_chunks::<4>().0[6 * 147 + x];
    assert_eq!(at(20), [0, 0, 0, 255]); // erasure only
    assert!(at(40)[2] > 240 && at(46)[0] == 0); // redraw only
    assert!(at(66)[0] > 80 && at(86)[0] > 80); // previous and current positions
    for id in [capture, ids[0], ids[1]] {
        let clean = renderer.render_offscreen(&mut scene, id, &items, 0.)?;
        assert!(
            clean
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [0, 0, 0, 255])
        );
    }
    renderer.remove_offscreen(capture);
    Ok(())
}

fn check_damage() -> Result {
    use axial_renderer::Rotation::*;
    let mut source_state = Composition::default();
    let mut renderer = Renderer::new(147, 103, None)?;
    renderer.enable_timing()?;
    check_debug_damage(&mut renderer)?;
    let sample =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/shaders/focus.slang");
    let border = renderer.register_shader(&ShaderSource::decoration(&sample)?)?;
    let ids = [FIRST, SECOND];
    // Changing only the focus blend must repaint the strip, then stop.
    for (amount, expected) in [
        (0., [255, 0]),
        (0.5, [188, 188]),
        (1., [0, 255]),
        (1., [0, 255]),
    ] {
        let item = DrawItem::new(
            [3., 4., 16., 2.],
            Content::Decoration(Decoration {
                base: [0., 0., 1., 1.],
                accent: [0., 1., 0., 1.],
                progress: amount,
                amount,
                active: true,
                motion_progress: 0.25,
            }),
        );
        let frame = renderer.render_offscreen(&mut source_state, ids[0], &[item], 0.)?;
        let pixel = frame.as_chunks::<4>().0[4 * 147 + 3];
        assert!(pixel[0].abs_diff(expected[0]) <= 1 && pixel[1].abs_diff(expected[1]) <= 1);
        if amount == 0.5 {
            assert_eq!(renderer.timing().expect("timing enabled").redraw_pixels, 32);
        }
    }
    assert_eq!(renderer.timing().expect("timing enabled").redraw_pixels, 0);
    let texture =
        renderer.upload_texture(2, 1, TextureFormat::Xrgb8888, &[255, 0, 0, 0, 0, 255, 0, 0])?;
    // Half size blends the two texels. At native size even a fractional
    // translation must leave the blue/green edge sharp.
    let samples = [[0., 0., 1., 1.], [1.25, 0., 2., 1.]]
        .map(|rect| DrawItem::new(rect, Content::Texture(texture.clone(), 1.)));
    let pixels = renderer.render_offscreen(&mut source_state, ids[0], &samples, 0.)?;
    assert!(
        pixels[0].abs_diff(128) <= 1 && pixels[1].abs_diff(128) <= 1,
        "{:?}",
        &pixels[..4]
    );
    assert_eq!(&pixels[4..12], &[255, 0, 0, 255, 0, 255, 0, 255]);

    // A half turn keeps the extent, so even a late completion must not
    // restore the old revision and suppress repainting the rotated image.
    let frame = renderer.prepare(&mut source_state, SECOND, &samples, None);
    let old = frame.changes().revision();
    renderer.read_regions(frame, 0., None)?;
    renderer.orient_scanout(ids, Half);
    let done = readback(&mut renderer)?;
    renderer.with_readback(done, |_, _| ())?;
    assert!(!renderer.displays(SECOND, old));
    assert_eq!(
        renderer.render_offscreen(&mut source_state, SECOND, &samples, 0.)?,
        pixels
    );

    let reference = renderer.create_offscreen([147, 103])?;
    for rotation in [Normal, Clockwise, Half, Counterclockwise] {
        let [width, _] = renderer.orient_scanout(ids, rotation);
        renderer.orient_scanout([reference, FIRST], rotation);
        let mut test = Repaint {
            gpu: &mut renderer,
            scene: Composition::default(),
            reference,
            reference_scene: Composition::default(),
        };
        for i in 0..14 {
            let target = ids[i % 2];
            let mut items = vec![DrawItem::new(
                [0., 0., 147., 147.],
                Content::Solid([0.02, 0.04, 0.07, 1.]),
            )];
            if i < 8 {
                let mut window = quad(texture.clone(), 0.);
                window.rect = [-3.25 + (i.min(4) * 9) as f32, 6.5, 45.75, 33.25];
                if i == 5 {
                    window.uv.reverse();
                    window.uv.rotate_left(2);
                }
                if i == 6 {
                    window.content = Content::Texture(texture.clone(), 0.5);
                }
                let rect = window.rect;
                items.push(window);
                items.push(DrawItem {
                    rect,
                    shader: border,
                    content: Content::Decoration(Decoration::solid([0.035, 0.52, 1., 1.])),
                    ..quad(texture.clone(), 0.)
                });
            }
            items.push(DrawItem::new(
                [30., 25., 30., 40.],
                Content::Solid([0.35, 0., 0., 0.5]),
            ));
            // Both buffers switch from clean to cursor capture and back.
            let cursors = (2..10).contains(&i).then_some(items.len());
            if cursors.is_some() {
                let rect = [18. + i as f32 * 7., 32., 5., 8.];
                items.push(DrawItem::new(rect, Content::Texture(texture.clone(), 1.)));
            }
            let frame = test.gpu.prepare(&mut test.scene, target, &items, cursors);
            let actual = read_pixels(test.gpu, frame)?;
            let area = test.compare(&actual, &items)?.redraw_pixels;
            match i {
                0 | 1 => assert_eq!(area, 147 * 103),
                12.. => assert_eq!(area, 0),
                _ => assert!((1..147 * 103).contains(&area)),
            }
        }
        check_occlusion(&mut test)?;
        check_order(&mut test)?;
        check_sparse_edits(&mut test)?;
        check_shm(&mut test)?;
        check_blur(&mut test, width)?;
    }
    Ok(())
}

fn check_sparse_edits(test: &mut Repaint) -> Result {
    // A translucent overlay reveals missing scissors and double blends.
    let limit = DrawMask::BITS as usize;
    let mut items = (0..=limit)
        .map(|i| {
            DrawItem::new(
                [(i % 9 * 10) as f32, (i / 9 * 10) as f32, 3., 3.],
                Content::Solid([0.; 4]),
            )
        })
        .collect::<Vec<_>>();
    items.push(DrawItem::new(
        [0., 0., 100., 100.],
        Content::Solid([0.2, 0., 0., 0.5]),
    ));
    test.check(FIRST, &items)?;
    for (n, color) in [(limit, [0., 1., 0., 1.]), (limit + 1, [0., 0., 1., 1.])] {
        for dot in &mut items[..n] {
            dot.content = Content::Solid(color);
        }
        let timing = test.check(FIRST, &items)?;
        if n == limit {
            assert_eq!(timing.redraw_rects, n);
            assert_eq!(timing.redraw_pixels, n as u64 * 9);
        }
    }
    Ok(())
}

fn check_shm(test: &mut Repaint) -> Result {
    let format = TextureFormat::Xrgb8888;
    let mut pixels = [42; 16 * 16 * 4];
    let mut image = test.gpu.upload_texture(16, 16, format, &pixels)?;
    let update =
        |gpu: &Renderer, image: &mut TextureRef, pixels: &[u8], rects: &[[u32; 4]]| -> Result {
            *image = gpu.upload_shm(16, 16, format, Some((image, rects)), |areas, dest| {
                let mut packed = Vec::with_capacity(dest.len());
                for &[x, y, r, b] in areas {
                    for row in y..b {
                        let start = (row * 16 + x) as usize * 4;
                        packed.extend_from_slice(&pixels[start..start + (r - x) as usize * 4]);
                    }
                }
                Ok(dest.write_copy_of_slice(&packed))
            })?;
            Ok(())
        };
    // No upload for a hidden surface. Edit it before its first visible frame.
    let hidden = DrawItem::new([-8., 0., 4., 4.], Content::Texture(image.clone(), 1.));
    test.gpu
        .render_offscreen(&mut test.scene, FIRST, &[hidden], 0.)?;
    assert_eq!(test.gpu.timing().expect("timing enabled").upload_bytes, 0);
    for row in [5, 6] {
        pixels[(row * 16 + 3) * 4..(row * 16 + 5) * 4].fill(255);
    }
    pixels[255 * 4..].fill(255);
    update(
        test.gpu,
        &mut image,
        &pixels,
        &[[3, 5, 5, 7], [15, 15, 16, 16]],
    )?;
    assert_eq!(image.copied_bytes(), 5 * 4);
    // A failed overlapping commit must not leak its first row into the pending upload.
    let failed = test.gpu.upload_shm(
        16,
        16,
        format,
        Some((&mut image, &[[3, 5, 5, 7]])),
        |_, dest| {
            let row = dest.len() / 2;
            dest[..row].fill(std::mem::MaybeUninit::new(0));
            Err("interrupted SHM copy".into())
        },
    );
    assert!(failed.is_err());
    let surface = |t| DrawItem {
        uv: [UV[3], UV[0], UV[1], UV[2]],
        ..DrawItem::new([-2., 1., 96., 96.], Content::Texture(t, 1.))
    };
    for i in 0..8 {
        // Keep an earlier version alive once, then batch two pending commits.
        let held = (i == 4).then(|| image.clone());
        if i == 6 {
            let start = (8 * 16 + 1) * 4;
            pixels[start..start + 4].fill(255);
            update(test.gpu, &mut image, &pixels, &[[1, 8, 2, 9]])?;
        }
        if i >= 2 {
            let rects = [[i, 2, i + 1, 3], [14 - i, 12, 15 - i, 13]];
            for ([x, y, ..], channel) in rects.into_iter().zip([0, 1]) {
                pixels[(y * 16 + x) as usize * 4 + channel] = 255;
            }
            update(test.gpu, &mut image, &pixels, &rects)?;
        }
        if i == 7 {
            // A full commit supersedes both pending edits on the same image.
            pixels.fill(91);
            update(test.gpu, &mut image, &pixels, &[[0, 0, 16, 16]])?;
        }
        let target = [FIRST, SECOND][i as usize % 2];
        let actual =
            test.gpu
                .render_offscreen(&mut test.scene, target, &[surface(image.clone())], 0.)?;
        // Use a fresh upload to catch corrupt pixels in the updated texture.
        let full = test.gpu.upload_texture(16, 16, format, &pixels)?;
        let timing = test.compare(&actual, &[surface(full)])?;
        let edits = if i == 6 { 3 } else { 2 };
        let bytes = if held.is_some() || i == 0 || i == 7 {
            pixels.len()
        } else if i == 1 {
            0
        } else {
            edits * 4
        };
        assert_eq!(timing.upload_bytes, bytes as u64);
        if (2..7).contains(&i) {
            assert!(timing.redraw_pixels < 96 * 96);
            assert_eq!(timing.redraw_rects, edits);
        }
    }
    Ok(())
}

fn check_blur(test: &mut Repaint, width: u32) -> Result {
    let mut layers = [
        DrawItem::new([60., 47., 5., 5.], Content::Solid([1., 0., 0., 1.])),
        DrawItem::new(
            [21., 15., 10., 20.],
            Content::Blur([[21., 15., 10., 20.], [90., 75., 6., 8.]].into(), 2),
        ),
        DrawItem::new(
            [29., 15., 16., 20.],
            Content::Blur([[29., 15., 16., 20.]].into(), 2),
        ),
    ];
    // A change between two fragments of the same blur needs no backdrop.
    test.check(FIRST, &layers)?;
    layers[0].rect[0] += 1.;
    assert_eq!(test.check(FIRST, &layers)?.redraw_pixels, 6 * 5);

    layers[0].rect = [92., 76., 5., 5.];
    test.check(FIRST, &layers)?;
    // Same geometry, wider kernel. A change outside the old 2 px footprint
    // must now refresh the second fragment, including on rotated outputs.
    let Content::Blur(_, radius) = &mut layers[1].content else {
        unreachable!()
    };
    *radius = 8;
    test.check(FIRST, &layers)?;
    layers[0].rect[0] = 99.;
    test.check(FIRST, &layers)?;
    layers[0].content = Content::Solid([0., 1., 0., 1.]);
    test.check(FIRST, &layers)?;
    layers[0].rect[0] = 92.;
    test.check(FIRST, &layers)?;

    // Only the second blur fragment overlaps the solid quad.
    for _ in 0..2 {
        layers.swap(0, 1);
        test.check(FIRST, &layers)?;
    }

    // Moving the blur must not multiply backdrop copies per fragment.
    layers[1].content = Content::Blur([[22., 15., 10., 20.], [91., 75., 6., 8.]].into(), 2);
    assert_eq!(test.check(FIRST, &layers)?.redraw_rects, 1);

    layers[0].rect = [30., 20., 5., 5.];
    for t in [0., 0.5, 1.] {
        layers[0].transition = Some(Transition {
            from: [5., 20., 5., 5.],
            easing: BezierSample { t, y: [0., 1.] },
        });

        let timing = test.check(FIRST, &layers)?;
        if t > 0. {
            assert!(timing.redraw_pixels < 147 * 103);
        }
    }
    let source = test
        .gpu
        .render_offscreen(&mut test.scene, FIRST, &layers, 0.)?;
    let areas = [[12, 17, 31, 26], [50, 12, 57, 25]];
    test.gpu.read_regions(
        test.gpu.prepare(&mut test.scene, FIRST, &layers, None),
        0.,
        Some(&areas),
    )?;
    let frame = readback(test.gpu)?;
    test.gpu.with_readback(frame, |_, parts| {
        assert!(parts.iter().map(|p| p.0).eq(areas));
        for &([x, y, r, b], ref pixels) in parts {
            let pitch = (r - x) as usize * 4;
            assert_eq!(pixels.len(), pitch * (b - y) as usize);
            for (i, row) in pixels.chunks_exact(pitch).enumerate() {
                let offset = ((y as usize + i) * width as usize + x as usize) * 4;
                assert_eq!(row, &source[offset..offset + pitch]);
            }
        }
    })?;

    // The coarse sampling grid stays fixed when odd scissor edges change.
    // A change outside the blur itself must also reach overlapping layers.
    for radius in [5, 17, 32, 512] {
        let mut scene = [
            DrawItem::new([10., 16., 13., 15.], Content::Solid([1.; 4])),
            DrawItem::new(
                [23., 19., 11., 9.],
                Content::Blur([[23., 19., 11., 9.]].into(), radius),
            ),
            DrawItem::new(
                [31., 22., 17., 9.],
                Content::Blur([[31., 22., 17., 9.]].into(), 8),
            ),
        ];

        test.check(FIRST, &scene)?;
        scene[0].rect[0] -= 1.;
        test.check(FIRST, &scene)?;
    }
    Ok(())
}
