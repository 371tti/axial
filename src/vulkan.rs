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

#[cfg(feature = "debug-test")]
use std::sync::{Arc, Mutex};
#[cfg(feature = "debug-test")]
use std::time::Instant;

use ash::{Device, Entry, Instance, vk};

use crate::{output::OutputInfo, render, wm::WindowManager};

struct Output {
    device: Device,
    queue: vk::Queue,
    swapchain_loader: ash::khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    images: Vec<vk::Image>,
    extent: vk::Extent2D,
    #[cfg(feature = "debug-test")]
    format: vk::Format,
    #[cfg(feature = "debug-test")]
    color_space: vk::ColorSpaceKHR,
    #[cfg(feature = "debug-test")]
    surface_current_transform: vk::SurfaceTransformFlagsKHR,
    #[cfg(feature = "debug-test")]
    swapchain_pre_transform: vk::SurfaceTransformFlagsKHR,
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
    #[cfg(feature = "debug-test")]
    readback: Option<ReadbackBuffer>,
    #[cfg(feature = "debug-test")]
    presentation_readback: Option<ReadbackBuffer>,
    #[cfg(feature = "debug-test")]
    presentation_readback_supported: bool,
    descriptor_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    descriptor_set: vk::DescriptorSet,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

#[cfg(feature = "debug-test")]
struct ReadbackBuffer {
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
}

struct FrameSync {
    image_available: vk::Semaphore,
    render_finished: vk::Semaphore,
    fence: vk::Fence,
    present_wait: ash::khr::present_wait::Device,
    present_id: u64,
    present_pending: bool,
    #[cfg(feature = "debug-test")]
    swapchain_image_index: Option<u32>,
    #[cfg(feature = "debug-test")]
    timings_ns: crate::self_test::FrameTimingsNs,
}

struct DisplayOutput {
    info: OutputInfo,
    display: vk::DisplayKHR,
    max_refresh_hz: Option<u32>,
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
    #[cfg(feature = "debug-test")]
    api_version: String,
    #[cfg(feature = "debug-test")]
    driver_version: u32,
    #[cfg(feature = "debug-test")]
    validation: Option<ValidationState>,
    #[cfg(feature = "debug-test")]
    self_test: bool,
}

#[cfg(feature = "debug-test")]
struct ValidationState {
    loader: ash::ext::debug_utils::Instance,
    messenger: vk::DebugUtilsMessengerEXT,
    messages: Arc<Mutex<Vec<(&'static str, String)>>>,
}

impl Vulkan {
    pub fn new(paths: &[PathBuf]) -> Result<Self, Box<dyn Error>> {
        #[cfg(feature = "debug-test")]
        {
            return Self::new_inner(paths, false, None);
        }
        #[cfg(not(feature = "debug-test"))]
        {
            Self::new_inner(paths)
        }
    }

    #[cfg(feature = "debug-test")]
    pub fn new_for_self_test(
        paths: &[PathBuf],
        validation_messages: crate::self_test::ValidationMessages,
    ) -> Result<Self, Box<dyn Error>> {
        Self::new_inner(paths, true, Some(validation_messages))
    }

