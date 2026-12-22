//! The names of the columns, which can be clicked, dragged and written at an angle.
//!
//! Ported from `imgui_tables.cpp`, "Tables: Headers".

use std::f32::consts::{FRAC_PI_2, PI};
use std::fmt::Write;

use super::draw::CHANNEL_BG0;
use super::{ColumnFlags, SortDirection, TableFlags, TableIdx, TableState};
use crate::Ui;
use crate::id::visible_label;
use crate::input::{Modifiers, MouseButton};
use crate::item::HoveredFlags;
use crate::math::{Color, Dir, Rect, Vec2, vec2};
use crate::style::Col;
use crate::widgets::ButtonFlags;

/// The space for the arrow that shows the direction, compared to the height of a line.
const ARROW_SCALE: f32 = 0.65;

impl TableState {
    pub(super) fn has_angled_headers(&self) -> bool {
        self.columns.iter().any(|column| {
            column.is_user_enabled_next
                && !column.flags.contains(ColumnFlags::DISABLED)
                && column.flags.contains(ColumnFlags::ANGLED_HEADER)
        })
    }
}

impl Ui {
    /// The names of the columns, which cannot be borrowed while something is drawn. They have to be
    /// put back.
    fn take_column_names(&mut self, idx: TableIdx) -> String {
        std::mem::take(&mut self.tables[idx].names)
    }

    fn sort_arrow_width(&self) -> f32 {
        let width = self.font.line_height * ARROW_SCALE + self.style.frame_padding.x;
        self.grid.floor1(width)
    }

    /// How much space a column needs to show its name.
    pub(super) fn table_header_width(&mut self, idx: TableIdx, column: usize) -> f32 {
        let state = &self.tables[idx].columns[column];
        let hides = ColumnFlags::NO_HEADER_LABEL | ColumnFlags::NO_HEADER_WIDTH;
        if state.flags.intersects(hides) {
            return 0.0;
        }
        let name = state.name.clone();
        let names = self.take_column_names(idx);
        let width = self.text_size(visible_label(&names[name])).x;
        self.tables[idx].names = names;
        if width > 0.0 && self.tables[idx].can_sort_by(column) {
            width + self.sort_arrow_width()
        } else {
            width
        }
    }

    /// Everything that [`Table::headers`](super::Table::headers) shows.
    pub(super) fn table_headers(&mut self) {
        let Some(idx) = self.current_table() else {
            return;
        };
        if self.tables[idx].has_angled_headers() {
            self.angled_headers_row(idx);
        } else {
            self.tables[idx].angled_height = 0.0;
        }
        self.table_headers_row();
    }

    /// A row with the names of all columns. [`Table::headers`](super::Table::headers) does this at
    /// the top of the table; this is for repeating it further down.
    ///
    /// Ported from `TableHeadersRow`.
    pub fn table_headers_row(&mut self) {
        let Some(idx) = self.expect_table() else {
            return;
        };
        let count = self.tables[idx].columns.len();
        let names = self.take_column_names(idx);

        // All of the row should react to the mouse, even if one of the names has more lines.
        let mut height = self.font.line_height;
        for i in 0..count {
            let column = &self.tables[idx].columns[i];
            if column.is_enabled && !column.flags.contains(ColumnFlags::NO_HEADER_LABEL) {
                let name = visible_label(&names[column.name.clone()]);
                height = height.max(self.text_size(name).y);
            }
        }
        let height = height + self.style.cell_padding.y * 2.0;
        self.begin_table_row(idx, height, true);
        let top = self.tables[idx].row.min_y;

        for i in 0..count {
            let is_held = self.tables[idx].held_header_previous == Some(i);
            if !self.set_column(i) && !is_held {
                continue;
            }
            let column = &self.tables[idx].columns[i];
            let name = if column.flags.contains(ColumnFlags::NO_HEADER_LABEL) {
                ""
            } else {
                &names[column.name.clone()]
            };
            // Names may be empty, or the same several times.
            self.with_id(("header", i), |ui| ui.table_header(name));
        }
        self.tables[idx].names = names;

        // The space after the last column is for the table as a whole.
        let is_after = self.tables[idx].hovered_column == Some(count)
            && self
                .input
                .mouse_pos()
                .is_some_and(|mouse| mouse.y >= top && mouse.y < top + height);
        if is_after && self.input.is_mouse_released(MouseButton::Right) {
            self.open_table_menu(idx, None);
        }
    }

