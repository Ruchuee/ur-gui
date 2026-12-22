//! Popups, modal windows and tooltips.
//!
//! Ported from `imgui.cpp`, "TOOLTIPS" and "POPUPS". Which popups are open is a stack: one that
//! was opened by another is above it, and closing one closes everything above.

use crate::Ui;
use crate::debug::{Entry, log, shown_id};
use crate::id::Id;
use crate::input::{MouseButton, Owner};
use crate::item::{HoveredFlags, ItemFlags};
use crate::math::{Dir, Rect, Vec2, vec2};
use crate::nav::{MoveFlags, NavLayer};
use crate::style::Col;
use crate::viewport::ViewportId;
use crate::window::{Cond, Role, WindowFlags, WindowIdx, WindowRequest, Windows};

/// From the mouse to a tooltip, so that the cursor does not cover it.
const TOOLTIP_OFFSET: Vec2 = vec2(16.0, 10.0);

/// A popup that is open. It may not have been shown yet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OpenPopup {
    pub id: Id,
    pub window: Option<WindowIdx>,
    /// Gets the focus back in the end.
    restore_focus: Option<WindowIdx>,
    open_frame: u64,
    /// Where it should be.
    pub pos: Vec2,
    /// Where the mouse was when it was opened.
    mouse_pos: Option<Vec2>,
    /// The part of the parent that it was opened from.
    pub parent_layer: NavLayer,
}

#[derive(Debug, Default)]
pub(crate) struct Popups {
    pub open: Vec<OpenPopup>,
    /// How many of them are being added to.
    pub depth: usize,
    /// How many menus are being added to.
    pub menu_depth: usize,
    /// How often a tooltip was replaced by another one in this frame.
    tooltip_overrides: u32,
    previous_tooltip: Option<WindowIdx>,
}

impl Popups {
    pub fn begin_frame(&mut self) {
        self.depth = 0;
        self.menu_depth = 0;
        self.tooltip_overrides = 0;
        self.previous_tooltip = None;
    }

    /// Whether it is open as part of the popup that is being added to.
    pub fn is_open_here(&self, id: Id) -> bool {
        self.open
            .get(self.depth)
            .is_some_and(|popup| popup.id == id)
    }

    /// Whether it is open anywhere.
    pub fn is_open(&self, id: Id) -> bool {
        self.open.iter().any(|popup| popup.id == id)
    }

    pub fn top_modal(&self, windows: &Windows) -> Option<WindowIdx> {
        let mut open = self.open.iter().rev().filter_map(|popup| popup.window);
        open.find(|&idx| windows[idx].role == Role::Modal)
    }

    fn top_visible_modal(&self, windows: &Windows) -> Option<WindowIdx> {
        let mut open = self.open.iter().rev().filter_map(|popup| popup.window);
        open.find(|&idx| windows[idx].role == Role::Modal && windows[idx].is_visible())
    }

    /// Whether Escape closes the topmost popup.
    pub fn top_can_be_closed(&self, windows: &Windows) -> bool {
        self.open
            .last()
            .and_then(|popup| popup.window)
            .is_some_and(|idx| windows[idx].role != Role::Modal)
    }
}

impl Windows {
    /// Whether a window was begun in `parent`, directly or not, or is part of it.
    pub fn is_within(&self, idx: WindowIdx, parent: WindowIdx) -> bool {
        if self[idx].root == parent {
            return true;
        }
        let mut next = Some(idx);
        while let Some(idx) = next {
            if idx == parent {
                return true;
            }
            next = self[idx].opener;
        }
        false
    }
}

bitflags::bitflags! {
    /// Under which conditions [`Ui::open_popup_with`] opens a popup.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct PopupFlags: u8 {
        /// If it is open already, leave it where it is.
        const NO_REOPEN = 1 << 0;
        /// Not if there is another popup in the same place.
        const NO_OPEN_OVER_EXISTING = 1 << 1;
    }
}

/// How the position of a popup is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PopupPlacement {
    Default,
    /// Directly below or above, connected to it.
    Combo,
    /// Never below the mouse.
    Tooltip,
}