    fn new_inner(
        paths: &[PathBuf],
        #[cfg(feature = "debug-test")] enable_validation: bool,
        #[cfg(feature = "debug-test")] validation_message_sink: Option<
            crate::self_test::ValidationMessages,
        >,
    ) -> Result<Self, Box<dyn Error>> {
        let entry = unsafe { Entry::load()? };
        let app = vk::ApplicationInfo::default()
            .application_name(c"Axial")
            .api_version(vk::API_VERSION_1_1);
        #[allow(unused_mut)]
        let mut extensions = vec![
            ash::khr::surface::NAME.as_ptr(),
            ash::khr::display::NAME.as_ptr(),
            ash::ext::direct_mode_display::NAME.as_ptr(),
            ash::ext::acquire_drm_display::NAME.as_ptr(),
        ];
        #[cfg(feature = "debug-test")]
        let mut validation = None;
        #[cfg(feature = "debug-test")]
        let mut validation_layer_names = Vec::new();
        #[cfg(feature = "debug-test")]
        let mut validation_messages = None;
        #[cfg(feature = "debug-test")]
        let mut validation_features = vk::ValidationFeaturesEXT::default()
            .enabled_validation_features(&[
                vk::ValidationFeatureEnableEXT::SYNCHRONIZATION_VALIDATION,
            ]);
        #[cfg(feature = "debug-test")]
        let mut debug_create_info = vk::DebugUtilsMessengerCreateInfoEXT::default()
            .message_severity(
                vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                    | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
            )
            .message_type(
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                    | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                    | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
            )
            .pfn_user_callback(Some(validation_callback));
        #[cfg(feature = "debug-test")]
        if enable_validation {
            let layer = c"VK_LAYER_KHRONOS_validation";
            let layers = unsafe { entry.enumerate_instance_layer_properties()? };
            if !layers
                .iter()
                .any(|property| unsafe { CStr::from_ptr(property.layer_name.as_ptr()) == layer })
            {
                return Err("VK_LAYER_KHRONOS_validation is unavailable".into());
            }
            let global_extensions = unsafe { entry.enumerate_instance_extension_properties(None)? };
            let layer_extensions =
                unsafe { entry.enumerate_instance_extension_properties(Some(layer))? };
            for (name, global, layer) in [
                (
                    ash::ext::debug_utils::NAME,
                    &global_extensions[..],
                    &layer_extensions[..],
                ),
                (
                    ash::ext::validation_features::NAME,
                    &global_extensions[..],
                    &layer_extensions[..],
                ),
            ] {
                if !global.iter().chain(layer).any(|property| unsafe {
                    CStr::from_ptr(property.extension_name.as_ptr()) == name
                }) {
                    return Err(format!("Vulkan validation layer does not expose {name:?}").into());
                }
                extensions.push(name.as_ptr());
            }
            validation_layer_names.push(layer.as_ptr());
            let messages = validation_message_sink.expect("self-test validation sink is required");
            debug_create_info =
                debug_create_info.user_data(Arc::as_ptr(&messages) as *mut std::ffi::c_void);
            validation_messages = Some(messages);
        }
        #[allow(unused_mut)]
        let mut create_info = vk::InstanceCreateInfo::default()
            .application_info(&app)
            .enabled_extension_names(&extensions);
        #[cfg(feature = "debug-test")]
        if enable_validation {
            create_info = create_info
                .enabled_layer_names(&validation_layer_names)
                .push_next(&mut validation_features)
                .push_next(&mut debug_create_info);
        }
        let instance = unsafe { entry.create_instance(&create_info, None)? };
        #[cfg(feature = "debug-test")]
        if enable_validation {
            let loader = ash::ext::debug_utils::Instance::new(&entry, &instance);
            let messenger =
                unsafe { loader.create_debug_utils_messenger(&debug_create_info, None)? };
            validation = Some(ValidationState {
                loader,
                messenger,
                messages: validation_messages.expect("validation messages initialized"),
            });
        }
        let (physical_device, drm_path, device_name) = select_device(&instance, paths)?;
        #[cfg(feature = "debug-test")]
        let properties = unsafe { instance.get_physical_device_properties(physical_device) };
        #[cfg(feature = "debug-test")]
        let api_version = format!(
            "{}.{}.{}",
            vk::api_version_major(properties.api_version),
            vk::api_version_minor(properties.api_version),
            vk::api_version_patch(properties.api_version),
        );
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
            #[cfg(feature = "debug-test")]
            api_version,
            #[cfg(feature = "debug-test")]
            driver_version: properties.driver_version,
            #[cfg(feature = "debug-test")]
            validation,
            #[cfg(feature = "debug-test")]
            self_test: enable_validation,
        })
    }

