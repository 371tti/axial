//! Direct-display Vulkan compositor with one swapchain and present timeline per output.

use std::{
    error::Error,
    ffi::CStr,
    io::Cursor,
    os::fd::RawFd,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr,
};

use ash::{Device, Entry, Instance, vk};

use crate::{output::OutputInfo, render, wm::WindowManager};

struct Output {
    device: Device,
    queue: vk::Queue,
    swapchain_loader: ash::khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    images: Vec<vk::Image>,
    extent: vk::Extent2D,
    surface_loader: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    frame: FrameSync,
    source: vk::Buffer,
    source_memory: vk::DeviceMemory,
    source_capacity: u64,
    target: vk::Buffer,
    target_memory: vk::DeviceMemory,
    descriptor_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    descriptor_set: vk::DescriptorSet,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

struct FrameSync {
    image_available: vk::Semaphore,
    render_finished: vk::Semaphore,
    fence: vk::Fence,
    present_wait: ash::khr::present_wait::Device,
    present_id: u64,
    present_pending: bool,
}

struct DisplayOutput {
    info: OutputInfo,
    display: vk::DisplayKHR,
    plane: u32,
    acquired: bool,
    output: Option<Output>,
}

pub struct Vulkan {
    _entry: Entry,
    instance: Instance,
    physical_device: vk::PhysicalDevice,
    drm_path: PathBuf,
    drm_fd: RawFd,
    outputs: Vec<DisplayOutput>,
    device_name: String,
}

impl Vulkan {
    pub fn new(paths: &[PathBuf]) -> Result<Self, Box<dyn Error>> {
        let entry = unsafe { Entry::load()? };
        let app = vk::ApplicationInfo::default()
            .application_name(c"Axial")
            .api_version(vk::API_VERSION_1_1);
        let extensions = [
            ash::khr::surface::NAME.as_ptr(),
            ash::khr::display::NAME.as_ptr(),
            ash::ext::direct_mode_display::NAME.as_ptr(),
            ash::ext::acquire_drm_display::NAME.as_ptr(),
        ];
        let instance = unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default()
                    .application_info(&app)
                    .enabled_extension_names(&extensions),
                None,
            )?
        };
        let (physical_device, drm_path, device_name) = select_device(&instance, paths)?;
        log::info!(
            "selected Vulkan device {device_name} for {}",
            drm_path.display()
        );
        Ok(Self {
            _entry: entry,
            instance,
            physical_device,
            drm_path,
            drm_fd: -1,
            outputs: Vec::new(),
            device_name,
        })
    }

    pub fn drm_path(&self) -> &Path {
        &self.drm_path
    }
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    pub fn acquire_output(
        &mut self,
        drm_fd: RawFd,
        mut info: OutputInfo,
    ) -> Result<OutputInfo, Box<dyn Error>> {
        self.drm_fd = drm_fd;
        let acquire = ash::ext::acquire_drm_display::Instance::new(&self._entry, &self.instance);
        let mut display = vk::DisplayKHR::null();
        unsafe {
            (acquire.fp().get_drm_display_ext)(
                self.physical_device,
                drm_fd,
                info.connector,
                &mut display,
            )
            .result()?;
            (acquire.fp().acquire_drm_display_ext)(self.physical_device, drm_fd, display)
                .result()?;
        }
        let reserved_planes = self
            .outputs
            .iter()
            .map(|output| output.plane)
            .collect::<Vec<_>>();
        match Self::create_output(
            &self._entry,
            &self.instance,
            self.physical_device,
            display,
            &reserved_planes,
        ) {
            Ok((output, size, refresh, plane)) => {
                info.size = size;
                info.refresh = refresh;
                self.outputs.push(DisplayOutput {
                    info: info.clone(),
                    display,
                    plane,
                    acquired: true,
                    output: Some(output),
                });
                Ok(info)
            }
            Err(error) => {
                let _ =
                    release_display(&self._entry, &self.instance, self.physical_device, display);
                Err(error)
            }
        }
    }

    pub fn resume(&mut self) -> Result<Vec<OutputInfo>, Box<dyn Error>> {
        let acquire = ash::ext::acquire_drm_display::Instance::new(&self._entry, &self.instance);
        let mut modes = Vec::with_capacity(self.outputs.len());
        for index in 0..self.outputs.len() {
            let handle = self.outputs[index].display;
            let reserved_planes = self
                .outputs
                .iter()
                .enumerate()
                .filter_map(|(other_index, output)| (other_index != index).then_some(output.plane))
                .collect::<Vec<_>>();
            if let Err(error) = unsafe {
                (acquire.fp().acquire_drm_display_ext)(self.physical_device, self.drm_fd, handle)
                    .result()
            } {
                let _ = self.pause();
                return Err(error.into());
            }
            self.outputs[index].acquired = true;
            match Self::create_output(
                &self._entry,
                &self.instance,
                self.physical_device,
                handle,
                &reserved_planes,
            ) {
                Ok((output, size, refresh, plane)) => {
                    let display = &mut self.outputs[index];
                    display.info.size = size;
                    display.info.refresh = refresh;
                    display.plane = plane;
                    display.output = Some(output);
                    modes.push(display.info.clone());
                }
                Err(error) => {
                    let _ = self.pause();
                    return Err(error);
                }
            }
        }
        Ok(modes)
    }

    pub fn pause(&mut self) -> Result<(), Box<dyn Error>> {
        let mut failure = None;
        for display in &mut self.outputs {
            if let Some(output) = display.output.take() {
                if output.frame.present_pending {
                    let _ = unsafe {
                        output.frame.present_wait.wait_for_present(
                            output.swapchain,
                            output.frame.present_id,
                            u64::MAX,
                        )
                    };
                }
                unsafe {
                    destroy_output(output);
                }
            }
            if display.acquired {
                match release_display(
                    &self._entry,
                    &self.instance,
                    self.physical_device,
                    display.display,
                ) {
                    Ok(()) => display.acquired = false,
                    Err(error) => {
                        failure.get_or_insert(error);
                    }
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }

    pub fn is_active(&self) -> bool {
        !self.outputs.is_empty() && self.outputs.iter().all(|display| display.output.is_some())
    }

    pub fn draw(&mut self, wm: &WindowManager) -> Result<(), Box<dyn Error>> {
        let infos = self
            .outputs
            .iter()
            .map(|display| display.info.clone())
            .collect::<Vec<_>>();
        let mut failure = None;
        for display in &mut self.outputs {
            let output = display.output.as_mut().ok_or("DRM output is inactive")?;
            if let Err(error) = submit_frame(
                &self.instance,
                self.physical_device,
                output,
                wm,
                &display.info,
                &infos,
            ) {
                failure.get_or_insert(error);
                break;
            }
        }
        for display in &mut self.outputs {
            let Some(output) = display.output.as_mut() else {
                continue;
            };
            if !output.frame.present_pending {
                continue;
            }
            match unsafe {
                output.frame.present_wait.wait_for_present(
                    output.swapchain,
                    output.frame.present_id,
                    u64::MAX,
                )
            } {
                Ok(()) => {
                    output.frame.present_pending = false;
                    output.frame.present_id += 1;
                }
                Err(error) => {
                    failure.get_or_insert(error.into());
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }

    fn create_output(
        entry: &Entry,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        display_handle: vk::DisplayKHR,
        reserved_planes: &[u32],
    ) -> Result<(Output, (i32, i32), i32, u32), Box<dyn Error>> {
        let display = ash::khr::display::Instance::new(entry, instance);
        let max_refresh_hz = match std::env::var("AXIAL_MAX_REFRESH_HZ") {
            Ok(value) => Some(value.parse::<u32>()?),
            Err(std::env::VarError::NotPresent) => None,
            Err(error) => return Err(error.into()),
        };
        let max_refresh_millihz = match max_refresh_hz {
            Some(0) => return Err("AXIAL_MAX_REFRESH_HZ must be greater than zero".into()),
            Some(hz) => Some(
                hz.checked_mul(1000)
                    .ok_or("AXIAL_MAX_REFRESH_HZ is too large")?,
            ),
            None => None,
        };
        let mode = unsafe { display.get_display_mode_properties(physical_device, display_handle)? }
            .into_iter()
            .filter(|mode| {
                max_refresh_millihz.map_or(true, |limit| mode.parameters.refresh_rate <= limit)
            })
            .max_by_key(|mode| {
                let size = mode.parameters.visible_region;
                (
                    u64::from(size.width) * u64::from(size.height),
                    mode.parameters.refresh_rate,
                )
            })
            .ok_or("No Vulkan display mode satisfies AXIAL_MAX_REFRESH_HZ")?;
        let planes =
            unsafe { display.get_physical_device_display_plane_properties(physical_device)? };
        let plane = (0..planes.len() as u32)
            .filter(|index| !reserved_planes.contains(index))
            .filter_map(|index| {
                let supported = unsafe {
                    display
                        .get_display_plane_supported_displays(physical_device, index)
                        .ok()?
                };
                supported.contains(&display_handle).then_some((
                    index,
                    planes[index as usize].current_display == display_handle,
                    supported.len(),
                ))
            })
            .min_by_key(|(_, current_display, support_count)| (!*current_display, *support_count))
            .map(|(index, _, _)| index)
            .ok_or("No unused Vulkan display plane supports this display")?;
        let caps = unsafe {
            display.get_display_plane_capabilities(physical_device, mode.display_mode, plane)?
        };
        let alpha = [
            vk::DisplayPlaneAlphaFlagsKHR::OPAQUE,
            vk::DisplayPlaneAlphaFlagsKHR::GLOBAL,
            vk::DisplayPlaneAlphaFlagsKHR::PER_PIXEL,
        ]
        .into_iter()
        .find(|alpha| caps.supported_alpha.contains(*alpha))
        .ok_or("No display alpha mode")?;
        let surface = unsafe {
            display.create_display_plane_surface(
                &vk::DisplaySurfaceCreateInfoKHR::default()
                    .display_mode(mode.display_mode)
                    .plane_index(plane)
                    .plane_stack_index(planes[plane as usize].current_stack_index)
                    .transform(vk::SurfaceTransformFlagsKHR::IDENTITY)
                    .global_alpha(1.0)
                    .alpha_mode(alpha)
                    .image_extent(mode.parameters.visible_region),
                None,
            )?
        };
        let surface_loader = ash::khr::surface::Instance::new(entry, instance);
        let caps = unsafe {
            surface_loader.get_physical_device_surface_capabilities(physical_device, surface)?
        };
        let extent = if caps.current_extent.width == u32::MAX {
            mode.parameters.visible_region
        } else {
            caps.current_extent
        };
        let refresh_limit =
            max_refresh_hz.map_or_else(|| "unlimited".to_owned(), |hz| format!("{hz}Hz"));
        log::info!(
            "Vulkan display {:?}: mode={}x{}@{}mHz max_refresh={} plane={} stack={} extent={}x{} current_transform={:?} pre_transform={:?}",
            display_handle,
            mode.parameters.visible_region.width,
            mode.parameters.visible_region.height,
            mode.parameters.refresh_rate,
            refresh_limit,
            plane,
            planes[plane as usize].current_stack_index,
            extent.width,
            extent.height,
            caps.current_transform,
            caps.current_transform,
        );
        let format = unsafe {
            surface_loader.get_physical_device_surface_formats(physical_device, surface)?
        }
        .into_iter()
        .find(|format| {
            format.format == vk::Format::B8G8R8A8_UNORM
                || format.format == vk::Format::B8G8R8A8_SRGB
        })
        .ok_or("No BGRA display format")?;
        let family =
            unsafe { instance.get_physical_device_queue_family_properties(physical_device) }
                .iter()
                .enumerate()
                .find_map(|(index, queue)| {
                    (queue
                        .queue_flags
                        .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
                        && unsafe {
                            surface_loader
                                .get_physical_device_surface_support(
                                    physical_device,
                                    index as u32,
                                    surface,
                                )
                                .ok()
                        } == Some(true))
                    .then_some(index as u32)
                })
                .ok_or("No Vulkan graphics/compute/present queue")?;
        let mut present_id = vk::PhysicalDevicePresentIdFeaturesKHR::default().present_id(true);
        let mut present_wait =
            vk::PhysicalDevicePresentWaitFeaturesKHR::default().present_wait(true);
        let device = unsafe {
            instance.create_device(
                physical_device,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&[vk::DeviceQueueCreateInfo::default()
                        .queue_family_index(family)
                        .queue_priorities(&[1.0])])
                    .enabled_extension_names(&[
                        ash::khr::swapchain::NAME.as_ptr(),
                        ash::khr::present_id::NAME.as_ptr(),
                        ash::khr::present_wait::NAME.as_ptr(),
                        ash::ext::physical_device_drm::NAME.as_ptr(),
                    ])
                    .push_next(&mut present_id)
                    .push_next(&mut present_wait),
                None,
            )?
        };
        let queue = unsafe { device.get_device_queue(family, 0) };
        let swapchain_loader = ash::khr::swapchain::Device::new(instance, &device);
        let image_count = (caps.min_image_count + 1).min(if caps.max_image_count == 0 {
            u32::MAX
        } else {
            caps.max_image_count
        });
        let swapchain = unsafe {
            swapchain_loader.create_swapchain(
                &vk::SwapchainCreateInfoKHR::default()
                    .surface(surface)
                    .min_image_count(image_count)
                    .image_format(format.format)
                    .image_color_space(format.color_space)
                    .image_extent(extent)
                    .image_array_layers(1)
                    .image_usage(vk::ImageUsageFlags::TRANSFER_DST)
                    .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .pre_transform(caps.current_transform)
                    .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                    .present_mode(vk::PresentModeKHR::FIFO)
                    .clipped(true),
                None,
            )?
        };
        let images = unsafe { swapchain_loader.get_swapchain_images(swapchain)? };
        let (source, source_memory, source_capacity) = unsafe {
            create_buffer(
                &device,
                instance,
                physical_device,
                4096,
                vk::BufferUsageFlags::STORAGE_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )?
        };
        let target_size = u64::from(extent.width) * u64::from(extent.height) * 4;
        let (target, target_memory, _) = unsafe {
            create_buffer(
                &device,
                instance,
                physical_device,
                target_size,
                vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_SRC,
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
            )?
        };
        let descriptor_layout = unsafe {
            device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&[
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(0)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::COMPUTE),
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(1)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::COMPUTE),
                ]),
                None,
            )?
        };
        let descriptor_pool = unsafe {
            device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&[vk::DescriptorPoolSize::default()
                        .ty(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(2)]),
                None,
            )?
        };
        let descriptor_set = unsafe {
            device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(descriptor_pool)
                    .set_layouts(&[descriptor_layout]),
            )?[0]
        };
        let pipeline_layout = unsafe {
            device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&[descriptor_layout]),
                None,
            )?
        };
        let code = ash::util::read_spv(&mut Cursor::new(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/composite.spv"
        ))))?;
        let shader = unsafe {
            device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?
        };
        let pipeline = unsafe {
            device
                .create_compute_pipelines(
                    vk::PipelineCache::null(),
                    &[vk::ComputePipelineCreateInfo::default()
                        .stage(
                            vk::PipelineShaderStageCreateInfo::default()
                                .stage(vk::ShaderStageFlags::COMPUTE)
                                .module(shader)
                                .name(c"main"),
                        )
                        .layout(pipeline_layout)],
                    None,
                )
                .map_err(|(_, error)| error)?[0]
        };
        unsafe {
            device.destroy_shader_module(shader, None);
        }
        let command_pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                    .queue_family_index(family),
                None,
            )?
        };
        let command_buffer = unsafe {
            device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0]
        };
        let image_available =
            unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)? };
        let render_finished =
            unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)? };
        let fence = unsafe {
            device.create_fence(
                &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                None,
            )?
        };
        let present_wait = ash::khr::present_wait::Device::new(instance, &device);
        let mut output = Output {
            device,
            queue,
            swapchain_loader,
            swapchain,
            images,
            extent,
            surface_loader,
            surface,
            command_pool,
            command_buffer,
            frame: FrameSync {
                image_available,
                render_finished,
                fence,
                present_wait,
                present_id: 1,
                present_pending: false,
            },
            source,
            source_memory,
            source_capacity,
            target,
            target_memory,
            descriptor_layout,
            descriptor_pool,
            descriptor_set,
            pipeline_layout,
            pipeline,
        };
        unsafe {
            update_descriptors(&mut output);
        }
        Ok((
            output,
            (extent.width as i32, extent.height as i32),
            mode.parameters.refresh_rate as i32,
            plane,
        ))
    }
}

