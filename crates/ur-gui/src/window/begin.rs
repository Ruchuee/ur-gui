//! Ported from `Begin` and `End` in `imgui.cpp`.

use super::{
    ChildFlags, Cond, Entrance, HOST_CONTENT, Role, StackEntry, WindowFlags, WindowIdx,
    WindowRequest,
};
use crate::Ui;
use crate::id::Id;
use crate::input::{MouseButton, Owner};
use crate::item::{ItemStatus, LastItem};
use crate::math::{Rect, Vec2, vec2};
use crate::viewport::ViewportId;

impl Ui {
    /// Starts adding to a window, which exists from now on if it did not before. Returns whether
    /// anything added could be seen. Has to be followed by `end_window` either way.
    pub(crate) fn begin_window(
        &mut self,
        name: &str,
        mut open: Option<&mut bool>,
        flags: WindowFlags,
        request: &WindowRequest<'_>,
    ) -> bool {
        let mut request = *request;
        assert!(!name.is_empty(), "a window needs a name");
        let (id, child_flags) = match request.child {
            Some((id, child_flags)) => (id, child_flags),
            None => (
                request.id.unwrap_or_else(|| Id::new(name)),
                ChildFlags::empty(),
            ),
        };
        let is_child = request.child.is_some();
        let role = request.role;
        let mut opener = self.windows.current_or_none();
        let mut parent = opener.filter(|_| is_child || role == Role::Submenu);

        let found = self.windows.find_next(id);
        let idx = found.unwrap_or_else(|| self.create_window(name, id, flags, parent));
        let is_new = found.is_none();

        let mut flags = flags;
        if flags.contains(WindowFlags::NO_MOUSE_INPUTS) {
            flags |= WindowFlags::NO_MOVE | WindowFlags::NO_RESIZE;
        }

        let frame = self.frame_count;
        let is_first = self.windows[idx].last_frame_active != frame;
        let window = &mut self.windows[idx];
        if is_first {
            // Shown again after it was not.
            let was_appearing = window.appearing;
            window.appearing = is_new || window.last_frame_active + 1 < frame;
            if role.is_popup() {
                // Several popups share a window, and one can be opened again while it is open.
                let popup = &self.popups.open[self.popups.depth];
                window.appearing |= window.popup_id != request.popup_id;
                window.appearing |= popup.window != Some(idx);
                window.popup_id = request.popup_id;
            }
            if window.appearing {
                window.set_cond_allowed(Cond::Appearing, true);
            }
            window.flags = flags;
            window.child_flags = child_flags;
            window.is_child = is_child;
            window.role = role;
            window.last_frame_active = frame;
            window.last_time_active = self.time;
            window.is_compacted = false;
            window.child_id = id;
            window.has_close_button = open.is_some();
            window.is_opened = window.appearing;
            window.hole = None;
            window.dock.is_host = request.is_dock_host;
            window.dock.class = request.class;
            self.windows[idx].begin_order = self.windows.note_begun(idx);
            let is_docked = !is_child && role == Role::Window && !request.is_dock_host;
            if is_docked
                && let Some(host) =
                    self.update_docked(idx, open.as_deref_mut(), &mut request, was_appearing)
            {
                parent = Some(host);
                opener = Some(host);
            }

            let is_docked = is_docked && parent.is_some();
            let window = &mut self.windows[idx];
            window.parent = parent;
            window.opener = opener;
            let (root, dock_root) = match parent {
                Some(parent) => {
                    let parent = &self.windows[parent];
                    (if is_docked { idx } else { parent.root }, parent.dock_root)
                }
                None => (idx, idx),
            };
            self.windows[idx].root = root;
            self.windows[idx].dock_root = dock_root;
            let flattened = parent.filter(|_| child_flags.contains(ChildFlags::NAV_FLATTENED));
            (self.windows[idx].nav.root, self.windows[idx].nav.scope) = match flattened {
                Some(parent) => {
                    let scope = self.focus_scope();
                    (self.windows[parent].nav.root, scope)
                }
                None => (idx, id),
            };
            if is_new && !is_child && role != Role::Submenu {
                self.windows.focus_order.push(idx);
            }
        }

        let viewport = if is_first {
            self.viewports.current
        } else {
            self.windows[idx].viewport.unwrap_or(ViewportId::MAIN)
        };
        let entered = self.enter_viewport(viewport);
        self.windows.stack.push(StackEntry {
            window: idx,
            parent_last_item: self.items.last,
            clip_rect: self.windows[idx].clip_rect,
            entered,
        });
        if role.is_popup() {
            let layer = opener.map(|opener| self.windows[opener].layout.nav_layer);
            let popup = &mut self.popups.open[self.popups.depth];
            popup.window = Some(idx);
            popup.parent_layer = layer.unwrap_or_default();
            self.popups.depth += 1;
        }
        if role.is_menu() {
            self.popups.menu_depth += 1;
        }

        let size_given = self.apply_window_request(idx, &request);
        if is_first {
            self.update_window(idx, name, open, is_new, size_given, &request);
            if self.windows.moving == Some(idx) {
                self.drag_window_to_dock(idx);
            }
            self.drop_on_window_to_dock(idx);
        }

        // Cut off what does not fit, from here on.
        let window = &mut self.windows[idx];
        // Tabs and lines reach over the border of the window around docked ones.
        let clip = if window.dock.is_host {
            window.outer_clipped
        } else {
            window.inner_clip
        };
        window.clip_rect = clip;
        window.draw_list.set_clip_rect(clip);
        window.begin_count += 1;
        if is_first {
            self.update_window_visibility(idx);
            self.update_entrance(idx);
        }
        // Set by items. What has been drawn up to now does not count.
        self.windows[idx].write_accessed = false;
        self.set_last_item_to_title_bar(idx);
        !self.windows[idx].skip_items
    }

