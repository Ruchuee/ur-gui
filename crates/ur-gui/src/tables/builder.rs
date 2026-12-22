use super::{ColumnFlags, SortDirection, TableFlags, TableSizing};
use crate::Ui;
use crate::math::{Rect, Vec2, vec2};

/// Tables that scroll are never smaller than this.
const MIN_SIZE: f32 = 4.0;

/// How wide a column starts out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum ColumnWidth {
    /// As the table says.
    #[default]
    Default,
    /// `None` fits the content.
    Fixed(Option<f32>),
    /// Along with the weight.
    Stretch(Option<f32>),
}

/// A column of a [`table`](Ui::table).
///
/// ```
/// # use ur_gui::{Column, Ui};
/// # fn example(ui: &mut Ui) {
/// ui.table("Files", &[
///     Column::new("Name").stretch(1.0),
///     Column::new("Size").fixed(80.0).align_right().default_sort(),
///     Column::new("Kind").hidden(),
/// ]).show(|ui| {
///     // ...
/// });
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Column<'a> {
    pub(super) name: &'a str,
    pub(super) flags: ColumnFlags,
    pub(super) width: ColumnWidth,
    pub(super) align: f32,
    pub(super) item_width: Option<f32>,
    pub(super) indents: Option<bool>,
}

impl<'a> Column<'a> {
    /// The name is what the header says. It also tells the columns apart when others are added,
    /// removed or moved, so that what the user has changed stays with them. For that, no two
    /// should have the same name; what comes after `##` is not shown.
    pub fn new(name: &'a str) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }

    /// Starts out as wide as this, without the padding of the cells. The user can change it if the
    /// table is [resizable](Table::resizable).
    pub fn fixed(mut self, width: f32) -> Self {
        self.width = ColumnWidth::Fixed(Some(width));
        self
    }

    /// As wide as its content. If the user can change the width, that is only what it starts
    /// with.
    pub fn fit(mut self) -> Self {
        self.width = ColumnWidth::Fixed(None);
        self
    }

    /// Takes a part of the space that is left. One with a weight of 2 gets twice as much as one
    /// with a weight of 1.
    pub fn stretch(mut self, weight: f32) -> Self {
        self.width = ColumnWidth::Stretch(Some(weight));
        self
    }

    /// Where text goes in the column, from 0 for the left to 1 for the right. That is for text and
    /// for the header; other widgets start at the left.
    pub fn align(mut self, align: f32) -> Self {
        self.align = align.clamp(0.0, 1.0);
        self
    }

    /// Text goes to the right edge, which is good for numbers. See [`align`](Self::align).
    pub fn align_right(self) -> Self {
        self.align(1.0)
    }

    /// Text goes into the center. See [`align`](Self::align).
    pub fn align_center(self) -> Self {
        self.align(0.5)
    }

    /// The width of sliders, text inputs and the like in the column, as for
    /// [`Ui::with_item_width`]: -1 fills it.
    pub fn item_width(mut self, width: f32) -> Self {
        self.item_width = (width != 0.0).then_some(width);
        self
    }

    /// Whether rows that are indented, as those in a [`tree_node`](Ui::tree_node), are so in this
    /// column. By default that is only the first one.
    pub fn indent(mut self, enabled: bool) -> Self {
        self.indents = Some(enabled);
        self
    }

    /// Hidden until the user wants to see it. The table has to be
    /// [hideable](Table::hideable).
    pub fn hidden(self) -> Self {
        self.flags(ColumnFlags::DEFAULT_HIDE)
    }

    /// Whether there is such a column at all. If not, it is not in the menu for hiding columns
    /// either.
    pub fn enabled(self, enabled: bool) -> Self {
        self.flag_unless(enabled, ColumnFlags::DISABLED)
    }

    /// The table is sorted by this column until the user changes that.
    pub fn default_sort(self) -> Self {
        self.flags(ColumnFlags::DEFAULT_SORT)
    }

    /// Which direction the first click on the header sorts in.
    pub fn first_sort(self, direction: SortDirection) -> Self {
        let descending = direction == SortDirection::Descending;
        self.flag_unless(!descending, ColumnFlags::PREFER_SORT_DESCENDING)
    }

    /// Whether the user can sort by it, if that is possible in the table.
    pub fn sortable(self, enabled: bool) -> Self {
        self.flag_unless(enabled, ColumnFlags::NO_SORT)
    }

    /// Whether the user can change the width, if that is possible in the table.
    pub fn resizable(self, enabled: bool) -> Self {
        self.flag_unless(enabled, ColumnFlags::NO_RESIZE)
    }

    /// Whether the user can move it, and others past it, if that is possible in the table.
    pub fn reorderable(self, enabled: bool) -> Self {
        self.flag_unless(enabled, ColumnFlags::NO_REORDER)
    }

    /// Whether the user can hide it, if that is possible in the table.
    pub fn hideable(self, enabled: bool) -> Self {
        self.flag_unless(enabled, ColumnFlags::NO_HIDE)
    }

    /// Writes the name at an angle, in a row of its own above the header. For many narrow columns
    /// with long names.
    pub fn angled(self) -> Self {
        self.flags(ColumnFlags::ANGLED_HEADER)
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: ColumnFlags) -> Self {
        self.flags |= flags;
        self
    }

    fn flag_unless(mut self, enabled: bool, flag: ColumnFlags) -> Self {
        self.flags.set(flag, !enabled);
        self
    }
}

/// The columns of a [`table`](Ui::table): how many, what they are called, or everything about
/// them.
#[derive(Clone, Copy, Debug)]
pub enum Columns<'a> {
    Count(usize),
    Names(&'a [&'a str]),
    All(&'a [Column<'a>]),
}