/// The best position for a popup of this size: close to `at`, inside of `outer`, and not over
/// `avoid`. `side` is where it was the last time.
///
/// Ported from `FindBestWindowPosForPopupEx`.
pub(crate) fn find_popup_pos(
    at: Vec2,
    size: Vec2,
    side: &mut Option<Dir>,
    outer: Rect,
    avoid: Rect,
    placement: PopupPlacement,
) -> Vec2 {
    let last = *side;
    let candidates = |order: [Dir; 4]| {
        last.into_iter()
            .chain(order.into_iter().filter(move |dir| Some(*dir) != last))
    };
    if placement == PopupPlacement::Combo {
        for dir in candidates([Dir::Down, Dir::Right, Dir::Left, Dir::Up]) {
            let (left, right) = (avoid.min.x, avoid.max.x - size.x);
            let (below, above) = (avoid.max.y, avoid.min.y - size.y);
            let pos = match dir {
                Dir::Down => vec2(left, below),
                Dir::Right => vec2(left, above),
                Dir::Left => vec2(right, below),
                Dir::Up => vec2(right, above),
            };
            if outer.contains_rect(Rect::from_min_size(pos, size)) {
                *side = Some(dir);
                return pos;
            }
        }
    } else {
        let clamped = at.min(outer.max - size).max(outer.min);
        for dir in candidates([Dir::Right, Dir::Down, Dir::Up, Dir::Left]) {
            let right_end = if dir == Dir::Left {
                avoid.min.x
            } else {
                outer.max.x
            };
            let left_end = if dir == Dir::Right {
                avoid.max.x
            } else {
                outer.min.x
            };
            let lower_end = if dir == Dir::Up {
                avoid.min.y
            } else {
                outer.max.y
            };
            let upper_end = if dir == Dir::Down {
                avoid.max.y
            } else {
                outer.min.y
            };
            let is_sideways = matches!(dir, Dir::Left | Dir::Right);
            let fits = if is_sideways {
                right_end - left_end >= size.x
            } else {
                lower_end - upper_end >= size.y
            };
            if !fits {
                continue;
            }
            let pos = match dir {
                Dir::Left => vec2(avoid.min.x - size.x, clamped.y),
                Dir::Right => vec2(avoid.max.x, clamped.y),
                Dir::Up => vec2(clamped.x, avoid.min.y - size.y),
                Dir::Down => vec2(clamped.x, avoid.max.y),
            };
            *side = Some(dir);
            return pos.max(outer.min);
        }
    }

    // There is not enough room on any side.
    *side = None;
    if placement == PopupPlacement::Tooltip {
        // Better cut off than below the cursor.
        return at + vec2(2.0, 2.0);
    }
    at.min(outer.max - size).max(outer.min)
}

impl Ui {
    /// For the debug window.
    pub(crate) fn describe_popups(&self) -> Entry {
        let name = |idx: Option<WindowIdx>| idx.map(|idx| self.windows[idx].name.as_str());
        let open = self.popups.open.iter().map(|popup| {
            Entry::new(format!(
                "{} in {:?}, gives the focus back to {:?}",
                shown_id(Some(popup.id)),
                name(popup.window),
                name(popup.restore_focus)
            ))
        });
        let mut entry = Entry::default();
        entry.group("Open popups", open);
        entry.into_children().remove(0)
    }

    /// The part of the screen that a popup may use.
    ///
    /// Ported from `GetPopupAllowedExtentRect`.
    pub(crate) fn popup_limits(&self, idx: WindowIdx) -> Rect {
        let window = &self.windows[idx];
        let monitor = window.monitor;
        let monitor = monitor.and_then(|index| self.viewports.monitors.get(index));
        let screen = match (monitor, window.viewport) {
            (Some(monitor), _) => monitor.work_rect,
            (None, Some(id)) => self.viewports[id].rect(),
            (None, None) => self.viewport_rect(),
        };
        let padding = self.style.display_safe_area_padding;
        let inset = |size: f32, padding: f32| if size > padding * 2.0 { padding } else { 0.0 };
        screen.expand(-vec2(
            inset(screen.width(), padding.x),
            inset(screen.height(), padding.y),
        ))
    }

    /// Ported from `FindBestWindowPosForPopup`.
    pub(crate) fn popup_window_pos(&mut self, idx: WindowIdx) -> Vec2 {
        let outer = self.popup_limits(idx);
        let window = &self.windows[idx];
        let (pos, size, mut side) = (window.pos, window.size, window.auto_pos_side);
        let everything = Rect::EVERYTHING;
        let found = match window.role {
            Role::Menu | Role::Submenu => {
                let parent = window.opener.map(|opener| &self.windows[opener]);
                // Next to the menu that it belongs to, overlapping it a little.
                let overlap = self.style.item_inner_spacing.x;
                let avoid = parent.map_or(Rect::new(pos, pos), |parent| {
                    if parent.layout.in_menu_bar {
                        let clip = parent.clip_rect;
                        Rect::new(
                            [everything.min.x, clip.min.y],
                            [everything.max.x, clip.max.y],
                        )
                    } else {
                        let right = parent.pos.x + parent.size.x - parent.scrollbar_sizes.x;
                        Rect::new(
                            [parent.pos.x + overlap, everything.min.y],
                            [right - overlap, everything.max.y],
                        )
                    }
                });
                find_popup_pos(pos, size, &mut side, outer, avoid, PopupPlacement::Default)
            }
            Role::Tooltip => {
                let at = self.nav_reference_pos(false);
                let scale = self.style.mouse_cursor_scale;
                let by_keyboard = self.nav_places_popups(false);
                let below = if by_keyboard && !self.config.navigation_moves_mouse {
                    vec2(16.0, 8.0)
                } else {
                    // About as large as the cursor.
                    Vec2::splat(24.0 * scale)
                };
                let avoid = Rect::new(at - vec2(16.0, 8.0), at + below);
                let wanted = at + TOOLTIP_OFFSET * scale;
                let placement = PopupPlacement::Tooltip;
                find_popup_pos(wanted, size, &mut side, outer, avoid, placement)
            }
            _ => {
                let avoid = Rect::new(pos, pos);
                find_popup_pos(pos, size, &mut side, outer, avoid, PopupPlacement::Default)
            }
        };
        self.windows[idx].auto_pos_side = side;
        found
    }

