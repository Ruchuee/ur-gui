//! What happens to a node in each frame.
//!
//! Ported from `imgui.cpp`, "Docking: ImGuiDockNode".

use super::{Authority, DockFlags, HostState};
use crate::Ui;
use crate::draw::Painter;
use crate::id::Id;
use crate::input::MouseButton;
use crate::math::{Rect, Vec2};
use crate::style::{Col, StyleVar};
use crate::window::{Cond, HOST_BACKGROUND, HOST_CONTENT, WindowFlags, WindowIdx, WindowRequest};

/// What is found out about a tree by going through it.
#[derive(Default)]
struct TreeInfo {
    center: Option<Id>,
    first_with_windows: Option<Id>,
    count_with_windows: usize,
}

impl Ui {
    /// Ported from `DockNodeFindInfo`.
    fn find_tree_info(&self, node: Id, info: &mut TreeInfo) {
        let state = &self.dock[node];
        if !state.windows.is_empty() {
            info.first_with_windows.get_or_insert(node);
            info.count_with_windows += 1;
        }
        if state.is_center {
            debug_assert!(info.center.is_none(), "a dock space has only one center");
            debug_assert!(!state.is_split(), "the center of a dock space is not split");
            info.center = Some(node);
        }
        for child in state.children.into_iter().flatten() {
            self.find_tree_info(child, info);
        }
    }

    /// Lets go of windows that are not shown any more, and passes on flags.
    ///
    /// Ported from `DockNodeUpdateFlagsAndCollapse`.
    fn update_node_windows(&mut self, node: Id) {
        if let Some(parent) = self.dock[node].parent {
            self.dock[node].shared_flags = self.dock[parent].shared_flags;
        }
        for i in 0..2 {
            // The first one may be gone by the time of the second.
            if let Some(children) = self.dock[node].children {
                self.update_node_windows(children[i]);
            }
        }

        let was_active = self.dock[node].last_active + 1 == self.frame_count;
        self.dock[node].window_flags = DockFlags::empty();
        let mut i = 0;
        while let Some(&window) = self.dock[node].windows.get(i) {
            let (state, closed_tab) = (&self.windows[window], self.dock[node].closed_tab);
            // The application will hardly go on showing what was closed. An unsaved document it
            // may, to ask what to do.
            let is_closed = closed_tab == Some(state.tab_id)
                && state.has_close_button
                && !state.flags.contains(WindowFlags::UNSAVED_DOCUMENT);
            let is_gone = was_active && (!state.was_active || is_closed) || state.dock.wants_close;
            if !is_gone {
                self.dock[node].window_flags |= state.dock.class.dock_flags;
                i += 1;
                continue;
            }
            let is_last = self.dock[node].windows.len() == 1 && !self.dock[node].is_center;
            if is_last {
                self.hide_dock_host(node, HostState::HiddenForSingleWindow);
            }
            // The node is kept for when the window comes back.
            self.remove_window_from_node(node, window, Some(node));
            if is_last {
                return;
            }
        }

        let state = &mut self.dock[node];
        let (count, flags) = (state.windows.len(), state.flags());
        let checks = std::mem::take(&mut state.wants_tab_bar_check);
        let mut toggles = std::mem::take(&mut state.wants_tab_bar_toggle);
        toggles |= checks
            && count == 1
            && flags.contains(DockFlags::AUTO_HIDE_TAB_BAR)
            && !flags.contains(DockFlags::HIDDEN_TAB_BAR);
        // The class of a window may keep it hidden.
        toggles &= !state.window_flags.contains(DockFlags::HIDDEN_TAB_BAR);
        let before = state.local_flags;
        if count > 1 {
            state.local_flags -= DockFlags::HIDDEN_TAB_BAR;
        } else if toggles {
            state.local_flags ^= DockFlags::HIDDEN_TAB_BAR;
        }
        if (state.local_flags ^ before).intersects(DockFlags::SAVED) {
            self.mark_settings_dirty();
        }
        self.update_node_visibility(node);
    }

