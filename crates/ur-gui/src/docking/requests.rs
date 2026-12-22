//! Docking and undocking, which happen at the start of the next frame.
//!
//! Ported from `imgui.cpp`, "Docking: ImGuiDockContext Docking/Undocking functions".

use super::{Axis, DockFlags, tab_bar_id};
use crate::Ui;
use crate::debug::{log, shown_id};
use crate::id::Id;
use crate::input::MouseButton;
use crate::math::Dir;
use crate::window::{WindowFlags, WindowIdx};

/// Next to a node: on which side, and which share of the space goes to the left or upper one.
pub(super) type Split = (Dir, f32);

#[derive(Clone, Copy, Debug)]
pub(super) enum DockRequest {
    Dock {
        /// Where to: a node, or a window that is not in one.
        window: WindowIdx,
        node: Option<Id>,
        /// A window, or the one around a floating node.
        payload: WindowIdx,
        split: Option<Split>,
    },
    UndockWindow(WindowIdx),
    UndockNode(Id),
}

impl Ui {
    pub(super) fn queue_dock_request(&mut self, request: DockRequest) {
        self.dock.requests.push(request);
        self.repaint.now();
    }

    pub(crate) fn queue_undock_window(&mut self, window: WindowIdx) {
        self.queue_dock_request(DockRequest::UndockWindow(window));
    }

    /// Has to come before windows are moved, so that one that was pulled out moves along.
    ///
    /// Ported from `DockContextNewFrameUpdateUndocking`.
    pub(crate) fn update_undocking(&mut self) {
        if !self.config.docking {
            if !self.dock.nodes.is_empty() {
                self.clear_dock_nodes();
            }
            return;
        }
        if !self.config.docking_splits {
            self.merge_all_splits();
        }
        for i in 0..self.dock.requests.len() {
            match self.dock.requests[i] {
                DockRequest::UndockWindow(window) => self.undock_window(window),
                DockRequest::UndockNode(node) if self.dock.contains(node) => {
                    self.undock_node(node);
                }
                _ => {}
            }
        }
    }

    /// Splits that were there before the application has turned them off.
    fn merge_all_splits(&mut self) {
        let mut order = std::mem::take(&mut self.dock.order);
        order.clear();
        let nodes = self.dock.nodes.iter();
        order.extend(
            nodes
                .filter(|(_, node)| node.is_root() && node.is_split())
                .map(|(id, _)| id),
        );
        for &node in &order {
            self.remove_child_nodes(node);
        }
        self.dock.order = order;
    }

    /// Ported from `DockContextNewFrameUpdateDocking`.
    pub(crate) fn update_docking(&mut self) {
        if !self.config.docking {
            return;
        }
        let mut requests = std::mem::take(&mut self.dock.requests);
        for request in requests.drain(..) {
            // The node may have been removed by the one before.
            if let DockRequest::Dock {
                window,
                node,
                payload,
                split,
            } = request
                && node.is_none_or(|node| self.dock.contains(node))
            {
                let node = node.unwrap_or_else(|| self.node_for_window(window));
                self.dock_into_node(node, Some(payload), split);
                self.mark_settings_dirty();
            }
        }
        self.dock.requests = requests;

        // Nodes come and go while they are updated.
        let mut order = std::mem::take(&mut self.dock.order);
        order.clear();
        order.extend(self.dock.nodes.iter().map(|(id, _)| id));
        for &node in &order {
            if self.dock.contains(node) && self.dock[node].is_floating() {
                self.update_dock_node(node);
            }
        }
        self.dock.order = order;
    }

    /// A new node in the place of a window, which is in it from now on.
    fn node_for_window(&mut self, window: WindowIdx) -> Id {
        // Several windows may have been dropped on it.
        if let Some(node) = self.windows[window].dock.node {
            return node;
        }
        let node = self.dock.add(None);
        let state = &self.windows[window];
        let (pos, size) = (state.pos, state.full_size);
        self.dock[node].viewport = state.viewport;
        self.dock[node].pos = pos;
        self.dock[node].size = size;
        self.add_window_to_node(node, window, true);
        if let Some(bar) = self.tab_bars.get_mut(tab_bar_id(node)) {
            bar.keep_order();
        }
        self.windows[window].dock.is_active = true;
        node
    }

