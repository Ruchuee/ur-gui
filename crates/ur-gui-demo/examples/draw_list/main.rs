//! Draws shapes and text with `DrawList` directly, in a winit window, with wgpu or with Vulkan
//! through ash.
//!
//! ```sh
//! cargo run -p ur-gui-demo --example draw_list
//! cargo run -p ur-gui-demo --example draw_list -- vulkan
//! ```
//!
//! - Tab switches between shapes and text.
//! - Drag with the left mouse button to draw on the canvas, click the right one to undo.
//! - The mouse wheel changes the thickness of lines, or the size of text.
//! - Plus and minus change the scale factor.
//! - Space starts and stops the animation; without it the example sleeps.
//! - 1, 2 and 3 choose the dark, light and classic colors.
//!
//! With wgpu its environment variables work, for example `WGPU_BACKEND=vulkan` and
//! `WGPU_POWER_PREF=low`.

mod scene;
mod text_page;
mod vulkan;
mod webgpu;

use std::error::Error;
use std::sync::Arc;
use std::time::Instant;

use scene::Scene;
use ur_gui::draw::{DrawData, DrawList, DrawShared, Painter, RendererCapabilities};
use ur_gui::input::Event;
use ur_gui::math::Color;
use ur_gui::texture::TextureRequest;
use ur_gui_winit::Platform;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

fn main() -> Result<(), Box<dyn Error>> {
    let api = match std::env::args().nth(1).as_deref() {
        None | Some("wgpu") => Api::Wgpu,
        Some("vulkan") => Api::Vulkan,
        Some(other) => return Err(format!("{other} is neither wgpu nor vulkan").into()),
    };
    let mut app = App {
        api,
        state: None,
        error: None,
    };
    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

#[derive(Clone, Copy)]
enum Api {
    Wgpu,
    Vulkan,
}

/// What is needed to draw into the window: a surface, a device and a renderer of ur-gui.
trait Graphics {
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
enum Next {
    Draw,
    /// It did not work, but will the next time.
    TryAgain,
    /// The window cannot be seen.
    Wait,
}

struct App {
    api: Api,
    /// Windows can only be created once the event loop runs.
    state: Option<State>,
    error: Option<Box<dyn Error>>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match State::new(self.api, event_loop) {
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
                if let Err(error) = state.draw() {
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
    graphics: Box<dyn Graphics>,

    scene: Scene,
    last_frame: Instant,
    shared: DrawShared,
    list: DrawList,
    data: DrawData,
    requests: Vec<TextureRequest>,
}

impl State {
    fn new(api: Api, event_loop: &ActiveEventLoop) -> Result<Self, Box<dyn Error>> {
        let title = match api {
            Api::Wgpu => "ur-gui: draw list (wgpu)",
            Api::Vulkan => "ur-gui: draw list (Vulkan)",
        };
        let attributes = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(724.0, 600.0));
        let window = Arc::new(event_loop.create_window(attributes)?);
        let platform = Platform::new(&window);
        let graphics: Box<dyn Graphics> = match api {
            Api::Wgpu => {
                let display = Box::new(event_loop.owned_display_handle());
                Box::new(webgpu::WebGpu::new(display, window.clone())?)
            }
            Api::Vulkan => Box::new(vulkan::Vulkan::new(window.clone())?),
        };
        let mut shared = DrawShared::new();
        shared.set_renderer(graphics.capabilities());
        window.request_redraw();
        Ok(Self {
            list: DrawList::new(&shared, platform.scale()),
            window,
            platform,
            graphics,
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

    fn draw(&mut self) -> Result<(), Box<dyn Error>> {
        let size = self.platform.physical_size();
        if size.contains(&0) {
            return Ok(());
        }
        match self.graphics.begin(size)? {
            Next::Draw => {}
            Next::TryAgain => {
                self.window.request_redraw();
                return Ok(());
            }
            Next::Wait => return Ok(()),
        }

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
        let background = self.scene.background();
        self.window.pre_present_notify();
        if self
            .graphics
            .finish(background, &self.requests, &self.data)?
        {
            self.window.request_redraw();
        }
        self.requests.clear();
        Ok(())
    }
}
