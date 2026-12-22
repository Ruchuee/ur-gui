//! Tables: rows and columns that the user can resize, reorder, hide and sort by.
//!
//! Ported from `imgui_tables.cpp`. The columns are described when a table begins and not by
//! calls inside of it, so the layout is complete before the first row. What upstream keeps in
//! `ImGuiTableTempData` is in local variables here.
//!
//! ```text
//! outer rect     what the table takes in the window that it is in
//! inner rect     without the scrollbars
//! work rect      what the columns may use, moves with scrolling
//! inner clip     the part of it that can be seen, without the outer border
//! ```
//!
//! A table that scrolls has a child window for its content, the *inner* window. Otherwise the
//! inner window is the same as the outer one.

mod begin;
mod builder;
mod cells;
mod describe;
mod draw;
mod headers;
mod layout;
mod menu;
mod settings;
mod sort;

use std::ops::{Index, IndexMut, Range};

pub use builder::{Column, Columns, Table};
pub use sort::{SortColumn, SortDirection, TableSort};

pub(crate) use describe::TableRect;
pub(crate) use settings::TableSettings;

use crate::Ui;
use crate::draw::Splitter;
use crate::id::{Id, Storage};
use crate::math::{Color, PixelGrid, Rect, Vec2};
use crate::nav::NavLayer;
use crate::window::WindowIdx;

bitflags::bitflags! {
    /// What a table looks like and what the user can do with it. Methods of [`Table`] set the
    /// common ones.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct TableFlags: u32 {
        /// The user can change the width of columns by dragging the lines between them.
        const RESIZABLE = 1 << 0;
        /// The user can change the order of columns by dragging their headers.
        const REORDERABLE = 1 << 1;
        /// The user can hide columns, in the menu of the header.
        const HIDEABLE = 1 << 2;
        /// The user can sort by a column by clicking its header. The application finds out with
        /// [`Ui::table_sort_changed`].
        const SORTABLE = 1 << 3;
        /// What the user changes is forgotten at the end.
        const NO_SAVED_SETTINGS = 1 << 4;
        /// The menu for the columns is also opened by a click with the right mouse button below
        /// the header.
        const CONTEXT_MENU_IN_BODY = 1 << 5;

        /// Every other row is a little darker or lighter.
        const STRIPED = 1 << 6;
        /// Lines between rows.
        const BORDERS_INNER_H = 1 << 7;
        /// Lines at the top and the bottom.
        const BORDERS_OUTER_H = 1 << 8;
        /// Lines between columns.
        const BORDERS_INNER_V = 1 << 9;
        /// Lines at the left and the right.
        const BORDERS_OUTER_V = 1 << 10;
        const BORDERS_H = Self::BORDERS_INNER_H.bits() | Self::BORDERS_OUTER_H.bits();
        const BORDERS_V = Self::BORDERS_INNER_V.bits() | Self::BORDERS_OUTER_V.bits();
        const BORDERS_INNER = Self::BORDERS_INNER_V.bits() | Self::BORDERS_INNER_H.bits();
        const BORDERS_OUTER = Self::BORDERS_OUTER_V.bits() | Self::BORDERS_OUTER_H.bits();
        const BORDERS = Self::BORDERS_INNER.bits() | Self::BORDERS_OUTER.bits();
        /// Lines between columns only in the header.
        const NO_BORDERS_IN_BODY = 1 << 11;
        /// Lines between columns only in the header, and where the mouse can resize one.
        const NO_BORDERS_IN_BODY_UNTIL_RESIZE = 1 << 12;

        /// Only as wide as the columns, whatever the size says. Has no effect on tables that
        /// scroll or have columns that stretch.
        const FIT_WIDTH = 1 << 13;
        /// Exactly as high as the size says, instead of growing with the rows. What is below is
        /// cut off. Has no effect on tables that scroll.
        const EXACT_HEIGHT = 1 << 14;
        /// Without horizontal scrolling, columns are normally made narrower until all of them can
        /// be seen. This lets them be cut off instead.
        const NO_KEEP_COLUMNS_VISIBLE = 1 << 15;
        /// Columns that share the space equally are exactly equal, although some pixels remain
        /// then.
        const PRECISE_WIDTHS = 1 << 16;
        /// Do not cut off what is wider than its column.
        const NO_CLIP = 1 << 17;

        /// Space at the left and the right. That is normal with `BORDERS_OUTER_V`.
        const PAD_OUTER_X = 1 << 18;
        /// No space at the left and the right. That is normal without `BORDERS_OUTER_V`.
        const NO_PAD_OUTER_X = 1 << 19;
        /// No space between columns.
        const NO_PAD_INNER_X = 1 << 20;

        /// Scroll horizontally if the columns do not fit. The table needs a height.
        const SCROLL_X = 1 << 21;
        /// Scroll vertically if the rows do not fit.
        const SCROLL_Y = 1 << 22;
        /// The header scrolls away along with the rows.
        const NO_FREEZE_HEADERS = 1 << 23;

        /// The user can sort by several columns, by holding Shift.
        const SORT_MULTI = 1 << 24;
        /// The user can also choose not to sort at all.
        const SORT_OPTIONAL = 1 << 25;

        /// Highlight the header of the column that the mouse is in.
        const HIGHLIGHT_HOVERED_COLUMN = 1 << 26;
        /// The menu for the columns only has what the application adds to it. See
        /// [`Table::context_menu`].
        const NO_DEFAULT_CONTEXT_MENU = 1 << 27;
    }
}

