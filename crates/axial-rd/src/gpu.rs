use anyhow::{Context, Result, bail};
use ash::vk::{Handle, TaggedStructure};
use ash::{Entry, ext, khr, vk};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use std::{ffi::CStr, ops::Deref};

type Window = (RawDisplayHandle, RawWindowHandle);

#[derive(Clone, Copy)]
pub enum Mode {
    Encode(Option<(i64, i64)>),
    Decode(Option<Window>),
    Probe,
}

pub fn image_2d<'a>(size: vk::Extent2D, format: vk::Format) -> vk::ImageCreateInfo<'a> {
    vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(format)
        .extent(vk::Extent3D {
            width: size.width,
            height: size.height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
}

pub struct Instance {
    pub _entry: Entry,
    pub api: ash::Instance,
    pub wsi: khr::surface::Instance,
    pub surface: vk::SurfaceKHR,
}
impl Instance {
    fn new(window: Option<Window>) -> Result<Self> {
        let entry = unsafe { Entry::load()? };
        let extensions = match window {
            Some((d, _)) => ash_window::enumerate_required_extensions(d)?,
            None => &[],
        };
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
        let api = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default()
                    .application_info(&app)
                    .enabled_extension_names(extensions),
                None,
            )?
        };
        let wsi = khr::surface::Instance::load(&entry, &api);
        let mut instance = Self {
            _entry: entry,
            api,
            wsi,
            surface: vk::SurfaceKHR::null(),
        };
        if let Some((d, w)) = window {
            instance.surface = unsafe {
                ash_window::SurfaceFactory::new(&instance._entry, &instance.api, d)?
                    .create_surface(w, None)?
            };
        }
        Ok(instance)
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            if !self.surface.is_null() {
                self.wsi.destroy_surface(self.surface, None);
            }
            self.api.destroy_instance(None);
        }
    }
}

#[derive(Clone, Copy)]
pub struct Queue {
    pub family: u32,
    pub handle: vk::Queue,
    pub pool: vk::CommandPool,
    pub cmd: vk::CommandBuffer,
}
pub struct Gpu {
    pub instance: Instance,
    pub physical: vk::PhysicalDevice,
    device: ash::Device,
    pub video: khr::video_queue::Device,
    pub work: Queue,
    pub codec: Queue,
    pub fence: vk::Fence,
    pub handoff: vk::Semaphore,
    // All resources below share the lifetime of the video session.
    pub session: vk::VideoSessionKHR,
    pub params: vk::VideoSessionParametersKHR,
    pub query: vk::QueryPool,
    pub pipeline: vk::Pipeline,
    pub probe_pipeline: vk::Pipeline,
    pub layout: vk::PipelineLayout,
    pub descriptors: vk::DescriptorPool,
    pub bindings: vk::DescriptorSetLayout,
    pub set: vk::DescriptorSet,
    views: Vec<vk::ImageView>,
    images: Vec<vk::Image>,
    buffers: Vec<vk::Buffer>,
    pub allocations: Vec<vk::DeviceMemory>,
}
impl Deref for Gpu {
    type Target = ash::Device;
    fn deref(&self) -> &Self::Target {
        &self.device
    }
}

