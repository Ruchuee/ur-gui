//! What happens before the first row of a table and after the last one.
//!
//! Ported from `imgui_tables.cpp`, "Tables: Main code".

use super::builder::TableOptions;
use super::draw::{CHANNEL_BG0, CHANNEL_NO_CLIP};
use super::{Instance, Row, TableFlags, TableIdx, TableSizing, TableState};
use crate::Ui;
use crate::context::MouseCursor;
use crate::debug::log;
use crate::id::Id;
use crate::input::MouseButton;
use crate::item::HoveredFlags;
use crate::layout::LayoutState;
use crate::math::{Color, Rect, Vec2, vec2};
use crate::nav::NavLayer;
use crate::style::Col;
use crate::widgets::ButtonFlags;
use crate::window::{WindowFlags, WindowIdx};

/// How close to a line between two columns the mouse has to be to resize.
const RESIZE_HALF_WIDTH: f32 = 4.0;
/// The line is only highlighted after the mouse has been there for this long, since it crosses many
/// of them.
const RESIZE_FEEDBACK_DELAY: f32 = 0.06;

/// What the window that a table is in has to get back.
#[derive(Debug)]
struct Host {
    layout: LayoutState,
    work_rect: Rect,
    clip_rect: Rect,
    skip_items: bool,
    /// How many IDs of the table are on the stack.
    ids: usize,
}

fn shrink(rect: Rect, [before, after]: [Vec2; 2]) -> Rect {
    let min = rect.min + before;
    Rect::new(min, (rect.max - after).max(min))
}

impl Ui {
    /// Fills in what the application has left open, and removes what does not go together.
    ///
    /// Ported from `TableFixFlags`.
    pub(super) fn fix_table_options(
        &self,
        options: &mut TableOptions<'_>,
        outer: WindowIdx,
    ) -> TableSizing {
        let window = &self.windows[outer];
        let flags = &mut options.flags;
        let sizing = options.sizing.unwrap_or_else(|| {
            let fits = window.flags.contains(WindowFlags::ALWAYS_AUTO_RESIZE);
            if flags.contains(TableFlags::SCROLL_X) || fits {
                TableSizing::FixedFit
            } else {
                TableSizing::StretchSame
            }
        });
        if sizing == TableSizing::FixedSame {
            *flags |= TableFlags::NO_KEEP_COLUMNS_VISIBLE;
        }
        // Otherwise there would be nothing to drag.
        if flags.contains(TableFlags::RESIZABLE) {
            *flags |= TableFlags::BORDERS_INNER_V;
        }
        if flags.intersects(TableFlags::SCROLL_X | TableFlags::SCROLL_Y) {
            *flags -= TableFlags::FIT_WIDTH | TableFlags::EXACT_HEIGHT;
        }
        if flags.contains(TableFlags::NO_BORDERS_IN_BODY_UNTIL_RESIZE) {
            *flags -= TableFlags::NO_BORDERS_IN_BODY;
        }
        let changeable = TableFlags::RESIZABLE
            | TableFlags::HIDEABLE
            | TableFlags::REORDERABLE
            | TableFlags::SORTABLE;
        let root = &self.windows[window.root];
        if !flags.intersects(changeable) || root.flags.contains(WindowFlags::NO_SAVED_SETTINGS) {
            *flags |= TableFlags::NO_SAVED_SETTINGS;
        }
        sizing
    }