impl Drop for Vulkan {
    fn drop(&mut self) {
        let _ = self.pause();
        unsafe {
            self.instance.destroy_instance(None);
        }
    }
}

fn release_display(
    entry: &Entry,
    instance: &Instance,
    physical_device: vk::PhysicalDevice,
    display: vk::DisplayKHR,
) -> Result<(), Box<dyn Error>> {
    let direct = ash::ext::direct_mode_display::Instance::new(entry, instance);
    unsafe {
        (direct.fp().release_display_ext)(physical_device, display).result()?;
    }
    Ok(())
}

fn submit_frame(
    instance: &Instance,
    physical_device: vk::PhysicalDevice,
    output: &mut Output,
    wm: &WindowManager,
    info: &OutputInfo,
    infos: &[OutputInfo],
) -> Result<(), Box<dyn Error>> {
    let scene = render::scene(wm, info, infos, output.extent.width, output.extent.height);
    let bytes = (scene.len() * std::mem::size_of::<u32>()) as u64;
    unsafe {
        output
            .device
            .wait_for_fences(&[output.frame.fence], true, u64::MAX)?;
        if bytes > output.source_capacity {
            output.device.destroy_buffer(output.source, None);
            output.device.free_memory(output.source_memory, None);
            let (buffer, memory, capacity) = create_buffer(
                &output.device,
                instance,
                physical_device,
                bytes.next_power_of_two(),
                vk::BufferUsageFlags::STORAGE_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )?;
            output.source = buffer;
            output.source_memory = memory;
            output.source_capacity = capacity;
            update_descriptors(output);
        }
        let mapped = output.device.map_memory(
            output.source_memory,
            0,
            bytes,
            vk::MemoryMapFlags::empty(),
        )?;
        ptr::copy_nonoverlapping(scene.as_ptr() as *const u8, mapped.cast(), bytes as usize);
        output.device.unmap_memory(output.source_memory);
        let (image_index, _) = output.swapchain_loader.acquire_next_image(
            output.swapchain,
            u64::MAX,
            output.frame.image_available,
            vk::Fence::null(),
        )?;
        output
            .device
            .reset_command_buffer(output.command_buffer, vk::CommandBufferResetFlags::empty())?;
        output.device.begin_command_buffer(
            output.command_buffer,
            &vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )?;
        output.device.cmd_bind_pipeline(
            output.command_buffer,
            vk::PipelineBindPoint::COMPUTE,
            output.pipeline,
        );
        output.device.cmd_bind_descriptor_sets(
            output.command_buffer,
            vk::PipelineBindPoint::COMPUTE,
            output.pipeline_layout,
            0,
            &[output.descriptor_set],
            &[],
        );
        output.device.cmd_pipeline_barrier(
            output.command_buffer,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::COMPUTE_SHADER,
            vk::DependencyFlags::empty(),
            &[],
            &[vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_READ)
                .dst_access_mask(vk::AccessFlags::SHADER_WRITE)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .buffer(output.target)
                .offset(0)
                .size(vk::WHOLE_SIZE)],
            &[],
        );
        output.device.cmd_dispatch(
            output.command_buffer,
            output.extent.width.div_ceil(8),
            output.extent.height.div_ceil(8),
            1,
        );
        output.device.cmd_pipeline_barrier(
            output.command_buffer,
            vk::PipelineStageFlags::COMPUTE_SHADER,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .buffer(output.target)
                .offset(0)
                .size(vk::WHOLE_SIZE)],
            &[],
        );
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .base_mip_level(0)
            .level_count(1)
            .base_array_layer(0)
            .layer_count(1);
        let image = output.images[image_index as usize];
        output.device.cmd_pipeline_barrier(
            output.command_buffer,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::empty())
                .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(image)
                .subresource_range(range)],
        );
        output.device.cmd_copy_buffer_to_image(
            output.command_buffer,
            output.target,
            image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .mip_level(0)
                        .base_array_layer(0)
                        .layer_count(1),
                )
                .image_extent(output.extent.into())],
        );
        output.device.cmd_pipeline_barrier(
            output.command_buffer,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::BOTTOM_OF_PIPE,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::empty())
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(image)
                .subresource_range(range)],
        );
        output.device.end_command_buffer(output.command_buffer)?;
        output.device.reset_fences(&[output.frame.fence])?;
        output.device.queue_submit(
            output.queue,
            &[vk::SubmitInfo::default()
                .wait_semaphores(&[output.frame.image_available])
                .wait_dst_stage_mask(&[vk::PipelineStageFlags::TRANSFER])
                .command_buffers(&[output.command_buffer])
                .signal_semaphores(&[output.frame.render_finished])],
            output.frame.fence,
        )?;
        let ids = [output.frame.present_id];
        let wait = [output.frame.render_finished];
        let swapchains = [output.swapchain];
        let indices = [image_index];
        let mut present_id = vk::PresentIdKHR::default().present_ids(&ids);
        let present = vk::PresentInfoKHR::default()
            .wait_semaphores(&wait)
            .swapchains(&swapchains)
            .image_indices(&indices)
            .push_next(&mut present_id);
        output
            .swapchain_loader
            .queue_present(output.queue, &present)?;
        output.frame.present_pending = true;
    }
    Ok(())
}

