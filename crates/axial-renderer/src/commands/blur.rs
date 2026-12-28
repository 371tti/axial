//! All passes use output pixel coordinates, anchored at (0, 0) even for partial redraws.
use super::{Area, PushConstants, RenderTarget, Renderer, Result, image_barrier};
use crate::{COLOR_FORMAT, Image, damage::blur_scale, device::Vulkan};
use ash::vk;
use std::rc::Rc;

pub(super) fn prepare(
    images: &mut Vec<Image>,
    gpu: &Rc<Vulkan>,
    target: &RenderTarget,
    radius: u16,
) -> Result<usize> {
    if radius == 0 {
        return Ok(0);
    }
    if !target.readable {
        return Err("blur requires a transfer source render target".into());
    }
    // Ping-pong between the snapshot and one smaller scratch image at every depth.
    let count = if blur_scale(radius) == 1 { 1 } else { 2 };
    for i in 0..count {
        let extent = target.image.extent;
        let mut width = extent.width.div_ceil(1 << i);
        let mut height = extent.height.div_ceil(1 << i);
        if let Some(image) = images.get(i) {
            if width <= image.extent.width && height <= image.extent.height {
                continue;
            }
            width = width.max(image.extent.width);
            height = height.max(image.extent.height);
        }
        let image = Image::new(
            gpu,
            vk::Extent2D { width, height },
            COLOR_FORMAT,
            vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::COLOR_ATTACHMENT,
            None,
        )?;
        if i == images.len() {
            images.push(image);
        } else {
            images[i] = image;
        }
    }
    Ok(count)
}

impl Renderer {
    pub(super) fn filter_backdrop(
        &self,
        mut area: Area,
        radius: u16,
        sets: &[vk::DescriptorSet],
        push: &mut PushConstants,
        draws: &mut usize,
    ) -> vk::DescriptorSet {
        let scale = blur_scale(radius);
        let width = (f32::from(radius) + 1.) / scale as f32;
        let mut src = 0;
        if scale > 1 {
            // Reduce by four (or two for the last odd level), then convolve
            // once at the final resolution. Leave only enlargement to the quad.
            let mut remaining = scale;
            loop {
                let step = remaining.min(4);
                let [l, t, r, b] = area.0;
                let dest = Area([l / step, t / step, r.div_ceil(step), b.div_ceil(step)]);
                self.filter_pass(
                    sets[src],
                    &self.backdrop[1 - src],
                    area,
                    dest,
                    [step as f32, width, 0., 0.],
                );
                *draws += 1;
                src = 1 - src;
                area = dest;
                if step == 1 {
                    break;
                }
                remaining /= step;
            }
        }
        push.uv01 = area.0.map(|v| v as f32);
        push.parameters = [1. / scale as f32, width, 0., 0.];
        sets[src]
    }

    fn filter_pass(
        &self,
        source: vk::DescriptorSet,
        target: &Image,
        bounds: Area,
        dest: Area,
        parameters: [f32; 4],
    ) {
        let shader = vk::PipelineStageFlags2::FRAGMENT_SHADER;
        let color = vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT;
        self.barrier(
            image_barrier(target.handle)
                .src_stage_mask(shader)
                .dst_stage_mask(color)
                .dst_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
        );
        let attachment = vk::RenderingAttachmentInfo::default()
            .image_view(target.view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::DONT_CARE)
            .store_op(vk::AttachmentStoreOp::STORE);
        let rendering = vk::RenderingInfo::default()
            .render_area(super::scissor(dest))
            .layer_count(1)
            .color_attachments(std::slice::from_ref(&attachment));
        let device = &self.vulkan.device;
        let cmd = self.commands.buffer();
        unsafe {
            device.cmd_begin_rendering(cmd, &rendering);
            device.cmd_set_scissor(cmd, 0, &[super::scissor(dest)]);
            self.bind_draw(self.blur_pipeline, source);
            // Keep the output viewport. The scissor limits this unit quad to the reduced region.
            self.draw_quad(&PushConstants {
                rect: [0., 0., 1., 1.],
                viewport_time: [1., 1., 0., 1.],
                uv01: bounds.0.map(|v| v as f32),
                parameters,
                flags: 3,
                ..Default::default()
            });
            device.cmd_end_rendering(cmd);
        }
        self.barrier(
            image_barrier(target.handle)
                .src_stage_mask(color)
                .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .dst_stage_mask(shader)
                .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
        );
    }
}