    /// Finds the table and which one of those with the same ID it is. Returns that along with the
    /// ID that it has in that case, and whether it has only now been made to scroll.
    pub(super) fn start_table(
        &mut self,
        id: Id,
        name: &str,
        flags: TableFlags,
        outer: WindowIdx,
    ) -> (TableIdx, Id, bool) {
        let windows = &self.windows;
        let idx = self.tables.get_or_create(id, outer, || {
            let name = crate::id::visible_label(name);
            format!("{}/{name}", windows[outer].name)
        });
        let frame = self.frame_count;
        let table = &mut self.tables[idx];
        table.instance = if table.last_frame_active == frame {
            table.instance + 1
        } else {
            0
        };
        let instance_id = match table.instance {
            0 => id,
            instance => id.child("##Instances").key(instance),
        };
        if table.instances.len() <= table.instance {
            table.instances.push(Instance::new(instance_id));
        }
        if table.last_frame_active + 1 < frame {
            table.has_active = false;
        }
        table.last_frame_active = frame;
        table.last_time_active = self.time;
        table.is_compacted = false;
        let scroll = TableFlags::SCROLL_X | TableFlags::SCROLL_Y;
        let starts_scrolling = !table.flags.intersects(scroll) && flags.intersects(scroll);
        table.outer = outer;
        (idx, instance_id, starts_scrolling)
    }

    /// The table itself, in the window that its rows are in.
    pub(super) fn table_content<R>(
        &mut self,
        idx: TableIdx,
        options: &mut TableOptions<'_>,
        sizing: TableSizing,
        outer_rect: Rect,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let host = self.begin_table(idx, options, sizing, outer_rect);
        self.update_table_layout(idx, options);
        if options.has_headers {
            self.table_headers();
        }
        let result = content(self);
        self.end_table(idx, host);
        result
    }

