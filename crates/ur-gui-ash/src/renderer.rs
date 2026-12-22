use std::collections::HashMap;

use ash::prelude::VkResult;
use ash::vk;
use ur_gui::draw::{
    Changes, DrawCallback, DrawData, RendererCapabilities, ScissorRect,
    shader::{self, TextureInfo, ViewportInfo},
};
use ur_gui::math::Rect;
use ur_gui::texture::{TextureFormat, TextureId, TextureKind, TextureRect, TextureRequest};

use crate::gpu::{Arena, Buffer, Gpu, Image};
use crate::pipeline::create_pipeline;
use crate::{CallbackInfo, RenderCallback, RenderTarget};

/// How a [`Renderer`] is used by the application.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct RendererOptions {
    pub target: RenderTarget,
    /// `TYPE_1` unless the attachments are multisampled. ur-gui does its own antialiasing and
    /// gains nothing from more.
    pub samples: vk::SampleCountFlags,
    /// How many frames the application lets the GPU fall behind, plus one: with 2, it records
    /// a frame while the previous one may still be drawn. See [`Renderer::begin_frame`].
    pub frames_in_flight: usize,
    /// Whether the device was created with the feature `dualSrcBlend`, which the renderer
    /// cannot find out by itself. LCD text needs it.
    pub dual_source_blending: bool,
    /// Used when pipelines are created. May be null.
    pub pipeline_cache: vk::PipelineCache,
}

impl RendererOptions {
    /// For attachments that are not multisampled, two frames in flight and a device without
    /// `dualSrcBlend`.
    pub fn new(target: RenderTarget) -> Self {
        Self {
            target,
            samples: vk::SampleCountFlags::TYPE_1,
            frames_in_flight: 2,
            dual_source_blending: false,
            pipeline_cache: vk::PipelineCache::null(),
        }
    }
}

const PUSH_CONSTANT_STAGES: vk::ShaderStageFlags = vk::ShaderStageFlags::from_raw(
    vk::ShaderStageFlags::VERTEX.as_raw() | vk::ShaderStageFlags::FRAGMENT.as_raw(),
);
const PUSH_CONSTANT_SIZE: u32 = shader::TEXTURE_INFO_OFFSET + size_of::<TextureInfo>() as u32;

/// Textures per descriptor pool. There rarely are more than a few.
const POOL_SIZE: u32 = 64;

/// Staging buffers up to this size are kept for the next upload. New glyphs need far less;
/// what needs more is a new atlas, which is rare.
const KEPT_STAGING_SIZE: usize = 1 << 20;

#[derive(Clone, Copy)]
struct Descriptor {
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
}

struct Texture {
    /// `None` when the application owns it.
    image: Option<(Image, TextureFormat)>,
    descriptor: Descriptor,
    info: TextureInfo,
}

/// Something the GPU may still be using.
enum Garbage {
    Buffer(Buffer),
    Image(Image),
    Descriptor(Descriptor),
    Pipeline(vk::Pipeline),
}

/// What belongs to one of the frames in flight.
struct Frame {
    geometry: Arena,
    staging: Arena,
    /// No longer needed by the frames after this one.
    garbage: Vec<Garbage>,
}

impl Frame {
    fn new() -> Self {
        Self {
            geometry: Arena::new(
                vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::INDEX_BUFFER,
                // Written once and read once, so it is best written to the GPU directly.
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
            ),
            staging: Arena::new(
                vk::BufferUsageFlags::TRANSFER_SRC,
                vk::MemoryPropertyFlags::empty(),
            ),
            garbage: Vec::new(),
        }
    }
}

/// Draws [`DrawData`] with command buffers of the application.
///
/// Call [`destroy`](Self::destroy) in the end; dropping it leaks everything it owns, because
/// it cannot know whether the GPU is done.
pub struct Renderer {
    gpu: Gpu,
    options: RendererOptions,
    capabilities: RendererCapabilities,

    sampler: vk::Sampler,
    set_layout: vk::DescriptorSetLayout,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pools: Vec<vk::DescriptorPool>,