    /// Without `payload`, it is only split.
    ///
    /// Ported from `DockContextProcessDock`.
    pub(super) fn dock_into_node(
        &mut self,
        node: Id,
        payload: Option<WindowIdx>,
        split: Option<Split>,
    ) {
        log!(
            self,
            DOCKING,
            "{:?} is docked in {}",
            payload.map(|idx| self.windows[idx].name.as_str()),
            shown_id(Some(node))
        );
        let mut node = node;
        // It is about to become a part of another one, or to be removed.
        let from = payload.and_then(|window| self.windows[window].dock.hosts.take());
        let next_selected = match (from, payload) {
            (Some(from), _) if !self.dock[from].is_split() => self
                .tab_bars
                .get(tab_bar_id(from))
                .and_then(|bar| bar.next_or_selected()),
            (None, Some(window)) => Some(self.windows[window].tab_id),
            _ => None,
        };

        if let Some((dir, ratio)) = split {
            // What is there now goes to the other side.
            let inheritor = usize::from(matches!(dir, Dir::Left | Dir::Up));
            self.split_node(node, Axis::of_side(dir), inheritor, ratio, from);
            let host = self.dock[node].host;
            if let Some(children) = self.dock[node].children {
                node = children[1 - inheritor];
            }
            self.dock[node].host = host;
        }
        self.dock[node].local_flags -= DockFlags::HIDDEN_TAB_BAR;

        if Some(node) == from {
            self.dock[node].wants_tab_bar_check = true;
        } else {
            // Before anything is added, so that the tabs that are there stay in front of it.
            if !self.dock[node].windows.is_empty() && !self.has_dock_tab_bar(node) {
                self.add_dock_tab_bar(node);
                for i in 0..self.dock[node].windows.len() {
                    let window = self.dock[node].windows[i];
                    self.add_window_tab(tab_bar_id(node), window, false);
                }
            }
            if let Some(from) = from {
                self.move_tree_into_node(node, from);
            } else if let Some(window) = payload {
                let old = self.windows[window].dock.id;
                self.windows[window].dock.order = None;
                self.dock[node].visible_window = Some(window);
                self.add_window_to_node(node, window, true);
                if let Some(old) = old {
                    self.rename_node(old, node);
                }
            }
        }
        if let Some(bar) = self.tab_bars.get_mut(tab_bar_id(node)) {
            bar.select_next(next_selected);
        }
    }

    /// Everything that is in the floating node `from` goes to `node`.
    fn move_tree_into_node(&mut self, node: Id, from: Id) {
        if !self.dock[from].is_split() {
            self.move_windows_to_node(node, from);
            self.rename_node(from, node);
        } else {
            if !self.dock[node].windows.is_empty() {
                // This is only allowed if a single node in the tree has windows that are shown.
                // The ones here join it, so that the tree is kept for when the others come back.
                let visible = self.dock[from]
                    .only_with_windows
                    .filter(|id| self.dock.contains(*id))
                    .unwrap_or_else(|| self.dock.first_leaf(from));
                self.move_windows_to_node(node, visible);
                self.move_windows_to_node(visible, node);
                self.rename_node(node, visible);
            }
            if std::mem::take(&mut self.dock[node].is_center) {
                // Only a node without children can be the center.
                let center = self.dock[from]
                    .last_focused
                    .filter(|&id| self.dock.contains(id) && !self.dock[id].is_split())
                    .filter(|&id| self.dock.root(id) == from)
                    .unwrap_or_else(|| self.dock.first_leaf(from));
                self.dock[center].is_center = true;
                let root = self.dock.root(node);
                self.dock[root].center = Some(center);
            }
            self.move_child_nodes(node, from);
        }
        self.remove_node(from, true);
        let root = self.dock.root(node);
        self.mark_nodes_with_center(root);
    }

    /// Ported from `DockContextProcessUndockWindow`.
    pub(super) fn undock_window(&mut self, window: WindowIdx) {
        self.undock_window_saving(window, None);
    }

    pub(super) fn undock_window_saving(&mut self, window: WindowIdx, saved: Option<Id>) {
        let was_docked = self.windows[window].dock.node.is_some();
        if was_docked {
            log!(self, DOCKING, "{:?} is undocked", self.windows[window].name);
        }
        match self.windows[window].dock.node {
            Some(node) => self.remove_window_from_node(node, window, saved),
            None => self.windows[window].dock.id = saved,
        }
        let state = &mut self.windows[window];
        state.collapsed = false;
        state.dock.is_active = false;
        state.dock.is_node_visible = false;
        state.dock.is_tab_visible = false;
        // Upstream leaves it as large as the place that it was in.
        let size = state.dock.floating_size.take().unwrap_or(state.full_size);
        let size = self.limit_undocked_size(size);
        let state = &mut self.windows[window];
        state.full_size = size;
        state.size = size;
        if was_docked {
            self.mark_settings_dirty();
        }
    }

    /// Ported from `DockContextProcessUndockNode`.
    fn undock_node(&mut self, node: Id) {
        let mut node = node;
        if self.dock[node].is_split() || self.dock[node].windows.is_empty() {
            return;
        }
        log!(self, DOCKING, "All of {} is undocked", shown_id(Some(node)));
        let host = self.dock[node].host;
        let state = &self.dock[node];
        if state.is_root() || state.is_center {
            // The node itself has to stay where it is.
            let (pos, size, wanted_size) = (state.pos, state.size, state.wanted_size);
            let new = self.dock.add(None);
            let state = &mut self.dock[new];
            (state.pos, state.size, state.wanted_size) = (pos, size, wanted_size);
            self.move_windows_to_node(new, node);
            self.rename_node(node, new);
            node = new;
        } else {
            self.take_out_of_parent(node);
        }
        for i in 0..self.dock[node].windows.len() {
            let window = self.dock[node].windows[i];
            let state = &mut self.windows[window];
            state.parent = None;
            state.root = window;
            state.dock_root = window;
            self.leave_viewport_of(window, host);
        }
        let size = self.limit_undocked_size(self.dock[node].size);
        let state = &mut self.dock[node];
        state.host = None;
        state.viewport = None;
        state.pos_authority = super::Authority::Node;
        state.size_authority = super::Authority::Node;
        state.size = size;
        state.wants_move = true;
        self.update_node_visibility(node);
        self.mark_settings_dirty();
    }

