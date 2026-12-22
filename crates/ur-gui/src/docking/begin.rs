//! What docking changes about a window that begins.
//!
//! Ported from `BeginDocked`, `DockContextBindNodeToWindow` and `SetWindowDock` in `imgui.cpp`.

use super::{Authority, HostState, tab_bar_id};
use crate::Ui;
use crate::id::Id;
use crate::math::Vec2;
use crate::window::{Cond, WindowFlags, WindowIdx, WindowRequest};

impl Ui {
    /// Docks a window, or undocks it.
    ///
    /// Ported from `SetWindowDock`.
    pub(crate) fn set_window_dock(&mut self, window: WindowIdx, id: Option<Id>, cond: Cond) {
        if !self.windows[window].dock.allowed.take(cond) {
            return;
        }
        // If it is split, the window goes to the center, or to where the focus was last.
        let id = id.map(|id| {
            if !self.dock.contains(id) || !self.dock[id].is_split() {
                return id;
            }
            let root = self.dock.root(id);
            let state = &self.dock[root];
            state
                .center
                .or(state.last_focused)
                .filter(|&id| self.dock.contains(id) && !self.dock[id].is_split())
                .unwrap_or_else(|| self.dock.first_leaf(root))
        });
        let dock = &self.windows[window].dock;
        if dock.id == id {
            return;
        }
        if id.is_none() {
            self.undock_window(window);
            return;
        }
        if let Some(node) = dock.node {
            self.remove_window_from_node(node, window, None);
        }
        self.windows[window].dock.id = id;
    }

    /// Finds the place of a window that is docked, and changes what it was asked to be like to go
    /// with that. `was_docked` is whether it was the last time. Returns the window that this one is a
    /// part of, if there is any.
    pub(crate) fn begin_docked(
        &mut self,
        window: WindowIdx,
        open: Option<&mut bool>,
        request: &mut WindowRequest<'_>,
        was_docked: bool,
    ) -> Option<WindowIdx> {
        let frame = self.frame_count;
        if self.wants_own_tab_bar(window) {
            if self.windows[window].dock.id.is_none() {
                let id = self.dock.new_id();
                self.windows[window].dock.id = Some(id);
            }
        } else {
            // An application that moves the window wants it to be there. Where it starts is only
            // about windows that are not docked.
            let state = &self.windows[window];
            let is_moved = request.pos.is_some_and(|(_, cond, _)| {
                cond != Cond::FirstUseEver && state.is_pos_allowed(cond)
            });
            if state.flags.contains(WindowFlags::NO_DOCKING) || is_moved {
                if state.dock.id.is_some() {
                    self.undock_window(window);
                }
                return None;
            }
        }
        let state = &self.windows[window];
        state.dock.id?;
        let node = match state.dock.node {
            Some(node) => node,
            None => self.bind_window_to_node(window)?,
        };

        let root = self.dock.root(node);
        if self.dock[root].last_alive < frame && !self.is_dock_space_kept(root) {
            // The dock space is gone, or it comes after this window.
            self.undock_window(window);
            return None;
        }
        if self.dock[root].last_kept == frame || self.dock[node].last_alive < frame {
            let dock = &mut self.windows[window].dock;
            dock.is_active = true;
            dock.is_node_visible = self.dock[root].last_kept == frame;
            return None;
        }
        self.store_dock_colors(window);

        let state = &self.dock[node];
        let Some(host) = state.host else {
            // Often a window has a node only because it was docked at some time.
            if state.host_state == HostState::HiddenForMeasuring {
                self.windows[window].dock.is_active = true;
            }
            if state.windows.len() > 1 && self.windows[window].appearing {
                self.hide_until_docked(window);
                self.repaint.now();
            }
            return None;
        };
        if self.windows[window].begin_order < self.windows[host].begin_order {
            self.undock_window(window);
            return None;
        }
        self.dock[node].host_state = HostState::Visible;

        let state = &self.dock[node];
        let (pos, size) = (state.pos, state.size);
        let is_tab_visible = state.visible_window == Some(window);
        let shows_tab_bar = state.shows_tab_bar();
        let closed_tab = state.closed_tab;
        let order = self.tab_bars.get(tab_bar_id(node));
        let tab = self.windows[window].tab_id;
        let order = order.and_then(|bar| bar.position(tab));

        let window = &mut self.windows[window];
        if !was_docked && window.dock.floating_size.is_none() {
            // For when it is pulled out again. A new window has none yet.
            let wanted = request.size.map_or(Vec2::ZERO, |(size, _)| size);
            let known = if window.full_size.x > 0.0 && window.full_size.y > 0.0 {
                window.full_size
            } else {
                wanted
            };
            window.dock.floating_size = Some(known).filter(|size| size.x > 0.0 && size.y > 0.0);
        }
        request.pos = Some((pos, Cond::Always, Vec2::ZERO));
        request.size = Some((size.max(Vec2::splat(1.0)), Cond::Always));
        request.limits = None;
        request.constrain = None;
        window.dock.is_active = true;
        window.dock.is_node_visible = true;
        window.dock.is_tab_visible = is_tab_visible;
        window.flags |= WindowFlags::NO_RESIZE;
        // The space for a title bar is where the tabs are.
        window.flags.set(WindowFlags::NO_TITLE_BAR, !shows_tab_bar);
        // Not in its first frame, in which several windows may come at once.
        if window.was_active
            && let Some(order) = order
        {
            window.dock.order = u16::try_from(order).ok();
        }
        if closed_tab == Some(tab)
            && let Some(open) = open
        {
            *open = false;
        }
        Some(host)
    }

