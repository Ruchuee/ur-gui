//! Lines and backgrounds, and what draw calls a table takes.
//!
//! Each column has its own clip rectangle, and with that it would take a draw call for each cell.
//! So each has a channel of the draw list, which makes that one for each column. Most of the time
//! the content fits anyway: then the clip rectangle does not matter, and the columns can share one.
//!
//! Ported from `imgui_tables.cpp`, "Tables: Drawing".

use super::{ColumnFlags, TableFlags, TableIdx, TableSizing, TableState};
use crate::Ui;
use crate::math::Rect;
use crate::style::Col;

/// Backgrounds of rows and cells, and lines.
pub(super) const CHANNEL_BG0: usize = 0;
/// What widgets draw behind all columns, in rows that do not scroll.
const CHANNEL_BG2_FROZEN: usize = 1;
/// Everything in the cells, with [`TableFlags::NO_CLIP`].
pub(super) const CHANNEL_NO_CLIP: usize = 2;
/// The channels before those of the columns.
const LEADING_CHANNELS: usize = 2;
/// Of a channel that cannot be merged with others.
const NO_GROUP: u8 = u8::MAX;

impl TableState {
    pub(super) fn column_channel(&self, column: usize) -> usize {
        let column = &self.columns[column];
        if self.is_past_frozen {
            column.channel
        } else {
            column.channel_frozen
        }
    }

    pub(super) fn bg2_channel(&self) -> usize {
        if self.is_past_frozen {
            self.bg2_channel_unfrozen
        } else {
            CHANNEL_BG2_FROZEN
        }
    }
}

impl Ui {
    /// Gives each column a channel:
    ///
    /// ```text
    /// 0          lines and backgrounds
    /// 1          background of widgets
    /// 2..        columns that can be seen
    /// ..         the last two again, for the rows that scroll if there are others that do not
    /// the last   columns that cannot be seen
    /// ```
    ///
    /// Ported from `TableSetupDrawChannels`.
    pub(super) fn setup_table_channels(&mut self, idx: TableIdx) {
        let outer_clip = self.windows[self.tables[idx].outer].clip_rect;
        let table = &mut self.tables[idx];
        let is_unclipped = table.flags.contains(TableFlags::NO_CLIP);
        let for_columns = if is_unclipped { 1 } else { table.enabled_count };
        let parts = if table.freeze_rows > 0 { 2 } else { 1 };
        let mut count = 1 + parts + for_columns * parts;
        table.dummy_channel = count;
        if table.columns.iter().any(|column| !column.is_visible) {
            count += 1;
        }
        table
            .splitter
            .split(&mut self.windows[table.inner].draw_list, count);
        // Past all columns of the rows that do not scroll.
        let offset = if table.freeze_rows > 0 {
            for_columns + 1
        } else {
            0
        };
        table.bg2_channel_unfrozen = CHANNEL_BG2_FROZEN + offset;
        let mut next = LEADING_CHANNELS;
        for column in &mut table.columns {
            if column.is_visible {
                column.channel_frozen = next;
                column.channel = next + offset;
                next += usize::from(!is_unclipped);
            } else {
                column.channel_frozen = table.dummy_channel;
                column.channel = table.dummy_channel;
            }
        }

        table.background_clip = table.inner_clip;
        table.bg0_clip = outer_clip;
        table.bg2_clip = table.host_clip;
        // Not for the other one, since what is drawn there is cut off already.
        if table.flags.contains(TableFlags::FIT_WIDTH) {
            table.bg2_clip.max.x = table.bg2_clip.max.x.min(table.inner_clip.max.x);
        }
        if table.flags.contains(TableFlags::EXACT_HEIGHT) {
            table.bg2_clip.max.y = table.bg2_clip.max.y.min(table.inner_clip.max.y);
        }
    }

