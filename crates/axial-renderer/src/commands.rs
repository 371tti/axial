mod blur;

use std::{
    collections::HashMap,
    mem::size_of,
    os::fd::{AsFd, AsRawFd, FromRawFd, IntoRawFd, OwnedFd},
    rc::Rc,
    slice,
};

use super::damage::{Area, DrawMask, Region};
use ash::vk;
use smallvec::SmallVec;

use super::{
    Buffer, Content, CopyTo, DrawItem, Frame, MAX_DRAW_ITEMS, PushConstants, Readback,
    RenderTarget, Renderer, Result, Submission, Texture, TextureRef, resource::COLOR_RANGE,
};

fn image_barrier(image: vk::Image) -> vk::ImageMemoryBarrier2<'static> {
    vk::ImageMemoryBarrier2::default()
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(COLOR_RANGE)
}

fn copy_region(extent: vk::Extent3D) -> vk::BufferImageCopy {
    vk::BufferImageCopy::default()
        .image_subresource(
            vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .layer_count(1),
        )
        .image_extent(extent)
}

// Uploads and readbacks both pack disjoint BGRA rectangles without padding.
fn packed_copies(areas: impl Iterator<Item = Area>) -> SmallVec<[vk::BufferImageCopy; 1]> {
    let mut offset = 0;
    areas
        .map(|part| {
            let area = part.rect();
            let copy = copy_region(vk::Extent3D {
                width: area.extent.width,
                height: area.extent.height,
                depth: 1,
            })
            .image_offset(vk::Offset3D {
                x: area.offset.x,
                y: area.offset.y,
                z: 0,
            })
            .buffer_offset(offset);
            offset += part.pixels() * 4;
            copy
        })
        .collect()
}

struct Draw<'a> {
    item: &'a DrawItem,
    slot: usize,
    mask: DrawMask,
}

