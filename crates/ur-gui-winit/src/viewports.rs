//! The windows in addition to the application's own, for windows of ur-gui that have left that.
//!
//! Ported from the multi-viewport parts of `backends/imgui_impl_glfw.cpp` and
//! `imgui_impl_sdl3.cpp`.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ur_gui::input::Event;
use ur_gui::math::{Vec2, vec2};
use ur_gui::{Context, MouseCursor, ViewportEvent, ViewportFlags, ViewportId, ViewportOutput};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::error::OsError;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

use crate::desktop::{self, Desktop};
use crate::subpixels::ScreenPixels;
use crate::system::System;

/// How often to look for monitors that have come or gone, or have another task bar.
const SCREENS_INTERVAL: Duration = Duration::from_secs(1);
/// Requests that a window has not followed after this many more are not waited for.
const MAX_PENDING: usize = 64;

/// A window that shows a viewport.
#[derive(Debug)]
pub(crate) struct ViewportWindow {
    pub id: ViewportId,
    pub window: Arc<Window>,
    /// Where it is for ur-gui.
    pos: Vec2,
    monitor: Option<usize>,
    pub scale: f32,
    /// Where on the desktop it was asked to be last.
    wanted_pos: Vec2,
    wanted_size: PhysicalSize<u32>,
    /// Where it was asked to be, but has not been seen yet, from old to new. A window manager may
    /// take some time.
    pending_pos: VecDeque<Vec2>,
    pending_size: VecDeque<PhysicalSize<u32>>,
    seen_pos: Option<Vec2>,
    seen_size: Option<PhysicalSize<u32>>,
    title: String,
    pub cursor: MouseCursor,
    flags: ViewportFlags,
    is_minimized: bool,
}

/// Everything about windows outside of the main one.
#[derive(Debug)]
pub(crate) struct Viewports {
    system: System,
    pub desktop: Desktop,
    pub windows: Vec<ViewportWindow>,
    main_pos: Option<Vec2>,
    is_main_minimized: bool,
    screens_updated: Option<Instant>,
    /// Which one of the application's windows has the focus.
    focused: Option<ViewportId>,
    /// It was lost, but another window may be about to get it.
    pub lost_focus: bool,
    /// The one that a mouse button was pressed in and is still held. It gets all mouse events.
    pub captured: Option<ViewportId>,
    /// What ur-gui was told last about the window under the mouse.
    reported: Option<ViewportId>,
    /// Where it was told last that the mouse is.
    mouse_pos: Option<Vec2>,
}

impl Viewports {
    pub fn new(event_loop: &ActiveEventLoop) -> Option<Self> {
        Some(Self {
            system: System::new(event_loop)?,
            desktop: Desktop::default(),
            windows: Vec::new(),
            main_pos: None,
            is_main_minimized: false,
            screens_updated: None,
            focused: None,
            lost_focus: false,
            captured: None,
            reported: None,
            mouse_pos: None,
        })
    }

    pub fn find(&self, window: WindowId) -> Option<&ViewportWindow> {
        self.windows
            .iter()
            .find(|other| other.window.id() == window)
    }

    pub fn get(&self, id: ViewportId) -> Option<&ViewportWindow> {
        self.windows.iter().find(|other| other.id == id)
    }

    /// The window to ask for a frame. Some systems do not do that for one that is minimized.
    pub fn window_for_redraw<'a>(&'a self, main: &'a Window) -> &'a Window {
        let mut others = self.windows.iter().filter(|other| !other.is_minimized);
        match others.next() {
            Some(other) if self.is_main_minimized => &other.window,
            _ => main,
        }
    }

    pub fn is_main_minimized(&self) -> bool {
        self.is_main_minimized
    }

    /// Whether a window that follows the mouse is only up to date if the mouse is asked for.
    pub fn follows_mouse(&self) -> bool {
        self.system.asks_for_mouse() && self.captured.is_some_and(|id| id != ViewportId::MAIN)
    }

