//! Lets the programmer point at a widget, and finds out where in the source code it comes from.
//!
//! Ported from `UpdateDebugToolItemPicker` in `imgui.cpp`. That stops in the debugger at the widget.
//! This looks at the call stack itself, so no debugger is needed.

use std::backtrace::Backtrace;

use super::{HIGHLIGHT, shown_id};
use crate::Ui;
use crate::context::MouseCursor;
use crate::id::Id;
use crate::input::{Key, MouseButton};
use crate::math::{Color, Rect, vec2};

/// A function of the application on the way to a widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Caller {
    pub function: String,
    /// The file, the line and the column. `None` without debug information.
    pub place: Option<String>,
}

/// The widget that was chosen.
#[derive(Clone, Debug)]
pub(crate) struct Picked {
    pub id: Id,
    pub rect: Rect,
    pub window: String,
    /// From the inside out. `None` until the widget has been shown again.
    pub callers: Option<Vec<Caller>>,
}

#[derive(Debug, Default)]
pub(crate) struct Picker {
    /// The next click chooses.
    pub is_on: bool,
    pub picked: Option<Picked>,
}

impl Picker {
    /// The call stack of this item is wanted.
    pub fn wants(&self, id: Id) -> bool {
        self.picked
            .as_ref()
            .is_some_and(|picked| picked.id == id && picked.callers.is_none())
    }
}

impl Ui {
    /// Lets the next click choose a widget, whose origin is then shown in the
    /// [`debug_window`](Self::debug_window).
    ///
    /// Ported from `DebugStartItemPicker`.
    pub fn pick_item(&mut self) {
        self.debug.picker.is_on = true;
        self.repaint.now();
    }

    /// Called at the beginning of a frame.
    pub(super) fn update_picker(&mut self) {
        if !self.debug.picker.is_on {
            return;
        }
        self.set_mouse_cursor(MouseCursor::Hand);
        if self.input.is_key_pressed(Key::Escape) {
            self.debug.picker.is_on = false;
            return;
        }
        let hovered = self.items.hovered_previous;
        if !self.input.is_mouse_clicked(MouseButton::Left) {
            return;
        }
        // The widget itself should not notice.
        let own = Id::new("ur-gui item picker");
        self.input.set_button_owner(MouseButton::Left, own);
        if let Some(id) = hovered {
            self.debug.picker.is_on = false;
            self.debug.picker.picked = Some(Picked {
                id,
                rect: Rect::default(),
                window: String::new(),
                callers: None,
            });
            self.debug.is_watching = true;
            self.repaint.now();
        }
    }

    /// Called when the widget that was picked is submitted.
    pub(super) fn note_picked(&mut self, rect: Rect) {
        let window = self.windows[self.current_window()].name.clone();
        if let Some(picked) = &mut self.debug.picker.picked {
            picked.rect = rect;
            picked.window = window;
            picked.callers = Some(callers(&Backtrace::force_capture().to_string()));
        }
        self.repaint.now();
    }

    /// Says what a click would do, next to the mouse.
    pub(crate) fn draw_picker(&mut self) {
        let (true, Some(mouse)) = (self.debug.picker.is_on, self.input.mouse_pos()) else {
            return;
        };
        let viewport = self.viewports.mouse;
        let text = match self.items.hovered {
            Some(id) => format!(
                "{}\nClick to choose it, or press Escape",
                shown_id(Some(id))
            ),
            None => "Point at a widget, or press Escape".to_owned(),
        };
        let rect = self.debug.hovered_rect.take();
        let (font, background) = (self.font, self.style.colors[crate::style::Col::PopupBg]);
        let color = self.style.colors[crate::style::Col::Text];
        let limits = self.viewports[viewport].rect();
        let mut p = self.foreground_of(viewport);
        if let Some(rect) = rect {
            p.rect(rect.expand(vec2(2.0, 2.0))).stroke(HIGHLIGHT, 2.0);
        }
        let size = p
            .text([0.0, 0.0], &text)
            .font(font.id)
            .size(font.size)
            .measure();
        let padding = vec2(8.0, 6.0);
        let below = Rect::from_min_size(mouse + vec2(16.0, 20.0), size + padding * 2.0);
        let below = below.translate(-(below.max - limits.max).max(vec2(0.0, 0.0)));
        p.rect(below).fill(background.with_alpha(1.0));
        p.rect(below).stroke(HIGHLIGHT, 1.0);
        let color = Color { a: 1.0, ..color };
        p.text(below.min + padding, &text)
            .font(font.id)
            .size(font.size)
            .fill(color);
    }
}

/// Finds the functions of the application in a call stack, as the standard library writes it.
fn callers(stack: &str) -> Vec<Caller> {
    let mut callers: Vec<Caller> = Vec::new();
    // Whether the last function was one of those that are left out.
    let mut is_skipped = true;
    for line in stack.lines() {
        let line = line.trim_start();
        if let Some(place) = line.strip_prefix("at ") {
            if let Some(last) = callers.last_mut().filter(|_| !is_skipped) {
                last.place = Some(place.to_owned());
            }
            continue;
        }
        let numbered = line.split_once(": ");
        let Some((_, function)) = numbered.filter(|(number, _)| number.parse::<u32>().is_ok())
        else {
            continue;
        };
        is_skipped = !is_of_application(function);
        if !is_skipped {
            callers.push(Caller {
                function: without_hash(function).to_owned(),
                place: None,
            });
        }
    }
    callers
}

/// Whether a function is neither part of ur-gui, nor of what runs any Rust program.
fn is_of_application(function: &str) -> bool {
    const OTHERS: [&str; 8] = [
        "ur_gui::", "std::", "core::", "alloc::", "test::", "__rust", "rust_", "winit::",
    ];
    // `<ur_gui::Window>::show` and `<F as core::ops::FnOnce>::call_once`.
    let path = function.trim_start_matches('<');
    let path = path.split_once(" as ").map_or(path, |(_, of)| of);
    // What has no path is from another language.
    path.contains("::") && !OTHERS.iter().any(|other| path.starts_with(other))
}

/// Removes what the compiler adds to a name to make it unique.
fn without_hash(function: &str) -> &str {
    match function.rsplit_once("::h") {
        Some((name, hash)) if hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => {
            name
        }
        _ => function,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_application_is_listed() {
        let stack = "   0: std::backtrace::Backtrace::force_capture\n\
                     \x20            at /rustc/abc/library/std/src/backtrace.rs:312:18\n\
                     \x20  1: ur_gui::item::<impl ur_gui::context::Ui>::item_add_with\n\
                     \x20            at ./crates/ur-gui/src/item.rs:731:20\n\
                     \x20  2: ur_gui::widgets::button::<impl ur_gui::context::Ui>::button\n\
                     \x20  3: app::panel::h0123456789abcdef\n\
                     \x20            at ./src/main.rs:12:9\n\
                     \x20  4: <ur_gui::window::builder::Window>::show\n\
                     \x20            at ./crates/ur-gui/src/window/builder.rs:345:20\n\
                     \x20  5: <app::App as app::Draw>::draw::{{closure}}\n\
                     \x20  6: <F as core::ops::function::FnOnce<A>>::call_once\n\
                     \x20  7: main\n";
        let found = callers(stack);
        let expected = [
            ("app::panel", Some("./src/main.rs:12:9")),
            ("<app::App as app::Draw>::draw::{{closure}}", None),
        ];
        let found: Vec<_> = found
            .iter()
            .map(|caller| (caller.function.as_str(), caller.place.as_deref()))
            .collect();
        assert_eq!(found, expected);
    }
}
