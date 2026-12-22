//! A small Vulkan application without a window: devices, a target, and frames in flight.

use std::ffi::CStr;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use ash::{ext, vk};
use ur_gui::draw::{DrawData, RendererCapabilities};
use ur_gui::texture::TextureRequest;
use ur_gui_ash::{RenderTarget, Renderer, RendererOptions};
use ur_gui_test::Image;
use ur_gui_test::conformance::TestRenderer;

pub const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
pub const DEPTH_FORMAT: vk::Format = vk::Format::D16_UNORM;

const VALIDATION: &CStr = c"VK_LAYER_KHRONOS_validation";

/// What the validation layer has complained about.
static ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());

unsafe extern "system" fn report(
    _: vk::DebugUtilsMessageSeverityFlagsEXT,
    _: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _: *mut std::ffi::c_void,
) -> vk::Bool32 {
    let message = unsafe { (*data).message_as_c_str() };
    let message = message.map_or_else(Default::default, CStr::to_string_lossy);
    let mut errors = ERRORS.lock().unwrap_or_else(PoisonError::into_inner);
    errors.push(message.into_owned());
    vk::FALSE
}

/// A device with one queue.
pub struct Gpu {
    pub name: String,
    instance: Arc<ash::Instance>,
    physical_device: vk::PhysicalDevice,
    pub device: ash::Device,
    dual_source_blending: bool,
    queue_family: u32,
    queue: Mutex<vk::Queue>,
}

impl Gpu {
    /// A device for each physical one, for the rest of the process.
    ///
    /// # Panics
    ///
    /// If there is none. Mesa's lavapipe is one that works without a graphics card.
    fn all() -> Vec<Self> {
        unsafe {
            // Never unloaded, like everything here.
            let entry = Box::leak(Box::new(ash::Entry::load().expect("there is no Vulkan")));
            let layers = entry.enumerate_instance_layer_properties().unwrap();
            let validate = layers
                .iter()
                .any(|layer| layer.layer_name_as_c_str() == Ok(VALIDATION));
            if !validate {
                eprintln!("the validation layer is not installed, so usage is not checked");
            }
            let (layers, extensions) = if validate {
                (
                    vec![VALIDATION.as_ptr()],
                    vec![ext::debug_utils::NAME.as_ptr()],
                )
            } else {
                (Vec::new(), Vec::new())
            };
            let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
            let mut messenger = vk::DebugUtilsMessengerCreateInfoEXT::default()
                .message_severity(
                    vk::DebugUtilsMessageSeverityFlagsEXT::ERROR
                        | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING,
                )
                .message_type(vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION)
                .pfn_user_callback(Some(report));
            let mut features = vk::ValidationFeaturesEXT::default().enabled_validation_features(&[
                vk::ValidationFeatureEnableEXT::SYNCHRONIZATION_VALIDATION,
            ]);
            let mut info = vk::InstanceCreateInfo::default()
                .application_info(&app)
                .enabled_layer_names(&layers)
                .enabled_extension_names(&extensions);
            if validate {
                info = info.push_next(&mut messenger).push_next(&mut features);
            }
            let instance = Arc::new(entry.create_instance(&info, None).unwrap());
            if validate {
                messenger.p_next = std::ptr::null();
                ext::debug_utils::Instance::new(entry, &instance)
                    .create_debug_utils_messenger(&messenger, None)
                    .unwrap();
            }
            let gpus: Vec<_> = instance
                .enumerate_physical_devices()
                .unwrap()
                .into_iter()
                .filter_map(|physical_device| Self::new(&instance, physical_device))
                .collect();
            assert!(!gpus.is_empty(), "there is no device with Vulkan 1.3");
            gpus
        }
    }

