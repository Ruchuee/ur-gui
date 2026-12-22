//! Which viewport a window is in.
//!
//! Ported from `WindowSelectViewport`, `WindowSyncOwnedViewport`, `AddUpdateViewport` and
//! `UpdateTryMergeWindowIntoHostViewport`.

use super::update::takes_inputs;
use super::{ViewportFlags, ViewportId, ViewportState};
use crate::Ui;
use crate::math::{PixelGrid, Rect};
use crate::window::{Role, WindowFlags, WindowIdx, WindowRequest};

impl Ui {
    /// Decides about the viewport of a window that begins, as far as that is possible before its
    /// size is known. [`place_in_viewport`](Self::place_in_viewport) does the rest.
    pub(crate) fn select_viewport(&mut self, idx: WindowIdx, request: &WindowRequest<'_>) {
        let main = ViewportId::MAIN;
        if !self.viewports.is_on {
            let window = &mut self.windows[idx];
            window.viewport = Some(main);
            window.owns_viewport = false;
            window.monitor = None;
            return;
        }
        let window = &self.windows[idx];
        if self.windows.depth() == 1 && !request.is_dock_host && !window.was_active {
            // The default window. Nobody knows yet whether there will be anything in it.
            self.windows[idx].viewport.get_or_insert(main);
            self.windows[idx].monitor = None;
            self.finish_selecting(idx);
            return;
        }
        let (role, parent, opener) = (window.role, window.parent, window.opener);
        let is_transient = role != Role::Window;
        let mut viewport = window.viewport;
        // Popups are somewhere else each time.
        if is_transient && window.appearing {
            viewport = None;
        }
        if viewport.is_none()
            && request.viewport.is_none()
            && is_transient
            && let Some(opener) = opener
            // Not if it is only there for widgets that are not in any window.
            && (self.windows.depth() > 2 || self.windows[opener].was_active)
        {
            viewport = self.windows[opener].viewport;
        }
        self.windows[idx].viewport = viewport;
        self.windows[idx].owns_viewport = false;

        let moving = self.windows.moving.map(|idx| self.windows[idx].dock_root);
        if let Some(wanted) = request.viewport {
            viewport = self.viewports.get(wanted).map(|viewport| viewport.id);
            if let Some(id) = viewport.filter(|id| request.is_dock_host && *id != main) {
                // The window that was there is about to be docked in this one.
                self.viewports[id].window = Some(idx);
            }
        } else if let Some(parent) = parent {
            viewport = self.windows[parent].viewport;
        } else if role == Role::Tooltip {
            viewport = Some(self.viewports.mouse);
        } else if self.always_wants_own_viewport(idx) {
            viewport = Some(self.add_viewport(idx, ViewportFlags::empty()));
        } else if moving == Some(idx) && self.input.mouse_pos().is_some() {
            if viewport.is_some_and(|id| self.viewports[id].window == Some(idx)) {
                viewport = Some(self.add_viewport(idx, ViewportFlags::empty()));
            }
        } else if viewport.is_some_and(|id| self.viewports[id].window == Some(idx))
            // Not while the window is being resized.
            && (self.items.active.is_none() || self.items.active_allows_overlap)
            && self.merge_into_main_viewport(idx)
        {
            viewport = Some(main);
        }
        if viewport.is_none() {
            viewport = Some(if self.merge_into_main_viewport(idx) {
                main
            } else {
                self.add_viewport(idx, ViewportFlags::empty())
            });
        }
        let mut id = viewport.unwrap_or(main);
        self.windows[idx].viewport = Some(id);

        // How far it may reach beyond the viewport.
        let mut monitor = None;
        let window = &self.windows[idx];
        if request.viewport.is_none() {
            if is_transient {
                monitor = self.monitor_for_transient(role, opener);
            } else if !window.is_inside_parent()
                && window.dock.node.is_none()
                && self.viewports[id].window.is_some_and(|other| other != idx)
            {
                let is_left = self.viewports[id].last_active < self.frame_count;
                if window.dock.is_host && is_left {
                    // Windows have been docked together, and go on in the same place.
                    self.viewports[id].window = Some(idx);
                } else if self.merge_into_main_viewport(idx) {
                    id = main;
                } else {
                    id = self.add_viewport(idx, ViewportFlags::NO_FOCUS_ON_APPEARING);
                }
                self.windows[idx].viewport = Some(id);
                monitor = self.viewports[id].monitor;
            } else if !window.is_inside_parent() {
                monitor = self.viewports[id].monitor;
            }
        }
        self.windows[idx].monitor = monitor;
        self.finish_selecting(idx);
    }

