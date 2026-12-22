//! Changing windows from outside of them, by their name.
//!
//! Ported from the functions of `imgui.cpp` that take a name: `SetWindowPos`, `SetWindowSize`,
//! `SetWindowCollapsed`, `SetWindowFocus`.

use super::WindowIdx;
use crate::Ui;
use crate::id::Id;
use crate::math::Vec2;

/// A window is found by the name that [`Ui::window`] got. Nothing happens if there has not been one
/// with it yet.
impl Ui {
    fn window_named(&self, name: &str) -> Option<WindowIdx> {
        let idx = self.windows.find(Id::new(name))?;
        (!self.windows[idx].is_child).then_some(idx)
    }

    /// Gives a window the focus, and brings it to the front. See also
    /// [`Window::focus`](crate::Window::focus).
    pub fn focus_window(&mut self, name: &str) {
        if let Some(idx) = self.window_named(name) {
            self.focus_window_at(Some(idx));
            self.repaint.now();
        }
    }

    /// Takes the focus from all windows, so that the keyboard is for the application.
    pub fn clear_focus(&mut self) {
        self.focus_window_at(None);
        self.repaint.now();
    }

    /// Moves a window that is shown somewhere else. Where a window is shown, there is
    /// [`Window::pos_when`](crate::Window::pos_when).
    pub fn move_window(&mut self, name: &str, pos: impl Into<Vec2>) {
        if let Some(idx) = self.window_named(name) {
            self.set_window_pos(idx, pos.into());
            self.repaint.now();
        }
    }

    /// Resizes a window that is shown somewhere else. An axis that is 0 fits the content.
    pub fn resize_window(&mut self, name: &str, size: impl Into<Vec2>) {
        if let Some(idx) = self.window_named(name) {
            self.set_window_size(idx, size.into());
            self.repaint.now();
        }
    }

    /// Reduces a window to its title bar, or shows all of it again. A docked window has none.
    pub fn collapse_window(&mut self, name: &str, collapsed: bool) {
        if let Some(idx) = self.window_named(name)
            && !self.windows[idx].dock.is_active
        {
            self.windows[idx].collapsed = collapsed;
            self.repaint.now();
        }
    }
}
