//! Splitting and merging nodes, and how the space is shared between them.
//!
//! Ported from `imgui.cpp`, "Docking: ImGuiDockNode Tree manipulation functions" and those that
//! add windows to nodes.

use super::{Authority, Axis, DockFlags, HostState, tab_bar_id};
use crate::Ui;
use crate::debug::{log, shown_id};
use crate::id::Id;
use crate::math::{Rect, Vec2, vec2};
use crate::style::Col;
use crate::widgets::SplitterSizes;
use crate::window::WindowIdx;

impl Ui {
    pub(super) fn has_dock_tab_bar(&self, node: Id) -> bool {
        self.tab_bars.get(tab_bar_id(node)).is_some()
    }

    pub(super) fn remove_dock_tab_bar(&mut self, node: Id) {
        self.tab_bars.remove(tab_bar_id(node));
    }

    /// Ported from `DockNodeAddWindow`.
    pub(super) fn add_window_to_node(&mut self, node: Id, window: WindowIdx, to_tab_bar: bool) {
        if let Some(old) = self.windows[window].dock.node {
            self.remove_window_from_node(old, window, None);
        }
        let state = &mut self.dock[node];
        if state.host.is_none()
            && let [first] = state.windows[..]
            && !self.windows[first].was_active
        {
            // Several windows appear in the same frame, and the one around them comes with the
            // next one.
            self.hide_until_docked(first);
        }
        let state = &mut self.dock[node];
        state.windows.push(window);
        state.wants_tab_bar_check = true;
        let count = state.windows.len();
        let dock = &mut self.windows[window].dock;
        dock.node = Some(node);
        dock.id = Some(node);
        dock.is_active = count > 1;
        dock.wants_close = false;

        // A window that was there before the node was shown decides where that is.
        if state.host.is_none() && state.is_floating() {
            if state.pos_authority == Authority::Host {
                state.pos_authority = Authority::Window;
            }
            if state.size_authority == Authority::Host {
                state.size_authority = Authority::Window;
            }
        }
        if to_tab_bar {
            if !self.has_dock_tab_bar(node) {
                self.add_dock_tab_bar(node);
                for i in 0..count - 1 {
                    let other = self.dock[node].windows[i];
                    self.add_window_tab(tab_bar_id(node), other, false);
                }
            }
            self.add_window_tab(tab_bar_id(node), window, true);
        }
        self.update_node_visibility(node);
    }

    pub(super) fn add_dock_tab_bar(&mut self, node: Id) {
        let selected = self.dock[node].selected_tab;
        let bar = self
            .tab_bars
            .get_or_insert_with(tab_bar_id(node), Default::default);
        bar.select_at_start(selected);
    }

    pub(super) fn hide_until_docked(&mut self, window: WindowIdx) {
        let window = &mut self.windows[window];
        window.hidden = true;
        window.hide_without_items(if window.active { 1 } else { 2 });
    }

    /// `saved` is the node to come back to when the window is shown again.
    ///
    /// Ported from `DockNodeRemoveWindow`.
    pub(super) fn remove_window_from_node(
        &mut self,
        node: Id,
        window: WindowIdx,
        saved: Option<Id>,
    ) {
        debug_assert_eq!(self.windows[window].dock.node, Some(node));
        let state = &mut self.windows[window];
        state.dock.node = None;
        state.dock.is_active = false;
        state.dock.wants_close = false;
        state.dock.id = saved;
        if saved.is_none() {
            state.dock.order = None;
        }
        let tab = state.tab_id;
        // It may have been begun in this frame already.
        if let Some(host) = state.parent.take() {
            self.windows[host]
                .layout
                .children
                .retain(|other| *other != window);
        }
        let state = &mut self.windows[window];
        state.root = window;
        state.dock_root = window;
        self.leave_viewport_of(window, self.dock[node].host);

        let state = &mut self.dock[node];
        state.windows.retain(|other| *other != window);
        if state.visible_window == Some(window) {
            state.visible_window = None;
        }
        state.wants_tab_bar_check = true;
        let (count, is_center) = (state.windows.len(), state.is_center);
        let stays = is_center || state.is_space || saved == Some(node);
        if let Some(bar) = self.tab_bars.get_mut(tab_bar_id(node)) {
            bar.remove_tab(tab);
            if count < if is_center { 1 } else { 2 } {
                self.remove_dock_tab_bar(node);
            }
        }
        if count == 0 && !stays {
            self.remove_node(node, true);
            return;
        }
        self.update_node_visibility(node);
    }