    /// Ported from `DockNodeUpdateForRootNode`.
    fn update_dock_tree(&mut self, root: Id) {
        self.update_node_windows(root);
        let mut info = TreeInfo::default();
        self.find_tree_info(root, &mut info);
        let is_alone = info.count_with_windows == 1;
        let state = &mut self.dock[root];
        state.center = info.center;
        state.only_with_windows = info.first_with_windows.filter(|_| is_alone);
        state.last_focused = state.last_focused.or(info.first_with_windows);
        if let Some(first) = info.first_with_windows {
            // The pickiest one speaks for all.
            let windows = &self.dock[first].windows;
            let mut classes = windows.iter().map(|&idx| self.windows[idx].dock.class);
            let first = classes.next().unwrap_or_default();
            let class = classes.find(|class| class.is_exclusive).unwrap_or(first);
            self.dock[root].class = class;
        }
        self.mark_nodes_with_center(root);
    }

    /// Whether a window always has a tab, even if it is not docked with others.
    ///
    /// Ported from `GetWindowAlwaysWantOwnTabBar`.
    pub(super) fn wants_own_tab_bar(&self, window: WindowIdx) -> bool {
        let state = &self.windows[window];
        (self.config.docking_always_tab_bar || state.dock.class.always_tab_bar)
            && !state
                .flags
                .intersects(WindowFlags::NO_TITLE_BAR | WindowFlags::NO_DOCKING)
    }

    /// Whether the window goes on by itself, since there is nothing else in its floating node.
    fn hides_dock_host(&self, node: Id) -> bool {
        let state = &self.dock[node];
        let shows_single = match state.windows[..] {
            [] => false,
            [window] => self.wants_own_tab_bar(window),
            _ => true,
        };
        let mut info = TreeInfo::default();
        self.find_tree_info(node, &mut info);
        !state.is_split() && !shows_single || info.count_with_windows == 0
    }

    /// Shows a node and everything in it, except for the content of the windows. For a dock space,
    /// its window has to be the current one.
    ///
    /// Ported from `DockNodeUpdate`.
    pub(super) fn update_dock_node(&mut self, node: Id) {
        let frame = self.frame_count;
        self.dock[node].last_alive = frame;
        self.dock[node].is_background_drawn = false;
        if self.dock[node].is_root() {
            self.update_dock_tree(node);
        }
        if self.dock[node].flags().contains(DockFlags::NO_TAB_BAR) {
            self.remove_dock_tab_bar(node);
        }

        if self.dock[node].is_floating() {
            if self.hides_dock_host(node) {
                self.show_node_without_host(node);
                return;
            }
            if self.is_node_measuring(node) {
                self.dock[node].host_state = HostState::HiddenForMeasuring;
                self.repaint.now();
                return;
            }
        }

        let state = &self.dock[node];
        let flags = state.flags();
        let (is_visible, count) = (state.is_visible, state.windows.len());
        let mut has_close_button = false;
        for i in 0..count {
            let window = &mut self.windows[self.dock[node].windows[i]];
            has_close_button |= window.has_close_button;
            window.dock.is_active = count > 1;
        }
        let state = &mut self.dock[node];
        state.has_menu_button = count > 0 && !flags.contains(DockFlags::NO_MENU_BUTTON);
        state.has_close_button = has_close_button
            && !flags.contains(DockFlags::NO_CLOSE_BUTTON)
            && self.style.docking_node_has_close_button;

        let begins = state.is_floating() && is_visible;
        if begins {
            self.begin_dock_host(node);
        } else if let Some(parent) = state.parent {
            let host = self.dock[parent].host;
            let state = &mut self.dock[node];
            state.host = host;
            state.pos_authority = Authority::Host;
            state.size_authority = Authority::Host;
        }
        if let Some(host) = self.dock[node].host
            && std::mem::take(&mut self.dock[node].wants_move)
        {
            self.move_dock_host(node, host);
        }

        match self.dock[node].host {
            Some(host) if is_visible => self.show_dock_node(node, host),
            Some(_) => {
                // A window in it may be about to appear.
                for child in self.dock[node].children.into_iter().flatten() {
                    self.update_dock_node(child);
                }
            }
            None => {}
        }
        self.dock[node].last_active = frame;
        if begins {
            self.end_window();
        }
    }