    /// Opens a popup, which has to be [shown](Self::popup) in every frame from then on. Both have
    /// to happen in the same ID scope. It is closed by clicking elsewhere, by choosing something
    /// in it, or by [`close_popup`](Self::close_popup).
    pub fn open_popup(&mut self, name: &str) {
        self.open_popup_with(name, PopupFlags::empty());
    }

    /// [`open_popup`](Self::open_popup) under certain conditions. Returns whether it was opened
    /// by this.
    pub fn open_popup_with(&mut self, name: &str, flags: PopupFlags) -> bool {
        self.open_popup_id(self.id(name), flags)
    }

    /// Ported from `OpenPopupEx`.
    pub(crate) fn open_popup_id(&mut self, id: Id, flags: PopupFlags) -> bool {
        let depth = self.popups.depth;
        if flags.contains(PopupFlags::NO_OPEN_OVER_EXISTING) && self.popups.open.len() > depth {
            return false;
        }
        let pos = self.nav_reference_pos(true);
        let popup = OpenPopup {
            id,
            window: None,
            restore_focus: self.windows.focused,
            open_frame: self.frame_count,
            pos,
            mouse_pos: self.input.mouse_pos(),
            parent_layer: NavLayer::Main,
        };
        if let Some(existing) = self.popups.open.get_mut(depth) {
            // Someone may open it in every frame. If that started it over each time, it would
            // take the focus without ever being seen.
            let is_repeated = existing.open_frame + 1 == self.frame_count;
            if existing.id == id && (is_repeated || flags.contains(PopupFlags::NO_REOPEN)) {
                existing.open_frame = self.frame_count;
                return false;
            }
            self.close_popup_to_level(depth, true);
        }
        log!(
            self,
            POPUPS,
            "{} is opened, on level {depth}",
            shown_id(Some(id))
        );
        self.popups.open.push(popup);
        self.repaint.now();
        true
    }

    /// Where the mouse was when the current popup was opened, for example to add something there that
    /// was chosen in a context menu.
    pub fn popup_mouse_pos(&self) -> Option<Vec2> {
        let current = self.popups.depth.checked_sub(1)?;
        self.popups.open.get(current)?.mouse_pos
    }

    /// Whether a popup is open that would be shown here.
    pub fn is_popup_open(&self, name: &str) -> bool {
        self.popups.is_open_here(self.id(name))
    }

    /// Whether there is any open popup.
    pub fn is_any_popup_open(&self) -> bool {
        !self.popups.open.is_empty()
    }

    /// Closes all popups that `window` is not part of, since it has got the focus.
    ///
    /// Ported from `ClosePopupsOverWindow`.
    pub(crate) fn close_popups_over(&mut self, window: Option<WindowIdx>, restore_focus: bool) {
        let open = &self.popups.open;
        // Each popup is above the ones before it. A window opened by one of them keeps that one
        // and all below.
        let keep = window.map_or(0, |window| {
            let holds = |popup: &OpenPopup| {
                popup
                    .window
                    .is_some_and(|idx| self.windows.is_within(window, idx))
            };
            let highest = open.iter().rposition(holds).map_or(0, |at| at + 1);
            // What has not been shown yet has only been opened now.
            let new = open[highest..].iter();
            highest + new.take_while(|popup| popup.window.is_none()).count()
        });
        if keep < self.popups.open.len() {
            self.close_popup_to_level(keep, restore_focus);
        }
    }

    /// Ported from `ClosePopupToLevel`.
    pub(crate) fn close_popup_to_level(&mut self, remaining: usize, restore_focus: bool) {
        let Some(&lowest) = self.popups.open.get(remaining) else {
            return;
        };
        log!(
            self,
            POPUPS,
            "{} and all above it are closed, from level {remaining}",
            shown_id(Some(lowest.id))
        );
        self.popups.open.truncate(remaining);
        self.repaint.now();
        let Some(window) = lowest.window.filter(|_| restore_focus) else {
            return;
        };
        let state = &self.windows[window];
        let target = if state.role.is_menu() {
            state.opener
        } else {
            lowest.restore_focus
        };
        match target {
            Some(target) if !self.windows[target].was_active => {
                self.focus_topmost_window_under(Some(window));
            }
            Some(target) if self.nav.layer == NavLayer::Main => {
                self.focus_window_or_last_child(target);
            }
            target => self.focus_window_at(target),
        }
    }