impl Gpu {
    pub fn new(mode: Mode) -> Result<Self> {
        let (encode, window, drm) = match mode {
            Mode::Encode(node) => (true, None, node),
            Mode::Decode(window) => (false, window, None),
            Mode::Probe => (false, None, None),
        };
        let instance = Instance::new(window)?;
        let api = &instance.api;
        let mut extensions = vec![khr::video_queue::NAME];
        let op = if encode {
            extensions.extend([
                khr::video_encode_queue::NAME,
                khr::video_encode_av1::NAME,
                ext::physical_device_drm::NAME,
                khr::external_memory_fd::NAME,
                ext::external_memory_dma_buf::NAME,
                ext::image_drm_format_modifier::NAME,
                ext::queue_family_foreign::NAME,
            ]);
            vk::VideoCodecOperationFlagsKHR::ENCODE_AV1
        } else {
            extensions.extend([khr::video_decode_queue::NAME, khr::video_decode_av1::NAME]);
            vk::VideoCodecOperationFlagsKHR::DECODE_AV1
        };
        if window.is_some() {
            extensions.push(khr::swapchain::NAME);
        }
        for physical in unsafe { api.enumerate_physical_devices()? } {
            let available = unsafe { api.enumerate_device_extension_properties(physical)? };
            if extensions.iter().any(|&name| {
                !available
                    .iter()
                    .any(|e| unsafe { CStr::from_ptr(e.extension_name.as_ptr()) } == name)
            }) {
                continue;
            }
            let mut props = vk::PhysicalDeviceDrmPropertiesEXT::default();
            let mut basic = vk::PhysicalDeviceProperties2::default();
            if encode {
                basic = basic.push(&mut props);
            }
            unsafe {
                api.get_physical_device_properties2(physical, &mut basic);
            }
            if basic.properties.api_version < vk::API_VERSION_1_3 {
                continue;
            }
            if let Some(node) = drm
                && (props.has_render == 0 || node != (props.render_major, props.render_minor))
            {
                continue;
            }
            let mut features = vk::PhysicalDeviceVulkan13Features::default();
            let mut av1 = vk::PhysicalDeviceVideoEncodeAV1FeaturesKHR::default();
            let mut supported = vk::PhysicalDeviceFeatures2::default().push(&mut features);
            if encode {
                supported = supported.push(&mut av1);
            }
            unsafe {
                api.get_physical_device_features2(physical, &mut supported);
            }
            if features.synchronization2 == 0 || encode && av1.video_encode_av1 == 0 {
                continue;
            }
            let count = unsafe { api.get_physical_device_queue_family_properties2_len(physical) };
            let mut ops = vec![vk::QueueFamilyVideoPropertiesKHR::default(); count];
            let mut families: Vec<_> = ops
                .iter_mut()
                .map(|o| vk::QueueFamilyProperties2::default().push(o))
                .collect();
            unsafe {
                api.get_physical_device_queue_family_properties2(physical, &mut families);
            }
            let mut compute = None;
            for (i, queue) in families.iter().enumerate() {
                if queue
                    .queue_family_properties
                    .queue_flags
                    .contains(vk::QueueFlags::COMPUTE | vk::QueueFlags::GRAPHICS)
                    && (window.is_none()
                        || unsafe {
                            instance.wsi.get_physical_device_surface_support(
                                physical,
                                i as u32,
                                instance.surface,
                            )?
                        })
                {
                    compute = Some(i as u32);
                    break;
                }
            }
            let (Some(work), Some(codec)) = (
                compute,
                ops.iter()
                    .position(|q| q.video_codec_operations.contains(op))
                    .map(|i| i as u32),
            ) else {
                continue;
            };
            let mut ids = vec![work, codec];
            ids.dedup();
            let queues: Vec<_> = ids
                .iter()
                .map(|&i| {
                    vk::DeviceQueueCreateInfo::default()
                        .queue_family_index(i)
                        .queue_priorities(&[1.])
                })
                .collect();
            let names: Vec<_> = extensions.iter().map(|n| n.as_ptr()).collect();
            let mut flags = vk::PhysicalDeviceVulkan13Features::default().synchronization2(true);
            let mut create = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_extension_names(&names)
                .push(&mut flags);
            if encode {
                av1 = vk::PhysicalDeviceVideoEncodeAV1FeaturesKHR::default().video_encode_av1(true);
                create = create.push(&mut av1);
            }
            let device = unsafe { api.create_device(physical, &create, None)? };
            let video = khr::video_queue::Device::load(api, &device);
            let queue = |family| Queue {
                family,
                handle: unsafe { device.get_device_queue(family, 0) },
                pool: Default::default(),
                cmd: Default::default(),
            };
            let mut gpu = Self {
                work: queue(work),
                codec: queue(codec),
                instance,
                physical,
                device,
                video,
                fence: Default::default(),
                handoff: Default::default(),
                session: Default::default(),
                params: Default::default(),
                query: Default::default(),
                pipeline: Default::default(),
                probe_pipeline: Default::default(),
                layout: Default::default(),
                descriptors: Default::default(),
                bindings: Default::default(),
                set: Default::default(),
                views: vec![],
                images: vec![],
                buffers: vec![],
                allocations: vec![],
            };
            unsafe {
                for q in [&mut gpu.work, &mut gpu.codec] {
                    q.pool = gpu.device.create_command_pool(
                        &vk::CommandPoolCreateInfo::default().queue_family_index(q.family),
                        None,
                    )?;
                    q.cmd = gpu.device.allocate_command_buffers(
                        &vk::CommandBufferAllocateInfo::default()
                            .command_pool(q.pool)
                            .command_buffer_count(1),
                    )?[0];
                }
                gpu.fence = gpu.create_fence(&Default::default(), None)?;
                gpu.handoff = gpu.create_semaphore(&Default::default(), None)?;
            }
            return Ok(gpu);
        }
        bail!(
            "no suitable Vulkan 1.3 device with synchronization2 and {}",
            if encode {
                "AV1 hardware encode + DMA-BUF import"
            } else {
                "AV1 hardware decode + presentation"
            }
        )
    }

