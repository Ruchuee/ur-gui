//! Ctrl+Tab, which chooses a window, and Alt, which goes to the menu bar and back.
//!
//! Ported from `NavUpdateWindowing` and `NavUpdateWindowingOverlay`.

use super::NavLayer;
use crate::Ui;
use crate::id::{Id, visible_label};
use crate::input::{Key, Modifiers, Owner};
use crate::math::{Vec2, vec2};
use crate::style::StyleVar;
use crate::viewport::ViewportId;
use crate::widgets::Selectable;
use crate::window::{Role, WindowFlags, WindowIdx};

/// The target is only highlighted after this time, so that nothing flashes when Ctrl+Tab is
/// pressed quickly.
const HIGHLIGHT_DELAY: f32 = 0.20;
/// The list of windows appears after this time.
const LIST_DELAY: f32 = 0.15;
const LIST_NAME: &str = "##NavWindowingOverlay";
/// In logical pixels per second.
const MOVE_SPEED: f32 = 800.0;

#[derive(Debug, Default)]
pub(crate) struct Windowing {
    /// The window that will get the focus when Ctrl is released.
    pub target: Option<WindowIdx>,
    /// The same, but it stays while the highlight fades out.
    pub shown_target: Option<WindowIdx>,
    timer: f32,
    pub highlight: f32,
    /// Alt is held and nothing else has happened since it was pressed.
    toggle_key: Option<Key>,
    /// How far the target was moved, but not by a whole pixel yet.
    moved: Vec2,
}

impl Ui {
    /// Whether Ctrl+Tab leads to the window.
    fn is_nav_focusable(&self, idx: WindowIdx) -> bool {
        let window = &self.windows[idx];
        window.was_active && window.root == idx && !window.flags.contains(WindowFlags::NO_NAV_FOCUS)
    }

    /// The next window that can be chosen, from the one focused last to the first.
    fn find_nav_focusable(&self, from: Option<WindowIdx>, forward: bool) -> Option<WindowIdx> {
        let order = &self.windows.focus_order;
        let count = order.len();
        let start = from.and_then(|idx| order.iter().position(|other| *other == idx));
        (1..=count)
            .map(|step| {
                let at = match (start, forward) {
                    (Some(start), true) => (start + count - step) % count,
                    (Some(start), false) => (start + step) % count,
                    (None, _) => count - step,
                };
                order[at]
            })
            .find(|&idx| Some(idx) != from && self.is_nav_focusable(idx))
    }

    pub(super) fn nav_update_windowing(&mut self) {
        if self.popups.top_modal(&self.windows).is_some() {
            self.nav.windowing.target = None;
        }
        self.fade_windowing_highlight();

        let mut apply = None;
        self.choose_window(&mut apply);
        let toggles_layer = self.update_layer_toggle();
        self.move_windowing_target();
        if let Some(target) = apply {
            self.apply_windowing(target);
        }
        if toggles_layer && self.windows.focused.is_some() {
            self.toggle_nav_layer();
        }
    }

    fn fade_windowing_highlight(&mut self) {
        let windowing = &mut self.nav.windowing;
        if windowing.target.is_some() || windowing.shown_target.is_none() {
            return;
        }
        windowing.highlight = (windowing.highlight - self.animation_time * 10.0).max(0.0);
        if windowing.highlight <= 0.0 && self.dim_ratio <= 0.0 {
            windowing.shown_target = None;
        } else {
            self.repaint.now();
        }
    }