bitflags::bitflags! {
    /// What the user can do with a column, and other details. Methods of [`Column`] set the common
    /// ones.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct ColumnFlags: u16 {
        /// As if it was not there. It is not in the menu either.
        const DISABLED = 1 << 0;
        /// Hidden until the user wants to see it.
        const DEFAULT_HIDE = 1 << 1;
        /// The table is sorted by it until the user changes that.
        const DEFAULT_SORT = 1 << 2;
        const NO_RESIZE = 1 << 3;
        /// The user cannot move it, or move other columns past it.
        const NO_REORDER = 1 << 4;
        const NO_HIDE = 1 << 5;
        const NO_SORT = 1 << 6;
        const NO_SORT_ASCENDING = 1 << 7;
        const NO_SORT_DESCENDING = 1 << 8;
        /// The first click on the header sorts in descending order.
        const PREFER_SORT_DESCENDING = 1 << 9;
        /// Do not cut off what is wider than the column.
        const NO_CLIP = 1 << 10;
        /// The header is empty. The name is still in the menu.
        const NO_HEADER_LABEL = 1 << 11;
        /// The column can be narrower than its name.
        const NO_HEADER_WIDTH = 1 << 12;
        /// The name is written at an angle, in a row of its own above the header.
        const ANGLED_HEADER = 1 << 13;
    }
}

/// How wide the columns are that do not say so themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TableSizing {
    /// Each as wide as its content. The default for tables that scroll horizontally, and in windows
    /// that fit their content.
    FixedFit,
    /// All as wide as the widest content.
    FixedSame,
    /// They fill the table, in proportion to their content.
    StretchProportional,
    /// They share the table equally. The default.
    StretchSame,
}

impl TableSizing {
    fn stretches(self) -> bool {
        matches!(self, Self::StretchProportional | Self::StretchSame)
    }
}

/// Refers to a table. They are never removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TableIdx(u32);

/// A column, as it is in this frame and as the user has left it.
///
/// *Enabled* means not hidden by the user or the application, *visible* that it is not scrolled out
/// of sight either.
///
/// Ported from `ImGuiTableColumn`.
#[derive(Clone, Debug)]
struct ColumnState {
    /// `None` without a name.
    id: Option<Id>,
    /// Where in `TableState::names`.
    name: Range<usize>,
    flags: ColumnFlags,
    /// It shares the space that the others leave.
    stretches: bool,
    /// The user can change the width.
    can_resize: bool,
    /// By the line on its right. The last column may only be resized by the one before.
    can_resize_directly: bool,
    /// Rows that are indented are so in this column.
    indents: bool,
    align: f32,
    item_width: Option<f32>,
    /// Given by the application: the weight if it stretches, else the width without padding.
    init_width: Option<f32>,

    // What the user can change, and what follows from that.
    /// The width that it should have. `None` if that has to be found out.
    width_request: Option<f32>,
    stretch_weight: Option<f32>,
    /// All of its content fits into this.
    width_auto: f32,
    /// The width that it has.
    width_given: f32,
    width_max: f32,
    display_order: usize,
    is_user_enabled: bool,
    is_user_enabled_next: bool,
    /// The place among the columns that the table is sorted by.
    sort: Option<(usize, SortDirection)>,
    /// How many more frames to fit the content for.
    auto_fit_frames: u8,
    /// How many more frames the content is needed for, even if it cannot be seen.
    wanted_frames: u8,
    is_just_created: bool,

