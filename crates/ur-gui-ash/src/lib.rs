//! Vulkan renderer backend for ur-gui, built on ash. See `docs/backends.md` for the contract
//! it implements.
//!
//! The application owns everything that matters: the instance, the device, the queue, the
//! target, the command buffers and their synchronization. The [`Renderer`] owns a pipeline,
//! buffers and the textures of ur-gui, and records commands. It needs Vulkan 1.0 and no
//! extensions.
//!
//! ```no_run
//! # use ash::vk;
//! # use ur_gui::{draw::DrawData, texture::TextureRequest};
//! # use ur_gui_ash::{RenderTarget, Renderer, RendererOptions};
//! # unsafe fn frame(instance: &ash::Instance, physical_device: vk::PhysicalDevice,
//! #     device: &ash::Device, command_buffer: vk::CommandBuffer,
//! #     rendering_info: &vk::RenderingInfo<'_>, requests: &[TextureRequest], data: &DrawData)
//! #     -> Result<(), vk::Result> { unsafe {
//! // Once:
//! let mut options = RendererOptions::new(RenderTarget::dynamic(vk::Format::B8G8R8A8_UNORM));
//! options.frames_in_flight = 2;
//! options.dual_source_blending = true; // If the device was created with `dualSrcBlend`.
//! let mut renderer = Renderer::new(instance, physical_device, device, options)?;
//!
//! // Every frame, after waiting for the fence of the frame before the last:
//! renderer.begin_frame(command_buffer, requests)?;
//! device.cmd_begin_rendering(command_buffer, rendering_info);
//! renderer.render(command_buffer, data)?;
//! device.cmd_end_rendering(command_buffer);
//!
//! // In the end:
//! device.device_wait_idle()?;
//! renderer.destroy();
//! # Ok(()) } }
//! ```
//!
//! # The device
//!
//! Enable the feature `dualSrcBlend` where the physical device has it, and say so in the
//! [`RendererOptions`]. LCD text needs it; everything else looks the same without.
//!
//! # The target
//!
//! ur-gui blends in the encoding of the screen, so the target must not convert to sRGB when
//! it is written to: use `B8G8R8A8_UNORM`, not `B8G8R8A8_SRGB`. A target that has to be sRGB
//! for the rest of the application can be drawn to through a view with the other format; the
//! image, or the swapchain, has to be created as mutable for that.
//!
//! # Memory
//!
//! The renderer allocates from the device directly: once per texture, of which there are
//! normally one or two, and once or twice per frame in flight.
//!
//! # Windows outside of the application's window
//!
//! If the platform lets windows of ur-gui have windows of their own, [`ViewportSwapchains`] draws
//! into those. It is the only part that submits and presents, and it needs the extension
//! `VK_KHR_swapchain`.

mod callback;
mod gpu;
mod pipeline;
mod renderer;
mod viewports;

pub use callback::{CallbackInfo, RenderCallback};
pub use pipeline::RenderTarget;
pub use renderer::{Renderer, RendererOptions};
pub use viewports::{ViewportContext, ViewportSwapchains};
