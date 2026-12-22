//! A window for wgpu.

use std::error::Error;
use std::sync::Arc;

use ur_gui::draw::{DrawData, RendererCapabilities};
use ur_gui::math::Color;
use ur_gui::texture::TextureRequest;
use ur_gui::{ViewportId, ViewportOutput};
use ur_gui_wgpu::{Renderer, RendererOptions, ViewportSurfaces};
use wgpu::CurrentSurfaceTexture;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

use super::{Graphics, Next};

pub struct WebGpu {
    window: Arc<Window>,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    viewports: ViewportSurfaces,
    /// Between `begin` and `finish`.
    texture: Option<wgpu::SurfaceTexture>,
}

impl WebGpu {
    pub fn new(
        display: Box<OwnedDisplayHandle>,
        window: Arc<Window>,
        transparent: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(display),
        );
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

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("the adapter cannot draw to the window")?;
        // The first format is often an sRGB one, which ur-gui does not draw to.
        let capabilities = surface.get_capabilities(&adapter);
        if transparent {
            // This is what ur-gui draws.
            config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;
            if !capabilities.alpha_modes.contains(&config.alpha_mode) {
                return Err("the window cannot be transparent".into());
            }
        }
        config.format = capabilities
            .formats
            .into_iter()
            .find(|format| {
                use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};
                matches!(format, Bgra8Unorm | Rgba8Unorm)
            })
            .ok_or("the window has no format without sRGB conversion")?;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);
        Ok(Self {
            renderer: Renderer::new(&device, &queue, RendererOptions::new(config.format)),
            viewports: ViewportSurfaces::new(&instance, &adapter, &device, &queue, config.format),
            window,
            instance,
            surface,
            config,
            device,
            queue,
            texture: None,
        })
    }
}

impl Graphics for WebGpu {
    fn capabilities(&self) -> RendererCapabilities {
        self.renderer.capabilities()
    }

    fn begin(&mut self, size: [u32; 2]) -> Result<Next, Box<dyn Error>> {
        if size != [self.config.width, self.config.height] {
            // It has to be gone before others are made.
            self.texture = None;
            [self.config.width, self.config.height] = size;
            self.surface.configure(&self.device, &self.config);
        }
        if self.texture.is_some() {
            return Ok(Next::Draw);
        }
        match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(texture)
            | CurrentSurfaceTexture::Suboptimal(texture) => {
                self.texture = Some(texture);
                return Ok(Next::Draw);
            }
            CurrentSurfaceTexture::Occluded => return Ok(Next::Wait),
            CurrentSurfaceTexture::Timeout => {}
            CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
            }
            CurrentSurfaceTexture::Lost => {
                self.surface = self.instance.create_surface(self.window.clone())?;
                self.surface.configure(&self.device, &self.config);
            }
            CurrentSurfaceTexture::Validation => return Err("could not draw to the window".into()),
        }
        Ok(Next::TryAgain)
    }

    fn finish(
        &mut self,
        background: Color,
        requests: &[TextureRequest],
        data: Option<&DrawData>,
    ) -> Result<bool, Box<dyn Error>> {
        for request in requests {
            self.renderer.apply(request);
        }
        let Some(data) = data else {
            return Ok(false);
        };
        let texture = self.texture.take().expect("begin() comes first");
        let view = texture.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: (background.r * background.a).into(),
                        g: (background.g * background.a).into(),
                        b: (background.b * background.a).into(),
                        a: background.a.into(),
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        self.renderer.render(data, &mut pass);
        drop(pass);
        self.queue.submit([encoder.finish()]);
        self.queue.present(texture);
        Ok(false)
    }

    fn draw_viewports(
        &mut self,
        viewports: &[ViewportOutput],
        window: &dyn Fn(ViewportId) -> Option<Arc<Window>>,
    ) -> Result<bool, Box<dyn Error>> {
        let window = |id| window(id).map(|window| (window.clone(), window.inner_size().into()));
        Ok(self
            .viewports
            .render(&mut self.renderer, viewports, window)?)
    }
}
