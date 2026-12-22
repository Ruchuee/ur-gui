//! The demo window, in a winit window, with wgpu or with Vulkan through ash.
//!
//! ```sh
//! cargo run -p ur-gui-demo --example demo
//! cargo run -p ur-gui-demo --example demo -- vulkan
//! ```
//!
//! Where the windows are is saved in `ur-gui-demo.ini`, in the current directory.
//!
//! With wgpu its environment variables work, for example `WGPU_BACKEND=vulkan` and
//! `WGPU_POWER_PREF=low`.

#[path = "../common/mod.rs"]
mod common;

use std::error::Error;
use std::path::Path;
use std::sync::Arc;

use common::{Api, Graphics, Next};
use ur_gui::Context;
use ur_gui::math::Color;
use ur_gui_demo::Demo;
use ur_gui_winit::{Platform, SystemClipboard};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

const SETTINGS: &str = "ur-gui-demo.ini";
const BACKGROUND: Color = Color::rgb(0.27, 0.31, 0.36);

fn main() -> Result<(), Box<dyn Error>> {
    let mut app = App {
        api: Api::from_args()?,
        state: None,
        error: None,
    };
    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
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
        if state.platform.window_event(&event, &mut state.ctx) {
            state.window.request_redraw();
        }
        let result = match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
                state.save_settings()
            }
            WindowEvent::RedrawRequested if state.demo.quits() => {
                event_loop.exit();
                state.save_settings()
            }
            WindowEvent::RedrawRequested => state.draw(),
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.error = Some(error);
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(state) = &mut self.state {
            event_loop.set_control_flow(state.platform.control_flow(&state.window));
        }
    }
}

struct State {
    window: Arc<Window>,
    platform: Platform,
    graphics: Box<dyn Graphics>,
    ctx: Context,
    demo: Demo,
}

impl State {
    fn new(api: Api, event_loop: &ActiveEventLoop) -> Result<Self, Box<dyn Error>> {
        let attributes = Window::default_attributes()
            .with_title(format!("ur-gui: demo ({})", api.name()))
            .with_inner_size(LogicalSize::new(900.0, 680.0));
        let window = Arc::new(event_loop.create_window(attributes)?);
        let graphics = common::graphics(api, event_loop, &window)?;
        let mut ctx = Context::new();
        ctx.set_renderer(graphics.capabilities());
        ctx.set_waker({
            let window = window.clone();
            move || window.request_redraw()
        });
        ctx.set_clipboard(SystemClipboard::new(event_loop));
        if Path::new(SETTINGS).exists() {
            ctx.load_settings(&std::fs::read_to_string(SETTINGS)?);
        }
        window.request_redraw();
        Ok(Self {
            platform: Platform::new(&window),
            window,
            graphics,
            ctx,
            demo: Demo::new(),
        })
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

        self.demo.configure(&mut self.ctx);
        self.platform.begin_frame(&mut self.ctx);
        let output = self.ctx.frame(|ui| self.demo.show(ui));
        self.platform.end_frame(output, &self.window);

        self.window.pre_present_notify();
        let requests = &output.texture_requests;
        if self
            .graphics
            .finish(BACKGROUND, requests, &output.draw_data)?
        {
            self.window.request_redraw();
        }
        if output.save_settings {
            self.save_settings()?;
        }
        Ok(())
    }

    fn save_settings(&mut self) -> Result<(), Box<dyn Error>> {
        std::fs::write(SETTINGS, self.ctx.save_settings())?;
        Ok(())
    }
}
