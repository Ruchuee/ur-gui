//! Draws shapes and text with `DrawList` directly, in a winit window, with wgpu.
//!
//! ```sh
//! cargo run -p ur-gui-demo --example draw_list
//! ```
//!
//! - Tab switches between shapes and text.
//! - Drag with the left mouse button to draw on the canvas, click the right one to undo.
//! - The mouse wheel changes the thickness of lines, or the size of text.
//! - Plus and minus change the scale factor.
//! - Space starts and stops the animation; without it the example sleeps.
//! - 1, 2 and 3 choose the dark, light and classic colors.
//!
//! wgpu's environment variables work, for example `WGPU_BACKEND=vulkan` and
//! `WGPU_POWER_PREF=low`.

mod scene;
mod text_page;

use std::error::Error;
use std::sync::Arc;
use std::time::Instant;

use scene::Scene;
use ur_gui::draw::{DrawData, DrawList, DrawShared, Painter};
use ur_gui::input::Event;
use ur_gui::texture::TextureRequest;
use ur_gui_wgpu::{Renderer, RendererOptions};
use ur_gui_winit::Platform;
use wgpu::CurrentSurfaceTexture;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

fn main() -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::new()?;
    let display = Box::new(event_loop.owned_display_handle());
    let mut app = App {
        instance: wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
            display,
        )),
        state: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    instance: wgpu::Instance,
    /// Windows can only be created once the event loop runs.
    state: Option<State>,
    error: Option<Box<dyn Error>>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match State::new(&self.instance, event_loop) {
            Ok(state) => self.state = Some(state),
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(error) = state.draw(&self.instance) {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
            _ => state.event(&event),
        }
    }
}

struct State {
    window: Arc<Window>,
    platform: Platform,

    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,

    scene: Scene,
    last_frame: Instant,
    shared: DrawShared,
    list: DrawList,
    data: DrawData,
    requests: Vec<TextureRequest>,
}

impl State {
    fn new(
        instance: &wgpu::Instance,
        event_loop: &ActiveEventLoop,
    ) -> Result<Self, Box<dyn Error>> {
        let attributes = Window::default_attributes()
            .with_title("ur-gui: draw list")
            .with_inner_size(LogicalSize::new(724.0, 600.0));
        let window = Arc::new(event_loop.create_window(attributes)?);
        let platform = Platform::new(&window);

        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::from_env().unwrap_or_default(),
            compatible_surface: Some(&surface),
            ..Default::default()
        }))?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                required_features: adapter.features() & wgpu::Features::DUAL_SOURCE_BLENDING,
                // Room for windows larger than the default limits allow.
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                ..Default::default()
            }))?;

        let [width, height] = platform.physical_size().map(|v| v.max(1));
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or("the adapter cannot draw to the window")?;
        // The first format is often an sRGB one, which ur-gui does not draw to.
        config.format = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|format| {
                use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};
                matches!(format, Bgra8Unorm | Rgba8Unorm)
            })
            .ok_or("the window has no format without sRGB conversion")?;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);

        let renderer = Renderer::new(&device, &queue, RendererOptions::new(config.format));
        let mut shared = DrawShared::new();
        shared.set_renderer(renderer.capabilities());
        window.request_redraw();
        Ok(Self {
            list: DrawList::new(&shared, platform.scale()),
            window,
            platform,
            surface,
            config,
            device,
            queue,
            renderer,
            scene: Scene::new(shared.fonts_mut()),
            last_frame: Instant::now(),
            shared,
            data: DrawData::default(),
            requests: Vec::new(),
        })
    }

    fn event(&mut self, event: &WindowEvent) {
        let mut redraw = matches!(
            event,
            WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::Occluded(false)
        );
        self.platform.window_event(event, |event| {
            let event = match event {
                Event::MouseMove { pos } => Event::MouseMove {
                    pos: pos / self.scene.zoom(),
                },
                event => event,
            };
            self.scene.event(&event);
            redraw = true;
        });
        if redraw {
            self.window.request_redraw();
        }
    }

    fn draw(&mut self, instance: &wgpu::Instance) -> Result<(), Box<dyn Error>> {
        let [width, height] = self.platform.physical_size();
        if width == 0 || height == 0 {
            return Ok(());
        }
        if [width, height] != [self.config.width, self.config.height] {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(&self.device, &self.config);
        }
        let texture = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(texture)
            | CurrentSurfaceTexture::Suboptimal(texture) => texture,
            CurrentSurfaceTexture::Occluded => return Ok(()),
            CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                return Ok(());
            }
            CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            CurrentSurfaceTexture::Lost => {
                self.surface = instance.create_surface(self.window.clone())?;
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            CurrentSurfaceTexture::Validation => return Err("could not draw to the window".into()),
        };

        // Build the frame.
        let now = Instant::now();
        // After a rest the animation goes on where it was.
        let seconds = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        if self.scene.advance(seconds) {
            self.window.request_redraw();
        }
        let zoom = self.scene.zoom();
        let (size, scale) = (self.platform.size() / zoom, self.platform.scale() * zoom);
        self.shared.begin_frame();
        self.list.reset(&self.shared, scale);
        let mut painter = Painter::new(&mut self.list, &mut self.shared);
        self.scene.draw(&mut painter, size);
        self.data.begin([0.0, 0.0], size, scale);
        self.data.add_list(&mut self.list);

        // Draw it.
        self.shared.take_texture_requests(&mut self.requests);
        for request in self.requests.drain(..) {
            self.renderer.apply(&request);
        }
        let view = texture.texture.create_view(&Default::default());
        let background = self.scene.background();
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: background.r.into(),
                        g: background.g.into(),
                        b: background.b.into(),
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        self.renderer.render(&self.data, &mut pass);
        drop(pass);
        self.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        self.queue.present(texture);
        Ok(())
    }
}
