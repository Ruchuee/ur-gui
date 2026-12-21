//! What the examples need to draw into a window, with wgpu or with Vulkan through ash.

mod vulkan;
mod webgpu;

use std::error::Error;
use std::sync::Arc;

use ur_gui::draw::{DrawData, RendererCapabilities};
use ur_gui::math::Color;
use ur_gui::texture::TextureRequest;
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

#[derive(Clone, Copy)]
pub enum Api {
    Wgpu,
    Vulkan,
}

impl Api {
    /// Chosen by the first argument of the program.
    pub fn from_args() -> Result<Self, Box<dyn Error>> {
        match std::env::args().nth(1).as_deref() {
            None | Some("wgpu") => Ok(Self::Wgpu),
            Some("vulkan") => Ok(Self::Vulkan),
            Some(other) => Err(format!("{other} is neither wgpu nor vulkan").into()),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Wgpu => "wgpu",
            Self::Vulkan => "Vulkan",
        }
    }
}

/// What is needed to draw into the window: a surface, a device and a renderer of ur-gui.
pub trait Graphics {
    fn capabilities(&self) -> RendererCapabilities;

    /// Gets hold of the next image of the window, which has the given size and is not empty.
    fn begin(&mut self, size: [u32; 2]) -> Result<Next, Box<dyn Error>>;

    /// Draws into the image and shows it. Returns whether that has to be done again.
    fn finish(
        &mut self,
        background: Color,
        requests: &[TextureRequest],
        data: &DrawData,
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
) -> Result<Box<dyn Graphics>, Box<dyn Error>> {
    Ok(match api {
        Api::Wgpu => {
            let display = Box::new(event_loop.owned_display_handle());
            Box::new(webgpu::WebGpu::new(display, window.clone())?)
        }
        Api::Vulkan => Box::new(vulkan::Vulkan::new(window.clone())?),
    })
}
