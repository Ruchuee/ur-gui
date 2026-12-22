//! winit platform backend for ur-gui. See `docs/backends.md` for the contract it implements.
//!
//! A [`Platform`] goes with one window of the application, which owns the window and the
//! event loop. It translates [`WindowEvent`]s into [`Event`]s, tells the [`Context`] the size and
//! the scale factor, sets the mouse cursor, and lets the event loop sleep for as long as nothing
//! changes. [`SystemClipboard`] connects the clipboard.
//!
//! ```no_run
//! # use std::sync::Arc;
//! # use ur_gui::Context;
//! # use ur_gui_winit::Platform;
//! # use winit::{event::WindowEvent, event_loop::ActiveEventLoop};
//! # use winit::window::{Window, WindowId};
//! # struct App { window: Arc<Window>, platform: Platform, ctx: Context }
//! # impl App {
//! fn window_event(&mut self, id: WindowId, event: WindowEvent) {
//!     if self.platform.window_event(id, &event, &mut self.ctx) {
//!         self.platform.request_redraw(&self.window);
//!     }
//!     if event == WindowEvent::RedrawRequested {
//!         self.platform.begin_frame(&self.window, &mut self.ctx);
//!         let output = self.ctx.frame(|ui| ui.text("Hello"));
//!         self.platform.end_frame(output, &self.window);
//!         // Draw `output` with the renderer.
//!     }
//! }
//!
//! fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
//!     event_loop.set_control_flow(self.platform.control_flow(&self.window));
//! }
//! # }
//! ```
//!
//! For [`RepaintHandle`](ur_gui::RepaintHandle)s to work, let them wake the event loop with
//! `ctx.set_waker(move || window.request_redraw())`.
//!
//! With [`Config::track_changes`](ur_gui::Config::track_changes), a frame does not have to be drawn if
//! [`FrameOutput::is_unchanged`]. [`Platform::end_frame`] then waits as long as showing it would have
//! taken, so that an animation that cannot be seen does not keep the processor busy.
//!
//! # Windows outside of the application's window
//!
//! After [`Platform::enable_viewports`], windows of ur-gui can be dragged out of the application's
//! window, and get one of their own. That takes two more steps in each frame, after
//! [`Platform::end_frame`]:
//!
//! ```no_run
//! # use std::sync::Arc;
//! # use ur_gui::FrameOutput;
//! # use ur_gui_winit::Platform;
//! # use winit::{event_loop::ActiveEventLoop, window::Window};
//! # fn draw(window: &Window, output: &ur_gui::ViewportOutput) {}
//! # fn frame(platform: &mut Platform, output: &FrameOutput, window: &Window,
//! #     event_loop: &ActiveEventLoop) -> Result<(), winit::error::OsError> {
//! platform.show_viewports(output, window, event_loop)?;
//! for viewport in &output.viewports {
//!     if let Some(window) = platform.viewport_window(viewport.id) {
//!         // `ur-gui-wgpu` and `ur-gui-ash` have something for this.
//!         draw(window, viewport);
//!     }
//! }
//! # Ok(()) }
//! ```
//!
//! This works on Windows, macOS and X11. Wayland does not let programs decide where their windows
//! are, so everything stays in the application's window there.

// The clipboard needs it, to share the connection of the window with Wayland, and so do questions
// about the system.
#![deny(unsafe_code)]

mod clipboard;
mod desktop;
mod keys;
mod subpixels;
mod system;
mod viewports;