    /// Finds out what has happened to the windows since the last frame. Returns whether none of them
    /// has the focus any more.
    pub fn begin_frame(
        &mut self,
        main: &Window,
        size: Vec2,
        scale: f32,
        pixels: &mut ScreenPixels,
        ctx: &mut Context,
    ) -> bool {
        let is_minimized = main.is_minimized().unwrap_or(false);
        if is_minimized != std::mem::replace(&mut self.is_main_minimized, is_minimized) {
            let event = ViewportEvent::Minimized(is_minimized);
            ctx.push_viewport_event(ViewportId::MAIN, event);
        }
        let now = Instant::now();
        let is_old = |then: Instant| now.duration_since(then) >= SCREENS_INTERVAL;
        if self.screens_updated.is_none_or(is_old) {
            self.screens_updated = Some(now);
            let system = &self.system;
            self.desktop.update_screens(
                main,
                |monitor, rect| system.work_rect(monitor, rect),
                |monitor| pixels.of_monitor(main, monitor),
            );
        }
        // Where a minimized window is does not mean anything on some systems.
        if !is_minimized && let Some(pos) = desktop::content_pos(main) {
            let moved_by = self.desktop.set_main(pos, size, scale);
            if self
                .main_pos
                .replace(pos)
                .is_some_and(|before| before != pos)
            {
                ctx.move_main_viewport(moved_by);
                for other in &mut self.windows {
                    other.pos -= moved_by;
                }
            }
        }
        ctx.set_monitors(self.desktop.monitors());

        let is_held = self.captured.is_some();
        for other in &mut self.windows {
            other.look(&self.desktop, is_held, ctx);
        }
        if self.follows_mouse() {
            self.ask_for_mouse(ctx);
        }
        let has_lost_focus = std::mem::take(&mut self.lost_focus) && self.focused.is_none();
        if has_lost_focus {
            self.captured = None;
            ctx.push_event(Event::Focus(false));
        }
        has_lost_focus
    }

    /// Tells ur-gui where the mouse is, if that has changed.
    pub fn ask_for_mouse(&mut self, ctx: &mut Context) {
        if let Some(pos) = self.system.mouse_pos() {
            self.report_mouse(self.desktop.mouse_to_ui(pos), ctx);
        }
    }

    fn report_mouse(&mut self, pos: Vec2, ctx: &mut Context) {
        if self.mouse_pos.replace(pos) != Some(pos) {
            ctx.push_event(Event::MouseMove { pos });
        }
    }

    pub fn mouse_left(&mut self, ctx: &mut Context) {
        self.mouse_pos = None;
        self.report_hovered(None, ctx);
        ctx.push_event(Event::MouseLeave);
    }

    /// The mouse has moved to a position in the content of a window, in physical pixels.
    pub fn mouse_moved(
        &mut self,
        id: ViewportId,
        position: PhysicalPosition<f64>,
        main_scale: f32,
        ctx: &mut Context,
    ) {
        let inside = vec2(position.x as f32, position.y as f32);
        let Some(other) = self.get(id) else {
            // Until the mouse leaves it, the main window is all that matters.
            let pos = inside / main_scale;
            let is_inside = self.desktop.is_in_main(pos);
            let pos = if self.captured.is_some() && !is_inside {
                self.desktop.mouse_to_ui(self.desktop.main_to_desktop(pos))
            } else {
                pos
            };
            self.note_hovered(id, ctx);
            self.report_mouse(pos, ctx);
            return;
        };
        let pos = other.pos + inside / other.scale;
        if self.captured.is_none() {
            self.note_hovered(id, ctx);
            self.report_mouse(pos, ctx);
        } else if self.system.asks_for_mouse() {
            self.ask_for_mouse(ctx);
        } else if let Some(at) = desktop::content_pos(&other.window) {
            let pos = self.desktop.window_to_desktop(at, inside, other.scale);
            self.report_mouse(self.desktop.mouse_to_ui(pos), ctx);
        }
        // What is below is not known while a button is held.
        if self.captured.is_some() {
            self.report_hovered(None, ctx);
        }
    }

    fn note_hovered(&mut self, id: ViewportId, ctx: &mut Context) {
        let hovered = self.captured.is_none().then_some(id);
        self.report_hovered(hovered, ctx);
    }

    fn report_hovered(&mut self, hovered: Option<ViewportId>, ctx: &mut Context) {
        if std::mem::replace(&mut self.reported, hovered) != hovered {
            ctx.push_event(Event::MouseViewport(hovered));
        }
    }

    pub fn focus_changed(&mut self, id: ViewportId, focused: bool, ctx: &mut Context) {
        ctx.push_viewport_event(id, ViewportEvent::Focused(focused));
        if focused {
            // For ur-gui, it has had it all the time.
            if self.focused.replace(id).is_none() && !std::mem::take(&mut self.lost_focus) {
                ctx.push_event(Event::Focus(true));
            }
            self.lost_focus = false;
        } else if self.focused == Some(id) {
            self.focused = None;
            self.lost_focus = true;
        }
    }

