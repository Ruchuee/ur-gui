//! Where the next item goes, and how large it is.
//!
//! Ported from `imgui.cpp`, "LAYOUT". One difference: items on the same line are aligned by the
//! baseline of their text and not by its upper edge, so that different font sizes go together.

use crate::Ui;
use crate::id::Id;
use crate::item::ItemStatus;
use crate::math::{Rect, Vec2, vec2};
use crate::nav::NavLayer;
use crate::tables::TableIdx;
use crate::widgets::{MenuColumns, TreeState};
use crate::window::WindowIdx;

/// Where a window is in its layout. Starts anew with each frame.
///
/// Ported from `ImGuiWindowTempData`.
#[derive(Clone, Debug, Default)]
pub(crate) struct LayoutState {
    /// Where the next item goes, as all positions here in the coordinates of the viewport.
    pub cursor: Vec2,
    /// The end of the last item, for `same_line`.
    pub previous_cursor: Vec2,
    pub cursor_start: Vec2,
    /// How far the content reaches. Determines the scroll range and automatic sizes.
    pub cursor_max: Vec2,
    /// How far the content would like to reach. Only determines automatic sizes.
    pub ideal_max: Vec2,
    pub line_height: f32,
    pub previous_line_height: f32,
    /// From the top of the line to the baseline of its text.
    pub baseline: f32,
    pub previous_baseline: f32,
    pub is_same_line: bool,
    /// The cursor was moved, but no item has followed.
    pub is_cursor_set: bool,
    /// Where lines start, relative to the window.
    pub indent: f32,
    pub group_offset: f32,
    /// How much further to the right that is in a column of a table.
    pub column_offset: f32,
    /// Where the text in a column goes, from 0 for the left to 1 for the right.
    pub column_align: f32,
    /// The table that is being added to.
    pub table: Option<TableIdx>,
    /// Greater than 0: the width. Less: the distance to keep from the right edge. `None` is the
    /// default.
    pub item_width: Option<f32>,
    pub default_item_width: f32,
    /// Where text wraps, relative to the window. 0 is the right edge, `None` never.
    pub text_wrap: Option<f32>,
    /// Items follow each other on the same line by default, as in a menu bar.
    pub is_horizontal: bool,
    /// The menu bar of the window is being added to.
    pub in_menu_bar: bool,
    pub menu_columns: MenuColumns,
    pub tree: TreeState,
    pub nav_layer: NavLayer,
    /// Instead of that of the window.
    pub focus_scope: Option<Id>,
    /// Scrolling horizontally does not lead to more of the current item, as in a table column.
    pub nav_clips_x: bool,
    /// In the order they were shown in.
    pub children: Vec<WindowIdx>,
}

impl LayoutState {
    /// The window was moved.
    pub fn translate(&mut self, offset: Vec2) {
        self.cursor += offset;
        self.cursor_start += offset;
        // The size of the content follows from these.
        self.cursor_max += offset;
        self.ideal_max += offset;
    }
}

/// What a group has to restore.
#[derive(Clone, Copy, Debug)]
struct GroupBackup {
    cursor: Vec2,
    previous_cursor: Vec2,
    cursor_max: Vec2,
    indent: f32,
    group_offset: f32,
    column_align: f32,
    line_height: f32,
    baseline: f32,
    is_same_line: bool,
    active_alive: Option<Id>,
    was_hovered: bool,
    any_edited: bool,
    deactivated_alive: bool,
}

impl Ui {
    /// Whether nothing has to be submitted because it could not be seen: the window is
    /// collapsed or out of sight. Every widget checks this first.
    pub fn is_skipping(&mut self) -> bool {
        let current = self.current_window();
        let window = &mut self.windows[current];
        window.write_accessed = true;
        window.skip_items
    }

    pub(crate) fn layout(&mut self) -> &mut LayoutState {
        let current = self.current_window();
        &mut self.windows[current].layout
    }

