//! A window for Vulkan 1.3, as an engine would set it up.
//!
//! The Khronos validation layer can be turned on from outside, with
//! `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation`.

use std::error::Error;
use std::ffi::CStr;
use std::sync::Arc;

use ash::prelude::VkResult;
use ash::{khr, vk};
use ur_gui::draw::{Changes, DrawData, RendererCapabilities};
use ur_gui::math::Color;
use ur_gui::texture::TextureRequest;
use ur_gui::{ViewportId, ViewportOutput};
use ur_gui_ash::{RenderTarget, Renderer, RendererOptions, ViewportContext, ViewportSwapchains};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::Window;

use super::{Graphics, Next};

const FRAMES_IN_FLIGHT: usize = 2;

pub struct Vulkan {
    /// The surface must not outlive it.
    _window: Arc<Window>,
    /// The library, which must not be unloaded before the instance is gone.
    entry: ash::Entry,
    instance: ash::Instance,
    surface_api: khr::surface::Instance,
    surface: vk::SurfaceKHR,
    physical_device: vk::PhysicalDevice,
    device: ash::Device,
    queue: vk::Queue,
    /// `None` only while everything is destroyed.
    renderer: Option<Renderer>,
    /// The same.
    viewports: Option<ViewportSwapchains<Arc<Window>>>,
    frames: Vec<Frame>,
    frame: usize,

    swapchain_api: khr::swapchain::Device,
    format: vk::SurfaceFormatKHR,
    transparent: bool,
    swapchain: vk::SwapchainKHR,
    images: Vec<SwapchainImage>,
    size: [u32; 2],
    outdated: bool,
    /// Index of the acquired image, if nothing has been drawn to it yet.
    image: Option<u32>,
    /// Tells the system what is different, if it wants to know.
    has_present_regions: bool,
}

/// What the CPU needs to work on one frame while the GPU draws another.
struct Frame {
    pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    acquired: vk::Semaphore,
    done: vk::Fence,
}

struct SwapchainImage {
    image: vk::Image,
    view: vk::ImageView,
    /// Belongs to the image, because it is in use until the image is acquired again.
    drawn: vk::Semaphore,
    /// What is different by now from when it was drawn to.
    changes: Changes,
}

impl Vulkan {
    pub fn new(window: Arc<Window>, transparent: bool) -> Result<Self, Box<dyn Error>> {
        // SAFETY: everything is used as the specification of Vulkan demands. Should something
        // fail, the program ends, so nothing is cleaned up here.
        unsafe {
            let entry = ash::Entry::load()?;
            let display_handle = window.display_handle()?.as_raw();
            let mut extensions =
                ash_window::enumerate_required_extensions(display_handle)?.to_vec();
            let mut flags = vk::InstanceCreateFlags::empty();
            if cfg!(target_os = "macos") {
                // MoltenVK is only listed on demand.
                extensions.push(khr::portability_enumeration::NAME.as_ptr());
                flags |= vk::InstanceCreateFlags::ENUMERATE_PORTABILITY_KHR;
            }
            let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
            let info = vk::InstanceCreateInfo::default()
                .flags(flags)
                .application_info(&app)
                .enabled_extension_names(&extensions);
            let instance = entry.create_instance(&info, None)?;
            let window_handle = window.window_handle()?.as_raw();
            let surface =
                ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)?;
            let surface_api = khr::surface::Instance::new(&entry, &instance);

            // The first in the order of the system that works, with those that draw on the CPU
            // last.
            let mut physical_devices = instance.enumerate_physical_devices()?;
            physical_devices.sort_by_key(|&device| {
                let properties = instance.get_physical_device_properties(device);
                properties.device_type == vk::PhysicalDeviceType::CPU
            });
            let (physical_device, queue_family) = physical_devices
                .into_iter()
                .find_map(|device| {
                    let family = queue_family(&instance, &surface_api, surface, device)?;
                    Some((device, family))
                })
                .ok_or("no device with Vulkan 1.3 can draw to the window")?;

            let mut extensions = vec![khr::swapchain::NAME.as_ptr()];
            // Has to be enabled where it exists, which is with MoltenVK.
            const PORTABILITY_SUBSET: &CStr = c"VK_KHR_portability_subset";
            if has_extension(&instance, physical_device, PORTABILITY_SUBSET) {
                extensions.push(PORTABILITY_SUBSET.as_ptr());
            }
            let present_regions = khr::incremental_present::NAME;
            let has_present_regions = has_extension(&instance, physical_device, present_regions);
            if has_present_regions {
                extensions.push(present_regions.as_ptr());
            }
            let queues = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(queue_family)
                .queue_priorities(&[1.0])];
            let available = instance.get_physical_device_features(physical_device);
            let dual_source_blending = available.dual_src_blend == vk::TRUE;
            let features =
                vk::PhysicalDeviceFeatures::default().dual_src_blend(dual_source_blending);
            let mut features_1_3 =
                vk::PhysicalDeviceVulkan13Features::default().dynamic_rendering(true);
            let info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_extension_names(&extensions)
                .enabled_features(&features)
                .push_next(&mut features_1_3);
            let device = instance.create_device(physical_device, &info, None)?;