    pub(super) fn update_node_visibility(&mut self, node: Id) {
        let state = &self.dock[node];
        let is_visible = if state.is_root() {
            state.is_space
        } else {
            state.is_center
        } || !state.windows.is_empty()
            || state
                .children
                .is_some_and(|children| children.iter().any(|child| self.dock[*child].is_visible));
        self.dock[node].is_visible = is_visible;
    }

    /// Ported from `DockNodeMoveChildNodes`.
    pub(super) fn move_child_nodes(&mut self, to: Id, from: Id) {
        debug_assert!(self.dock[to].windows.is_empty());
        let from = &mut self.dock[from];
        let (children, axis, size) = (from.children.take(), from.axis.take(), from.wanted_size);
        let to_state = &mut self.dock[to];
        to_state.children = children;
        to_state.axis = axis;
        to_state.wanted_size = size;
        for child in children.into_iter().flatten() {
            self.dock[child].parent = Some(to);
        }
    }

    /// Ported from `DockNodeMoveWindows`.
    pub(super) fn move_windows_to_node(&mut self, to: Id, from: Id) {
        debug_assert_ne!(to, from);
        let (to_bar, from_bar) = (tab_bar_id(to), tab_bar_id(from));
        // Which tab is selected, how far they are scrolled and so on is worth keeping.
        let moves_bar = !self.has_dock_tab_bar(to) && self.has_dock_tab_bar(from);
        if moves_bar && let Some(bar) = self.tab_bars.remove(from_bar) {
            self.tab_bars.insert(to_bar, bar);
        }
        let mut windows = std::mem::take(&mut self.dock[from].windows);
        // Behind those that are there already.
        let before = u16::try_from(self.dock[to].windows.len()).unwrap_or(u16::MAX);
        for window in windows.drain(..) {
            let dock = &mut self.windows[window].dock;
            dock.order = dock.order.map(|order| order.saturating_add(before));
            let dock = &mut self.windows[window].dock;
            dock.node = None;
            dock.is_active = false;
            self.add_window_to_node(to, window, !moves_bar);
        }
        self.dock[from].windows = windows;
        if !moves_bar
            && let Some(bar) = self.tab_bars.remove(from_bar)
            && let Some(to_bar) = self.tab_bars.get_mut(to_bar)
        {
            to_bar.select_like(&bar);
        }
    }

    /// Windows that are not shown remember their node by its ID, which is about to change.
    ///
    /// Ported from `DockSettingsRenameNodeReferences`.
    pub(super) fn rename_node(&mut self, from: Id, to: Id) {
        for window in self.windows.iter_mut() {
            if window.dock.id == Some(from) && window.dock.node.is_none() {
                window.dock.id = Some(to);
            }
        }
        for (_, settings) in self.settings.windows.iter_mut() {
            if settings.dock_id == Some(from) {
                settings.dock_id = Some(to);
            }
        }
    }

    /// If it is part of a split node, its sibling can take the place of that one.
    ///
    /// Ported from `DockContextRemoveNode`.
    pub(super) fn remove_node(&mut self, node: Id, merges_sibling: bool) {
        debug_assert!(self.dock[node].is_empty());
        if let Some(host) = self.dock[node].host
            && self.windows[host].dock.hosts == Some(node)
        {
            self.windows[host].dock.hosts = None;
        }
        let parent = self.dock[node].parent;
        if let Some(parent) = parent.filter(|_| merges_sibling)
            && let Some(children) = self.dock[parent].children
        {
            let sibling = if children[0] == node {
                children[1]
            } else {
                children[0]
            };
            self.merge_nodes(parent, children.map(Some), sibling);
        } else {
            self.delete_node(node);
        }
    }

    fn delete_node(&mut self, node: Id) {
        log!(self, DOCKING, "{} is removed", shown_id(Some(node)));
        self.remove_dock_tab_bar(node);
        self.dock.nodes.remove(node);
    }