    /// Closes the popup that is being added to. In a menu that is all menus up to the one in the
    /// menu bar.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// ui.popup("options").show(|ui| {
    ///     if ui.button("Close") {
    ///         ui.close_popup();
    ///     }
    /// });
    /// # }
    /// ```
    ///
    /// Ported from `CloseCurrentPopup`.
    pub fn close_popup(&mut self) {
        let Some(mut level) = self.popups.depth.checked_sub(1) else {
            return;
        };
        // It may have been closed in this frame already.
        let current = self.windows.innermost_popup();
        let Some(popup) = self.popups.open.get(level) else {
            return;
        };
        if popup.window != current {
            return;
        }
        while level > 0 {
            let role = |level: usize| {
                let window = self.popups.open[level].window;
                window.map(|idx| (self.windows[idx].role, self.windows[idx].flags))
            };
            let closes_parent = role(level).is_some_and(|(role, _)| role.is_menu())
                && role(level - 1).is_some_and(|(_, flags)| !flags.contains(WindowFlags::MENU_BAR));
            if !closes_parent {
                break;
            }
            level -= 1;
        }
        self.close_popup_to_level(level, true);
        // What was chosen often opens another window. Do not flash the mark in between.
        if let Some(focused) = self.windows.focused {
            self.windows[focused].nav.hide_cursor = true;
        }
    }

    /// Shows the window of a popup, if that is open. `window_id` is its ID, which several popups
    /// can share.
    ///
    /// Ported from `BeginPopupEx` and `EndPopup`.
    #[expect(clippy::too_many_arguments)]
    pub(crate) fn show_popup<R>(
        &mut self,
        id: Id,
        name: &str,
        window_id: Id,
        open: Option<&mut bool>,
        flags: WindowFlags,
        request: &WindowRequest<'_>,
        content: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        if !self.popups.is_open_here(id) {
            return None;
        }
        let request = WindowRequest {
            id: Some(window_id),
            popup_id: Some(id),
            ..*request
        };
        let level = self.popups.depth;
        let mut is_open = true;
        let has_close_button = open.is_some();
        let visible = self.begin_window(
            name,
            has_close_button.then_some(&mut is_open),
            flags,
            &request,
        );
        let result = (visible && is_open).then(|| content(self));
        self.nav_wrap(MoveFlags::LOOP_Y);
        self.end_window();
        if !is_open {
            if let Some(open) = open {
                *open = false;
            }
            self.close_popup_to_level(level, true);
        }
        result
    }

