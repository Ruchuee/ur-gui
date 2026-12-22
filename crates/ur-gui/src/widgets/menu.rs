use std::fmt::Write;

use crate::Ui;
use crate::id::{Id, visible_label};
use crate::input::{KeyChord, MouseButton};
use crate::item::ItemStatus;
use crate::math::{Dir, Rect, Vec2, vec2};
use crate::nav::{MoveFlags, NavLayer};
use crate::popup::PopupFlags;
use crate::style::{Col, StyleVar};
use crate::viewport::ViewportId;
use crate::widgets::selectable::SelectableFlags;
use crate::widgets::{ButtonFlags, Selectable};
use crate::window::{Cond, Role, WindowFlags, WindowIdx, WindowRequest};

/// The columns that the entries of a menu share: icon, label, shortcut and mark. How wide they
/// have to be is known from the last frame.
///
/// Ported from `ImGuiMenuColumns`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MenuColumns {
    widths: [f32; 4],
    /// Where each column starts.
    offsets: [f32; 4],
    total: f32,
    next_total: f32,
    spacing: f32,
}

impl MenuColumns {
    pub fn update(&mut self, spacing: f32, appearing: bool) {
        if appearing {
            self.widths = [0.0; 4];
        }
        self.spacing = spacing;
        self.next_total = 0.0;
        let mut offset = 0.0;
        for i in 0..4 {
            if offset > 0.0 && self.widths[i] > 0.0 {
                offset += spacing;
            }
            self.offsets[i] = offset;
            offset += self.widths[i];
        }
        self.total = offset;
        self.widths = [0.0; 4];
    }

    /// Takes note of the widths of an entry. Returns how wide all entries are.
    fn declare(&mut self, widths: [f32; 4]) -> f32 {
        let mut total = 0.0;
        for (width, new) in self.widths.iter_mut().zip(widths) {
            *width = width.max(new);
            if total > 0.0 && *width > 0.0 {
                total += self.spacing;
            }
            total += *width;
        }
        self.next_total = total;
        self.total.max(self.next_total)
    }
}

/// Lets the mouse button go when it is dragged away from an entry, so that one can press it on a
/// menu, move to an entry and release it there.
fn release_when_dragged(ui: &mut Ui, id: Id) {
    if ui.items.active == Some(id)
        && ui.items.hovered != Some(id)
        && !ui.items.active_by_keyboard
        && ui.input.is_mouse_dragging(MouseButton::Left)
    {
        ui.clear_active_id();
        ui.input.clear_button_owner(MouseButton::Left);
    }
}

/// An entry of a menu. See [`Ui::menu_item`].
#[must_use = "an entry is not shown until `show` is called"]
#[derive(Clone, Copy, Debug)]
pub struct MenuItem<'a> {
    label: &'a str,
    icon: &'a str,
    shortcut: Option<KeyChord>,
    shortcut_text: &'a str,
    selected: bool,
    enabled: bool,
    keep_open: bool,
    /// It stays in use when the mouse leaves it, to be moved somewhere else. Then it is not
    /// chosen.
    pub(crate) is_draggable: bool,
}

