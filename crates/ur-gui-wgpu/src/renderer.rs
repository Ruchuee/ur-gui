use std::collections::HashMap;
use std::mem::size_of;

use ur_gui::draw::{
    DrawBuffers, DrawCallback, DrawData, RendererCapabilities, ScissorRect, Vertex,
    shader::{self, TextureInfo},
};
use ur_gui::texture::{TextureFormat, TextureId, TextureKind, TextureRequest};
use wgpu::util::{BufferInitDescriptor, DeviceExt};

use crate::{CallbackInfo, RenderCallback};

/// What the render passes look like that a [`Renderer`] draws into.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RendererOptions {
    /// The format of the color attachment. Must not be an sRGB format.
    pub target_format: wgpu::TextureFormat,
    /// 1 unless the attachments are multisampled. ur-gui does its own antialiasing and gains
    /// nothing from more.
    pub sample_count: u32,
    /// The format of the depth and stencil attachment, if there is one. It is neither read
    /// nor written.
    pub depth_stencil_format: Option<wgpu::TextureFormat>,
    /// Use dual-source blending when the device has it. There is no reason to turn it off
    /// other than testing.
    pub dual_source_blending: bool,
}

impl RendererOptions {
    /// For a render pass with one color attachment and nothing else.
    pub fn new(target_format: wgpu::TextureFormat) -> Self {
        Self {
            target_format,
            sample_count: 1,
            depth_stencil_format: None,
            dual_source_blending: true,
        }
    }
}

/// Uniform `Viewport` of the shader.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Viewport {
    scale: [f32; 2],
    offset: [f32; 2],
    gamma: f32,
    contrast: f32,
    padding: [f32; 2],
}

impl Viewport {
    fn new(data: &DrawData) -> Self {
        // From the rounded size, so that a logical pixel is exactly `scale` physical ones.
        let [width, height] = data.target_size().map(|v| v as f32);
        let scale = [2.0 * data.scale / width, -2.0 * data.scale / height];
        Self {
            scale,
            offset: [-1.0 - data.pos.x * scale[0], 1.0 - data.pos.y * scale[1]],
            gamma: data.text_gamma.gamma,
            contrast: data.text_gamma.contrast,
            padding: [0.0; 2],
        }
    }
}

/// A buffer that is replaced by a larger one when it gets too small.
struct GrowingBuffer {
    label: &'static str,
    usage: wgpu::BufferUsages,
    buffer: Option<wgpu::Buffer>,
}

impl GrowingBuffer {
    fn new(label: &'static str, usage: wgpu::BufferUsages) -> Self {
        Self {
            label,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            buffer: None,
        }
    }

    /// Uploads the parts one after another and returns the buffer they are in.
    fn write<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        parts: impl Iterator<Item = &'a [u8]> + Clone,
    ) -> Option<&wgpu::Buffer> {
        let used: usize = parts.clone().map(<[u8]>::len).sum();
        // Copies are made in units of 4 bytes, which an odd number of indices is not.
        let len = used.next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT as usize) as u64;
        let size = wgpu::BufferSize::new(len)?;
        if self.buffer.as_ref().is_none_or(|b| b.size() < len) {
            // With room to spare, or an animation would replace it every frame.
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: (len + len / 2).next_multiple_of(4096),
                usage: self.usage,
                mapped_at_creation: false,
            }));
        }
        let buffer = self.buffer.as_ref()?;
        let mut view = queue.write_buffer_with(buffer, 0, size)?;
        let mut start = 0;
        for part in parts {
            view.slice(start..start + part.len()).copy_from_slice(part);
            start += part.len();
        }
        view.slice(start..).fill(0);
        Some(buffer)
    }
}

struct Texture {
    /// `None` when the application owns it.
    texture: Option<(wgpu::Texture, TextureFormat)>,
    bind_group: wgpu::BindGroup,
}