    /// Adds to a window that was begun in this frame, before the content of others. Has to be
    /// followed by `end_window`.
    pub(crate) fn reenter_window(&mut self, idx: WindowIdx) {
        let entered = self.enter_viewport(self.windows[idx].viewport.unwrap_or(ViewportId::MAIN));
        self.windows.stack.push(StackEntry {
            window: idx,
            parent_last_item: self.items.last,
            clip_rect: self.windows[idx].clip_rect,
            entered,
        });
    }

    /// Goes on in the viewport that the window is in now.
    fn follow_to_viewport(&mut self, idx: WindowIdx) {
        let id = self.windows[idx].viewport.unwrap_or(ViewportId::MAIN);
        if id == self.viewports.current && self.viewports[id].grid == self.grid {
            return;
        }
        if let Some(entry) = self.windows.stack.last() {
            let mut entered = entry.entered;
            self.switch_viewport(id, &mut entered);
            if let Some(entry) = self.windows.stack.last_mut() {
                entry.entered = entered;
            }
        }
    }

    /// Everything about docking that has to be known before the window is laid out. Returns the
    /// window that it is docked in.
    fn update_docked(
        &mut self,
        idx: WindowIdx,
        open: Option<&mut bool>,
        request: &mut WindowRequest<'_>,
        was_appearing: bool,
    ) -> Option<WindowIdx> {
        if !self.config.docking {
            return None;
        }
        if let Some((id, cond)) = request.dock {
            self.set_window_dock(idx, id, cond);
        }
        let dock = &mut self.windows[idx].dock;
        dock.is_pinned = matches!(request.dock, Some((Some(_), Cond::Always)));
        let (was_node_visible, was_tab_visible) = (dock.is_node_visible, dock.is_tab_visible);
        dock.is_active = false;
        dock.is_node_visible = false;
        dock.is_tab_visible = false;
        let host = self.begin_docked(idx, open, request, was_node_visible);
        let window = &mut self.windows[idx];
        if window.dock.is_tab_visible
            && !was_tab_visible
            && was_node_visible
            && !window.appearing
            && !was_appearing
        {
            // Its tab was selected.
            window.appearing = true;
            window.set_cond_allowed(Cond::Appearing, true);
        }
        host
    }

    fn create_window(
        &mut self,
        name: &str,
        id: Id,
        flags: WindowFlags,
        parent: Option<WindowIdx>,
    ) -> WindowIdx {
        let idx = match parent {
            Some(parent) => {
                let path = format!(
                    "{}/{}",
                    self.windows[parent].name,
                    crate::id::visible_label(name)
                );
                self.windows.create(&path, id, flags, &self.shared)
            }
            None => self.windows.create(name, id, flags, &self.shared),
        };
        let settings = self
            .settings
            .windows
            .get(id)
            .filter(|_| !flags.contains(WindowFlags::NO_SAVED_SETTINGS));
        let window = &mut self.windows[idx];
        window.pos = vec2(60.0, 60.0);
        window.apply_settings(settings, self.grid);
        idx
    }