impl<'a> MenuItem<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: "",
            shortcut: None,
            shortcut_text: "",
            selected: false,
            enabled: true,
            keep_open: false,
            is_draggable: false,
        }
    }

    /// Text in front of the label, usually a character from an icon font.
    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = icon;
        self
    }

    /// Shows the shortcut next to the label. The menu does not react to it, since it is not there
    /// most of the time: use [`Ui::shortcut`] for that.
    pub fn shortcut(mut self, chord: impl Into<KeyChord>) -> Self {
        self.shortcut = Some(chord.into());
        self
    }

    /// Shows any text in place of a shortcut.
    pub fn shortcut_text(mut self, text: &'a str) -> Self {
        self.shortcut_text = text;
        self
    }

    /// Whether there is a check mark.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Leave the menu open when this entry is chosen.
    pub fn keep_open(mut self) -> Self {
        self.keep_open = true;
        self
    }

    /// Returns whether it was chosen.
    ///
    /// Ported from `MenuItemEx`.
    pub fn show(self, ui: &mut Ui) -> bool {
        if ui.is_skipping() {
            return false;
        }
        let id = ui.id(self.label);
        let label = visible_label(self.label);
        let mut buffer = std::mem::take(&mut ui.shortcut_text);
        buffer.clear();
        if let Some(chord) = self.shortcut {
            // Writing to a string does not fail.
            let _ = write!(buffer, "{chord}");
        } else {
            buffer.push_str(self.shortcut_text);
        }
        let mut entry = Selectable::new("");
        entry.behavior = ButtonFlags::ON_RELEASE;
        let mut was_moved = false;
        if !self.is_draggable {
            entry.behavior |= ButtonFlags::SHARE_MOUSE_BUTTON;
        } else if ui.items.active == Some(id.child("")) {
            entry = entry.flags(SelectableFlags::HIGHLIGHT);
            was_moved = ui.items.active_was_edited;
        }
        entry.focus_on_hover = true;
        entry.ignores_popups = ui.is_in_open_menu_set();
        if self.keep_open {
            entry = entry.flags(SelectableFlags::KEEP_POPUPS_OPEN);
        }
        let pressed = ui.disabled(!self.enabled, |ui| {
            ui.with_raw_id(id, |ui| {
                ui.menu_entry(entry, label, self.icon, &buffer, self.selected, None)
            })
        });
        ui.shortcut_text = buffer;
        if let Some(id) = ui.items.last.id
            && !self.is_draggable
        {
            release_when_dragged(ui, id);
        }
        pressed && !was_moved
    }
}

/// A menu that opens next to its entry. See [`Ui::menu`].
#[must_use = "a menu is not shown until `show` is called"]
#[derive(Debug)]
pub struct Menu<'u, 'a> {
    ui: &'u mut Ui,
    label: &'a str,
    icon: &'a str,
    enabled: bool,
}

impl Ui {
    /// The menu bar of the current window, below the title bar. The window needs
    /// [`menu_bar`](crate::Window::menu_bar), which leaves the space for it.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// ui.window("Editor").menu_bar().show(|ui| {
    ///     ui.menu_bar(|ui| {
    ///         ui.menu("File").show(|ui| {
    ///             if ui.menu_item("New") { /* ... */ }
    ///             if ui.menu_item("Open") { /* ... */ }
    ///         });
    ///     });
    /// });
    /// # }
    /// ```
    ///
    /// Ported from `BeginMenuBar` and `EndMenuBar`.
    pub fn menu_bar<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> Option<R> {
        if self.is_skipping() {
            return None;
        }
        let current = self.current_window();
        let window = &self.windows[current];
        debug_assert!(
            window.flags.contains(WindowFlags::MENU_BAR),
            "the window \"{}\" has no menu bar; add `.menu_bar()` to it",
            window.name
        );
        if !window.flags.contains(WindowFlags::MENU_BAR) || window.layout.in_menu_bar {
            return None;
        }
        let bar = window.menu_bar_rect();
        let half_border = self.grid.round1(window.border_size * 0.5);
        // Text in the rounded corner would look wrong.
        let right = bar.max.x - window.rounding.max(half_border);
        let clip = Rect::new(bar.min, [right.max(bar.min.x), bar.max.y]);
        let clip = clip.intersect(window.outer_clipped);
        let start = bar.min + window.menu_bar_offset;
        let previous_clip = window.clip_rect;

        // The bar has nothing to do with the layout of the window.
        let left = self.windows[current].pos.x;
        let layout = &mut self.windows[current].layout;
        let children = std::mem::take(&mut layout.children);
        let columns = layout.menu_columns;
        let backup = std::mem::take(layout);
        *layout = crate::layout::LayoutState {
            cursor: start,
            previous_cursor: start,
            cursor_start: backup.cursor_start,
            cursor_max: start,
            ideal_max: backup.ideal_max,
            indent: start.x - left,
            item_width: backup.item_width,
            default_item_width: backup.default_item_width,
            is_horizontal: true,
            in_menu_bar: true,
            nav_layer: NavLayer::Menu,
            menu_columns: columns,
            children,
            ..Default::default()
        };
        let mut clip = clip;
        clip.max = clip.max.max(clip.min);
        self.set_clip_rect(clip);
        self.align_text_to_frame();

        let result = self.with_id("##MenuBar", content);

        self.menu_bar_navigation(current);
        self.set_clip_rect(previous_clip);
        let window = &mut self.windows[current];
        // More can be added to it later in the frame.
        window.menu_bar_offset.x = window.layout.cursor.x - window.pos.x;
        let width = window.layout.cursor_max.x - window.scroll.x;
        let children = std::mem::take(&mut window.layout.children);
        window.layout = backup;
        window.layout.children = children;
        window.layout.ideal_max.x = window.layout.ideal_max.x.max(width);
        Some(result)
    }