            let capabilities =
                surface_api.get_physical_device_surface_capabilities(physical_device, surface)?;
            let alpha = vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED;
            if transparent && !capabilities.supported_composite_alpha.contains(alpha) {
                return Err("the window cannot be transparent".into());
            }
            // The first format is often an sRGB one, which ur-gui does not draw to.
            let format = surface_api
                .get_physical_device_surface_formats(physical_device, surface)?
                .into_iter()
                .find(|format| {
                    let unorm = [vk::Format::B8G8R8A8_UNORM, vk::Format::R8G8B8A8_UNORM];
                    unorm.contains(&format.format)
                        && format.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
                })
                .ok_or("the window has no format without sRGB conversion")?;

            let mut options = RendererOptions::new(RenderTarget::dynamic(format.format));
            options.frames_in_flight = FRAMES_IN_FLIGHT;
            options.dual_source_blending = dual_source_blending;
            let renderer = Renderer::new(&instance, physical_device, &device, options)?;
            let queue = device.get_device_queue(queue_family, 0);
            let context = ViewportContext {
                entry: &entry,
                instance: &instance,
                physical_device,
                device: &device,
                queue,
                queue_family,
            };
            let viewports = ViewportSwapchains::new(&context, FRAMES_IN_FLIGHT)?;
            let frames = (0..FRAMES_IN_FLIGHT)
                .map(|_| Frame::new(&device, queue_family))
                .collect::<VkResult<_>>()?;
            Ok(Self {
                _window: window,
                entry,
                surface_api,
                surface,
                physical_device,
                queue,
                renderer: Some(renderer),
                viewports: Some(viewports),
                frames,
                frame: 0,
                swapchain_api: khr::swapchain::Device::new(&instance, &device),
                format,
                transparent,
                swapchain: vk::SwapchainKHR::null(),
                images: Vec::new(),
                size: [0; 2],
                outdated: true,
                image: None,
                has_present_regions,
                instance,
                device,
            })
        }
    }

    /// Returns false if the window has no size.
    unsafe fn create_swapchain(&mut self, size: [u32; 2]) -> VkResult<bool> {
        unsafe {
            let capabilities = self
                .surface_api
                .get_physical_device_surface_capabilities(self.physical_device, self.surface)?;
            let (min, max) = (capabilities.min_image_extent, capabilities.max_image_extent);
            let extent = match capabilities.current_extent {
                // The window has whatever size it is given.
                vk::Extent2D {
                    width: u32::MAX, ..
                } => vk::Extent2D {
                    width: size[0].max(min.width).min(max.width),
                    height: size[1].max(min.height).min(max.height),
                },
                extent => extent,
            };
            if extent.width == 0 || extent.height == 0 {
                return Ok(false);
            }
            let max_count = match capabilities.max_image_count {
                0 => u32::MAX,
                count => count,
            };
            let alpha = if self.transparent {
                // This is what ur-gui draws.
                vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED
            } else {
                [
                    vk::CompositeAlphaFlagsKHR::OPAQUE,
                    vk::CompositeAlphaFlagsKHR::INHERIT,
                    vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
                    vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
                ]
                .into_iter()
                .find(|&alpha| capabilities.supported_composite_alpha.contains(alpha))
                .unwrap_or(vk::CompositeAlphaFlagsKHR::OPAQUE)
            };
            let info = vk::SwapchainCreateInfoKHR::default()
                .surface(self.surface)
                .min_image_count((capabilities.min_image_count + 1).min(max_count))
                .image_format(self.format.format)
                .image_color_space(self.format.color_space)
                .image_extent(extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                .pre_transform(capabilities.current_transform)
                .composite_alpha(alpha)
                .present_mode(vk::PresentModeKHR::FIFO)
                // So that they still have the last picture when they are used again.
                .clipped(false)
                .old_swapchain(self.swapchain);
            let swapchain = self.swapchain_api.create_swapchain(&info, None)?;
            self.destroy_swapchain()?;
            self.swapchain = swapchain;
            for image in self.swapchain_api.get_swapchain_images(swapchain)? {
                let info = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(self.format.format)
                    .subresource_range(COLOR);
                self.images.push(SwapchainImage {
                    image,
                    view: self.device.create_image_view(&info, None)?,
                    drawn: self.device.create_semaphore(&Default::default(), None)?,
                    changes: Changes::EVERYTHING,
                });
            }
            self.size = [extent.width, extent.height];
            self.image = None;
            self.outdated = false;
            Ok(true)
        }
    }

    unsafe fn destroy_swapchain(&mut self) -> VkResult<()> {
        unsafe {
            self.device.device_wait_idle()?;
            for image in self.images.drain(..) {
                self.device.destroy_image_view(image.view, None);
                self.device.destroy_semaphore(image.drawn, None);
            }
            self.swapchain_api.destroy_swapchain(self.swapchain, None);
        }
        Ok(())
    }

    unsafe fn record(
        &mut self,
        background: Color,
        requests: &[TextureRequest],
        data: Option<&DrawData>,
    ) -> VkResult<()> {
        let device = &self.device;
        let renderer = self.renderer.as_mut().expect("it is not destroyed yet");
        let command_buffer = self.frames[self.frame].command_buffer;
        unsafe {
            let begin = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            device.begin_command_buffer(command_buffer, &begin)?;
            renderer.begin_frame(command_buffer, requests)?;
            let Some(data) = data else {
                return device.end_command_buffer(command_buffer);
            };
            for image in &mut self.images {
                image.changes.add(data.changes());
            }
            let image = self.image.expect("begin() comes first");
            let target = &mut self.images[image as usize];
            let changes = std::mem::take(&mut target.changes);

            let attachment_stage = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
            let attachment_layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
            let barrier = vk::ImageMemoryBarrier::default()
                .image(target.image)
                .subresource_range(COLOR);
            let before = barrier
                .old_layout(if changes.is_everything() {
                    vk::ImageLayout::UNDEFINED
                } else {
                    vk::ImageLayout::PRESENT_SRC_KHR
                })
                .new_layout(attachment_layout)
                .dst_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_READ
                        | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                );
            device.cmd_pipeline_barrier(
                command_buffer,
                // The one that waits for the image.
                attachment_stage,
                attachment_stage,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[before],
            );

            let background = [
                background.r * background.a,
                background.g * background.a,
                background.b * background.a,
                background.a,
            ];
            let attachments = [vk::RenderingAttachmentInfo::default()
                .image_view(target.view)
                .image_layout(attachment_layout)
                .load_op(if changes.is_everything() {
                    vk::AttachmentLoadOp::DONT_CARE
                } else {
                    vk::AttachmentLoadOp::LOAD
                })
                .store_op(vk::AttachmentStoreOp::STORE)];
            let rendering = vk::RenderingInfo::default()
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D::default(),
                    extent: vk::Extent2D {
                        width: self.size[0],
                        height: self.size[1],
                    },
                })
                .layer_count(1)
                .color_attachments(&attachments);
            device.cmd_begin_rendering(command_buffer, &rendering);
            renderer.render_changes(command_buffer, data, &changes, background)?;
            device.cmd_end_rendering(command_buffer);

            let after = barrier
                .old_layout(attachment_layout)
                .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE);
            device.cmd_pipeline_barrier(
                command_buffer,
                attachment_stage,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[after],
            );
            device.end_command_buffer(command_buffer)
        }
    }
}