    /// A window for a moment, for example a list of options. It is only shown while it is
    /// [open](Self::open_popup).
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, fruit: &mut &'static str) {
    /// if ui.button("Choose") {
    ///     ui.open_popup("fruit");
    /// }
    /// ui.popup("fruit").show(|ui| {
    ///     for name in ["Apple", "Banana", "Cherry"] {
    ///         ui.selectable_value(name, fruit, name);
    ///     }
    /// });
    /// # }
    /// ```
    pub fn popup<'a>(&mut self, name: &'a str) -> Popup<'_, 'a> {
        let id = self.id(name);
        Popup {
            ui: self,
            id,
            title: None,
            open: None,
            flags: WindowFlags::empty(),
            request: WindowRequest::default(),
        }
    }

    /// A popup that has to be dealt with before anything else can be done: clicking elsewhere
    /// does not close it. The name is also its title.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, delete_all: impl FnOnce()) {
    /// if ui.button("Delete all") {
    ///     ui.open_popup("Delete all?");
    /// }
    /// ui.modal("Delete all?").auto_resize().show(|ui| {
    ///     ui.text("This cannot be undone.");
    ///     if ui.button("Delete") {
    ///         delete_all();
    ///         ui.close_popup();
    ///     }
    ///     ui.same_line();
    ///     if ui.button("Cancel") {
    ///         ui.close_popup();
    ///     }
    /// });
    /// # }
    /// ```
    ///
    /// Ported from `BeginPopupModal`.
    pub fn modal<'a>(&mut self, name: &'a str) -> Popup<'_, 'a> {
        let id = self.id(name);
        Popup {
            ui: self,
            id,
            title: Some(name),
            open: None,
            flags: WindowFlags::empty(),
            request: WindowRequest {
                role: Role::Modal,
                ..WindowRequest::default()
            },
        }
    }

    /// A popup for the last item, opened by a click on it with the right mouse button, or by the
    /// menu key.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, value: &mut f32) {
    /// ui.slider("Value", value, 0.0..=1.0);
    /// ui.item_context_menu(|ui| {
    ///     if ui.menu_item("Reset") {
    ///         *value = 0.5;
    ///     }
    /// });
    /// # }
    /// ```
    ///
    /// Items that only show something have no ID of their own. For them, open a
    /// [`popup`](Self::popup) with a name through
    /// [`open_on_item_click`](Popup::open_on_item_click).
    ///
    /// Ported from `BeginPopupContextItem`.
    pub fn item_context_menu<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> Option<R> {
        // Not `is_skipping`, after which the last item is not the title bar any more.
        if self.windows[self.current_window()].skip_items {
            return None;
        }
        debug_assert!(
            self.items.last.id.is_some(),
            "the last item has no ID; use `ui.popup(name).open_on_item_click(button)`"
        );
        let id = self.items.last.id?.child("##context");
        let popup = Popup {
            ui: self,
            id,
            title: None,
            open: None,
            flags: WindowFlags::empty(),
            request: WindowRequest::default(),
        };
        popup.open_on_item_click(MouseButton::Right).show(content)
    }

    /// A popup for the current window, opened by a click with the right mouse button on an empty
    /// place in it, or by the menu key.
    ///
    /// Ported from `BeginPopupContextWindow`.
    pub fn window_context_menu<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let over_item = self.items.hovered.is_some();
        self.popup("window_context")
            .open_on_window_click(MouseButton::Right, !over_item)
            .show(content)
    }

    /// A popup for what is behind all windows, opened by a click with the right mouse button.
    ///
    /// Ported from `BeginPopupContextVoid`.
    pub fn background_context_menu<R>(
        &mut self,
        content: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        let id = Id::new("##background_context");
        if self.input.is_mouse_released(MouseButton::Right)
            && self.input.button_allows(MouseButton::Right, Owner::None)
            && self.windows.hovered.is_none()
            && self.popups.top_modal(&self.windows).is_none()
        {
            self.open_popup_id(id, PopupFlags::empty());
        }
        let popup = Popup {
            ui: self,
            id,
            title: None,
            open: None,
            flags: WindowFlags::empty(),
            request: WindowRequest::default(),
        };
        popup.show(content)
    }

    /// Shows something next to the mouse, in front of everything else.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// ui.button("Delete");
    /// if ui.item().hovered() {
    ///     ui.tooltip(|ui| ui.text("Cannot be undone"));
    /// }
    /// # }
    /// ```
    ///
    /// Most of the time [`item_tooltip`](Self::item_tooltip) is what you want, which waits for a
    /// moment.
    pub fn tooltip<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> R {
        self.tooltip_with(false, content)
    }

    /// Ported from `BeginTooltipEx`.
    pub(crate) fn tooltip_with<R>(
        &mut self,
        replaces_previous: bool,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let is_dragging = self.drag_drop.is_in_source_or_target();
        // The content of a window cannot be taken back, so there is another one instead.
        if (replaces_previous || is_dragging)
            && let Some(previous) = self.popups.previous_tooltip
            && self.windows[previous].active
            && !self.windows.is_being_added_to(previous)
        {
            self.windows[previous].hide_for_this_frame();
            self.popups.tooltip_overrides += 1;
        }
        let name = if is_dragging {
            "##Tooltip_DragDrop"
        } else {
            "##Tooltip"
        };
        let mut request = WindowRequest {
            id: Some(Id::new(name).key(self.popups.tooltip_overrides)),
            role: Role::Tooltip,
            ..WindowRequest::default()
        };
        if is_dragging {
            // Exactly with the mouse, even over the edge of the screen.
            let offset = TOOLTIP_OFFSET * self.style.mouse_cursor_scale;
            let pos = self.input.last_mouse_pos() + offset;
            request.pos = Some((pos, Cond::Always, Vec2::ZERO));
            request.background_alpha = Some(self.style.colors[Col::PopupBg].a * 0.6);
        }
        let flags = WindowFlags::NO_INPUTS
            | WindowFlags::NO_TITLE_BAR
            | WindowFlags::NO_MOVE
            | WindowFlags::NO_RESIZE
            | WindowFlags::NO_SAVED_SETTINGS
            | WindowFlags::ALWAYS_AUTO_RESIZE;

        // It explains, even if what it belongs to is disabled.
        let previous = (self.items.flags, self.style.alpha);
        if self.items.flags.contains(ItemFlags::DISABLED) {
            self.items.flags -= ItemFlags::DISABLED;
            self.style.alpha = self.alpha_before_disabled;
        }
        self.begin_window(name, None, flags, &request);
        self.popups.previous_tooltip = Some(self.current_window());
        let result = content(self);
        self.end_window();
        (self.items.flags, self.style.alpha) = previous;
        result
    }

    /// What is shown next to the mouse while something is dragged.
    pub(crate) fn drag_preview<R>(
        &mut self,
        is_hidden: bool,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if !is_hidden {
            return self.tooltip(content);
        }
        // The content still has to be called, since it returns the payload.
        let request = WindowRequest {
            id: Some(Id::new("##Tooltip_Hidden")),
            role: Role::Tooltip,
            ..WindowRequest::default()
        };
        let flags = WindowFlags::NO_INPUTS
            | WindowFlags::NO_TITLE_BAR
            | WindowFlags::NO_SAVED_SETTINGS
            | WindowFlags::ALWAYS_AUTO_RESIZE;
        self.begin_window("##Tooltip_Hidden", None, flags, &request);
        let window = self.current_window();
        self.windows[window].hide_for_this_frame();
        let result = content(self);
        self.end_window();
        result
    }

    /// Explains the last item when the mouse has rested on it for a moment, or when the keyboard
    /// has moved there.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// ui.button("Delete");
    /// ui.item_tooltip("Cannot be undone");
    /// # }
    /// ```
    pub fn item_tooltip(&mut self, text: &str) {
        if self.item_hovered(HoveredFlags::FOR_TOOLTIP) {
            self.tooltip_with(true, |ui| ui.text(text));
        }
    }

    /// [`item_tooltip`](Self::item_tooltip) with any content.
    pub fn item_tooltip_with<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> Option<R> {
        self.item_hovered(HoveredFlags::FOR_TOOLTIP)
            .then(|| self.tooltip(content))
    }

    /// Whether the last item was clicked in a way that asks for its popup.
    pub(crate) fn wants_item_popup(&mut self, button: MouseButton) -> bool {
        let last = self.items.last;
        let owner = last.id.map_or(Owner::None, Owner::Id);
        if self.input.is_mouse_released(button)
            && self.input.button_allows(button, owner)
            && self.item_hovered(HoveredFlags::WHEN_BLOCKED_BY_POPUP)
        {
            return true;
        }
        last.id.is_some()
            && self.nav.context_menu_item == last.id
            && (self.items.focused == last.id
                || last.id == Some(self.windows[self.current_window()].move_id))
    }

    fn wants_window_popup(&mut self, button: MouseButton) -> bool {
        // Text has no ID, so that it does not count as an item under the mouse. Its popup comes
        // before that of the window all the same.
        let (depth, frame) = (self.popups.depth, self.frame_count);
        let opened = self.popups.open.get(depth);
        let is_taken = opened.is_some_and(|popup| popup.open_frame == frame);
        if !is_taken
            && self.input.is_mouse_released(button)
            && self.input.button_allows(button, Owner::None)
            && self.window_hovered(HoveredFlags::WHEN_BLOCKED_BY_POPUP)
        {
            return true;
        }
        let current = self.current_window();
        self.nav
            .context_menu_window
            .is_some_and(|window| self.windows.is_child_of(window, current))
            // An item has the first claim.
            && self.popups.open.len() == self.popups.depth
    }

    /// Draws what darkens everything behind a modal window, or behind the window chosen with
    /// Ctrl+Tab, and decides which window it goes behind.
    ///
    /// Ported from `RenderDimmedBackgrounds`.
    pub(crate) fn draw_dim_background(&mut self) {
        let modal = self.popups.top_visible_modal(&self.windows);
        let target = self
            .nav
            .windowing
            .shown_target
            .filter(|&idx| self.windows[idx].active);
        let (window, col) = match (modal, target) {
            (Some(modal), _) => {
                // Windows opened by the modal one belong in front, too.
                (self.windows.lowest_within(modal), Col::ModalWindowDimBg)
            }
            (None, Some(target)) => (target, Col::NavWindowingDimBg),
            (None, None) => return,
        };
        let color = self.color(col).multiply_alpha(self.dim_ratio);
        let root = self.windows[window].dock_root;
        let own = self.windows[root].viewport.unwrap_or(ViewportId::MAIN);
        for i in 0..self.viewports.len() {
            let viewport = self.viewports.at_mut(i);
            let (id, rect, owner) = (viewport.id, viewport.rect(), viewport.window);
            let list = if id == own {
                viewport.dim_behind = Some(root);
                &mut viewport.dim
            } else {
                // Everything in it is behind the window, except for what was opened by that.
                let stays = owner.is_some_and(|owner| match modal {
                    Some(modal) => self.windows.is_above(owner, modal),
                    None => self.windows[owner].flags.contains(WindowFlags::NO_INPUTS),
                });
                if stays {
                    continue;
                }
                &mut viewport.foreground
            };
            if !color.is_invisible() {
                let mut p = crate::draw::Painter::new(list, &mut self.shared);
                p.with_absolute_clip_rect(rect, |p| p.rect(rect).fill(color));
            }
        }
        let screen = self.viewports[own].rect();
        if root != window && self.windows[self.windows[window].root].dock.is_active {
            // The others that are docked in the same place are not behind it.
            let (outer, hole) = (self.windows[root].rect(), self.windows[window].rect());
            let front = self.windows.frontmost_child(root);
            let list = &mut self.windows[front].draw_list;
            let mut p = crate::draw::Painter::new(list, &mut self.shared);
            p.with_absolute_clip_rect(screen, |p| {
                crate::docking::fill_around(p, outer, hole, color);
            });
        }
        if modal.is_none() && self.nav.windowing.highlight > 0.0 {
            let color = self.color(Col::NavWindowingHighlight);
            let color = color.multiply_alpha(self.nav.windowing.highlight);
            let distance = self.font.line_height;
            let (rect, rounding) = (self.windows[window].rect(), self.windows[window].rounding);
            let mut around = rect.expand(Vec2::splat(distance));
            if around.width() >= screen.width() && around.height() >= screen.height() {
                around = rect.expand(Vec2::splat(-1.0));
            }
            let thickness = self.grid.length(3.0);
            let window = &mut self.windows[window];
            let mut p = crate::draw::Painter::new(&mut window.draw_list, &mut self.shared);
            p.with_absolute_clip_rect(screen, |p| {
                p.rect(around).rounding(rounding).stroke(color, thickness);
            });
        }
    }

    /// Fades the darkening in and out.
    pub(crate) fn update_dim_ratio(&mut self) {
        let is_wanted = self.popups.top_modal(&self.windows).is_some()
            || self.nav.windowing.target.is_some() && self.nav.windowing.highlight > 0.0;
        let before = self.dim_ratio;
        self.dim_ratio = if is_wanted {
            (before + self.animation_time * 6.0).min(1.0)
        } else {
            (before - self.animation_time * 10.0).max(0.0)
        };
        if self.dim_ratio != before || is_wanted && self.dim_ratio < 1.0 {
            self.repaint.now();
        }
    }

    /// Whether the mouse can reach the content of a window, or a popup is in the way.
    ///
    /// Ported from `IsWindowContentHoverable`.
    pub(crate) fn is_content_hoverable(&self, window: WindowIdx, flags: HoveredFlags) -> bool {
        // Nearly always.
        if self.popups.open.is_empty() {
            return true;
        }
        let Some(focused) = self.windows.focused_root() else {
            return true;
        };
        let state = &self.windows[focused];
        let root = self.windows[window].root;
        if !state.was_active || focused == root {
            return true;
        }
        let blocks = match state.role {
            Role::Modal => true,
            role => role.is_popup() && !flags.contains(HoveredFlags::WHEN_BLOCKED_BY_POPUP),
        };
        !blocks || self.windows.is_within(root, focused)
    }

    /// The right mouse button closes popups, but does not move the focus to what is clicked.
    pub(crate) fn close_popups_by_right_click(&mut self) {
        if self.popups.open.is_empty()
            || self.items.hovered.is_some()
            || !self.input.is_mouse_clicked(MouseButton::Right)
            || !self.input.button_allows(MouseButton::Right, Owner::None)
        {
            return;
        }
        let modal = self.popups.top_modal(&self.windows);
        let hovered = self.windows.hovered;
        let is_above =
            |hovered: WindowIdx| modal.is_none_or(|modal| self.windows.is_above(hovered, modal));
        let keep = hovered.filter(|&hovered| is_above(hovered)).or(modal);
        self.close_popups_over(keep, true);
    }
}