    /// Ported from the second half of `BeginTableEx`.
    fn begin_table(
        &mut self,
        idx: TableIdx,
        options: &TableOptions<'_>,
        sizing: TableSizing,
        outer_rect: Rect,
    ) -> Host {
        let inner = self.current_window();
        let splitter = self.tables.splitters.pop().unwrap_or_default();
        let border = self.grid.length(1.0);
        let padding = self.style.cell_padding.x;
        let min_width = self.style.frame_padding.x.max(1.0);

        let table = &mut self.tables[idx];
        table.splitter = splitter;
        let window = &mut self.windows[inner];
        let had = table.flags;
        let flags = options.flags;
        table.flags = flags;
        table.sizing = sizing;
        table.inner = inner;
        table.menu.has_entries = options.menu.is_some();
        table.given_inner_width = options.inner_width;
        table.outer_rect = outer_rect;
        table.work_rect = outer_rect;
        table.inner_rect = outer_rect;
        if table.instance == 0 {
            table.has_scrollbar_y = [false, table.has_scrollbar_y[0]];
        }
        if table.scrolls() {
            table.work_rect = window.work_rect;
            table.inner_rect = window.inner_rect;
            table.has_scrollbar_y[0] |= window.has_scrollbar[1];
        }

        let host = Host {
            work_rect: window.work_rect,
            clip_rect: window.clip_rect,
            skip_items: window.skip_items,
            ids: 1 + usize::from(table.instance > 0),
            layout: std::mem::take(&mut window.layout),
        };
        let mut layout = LayoutState {
            table: Some(idx),
            nav_clips_x: true,
            is_horizontal: false,
            line_height: 0.0,
            previous_line_height: 0.0,
            baseline: 0.0,
            previous_baseline: 0.0,
            is_same_line: false,
            group_offset: 0.0,
            item_width: None,
            children: Vec::new(),
            tree: Default::default(),
            ..host.layout
        };
        // The nodes and child windows around it go on.
        let mut host = host;
        layout.children = std::mem::take(&mut host.layout.children);
        layout.tree = std::mem::take(&mut host.layout.tree);
        table.host_indent = layout.indent;
        table.nav_layer = layout.nav_layer;
        window.layout = layout;
        window.ids.push(table.id);
        if table.instance > 0 {
            window.ids.push(table.instances[table.instance].id);
        }

        // Lines must not be covered by the content. Scrollbars are next to them already.
        let has = |flag: TableFlags| if flags.contains(flag) { border } else { 0.0 };
        let (outer_v, outer_h) = (
            has(TableFlags::BORDERS_OUTER_V),
            has(TableFlags::BORDERS_OUTER_H),
        );
        let bars = if table.scrolls() {
            window.scrollbar_sizes
        } else {
            Vec2::ZERO
        };
        table.border_size = border;
        table.outer_border = [
            vec2(outer_v, outer_h),
            vec2(
                if bars.x > 0.0 { 0.0 } else { outer_v },
                if bars.y > 0.0 { 0.0 } else { outer_h },
            ),
        ];
        table.host_clip = window.clip_rect;
        let mut clip = if table.scrolls() {
            table.host_clip = shrink(table.host_clip, table.outer_border);
            window.clip_rect
        } else {
            shrink(table.work_rect, table.outer_border)
        };
        clip = clip.intersect(table.work_rect).clamped_to(table.host_clip);
        if !flags.contains(TableFlags::EXACT_HEIGHT) {
            clip.max.y = table.host_clip.max.y;
        }
        clip.max = clip.max.max(clip.min);
        table.inner_clip = clip;

        // ```text
        // no padding           Content       pad       Content
        // PAD_OUTER_X    | pad Content       pad       Content pad |
        // lines inside         Content pad    |    pad Content
        // both           | pad Content pad    |    pad Content pad |
        // ```
        let pads_outside = !flags.contains(TableFlags::NO_PAD_OUTER_X)
            && flags.intersects(TableFlags::PAD_OUTER_X | TableFlags::BORDERS_OUTER_V);
        let inside = if flags.contains(TableFlags::NO_PAD_INNER_X) {
            0.0
        } else {
            padding
        };
        let has_lines = flags.contains(TableFlags::BORDERS_INNER_V);
        let spacing = if has_lines { 0.0 } else { inside };
        table.cell_spacing = [spacing + has(TableFlags::BORDERS_INNER_V), spacing];
        table.cell_padding = if has_lines { inside } else { 0.0 };
        let outside = if pads_outside { padding } else { 0.0 };
        table.outer_padding = outer_v + outside - table.cell_padding;
        table.min_column_width = min_width;

        table.row = Row {
            min_y: table.work_rect.min.y,
            max_y: table.work_rect.min.y,
            ..Row::default()
        };
        table.rows_begun = 0;
        table.rows_striped = 0;
        table.is_in_row = false;
        table.was_last_row_header = false;
        table.first_row_is_header = false;
        table.column = None;
        table.angled_extra_width = 0.0;

        // What the user has done has to be undone if they could not do that any more.
        if had.contains(TableFlags::REORDERABLE) && !flags.contains(TableFlags::REORDERABLE) {
            table.resets_order = true;
        }
        table.set_columns(options.columns);
        if self.tables[idx].is_initializing || self.tables[idx].loads_settings {
            self.init_table_columns(idx);
        }

        let window = &mut self.windows[inner];
        let table = &mut self.tables[idx];
        let header_rows = if options.has_headers && !flags.contains(TableFlags::NO_FREEZE_HEADERS) {
            1 + usize::from(table.has_angled_headers())
        } else {
            0
        };
        table.freeze_rows_wanted = if flags.contains(TableFlags::SCROLL_Y) {
            options.freeze_rows + header_rows
        } else {
            0
        };
        table.freeze_columns_wanted = if flags.contains(TableFlags::SCROLL_X) {
            options.freeze_columns.min(table.columns.len())
        } else {
            0
        };
        let frozen = |scroll: f32, wanted: usize| if scroll != 0.0 { wanted } else { 0 };
        table.freeze_rows = frozen(window.scroll.y, table.freeze_rows_wanted);
        table.freeze_columns = frozen(window.scroll.x, table.freeze_columns_wanted);
        table.is_past_frozen = table.freeze_rows == 0;

        // Until there is a row.
        window.skip_items = true;
        host
    }