    // The layout.
    is_enabled: bool,
    is_visible: bool,
    /// The application should add something to it.
    is_wanted: bool,
    /// Whatever the application adds is ignored.
    skips_items: bool,
    enabled_index: usize,
    previous_enabled: Option<usize>,
    next_enabled: Option<usize>,
    /// Including padding and the space between columns.
    min_x: f32,
    max_x: f32,
    /// What the content may use.
    work_min_x: f32,
    work_max_x: f32,
    /// Its content is cut off here.
    clip_x: [f32; 2],
    /// How far its content reaches.
    content_max_frozen: f32,
    content_max: f32,
    content_max_headers: f32,
    /// How far the header would like to reach.
    content_max_headers_ideal: f32,
    channel_frozen: usize,
    channel: usize,
}

impl ColumnState {
    fn new(index: usize) -> Self {
        Self {
            id: None,
            name: 0..0,
            flags: ColumnFlags::empty(),
            stretches: false,
            can_resize: false,
            can_resize_directly: false,
            indents: false,
            align: 0.0,
            item_width: None,
            init_width: None,
            width_request: None,
            stretch_weight: None,
            width_auto: 0.0,
            width_given: 0.0,
            width_max: 0.0,
            display_order: index,
            is_user_enabled: true,
            is_user_enabled_next: true,
            sort: None,
            auto_fit_frames: 0,
            wanted_frames: 0,
            is_just_created: true,
            is_enabled: true,
            is_visible: false,
            is_wanted: false,
            skips_items: false,
            enabled_index: 0,
            previous_enabled: None,
            next_enabled: None,
            min_x: 0.0,
            max_x: 0.0,
            work_min_x: 0.0,
            work_max_x: 0.0,
            clip_x: [0.0; 2],
            content_max_frozen: 0.0,
            content_max: 0.0,
            content_max_headers: 0.0,
            content_max_headers_ideal: 0.0,
            channel_frozen: 0,
            channel: 0,
        }
    }

    fn starts_hidden(&self) -> bool {
        self.flags.contains(ColumnFlags::DEFAULT_HIDE)
    }
}

/// Several tables with the same ID in a frame share their columns. This is what they do not share.
///
/// Ported from `ImGuiTableInstanceData`.
#[derive(Clone, Copy, Debug)]
struct Instance {
    id: Id,
    /// Of the last frame.
    outer_height: f32,
    /// Of the header rows at the top.
    headers_height: f32,
    /// Of the rows that do not scroll.
    frozen_height: f32,
    /// The row under the mouse in the last frame, and in this one.
    hovered_row: Option<usize>,
    hovered_row_next: Option<usize>,
}

impl Instance {
    fn new(id: Id) -> Self {
        Self {
            id,
            outer_height: 0.0,
            headers_height: 0.0,
            frozen_height: 0.0,
            hovered_row: None,
            hovered_row_next: None,
        }
    }
}

/// The row that is being added to.
#[derive(Clone, Copy, Debug, Default)]
struct Row {
    min_y: f32,
    max_y: f32,
    min_height: f32,
    padding_y: f32,
    baseline: f32,
    /// How far the row is indented within the table.
    indent: f32,
    is_header: bool,
    /// The color below and the one above it.
    colors: [Option<Color>; 2],
}

/// The menu for the columns.
#[derive(Clone, Copy, Debug, Default)]
struct ContextMenu {
    is_open: bool,
    /// The one that was clicked.
    column: Option<usize>,
    /// The application adds to it.
    has_entries: bool,
}

/// Everything that is remembered of a table.
///
/// Ported from `ImGuiTable`.
#[derive(Debug)]
pub(crate) struct TableState {
    id: Id,
    /// For the settings.
    name: String,
    flags: TableFlags,
    sizing: TableSizing,
    columns: Vec<ColumnState>,
    /// The columns in the order they are shown in.
    order: Vec<usize>,
    /// The names of all columns after another.
    names: String,
    last_frame_active: u64,
    /// That of the viewport it is in.
    grid: PixelGrid,
    last_time_active: f64,
    is_compacted: bool,

    instances: Vec<Instance>,
    /// Which one is being added to.
    instance: usize,
    /// The one that the user does something with.
    interacted: usize,

