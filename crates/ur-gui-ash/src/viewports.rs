//! Drawing into the windows that ur-gui has in addition to the application's own.
//!
//! Ported from the multi-viewport part of `backends/imgui_impl_vulkan.cpp`.

use std::collections::HashMap;

use ash::prelude::VkResult;
use ash::{khr, vk};
use ur_gui::{ViewportId, ViewportOutput};

use crate::{RenderTarget, Renderer};

/// What belongs to the application, and is used to draw into additional windows.
#[derive(Clone, Copy)]
pub struct ViewportContext<'a> {
    pub entry: &'a ash::Entry,
    /// Needs the extensions for the surfaces of windows.
    pub instance: &'a ash::Instance,
    pub physical_device: vk::PhysicalDevice,
    /// Needs the extension `VK_KHR_swapchain`.
    pub device: &'a ash::Device,
    /// Has to be able to draw and to present. The one that the renderer's frames are drawn with.
    pub queue: vk::Queue,
    pub queue_family: u32,
}

impl std::fmt::Debug for ViewportContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewportContext")
            .field("physical_device", &self.physical_device)
            .field("queue", &self.queue)
            .field("queue_family", &self.queue_family)
            .finish_non_exhaustive()
    }
}

struct SwapchainImage {
    view: vk::ImageView,
    framebuffer: vk::Framebuffer,
    /// Belongs to the image, because it is in use until the image is acquired again.
    drawn: vk::Semaphore,
}

/// The surface of a window, and its images.
struct ViewportSurface<W> {
    surface: vk::SurfaceKHR,
    swapchain: vk::SwapchainKHR,
    images: Vec<SwapchainImage>,
    extent: vk::Extent2D,
    /// What the application said about the window when the swapchain was created.
    window_size: [u32; 2],
    is_outdated: bool,
    /// The window shows what was asked for last, so that it can stay as it is if that is the same.
    is_up_to_date: bool,
    /// For each frame in flight.
    acquired: Vec<vk::Semaphore>,
    /// The surface must not outlive it.
    _window: W,
}

/// What is needed for one of the frames in flight.
struct Frame {
    pool: vk::CommandPool,
    /// One for each window.
    command_buffers: Vec<vk::CommandBuffer>,
    done: vk::Fence,
    is_submitted: bool,
}

/// Draws the [`viewports`](ur_gui::FrameOutput::viewports) of a frame, each into a window of its
/// own. `W` is what the platform has for a window. It is kept for as long as its surface is used.
///
/// It has a render pass and a pipeline of its own, so it does not matter what the renderer draws
/// into otherwise.
///
/// ```no_run
/// # use ash::{prelude::VkResult, vk};
/// # use ur_gui::{FrameOutput, ViewportId};
/// # use ur_gui_ash::{Renderer, ViewportSwapchains};
/// # unsafe fn frame<W>(swapchains: &mut ViewportSwapchains<W>, renderer: &mut Renderer,
/// #     output: &FrameOutput, command_buffer: vk::CommandBuffer,
/// #     window: impl Fn(ViewportId) -> Option<(W, [u32; 2])>,
/// #     create_surface: impl Fn(&W) -> VkResult<vk::SurfaceKHR>) -> VkResult<()> { unsafe {
/// // Before the renderer uses its buffers again:
/// swapchains.begin_frame()?;
/// renderer.begin_frame(command_buffer, &output.texture_requests)?;
/// // Draw into the application's window, submit the command buffer, and present the image.
///
/// swapchains.render(renderer, &output.viewports, window, create_surface)?;
/// # Ok(()) } }
/// ```
///
/// Call [`destroy`](Self::destroy) in the end, before the renderer is destroyed.
pub struct ViewportSwapchains<W> {
    surface_api: khr::surface::Instance,
    swapchain_api: khr::swapchain::Device,
    physical_device: vk::PhysicalDevice,
    device: ash::Device,
    queue: vk::Queue,
    queue_family: u32,
    /// Known once there is a window.
    target: Option<Target>,
    surfaces: HashMap<ViewportId, ViewportSurface<W>>,
    frames: Vec<Frame>,
    frame: usize,
}