    /// Applies what the application has set for the window. Returns for which axes that was the
    /// size.
    fn apply_window_request(&mut self, idx: WindowIdx, request: &WindowRequest<'_>) -> [bool; 2] {
        let grid = self.grid;
        let window = &mut self.windows[idx];
        if let Some((pos, cond, pivot)) = request.pos
            && window.pos_allowed.take(cond)
        {
            if pivot == Vec2::ZERO {
                self.set_window_pos(idx, pos);
            } else {
                window.pivot_pos = Some((pos, pivot));
            }
        }

        let window = &mut self.windows[idx];
        let mut size_given = [false; 2];
        if let Some((size, cond)) = request.size {
            let mut size = size;
            size_given =
                [size.x > 0.0, size.y > 0.0].map(|set| set && window.size_allowed.allows(cond));
            // Where the user can resize a child window, its size is only the first one.
            if !window.size_allowed.allows(Cond::FirstUseEver) {
                if window.child_flags.contains(ChildFlags::RESIZE_X) {
                    size.x = window.full_size.x;
                }
                if window.child_flags.contains(ChildFlags::RESIZE_Y) {
                    size.y = window.full_size.y;
                }
            }
            if window.size_allowed.take(cond) {
                self.set_window_size(idx, size);
            }
        }

        let window = &mut self.windows[idx];
        for (axis, pos) in request.scroll.into_iter().enumerate() {
            if let Some(pos) = pos {
                window.set_scroll(axis, pos);
            }
        }
        window.explicit_content_size = grid.round(request.content_size);
        if let Some((collapsed, cond)) = request.collapsed
            && window.collapsed_allowed.take(cond)
            // It has no title bar that it could be reduced to.
            && !window.dock.is_active
        {
            window.collapsed = collapsed;
        }
        if window.appearing {
            window.set_cond_allowed(Cond::Appearing, false);
        }
        if request.focus {
            self.focus_window_at(Some(idx));
        }
        size_given
    }

    /// Ported from `SetWindowPos`.
    pub(crate) fn set_window_pos(&mut self, idx: WindowIdx, pos: Vec2) {
        let pos = self.grid_of(idx).round(pos);
        let window = &mut self.windows[idx];
        window.pivot_pos = None;
        let offset = pos - window.pos;
        if offset == Vec2::ZERO {
            return;
        }
        window.pos = pos;
        window.layout.translate(offset);
    }

    /// Ported from `SetWindowSize`.
    pub(super) fn set_window_size(&mut self, idx: WindowIdx, size: Vec2) {
        let size = self.grid_of(idx).round(size);
        let window = &mut self.windows[idx];
        if !window.is_child
            || window.appearing
            || window.child_flags.contains(ChildFlags::ALWAYS_AUTO_RESIZE)
        {
            window.auto_fit_frames = [size.x, size.y].map(|size| if size <= 0.0 { 2 } else { 0 });
        }
        if size.x > 0.0 {
            window.full_size.x = size.x;
        } else {
            window.auto_fit_only_grows = false;
        }
        if size.y > 0.0 {
            window.full_size.y = size.y;
        } else {
            window.auto_fit_only_grows = false;
        }
    }

    /// The user has moved, resized or collapsed a window. What happens without them does not
    /// need to be saved, since it will happen again.
    pub(crate) fn mark_window_changed(&mut self, idx: WindowIdx) {
        let window = &self.windows[idx];
        // The window around docked ones is not saved itself, but its place is.
        if window.dock.is_host || !window.flags.contains(WindowFlags::NO_SAVED_SETTINGS) {
            self.mark_settings_dirty();
        }
    }