    /// Gives new columns what they start out with, or what was saved.
    fn init_table_columns(&mut self, idx: TableIdx) {
        let everything = TableFlags::RESIZABLE
            | TableFlags::REORDERABLE
            | TableFlags::HIDEABLE
            | TableFlags::SORTABLE;
        for i in 0..self.tables[idx].columns.len() {
            if self.tables[idx].columns[i].is_just_created {
                self.tables[idx].init_column(i, everything);
                let width = self.table_header_width(idx, i);
                self.tables[idx].columns[i].width_auto = width;
            }
        }
        let table = &mut self.tables[idx];
        if std::mem::take(&mut table.loads_settings)
            && !table.flags.contains(TableFlags::NO_SAVED_SETTINGS)
            && let Some(settings) = self.settings.tables.get(table.id)
        {
            table.apply_settings(settings);
            log!(self, TABLES, "{} gets its settings back", table.name);
        }
        table.is_initializing = false;
        table.fix_order();
    }

    /// Ported from `TableUpdateLayout`.
    fn update_table_layout(&mut self, idx: TableIdx, options: &mut TableOptions<'_>) {
        let grid = self.grid;
        let has_active = self.items.active.is_some();
        let table = &mut self.tables[idx];
        table.grid = grid;
        let mut has_changed = table.apply_queued_requests(has_active);
        has_changed |= table
            .columns
            .iter()
            .any(|column| column.is_user_enabled != column.is_user_enabled_next);
        // With a larger font, the columns get wider as well.
        let size = self.font.size;
        if table.reference_size != 0.0 && table.reference_size != size {
            let factor = size / table.reference_size;
            for column in &mut table.columns {
                column.width_request = column.width_request.map(|width| width * factor);
            }
        }
        table.reference_size = size;
        table.size_columns();
        let saves = has_changed && !table.flags.contains(TableFlags::NO_SAVED_SETTINGS);

        let inner = table.inner;
        // Another table with the same ID may have a scrollbar where this one has none.
        let has_scrollbar = self.windows[inner].has_scrollbar[1];
        let removed = if table.has_scrollbar_y[1] && table.scrolls() && !has_scrollbar {
            self.style.scrollbar_size
        } else {
            0.0
        };
        let fills_visible =
            table.flags.contains(TableFlags::SCROLL_X) && table.given_inner_width == 0.0;
        let width = if fills_visible {
            table.inner_clip.width()
        } else {
            table.work_rect.width()
        };
        table.share_width((width - removed).max(1.0), grid);
        if saves {
            self.mark_settings_dirty();
        }

        // Also while something else is used, such as a button in the table.
        let table = &mut self.tables[idx];
        let instance = &mut table.instances[table.instance];
        instance.hovered_row = instance.hovered_row_next.take();
        let mut hit = table.outer_rect;
        hit.max.y = hit.max.y.max(hit.min.y + instance.outer_height);
        let hit = hit.intersect(self.windows[inner].clip_rect);
        let mouse = self.input.mouse_pos().filter(|_| {
            self.windows.hovered == Some(inner)
                && self.input.mouse_is_in(hit, self.style.touch_extra_padding)
                && self.is_content_hoverable(inner, HoveredFlags::empty())
        });
        let wants_all = self.is_capturing();
        let table = &mut self.tables[idx];
        let mouse_x = mouse.map(|mouse| {
            // Names at an angle are above other columns than their own.
            let bottom = table.outer_rect.min.y + table.angled_height;
            if mouse.y < bottom {
                mouse.x + (bottom - mouse.y) * table.angled_slope
            } else {
                mouse.x
            }
        });
        table.hovered_border = None;
        table.place_columns(grid, mouse_x, wants_all);
        if !table.columns.iter().any(|column| column.can_resize) {
            table.flags -= TableFlags::RESIZABLE;
        }
        table.active_was_before = self.items.active_alive.is_some();

        let window = &mut self.windows[inner];
        let bottom = if table.flags.contains(TableFlags::EXACT_HEIGHT) {
            table.outer_rect.max.y
        } else if table.flags.contains(TableFlags::SCROLL_Y) {
            window.content_region.max.y
        } else {
            window.content_region.max.y.max(table.outer_rect.max.y)
        };
        let bottom = bottom - self.style.cell_padding.y;
        let work = &mut window.work_rect;
        work.max.y = bottom.min(work.max.y).max(work.min.y);

        self.setup_table_channels(idx);
        if self.tables[idx].flags.contains(TableFlags::RESIZABLE) {
            self.update_table_borders(idx);
        }

        let has_active = self.items.active.is_some();
        let is_dragging = self.drag_drop.is_active();
        let table = &mut self.tables[idx];
        table.current_instance().headers_height = 0.0;
        table.highlighted_header =
            if table.menu.is_open && table.menu.column.is_some() && table.is_interacted() {
                table.menu.column
            } else if table.flags.contains(TableFlags::HIGHLIGHT_HOVERED_COLUMN)
                && table.hovered_border.is_none()
                && (!has_active || table.has_active || is_dragging)
            {
                table
                    .hovered_column
                    .filter(|column| *column < table.columns.len())
            } else {
                None
            };

        self.show_table_menu(idx, &mut options.menu);
        let table = &mut self.tables[idx];
        table.update_sort();

        // What scrolls to an item has to know what is in front of it.
        let frozen_x = table
            .freeze_columns_wanted
            .checked_sub(1)
            .map_or(0.0, |last| {
                table.columns[table.order[last]].max_x - table.outer_rect.min.x
            });
        let window = &mut self.windows[inner];
        if table.scrolls() {
            let frozen_y = if table.freeze_rows_wanted > 0 {
                table.instances[table.instance].frozen_height
            } else {
                0.0
            };
            window.frozen_size = vec2(frozen_x, frozen_y);
        }
        self.unclip_table_columns(idx);

        let table = &self.tables[idx];
        let window = &mut self.windows[inner];
        window.clip_rect = table.inner_clip;
        window
            .draw_list
            .set_clip_rect_before_channel(table.inner_clip);
        let channel = if table.flags.contains(TableFlags::NO_CLIP) {
            CHANNEL_NO_CLIP
        } else {
            CHANNEL_BG0
        };
        let table = &mut self.tables[idx];
        table
            .splitter
            .set_current(&mut self.windows[inner].draw_list, channel);
    }

