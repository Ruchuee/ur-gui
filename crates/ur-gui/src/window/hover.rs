//! What the mouse does to windows as a whole: hovering, focusing and moving them.
//!
//! Ported from `imgui.cpp`: `UpdateHoveredWindowAndCaptureFlags`, `FindHoveredWindowEx` and
//! `UpdateMouseMovingWindow*`.

use super::{WindowFlags, WindowIdx};
use crate::Ui;
use crate::id::Id;
use crate::input::{MouseButton, Owner};
use crate::math::Vec2;
use crate::nav::MoveFlags;
use crate::viewport::ViewportId;

impl Ui {
    pub(crate) fn update_hovered_window(&mut self) {
        let (mouse, below) = (self.viewports.mouse, self.viewports.under_mouse);
        // The one being moved, even if it could not keep up with the mouse.
        let moving = self.windows.moving;
        let mut hovered = moving.or_else(|| self.find_hovered_window(None, mouse));
        let mut under = match moving {
            Some(moving) => self.find_hovered_window(Some(self.windows[moving].dock_root), below),
            None => hovered,
        };
        self.mouse_available = self.input.update_click_ownership(hovered.is_some());
        // A button that was pressed outside of all windows is none of our business, wherever
        // the mouse goes.
        if !self.mouse_available {
            hovered = None;
            under = None;
        }
        self.windows.hovered = hovered;
        self.windows.hovered_under_moving = under;
        if hovered.is_none() {
            self.items.stationary_window = None;
        } else if self.input.stationary_time() >= self.style.hover_stationary_delay {
            self.items.stationary_window = hovered;
        }
    }

    /// The frontmost window under the mouse in `viewport` that is not part of `except`.
    fn find_hovered_window(
        &self,
        except: Option<WindowIdx>,
        viewport: ViewportId,
    ) -> Option<WindowIdx> {
        let mouse = self.input.mouse_pos()?;
        let regular = self.style.touch_extra_padding;
        let resizable = Vec2::splat(self.border_hover_padding());
        self.windows
            .display_order
            .iter()
            .rev()
            .copied()
            .find(|&idx| {
                let window = &self.windows[idx];
                let cannot_resize = WindowFlags::NO_RESIZE | WindowFlags::ALWAYS_AUTO_RESIZE;
                let padding = if window.flags.intersects(cannot_resize) {
                    regular
                } else {
                    resizable
                };
                window.was_active
                    && !window.hidden
                    && window.viewport == Some(viewport)
                    && !window.flags.contains(WindowFlags::NO_MOUSE_INPUTS)
                    && !window.outer_clipped.is_inverted()
                    && window.outer_clipped.expand(padding).contains(mouse)
                    && !window.hole.is_some_and(|hole| hole.contains(mouse))
                    && except != Some(window.dock_root)
            })
    }

    /// Clicking makes the window active even if it cannot be moved. Otherwise other windows
    /// would react when the mouse is dragged over them.
    pub(crate) fn start_moving_window(&mut self, idx: WindowIdx, can_move: bool) {
        self.focus_window_unless_below_modal(Some(idx));
        let window = &self.windows[idx];
        let root = window.dock_root;
        let mut flags = window.flags | self.windows[root].flags;
        if let Some(visible) = self.visible_in_dock_host(idx) {
            flags |= self.windows[visible].flags;
        }
        self.set_active_id_in(self.windows[idx].move_id, idx);
        self.hide_nav_cursor();
        let clicked = self.input.mouse_clicked_pos(MouseButton::Left);
        self.items.active_click_offset = clicked.unwrap_or_default() - self.windows[root].pos;
        self.items.active_survives_focus_loss = true;
        self.items.active_uses_keyboard = true;
        if can_move && !flags.contains(WindowFlags::NO_MOVE) {
            self.windows.moving = Some(idx);
        }
    }

    /// Moves the window along with the mouse, before anything is laid out.
    pub(crate) fn update_moving_window_begin_frame(&mut self) {
        if let Some(moving) = self.windows.moving {
            if let Some(id) = self.items.active {
                self.items.keep_alive(id);
            }
            let root = self.windows[moving].dock_root;
            let is_held = self.input.is_mouse_down(MouseButton::Left);
            if is_held && self.windows[root].was_active {
                if let Some(mouse) = self.input.mouse_pos() {
                    let before = self.windows[root].pos;
                    self.set_window_pos(root, mouse - self.items.active_click_offset);
                    if self.windows[root].pos != before {
                        self.mark_window_changed(root);
                        self.follow_moved_window(root);
                    }
                }
                self.focus_window_at(Some(moving));
            } else {
                self.windows.moving = None;
                self.clear_active_id();
                if self.viewports.is_on && self.windows[root].was_active {
                    self.merge_into_main_viewport(root);
                }
            }
        } else if let Some(window) = self.items.active_window
            && self.items.active == Some(self.windows[window].move_id)
        {
            self.items.keep_alive(self.windows[window].move_id);
            if !self.input.is_mouse_down(MouseButton::Left) {
                self.clear_active_id();
            }
        }
    }

    /// Clicks that no widget has reacted to are for the window: they give it the focus, and may
    /// start moving it.
    pub(crate) fn update_moving_window_end_frame(&mut self) {
        let items = &self.items;
        if items.active.is_some() || items.hovered.is_some() && !items.hovered_is_disabled {
            return;
        }
        if !self.input.is_mouse_clicked(MouseButton::Left)
            || !self.input.button_allows(MouseButton::Left, Owner::None)
        {
            return;
        }
        // Clicking on a popup that has just been closed would close those around it as well.
        if let Some(hovered) = self.windows.hovered {
            let root = &self.windows[self.windows[hovered].root];
            let is_closed = root
                .popup_id
                .is_some_and(|id| root.role.is_popup() && !self.popups.is_open(id));
            if is_closed {
                return;
            }
        }
        // The application has just given the focus to something.
        if self.nav.move_submitted && self.nav.move_flags.contains(MoveFlags::FROM_APPLICATION) {
            return;
        }
        // The click may be what made a window appear, which should keep the focus.
        if self
            .windows
            .focused
            .is_some_and(|idx| self.windows[idx].appearing)
        {
            return;
        }
        let Some(hovered) = self.windows.hovered else {
            self.focus_window_unless_below_modal(None);
            return;
        };
        let root = self.windows[hovered].root;
        let clicked = self.input.mouse_clicked_pos(MouseButton::Left);
        let on_title_bar =
            clicked.is_some_and(|pos| self.windows[root].title_bar_rect().contains(pos));
        let on_disabled = self.items.hovered_is_disabled;
        // Behind a popup, a click only closes that.
        let can_move = !on_disabled && (on_title_bar || !self.moves_by_title_bar(root));
        let disabled = self.items.hovered.filter(|_| on_disabled);
        self.start_moving_window(hovered, can_move);
        self.items.active_disabled = disabled;
    }

    /// Lets a button in the title bar go when the mouse is dragged, to move the window by it. With
    /// `node`, it is that of a dock node.
    pub(crate) fn move_window_by_button(&mut self, idx: WindowIdx, node: Option<Id>) {
        if self.items.active.is_some()
            && self.items.active == self.items.last.id
            && self.input.is_mouse_dragging(MouseButton::Left)
        {
            self.start_moving_window_or_node(idx, node, true);
        }
    }
}