    fn finish_selecting(&mut self, idx: WindowIdx) {
        let id = self.windows[idx].viewport.unwrap_or(ViewportId::MAIN);
        let frame = self.frame_count;
        let viewport = &mut self.viewports[id];
        viewport.last_active = frame;
        self.windows[idx].owns_viewport = viewport.window == Some(idx);
    }

    /// The monitor that a popup, a menu or a tooltip has to stay on.
    ///
    /// Upstream goes by where the popup is, except when it appears. That depends on the monitor
    /// again, so between two of them it could jump back and forth.
    fn monitor_for_transient(&self, role: Role, opener: Option<WindowIdx>) -> Option<usize> {
        let at = if self.nav_places_popups(false) {
            self.nav_reference_pos(false)
        } else if role == Role::Tooltip {
            self.input.last_mouse_pos()
        } else {
            let opener = opener.and_then(|idx| self.windows[idx].viewport);
            if let Some(id) = opener.filter(|id| *id != ViewportId::MAIN) {
                return self.viewports[id].monitor;
            }
            self.popups.open[self.popups.depth - 1].pos
        };
        let found = self.viewports.monitor_at(at);
        found.or(self.viewports.main().monitor)
    }

    /// Lets a window that does not fit into its viewport have one of its own, and makes the
    /// viewport follow the window, or the other way round if the user has moved it by means of the
    /// system.
    pub(crate) fn place_in_viewport(&mut self, idx: WindowIdx, request: &WindowRequest<'_>) {
        let Some(id) = self.windows[idx].viewport.filter(|_| self.viewports.is_on) else {
            return;
        };
        let window = &self.windows[idx];
        let viewport = &self.viewports[id];
        if window.monitor.is_some()
            && !window.owns_viewport
            && !viewport.is_minimized
            && !viewport.rect().contains_rect(window.rect())
        {
            let id = self.add_viewport(idx, ViewportFlags::NO_FOCUS_ON_APPEARING);
            self.windows[idx].viewport = Some(id);
            self.finish_selecting(idx);
        }
        if self.windows[idx].owns_viewport {
            self.sync_viewport(idx, request);
        }
    }