    /// Whether the windows of a dock space stay there although it is not shown: because the
    /// application says so, or because it is in a window that is collapsed or behind another tab.
    /// Upstream only does the former.
    fn is_dock_space_kept(&mut self, root: Id) -> bool {
        let frame = self.frame_count;
        let state = &self.dock[root];
        if !state.is_space {
            return false;
        }
        let mut next = state.host.and_then(|host| self.windows[host].parent);
        while let Some(owner) = next {
            let owner = &self.windows[owner];
            if owner.is_begun_in(frame) {
                let is_kept = owner.skip_items;
                if is_kept {
                    self.dock[root].last_kept = frame;
                }
                return is_kept;
            }
            next = owner.parent;
        }
        false
    }

    /// Whether a node is a part of a dock space, and not of a floating group.
    pub(crate) fn is_in_dock_space(&self, node: Id) -> bool {
        self.dock[self.dock.root(node)].is_space
    }

    /// Ported from `DockContextBindNodeToWindow`.
    fn bind_window_to_node(&mut self, window: WindowIdx) -> Option<Id> {
        let id = self.windows[window].dock.id?;
        if !self.dock.contains(id) {
            let node = self.dock.add(Some(id));
            let state = &mut self.dock[node];
            state.pos_authority = Authority::Window;
            state.size_authority = Authority::Window;
            state.last_alive = self.frame_count;
        } else if self.dock[id].is_split() {
            self.undock_window(window);
            return None;
        }
        // A node that was not visible may never have been given a size.
        let was_visible = self.dock[id].is_visible;
        if !was_visible {
            let mut shown = id;
            while let Some(parent) = self.dock[shown].parent
                && !self.dock[shown].is_visible
            {
                shown = parent;
            }
            let root = self.dock.root(id);
            self.mark_nodes_with_center(root);
            let (pos, size) = (self.dock[shown].pos, self.dock[shown].size);
            self.lay_out_nodes(shown, pos, size, Some(id));
        }
        self.add_window_to_node(id, window, true);
        // It will be in the next frame.
        self.dock[id].is_visible = was_visible;
        self.repaint.now();
        Some(id)
    }

    /// Whether a docked window that appears should leave the focus where it is, since another one
    /// in the same place was selected the last time. Without this, the application would always
    /// start with the last tab.
    pub(crate) fn leaves_focus_to_other_tab(&self, window: WindowIdx) -> bool {
        let state = &self.windows[window];
        let Some(node) = state.dock.node else {
            return false;
        };
        let bar = self.tab_bars.get(tab_bar_id(node));
        let selected = self.dock[node].selected_tab;
        bar.is_some_and(|bar| !bar.was_shown())
            && selected.is_some_and(|selected| selected != state.tab_id)
    }

    /// The window that can be seen in a node that `host` is the window of.
    pub(crate) fn visible_in_dock_host(&self, host: WindowIdx) -> Option<WindowIdx> {
        self.dock[self.windows[host].dock.hosts?].visible_window
    }

    /// The window that has the focus inside of a floating node, or had it last.
    ///
    /// Ported from `NavRestoreLastChildNavWindow`.
    pub(crate) fn focused_in_dock_host(&self, host: WindowIdx) -> Option<WindowIdx> {
        let root = self.windows[host].dock.hosts?;
        let node = self.dock[root]
            .last_focused
            .filter(|&id| self.dock.contains(id) && !self.dock[id].windows.is_empty())
            .or(self.dock[root].only_with_windows)
            .unwrap_or(root);
        let bar = self.tab_bars.get(tab_bar_id(node))?;
        let is_shown = |tab| {
            let window = self.window_of_tab(node, tab);
            window.is_some_and(|idx| self.windows[idx].was_active)
        };
        let tab = bar.selected().filter(|&tab| is_shown(tab));
        let tab = tab.or_else(|| bar.most_recent(is_shown))?;
        self.window_of_tab(node, tab)
    }
}
