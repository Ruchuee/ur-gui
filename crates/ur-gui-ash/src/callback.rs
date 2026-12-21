use std::sync::Arc;

use ash::vk;
use ur_gui::draw::{DrawCallback, DrawCmd, DrawData};

/// What a [`RenderCallback`] can know about where it is called.
#[derive(Clone, Copy, Debug)]
pub struct CallbackInfo<'a> {
    pub data: &'a DrawData,
    /// The command the callback belongs to. [`DrawData::scissor`] converts its clip rectangle
    /// to pixels.
    pub cmd: &'a DrawCmd,
}

type Function = dyn Fn(vk::CommandBuffer, CallbackInfo<'_>) + Send + Sync;

/// Code of the application that runs between two draw calls and records its own.
///
/// ```
/// # use ash::vk;
/// # use ur_gui::draw::{DrawCallback, Painter};
/// # use ur_gui_ash::RenderCallback;
/// # fn draw(p: &mut Painter<'_>, device: ash::Device, pipeline: vk::Pipeline) {
/// p.callback(RenderCallback::new(move |command_buffer, _info| unsafe {
///     device.cmd_bind_pipeline(command_buffer, vk::PipelineBindPoint::GRAPHICS, pipeline);
///     device.cmd_draw(command_buffer, 3, 1, 0, 0);
/// }));
/// p.callback(DrawCallback::ResetRenderState);
/// # }
/// ```
///
/// The command buffer is the one given to [`Renderer::render`](crate::Renderer::render), and
/// must be left in the same render pass. The viewport covers the whole target. The scissor
/// rectangle is whatever the previous command has set, and undefined before the first one.
///
/// Whatever the callback changes stays that way until [`DrawCallback::ResetRenderState`],
/// except for the scissor rectangle and the texture (descriptor set 0 and its push constants),
/// which are set for every command.
pub struct RenderCallback(Box<Function>);

impl RenderCallback {
    /// Wraps a closure for [`Painter::callback`](ur_gui::draw::Painter::callback).
    #[expect(
        clippy::new_ret_no_self,
        reason = "it is of no use before it is a DrawCallback"
    )]
    pub fn new(
        function: impl Fn(vk::CommandBuffer, CallbackInfo<'_>) + Send + Sync + 'static,
    ) -> DrawCallback {
        DrawCallback::Custom(Arc::new(Self(Box::new(function))))
    }

    pub(crate) fn call(&self, command_buffer: vk::CommandBuffer, info: CallbackInfo<'_>) {
        (self.0)(command_buffer, info);
    }
}

impl std::fmt::Debug for RenderCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderCallback").finish_non_exhaustive()
    }
}
