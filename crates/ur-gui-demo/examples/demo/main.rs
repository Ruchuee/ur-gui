//! The demo window, in a winit window, with wgpu or with Vulkan through ash.
//!
//! ```sh
//! cargo run -p ur-gui-demo --example demo
//! cargo run -p ur-gui-demo --example demo -- vulkan
//! ```
//!
//! Windows can be dragged out of the main window on Windows, macOS and X11. Wayland does not allow
//! that. There, the argument `x11` starts it through XWayland.
//!
//! The argument `transparent` lets what is behind the main window shine through. Text is not smoothed
//! for the color stripes of the screen then.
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

use common::{Graphics, Next, Options};
use ur_gui::Context;
use ur_gui::math::Color;
use ur_gui_demo::Demo;
use ur_gui_winit::{Platform, SystemClipboard};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowId};

const SETTINGS: &str = "ur-gui-demo.ini";
const BACKGROUND: Color = Color::rgb(0.27, 0.31, 0.36);

fn main() -> Result<(), Box<dyn Error>> {
    let options = Options::from_args()?;
    let event_loop = options.event_loop()?;
    let mut app = App {
        options,
        state: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    options: Options,
    /// Windows can only be created once the event loop runs.
    state: Option<State>,
    error: Option<Box<dyn Error>>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match State::new(&self.options, event_loop) {
            Ok(state) => self.state = Some(state),
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else {
            return;
        };
        if state.platform.window_event(id, &event, &mut state.ctx) {
            state.platform.request_redraw(&state.window);
        }
        let result = match event {
            WindowEvent::CloseRequested if id == state.window.id() => {
                event_loop.exit();
                state.save_settings()
            }
            WindowEvent::RedrawRequested if state.demo.quits() => {
                event_loop.exit();
                state.save_settings()
            }
            WindowEvent::RedrawRequested => state.draw(event_loop),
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
    background: Color,
    window: Arc<Window>,
    platform: Platform,
    graphics: Box<dyn Graphics>,
    ctx: Context,
    demo: Demo,
}

impl State {
    fn new(options: &Options, event_loop: &ActiveEventLoop) -> Result<Self, Box<dyn Error>> {
        let (api, transparent) = (options.api, options.transparent);
        let attributes = Window::default_attributes()
            .with_title(format!("ur-gui: demo ({})", api.name()))
            .with_transparent(transparent)
            .with_inner_size(LogicalSize::new(900.0, 680.0));
        let window = Arc::new(event_loop.create_window(attributes)?);
        let graphics = common::graphics(api, event_loop, &window, transparent)?;
        let mut ctx = Context::new();
        ctx.set_renderer(graphics.capabilities());
        ctx.set_opaque(!transparent);
        ctx.set_waker({
            let window = window.clone();
            move || window.request_redraw()
        });
        ctx.set_clipboard(SystemClipboard::new(event_loop));
        if Path::new(SETTINGS).exists() {
            ctx.load_settings(&std::fs::read_to_string(SETTINGS)?);
        }
        let mut platform = Platform::new(&window);
        platform.enable_viewports(event_loop, &mut ctx);
        window.request_redraw();
        let opacity = if transparent { 0.4 } else { 1.0 };
        Ok(Self {
            background: BACKGROUND.with_alpha(opacity),
            platform,
            window,
            graphics,
            ctx,
            demo: Demo::new(),
        })
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn Error>> {
        let size = self.platform.physical_size();
        let next = if size.contains(&0) {
            Next::Wait
        } else {
            self.graphics.begin(size)?
        };
        // The main window may be minimized while others are still there.
        let is_visible = match next {
            Next::Draw => true,
            Next::Wait if !self.ctx.output().viewports.is_empty() => false,
            Next::TryAgain => {
                self.window.request_redraw();
                return Ok(());
            }
            Next::Wait => return Ok(()),
        };

        self.demo.configure(&mut self.ctx);
        self.ctx.config_mut().track_changes = true;
        self.platform.begin_frame(&self.window, &mut self.ctx);
        let output = self.ctx.frame(|ui| self.demo.show(ui));
        self.platform.end_frame(output, &self.window);
        self.platform
            .show_viewports(output, &self.window, event_loop)?;

        // Most frames look like the one before, for example while the mouse moves over text. The
        // image that this one would have been drawn to is for the next one then.
        if output.is_unchanged {
            if output.save_settings {
                self.save_settings()?;
            }
            return Ok(());
        }
        if is_visible {
            self.window.pre_present_notify();
        }
        let data = is_visible.then_some(&output.draw_data);
        let window = |id| self.platform.viewport_window(id).cloned();
        let mut again = self
            .graphics
            .finish(self.background, &output.texture_requests, data)?;
        again |= self.graphics.draw_viewports(&output.viewports, &window)?;
        let saves_settings = output.save_settings;
        if again {
            self.platform.request_redraw(&self.window);
        }
        if again || !is_visible {
            // Something is not up to date.
            self.ctx.draw_everything();
        }
        if saves_settings {
            self.save_settings()?;
        }
        Ok(())
    }

    fn save_settings(&mut self) -> Result<(), Box<dyn Error>> {
        std::fs::write(SETTINGS, self.ctx.save_settings())?;
        Ok(())
    }
}