    pub fn alloc(
        &mut self,
        req: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
        info: vk::MemoryAllocateInfo<'_>,
    ) -> Result<vk::DeviceMemory> {
        let props = unsafe {
            self.instance
                .api
                .get_physical_device_memory_properties(self.physical)
        };
        let index = (0..props.memory_type_count)
            .find(|&i| {
                req.memory_type_bits & (1 << i) != 0
                    && props.memory_types[i as usize]
                        .property_flags
                        .contains(flags)
            })
            .context("no suitable Vulkan memory type")?;
        let memory = unsafe {
            self.allocate_memory(
                &info.allocation_size(req.size).memory_type_index(index),
                None,
            )?
        };
        self.allocations.push(memory);
        Ok(memory)
    }
    pub fn buffer(
        &mut self,
        info: vk::BufferCreateInfo<'_>,
        flags: vk::MemoryPropertyFlags,
    ) -> Result<(vk::Buffer, vk::DeviceMemory)> {
        let buffer = unsafe { self.create_buffer(&info, None)? };
        self.buffers.push(buffer);
        let mem = self.alloc(
            unsafe { self.get_buffer_memory_requirements(buffer) },
            flags,
            Default::default(),
        )?;
        unsafe {
            self.bind_buffer_memory(buffer, mem, 0)?;
        }
        Ok((buffer, mem))
    }
    pub fn image(&mut self, info: &vk::ImageCreateInfo<'_>) -> Result<vk::Image> {
        let image = unsafe { self.create_image(info, None)? };
        self.images.push(image);
        Ok(image)
    }
    pub fn local_image(&mut self, info: &vk::ImageCreateInfo<'_>) -> Result<vk::Image> {
        let image = self.image(info)?;
        let mem = self.alloc(
            unsafe { self.get_image_memory_requirements(image) },
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
            Default::default(),
        )?;
        unsafe { self.bind_image_memory(image, mem, 0)? };
        Ok(image)
    }