    /// While a box is dragged in a list, what it reaches is needed even if it cannot be seen.
    ///
    /// Ported from `TableApplyExternalUnclipRect`.
    pub(crate) fn unclip_table_columns(&mut self, idx: TableIdx) {
        let table = &mut self.tables[idx];
        if !self.multi_select.is_box_active_in(table.inner) {
            return;
        }
        let Some(rect) = self.multi_select.unclipped_rect() else {
            return;
        };
        for column in table.columns.iter_mut().filter(|column| column.is_enabled) {
            column.is_wanted |= rect.min.x < column.max_x && rect.max.x > column.min_x;
        }
    }

    /// Lets the user drag the lines between columns. That changes the width at the end of the
    /// table.
    ///
    /// Ported from `TableUpdateBorders`.
    fn update_table_borders(&mut self, idx: TableIdx) {
        let half_width = self.grid.floor1(RESIZE_HALF_WIDTH);
        let table = &self.tables[idx];
        // How high the table is will only be known at its end.
        let instance = table.instances[table.instance];
        let top = if table.freeze_rows > 0 {
            table.outer_rect.min.y
        } else {
            table.work_rect.min.y
        } + table.angled_height;
        let bottom = if table.flags.contains(TableFlags::NO_BORDERS_IN_BODY) {
            top + instance.headers_height
        } else {
            let height = instance.outer_height - table.angled_height;
            table.outer_rect.max.y.max(top + height)
        };
        for place in 0..self.tables[idx].order.len() {
            let table = &self.tables[idx];
            let i = table.order[place];
            let column = &table.columns[i];
            let is_there = column.is_enabled
                && column.can_resize_directly
                && (column.is_visible || table.resized_previous == Some(i));
            if !is_there || bottom <= top {
                continue;
            }
            let x = column.max_x;
            let id = instance.id.key(("resize", i));
            let rect = Rect::new([x - half_width, top], [x + half_width, bottom]);
            self.item_add_no_nav(rect, id);
            let button = self.button_behavior(
                rect,
                id,
                ButtonFlags::FLATTEN_CHILDREN
                    | ButtonFlags::ON_CLICK
                    | ButtonFlags::ON_DOUBLE_CLICK
                    | ButtonFlags::KEEP_FOCUSED_ITEM,
            );
            let mut is_held = button.held;
            if button.pressed && self.input.is_mouse_double_clicked(MouseButton::Left) {
                self.tables[idx].fit_column(i);
                self.clear_active_id();
                is_held = false;
            }
            let hovered_time = self.items.hovered_time;
            let table = &mut self.tables[idx];
            if is_held {
                if table.resized_previous.is_none() {
                    // Or the content would move away from below the mouse.
                    table.resize_content_max = table
                        .last_enabled
                        .map_or(f32::MIN, |last| table.columns[last].max_x);
                }
                table.resized = Some(i);
                table.interacted = table.instance;
            }
            if is_held || button.hovered && hovered_time > RESIZE_FEEDBACK_DELAY {
                table.hovered_border = Some(i);
                self.cursor = MouseCursor::ResizeHorizontal;
            } else if button.hovered {
                self.repaint.after(RESIZE_FEEDBACK_DELAY - hovered_time);
            }
        }
    }