/// The same for all windows.
#[derive(Clone, Copy)]
struct Target {
    format: vk::SurfaceFormatKHR,
    render_pass: vk::RenderPass,
    pipeline: vk::Pipeline,
}

impl<W> std::fmt::Debug for ViewportSwapchains<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewportSwapchains")
            .field("surfaces", &self.surfaces.len())
            .finish_non_exhaustive()
    }
}

/// An image that is being drawn to.
struct Acquired {
    id: ViewportId,
    image: u32,
    wait: vk::Semaphore,
    signal: vk::Semaphore,
    swapchain: vk::SwapchainKHR,
    command_buffer: vk::CommandBuffer,
}

impl<W> ViewportSwapchains<W> {
    /// `frames_in_flight` is that of the
    /// [`RendererOptions`](crate::RendererOptions::frames_in_flight).
    ///
    /// # Panics
    ///
    /// If there are no frames in flight.
    ///
    /// # Safety
    ///
    /// Everything has to be valid and belong together, and exist until this is destroyed.
    pub unsafe fn new(context: &ViewportContext<'_>, frames_in_flight: usize) -> VkResult<Self> {
        assert!(frames_in_flight > 0, "there has to be a frame in flight");
        let device = context.device;
        let mut swapchains = Self {
            surface_api: khr::surface::Instance::new(context.entry, context.instance),
            swapchain_api: khr::swapchain::Device::new(context.instance, device),
            physical_device: context.physical_device,
            device: device.clone(),
            queue: context.queue,
            queue_family: context.queue_family,
            target: None,
            surfaces: HashMap::new(),
            frames: Vec::new(),
            frame: 0,
        };
        for _ in 0..frames_in_flight {
            // SAFETY: the caller vouches for the device.
            let frame = unsafe { Frame::new(device, context.queue_family) };
            match frame {
                Ok(frame) => swapchains.frames.push(frame),
                Err(error) => {
                    // SAFETY: nothing has been used yet.
                    unsafe { swapchains.destroy_frames() };
                    return Err(error);
                }
            }
        }
        Ok(swapchains)
    }

    /// Waits until the GPU is done with what was drawn into the windows as many frames ago as can be
    /// in flight. Call it before [`Renderer::begin_frame`], which relies on that.
    ///
    /// # Safety
    ///
    /// The device must not be lost or destroyed.
    pub unsafe fn begin_frame(&mut self) -> VkResult<()> {
        self.frame = (self.frame + 1) % self.frames.len();
        let frame = &mut self.frames[self.frame];
        // SAFETY: the fence and the pool are ours, and the pool is not used any more after that.
        unsafe {
            if frame.is_submitted {
                self.device.wait_for_fences(&[frame.done], true, u64::MAX)?;
                frame.is_submitted = false;
            }
            self.device
                .reset_command_pool(frame.pool, vk::CommandPoolResetFlags::empty())
        }
    }