impl Renderer {
    pub(super) fn nonlocal(&self, items: &[DrawItem]) -> Option<&'static str> {
        items.iter().find_map(|item| {
            if self.pipelines.get(item.shader.0).is_none_or(|p| !p.bounded) {
                Some("shader")
            } else if item
                .transition
                .is_some_and(|t| t.easing.y.iter().any(|y| !(0.0..=1.).contains(y)))
            {
                Some("transition")
            } else {
                None
            }
        })
    }

    pub(super) fn submit(
        &mut self,
        frame: Frame<'_>,
        time: f32,
        copy: Option<CopyTo>,
    ) -> Result<u64> {
        let id = frame.id;
        let items = frame.items;
        if self.in_flight.is_some() {
            return Err("renderer has an unfinished submission".into());
        }
        if items.len() > MAX_DRAW_ITEMS || !time.is_finite() {
            return Err("invalid draw count or rendering time".into());
        }
        let target = self
            .targets
            .get(&id)
            .ok_or("render target is not enabled")?;
        let foreign =
            self.vulkan.display.is_some() && !id.is_offscreen() && target.scanout_copy.is_none();
        let target_image = Rc::clone(&target.image);
        let device = &self.vulkan.device;
        let cmd = self.command_buffer;
        let draw_calls;
        let started = frame.started;
        let nonlocal = frame.nonlocal;
        let front = frame.debug_front.map(|id| &self.targets[&id]);
        let (redraw, marks) = frame.redraw(target, front, copy.is_some());
        // Redraw is already in physical coordinates, including blur and debug marks.
        let scanout_copy = target
            .scanout_copy
            .as_ref()
            .filter(|_| !redraw.0.is_empty())
            .cloned();
        let copying = copy.is_some() || scanout_copy.is_some();
        let overlay = marks.as_deref().unwrap_or_default();
        let mut textures = Vec::new();
        let mut draws = Vec::with_capacity(items.len() + overlay.len());
        let mut slots = HashMap::new();
        let mut max_radius = 0;
        let mut aliases = Vec::new();
        for (item_index, item) in items.iter().chain(overlay).enumerate() {
            self.validate_item(item)?;
            let texture = match &item.content {
                Content::Texture(t, _) => t,
                _ => &self.white_texture,
            };
            if matches!(&copy, Some(CopyTo::Dmabuf(dst, _)) if dst.image.view == texture.image.view)
            {
                return Err("aliased DMA-BUF capture destination".into());
            }
            let mask = frame.draw_mask(item_index, item, target, &redraw);
            if mask == 0 {
                continue;
            }
            if let Content::Blur(_, radius) = item.content {
                max_radius = max_radius.max(radius);
                draws.push(Draw {
                    item,
                    slot: 0,
                    mask,
                });
                continue;
            }
            let index = slots.entry(texture.image.view).or_insert_with(|| {
                textures.push(Rc::clone(texture));
                textures.len() - 1
            });
            // Share descriptors and FOREIGN transitions, never the per-commit release.
            let first = &mut textures[*index];
            if !Rc::ptr_eq(first, texture) {
                if first.explicit_sync && !texture.explicit_sync {
                    aliases.push(std::mem::replace(first, texture.clone()));
                } else {
                    aliases.push(texture.clone());
                }
            }
            draws.push(Draw {
                item,
                slot: *index,
                mask,
            });
        }

        let scratch = blur::prepare(&mut self.backdrop, &self.vulkan, target, max_radius)?;
        let destination = match &copy {
            Some(CopyTo::Dmabuf(dst, _)) => {
                if dst.image.extent != target.image.extent || !dst.image.belongs_to(&self.vulkan) {
                    return Err("invalid DMA-BUF capture destination".into());
                }
                Some(
                    dst.dmabuf
                        .as_deref()
                        .ok_or("capture destination has no DMA-BUF")?,
                )
            }
            _ => None,
        };
        unsafe {
            device.reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())?;
            let sets = self.descriptors(&textures, &self.backdrop[..scratch])?;
            device.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            if let Some(pool) = self.timestamps {
                device.cmd_reset_query_pool(cmd, pool, 0, 2);
                device.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::TOP_OF_PIPE, pool, 0);
            }
            for texture in &textures {
                if texture.dmabuf.is_some() {
                    self.acquire_texture(texture);
                } else {
                    self.record_upload(texture);
                }
            }
            self.acquire(target, foreign);
            draw_calls = self.draw(target, &draws, sets.split_at(scratch), time, &redraw);
            if copying {
                self.prepare_copy(target);
            }
            if let Some(dst) = &scanout_copy {
                self.copy_dmabuf(
                    target,
                    dst.handle,
                    redraw.iter().map(Area::rect),
                    target.layout != vk::ImageLayout::UNDEFINED,
                );
            }
            match &copy {
                Some(CopyTo::Host(buffer, region)) => self.copy_readback(target, buffer, region),
                Some(CopyTo::Dmabuf(dst, area)) => self.copy_dmabuf(
                    target,
                    dst.image.handle,
                    area.iter().map(|a| target.rotate(a).rect()),
                    true,
                ),
                None => {}
            }
            if foreign {
                self.release(target, copying);
            }
            for texture in &textures {
                if texture.dmabuf.is_some() {
                    self.release_texture(texture);
                }
            }
            if let Some(pool) = self.timestamps {
                device.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::BOTTOM_OF_PIPE, pool, 1);
            }
            device.end_command_buffer(cmd)?;
            device.reset_fences(&[self.fence])?;
        }
        let recording = started.map(|start| start.elapsed());
        let (mut sync_semaphores, waits) = self.prepare_dmabuf_sync(&textures, destination)?;
        let command = vk::CommandBufferSubmitInfo::default().command_buffer(cmd);
        let submit = vk::SubmitInfo2::default()
            .command_buffer_infos(slice::from_ref(&command))
            .wait_semaphore_infos(&waits);
        if let Some(recording) = recording {
            let extent = target.image.extent;
            let pixels = u64::from(extent.width) * u64::from(extent.height);
            let redraw_pixels = redraw.iter().map(|r| r.pixels()).sum();
            self.timing = Some(super::SubmissionTime {
                frame_id: self.next_frame_id,
                recording,
                redraw_pixels,
                damage_rects: frame.damage_rects,
                redraw_rects: redraw.0.len(),
                draw_calls,
                full_redraw: (redraw_pixels == pixels).then(|| {
                    nonlocal.unwrap_or(if target.revision.is_none() {
                        "invalidated"
                    } else {
                        "damage"
                    })
                }),
                upload_bytes: textures.iter().map(|t| t.staged_bytes()).sum(),
                scanout_copy_bytes: scanout_copy
                    .as_ref()
                    .map_or(0, |_| redraw.byte_len() as u64),
                copy_bytes: match &copy {
                    Some(CopyTo::Host(buffer, _)) => buffer.len as u64,
                    Some(CopyTo::Dmabuf(_, areas)) => areas.byte_len() as u64,
                    None => 0,
                },
                submitted: nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC)?.into(),
            });
        }
        self.last_submit = std::time::Instant::now();
        let result = unsafe { device.queue_submit2(self.vulkan.queue, &[submit], self.fence) };
        // Device loss on submit must be treated as pending for resource lifetime.
        let frame_id = self.next_frame_id;
        if matches!(result, Ok(()) | Err(vk::Result::ERROR_DEVICE_LOST)) {
            let target = self.targets.get_mut(&id).expect("submitted target");
            target.layout = if foreign {
                vk::ImageLayout::GENERAL
            } else if copying {
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL
            } else {
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
            };
            self.next_frame_id = self.next_frame_id.wrapping_add(1);
            let readback = match copy {
                Some(CopyTo::Host(buffer, regions)) => Some(Readback {
                    buffer,
                    regions,
                    rotation: target.rotation,
                    frame_id,
                }),
                Some(CopyTo::Dmabuf(dst, _)) => {
                    textures.push(dst);
                    None
                }
                None => None,
            };
            textures.extend(aliases);
            self.in_flight = Some(Submission {
                target: id,
                revision: Some(frame.revision),
                marks,
                _image: target_image,
                _scanout_copy: scanout_copy,
                textures,
                slots,
                readback,
                sync_semaphores,
            });
        } else {
            for semaphore in sync_semaphores.drain(..) {
                unsafe { device.destroy_semaphore(semaphore, None) };
            }
        }
        result?;
        if let Some(waiter) = &mut self.waiter {
            waiter.arm()?;
        }
        Ok(frame_id)
    }

    fn validate_item(&self, item: &DrawItem) -> Result<()> {
        let valid_rect = |r: [f32; 4]| r[2] > 0. && r[3] > 0. && r.into_iter().all(f32::is_finite);
        if item.shader.0 >= self.pipelines.len()
            || !valid_rect(item.rect)
            || item
                .clip
                .is_some_and(|c| !valid_rect(c.frame) || matches!(item.content, Content::Solid(_)))
            || item
                .transition
                .is_some_and(|t| !valid_rect(t.from) || !t.easing.is_valid())
            || !item
                .uv
                .iter()
                .flatten()
                .chain(&item.parameters)
                .all(|v| v.is_finite())
        {
            return Err("invalid draw item geometry, shader or parameters".into());
        }
        let valid_color = |[r, g, b, a]: [f32; 4]| {
            (0.0..=1.0).contains(&a) && [r, g, b].into_iter().all(|c| (0.0..=a).contains(&c))
        };
        match &item.content {
            Content::Solid(color) => {
                if !valid_color(*color) {
                    return Err("solid colors must be linear premultiplied RGBA".into());
                }
                Ok(())
            }
            Content::Decoration(d) => {
                if item.transition.is_some()
                    || !valid_color(d.base)
                    || !valid_color(d.accent)
                    || !(0.0..=1.).contains(&d.progress)
                    || !(0.0..=1.).contains(&d.motion_progress)
                    || !(0.0..=1.).contains(&d.amount)
                {
                    return Err("invalid screen-space decoration".into());
                }
                Ok(())
            }
            Content::Blur(regions, radius) => {
                if !(1..=512).contains(radius)
                    || regions.is_empty()
                    || regions.iter().any(|r| !valid_rect(*r))
                {
                    return Err("invalid blur region".into());
                }
                Ok(())
            }
            Content::Texture(texture, opacity) if texture.image.belongs_to(&self.vulkan) => {
                if !(0.0..=1.0).contains(opacity) {
                    return Err("invalid surface opacity".into());
                }
                Ok(())
            }
            Content::Texture(..) => Err("texture belongs to another Vulkan device".into()),
        }
    }

    fn descriptors(
        &self,
        textures: &[TextureRef],
        scratch: &[super::Image],
    ) -> Result<Vec<vk::DescriptorSet>> {
        if textures.is_empty() && scratch.is_empty() {
            return Ok(Vec::new());
        }
        let device = &self.vulkan.device;
        let layouts = vec![self.descriptor_set_layout; textures.len() + scratch.len()];
        let sets = unsafe {
            device.reset_descriptor_pool(
                self.descriptor_pool,
                vk::DescriptorPoolResetFlags::empty(),
            )?;
            device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(self.descriptor_pool)
                    .set_layouts(&layouts),
            )?
        };
        let views: Vec<_> = scratch
            .iter()
            .chain(textures.iter().map(|t| t.image.as_ref()))
            .map(|image| {
                vk::DescriptorImageInfo::default()
                    .image_view(image.view)
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            })
            .collect();
        let writes: Vec<_> = sets
            .iter()
            .zip(&views)
            .map(|(&set, image)| {
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .image_info(slice::from_ref(image))
            })
            .collect();
        unsafe { device.update_descriptor_sets(&writes, &[]) };
        Ok(sets)
    }

    fn barrier(&self, barrier: vk::ImageMemoryBarrier2<'_>) {
        unsafe {
            self.vulkan.device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default().image_memory_barriers(&[barrier]),
            );
        }
    }

    fn acquire(&self, target: &RenderTarget, foreign: bool) {
        // New images have no external owner. Reuse after a completed KMS flip requires
        // acquiring back from the foreign display engine before reusing its contents.
        let mut barrier = image_barrier(target.image.handle)
            .old_layout(target.layout)
            .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
            .dst_access_mask(
                vk::AccessFlags2::COLOR_ATTACHMENT_READ | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
            );
        if target.layout == vk::ImageLayout::UNDEFINED {
            barrier = barrier
                .src_stage_mask(vk::PipelineStageFlags2::NONE)
                .src_access_mask(vk::AccessFlags2::NONE);
        } else if foreign {
            barrier = barrier
                .old_layout(vk::ImageLayout::GENERAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT)
                .dst_queue_family_index(self.vulkan.queue_family);
        } else {
            let (stage, access) = match target.layout {
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL => (
                    vk::PipelineStageFlags2::COPY,
                    vk::AccessFlags2::TRANSFER_READ,
                ),
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL => (
                    vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                    vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
                ),
                _ => unreachable!("renderer tracks every offscreen target layout"),
            };
            barrier = barrier.src_stage_mask(stage).src_access_mask(access);
        }
        self.barrier(barrier);
    }

    fn release(&self, target: &RenderTarget, readback: bool) {
        self.barrier(
            image_barrier(target.image.handle)
                .src_stage_mask(if readback {
                    vk::PipelineStageFlags2::COPY
                } else {
                    vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT
                })
                .src_access_mask(if readback {
                    vk::AccessFlags2::TRANSFER_READ
                } else {
                    vk::AccessFlags2::COLOR_ATTACHMENT_WRITE
                })
                .old_layout(if readback {
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL
                } else {
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
                })
                .new_layout(vk::ImageLayout::GENERAL)
                .src_queue_family_index(self.vulkan.queue_family)
                .dst_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT),
        );
    }

    fn prepare_copy(&self, target: &RenderTarget) {
        self.barrier(
            image_barrier(target.image.handle)
                .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::COPY)
                .dst_access_mask(vk::AccessFlags2::TRANSFER_READ)
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL),
        );
    }

    fn copy_image(
        &self,
        target: &RenderTarget,
        image: vk::Image,
        areas: impl Iterator<Item = vk::Rect2D>,
    ) {
        let layers = copy_region(target.image.extent).image_subresource;
        let copies: SmallVec<[_; 1]> = areas
            .map(|area| {
                let offset = vk::Offset3D {
                    x: area.offset.x,
                    y: area.offset.y,
                    z: 0,
                };
                vk::ImageCopy::default()
                    .src_subresource(layers)
                    .dst_subresource(layers)
                    .src_offset(offset)
                    .dst_offset(offset)
                    .extent(vk::Extent3D {
                        width: area.extent.width,
                        height: area.extent.height,
                        depth: 1,
                    })
            })
            .collect();
        unsafe {
            self.vulkan.device.cmd_copy_image(
                self.command_buffer,
                target.image.handle,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &copies,
            );
        }
    }

    fn snapshot(&self, target: &RenderTarget, area: vk::Rect2D) {
        let image = self.backdrop[0].handle;
        self.prepare_copy(target);
        let copy = vk::PipelineStageFlags2::COPY;
        let shader = vk::PipelineStageFlags2::FRAGMENT_SHADER;
        self.barrier(
            image_barrier(image)
                .src_stage_mask(shader)
                .dst_stage_mask(copy)
                .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL),
        );
        self.copy_image(target, image, std::iter::once(area));
        self.barrier(
            image_barrier(image)
                .src_stage_mask(copy)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(shader)
                .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
        );
        self.barrier(
            image_barrier(target.image.handle)
                .src_stage_mask(copy)
                .src_access_mask(vk::AccessFlags2::TRANSFER_READ)
                .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .dst_access_mask(
                    vk::AccessFlags2::COLOR_ATTACHMENT_READ
                        | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
                )
                .old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
        );
    }

    fn copy_dmabuf(
        &self,
        target: &RenderTarget,
        image: vk::Image,
        areas: impl Iterator<Item = vk::Rect2D>,
        acquire: bool,
    ) {
        let queue = self.vulkan.queue_family;
        let foreign = vk::QUEUE_FAMILY_FOREIGN_EXT;
        let copy = vk::PipelineStageFlags2::COPY;
        let mut barrier = image_barrier(image)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .dst_stage_mask(copy)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE);
        if acquire {
            barrier = barrier
                .src_queue_family_index(foreign)
                .dst_queue_family_index(queue)
                .old_layout(vk::ImageLayout::GENERAL);
        }
        self.barrier(barrier);
        // Raw image copy preserves the sRGB bytes in the UNORM DMA-BUF.
        self.copy_image(target, image, areas);
        self.barrier(
            image_barrier(image)
                .src_queue_family_index(queue)
                .dst_queue_family_index(foreign)
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::GENERAL)
                .src_stage_mask(copy)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE),
        );
    }

    fn copy_readback(&self, target: &RenderTarget, buffer: &Buffer, regions: &Region) {
        let copies = packed_copies(regions.iter().map(|area| target.rotate(area)));
        let release = vk::BufferMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::COPY)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(buffer.handle)
            .size(vk::WHOLE_SIZE);
        let device = &self.vulkan.device;
        unsafe {
            device.cmd_copy_image_to_buffer(
                self.command_buffer,
                target.image.handle,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                buffer.handle,
                &copies,
            );
            device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default().buffer_memory_barriers(&[release]),
            );
        }
    }

    fn draw(
        &self,
        target: &RenderTarget,
        draws: &[Draw<'_>],
        (scratch, sets): (&[vk::DescriptorSet], &[vk::DescriptorSet]),
        time: f32,
        regions: &Region,
    ) -> usize {
        let Some(first) = regions.iter().next() else {
            return 0;
        };
        let multi = regions.0.len() > 1;
        let mut draw_calls = 0;
        let device = &self.vulkan.device;
        let extent = vk::Extent2D {
            width: target.image.extent.width,
            height: target.image.extent.height,
        };
        unsafe {
            let attachment = vk::RenderingAttachmentInfo::default()
                .image_view(target.image.view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(if multi {
                    vk::AttachmentLoadOp::LOAD
                } else {
                    vk::AttachmentLoadOp::CLEAR
                })
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [0.0, 0.0, 0.0, 1.0],
                    },
                });
            let rendering = vk::RenderingInfo::default()
                .render_area(if multi {
                    vk::Rect2D::default().extent(extent)
                } else {
                    first.rect()
                })
                .layer_count(1)
                .color_attachments(std::slice::from_ref(&attachment));
            device.cmd_begin_rendering(self.command_buffer, &rendering);
            device.cmd_set_viewport(
                self.command_buffer,
                0,
                &[vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: extent.width as f32,
                    height: extent.height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }],
            );
            // One pass preserves pixels between disjoint scissors. A single
            // rectangle uses the attachment clear without loading old pixels.
            if multi {
                let clear: SmallVec<[_; DrawMask::BITS as usize]> = regions
                    .iter()
                    .map(|r| vk::ClearRect::default().rect(r.rect()).layer_count(1))
                    .collect();
                device.cmd_clear_attachments(
                    self.command_buffer,
                    &[vk::ClearAttachment::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .clear_value(attachment.clear_value)],
                    &clear,
                );
            }
            for (index, redraw) in regions.iter().enumerate() {
                let bit = 1 << index;
                let area = redraw.rect();
                device.cmd_set_scissor(self.command_buffer, 0, &[area]);
                for draw in draws.iter().filter(|draw| draw.mask & bit != 0) {
                    let item = draw.item;
                    let (kind, color) = match &item.content {
                        Content::Solid(color) => (2, *color),
                        Content::Decoration(d) => (4, d.accent),
                        Content::Texture(texture, opacity) => {
                            (texture.format as u32, [*opacity; 4])
                        }
                        Content::Blur(..) => (3, [1.; 4]),
                    };
                    let pipeline = &self.pipelines[item.shader.0];
                    let logical = target.logical_extent();
                    let mut push = PushConstants {
                        flags: kind
                            | ((target.rotation as u32) << 3)
                            | (((color[3] * 65535.).round() as u32) << 16),
                        rect: item.rect,
                        uv01: [item.uv[0][0], item.uv[0][1], item.uv[1][0], item.uv[1][1]],
                        uv23: [item.uv[2][0], item.uv[2][1], item.uv[3][0], item.uv[3][1]],
                        color,
                        viewport_time: [
                            logical.width as f32,
                            logical.height as f32,
                            if pipeline.uses_time { time } else { 0. },
                            item.transition.map_or(1., |t| t.easing.t),
                        ],
                        parameters: item.parameters,
                        from_rect: item.transition.map_or(item.rect, |t| t.from),
                        easing_y: item.transition.map_or([0.; 2], |t| t.easing.y),
                        radii: 0,
                    };
                    if let Some(clip) = item.clip {
                        // Keep the push block at 128 bytes. Textures and blur need no
                        // tint, and window outlines need no grid phase or pitch.
                        if matches!(item.content, Content::Decoration(_)) {
                            push.parameters = clip.frame;
                        } else {
                            push.color = clip.frame;
                        }
                        // Four independent 8.2 px radii. Store the whole pixels in
                        // byte order and the fractional pairs above the clip bit.
                        push.flags |= 1 << 5;
                        for (i, radius) in clip.corners.into_iter().enumerate() {
                            let quarters = (radius * 4.).round() as u32;
                            push.radii |= (quarters >> 2) << (8 * i);
                            push.flags |= (quarters & 3) << (6 + 2 * i);
                        }
                    }
                    let (handle, set) = if let Content::Blur(_, radius) = item.content {
                        let input = if pipeline.bounded {
                            let Some(input) = target.backdrop_area(item, radius, redraw) else {
                                continue;
                            };
                            input
                        } else {
                            redraw
                        };
                        device.cmd_end_rendering(self.command_buffer);
                        self.snapshot(target, input.rect());
                        let set = self.filter_backdrop(
                            input,
                            radius,
                            scratch,
                            &mut push,
                            &mut draw_calls,
                        );
                        device.cmd_set_scissor(self.command_buffer, 0, &[area]);
                        let load = attachment.load_op(vk::AttachmentLoadOp::LOAD);
                        let resume = rendering.color_attachments(slice::from_ref(&load));
                        device.cmd_begin_rendering(self.command_buffer, &resume);
                        (self.blur_pipeline, set)
                    } else {
                        (pipeline.handle, sets[draw.slot])
                    };
                    if let Content::Decoration(d) = &item.content {
                        // Guides already have their sampled screen rect. Reuse the
                        // geometry transition slots to keep the 128-byte push ABI.
                        push.from_rect = d.base;
                        push.easing_y = [d.amount, f32::from(d.active)];
                        push.viewport_time[2] = d.progress;
                        push.viewport_time[3] = d.motion_progress;
                    }
                    self.bind_draw(handle, set);
                    let rects = item.rects();
                    for &rect in rects {
                        if rects.len() > 1
                            && pipeline.bounded
                            && item.transition.is_none()
                            && !target.bounds(rect).is_some_and(|a| a.intersects(redraw))
                        {
                            continue;
                        }
                        draw_calls += 1;
                        let push = PushConstants { rect, ..push };
                        self.draw_quad(&push);
                    }
                }
            }
            device.cmd_end_rendering(self.command_buffer);
        }
        draw_calls
    }

    fn bind_draw(&self, pipeline: vk::Pipeline, set: vk::DescriptorSet) {
        let device = &self.vulkan.device;
        let cmd = self.command_buffer;
        let graphics = vk::PipelineBindPoint::GRAPHICS;
        unsafe {
            device.cmd_bind_pipeline(cmd, graphics, pipeline);
            device.cmd_bind_descriptor_sets(cmd, graphics, self.pipeline_layout, 0, &[set], &[]);
        }
    }

    fn draw_quad(&self, push: &PushConstants) {
        unsafe {
            let bytes = slice::from_raw_parts(
                (push as *const PushConstants).cast::<u8>(),
                size_of::<PushConstants>(),
            );
            let device = &self.vulkan.device;
            device.cmd_push_constants(
                self.command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                bytes,
            );
            device.cmd_draw(self.command_buffer, 6, 1, 0, 0);
        }
    }

    fn record_upload(&self, texture: &Texture) {
        let staging = texture.staging.borrow();
        let Some(super::Upload {
            buffer: staging,
            areas,
            ..
        }) = staging.as_ref()
        else {
            return;
        };
        let regions = packed_copies(areas.iter());
        let (layout, stage) =
            if regions.len() == 1 && regions[0].image_extent == texture.image.extent {
                (vk::ImageLayout::UNDEFINED, vk::PipelineStageFlags2::NONE)
            } else {
                (
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::PipelineStageFlags2::FRAGMENT_SHADER,
                )
            };
        let image_to_transfer = image_barrier(texture.image.handle)
            .src_stage_mask(stage)
            .dst_stage_mask(vk::PipelineStageFlags2::TRANSFER)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .old_layout(layout)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL);
        let buffer_to_transfer = vk::BufferMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::HOST)
            .src_access_mask(vk::AccessFlags2::HOST_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::TRANSFER)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(staging.handle)
            .offset(0)
            .size(vk::WHOLE_SIZE);
        unsafe {
            self.vulkan.device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default()
                    .image_memory_barriers(std::slice::from_ref(&image_to_transfer))
                    .buffer_memory_barriers(std::slice::from_ref(&buffer_to_transfer)),
            );
            self.vulkan.device.cmd_copy_buffer_to_image(
                self.command_buffer,
                staging.handle,
                texture.image.handle,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &regions,
            );
            let to_sample = image_barrier(texture.image.handle)
                .src_stage_mask(vk::PipelineStageFlags2::TRANSFER)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            self.vulkan.device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default()
                    .image_memory_barriers(std::slice::from_ref(&to_sample)),
            );
        }
    }

    fn acquire_texture(&self, texture: &Texture) {
        self.barrier(
            image_barrier(texture.image.handle)
                .src_stage_mask(vk::PipelineStageFlags2::NONE)
                .src_access_mask(vk::AccessFlags2::NONE)
                .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                .old_layout(vk::ImageLayout::GENERAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT)
                .dst_queue_family_index(self.vulkan.queue_family),
        );
    }

    fn release_texture(&self, texture: &Texture) {
        self.barrier(
            image_barrier(texture.image.handle)
                .src_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                .src_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                .dst_stage_mask(vk::PipelineStageFlags2::NONE)
                .dst_access_mask(vk::AccessFlags2::NONE)
                .old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .new_layout(vk::ImageLayout::GENERAL)
                .src_queue_family_index(self.vulkan.queue_family)
                .dst_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT),
        );
    }

    fn prepare_dmabuf_sync(
        &self,
        textures: &[TextureRef],
        destination: Option<&dyn AsFd>,
    ) -> Result<(Vec<vk::Semaphore>, Vec<vk::SemaphoreSubmitInfo<'static>>)> {
        if destination.is_none() && !textures.iter().any(|texture| texture.dmabuf.is_some()) {
            return Ok((Vec::new(), Vec::new()));
        }
        let device = &self.vulkan.device;
        let api = ash::khr::external_semaphore_fd::Device::new(&self.vulkan.instance.raw, device);
        let mut semaphores = Vec::new();
        let mut waits = Vec::new();
        let build = (|| -> Result<()> {
            let reads = textures
                .iter()
                .filter(|texture| !texture.explicit_sync)
                .filter_map(|texture| texture.dmabuf.as_deref().map(|fd| (fd, 1)));
            let write = destination.map(|fd| (fd, 2));
            for (fd, flags) in reads.chain(write) {
                let sync_fd = access_fence(fd.as_fd().as_raw_fd(), flags)?;
                let semaphore =
                    unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)? };
                let import = vk::ImportSemaphoreFdInfoKHR::default()
                    .semaphore(semaphore)
                    .flags(vk::SemaphoreImportFlags::TEMPORARY)
                    .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD)
                    .fd(sync_fd.as_raw_fd());
                if let Err(error) = unsafe { api.import_semaphore_fd(&import) } {
                    unsafe { device.destroy_semaphore(semaphore, None) };
                    return Err(error.into());
                }
                let _ = sync_fd.into_raw_fd();
                semaphores.push(semaphore);
                waits.push(
                    vk::SemaphoreSubmitInfo::default()
                        .semaphore(semaphore)
                        .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS),
                );
            }
            Ok(())
        })();
        match build {
            Ok(()) => Ok((semaphores, waits)),
            Err(error) => {
                for semaphore in semaphores {
                    unsafe { device.destroy_semaphore(semaphore, None) };
                }
                Err(error)
            }
        }
    }
}

#[repr(C)]
struct DmaBufSyncFile {
    flags: u32,
    fd: i32,
}

nix::ioctl_readwrite!(export_sync_file, b'b', 2, DmaBufSyncFile);

fn access_fence(dma_buf: i32, flags: u32) -> Result<OwnedFd> {
    // DMA_BUF_SYNC_READ (1) waits for writers, WRITE (2) also waits for readers.
    let mut request = DmaBufSyncFile { flags, fd: -1 };
    unsafe { export_sync_file(dma_buf, &mut request)? };
    if request.fd < 0 {
        return Err("invalid DMA-BUF sync file".into());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(request.fd) })
}