use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use clipboard::SystemClipboard;
use subpixels::ScreenPixels;
use ur_gui::input::{Event, Key, Modifiers, MouseButton, WheelDelta};
use ur_gui::math::{Vec2, vec2};
use ur_gui::{
    Context, FrameOutput, MouseCursor, Repaint, TextInputArea, ViewportEvent, ViewportId,
};
use viewports::Viewports;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::error::OsError;
use winit::event::{ElementState, Ime, KeyEvent, MouseScrollDelta, Touch, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{ModifiersState, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorIcon, Window, WindowId};

/// How long to wait for the next frame while the window is minimized. Nothing else slows down then.
const MINIMIZED_INTERVAL: Duration = Duration::from_millis(16);

/// Connects a winit window to ur-gui, and the windows that ur-gui needs in addition to it.
#[derive(Debug)]
pub struct Platform {
    window: WindowId,
    size: PhysicalSize<u32>,
    scale: f32,
    /// What each held key was reported as. Its release has to be reported as the same, even
    /// if the keyboard layout or Num Lock has changed in between.
    held_keys: Vec<(PhysicalKey, Key)>,
    held_buttons: usize,
    modifiers: Modifiers,
    /// The mouse has left the window while a button was held.
    left_window: bool,
    /// The finger that is used as a mouse. Others have no effect.
    finger: Option<u64>,
    cursor: MouseCursor,
    /// Where the input method was told that text is typed.
    text_input: Option<TextInputArea>,
    /// When the next frame is needed without anything happening.
    wake_at: Option<Instant>,
    /// It was not the system that wants the window to be drawn.
    has_requested_redraw: Cell<bool>,
    /// The last frame looked the same as the one before.
    was_unchanged: bool,
    /// Known from the first frame on.
    pixels: Option<ScreenPixels>,
    /// If there can be any.
    viewports: Option<Viewports>,
}

impl Platform {
    pub fn new(window: &Window) -> Self {
        Self::with_size(window.id(), window.inner_size(), window.scale_factor())
    }

    fn with_size(window: WindowId, size: PhysicalSize<u32>, scale: f64) -> Self {
        Self {
            window,
            size,
            scale: scale as f32,
            held_keys: Vec::new(),
            held_buttons: 0,
            modifiers: Modifiers::empty(),
            left_window: false,
            finger: None,
            cursor: MouseCursor::Arrow,
            text_input: None,
            wake_at: None,
            has_requested_redraw: Cell::new(false),
            was_unchanged: false,
            pixels: None,
            viewports: None,
        }
    }

    /// Lets windows of ur-gui leave the application's window, if the system allows that. Returns
    /// whether it does. The application then has to call
    /// [`show_viewports`](Self::show_viewports) in each frame.
    pub fn enable_viewports(&mut self, event_loop: &ActiveEventLoop, ctx: &mut Context) -> bool {
        if self.viewports.is_none() {
            self.viewports = Viewports::new(event_loop);
        }
        let is_supported = self.viewports.is_some();
        ctx.set_viewports_supported(is_supported);
        is_supported
    }

    /// The size of the window's content in logical pixels, for
    /// [`DrawData::begin`](ur_gui::draw::DrawData::begin).
    pub fn size(&self) -> Vec2 {
        vec2(self.size.width as f32, self.size.height as f32) / self.scale
    }

    /// The size of the window's content in physical pixels, for the renderer's surface. It is
    /// zero while a window is minimized on some platforms.
    pub fn physical_size(&self) -> [u32; 2] {
        [self.size.width, self.size.height]
    }

    /// Physical pixels per logical pixel.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Prepares for a frame. This also tells how the pixels of the screen are made up, for sharper
    /// text. If the window is transparent, call
    /// [`Context::set_opaque`](ur_gui::Context::set_opaque).
    pub fn begin_frame(&mut self, window: &Window, ctx: &mut Context) {
        let (size, scale) = (self.size(), self.scale);
        let pixels = (self.pixels).get_or_insert_with(|| ScreenPixels::new(window));
        ctx.set_subpixels(pixels.of_window(window));
        let Some(viewports) = &mut self.viewports else {
            ctx.set_display(size, scale);
            return;
        };
        if viewports.begin_frame(window, size, scale, pixels, ctx) {
            // Their releases go to somebody else.
            self.held_keys.clear();
            self.held_buttons = 0;
        }
        if self.left_window && viewports.captured.is_none() {
            self.left_window = false;
            viewports.mouse_left(ctx);
        }
        // A minimized window may have no size, but it will come back.
        if !viewports.is_main_minimized() || size.x > 0.0 && size.y > 0.0 {
            ctx.set_display(size, scale);
        }
    }

    /// Creates, moves and closes the windows in addition to the main one, so that they are as ur-gui
    /// wants them to be. Call it after [`end_frame`](Self::end_frame), and draw into them after
    /// that.
    pub fn show_viewports(
        &mut self,
        output: &FrameOutput,
        window: &Window,
        event_loop: &ActiveEventLoop,
    ) -> Result<(), OsError> {
        let Some(viewports) = &mut self.viewports else {
            return Ok(());
        };
        viewports.show(event_loop, &output.viewports, window)?;
        for other in &mut viewports.windows {
            set_cursor(&other.window, &mut other.cursor, output.cursor);
        }
        if let Some(id) = output.focus_viewport {
            let other = viewports.get(id).map(|other| &*other.window);
            other.unwrap_or(window).focus_window();
        }
        Ok(())
    }

    /// The window of a viewport. The main viewport is not here, since its window belongs to the
    /// application.
    pub fn viewport_window(&self, id: ViewportId) -> Option<&Arc<Window>> {
        let other = self.viewports.as_ref()?.get(id)?;
        Some(&other.window)
    }

    /// Asks for a frame, by an event that may go to any of the windows.
    pub fn request_redraw(&self, window: &Window) {
        self.has_requested_redraw.set(true);
        self.window_for_redraw(window).request_redraw();
    }

    fn window_for_redraw<'a>(&'a self, window: &'a Window) -> &'a Window {
        match &self.viewports {
            Some(viewports) => viewports.window_for_redraw(window),
            None => window,
        }
    }

    /// Does what a frame asks for: sets the mouse cursor, tells input methods where text is
    /// typed, opens links, and requests another frame if there has to be one right away.
    pub fn end_frame(&mut self, output: &FrameOutput, window: &Window) {
        set_cursor(window, &mut self.cursor, output.cursor);
        if output.text_input != self.text_input {
            self.update_text_input(output.text_input, window);
        }
        if let Some(pos) = output.set_mouse_pos {
            let mut others = self
                .viewports
                .iter()
                .flat_map(|viewports| &viewports.windows);
            // Not all platforms allow it, Wayland for example. Then it stays where it is.
            let _ = match others.find(|other| other.contains(pos)) {
                Some(other) => (other.window)
                    .set_cursor_position(physical_position(other.to_inside(pos), other.scale)),
                None => window.set_cursor_position(physical_position(pos, self.scale)),
            };
        }
        if let Some(url) = &output.open_url {
            // If there is no browser, nothing happens.
            let _ = open::that_detached(url);
        }
        let now = Instant::now();
        self.wake_at = wake_time(output.repaint, now);
        let viewports = self.viewports.as_ref();
        let follows_mouse = viewports.is_some_and(Viewports::follows_mouse);
        // Showing an image waits for the screen. If the application has none to show, this has to do so
        // instead. But the first of several changes may well be in the next frame.
        let is_waiting = output.is_unchanged && self.was_unchanged;
        self.was_unchanged = output.is_unchanged;
        if output.repaint == Repaint::Now || follows_mouse {
            if viewports.is_some_and(Viewports::is_main_minimized) {
                self.wake_at = Some(now + MINIMIZED_INTERVAL);
            } else if is_waiting {
                self.wake_at = Some(now + refresh_interval(window));
            } else {
                self.request_redraw(window);
            }
        }
    }

    /// Tells the input method which window it is needed in, and where.
    fn update_text_input(&mut self, area: Option<TextInputArea>, window: &Window) {
        let window_of = |id: ViewportId| {
            let other = self
                .viewports
                .as_ref()
                .and_then(|viewports| viewports.get(id));
            match other {
                Some(other) => Some((&*other.window, other.scale, other.to_inside(Vec2::ZERO))),
                None if id == ViewportId::MAIN => Some((window, self.scale, Vec2::ZERO)),
                // Its window is about to be created.
                None => None,
            }
        };
        let (before, now) = (
            self.text_input.map(|area| area.viewport),
            area.map(|a| a.viewport),
        );
        if before != now {
            if let Some((window, ..)) = before.and_then(window_of) {
                window.set_ime_allowed(false);
            }
            if let Some((window, ..)) = now.and_then(window_of) {
                window.set_ime_allowed(true);
            }
        }
        if let Some(TextInputArea { cursor, viewport }) = area
            && let Some((window, scale, offset)) = window_of(viewport)
        {
            let size = cursor.size() * scale;
            window.set_ime_cursor_area(
                physical_position(cursor.min + offset, scale),
                PhysicalSize::new(size.x, size.y),
            );
        }
        self.text_input = area;
    }

    /// Requests a frame if the time has come for one, and returns how long the event loop may
    /// sleep. Call it in
    /// [`about_to_wait`](winit::application::ApplicationHandler::about_to_wait).
    pub fn control_flow(&mut self, window: &Window) -> ControlFlow {
        if self.wake_at.is_some_and(|time| time <= Instant::now()) {
            self.wake_at = None;
            self.request_redraw(window);
        }
        self.wake_at
            .map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
    }

    /// Takes note of a window event and tells ur-gui what it needs to know. Call it with all window
    /// events; those of windows that are not related to ur-gui have no effect. Returns whether a
    /// frame is needed.
    pub fn window_event(
        &mut self,
        window: WindowId,
        event: &WindowEvent,
        ctx: &mut Context,
    ) -> bool {
        let mut needs_frame = matches!(
            event,
            WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::Occluded(false)
        );
        // Whatever it showed is gone if the system asks for it.
        let is_exposed = *event == WindowEvent::RedrawRequested
            && !self.has_requested_redraw.take()
            && !ctx.repaint_handle().is_requested();
        let viewports = self.viewports.as_ref();
        let id = if window == self.window {
            ViewportId::MAIN
        } else if let Some(other) = viewports.and_then(|viewports| viewports.find(window)) {
            other.id
        } else {
            return false;
        };
        if is_exposed {
            ctx.draw_everything();
            // That of the application's window is drawn right now.
            needs_frame |= id != ViewportId::MAIN;
        }
        if self.viewports.is_some() {
            needs_frame |= matches!(event, WindowEvent::Moved(_));
            if self.viewport_event(id, event, ctx) {
                return true;
            }
        }
        // The size of others is asked for at the start of a frame.
        let is_about_size = matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
        );
        if id == ViewportId::MAIN || !is_about_size {
            self.translate(event, |event| {
                ctx.push_event(event);
                needs_frame = true;
            });
        }
        needs_frame
    }

    /// Deals with events that mean something else if there are several windows. Returns whether that
    /// was one.
    fn viewport_event(&mut self, id: ViewportId, event: &WindowEvent, ctx: &mut Context) -> bool {
        let Some(viewports) = &mut self.viewports else {
            return false;
        };
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.left_window = false;
                viewports.mouse_moved(id, *position, self.scale, ctx);
            }
            // It may enter another one right away.
            WindowEvent::CursorEntered { .. } => self.left_window = false,
            WindowEvent::CursorLeft { .. } => self.left_window = true,
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = translate_button(*button) else {
                    return true;
                };
                let pressed = *state == ElementState::Pressed;
                if pressed {
                    self.held_buttons += 1;
                    viewports.captured.get_or_insert(id);
                } else {
                    self.held_buttons = self.held_buttons.saturating_sub(1);
                    if viewports.follows_mouse() {
                        viewports.ask_for_mouse(ctx);
                    }
                    if self.held_buttons == 0 {
                        viewports.captured = None;
                    }
                }
                ctx.push_event(Event::MouseButton { button, pressed });
            }
            WindowEvent::Touch(touch) => {
                let Some(phase) = track_finger(&mut self.finger, touch) else {
                    return true;
                };
                viewports.mouse_moved(id, touch.location, self.scale, ctx);
                match phase {
                    FingerPhase::Down => {
                        self.held_buttons += 1;
                        viewports.captured.get_or_insert(id);
                        ctx.push_event(Event::TouchStart);
                    }
                    FingerPhase::Moved => {}
                    FingerPhase::Up => {
                        self.held_buttons = self.held_buttons.saturating_sub(1);
                        if self.held_buttons == 0 {
                            viewports.captured = None;
                        }
                        ctx.push_event(LEFT_RELEASED);
                        // There is no mouse now that could be over anything.
                        viewports.mouse_left(ctx);
                    }
                }
            }
            WindowEvent::Focused(focused) => {
                // Keys and buttons that are held stay so from one window to the other.
                viewports.focus_changed(id, *focused, ctx);
            }
            WindowEvent::CloseRequested if id != ViewportId::MAIN => {
                ctx.push_viewport_event(id, ViewportEvent::CloseRequested);
            }
            _ => return false,
        }
        true
    }

    /// Takes note of a window event and passes on what it means for ur-gui, which may be
    /// nothing or several events. For applications without a [`Context`]; others use
    /// [`window_event`](Self::window_event).
    pub fn translate(&mut self, event: &WindowEvent, mut push: impl FnMut(Event)) {
        match event {
            WindowEvent::Resized(size) => self.size = *size,
            // A new size follows if there is one.
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = *scale_factor as f32;
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.left_window = false;
                let pos = vec2(position.x as f32, position.y as f32) / self.scale;
                push(Event::MouseMove { pos });
            }
            WindowEvent::CursorEntered { .. } => self.left_window = false,
            // While a button is held the mouse is still tracked, so that dragging works
            // outside the window.
            WindowEvent::CursorLeft { .. } if self.held_buttons > 0 => self.left_window = true,
            WindowEvent::CursorLeft { .. } => push(Event::MouseLeave),
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = translate_button(*button) else {
                    return;
                };
                let pressed = *state == ElementState::Pressed;
                push(Event::MouseButton { button, pressed });
                if pressed {
                    self.held_buttons += 1;
                } else {
                    self.held_buttons = self.held_buttons.saturating_sub(1);
                    if self.held_buttons == 0 && std::mem::take(&mut self.left_window) {
                        push(Event::MouseLeave);
                    }
                }
            }
            WindowEvent::Touch(touch) => {
                let Some(phase) = track_finger(&mut self.finger, touch) else {
                    return;
                };
                let pos = vec2(touch.location.x as f32, touch.location.y as f32) / self.scale;
                push(Event::MouseMove { pos });
                match phase {
                    FingerPhase::Down => {
                        self.held_buttons += 1;
                        push(Event::TouchStart);
                    }
                    FingerPhase::Moved => {}
                    FingerPhase::Up => {
                        self.held_buttons = self.held_buttons.saturating_sub(1);
                        push(LEFT_RELEASED);
                        push(Event::MouseLeave);
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let delta = match *delta {
                    MouseScrollDelta::LineDelta(x, y) => WheelDelta::Lines(vec2(x, y)),
                    MouseScrollDelta::PixelDelta(delta) => {
                        WheelDelta::Pixels(vec2(delta.x as f32, delta.y as f32) / self.scale)
                    }
                };
                push(Event::MouseWheel { delta });
            }
            // Synthetic presses are of keys that were held before the window had the focus,
            // and not meant for it.
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } if !(*is_synthetic && event.state.is_pressed()) => self.key_event(event, push),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = translate_modifiers(modifiers.state());
                push(Event::Modifiers(self.modifiers));
            }
            WindowEvent::Ime(Ime::Preedit(text, cursor)) => push(Event::Compose {
                text: text.clone(),
                cursor: *cursor,
            }),
            WindowEvent::Ime(Ime::Disabled) => push(Event::Compose {
                text: String::new(),
                cursor: None,
            }),
            WindowEvent::Ime(Ime::Commit(text)) => push_text(text, push),
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.held_keys.clear();
                    self.held_buttons = 0;
                }
                push(Event::Focus(*focused));
            }
            _ => {}
        }
    }

    fn key_event(&mut self, event: &KeyEvent, mut push: impl FnMut(Event)) {
        let pressed = event.state.is_pressed();
        let translate = || {
            keys::translate(
                &event.logical_key,
                &event.key_without_modifiers(),
                event.physical_key,
                event.location,
            )
        };
        if let Some(key) = self.track_key(event.physical_key, pressed, translate) {
            push(Event::Key { key, pressed });
        }
        if let Some(text) = event.text.as_ref().filter(|_| pressed)
            && types_text(self.modifiers)
        {
            push_text(text, push);
        }
    }

    /// What to report a key as.
    fn track_key(
        &mut self,
        physical: PhysicalKey,
        pressed: bool,
        translate: impl FnOnce() -> Option<Key>,
    ) -> Option<Key> {
        let held = self.held_keys.iter().position(|(p, _)| *p == physical);
        match (held, pressed) {
            (Some(index), true) => Some(self.held_keys[index].1),
            (Some(index), false) => Some(self.held_keys.swap_remove(index).1),
            (None, true) => {
                let key = translate()?;
                self.held_keys.push((physical, key));
                Some(key)
            }
            // Pressed before the window had the focus.
            (None, false) => None,
        }
    }
}

