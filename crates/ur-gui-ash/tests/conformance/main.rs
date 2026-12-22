//! Compares the renderer with the software renderer, which defines what is right, on every
//! Vulkan device of this machine.
//!
//! With the Khronos validation layer installed, every use of Vulkan that it does not accept
//! fails the tests. Set `VK_ADD_LAYER_PATH` if it is not where the loader looks.

mod gpu;

use std::sync::Arc;

use ash::vk;
use gpu::{FORMAT, Harness, Kind, on_every_gpu, on_own_gpus, solid_image};
use ur_gui::draw::{DrawCallback, DrawData, DrawList, DrawShared, Painter};
use ur_gui::input::MouseButton;
use ur_gui::math::Color;
use ur_gui::texture::{TextureFormat, TextureKind, TextureRequest};
use ur_gui_ash::{RenderCallback, RenderTarget};
use ur_gui_test::conformance::{self, TOLERANCE, TestRenderer, draw_data};
use ur_gui_test::{Image, Scene, SoftwareRenderer, check_same, fonts};

fn destroy(request: &TextureRequest) -> TextureRequest {
    match request {
        TextureRequest::Create { id, .. } => TextureRequest::Destroy { id: *id },
        _ => panic!("the texture is not new"),
    }
}

/// Runs one of the shared tests with both kinds of targets, and with and without dual-source
/// blending.
fn conforms(test: impl Fn(&mut dyn TestRenderer) + Sync) {
    on_every_gpu(|gpu| {
        test(&mut Harness::new(gpu, Kind::Dynamic, true));
        test(&mut Harness::new(gpu, Kind::RenderPass, false));
    });
}

#[test]
fn scenes() {
    conforms(conformance::scenes);
}

#[test]
fn offset_viewport_and_transparent_target() {
    conforms(conformance::offset_viewport_and_transparent_target);
}

#[test]
fn coverage_per_channel_and_updates() {
    conforms(conformance::coverage_per_channel_and_updates);
}

/// The GPU is several frames behind while buffers and the atlas are replaced by larger ones,
/// the atlas is updated and the target is another one.
#[test]
fn frames_in_flight() {
    on_every_gpu(|gpu| {
        let mut harness = Harness::new(gpu, Kind::Dynamic, true);
        let mut shared = DrawShared::new();
        shared.set_renderer(harness.capabilities());
        fonts::load_fonts(shared.fonts_mut());
        let mut list = DrawList::new(&shared, 1.0);
        let (mut first, mut second) = (DrawData::default(), DrawData::default());
        let (mut all_requests, mut requests) = (Vec::new(), Vec::new());
        for frame in 0..24u32 {
            shared.begin_frame();
            // More to draw and new glyphs in every frame, and all of it again.
            for (data, x) in [(&mut first, 0.0), (&mut second, 150.0)] {
                list.reset(&shared, 1.0);
                let mut p = Painter::new(&mut list, &mut shared);
                for i in 0..=frame {
                    let size = 10.0 + 2.0 * i as f32;
                    p.text([x + 4.0, 6.0 * i as f32], "Hamburgefonts 0123456789")
                        .size(size)
                        .fill(Color::rgba(1.0, 0.9, 0.5, 0.8));
                    for j in 0..40 {
                        let center = [x + 3.5 * j as f32, 200.0 + 4.0 * i as f32];
                        p.circle(center, 6.0).fill(Color::rgba(0.2, 0.5, 1.0, 0.3));
                    }
                }
                data.begin([0.0, 0.0], [300.0, 300.0], 1.0);
                data.add_list(&mut list);
            }
            requests.clear();
            shared.take_texture_requests(&mut requests);
            harness.apply(&requests);
            all_requests.append(&mut requests);
            if frame == 12 {
                let (target, samples) =
                    (RenderTarget::dynamic(FORMAT), vk::SampleCountFlags::TYPE_1);
                unsafe { harness.renderer().set_target(target, samples) }.unwrap();
            }
            harness.submit(&[&first, &second], Scene::BACKGROUND);
        }
        assert!(all_requests.len() > 100, "the atlas was hardly used");

        let mut software = SoftwareRenderer::new();
        all_requests.iter().for_each(|r| software.apply(r));
        let mut expected = Image::new(300, 300, Scene::BACKGROUND);
        software.render(&first, &mut expected);
        software.render(&second, &mut expected);
        let name = format!("{} frames", gpu.name);
        check_same(&name, &expected, &harness.read(), TOLERANCE).unwrap();
    });
}