    /// When there is nothing to the left or right in a menu, the arrow keys go to the next menu of
    /// the bar, and open that.
    ///
    /// Upstream leaves the next menu closed.
    fn menu_bar_navigation(&mut self, bar: WindowIdx) {
        let layer = NavLayer::Menu;
        let dir = (self.nav.move_dir)
            .filter(|dir| matches!(dir, Dir::Left | Dir::Right) && self.nav.is_unanswered());
        if let Some((switching, wrapped)) = self.nav.menu_switch
            && switching == bar
        {
            if self.nav.has_arrived() {
                self.nav.menu_switch = None;
            } else if let Some(dir) = dir
                && !wrapped
            {
                // Behind the last menu comes the first one, which may be the same.
                let window = &mut self.windows[bar];
                let x = if dir == Dir::Left {
                    window.size.x
                } else {
                    -window.padding.x
                };
                let rect = &mut window.nav.rects[layer as usize];
                (rect.min.x, rect.max.x) = (x, x);
                self.nav.menu_switch = Some((bar, true));
                let flags = self.nav.move_flags | MoveFlags::ALLOW_CURRENT;
                self.nav_forward_move(dir, dir, flags);
            }
            return;
        }

        let menu = self
            .windows
            .focused
            .filter(|&focused| self.windows[focused].role.is_menu());
        let (Some(menu), Some(dir)) = (menu, dir) else {
            self.nav_wrap(MoveFlags::WRAP_X);
            return;
        };
        // The menu that belongs to the bar itself.
        let mut first = menu;
        while let Some(opener) = self.windows[first].opener
            && self.windows[opener].role.is_menu()
        {
            first = opener;
        }
        if self.windows[first].opener != Some(bar)
            || self.nav.move_flags.contains(MoveFlags::FORWARDED)
        {
            return;
        }
        let flags = self.nav.move_flags;
        self.focus_window_at(Some(bar));
        let nav = &self.windows[bar].nav;
        let (id, scope, rect) = (
            nav.last_ids[layer as usize],
            nav.scope,
            nav.rects[layer as usize],
        );
        self.set_nav_id(id, layer, Some(scope), rect);
        self.nav.overrides_mouse = true;
        self.nav.menu_switch = Some((bar, false));
        self.nav_forward_move(dir, dir, flags);
    }

