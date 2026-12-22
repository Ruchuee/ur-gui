//! The tabs of a node, which take the place of a title bar.
//!
//! Ported from `DockNodeUpdateTabBar` and `DockNodeWindowMenuHandler_Default` in `imgui.cpp`.

use super::{DockFlags, TAB_COLORS, tab_bar_id};
use crate::Ui;
use crate::draw::Corners;
use crate::id::Id;
use crate::input::MouseButton;
use crate::item::{HoveredFlags, ItemFlags};
use crate::math::{Color, Dir, Rect, Vec2, vec2};
use crate::nav::NavLayer;
use crate::style::{Col, Style};
use crate::widgets::{ButtonFlags, TabBarFlags, TabBarPlace, TabFlags};
use crate::window::{WindowFlags, WindowIdx};

const MENU: &str = "#WindowMenu";

/// Where everything is in the title bar of a node.
#[derive(Clone, Copy, Debug)]
pub(super) struct TabBarLayout {
    pub title: Rect,
    pub tabs: Rect,
    menu_button: Vec2,
    close_button: Vec2,
}

impl Style {
    fn set_tab_colors(&mut self, colors: &[Color; TAB_COLORS.len()]) {
        for (col, color) in TAB_COLORS.into_iter().zip(colors) {
            self.colors[col] = *color;
        }
    }
}

impl Ui {
    /// Ported from `DockNodeCalcTabBarLayout`.
    pub(super) fn dock_tab_bar_layout(
        &self,
        rect: Rect,
        has_menu_button: bool,
        has_close_button: bool,
    ) -> TabBarLayout {
        let style = &self.style;
        let (padding, spacing) = (style.frame_padding, style.item_inner_spacing.x);
        let size = self.font.line_height;
        let title = Rect::from_min_size(rect.min, [rect.width(), self.frame_height()]);
        let mut tabs = title;
        tabs.min.x += style.window_border_size + padding.x;
        tabs.max.x -= style.window_border_size + padding.x;
        let top = title.min.y + padding.y;
        let mut close_button = vec2(tabs.max.x, top);
        if has_close_button {
            close_button.x = tabs.max.x - size;
            tabs.max.x -= size + spacing;
        }
        let mut menu_button = vec2(tabs.min.x, top);
        if has_menu_button {
            match style.window_menu_button_position {
                Some(Dir::Right) => {
                    menu_button.x = tabs.max.x - size;
                    tabs.max.x -= size + spacing;
                }
                Some(_) => tabs.min.x += size + spacing,
                None => {}
            }
        }
        tabs.max.x = tabs.max.x.max(tabs.min.x);
        TabBarLayout {
            title,
            tabs,
            menu_button,
            close_button,
        }
    }

    /// Whether the tabs of a node look like the title bar of a window in use.
    ///
    /// Ported from `IsDockNodeTitleBarHighlighted`.
    fn is_dock_node_highlighted(&self, node: Id, root: Id) -> bool {
        if let Some(target) = self.nav.windowing.target {
            return self.windows[target].dock.node == Some(node);
        }
        let Some(focused) = self.windows.focused else {
            return false;
        };
        if self.dock[root].last_focused != Some(node) {
            return false;
        }
        // Also if it is a tree inside of this one that has the focus, or a popup from there.
        let dock = &self.windows[self.windows.title_root_in_tree(focused)].dock;
        let mut next = dock.hosts.or(dock.node);
        while let Some(node) = next {
            let other = self.dock.root(node);
            if other == root {
                return true;
            }
            let around = self.dock[other].host.map(|host| self.windows[host].root);
            next = around.and_then(|window| self.windows[window].dock.node);
        }
        false
    }