    /// Draws into all windows and shows the result. Those with a picture in which
    /// [nothing has changed](ur_gui::draw::DrawData::changes) are left as they are. Swapchains and surfaces of windows that are gone
    /// are destroyed. Returns whether another frame is needed because one of them could not be drawn
    /// to right now.
    ///
    /// `window` is asked for the window of a viewport and the size of its content in physical
    /// pixels. The size may differ from what ur-gui wants for a moment. `create_surface` is called
    /// once for each window.
    ///
    /// # Panics
    ///
    /// If a command uses a texture that does not exist.
    ///
    /// # Safety
    ///
    /// - [`begin_frame`](Self::begin_frame) and then [`Renderer::begin_frame`] have been called for
    ///   this frame, and the command buffer that the latter recorded into has been submitted.
    /// - No other thread may use the queue, or any other queue of the device while windows come, go
    ///   or change their size.
    /// - The surfaces have to be valid, and belong to the windows that they are created for.
    pub unsafe fn render(
        &mut self,
        renderer: &mut Renderer,
        viewports: &[ViewportOutput],
        window: impl Fn(ViewportId) -> Option<(W, [u32; 2])>,
        create_surface: impl Fn(&W) -> VkResult<vk::SurfaceKHR>,
    ) -> VkResult<bool> {
        // SAFETY: the caller vouches for what is not ours.
        unsafe {
            self.remove_unused(viewports)?;
            let mut needs_frame = false;
            let mut acquired: Vec<Acquired> = Vec::new();
            for viewport in viewports {
                let Some((window, size)) = window(viewport.id) else {
                    continue;
                };
                if size.contains(&0) || viewport.draw_data.target_size().contains(&0) {
                    continue;
                }
                // It already shows this.
                if viewport.draw_data.changes().is_nothing()
                    && self.surfaces.get(&viewport.id).is_some_and(|surface| {
                        surface.is_up_to_date && !surface.is_outdated && surface.window_size == size
                    })
                {
                    continue;
                }
                if !self.surfaces.contains_key(&viewport.id) {
                    let surface = create_surface(&window)?;
                    self.add_surface(renderer, viewport.id, surface, window)?;
                }
                let index = acquired.len();
                let image = self.acquire(viewport.id, size, index)?;
                if let Some(surface) = self.surfaces.get_mut(&viewport.id) {
                    surface.is_up_to_date = image.is_some();
                }
                match image {
                    Some(image) => {
                        self.record(renderer, viewport, &image)?;
                        acquired.push(image);
                    }
                    None => needs_frame = true,
                }
            }
            if acquired.is_empty() {
                return Ok(needs_frame);
            }
            self.submit(&acquired)?;
            Ok(self.present(&acquired)? || needs_frame)
        }
    }

    /// Destroys everything.
    ///
    /// # Safety
    ///
    /// The GPU must be done with everything that was drawn.
    pub unsafe fn destroy(mut self) {
        // SAFETY: the caller vouches for the GPU.
        unsafe {
            for (_, mut surface) in self.surfaces.drain() {
                destroy_images(&self.device, &mut surface);
                self.swapchain_api
                    .destroy_swapchain(surface.swapchain, None);
                destroy_surface(&self.device, &self.surface_api, surface);
            }
            if let Some(target) = self.target.take() {
                self.device.destroy_pipeline(target.pipeline, None);
                self.device.destroy_render_pass(target.render_pass, None);
            }
            self.destroy_frames();
        }
    }

    unsafe fn destroy_frames(&mut self) {
        for frame in self.frames.drain(..) {
            unsafe {
                self.device.destroy_command_pool(frame.pool, None);
                self.device.destroy_fence(frame.done, None);
            }
        }
    }

    unsafe fn remove_unused(&mut self, viewports: &[ViewportOutput]) -> VkResult<()> {
        let is_used = |id: &ViewportId| viewports.iter().any(|viewport| viewport.id == *id);
        if self.surfaces.keys().all(is_used) {
            return Ok(());
        }
        unsafe {
            // The windows should be gone now, and not after some more frames that may never come.
            self.device.device_wait_idle()?;
            let gone: Vec<_> = self.surfaces.keys().copied().collect();
            for id in gone.into_iter().filter(|id| !is_used(id)) {
                if let Some(mut surface) = self.surfaces.remove(&id) {
                    destroy_images(&self.device, &mut surface);
                    self.swapchain_api
                        .destroy_swapchain(surface.swapchain, None);
                    destroy_surface(&self.device, &self.surface_api, surface);
                }
            }
        }
        Ok(())
    }

    unsafe fn add_surface(
        &mut self,
        renderer: &Renderer,
        id: ViewportId,
        surface: vk::SurfaceKHR,
        window: W,
    ) -> VkResult<()> {
        let mut added = ViewportSurface {
            surface,
            swapchain: vk::SwapchainKHR::null(),
            images: Vec::new(),
            extent: vk::Extent2D::default(),
            window_size: [0; 2],
            is_outdated: true,
            is_up_to_date: false,
            acquired: Vec::new(),
            _window: window,
        };
        let result = unsafe { self.prepare_surface(renderer, &mut added) };
        if result.is_err() {
            unsafe { destroy_surface(&self.device, &self.surface_api, added) };
            return result;
        }
        self.surfaces.insert(id, added);
        Ok(())
    }