    frames: Vec<Frame>,
    /// Index of the one that is being recorded.
    frame: usize,
    textures: HashMap<TextureId, Texture>,
    next_user_texture: u64,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("options", &self.options)
            .field("capabilities", &self.capabilities)
            .field("textures", &self.textures.len())
            .finish_non_exhaustive()
    }
}

impl Renderer {
    /// # Panics
    ///
    /// If the target has an sRGB format (see the [crate documentation](crate)), or if there
    /// are no frames in flight.
    ///
    /// # Safety
    ///
    /// The arguments have to be valid and belong together, and the options have to be true.
    /// The device must not be destroyed before the renderer.
    pub unsafe fn new(
        instance: &ash::Instance,
        physical_device: vk::PhysicalDevice,
        device: &ash::Device,
        options: RendererOptions,
    ) -> VkResult<Self> {
        check_target(options.target);
        assert!(
            options.frames_in_flight > 0,
            "there are no frames in flight"
        );
        // SAFETY: the caller vouches for the handles.
        let (memory, properties) = unsafe {
            (
                instance.get_physical_device_memory_properties(physical_device),
                instance.get_physical_device_properties(physical_device),
            )
        };
        let mut renderer = Self {
            gpu: Gpu {
                device: device.clone(),
                memory,
            },
            options,
            capabilities: RendererCapabilities {
                dual_source_blending: options.dual_source_blending,
                max_texture_size: properties.limits.max_image_dimension2_d,
            },
            sampler: vk::Sampler::null(),
            set_layout: vk::DescriptorSetLayout::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            pools: Vec::new(),
            frames: (0..options.frames_in_flight)
                .map(|_| Frame::new())
                .collect(),
            frame: 0,
            textures: HashMap::new(),
            next_user_texture: 1,
        };
        // SAFETY: as above, and nothing is in use yet.
        unsafe {
            match renderer.create_objects() {
                Ok(()) => Ok(renderer),
                Err(error) => {
                    renderer.destroy();
                    Err(error)
                }
            }
        }
    }

    unsafe fn create_objects(&mut self) -> VkResult<()> {
        let device = &self.gpu.device;
        let sampler = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            // For textures of the application; those of ur-gui have a single level.
            .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
            .max_lod(vk::LOD_CLAMP_NONE)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
        unsafe {
            self.sampler = device.create_sampler(&sampler, None)?;
            let samplers = [self.sampler];
            let bindings = [
                vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLER)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT)
                    .descriptor_count(1)
                    .immutable_samplers(&samplers),
            ];
            let set_layout = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
            self.set_layout = device.create_descriptor_set_layout(&set_layout, None)?;