    pub(super) fn show_dock_tab_bar(&mut self, node: Id, host: WindowIdx) {
        let frame = self.frame_count;
        let was_active = self.dock[node].last_active + 1 == frame;
        self.dock[node].closed_tab = None;
        let root = self.dock.root(node);
        let mut is_focused = self.is_dock_node_highlighted(node, root);
        let state = &mut self.dock[node];
        state.is_focused = is_focused;
        if !state.shows_tab_bar() {
            state.visible_window = state.windows.first().copied();
            return;
        }

        // Everything here belongs to the title bar, which can be reached by Alt and does not
        // depend on whether the content can be seen.
        let was_skipping = self.windows[host].skip_items;
        let is_space = state.is_space;
        let has_menu_button =
            state.has_menu_button && self.style.window_menu_button_position.is_some();
        let (rect, has_close_button) = (state.rect(), state.has_close_button);
        let selected_before = state.selected_tab;
        if !is_space {
            self.windows[host].skip_items = false;
            self.windows[host].layout.nav_layer = NavLayer::Menu;
        }
        let bar_id = tab_bar_id(node);
        // It goes away while a node is hidden.
        let is_new = !self.has_dock_tab_bar(node);
        if is_new {
            self.add_dock_tab_bar(node);
        }

        self.with_raw_id(node, |ui| {
            let mut focus = None;
            if has_menu_button && let Some(chosen) = ui.dock_menu(node, bar_id) {
                focus = Some(chosen);
                is_focused = true;
            }
            let layout = ui.dock_tab_bar_layout(rect, has_menu_button, has_close_button);

            let color = ui.color(if is_focused {
                Col::TitleBgActive
            } else {
                Col::TitleBg
            });
            let separator = ui.style.docking_separator_size;
            let corners = Corners::shared_with(layout.title, ui.windows[host].rect(), separator);
            let rounding = ui.windows[host].rounding;
            ui.draw_list()
                .rect(layout.title)
                .rounding(rounding)
                .corners(corners)
                .fill(color);

            if has_menu_button {
                let id = ui.id("#COLLAPSE");
                if ui.collapse_button(host, id, layout.menu_button, Some(node)) {
                    ui.open_popup(MENU);
                }
                if ui.items.active == Some(id) {
                    focus = ui.tab_bars.get(bar_id).and_then(|bar| bar.selected());
                }
                if ui.item_hovered(HoveredFlags::FOR_TOOLTIP | HoveredFlags::DELAY_NORMAL) {
                    let messages = std::mem::take(&mut ui.config.messages);
                    ui.tooltip(|ui| ui.text(&messages.dock_drag_group));
                    ui.config.messages = messages;
                }
            }

            ui.sort_new_tabs(node, bar_id, is_new, selected_before);
            let border = ui.windows[host].border_size;
            let place = TabBarPlace {
                rect: layout.tabs,
                line: [rect.min.x + border, rect.max.x - border],
                is_focused,
            };
            ui.show_docked_tabs(node, bar_id, host, place, was_active);

            // For a title in the taskbar, once there are windows outside of this one.
            let visible = ui.dock[node].visible_window;
            if visible.is_some() && (is_focused || ui.dock[root].visible_window.is_none()) {
                ui.dock[root].visible_window = visible;
            }
            if has_close_button {
                ui.dock_close_button(node, bar_id, visible, layout.close_button);
            }
            if ui.dock_title_bar(node, bar_id, host, layout.title) {
                focus = ui.tab_bars.get(bar_id).and_then(|bar| bar.selected());
            }
            // What was clicked is part of this window, but the focus is for the one it stands for.
            let next = ui.tab_bars.get(bar_id).and_then(|bar| bar.next_selected());
            if let Some(tab) = next.or(focus) {
                ui.focus_docked_window(node, tab);
            }
        });

        if !is_space {
            self.windows[host].skip_items = was_skipping;
            self.windows[host].layout.nav_layer = NavLayer::Main;
        }
    }

    fn focus_docked_window(&mut self, node: Id, tab: Id) {
        let window = self.window_of_tab(node, tab);
        let Some(window) = window.filter(|&idx| self.windows.focused != Some(idx)) else {
            return;
        };
        // One of its child windows may have it, which is just as good.
        if self.windows.focused_root() == Some(window) {
            return;
        }
        self.focus_window_at(Some(window));
        if self.items.focused.is_none() {
            self.nav_init_window(window, false);
        }
    }

    pub(super) fn window_of_tab(&self, node: Id, tab: Id) -> Option<WindowIdx> {
        let windows = &self.dock[node].windows;
        windows
            .iter()
            .copied()
            .find(|&idx| self.windows[idx].tab_id == tab)
    }

    /// The list of tabs that the button at the left opens. Returns the one that was chosen.
    fn dock_menu(&mut self, node: Id, bar_id: Id) -> Option<Id> {
        if !self.is_popup_open(MENU) {
            return None;
        }
        let (rect, height) = (self.dock[node].rect(), self.frame_height());
        let is_right = self.style.window_menu_button_position == Some(Dir::Right);
        let x = if is_right { rect.max.x } else { rect.min.x };
        let bar = self.tab_bars.get(bar_id)?;
        let count = bar.window_tabs().count();
        let selected = bar.selected();
        let messages = std::mem::take(&mut self.config.messages);
        let mut chosen = None;
        self.popup(MENU)
            .pos([x, rect.min.y + height])
            .pivot([if is_right { 1.0 } else { 0.0 }, 0.0])
            .show(|ui| {
                if count == 1 {
                    if ui.menu_item(&messages.dock_hide_tab_bar) {
                        ui.dock[node].wants_tab_bar_toggle = true;
                    }
                    return;
                }
                for i in 0..count {
                    let tab = ui
                        .tab_bars
                        .get(bar_id)
                        .and_then(|bar| bar.window_tabs().nth(i));
                    let window = tab.and_then(|tab| ui.window_of_tab(node, tab));
                    if let Some(window) = window {
                        let name = std::mem::take(&mut ui.windows[window].name);
                        if ui.with_id(i, |ui| ui.selectable(&name, tab == selected)) {
                            chosen = tab;
                        }
                        ui.windows[window].name = name;
                    }
                }
            });
        self.config.messages = messages;
        if chosen.is_some()
            && let Some(bar) = self.tab_bars.get_mut(bar_id)
        {
            bar.select_next(chosen);
        }
        chosen
    }

