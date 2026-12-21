use std::sync::Arc;

use ur_gui::draw::{DrawCallback, DrawCmd, DrawData};

/// What a [`RenderCallback`] can know about where it is called.
#[derive(Clone, Copy, Debug)]
pub struct CallbackInfo<'a> {
    pub data: &'a DrawData,
    /// The command the callback belongs to. [`DrawData::scissor`] converts its clip rectangle
    /// to pixels.
    pub cmd: &'a DrawCmd,
}

type Function = dyn Fn(&mut wgpu::RenderPass<'_>, CallbackInfo<'_>) + Send + Sync;

/// Code of the application that runs between two draw calls and records its own.
///
/// ```
/// # use ur_gui::draw::{DrawCallback, Painter};
/// # use ur_gui_wgpu::RenderCallback;
/// # fn draw(p: &mut Painter<'_>, pipeline: wgpu::RenderPipeline) {
/// p.callback(RenderCallback::new(move |pass, _info| {
///     pass.set_pipeline(&pipeline);
///     pass.draw(0..3, 0..1);
/// }));
/// p.callback(DrawCallback::ResetRenderState);
/// # }
/// ```
///
/// The viewport covers the whole target. The scissor rectangle is whatever the previous
/// command has set. Whatever the callback changes stays that way until
/// [`DrawCallback::ResetRenderState`], except for the scissor rectangle and the texture (bind
/// group 1), which are set for every command.
pub struct RenderCallback(Box<Function>);

impl RenderCallback {
    /// Wraps a closure for [`Painter::callback`](ur_gui::draw::Painter::callback).
    #[expect(
        clippy::new_ret_no_self,
        reason = "it is of no use before it is a DrawCallback"
    )]
    pub fn new(
        function: impl Fn(&mut wgpu::RenderPass<'_>, CallbackInfo<'_>) + Send + Sync + 'static,
    ) -> DrawCallback {
        DrawCallback::Custom(Arc::new(Self(Box::new(function))))
    }

    pub(crate) fn call(&self, pass: &mut wgpu::RenderPass<'_>, info: CallbackInfo<'_>) {
        (self.0)(pass, info);
    }
}

impl std::fmt::Debug for RenderCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderCallback").finish_non_exhaustive()
    }
}
