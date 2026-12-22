//! Drawing into the windows that ur-gui has in addition to the application's own.
//!
//! Ported from the multi-viewport part of `backends/imgui_impl_wgpu.cpp`.

use std::collections::HashMap;
use std::fmt;

use ur_gui::{ViewportId, ViewportOutput};
use wgpu::CurrentSurfaceTexture;

use crate::Renderer;

/// Why it was not possible to draw into a window.
#[derive(Debug)]
#[non_exhaustive]
pub enum ViewportError {
    CreateSurface(wgpu::CreateSurfaceError),
    /// The adapter cannot draw to the window in the format that the renderer was created for.
    Unsupported(wgpu::TextureFormat),
    /// wgpu has reported an error in how the surface was used.
    Validation,
}

impl fmt::Display for ViewportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CreateSurface(error) => write!(f, "no surface for the window: {error}"),
            Self::Unsupported(format) => write!(f, "the window cannot be drawn to as {format:?}"),
            Self::Validation => f.write_str("could not draw to the window"),
        }
    }
}

impl std::error::Error for ViewportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CreateSurface(error) => Some(error),
            _ => None,
        }
    }
}

struct ViewportSurface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// The window shows what was asked for last, so that it can stay as it is if that is the same.
    is_up_to_date: bool,
}

/// Draws the [`viewports`](ur_gui::FrameOutput::viewports) of a frame, each into a window of its
/// own.
///
/// ```no_run
/// # use std::sync::Arc;
/// # use ur_gui::{FrameOutput, ViewportId};
/// # use ur_gui_wgpu::{Renderer, ViewportSurfaces};
/// # fn frame<W>(surfaces: &mut ViewportSurfaces, renderer: &mut Renderer, output: &FrameOutput,
/// #     window: impl Fn(ViewportId) -> Option<(Arc<W>, [u32; 2])>)
/// #     -> Result<(), ur_gui_wgpu::ViewportError>
/// # where wgpu::SurfaceTarget<'static>: From<Arc<W>> {
/// // After the requests in `output.texture_requests`. `window` returns the window that the platform
/// // has created for a viewport, and how large it is in pixels.
/// surfaces.render(renderer, &output.viewports, window)?;
/// # Ok(()) }
/// ```
pub struct ViewportSurfaces {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    surfaces: HashMap<ViewportId, ViewportSurface>,
}

impl fmt::Debug for ViewportSurfaces {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ViewportSurfaces")
            .field("format", &self.format)
            .field("surfaces", &self.surfaces.len())
            .finish_non_exhaustive()
    }
}

impl ViewportSurfaces {
    /// `format` is the [`target_format`](crate::RendererOptions::target_format) of the renderer. It
    /// must neither use several samples nor a depth attachment.
    pub fn new(
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self {
            instance: instance.clone(),
            adapter: adapter.clone(),
            device: device.clone(),
            queue: queue.clone(),
            format,
            surfaces: HashMap::new(),
        }
    }

    /// Draws into all windows and shows the result. Those with a picture in which
    /// [nothing has changed](ur_gui::draw::DrawData::changes) are left as they are. Surfaces of windows that are gone are destroyed.
    /// Returns whether another frame is needed because one of them could not be drawn to right now.
    ///
    /// `window` is asked for the window of a viewport and the size of its content in physical
    /// pixels. The size may differ from what ur-gui wants for a moment.
    pub fn render<W: Into<wgpu::SurfaceTarget<'static>>>(
        &mut self,
        renderer: &mut Renderer,
        viewports: &[ViewportOutput],
        window: impl Fn(ViewportId) -> Option<(W, [u32; 2])>,
    ) -> Result<bool, ViewportError> {
        self.surfaces
            .retain(|id, _| viewports.iter().any(|viewport| viewport.id == *id));
        let mut needs_frame = false;
        for viewport in viewports {
            let Some((window, size)) = window(viewport.id) else {
                continue;
            };
            if size.contains(&0) || viewport.draw_data.target_size().contains(&0) {
                continue;
            }
            if viewport.draw_data.changes().is_nothing()
                && let Some(ViewportSurface {
                    config,
                    is_up_to_date: true,
                    ..
                }) = self.surfaces.get(&viewport.id)
                && [config.width, config.height] == size
            {
                continue;
            }
            let acquired = self.acquire(viewport.id, window, size)?;
            if let Some(surface) = self.surfaces.get_mut(&viewport.id) {
                surface.is_up_to_date = matches!(acquired, Acquired::Texture(_));
            }
            match acquired {
                Acquired::Texture(texture) => self.draw(renderer, viewport, size, texture),
                Acquired::NotNow => needs_frame = true,
                Acquired::Invisible => {}
            }
        }
        Ok(needs_frame)
    }

    fn acquire<W: Into<wgpu::SurfaceTarget<'static>>>(
        &mut self,
        id: ViewportId,
        window: W,
        size: [u32; 2],
    ) -> Result<Acquired, ViewportError> {
        let is_new = !self.surfaces.contains_key(&id);
        if is_new {
            let created = self.create(window, size)?;
            self.surfaces.insert(id, created);
        }
        let Some(ViewportSurface {
            surface, config, ..
        }) = self.surfaces.get_mut(&id)
        else {
            return Ok(Acquired::NotNow);
        };
        if is_new || size != [config.width, config.height] {
            [config.width, config.height] = size;
            surface.configure(&self.device, config);
        }
        Ok(match surface.get_current_texture() {
            CurrentSurfaceTexture::Success(texture)
            | CurrentSurfaceTexture::Suboptimal(texture) => Acquired::Texture(texture),
            CurrentSurfaceTexture::Occluded => Acquired::Invisible,
            CurrentSurfaceTexture::Timeout => Acquired::NotNow,
            CurrentSurfaceTexture::Outdated => {
                surface.configure(&self.device, config);
                Acquired::NotNow
            }
            CurrentSurfaceTexture::Lost => {
                self.surfaces.remove(&id);
                Acquired::NotNow
            }
            CurrentSurfaceTexture::Validation => return Err(ViewportError::Validation),
        })
    }

    fn create<W: Into<wgpu::SurfaceTarget<'static>>>(
        &self,
        window: W,
        [width, height]: [u32; 2],
    ) -> Result<ViewportSurface, ViewportError> {
        let surface = self
            .instance
            .create_surface(window)
            .map_err(ViewportError::CreateSurface)?;
        let unsupported = ViewportError::Unsupported(self.format);
        let Some(mut config) = surface.get_default_config(&self.adapter, width, height) else {
            return Err(unsupported);
        };
        let capabilities = surface.get_capabilities(&self.adapter);
        if !capabilities.formats.contains(&self.format) {
            return Err(unsupported);
        }
        config.format = self.format;
        // The application's window already waits for the screen. Waiting for each one would add up.
        config.present_mode = wgpu::PresentMode::AutoNoVsync;
        config.desired_maximum_frame_latency = 1;
        Ok(ViewportSurface {
            surface,
            config,
            is_up_to_date: false,
        })
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        viewport: &ViewportOutput,
        size: [u32; 2],
        texture: wgpu::SurfaceTexture,
    ) {
        let view = texture.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ur-gui viewport"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        renderer.render_cut(&viewport.draw_data, size, &mut pass);
        drop(pass);
        // One by one, since they share the buffers of the renderer.
        self.queue.submit([encoder.finish()]);
        self.queue.present(texture);
    }
}

enum Acquired {
    Texture(wgpu::SurfaceTexture),
    /// The next frame may have more luck.
    NotNow,
    /// The window cannot be seen.
    Invisible,
}