    /// Ported from `WindowSyncOwnedViewport`.
    fn sync_viewport(&mut self, idx: WindowIdx, request: &WindowRequest<'_>) {
        let Some(id) = self.windows[idx].viewport else {
            return;
        };
        let viewport = &self.viewports[id];
        let (pos, size) = (viewport.pos, viewport.size);
        let (was_moved, was_resized) = (viewport.was_moved, viewport.was_resized);
        if was_moved && self.windows[idx].pos != pos {
            self.set_window_pos(idx, pos);
            self.mark_window_changed(idx);
        }
        if was_resized && self.windows[idx].size != size {
            let size = self.grid.round(size);
            let window = &mut self.windows[idx];
            window.full_size = size;
            window.size = size;
            self.mark_window_changed(idx);
        }
        if self.follow_window(idx) {
            self.update_viewport_monitor(id);
        }

        let window = &self.windows[idx];
        let (role, flags, opener) = (window.role, window.flags, window.opener);
        let is_brief = !matches!(role, Role::Window | Role::Modal);
        let config = &self.config;
        let mut wanted = self.viewports[id].flags;
        wanted.set(ViewportFlags::TOP_MOST, role == Role::Tooltip);
        wanted.set(
            ViewportFlags::NO_TASK_BAR_ICON,
            is_brief || !config.viewports_task_bar_icon && role != Role::Modal,
        );
        wanted.set(
            ViewportFlags::NO_DECORATION,
            is_brief || !config.viewports_decoration,
        );
        // They are closed when something else is clicked, so they need not come to the front, and
        // taking the focus from their window would make that look unused.
        wanted.set(ViewportFlags::NO_FOCUS_ON_CLICK, is_brief);
        if is_brief {
            wanted |= ViewportFlags::NO_FOCUS_ON_APPEARING;
        }
        wanted.set(ViewportFlags::NO_INPUTS, !takes_inputs(flags));
        let class = request.class;
        wanted = (wanted | class.viewport_flags) - class.viewport_flags_removed;

        // The default window for widgets outside of any may not be shown.
        let opened_by = opener.filter(|_| role != Role::Window && self.windows.depth() > 2);
        let parent = match (class.parent_viewport, opened_by) {
            (Some(parent), _) => Some(parent),
            (None, Some(opener)) => self.windows[opener].viewport,
            (None, None) => config.viewports_default_parent.then_some(ViewportId::MAIN),
        };
        let viewport = &mut self.viewports[id];
        viewport.flags = wanted;
        viewport.parent = parent.filter(|parent| *parent != id);
    }

    /// Gives the viewport the place of its window. Returns whether it had another one.
    pub(crate) fn follow_window(&mut self, idx: WindowIdx) -> bool {
        let window = &self.windows[idx];
        let (Some(id), true) = (window.viewport, window.owns_viewport) else {
            return false;
        };
        let rect = window.rect();
        let viewport = &mut self.viewports[id];
        let has_moved = viewport.rect() != rect;
        viewport.pos = rect.min;
        viewport.size = rect.size();
        has_moved
    }

    /// The same between two frames, when it can still take over the scale of another monitor.
    pub(crate) fn follow_moved_window(&mut self, idx: WindowIdx) {
        if self.follow_window(idx)
            && let Some(id) = self.windows[idx].viewport
        {
            self.update_viewport_monitor(id);
        }
    }

    /// The pixels that a window has to be aligned with, also before it begins.
    pub(crate) fn grid_of(&self, idx: WindowIdx) -> PixelGrid {
        if !self.viewports.is_on {
            return self.grid;
        }
        let window = &self.windows[idx];
        let parent = window
            .parent
            .and_then(|parent| self.windows[parent].viewport);
        let viewport = parent.or(window.viewport);
        let viewport = viewport.and_then(|id| self.viewports.get(id));
        viewport.map_or(self.grid, |viewport| viewport.grid)
    }

    /// Whether the window never becomes a part of the main viewport.
    ///
    /// Ported from `GetWindowAlwaysWantOwnViewport`.
    fn always_wants_own_viewport(&self, idx: WindowIdx) -> bool {
        let window = &self.windows[idx];
        (!self.config.viewports_merge || window.dock.class.wants_own_viewport)
            && !window.is_inside_parent()
            && matches!(window.role, Role::Window | Role::Modal)
    }

