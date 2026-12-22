//! Ported from `imgui.cpp`, "WINDOW FOCUS".

use super::{Role, WindowFlags, WindowIdx, Windows};
use crate::Ui;
use crate::nav::NavLayer;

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
        if self[idx].parent.is_none() {
            self.focus_order.push(idx);
        }
    }

    /// The child window of `idx` that had the focus last, or itself.
    pub fn last_focused_child(&self, idx: WindowIdx) -> WindowIdx {
        self[idx]
            .last_focused_child
            .filter(|&child| self[child].was_active)
            .unwrap_or(idx)
    }

    /// The window around `idx` that is no child.
    fn without_children(&self, idx: WindowIdx) -> WindowIdx {
        let mut idx = idx;
        while self[idx].is_child
            && let Some(parent) = self[idx].parent
        {
            idx = parent;
        }
        idx
    }

    /// Whether one window is in front of another.
    pub fn is_above(&self, above: WindowIdx, below: WindowIdx) -> bool {
        self.display_order
            .iter()
            .rev()
            .find(|&&idx| idx == above || idx == below)
            == Some(&above)
    }

    /// Of a window and those that were begun in it, the one furthest back.
    pub fn lowest_within(&self, idx: WindowIdx) -> WindowIdx {
        let at = self.display_order.iter().position(|other| *other == idx);
        let mut lowest = idx;
        for &other in self.display_order[..at.unwrap_or(0)].iter().rev() {
            if self[other].parent.is_some() {
                continue;
            }
            if !self.is_within(other, idx) {
                break;
            }
            if self[other].is_visible() && self[other].role != Role::Tooltip {
                lowest = other;
            }
        }
        lowest
    }

    /// Puts a window right behind another one.
    fn bring_behind(&mut self, idx: WindowIdx, front: WindowIdx) {
        let (idx, front) = (self[idx].root, self[front].root);
        let order = &mut self.display_order;
        if idx == front {
            return;
        }
        if let Some(at) = order.iter().position(|other| *other == idx) {
            order.remove(at);
            let front = order.iter().position(|other| *other == front);
            order.insert(front.unwrap_or(at), idx);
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
        if self.windows.focused != window {
            self.set_nav_window(window);
            let state = window.map(|idx| &self.windows[idx].nav);
            self.items.focused = state.and_then(|nav| nav.last_ids[0]);
            let scope = state.map(|nav| nav.scope);
            self.nav.layer = NavLayer::Main;
            self.nav.is_alive = false;
            self.set_nav_scope(scope);
            self.close_popups_over(window, false);
        }
        let windows = &mut self.windows;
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
        let top = windows.without_children(idx);
        windows[top].last_focused_child = Some(idx).filter(|idx| *idx != top);
        Windows::bring_to_end(&mut windows.focus_order, root);
        let flags = windows[idx].flags | windows[root].flags;
        if !flags.contains(WindowFlags::NO_BRING_TO_FRONT_ON_FOCUS) {
            Windows::bring_to_end(&mut windows.display_order, root);
        }
    }

    /// Gives the focus to the root window of `idx`, or rather to that one of its child windows
    /// that had it last.
    pub(crate) fn focus_window_or_last_child(&mut self, idx: WindowIdx) {
        self.focus_window(Some(self.windows.last_focused_child(idx)));
    }

    /// [`focus_window`](Self::focus_window), except if a modal window is open that the window is
    /// not part of. Then it is only brought to the front as far as that allows, and popups in
    /// front of the modal window are closed.
    pub(crate) fn focus_window_unless_below_modal(&mut self, window: Option<WindowIdx>) {
        if self.windows.focused == window {
            return self.focus_window(window);
        }
        let windows = &self.windows;
        let blocks = |idx: &WindowIdx| {
            let modal = &windows[*idx];
            modal.role == Role::Modal
                && (modal.active || modal.was_active)
                && window.is_none_or(|window| !windows.is_within(window, *idx))
        };
        let open = self.popups.open.iter().filter_map(|popup| popup.window);
        let Some(modal) = open.into_iter().find(blocks) else {
            return self.focus_window(window);
        };
        if let Some(window) = window
            && self.windows[window].root == window
            && !self.windows[window]
                .flags
                .contains(WindowFlags::NO_BRING_TO_FRONT_ON_FOCUS)
        {
            self.windows.bring_behind(window, modal);
        }
        self.close_popups_over(self.popups.top_modal(&self.windows), false);
    }

    /// Gives the focus to the window that had it last and is still there.
    pub(crate) fn focus_topmost_window(&mut self) {
        self.focus_topmost_window_under(None);
    }

    /// The same, but only for windows that are further back than `under`.
    ///
    /// Ported from `FocusTopMostWindowUnderOne`.
    pub(crate) fn focus_topmost_window_under(&mut self, under: Option<WindowIdx>) {
        let windows = &self.windows;
        let under = under.map(|idx| windows[idx].root);
        let end = under.and_then(|idx| windows.focus_order.iter().position(|other| *other == idx));
        let candidates = &windows.focus_order[..end.unwrap_or(windows.focus_order.len())];
        let next = candidates.iter().rev().copied().find(|&idx| {
            let window = &windows[idx];
            window.was_active && !window.flags.contains(WindowFlags::NO_INPUTS)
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