    /// The only window in it looks like any other, and decides where the node is.
    fn show_node_without_host(&mut self, node: Id) {
        let window = match self.dock[node].windows[..] {
            [window] => Some(window),
            _ => None,
        };
        let host = self.dock[node].host;
        if let Some(window) = window {
            let state = &mut self.windows[window];
            let (pos, size) = (state.pos, state.full_size);
            if host.is_some() {
                // It takes the place of the group that it was in.
                state.dock.floating_size = None;
            }
            let state = &mut self.dock[node];
            state.pos = pos;
            state.size = size;
            state.pos_authority = Authority::Window;
            state.size_authority = Authority::Window;
            if let Some(host) = host {
                if self.windows.focused == Some(host) {
                    self.focus_window_at(Some(window));
                }
                self.inherit_viewport(window, host);
            }
            self.dock[node].viewport = self.windows[window].viewport;
        }
        self.hide_dock_host(node, HostState::HiddenForSingleWindow);
        let state = &mut self.dock[node];
        state.closed_tab = None;
        state.has_close_button = false;
        state.has_menu_button = false;
        state.last_active = self.frame_count;
        if std::mem::take(&mut state.wants_move)
            && let Some(window) = window
        {
            self.move_dock_host(node, window);
        }
    }

    /// Whether the windows of a new node have no size yet. Then neither has the node.
    fn is_node_measuring(&self, node: Id) -> bool {
        let state = &self.dock[node];
        if !state.is_visible || state.host.is_some() || state.is_split() {
            return false;
        }
        let selected = state
            .windows
            .iter()
            .find(|idx| Some(self.windows[**idx].tab_id) == state.selected_tab);
        let window = selected.or(state.windows.first());
        window.is_some_and(|idx| self.windows[*idx].is_auto_fitting())
    }

    /// The window around a floating node.
    fn begin_dock_host(&mut self, node: Id) {
        let state = &self.dock[node];
        let first = state.windows.first().map(|&idx| &self.windows[idx]);
        let pos = match (state.pos_authority, first) {
            (Authority::Window, Some(window)) => Some(window.pos),
            (Authority::Node, _) => Some(state.pos),
            _ => None,
        };
        let size = match (state.size_authority, first) {
            (Authority::Window, Some(window)) => Some(window.full_size),
            (Authority::Node, _) => Some(state.size),
            _ => None,
        };
        // It takes the place of its first window. One that was pulled out finds another.
        let viewport = match (state.pos_authority, first) {
            (Authority::Window, Some(window)) => window.viewport,
            _ => state.viewport,
        };
        let request = WindowRequest {
            viewport,
            pos: pos.map(|pos| (pos, Cond::Always, Vec2::ZERO)),
            size: size.map(|size| (size, Cond::Always)),
            id: Some(node.child("#HOST")),
            is_dock_host: true,
            class: state.class,
            ..WindowRequest::default()
        };
        // It does not take the focus from the windows in it, but it comes to the front along with
        // them.
        let flags = WindowFlags::NO_TITLE_BAR
            | WindowFlags::NO_COLLAPSE
            | WindowFlags::NO_SCROLLBAR
            | WindowFlags::NO_SCROLL_WITH_MOUSE
            | WindowFlags::NO_SAVED_SETTINGS
            | WindowFlags::NO_FOCUS_ON_APPEARING
            | WindowFlags::NO_NAV_FOCUS;
        self.with_style(StyleVar::WindowPadding(Vec2::ZERO), |ui| {
            ui.begin_window("##DockNode", None, flags, &request)
        });
        let host = self.current_window();
        self.set_dock_host(node, host);
        if self.windows[host].appearing {
            self.windows.bring_to_front(host);
        }
        let window = &mut self.windows[host];
        window.layout.cursor = window.pos;
        let (pos, size) = (window.pos, window.size);
        let state = &mut self.dock[node];
        state.pos = pos;
        state.size = size;
        state.pos_authority = Authority::Host;
        state.size_authority = Authority::Host;
        state.viewport = None;
    }

