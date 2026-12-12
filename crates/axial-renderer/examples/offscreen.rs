//! Run with VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LAYER_VALIDATE_SYNC=1.
//! No Wayland connection, DRM master or display changes are needed.

use std::{error::Error, rc::Rc};

use axial_renderer::{
    Content, DrawItem, PULSE_SHADER, RenderTargetId, Renderer, ShaderId, TextureFormat, TextureRef,
};

const UV: [[f32; 2]; 4] = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];

fn quad(texture: TextureRef, x: f32) -> DrawItem {
    DrawItem {
        rect: [x, 0., 1920., 2160.],
        uv: UV,
        content: Content::Texture(texture),
        shader: ShaderId::DEFAULT,
        parameters: [0.; 4],
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut renderer = Renderer::new(3840, 2160)?;
    let shader = renderer.register_shader(PULSE_SHADER)?;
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
            rect: [2880., 0., 960., 1080.],
            uv: UV,
            content: Content::Solid([1.; 4]),
            shader,
            parameters: [0.5, 0., 0., 0.],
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
        let pixels = renderer.render_offscreen(target, &items, frame as f32)?;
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
        items[3].parameters[0] = 1.;
        colors[0][3] = [255; 3];
    }

    // The submission must own all textures even as the scene disappears.
    renderer.render(RenderTargetId::SECOND, &items, 2.)?;
    drop(items);
    drop(renderer);
    println!("offscreen: 2 × 3840×2160 BGRA8 frames matched, including alpha, UV and draw order");
    Ok(())
}