    /// Windows that come back go where they were in relation to the others.
    fn sort_new_tabs(&mut self, node: Id, bar_id: Id, is_new: bool, selected: Option<Id>) {
        let mut has_added = false;
        for i in 0..self.dock[node].windows.len() {
            let window = self.dock[node].windows[i];
            let tab = self.windows[window].tab_id;
            if self.tab_bars.get(bar_id).is_some_and(|bar| !bar.has(tab)) {
                self.add_window_tab(bar_id, window, true);
                has_added = true;
            }
        }
        let windows = &self.windows;
        let in_node = &self.dock[node].windows;
        let Some(bar) = self.tab_bars.get_mut(bar_id) else {
            return;
        };
        bar.sort_unsorted(|tab| {
            let window = in_node.iter().find(|idx| windows[**idx].tab_id == tab);
            window.map_or((None, 0), |&idx| {
                (windows[idx].dock.order, windows[idx].begin_order)
            })
        });
        if let Some(focused) = windows.focused_root()
            && windows[focused].dock.node == Some(node)
        {
            let tab = Some(windows[focused].tab_id);
            if bar.selected() != tab && bar.next_selected().is_none() {
                // It may be out of sight.
                bar.select_next(tab);
            }
            bar.select(tab);
        }
        if is_new && selected.is_some_and(|tab| bar.has(tab)) {
            bar.select_at_start(selected);
        } else if has_added {
            bar.select_at_start(bar.window_tabs().last());
        }
    }

    fn show_docked_tabs(
        &mut self,
        node: Id,
        bar_id: Id,
        host: WindowIdx,
        place: TabBarPlace,
        was_active: bool,
    ) {
        let flags = TabBarFlags::REORDERABLE
            | TabBarFlags::AUTO_SELECT_NEW_TABS
            | TabBarFlags::SELECTED_OVERLINE;
        let backup = self.cursor_pos();
        self.begin_tab_bar_in(bar_id, flags, place);
        self.tab_bar_stack.push(bar_id);

        let colors = TAB_COLORS.map(|col| self.style.colors[col]);
        // Nearly always, all windows have the same.
        let mut current = colors;
        self.dock[node].visible_window = None;
        for i in 0..self.dock[node].windows.len() {
            let window = self.dock[node].windows[i];
            let state = &mut self.windows[window];
            if !state.was_active && was_active {
                continue;
            }
            let mut flags = state.dock.class.tab_flags;
            if state.flags.contains(WindowFlags::UNSAVED_DOCUMENT) {
                flags |= TabFlags::UNSAVED_DOCUMENT;
            }
            let (tab, has_close_button) = (state.tab_id, state.has_close_button);
            if state.dock.colors != current {
                current = state.dock.colors;
                self.style.set_tab_colors(&current);
            }
            let name = std::mem::take(&mut state.name);
            let mut is_open = true;
            let open = has_close_button.then_some(&mut is_open);
            let is_visible = self.docked_tab(bar_id, window, &name, open, flags);
            self.windows[window].name = name;
            if !is_open {
                self.dock[node].closed_tab = Some(tab);
            }
            if is_visible {
                self.dock[node].visible_window = Some(window);
            }
            // For questions about the title bar, right after the window has begun.
            let last = self.items.last;
            let state = &mut self.windows[window];
            state.dock.tab_status = last.status;
            state.dock.tab_rect = last.rect;
            let has_menu = state.nav.layers & (1 << NavLayer::Menu as u8) != 0;
            if self.windows.focused_root() == Some(window) && !has_menu {
                // This is where Alt leads.
                self.windows[host].nav.last_ids[NavLayer::Menu as usize] = Some(tab);
            }
        }
        if current != colors {
            self.style.set_tab_colors(&colors);
        }
        self.tab_bar_stack.pop();
        self.end_tab_bar(bar_id, backup);
    }