    /// Everything that is done once per frame: size, position, scrolling and decorations.
    fn update_window(
        &mut self,
        idx: WindowIdx,
        name: &str,
        mut open: Option<&mut bool>,
        is_new: bool,
        size_given: [bool; 2],
        request: &WindowRequest<'_>,
    ) {
        self.select_viewport(idx, request);
        self.follow_to_viewport(idx);
        let grid = self.grid;

        let window = &mut self.windows[idx];
        window.active = true;
        window.grid = grid;
        window.clip_rect = Rect::EVERYTHING;
        window.ids.truncate(1);
        window.draw_list.reset(&self.shared, grid.density());
        window
            .draw_list
            .set_owner(crate::draw::ListOwner::Window(window.id));
        if window.dock.is_host {
            window.channels.split(&mut window.draw_list, 2);
            window
                .channels
                .set_current(&mut window.draw_list, HOST_CONTENT);
        }
        if !window.is_child && window.name != name {
            // Only possible with `###`, or the ID would be another.
            window.name.clear();
            window.name.push_str(name);
        }

        (window.content_size, window.ideal_content_size) = window.content_sizes(grid);
        let was_measuring = window.hidden_frames_measure > 0;
        window.hidden_frames_skip = window.hidden_frames_skip.saturating_sub(1);
        window.hidden_frames_measure = window.hidden_frames_measure.saturating_sub(1);
        // A size that depends on the content can only be known once there is some.
        if is_new && size_given != [true, true] {
            window.hidden_frames_measure = 1;
        }
        // Popups and tooltips use windows that had other content before.
        let role = window.role;
        if window.appearing && role != Role::Window {
            window.hidden_frames_measure = 1;
            if window.auto_resizes() {
                if !size_given[0] {
                    window.size.x = 0.0;
                    window.full_size.x = 0.0;
                }
                if !size_given[1] {
                    window.size.y = 0.0;
                    window.full_size.y = 0.0;
                }
                window.content_size = Vec2::ZERO;
                window.ideal_content_size = Vec2::ZERO;
            }
        }

        window.border_size = if window.is_child {
            self.style.child_border_size
        } else if matches!(role, Role::Window | Role::Modal) {
            self.style.window_border_size
        } else {
            self.style.popup_border_size
        };
        let wants_padding = !window.is_child
            || window.border_size > 0.0
            || window
                .child_flags
                .contains(ChildFlags::ALWAYS_USE_WINDOW_PADDING);
        window.padding = if wants_padding {
            self.style.window_padding
        } else if window.flags.contains(WindowFlags::MENU_BAR) {
            vec2(0.0, self.style.window_padding.y)
        } else {
            Vec2::ZERO
        };
        window.rounding = if window.is_child {
            self.style.child_rounding
        } else if role.is_popup() && role != Role::Modal {
            self.style.popup_rounding
        } else {
            self.style.window_rounding
        };
        window.line_height = self.font.line_height;
        let offset = window.padding.x.max(self.style.item_spacing.x);
        window.menu_bar_offset = request.menu_bar_offset.max(vec2(offset, 0.0));
        let frame_height = self.frame_height();
        let window = &mut self.windows[idx];
        window.title_bar_height = if window.has_title_bar() {
            frame_height
        } else {
            0.0
        };
        window.menu_bar_height = if window.flags.contains(WindowFlags::MENU_BAR) {
            window.menu_bar_offset.y + frame_height
        } else {
            0.0
        };

        let mut use_current_size = [is_new; 2];
        for axis in 0..2 {
            let explicit = [
                window.explicit_content_size.x,
                window.explicit_content_size.y,
            ][axis];
            use_current_size[axis] |= size_given[axis] && explicit != 0.0;
        }
        self.update_collapsed(idx, &mut use_current_size);
        let last_scrollbar_sizes = std::mem::take(&mut self.windows[idx].scrollbar_sizes);
        self.update_window_size(idx, size_given, &mut use_current_size, request);
        self.update_window_pos(idx, request, was_measuring);
        // What the window looks like, except for its corners, was decided with the scale from
        // before. If that is another now, it is for one frame.
        let grid = self.grid;
        if self.windows[self.windows[idx].dock_root].owns_viewport && !self.windows[idx].is_child {
            // There is nothing behind them.
            self.windows[idx].rounding = 0.0;
        }
        let grips = self.update_window_resize(idx, &mut use_current_size, request);
        if self.follow_window(idx) {
            // It may be on another monitor now.
            self.repaint.now();
        }
        self.update_scrollbars(idx, is_new, use_current_size, last_scrollbar_sizes);
        self.update_window_rects(idx);
        let window = &mut self.windows[idx];
        if window.update_scroll(self.animation_time, grid) {
            self.repaint.now();
        }

        window.frozen_size = Vec2::ZERO;

        // Draw the window itself, before its content.
        let wants_focus = window.is_opened
            && !window.is_child
            && role != Role::Tooltip
            && !window.flags.contains(WindowFlags::NO_FOCUS_ON_APPEARING)
            && !self.leaves_focus_to_other_tab(idx);
        let host = self.window_host_rect(idx);
        let window = &mut self.windows[idx];
        window.clip_rect = host;
        window.draw_list.set_clip_rect(host);
        window.skip_items = false;
        self.draw_window_decorations(idx, wants_focus, &grips, request);

        self.start_layout(idx);
        if let Some(parent) = self.windows[idx].parent {
            self.windows[parent].layout.children.push(idx);
        }
        if wants_focus {
            self.focus_window_unless_below_modal(Some(idx));
            if self.windows.focused == Some(idx) {
                self.nav_init_window(idx, false);
            }
        }

        if let Some(open) = &mut open
            && self.is_closed_by_system(idx)
        {
            **open = false;
        }

        // The tabs of a docked window are drawn along with its node.
        if self.windows[idx].has_title_bar() && !self.windows[idx].dock.is_active {
            self.draw_title_bar(idx, name, open);
        }
    }