    /// Splits a node in two. What is in it goes to the child at index `inheritor`. `ratio` is what
    /// the first one gets. `new` can be the other one, if that exists already.
    ///
    /// Ported from `DockNodeTreeSplit`.
    pub(super) fn split_node(
        &mut self,
        node: Id,
        axis: Axis,
        inheritor: usize,
        ratio: f32,
        new: Option<Id>,
    ) {
        log!(self, DOCKING, "{} is split", shown_id(Some(node)));
        let new = new.unwrap_or_else(|| self.dock.add(None));
        let heir = self.dock.add(None);
        let children = if inheritor == 0 {
            [heir, new]
        } else {
            [new, heir]
        };
        for child in children {
            self.dock[child].parent = Some(node);
        }
        self.move_child_nodes(heir, node);
        let state = &mut self.dock[node];
        state.children = Some(children);
        state.axis = Some(axis);
        state.pos_authority = Authority::Node;
        state.size_authority = Authority::Node;
        let (pos, size) = (state.pos, state.size);
        let visible = state.visible_window.take();
        // The center is where the windows are.
        let is_center = std::mem::take(&mut state.is_center);
        let moved = state.local_flags & DockFlags::MOVED;
        state.local_flags -= DockFlags::MOVED;
        let (shared, host) = (state.shared_flags, state.host);

        let available = axis.of(size) - self.style.docking_separator_size;
        let available = available.max(axis.of(self.style.window_min_size) * 2.0);
        let first = self.grid.floor1(available * ratio);
        for (child, along) in children.into_iter().zip([first, available - first]) {
            let child = &mut self.dock[child];
            child.wanted_size = size;
            *axis.of_mut(&mut child.wanted_size) = along;
            child.shared_flags = shared;
        }
        let state = &mut self.dock[heir];
        state.visible_window = visible;
        state.is_center = is_center;
        state.local_flags = moved;
        state.host = host;

        self.move_windows_to_node(heir, node);
        self.rename_node(node, heir);
        let root = self.dock.root(node);
        if is_center {
            self.dock[root].center = Some(heir);
        }
        self.update_node_visibility(heir);
        self.mark_nodes_with_center(root);
        self.lay_out_nodes(node, pos, size, None);
    }

    /// Takes back the split of a node. What is in `children`, of which one may be gone already,
    /// goes to the parent.
    ///
    /// Ported from `DockNodeTreeMerge`.
    pub(super) fn merge_nodes(&mut self, parent: Id, children: [Option<Id>; 2], lead: Id) {
        let state = &mut self.dock[parent];
        let wanted_size = state.wanted_size;
        state.children = None;
        state.local_flags -= DockFlags::MOVED;
        state.window_flags = DockFlags::empty();
        self.move_child_nodes(parent, lead);
        for child in children.into_iter().flatten() {
            self.move_windows_to_node(parent, child);
            self.rename_node(child, parent);
            let child = &self.dock[child];
            let (flags, from_windows) = (child.local_flags & DockFlags::MOVED, child.window_flags);
            let is_center = child.is_center;
            let state = &mut self.dock[parent];
            state.local_flags |= flags;
            state.window_flags |= from_windows;
            state.is_center |= is_center;
        }
        let visible = self.dock[lead].visible_window;
        let state = &mut self.dock[parent];
        state.pos_authority = Authority::Host;
        state.size_authority = Authority::Host;
        state.visible_window = visible;
        state.wanted_size = wanted_size;
        if state.is_split() {
            // There is only one center, and it is further down.
            state.is_center = false;
        }
        let (pos, size) = (state.pos, state.size);
        for i in 0..self.dock[parent].windows.len() {
            let window = self.dock[parent].windows[i];
            self.set_window_pos(window, pos);
            self.windows[window].full_size = size;
        }
        for child in children.into_iter().flatten() {
            self.delete_node(child);
        }
        self.update_node_visibility(parent);
    }

    /// Notes on the way from the center to the outermost node that it is in there.
    pub(super) fn mark_nodes_with_center(&mut self, root: Id) {
        self.unmark_nodes_with_center(root);
        let mut next = self.dock[root].center.filter(|id| self.dock.contains(*id));
        while let Some(id) = next {
            self.dock[id].has_center = true;
            next = self.dock[id].parent;
        }
    }

    fn unmark_nodes_with_center(&mut self, node: Id) {
        self.dock[node].has_center = false;
        for child in self.dock[node].children.into_iter().flatten() {
            self.unmark_nodes_with_center(child);
        }
    }