    /// Makes a node one by itself. Its sibling takes the place of both.
    pub(super) fn take_out_of_parent(&mut self, node: Id) {
        if let Some(parent) = self.dock[node].parent.take()
            && let Some(children) = self.dock[parent].children
        {
            let index = usize::from(children[1] == node);
            let mut rest = children.map(Some);
            rest[index] = None;
            self.merge_nodes(parent, rest, children[1 - index]);
        }
    }

    /// The window that the user moves by its title bar, its tab or a button there. If `undocks`,
    /// that pulls the node out of the tree that it is in, unless it is all there is of it.
    ///
    /// Ported from `StartMouseMovingWindowOrNode`.
    pub(crate) fn start_moving_window_or_node(
        &mut self,
        window: WindowIdx,
        node: Option<Id>,
        undocks: bool,
    ) {
        let is_clicked = self.input.is_mouse_clicked(MouseButton::Left);
        let is_dragged = self.input.is_mouse_dragging(MouseButton::Left);
        if let Some(node) = node.filter(|&node| undocks && self.can_undock_node(node)) {
            if is_dragged {
                self.queue_dock_request(DockRequest::UndockNode(node));
            }
        } else if (is_clicked || is_dragged) && self.windows.moving != Some(window) {
            self.start_moving_window(window, true);
        }
    }

    fn can_undock_node(&self, node: Id) -> bool {
        let state = &self.dock[node];
        let root = &self.dock[self.dock.root(node)];
        let is_alone = root.only_with_windows == Some(node) && root.center.is_none();
        !is_alone
            && !state.flags().contains(DockFlags::NO_UNDOCKING)
            && !state
                .windows
                .iter()
                .any(|&window| self.windows[window].dock.is_pinned)
            && state
                .visible_window
                .is_some_and(|window| !self.windows[window].flags.contains(WindowFlags::NO_MOVE))
    }

    /// Everything floats again.
    ///
    /// Ported from `DockContextClearNodes`.
    pub(super) fn clear_dock_nodes(&mut self) {
        for (_, settings) in self.settings.windows.iter_mut() {
            settings.dock_id = None;
        }
        for i in 0..self.windows.len() {
            let window = WindowIdx::from_index(i);
            let dock = &mut self.windows[window].dock;
            dock.hosts = None;
            if dock.node.is_some() || dock.id.is_some() {
                self.undock_window(window);
            }
        }
        let nodes: Vec<Id> = self.dock.nodes.iter().map(|(id, _)| id).collect();
        for node in nodes {
            self.remove_dock_tab_bar(node);
            self.dock.nodes.remove(node);
        }
        self.dock.requests.clear();
    }

    /// Undocks all windows in a tree.
    ///
    /// Ported from `DockBuilderRemoveNodeDockedWindows`.
    pub(super) fn undock_all_from(&mut self, root: Id) {
        let is_in_tree = |dock: &super::Docking, id: Option<Id>| {
            id.is_some_and(|id| dock.contains(id) && dock.root(id) == root)
        };
        for (_, settings) in self.settings.windows.iter_mut() {
            if is_in_tree(&self.dock, settings.dock_id) {
                settings.dock_id = None;
            }
        }
        for i in 0..self.windows.len() {
            let window = WindowIdx::from_index(i);
            if is_in_tree(&self.dock, self.windows[window].dock.id) {
                self.undock_window(window);
            }
        }
    }

    /// Everything that is in a tree goes to its outermost node.
    ///
    /// Ported from `DockBuilderRemoveNodeChildNodes`.
    pub(super) fn remove_child_nodes(&mut self, root: Id) {
        if !self.dock.contains(root) || !self.dock[root].is_split() {
            return;
        }
        let authority = (
            self.dock[root].pos_authority,
            self.dock[root].size_authority,
        );
        let mut nodes: Vec<Id> = (self.dock.nodes.iter())
            .map(|(id, _)| id)
            .filter(|&id| id != root && self.dock.root(id) == root)
            .collect();
        // From the inside out.
        nodes.sort_by_key(|&id| std::cmp::Reverse(self.dock.depth(id)));
        let is_space = self.dock[root].is_space;
        for &node in &nodes {
            self.move_windows_to_node(root, node);
            self.rename_node(node, root);
        }
        let state = &mut self.dock[root];
        state.children = None;
        state.axis = None;
        state.center = is_space.then_some(root);
        state.is_center = is_space;
        (state.pos_authority, state.size_authority) = authority;
        for node in nodes {
            self.dock[node].parent = None;
            self.dock[node].children = None;
            self.remove_node(node, false);
        }
        self.update_node_visibility(root);
    }
}