    /// Ported from `DockNodeSetupHostWindow`.
    pub(super) fn set_dock_host(&mut self, node: Id, host: WindowIdx) {
        if let Some(old) = self.dock[node].host.filter(|old| *old != host)
            && self.windows[old].dock.hosts == Some(node)
        {
            self.windows[old].dock.hosts = None;
        }
        self.windows[host].dock.hosts = Some(node);
        self.dock[node].host = Some(host);
    }

    /// The mouse goes on moving what it has pulled out.
    ///
    /// Ported from `DockNodeStartMouseMovingWindow`.
    fn move_dock_host(&mut self, node: Id, window: WindowIdx) {
        self.start_moving_window(window, true);
        let clicked = self.input.mouse_clicked_pos(MouseButton::Left);
        let state = &self.dock[node];
        self.items.active_click_offset =
            self.limit_grab(clicked.unwrap_or_default() - state.pos, state.size);
        self.windows.moving = Some(window);
    }

    /// Something that has become smaller while it is moved should still be below the mouse.
    pub(crate) fn limit_grab(&self, offset: Vec2, size: Vec2) -> Vec2 {
        let max = (size.x - self.font.line_height * 2.0).max(0.0);
        Vec2::new(offset.x.min(max), offset.y)
    }

    /// The part of [`update_dock_node`](Self::update_dock_node) that can be seen.
    fn show_dock_node(&mut self, node: Id, host: WindowIdx) {
        let is_root = self.dock[node].is_root();
        if is_root {
            self.note_focused_node(node);
        }
        let flags = self.dock[node].flags();
        let passes_through = flags.contains(DockFlags::PASS_THROUGH_CENTER);
        let hole = self.dock[node]
            .center
            .filter(|center| is_root && passes_through && self.dock[*center].is_empty());
        if is_root {
            let (pos, size) = (self.windows[host].pos, self.windows[host].size);
            self.lay_out_nodes(node, pos, size, None);
            let colors = [Col::Border, Col::ResizeGripActive, Col::ResizeGripHovered]
                .map(|col| self.style.colors[col]);
            self.with_color(Col::Separator, colors[0], |ui| {
                ui.with_color(Col::SeparatorActive, colors[1], |ui| {
                    ui.with_color(Col::SeparatorHovered, colors[2], |ui| {
                        ui.show_dock_splitters(node);
                    });
                });
            });
        }
        if let Some(center) = hole {
            self.open_hole(node, center, host);
        }

        if self.dock[node].is_empty() {
            let color = self.color(Col::DockingEmptyBg);
            let rect = self.dock[node].rect();
            if !passes_through {
                self.draw_into_host(host, |p| p.rect(rect).fill(color));
            }
            self.dock[node].is_background_drawn = true;
        }
        // The window that has the dock space in it has no background, or there would be nothing to
        // see through the center.
        if is_root && passes_through {
            let color = self.color(Col::WindowBg);
            let rect = self.dock[node].rect();
            let hole = hole.map(|center| self.dock[center].rect());
            self.draw_into_host(host, |p| match hole {
                Some(hole) => fill_around(p, rect, hole, color),
                None => p.rect(rect).fill(color),
            });
        }

        if self.dock[node].windows.is_empty() {
            self.dock[node].closed_tab = None;
            self.dock[node].is_focused = false;
        } else {
            self.show_dock_tab_bar(node, host);
            let bar = self.tab_bars.get(super::tab_bar_id(node));
            let selected = bar.and_then(|bar| bar.selected());
            let first = self.dock[node].windows.first();
            let first = first.map(|&idx| self.windows[idx].tab_id);
            self.dock[node].selected_tab = selected.or(first);
        }

        // Unless it is itself what is being moved.
        let moving = self.windows.moving.map(|idx| self.windows[idx].dock_root);
        if is_root && moving != Some(host) {
            self.show_dock_target(host);
        }
        for child in self.dock[node].children.into_iter().flatten() {
            self.update_dock_node(child);
        }
        if is_root {
            self.draw_dock_host_border(host);
        }
    }

