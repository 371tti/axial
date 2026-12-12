use std::{error::Error, thread, time::Duration};

use axial_renderer::{Content, DrawItem, RenderTargetId, Renderer, ShaderId, TextureFormat};

fn main() -> Result<(), Box<dyn Error>> {
    let mut renderer = Renderer::new(640, 480)?;
    let texture = renderer.upload_texture(
        2,
        2,
        TextureFormat::Xrgb8888,
        &[
            0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255,
        ],
    )?;
    renderer.render(
        RenderTargetId::FIRST,
        &[
            DrawItem {
                rect: [40.0, 40.0, 560.0, 400.0],
                uv: [[0.0, 0.0]; 4],
                content: Content::Solid([0.04, 0.12, 0.2, 1.0]),
                shader: ShaderId::DEFAULT,
                parameters: [0.0; 4],
            },
            DrawItem {
                rect: [120.0, 100.0, 400.0, 280.0],
                uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                content: Content::Texture(texture),
                shader: ShaderId::DEFAULT,
                parameters: [0.0; 4],
            },
        ],
        0.0,
    )?;
    while renderer.poll_completion()?.is_none() {
        thread::sleep(Duration::from_millis(1));
    }
    println!("offscreen rectangle submission completed");
    Ok(())
}