    /// The colors behind a row, and the line above it. Part of `TableEndRow` in upstream.
    pub(super) fn draw_table_row_background(&mut self, idx: TableIdx) {
        let table = &self.tables[idx];
        let (row, clip) = (table.row, table.background_clip);
        let stripe = || {
            if !table.flags.contains(TableFlags::STRIPED) {
                return None;
            }
            Some(self.color(if table.rows_striped % 2 == 1 {
                Col::TableRowBgAlt
            } else {
                Col::TableRowBg
            }))
        };
        let colors = [row.colors[0].or_else(stripe), row.colors[1]];
        let colors = colors.map(|color| color.filter(|color| !color.is_invisible()));
        let has_line = table.rows_begun > 1 && table.flags.contains(TableFlags::BORDERS_INNER_H);
        let line = has_line.then(|| {
            self.color(if table.was_last_row_header {
                Col::TableBorderStrong
            } else {
                Col::TableBorderLight
            })
        });
        // Below the rows that do not scroll.
        let end_line =
            (table.rows_begun == table.freeze_rows).then(|| self.color(Col::TableBorderStrong));
        let draws = colors != [None; 2]
            || line.is_some()
            || end_line.is_some()
            || !table.cell_colors.is_empty();
        if !draws {
            return;
        }

        let table = &mut self.tables[idx];
        let list = &mut self.windows[table.inner].draw_list;
        if !table.flags.contains(TableFlags::NO_CLIP) {
            // The clip rectangle of the window will be set by the next cell.
            list.set_clip_rect_before_channel(table.bg0_clip);
        }
        table.splitter.set_current(list, CHANNEL_BG0);
        let table = &self.tables[idx];
        let mut p =
            crate::draw::Painter::new(&mut self.windows[table.inner].draw_list, &mut self.shared);

        // Cut off without the help of the renderer, so that it can all be one draw call.
        let rect = Rect::new(
            [table.work_rect.min.x, row.min_y],
            [table.work_rect.max.x, row.max_y],
        )
        .intersect(clip);
        if rect.min.y < rect.max.y {
            for color in colors.into_iter().flatten() {
                p.rect(rect).fill(color);
            }
        }
        for &(column, color) in &table.cell_colors {
            let mut rect = table.cell_rect(column).intersect(clip);
            // Below columns that do not scroll.
            rect.min.x = rect.min.x.max(table.columns[column].clip_x[0]);
            if rect.min.y < rect.max.y && rect.min.x < rect.max.x {
                p.rect(rect).fill(color);
            }
        }
        let [left, right] = table.border_x;
        for (y, color) in [(row.min_y, line), (row.max_y, end_line)] {
            if let Some(color) = color
                && y >= clip.min.y
                && y < clip.max.y
            {
                p.line_h(left, right, y).stroke(color, table.border_size);
            }
        }
    }