/// Whether keys pressed with these modifiers type something. winit reports the text of a key
/// even when it is part of a shortcut.
fn types_text(modifiers: Modifiers) -> bool {
    // Windows reports AltGr as Ctrl and Alt.
    let shortcut = modifiers.contains(Modifiers::CTRL) && !modifiers.contains(Modifiers::ALT);
    !shortcut && !modifiers.contains(Modifiers::SUPER)
}

/// Enter, Backspace and the like come with text on some platforms, but are keys.
fn push_text(text: &str, mut push: impl FnMut(Event)) {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    if !text.is_empty() {
        push(Event::Text(text));
    }
}

/// When to wake up for a frame, if nothing else does.
fn wake_time(repaint: Repaint, now: Instant) -> Option<Instant> {
    match repaint {
        Repaint::After(delay) => now.checked_add(delay.max(Duration::from_millis(1))),
        Repaint::Now | Repaint::Idle => None,
    }
}

/// How long the screen shows an image.
fn refresh_interval(window: &Window) -> Duration {
    let monitor = window.current_monitor();
    let rate = monitor.and_then(|monitor| monitor.refresh_rate_millihertz());
    Duration::from_secs(1000) / rate.filter(|&rate| rate > 0).unwrap_or(60_000)
}

fn physical_position(pos: Vec2, scale: f32) -> PhysicalPosition<f32> {
    let pos = pos * scale;
    PhysicalPosition::new(pos.x, pos.y)
}