    /// The node in the tree that has the focus, or had it last.
    fn note_focused_node(&mut self, root: Id) {
        let mut next = self.windows.focused_root();
        while let Some(window) = next
            && let Some(node) = self.windows[window].dock.node
        {
            let other = self.dock.root(node);
            if other == root {
                self.dock[root].last_focused = Some(node);
                break;
            }
            // The tree may be in a window that is docked in another one.
            next = self.dock[other].host.map(|host| self.windows[host].root);
        }
    }

    /// Lets the mouse through where the empty center is, except when there is something to drop.
    fn open_hole(&mut self, root: Id, center: Id, host: WindowIdx) {
        if self.is_window_droppable(host) {
            return;
        }
        let (outer, mut hole) = (self.dock[root].rect(), self.dock[center].rect());
        // The lines around it have to be easy to hit. At the edge of the screen there are none.
        let margin = self.border_hover_padding();
        if hole.min.x > outer.min.x {
            hole.min.x += margin;
        }
        if hole.max.x < outer.max.x {
            hole.max.x -= margin;
        }
        if hole.min.y > outer.min.y {
            hole.min.y += margin;
        }
        if hole.max.y < outer.max.y {
            hole.max.y -= margin;
        }
        if !hole.is_inverted() {
            self.windows[host].hole = Some(hole);
            if let Some(parent) = self.windows[host].parent {
                self.windows[parent].hole = Some(hole);
            }
        }
    }