    /// Whether the close button of the window of the system around it was pressed. What is docked in
    /// a dock space there is not meant by that.
    fn is_closed_by_system(&self, idx: WindowIdx) -> bool {
        let window = &self.windows[idx];
        let viewport = window.viewport.and_then(|id| self.viewports.get(id));
        viewport.is_some_and(|viewport| viewport.wants_close)
            && !window
                .dock
                .node
                .is_some_and(|node| self.is_in_dock_space(node))
    }

    /// What a window is cut off at.
    fn window_host_rect(&self, idx: WindowIdx) -> Rect {
        match self.windows[idx].parent {
            Some(parent) if self.windows[idx].is_child => self.windows[parent].clip_rect,
            // That one has ended already.
            Some(host) if self.windows[idx].dock.is_active => self.windows[host].outer_clipped,
            _ => self.viewport_rect(),
        }
    }

    /// Collapses and expands by double-clicking the title bar, or by the button in it.
    fn update_collapsed(&mut self, idx: WindowIdx, use_current_size: &mut [bool; 2]) {
        let window = &self.windows[idx];
        let can_collapse = window.has_title_bar()
            && !window.flags.contains(WindowFlags::NO_COLLAPSE)
            && !window.dock.is_active;
        let mut toggle = window.wants_collapse_toggle;
        if can_collapse
            && self.windows.hovered == Some(idx)
            && self.items.hovered.is_none()
            && self.items.hovered_previous.is_none()
            && self.items.active.is_none()
            && self.input.is_mouse_double_clicked(MouseButton::Left)
            && self.input.button_allows(MouseButton::Left, Owner::None)
            && self.input.mouse_is_in(window.title_bar_rect(), Vec2::ZERO)
        {
            toggle = true;
            let id = window.move_id;
            self.input.set_button_owner(MouseButton::Left, id);
        }
        let window = &mut self.windows[idx];
        window.wants_collapse_toggle = false;
        if !can_collapse {
            window.collapsed = false;
        } else if toggle {
            window.collapsed = !window.collapsed;
            if !window.collapsed {
                use_current_size[1] = true;
            }
            self.mark_window_changed(idx);
        }
    }

    fn update_window_size(
        &mut self,
        idx: WindowIdx,
        size_given: [bool; 2],
        use_current_size: &mut [bool; 2],
        request: &WindowRequest<'_>,
    ) {
        let window = &self.windows[idx];
        let always = window.auto_resizes() && !window.collapsed;
        let axes =
            [0, 1].map(|axis| !size_given[axis] && (always || window.auto_fit_frames[axis] > 0));
        let mut size = window.full_size;
        if axes != [false, false] {
            let fit = self.auto_fit_window_size(idx, window.ideal_content_size, axes, request);
            // A window that was given no size grows to fit what comes in its first frames.
            let only_grows = window.auto_fit_only_grows && !always;
            for (axis, size, fit) in [(0, &mut size.x, fit.x), (1, &mut size.y, fit.y)] {
                if axes[axis] {
                    *size = if only_grows { size.max(fit) } else { fit };
                    use_current_size[axis] = true;
                }
            }
        }
        let size = self.constrain_window_size(idx, size, request);
        let window = &mut self.windows[idx];
        window.full_size = size;
        window.size = if window.collapsed && !window.is_child {
            window.title_bar_rect().size()
        } else {
            size
        };
    }