    /// Moves the cursor behind an item of the given size. `baseline` is the distance from its
    /// top to the baseline of its text, if it has any.
    ///
    /// Ported from `ItemSize`.
    pub fn item_size(&mut self, size: impl Into<Vec2>, baseline: Option<f32>) {
        let size = size.into();
        let current = self.current_window();
        let (spacing, grid) = (self.style.item_spacing.y, self.grid);
        let window = &mut self.windows[current];
        if window.skip_items {
            return;
        }
        let layout = &mut window.layout;
        // An item whose text is higher up than that of the line has to be moved down. It is
        // up to the item to do so, here only the space for it is made.
        let offset = baseline.map_or(0.0, |baseline| (layout.baseline - baseline).max(0.0));
        let line_top = if layout.is_same_line {
            layout.previous_cursor.y
        } else {
            layout.cursor.y
        };
        let height = layout
            .line_height
            .max(layout.cursor.y - line_top + size.y + offset);

        layout.previous_cursor = vec2(layout.cursor.x + size.x, line_top);
        layout.cursor = grid.floor(vec2(
            window.pos.x + layout.indent + layout.column_offset,
            line_top + height + spacing,
        ));
        layout.cursor_max = layout
            .cursor_max
            .max(vec2(layout.previous_cursor.x, layout.cursor.y - spacing));
        layout.previous_line_height = height;
        layout.line_height = 0.0;
        layout.previous_baseline = layout.baseline.max(baseline.unwrap_or(0.0));
        layout.baseline = 0.0;
        layout.is_same_line = false;
        layout.is_cursor_set = false;
        if layout.is_horizontal {
            self.same_line();
        }
    }

    /// Puts the next item to the right of the last one, instead of below it.
    pub fn same_line(&mut self) {
        self.same_line_with_spacing(self.style.item_spacing.x);
    }

    /// [`same_line`](Self::same_line) with a certain distance.
    pub fn same_line_with_spacing(&mut self, spacing: f32) {
        let layout = self.layout();
        layout.cursor.x = layout.previous_cursor.x + spacing;
        self.continue_line();
    }

    /// [`same_line`](Self::same_line) at a certain distance from the left edge of the window or
    /// group.
    pub fn same_line_at(&mut self, x: f32) {
        let current = self.current_window();
        let window = &mut self.windows[current];
        let layout = &mut window.layout;
        layout.cursor.x =
            window.pos.x - window.scroll.x + x + layout.group_offset + layout.column_offset;
        self.continue_line();
    }

    fn continue_line(&mut self) {
        let layout = self.layout();
        layout.cursor.y = layout.previous_cursor.y;
        layout.line_height = layout.previous_line_height;
        layout.baseline = layout.previous_baseline;
        layout.is_same_line = true;
    }

    /// Where the next item goes, in the coordinates of the viewport, which are also those of the
    /// [`draw_list`](Self::draw_list).
    pub fn cursor_pos(&self) -> Vec2 {
        self.windows[self.current_window()].layout.cursor
    }

    /// Puts the next item somewhere else. The window only grows with items, not by moving the
    /// cursor.
    pub fn set_cursor_pos(&mut self, pos: impl Into<Vec2>) {
        let pos = pos.into();
        let layout = self.layout();
        layout.cursor = pos;
        layout.is_cursor_set = true;
    }

    /// Where the first item was put.
    pub fn cursor_start_pos(&self) -> Vec2 {
        self.windows[self.current_window()].layout.cursor_start
    }

    /// The space from the cursor to the lower right corner of the window's content.
    pub fn available_size(&self) -> Vec2 {
        let window = &self.windows[self.current_window()];
        let end = if window.layout.table.is_some() {
            window.work_rect.max
        } else {
            window.content_region.max
        };
        end - window.layout.cursor
    }

    /// Moves everything inside to the right by [`Style::indent_spacing`].
    ///
    /// [`Style::indent_spacing`]: crate::style::Style::indent_spacing
    pub fn indent<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> R {
        self.indent_by(self.style.indent_spacing, content)
    }

    /// Moves everything inside to the right.
    pub fn indent_by<R>(&mut self, width: f32, content: impl FnOnce(&mut Self) -> R) -> R {
        let shift = |ui: &mut Self, width: f32| {
            let current = ui.current_window();
            let window = &mut ui.windows[current];
            window.layout.indent += width;
            let layout = &mut window.layout;
            layout.cursor.x = window.pos.x + layout.indent + layout.column_offset;
        };
        shift(self, width);
        let result = content(self);
        shift(self, -width);
        result
    }

    /// Sets the width of everything inside that has a frame and a label, such as sliders and text
    /// inputs. A negative one is the distance to keep from the right edge.
    pub fn with_item_width<R>(&mut self, width: f32, content: impl FnOnce(&mut Self) -> R) -> R {
        let layout = self.layout();
        let previous = layout.item_width;
        layout.item_width = (width != 0.0).then_some(width);
        let result = content(self);
        self.layout().item_width = previous;
        result
    }

    /// The width that the next item with a frame has. See
    /// [`with_item_width`](Self::with_item_width).
    pub fn item_width(&self) -> f32 {
        let layout = &self.windows[self.current_window()].layout;
        let width = layout.item_width.unwrap_or(layout.default_item_width);
        let width = if width < 0.0 {
            (self.available_size().x + width).max(1.0)
        } else {
            width
        };
        self.grid.floor1(width)
    }