    unsafe fn new(
        instance: &Arc<ash::Instance>,
        physical_device: vk::PhysicalDevice,
    ) -> Option<Self> {
        unsafe {
            let properties = instance.get_physical_device_properties(physical_device);
            if properties.api_version < vk::API_VERSION_1_3 {
                return None;
            }
            let families = instance.get_physical_device_queue_family_properties(physical_device);
            let queue_family = families
                .iter()
                .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))?
                as u32;
            let queues = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(queue_family)
                .queue_priorities(&[1.0])];
            let available = instance.get_physical_device_features(physical_device);
            let features =
                vk::PhysicalDeviceFeatures::default().dual_src_blend(available.dual_src_blend != 0);
            let mut features_1_3 =
                vk::PhysicalDeviceVulkan13Features::default().dynamic_rendering(true);
            let info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_features(&features)
                .push_next(&mut features_1_3);
            let device = instance
                .create_device(physical_device, &info, None)
                .unwrap();
            let name = properties.device_name_as_c_str().unwrap().to_string_lossy();
            Some(Self {
                name: format!("{name} (ash)"),
                instance: instance.clone(),
                physical_device,
                dual_source_blending: features.dual_src_blend != 0,
                queue_family,
                queue: Mutex::new(device.get_device_queue(queue_family, 0)),
                device,
            })
        }
    }

    unsafe fn allocate(
        &self,
        requirements: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
    ) -> vk::DeviceMemory {
        unsafe {
            let memory = self
                .instance
                .get_physical_device_memory_properties(self.physical_device);
            let index = memory
                .memory_types_as_slice()
                .iter()
                .enumerate()
                .position(|(i, ty)| {
                    requirements.memory_type_bits & (1 << i) != 0
                        && ty.property_flags.contains(flags)
                })
                .expect("no suitable memory");
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(index as u32);
            self.device.allocate_memory(&info, None).unwrap()
        }
    }
}

/// Runs a test on new devices and destroys them, upon which the validation layer reports what
/// was left behind.
pub fn on_own_gpus(test: impl Fn(&Gpu)) {
    for gpu in Gpu::all() {
        test(&gpu);
        unsafe { gpu.device.destroy_device(None) };
    }
    check_errors();
}

fn check_errors() {
    // Taken out, so that they are reported once and not by every test.
    let errors = std::mem::take(&mut *ERRORS.lock().unwrap_or_else(PoisonError::into_inner));
    assert!(errors.is_empty(), "{}", errors.join("\n\n"));
}

/// An image of one color to draw with, in the given layout.
pub unsafe fn solid_image(gpu: &Gpu, color: [f32; 4], layout: vk::ImageLayout) -> Attachment {
    let device = &gpu.device;
    unsafe {
        let image = Attachment::new(gpu, [2, 2], FORMAT, vk::SampleCountFlags::TYPE_1);
        let pool = vk::CommandPoolCreateInfo::default().queue_family_index(gpu.queue_family);
        let pool = device.create_command_pool(&pool, None).unwrap();
        let info = vk::CommandBufferAllocateInfo::default()
            .command_pool(pool)
            .command_buffer_count(1);
        let buffers = device.allocate_command_buffers(&info).unwrap();
        let cb = buffers[0];
        let begin = vk::CommandBufferBeginInfo::default();
        device.begin_command_buffer(cb, &begin).unwrap();
        let range = range(vk::ImageAspectFlags::COLOR);
        let transfer = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        let barrier = |from, to| {
            let access = vk::AccessFlags::MEMORY_WRITE | vk::AccessFlags::MEMORY_READ;
            let barrier = vk::ImageMemoryBarrier::default()
                .image(image.image)
                .subresource_range(range)
                .old_layout(from)
                .new_layout(to)
                .src_access_mask(access)
                .dst_access_mask(access);
            let stage = vk::PipelineStageFlags::ALL_COMMANDS;
            let flags = vk::DependencyFlags::empty();
            device.cmd_pipeline_barrier(cb, stage, stage, flags, &[], &[], &[barrier]);
        };
        barrier(vk::ImageLayout::UNDEFINED, transfer);
        let color = vk::ClearColorValue { float32: color };
        device.cmd_clear_color_image(cb, image.image, transfer, &color, &[range]);
        barrier(transfer, layout);
        device.end_command_buffer(cb).unwrap();
        let submit = vk::SubmitInfo::default().command_buffers(&buffers);
        let queue = gpu.queue.lock().unwrap_or_else(PoisonError::into_inner);
        device
            .queue_submit(*queue, &[submit], vk::Fence::null())
            .unwrap();
        device.queue_wait_idle(*queue).unwrap();
        device.destroy_command_pool(pool, None);
        image
    }
}