    fn update_window_pos(
        &mut self,
        idx: WindowIdx,
        request: &WindowRequest<'_>,
        was_measuring: bool,
    ) {
        if self.windows[idx].is_child
            && let Some(parent) = self.windows[idx].parent
        {
            self.windows[idx].pos = self.windows[parent].layout.cursor;
            return;
        }
        let is_placed = request.pos.is_some();
        if self.windows[idx].appearing {
            self.windows[idx].auto_pos_side = None;
            let role = self.windows[idx].role;
            if role.is_popup() && role != Role::Modal && !is_placed {
                // Next to this place, once the size is known.
                self.windows[idx].pos = self.popups.open[self.popups.depth - 1].pos;
            }
        }
        let window = &self.windows[idx];
        if let Some((pos, pivot)) = window.pivot_pos {
            let is_measured = window.hidden_frames_measure == 0;
            self.set_window_pos(idx, pos - window.size * pivot);
            if !is_measured {
                // Again with the real size.
                self.windows[idx].pivot_pos = Some((pos, pivot));
            }
        } else {
            let places_itself = match window.role {
                Role::Menu | Role::Submenu => true,
                Role::Popup => !is_placed && was_measuring,
                Role::Tooltip => !is_placed,
                Role::Window | Role::Modal => false,
            };
            if places_itself {
                let pos = self.popup_window_pos(idx);
                self.set_window_pos(idx, pos);
            }
        }
        self.place_in_viewport(idx, request);
        self.follow_to_viewport(idx);
        // While the application's window is minimized, its size may be zero. That is no reason
        // to forget where everything was.
        let is_forced = matches!(request.pos, Some((_, Cond::Always, _)))
            || self.windows[idx].role == Role::Tooltip;
        let limits = self.viewport_rect();
        if !is_forced && limits.width() > 0.0 && limits.height() > 0.0 {
            self.clamp_window_pos(idx);
        }
        let window = &mut self.windows[idx];
        window.pos = self.grid.round(window.pos);
    }

    /// Decides which scrollbars are needed.
    fn update_scrollbars(
        &mut self,
        idx: WindowIdx,
        is_new: bool,
        use_current_size: [bool; 2],
        last_scrollbar_sizes: Vec2,
    ) {
        let (grid, bar) = (self.grid, self.style.scrollbar_size);
        let window = &mut self.windows[idx];
        if window.collapsed {
            return;
        }
        // What is aligned to the right or the bottom goes by the size of the last frame, so
        // that has to be compared with to not get scrollbars while a window gets smaller.
        let bars = window.title_bar_height + window.menu_bar_height;
        let current = window.full_size - vec2(0.0, bars);
        let last = window.inner_rect.size() + last_scrollbar_sizes;
        let available = vec2(
            if use_current_size[0] {
                current.x
            } else {
                last.x
            },
            if use_current_size[1] {
                current.y
            } else {
                last.y
            },
        );
        let needed = if is_new {
            Vec2::ZERO
        } else {
            window.content_size + window.padding * 2.0
        };
        let flags = window.flags;
        let allowed = !flags.contains(WindowFlags::NO_SCROLLBAR);
        let had_horizontal = window.has_scrollbar[0];

        let mut vertical = flags.contains(WindowFlags::ALWAYS_VERTICAL_SCROLLBAR)
            || allowed && grid.exceeds(needed.y, available.y);
        let width = available.x - if vertical { bar } else { 0.0 };
        let mut horizontal = flags.contains(WindowFlags::ALWAYS_HORIZONTAL_SCROLLBAR)
            || allowed
                && flags.contains(WindowFlags::HORIZONTAL_SCROLLBAR)
                && grid.exceeds(needed.x, width);
        // The content can depend on the scrollbar in a way that makes it come and go all the
        // time. Then it stays.
        window.scrollbar_toggles =
            window.scrollbar_toggles << 1 | u8::from(horizontal != had_horizontal);
        if window.scrollbar_toggles.count_ones() >= 4 {
            horizontal = true;
        }
        if horizontal && !vertical {
            vertical = allowed && grid.exceeds(needed.y, available.y - bar);
        }
        window.has_scrollbar = [horizontal, vertical];
        window.scrollbar_sizes = vec2(
            if vertical { bar } else { 0.0 },
            if horizontal { bar } else { 0.0 },
        );
    }

    /// Everything that does not depend on scrolling.
    fn update_window_rects(&mut self, idx: WindowIdx) {
        let host = self.window_host_rect(idx);
        let grid = self.grid;
        let frame_border = self.style.frame_border_size;
        let window = &mut self.windows[idx];
        let outer = window.rect();
        // The tabs belong to the window around the node.
        let mut own = outer;
        if window.dock.is_active {
            own.min.y = (own.min.y + window.title_bar_height).min(own.max.y);
        }
        window.outer_clipped = own.intersect(host);
        window.inner_rect = Rect::new(
            outer.min + vec2(0.0, window.title_bar_height + window.menu_bar_height),
            outer.max - window.scrollbar_sizes,
        );
        // Content may reach up to the border, which is on the inside.
        let border = window.border_size;
        let top = if window.has_title_bar() || window.menu_bar_height > 0.0 {
            frame_border
        } else {
            border
        };
        window.inner_clip = Rect::new(
            grid.round(window.inner_rect.min + vec2(border, top)),
            grid.round(window.inner_rect.max - Vec2::splat(border)),
        )
        .intersect(host);
        // Nothing instead of less than nothing, for example if the window is collapsed.
        window.inner_clip.max = window.inner_clip.max.max(window.inner_clip.min);

        let inner = window.inner_rect.size();
        let needed = window.content_size + window.padding * 2.0;
        let max = |needed: f32, inner: f32| {
            if grid.exceeds(needed, inner) {
                grid.round1(needed - inner)
            } else {
                0.0
            }
        };
        window.scroll_max = vec2(max(needed.x, inner.x), max(needed.y, inner.y));
    }