fn set_cursor(window: &Window, current: &mut MouseCursor, wanted: MouseCursor) {
    if std::mem::replace(current, wanted) != wanted {
        window.set_cursor_visible(wanted != MouseCursor::Hidden);
        window.set_cursor(translate_cursor(wanted));
    }
}

fn translate_cursor(cursor: MouseCursor) -> CursorIcon {
    match cursor {
        MouseCursor::TextInput => CursorIcon::Text,
        MouseCursor::ResizeAll => CursorIcon::Move,
        MouseCursor::ResizeVertical => CursorIcon::NsResize,
        MouseCursor::ResizeHorizontal => CursorIcon::EwResize,
        MouseCursor::ResizeNesw => CursorIcon::NeswResize,
        MouseCursor::ResizeNwse => CursorIcon::NwseResize,
        MouseCursor::Hand => CursorIcon::Pointer,
        MouseCursor::Wait => CursorIcon::Wait,
        MouseCursor::Progress => CursorIcon::Progress,
        MouseCursor::NotAllowed => CursorIcon::NotAllowed,
        _ => CursorIcon::Default,
    }
}

fn translate_button(button: winit::event::MouseButton) -> Option<MouseButton> {
    Some(match button {
        winit::event::MouseButton::Left => MouseButton::Left,
        winit::event::MouseButton::Right => MouseButton::Right,
        winit::event::MouseButton::Middle => MouseButton::Middle,
        winit::event::MouseButton::Back => MouseButton::X1,
        winit::event::MouseButton::Forward => MouseButton::X2,
        winit::event::MouseButton::Other(_) => return None,
    })
}

