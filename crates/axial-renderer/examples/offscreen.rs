//! Run with VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LAYER_VALIDATE_SYNC=1.
//! No Wayland connection, DRM master or display changes are needed.

use std::{error::Error, rc::Rc};

use axial_renderer::{
    BezierSample, Content, Decoration, DrawItem, FADE_SHADER, FULL_UV as UV, GRID_SHADER,
    RenderTargetId, Renderer, ShaderSource, TextureFormat, TextureRef, Transition,
};

fn quad(texture: TextureRef, x: f32) -> DrawItem {
    DrawItem::new([x, 0., 1920., 2160.], Content::Texture(texture, 1.))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut source_state = axial_renderer::Composition::default();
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
    let target = RenderTargetId::FIRST;
    for frame in 0..2 {
        let pixels = renderer.render_offscreen(&mut source_state, target, &items, frame as f32)?;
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
    let pixels = renderer.render_offscreen(&mut source_state, target, &effects, 0.)?;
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
        let pixels = renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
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
        let pixels = renderer.render_offscreen(&mut source_state, target, &[item], progress)?;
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
    let pixels = renderer.render_offscreen(&mut source_state, target, &[grid], 0.)?;
    let blue = |x: usize, y: usize| pixels[(y * 3840 + x) * 4];
    assert_eq!(blue(61, 24), 0);
    assert_eq!(blue(20, 57), 0);
    assert!(blue(60, 24) > 0 && blue(20, 56) > 0);
    assert!(blue(60, 56) > blue(60, 24) && blue(60, 56) < 80);

    // The submission must own all textures even as the scene disappears.
    renderer.render(
        source_state.prepare(&renderer, RenderTargetId::SECOND, &items, None),
        2.,
    )?;
    drop(items);
    drop(renderer);
    println!("offscreen: 3840×2160 BGRA8 composition, animated bounds and grid matched");
    Ok(())
}

fn readback(renderer: &mut Renderer) -> Result<axial_renderer::Readback, Box<dyn Error>> {
    loop {
        if let Some(done) = renderer.poll_completion()? {
            return Ok(done.readback.expect("readback requested"));
        }
        std::thread::yield_now();
    }
}

// Alternate cursor modes on one target. A cursorless session can sleep through
// cursor history expiry, while a delayed cursor observer needs a full copy.
fn check_capture(renderer: &mut Renderer) -> Result<(), Box<dyn Error>> {
    let mut scene = axial_renderer::Composition::default();
    let target = RenderTargetId::FIRST;
    let mut items = [
        DrawItem::new([0., 0., 147., 103.], Content::Solid([0., 0., 1., 1.])),
        DrawItem::new([0., 3., 2., 2.], Content::Solid([1., 0., 0., 1.])),
    ];
    let clean = scene.prepare(renderer, target, &items[..1], None).revision;
    let start = scene.prepare(renderer, target, &items, Some(1)).revision;
    for x in 1..=12 {
        items[1].rect[0] = x as f32;
        for visible in [true, false] {
            let frame = if visible {
                scene.prepare(renderer, target, &items, Some(1))
            } else {
                scene.prepare(renderer, target, &items[..1], None)
            };
            if !visible {
                assert!(frame.capture_damage(Some(clean)).is_empty());
            } else if x == 3 {
                assert_eq!(
                    frame.capture_damage(Some(start)).as_slice(),
                    &[[0, 3, 5, 5]]
                );
            } else if x == 12 {
                assert_eq!(
                    frame.capture_damage(Some(start)).as_slice(),
                    &[[0, 0, 147, 103]]
                );
            }
            renderer.read_regions(frame, 0., None)?;
            let pending = readback(renderer)?;
            renderer.with_readback(pending, |_, parts| {
                let pixels = &parts[0].1;
                for (i, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                    let cursor =
                        visible && (x..x + 2).contains(&(i % 147)) && (3..5).contains(&(i / 147));
                    assert_eq!(
                        *pixel,
                        if cursor {
                            [0, 0, 255, 255]
                        } else {
                            [255, 0, 0, 255]
                        }
                    );
                }
            })?;
        }
    }
    Ok(())
}

fn check_occlusion(
    renderer: &mut Renderer,
    ids: [RenderTargetId; 2],
) -> Result<(), Box<dyn Error>> {
    let mut scene = axial_renderer::Composition::default();
    let mut world = axial_renderer::Occlusion::default();
    // The foreground uses alpha-capable buffers and declares an opaque interior.
    let front =
        renderer.upload_texture(1, 1, TextureFormat::Argb8888Premultiplied, &[0, 0, 0, 255])?;
    let mut items = vec![
        DrawItem::new([40., 12., 2., 16.], Content::Solid([1.; 4])),
        DrawItem {
            opaque: Some([[0., 0., 1., 1.]].into()),
            ..DrawItem::new([40., 8., 30., 24.], Content::Texture(front, 1.))
        },
    ];
    let mut previous = None;
    for step in 0..6 {
        match step {
            1 => items[0].content = Content::Solid([1., 0., 0., 1.]),
            2 => items[1].rect[0] += 4., // Reveal the latest hidden update.
            3 => {
                items[1].rect[0] = 40.;
                // An earlier blur still reads two pixels behind the cover.
                let strip = [-2., 12., 42., 16.];
                items.insert(1, DrawItem::new(strip, Content::Blur([strip].into(), 2)));
            }
            4 => items[0].content = Content::Solid([0., 0., 1., 1.]),
            5 => items.truncate(1),
            _ => {}
        }
        let frame = scene.prepare_view(renderer, ids[0], &items, None, Some(&mut world));
        assert_eq!(frame.capture_damage(previous).is_empty(), step == 1);
        previous = Some(frame.revision);
        renderer.read_regions(frame, 0., None)?;
        let pending = readback(renderer)?;
        let actual = renderer.with_readback(pending, |_, p| p[0].1.to_vec())?;
        // A fresh local composition has no retained visibility or damage.
        let full = renderer.render_offscreen(&mut Default::default(), ids[1], &items, 0.)?;
        assert!(actual == full, "occlusion step {step}");
    }

    // Two updates cross at the exposed corner of an opaque window. Combining
    // the top and left strips must not repaint the window between them.
    let mut items = [
        DrawItem::new([0., 0., 90., 80.], Content::Solid([1.; 4])),
        DrawItem::new([0., 0., 20., 80.], Content::Solid([0.; 4])),
        DrawItem::new([20., 20., 70., 60.], Content::Solid([1.; 4])),
    ];
    renderer.render_offscreen(&mut scene, ids[0], &items, 0.)?;
    items[0].content = Content::Solid([0., 0., 1., 1.]);
    items[1].content = Content::Solid([0.5, 0., 0., 0.5]);
    let actual = renderer.render_offscreen(&mut scene, ids[0], &items, 0.)?;
    assert_eq!(
        renderer.timing().expect("timing enabled").redraw_pixels,
        90 * 20 + 20 * 60
    );
    assert!(actual == renderer.render_offscreen(&mut Default::default(), ids[1], &items, 0.)?);
    Ok(())
}

fn check_order(renderer: &mut Renderer, ids: [RenderTargetId; 2]) -> Result<(), Box<dyn Error>> {
    let mut scene = axial_renderer::Composition::default();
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
    for target in ids {
        renderer.render_offscreen(&mut scene, target, &items, 0.)?;
    }
    let mut check = |target, items: &[DrawItem], pixels| -> Result<(), Box<dyn Error>> {
        let actual = renderer.render_offscreen(&mut scene, target, items, 0.)?;
        assert_eq!(
            renderer.timing().expect("timing enabled").redraw_pixels,
            pixels
        );
        renderer.invalidate(target);
        assert!(actual == renderer.render_offscreen(&mut scene, target, items, 0.)?);
        Ok(())
    };

    // Raise two quads together and recolor a quad in the other block.
    items[..4].rotate_left(2);
    items[1].content = blue();
    check(ids[0], &items, 6 * 8 + 4 * 5)?;
    // The older target also needs the previous change. Identical rectangles
    // do not make the two translucent layers interchangeable.
    items.swap(4, 5);
    check(ids[1], &items, 6 * 8 + 4 * 5 + 3 * 3)?;
    items.swap(0, 1);
    check(ids[1], &items, 0)?;

    // A changed tail must not hide an insertion earlier in the list.
    items[5].content = blue();
    items.insert(1, DrawItem::new([64., 8., 5., 5.], red()));
    check(ids[1], &items, 5 * 5 + 3 * 3)
}

// Walk one small window across two buffers, then capture the last marks on
// a third image. Neither erasure nor a screenshot may feed the next revision.
fn check_debug_damage(renderer: &mut Renderer) -> Result<(), Box<dyn Error>> {
    let ids = [RenderTargetId::FIRST, RenderTargetId::SECOND];
    let mut scene = axial_renderer::Composition::default();
    let mut window = DrawItem::new([0., 0., 12., 12.], Content::Solid([0., 0., 0., 1.]));
    for id in ids {
        renderer.render_offscreen(&mut scene, id, std::slice::from_ref(&window), 0.)?;
    }
    for step in 1..=4 {
        window.rect[0] = (step * 20) as f32;
        let mut frame = scene.prepare(renderer, ids[step % 2], std::slice::from_ref(&window), None);
        frame.debug_front = Some(ids[1 - step % 2]);
        renderer.render(frame, 0.)?;
        while renderer.poll_completion()?.is_none() {
            std::thread::yield_now();
        }
    }
    let capture = renderer.create_offscreen([147, 103])?;
    let items = [window];
    let mut frame = scene.prepare(renderer, capture, &items, None);
    frame.debug_front = Some(ids[0]);
    renderer.read_regions(frame, 0., None)?;
    let copy = readback(renderer)?;
    renderer.with_readback(copy, |_, parts| {
        let pixels = parts[0].1.as_chunks::<4>().0;
        let at = |x: usize| pixels[6 * 147 + x];
        assert_eq!(at(20), [0, 0, 0, 255]); // erasure only
        assert!(at(40)[2] > 240 && at(46)[0] == 0); // redraw only
        assert!(at(66)[0] > 80 && at(86)[0] > 80); // previous and current positions
    })?;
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

// Compare every pixel with a fresh full repaint. Alternating the two targets
// makes each one retain a different old window and cursor position.
fn check_damage() -> Result<(), Box<dyn Error>> {
    let mut source_state = axial_renderer::Composition::default();
    use axial_renderer::Rotation::*;
    let mut renderer = Renderer::new(147, 103, None)?;
    renderer.enable_timing()?;
    check_debug_damage(&mut renderer)?;
    check_capture(&mut renderer)?;
    let sample =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/shaders/focus.slang");
    let border = renderer.register_shader(&ShaderSource::decoration(&sample)?)?;
    let ids = [RenderTargetId::FIRST, RenderTargetId::SECOND];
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
    for rotation in [Normal, Clockwise, Half, Counterclockwise] {
        let [width, _] = renderer.orient_scanout(ids, rotation);
        check_occlusion(&mut renderer, ids)?;
        check_order(&mut renderer, ids)?;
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
            if i < 10 {
                let mut cursor = quad(texture.clone(), 0.);
                cursor.rect = [18. + i as f32 * 7., 32., 5., 8.];
                items.push(cursor);
            }
            let actual = renderer.render_offscreen(&mut source_state, target, &items, 0.)?;
            let area = renderer
                .timing()
                .expect("timing enabled for the completed frame")
                .redraw_pixels;
            match i {
                0 | 1 => assert_eq!(area, 147 * 103),
                12.. => assert_eq!(area, 0),
                _ => assert!((1..147 * 103).contains(&area)),
            }
            renderer.invalidate(target);
            let expected = renderer.render_offscreen(&mut source_state, target, &items, 0.)?;
            if let Some(byte) = actual.iter().zip(expected).position(|(&a, b)| a != b) {
                return Err(format!(
                    "partial repaint mismatch at byte {byte}, {rotation:?} frame {i}"
                )
                .into());
            }
        }

        let target = ids[0];
        let hidden = renderer.upload_texture(1, 1, TextureFormat::Xrgb8888, &[255; 4])?;
        let mut items = [
            DrawItem::new([1., 2., 4., 5.], Content::Solid([0.; 4])),
            DrawItem::new([88., 90., 4., 5.], Content::Solid([0.; 4])),
            DrawItem::new([0., 0., 103., 103.], Content::Solid([0.2, 0., 0., 0.5])),
            DrawItem::new([-8., 0., 4., 4.], Content::Texture(hidden, 1.)),
        ];
        renderer.render_offscreen(&mut source_state, target, &items, 0.)?;
        assert_eq!(renderer.timing().expect("timing enabled").upload_bytes, 0);
        for item in &mut items[..2] {
            item.content = Content::Solid([0., 1., 0., 1.]);
        }
        let actual = renderer.render_offscreen(&mut source_state, target, &items, 0.)?;
        assert_eq!(renderer.timing().expect("timing enabled").redraw_pixels, 40);
        renderer.invalidate(target);
        assert!(actual == renderer.render_offscreen(&mut source_state, target, &items, 0.)?);
        items[3].rect[0] = 1.;
        renderer.render_offscreen(&mut source_state, target, &items, 0.)?;
        assert_eq!(renderer.timing().expect("timing enabled").upload_bytes, 4);

        // Separated edits exercise the top mask bit and overflow. The translucent
        // layer exposes overlapping redraws as well as missing rectangles.
        let mut dots = (0..65)
            .map(|i| {
                DrawItem::new(
                    [(i % 9 * 10) as f32, (i / 9 * 10) as f32, 3., 3.],
                    Content::Solid([0.; 4]),
                )
            })
            .collect::<Vec<_>>();
        dots.push(DrawItem::new(
            [0., 0., 100., 100.],
            Content::Solid([0.2, 0., 0., 0.5]),
        ));
        renderer.render_offscreen(&mut source_state, target, &dots, 0.)?;
        for (step, n) in [7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65]
            .into_iter()
            .enumerate()
        {
            for dot in &mut dots[..n] {
                dot.content = Content::Solid([0., (step % 2) as f32, 0., 1.]);
            }
            let actual = renderer.render_offscreen(&mut source_state, target, &dots, 0.)?;
            renderer.invalidate(target);
            assert!(actual == renderer.render_offscreen(&mut source_state, target, &dots, 0.)?);
        }

        // Two backing images of different ages must each see all intervening edits.
        let format = TextureFormat::Xrgb8888;
        let mut pixels = [0; 16 * 16 * 4];
        let mut image = renderer.upload_texture(16, 16, format, &pixels)?;
        let surface = |t| DrawItem {
            uv: [UV[3], UV[0], UV[1], UV[2]],
            ..DrawItem::new([-2., 1., 96., 96.], Content::Texture(t, 1.))
        };
        let reference = renderer.create_offscreen([147, 103])?;
        renderer.orient_scanout([reference, ids[0]], rotation);
        for i in 0..7 {
            let held = (i == 4).then(|| image.clone());
            // Two commits before the next draw, as when a covered surface
            // becomes visible again. Upload all three changed pixels once.
            if i == 6 {
                let start = (8 * 16 + 1) * 4;
                pixels[start..start + 4].fill(255);
                image = renderer.upload_shm(
                    16,
                    16,
                    format,
                    Some((&mut image, &[[1, 8, 2, 9]])),
                    |_, dest| Ok(dest.write_copy_of_slice(&[255; 4])),
                )?;
            }
            if i >= 2 {
                let rects = [[i, 2, i + 1, 3], [14 - i, 12, 15 - i, 13]];
                let colors = [0xFF0000FFu32.to_le_bytes(), 0xFF00FF00u32.to_le_bytes()];
                for ([x, y, ..], color) in rects.into_iter().zip(colors) {
                    let start = (y * 16 + x) as usize * 4;
                    pixels[start..start + 4].copy_from_slice(&color);
                }
                image = renderer.upload_shm(
                    16,
                    16,
                    format,
                    Some((&mut image, &rects)),
                    |areas, dest| {
                        let mut packed = Vec::with_capacity(dest.len());
                        for &[x, y, r, b] in areas {
                            for row in y..b {
                                let start = (row * 16 + x) as usize * 4;
                                packed.extend_from_slice(
                                    &pixels[start..start + (r - x) as usize * 4],
                                );
                            }
                        }
                        Ok(dest.write_copy_of_slice(&packed))
                    },
                )?;
            }
            let target = ids[i as usize % 2];
            let actual = renderer.render_offscreen(
                &mut source_state,
                target,
                &[surface(image.clone())],
                0.,
            )?;
            if i >= 2 {
                let timing = renderer.timing().expect("timing enabled");
                let edits = if i == 6 { 3 } else { 2 };
                let bytes = if held.is_some() {
                    pixels.len()
                } else {
                    edits * 4
                };
                assert_eq!(timing.upload_bytes, bytes as u64);
                assert!(timing.redraw_pixels < 96 * 96);
                assert_eq!(timing.redraw_rects, edits);
            }
            // A new composition on a third image leaves both target histories intact.
            let full = renderer.upload_texture(16, 16, format, &pixels)?;
            assert!(
                actual
                    == renderer.render_offscreen(
                        &mut Default::default(),
                        reference,
                        &[surface(full)],
                        0.
                    )?
            );
        }
        renderer.remove_offscreen(reference);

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
        renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
        layers[0].rect[0] += 1.;
        let actual = renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
        assert_eq!(
            renderer.timing().expect("timing enabled").redraw_pixels,
            6 * 5
        );
        renderer.invalidate(target);
        assert!(actual == renderer.render_offscreen(&mut source_state, target, &layers, 0.)?);

        layers[0].rect = [92., 76., 5., 5.];
        let actual = renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
        renderer.invalidate(target);
        assert!(actual == renderer.render_offscreen(&mut source_state, target, &layers, 0.)?);

        // Same geometry, wider kernel. A change outside the old 2 px footprint
        // must now refresh the second fragment, including on rotated outputs.
        let Content::Blur(_, radius) = &mut layers[1].content else {
            unreachable!()
        };
        *radius = 8;
        let wider = renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
        assert!(wider != actual);
        renderer.invalidate(target);
        assert!(wider == renderer.render_offscreen(&mut source_state, target, &layers, 0.)?);
        layers[0].rect[0] = 99.;
        renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
        layers[0].content = Content::Solid([0., 1., 0., 1.]);
        let changed = renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
        renderer.invalidate(target);
        assert!(changed == renderer.render_offscreen(&mut source_state, target, &layers, 0.)?);
        layers[0].rect[0] = 92.;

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
            renderer.render_offscreen(&mut source_state, target, &scene, 0.)?;
            scene[0].rect[0] -= 1.;
            let partial = renderer.render_offscreen(&mut source_state, target, &scene, 0.)?;
            renderer.invalidate(target);
            assert!(partial == renderer.render_offscreen(&mut source_state, target, &scene, 0.)?);
        }
        renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;

        // Only the second blur fragment overlaps the solid quad.
        for _ in 0..2 {
            layers.swap(0, 1);
            let actual = renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
            renderer.invalidate(target);
            assert!(actual == renderer.render_offscreen(&mut source_state, target, &layers, 0.)?);
        }

        // Moving the blur itself must not multiply backdrop copies per fragment.
        layers[1].content = Content::Blur([[22., 15., 10., 20.], [91., 75., 6., 8.]].into(), 2);
        let actual = renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
        assert_eq!(renderer.timing().expect("timing enabled").redraw_rects, 1);
        renderer.invalidate(target);
        assert!(actual == renderer.render_offscreen(&mut source_state, target, &layers, 0.)?);

        layers[0].rect = [30., 20., 5., 5.];
        for t in [0., 0.5, 1.] {
            layers[0].transition = Some(Transition {
                from: [5., 20., 5., 5.],
                easing: BezierSample { t, y: [0., 1.] },
            });
            let actual = renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
            if t > 0. {
                assert!(renderer.timing().expect("timing enabled").redraw_pixels < 147 * 103);
            }
            renderer.invalidate(target);
            assert!(actual == renderer.render_offscreen(&mut source_state, target, &layers, 0.)?);
        }

        let source = renderer.render_offscreen(&mut source_state, target, &layers, 0.)?;
        let areas = [[12, 17, 31, 26], [50, 12, 57, 25]];
        renderer.read_regions(
            source_state.prepare(&renderer, target, &layers, None),
            0.,
            Some(&areas),
        )?;
        let frame = readback(&mut renderer)?;
        renderer.with_readback(frame, |_, parts| {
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
    }
    Ok(())
}