const COLOR: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

impl Frame {
    unsafe fn new(device: &ash::Device, queue_family: u32) -> VkResult<Self> {
        unsafe {
            let info = vk::CommandPoolCreateInfo::default()
                .queue_family_index(queue_family)
                .flags(vk::CommandPoolCreateFlags::TRANSIENT);
            let pool = device.create_command_pool(&info, None)?;
            let info = vk::CommandBufferAllocateInfo::default()
                .command_pool(pool)
                .command_buffer_count(1);
            let command_buffer = device.allocate_command_buffers(&info)?[0];
            let signaled = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
            Ok(Self {
                pool,
                command_buffer,
                acquired: device.create_semaphore(&Default::default(), None)?,
                done: device.create_fence(&signaled, None)?,
            })
        }
    }
}

impl Graphics for Vulkan {
    fn capabilities(&self) -> RendererCapabilities {
        let renderer = self.renderer.as_ref().expect("it is not destroyed yet");
        renderer.capabilities()
    }

    fn begin(&mut self, size: [u32; 2]) -> Result<Next, Box<dyn Error>> {
        // SAFETY: as in `new`.
        unsafe {
            if (self.outdated || self.size != size) && !self.create_swapchain(size)? {
                return Ok(Next::Wait);
            }
            if self.size != size {
                // The event about the new size is still to come. It leads to another frame.
                return Ok(Next::Wait);
            }
            // `finish` moves on to the next frame, so here this one is the oldest.
            let frame = &self.frames[self.frame];
            self.device.wait_for_fences(&[frame.done], true, u64::MAX)?;
            if self.image.is_some() {
                return Ok(Next::Draw);
            }
            let acquired = self.swapchain_api.acquire_next_image(
                self.swapchain,
                u64::MAX,
                frame.acquired,
                vk::Fence::null(),
            );
            match acquired {
                Ok((image, _)) => {
                    self.image = Some(image);
                    Ok(Next::Draw)
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.outdated = true;
                    Ok(Next::TryAgain)
                }
                Err(error) => Err(error.into()),
            }
        }
    }