    unsafe fn prepare_surface(
        &mut self,
        renderer: &Renderer,
        added: &mut ViewportSurface<W>,
    ) -> VkResult<()> {
        unsafe {
            // Also required before anything else is done with it.
            let can_present = self.surface_api.get_physical_device_surface_support(
                self.physical_device,
                self.queue_family,
                added.surface,
            )?;
            if !can_present {
                return Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED);
            }
            let formats = self
                .surface_api
                .get_physical_device_surface_formats(self.physical_device, added.surface)?;
            match self.target {
                Some(target) if formats.contains(&target.format) => {}
                Some(_) => return Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED),
                None => {
                    // The first format is often an sRGB one, which ur-gui does not draw to.
                    let format = formats.into_iter().find(|format| {
                        let unorm = [vk::Format::B8G8R8A8_UNORM, vk::Format::R8G8B8A8_UNORM];
                        unorm.contains(&format.format)
                            && format.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
                    });
                    let format = format.ok_or(vk::Result::ERROR_FORMAT_NOT_SUPPORTED)?;
                    self.target = Some(self.create_target(renderer, format)?);
                }
            }
            for _ in 0..self.frames.len() {
                let semaphore = self.device.create_semaphore(&Default::default(), None)?;
                added.acquired.push(semaphore);
            }
        }
        Ok(())
    }

    unsafe fn create_target(
        &self,
        renderer: &Renderer,
        format: vk::SurfaceFormatKHR,
    ) -> VkResult<Target> {
        let attachments = [vk::AttachmentDescription::default()
            .format(format.format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::PRESENT_SRC_KHR)];
        let color = [vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let subpasses = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&color)];
        let stage = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
        // The layout may only change after the image has been acquired.
        let dependencies = [vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(stage)
            .dst_stage_mask(stage)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)];
        let info = vk::RenderPassCreateInfo::default()
            .attachments(&attachments)
            .subpasses(&subpasses)
            .dependencies(&dependencies);
        unsafe {
            let render_pass = self.device.create_render_pass(&info, None)?;
            let target = RenderTarget::RenderPass {
                render_pass,
                subpass: 0,
            };
            match renderer.create_pipeline_for(target, vk::SampleCountFlags::TYPE_1) {
                Ok(pipeline) => Ok(Target {
                    format,
                    render_pass,
                    pipeline,
                }),
                Err(error) => {
                    self.device.destroy_render_pass(render_pass, None);
                    Err(error)
                }
            }
        }
    }

    /// Gets hold of the next image of a window. `None` if there is none right now.
    unsafe fn acquire(
        &mut self,
        id: ViewportId,
        size: [u32; 2],
        index: usize,
    ) -> VkResult<Option<Acquired>> {
        let (Some(target), Some(surface)) = (self.target, self.surfaces.get_mut(&id)) else {
            return Ok(None);
        };
        unsafe {
            if surface.is_outdated || surface.window_size != size {
                let apis = (&self.surface_api, &self.swapchain_api);
                let created = create_swapchain(
                    &self.device,
                    apis,
                    self.physical_device,
                    target,
                    surface,
                    size,
                )?;
                if !created {
                    return Ok(None);
                }
            }
            let wait = surface.acquired[self.frame];
            let result = self.swapchain_api.acquire_next_image(
                surface.swapchain,
                u64::MAX,
                wait,
                vk::Fence::null(),
            );
            let image = match result {
                Ok((image, _)) => image,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    surface.is_outdated = true;
                    return Ok(None);
                }
                Err(error) => return Err(error),
            };
            let frame = &mut self.frames[self.frame];
            if frame.command_buffers.len() == index {
                let info = vk::CommandBufferAllocateInfo::default()
                    .command_pool(frame.pool)
                    .command_buffer_count(1);
                let added = self.device.allocate_command_buffers(&info)?;
                frame.command_buffers.extend(added);
            }
            Ok(Some(Acquired {
                id,
                image,
                wait,
                signal: surface.images[image as usize].drawn,
                swapchain: surface.swapchain,
                command_buffer: frame.command_buffers[index],
            }))
        }
    }

    unsafe fn record(
        &self,
        renderer: &mut Renderer,
        viewport: &ViewportOutput,
        acquired: &Acquired,
    ) -> VkResult<()> {
        let (Some(target), Some(surface)) = (self.target, self.surfaces.get(&acquired.id)) else {
            return Ok(());
        };
        let (device, command_buffer) = (&self.device, acquired.command_buffer);
        let clear = [vk::ClearValue {
            color: vk::ClearColorValue {
                float32: [0.0, 0.0, 0.0, 1.0],
            },
        }];
        let pass = vk::RenderPassBeginInfo::default()
            .render_pass(target.render_pass)
            .framebuffer(surface.images[acquired.image as usize].framebuffer)
            .render_area(vk::Rect2D {
                offset: vk::Offset2D::default(),
                extent: surface.extent,
            })
            .clear_values(&clear);
        let begin = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        let size = [surface.extent.width, surface.extent.height];
        unsafe {
            device.begin_command_buffer(command_buffer, &begin)?;
            device.cmd_begin_render_pass(command_buffer, &pass, vk::SubpassContents::INLINE);
            let data = &viewport.draw_data;
            renderer.render_with(target.pipeline, command_buffer, data, size, None)?;
            device.cmd_end_render_pass(command_buffer);
            device.end_command_buffer(command_buffer)
        }
    }

    unsafe fn submit(&mut self, acquired: &[Acquired]) -> VkResult<()> {
        let stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let submits: Vec<_> = acquired
            .iter()
            .map(|image| {
                vk::SubmitInfo::default()
                    .wait_semaphores(std::slice::from_ref(&image.wait))
                    .wait_dst_stage_mask(&stages)
                    .command_buffers(std::slice::from_ref(&image.command_buffer))
                    .signal_semaphores(std::slice::from_ref(&image.signal))
            })
            .collect();
        let frame = &mut self.frames[self.frame];
        unsafe {
            self.device.reset_fences(&[frame.done])?;
            self.device.queue_submit(self.queue, &submits, frame.done)?;
        }
        frame.is_submitted = true;
        Ok(())
    }

    /// Returns whether a window has to be drawn again.
    unsafe fn present(&mut self, acquired: &[Acquired]) -> VkResult<bool> {
        let semaphores: Vec<_> = acquired.iter().map(|image| image.signal).collect();
        let swapchains: Vec<_> = acquired.iter().map(|image| image.swapchain).collect();
        let images: Vec<_> = acquired.iter().map(|image| image.image).collect();
        let mut results = vec![vk::Result::SUCCESS; acquired.len()];
        let info = vk::PresentInfoKHR::default()
            .wait_semaphores(&semaphores)
            .swapchains(&swapchains)
            .image_indices(&images)
            .results(&mut results);
        let result = unsafe { self.swapchain_api.queue_present(self.queue, &info) };
        let mut needs_frame = false;
        for (image, result) in acquired.iter().zip(results) {
            let is_lost = result == vk::Result::ERROR_OUT_OF_DATE_KHR;
            if (is_lost || result == vk::Result::SUBOPTIMAL_KHR)
                && let Some(surface) = self.surfaces.get_mut(&image.id)
            {
                surface.is_outdated = true;
                needs_frame |= is_lost;
            }
        }
        match result {
            Ok(_) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(needs_frame),
            Err(error) => Err(error),
        }
    }
}