    /// A menu bar at the top of the screen.
    ///
    /// ```
    /// # let mut ctx = ur_gui::Context::new();
    /// # let mut quit = false;
    /// # ctx.frame(|ui| {
    /// ui.main_menu_bar(|ui| {
    ///     ui.menu("File").show(|ui| quit |= ui.menu_item("Quit"));
    /// });
    /// # });
    /// ```
    ///
    /// Ported from `BeginMainMenuBar` and `EndMainMenuBar`.
    pub fn main_menu_bar<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let safe = self.style.display_safe_area_padding;
        let padding = self.style.frame_padding;
        // What goes below it needs to know.
        let before = self.work_rect();
        let offset = (safe.y - padding.y).max(0.0);
        self.main_menu_bar = (self.frame_count, self.frame_height() + offset);
        if self.work_rect() != before {
            self.repaint.now();
        }
        let request = WindowRequest {
            viewport: Some(ViewportId::MAIN),
            pos: Some((Vec2::ZERO, Cond::Always, Vec2::ZERO)),
            size: Some((vec2(self.display_size.x, self.frame_height()), Cond::Always)),
            menu_bar_offset: vec2(safe.x, (safe.y - padding.y).max(0.0)),
            ..WindowRequest::default()
        };
        let flags = WindowFlags::NO_TITLE_BAR
            | WindowFlags::NO_RESIZE
            | WindowFlags::NO_MOVE
            | WindowFlags::NO_SCROLLBAR
            | WindowFlags::NO_SAVED_SETTINGS
            | WindowFlags::NO_DOCKING
            | WindowFlags::MENU_BAR;
        let vars = [
            StyleVar::WindowRounding(0.0),
            StyleVar::WindowMinSize(Vec2::ZERO),
        ];
        let visible = self.with_styles(&vars, |ui| {
            ui.begin_window("##MainMenuBar", None, flags, &request)
        });
        let result = if visible {
            self.menu_bar(content)
        } else {
            None
        };