    /// The header of the current column, usually in a [`next_header_row`](Self::next_header_row).
    /// It fills the cell, so nothing can come after it. What is before it has to be followed by
    /// [`same_line`](Self::same_line).
    ///
    /// Ported from `TableHeader`.
    pub fn table_header(&mut self, label: &str) {
        let Some(idx) = self.expect_table() else {
            return;
        };
        if self.is_skipping() {
            return;
        }
        let Some(column) = self.tables[idx].column else {
            return;
        };
        let id = self.id(label);
        let label = visible_label(label);
        let label_size = self.text_size(label);
        let padding = self.style.cell_padding;
        let line_height = self.font.line_height;
        let ascent = self.font.ascent;
        let offset = (self.layout().baseline - ascent).max(0.0);
        let label_pos = self.cursor_pos() + vec2(0.0, offset);

        let table = &self.tables[idx];
        let cell = table.cell_rect(column);
        let height = label_size
            .y
            .max(table.row.min_height - table.row.padding_y * 2.0);
        let state = &table.columns[column];
        let align = state.align;
        let can_sort = table.can_sort_by(column);
        let sort = state.sort.filter(|_| can_sort);
        let place = sort.map_or(0, |(place, _)| place);
        let arrow_width = if can_sort {
            self.sort_arrow_width()
        } else {
            0.0
        };
        let place_width = if place > 0 {
            self.scratch.clear();
            // Writing to a string does not fail.
            let _ = write!(self.scratch, "{}", place + 1);
            let text = std::mem::take(&mut self.scratch);
            let width = self.text_size(&text).x + self.style.item_inner_spacing.x;
            self.scratch = text;
            width
        } else {
            0.0
        };

        // The name is cut off by hand, so that it does not count as wider than the column. That
        // would take a draw call.
        let max_x = label_pos.x + label_size.x + place_width + arrow_width;
        let state = &mut self.tables[idx].columns[column];
        let used = if sort.is_some() {
            cell.max.x
        } else {
            max_x.min(cell.max.x)
        };
        state.content_max_headers = state.content_max_headers.max(used);
        state.content_max_headers_ideal = state.content_max_headers_ideal.max(max_x);

        self.item_size([0.0, height], Some(ascent));
        let bottom = cell.max.y.max(cell.min.y + height + padding.y * 2.0);
        let rect = Rect::new(cell.min, [cell.max.x, bottom]);
        if !self.item_add(rect, Some(id)) {
            return;
        }
        // Other widgets in the same cell are on top of it.
        let button = self.button_behavior(rect, id, ButtonFlags::ALLOW_OVERLAP);
        let table = &mut self.tables[idx];
        let color = if button.held {
            Some(Col::HeaderActive)
        } else if button.hovered {
            Some(Col::HeaderHovered)
        } else if table.highlighted_header == Some(column) {
            Some(Col::Header)
        } else {
            // In a row that is no header.
            (!table.row.is_header).then_some(Col::TableHeaderBg)
        };
        if button.held {
            table.held_header = Some(column);
        }
        if let Some(color) = color {
            let color = self.color(color);
            self.set_table_cell_color(idx, column, color);
        }
        self.draw_nav_cursor_with(rect, id, 0.0, true);
        if button.held {
            self.drag_table_header(idx, column, cell);
        }

        let shown = if sort.is_some() {
            arrow_width + place_width
        } else {
            0.0
        };
        let end = (cell.max.x - self.tables[idx].cell_padding - shown).max(label_pos.x);
        if let Some((place, direction)) = sort {
            let mut x = (cell.max.x - shown).max(cell.min.x);
            let color = self.color(Col::Text);
            if place > 0 {
                let text = std::mem::take(&mut self.scratch);
                let pos = vec2(x + self.style.item_inner_spacing.x, label_pos.y);
                self.draw_list()
                    .text(pos, &text)
                    .fill(color.multiply_alpha(0.7));
                self.scratch = text;
                x += place_width;
            }
            let dir = match direction {
                SortDirection::Ascending => Dir::Up,
                SortDirection::Descending => Dir::Down,
            };
            let x = x + (arrow_width - line_height) * 0.5;
            self.draw_arrow(vec2(x, label_pos.y), line_height, dir);
        }
        if button.pressed && can_sort && self.tables[idx].reordered != Some(column) {
            let adds = self.input.modifiers().contains(Modifiers::SHIFT);
            let table = &mut self.tables[idx];
            let direction = table.next_sort_direction(column);
            table.set_sort_direction(column, direction, adds);
            if !table.flags.contains(TableFlags::NO_SAVED_SETTINGS) {
                self.mark_settings_dirty();
            }
        }

        let free = (end - label_pos.x - label_size.x).max(0.0);
        let text_pos = label_pos + vec2(self.grid.floor1(free * align), 0.0);
        self.draw_text_ellipsis(text_pos, end, label, label_size);
        let is_cut_off = self.grid.exceeds(label_pos.x + label_size.x, end);
        if is_cut_off && button.hovered && self.items.active.is_none() {
            self.item_tooltip(label);
        }
        if self.wants_item_popup(MouseButton::Right) {
            self.open_table_menu(idx, Some(column));
        }
    }