/// Runs a test on all devices at once. It fails if the validation layer reports
/// anything, which may be about another test that runs at the same time.
pub fn on_every_gpu(test: impl Fn(&Gpu) + Sync) {
    static GPUS: LazyLock<Vec<Gpu>> = LazyLock::new(Gpu::all);
    std::thread::scope(|scope| {
        for gpu in GPUS.iter() {
            scope.spawn(|| test(gpu));
        }
    });
    check_errors();
}

/// An image to draw into, or to draw with.
pub struct Attachment {
    image: vk::Image,
    pub view: vk::ImageView,
    memory: vk::DeviceMemory,
}

impl Attachment {
    pub unsafe fn new(
        gpu: &Gpu,
        [width, height]: [u32; 2],
        format: vk::Format,
        samples: vk::SampleCountFlags,
    ) -> Self {
        let (usage, aspect) = if format == DEPTH_FORMAT {
            (
                vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
                vk::ImageAspectFlags::DEPTH,
            )
        } else {
            (
                vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | vk::ImageUsageFlags::TRANSFER_SRC
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::SAMPLED,
                vk::ImageAspectFlags::COLOR,
            )
        };
        unsafe {
            let info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(format)
                .extent(vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                })
                .mip_levels(1)
                .array_layers(1)
                .samples(samples)
                .usage(usage);
            let image = gpu.device.create_image(&info, None).unwrap();
            let memory = gpu.allocate(
                gpu.device.get_image_memory_requirements(image),
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
            );
            gpu.device.bind_image_memory(image, memory, 0).unwrap();
            let info = vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format)
                .subresource_range(range(aspect));
            Self {
                image,
                view: gpu.device.create_image_view(&info, None).unwrap(),
                memory,
            }
        }
    }

    pub unsafe fn destroy(&self, gpu: &Gpu) {
        unsafe {
            gpu.device.destroy_image_view(self.view, None);
            gpu.device.destroy_image(self.image, None);
            gpu.device.free_memory(self.memory, None);
        }
    }
}

fn range(aspect: vk::ImageAspectFlags) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default()
        .aspect_mask(aspect)
        .level_count(1)
        .layer_count(1)
}

struct Frame {
    pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    /// Signaled when the frame is not in use.
    fence: vk::Fence,
}

/// What one frame is to draw into, with everything that has the target's size.
struct Target {
    size: [u32; 2],
    color: Attachment,
    depth: Option<Attachment>,
    framebuffer: vk::Framebuffer,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
}

/// The kinds of targets to test.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Dynamic,
    RenderPass,
    /// Dynamic rendering with four samples and a depth attachment.
    Multisampled,
}

/// The renderer, used like an application does.
pub struct Harness<'a> {
    pub gpu: &'a Gpu,
    pub renderer: Option<Renderer>,
    kind: Kind,
    render_pass: vk::RenderPass,
    frames: Vec<Frame>,
    frame: usize,
    /// Drawn over in every frame.
    target: Option<Target>,
    pending: Vec<TextureRequest>,
}