        // Once an entry was chosen, the window from before gets the focus back.
        let current = self.current_window();
        if self.windows.focused == Some(current)
            && self.nav.layer == NavLayer::Main
            && !self.nav.any_request
            && self.items.active.is_none()
        {
            self.focus_topmost_window_under(Some(current));
        }
        self.end_window();
        result
    }

    /// Whether another menu next to this entry is open. Then hovering is enough to open this one,
    /// although a popup is in the way.
    ///
    /// Ported from `IsRootOfOpenMenuSet`.
    fn is_in_open_menu_set(&self) -> bool {
        let current = self.current_window();
        let window = &self.windows[current];
        if window.role.is_menu() {
            return false;
        }
        let Some(popup) = self.popups.open.get(self.popups.depth) else {
            return false;
        };
        popup.parent_layer == window.layout.nav_layer
            && popup.window.is_some_and(|menu| {
                self.windows[menu].role.is_menu() && self.windows[menu].opener == Some(current)
            })
    }

    /// A menu, in a menu bar or in another menu. `content` fills it, usually with
    /// [`menu_item`](Self::menu_item)s and more menus.
    pub fn menu<'a>(&mut self, label: &'a str) -> Menu<'_, 'a> {
        Menu {
            ui: self,
            label,
            icon: "",
            enabled: true,
        }
    }

    /// An entry of a menu. Returns whether it was chosen, which closes the menu.
    pub fn menu_item(&mut self, label: &str) -> bool {
        MenuItem::new(label).show(self)
    }

    /// An entry of a menu that turns something on and off. It has a check mark while that is on.
    pub fn menu_item_toggle(&mut self, label: &str, value: &mut bool) -> bool {
        let pressed = MenuItem::new(label).selected(*value).show(self);
        if pressed {
            *value = !*value;
        }
        pressed
    }

    /// The line of an entry, with everything in its column. `mark` is an arrow instead of the
    /// check mark.
    fn menu_entry(
        &mut self,
        entry: Selectable<'_>,
        label: &str,
        icon: &str,
        shortcut: &str,
        checked: bool,
        mark: Option<Dir>,
    ) -> bool {
        let label_size = self.text_size(label);
        let line_height = self.font.line_height;
        let rounding = self.style.menu_item_rounding;
        let spacing = self.style.item_spacing;
        let color = self.color(Col::Text);
        let layout = self.layout();
        let columns = layout.menu_columns;
        let offset = |baseline: f32, ascent: f32| (baseline - ascent).max(0.0);

        let mut entry = entry;
        entry.rounding = Some(rounding);
        if layout.is_horizontal {
            // The highlight reaches half of the spacing around the text, which is doubled.
            let half = self.grid.floor1(spacing.x * 0.5);
            self.layout().cursor.x += half;
            let pos = self.cursor_pos();
            let baseline = self.layout().baseline;
            let text_pos = pos + vec2(0.0, offset(baseline, self.font.ascent));
            if checked {
                entry = entry.selected(true);
            }
            let wide = StyleVar::ItemSpacing(vec2(spacing.x * 2.0, spacing.y));
            let size = vec2(label_size.x, 0.0);
            let pressed = self.with_style(wide, |ui| entry.size(size.max(vec2(1.0, 0.0))).show(ui));
            if self.items.last.status.contains(ItemStatus::VISIBLE) {
                self.mark_next_text("[", "]");
                self.note_text(text_pos, label);
                self.draw_list().text(text_pos, label).fill(color);
            }
            // The entry has moved the cursor by the wide spacing.
            self.layout().cursor.x -= spacing.x - half;
            return pressed;
        }

        let icon_width = if icon.is_empty() {
            0.0
        } else {
            self.text_size(icon).x
        };
        let shortcut_width = if shortcut.is_empty() {
            0.0
        } else {
            self.text_size(shortcut).x
        };
        // Always there, although most menus have none, because nobody says so.
        let mark_width = self.grid.floor1(line_height * 1.2);
        let widths = [icon_width, label_size.x, shortcut_width, mark_width];
        let min_width = self.layout().menu_columns.declare(widths);
        let extra = (self.available_size().x - min_width).max(0.0);
        let baseline = self.layout().baseline;
        let pos = self.cursor_pos() + vec2(0.0, offset(baseline, self.font.ascent));
        entry.spans_width = true;
        let pressed = entry.size([min_width, label_size.y]).show(self);
        if !self.items.last.status.contains(ItemStatus::VISIBLE) {
            return pressed;
        }
        let at = |column: usize, x: f32| pos + vec2(columns.offsets[column] + x, 0.0);
        let color = self.color(Col::Text);
        let faint = self.color(Col::TextDisabled);
        let text_mark = match (mark, checked) {
            (Some(_), _) => ">",
            (None, true) => "[x]",
            (None, false) => "",
        };
        self.mark_next_text("", text_mark);
        self.note_text(pos, label);
        if !shortcut.is_empty() {
            self.mark_next_text("(", ")");
            self.note_text(pos, shortcut);
        }
        let mut p = self.draw_list();
        p.text(at(1, 0.0), label).fill(color);
        if !icon.is_empty() {
            p.text(at(0, 0.0), icon).fill(color);
        }
        if !shortcut.is_empty() {
            p.text(at(2, extra), shortcut).fill(faint);
        }
        if checked && mark.is_none() {
            let size = line_height * 0.866;
            let pos = at(3, extra + line_height * 0.4) + vec2(0.0, line_height * 0.067);
            p.check_mark(pos, size, color);
        }
        if let Some(dir) = mark {
            self.draw_arrow(at(3, extra + line_height * 0.3), line_height, dir);
        }
        pressed
    }
}