    outer: WindowIdx,
    inner: WindowIdx,
    outer_rect: Rect,
    inner_rect: Rect,
    work_rect: Rect,
    inner_clip: Rect,
    /// Backgrounds are cut off here, by not drawing what is outside. Gets smaller below the rows
    /// that do not scroll.
    background_clip: Rect,
    /// The clip rectangle of lines and of the background of rows. Theirs is that of the window, so
    /// that they do not need a draw call of their own.
    bg0_clip: Rect,
    /// The clip rectangle of what widgets draw behind all columns.
    bg2_clip: Rect,
    /// What the content of the table was cut off at before it.
    host_clip: Rect,
    host_indent: f32,
    /// The widths of the border at the upper left and at the lower right.
    outer_border: [Vec2; 2],
    /// From the left to the right border.
    border_x: [f32; 2],

    /// Of the application, without the default.
    given_inner_width: f32,
    border_size: f32,
    min_column_width: f32,
    /// At the left and right end, without the padding of the cells.
    outer_padding: f32,
    cell_padding: f32,
    /// On the left and the right of a column.
    cell_spacing: [f32; 2],
    enabled_count: usize,
    enabled_fixed_count: usize,
    stretch_weights: f32,
    /// How wide the table would have to be to show everything.
    auto_fit_width: f32,
    first_enabled: Option<usize>,
    last_enabled: Option<usize>,
    first_stretched: Option<usize>,
    last_stretched: Option<usize>,
    /// The font size that the widths are for.
    reference_size: f32,
    /// Any of the tables with this ID, in this frame and in the last one.
    has_scrollbar_y: [bool; 2],

    // What the user is doing.
    /// The number of columns stands for the space after the last one.
    hovered_column: Option<usize>,
    hovered_border: Option<usize>,
    highlighted_header: Option<usize>,
    resized: Option<usize>,
    resized_previous: Option<usize>,
    /// The width that it should get, in this frame and in the last one.
    resized_width: Option<f32>,
    resized_width_previous: Option<f32>,
    /// How far the content reaches at least while a column gets smaller.
    resize_content_max: f32,
    auto_fit_column: Option<usize>,
    held_header: Option<usize>,
    held_header_previous: Option<usize>,
    /// The column that is moved, and to where.
    reordered: Option<usize>,
    reorder_to: Option<usize>,
    menu: ContextMenu,
    resets_order: bool,
    resets_visibility: bool,
    resets_sizes: bool,
    /// The active item was submitted before the table, or in it.
    active_was_before: bool,
    has_active: bool,

    sort: TableSort,
    is_sort_dirty: bool,
    /// The application has not been told yet.
    has_sort_changed: bool,
    /// For finding out whether it has.
    previous_sort: Vec<SortColumn>,

    is_initializing: bool,
    /// What was saved has to be applied.
    loads_settings: bool,
    is_default_order: bool,
    is_default_visibility: bool,

    // Rows that do not scroll, and columns.
    freeze_rows_wanted: usize,
    /// 0 while the table is not scrolled.
    freeze_rows: usize,
    freeze_columns_wanted: usize,
    freeze_columns: usize,
    is_past_frozen: bool,

    row: Row,
    /// Including the current one.
    rows_begun: usize,
    /// Like `rows_begun`, without header rows.
    rows_striped: usize,
    is_in_row: bool,
    was_last_row_header: bool,
    column: Option<usize>,
    cell_colors: Vec<(usize, Color)>,
    first_row_is_header: bool,
    nav_layer: NavLayer,

    /// Of the last frame until the row has been shown.
    angled_height: f32,
    angled_slope: f32,
    /// How far it reaches beyond the last column.
    angled_extra_width: f32,

    splitter: Splitter,
    dummy_channel: usize,
    bg2_channel_unfrozen: usize,
}

