//! Compares the renderer with the software renderer, which defines what is right, on every
//! graphics adapter of this machine.

use std::sync::{Arc, LazyLock};

use ur_gui::draw::{DrawCallback, DrawData, DrawList, DrawShared, Painter};
use ur_gui::math::Color;
use ur_gui::texture::{TextureFormat, TextureId, TextureKind, TextureRect, TextureRequest};
use ur_gui_test::{Image, Scene, SoftwareRenderer, Tolerance, check_same};
use ur_gui_wgpu::{RenderCallback, Renderer, RendererOptions};
use wgpu::util::DeviceExt;

/// GPUs may round positions, texture coordinates and filter weights a little differently.
const TOLERANCE: Tolerance = Tolerance {
    channel: 3,
    pixels: 4,
};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct Gpu {
    name: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Gpu {
    /// A device on each adapter.
    ///
    /// # Panics
    ///
    /// If there is none. Mesa's lavapipe is one that works without a graphics card.
    fn all() -> Vec<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
        });
        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY));
        assert!(!adapters.is_empty(), "there is no graphics adapter");
        adapters
            .into_iter()
            .map(|adapter| {
                let descriptor = wgpu::DeviceDescriptor {
                    required_features: adapter.features() & wgpu::Features::DUAL_SOURCE_BLENDING,
                    ..Default::default()
                };
                let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))
                    .expect("could not create a device");
                let info = adapter.get_info();
                Self {
                    name: format!("{} ({:?})", info.name, info.backend),
                    device,
                    queue,
                }
            })
            .collect()
    }

    /// Draws into a new texture and reads it back.
    fn render(&self, renderer: &mut Renderer, data: &DrawData, background: [u8; 4]) -> Image {
        let [width, height] = data.target_size();
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            texture_binding_view_dimension: None,
            view_formats: &[],
        });
        let bytes_per_row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(bytes_per_row * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let [r, g, b, a] = background.map(|c| f64::from(c) / 255.0);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.create_view(&Default::default()),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        renderer.render(data, &mut pass);
        drop(pass);
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: None,
                },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);

        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| {
            result.expect("could not map the buffer");
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device is lost");
        let bytes = slice.get_mapped_range().expect("could not map the buffer");
        let mut image = Image::new(width, height, [0; 4]);
        let rows = image.pixels.chunks_exact_mut(width as usize);
        for (row, source) in rows.zip(bytes.chunks_exact(bytes_per_row as usize)) {
            row.copy_from_slice(&source.as_chunks::<4>().0[..width as usize]);
        }
        image
    }
}

/// What the software renderer makes of it.
fn reference(requests: &[TextureRequest], data: &DrawData, background: [u8; 4]) -> Image {
    let mut renderer = SoftwareRenderer::new();
    for request in requests {
        renderer.apply(request);
    }
    let [width, height] = data.target_size();
    let mut image = Image::new(width, height, background);
    renderer.render(data, &mut image);
    image
}

/// Runs a test on all adapters at once.
fn on_every_gpu(test: impl Fn(&Gpu) + Sync) {
    static GPUS: LazyLock<Vec<Gpu>> = LazyLock::new(Gpu::all);
    std::thread::scope(|scope| {
        for gpu in GPUS.iter() {
            scope.spawn(|| test(gpu));
        }
    });
}

/// With and without dual-source blending.
fn both_options() -> [RendererOptions; 2] {
    [true, false].map(|dual_source_blending| {
        let mut options = RendererOptions::new(FORMAT);
        options.dual_source_blending = dual_source_blending;
        options
    })
}