/// A popup or a modal window about to be shown. See [`Ui::popup`] and [`Ui::modal`].
#[must_use = "a popup is not shown until `show` is called"]
pub struct Popup<'u, 'a> {
    ui: &'u mut Ui,
    id: Id,
    /// Modal windows have one.
    title: Option<&'a str>,
    open: Option<&'a mut bool>,
    flags: WindowFlags,
    request: WindowRequest<'a>,
}

impl std::fmt::Debug for Popup<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popup")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("open", &self.open)
            .field("flags", &self.flags)
            .finish_non_exhaustive()
    }
}

impl<'a> Popup<'_, 'a> {
    /// Opens it when the last item is clicked with this button, or when the menu key is pressed
    /// while that has the focus.
    pub fn open_on_item_click(self, button: MouseButton) -> Self {
        if self.ui.wants_item_popup(button) {
            self.ui.open_popup_id(self.id, PopupFlags::empty());
        }
        self
    }

    /// Opens it when the current window is clicked with this button. If not `enabled`, that does
    /// nothing.
    fn open_on_window_click(self, button: MouseButton, enabled: bool) -> Self {
        if enabled && self.ui.wants_window_popup(button) {
            self.ui.open_popup_id(self.id, PopupFlags::empty());
        }
        self
    }

    /// Ties the popup to a variable: setting that to true opens the popup, setting it to false
    /// closes it, and it becomes false when the user closes the popup. A modal window also gets a
    /// button for that.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        let is_open = self.ui.popups.is_open_here(self.id);
        if *open && !is_open {
            self.ui.open_popup_id(self.id, PopupFlags::empty());
        } else if !*open && is_open {
            let level = self.ui.popups.depth;
            self.ui.close_popup_to_level(level, true);
        }
        self.open = Some(open);
        self
    }

    /// Puts it here each time it is opened, instead of next to the mouse.
    pub fn pos(mut self, pos: impl Into<Vec2>) -> Self {
        let pivot = self.request.pos.map_or(Vec2::ZERO, |(_, _, pivot)| pivot);
        self.request.pos = Some((pos.into(), Cond::Appearing, pivot));
        self
    }

    /// Which point of the popup the position is about. See
    /// [`Window::pivot`](crate::Window::pivot).
    pub fn pivot(mut self, pivot: impl Into<Vec2>) -> Self {
        let pos = self.request.pos.map_or(Vec2::ZERO, |(pos, _, _)| pos);
        self.request.pos = Some((pos, Cond::Appearing, pivot.into()));
        self
    }

    /// How large it is each time it is opened. 0 fits the content, for each axis, which is also
    /// what happens without this.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.request.size = Some((size.into(), Cond::Appearing));
        self
    }

    /// Never smaller than `min` or larger than `max`. Use `f32::INFINITY` for no limit.
    pub fn size_limits(mut self, min: impl Into<Vec2>, max: impl Into<Vec2>) -> Self {
        self.request.limits = Some(Rect::new(min, max));
        self
    }

    /// Keep it as large as its content, and do not let the user change that. Popups that are not
    /// modal always do.
    pub fn auto_resize(self) -> Self {
        self.flags(WindowFlags::ALWAYS_AUTO_RESIZE)
    }

    /// Leaves space for a menu bar, which [`Ui::menu_bar`] fills.
    pub fn menu_bar(self) -> Self {
        self.flags(WindowFlags::MENU_BAR)
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: WindowFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Shows it with what `content` adds to it, if it is open. Returns the result of `content`.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let Self {
            ui,
            id,
            title,
            mut open,
            mut flags,
            mut request,
        } = self;
        let name = title.unwrap_or("##Popup");
        let window_id = if title.is_some() {
            if request.pos.is_none() {
                let center = ui.viewport_rect().center();
                request.pos = Some((center, Cond::FirstUseEver, Vec2::splat(0.5)));
            }
            flags |= WindowFlags::NO_COLLAPSE;
            Id::new(name)
        } else {
            flags |= WindowFlags::ALWAYS_AUTO_RESIZE
                | WindowFlags::NO_TITLE_BAR
                | WindowFlags::NO_SAVED_SETTINGS;
            request.role = Role::Popup;
            // Not one for all, so that one can be closed in the frame in which another is opened.
            Id::new(name).key(id)
        };
        let button = title.and(open.as_deref_mut());
        let result = ui.show_popup(id, name, window_id, button, flags, &request, content);
        if let Some(open) = open {
            *open = ui.popups.is_open_here(id);
        }
        result
    }
}