    /// Creates, moves and removes windows until they are as they should be.
    pub fn show(
        &mut self,
        event_loop: &ActiveEventLoop,
        outputs: &[ViewportOutput],
        main: &Window,
    ) -> Result<(), OsError> {
        self.windows
            .retain(|other| outputs.iter().any(|output| output.id == other.id));
        if let Some(id) = self.captured
            && id != ViewportId::MAIN
            && self.get(id).is_none()
        {
            // Its events are gone with it.
            self.captured = None;
        }
        for output in outputs {
            let index = self.windows.iter().position(|other| other.id == output.id);
            let is_new = index.is_none();
            let index = match index {
                Some(index) => index,
                None => {
                    let created = self.create(event_loop, output, main)?;
                    self.windows.push(created);
                    self.windows.len() - 1
                }
            };
            self.windows[index].update(output, &self.desktop);
            if is_new {
                self.windows[index].window.set_visible(true);
            }
        }
        Ok(())
    }

    fn create(
        &self,
        event_loop: &ActiveEventLoop,
        output: &ViewportOutput,
        main: &Window,
    ) -> Result<ViewportWindow, OsError> {
        let pos = self.desktop.ui_to_desktop(output.pos, output.monitor);
        let size = physical_size(output);
        let has_frame = !output.flags.contains(ViewportFlags::NO_DECORATION);
        let is_on_top = output.flags.contains(ViewportFlags::TOP_MOST);
        let attributes = Window::default_attributes()
            .with_visible(false)
            .with_title(&*output.title)
            .with_position(desktop::position_of(pos))
            .with_inner_size(desktop::size_of(size, output.scale))
            .with_decorations(has_frame)
            // Without a frame, ur-gui does that. Window managers of X11 take it as a wish of the
            // application as well.
            .with_resizable(has_frame || !cfg!(any(windows, target_os = "macos")))
            .with_active(!output.flags.contains(ViewportFlags::NO_FOCUS_ON_APPEARING))
            .with_window_level(if is_on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        let parent = output.parent.map(|id| match self.get(id) {
            Some(other) => &*other.window,
            None => main,
        });
        let window = event_loop.create_window(for_system(attributes, output, parent))?;
        if output.flags.contains(ViewportFlags::NO_INPUTS) {
            // Where that does not work, it is in the way of the mouse now and then.
            let _ = window.set_cursor_hittest(false);
        }
        let wanted = |pos| VecDeque::from([pos]);
        Ok(ViewportWindow {
            id: output.id,
            window: Arc::new(window),
            pos: output.pos,
            monitor: output.monitor,
            scale: output.scale,
            wanted_pos: pos,
            wanted_size: size,
            pending_pos: wanted(pos),
            pending_size: VecDeque::from([size]),
            seen_pos: None,
            seen_size: None,
            title: output.title.clone(),
            cursor: MouseCursor::Arrow,
            flags: output.flags,
            is_minimized: false,
        })
    }
}

impl ViewportWindow {
    /// Compares where the window is with where it should be. What is different was done by the user
    /// or by the window manager.
    fn look(&mut self, desktop: &Desktop, is_mouse_held: bool, ctx: &mut Context) {
        let is_minimized = self.window.is_minimized().unwrap_or(false);
        if is_minimized != std::mem::replace(&mut self.is_minimized, is_minimized) {
            ctx.push_viewport_event(self.id, ViewportEvent::Minimized(is_minimized));
        }
        if is_minimized {
            return;
        }
        if let Some(pos) = desktop::content_pos(&self.window)
            && !self
                .seen_pos
                .replace(pos)
                .is_some_and(|seen| desktop::is_same_pos(seen, pos))
        {
            let reached = |pending: &Vec2| desktop::is_same_pos(*pending, pos);
            if let Some(at) = self.pending_pos.iter().position(reached) {
                self.pending_pos.drain(..=at);
            } else if !is_mouse_held {
                self.pending_pos.clear();
                self.wanted_pos = pos;
                let size = self.window.inner_size();
                let center = pos + desktop::extent(size, self.window.scale_factor()) * 0.5;
                self.monitor = desktop.nearest(center);
                self.pos = desktop.to_ui(pos, self.monitor);
                let event = ViewportEvent::Moved {
                    pos: self.pos,
                    monitor: self.monitor,
                };
                ctx.push_viewport_event(self.id, event);
            }
        }
        let size = self.window.inner_size();
        if size.width > 0 && size.height > 0 && self.seen_size.replace(size) != Some(size) {
            if let Some(at) = self
                .pending_size
                .iter()
                .position(|pending| *pending == size)
            {
                self.pending_size.drain(..=at);
            } else if !is_mouse_held {
                self.pending_size.clear();
                self.wanted_size = size;
                let size = vec2(size.width as f32, size.height as f32) / self.scale;
                ctx.push_viewport_event(self.id, ViewportEvent::Resized(size));
            }
        }
    }