const LEFT_RELEASED: Event = Event::MouseButton {
    button: MouseButton::Left,
    pressed: false,
};

/// What the finger does that is used as a mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FingerPhase {
    Down,
    Moved,
    Up,
}

/// `None` for all fingers but the first.
fn track_finger(finger: &mut Option<u64>, touch: &Touch) -> Option<FingerPhase> {
    match (touch.phase, *finger) {
        (TouchPhase::Started, None) => {
            *finger = Some(touch.id);
            Some(FingerPhase::Down)
        }
        (TouchPhase::Moved, Some(id)) if id == touch.id => Some(FingerPhase::Moved),
        (TouchPhase::Ended | TouchPhase::Cancelled, Some(id)) if id == touch.id => {
            *finger = None;
            Some(FingerPhase::Up)
        }
        _ => None,
    }
}

fn translate_modifiers(state: ModifiersState) -> Modifiers {
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::CTRL, state.control_key());
    modifiers.set(Modifiers::SHIFT, state.shift_key());
    modifiers.set(Modifiers::ALT, state.alt_key());
    modifiers.set(Modifiers::SUPER, state.super_key());
    modifiers
}

#[cfg(test)]
mod tests {

    use winit::event::DeviceId;
    use winit::keyboard::KeyCode;

    use super::*;