impl TableState {
    fn new(id: Id, name: String, window: WindowIdx) -> Self {
        let zero = Rect::default();
        Self {
            id,
            name,
            flags: TableFlags::empty(),
            sizing: TableSizing::StretchSame,
            columns: Vec::new(),
            order: Vec::new(),
            names: String::new(),
            last_frame_active: 0,
            grid: PixelGrid::new(1.0),
            last_time_active: 0.0,
            is_compacted: false,
            instances: Vec::new(),
            instance: 0,
            interacted: 0,
            outer: window,
            inner: window,
            outer_rect: zero,
            inner_rect: zero,
            work_rect: zero,
            inner_clip: zero,
            background_clip: zero,
            bg0_clip: zero,
            bg2_clip: zero,
            host_clip: zero,
            host_indent: 0.0,
            outer_border: [Vec2::ZERO; 2],
            border_x: [0.0; 2],
            given_inner_width: 0.0,
            border_size: 1.0,
            min_column_width: 1.0,
            outer_padding: 0.0,
            cell_padding: 0.0,
            cell_spacing: [0.0; 2],
            enabled_count: 0,
            enabled_fixed_count: 0,
            stretch_weights: 0.0,
            auto_fit_width: 0.0,
            first_enabled: None,
            last_enabled: None,
            first_stretched: None,
            last_stretched: None,
            reference_size: 0.0,
            has_scrollbar_y: [false; 2],
            hovered_column: None,
            hovered_border: None,
            highlighted_header: None,
            resized: None,
            resized_previous: None,
            resized_width: None,
            resized_width_previous: None,
            resize_content_max: 0.0,
            auto_fit_column: None,
            held_header: None,
            held_header_previous: None,
            reordered: None,
            reorder_to: None,
            menu: ContextMenu::default(),
            resets_order: false,
            resets_visibility: false,
            resets_sizes: false,
            active_was_before: false,
            has_active: false,
            sort: TableSort::default(),
            is_sort_dirty: true,
            has_sort_changed: true,
            previous_sort: Vec::new(),
            is_initializing: true,
            loads_settings: true,
            is_default_order: true,
            is_default_visibility: true,
            freeze_rows_wanted: 0,
            freeze_rows: 0,
            freeze_columns_wanted: 0,
            freeze_columns: 0,
            is_past_frozen: true,
            row: Row::default(),
            rows_begun: 0,
            rows_striped: 0,
            is_in_row: false,
            was_last_row_header: false,
            column: None,
            cell_colors: Vec::new(),
            first_row_is_header: false,
            nav_layer: NavLayer::Main,
            angled_height: 0.0,
            angled_slope: 0.0,
            angled_extra_width: 0.0,
            splitter: Splitter::default(),
            dummy_channel: 0,
            bg2_channel_unfrozen: 0,
        }
    }

    fn column_name(&self, column: usize) -> &str {
        self.columns
            .get(column)
            .map_or("", |column| &self.names[column.name.clone()])
    }

    fn scrolls(&self) -> bool {
        self.inner != self.outer
    }

    /// Whether the user is doing something with the part of the table that is being added to.
    fn is_interacted(&self) -> bool {
        self.interacted == self.instance
    }

    fn current_instance(&mut self) -> &mut Instance {
        &mut self.instances[self.instance]
    }

    /// What can be seen of the content of a column.
    fn column_clip(&self, column: usize) -> Rect {
        let [min_x, max_x] = self.columns[column].clip_x;
        let top = if self.is_past_frozen {
            self.background_clip.min.y
        } else {
            self.inner_clip.min.y
        };
        Rect::new([min_x, top], [max_x, self.inner_clip.max.y])
    }

    /// Where the current row puts the background of a cell.
    ///
    /// Ported from `TableGetCellBgRect`.
    fn cell_rect(&self, column: usize) -> Rect {
        let column = &self.columns[column];
        Rect::new(
            [column.min_x.max(self.work_rect.min.x), self.row.min_y],
            [column.max_x.min(self.work_rect.max.x), self.row.max_y],
        )
    }

    /// From the left to the right of all columns, for items that belong to a row.
    fn span(&self) -> [f32; 2] {
        let [before, after] = self.outer_border;
        let left = (self.work_rect.min.x + before.x).min(self.work_rect.max.x);
        [left, (self.work_rect.max.x - after.x).max(left)]
    }
}

/// All tables that have ever been shown.
#[derive(Debug, Default)]
pub(crate) struct Tables {
    arena: Vec<TableState>,
    by_id: Storage<TableIdx>,
    /// Those that no table needs right now. Their buffers are used again by the next one.
    splitters: Vec<Splitter>,
    /// For [`draw`]: the channels in the order they are merged in, and the group of each.
    channel_order: Vec<usize>,
    channel_groups: Vec<u8>,
}

impl Index<TableIdx> for Tables {
    type Output = TableState;
    #[inline]
    fn index(&self, idx: TableIdx) -> &TableState {
        &self.arena[idx.0 as usize]
    }
}