impl<'a> Menu<'_, 'a> {
    /// Text in front of the label, usually a character from an icon font.
    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = icon;
        self
    }

    /// Whether it can be opened. An open menu is closed if not.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Shows the entry, and the menu if that is open. Returns the result of `content`.
    ///
    /// Ported from `BeginMenuEx` and `EndMenu`.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let Self {
            ui,
            label,
            icon,
            enabled,
        } = self;
        if ui.is_skipping() {
            return None;
        }
        let id = ui.id(label);
        let current = ui.current_window();
        let mut is_open = ui.popups.is_open_here(id);
        let is_horizontal = ui.layout().is_horizontal;
        // More is added to a menu that was shown before in this frame.
        if ui.menus_shown.contains(&id) {
            return if is_open {
                ui.menu_popup(id, label, None, content)
            } else {
                None
            };
        }
        ui.menus_shown.push(id);

        let in_open_set = ui.is_in_open_menu_set();
        let pos = ui.cursor_pos();
        let offset = (ui.layout().baseline - ui.font.ascent).max(0.0);
        let mut entry = Selectable::new("")
            .selected(is_open)
            .flags(SelectableFlags::KEEP_POPUPS_OPEN);
        entry.behavior = ButtonFlags::ON_CLICK;
        entry.ignores_popups = in_open_set;
        let shown = visible_label(label);
        let pressed = ui.disabled(!enabled, |ui| {
            ui.with_raw_id(id, |ui| {
                ui.menu_entry(entry, shown, icon, "", false, Some(Dir::Right))
            })
        });
        let entry_id = ui.items.last.id.unwrap_or(id);
        let style = &ui.style;
        // Next to the entry. What is on top of that, the popup avoids by itself.
        let popup_pos = if is_horizontal {
            let shift = ui.grid.floor1(style.item_spacing.x * 0.5);
            vec2(
                pos.x - ui.grid.pixel() - shift,
                pos.y + offset - style.frame_padding.y + ui.windows[current].menu_bar_height,
            )
        } else {
            vec2(pos.x, pos.y + offset - style.window_padding.y)
        };
        release_when_dragged(ui, entry_id);

        let hovered = ui.items.hovered == Some(entry_id) && enabled && !ui.nav.overrides_mouse;
        let nav_dir = ui
            .nav
            .move_dir
            .filter(|_| ui.items.focused == Some(entry_id) && ui.nav.move_submitted);
        let (mut wants_open, mut wants_close, mut by_arrow) = (false, false, false);
        if is_horizontal {
            let arrives = ui.items.focused == Some(entry_id)
                && matches!(ui.nav.menu_switch, Some((bar, _)) if bar == current)
                && ui.nav.has_arrived();
            if arrives && enabled {
                wants_open = true;
            } else if is_open && pressed && in_open_set {
                wants_close = true;
                is_open = false;
            } else if pressed || hovered && in_open_set && !is_open {
                wants_open = true;
            } else if nav_dir == Some(Dir::Down) {
                wants_open = true;
                ui.nav.cancel_move();
            }
        } else {
            let approaches = ui.is_approaching_submenu(current);
            if is_open
                && !hovered
                && ui.windows.hovered == Some(current)
                && !approaches
                && !ui.nav.overrides_mouse
                && ui.items.active.is_none()
            {
                wants_close = true;
            }
            // If the mouse rests on it, it was not on its way elsewhere.
            let rested = ui.items.hovered_time.min(ui.input.stationary_time());
            if !is_open && (pressed || hovered && (!approaches || rested >= 0.30)) {
                wants_open = true;
            } else if !is_open && hovered {
                ui.repaint.after(0.30 - rested);
            }
            if nav_dir == Some(Dir::Right) {
                wants_open = true;
                by_arrow = true;
                ui.nav.cancel_move();
                ui.nav_show_cursor();
            }
        }
        if !enabled {
            wants_close = true;
        }
        if wants_close && ui.popups.is_open_here(id) {
            let level = ui.popups.depth;
            ui.close_popup_to_level(level, true);
        }
        if wants_open && ui.items.active == Some(entry_id) {
            ui.items.active_survives_focus_loss = true;
        }
        if wants_open && !is_open && ui.popups.open.len() > ui.popups.depth {
            // Another menu is open in this place. That is closed now, and this one is shown in
            // the next frame.
            ui.open_popup_id(id, PopupFlags::empty());
        } else if wants_open {
            is_open = true;
            ui.open_popup_id(id, PopupFlags::NO_REOPEN);
        }
        if !is_open || !ui.popups.is_open_here(id) {
            return None;
        }

        let last = ui.items.last;
        let result = ui.menu_popup(id, label, Some(popup_pos), |ui| {
            // It may be open already because of the mouse, but now the keyboard moves into it.
            if by_arrow && !ui.nav.init_request {
                let menu = ui.current_window();
                ui.focus_window_at(Some(menu));
                ui.nav_init_window(menu, false);
            }
            content(ui)
        });
        ui.items.last = last;
        if ui.windows.hovered == Some(current) {
            ui.items.last.status |= ItemStatus::HOVERED_WINDOW;
        }
        result
    }
}