    /// Ctrl+Tab and Ctrl+Shift+Tab.
    fn choose_window(&mut self, apply: &mut Option<WindowIdx>) {
        let modifiers = self.input.modifiers();
        let owner = Id::new("##NavUpdateWindowing");
        let holds_ctrl = modifiers.contains(Modifiers::CTRL);
        let pressed = holds_ctrl
            && !modifiers.intersects(Modifiers::ALT | Modifiers::SUPER)
            && self.config.keyboard_navigation
            && self.input.is_key_pressed_or_repeated(Key::Tab)
            && self.input.key_allows(Key::Tab, Owner::Id(owner))
            && self.popups.top_modal(&self.windows).is_none();
        let forward = !modifiers.contains(Modifiers::SHIFT);

        let mut just_started_without_focus = false;
        if pressed && self.nav.windowing.target.is_none() {
            let focused = self.windows.focused_root();
            let start = focused
                .filter(|&idx| self.is_nav_focusable(idx))
                .or_else(|| self.find_nav_focusable(None, true));
            if let Some(start) = start {
                just_started_without_focus = focused.is_none();
                let windowing = &mut self.nav.windowing;
                windowing.target = Some(start);
                windowing.shown_target = Some(start);
                windowing.timer = 0.0;
                windowing.highlight = 0.0;
                windowing.moved = Vec2::ZERO;
            }
        }
        if pressed {
            self.input.set_key_owner(Key::Tab, owner);
        }
        let Some(target) = self.nav.windowing.target else {
            return;
        };

        let windowing = &mut self.nav.windowing;
        windowing.timer += self.animation_time;
        let highlight = ((windowing.timer - HIGHLIGHT_DELAY) / 0.05).clamp(0.0, 1.0);
        windowing.highlight = windowing.highlight.max(highlight);
        if windowing.highlight < 1.0 {
            self.repaint.now();
        }
        if pressed && !just_started_without_focus {
            if self.windows[target].role != Role::Modal
                && let Some(next) = self.find_nav_focusable(Some(target), forward)
            {
                let windowing = &mut self.nav.windowing;
                windowing.target = Some(next);
                windowing.shown_target = Some(next);
                windowing.moved = Vec2::ZERO;
            }
            self.nav.windowing.toggle_key = None;
        } else if !holds_ctrl {
            *apply = self.nav.windowing.target;
        }
    }

    /// Returns whether Alt was pressed and released with nothing in between.
    fn update_layer_toggle(&mut self) -> bool {
        let started = [Key::LeftAlt, Key::RightAlt]
            .into_iter()
            .find(|&key| self.nav_key_pressed(key, false));
        if started.is_some() && self.nav_is_active() {
            self.nav.windowing.toggle_key = started;
        }
        let Some(key) = self.nav.windowing.toggle_key else {
            return false;
        };
        let others = Modifiers::CTRL | Modifiers::SHIFT | Modifiers::SUPER;
        // Alt with another key is a shortcut, or types a character. Alt+Tab goes to another
        // application, and all that is seen of it is that the keyboard is gone.
        let is_interrupted = !self.input.text().is_empty()
            || self.input.modifiers().intersects(others)
            || started.is_none() && self.input.is_any_key_pressed()
            || !self.input.has_focus()
            || !self.input.key_allows(key, Owner::None)
            || self.input.is_any_mouse_down();
        if is_interrupted {
            self.nav.windowing.toggle_key = None;
            return false;
        }
        if self.input.is_key_down(key) {
            return false;
        }
        self.nav.windowing.toggle_key = None;
        self.items.active.is_none() || self.items.active_allows_overlap
    }

    /// The arrow keys move the window that is being chosen.
    fn move_windowing_target(&mut self) {
        let Some(target) = self.nav.windowing.target else {
            return;
        };
        let moved = self.windows[target].dock_root;
        let flags = self.windows[target].flags | self.windows[moved].flags;
        if flags.contains(WindowFlags::NO_MOVE) || self.input.modifiers().contains(Modifiers::SHIFT)
        {
            return;
        }
        let held = |key| f32::from(u8::from(self.input.is_key_down(key)));
        let direction = vec2(
            held(Key::RightArrow) - held(Key::LeftArrow),
            held(Key::DownArrow) - held(Key::UpArrow),
        );
        if direction == Vec2::ZERO {
            return;
        }
        self.repaint.now();
        self.nav.overrides_mouse = true;
        let distance = self.nav.windowing.moved + direction * MOVE_SPEED * self.animation_time;
        let whole = self.grid.round(distance);
        self.nav.windowing.moved = distance - whole;
        if whole != Vec2::ZERO {
            let pos = self.windows[moved].pos + whole;
            self.set_window_pos(moved, pos);
            self.follow_moved_window(moved);
            self.mark_window_changed(moved);
        }
    }