    /// Gives a window its own viewport, or updates the one that it has.
    ///
    /// Ported from `AddUpdateViewport`.
    fn add_viewport(&mut self, idx: WindowIdx, flags: ViewportFlags) -> ViewportId {
        let window = &self.windows[idx];
        let (rect, window_flags) = (window.rect(), window.flags);
        let mut flags = flags;
        let moving = self.windows.moving.map(|idx| self.windows[idx].dock_root);
        if moving == Some(idx) || window_flags.contains(WindowFlags::NO_FOCUS_ON_APPEARING) {
            flags |= ViewportFlags::NO_FOCUS_ON_APPEARING;
        } else if window.role == Role::Modal {
            flags -= ViewportFlags::NO_FOCUS_ON_APPEARING;
        }
        let frame = self.frame_count;
        // While the application starts, its own window should have the focus.
        if frame <= 3 {
            flags |= ViewportFlags::NO_FOCUS_ON_APPEARING;
        }
        let id = match self.viewports.owned_by(idx) {
            Some(id) => id,
            None => {
                let viewports = &mut self.viewports;
                viewports.last_id += 1;
                let id = ViewportId(viewports.last_id);
                let mut viewport = ViewportState::new(id, &self.shared);
                viewport.window = Some(idx);
                viewport.pos = rect.min;
                viewport.size = rect.size();
                viewports.list.push(viewport);
                // This is where it is going to appear, whether it gets the focus or not.
                viewports.bring_to_front(id);
                self.update_viewport_monitor(id);
                let density = self.viewports[id].grid.density();
                let viewport = &mut self.viewports[id];
                self.shared.set_full_clip_rect(rect);
                viewport.background.reset(&self.shared, density);
                viewport.foreground.reset(&self.shared, density);
                viewport.dim.reset(&self.shared, density);
                id
            }
        };
        let viewport = &mut self.viewports[id];
        if !viewport.was_moved {
            viewport.pos = rect.min;
        }
        if !viewport.was_resized {
            viewport.size = rect.size();
        }
        viewport.flags = flags;
        viewport.last_active = frame;
        self.update_viewport_monitor(id);
        id
    }

    /// Whether one viewport is in front of another, as far as that is known.
    fn is_viewport_above(&self, above: ViewportId, below: ViewportId) -> bool {
        let (upper, lower) = (&self.viewports[above], &self.viewports[below]);
        upper.parent == Some(below) || upper.stamp > lower.stamp
    }

    /// Makes a window a part of the main viewport if it is completely inside of that, and no other
    /// one is in between. Returns whether it did.
    ///
    /// Ported from `UpdateTryMergeWindowIntoHostViewport`.
    pub(crate) fn merge_into_main_viewport(&mut self, idx: WindowIdx) -> bool {
        let main = ViewportId::MAIN;
        let window = &self.windows[idx];
        let (from, rect) = (window.viewport, window.rect());
        if from == Some(main)
            || self.viewports.main().is_minimized
            || !self.viewports.main().rect().contains_rect(rect)
            || self.always_wants_own_viewport(idx)
        {
            return false;
        }
        let is_covered = self.viewports.iter().any(|other| {
            other.id != main
                && Some(other.id) != from
                && other.is_shown
                && Rect::overlaps(&other.rect(), rect)
                && self.is_viewport_above(other.id, main)
                && from.is_none_or(|from| self.is_viewport_above(from, other.id))
        });
        if is_covered {
            return false;
        }
        if from.is_some_and(|from| self.viewports[from].window == Some(idx)) {
            // Along with everything that is in it.
            for window in self.windows.iter_mut() {
                if window.viewport == from {
                    window.viewport = Some(main);
                    window.owns_viewport = false;
                }
            }
        }
        let window = &mut self.windows[idx];
        window.viewport = Some(main);
        window.owns_viewport = false;
        if !window
            .flags
            .contains(WindowFlags::NO_BRING_TO_FRONT_ON_FOCUS)
        {
            self.windows.bring_to_front(idx);
        }
        self.repaint.now();
        true
    }

    /// Hands the viewport of the window around a dock node to the only window that is left in it.
    pub(crate) fn inherit_viewport(&mut self, heir: WindowIdx, from: WindowIdx) {
        let Some(id) = self.windows[from].viewport else {
            return;
        };
        let is_owned = std::mem::take(&mut self.windows[from].owns_viewport);
        self.windows[heir].viewport = Some(id);
        self.windows[heir].owns_viewport = is_owned;
        if is_owned {
            self.windows[from].viewport = None;
            self.viewports[id].window = Some(heir);
        }
    }
}
