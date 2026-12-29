//! A recording owns its descriptor sets, never a client's buffer lease.
//! The renderer admits a single job. A slot is writable again only after
//! cancellation or fence completion, even when another slot is selected.
use super::{Content, Draw, RenderTarget, Renderer, Result};
use crate::{Image, Rotation, ShaderId};
use ash::vk;
use smallvec::SmallVec;
use std::{
    rc::{Rc, Weak},
    slice,
};

// One scratch recording for transfers and large scenes. Keep enough small
// recordings for rotating client and output buffers without an unbounded map.
const SLOTS: usize = 8;
const MAX_DRAWS: usize = 8;
pub(crate) const BUFFER_COUNT: u32 = 1 + SLOTS as u32;
pub(crate) const EXTRA_SETS: u32 = (SLOTS * MAX_DRAWS) as u32;

// Handles can be recycled. Weak keeps the allocation identity unique without
// keeping the Vulkan image alive or making a SHM Texture shared.
struct ImageId(Weak<Image>);

impl PartialEq for ImageId {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}

#[derive(PartialEq)]
struct Quad {
    texture: Option<ImageId>,
    shader: ShaderId,
    constants: [u8; 128],
}

#[derive(PartialEq)]
pub(super) struct Key {
    target: ImageId,
    layout: vk::ImageLayout,
    rotation: Rotation,
    area: [u32; 4],
    shader_epoch: u64,
    timestamps: bool,
    quads: SmallVec<[Quad; 2]>,
}

impl Renderer {
    // One scissor and no transfers or blur: each surviving draw emits one
    // quad. Image identity fixes the views, extent and ownership barriers.
    pub(super) fn replay_key(
        &self,
        target: &RenderTarget,
        draws: &[Draw<'_>],
        areas: &[[u32; 4]],
        time: f32,
    ) -> Option<Key> {
        let &[area] = areas else { return None };
        if draws.len() > MAX_DRAWS || target.layout == vk::ImageLayout::UNDEFINED {
            return None;
        }
        let quads = draws
            .iter()
            .map(|draw| {
                let shader = draw.item.shader;
                Quad {
                    texture: match &draw.item.content {
                        Content::Texture(t, _) => Some(ImageId(Rc::downgrade(&t.image))),
                        _ => None,
                    },
                    shader,
                    constants: *draw
                        .constants(target, time, self.pipelines[shader.index()].uses_time)
                        .bytes(),
                }
            })
            .collect();
        Some(Key {
            target: ImageId(Rc::downgrade(&target.image)),
            layout: target.layout,
            rotation: target.rotation,
            area,
            timestamps: self.active_timestamps().is_some(),
            shader_epoch: self.shader_epoch,
            quads,
        })
    }
}

#[derive(Default)]
pub(super) struct Recording {
    pub(super) buffer: vk::CommandBuffer,
    pub(super) key: Option<Key>,
    sets: Vec<vk::DescriptorSet>,
}

#[derive(Default)]
pub(crate) struct Recordings {
    slots: Vec<Recording>,
    active: usize,
    next: usize,
}

impl Recordings {
    pub(crate) fn new(buffers: Vec<vk::CommandBuffer>) -> Self {
        Self {
            slots: buffers
                .into_iter()
                .map(|buffer| Recording {
                    buffer,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    pub(super) fn select(&mut self, key: Option<&Key>) -> bool {
        self.active = 0;
        if let Some(key) = key {
            if let Some(index) = self
                .slots
                .iter()
                .position(|slot| slot.key.as_ref() == Some(key))
            {
                self.active = index;
                return true;
            }
            self.active = 1 + self.next;
            self.next = (self.next + 1) % SLOTS;
        }
        // Reset, descriptor changes or a failed recording invalidate the old key.
        self.current().key = None;
        false
    }

    pub(super) fn current(&mut self) -> &mut Recording {
        &mut self.slots[self.active]
    }

    pub(super) fn buffer(&self) -> vk::CommandBuffer {
        self.slots[self.active].buffer
    }

    pub(super) fn sets(&self) -> &[vk::DescriptorSet] {
        &self.slots[self.active].sets
    }
}

impl Recording {
    pub(super) fn bind_images(
        &mut self,
        device: &ash::Device,
        pool: vk::DescriptorPool,
        layout: vk::DescriptorSetLayout,
        views: &[vk::DescriptorImageInfo],
    ) -> Result<()> {
        if views.is_empty() {
            return Ok(());
        }
        if views.len() > self.sets.len() {
            let layouts = vec![layout; views.len() - self.sets.len()];
            self.sets.extend(unsafe {
                device.allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(pool)
                        .set_layouts(&layouts),
                )?
            });
        }
        let writes: SmallVec<[_; 4]> = self
            .sets
            .iter()
            .zip(views)
            .map(|(&set, image)| {
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .image_info(slice::from_ref(image))
            })
            .collect();
        unsafe { device.update_descriptor_sets(&writes, &[]) };
        Ok(())
    }
}