    const DEVICE: DeviceId = DeviceId::dummy();

    const WINDOW: WindowId = WindowId::dummy();

    fn platform() -> Platform {
        Platform::with_size(WINDOW, PhysicalSize::new(300, 150), 1.5)
    }

    fn events(platform: &mut Platform, event: WindowEvent) -> Vec<Event> {
        let mut out = Vec::new();
        platform.translate(&event, |event| out.push(event));
        out
    }

    fn button(state: ElementState) -> WindowEvent {
        WindowEvent::MouseInput {
            device_id: DEVICE,
            state,
            button: winit::event::MouseButton::Left,
        }
    }

    #[test]
    fn positions_and_sizes_are_logical() {
        let mut platform = platform();
        assert_eq!(platform.size(), vec2(200.0, 100.0));
        let position = PhysicalPosition::new(30.0, 15.0);
        let moved = WindowEvent::CursorMoved {
            device_id: DEVICE,
            position,
        };
        let pos = vec2(20.0, 10.0);
        assert_eq!(events(&mut platform, moved), [Event::MouseMove { pos }]);
        let wheel = WindowEvent::MouseWheel {
            device_id: DEVICE,
            delta: MouseScrollDelta::PixelDelta(position),
            phase: TouchPhase::Moved,
        };
        let delta = WheelDelta::Pixels(pos);
        assert_eq!(events(&mut platform, wheel), [Event::MouseWheel { delta }]);
        events(
            &mut platform,
            WindowEvent::Resized(PhysicalSize::new(600, 300)),
        );
        assert_eq!(platform.size(), vec2(400.0, 200.0));
        assert_eq!(platform.physical_size(), [600, 300]);
    }