impl Ui {
    /// Ported from `BeginPopupMenuEx`.
    fn menu_popup<R>(
        &mut self,
        id: Id,
        label: &str,
        pos: Option<Vec2>,
        content: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        // Inside of another menu the mouse has to get to both, so they are one window as far as
        // that is concerned.
        let is_submenu = self.windows[self.current_window()].role.is_menu();
        let request = WindowRequest {
            role: if is_submenu {
                Role::Submenu
            } else {
                Role::Menu
            },
            pos: pos.map(|pos| (pos, Cond::Always, Vec2::ZERO)),
            ..WindowRequest::default()
        };
        // All menus of the same depth share a window.
        let depth = self.popups.menu_depth;
        let window_id = Id::new("##Menu").key((depth, is_submenu));
        let flags = WindowFlags::ALWAYS_AUTO_RESIZE
            | WindowFlags::NO_MOVE
            | WindowFlags::NO_TITLE_BAR
            | WindowFlags::NO_SAVED_SETTINGS
            | WindowFlags::NO_NAV_FOCUS;
        let result = self.show_popup(id, label, window_id, None, flags, &request, content);
        // The left arrow key closes a submenu.
        let menu = self.windows.find(window_id);
        if is_submenu
            && menu.is_some()
            && self.windows.focused == menu
            && self.nav.move_dir == Some(Dir::Left)
            && self.nav.is_unanswered()
        {
            let level = self.popups.depth;
            self.close_popup_to_level(level, true);
            self.nav.cancel_move();
            self.nav_show_cursor();
        }
        result
    }

    /// Whether the mouse is on its way to the submenu that is open. On that way it may cross other
    /// entries, which should not open theirs.
    fn is_approaching_submenu(&self, current: WindowIdx) -> bool {
        let submenu = self
            .popups
            .open
            .get(self.popups.depth)
            .and_then(|popup| popup.window)
            .filter(|&menu| self.windows[menu].opener == Some(current));
        let (Some(menu), Some(mouse)) = (submenu, self.input.mouse_pos()) else {
            return false;
        };
        if self.windows.hovered != Some(current) {
            return false;
        }
        // A triangle from where the mouse was to the closer edge of the submenu, a little larger.
        let unit = self.font.line_height;
        let rect = self.windows[menu].rect();
        let is_right = self.windows[current].pos.x < rect.min.x;
        let side = if is_right { 1.0 } else { -1.0 };
        let from = mouse - self.input.mouse_delta();
        let edge = if is_right { rect.min.x } else { rect.max.x };
        let slack = ((from.x - edge).abs() * 0.30).clamp(unit * 0.5, unit * 2.5);
        let limit = unit * 8.0;
        let top = from.y + (rect.min.y - slack - from.y).max(-limit);
        let bottom = from.y + (rect.max.y + slack - from.y).min(limit);
        crate::math::geometry::triangle_contains_point(
            from - vec2(side * 0.5, 0.0),
            vec2(edge + side * unit, top),
            vec2(edge + side * unit, bottom),
            mouse,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_as_wide_as_the_widest_entry() {
        let mut columns = MenuColumns::default();
        columns.update(8.0, true);
        assert_eq!(columns.declare([0.0, 50.0, 0.0, 16.0]), 74.0);
        assert_eq!(columns.declare([0.0, 30.0, 40.0, 16.0]), 122.0);
        columns.update(8.0, false);
        assert_eq!(columns.offsets, [0.0, 0.0, 58.0, 106.0]);
        assert_eq!(columns.total, 122.0);
        // One entry in the next frame is as wide as all were in the last one.
        assert_eq!(columns.declare([0.0, 10.0, 0.0, 16.0]), 122.0);
    }
}