/// Draws [`DrawData`] into render passes of the application.
///
/// It keeps handles to the device and the queue, uploads geometry and textures through the
/// queue, and never submits anything itself.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    capabilities: RendererCapabilities,

    pipeline: wgpu::RenderPipeline,
    viewport_buffer: wgpu::Buffer,
    viewport_group: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,

    vertices: GrowingBuffer,
    indices: GrowingBuffer,
    textures: HashMap<TextureId, Texture>,
    next_user_texture: u64,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("capabilities", &self.capabilities)
            .field("textures", &self.textures.len())
            .finish_non_exhaustive()
    }
}

impl Renderer {
    /// # Panics
    ///
    /// If the target has an sRGB format; see the [crate documentation](crate).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, options: RendererOptions) -> Self {
        let linear_format = options.target_format.remove_srgb_suffix();
        assert!(
            options.target_format == linear_format,
            "ur-gui blends in the encoding of the screen and cannot draw to {:?}. Draw through \
             a view with the format {linear_format:?}",
            options.target_format
        );
        let dual_source_blending = options.dual_source_blending
            && device
                .features()
                .contains(wgpu::Features::DUAL_SOURCE_BLENDING);

        let uniform = |binding, visibility, size| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size),
            },
            count: None,
        };
        let viewport_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ur-gui viewport"),
            entries: &[
                uniform(
                    0,
                    wgpu::ShaderStages::VERTEX_FRAGMENT,
                    size_of::<Viewport>() as u64,
                ),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ur-gui texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                uniform(
                    1,
                    wgpu::ShaderStages::FRAGMENT,
                    size_of::<TextureInfo>() as u64,
                ),
            ],
        });

        let viewport_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ur-gui viewport"),
            size: size_of::<Viewport>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ur-gui"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            // For textures of the application; those of ur-gui have a single level.
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let viewport_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ur-gui viewport"),
            layout: &viewport_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: viewport_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let pipeline = create_pipeline(
            device,
            &options,
            &[Some(&viewport_layout), Some(&texture_layout)],
            dual_source_blending,
        );
        Self {
            device: device.clone(),
            queue: queue.clone(),
            capabilities: RendererCapabilities {
                dual_source_blending,
                max_texture_size: device.limits().max_texture_dimension_2d,
            },
            pipeline,
            viewport_buffer,
            viewport_group,
            texture_layout,
            vertices: GrowingBuffer::new("ur-gui vertices", wgpu::BufferUsages::VERTEX),
            indices: GrowingBuffer::new("ur-gui indices", wgpu::BufferUsages::INDEX),
            textures: HashMap::new(),
            next_user_texture: 1,
        }
    }

    pub fn capabilities(&self) -> RendererCapabilities {
        self.capabilities
    }

    /// Creates, updates or destroys a texture of the core. Apply all requests of a frame, in
    /// order, before drawing it.
    ///
    /// # Panics
    ///
    /// If a request refers to a texture that does not exist or creates one that does.
    pub fn apply(&mut self, request: &TextureRequest) {
        match request {
            TextureRequest::Create {
                id,
                size,
                format,
                kind,
                pixels,
            } => {
                let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("ur-gui texture"),
                    size: extent(*size),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: match format {
                        TextureFormat::R8 => wgpu::TextureFormat::R8Unorm,
                        TextureFormat::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
                    },
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    texture_binding_view_dimension: None,
                    view_formats: &[],
                });
                self.write_texture(&texture, *format, [0, 0], *size, pixels);
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let bind_group =
                    self.bind_texture(&view, TextureInfo::new(*id, *size, *format, *kind));
                let entry = Texture {
                    texture: Some((texture, *format)),
                    bind_group,
                };
                let previous = self.textures.insert(*id, entry);
                assert!(previous.is_none(), "{id:?} already exists");
            }
            TextureRequest::Update { id, rect, pixels } => {
                let (texture, format) = self
                    .textures
                    .get(id)
                    .and_then(|t| t.texture.as_ref())
                    .unwrap_or_else(|| panic!("there is no {id:?} to update"));
                let (origin, size) = ([rect.x, rect.y], [rect.width, rect.height]);
                self.write_texture(texture, *format, origin, size, pixels);
            }
            TextureRequest::Destroy { id } => {
                let texture = self.textures.remove(id);
                assert!(texture.is_some(), "there is no {id:?} to destroy");
            }
        }
    }

    fn write_texture(
        &self,
        texture: &wgpu::Texture,
        format: TextureFormat,
        [x, y]: [u32; 2],
        size: [u32; 2],
        pixels: &[u8],
    ) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x, y, z: 0 },
                ..texture.as_image_copy()
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size[0] * format.bytes_per_pixel() as u32),
                rows_per_image: None,
            },
            extent(size),
        );
    }

    fn bind_texture(&self, view: &wgpu::TextureView, info: TextureInfo) -> wgpu::BindGroup {
        let info = self.device.create_buffer_init(&BufferInitDescriptor {
            label: Some("ur-gui texture info"),
            contents: bytemuck::bytes_of(&info),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ur-gui texture"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: info.as_entire_binding(),
                },
            ],
        })
    }

    /// Makes a texture of the application available to draw commands, for example an image or
    /// something it has rendered. It has to be a filterable 2D texture that is not
    /// multisampled.
    ///
    /// Color is expected to be premultiplied, and in the encoding of the screen: give images
    /// a format without sRGB conversion.
    pub fn register_texture(&mut self, view: &wgpu::TextureView, kind: TextureKind) -> TextureId {
        let id = TextureId::User(self.next_user_texture);
        self.next_user_texture += 1;
        self.insert_user_texture(id, view, kind);
        id
    }

    /// Puts another texture behind the ID of a registered one, such as a render target that
    /// had to be recreated in a new size.
    ///
    /// # Panics
    ///
    /// If the ID is not a registered texture.
    pub fn replace_texture(&mut self, id: TextureId, view: &wgpu::TextureView, kind: TextureKind) {
        assert!(self.is_registered(id), "{id:?} is not registered");
        self.insert_user_texture(id, view, kind);
    }

    /// Forgets a registered texture. Draw commands must not use it any more.
    ///
    /// # Panics
    ///
    /// If the ID is not a registered texture.
    pub fn unregister_texture(&mut self, id: TextureId) {
        assert!(self.is_registered(id), "{id:?} is not registered");
        self.textures.remove(&id);
    }

    fn is_registered(&self, id: TextureId) -> bool {
        self.textures.get(&id).is_some_and(|t| t.texture.is_none())
    }

    fn insert_user_texture(&mut self, id: TextureId, view: &wgpu::TextureView, kind: TextureKind) {
        let format = match view.texture().format().components() {
            1 => TextureFormat::R8,
            _ => TextureFormat::Rgba8,
        };
        let entry = Texture {
            texture: None,
            bind_group: self.bind_texture(view, TextureInfo::new(id, [1, 1], format, kind)),
        };
        self.textures.insert(id, entry);
    }

    /// Records draw calls into a pass whose attachments are as the [`RendererOptions`] say
    /// and have the size [`DrawData::target_size`].
    ///
    /// Submit the pass before the next call: every call writes to the same buffers, and wgpu
    /// makes all writes before it runs the commands of a submission.
    ///
    /// The pass is left with the pipeline, the bind groups 0 and 1, vertex buffer 0, the index
    /// buffer, the viewport and the scissor rectangle changed.
    ///
    /// # Panics
    ///
    /// If a command uses a texture that does not exist.
    pub fn render(&mut self, data: &DrawData, pass: &mut wgpu::RenderPass<'_>) {
        let [width, height] = data.target_size();
        if width == 0 || height == 0 {
            // Minimized.
            return;
        }
        let lists = data.lists();
        self.queue.write_buffer(
            &self.viewport_buffer,
            0,
            bytemuck::bytes_of(&Viewport::new(data)),
        );
        let vertices = lists.iter().map(|l| bytemuck::cast_slice(&l.vertices));
        let indices = lists.iter().map(|l| bytemuck::cast_slice(&l.indices));
        // There may be no geometry but still callbacks.
        let vertices = self.vertices.write(&self.device, &self.queue, vertices);
        let indices = self.indices.write(&self.device, &self.queue, indices);

        let set_up = |pass: &mut wgpu::RenderPass<'_>| {
            pass.set_viewport(0.0, 0.0, width as f32, height as f32, 0.0, 1.0);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.viewport_group, &[]);
            if let (Some(vertices), Some(indices)) = (vertices, indices) {
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint16);
            }
        };
        set_up(pass);

        // What the pass is set to, as far as it is known.
        let mut scissor: Option<ScissorRect> = None;
        let mut texture: Option<TextureId> = None;
        let (mut first_vertex, mut first_index) = (0, 0);
        for list in lists {
            for cmd in &list.commands {
                if let Some(callback) = &cmd.callback {
                    match callback {
                        DrawCallback::ResetRenderState => set_up(pass),
                        DrawCallback::Custom(custom) => {
                            if let Some(callback) = custom.downcast_ref::<RenderCallback>() {
                                callback.call(pass, CallbackInfo { data, cmd });
                                (scissor, texture) = (None, None);
                            }
                        }
                    }
                    continue;
                }
                let Some(cmd_scissor) = data.scissor(cmd.clip_rect) else {
                    continue;
                };
                if scissor != Some(cmd_scissor) {
                    scissor = Some(cmd_scissor);
                    let ScissorRect {
                        x,
                        y,
                        width,
                        height,
                    } = cmd_scissor;
                    pass.set_scissor_rect(x, y, width, height);
                }
                if texture != Some(cmd.texture) {
                    texture = Some(cmd.texture);
                    let Some(entry) = self.textures.get(&cmd.texture) else {
                        panic!(
                            "a draw command uses {:?}, which does not exist",
                            cmd.texture
                        );
                    };
                    pass.set_bind_group(1, &entry.bind_group, &[]);
                }
                let start = first_index + cmd.first_index;
                let base_vertex = first_vertex + cmd.base_vertex;
                pass.draw_indexed(start..start + cmd.index_count, base_vertex as i32, 0..1);
            }
            let DrawBuffers {
                vertices, indices, ..
            } = list;
            first_vertex += vertices.len() as u32;
            first_index += indices.len() as u32;
        }
    }
}