impl<'a> Harness<'a> {
    pub fn new(gpu: &'a Gpu, kind: Kind, dual_source_blending: bool) -> Self {
        let device = &gpu.device;
        unsafe {
            let mut render_pass = vk::RenderPass::null();
            let mut samples = vk::SampleCountFlags::TYPE_1;
            let target = match kind {
                Kind::Dynamic => RenderTarget::dynamic(FORMAT),
                Kind::Multisampled => {
                    samples = vk::SampleCountFlags::TYPE_4;
                    RenderTarget::Dynamic {
                        color_format: FORMAT,
                        depth_format: DEPTH_FORMAT,
                        stencil_format: vk::Format::UNDEFINED,
                    }
                }
                Kind::RenderPass => {
                    render_pass = create_render_pass(device);
                    RenderTarget::RenderPass {
                        render_pass,
                        subpass: 0,
                    }
                }
            };
            let mut options = RendererOptions::new(target);
            options.samples = samples;
            options.dual_source_blending = dual_source_blending && gpu.dual_source_blending;
            options.frames_in_flight = 3;
            let renderer =
                Renderer::new(&gpu.instance, gpu.physical_device, device, options).unwrap();
            let frames = (0..options.frames_in_flight)
                .map(|_| {
                    let pool = vk::CommandPoolCreateInfo::default()
                        .queue_family_index(gpu.queue_family)
                        .flags(vk::CommandPoolCreateFlags::TRANSIENT);
                    let pool = device.create_command_pool(&pool, None).unwrap();
                    let info = vk::CommandBufferAllocateInfo::default()
                        .command_pool(pool)
                        .command_buffer_count(1);
                    let fence =
                        vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
                    Frame {
                        pool,
                        command_buffer: device.allocate_command_buffers(&info).unwrap()[0],
                        fence: device.create_fence(&fence, None).unwrap(),
                    }
                })
                .collect();
            Self {
                gpu,
                renderer: Some(renderer),
                kind,
                render_pass,
                frames,
                frame: 0,
                target: None,
                pending: Vec::new(),
            }
        }
    }

    pub fn renderer(&mut self) -> &mut Renderer {
        self.renderer.as_mut().unwrap()
    }

    /// Draws a frame and does not wait for it.
    pub fn submit(&mut self, data: &[&DrawData], background: [u8; 4]) {
        self.submit_with(data[0].target_size(), background, |renderer, cb| {
            for data in data {
                // SAFETY: the target has the right size.
                unsafe { renderer.render(cb, data) }.unwrap();
            }
        });
    }