impl Frame {
    unsafe fn new(device: &ash::Device, queue_family: u32) -> VkResult<Self> {
        let info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(queue_family)
            .flags(vk::CommandPoolCreateFlags::TRANSIENT);
        unsafe {
            let pool = device.create_command_pool(&info, None)?;
            match device.create_fence(&Default::default(), None) {
                Ok(done) => Ok(Self {
                    pool,
                    command_buffers: Vec::new(),
                    done,
                    is_submitted: false,
                }),
                Err(error) => {
                    device.destroy_command_pool(pool, None);
                    Err(error)
                }
            }
        }
    }
}

/// Returns false if the window has no size.
unsafe fn create_swapchain<W>(
    device: &ash::Device,
    (surface_api, swapchain_api): (&khr::surface::Instance, &khr::swapchain::Device),
    physical_device: vk::PhysicalDevice,
    target: Target,
    surface: &mut ViewportSurface<W>,
    size: [u32; 2],
) -> VkResult<bool> {
    unsafe {
        let capabilities = surface_api
            .get_physical_device_surface_capabilities(physical_device, surface.surface)?;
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
        let modes = surface_api
            .get_physical_device_surface_present_modes(physical_device, surface.surface)?;
        // The application's window already waits for the screen. Waiting for each one would add up.
        let mode = [vk::PresentModeKHR::MAILBOX, vk::PresentModeKHR::IMMEDIATE]
            .into_iter()
            .find(|mode| modes.contains(mode))
            .unwrap_or(vk::PresentModeKHR::FIFO);
        let max_count = match capabilities.max_image_count {
            0 => u32::MAX,
            count => count,
        };
        let alpha = [
            vk::CompositeAlphaFlagsKHR::OPAQUE,
            vk::CompositeAlphaFlagsKHR::INHERIT,
            vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
            vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
        ]
        .into_iter()
        .find(|&alpha| capabilities.supported_composite_alpha.contains(alpha))
        .unwrap_or(vk::CompositeAlphaFlagsKHR::OPAQUE);
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface.surface)
            .min_image_count((capabilities.min_image_count + 1).min(max_count))
            .image_format(target.format.format)
            .image_color_space(target.format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .pre_transform(capabilities.current_transform)
            .composite_alpha(alpha)
            .present_mode(mode)
            .clipped(true)
            .old_swapchain(surface.swapchain);
        let swapchain = swapchain_api.create_swapchain(&info, None)?;
        // The old one may still be on its way to the screen.
        let idle = device.device_wait_idle();
        destroy_images(device, surface);
        swapchain_api.destroy_swapchain(surface.swapchain, None);
        surface.swapchain = swapchain;
        idle?;
        surface.extent = extent;
        for image in swapchain_api.get_swapchain_images(swapchain)? {
            let image = create_image(device, target, extent, image)?;
            surface.images.push(image);
        }
        surface.window_size = size;
        surface.is_outdated = false;
        Ok(true)
    }
}