impl<'a> Columns<'a> {
    pub(super) fn len(self) -> usize {
        match self {
            Self::Count(count) => count,
            Self::Names(names) => names.len(),
            Self::All(columns) => columns.len(),
        }
    }

    pub(super) fn get(self, index: usize) -> Column<'a> {
        match self {
            Self::Count(_) => Column::default(),
            Self::Names(names) => Column::new(names[index]),
            Self::All(columns) => columns[index],
        }
    }
}

impl From<usize> for Columns<'_> {
    fn from(count: usize) -> Self {
        Self::Count(count)
    }
}

impl<'a> From<&'a [&'a str]> for Columns<'a> {
    fn from(names: &'a [&'a str]) -> Self {
        Self::Names(names)
    }
}

impl<'a, const N: usize> From<&'a [&'a str; N]> for Columns<'a> {
    fn from(names: &'a [&'a str; N]) -> Self {
        Self::Names(names)
    }
}

impl<'a> From<&'a [Column<'a>]> for Columns<'a> {
    fn from(columns: &'a [Column<'a>]) -> Self {
        Self::All(columns)
    }
}

impl<'a, const N: usize> From<&'a [Column<'a>; N]> for Columns<'a> {
    fn from(columns: &'a [Column<'a>; N]) -> Self {
        Self::All(columns)
    }
}

impl<'a> From<&'a Vec<Column<'a>>> for Columns<'a> {
    fn from(columns: &'a Vec<Column<'a>>) -> Self {
        Self::All(columns)
    }
}

/// Adds entries to the menu for the columns, given the one that was clicked.
type MenuEntries<'a> = &'a mut dyn FnMut(&mut Ui, Option<usize>);

/// A table about to be shown. See [`Ui::table`].
#[must_use = "a table is not shown until `show` is called"]
pub struct Table<'u, 'a> {
    ui: &'u mut Ui,
    name: &'a str,
    size: Vec2,
    options: TableOptions<'a>,
}

/// What a table was asked to be like in this frame.
pub(super) struct TableOptions<'a> {
    pub columns: Columns<'a>,
    pub flags: TableFlags,
    pub sizing: Option<TableSizing>,
    pub inner_width: f32,
    pub has_headers: bool,
    pub freeze_columns: usize,
    pub freeze_rows: usize,
    pub menu: Option<MenuEntries<'a>>,
}