    fn finish(
        &mut self,
        background: Color,
        requests: &[TextureRequest],
        data: Option<&DrawData>,
    ) -> Result<bool, Box<dyn Error>> {
        // SAFETY: as in `new`.
        unsafe {
            // With an image, that has already happened in `begin`.
            let done = self.frames[self.frame].done;
            self.device.wait_for_fences(&[done], true, u64::MAX)?;
            if let Some(viewports) = &mut self.viewports {
                viewports.begin_frame()?;
            }
            let pool = self.frames[self.frame].pool;
            self.device
                .reset_command_pool(pool, vk::CommandPoolResetFlags::empty())?;
            self.record(background, requests, data)?;

            let frame = &self.frames[self.frame];
            if data.is_none() {
                let command_buffers = [frame.command_buffer];
                let submit = vk::SubmitInfo::default().command_buffers(&command_buffers);
                self.device.reset_fences(&[frame.done])?;
                self.device
                    .queue_submit(self.queue, &[submit], frame.done)?;
                let next = (self.frame + 1) % self.frames.len();
                if self.image.is_some() {
                    // The one that the image comes with has to be there when it is drawn to.
                    let acquired = self.frames[self.frame].acquired;
                    let other = std::mem::replace(&mut self.frames[next].acquired, acquired);
                    self.frames[self.frame].acquired = other;
                }
                self.frame = next;
                return Ok(false);
            }
            let image = self.image.take().expect("begin() comes first");
            let (acquired, drawn) = ([frame.acquired], [self.images[image as usize].drawn]);
            let command_buffers = [frame.command_buffer];
            let submit = vk::SubmitInfo::default()
                .wait_semaphores(&acquired)
                .wait_dst_stage_mask(&[vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT])
                .command_buffers(&command_buffers)
                .signal_semaphores(&drawn);
            self.device.reset_fences(&[frame.done])?;
            self.device
                .queue_submit(self.queue, &[submit], frame.done)?;
            self.frame = (self.frame + 1) % self.frames.len();

            let (swapchains, images) = ([self.swapchain], [image]);
            let mut present = vk::PresentInfoKHR::default()
                .wait_semaphores(&drawn)
                .swapchains(&swapchains)
                .image_indices(&images);
            // No rectangles stand for everything.
            let changes = data.map_or(&Changes::EVERYTHING, DrawData::changes);
            let areas = changes.areas().iter();
            let rects: Vec<_> = areas
                .filter_map(|&area| data?.scissor(area))
                .map(|area| vk::RectLayerKHR {
                    offset: vk::Offset2D {
                        x: area.x as i32,
                        y: area.y as i32,
                    },
                    extent: vk::Extent2D {
                        width: area.width,
                        height: area.height,
                    },
                    layer: 0,
                })
                .collect();
            let regions = [vk::PresentRegionKHR::default().rectangles(&rects)];
            let mut regions = vk::PresentRegionsKHR::default().regions(&regions);
            if self.has_present_regions {
                present = present.push_next(&mut regions);
            }
            match self.swapchain_api.queue_present(self.queue, &present) {
                Ok(false) => Ok(false),
                // It was shown, but not in the best way. The next frame does better.
                Ok(true) => {
                    self.outdated = true;
                    Ok(false)
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.outdated = true;
                    Ok(true)
                }
                Err(error) => Err(error.into()),
            }
        }
    }