fn draw_data(shared: &mut DrawShared, size: [f32; 2], draw: impl Fn(&mut Painter<'_>)) -> DrawData {
    let mut list = DrawList::new(shared, 1.0);
    draw(&mut Painter::new(&mut list, shared));
    let mut data = DrawData::default();
    data.begin([0.0, 0.0], size, 1.0);
    data.add_list(&mut list);
    data
}

#[test]
fn scenes() {
    let scenes: Vec<_> = Scene::ALL
        .iter()
        .flat_map(|scene| Scene::DENSITIES.map(|density| (scene, density)))
        .map(|(scene, (suffix, density))| {
            let (requests, data) = scene.build(density);
            let expected = reference(&requests, &data, Scene::BACKGROUND);
            (format!("{}@{suffix}", scene.name), requests, data, expected)
        })
        .collect();
    on_every_gpu(|gpu| {
        let mut failures = Vec::new();
        for options in both_options() {
            let mode = if options.dual_source_blending {
                "dual"
            } else {
                "single"
            };
            let mut renderer = Renderer::new(&gpu.device, &gpu.queue, options);
            for (name, requests, data, expected) in &scenes {
                for request in requests {
                    renderer.apply(request);
                }
                let actual = gpu.render(&mut renderer, data, Scene::BACKGROUND);
                let name = format!("{} {mode} {name}", gpu.name);
                failures.extend(check_same(&name, expected, &actual, TOLERANCE).err());
                for request in requests {
                    if let TextureRequest::Create { id, .. } = request {
                        renderer.apply(&TextureRequest::Destroy { id: *id });
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

/// Part of a larger space, at a fractional scale, on a target that is not opaque.
#[test]
fn offset_viewport_and_transparent_target() {
    let mut shared = DrawShared::new();
    let mut requests = Vec::new();
    shared.texture().take_requests(&mut requests);
    let mut list = DrawList::new(&shared, 1.25);
    let mut p = Painter::new(&mut list, &mut shared);
    p.circle([330.0, -170.0], 25.0)
        .fill(Color::rgba(1.0, 0.5, 0.2, 0.6));
    p.with_clip_rect(([310.4, -190.0], [350.0, -160.7]), |p| {
        p.rect(([300.0, -200.0], [400.0, -100.0]))
            .fill(Color::rgba(0.2, 0.5, 1.0, 0.5));
    });
    let mut data = DrawData::default();
    data.begin([300.0, -200.0], [61.0, 57.0], 1.25);
    data.add_list(&mut list);

    let background = [10, 0, 20, 40];
    let expected = reference(&requests, &data, background);
    on_every_gpu(|gpu| {
        for options in both_options() {
            let mut renderer = Renderer::new(&gpu.device, &gpu.queue, options);
            requests.iter().for_each(|r| renderer.apply(r));
            let actual = gpu.render(&mut renderer, &data, background);
            let name = format!("{} offset", gpu.name);
            check_same(&name, &expected, &actual, TOLERANCE).unwrap();
        }
    });
}

/// Coverage that differs between the channels, as LCD text has, and a partial update.
#[test]
fn coverage_per_channel_and_updates() {
    let id = TextureId::Managed(40);
    let pixels: Vec<u8> = (0..16 * 16 * 4).map(|i| (i * 37 % 256) as u8).collect();
    let mut shared = DrawShared::new();
    let mut requests = Vec::new();
    shared.texture().take_requests(&mut requests);
    requests.push(TextureRequest::Create {
        id,
        size: [16, 16],
        format: TextureFormat::Rgba8,
        kind: TextureKind::Coverage,
        pixels: pixels.into(),
    });
    // Narrower than the alignment that copies from a buffer would need.
    requests.push(TextureRequest::Update {
        id,
        rect: TextureRect {
            x: 3,
            y: 5,
            width: 7,
            height: 4,
        },
        pixels: [255, 0, 128, 9].repeat(7 * 4).into(),
    });
    let data = draw_data(&mut shared, [48.0, 48.0], |p| {
        p.image(id, ([8.0, 8.0], [40.0, 40.0]))
            .tint(Color::rgba(1.0, 0.8, 0.3, 0.9))
            .draw();
    });

    let expected = reference(&requests, &data, Scene::BACKGROUND);
    on_every_gpu(|gpu| {
        let mut renderer = Renderer::new(&gpu.device, &gpu.queue, RendererOptions::new(FORMAT));
        if !renderer.capabilities().dual_source_blending {
            return;
        }
        requests.iter().for_each(|r| renderer.apply(r));
        let actual = gpu.render(&mut renderer, &data, Scene::BACKGROUND);
        check_same(
            &format!("{} channels", gpu.name),
            &expected,
            &actual,
            TOLERANCE,
        )
        .unwrap();
    });
}

fn solid_view(gpu: &Gpu, color: [u8; 4]) -> wgpu::TextureView {
    let texture = gpu.device.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            texture_binding_view_dimension: None,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &color,
    );
    texture.create_view(&Default::default())
}

#[test]
fn registered_textures() {
    on_every_gpu(|gpu| {
        let mut shared = DrawShared::new();
        let mut renderer = Renderer::new(&gpu.device, &gpu.queue, RendererOptions::new(FORMAT));
        let (red, green) = (
            solid_view(gpu, [255, 0, 0, 255]),
            solid_view(gpu, [0, 255, 0, 255]),
        );
        let a = renderer.register_texture(&red, TextureKind::Color);
        let b = renderer.register_texture(&red, TextureKind::Color);
        assert_ne!(a, b);
        renderer.replace_texture(b, &green, TextureKind::Color);
        let data = draw_data(&mut shared, [20.0, 10.0], |p| {
            p.image(a, ([0.0, 0.0], [10.0, 10.0])).draw();
            p.image(b, ([10.0, 0.0], [20.0, 10.0])).draw();
        });
        let image = gpu.render(&mut renderer, &data, [0; 4]);
        assert_eq!(image.get(5, 5), [255, 0, 0, 255]);
        assert_eq!(image.get(15, 5), [0, 255, 0, 255]);
        renderer.unregister_texture(a);
    });
}

/// A callback draws with its own pipeline and scissor rectangle, and what follows is not
/// affected.
#[test]
fn callbacks() {
    const SHADER: &str = "
        @vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
            return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
        }
        @fragment fn fragment() -> @location(0) vec4<f32> {
            return vec4<f32>(0.0, 1.0, 0.0, 1.0);
        }";
    on_every_gpu(|gpu| {
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: None,
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: None,
                    compilation_options: Default::default(),
                    targets: &[Some(FORMAT.into())],
                }),
                multiview_mask: None,
                cache: None,
            });
        let mut shared = DrawShared::new();
        let data = draw_data(&mut shared, [40.0, 20.0], |p| {
            p.rect(([0.0, 0.0], [40.0, 20.0]))
                .fill(Color::rgba(1.0, 0.0, 0.0, 1.0));
            let pipeline = pipeline.clone();
            p.with_clip_rect(([0.0, 0.0], [20.0, 20.0]), |p| {
                p.callback(RenderCallback::new(move |pass, info| {
                    let area = info.data.scissor(info.cmd.clip_rect).unwrap();
                    pass.set_scissor_rect(area.x, area.y, area.width, area.height);
                    pass.set_viewport(0.0, 0.0, 10.0, 20.0, 0.0, 1.0);
                    pass.set_pipeline(&pipeline);
                    pass.draw(0..3, 0..1);
                }));
            });
            p.callback(DrawCallback::Custom(Arc::new("not for this renderer")));
            p.callback(DrawCallback::ResetRenderState);
            p.rect(([30.0, 0.0], [40.0, 20.0]))
                .fill(Color::rgba(0.0, 0.0, 1.0, 1.0));
        });
        let mut renderer = Renderer::new(&gpu.device, &gpu.queue, RendererOptions::new(FORMAT));
        let mut requests = Vec::new();
        shared.texture().take_requests(&mut requests);
        requests.iter().for_each(|r| renderer.apply(r));
        let image = gpu.render(&mut renderer, &data, [0; 4]);
        for (x, color) in [
            (5, [0, 255, 0, 255]),
            (15, [255, 0, 0, 255]),
            (25, [255, 0, 0, 255]),
            (35, [0, 0, 255, 255]),
        ] {
            assert_eq!(image.get(x, 10), color, "{} at {x}", gpu.name);
        }
    });
}

/// A pass of an application that has more attachments than ur-gui needs.
#[test]
fn multisampling_and_depth() {
    let (requests, data) = Scene::ALL[0].build(1.0);
    on_every_gpu(|gpu| {
        let mut options = RendererOptions::new(FORMAT);
        options.sample_count = 4;
        options.depth_stencil_format = Some(wgpu::TextureFormat::Depth24PlusStencil8);
        let mut renderer = Renderer::new(&gpu.device, &gpu.queue, options);
        requests.iter().for_each(|r| renderer.apply(r));

        let [width, height] = data.target_size();
        let [color, depth] = [FORMAT, wgpu::TextureFormat::Depth24PlusStencil8].map(|format| {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 4,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                texture_binding_view_dimension: None,
                view_formats: &[],
            });
            texture.create_view(&Default::default())
        });
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color,
                depth_slice: None,
                resolve_target: None,
                ops: Default::default(),
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                // Read-only, which a pipeline that writes would not be allowed in.
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        renderer.render(&data, &mut pass);
        drop(pass);
        gpu.queue.submit([encoder.finish()]);
        let error = pollster::block_on(scope.pop());
        assert!(error.is_none(), "{}: {error:?}", gpu.name);
    });
}

#[test]
#[should_panic(expected = "a scoped thread panicked")]
fn srgb_targets_are_refused() {
    on_every_gpu(|gpu| {
        let options = RendererOptions::new(wgpu::TextureFormat::Rgba8UnormSrgb);
        Renderer::new(&gpu.device, &gpu.queue, options);
    });
}