    fn update(&mut self, output: &ViewportOutput, desktop: &Desktop) {
        self.scale = output.scale;
        let has_moved = self.pos != output.pos || self.monitor != output.monitor;
        self.pos = output.pos;
        self.monitor = output.monitor;
        if has_moved {
            let pos = desktop.ui_to_desktop(output.pos, output.monitor);
            if !desktop::is_same_pos(pos, self.wanted_pos) {
                self.wanted_pos = pos;
                push_pending(&mut self.pending_pos, pos);
                desktop::move_content(&self.window, pos);
            }
        }
        let size = physical_size(output);
        if size != self.wanted_size {
            self.wanted_size = size;
            push_pending(&mut self.pending_size, size);
            let _ = self
                .window
                .request_inner_size(desktop::size_of(size, output.scale));
        }
        if self.title != output.title {
            self.title.clone_from(&output.title);
            self.window.set_title(&output.title);
        }
        let changed = self.flags ^ output.flags;
        self.flags = output.flags;
        if changed.contains(ViewportFlags::NO_DECORATION) {
            let has_frame = !output.flags.contains(ViewportFlags::NO_DECORATION);
            self.window.set_decorations(has_frame);
        }
        if changed.contains(ViewportFlags::NO_INPUTS) {
            let takes_inputs = !output.flags.contains(ViewportFlags::NO_INPUTS);
            let _ = self.window.set_cursor_hittest(takes_inputs);
        }
    }

    /// Converts a position to one inside of the window, in logical pixels.
    pub fn to_inside(&self, pos: Vec2) -> Vec2 {
        pos - self.pos
    }

    /// Whether a position is in the window.
    pub fn contains(&self, pos: Vec2) -> bool {
        let inside = self.to_inside(pos) * self.scale;
        inside.x >= 0.0
            && inside.y >= 0.0
            && inside.x < self.wanted_size.width as f32
            && inside.y < self.wanted_size.height as f32
    }
}

fn push_pending<T>(pending: &mut VecDeque<T>, wanted: T) {
    if pending.len() == MAX_PENDING {
        pending.pop_front();
    }
    pending.push_back(wanted);
}

fn physical_size(output: &ViewportOutput) -> PhysicalSize<u32> {
    let size = (output.size * output.scale).round();
    PhysicalSize::new((size.x as u32).max(1), (size.y as u32).max(1))
}

/// What only one system has.
fn for_system(
    attributes: WindowAttributes,
    output: &ViewportOutput,
    parent: Option<&Window>,
) -> WindowAttributes {
    let has_icon = !output.flags.contains(ViewportFlags::NO_TASK_BAR_ICON);
    // Popups, menus and tooltips.
    let is_brief = output.flags.contains(ViewportFlags::NO_FOCUS_ON_CLICK);
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    let attributes = {
        use winit::platform::x11::{WindowAttributesExtX11, WindowType};
        let kind = if output.flags.contains(ViewportFlags::TOP_MOST) {
            WindowType::Tooltip
        } else if is_brief {
            WindowType::PopupMenu
        } else if has_icon {
            WindowType::Normal
        } else {
            WindowType::Utility
        };
        // The window manager would give them the focus, or put them somewhere else.
        WindowAttributesExtX11::with_override_redirect(attributes, is_brief)
            .with_x11_window_type(vec![kind])
    };
    #[cfg(windows)]
    let attributes = {
        use winit::platform::windows::WindowAttributesExtWindows;
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let owner = parent.and_then(|parent| parent.window_handle().ok());
        let owner = owner.and_then(|handle| match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        });
        let attributes = attributes
            .with_skip_taskbar(!has_icon)
            .with_drag_and_drop(false);
        match owner {
            Some(owner) => attributes.with_owner_window(owner),
            None => attributes,
        }
    };
    let _ = (has_icon, is_brief, parent);
    attributes
}