    pub fn view(
        &mut self,
        image: vk::Image,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        aspect: vk::ImageAspectFlags,
    ) -> Result<vk::ImageView> {
        let mut flags = vk::ImageViewUsageCreateInfo::default().usage(usage);
        let info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(COLOR.aspect_mask(aspect))
            .push(&mut flags);
        let view = unsafe { self.create_image_view(&info, None)? };
        self.views.push(view);
        Ok(view)
    }
    pub fn begin(&self, q: Queue) -> Result<vk::CommandBuffer> {
        unsafe {
            self.reset_command_pool(q.pool, vk::CommandPoolResetFlags::empty())?;
            self.begin_command_buffer(
                q.cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
        }
        Ok(q.cmd)
    }
    pub fn transition(
        &self,
        cmd: vk::CommandBuffer,
        image: vk::Image,
        old: vk::ImageLayout,
        new: vk::ImageLayout,
        [from, to]: [u32; 2],
    ) {
        let b = vk::ImageMemoryBarrier2::default()
            .image(image)
            .old_layout(old)
            .new_layout(new)
            .subresource_range(COLOR)
            .src_queue_family_index(from)
            .dst_queue_family_index(to)
            .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
            .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE);
        unsafe {
            self.cmd_pipeline_barrier2(
                cmd,
                &vk::DependencyInfo::default().image_memory_barriers(&[b]),
            );
        }
    }

    pub fn work_barrier(&self, src: vk::AccessFlags2, dst: vk::AccessFlags2) {
        let stages =
            vk::PipelineStageFlags2::COMPUTE_SHADER | vk::PipelineStageFlags2::ALL_TRANSFER;
        let barrier = vk::MemoryBarrier2::default()
            .src_stage_mask(stages)
            .src_access_mask(src)
            .dst_stage_mask(stages)
            .dst_access_mask(dst);
        unsafe {
            self.cmd_pipeline_barrier2(
                self.work.cmd,
                &vk::DependencyInfo::default().memory_barriers(&[barrier]),
            );
        }
    }
    pub fn execute(
        &self,
        first: Queue,
        last: Queue,
        acquire: Option<vk::Semaphore>,
        present: Option<vk::Semaphore>,
    ) -> Result<()> {
        let sem = |s| {
            vk::SemaphoreSubmitInfo::default()
                .semaphore(s)
                .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        };
        let handoff = [sem(self.handoff)];
        let mut waits = vec![handoff[0]];
        waits.extend(acquire.map(sem));
        let signal = present.map(sem);
        let a = [vk::CommandBufferSubmitInfo::default().command_buffer(first.cmd)];
        let b = [vk::CommandBufferSubmitInfo::default().command_buffer(last.cmd)];
        unsafe {
            self.end_command_buffer(first.cmd)?;
            self.end_command_buffer(last.cmd)?;
            self.reset_fences(&[self.fence])?;
            self.queue_submit2(
                first.handle,
                &[vk::SubmitInfo2::default()
                    .command_buffer_infos(&a)
                    .signal_semaphore_infos(&handoff)],
                vk::Fence::null(),
            )?;
            self.queue_submit2(
                last.handle,
                &[vk::SubmitInfo2::default()
                    .command_buffer_infos(&b)
                    .wait_semaphore_infos(&waits)
                    .signal_semaphore_infos(signal.as_slice())],
                self.fence,
            )?;
            self.wait_for_fences(&[self.fence], true, 5_000_000_000)
                .context("video worker timeout")?;
        }
        Ok(())
    }
}
pub const KEEP_OWNER: [u32; 2] = [vk::QUEUE_FAMILY_IGNORED; 2];
const COLOR: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device_wait_idle();
            for q in [self.work, self.codec] {
                self.destroy_command_pool(q.pool, None);
            }
            self.destroy_fence(self.fence, None);
            self.destroy_semaphore(self.handoff, None);
            self.destroy_query_pool(self.query, None);
            self.destroy_pipeline(self.probe_pipeline, None);
            self.destroy_pipeline(self.pipeline, None);
            self.destroy_pipeline_layout(self.layout, None);
            self.destroy_descriptor_pool(self.descriptors, None);
            self.destroy_descriptor_set_layout(self.bindings, None);
            self.video
                .destroy_video_session_parameters(self.params, None);
            self.video.destroy_video_session(self.session, None);
            for &v in &self.views {
                self.destroy_image_view(v, None);
            }
            for &i in &self.images {
                self.destroy_image(i, None);
            }
            for &b in &self.buffers {
                self.destroy_buffer(b, None);
            }
            for &m in &self.allocations {
                self.free_memory(m, None);
            }
            self.destroy_device(None);
        }
    }
}