    /// Moves a column when its header is dragged past the next one.
    fn drag_table_header(&mut self, idx: TableIdx, column: usize, cell: Rect) {
        let table = &mut self.tables[idx];
        if !table.flags.contains(TableFlags::REORDERABLE)
            || !self.input.is_mouse_dragging(MouseButton::Left)
            || self.drag_drop.is_active()
        {
            return;
        }
        let Some(mouse) = self.input.mouse_pos() else {
            return;
        };
        table.interacted = table.instance;
        // A wide column that has changed places with a narrow one may not be below the mouse. So
        // it matters where the mouse goes.
        let state = &table.columns[column];
        let direction = self.input.mouse_delta().x;
        let neighbor = if direction < 0.0 && mouse.x < cell.min.x {
            state.previous_enabled
        } else if direction > 0.0 && mouse.x > cell.max.x {
            state.next_enabled
        } else {
            None
        };
        if let Some(neighbor) = neighbor {
            // Not just one further, since there may be hidden ones in between.
            let to = table.columns[neighbor].display_order;
            table.queue_reorder(column, to);
        }
    }

    /// The names of the columns that want it, at an angle.
    ///
    /// Ported from `TableAngledHeadersRowEx`.
    fn angled_headers_row(&mut self, idx: TableIdx) {
        let names = self.take_column_names(idx);
        let count = self.tables[idx].columns.len();
        let padding = self.style.cell_padding;
        let line_height = self.font.line_height;
        let align = self.style.table_angled_headers_text_align;

        let mut max_width: f32 = 0.0;
        for i in 0..count {
            let column = &self.tables[idx].columns[i];
            if column.is_enabled && column.flags.contains(ColumnFlags::ANGLED_HEADER) {
                let name = visible_label(&names[column.name.clone()]);
                max_width = max_width.max(self.text_size(name).x);
            }
        }
        // Along the text, that is the padding above and below it.
        let max_width = max_width + padding.y * 2.0;

        // 0 is upright, positive leans to the right.
        let tilt = self.style.table_angled_headers_angle;
        let is_flipped = tilt < 0.0;
        let angle = tilt - FRAC_PI_2;
        let (sin, cos) = angle.sin_cos();
        let label_angle = if is_flipped { angle + PI } else { angle };
        let along = vec2(cos, sin);
        let header_height = line_height + padding.x * 2.0;
        let corner = vec2(
            max_width,
            if is_flipped {
                header_height
            } else {
                -header_height
            },
        );
        let row_height = self.grid.floor1(corner.rotate(cos, sin).y.abs());
        let table = &mut self.tables[idx];
        if table.angled_height != row_height {
            // The lines between columns can be dragged below it.
            self.repaint.now();
        }
        table.angled_height = row_height;
        table.angled_slope = if sin == 0.0 { 0.0 } else { -cos / sin };
        // From the lower to the upper end of a line between two names.
        let up = along * (row_height / -sin);

        self.begin_table_row(idx, row_height, true);
        self.set_column(0);
        let id = self.id("##AngledHeaders");
        let table = &mut self.tables[idx];
        table.row.colors[0] = Some(Color::TRANSPARENT);
        let clip = table.background_clip;
        let rect = Rect::new(
            [table.work_rect.min.x, table.row.min_y],
            [table.work_rect.max.x, table.row.max_y],
        );
        // Columns that do not scroll are not covered by the names of others.
        let first_scrolling = table.freeze_columns.checked_sub(1);
        let frozen_end =
            first_scrolling.map_or(f32::MIN, |last| table.columns[table.order[last]].max_x);
        let highlighted = table.held_header_previous.or(table.highlighted_header);
        let is_row_hovered = table.instances[table.instance].hovered_row == Some(0)
            && table.hovered_border.is_none()
            && (self.items.active.is_none()
                || self.items.active == Some(id)
                || table.has_active
                || self.drag_drop.is_active());
        let hovered = table.hovered_column.filter(|_| is_row_hovered);
        let highlighted = highlighted.or(hovered);

        let window = &mut self.windows[table.inner];
        table
            .splitter
            .set_current(&mut window.draw_list, CHANNEL_BG0);
        self.set_clip_rect(clip);
        let background = self.color(Col::TableHeaderBg);
        let row = Rect::new([clip.min.x, rect.min.y], [clip.max.x, rect.max.y]);
        self.draw_list()
            .rect(row)
            .fill(background.multiply_alpha(0.25));
        self.item_add_no_nav(rect, id);
        self.button_behavior(rect, id, ButtonFlags::empty());
        if self.item_hovered_now(HoveredFlags::WHEN_BLOCKED_BY_POPUP)
            && self.input.is_mouse_released(MouseButton::Right)
        {
            let column = self.tables[idx].hovered_column.filter(|at| *at < count);
            self.open_table_menu(idx, column);
        }
        let scrolling = Rect::new([clip.min.x.max(frozen_end), clip.min.y], clip.max);
        self.set_clip_rect(scrolling);

        // From the middle of the space above the letters to the baseline.
        let gap = ((line_height - self.font.ascent) * 0.5).max(0.0) / -sin;
        let gap = if is_flipped { -gap } else { gap };
        let line_step = line_height / -sin;
        let highlight = self.color(Col::Header);
        let mut end_x = f32::MIN;
        // First all names, then the lines between them.
        for place in 0..count {
            let table = &self.tables[idx];
            let i = table.order[place];
            let column = &table.columns[i];
            if !column.is_enabled || !column.flags.contains(ColumnFlags::ANGLED_HEADER) {
                continue;
            }
            let (min_x, max_x) = (column.min_x, column.max_x);
            let (work_min_x, clip_max_x) = (column.work_min_x, column.clip_x[1]);
            let name = visible_label(&names[column.name.clone()]);
            let (left, right) = (vec2(min_x, rect.max.y), vec2(max_x, rect.max.y));
            let shape = [right, left, left + up, right + up];
            let mut p = self.draw_list();
            p.quad(shape).fill(background);
            if highlighted == Some(i) {
                p.quad(shape).fill(highlight);
            }
            end_x = end_x.max(right.x + up.x);

            let lines = name.lines().count();
            let free = (max_x - min_x - padding.x * 2.0 - lines as f32 * line_step).max(0.0);
            let align_x = self.grid.floor1(free * align.x);
            let mut line_x = align_x - gap;
            if is_flipped {
                line_x += lines.saturating_sub(1) as f32 * line_step;
            }
            let state = &mut self.tables[idx].columns[i];
            let width = (lines as f32 * line_step - align_x).ceil();
            state.content_max_headers = work_min_x + width;
            state.content_max_headers_ideal = work_min_x + width;

            for line in name.lines() {
                let size = self.text_size(line);
                let space = max_width - padding.y;
                let slack =
                    space - size.x + (padding.x * cos).abs() * 2.0 - (padding.y * sin).abs() * 2.0;
                let slack = slack.max(0.0) * align.y * if is_flipped { -1.0 } else { 1.0 };
                let pivot = vec2(-slack, size.y);
                let height = size.y.min(clip_max_x - work_min_x - line_x);
                let next_x = line_x + if is_flipped { -line_step } else { line_step };
                let mut to = vec2(work_min_x, rect.max.y) + along * padding.y;
                if is_flipped {
                    to += along * size.x.min(space);
                    to.x += line_x;
                } else {
                    to.x += next_x;
                }
                line_x = next_x;
                if height <= 0.0 {
                    continue;
                }
                let color = self.color(Col::Text);
                self.note_text(to, line);
                let shown = Rect::new([0.0, 0.0], [space.max(0.0), height]);
                self.draw_list()
                    .with_transform(pivot, label_angle, to - pivot, |p| {
                        p.text(Vec2::ZERO, line).clip_rect(shown).fill(color);
                    });
            }
        }
        let border = self.tables[idx].border_size;
        for place in 0..count {
            let table = &self.tables[idx];
            let column = &table.columns[table.order[place]];
            if column.is_enabled && column.flags.contains(ColumnFlags::ANGLED_HEADER) {
                let from = vec2(column.max_x + border * 0.5, rect.max.y);
                let color = self.table_line_color(table, place);
                self.draw_list().line(from, from + up).stroke(color, border);
            }
        }
        let table = &mut self.tables[idx];
        let last_x = table
            .last_enabled
            .map_or(end_x, |last| table.columns[last].max_x);
        table.angled_extra_width = (end_x - last_x).max(0.0);
        table.names = names;
        // The channel is still that of backgrounds, which the end of the row uses as well.
        let clip = table.column_clip(0);
        self.windows[table.inner].clip_rect = clip;
    }
}