            let set_layouts = [self.set_layout];
            let push_constants = [vk::PushConstantRange {
                stage_flags: PUSH_CONSTANT_STAGES,
                offset: 0,
                size: PUSH_CONSTANT_SIZE,
            }];
            let layout = vk::PipelineLayoutCreateInfo::default()
                .set_layouts(&set_layouts)
                .push_constant_ranges(&push_constants);
            self.pipeline_layout = device.create_pipeline_layout(&layout, None)?;
            self.pipeline = self.create_pipeline()?;
        }
        Ok(())
    }

    unsafe fn create_pipeline(&self) -> VkResult<vk::Pipeline> {
        unsafe { self.create_pipeline_for(self.options.target, self.options.samples) }
    }

    /// For drawing into something else with [`render_with`](Self::render_with). It belongs to the
    /// caller.
    pub(crate) unsafe fn create_pipeline_for(
        &self,
        target: RenderTarget,
        samples: vk::SampleCountFlags,
    ) -> VkResult<vk::Pipeline> {
        unsafe {
            create_pipeline(
                &self.gpu.device,
                self.options.pipeline_cache,
                self.pipeline_layout,
                target,
                samples,
                self.options.dual_source_blending,
            )
        }
    }

    /// Destroys everything the renderer owns.
    ///
    /// # Safety
    ///
    /// The GPU must be done with all command buffers the renderer has recorded into.
    pub unsafe fn destroy(mut self) {
        let device = &self.gpu.device;
        // SAFETY: nothing is in use, and null handles are ignored.
        unsafe {
            for frame in &mut self.frames {
                let buffers = [frame.geometry.take(), frame.staging.take()];
                for buffer in buffers.into_iter().flatten() {
                    buffer.destroy(device);
                }
                for garbage in frame.garbage.drain(..) {
                    dispose(device, garbage);
                }
            }
            for texture in self.textures.values() {
                if let Some((image, _)) = &texture.image {
                    image.destroy(device);
                }
            }
            for &pool in &self.pools {
                device.destroy_descriptor_pool(pool, None);
            }
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
            device.destroy_descriptor_set_layout(self.set_layout, None);
            device.destroy_sampler(self.sampler, None);
        }
    }

    pub fn capabilities(&self) -> RendererCapabilities {
        self.capabilities
    }

    /// Draws into another kind of target from now on, such as a swapchain whose format has
    /// changed. Textures are kept.
    ///
    /// # Panics
    ///
    /// If the target has an sRGB format.
    ///
    /// # Safety
    ///
    /// The arguments have to be valid.
    pub unsafe fn set_target(
        &mut self,
        target: RenderTarget,
        samples: vk::SampleCountFlags,
    ) -> VkResult<()> {
        check_target(target);
        let previous = self.options;
        self.options.target = target;
        self.options.samples = samples;
        // SAFETY: the caller vouches for the arguments.
        match unsafe { self.create_pipeline() } {
            Ok(pipeline) => {
                let old = std::mem::replace(&mut self.pipeline, pipeline);
                self.discard(Garbage::Pipeline(old));
                Ok(())
            }
            Err(error) => {
                self.options = previous;
                Err(error)
            }
        }
    }

    /// Starts a frame: takes back what an earlier one has used, and records what the core asks
    /// for to be done with its textures. Call it once per frame, before
    /// [`render`](Self::render), even if there are no requests.
    ///
    /// After an error, textures may be missing, so the renderer can only be destroyed.
    ///
    /// # Panics
    ///
    /// If a request refers to a texture that does not exist, creates one that does, or has the
    /// wrong number of pixels.
    ///
    /// # Safety
    ///
    /// - The GPU must be done with the frame that was started
    ///   [`frames_in_flight`](RendererOptions::frames_in_flight) calls ago. Waiting for its
    ///   fence, as applications do before they use its command buffer again, is enough.
    /// - The command buffer must be recording, outside of a render pass. It has to be
    ///   submitted to the queue that all frames are drawn with, not later than the commands
    ///   that [`render`](Self::render) records.
    pub unsafe fn begin_frame(
        &mut self,
        command_buffer: vk::CommandBuffer,
        requests: &[TextureRequest],
    ) -> VkResult<()> {
        self.frame = (self.frame + 1) % self.frames.len();
        let frame = &mut self.frames[self.frame];
        let large_buffer = frame.staging.take_if_larger(KEPT_STAGING_SIZE);
        frame.garbage.extend(large_buffer.map(Garbage::Buffer));
        for garbage in frame.garbage.drain(..) {
            // SAFETY: the frame that used it last is done.
            unsafe { dispose(&self.gpu.device, garbage) };
        }
        frame.geometry.reset();
        frame.staging.reset();
        if requests.is_empty() {
            return Ok(());
        }

        let mut uploads = Uploads {
            command_buffer,
            written: Vec::new(),
        };
        for request in requests {
            // SAFETY: the caller vouches for the command buffer.
            unsafe { self.apply(&mut uploads, request)? };
        }
        unsafe { uploads.finish(&self.gpu.device) };
        Ok(())
    }

    unsafe fn apply(&mut self, uploads: &mut Uploads, request: &TextureRequest) -> VkResult<()> {
        match request {
            TextureRequest::Create {
                id,
                size,
                format,
                kind,
                pixels,
            } => {
                assert!(!self.textures.contains_key(id), "{id:?} already exists");
                let vk_format = match format {
                    TextureFormat::R8 => vk::Format::R8_UNORM,
                    TextureFormat::Rgba8 => vk::Format::R8G8B8A8_UNORM,
                };
                let image = unsafe { Image::new(&self.gpu, *size, vk_format)? };
                let layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
                let descriptor = match unsafe { self.create_descriptor(image.view, layout) } {
                    Ok(descriptor) => descriptor,
                    Err(error) => {
                        unsafe { image.destroy(&self.gpu.device) };
                        return Err(error);
                    }
                };
                let handle = image.image;
                let texture = Texture {
                    image: Some((image, *format)),
                    descriptor,
                    info: TextureInfo::new(*id, *size, *format, *kind),
                };
                self.textures.insert(*id, texture);
                let rect = TextureRect {
                    x: 0,
                    y: 0,
                    width: size[0],
                    height: size[1],
                };
                let old_layout = vk::ImageLayout::UNDEFINED;
                unsafe { self.upload(uploads, handle, *format, old_layout, rect, pixels) }
            }
            TextureRequest::Update { id, rect, pixels } => {
                let (image, format) = self
                    .textures
                    .get(id)
                    .and_then(|texture| texture.image.as_ref())
                    .unwrap_or_else(|| panic!("there is no {id:?} to update"));
                let (image, format) = (image.image, *format);
                let old_layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
                unsafe { self.upload(uploads, image, format, old_layout, *rect, pixels) }
            }
            TextureRequest::Destroy { id } => {
                let texture = self.textures.remove(id);
                let texture = texture.unwrap_or_else(|| panic!("there is no {id:?} to destroy"));
                self.discard_texture(texture);
                Ok(())
            }
        }
    }

    /// Records a copy to an image, which was in `old_layout` before this frame.
    unsafe fn upload(
        &mut self,
        uploads: &mut Uploads,
        image: vk::Image,
        format: TextureFormat,
        old_layout: vk::ImageLayout,
        rect: TextureRect,
        pixels: &[u8],
    ) -> VkResult<()> {
        let len = rect.width as usize * rect.height as usize * format.bytes_per_pixel();
        assert_eq!(pixels.len(), len, "wrong number of pixels for {rect:?}");
        let device = &self.gpu.device;
        let Frame {
            staging, garbage, ..
        } = &mut self.frames[self.frame];
        unsafe {
            let source = staging.write(&self.gpu, std::iter::once(pixels), |old| {
                garbage.push(Garbage::Buffer(old));
            })?;
            uploads.prepare(device, image, old_layout, rect);
            let region = vk::BufferImageCopy::default()
                .buffer_offset(source.offset)
                .image_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .image_offset(vk::Offset3D {
                    x: rect.x as i32,
                    y: rect.y as i32,
                    z: 0,
                })
                .image_extent(vk::Extent3D {
                    width: rect.width,
                    height: rect.height,
                    depth: 1,
                });
            device.cmd_copy_buffer_to_image(
                uploads.command_buffer,
                source.buffer,
                image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[region],
            );
        }
        Ok(())
    }

    unsafe fn create_descriptor(
        &mut self,
        view: vk::ImageView,
        layout: vk::ImageLayout,
    ) -> VkResult<Descriptor> {
        let descriptor = unsafe { self.allocate_descriptor()? };
        let image_info = [vk::DescriptorImageInfo::default()
            .image_view(view)
            .image_layout(layout)];
        let write = vk::WriteDescriptorSet::default()
            .dst_set(descriptor.set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
            .image_info(&image_info);
        unsafe { self.gpu.device.update_descriptor_sets(&[write], &[]) };
        Ok(descriptor)
    }

    unsafe fn allocate_descriptor(&mut self) -> VkResult<Descriptor> {
        let device = &self.gpu.device;
        let layouts = [self.set_layout];
        let allocate = |pool| {
            let info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts);
            let sets = unsafe { device.allocate_descriptor_sets(&info)? };
            VkResult::Ok(Descriptor { pool, set: sets[0] })
        };
        // The error for a full pool is not the same everywhere, so any will do.
        for &pool in self.pools.iter().rev() {
            if let Ok(descriptor) = allocate(pool) {
                return Ok(descriptor);
            }
        }
        let sizes = [
            vk::DescriptorType::SAMPLED_IMAGE,
            vk::DescriptorType::SAMPLER,
        ]
        .map(|ty| vk::DescriptorPoolSize {
            ty,
            descriptor_count: POOL_SIZE,
        });
        let info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
            .max_sets(POOL_SIZE)
            .pool_sizes(&sizes);
        let pool = unsafe { device.create_descriptor_pool(&info, None)? };
        self.pools.push(pool);
        allocate(pool)
    }

    /// Keeps something until the GPU is done with the current frame.
    fn discard(&mut self, garbage: Garbage) {
        self.frames[self.frame].garbage.push(garbage);
    }

    fn discard_texture(&mut self, texture: Texture) {
        self.discard(Garbage::Descriptor(texture.descriptor));
        if let Some((image, _)) = texture.image {
            self.discard(Garbage::Image(image));
        }
    }

    /// Makes a texture of the application available to draw commands, for example an image or
    /// something it has rendered. `format` says whether it has more than a red channel, which
    /// matters for coverage.
    ///
    /// Color is expected to be premultiplied, and in the encoding of the screen: give images
    /// a format without sRGB conversion.
    ///
    /// # Safety
    ///
    /// The view has to be a 2D color view of an image that is not multisampled and can be
    /// sampled with a linear filter. It must exist, and the image be in the given layout,
    /// whenever the GPU draws with it.
    pub unsafe fn register_texture(
        &mut self,
        view: vk::ImageView,
        layout: vk::ImageLayout,
        format: TextureFormat,
        kind: TextureKind,
    ) -> VkResult<TextureId> {
        let id = TextureId::User(self.next_user_texture);
        // SAFETY: the caller vouches for the view.
        unsafe { self.insert_user_texture(id, view, layout, format, kind)? };
        self.next_user_texture += 1;
        Ok(id)
    }

    /// Puts another texture behind the ID of a registered one, such as a render target that
    /// had to be recreated in a new size.
    ///
    /// # Panics
    ///
    /// If the ID is not a registered texture.
    ///
    /// # Safety
    ///
    /// As for [`register_texture`](Self::register_texture). The view it replaces has to exist
    /// until the GPU is done with the frames that were drawn with it.
    pub unsafe fn replace_texture(
        &mut self,
        id: TextureId,
        view: vk::ImageView,
        layout: vk::ImageLayout,
        format: TextureFormat,
        kind: TextureKind,
    ) -> VkResult<()> {
        assert!(self.is_registered(id), "{id:?} is not registered");
        // SAFETY: the caller vouches for the view.
        unsafe { self.insert_user_texture(id, view, layout, format, kind) }
    }

    /// Forgets a registered texture. Draw commands must not use it any more. Its view has to
    /// exist until the GPU is done with the frames that were drawn with it.
    ///
    /// # Panics
    ///
    /// If the ID is not a registered texture.
    pub fn unregister_texture(&mut self, id: TextureId) {
        assert!(self.is_registered(id), "{id:?} is not registered");
        if let Some(texture) = self.textures.remove(&id) {
            self.discard_texture(texture);
        }
    }

    fn is_registered(&self, id: TextureId) -> bool {
        self.textures.get(&id).is_some_and(|t| t.image.is_none())
    }

    unsafe fn insert_user_texture(
        &mut self,
        id: TextureId,
        view: vk::ImageView,
        layout: vk::ImageLayout,
        format: TextureFormat,
        kind: TextureKind,
    ) -> VkResult<()> {
        let texture = Texture {
            image: None,
            descriptor: unsafe { self.create_descriptor(view, layout)? },
            info: TextureInfo::new(id, [1, 1], format, kind),
        };
        if let Some(previous) = self.textures.insert(id, texture) {
            self.discard_texture(previous);
        }
        Ok(())
    }

    /// Records draw calls. May be called several times per frame, for different targets.
    ///
    /// These are changed and not restored: the graphics pipeline, descriptor set 0, the first
    /// 48 bytes of push constants, vertex buffer 0, the index buffer, viewport 0 and scissor
    /// rectangle 0. No other dynamic state is relied on.
    ///
    /// # Panics
    ///
    /// If a command uses a texture that does not exist.
    ///
    /// # Safety
    ///
    /// The command buffer must be recording, inside a render pass whose attachments are as
    /// the [`RendererOptions`] say and have the size [`DrawData::target_size`]. The commands
    /// belong to the frame that [`begin_frame`](Self::begin_frame) has started.
    pub unsafe fn render(
        &mut self,
        command_buffer: vk::CommandBuffer,
        data: &DrawData,
    ) -> VkResult<()> {
        // SAFETY: passed on to the caller.
        unsafe { self.render_cut(command_buffer, data, data.target_size()) }
    }

    /// The same for a target that may have another size, as that of a window that is being resized.
    /// What does not fit is cut off, and what is left of a larger one is not drawn to.
    ///
    /// # Safety
    ///
    /// As for [`render`](Self::render), except for the size.
    pub unsafe fn render_cut(
        &mut self,
        command_buffer: vk::CommandBuffer,
        data: &DrawData,
        target_size: [u32; 2],
    ) -> VkResult<()> {
        // SAFETY: passed on to the caller.
        unsafe { self.render_with(self.pipeline, command_buffer, data, target_size, None) }
    }

    /// Only draws what has changed, into a target that still has an earlier picture. That takes a
    /// fraction of the time where a GPU is slow or shares its memory with the processor. `changes` is
    /// everything that has [changed](DrawData::changes) since the target was drawn to: an image of a
    /// swapchain is several frames behind, so those of all of them have to be
    /// [added](Changes::add) up.
    ///
    /// `background` is what the target is cleared to in these places first, with premultiplied color.
    ///
    /// The images of a swapchain keep what is in them if they were created without `clipped`, and are
    /// not transitioned from `UNDEFINED`.
    ///
    /// # Safety
    ///
    /// As for [`render`](Self::render). The color attachment has to be the first one of the render
    /// pass.
    pub unsafe fn render_changes(
        &mut self,
        command_buffer: vk::CommandBuffer,
        data: &DrawData,
        changes: &Changes,
        background: [f32; 4],
    ) -> VkResult<()> {
        let areas: Vec<_> = if changes.is_everything() {
            data.scissor(Rect::EVERYTHING).into_iter().collect()
        } else {
            let areas = changes.areas().iter();
            areas.filter_map(|&area| data.scissor(area)).collect()
        };
        if areas.is_empty() {
            return Ok(());
        }
        let clear = vk::ClearAttachment {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            color_attachment: 0,
            clear_value: vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: background,
                },
            },
        };
        let rects: Vec<_> = areas
            .iter()
            .map(|&area| vk::ClearRect {
                rect: to_rect(area),
                base_array_layer: 0,
                layer_count: 1,
            })
            .collect();
        let size = data.target_size();
        // SAFETY: passed on to the caller. The areas are inside of the target.
        unsafe {
            self.gpu
                .device
                .cmd_clear_attachments(command_buffer, &[clear], &rects);
            self.render_with(self.pipeline, command_buffer, data, size, Some(&areas))
        }
    }

    /// `areas` is where to draw, if not everywhere. They do not overlap.
    pub(crate) unsafe fn render_with(
        &mut self,
        pipeline: vk::Pipeline,
        command_buffer: vk::CommandBuffer,
        data: &DrawData,
        target_size: [u32; 2],
        areas: Option<&[ScissorRect]>,
    ) -> VkResult<()> {
        let [width, height] = data.target_size();
        if width == 0 || height == 0 {
            // Minimized.
            return Ok(());
        }
        let lists = data.lists();
        let Frame {
            geometry, garbage, ..
        } = &mut self.frames[self.frame];
        let vertices = lists.iter().map(|l| bytemuck::cast_slice(&l.vertices));
        let indices = lists.iter().map(|l| bytemuck::cast_slice(&l.indices));
        // SAFETY: `begin_frame` has made sure that the GPU is done with the buffers.
        let (vertices, indices) = unsafe {
            let mut replaced = |old| garbage.push(Garbage::Buffer(old));
            (
                geometry.write(&self.gpu, vertices, &mut replaced)?,
                geometry.write(&self.gpu, indices, &mut replaced)?,
            )
        };

        let device = &self.gpu.device;
        let push_constants = |offset, bytes: &[u8]| unsafe {
            device.cmd_push_constants(
                command_buffer,
                self.pipeline_layout,
                PUSH_CONSTANT_STAGES,
                offset,
                bytes,
            );
        };
        let viewport_info = ViewportInfo::y_down(data);
        let set_up = || unsafe {
            let viewport = vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: width as f32,
                height: height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            device.cmd_set_viewport(command_buffer, 0, &[viewport]);
            let bind_point = vk::PipelineBindPoint::GRAPHICS;
            device.cmd_bind_pipeline(command_buffer, bind_point, pipeline);
            push_constants(0, bytemuck::bytes_of(&viewport_info));
            device.cmd_bind_vertex_buffers(
                command_buffer,
                0,
                &[vertices.buffer],
                &[vertices.offset],
            );
            device.cmd_bind_index_buffer(
                command_buffer,
                indices.buffer,
                indices.offset,
                vk::IndexType::UINT16,
            );
        };
        set_up();

        // What the command buffer is set to, as far as it is known.
        let mut scissor: Option<ScissorRect> = None;
        let mut texture: Option<TextureId> = None;
        let (mut first_vertex, mut first_index) = (0, 0);
        for list in lists {
            for cmd in &list.commands {
                if let Some(callback) = &cmd.callback {
                    match callback {
                        DrawCallback::ResetRenderState => set_up(),
                        DrawCallback::Custom(custom) => {
                            if let Some(callback) = custom.downcast_ref::<RenderCallback>() {
                                callback.call(command_buffer, CallbackInfo { data, cmd });
                                (scissor, texture) = (None, None);
                            }
                        }
                    }
                    continue;
                }
                let scissor_rect = data.scissor(cmd.clip_rect);
                let Some(cmd_scissor) = scissor_rect.and_then(|rect| rect.within(target_size))
                else {
                    continue;
                };
                let whole = [cmd_scissor];
                // Several draw calls, but nothing is drawn twice.
                let parts = areas.unwrap_or(&whole).iter();
                let parts = parts.filter_map(|area| area.intersect(cmd_scissor));
                for part in parts {
                    if scissor != Some(part) {
                        scissor = Some(part);
                        unsafe { device.cmd_set_scissor(command_buffer, 0, &[to_rect(part)]) };
                    }
                    if texture != Some(cmd.texture) {
                        texture = Some(cmd.texture);
                        let Some(entry) = self.textures.get(&cmd.texture) else {
                            panic!(
                                "a draw command uses {:?}, which does not exist",
                                cmd.texture
                            );
                        };
                        unsafe {
                            device.cmd_bind_descriptor_sets(
                                command_buffer,
                                vk::PipelineBindPoint::GRAPHICS,
                                self.pipeline_layout,
                                0,
                                &[entry.descriptor.set],
                                &[],
                            );
                        }
                        push_constants(
                            shader::TEXTURE_INFO_OFFSET,
                            bytemuck::bytes_of(&entry.info),
                        );
                    }
                    unsafe {
                        device.cmd_draw_indexed(
                            command_buffer,
                            cmd.index_count,
                            1,
                            first_index + cmd.first_index,
                            (first_vertex + cmd.base_vertex) as i32,
                            0,
                        );
                    }
                }
            }
            first_vertex += list.vertices.len() as u32;
            first_index += list.indices.len() as u32;
        }
        Ok(())
    }
}