impl IndexMut<TableIdx> for Tables {
    #[inline]
    fn index_mut(&mut self, idx: TableIdx) -> &mut TableState {
        &mut self.arena[idx.0 as usize]
    }
}

impl Tables {
    fn get_or_create(
        &mut self,
        id: Id,
        window: WindowIdx,
        name: impl FnOnce() -> String,
    ) -> TableIdx {
        if let Some(&idx) = self.by_id.get(id) {
            return idx;
        }
        let idx = TableIdx(self.arena.len() as u32);
        self.arena.push(TableState::new(id, name(), window));
        self.by_id.insert(id, idx);
        idx
    }

    /// Frees the buffers of tables that have not been shown since `compact_before`. What the user
    /// has done with them stays.
    pub fn begin_frame(&mut self, compact_before: f64) {
        let mut any_in_use = false;
        for table in &mut self.arena {
            if table.last_time_active >= compact_before {
                any_in_use = true;
            } else if !table.is_compacted {
                table.is_compacted = true;
                table.names = String::new();
                table.cell_colors = Vec::new();
                for column in &mut table.columns {
                    column.name = 0..0;
                }
            }
        }
        if !any_in_use {
            self.splitters = Vec::new();
        }
    }

    /// Whether the next frame will look different without anything happening.
    pub fn needs_another_frame(&self, frame: u64) -> bool {
        self.arena
            .iter()
            .filter(|table| table.last_frame_active == frame)
            .any(|table| table.needs_another_frame())
    }
}

/// How a column of the table that is being added to is doing. See [`Ui::table_column`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColumnStatus {
    /// Neither the user nor the application has hidden it.
    pub enabled: bool,
    /// It is not scrolled out of sight either.
    pub visible: bool,
    /// The table is sorted by it.
    pub sorted: Option<SortDirection>,
    /// The mouse is in it.
    pub hovered: bool,
}

impl Ui {
    /// The table that is being added to.
    #[inline]
    pub(crate) fn current_table(&self) -> Option<TableIdx> {
        self.windows[self.current_window()].layout.table
    }

    /// The table that is being added to, for something that only makes sense in one.
    fn expect_table(&self) -> Option<TableIdx> {
        let table = self.current_table();
        debug_assert!(table.is_some(), "this can only be used inside of a table");
        table
    }

    /// How many columns the current table has, or 0 outside of one.
    pub fn table_column_count(&self) -> usize {
        self.current_table()
            .map_or(0, |idx| self.tables[idx].columns.len())
    }

    /// The name of a column of the current table.
    pub fn table_column_name(&self, column: usize) -> &str {
        self.current_table()
            .map_or("", |idx| self.tables[idx].column_name(column))
    }

    /// How a column of the current table is doing.
    ///
    /// Ported from `TableGetColumnFlags`.
    pub fn table_column(&self, column: usize) -> ColumnStatus {
        let Some(idx) = self.current_table() else {
            return ColumnStatus::default();
        };
        let table = &self.tables[idx];
        table
            .columns
            .get(column)
            .map_or_else(ColumnStatus::default, |state| ColumnStatus {
                enabled: state.is_enabled,
                visible: state.is_visible,
                sorted: state.sort.map(|(_, direction)| direction),
                hovered: table.hovered_column == Some(column),
            })
    }

    /// Shows or hides a column of the current table from the next frame on, as the user can in the
    /// menu of the header. The table has to be [hideable](Table::hideable).
    pub fn set_table_column_enabled(&mut self, column: usize, enabled: bool) {
        let Some(idx) = self.expect_table() else {
            return;
        };
        let table = &mut self.tables[idx];
        debug_assert!(
            table.flags.contains(TableFlags::HIDEABLE),
            "the columns of the table \"{}\" cannot be hidden; add `.hideable()` to it",
            table.name
        );
        if let Some(column) = table.columns.get_mut(column) {
            column.is_user_enabled_next = enabled;
        }
    }

    /// The column of the current table that the mouse is in. The number of columns stands for the
    /// space after the last one.
    pub fn hovered_table_column(&self) -> Option<usize> {
        self.tables[self.current_table()?].hovered_column
    }

    /// The row of the current table that the mouse was in during the last frame, counted from 0
    /// and including header rows.
    pub fn hovered_table_row(&self) -> Option<usize> {
        let table = &self.tables[self.current_table()?];
        table.instances[table.instance].hovered_row
    }
}