    /// Ported from `EndTable`, up to what is done in the window that a scrolling table is in.
    fn end_table(&mut self, idx: TableIdx, host: Host) {
        self.end_table_row(idx);
        self.open_table_menu_in_body(idx);
        let grid = self.grid;

        let table = &mut self.tables[idx];
        let window = &mut self.windows[table.inner];
        // The height of rows is not rounded.
        let bottom = grid.round1(table.row.max_y + grid.pixel() * 0.49);
        let children = std::mem::take(&mut window.layout.children);
        let tree = std::mem::take(&mut window.layout.tree);
        window.layout = LayoutState {
            children,
            tree,
            ..host.layout
        };
        if table.scrolls() {
            window.layout.cursor_max.y = bottom;
        } else if !table.flags.contains(TableFlags::EXACT_HEIGHT) {
            table.outer_rect.max.y = table.outer_rect.max.y.max(bottom);
            table.inner_rect.max.y = table.outer_rect.max.y;
        }
        table.work_rect.max.y = table.work_rect.max.y.max(table.outer_rect.max.y);
        table.row.max_y = bottom;
        let height = table.outer_rect.height();
        table.current_instance().outer_height = height;

        if table.flags.contains(TableFlags::SCROLL_X) {
            let mut max_x = window.layout.cursor_max.x;
            if let Some(last) = table.last_enabled {
                let border = table.outer_border[0].x;
                let end = table.columns[last].work_max_x + table.cell_padding;
                max_x = max_x.max(end + table.outer_padding - border);
            }
            if table.resized.is_some() {
                max_x = max_x.max(table.resize_content_max);
            }
            window.layout.cursor_max.x = max_x + table.angled_extra_width;
        }

        self.draw_table_borders(idx);
        self.merge_table_channels(idx);

        let table = &mut self.tables[idx];
        let window = &mut self.windows[table.inner];
        window.clip_rect = host.clip_rect;
        window.draw_list.set_clip_rect(host.clip_rect);
        table.find_auto_fit_width();
        self.follow_resized_column(idx);

        // Applied in the next frame.
        let table = &mut self.tables[idx];
        if let Some(column) = table.resized
            && table.is_interacted()
        {
            let mouse_x = self.input.last_mouse_pos().x;
            let end = mouse_x - self.items.active_click_offset.x + grid.floor1(RESIZE_HALF_WIDTH);
            let start = table.columns[column].min_x;
            let around = table.cell_spacing[0] + table.cell_padding * 2.0;
            table.resized_width = Some(grid.floor1(end - start - around));
        }
        table.has_active = self.items.active_alive.is_some() && !table.active_was_before;

        let splitter = std::mem::take(&mut table.splitter);
        self.tables.splitters.push(splitter);
        let window = &mut self.windows[self.tables[idx].inner];
        let ids = window.ids.len() - host.ids;
        window.ids.truncate(ids);
        window.work_rect = host.work_rect;
        window.skip_items = host.skip_items;
        // The keyboard can enter it even if it is empty.
        if self.tables[idx].scrolls() {
            window.nav.layers |= 1 << NavLayer::Main as u8;
        }
    }