unsafe fn create_buffer(
    device: &Device,
    instance: &Instance,
    physical: vk::PhysicalDevice,
    size: u64,
    usage: vk::BufferUsageFlags,
    properties: vk::MemoryPropertyFlags,
) -> Result<(vk::Buffer, vk::DeviceMemory, u64), Box<dyn Error>> {
    let buffer = unsafe {
        device.create_buffer(
            &vk::BufferCreateInfo::default()
                .size(size)
                .usage(usage)
                .sharing_mode(vk::SharingMode::EXCLUSIVE),
            None,
        )?
    };
    let requirements = unsafe { device.get_buffer_memory_requirements(buffer) };
    let memory = unsafe { instance.get_physical_device_memory_properties(physical) };
    let index = (0..memory.memory_type_count)
        .find(|index| {
            requirements.memory_type_bits & (1 << index) != 0
                && memory.memory_types[*index as usize]
                    .property_flags
                    .contains(properties)
        })
        .ok_or("No Vulkan buffer memory type")?;
    let allocation = unsafe {
        device.allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(index),
            None,
        )?
    };
    unsafe {
        device.bind_buffer_memory(buffer, allocation, 0)?;
    }
    Ok((buffer, allocation, size))
}

unsafe fn update_descriptors(output: &mut Output) {
    let source = [vk::DescriptorBufferInfo::default()
        .buffer(output.source)
        .offset(0)
        .range(output.source_capacity)];
    let target = [vk::DescriptorBufferInfo::default()
        .buffer(output.target)
        .offset(0)
        .range(vk::WHOLE_SIZE)];
    unsafe {
        output.device.update_descriptor_sets(
            &[
                vk::WriteDescriptorSet::default()
                    .dst_set(output.descriptor_set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&source),
                vk::WriteDescriptorSet::default()
                    .dst_set(output.descriptor_set)
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&target),
            ],
            &[],
        );
    }
}