    /// Gives a node its place and shares that between its children. With `only`, that is only
    /// done for a node that is about to become visible.
    ///
    /// Ported from `DockNodeTreeUpdatePosSize`.
    pub(super) fn lay_out_nodes(&mut self, node: Id, pos: Vec2, size: Vec2, only: Option<Id>) {
        if only.is_none_or(|only| only == node) {
            let state = &mut self.dock[node];
            state.pos = pos;
            state.size = size;
        }
        let state = &self.dock[node];
        let (Some(children), Some(axis)) = (state.children, state.axis) else {
            return;
        };
        let leads_to_only =
            children.map(|child| only.is_some_and(|only| self.dock.is_within(only, child)));
        let is_visible = [0, 1].map(|i| self.dock[children[i]].is_visible || leads_to_only[i]);
        let mut places = [Rect::from_min_size(pos, size); 2];
        if is_visible == [true, true] {
            let grid = self.grid;
            let spacing = self.style.docking_separator_size;
            let available = (axis.of(size) - spacing).max(0.0);
            // Both get this much, if there is as much.
            let min = axis.of(self.style.window_min_size) * 2.0;
            let min = grid.floor1(available.min(min) * 0.5);
            let [first, second] = children.map(|child| &self.dock[child]);
            let wanted = [first, second].map(|child| axis.of(child.wanted_size));
            let current = [first, second].map(|child| axis.of(child.size));
            let mut is_new_wish = false;
            let first = if first.keeps_size_once != second.keeps_size_once {
                // Another edge is being moved, which should not change this one.
                is_new_wish = true;
                if first.keeps_size_once {
                    current[0].min(available - 1.0)
                } else {
                    available - current[1].min(available - 1.0)
                }
            } else if wanted[0] != 0.0 && second.has_center {
                wanted[0].min(available - min)
            } else if wanted[1] != 0.0 && first.has_center {
                available - wanted[1].min(available - min)
            } else {
                let sum = wanted[0] + wanted[1];
                let ratio = if sum > 0.0 { wanted[0] / sum } else { 0.5 };
                let share = grid.round1(available * ratio);
                share.min(available - min).max(min)
            };
            let lengths = [first.max(0.0), (available - first).max(0.0)];
            for i in 0..2 {
                let start = if i == 0 { 0.0 } else { lengths[0] + spacing };
                let min = axis.of(pos) + start;
                *axis.of_mut(&mut places[i].min) = min;
                *axis.of_mut(&mut places[i].max) = min + lengths[i];
                if is_new_wish && only.is_none() {
                    *axis.of_mut(&mut self.dock[children[i]].wanted_size) = lengths[i];
                }
            }
        }
        for i in 0..2 {
            let child = children[i];
            if only.is_none() {
                self.dock[child].keeps_size_once = false;
            }
            let goes_on = match only {
                Some(_) => leads_to_only[i],
                None => self.dock[child].is_visible,
            };
            if goes_on {
                self.lay_out_nodes(child, places[i].min, places[i].size(), only);
            }
        }
    }

    /// The nodes without children that touch one edge of a node: the one at its end if `at_end`.
    fn nodes_touching(&self, node: Id, axis: Axis, at_end: bool, out: &mut Vec<Id>) {
        let state = &self.dock[node];
        let Some(children) = state.children else {
            out.push(node);
            return;
        };
        let is_visible = children.map(|child| self.dock[child].is_visible);
        for i in 0..2 {
            let is_at_edge = state.axis != Some(axis) || (i == 1) == at_end || !is_visible[1 - i];
            if is_visible[i] && is_at_edge {
                self.nodes_touching(children[i], axis, at_end, out);
            }
        }
    }

    /// The lines between the nodes of a tree, which the user can move.
    ///
    /// Ported from `DockNodeTreeUpdateSplitter`.
    pub(super) fn show_dock_splitters(&mut self, node: Id) {
        let state = &self.dock[node];
        let (Some(children), Some(axis)) = (state.children, state.axis) else {
            return;
        };
        let [first, second] = children.map(|child| &self.dock[child]);
        if first.is_visible && second.is_visible {
            let (a, b) = (first.rect(), second.rect());
            let rect = match axis {
                Axis::X => Rect::new([a.max.x, a.min.y], [b.min.x, b.max.y]),
                Axis::Y => Rect::new([a.min.x, a.max.y], [b.max.x, b.min.y]),
            };
            let fixed = DockFlags::NO_RESIZE
                | match axis {
                    Axis::X => DockFlags::NO_RESIZE_X,
                    Axis::Y => DockFlags::NO_RESIZE_Y,
                };
            if (first.flags() | second.flags()).intersects(fixed) {
                let color = self.color(Col::Separator);
                self.draw_list().rect(rect).fill(color);
            } else {
                self.show_dock_splitter(node, children, axis, rect);
            }
        }
        // The tree is the same as before, only the sizes may be others.
        for child in children {
            if self.dock[child].is_visible {
                self.show_dock_splitters(child);
            }
        }
    }