    /// The same for whatever `draw` records.
    pub fn submit_with(
        &mut self,
        size: [u32; 2],
        background: [u8; 4],
        draw: impl FnOnce(&mut Renderer, vk::CommandBuffer),
    ) {
        let device = &self.gpu.device;
        unsafe {
            if self.target.as_ref().is_none_or(|t| t.size != size) {
                self.wait();
                self.destroy_target();
                self.target = Some(self.create_target(size));
            }
            let target = self.target.as_ref().unwrap();

            self.frame = (self.frame + 1) % self.frames.len();
            let Frame {
                pool,
                command_buffer: cb,
                fence,
            } = self.frames[self.frame];
            device.wait_for_fences(&[fence], true, u64::MAX).unwrap();
            device.reset_fences(&[fence]).unwrap();
            let flags = vk::CommandPoolResetFlags::empty();
            device.reset_command_pool(pool, flags).unwrap();
            let begin = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            device.begin_command_buffer(cb, &begin).unwrap();

            let renderer = self.renderer.as_mut().unwrap();
            renderer.begin_frame(cb, &self.pending).unwrap();
            self.pending.clear();

            self.barriers(target, cb, true);
            begin_rendering(self, target, cb, background);
            draw(self.renderer.as_mut().unwrap(), cb);
            if self.kind == Kind::RenderPass {
                device.cmd_end_render_pass(cb);
            } else {
                device.cmd_end_rendering(cb);
            }
            if self.kind != Kind::Multisampled {
                self.barriers(target, cb, false);
                let region = vk::BufferImageCopy::default()
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width: size[0],
                        height: size[1],
                        depth: 1,
                    });
                device.cmd_copy_image_to_buffer(
                    cb,
                    target.color.image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    target.buffer,
                    &[region],
                );
                let barrier = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::HOST_READ | vk::AccessFlags::TRANSFER_WRITE);
                device.cmd_pipeline_barrier(
                    cb,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::HOST | vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[barrier],
                    &[],
                    &[],
                );
            }
            device.end_command_buffer(cb).unwrap();
            let buffers = [cb];
            let submit = vk::SubmitInfo::default().command_buffers(&buffers);
            let queue = self
                .gpu
                .queue
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            device.queue_submit(*queue, &[submit], fence).unwrap();
        }
    }

    /// Before and after drawing.
    unsafe fn barriers(&self, target: &Target, cb: vk::CommandBuffer, before: bool) {
        let color = vk::ImageMemoryBarrier::default()
            .image(target.color.image)
            .subresource_range(range(vk::ImageAspectFlags::COLOR));
        let color_stage = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
        let depth_stages = vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
        let (from, to, mut barriers) = if before {
            let color = color
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_READ
                        | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                );
            let from = vk::PipelineStageFlags::TRANSFER | color_stage | depth_stages;
            (from, color_stage | depth_stages, vec![color])
        } else {
            let color = color
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ);
            (color_stage, vk::PipelineStageFlags::TRANSFER, vec![color])
        };
        if let (true, Some(depth)) = (before, &target.depth) {
            barriers.push(
                vk::ImageMemoryBarrier::default()
                    .image(depth.image)
                    .subresource_range(range(vk::ImageAspectFlags::DEPTH))
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    // Read-only, which a pipeline that writes would not be allowed in.
                    .new_layout(vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL)
                    .dst_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ),
            );
        }
        let flags = vk::DependencyFlags::empty();
        let device = &self.gpu.device;
        unsafe { device.cmd_pipeline_barrier(cb, from, to, flags, &[], &[], &barriers) };
    }

    /// Waits until the GPU is done with all frames.
    pub fn wait(&self) {
        let fences: Vec<_> = self.frames.iter().map(|frame| frame.fence).collect();
        unsafe { self.gpu.device.wait_for_fences(&fences, true, u64::MAX) }.unwrap();
    }

    /// What the last frame has drawn.
    pub fn read(&self) -> Image {
        self.wait();
        let target = self.target.as_ref().expect("nothing was drawn");
        let [width, height] = target.size;
        let mut image = Image::new(width, height, [0; 4]);
        let device = &self.gpu.device;
        unsafe {
            let flags = vk::MemoryMapFlags::empty();
            let bytes = device
                .map_memory(target.memory, 0, vk::WHOLE_SIZE, flags)
                .unwrap();
            let bytes = std::slice::from_raw_parts(bytes.cast::<[u8; 4]>(), image.pixels.len());
            image.pixels.copy_from_slice(bytes);
            device.unmap_memory(target.memory);
        }
        image
    }

    unsafe fn create_target(&self, size: [u32; 2]) -> Target {
        let gpu = self.gpu;
        let samples = match self.kind {
            Kind::Multisampled => vk::SampleCountFlags::TYPE_4,
            _ => vk::SampleCountFlags::TYPE_1,
        };
        unsafe {
            let color = Attachment::new(gpu, size, FORMAT, samples);
            let depth = (self.kind == Kind::Multisampled)
                .then(|| Attachment::new(gpu, size, DEPTH_FORMAT, samples));
            let framebuffer = if self.kind == Kind::RenderPass {
                let views = [color.view];
                let info = vk::FramebufferCreateInfo::default()
                    .render_pass(self.render_pass)
                    .attachments(&views)
                    .width(size[0])
                    .height(size[1])
                    .layers(1);
                gpu.device.create_framebuffer(&info, None).unwrap()
            } else {
                vk::Framebuffer::null()
            };
            let info = vk::BufferCreateInfo::default()
                .size(u64::from(size[0] * size[1] * 4))
                .usage(vk::BufferUsageFlags::TRANSFER_DST);
            let buffer = gpu.device.create_buffer(&info, None).unwrap();
            let memory = gpu.allocate(
                gpu.device.get_buffer_memory_requirements(buffer),
                vk::MemoryPropertyFlags::HOST_COHERENT | vk::MemoryPropertyFlags::HOST_CACHED,
            );
            gpu.device.bind_buffer_memory(buffer, memory, 0).unwrap();
            Target {
                size,
                color,
                depth,
                framebuffer,
                buffer,
                memory,
            }
        }
    }

    unsafe fn destroy_target(&mut self) {
        let Some(target) = self.target.take() else {
            return;
        };
        unsafe {
            let device = &self.gpu.device;
            device.destroy_framebuffer(target.framebuffer, None);
            device.destroy_buffer(target.buffer, None);
            device.free_memory(target.memory, None);
            target.color.destroy(self.gpu);
            if let Some(depth) = target.depth {
                depth.destroy(self.gpu);
            }
        }
    }
}