    #[cfg(feature = "debug-test")]
    pub fn take_validation_messages(&mut self) -> Vec<(&'static str, String)> {
        let Some(validation) = &self.validation else {
            return Vec::new();
        };
        std::mem::take(
            &mut *validation
                .messages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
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
        max_refresh_hz: Option<u32>,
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
            &info.name,
            max_refresh_hz,
            &reserved_planes,
            {
                #[cfg(feature = "debug-test")]
                {
                    self.self_test
                }
                #[cfg(not(feature = "debug-test"))]
                {
                    false
                }
            },
        ) {
            Ok((output, size, refresh, plane)) => {
                info.size = size;
                info.refresh = refresh;
                self.outputs.push(DisplayOutput {
                    info: info.clone(),
                    display,
                    max_refresh_hz,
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
            let output_name = self.outputs[index].info.name.clone();
            let max_refresh_hz = self.outputs[index].max_refresh_hz;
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
                &output_name,
                max_refresh_hz,
                &reserved_planes,
                {
                    #[cfg(feature = "debug-test")]
                    {
                        self.self_test
                    }
                    #[cfg(not(feature = "debug-test"))]
                    {
                        false
                    }
                },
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
        let wait_timeout = self.wait_timeout();
        for display in &mut self.outputs {
            if let Some(output) = display.output.take() {
                if output.frame.present_pending {
                    if let Err(error) = unsafe {
                        output.frame.present_wait.wait_for_present(
                            output.swapchain,
                            output.frame.present_id,
                            wait_timeout,
                        )
                    } {
                        display.output = Some(output);
                        return Err(format!(
                            "output {} present wait during pause failed: {error}",
                            display.info.name
                        )
                        .into());
                    };
                }
                if let Err(error) = unsafe {
                    output
                        .device
                        .wait_for_fences(&[output.frame.fence], true, wait_timeout)
                } {
                    display.output = Some(output);
                    return Err(format!(
                        "output {} render fence wait during pause failed: {error}",
                        display.info.name
                    )
                    .into());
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
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(())
    }

    fn wait_timeout(&self) -> u64 {
        #[cfg(feature = "debug-test")]
        if self.self_test {
            return 500_000_000;
        }
        u64::MAX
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
        let mut failure: Option<Box<dyn Error>> = None;
        let wait_timeout = self.wait_timeout();
        for display in &mut self.outputs {
            let output = display.output.as_mut().ok_or("DRM output is inactive")?;
            if let Err(error) = submit_frame(
                &self.instance,
                self.physical_device,
                output,
                wm,
                &display.info,
                &infos,
                wait_timeout,
            ) {
                failure.get_or_insert_with(|| {
                    format!(
                        "output {} frame submission failed: {error}",
                        display.info.name
                    )
                    .into()
                });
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
            #[cfg(feature = "debug-test")]
            let present_wait_started = Instant::now();
            let present_wait_result = unsafe {
                output.frame.present_wait.wait_for_present(
                    output.swapchain,
                    output.frame.present_id,
                    wait_timeout,
                )
            };
            #[cfg(feature = "debug-test")]
            {
                output.frame.timings_ns.present_wait = present_wait_started
                    .elapsed()
                    .as_nanos()
                    .min(u128::from(u64::MAX))
                    as u64;
            }
            match present_wait_result {
                Ok(()) => {
                    output.frame.present_pending = false;
                    output.frame.present_id += 1;
                }
                Err(error) => {
                    failure.get_or_insert_with(|| {
                        format!(
                            "output {} present wait for ID {} failed: {error}",
                            display.info.name, output.frame.present_id
                        )
                        .into()
                    });
                }
            }
        }
        failure.map_or(Ok(()), Err)
    }

    #[cfg(feature = "debug-test")]
    pub fn draw_self_test(
        &mut self,
        wm: &WindowManager,
    ) -> Result<Vec<crate::self_test::FrameCapture>, Box<dyn Error>> {
        for display in &mut self.outputs {
            let output = display.output.as_mut().ok_or("DRM output is inactive")?;
            if output.readback.is_none() {
                let size = u64::from(output.extent.width)
                    .checked_mul(u64::from(output.extent.height))
                    .and_then(|pixels| pixels.checked_mul(4))
                    .ok_or("Readback image extent overflows buffer size")?;
                let (buffer, memory, _) = unsafe {
                    create_buffer(
                        &output.device,
                        &self.instance,
                        self.physical_device,
                        size,
                        vk::BufferUsageFlags::TRANSFER_DST,
                        vk::MemoryPropertyFlags::HOST_VISIBLE
                            | vk::MemoryPropertyFlags::HOST_COHERENT,
                    )?
                };
                output.readback = Some(ReadbackBuffer { buffer, memory });
            }
            if output.presentation_readback_supported && output.presentation_readback.is_none() {
                let size = u64::from(output.extent.width)
                    .checked_mul(u64::from(output.extent.height))
                    .and_then(|pixels| pixels.checked_mul(4))
                    .ok_or("Presentation readback extent overflows buffer size")?;
                let (buffer, memory, _) = unsafe {
                    create_buffer(
                        &output.device,
                        &self.instance,
                        self.physical_device,
                        size,
                        vk::BufferUsageFlags::TRANSFER_DST,
                        vk::MemoryPropertyFlags::HOST_VISIBLE
                            | vk::MemoryPropertyFlags::HOST_COHERENT,
                    )?
                };
                output.presentation_readback = Some(ReadbackBuffer { buffer, memory });
            }
        }
        self.draw(wm)?;
        let wait_timeout = self.wait_timeout();
        for display in &mut self.outputs {
            let output = display.output.as_mut().ok_or("DRM output is inactive")?;
            #[cfg(feature = "debug-test")]
            let capture_fence_wait_started = Instant::now();
            let capture_fence_wait_result = unsafe {
                output
                    .device
                    .wait_for_fences(&[output.frame.fence], true, wait_timeout)
            };
            #[cfg(feature = "debug-test")]
            {
                output.frame.timings_ns.capture_fence_wait = capture_fence_wait_started
                    .elapsed()
                    .as_nanos()
                    .min(u128::from(u64::MAX))
                    as u64;
            }
            capture_fence_wait_result.map_err(|error| {
                format!(
                    "output {} self-test render fence wait failed: {error}",
                    display.info.name
                )
            })?;
        }

        let mut captures = Vec::with_capacity(self.outputs.len());
        for display in &mut self.outputs {
            let output = display.output.as_mut().ok_or("DRM output is inactive")?;
            let readback = output.readback.as_ref().expect("readback was allocated");
            let size = u64::from(output.extent.width) * u64::from(output.extent.height) * 4;
            let mut readbacks = vec![crate::self_test::ReadbackCapture {
                stage: crate::self_test::REQUIRED_READBACK_STAGE.into(),
                supported: true,
                format: "BGRA8 packed compute-target buffer".into(),
                row_stride: u64::from(output.extent.width) * 4,
                rgba: map_bgra_readback(&output.device, readback.memory, size)?,
            }];
            if output.presentation_readback_supported {
                let readback = output
                    .presentation_readback
                    .as_ref()
                    .expect("presentation readback was allocated");
                readbacks.push(crate::self_test::ReadbackCapture {
                    stage: "presentation_image_before_present".into(),
                    supported: true,
                    format: format!("{:?}", output.format),
                    row_stride: u64::from(output.extent.width) * 4,
                    rgba: map_bgra_readback(&output.device, readback.memory, size)?,
                });
            } else {
                readbacks.push(crate::self_test::ReadbackCapture {
                    stage: "presentation_image_before_present".into(),
                    supported: false,
                    format: format!("{:?}", output.format),
                    row_stride: u64::from(output.extent.width) * 4,
                    rgba: Vec::new(),
                });
            }
            captures.push(crate::self_test::FrameCapture {
                output_id: display.info.name.clone(),
                extent: [output.extent.width, output.extent.height],
                transform: display.info.transform,
                logical_extent: {
                    let (width, height) = display.info.logical_size();
                    [width as u32, height as u32]
                },
                presentation_format: format!("{:?}", output.format),
                color_space: format!("{:?}", output.color_space),
                refresh_millihz: display.info.refresh,
                gpu_name: self.device_name.clone(),
                vulkan_api_version: self.api_version.clone(),
                driver_version: self.driver_version,
                frame_id: output.frame.present_id.saturating_sub(1),
                swapchain_image_index: output
                    .frame
                    .swapchain_image_index
                    .expect("the self-test frame acquired a swapchain image"),
                swapchain_image_count: output.images.len() as u32,
                timings_ns: output.frame.timings_ns,
                surface_current_transform: format!("{:?}", output.surface_current_transform),
                swapchain_pre_transform: format!("{:?}", output.swapchain_pre_transform),
                readbacks,
            });
        }
        Ok(captures)
    }

    fn create_output(
        entry: &Entry,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        display_handle: vk::DisplayKHR,
        output_name: &str,
        max_refresh_hz: Option<u32>,
        reserved_planes: &[u32],
        request_presentation_readback: bool,
    ) -> Result<(Output, (i32, i32), i32, u32), Box<dyn Error>> {
        let display = ash::khr::display::Instance::new(entry, instance);
        let max_refresh_millihz = match max_refresh_hz {
            Some(hz) => Some(
                hz.checked_mul(1000)
                    .ok_or("output refresh limit is too large")?,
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
            .ok_or("No Vulkan display mode satisfies the selected output refresh limit")?;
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
        let surface_current_transform = caps.current_transform;
        let swapchain_pre_transform = surface_current_transform;
        let presentation_readback_supported = request_presentation_readback
            && caps
                .supported_usage_flags
                .contains(vk::ImageUsageFlags::TRANSFER_SRC);
        let mut image_usage = vk::ImageUsageFlags::TRANSFER_DST;
        if presentation_readback_supported {
            image_usage |= vk::ImageUsageFlags::TRANSFER_SRC;
        }
        let refresh_limit =
            max_refresh_hz.map_or_else(|| "unlimited".to_owned(), |hz| format!("{hz}Hz"));
        log::info!(
            "Vulkan display {:?} ({}): mode={}x{}@{}mHz max_refresh={} plane={} stack={} extent={}x{} current_transform={:?} pre_transform={:?}",
            display_handle,
            output_name,
            mode.parameters.visible_region.width,
            mode.parameters.visible_region.height,
            mode.parameters.refresh_rate,
            refresh_limit,
            plane,
            planes[plane as usize].current_stack_index,
            extent.width,
            extent.height,
            surface_current_transform,
            swapchain_pre_transform,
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
                    .image_usage(image_usage)
                    .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .pre_transform(swapchain_pre_transform)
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
            #[cfg(feature = "debug-test")]
            format: format.format,
            #[cfg(feature = "debug-test")]
            color_space: format.color_space,
            #[cfg(feature = "debug-test")]
            surface_current_transform,
            #[cfg(feature = "debug-test")]
            swapchain_pre_transform,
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
                #[cfg(feature = "debug-test")]
                swapchain_image_index: None,
                #[cfg(feature = "debug-test")]
                timings_ns: crate::self_test::FrameTimingsNs::default(),
            },
            source,
            source_memory,
            source_capacity,
            target,
            target_memory,
            #[cfg(feature = "debug-test")]
            readback: None,
            #[cfg(feature = "debug-test")]
            presentation_readback: None,
            #[cfg(feature = "debug-test")]
            presentation_readback_supported,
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
        if let Err(error) = self.pause() {
            log::error!("Vulkan resources quarantined until process exit: {error}");
            #[cfg(feature = "debug-test")]
            if let Some(validation) = self.validation.take() {
                std::mem::forget(validation);
            }
            return;
        }
        #[cfg(feature = "debug-test")]
        let validation = self.validation.take();
        unsafe {
            #[cfg(feature = "debug-test")]
            if let Some(validation) = &validation {
                validation
                    .loader
                    .destroy_debug_utils_messenger(validation.messenger, None);
            }
            self.instance.destroy_instance(None);
        }
        #[cfg(feature = "debug-test")]
        drop(validation);
    }
}

#[cfg(feature = "debug-test")]
unsafe extern "system" fn validation_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _message_types: vk::DebugUtilsMessageTypeFlagsEXT,
    callback_data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    user_data: *mut std::ffi::c_void,
) -> vk::Bool32 {
    if callback_data.is_null() || user_data.is_null() {
        return vk::FALSE;
    }
    let data = unsafe { &*callback_data };
    let message = if data.p_message.is_null() {
        "Vulkan validation message had no text".to_owned()
    } else {
        unsafe { CStr::from_ptr(data.p_message) }
            .to_string_lossy()
            .into_owned()
    };
    let level = if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        "error"
    } else {
        "warning"
    };
    let messages = unsafe { &*(user_data as *const Mutex<Vec<(&'static str, String)>>) };
    messages
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push((level, message));
    vk::FALSE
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
    wait_timeout: u64,
) -> Result<(), Box<dyn Error>> {
    #[cfg(feature = "debug-test")]
    {
        output.frame.timings_ns = crate::self_test::FrameTimingsNs::default();
    }
    let acquire_wait_stage = vk::PipelineStageFlags::TRANSFER;
    let scene = render::scene(
        wm,
        info,
        infos,
        output.extent.width,
        output.extent.height,
        output.frame.present_id,
    );
    let bytes = (scene.len() * std::mem::size_of::<u32>()) as u64;
    unsafe {
        #[cfg(feature = "debug-test")]
        let render_fence_wait_started = Instant::now();
        output
            .device
            .wait_for_fences(&[output.frame.fence], true, wait_timeout)?;
        #[cfg(feature = "debug-test")]
        {
            output.frame.timings_ns.render_fence_wait = elapsed_ns(render_fence_wait_started);
        }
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
        #[cfg(feature = "debug-test")]
        let acquire_started = Instant::now();
        let acquire_result = output.swapchain_loader.acquire_next_image(
            output.swapchain,
            wait_timeout,
            output.frame.image_available,
            vk::Fence::null(),
        );
        #[cfg(feature = "debug-test")]
        {
            output.frame.timings_ns.acquire_next_image = elapsed_ns(acquire_started);
        }
        let (image_index, _) = acquire_result?;
        #[cfg(feature = "debug-test")]
        {
            output.frame.swapchain_image_index = Some(image_index);
        }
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
        #[cfg(feature = "debug-test")]
        if let Some(readback) = &output.readback {
            let size = u64::from(output.extent.width) * u64::from(output.extent.height) * 4;
            output.device.cmd_copy_buffer(
                output.command_buffer,
                output.target,
                readback.buffer,
                &[vk::BufferCopy::default().size(size)],
            );
            output.device.cmd_pipeline_barrier(
                output.command_buffer,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[],
                &[vk::BufferMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::HOST_READ)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .buffer(readback.buffer)
                    .offset(0)
                    .size(size)],
                &[],
            );
        }
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .base_mip_level(0)
            .level_count(1)
            .base_array_layer(0)
            .layer_count(1);
        let image = output.images[image_index as usize];
        output.device.cmd_pipeline_barrier(
            output.command_buffer,
            acquire_wait_stage,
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
        #[cfg(feature = "debug-test")]
        if let Some(readback) = &output.presentation_readback {
            output.device.cmd_pipeline_barrier(
                output.command_buffer,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(image)
                    .subresource_range(range)],
            );
            output.device.cmd_copy_image_to_buffer(
                output.command_buffer,
                image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                readback.buffer,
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
                vk::PipelineStageFlags::HOST | vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[vk::BufferMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::HOST_READ)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .buffer(readback.buffer)
                    .offset(0)
                    .size(vk::WHOLE_SIZE)],
                &[vk::ImageMemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_READ)
                    .dst_access_mask(vk::AccessFlags::empty())
                    .old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                    .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(image)
                    .subresource_range(range)],
            );
        } else {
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
        }
        #[cfg(not(feature = "debug-test"))]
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
        #[cfg(feature = "debug-test")]
        let queue_submit_started = Instant::now();
        let queue_submit_result = output.device.queue_submit(
            output.queue,
            &[vk::SubmitInfo::default()
                .wait_semaphores(&[output.frame.image_available])
                .wait_dst_stage_mask(&[acquire_wait_stage])
                .command_buffers(&[output.command_buffer])
                .signal_semaphores(&[output.frame.render_finished])],
            output.frame.fence,
        );
        #[cfg(feature = "debug-test")]
        {
            output.frame.timings_ns.queue_submit = elapsed_ns(queue_submit_started);
        }
        queue_submit_result?;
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
        output.frame.present_pending = true;
        #[cfg(feature = "debug-test")]
        let queue_present_started = Instant::now();
        let queue_present_result = output
            .swapchain_loader
            .queue_present(output.queue, &present);
        #[cfg(feature = "debug-test")]
        {
            output.frame.timings_ns.queue_present = elapsed_ns(queue_present_started);
        }
        queue_present_result?;
    }
    Ok(())
}

#[cfg(feature = "debug-test")]
fn elapsed_ns(started: Instant) -> u64 {
    started.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64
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
        #[cfg(feature = "debug-test")]
        if let Some(readback) = output.readback {
            output.device.destroy_buffer(readback.buffer, None);
            output.device.free_memory(readback.memory, None);
        }
        #[cfg(feature = "debug-test")]
        if let Some(readback) = output.presentation_readback {
            output.device.destroy_buffer(readback.buffer, None);
            output.device.free_memory(readback.memory, None);
        }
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

#[cfg(feature = "debug-test")]
fn map_bgra_readback(
    device: &Device,
    memory: vk::DeviceMemory,
    size: u64,
) -> Result<Vec<u8>, Box<dyn Error>> {
    let mapped = unsafe { device.map_memory(memory, 0, size, vk::MemoryMapFlags::empty())? };
    let bgra = unsafe { std::slice::from_raw_parts(mapped.cast::<u8>(), size as usize) };
    let mut rgba = Vec::with_capacity(bgra.len());
    for pixel in bgra.chunks_exact(4) {
        rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }
    unsafe { device.unmap_memory(memory) };
    Ok(rgba)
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