unsafe fn create_image(
    device: &ash::Device,
    target: Target,
    extent: vk::Extent2D,
    image: vk::Image,
) -> VkResult<SwapchainImage> {
    let info = vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(vk::ImageViewType::TYPE_2D)
        .format(target.format.format)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        });
    unsafe {
        let view = device.create_image_view(&info, None)?;
        let attachments = [view];
        let info = vk::FramebufferCreateInfo::default()
            .render_pass(target.render_pass)
            .attachments(&attachments)
            .width(extent.width)
            .height(extent.height)
            .layers(1);
        let framebuffer = match device.create_framebuffer(&info, None) {
            Ok(framebuffer) => framebuffer,
            Err(error) => {
                device.destroy_image_view(view, None);
                return Err(error);
            }
        };
        match device.create_semaphore(&Default::default(), None) {
            Ok(drawn) => Ok(SwapchainImage {
                view,
                framebuffer,
                drawn,
            }),
            Err(error) => {
                device.destroy_framebuffer(framebuffer, None);
                device.destroy_image_view(view, None);
                Err(error)
            }
        }
    }
}

unsafe fn destroy_images<W>(device: &ash::Device, surface: &mut ViewportSurface<W>) {
    for image in surface.images.drain(..) {
        unsafe {
            device.destroy_framebuffer(image.framebuffer, None);
            device.destroy_image_view(image.view, None);
            device.destroy_semaphore(image.drawn, None);
        }
    }
}

/// The swapchain has to be gone already.
unsafe fn destroy_surface<W>(
    device: &ash::Device,
    surface_api: &khr::surface::Instance,
    surface: ViewportSurface<W>,
) {
    unsafe {
        for semaphore in surface.acquired {
            device.destroy_semaphore(semaphore, None);
        }
        surface_api.destroy_surface(surface.surface, None);
    }
}