    /// Wraps all text inside at the right edge of the window.
    pub fn with_text_wrap<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> R {
        self.with_text_wrap_at(0.0, content)
    }

    /// Wraps all text inside at this distance from the left edge of the window.
    pub fn with_text_wrap_at<R>(&mut self, x: f32, content: impl FnOnce(&mut Self) -> R) -> R {
        let previous = self.layout().text_wrap.replace(x);
        let result = content(self);
        self.layout().text_wrap = previous;
        result
    }

    /// The size of an item for which `size` was asked for. For each axis, 0 stands for the
    /// default, and a negative value for the distance to keep from the lower right corner.
    ///
    /// Ported from `CalcItemSize`.
    pub fn resolve_size(&self, size: impl Into<Vec2>, default: impl Into<Vec2>) -> Vec2 {
        let (size, default) = (size.into(), default.into());
        let available = self.available_size();
        let resolve = |size: f32, default: f32, available: f32| {
            if size == 0.0 {
                default
            } else if size < 0.0 {
                self.grid.floor1((available + size).max(4.0))
            } else {
                self.grid.round1(size)
            }
        };
        vec2(
            resolve(size.x, default.x, available.x),
            resolve(size.y, default.y, available.y),
        )
    }

    /// The height of a line of text.
    pub fn text_line_height(&self) -> f32 {
        self.font.line_height
    }

    /// The height of a widget with a frame, such as a button.
    pub fn frame_height(&self) -> f32 {
        self.font.line_height + self.style.frame_padding.y * 2.0
    }

    /// The distance from the top of a widget with a frame to the baseline of its text.
    pub(crate) fn frame_baseline(&self) -> f32 {
        self.font.ascent + self.style.frame_padding.y
    }

    /// Treats everything inside as one item: [`item`](Self::item) and
    /// [`same_line`](Self::same_line) refer to all of it. New lines start at its left edge.
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// # fn example(ui: &mut Ui) {
    /// ui.group(|ui| {
    ///     ui.text("These two lines");
    ///     ui.text("are next to");
    /// });
    /// ui.same_line();
    /// ui.button("a button");
    /// # }
    /// ```
    ///
    /// Ported from `BeginGroup` and `EndGroup`.
    pub fn group<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> R {
        let current = self.current_window();
        let window = &mut self.windows[current];
        let layout = &mut window.layout;
        let backup = GroupBackup {
            cursor: layout.cursor,
            previous_cursor: layout.previous_cursor,
            cursor_max: layout.cursor_max,
            indent: layout.indent,
            group_offset: layout.group_offset,
            column_align: layout.column_align,
            line_height: layout.line_height,
            baseline: layout.baseline,
            is_same_line: layout.is_same_line,
            active_alive: self.items.active_alive,
            was_hovered: self.items.hovered.is_some(),
            any_edited: self.items.any_edited,
            deactivated_alive: self.items.deactivated.alive,
        };
        layout.group_offset = layout.cursor.x - window.pos.x - layout.column_offset;
        // Only text that is a line of its own is aligned.
        layout.column_align = 0.0;
        layout.indent = layout.group_offset;
        layout.cursor_max = layout.cursor;
        layout.line_height = 0.0;

        let result = content(self);

        let layout = self.layout();
        let rect = Rect::new(backup.cursor, layout.cursor_max.max(backup.cursor));
        layout.cursor = backup.cursor;
        layout.previous_cursor = backup.previous_cursor;
        layout.cursor_max = backup.cursor_max.max(rect.max);
        layout.indent = backup.indent;
        layout.group_offset = backup.group_offset;
        layout.column_align = backup.column_align;
        layout.line_height = backup.line_height;
        layout.is_same_line = backup.is_same_line;
        // Of the last line, although that of the first would be better.
        layout.baseline = layout.previous_baseline.max(backup.baseline);

        self.item_size(rect.size(), None);
        self.item_add(rect, None);
        if self.debug.shows_groups() {
            self.note_group(rect);
        }

        // The group is active, edited and so on if something inside is.
        let items = &mut self.items;
        let has_active = items.active.is_some()
            && items.active_alive == items.active
            && backup.active_alive != items.active;
        let has_deactivated = items.deactivated.alive && !backup.deactivated_alive;
        if has_active {
            items.last.id = items.active;
        } else if has_deactivated {
            items.last.id = items.deactivated.id;
        }
        let status = &mut items.last.status;
        status.set(
            ItemStatus::HOVERED_WINDOW,
            items.hovered.is_some() && !backup.was_hovered,
        );
        status.set(ItemStatus::EDITED, items.any_edited && !backup.any_edited);
        status.insert(ItemStatus::HAS_DEACTIVATED);
        status.set(ItemStatus::DEACTIVATED, has_deactivated);
        result
    }
}