impl Gpu {
    // Both conversions read one or more image planes and write one packed buffer.
    pub fn conversion(
        &mut self,
        output: vk::Buffer,
        views: &[vk::ImageView],
        shader: &[u8],
    ) -> Result<()> {
        const STORAGE_BUFFER: vk::DescriptorType = vk::DescriptorType::STORAGE_BUFFER;
        const SAMPLED: vk::DescriptorType = vk::DescriptorType::SAMPLED_IMAGE;
        let binding = |i, t| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(i)
                .descriptor_type(t)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE)
        };
        let mut bindings = vec![binding(0, STORAGE_BUFFER)];
        bindings.extend((1..=views.len() as u32).map(|i| binding(i, SAMPLED)));
        let ranges = [vk::PushConstantRange::default()
            .size(16)
            .stage_flags(vk::ShaderStageFlags::COMPUTE)];
        unsafe {
            self.bindings = self.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let sets = [self.bindings];
            self.layout = self.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&sets)
                    .push_constant_ranges(&ranges),
                None,
            )?;
            let sizes = [
                vk::DescriptorPoolSize {
                    ty: STORAGE_BUFFER,
                    descriptor_count: 1,
                },
                vk::DescriptorPoolSize {
                    ty: SAMPLED,
                    descriptor_count: views.len() as u32,
                },
            ];
            self.descriptors = self.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )?;
            self.set = self.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(self.descriptors)
                    .set_layouts(&sets),
            )?[0];
            let buffer = [vk::DescriptorBufferInfo::default()
                .buffer(output)
                .range(vk::WHOLE_SIZE)];
            let write = vk::WriteDescriptorSet::default().dst_set(self.set);
            self.update_descriptor_sets(
                &[write.descriptor_type(STORAGE_BUFFER).buffer_info(&buffer)],
                &[],
            );
            self.bind_planes(views);
        }
        self.pipeline = self.compute_pipeline(shader)?;
        Ok(())
    }
    pub fn bind_planes(&self, views: &[vk::ImageView]) {
        // The previous submission has completed before the descriptor is reused.
        for (i, &view) in views.iter().enumerate() {
            let image = [vk::DescriptorImageInfo::default()
                .image_view(view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let write = vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .dst_binding(i as u32 + 1)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .image_info(&image);
            unsafe { self.update_descriptor_sets(&[write], &[]) };
        }
    }
    pub fn compute_pipeline(&self, shader: &[u8]) -> Result<vk::Pipeline> {
        unsafe {
            let words = ash::util::read_spv(&mut std::io::Cursor::new(shader))?;
            let module = self
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)?;
            let stage = vk::PipelineShaderStageCreateInfo::default()
                .module(module)
                .stage(vk::ShaderStageFlags::COMPUTE)
                .name(c"main");
            let result = self.create_compute_pipelines(
                vk::PipelineCache::null(),
                &[vk::ComputePipelineCreateInfo::default()
                    .stage(stage)
                    .layout(self.layout)],
                None,
            );
            self.destroy_shader_module(module, None);
            Ok(result.map_err(|(_, e)| e)?[0])
        }
    }
    pub fn convert(&self, size: vk::Extent2D, out: vk::Extent2D) {
        let words = [size.width, size.height, out.width, out.height].map(u32::to_ne_bytes);
        unsafe {
            let cmd = self.work.cmd;
            self.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            self.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                self.layout,
                0,
                &[self.set],
                &[],
            );
            self.cmd_push_constants(
                cmd,
                self.layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                words.as_flattened(),
            );
            self.cmd_dispatch(cmd, out.width.div_ceil(8), out.height.div_ceil(8), 1);
        }
    }
}