    /// Ported from `TableDrawBorders`.
    pub(super) fn draw_table_borders(&mut self, idx: TableIdx) {
        let table = &self.tables[idx];
        let flags = table.flags;
        // The one of the outer window.
        let clip = table.bg0_clip;
        if !flags.intersects(TableFlags::BORDERS) || !clip.overlaps(table.outer_rect) {
            return;
        }
        let strong = self.color(Col::TableBorderStrong);
        let light = self.color(Col::TableBorderLight);

        let table = &mut self.tables[idx];
        let list = &mut self.windows[table.inner].draw_list;
        list.set_clip_rect_before_channel(clip);
        table.splitter.set_current(list, CHANNEL_BG0);

        let table = &self.tables[idx];
        let border = table.border_size;
        // Tables may be much higher than what can be seen.
        let limit = clip.max.y + border * 2.0;
        let mut outer = table.outer_rect;
        outer.max.y = outer.max.y.min(limit);
        let has_outer_h = flags.contains(TableFlags::BORDERS_OUTER_H);
        let mut p =
            crate::draw::Painter::new(&mut self.windows[table.inner].draw_list, &mut self.shared);
        if flags.contains(TableFlags::BORDERS_OUTER) {
            p.rect(outer).stroke(strong, border);
        } else if flags.contains(TableFlags::BORDERS_OUTER_V) {
            for x in [outer.min.x, outer.max.x - border] {
                p.line_v(x, outer.min.y, outer.max.y).stroke(strong, border);
            }
        } else if has_outer_h {
            for y in [outer.min.y, outer.max.y - border] {
                p.line_h(outer.min.x, outer.max.x, y).stroke(strong, border);
            }
        }

        if flags.contains(TableFlags::BORDERS_INNER_V) {
            self.draw_table_inner_lines(idx, limit);
        }

        // Below the last row, if that is not where the table ends.
        let table = &self.tables[idx];
        let (y, clip) = (table.row.max_y, table.background_clip);
        if flags.contains(TableFlags::BORDERS_INNER_H)
            && y < table.outer_rect.max.y - border
            && y >= clip.min.y
            && y < clip.max.y
        {
            let [left, right] = table.border_x;
            self.draw_list()
                .line_h(left, right, y)
                .stroke(light, border);
        }
    }

    /// The lines between columns.
    fn draw_table_inner_lines(&mut self, idx: TableIdx, limit: f32) {
        let table = &self.tables[idx];
        let flags = table.flags;
        let border = table.border_size;
        let outer_h = if flags.contains(TableFlags::BORDERS_OUTER_H) {
            border
        } else {
            0.0
        };
        let top = if table.freeze_rows > 0 {
            table.inner_rect.min.y
        } else {
            table.work_rect.min.y
        };
        let headers = table.instances[table.instance].headers_height;
        let min_y = table.inner_rect.min.y.max(top + table.angled_height) + outer_h;
        let max_y = (table.inner_rect.max.y - outer_h).min(limit);
        let header_max_y = if table.first_row_is_header {
            max_y.min(top + headers)
        } else {
            min_y
        };
        for place in 0..self.tables[idx].order.len() {
            let table = &self.tables[idx];
            let i = table.order[place];
            let column = &table.columns[i];
            if !column.is_enabled {
                continue;
            }
            let is_used = table.hovered_border == Some(i)
                || table.resized == Some(i) && table.is_interacted();
            let mut x = column.max_x;
            let end = table.inner_clip.max.x;
            // The space for the line of the last column is the one of the border.
            if x >= end && x - border <= end {
                x = end;
            }
            if x >= end && !is_used {
                continue;
            }
            // Nobody needs a line on the right of the last column, unless to drag it.
            if column.next_enabled.is_none()
                && !column.can_resize_directly
                && (table.sizing != TableSizing::FixedSame || flags.contains(TableFlags::FIT_WIDTH))
            {
                continue;
            }
            if x <= column.clip_x[0] {
                continue;
            }
            let only_header =
                TableFlags::NO_BORDERS_IN_BODY | TableFlags::NO_BORDERS_IN_BODY_UNTIL_RESIZE;
            let is_full = table.freeze_columns == place + 1
                || !flags.intersects(only_header)
                || is_used && flags.contains(TableFlags::NO_BORDERS_IN_BODY_UNTIL_RESIZE);
            let bottom = if is_full { max_y } else { header_max_y };
            if bottom > min_y {
                let color = self.table_line_color(table, place);
                self.draw_list()
                    .line_v(x, min_y, bottom)
                    .stroke(color, border);
            }
        }
    }

