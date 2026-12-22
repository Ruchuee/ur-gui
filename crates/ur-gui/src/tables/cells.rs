//! Going from row to row and from cell to cell.
//!
//! Ported from `imgui_tables.cpp`, "Tables: Row changes" and "Tables: Columns changes".

use super::draw::{CHANNEL_BG0, CHANNEL_NO_CLIP};
use super::{Row, TableFlags, TableIdx};
use crate::Ui;
use crate::item::ItemStatus;
use crate::math::{Color, Rect, vec2};
use crate::nav::NavLayer;
use crate::style::Col;

impl Ui {
    /// Starts a new row of the current table. Only necessary if a row should end before the last
    /// column: [`next_column`](Self::next_column) starts rows by itself.
    pub fn next_row(&mut self) {
        self.next_row_with_height(0.0);
    }

    /// Starts a new row that is at least this high, including the padding of the cells.
    ///
    /// Ported from `TableNextRow`.
    pub fn next_row_with_height(&mut self, height: f32) {
        if let Some(idx) = self.expect_table() {
            self.begin_table_row(idx, height, false);
        }
    }

    /// Starts a row that looks like a header, for one with other widgets in it. Fill it with
    /// [`table_header`](Self::table_header).
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, all: &mut bool) {
    /// ui.table("Files", &["Name", "Size"]).show(|ui| {
    ///     ui.next_header_row();
    ///     ui.next_column();
    ///     ui.checkbox("##all", all);
    ///     ui.same_line();
    ///     ui.table_header("Name");
    ///     ui.next_column();
    ///     ui.table_header("Size");
    ///     // ...
    /// });
    /// # }
    /// ```
    ///
    /// To keep it at the top of a table that scrolls, there is
    /// [`Table::freeze_rows`](super::Table::freeze_rows).
    pub fn next_header_row(&mut self) {
        if let Some(idx) = self.expect_table() {
            self.begin_table_row(idx, 0.0, true);
        }
    }

    /// Goes to the next cell of the current table, in a new row after the last column. Returns
    /// whether the column can be seen. If not, its content can be left out, unless it makes the row
    /// higher.
    ///
    /// Ported from `TableNextColumn`.
    pub fn next_column(&mut self) -> bool {
        let Some(idx) = self.expect_table() else {
            return false;
        };
        let table = &self.tables[idx];
        let next = table.column.map_or(0, |column| column + 1);
        if table.is_in_row && next < table.columns.len() {
            self.go_to_cell(idx, next)
        } else {
            self.begin_table_row(idx, 0.0, false);
            self.go_to_cell(idx, 0)
        }
    }

    /// Goes to a certain cell in the current row. Returns whether the column can be seen, as
    /// [`next_column`](Self::next_column) does.
    ///
    /// Ported from `TableSetColumnIndex`.
    pub fn set_column(&mut self, column: usize) -> bool {
        let Some(idx) = self.expect_table() else {
            return false;
        };
        let count = self.tables[idx].columns.len();
        debug_assert!(column < count, "column {column} of {count}");
        if column >= count {
            return false;
        }
        if !self.tables[idx].is_in_row {
            self.begin_table_row(idx, 0.0, false);
        }
        self.go_to_cell(idx, column)
    }

    /// The column that is being added to.
    pub fn column_index(&self) -> Option<usize> {
        self.tables[self.current_table()?].column
    }

    /// The row that is being added to, counted from 0 and including header rows.
    pub fn row_index(&self) -> Option<usize> {
        self.tables[self.current_table()?].rows_begun.checked_sub(1)
    }

    /// The color behind the current row, instead of what the table has there.
    ///
    /// Ported from `TableSetBgColor` with `RowBg0`.
    pub fn set_row_color(&mut self, color: impl Into<Color>) {
        self.set_table_row_color(0, color.into());
    }

    /// A color on top of what is behind the current row, for example to mark it.
    ///
    /// Ported from `TableSetBgColor` with `RowBg1`.
    pub fn tint_row(&mut self, color: impl Into<Color>) {
        self.set_table_row_color(1, color.into());
    }

    fn set_table_row_color(&mut self, layer: usize, color: Color) {
        let color = self.with_opacity(color);
        if let Some(idx) = self.expect_table() {
            self.tables[idx].row.colors[layer] = Some(color);
        }
    }

    /// The color behind the current cell.
    ///
    /// Ported from `TableSetBgColor` with `CellBg`.
    pub fn set_cell_color(&mut self, color: impl Into<Color>) {
        let color = self.with_opacity(color.into());
        if let Some(idx) = self.expect_table()
            && let Some(column) = self.tables[idx].column
        {
            self.set_table_cell_color(idx, column, color);
        }
    }

    pub(super) fn set_table_cell_color(&mut self, idx: TableIdx, column: usize, color: Color) {
        // How high the row is will only be known at its end.
        let table = &mut self.tables[idx];
        if table.row.min_y > table.inner_clip.max.y || !table.columns[column].is_visible {
            return;
        }
        match table.cell_colors.last_mut() {
            Some((last, value)) if *last == column => *value = color,
            _ => table.cell_colors.push((column, color)),
        }
    }

    fn go_to_cell(&mut self, idx: TableIdx, column: usize) -> bool {
        if self.tables[idx].column != Some(column) {
            self.end_table_cell(idx);
            self.begin_table_cell(idx, column);
        }
        self.tables[idx].columns[column].is_wanted
    }

    /// Ported from `TableNextRow` and `TableBeginRow`.
    pub(super) fn begin_table_row(&mut self, idx: TableIdx, height: f32, is_header: bool) {
        self.end_table_row(idx);
        let padding_y = self.style.cell_padding.y;
        let header_color = is_header.then(|| self.color(Col::TableHeaderBg));
        let table = &mut self.tables[idx];
        let window = &mut self.windows[table.inner];
        let mut top = table.row.max_y;
        // Rows that do not scroll are at the top of what can be seen.
        if table.rows_begun == 0 && table.freeze_rows > 0 {
            top = table.outer_rect.min.y;
        }
        let height = self.grid.round1(height);
        table.was_last_row_header = table.row.is_header;
        table.row = Row {
            min_y: top,
            max_y: top + height.max(padding_y * 2.0),
            min_height: height,
            padding_y,
            baseline: 0.0,
            indent: window.layout.indent - table.host_indent,
            is_header,
            colors: [header_color, None],
        };
        table.first_row_is_header |= table.rows_begun == 0 && is_header;
        table.rows_begun += 1;
        table.column = None;
        table.cell_colors.clear();
        table.is_in_row = true;

        // With this, `same_line` works across cells: it goes on in the line of the last one.
        let layout = &mut window.layout;
        layout.cursor.y = top;
        layout.previous_cursor = vec2(layout.cursor.x, top + padding_y);
        layout.line_height = 0.0;
        layout.previous_line_height = 0.0;
        layout.baseline = 0.0;
        layout.previous_baseline = 0.0;
        layout.is_same_line = false;
        layout.is_cursor_set = false;
        layout.cursor_max.y = top;
        // Until there is a cell.
        window.skip_items = true;
    }

    /// Does nothing between two rows.
    ///
    /// Ported from `TableEndRow`.
    pub(crate) fn end_table_row(&mut self, idx: TableIdx) {
        if !self.tables[idx].is_in_row {
            return;
        }
        self.end_table_cell(idx);
        self.end_captured_row();
        let table = &mut self.tables[idx];
        table.is_in_row = false;
        table.column = None;
        let window = &mut self.windows[table.inner];
        window.layout.cursor.y = table.row.max_y;
        window.layout.column_offset = 0.0;
        window.layout.column_align = 0.0;
        window.skip_items = true;

        let Row { min_y, max_y, .. } = table.row;
        if table.row.is_header && (table.rows_begun == 1 || table.was_last_row_header) {
            table.current_instance().headers_height += max_y - min_y;
        }
        let clip = table.inner_clip;
        if max_y >= clip.min.y && min_y <= clip.max.y {
            if table.hovered_column.is_some()
                && self
                    .input
                    .mouse_pos()
                    .is_some_and(|mouse| mouse.y >= min_y && mouse.y < max_y)
            {
                let row = table.rows_begun - 1;
                table.current_instance().hovered_row_next.get_or_insert(row);
            }
            self.draw_table_row_background(idx);
        }

        let table = &mut self.tables[idx];
        if !table.row.is_header {
            table.rows_striped += 1;
        }
        if table.rows_begun == table.freeze_rows_wanted {
            self.end_frozen_rows(idx);
        }
    }

    /// From here on, rows scroll.
    fn end_frozen_rows(&mut self, idx: TableIdx) {
        let table = &mut self.tables[idx];
        let window = &mut self.windows[table.inner];
        let border = table.border_size;
        let bottom = (table.row.max_y + border).max(table.inner_clip.min.y);
        let height = bottom - table.outer_rect.min.y;
        table.current_instance().frozen_height = height;
        if table.rows_begun != table.freeze_rows {
            return;
        }
        table.is_past_frozen = true;
        let clip = table.inner_clip;
        let top = bottom.min(clip.max.y);
        table.background_clip.min.y = top;
        table.background_clip.max.y = clip.max.y;
        table.bg2_clip.min.y = top;
        table.bg2_clip.max.y = clip.max.y;

        // Back to where the row would be if it had scrolled.
        let height = table.row.max_y - table.row.min_y;
        let scrolled = table.work_rect.min.y + table.row.max_y - table.outer_rect.min.y;
        table.row.max_y = scrolled;
        table.row.min_y = scrolled - height;
        window.layout.cursor.y = scrolled;
        // The clipper looks at it before the next cell begins.
        window.clip_rect.min.y = top;
        window.clip_rect.max.y = clip.max.y;
    }

    /// Ported from `TableBeginCell`.
    fn begin_table_cell(&mut self, idx: TableIdx, column: usize) {
        let table = &mut self.tables[idx];
        let clip = table.column_clip(column);
        table.column = Some(column);
        let state = &table.columns[column];
        let window = &mut self.windows[table.inner];
        let mut x = state.work_min_x;
        if state.indents {
            x += table.row.indent;
        }

        let layout = &mut window.layout;
        layout.cursor = vec2(x, table.row.min_y + table.row.padding_y);
        layout.cursor_max.x = x;
        layout.column_offset = x - window.pos.x - layout.indent;
        layout.column_align = state.align;
        layout.previous_cursor.x = x;
        layout.baseline = table.row.baseline;
        layout.is_same_line = false;
        layout.nav_layer = if table.is_past_frozen {
            table.nav_layer
        } else {
            // Reached with Alt, like a menu bar, since the arrow keys scroll the other rows.
            NavLayer::Menu
        };
        layout.default_item_width = match state.item_width {
            Some(width) => width,
            None => self.grid.floor1(state.width_given * 0.65),
        };
        window.work_rect.min = vec2(state.work_min_x, layout.cursor.y);
        window.work_rect.max.x = state.work_max_x;

        let skips = state.skips_items;
        window.skip_items = skips;
        window.clip_rect = clip;
        window.draw_list.set_clip_rect_before_channel(clip);
        let channel = if table.flags.contains(TableFlags::NO_CLIP) {
            CHANNEL_NO_CLIP
        } else {
            table.column_channel(column)
        };
        table.splitter.set_current(&mut window.draw_list, channel);
        if skips {
            self.items.last.id = None;
            self.items.last.status = ItemStatus::empty();
        } else {
            self.begin_captured_cell();
        }
    }

    /// Ported from `TableEndCell`.
    pub(crate) fn end_table_cell(&mut self, idx: TableIdx) {
        let table = &mut self.tables[idx];
        let Some(column) = table.column else {
            return;
        };
        let layout = &self.windows[table.inner].layout;
        let state = &mut table.columns[column];
        // This is how the width of the content is found out.
        let max = if table.row.is_header {
            &mut state.content_max_headers
        } else if table.is_past_frozen {
            &mut state.content_max
        } else {
            &mut state.content_max_frozen
        };
        *max = max.max(layout.cursor_max.x);
        if table.row.is_header {
            // Upstream leaves out what is in a header besides the name.
            state.content_max_headers_ideal =
                state.content_max_headers_ideal.max(layout.cursor_max.x);
        }
        if state.is_enabled {
            let bottom = layout.cursor_max.y + table.row.padding_y;
            table.row.max_y = table.row.max_y.max(bottom);
        }
        // All cells of a row have their text on the same line.
        table.row.baseline = table.row.baseline.max(layout.previous_baseline);
    }

    /// For the clipper: ends the current row. Returns whether the next one does not scroll.
    pub(crate) fn end_row_for_clipper(&mut self) -> bool {
        let Some(idx) = self.current_table() else {
            return false;
        };
        self.end_table_row(idx);
        !self.tables[idx].is_past_frozen
    }

    /// For the clipper: goes to where the cursor is, `count` rows further down.
    pub(crate) fn skip_rows_for_clipper(&mut self, count: usize) {
        let Some(idx) = self.current_table() else {
            return;
        };
        let y = self.cursor_pos().y;
        let table = &mut self.tables[idx];
        table.rows_begun += count;
        table.rows_striped += count;
        table.row.max_y = y;
    }

    /// Lets a widget use the width of all columns, behind them. Returns what has to be given to
    /// [`leave_table_background`](Self::leave_table_background) after that.
    ///
    /// Ported from `TablePushBackgroundChannel`.
    pub(crate) fn enter_table_background(&mut self) -> Option<Rect> {
        let idx = self.current_table()?;
        let table = &mut self.tables[idx];
        let window = &mut self.windows[table.inner];
        let previous = std::mem::replace(&mut window.clip_rect, table.bg2_clip);
        window
            .draw_list
            .set_clip_rect_before_channel(table.bg2_clip);
        let channel = table.bg2_channel();
        table.splitter.set_current(&mut window.draw_list, channel);
        Some(previous)
    }

    pub(crate) fn leave_table_background(&mut self, previous: Rect) {
        let Some(idx) = self.current_table() else {
            return;
        };
        let window = &mut self.windows[self.tables[idx].inner];
        window.clip_rect = previous;
        window.draw_list.set_clip_rect_before_channel(previous);
        let table = &mut self.tables[idx];
        let channel = match table.column {
            _ if table.flags.contains(TableFlags::NO_CLIP) => CHANNEL_NO_CLIP,
            Some(column) => table.column_channel(column),
            None => CHANNEL_BG0,
        };
        table.splitter.set_current(&mut window.draw_list, channel);
    }

    /// Runs `content` with what it draws going to a column of the current table, for lines that go
    /// on over several rows.
    ///
    /// Ported from `TablePushColumnChannel`.
    pub(crate) fn with_table_column_channel(
        &mut self,
        column: Option<usize>,
        content: impl FnOnce(&mut Self),
    ) {
        let (Some(idx), Some(column)) = (self.current_table(), column) else {
            content(self);
            return;
        };
        if self.tables[idx].flags.contains(TableFlags::NO_CLIP) {
            content(self);
            return;
        }
        let previous = self.windows[self.tables[idx].inner].clip_rect;
        let table = &mut self.tables[idx];
        let window = &mut self.windows[table.inner];
        let clip = table.column_clip(column);
        window.clip_rect = clip;
        window.draw_list.set_clip_rect_before_channel(clip);
        let channel = table.column_channel(column);
        table.splitter.set_current(&mut window.draw_list, channel);
        content(self);
        self.leave_table_background(previous);
    }

    /// From the left to the right of all columns of the current table, for items that belong to a
    /// row.
    pub(crate) fn table_span(&self) -> Option<[f32; 2]> {
        self.current_table().map(|idx| self.tables[idx].span())
    }

    /// Where the current column begins and ends, including the padding.
    pub(crate) fn current_column_range(&self) -> Option<[f32; 2]> {
        let table = &self.tables[self.current_table()?];
        let column = &table.columns[table.column?];
        Some([column.min_x, column.max_x])
    }

    /// The lower end of the current row, as far as it is known.
    pub(crate) fn table_row_bottom(&self) -> Option<f32> {
        self.current_table().map(|idx| self.tables[idx].row.max_y)
    }

    /// How far text of this width has to be moved to where the column wants it.
    pub(crate) fn column_align_offset(&self, width: f32) -> f32 {
        let window = &self.windows[self.current_window()];
        let layout = &window.layout;
        if layout.column_align == 0.0 || layout.is_same_line {
            return 0.0;
        }
        let free = (window.work_rect.max.x - layout.cursor.x - width).max(0.0);
        self.grid.floor1(free * layout.column_align)
    }
}