    /// Ported from `NavUpdateWindowingApplyFocus`.
    fn apply_windowing(&mut self, target: WindowIdx) {
        self.nav.windowing.target = None;
        if self.windows.focused_root() == Some(target) {
            return;
        }
        let focused = self.windows.focused;
        let previous = focused.and_then(|idx| self.windows[idx].viewport);
        let viewport = self.windows[target].viewport;
        if viewport != previous.or(Some(ViewportId::MAIN)) {
            self.viewports.wants_focus = viewport;
        }
        self.clear_active_id();
        self.nav_show_cursor();
        self.close_popups_over(Some(target), false);
        self.focus_window_or_last_child(target);
        let Some(focused) = self.windows.focused else {
            return;
        };
        if self.windows[focused].nav.last_ids[0].is_none() {
            self.nav_init_window(focused, false);
        }
        // For example the main menu bar, which has nothing else.
        if self.windows[focused].nav.next_layers == 1 << NavLayer::Menu as u8 {
            self.nav.layer = NavLayer::Menu;
        }
    }

    /// Goes to the menu bar of the focused window or of a parent, or back.
    fn toggle_nav_layer(&mut self) {
        let Some(focused) = self.windows.focused else {
            return;
        };
        self.clear_active_id();
        let has_menu = |windows: &crate::window::Windows, idx: WindowIdx| {
            windows[idx].nav.layers & (1 << NavLayer::Menu as u8) != 0
        };
        let mut window = focused;
        while let Some(parent) = self.windows[window].parent
            && self.windows[window].is_inside_parent()
            && !has_menu(&self.windows, window)
        {
            window = parent;
        }
        if window != focused {
            self.focus_window_at(Some(window));
            self.windows[window].last_focused_child = Some(focused);
        }
        let layer = if has_menu(&self.windows, window) && self.nav.layer == NavLayer::Main {
            NavLayer::Menu
        } else {
            NavLayer::Main
        };
        if layer != self.nav.layer {
            if layer == NavLayer::Menu && !self.windows[window].dock.is_host {
                // Always starts with the first menu. With tabs, it is that of the window.
                self.windows[window].nav.last_ids[layer as usize] = None;
            }
            self.nav_restore_layer(layer);
            self.nav_show_cursor();
        }
    }

    /// While a window is being chosen, that one is shown as it will be then, and the list is on
    /// top of it.
    pub(crate) fn nav_windows_in_front(&self) -> [Option<WindowIdx>; 2] {
        let Some(target) = self.nav.windowing.target else {
            return [None; 2];
        };
        let stays = WindowFlags::NO_BRING_TO_FRONT_ON_FOCUS;
        let root = self.windows[target].dock_root;
        let flags = self.windows[target].flags | self.windows[root].flags;
        [
            (!flags.contains(stays)).then_some(root),
            self.windows.find(Id::new(LIST_NAME)),
        ]
    }

    /// The list of windows, while Ctrl is held.
    pub(crate) fn show_windowing_list(&mut self) {
        let Some(target) = self.nav.windowing.target else {
            return;
        };
        if self.nav.windowing.timer < LIST_DELAY {
            return;
        }
        let (size, padding) = (self.display_size, self.style.window_padding);
        self.with_style(StyleVar::WindowPadding(padding * 2.0), |ui| {
            ui.window(LIST_NAME)
                .size_limits(size * 0.2, Vec2::splat(f32::INFINITY))
                .pos(size * 0.5)
                .pivot([0.5, 0.5])
                .flags(
                    WindowFlags::NO_TITLE_BAR
                        | WindowFlags::NO_FOCUS_ON_APPEARING
                        | WindowFlags::NO_RESIZE
                        | WindowFlags::NO_MOVE
                        | WindowFlags::NO_INPUTS
                        | WindowFlags::ALWAYS_AUTO_RESIZE
                        | WindowFlags::NO_SAVED_SETTINGS,
                )
                .show(|ui| {
                    for i in (0..ui.windows.focus_order.len()).rev() {
                        let idx = ui.windows.focus_order[i];
                        if !ui.is_nav_focusable(idx) {
                            continue;
                        }
                        // The name is needed while the list is changed, and put back after that.
                        let name = std::mem::take(&mut ui.windows[idx].name);
                        let messages = std::mem::take(&mut ui.config.messages);
                        let label = if !visible_label(&name).is_empty() {
                            &name
                        } else if ui.windows[idx].role.is_popup() {
                            messages.popup.as_ref()
                        } else if ui.windows[idx].flags.contains(WindowFlags::MENU_BAR) {
                            messages.main_menu_bar.as_ref()
                        } else {
                            messages.untitled_window.as_ref()
                        };
                        ui.with_id(i, |ui| {
                            Selectable::new(label).selected(idx == target).show(ui)
                        });
                        ui.config.messages = messages;
                        ui.windows[idx].name = name;
                    }
                });
        });
    }
}
