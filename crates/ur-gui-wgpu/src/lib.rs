//! wgpu renderer backend for ur-gui. See `docs/backends.md` for the contract it implements.
//!
//! The application owns the device, the queue, the target and the render pass. The
//! [`Renderer`] owns a pipeline, buffers and the textures of ur-gui, and records draw calls:
//!
//! ```no_run
//! # use ur_gui::{draw::DrawData, texture::TextureRequest};
//! # use ur_gui_wgpu::{Renderer, RendererOptions};
//! # fn frame(device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder,
//! #     descriptor: &wgpu::RenderPassDescriptor<'_>, requests: &[TextureRequest], data: &DrawData) {
//! // Once:
//! let options = RendererOptions::new(wgpu::TextureFormat::Bgra8Unorm);
//! let mut renderer = Renderer::new(device, queue, options);
//!
//! // Every frame:
//! for request in requests {
//!     renderer.apply(request);
//! }
//! let mut pass = encoder.begin_render_pass(descriptor);
//! renderer.render(data, &mut pass);
//! # }
//! ```
//!
//! # The device
//!
//! Request [`wgpu::Features::DUAL_SOURCE_BLENDING`] where the adapter has it. LCD text needs
//! it; everything else looks the same without.
//!
//! # The target
//!
//! ur-gui blends in the encoding of the screen, so the target must not convert to sRGB when
//! it is written to: use `Bgra8Unorm`, not `Bgra8UnormSrgb`. A target that has to be sRGB for
//! the rest of the application can be drawn to through a view with the other format, which
//! has to be listed in the texture's `view_formats`.
//!
//! # Windows outside of the application's window
//!
//! If the platform lets windows of ur-gui have windows of their own,
//! [`ViewportSurfaces`] draws into those.

#![forbid(unsafe_code)]

mod callback;
mod renderer;
mod viewports;

pub use callback::{CallbackInfo, RenderCallback};
pub use renderer::{Renderer, RendererOptions};
pub use viewports::{ViewportError, ViewportSurfaces};