    /// Puts the channels back together, in an order and with clip rectangles that need as few draw
    /// calls as possible.
    ///
    /// Columns whose content has stayed inside of them can share a clip rectangle, with one for
    /// each part of the table that scrolls differently:
    ///
    /// ```text
    ///                    columns that do not scroll   others
    /// rows that do not   group 0                      group 1
    /// other rows         group 2                      group 3
    /// ```
    ///
    /// Ported from `TableMergeDrawChannels`.
    pub(super) fn merge_table_channels(&mut self, idx: TableIdx) {
        let tables = &mut self.tables;
        let mut order = std::mem::take(&mut tables.channel_order);
        let mut groups = std::mem::take(&mut tables.channel_groups);
        let table = &mut tables[idx];
        let list = &mut self.windows[table.inner].draw_list;
        table.splitter.set_current(list, CHANNEL_BG0);
        let count = table.splitter.count();
        order.clear();
        groups.clear();
        groups.resize(count, NO_GROUP);

        let mut clips: [Option<Rect>; 4] = [None; 4];
        let is_unclipped = table.flags.contains(TableFlags::NO_CLIP);
        let (freezes_rows, freezes_columns) = (table.freeze_rows > 0, table.freeze_columns > 0);
        if !is_unclipped {
            for column in table.columns.iter().filter(|column| column.is_visible) {
                let headers = column.content_max_headers;
                // The channel, how far the content reaches, and whether it scrolls vertically.
                let parts = [
                    (
                        column.channel_frozen,
                        column.content_max_frozen.max(headers),
                        false,
                    ),
                    (
                        column.channel,
                        if freezes_rows {
                            column.content_max
                        } else {
                            column.content_max.max(headers)
                        },
                        true,
                    ),
                ];
                let parts = if freezes_rows {
                    &parts[..]
                } else {
                    &parts[1..]
                };
                for &(channel, content_max, is_below) in parts {
                    let fits = column.flags.contains(ColumnFlags::NO_CLIP)
                        || content_max <= column.clip_x[1];
                    let Some(clip) = table.splitter.only_clip_rect(channel).filter(|_| fits) else {
                        continue;
                    };
                    let is_right = !freezes_columns || column.display_order >= table.freeze_columns;
                    let group = usize::from(is_right) + 2 * usize::from(is_below);
                    clips[group] = Some(clips[group].map_or(clip, |all| all.union(clip)));
                    groups[channel] = group as u8;
                }
            }
        }

        if clips == [None; 4] {
            order.extend(1..count);
        } else {
            let host = table.host_clip;
            order.push(CHANNEL_BG2_FROZEN);
            for (group, clip) in clips.iter().enumerate() {
                if let Some(mut clip) = *clip {
                    // Up to the edge, where nothing is, so that it can be the same as that of
                    // what is around the table.
                    let (is_right, is_below) = (group & 1 != 0, group & 2 != 0);
                    if !is_right || !freezes_columns {
                        clip.min.x = clip.min.x.min(host.min.x);
                    }
                    if !is_below || !freezes_rows {
                        clip.min.y = clip.min.y.min(host.min.y);
                    }
                    if is_right && !table.flags.contains(TableFlags::FIT_WIDTH) {
                        clip.max.x = clip.max.x.max(host.max.x);
                    }
                    if is_below && !table.flags.contains(TableFlags::EXACT_HEIGHT) {
                        clip.max.y = clip.max.y.max(host.max.y);
                    }
                    let members = groups.iter().enumerate();
                    for (channel, _) in members.filter(|(_, of)| usize::from(**of) == group) {
                        table.splitter.set_only_clip_rect(channel, clip);
                        order.push(channel);
                    }
                }
                // Behind the rows that scroll.
                if group == 1 && freezes_rows {
                    order.push(table.bg2_channel_unfrozen);
                }
            }
            let is_left = |channel: &usize| {
                groups[*channel] == NO_GROUP
                    && !(freezes_rows && *channel == table.bg2_channel_unfrozen)
            };
            order.extend((LEADING_CHANNELS..count).filter(is_left));
        }
        debug_assert_eq!(order.len(), count - 1);
        table.splitter.merge_in_order(list, order.iter().copied());
        self.tables.channel_order = order;
        self.tables.channel_groups = groups;
    }
}