/// Goes from one picture to the next by drawing only what has changed.
#[test]
fn changes_only() {
    const SIZE: [f32; 2] = [420.0, 300.0];
    on_every_gpu(|gpu| {
        for (kind, dual) in [(Kind::Dynamic, true), (Kind::RenderPass, false)] {
            let mut harness = Harness::new(gpu, kind, dual);
            let mut ui = ur_gui_test::Harness::new(SIZE, 1.25);
            *ui.ctx.style_mut() = ur_gui::style::Style::dark();
            ui.ctx.config_mut().track_changes = true;
            ui.ctx.set_renderer(harness.capabilities());
            let mut text = "Some text".to_owned();
            let mut partial = 0;
            let mut last: Option<DrawData> = None;
            for step in 0..60 {
                // New glyphs would be a reason to draw everything.
                ui.frame(|ui| changing(ui, &mut text, step));
                harness.apply(&ui.ctx.output().texture_requests);
            }
            for step in 0..60 {
                match step {
                    0..10 => {}
                    10..30 => ui.move_mouse([20.0 + 9.0 * step as f32, 10.0 + 6.0 * step as f32]),
                    30 => ui.move_mouse([60.0, 100.0]),
                    31 => ui.press(MouseButton::Left),
                    32 => ui.release(MouseButton::Left),
                    33..40 => ui.type_text("a"),
                    // Moves a window over the other one.
                    40 => ui.move_mouse([300.0, 158.0]),
                    41 => ui.press(MouseButton::Left),
                    _ => ui.move_mouse([300.0 - 4.0 * (step - 41) as f32, 158.0]),
                }
                ui.frame(|ui| changing(ui, &mut text, step));
                let output = ui.ctx.output();
                harness.apply(&output.texture_requests);
                let data = &output.draw_data;
                let changes = data.changes();
                let background = Scene::BACKGROUND;
                if let Some(last) = last.take().filter(|_| !changes.is_everything()) {
                    partial += 1;
                    let color = background.map(|c| f32::from(c) / 255.0);
                    harness.submit_with(data.target_size(), background, |renderer, cb| unsafe {
                        renderer.render(cb, &last).unwrap();
                        renderer.render_changes(cb, data, changes, color).unwrap();
                    });
                    let image = harness.read();
                    let expected = harness.render(data, background);
                    let name = format!("{} changes in {step}", gpu.name);
                    let same = ur_gui_test::Tolerance {
                        channel: 0,
                        pixels: 0,
                    };
                    check_same(&name, &expected, &image, same).unwrap();
                }
                last = Some(data.clone());
            }
            assert!(partial > 30, "{partial}");
        }
    });
}

/// Something in it is different in each step.
fn changing(ui: &mut ur_gui::Ui, text: &mut String, step: i32) {
    ui.window("First")
        .pos([10.0, 10.0])
        .size([260.0, 200.0])
        .show(|ui| {
            ui.text_fmt(format_args!("Step {step}"));
            ui.button("Button");
            ui.slider("Slider", &mut 0.4_f32, 0.0..=1.0);
            ui.input_text("Text", text);
            ui.text(&"i".repeat(step as usize % 7));
            ui.button("After it");
        });
    let window = ui.window("Second").default_pos([200.0, 150.0]);
    window.size([180.0, 120.0]).show(|ui| {
        ui.text("This one is moved");
        ui.checkbox("On", &mut (step % 2 == 0));
    });
}

#[test]
fn registered_textures() {
    let kind = TextureKind::Color;
    let format = TextureFormat::Rgba8;
    on_every_gpu(|gpu| unsafe {
        let (optimal, general) = (
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::ImageLayout::GENERAL,
        );
        let red = solid_image(gpu, [1.0, 0.0, 0.0, 1.0], optimal);
        let green = solid_image(gpu, [0.0, 1.0, 0.0, 1.0], general);

        let mut harness = Harness::new(gpu, Kind::Dynamic, true);
        let renderer = harness.renderer();
        let a = renderer
            .register_texture(red.view, optimal, format, kind)
            .unwrap();
        let b = renderer
            .register_texture(red.view, optimal, format, kind)
            .unwrap();
        assert_ne!(a, b);
        let data = draw_data(&mut DrawShared::new(), [20.0, 10.0], |p| {
            p.image(a, ([0.0, 0.0], [10.0, 10.0])).draw();
            p.image(b, ([10.0, 0.0], [20.0, 10.0])).draw();
        });
        // Without waiting, so that the replaced one is still in use.
        harness.submit(&[&data], [0; 4]);
        harness
            .renderer()
            .replace_texture(b, green.view, general, format, kind)
            .unwrap();
        let image = harness.render(&data, [0; 4]);
        assert_eq!(image.get(5, 5), [255, 0, 0, 255]);
        assert_eq!(image.get(15, 5), [0, 255, 0, 255]);

        harness.renderer().unregister_texture(a);
        // More than fit into one descriptor pool, again and again.
        for _ in 0..4 {
            let renderer = harness.renderer();
            let ids: Vec<_> = (0..150)
                .map(|_| {
                    renderer
                        .register_texture(green.view, general, format, kind)
                        .unwrap()
                })
                .collect();
            let data = draw_data(&mut DrawShared::new(), [150.0, 1.0], |p| {
                for (i, &id) in ids.iter().enumerate() {
                    let x = i as f32;
                    p.image(id, ([x, 0.0], [x + 1.0, 1.0])).draw();
                }
            });
            let image = harness.render(&data, [0; 4]);
            assert!(image.pixels.iter().all(|&p| p == [0, 255, 0, 255]));
            for id in ids {
                harness.renderer().unregister_texture(id);
            }
        }
        drop(harness);
        red.destroy(gpu);
        green.destroy(gpu);
    });
}