    #[test]
    fn one_finger_is_a_mouse() {
        let mut platform = platform();
        let touch = |id, phase, x: f64| {
            WindowEvent::Touch(Touch {
                device_id: DEVICE,
                phase,
                location: PhysicalPosition::new(x, 15.0),
                force: None,
                id,
            })
        };
        let at = |x: f32| Event::MouseMove { pos: vec2(x, 10.0) };
        let down = events(&mut platform, touch(7, TouchPhase::Started, 30.0));
        assert_eq!(down, [at(20.0), Event::TouchStart]);
        // Another one changes nothing.
        assert_eq!(
            events(&mut platform, touch(8, TouchPhase::Started, 60.0)),
            []
        );
        assert_eq!(events(&mut platform, touch(8, TouchPhase::Ended, 60.0)), []);
        let moved = events(&mut platform, touch(7, TouchPhase::Moved, 45.0));
        assert_eq!(moved, [at(30.0)]);
        let up = events(&mut platform, touch(7, TouchPhase::Ended, 45.0));
        assert_eq!(up, [at(30.0), LEFT_RELEASED, Event::MouseLeave]);
        assert_eq!(platform.held_buttons, 0);
    }

    #[test]
    fn leaving_waits_for_the_end_of_a_drag() {
        let mut platform = platform();
        let left = || WindowEvent::CursorLeft { device_id: DEVICE };
        assert_eq!(events(&mut platform, left()), [Event::MouseLeave]);

        events(&mut platform, button(ElementState::Pressed));
        assert_eq!(events(&mut platform, left()), []);
        let released = events(&mut platform, button(ElementState::Released));
        assert_eq!(released.len(), 2);
        assert_eq!(released[1], Event::MouseLeave);
    }

