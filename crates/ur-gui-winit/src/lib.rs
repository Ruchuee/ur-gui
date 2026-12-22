//! winit platform backend for ur-gui. See `docs/backends.md` for the contract it implements.
//!
//! A [`Platform`] goes with one window of the application, which owns the window and the
//! event loop. It translates [`WindowEvent`]s into [`Event`]s, tells the [`Context`] the size and
//! the scale factor, sets the mouse cursor, and lets the event loop sleep for as long as nothing
//! changes. [`SystemClipboard`] connects the clipboard. Additional windows follow once the core
//! asks for them.
//!
//! ```no_run
//! # use std::sync::Arc;
//! # use ur_gui::Context;
//! # use ur_gui_winit::Platform;
//! # use winit::{event::WindowEvent, event_loop::ActiveEventLoop, window::Window};
//! # struct App { window: Arc<Window>, platform: Platform, ctx: Context }
//! # impl App {
//! fn window_event(&mut self, event: WindowEvent) {
//!     if self.platform.window_event(&event, &mut self.ctx) {
//!         self.window.request_redraw();
//!     }
//!     if event == WindowEvent::RedrawRequested {
//!         self.platform.begin_frame(&mut self.ctx);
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

// Only the clipboard needs it, to share the connection of the window with Wayland.
#![deny(unsafe_code)]

mod clipboard;
mod keys;

use std::time::{Duration, Instant};

pub use clipboard::SystemClipboard;
use ur_gui::input::{Event, Key, Modifiers, MouseButton, WheelDelta};
use ur_gui::math::{Vec2, vec2};
use ur_gui::{Context, FrameOutput, MouseCursor, Repaint, TextInputArea};
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseScrollDelta, WindowEvent};
use winit::event_loop::ControlFlow;
use winit::keyboard::{ModifiersState, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorIcon, Window};

/// Connects a winit window to ur-gui.
#[derive(Clone, Debug)]
pub struct Platform {
    size: PhysicalSize<u32>,
    scale: f32,
    /// What each held key was reported as. Its release has to be reported as the same, even
    /// if the keyboard layout or Num Lock has changed in between.
    held_keys: Vec<(PhysicalKey, Key)>,
    held_buttons: usize,
    modifiers: Modifiers,
    /// The mouse has left the window while a button was held.
    left_window: bool,
    cursor: MouseCursor,
    /// Where the input method was told that text is typed.
    text_input: Option<TextInputArea>,
    /// When the next frame is needed without anything happening.
    wake_at: Option<Instant>,
}

impl Platform {
    pub fn new(window: &Window) -> Self {
        Self::with_size(window.inner_size(), window.scale_factor())
    }

    fn with_size(size: PhysicalSize<u32>, scale: f64) -> Self {
        Self {
            size,
            scale: scale as f32,
            held_keys: Vec::new(),
            held_buttons: 0,
            modifiers: Modifiers::empty(),
            left_window: false,
            cursor: MouseCursor::Arrow,
            text_input: None,
            wake_at: None,
        }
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

    /// Prepares for a frame in the window.
    pub fn begin_frame(&self, ctx: &mut Context) {
        ctx.set_display(self.size(), self.scale);
    }

    /// Does what a frame asks for: sets the mouse cursor, tells input methods where text is
    /// typed, opens links, and requests another frame if there has to be one right away.
    pub fn end_frame(&mut self, output: &FrameOutput, window: &Window) {
        if output.cursor != self.cursor {
            self.cursor = output.cursor;
            window.set_cursor_visible(output.cursor != MouseCursor::Hidden);
            window.set_cursor(translate_cursor(output.cursor));
        }
        if output.text_input != self.text_input {
            if output.text_input.is_some() != self.text_input.is_some() {
                window.set_ime_allowed(output.text_input.is_some());
            }
            if let Some(TextInputArea { cursor }) = output.text_input {
                let (pos, size) = (cursor.min, cursor.size());
                window.set_ime_cursor_area(
                    LogicalPosition::new(pos.x, pos.y),
                    LogicalSize::new(size.x, size.y),
                );
            }
            self.text_input = output.text_input;
        }
        if let Some(pos) = output.set_mouse_pos {
            // Not all platforms allow it, Wayland for example. Then it stays where it is.
            let _ = window.set_cursor_position(LogicalPosition::new(pos.x, pos.y));
        }
        if let Some(url) = &output.open_url {
            // If there is no browser, nothing happens.
            let _ = open::that_detached(url);
        }
        self.wake_at = wake_time(output.repaint, Instant::now());
        if output.repaint == Repaint::Now {
            window.request_redraw();
        }
    }

    /// Requests a frame if the time has come for one, and returns how long the event loop may
    /// sleep. Call it in
    /// [`about_to_wait`](winit::application::ApplicationHandler::about_to_wait).
    pub fn control_flow(&mut self, window: &Window) -> ControlFlow {
        if self.wake_at.is_some_and(|time| time <= Instant::now()) {
            self.wake_at = None;
            window.request_redraw();
        }
        self.wake_at
            .map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
    }

    /// Takes note of a window event and tells ur-gui what it needs to know. Call it with every
    /// event of the window. Returns whether a frame is needed.
    pub fn window_event(&mut self, event: &WindowEvent, ctx: &mut Context) -> bool {
        let mut needs_frame = matches!(
            event,
            WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::Occluded(false)
        );
        self.translate(event, |event| {
            ctx.push_event(event);
            needs_frame = true;
        });
        needs_frame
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
    use winit::dpi::PhysicalPosition;
    use winit::event::{DeviceId, TouchPhase};
    use winit::keyboard::KeyCode;

    use super::*;

    const DEVICE: DeviceId = DeviceId::dummy();

    fn platform() -> Platform {
        Platform::with_size(PhysicalSize::new(300, 150), 1.5)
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
        platform.begin_frame(&mut ctx);
        ctx.frame(|ui| assert_eq!(ui.display_size(), vec2(200.0, 100.0)));
        assert!(platform.window_event(&button(ElementState::Pressed), &mut ctx));
        assert!(!platform.window_event(&WindowEvent::CloseRequested, &mut ctx));
        let resized = WindowEvent::Resized(PhysicalSize::new(600, 300));
        assert!(platform.window_event(&resized, &mut ctx));
        platform.begin_frame(&mut ctx);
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
