//! Ported from `imgui.cpp`, "WINDOW FOCUS".

use super::{WindowFlags, WindowIdx, Windows};
use crate::Ui;

impl Windows {
    /// The outermost window around the focused one.
    pub fn focused_root(&self) -> Option<WindowIdx> {
        self.focused.map(|idx| self[idx].root)
    }

    /// Whether `idx` is `parent` or inside of it.
    pub fn is_child_of(&self, idx: WindowIdx, parent: WindowIdx) -> bool {
        let mut next = Some(idx);
        while let Some(idx) = next {
            if idx == parent {
                return true;
            }
            next = self[idx].parent;
        }
        false
    }

    /// Child windows get the focus by way of their parent, so they are not in the list.
    pub(super) fn add_to_focus_order(&mut self, idx: WindowIdx) {
        if !self[idx].is_child {
            self.focus_order.push(idx);
        }
    }

    fn bring_to_end(order: &mut [WindowIdx], idx: WindowIdx) {
        if let Some(at) = order.iter().position(|other| *other == idx) {
            order[at..].rotate_left(1);
        }
    }
}

impl Ui {
    /// Gives a window the focus, and brings it to the front along with everything around and
    /// inside of it. `None` takes the focus from all windows.
    ///
    /// Ported from `FocusWindow`.
    pub(crate) fn focus_window(&mut self, window: Option<WindowIdx>) {
        let windows = &mut self.windows;
        if windows.focused != window {
            if let Some(previous) = windows.focused {
                windows[previous].last_focused_id = self.items.focused;
            }
            windows.focused = window;
            self.items.focused = window.and_then(|idx| windows[idx].last_focused_id);
            windows.focus_path.clear();
            let mut next = window;
            while let Some(idx) = next {
                windows.focus_path.push(windows.arena[idx.0 as usize].id);
                next = windows[idx].parent;
            }
        }
        let root = window.map(|idx| windows[idx].root);

        // An item in another window loses the keyboard.
        let active_root = self.items.active_window.map(|idx| windows[idx].root);
        if self.items.active.is_some()
            && active_root.is_some()
            && active_root != root
            && !self.items.active_survives_focus_loss
        {
            self.clear_active_id();
        }

        let (Some(idx), Some(root)) = (window, root) else {
            return;
        };
        let windows = &mut self.windows;
        windows[root].last_focused_child = Some(idx);
        Windows::bring_to_end(&mut windows.focus_order, root);
        let flags = windows[idx].flags | windows[root].flags;
        if !flags.contains(WindowFlags::NO_BRING_TO_FRONT_ON_FOCUS) {
            Windows::bring_to_end(&mut windows.display_order, root);
        }
    }

    /// Gives the focus to the root window of `idx`, or rather to that one of its child windows
    /// that had it last.
    pub(crate) fn focus_window_or_last_child(&mut self, idx: WindowIdx) {
        let last = self.windows[idx]
            .last_focused_child
            .filter(|&child| self.windows[child].was_active);
        self.focus_window(Some(last.unwrap_or(idx)));
    }

    /// Ported from `FocusTopMostWindowUnderOne`.
    pub(crate) fn focus_topmost_window(&mut self) {
        let windows = &self.windows;
        let next = windows.focus_order.iter().rev().copied().find(|&idx| {
            let window = &windows[idx];
            window.was_active && !window.flags.contains(WindowFlags::NO_MOUSE_INPUTS)
        });
        match next {
            Some(idx) => self.focus_window_or_last_child(idx),
            None => self.focus_window(None),
        }
    }

    /// Gives the current window the focus, and brings it to the front.
    pub fn focus_current_window(&mut self) {
        self.focus_window(Some(self.current_window()));
    }
}