impl crate::window::WindowState {
    /// Takes back a window that was begun in this frame.
    fn hide_for_this_frame(&mut self) {
        self.hidden = true;
        self.skip_items = true;
        self.hide_without_items(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        min: Vec2::ZERO,
        max: vec2(800.0, 600.0),
    };

    fn place(
        at: [f32; 2],
        size: [f32; 2],
        avoid: Rect,
        placement: PopupPlacement,
    ) -> (Vec2, Option<Dir>) {
        let mut side = None;
        let pos = find_popup_pos(at.into(), size.into(), &mut side, SCREEN, avoid, placement);
        (pos, side)
    }

    #[test]
    fn combo_boxes_open_below_if_there_is_room() {
        let box_at = |y: f32| Rect::from_min_size([100.0, y], [150.0, 20.0]);
        let combo = PopupPlacement::Combo;
        let (pos, side) = place([100.0, 70.0], [150.0, 200.0], box_at(50.0), combo);
        assert_eq!((pos, side), (vec2(100.0, 70.0), Some(Dir::Down)));
        let (pos, side) = place([100.0, 570.0], [150.0, 200.0], box_at(550.0), combo);
        assert_eq!((pos, side), (vec2(100.0, 350.0), Some(Dir::Right)));
    }

    #[test]
    fn tooltips_do_not_cover_the_mouse() {
        for at in [[10.0, 10.0], [790.0, 10.0], [790.0, 590.0], [400.0, 590.0]] {
            let mouse = Vec2::from(at);
            let avoid = Rect::new(mouse - vec2(16.0, 8.0), mouse + vec2(24.0, 24.0));
            let size = [200.0, 50.0];
            let (pos, _) = place(at, size, avoid, PopupPlacement::Tooltip);
            let rect = Rect::from_min_size(pos, size);
            assert!(!rect.overlaps(avoid), "{at:?} {rect:?}");
            assert!(SCREEN.contains_rect(rect), "{at:?} {rect:?}");
        }
    }

    #[test]
    fn what_fits_nowhere_stays_on_the_screen() {
        let avoid = Rect::from_min_size([400.0, 300.0], [1.0, 1.0]);
        let (pos, side) = place(
            [400.0, 300.0],
            [700.0, 500.0],
            avoid,
            PopupPlacement::Default,
        );
        assert_eq!((pos, side), (vec2(100.0, 100.0), None));
    }

    #[test]
    fn a_popup_stays_on_the_side_it_was_put() {
        let mut side = Some(Dir::Left);
        let avoid = Rect::from_min_size([400.0, 300.0], [10.0, 10.0]);
        let (at, size) = (vec2(400.0, 300.0), vec2(100.0, 100.0));
        let default = PopupPlacement::Default;
        let pos = find_popup_pos(at, size, &mut side, SCREEN, avoid, default);
        assert_eq!((pos, side), (vec2(300.0, 300.0), Some(Dir::Left)));
    }
}
