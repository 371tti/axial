use smithay::utils::Transform;

use crate::{
    output::{OutputInfo, bounds},
    wm::WindowManager,
};

pub fn scene(
    wm: &WindowManager,
    output: &OutputInfo,
    outputs: &[OutputInfo],
    width: u32,
    height: u32,
    frame_id: u64,
) -> Vec<u32> {
    let (desktop_x, desktop_y, desktop_width, desktop_height) = bounds(outputs);
    let overview = wm.overview();
    let zoom = wm.zoom * if overview { 0.22 } else { 1.0 };
    let center = (desktop_width as f32 / 2.0, desktop_height as f32 / 2.0);
    let view = if overview {
        (
            wm.viewport.0 + desktop_x as f32 + center.0 - center.0 / zoom,
            wm.viewport.1 + desktop_y as f32 + center.1 - center.1 / zoom,
        )
    } else {
        (
            wm.viewport.0 + desktop_x as f32,
            wm.viewport.1 + desktop_y as f32,
        )
    };
    let count = if wm.debug_output {
        0
    } else {
        wm.windows
            .iter()
            .filter(|window| window.image.is_some())
            .count()
    };
    let mut scene = vec![0; 18 + count * 10];
    scene[..18].copy_from_slice(&[
        width,
        height,
        count as u32,
        zoom.to_bits(),
        view.0.to_bits(),
        view.1.to_bits(),
        wm.pointer.0.round().max(0.0) as u32,
        wm.pointer.1.round().max(0.0) as u32,
        wm.grid.0 as u32,
        wm.grid.1 as u32,
        u32::from(overview),
        output.position.0 as u32,
        output.position.1 as u32,
        transform_id(output.transform),
        desktop_x as u32,
        desktop_y as u32,
        u32::from(wm.debug_output),
        frame_id as u32,
    ]);

    if !wm.debug_output {
        let mut metadata = 18;
        for (index, window) in wm.windows.iter().enumerate() {
            let Some(image) = &window.image else { continue };
            let pixels = scene.len();
            scene[metadata..metadata + 10].copy_from_slice(&[
                window.rect.x.to_bits(),
                window.rect.y.to_bits(),
                window.rect.w.to_bits(),
                window.rect.h.to_bits(),
                image.width,
                image.height,
                image.stride / 4,
                pixels as u32,
                u32::from(image.opaque),
                u32::from(wm.focused == Some(index)),
            ]);
            scene.extend(
                image
                    .pixels
                    .chunks_exact(4)
                    .map(|pixel| u32::from_ne_bytes(pixel.try_into().expect("four-byte pixel"))),
            );
            metadata += 10;
        }
    }
    scene
}

fn transform_id(transform: Transform) -> u32 {
    match transform {
        Transform::Normal => 0,
        Transform::_90 => 1,
        Transform::_180 => 2,
        Transform::_270 => 3,
        Transform::Flipped => 4,
        Transform::Flipped90 => 5,
        Transform::Flipped180 => 6,
        Transform::Flipped270 => 7,
    }
}