unsafe fn destroy_output(output: Output) {
    unsafe {
        let _ = output.device.device_wait_idle();
        output.device.destroy_pipeline(output.pipeline, None);
        output
            .device
            .destroy_pipeline_layout(output.pipeline_layout, None);
        output
            .device
            .destroy_descriptor_pool(output.descriptor_pool, None);
        output
            .device
            .destroy_descriptor_set_layout(output.descriptor_layout, None);
        output.device.destroy_buffer(output.target, None);
        output.device.free_memory(output.target_memory, None);
        output.device.destroy_buffer(output.source, None);
        output.device.free_memory(output.source_memory, None);
        output
            .device
            .destroy_semaphore(output.frame.render_finished, None);
        output
            .device
            .destroy_semaphore(output.frame.image_available, None);
        output.device.destroy_fence(output.frame.fence, None);
        output
            .device
            .destroy_command_pool(output.command_pool, None);
        output
            .swapchain_loader
            .destroy_swapchain(output.swapchain, None);
        output.surface_loader.destroy_surface(output.surface, None);
        output.device.destroy_device(None);
    }
}

fn select_device(
    instance: &Instance,
    paths: &[PathBuf],
) -> Result<(vk::PhysicalDevice, PathBuf, String), Box<dyn Error>> {
    unsafe { instance.enumerate_physical_devices()? }
        .into_iter()
        .filter_map(|device| {
            let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
            let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut drm);
            unsafe {
                instance.get_physical_device_properties2(device, &mut properties);
            }
            let name = unsafe { CStr::from_ptr(properties.properties.device_name.as_ptr()) }
                .to_string_lossy()
                .into_owned();
            let device_type = properties.properties.device_type;
            if drm.has_primary == vk::FALSE {
                return None;
            }
            let extensions =
                unsafe { instance.enumerate_device_extension_properties(device) }.ok()?;
            let supports = |name: &CStr| {
                extensions.iter().any(|extension| {
                    extension
                        .extension_name_as_c_str()
                        .is_ok_and(|found| found == name)
                })
            };
            if !supports(ash::khr::present_id::NAME) || !supports(ash::khr::present_wait::NAME) {
                return None;
            }
            let mut id = vk::PhysicalDevicePresentIdFeaturesKHR::default();
            let mut wait = vk::PhysicalDevicePresentWaitFeaturesKHR::default();
            let mut features = vk::PhysicalDeviceFeatures2::default()
                .push_next(&mut id)
                .push_next(&mut wait);
            unsafe {
                instance.get_physical_device_features2(device, &mut features);
            }
            if id.present_id == vk::FALSE || wait.present_wait == vk::FALSE {
                return None;
            }
            let path = paths.iter().find_map(|path| {
                let device_id = std::fs::metadata(path).ok()?.rdev();
                (libc::major(device_id) as i64 == drm.primary_major
                    && libc::minor(device_id) as i64 == drm.primary_minor)
                    .then_some(path)
            })?;
            let discrete = device_type == vk::PhysicalDeviceType::DISCRETE_GPU;
            Some((device, path.clone(), name, discrete))
        })
        .max_by_key(|(_, _, _, discrete)| *discrete)
        .map(|(device, path, name, _)| (device, path, name))
        .ok_or_else(|| "No Vulkan GPU matches a DRM card on this seat".into())
}