    #[test]
    fn a_key_is_released_as_what_it_was_pressed_as() {
        let mut platform = platform();
        let physical = PhysicalKey::Code(KeyCode::KeyQ);
        let press = platform.track_key(physical, true, || Some(Key::A));
        assert_eq!(press, Some(Key::A));
        // The layout changes while it is held.
        let repeat = platform.track_key(physical, true, || Some(Key::Q));
        assert_eq!(repeat, Some(Key::A));
        let release = platform.track_key(physical, false, || Some(Key::Q));
        assert_eq!(release, Some(Key::A));
        let release = platform.track_key(physical, false, || Some(Key::Q));
        assert_eq!(release, None);
    }

    #[test]
    fn shortcuts_do_not_type() {
        assert!(types_text(Modifiers::empty()));
        assert!(types_text(Modifiers::SHIFT));
        assert!(types_text(Modifiers::CTRL | Modifiers::ALT));
        assert!(!types_text(Modifiers::CTRL));
        assert!(!types_text(Modifiers::CTRL | Modifiers::SHIFT));
        assert!(!types_text(Modifiers::SUPER));
    }

    #[test]
    fn control_characters_are_not_text() {
        let commit = |text: &str| WindowEvent::Ime(Ime::Commit(text.into()));
        let mut platform = platform();
        assert_eq!(
            events(&mut platform, commit("a\rä\u{7f}")),
            [Event::Text("aä".into())]
        );
        assert_eq!(events(&mut platform, commit("\u{8}")), []);
    }

    #[test]
    fn events_reach_the_context_and_call_for_a_frame() {
        let mut platform = platform();
        let mut ctx = Context::new();
        ctx.set_display(platform.size(), platform.scale());
        ctx.frame(|ui| assert_eq!(ui.display_size(), vec2(200.0, 100.0)));
        assert!(platform.window_event(WINDOW, &button(ElementState::Pressed), &mut ctx));
        assert!(!platform.window_event(WINDOW, &WindowEvent::CloseRequested, &mut ctx));
        let resized = WindowEvent::Resized(PhysicalSize::new(600, 300));
        assert!(platform.window_event(WINDOW, &resized, &mut ctx));
        ctx.set_display(platform.size(), platform.scale());
        ctx.frame(|ui| {
            assert!(ui.input().is_mouse_clicked(MouseButton::Left));
            assert_eq!(ui.display_size(), vec2(400.0, 200.0));
        });
    }

    #[test]
    fn the_event_loop_only_wakes_up_when_it_has_to() {
        let now = Instant::now();
        assert_eq!(wake_time(Repaint::Idle, now), None);
        // The frame has already been requested.
        assert_eq!(wake_time(Repaint::Now, now), None);
        let delay = Duration::from_secs(3);
        assert_eq!(wake_time(Repaint::After(delay), now), Some(now + delay));
        // Never so soon that the loop would spin.
        assert!(wake_time(Repaint::After(Duration::ZERO), now) > Some(now));
        assert_eq!(wake_time(Repaint::After(Duration::MAX), now), None);
    }
}