    /// Everything that depends on scrolling, and where the first item goes.
    fn start_layout(&mut self, idx: WindowIdx) {
        let grid = self.grid;
        let line_height = self.font.line_height;
        let window = &mut self.windows[idx];
        let flags = window.flags;
        let allowed = !flags.contains(WindowFlags::NO_SCROLLBAR);
        let padding = window.padding.max(Vec2::splat(window.border_size));
        let inner = window.full_size - window.decoration_size() - window.padding * 2.0;
        let explicit = window.explicit_content_size;
        let work_size = vec2(
            if explicit.x != 0.0 {
                explicit.x
            } else if allowed && flags.contains(WindowFlags::HORIZONTAL_SCROLLBAR) {
                inner.x.max(window.content_size.x)
            } else {
                inner.x
            },
            if explicit.y != 0.0 {
                explicit.y
            } else if allowed {
                inner.y.max(window.content_size.y)
            } else {
                inner.y
            },
        );
        let origin = grid.round(window.inner_rect.min - window.scroll);
        window.work_rect = Rect::from_min_size(origin + padding, work_size);
        window.content_region = Rect::from_min_size(
            origin + window.padding,
            [
                if explicit.x != 0.0 {
                    explicit.x
                } else {
                    inner.x
                },
                if explicit.y != 0.0 {
                    explicit.y
                } else {
                    inner.y
                },
            ],
        );

        let default_item_width = if window.full_size.x > 0.0
            && !(window.auto_resizes() && !window.is_child)
            && !window
                .child_flags
                .intersects(ChildFlags::AUTO_RESIZE_X | ChildFlags::ALWAYS_AUTO_RESIZE)
        {
            window.full_size.x * 0.65
        } else {
            line_height * 16.0
        };
        let default_item_width = grid.floor1(default_item_width);

        let start = origin + window.padding;
        let layout = &mut window.layout;
        layout.children.clear();
        *layout = crate::layout::LayoutState {
            cursor: start,
            previous_cursor: start,
            cursor_start: start,
            cursor_max: start,
            ideal_max: start,
            indent: start.x - window.pos.x,
            default_item_width,
            children: std::mem::take(&mut layout.children),
            menu_columns: std::mem::take(&mut layout.menu_columns),
            tree: std::mem::take(&mut layout.tree),
            ..Default::default()
        };
        layout.tree.clear();
        let spacing = self.style.item_spacing.x;
        layout.menu_columns.update(spacing, window.appearing);
        window.nav.layers = std::mem::take(&mut window.nav.next_layers);
        window.nav.hide_cursor = false;
        window.nav.can_scroll_y = window.scroll_max.y > 0.0;
        for frames in &mut window.auto_fit_frames {
            *frames = frames.saturating_sub(1);
        }
    }

    /// Whether the window is drawn, and whether items in it matter.
    fn update_window_visibility(&mut self, idx: WindowIdx) {
        let frame = self.frame_count;
        let window = &mut self.windows[idx];
        if window.dock.is_active && !window.dock.is_tab_visible {
            if window.last_frame_focused == frame {
                // Its tab is about to be selected. With its content measured now, nothing will
                // move once it can be seen.
                window.hidden_frames_measure = 1;
                self.repaint.now();
            } else {
                window.hidden_frames_skip = 1;
            }
        }
        if self.windows[idx].is_inside_parent()
            && let Some(parent) = self.windows[idx].parent
        {
            // The focus may be on its way into it, or its content is wanted as text.
            let is_searched = self.is_capturing()
                || self.nav.any_request
                    && self.windows[idx]
                        .child_flags
                        .contains(ChildFlags::NAV_FLATTENED)
                    && self.windows.focused.is_some_and(|focused| {
                        self.windows[focused].nav.root == self.windows[idx].nav.root
                    });
            let parent = &self.windows[parent];
            let parent_skips = parent.collapsed || parent.hidden_frames_skip > 0;
            let parent_measures = parent.hidden_frames_measure > 0;
            let window = &mut self.windows[idx];
            let clipped = window.outer_clipped;
            let is_clipped = clipped.min.x >= clipped.max.x || clipped.min.y >= clipped.max.y;
            if is_clipped && !is_searched {
                let needs_measuring = window.is_auto_fitting()
                    || window.child_flags.contains(ChildFlags::ALWAYS_AUTO_RESIZE);
                if needs_measuring {
                    window.hidden_frames_measure = 1;
                } else {
                    window.hidden_frames_skip = 1;
                }
            }
            if parent_skips {
                window.hidden_frames_skip = 1;
            }
            if parent_measures {
                window.hidden_frames_measure = 1;
            }
        }
        let is_transparent = self.style.alpha <= 0.0;
        let window = &mut self.windows[idx];
        if is_transparent {
            window.hidden_frames_skip = 1;
        }
        window.hidden = window.hidden_frames_skip > 0 || window.hidden_frames_measure > 0;
        window.skip_items = (window.collapsed || window.hidden)
            && !window.is_auto_fitting()
            && window.hidden_frames_measure == 0;
        if window.skip_items {
            // Still what it was when it could be seen.
            window.nav.next_layers = window.nav.layers;
        }
    }