impl std::fmt::Debug for Table<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Table")
            .field("name", &self.name)
            .field("size", &self.size)
            .field("columns", &self.options.columns)
            .field("flags", &self.options.flags)
            .finish_non_exhaustive()
    }
}

impl Ui {
    /// A table. The columns are a number, a list of names, or a list of [`Column`]s with options.
    /// The content goes from cell to cell with [`next_column`](Self::next_column), which starts a
    /// new row after the last column.
    ///
    /// ```
    /// # struct File { name: String, size: u64 }
    /// # fn example(ui: &mut ur_gui::Ui, files: &[File]) {
    /// ui.table("Files", &["Name", "Size"]).borders().headers().show(|ui| {
    ///     for file in files {
    ///         ui.next_column();
    ///         ui.text(&file.name);
    ///         ui.next_column();
    ///         ui.text_fmt(format_args!("{} KB", file.size / 1024));
    ///     }
    /// });
    /// # }
    /// ```
    ///
    /// The columns share the width of the window equally, unless they or [`Table::sizing`] say
    /// something else. For many rows, let the table [scroll](Table::scroll_y) and use a
    /// [`clipper`](Self::clipper).
    ///
    /// Showing a table with the same name again in the same scope is possible. Both have the same
    /// columns then: resizing them in one does so in the other.
    pub fn table<'a>(&mut self, name: &'a str, columns: impl Into<Columns<'a>>) -> Table<'_, 'a> {
        Table {
            ui: self,
            name,
            size: Vec2::ZERO,
            options: TableOptions {
                columns: columns.into(),
                flags: TableFlags::empty(),
                sizing: None,
                inner_width: 0.0,
                has_headers: false,
                freeze_columns: 0,
                freeze_rows: 0,
                menu: None,
            },
        }
    }
}