    fn draw_viewports(
        &mut self,
        viewports: &[ViewportOutput],
        window: &dyn Fn(ViewportId) -> Option<Arc<Window>>,
    ) -> Result<bool, Box<dyn Error>> {
        let (Some(swapchains), Some(renderer)) = (&mut self.viewports, &mut self.renderer) else {
            return Ok(false);
        };
        let window = |id| window(id).map(|window| (window.clone(), window.inner_size().into()));
        let create_surface = |window: &Arc<Window>| {
            let lost = |_| vk::Result::ERROR_SURFACE_LOST_KHR;
            let display = window.display_handle().map_err(lost)?.as_raw();
            let window = window.window_handle().map_err(lost)?.as_raw();
            // SAFETY: the window is kept for as long as the surface.
            unsafe {
                ash_window::create_surface(&self.entry, &self.instance, display, window, None)
            }
        };
        // SAFETY: as in `new`. `finish` has submitted what comes first.
        unsafe { Ok(swapchains.render(renderer, viewports, window, create_surface)?) }
    }
}

impl Drop for Vulkan {
    fn drop(&mut self) {
        // SAFETY: the GPU is done, and nothing is used afterwards.
        unsafe {
            if self.destroy_swapchain().is_err() {
                // The device is lost, and the program about to end.
                return;
            }
            if let Some(viewports) = self.viewports.take() {
                viewports.destroy();
            }
            if let Some(renderer) = self.renderer.take() {
                renderer.destroy();
            }
            for frame in &self.frames {
                self.device.destroy_command_pool(frame.pool, None);
                self.device.destroy_semaphore(frame.acquired, None);
                self.device.destroy_fence(frame.done, None);
            }
            self.device.destroy_device(None);
            self.surface_api.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
    }
}

/// A queue family that can draw and present to the surface, if the device is good enough.
unsafe fn queue_family(
    instance: &ash::Instance,
    surface_api: &khr::surface::Instance,
    surface: vk::SurfaceKHR,
    device: vk::PhysicalDevice,
) -> Option<u32> {
    unsafe {
        let properties = instance.get_physical_device_properties(device);
        if properties.api_version < vk::API_VERSION_1_3
            || !has_extension(instance, device, khr::swapchain::NAME)
        {
            return None;
        }
        let families = instance.get_physical_device_queue_family_properties(device);
        (0..).zip(families).find_map(|(index, family)| {
            let suitable = family.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                && surface_api
                    .get_physical_device_surface_support(device, index, surface)
                    .unwrap_or(false);
            suitable.then_some(index)
        })
    }
}

unsafe fn has_extension(instance: &ash::Instance, device: vk::PhysicalDevice, name: &CStr) -> bool {
    let extensions = unsafe { instance.enumerate_device_extension_properties(device) };
    extensions.is_ok_and(|extensions| {
        extensions
            .iter()
            .any(|extension| extension.extension_name_as_c_str() == Ok(name))
    })
}