fn extent([width, height]: [u32; 2]) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    options: &RendererOptions,
    bind_group_layouts: &[Option<&wgpu::BindGroupLayout>],
    dual_source_blending: bool,
) -> wgpu::RenderPipeline {
    let (source, color_mask, alpha_mask) = if dual_source_blending {
        (
            shader::WGSL_DUAL_SOURCE,
            wgpu::BlendFactor::OneMinusSrc1,
            wgpu::BlendFactor::OneMinusSrc1Alpha,
        )
    } else {
        (
            shader::WGSL_SINGLE_SOURCE,
            wgpu::BlendFactor::OneMinusSrcAlpha,
            wgpu::BlendFactor::OneMinusSrcAlpha,
        )
    };
    let blend = |dst_factor| wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor,
        operation: wgpu::BlendOperation::Add,
    };
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ur-gui"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("ur-gui"),
        bind_group_layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ur-gui"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vertex_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x2,
                    1 => Float32x2,
                    2 => Unorm8x4,
                ],
            })],
        },
        // Both sides of triangles are drawn.
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: options
            .depth_stencil_format
            .map(|format| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
        multisample: wgpu::MultisampleState {
            count: options.sample_count,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fragment_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: options.target_format,
                blend: Some(wgpu::BlendState {
                    color: blend(color_mask),
                    alpha: blend(alpha_mask),
                }),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