/// A callback changes what the renderer relies on, and what follows is not affected.
#[test]
fn callbacks() {
    on_every_gpu(|gpu| {
        let mut shared = DrawShared::new();
        let layout = unsafe {
            let ranges = [vk::PushConstantRange {
                stage_flags: vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                offset: 0,
                size: 48,
            }];
            let info = vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&ranges);
            gpu.device.create_pipeline_layout(&info, None).unwrap()
        };
        let data = draw_data(&mut shared, [40.0, 20.0], |p| {
            p.rect(([0.0, 0.0], [40.0, 20.0]))
                .fill(Color::rgba(1.0, 0.0, 0.0, 1.0));
            let device = gpu.device.clone();
            p.with_clip_rect(([0.0, 0.0], [10.0, 20.0]), |p| {
                p.callback(RenderCallback::new(move |cb, info| {
                    let area = info.data.scissor(info.cmd.clip_rect).unwrap();
                    let rect = vk::Rect2D {
                        offset: vk::Offset2D::default(),
                        extent: vk::Extent2D {
                            width: area.width,
                            height: area.height,
                        },
                    };
                    let clear = vk::ClearAttachment {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        color_attachment: 0,
                        clear_value: vk::ClearValue {
                            color: vk::ClearColorValue {
                                float32: [0.0, 1.0, 0.0, 1.0],
                            },
                        },
                    };
                    let clear_rect = vk::ClearRect {
                        rect,
                        base_array_layer: 0,
                        layer_count: 1,
                    };
                    let viewport = vk::Viewport {
                        width: 10.0,
                        height: 20.0,
                        ..Default::default()
                    };
                    let stages = vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT;
                    unsafe {
                        device.cmd_clear_attachments(cb, &[clear], &[clear_rect]);
                        device.cmd_set_scissor(cb, 0, &[rect]);
                        device.cmd_set_viewport(cb, 0, &[viewport]);
                        device.cmd_push_constants(cb, layout, stages, 0, &[0; 48]);
                    }
                }));
            });
            p.callback(DrawCallback::Custom(Arc::new("not for this renderer")));
            p.callback(DrawCallback::ResetRenderState);
            p.rect(([30.0, 0.0], [40.0, 20.0]))
                .fill(Color::rgba(0.0, 0.0, 1.0, 1.0));
        });
        let mut requests = Vec::new();
        shared.take_texture_requests(&mut requests);
        let mut harness = Harness::new(gpu, Kind::Dynamic, true);
        harness.apply(&requests);
        let image = harness.render(&data, [0; 4]);
        for (x, color) in [
            (5, [0, 255, 0, 255]),
            (15, [255, 0, 0, 255]),
            (25, [255, 0, 0, 255]),
            (35, [0, 0, 255, 255]),
        ] {
            assert_eq!(image.get(x, 10), color, "{} at {x}", gpu.name);
        }
        drop(harness);
        unsafe { gpu.device.destroy_pipeline_layout(layout, None) };
    });
}

/// A pass of an application that has more attachments than ur-gui needs. The validation layer
/// judges it.
#[test]
fn multisampling_and_depth() {
    let (requests, data) = Scene::ALL[0].build(1.0);
    on_every_gpu(|gpu| {
        let mut harness = Harness::new(gpu, Kind::Multisampled, true);
        harness.apply(&requests);
        harness.submit(&[&data], Scene::BACKGROUND);
        harness.wait();
    });
}

/// Including what has been replaced and not been used since.
#[test]
fn everything_is_destroyed() {
    let (requests, data) = Scene::ALL[0].build(1.0);
    on_own_gpus(|gpu| {
        let mut harness = Harness::new(gpu, Kind::RenderPass, false);
        harness.apply(&requests);
        harness.submit(&[&data, &data, &data], Scene::BACKGROUND);
        harness.apply(&requests.iter().map(destroy).collect::<Vec<_>>());
        harness.apply(&requests);
        harness.submit(&[&data], Scene::BACKGROUND);
        drop(harness);
    });
}

/// Neither a minimized window nor one without content needs anything.
#[test]
fn nothing_to_draw() {
    on_every_gpu(|gpu| {
        let mut harness = Harness::new(gpu, Kind::Dynamic, true);
        let empty = draw_data(&mut DrawShared::new(), [8.0, 8.0], |_| {});
        let minimized = draw_data(&mut DrawShared::new(), [0.0, 0.0], |_| {});
        harness.submit(&[&empty, &minimized], [1, 2, 3, 4]);
        assert!(harness.read().pixels.iter().all(|&p| p == [1, 2, 3, 4]));
    });
}

#[test]
#[should_panic(expected = "a scoped thread panicked")]
fn srgb_targets_are_refused() {
    on_every_gpu(|gpu| {
        let mut harness = Harness::new(gpu, Kind::Dynamic, true);
        let target = RenderTarget::dynamic(vk::Format::R8G8B8A8_SRGB);
        let samples = vk::SampleCountFlags::TYPE_1;
        let _ = unsafe { harness.renderer().set_target(target, samples) };
    });
}
