//! What the examples need to draw into a window, with wgpu or with Vulkan through ash.

mod vulkan;
mod webgpu;

use std::error::Error;
use std::sync::Arc;

use ur_gui::draw::{DrawData, RendererCapabilities};
use ur_gui::math::Color;
use ur_gui::texture::TextureRequest;
use ur_gui::{ViewportId, ViewportOutput};
use winit::error::EventLoopError;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::Window;

#[derive(Clone, Copy)]
pub enum Api {
    Wgpu,
    Vulkan,
}

impl Api {
    pub fn name(self) -> &'static str {
        match self {
            Self::Wgpu => "wgpu",
            Self::Vulkan => "Vulkan",
        }
    }
}

/// What the arguments of the program ask for.
pub struct Options {
    pub api: Api,
    /// Use X11 even if there is Wayland, through XWayland.
    x11: bool,
    /// Let what is behind the window shine through.
    pub transparent: bool,
}

impl Options {
    pub fn from_args() -> Result<Self, Box<dyn Error>> {
        let mut options = Self {
            api: Api::Wgpu,
            x11: false,
            transparent: false,
        };
        for argument in std::env::args().skip(1) {
            match argument.as_str() {
                "wgpu" => options.api = Api::Wgpu,
                "vulkan" => options.api = Api::Vulkan,
                "x11" => options.x11 = true,
                "transparent" => options.transparent = true,
                other => {
                    let known = "wgpu, vulkan, x11 or transparent";
                    return Err(format!("{other} is not {known}").into());
                }
            }
        }
        Ok(options)
    }

    pub fn event_loop(&self) -> Result<EventLoop<()>, EventLoopError> {
        let mut builder = EventLoop::builder();
        #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
        if self.x11 {
            winit::platform::x11::EventLoopBuilderExtX11::with_x11(&mut builder);
        }
        builder.build()
    }
}

/// What is needed to draw into the window: a surface, a device and a renderer of ur-gui.
pub trait Graphics {
    fn capabilities(&self) -> RendererCapabilities;

    /// Gets hold of the next image of the window, which has the given size and is not empty. If nothing
    /// was drawn to the last one, that is still the next.
    fn begin(&mut self, size: [u32; 2]) -> Result<Next, Box<dyn Error>>;

    /// Draws into the image and shows it. Returns whether that has to be done again. Without
    /// `data`, there is no image, and only the textures are updated. The opacity of `background` only
    /// matters if the window is transparent.
    fn finish(
        &mut self,
        background: Color,
        requests: &[TextureRequest],
        data: Option<&DrawData>,
    ) -> Result<bool, Box<dyn Error>>;

    /// Draws into the windows outside of the application's own, after [`finish`](Self::finish).
    /// `window` is where they are. Returns whether that has to be done again.
    fn draw_viewports(
        &mut self,
        viewports: &[ViewportOutput],
        window: &dyn Fn(ViewportId) -> Option<Arc<Window>>,
    ) -> Result<bool, Box<dyn Error>>;
}

/// What to do after [`Graphics::begin`].
pub enum Next {
    Draw,
    /// It did not work, but will the next time.
    TryAgain,
    /// The window cannot be seen.
    Wait,
}

pub fn graphics(
    api: Api,
    event_loop: &ActiveEventLoop,
    window: &Arc<Window>,
    transparent: bool,
) -> Result<Box<dyn Graphics>, Box<dyn Error>> {
    Ok(match api {
        Api::Wgpu => {
            let display = Box::new(event_loop.owned_display_handle());
            Box::new(webgpu::WebGpu::new(display, window.clone(), transparent)?)
        }
        Api::Vulkan => Box::new(vulkan::Vulkan::new(window.clone(), transparent)?),
    })
}