    fn show_dock_splitter(&mut self, node: Id, children: [Id; 2], axis: Axis, rect: Rect) {
        let id = node.child("##Splitter");
        let min_size = axis.of(self.style.window_min_size);
        let places = children.map(|child| self.dock[child].rect());
        let mut limits = [
            axis.of(places[0].min) + min_size,
            axis.of(places[1].max) - min_size,
        ];
        let mut touching = std::mem::take(&mut self.dock.touching);
        touching.iter_mut().for_each(Vec::clear);
        let is_active = self.items.active == Some(id);
        if is_active {
            // Neither of those next to the line may become too small.
            self.nodes_touching(children[0], axis, true, &mut touching[0]);
            self.nodes_touching(children[1], axis, false, &mut touching[1]);
            for &other in &touching[0] {
                let start = axis.of(self.dock[other].rect().min);
                limits[0] = limits[0].max(start + min_size);
            }
            for &other in &touching[1] {
                let end = axis.of(self.dock[other].rect().max);
                limits[1] = limits[1].min(end - min_size);
            }
        }
        let mut sizes = SplitterSizes {
            sizes: places.map(|place| axis.of(place.size())),
            min: [
                limits[0] - axis.of(places[0].min),
                axis.of(places[1].max) - limits[1],
            ],
        };
        let before = sizes.sizes;
        let background = self.color(Col::WindowBg);
        self.splitter_behavior(rect, id, axis == Axis::Y, &mut sizes, background);
        if is_active && sizes.sizes != before {
            for (child, size) in children.into_iter().zip(sizes.sizes) {
                let child = &mut self.dock[child];
                *axis.of_mut(&mut child.size) = size;
                *axis.of_mut(&mut child.wanted_size) = size;
            }
            let moved = sizes.sizes[0] - before[0];
            *axis.of_mut(&mut self.dock[children[1]].pos) += moved;
            // Only the nodes that touch the line change their size, and not those behind them.
            for (side, nodes) in touching.iter().enumerate() {
                for &other in nodes {
                    let mut inner = other;
                    while let Some(parent) = self.dock[inner].parent.filter(|id| *id != node) {
                        let state = &self.dock[parent];
                        if state.axis == Some(axis)
                            && let Some(siblings) = state.children
                        {
                            self.dock[siblings[side]].keeps_size_once = true;
                        }
                        inner = parent;
                    }
                }
            }
            for child in children {
                let (pos, size) = (self.dock[child].pos, self.dock[child].size);
                self.lay_out_nodes(child, pos, size, None);
            }
            self.mark_settings_dirty();
        }
        self.dock.touching = touching;
    }

    /// What is left of a node when its window goes on by itself.
    ///
    /// Ported from `DockNodeHideHostWindow`.
    pub(super) fn hide_dock_host(&mut self, node: Id, state: HostState) {
        if let Some(host) = self.dock[node].host.take()
            && self.windows[host].dock.hosts == Some(node)
        {
            self.windows[host].dock.hosts = None;
        }
        if let [window] = self.dock[node].windows[..] {
            self.dock[node].visible_window = Some(window);
            self.windows[window].dock.is_active = false;
        }
        self.remove_dock_tab_bar(node);
        self.dock[node].host_state = state;
    }

    /// A window that is not docked in another one any more leaves that one its viewport.
    pub(super) fn leave_viewport_of(&mut self, window: WindowIdx, host: Option<WindowIdx>) {
        if host.is_some_and(|host| self.windows[host].owns_viewport) {
            let window = &mut self.windows[window];
            window.viewport = None;
            window.owns_viewport = false;
            // Until it begins, there is no place to show it.
            window.hidden = true;
        }
    }

    /// Windows that are pulled out should not be so large that their edges cannot be reached.
    ///
    /// Ported from `FixLargeWindowsWhenUndocking`.
    pub(super) fn limit_undocked_size(&self, size: Vec2) -> Vec2 {
        let max = self.grid.floor(self.work_rect().size() * 0.9);
        if max.x <= 0.0 || max.y <= 0.0 {
            return size;
        }
        vec2(size.x.min(max.x), size.y.min(max.y))
    }
}