unsafe fn begin_rendering(
    harness: &Harness<'_>,
    target: &Target,
    cb: vk::CommandBuffer,
    background: [u8; 4],
) {
    let device = &harness.gpu.device;
    let clear = vk::ClearValue {
        color: vk::ClearColorValue {
            float32: background.map(|c| f32::from(c) / 255.0),
        },
    };
    let area = vk::Rect2D {
        offset: vk::Offset2D::default(),
        extent: vk::Extent2D {
            width: target.size[0],
            height: target.size[1],
        },
    };
    unsafe {
        if harness.kind == Kind::RenderPass {
            let clear = [clear];
            let info = vk::RenderPassBeginInfo::default()
                .render_pass(harness.render_pass)
                .framebuffer(target.framebuffer)
                .render_area(area)
                .clear_values(&clear);
            device.cmd_begin_render_pass(cb, &info, vk::SubpassContents::INLINE);
            return;
        }
        let color = [vk::RenderingAttachmentInfo::default()
            .image_view(target.color.view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(clear)];
        let depth;
        let mut info = vk::RenderingInfo::default()
            .render_area(area)
            .layer_count(1)
            .color_attachments(&color);
        if let Some(attachment) = &target.depth {
            depth = vk::RenderingAttachmentInfo::default()
                .image_view(attachment.view)
                .image_layout(vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::NONE);
            info = info.depth_attachment(&depth);
        }
        device.cmd_begin_rendering(cb, &info);
    }
}

unsafe fn create_render_pass(device: &ash::Device) -> vk::RenderPass {
    let layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
    let attachments = [vk::AttachmentDescription::default()
        .format(FORMAT)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(layout)
        .final_layout(layout)];
    let references = [vk::AttachmentReference {
        attachment: 0,
        layout,
    }];
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&references)];
    let info = vk::RenderPassCreateInfo::default()
        .attachments(&attachments)
        .subpasses(&subpasses);
    unsafe { device.create_render_pass(&info, None) }.unwrap()
}

impl Drop for Harness<'_> {
    fn drop(&mut self) {
        unsafe {
            self.wait();
            self.destroy_target();
            if let Some(renderer) = self.renderer.take() {
                renderer.destroy();
            }
            let device = &self.gpu.device;
            for frame in &self.frames {
                device.destroy_command_pool(frame.pool, None);
                device.destroy_fence(frame.fence, None);
            }
            device.destroy_render_pass(self.render_pass, None);
        }
    }
}

impl TestRenderer for Harness<'_> {
    fn name(&self) -> String {
        let mode = if self.capabilities().dual_source_blending {
            "dual"
        } else {
            "single"
        };
        format!("{} {mode}", self.gpu.name)
    }

    fn capabilities(&self) -> RendererCapabilities {
        self.renderer.as_ref().unwrap().capabilities()
    }

    fn apply(&mut self, requests: &[TextureRequest]) {
        self.pending.extend_from_slice(requests);
    }

    fn render(&mut self, data: &DrawData, background: [u8; 4]) -> Image {
        self.submit(&[data], background);
        self.read()
    }
}