    /// Scrolls so that a column can still be seen after it was resized.
    fn follow_resized_column(&mut self, idx: TableIdx) {
        let table = &self.tables[idx];
        if !table.flags.contains(TableFlags::SCROLL_X) {
            return;
        }
        let window = &mut self.windows[table.inner];
        let Some(column) = table.resized_previous else {
            return;
        };
        if table.resized.is_some() || !window.has_scrollbar[0] || !table.is_interacted() {
            return;
        }
        let kept = table.min_column_width + table.cell_padding * 2.0;
        let end = table.columns[column].max_x;
        let visible = table.inner_clip;
        if end < visible.min.x {
            window.set_scroll_from_pos(0, end - kept, 1.0, 0.0);
        } else if end > visible.max.x {
            window.set_scroll_from_pos(0, end + kept, 1.0, 0.0);
        }
    }

    /// Makes the table part of the layout around it.
    ///
    /// The window should become large enough to show all of the table, but not for a table that
    /// fills it anyway, or it could never get smaller.
    ///
    /// Ported from the last part of `EndTable`.
    pub(super) fn finish_table(&mut self, idx: TableIdx, size: Vec2, previous_max: Vec2) {
        let table = &self.tables[idx];
        let rect = table.outer_rect;
        let (scrolls, inner) = (table.scrolls(), table.inner);
        let extra = table.angled_extra_width;
        let fits_width = table.flags.contains(TableFlags::FIT_WIDTH);
        let content_width = table.auto_fit_width;
        let content_bottom = table.row.max_y;
        if !scrolls {
            self.item_size(rect.size(), None);
            self.item_add(rect, None);
        }
        let window = &self.windows[inner];
        let (bars, start) = if scrolls {
            (window.scrollbar_sizes, window.layout.cursor_start.y)
        } else {
            (Vec2::ZERO, rect.min.y)
        };
        let layout = self.layout();
        if fits_width {
            layout.cursor_max.x = previous_max.x.max(rect.min.x + content_width);
        } else if size.x <= 0.0 {
            let max = rect.min.x + content_width + extra + bars.x;
            layout.ideal_max.x = layout.ideal_max.x.max(max - size.x);
            layout.cursor_max.x = previous_max.x.max(rect.max.x.min(max));
        } else {
            layout.cursor_max.x = previous_max.x.max(rect.max.x);
        }
        if size.y <= 0.0 {
            let max = rect.min.y + content_bottom - start + bars.y;
            layout.ideal_max.y = layout.ideal_max.y.max(max - size.y);
            layout.cursor_max.y = previous_max.y.max(rect.max.y.min(max));
        } else {
            layout.cursor_max.y = previous_max.y.max(rect.max.y);
        }
    }

    /// The color of the line on the right of a column.
    pub(super) fn table_line_color(&self, table: &TableState, place: usize) -> Color {
        let column = table.order[place];
        let is_resized = table.resized == Some(column) && table.is_interacted();
        self.color(if is_resized {
            Col::SeparatorActive
        } else if table.hovered_border == Some(column) {
            Col::SeparatorHovered
        } else if table.freeze_columns == place + 1
            || table.flags.intersects(
                TableFlags::NO_BORDERS_IN_BODY | TableFlags::NO_BORDERS_IN_BODY_UNTIL_RESIZE,
            )
        {
            Col::TableBorderStrong
        } else {
            Col::TableBorderLight
        })
    }
}
