//! Ported from `imgui.cpp`, "WINDOW FOCUS".

use super::{Role, WindowFlags, WindowIdx, WindowState, Windows};
use crate::Ui;
use crate::debug::log;
use crate::nav::NavLayer;
use crate::viewport::ViewportId;

impl Windows {
    /// The outermost window around the focused one.
    pub fn focused_root(&self) -> Option<WindowIdx> {
        self.focused.map(|idx| self[idx].root)
    }

    /// Whether `idx` is `parent` or inside of it. Docked windows are not inside of the one that
    /// they are docked in.
    pub fn is_child_of(&self, idx: WindowIdx, parent: WindowIdx) -> bool {
        let mut next = Some(idx);
        while let Some(idx) = next {
            if idx == parent {
                return true;
            }
            next = self[idx].parent.filter(|_| !self[idx].dock.is_active);
        }
        false
    }

    /// The same, but docked windows are inside of the one that they are docked in.
    pub fn is_dock_child_of(&self, idx: WindowIdx, parent: WindowIdx) -> bool {
        std::iter::successors(Some(idx), |idx| self[*idx].parent).any(|idx| idx == parent)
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
        let (idx, front) = (self[idx].dock_root, self[front].dock_root);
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

    /// Puts a window in front of the others, without giving it the focus.
    pub fn bring_to_front(&mut self, idx: WindowIdx) {
        Self::bring_to_end(&mut self.display_order, idx);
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
    pub(crate) fn focus_window_at(&mut self, window: Option<WindowIdx>) {
        if self.windows.focused != window {
            log!(
                self,
                FOCUS,
                "The focus goes to {}",
                self.windows.name_of(window)
            );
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

        // An item in another window loses the keyboard. Tabs belong to the window around them, but
        // stand for the one that gets the focus.
        let active_root = self.items.active_window.map(|idx| windows[idx].root);
        let is_own_tab = window.is_some_and(|idx| {
            let window = &windows[windows[idx].root];
            window.dock.node.is_some() && window.parent == self.items.active_window
        });
        if self.items.active.is_some()
            && active_root.is_some()
            && active_root != root
            && !is_own_tab
            && !self.items.active_survives_focus_loss
        {
            self.clear_active_id();
        }

        let (Some(idx), Some(root)) = (window, root) else {
            return;
        };
        let frame = self.frame_count;
        let windows = &mut self.windows;
        let top = windows.without_children(idx);
        windows[top].last_focused_child = Some(idx).filter(|idx| *idx != top);
        windows[root].last_frame_focused = frame;
        Windows::bring_to_end(&mut windows.focus_order, root);
        let front = windows[idx].dock_root;
        let flags = windows[idx].flags | windows[root].flags | windows[front].flags;
        if !flags.contains(WindowFlags::NO_BRING_TO_FRONT_ON_FOCUS) {
            windows.bring_to_front(front);
        }
    }

    /// Gives the focus to the root window of `idx`, or rather to that one of its child windows
    /// that had it last.
    pub(crate) fn focus_window_or_last_child(&mut self, idx: WindowIdx) {
        let inside = self.focused_in_dock_host(idx).unwrap_or(idx);
        self.focus_window_at(Some(self.windows.last_focused_child(inside)));
    }

    /// [`focus_window`](Self::focus_window), except if a modal window is open that the window is
    /// not part of. Then it is only brought to the front as far as that allows, and popups in
    /// front of the modal window are closed.
    pub(crate) fn focus_window_unless_below_modal(&mut self, window: Option<WindowIdx>) {
        if self.windows.focused == window {
            return self.focus_window_at(window);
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
            return self.focus_window_at(window);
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
        self.focus_topmost_window_with(under, |_| true);
    }

    /// The same, but only for windows in a viewport.
    pub(crate) fn focus_topmost_window_in(&mut self, viewport: ViewportId) {
        self.focus_topmost_window_with(None, |window| window.viewport == Some(viewport));
    }

    fn focus_topmost_window_with(
        &mut self,
        under: Option<WindowIdx>,
        is_meant: impl Fn(&WindowState) -> bool,
    ) {
        let windows = &self.windows;
        let under = under.map(|idx| windows[idx].root);
        let end = under.and_then(|idx| windows.focus_order.iter().position(|other| *other == idx));
        let candidates = &windows.focus_order[..end.unwrap_or(windows.focus_order.len())];
        let next = candidates.iter().rev().copied().find(|&idx| {
            let window = &windows[idx];
            window.was_active && !window.flags.contains(WindowFlags::NO_INPUTS) && is_meant(window)
        });
        match next {
            Some(idx) => self.focus_window_or_last_child(idx),
            None => self.focus_window_at(None),
        }
    }

    /// Gives the current window the focus, and brings it to the front.
    pub fn focus_current_window(&mut self) {
        self.focus_window_at(Some(self.current_window()));
    }
}