    /// Windows and popups fade in, and popups grow a little from where they were opened. It only
    /// changes how they are drawn, so they can be used right away.
    fn update_entrance(&mut self, idx: WindowIdx) {
        let duration = self.style.popup_duration;
        let frame = self.frame_count;
        let window = &mut self.windows[idx];
        window.entrance = None;
        if duration <= 0.0 || window.is_inside_parent() {
            return;
        }
        let (id, role) = (window.id, window.role);
        // What is there when the application starts has not just been opened.
        if window.appearing && (role != Role::Window || frame > 3) {
            self.start_switch(id, 0.0);
        }
        if self.windows[idx].hidden {
            self.animations.hold(id, frame);
            return;
        }
        let shown = self.switch_value(id, 1.0, duration);
        // Around one with a window of the system, there is nothing that could be seen through it.
        let is_outside = self.windows[self.windows[idx].dock_root].owns_viewport;
        if shown >= 1.0 || is_outside {
            return;
        }
        let rect = self.windows[idx].rect();
        let origin = if role.is_popup() && role != Role::Modal {
            let popup = &self.popups.open[self.popups.depth - 1];
            popup.pos.clamp(rect.min, rect.max)
        } else {
            rect.center()
        };
        let scale = match role {
            Role::Tooltip => 1.0,
            _ => 0.95 + 0.05 * shown,
        };
        self.windows[idx].entrance = Some(Entrance {
            origin,
            scale,
            alpha: shown,
        });
    }

    /// Lets the application ask about the title bar right after the window has begun.
    fn set_last_item_to_title_bar(&mut self, idx: WindowIdx) {
        let window = &self.windows[idx];
        let mut rect = window.title_bar_rect();
        let mut status = ItemStatus::empty();
        if window.dock.is_active {
            rect = window.dock.tab_rect;
            status = window.dock.tab_status;
        } else {
            status.set(
                ItemStatus::HOVERED_RECT,
                self.input
                    .mouse_is_in(rect.intersect(self.viewport_rect()), Vec2::ZERO),
            );
        }
        self.items.last = LastItem {
            id: Some(window.move_id),
            rect,
            nav_rect: rect,
            flags: self.items.flags,
            status,
            ..LastItem::default()
        };
    }

    /// Ported from `End`.
    pub(crate) fn end_window(&mut self) {
        let Some(entry) = self.windows.stack.pop() else {
            return;
        };
        let window = &mut self.windows[entry.window];
        debug_assert!(
            !window.layout.is_cursor_set,
            "after `set_cursor_pos` the window \"{}\" has no other item; if it was meant to make \
             the window larger, add `ui.dummy([0.0, 0.0])`",
            window.name
        );
        if window.role.is_popup() {
            self.popups.depth -= 1;
        }
        if window.role.is_menu() {
            self.popups.menu_depth -= 1;
        }
        if window.dock.is_active
            && window.dock.is_tab_visible
            && let Some(host) = window.parent
        {
            // This is for fitting the window around the node to the content.
            let used = window.layout.cursor_max + window.padding;
            let layout = &mut self.windows[host].layout;
            layout.cursor_max = layout.cursor_max.max(used);
        }
        let window = &mut self.windows[entry.window];
        // Whatever was started before the window goes on, for example in the same window when
        // it was begun within itself.
        window.clip_rect = entry.clip_rect;
        window.draw_list.set_clip_rect(entry.clip_rect);
        self.items.last = entry.parent_last_item;
        self.leave_viewport(entry.entered);
    }
}