fn check_target(target: RenderTarget) {
    assert!(
        !target.is_known_to_be_srgb(),
        "ur-gui blends in the encoding of the screen and cannot draw to an sRGB format. Draw \
         through a view with the UNORM format instead of {target:?}"
    );
}

unsafe fn dispose(device: &ash::Device, garbage: Garbage) {
    unsafe {
        match garbage {
            Garbage::Buffer(buffer) => buffer.destroy(device),
            Garbage::Image(image) => image.destroy(device),
            Garbage::Descriptor(Descriptor { pool, set }) => {
                // It cannot fail, whatever its signature says.
                let _ = device.free_descriptor_sets(pool, &[set]);
            }
            Garbage::Pipeline(pipeline) => device.destroy_pipeline(pipeline, None),
        }
    }
}

/// The copies to images that are being recorded.
struct Uploads {
    command_buffer: vk::CommandBuffer,
    /// The images that were made ready for copies, and what has been written to each since the
    /// last barrier.
    written: Vec<(vk::Image, Vec<TextureRect>)>,
}

impl Uploads {
    /// Makes sure that a rectangle of an image can be written to.
    unsafe fn prepare(
        &mut self,
        device: &ash::Device,
        image: vk::Image,
        old_layout: vk::ImageLayout,
        rect: TextureRect,
    ) {
        let written = self.written.iter_mut().find(|(other, _)| *other == image);
        let (barrier, old_stage) = match written {
            Some((_, rects)) => {
                let overlaps = rects.iter().any(|other| overlap(*other, rect));
                if !overlaps {
                    rects.push(rect);
                    return;
                }
                // The order of copies is only defined with a barrier between them.
                *rects = vec![rect];
                let barrier = vk::ImageMemoryBarrier::default()
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE);
                (barrier, vk::PipelineStageFlags::TRANSFER)
            }
            None => {
                self.written.push((image, vec![rect]));
                // Earlier frames may still be reading it.
                let barrier = vk::ImageMemoryBarrier::default().old_layout(old_layout);
                (barrier, vk::PipelineStageFlags::FRAGMENT_SHADER)
            }
        };
        let barrier = barrier
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
        let new_stage = vk::PipelineStageFlags::TRANSFER;
        unsafe { self.barrier(device, old_stage, new_stage, &[on_image(barrier, image)]) };
    }

    /// Makes the images ready to be drawn with.
    unsafe fn finish(self, device: &ash::Device) {
        let barriers: Vec<_> = self
            .written
            .iter()
            .map(|(image, _)| {
                let barrier = vk::ImageMemoryBarrier::default()
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ);
                on_image(barrier, *image)
            })
            .collect();
        if barriers.is_empty() {
            return;
        }
        let (old_stage, new_stage) = (
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
        );
        unsafe { self.barrier(device, old_stage, new_stage, &barriers) };
    }

    unsafe fn barrier(
        &self,
        device: &ash::Device,
        old_stage: vk::PipelineStageFlags,
        new_stage: vk::PipelineStageFlags,
        barriers: &[vk::ImageMemoryBarrier<'_>],
    ) {
        unsafe {
            device.cmd_pipeline_barrier(
                self.command_buffer,
                old_stage,
                new_stage,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                barriers,
            );
        }
    }
}

/// Completes a barrier for the whole image, which stays with its queue.
fn on_image(barrier: vk::ImageMemoryBarrier<'_>, image: vk::Image) -> vk::ImageMemoryBarrier<'_> {
    barrier
        .image(image)
        .subresource_range(Image::RANGE)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
}

fn overlap(a: TextureRect, b: TextureRect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn to_rect(rect: ScissorRect) -> vk::Rect2D {
    vk::Rect2D {
        offset: vk::Offset2D {
            x: rect.x as i32,
            y: rect.y as i32,
        },
        extent: vk::Extent2D {
            width: rect.width,
            height: rect.height,
        },
    }
}