impl<'a> Table<'_, 'a> {
    /// Shows the names of the columns at the top, where the user can sort, move and hide them if
    /// the table allows that. If the table scrolls, the header stays at the top;
    /// [`TableFlags::NO_FREEZE_HEADERS`] changes that.
    ///
    /// For a header with other widgets in it, see [`Ui::next_header_row`].
    pub fn headers(mut self) -> Self {
        self.options.has_headers = true;
        self
    }

    /// The user can change the width of columns by dragging the lines between them. A double
    /// click on one fits the content.
    pub fn resizable(self) -> Self {
        self.flags(TableFlags::RESIZABLE)
    }

    /// The user can change the order of columns by dragging their headers.
    pub fn reorderable(self) -> Self {
        self.flags(TableFlags::REORDERABLE)
    }

    /// The user can hide columns, in the menu that the right mouse button opens on a header.
    pub fn hideable(self) -> Self {
        self.flags(TableFlags::HIDEABLE)
    }

    /// The user can sort by a column by clicking its header. See [`Ui::table_sort_changed`].
    pub fn sortable(self) -> Self {
        self.flags(TableFlags::SORTABLE)
    }

    /// Lines between all cells and around the table.
    pub fn borders(self) -> Self {
        self.flags(TableFlags::BORDERS)
    }

    /// Every other row is a little darker or lighter.
    pub fn striped(self) -> Self {
        self.flags(TableFlags::STRIPED)
    }

    /// Scrolls vertically if the rows do not fit. Without a [`size`](Self::size) the table takes
    /// all of the space that is left.
    pub fn scroll_y(self) -> Self {
        self.flags(TableFlags::SCROLL_Y)
    }

    /// Scrolls horizontally if the columns do not fit. Without a [`size`](Self::size) the table
    /// takes all of the space that is left.
    pub fn scroll_x(self) -> Self {
        self.flags(TableFlags::SCROLL_X)
    }

    /// The outer size. For each axis, 0 is the default and a negative value is the distance to
    /// keep from the lower right corner of the window.
    ///
    /// The default width is that of the window. A table that scrolls is exactly as high as this
    /// says, and by default takes the space that is left. Others grow with their rows, and are at
    /// least as high as this says; [`TableFlags::EXACT_HEIGHT`] changes that.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.size = size.into();
        self
    }

    /// The width that columns can share in a table that scrolls horizontally. Without it, columns
    /// that stretch make no sense in one.
    pub fn inner_width(mut self, width: f32) -> Self {
        self.options.inner_width = width.max(0.0);
        self
    }

    /// How wide columns are that do not say so themselves.
    pub fn sizing(mut self, sizing: TableSizing) -> Self {
        self.options.sizing = Some(sizing);
        self
    }

    /// Keeps the first columns in place when the table is scrolled horizontally.
    pub fn freeze_columns(mut self, count: usize) -> Self {
        self.options.freeze_columns = count;
        self
    }

    /// Keeps the first rows in place when the table is scrolled vertically, below the
    /// [`headers`](Self::headers).
    pub fn freeze_rows(mut self, count: usize) -> Self {
        self.options.freeze_rows = count;
        self
    }

    /// Adds something to the menu that the right mouse button opens on a header. `entries` also
    /// gets the column, or `None` next to the last one.
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// # fn example(ui: &mut Ui) {
    /// ui.table("Files", &["Name", "Size"])
    ///     .headers()
    ///     .context_menu(&mut |ui, column| {
    ///         if let Some(column) = column && ui.menu_item("Copy this column") {
    ///             // ...
    ///         }
    ///     })
    ///     .show(|ui| { /* ... */ });
    /// # }
    /// ```
    pub fn context_menu(mut self, entries: &'a mut dyn FnMut(&mut Ui, Option<usize>)) -> Self {
        self.options.menu = Some(entries);
        self
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: TableFlags) -> Self {
        self.options.flags |= flags;
        self
    }

    /// Shows the table with what `content` adds to it. Returns the result of `content`, or `None`
    /// if it was not called, because the table cannot be seen or has no columns.
    ///
    /// Ported from `BeginTableEx` and `EndTable`.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let Self {
            ui,
            name,
            size,
            mut options,
        } = self;
        if ui.is_skipping() || options.columns.len() == 0 {
            return None;
        }
        let id = ui.id(name);
        let outer = ui.current_window();
        let sizing = ui.fix_table_options(&mut options, outer);
        let scrolls = options
            .flags
            .intersects(TableFlags::SCROLL_X | TableFlags::SCROLL_Y);

        let available = ui.available_size().max(Vec2::splat(MIN_SIZE));
        let default = vec2(available.x, if scrolls { available.y } else { 0.0 });
        let outer_size = ui.grid.floor(ui.resolve_size(size, default));
        let outer_rect = Rect::from_min_size(ui.cursor_pos(), outer_size);
        // What is in a table that scrolls has no influence on what is around it.
        let is_measuring = ui.windows[outer].is_auto_fitting();
        let is_hidden =
            scrolls && !is_measuring && !ui.is_capturing() && !outer_rect.overlaps(ui.clip_rect());
        if is_hidden {
            ui.item_size(outer_size, None);
            ui.item_add(outer_rect, Some(id));
            return None;
        }

        let previous_max = ui.layout().cursor_max;
        let pixel = ui.grid.pixel();
        let (idx, instance_id, starts_scrolling) = ui.start_table(id, name, options.flags, outer);
        let result = if scrolls {
            let mut child = ui.child(name).size(outer_size);
            if options.flags.contains(TableFlags::SCROLL_X) {
                child = child.horizontal_scrollbar();
                child = child.content_size([
                    options.inner_width,
                    // There is no other way to not have a vertical scrollbar.
                    if options.flags.contains(TableFlags::SCROLL_Y) {
                        0.0
                    } else {
                        pixel
                    },
                ]);
            }
            if starts_scrolling {
                child = child.scroll_x(0.0).scroll_y(0.0);
            }
            child.show_as(instance_id, is_measuring, |ui| {
                let window = ui.current_window();
                let rect = ui.windows[window].rect();
                ui.table_content(idx, &mut options, sizing, rect, content)
            })
        } else {
            Some(ui.table_content(idx, &mut options, sizing, outer_rect, content))
        };
        if result.is_some() {
            ui.finish_table(idx, size, previous_max);
        }
        result
    }
}