    /// Draws below everything else that is in the window around a tree.
    pub(crate) fn draw_into_host(&mut self, host: WindowIdx, draw: impl FnOnce(&mut Painter<'_>)) {
        let window = &mut self.windows[host];
        let clip = window.outer_clipped;
        window
            .channels
            .set_current(&mut window.draw_list, HOST_BACKGROUND);
        let mut p = Painter::new(&mut window.draw_list, &mut self.shared);
        p.with_absolute_clip_rect(clip, draw);
        window
            .channels
            .set_current(&mut window.draw_list, HOST_CONTENT);
    }

    /// Backgrounds for nodes whose windows were not shown after all, and what has to be done
    /// before the windows can be drawn.
    ///
    /// Ported from `DockContextEndFrame`.
    pub(crate) fn finish_docking(&mut self) {
        let height = self.frame_height();
        let mut order = std::mem::take(&mut self.dock.order);
        order.clear();
        let frame = self.frame_count;
        order.extend(
            self.dock
                .nodes
                .iter()
                .filter(|(_, node)| {
                    node.last_active == frame
                        && node.is_visible
                        && !node.is_split()
                        && !node.is_background_drawn
                })
                .map(|(id, _)| id),
        );
        for &node in &order {
            let state = &self.dock[node];
            let Some(host) = state.host.filter(|host| self.windows[*host].active) else {
                continue;
            };
            let (mut rect, color) = (state.rect(), state.background);
            rect.min.y = (rect.min.y + height).min(rect.max.y);
            self.fill_docked_background(host, rect, color);
        }
        self.dock.order = order;
        self.windows.merge_channels();
        if cfg!(debug_assertions) {
            self.check_dock_nodes();
        }
    }

    /// Panics if nodes and windows do not agree with each other.
    fn check_dock_nodes(&self) {
        for (id, node) in self.dock.nodes.iter() {
            if let Some(parent) = node.parent {
                let children = self.dock[parent].children;
                assert!(children.is_some_and(|children| children.contains(&id)));
                assert!(!node.is_space);
            }
            if let Some(children) = node.children {
                assert!(node.axis.is_some() && node.windows.is_empty());
                assert_ne!(children[0], children[1]);
                assert!(!self.has_dock_tab_bar(id));
                for child in children {
                    assert_eq!(self.dock[child].parent, Some(id));
                }
            }
            for &window in &node.windows {
                let dock = &self.windows[window].dock;
                assert_eq!((dock.node, dock.id), (Some(id), Some(id)));
            }
            let root = &self.dock[self.dock.root(id)];
            assert!(root.is_space || !node.is_center);
            if node.is_space {
                let mut info = TreeInfo::default();
                self.find_tree_info(id, &mut info);
                assert!(info.center.is_some());
            }
        }
        for window in self.windows.iter() {
            let dock = &window.dock;
            if let Some(node) = dock.node {
                let is_in = |idx: &WindowIdx| self.windows[*idx].id == window.id;
                assert_eq!(
                    self.dock[node].windows.iter().filter(|w| is_in(w)).count(),
                    1
                );
            }
            assert!(!dock.is_host || dock.node.is_none());
        }
    }

    /// The background of a docked window, which has round corners only where the window around it
    /// has them.
    pub(crate) fn fill_docked_background(
        &mut self,
        host: WindowIdx,
        rect: Rect,
        color: crate::math::Color,
    ) {
        let outer = self.windows[host].rect();
        let rounding = self.windows[host].rounding;
        let corners = crate::draw::Corners::shared_with(rect, outer, 0.0);
        self.draw_into_host(host, |p| {
            p.rect(rect).rounding(rounding).corners(corners).fill(color);
        });
    }

    /// Notes what a node looks like, for as long as its window is not there.
    pub(crate) fn note_docked_background(&mut self, window: WindowIdx, color: crate::math::Color) {
        if let Some(node) = self.windows[window].dock.node {
            self.dock[node].background = color;
            self.dock[node].is_background_drawn = true;
        }
    }

    /// The small triangle in the corner of a window whose tabs are hidden, which brings them back.
    /// The window can also be pulled out by it.
    pub(crate) fn show_unhide_triangle(&mut self, window: WindowIdx) {
        let Some(node) = self.windows[window].dock.node else {
            return;
        };
        let flags = self.dock[node].flags();
        if !flags.contains(DockFlags::HIDDEN_TAB_BAR) || flags.contains(DockFlags::NO_TAB_BAR) {
            return;
        }
        let line_height = self.font.line_height;
        let (seen, hit) = (
            self.grid.floor1(line_height * 0.7),
            self.grid.floor1(line_height * 0.55),
        );
        let pos = self.dock[node].pos;
        let rect = Rect::from_min_size(pos, [hit, hit]);
        let id = self.windows[window].id.child("#UNHIDE");
        self.item_add_no_nav(rect, id);
        let button = self.button_behavior(rect, id, crate::widgets::ButtonFlags::FLATTEN_CHILDREN);
        if button.pressed {
            self.dock[node].wants_tab_bar_toggle = true;
            self.repaint.now();
        } else if button.held && self.input.is_mouse_dragging(MouseButton::Left) {
            self.start_moving_window_or_node(window, Some(node), true);
        }
        let is_focused = self.dock[node].is_focused;
        let color = self.color(if button.held || is_focused && !button.hovered {
            Col::ButtonActive
        } else if button.hovered {
            Col::ButtonHovered
        } else {
            Col::Button
        });
        self.draw_list()
            .triangle([pos, pos + Vec2::new(seen, 0.0), pos + Vec2::new(0.0, seen)])
            .fill(color);
    }
}

/// Ported from `RenderRectFilledWithHole`.
pub(crate) fn fill_around(p: &mut Painter<'_>, outer: Rect, hole: Rect, color: crate::math::Color) {
    let hole = hole.clamped_to(outer);
    for rect in [
        Rect::new(outer.min, [outer.max.x, hole.min.y]),
        Rect::new([outer.min.x, hole.max.y], outer.max),
        Rect::new([outer.min.x, hole.min.y], [hole.min.x, hole.max.y]),
        Rect::new([hole.max.x, hole.min.y], [outer.max.x, hole.max.y]),
    ] {
        if rect.width() > 0.0 && rect.height() > 0.0 {
            p.rect(rect).fill(color);
        }
    }
}