    /// Closes the window in front. Upstream closes all of them.
    fn dock_close_button(&mut self, node: Id, bar_id: Id, visible: Option<WindowIdx>, pos: Vec2) {
        let closable = visible.filter(|&idx| self.windows[idx].has_close_button);
        let id = self.id("#CLOSE");
        let flags = self.items.flags;
        let text = self.style.colors[Col::Text];
        // The button does not go away, or the tabs would move when another one is selected.
        let color = if closable.is_some() {
            text
        } else {
            self.items.flags |= ItemFlags::DISABLED;
            text.multiply_alpha(0.4)
        };
        let is_closed = self.with_color(Col::Text, color, |ui| ui.close_button(id, pos));
        self.items.flags = flags;
        if is_closed && let Some(window) = closable {
            let tab = self.windows[window].tab_id;
            self.dock[node].closed_tab = Some(tab);
            self.close_tab_by_user(bar_id, tab);
        }
    }

    /// The empty space next to the tabs. Dragging it moves the group, or pulls it out of a dock
    /// space, where upstream does nothing. Returns whether it was clicked.
    fn dock_title_bar(&mut self, node: Id, bar_id: Id, host: WindowIdx, rect: Rect) -> bool {
        let id = self.id("#TITLEBAR");
        let is = |other: Option<Id>| other == Some(id);
        if self.items.hovered.is_some() && !is(self.items.hovered) && !is(self.items.active) {
            return false;
        }
        self.item_add_no_nav(rect, id);
        // Tabs that the application adds later are in front of it.
        let button = self.button_behavior(rect, id, ButtonFlags::ALLOW_OVERLAP);
        if !button.held {
            return false;
        }
        let selected = self.tab_bars.get(bar_id).and_then(|bar| bar.selected());
        let window = selected.and_then(|tab| self.window_of_tab(node, tab));
        let undocks = self.dock[self.dock.root(node)].is_space;
        self.start_moving_window_or_node(window.unwrap_or(host), Some(node), undocks);
        self.input.is_mouse_clicked(MouseButton::Left)
    }

    /// Adds to the tabs of a node, for example a button to open another window. `node` is what
    /// [`window_dock_id`](Self::window_dock_id) or [`DockSpace::show`](super::DockSpace::show)
    /// returns. Call it after the windows in it. Does nothing if there are no tabs.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, documents: &mut Vec<String>) {
    /// let place = ui.window("Document").show(|ui| ui.window_dock_id()).flatten();
    /// if let Some(place) = place {
    ///     ui.dock_tab_bar(place, |ui| {
    ///         if ui.tab_button("+") {
    ///             documents.push(String::new());
    ///         }
    ///     });
    /// }
    /// # }
    /// ```
    ///
    /// Ported from `DockNodeBeginAmendTabBar`.
    pub fn dock_tab_bar<R>(&mut self, node: Id, content: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let frame = self.frame_count;
        let state = self.dock.nodes.get(node)?;
        let host = state
            .host
            .filter(|_| state.last_active == frame && state.shows_tab_bar())?;
        let bar_id = tab_bar_id(node);
        if !self.tab_bars.get(bar_id)?.is_shown_in(frame) || self.windows[host].hidden {
            return None;
        }
        self.reenter_window(host);
        let layer = std::mem::replace(&mut self.windows[host].layout.nav_layer, NavLayer::Menu);
        let skipped = std::mem::replace(&mut self.windows[host].skip_items, false);
        let clip = self.windows[host].outer_clipped;
        self.set_clip_rect(clip);
        let backup = self.cursor_pos();
        self.tab_bar_stack.push(bar_id);
        let result = self.with_raw_id(node, content);
        self.tab_bar_stack.pop();
        self.layout().cursor = backup;
        self.windows[host].skip_items = skipped;
        self.windows[host].layout.nav_layer = layer;
        self.end_window();
        Some(result)
    }

    /// Whether the user can pull a window out of its node by the tab.
    pub(crate) fn can_undock_by_tab(&self, window: WindowIdx) -> bool {
        let state = &self.windows[window];
        !state.flags.contains(WindowFlags::NO_MOVE)
            && !state.dock.is_pinned
            && state
                .dock
                .node
                .is_some_and(|node| !self.dock[node].flags().contains(DockFlags::NO_UNDOCKING))
    }

    /// Whether the window is all there is of a floating node, so that its tab moves that.
    pub(crate) fn is_alone_in_node(&self, window: WindowIdx) -> bool {
        self.windows[window].dock.node.is_some_and(|node| {
            let node = &self.dock[node];
            node.is_floating() && node.windows.len() == 1
        })
    }
}
