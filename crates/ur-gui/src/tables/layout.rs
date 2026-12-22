//! How wide the columns are and where they go, which is known before the first row.
//!
//! Ported from `TableUpdateLayout` and from "Tables: Columns width management" in
//! `imgui_tables.cpp`.
//!
//! There are *fixed* columns, which have a width, and *stretched* ones, which share what the others
//! leave by weight. What the user can do to the line on the right of a column depends on what is
//! around it (`F` is fixed, `S` stretched):
//!
//! ```text
//! F F F   all of them    the column changes, those after it move
//! F F S   the first two  the same, and the last one takes what is left
//! S S S   all but last   the column and the next one change
//! S F F   the first      the column and the next one change, the third does not move
//! ```
//!
//! The last column cannot be resized at its right if there is any that stretches.

use super::builder::ColumnWidth;
use super::{
    ColumnFlags, ColumnState, Columns, SortDirection, TableFlags, TableSizing, TableState,
};
use crate::id::Id;
use crate::math::PixelGrid;

/// Columns without a width fit their content for this many frames.
const AUTO_FIT_FRAMES: u8 = 3;

/// For each of the new columns, which of the old ones it was. Columns without a name and those that
/// have been renamed are matched in order.
///
/// Ported from `TableReconcileColumns` and `TableLoadSettingsForColumns`.
pub(super) fn match_columns(old: &[Option<Id>], new: &[Option<Id>]) -> Vec<Option<usize>> {
    let mut is_taken = vec![false; old.len()];
    let mut found: Vec<Option<usize>> = new
        .iter()
        .map(|id| {
            id.as_ref()?;
            let at = (0..old.len()).find(|&at| old[at] == *id && !is_taken[at])?;
            is_taken[at] = true;
            Some(at)
        })
        .collect();
    let mut rest = (0..old.len()).filter(|&at| !is_taken[at]);
    for place in found.iter_mut().filter(|place| place.is_none()) {
        *place = rest.next();
    }
    found
}

impl TableState {
    /// Takes over what the columns are like in this frame, and finds out which one is which if that
    /// has changed.
    ///
    /// Ported from `TableSetupColumn` and `TableSetupColumnFlags`.
    pub(super) fn set_columns(&mut self, columns: Columns<'_>) {
        let count = columns.len();
        self.names.clear();
        let id_of = |name: &str| (!name.is_empty()).then(|| Id::new(name));
        let is_same = self.columns.len() == count
            && self
                .columns
                .iter()
                .enumerate()
                .all(|(i, column)| column.id == id_of(columns.get(i).name));
        if !is_same {
            let ids = |columns: &[ColumnState]| columns.iter().map(|c| c.id).collect::<Vec<_>>();
            let new: Vec<_> = (0..count).map(|i| id_of(columns.get(i).name)).collect();
            let matches = match_columns(&ids(&self.columns), &new);
            let was_default = self.is_default_order;
            let old = std::mem::take(&mut self.columns);
            self.columns = matches
                .into_iter()
                .enumerate()
                .map(|(i, from)| match from {
                    Some(from) => ColumnState {
                        // Where the application has put it, unless the user wanted something else.
                        display_order: if was_default {
                            i
                        } else {
                            old[from].display_order
                        },
                        ..old[from].clone()
                    },
                    None => ColumnState {
                        display_order: if was_default { i } else { usize::MAX },
                        ..ColumnState::new(i)
                    },
                })
                .collect();
            self.is_initializing = true;
            self.is_sort_dirty = true;
            self.resized = None;
            self.resized_previous = None;
            self.resized_width = None;
            self.auto_fit_column = None;
            self.held_header = None;
            self.held_header_previous = None;
            self.reordered = None;
            self.reorder_to = None;
            self.menu.column = None;
        }

        for i in 0..count {
            let column = columns.get(i);
            let start = self.names.len();
            self.names.push_str(column.name);
            let state = &mut self.columns[i];
            state.id = id_of(column.name);
            state.name = start..self.names.len();
            state.flags = column.flags;
            if column.flags.contains(ColumnFlags::ANGLED_HEADER) {
                state.flags |= ColumnFlags::NO_HEADER_LABEL;
            }
            (state.stretches, state.init_width) = match column.width {
                ColumnWidth::Default => (self.sizing.stretches(), None),
                ColumnWidth::Fixed(width) => (false, width),
                ColumnWidth::Stretch(weight) => (true, weight),
            };
            state.init_width = state.init_width.filter(|width| *width > 0.0);
            state.can_resize = self.flags.contains(TableFlags::RESIZABLE)
                && !column.flags.contains(ColumnFlags::NO_RESIZE);
            state.can_resize_directly = state.can_resize;
            state.indents = column.indents.unwrap_or(i == 0);
            state.align = column.align;
            state.item_width = column.item_width;
            if self.flags.contains(TableFlags::SORTABLE) {
                self.fix_sort_direction(i);
            }
        }
    }

    /// Ported from `TableInitColumnDefaults`. `what` says which of the things that the user can
    /// change.
    pub(super) fn init_column(&mut self, column: usize, what: TableFlags) {
        let state = &mut self.columns[column];
        if what.contains(TableFlags::RESIZABLE) {
            state.width_request = state.init_width.filter(|_| !state.stretches);
            state.stretch_weight = state.init_width.filter(|_| state.stretches);
            if state.init_width.is_some() {
                state.auto_fit_frames = 0;
            }
        }
        if what.contains(TableFlags::HIDEABLE) {
            state.is_user_enabled = !state.starts_hidden();
            state.is_user_enabled_next = state.is_user_enabled;
        }
        if what.contains(TableFlags::SORTABLE) {
            // Those that have the same place get different ones when the order is found out.
            let direction = if state.flags.contains(ColumnFlags::PREFER_SORT_DESCENDING) {
                SortDirection::Descending
            } else {
                SortDirection::Ascending
            };
            let sorts = state.flags.contains(ColumnFlags::DEFAULT_SORT);
            state.sort = sorts.then_some((0, direction));
            self.is_sort_dirty = true;
        }
    }

    /// Makes the places of the columns whole again: without gaps, and each only once.
    ///
    /// Ported from `TableFixDisplayOrder`.
    pub(super) fn fix_order(&mut self) {
        self.order.clear();
        self.order.extend(0..self.columns.len());
        if self.flags.contains(TableFlags::REORDERABLE) {
            let columns = &self.columns;
            self.order
                .sort_unstable_by_key(|&column| (columns[column].display_order, column));
        }
        self.note_order();
    }

    fn note_order(&mut self) {
        for (place, &column) in self.order.iter().enumerate() {
            self.columns[column].display_order = place;
        }
    }

    /// Where a column that is at `from` can go, if it should go to `to`.
    ///
    /// Ported from `TableGetMaxDisplayOrderAllowed`.
    pub(super) fn allowed_order(&self, from: usize, to: usize) -> usize {
        let mut to = to.min(self.columns.len() - 1);
        // Into or out of the ones that do not scroll is not possible.
        let frozen = self.freeze_columns_wanted;
        if from < frozen {
            to = to.min(frozen - 1);
        } else {
            to = to.max(frozen);
        }
        let is_stuck = |place: usize| {
            let column = &self.columns[self.order[place]];
            column.flags.contains(ColumnFlags::NO_REORDER)
        };
        if is_stuck(from) {
            return from;
        }
        if from < to {
            (from + 1..=to)
                .find(|&place| is_stuck(place))
                .map_or(to, |place| place - 1)
        } else {
            (to..from)
                .rev()
                .find(|&place| is_stuck(place))
                .map_or(to, |place| place + 1)
        }
    }

    /// Notes that the user wants a column somewhere else. It is moved in the next frame.
    ///
    /// Ported from `TableQueueSetColumnDisplayOrder`.
    pub(super) fn queue_reorder(&mut self, column: usize, to: usize) {
        let from = self.columns[column].display_order;
        let to = self.allowed_order(from, to);
        self.reordered = Some(column);
        self.reorder_to = (to != from).then_some(to);
    }

    /// Does what was asked for in the last frame. Returns whether the user has changed anything.
    ///
    /// Ported from `TableApplyQueuedRequests`.
    pub(super) fn apply_queued_requests(&mut self, has_active: bool) -> bool {
        let mut has_changed = false;
        if self.instance == 0 {
            if let Some(column) = self.resized
                && let Some(width) = self.resized_width
            {
                has_changed |= self.set_column_width(column, width);
            }
            self.resized_previous = self.resized.take();
            self.resized_width_previous = self.resized_width.take();
            // Unlike for all columns at once, the others get or lose what this one loses or gets.
            if let Some(column) = self.auto_fit_column.take() {
                has_changed |= self.set_column_width(column, self.columns[column].width_auto);
            }

            self.held_header_previous = self.held_header.take();
            if let Some(column) = self.reordered
                && let Some(to) = self.reorder_to.take()
            {
                self.order.retain(|&other| other != column);
                self.order.insert(to.min(self.order.len()), column);
                self.note_order();
                has_changed = true;
            }
            if !has_active {
                self.reordered = None;
            }
        }
        if std::mem::take(&mut self.resets_order) {
            self.order.sort_unstable();
            self.note_order();
            has_changed = true;
        }
        let mut resets = TableFlags::empty();
        resets.set(
            TableFlags::HIDEABLE,
            std::mem::take(&mut self.resets_visibility),
        );
        resets.set(
            TableFlags::RESIZABLE,
            std::mem::take(&mut self.resets_sizes),
        );
        if !resets.is_empty() {
            for column in 0..self.columns.len() {
                self.init_column(column, resets);
            }
            has_changed = true;
        }
        has_changed
    }

    /// Changes a width, and that of a neighbor if the others should stay where they are. Returns
    /// whether that did anything.
    ///
    /// Ported from `TableSetColumnWidth`, which explains the cases further.
    fn set_column_width(&mut self, column: usize, width: f32) -> bool {
        let min = self.min_column_width;
        let state = &self.columns[column];
        let width = width.clamp(min, state.width_max.max(min));
        let old = state.width_request.unwrap_or(state.width_given);
        if state.width_given == width || old == width {
            return false;
        }
        let next = state.next_enabled;
        let is_before_stretched = self
            .first_stretched
            .is_none_or(|first| self.columns[first].display_order >= state.display_order);
        if !state.stretches && (next.is_none() || is_before_stretched) {
            self.columns[column].width_request = Some(width);
            return true;
        }
        // The one before matters when the last column fits its content.
        let Some(neighbor) = next.or(state.previous_enabled) else {
            return false;
        };
        let other = &self.columns[neighbor];
        let other_old = other.width_request.unwrap_or(other.width_given);
        let other_width = (other_old - (width - old)).max(min);
        self.columns[column].width_request = Some(old + other_old - other_width);
        self.columns[neighbor].width_request = Some(other_width);
        if self.columns[column].stretches || self.columns[neighbor].stretches {
            self.update_weights_from_widths();
        }
        true
    }

    /// Ported from `TableUpdateColumnsWeightFromWidth`.
    fn update_weights_from_widths(&mut self) {
        let stretched = |column: &&mut ColumnState| column.is_enabled && column.stretches;
        let (mut weight, mut width) = (0.0, 0.0);
        for column in self.columns.iter_mut().filter(stretched) {
            weight += column.stretch_weight.unwrap_or(1.0);
            width += column.width_request.unwrap_or(column.width_given);
        }
        if width <= 0.0 {
            return;
        }
        for column in self.columns.iter_mut().filter(stretched) {
            let own = column.width_request.unwrap_or(column.width_given);
            column.stretch_weight = Some(own / width * weight);
        }
    }

    /// Fits a column to its content, whether that can be seen or not.
    ///
    /// Ported from `TableSetColumnWidthAutoSingle`.
    pub(super) fn fit_column(&mut self, column: usize) {
        if self.columns[column].is_enabled {
            self.columns[column].wanted_frames = 1;
            self.auto_fit_column = Some(column);
        }
    }

    /// Fits all columns to their content. Those that stretch get back the weight that they started
    /// with.
    ///
    /// Ported from `TableSetColumnWidthAutoAll`.
    pub(super) fn fit_all_columns(&mut self) {
        for column in &mut self.columns {
            if column.is_enabled || column.stretches {
                column.wanted_frames = 1;
                column.auto_fit_frames = 2;
            }
        }
    }

    /// The width that shows all of the content.
    ///
    /// Ported from `TableGetColumnWidthAuto`.
    fn column_width_auto(&self, column: &ColumnState) -> f32 {
        if !column.stretches
            && !column.can_resize
            && let Some(width) = column.init_width
        {
            return width.max(self.min_column_width);
        }
        let mut max = column.content_max_frozen.max(column.content_max);
        if !column.flags.contains(ColumnFlags::NO_HEADER_WIDTH) {
            max = max.max(column.content_max_headers_ideal);
        }
        (max - column.work_min_x).max(self.min_column_width)
    }

    /// Finds out which columns there are, and what they would like to have.
    ///
    /// Ported from the first three parts of `TableUpdateLayout`.
    pub(super) fn size_columns(&mut self) {
        let is_hideable = self.flags.contains(TableFlags::HIDEABLE);
        self.is_default_order = true;
        self.is_default_visibility = true;
        self.enabled_count = 0;
        self.enabled_fixed_count = 0;
        self.first_enabled = None;
        self.first_stretched = None;
        self.last_stretched = None;
        let mut previous = None;
        let (mut stretched_auto, mut fixed_auto_max): (f32, f32) = (0.0, 0.0);
        let mut stretched_count = 0;
        for place in 0..self.order.len() {
            let i = self.order[place];
            let auto = self.column_width_auto(&self.columns[i]);
            let column = &mut self.columns[i];
            if !is_hideable || column.flags.contains(ColumnFlags::NO_HIDE) {
                column.is_user_enabled_next = true;
            }
            column.is_user_enabled = column.is_user_enabled_next;
            let is_enabled =
                column.is_user_enabled && !column.flags.contains(ColumnFlags::DISABLED);
            // While it was hidden, nobody has measured what is in it.
            let is_measured = column.is_enabled && !column.is_just_created;
            if is_enabled != column.is_enabled && column.sort.is_some() {
                self.is_sort_dirty = true;
            }
            column.is_enabled = is_enabled;
            self.is_default_visibility &= column.is_user_enabled != column.starts_hidden();
            self.is_default_order &= i == place;

            let has_width = if column.stretches {
                column.stretch_weight.is_some()
            } else {
                column.width_request.is_some()
            };
            if !has_width {
                column.auto_fit_frames = AUTO_FIT_FRAMES;
                column.wanted_frames = AUTO_FIT_FRAMES;
            }
            if !column.is_enabled {
                continue;
            }

            column.previous_enabled = previous;
            column.next_enabled = None;
            column.enabled_index = self.enabled_count;
            self.enabled_count += 1;
            if self.instance == 0 && is_measured {
                column.width_auto = auto;
            }
            column.is_just_created = false;
            if column.stretches {
                stretched_auto += column.width_auto;
                stretched_count += 1;
                self.first_stretched.get_or_insert(i);
                self.last_stretched = Some(i);
            } else {
                fixed_auto_max = fixed_auto_max.max(column.width_auto);
                self.enabled_fixed_count += 1;
            }
            match previous {
                Some(previous) => {
                    let previous: usize = previous;
                    self.columns[previous].next_enabled = Some(i);
                }
                None => self.first_enabled = Some(i),
            }
            previous = Some(i);
        }
        self.last_enabled = previous;
        // Something to sort by has come back.
        self.is_sort_dirty |= self.sort.columns.is_empty()
            && self.enabled_count > 0
            && !self.flags.contains(TableFlags::SORT_OPTIONAL);

        self.stretch_weights = 0.0;
        for column in self.columns.iter_mut().filter(|column| column.is_enabled) {
            let is_fitting = column.auto_fit_frames > 0;
            if column.stretches {
                if is_fitting || column.stretch_weight.is_none() || !column.can_resize {
                    column.stretch_weight = Some(match column.init_width {
                        Some(weight) => weight,
                        None if self.sizing == TableSizing::StretchProportional => {
                            column.width_auto / stretched_auto * stretched_count as f32
                        }
                        None => 1.0,
                    });
                }
                self.stretch_weights += column.stretch_weight.unwrap_or(0.0);
            } else if is_fitting || !column.can_resize && column.is_wanted {
                // Columns that cannot be resized always fit, except while nobody knows what is in
                // them.
                let is_same = self.sizing == TableSizing::FixedSame;
                let width = if is_same {
                    fixed_auto_max
                } else {
                    column.width_auto
                };
                column.width_request = Some(width);
            }
        }
    }

    /// Shares the space among the columns.
    ///
    /// Ported from parts 4 and 5 of `TableUpdateLayout`.
    pub(super) fn share_width(&mut self, available: f32, grid: PixelGrid) {
        let gaps = self.cell_spacing[0] + self.cell_spacing[1];
        let padding = self.cell_padding * 2.0;
        let mut rest = available - self.outer_padding * 2.0;
        rest -= gaps * self.enabled_count.saturating_sub(1) as f32;
        for column in self.columns.iter().filter(|column| column.is_enabled) {
            rest -= padding;
            if !column.stretches {
                rest -= column.width_request.unwrap_or(0.0);
            }
        }

        let min = self.min_column_width;
        let for_stretched = rest;
        for column in self.columns.iter_mut().filter(|column| column.is_enabled) {
            if column.stretches {
                let part = column.stretch_weight.unwrap_or(0.0) / self.stretch_weights;
                let width = grid.floor1((for_stretched * part).max(min));
                column.width_request = Some(width);
                rest -= width;
            }
            // See the beginning of the file.
            if column.next_enabled.is_none() && self.first_stretched.is_some() {
                column.can_resize_directly = false;
            }
            column.width_given = grid.floor1(column.width_request.unwrap_or(0.0).max(min));
        }

        // What was lost by rounding, from the right to the left, where the mouse is more likely to
        // be.
        if self.first_stretched.is_none() || self.flags.contains(TableFlags::PRECISE_WIDTHS) {
            return;
        }
        let pixel = grid.pixel();
        for &i in self.order.iter().rev() {
            let column = &mut self.columns[i];
            if !grid.exceeds(rest + pixel * 0.5, pixel) {
                break;
            }
            if column.is_enabled && column.stretches {
                let width = column.width_given + pixel;
                column.width_request = Some(width);
                column.width_given = width;
                rest -= pixel;
            }
        }
    }

    /// How wide a column can get where it is.
    ///
    /// Ported from `TableCalcMaxColumnWidth`.
    fn max_column_width(&self, column: usize) -> f32 {
        let column = &self.columns[column];
        let [before, after] = self.cell_spacing;
        let min_distance = self.min_column_width + self.cell_padding * 2.0 + before + after;
        if self.flags.contains(TableFlags::SCROLL_X) {
            // Those that do not scroll have to leave space for the others.
            if column.display_order >= self.freeze_columns_wanted {
                return f32::MAX;
            }
            let others = (self.freeze_columns_wanted - column.display_order) as f32;
            let end = self.inner_clip.max.x - others * min_distance;
            end - column.min_x - self.outer_padding - self.cell_padding - after
        } else if self.flags.contains(TableFlags::NO_KEEP_COLUMNS_VISIBLE) {
            f32::MAX
        } else {
            let others = (self.enabled_count - column.enabled_index - 1) as f32;
            let end = self.work_rect.max.x - others * min_distance;
            end - column.min_x - after - self.cell_padding * 2.0 - self.outer_padding
        }
    }

    /// Puts the columns next to each other. `mouse` is where the mouse is, if it is over the table.
    ///
    /// Ported from part 6 of `TableUpdateLayout`.
    pub(super) fn place_columns(&mut self, grid: PixelGrid, mouse_x: Option<f32>, wants_all: bool) {
        let [before, after] = self.cell_spacing;
        let around = before + after + self.cell_padding * 2.0;
        let is_frozen = self.freeze_columns > 0;
        let start = if is_frozen {
            self.outer_rect.min.x
        } else {
            self.work_rect.min.x
        };
        let mut x = start + self.outer_padding - before;
        let mut clip = [self.inner_clip.min.x, self.inner_clip.max.x];
        let clip_max_x = clip[1];
        self.hovered_column = None;
        let mut any_wanted = false;
        for place in 0..self.order.len() {
            let i = self.order[place];
            if is_frozen && place == self.freeze_columns {
                x += self.work_rect.min.x - self.outer_rect.min.x;
            }
            let [clip_min, clip_max] = clip;
            if !self.columns[i].is_enabled {
                let column = &mut self.columns[i];
                let at = x.clamp(clip_min, clip_max);
                (column.min_x, column.max_x, column.work_min_x) = (x, x, x);
                column.work_max_x = x;
                column.clip_x = [at, at];
                column.width_given = 0.0;
                column.is_visible = false;
                column.is_wanted = false;
                column.skips_items = true;
                continue;
            }

            self.columns[i].min_x = x;
            let max = self.max_column_width(i);
            let min = self.min_column_width;
            let column = &mut self.columns[i];
            column.width_max = max;
            let requested = column.width_request.unwrap_or(0.0);
            column.width_given = grid.floor1(column.width_given.min(max).max(requested.min(min)));
            column.max_x = x + column.width_given + around;

            let previous_work_x = column.work_min_x;
            column.work_min_x = x + self.cell_padding + before;
            column.work_max_x = column.max_x - self.cell_padding - after;
            // Up to the end, so that the whole header reacts to the mouse.
            column.clip_x = [column.min_x, column.max_x].map(|x| x.clamp(clip_min, clip_max));

            let [min_x, max_x] = column.clip_x;
            column.is_visible = max_x > min_x;
            // Columns that fit their content need that to be there.
            column.is_wanted = column.is_visible
                || wants_all
                || column.auto_fit_frames > 0
                || column.wanted_frames > 0;
            column.skips_items = false;
            any_wanted |= column.is_wanted;
            if mouse_x.is_some_and(|x| x >= min_x && x < max_x) {
                self.hovered_column = Some(i);
            }

            if self.instance == 0 {
                column.content_max_frozen = column.work_min_x;
                column.content_max = column.work_min_x;
                column.content_max_headers = column.work_min_x;
                column.content_max_headers_ideal = column.work_min_x;
                column.auto_fit_frames = column.auto_fit_frames.saturating_sub(1);
                column.wanted_frames = column.wanted_frames.saturating_sub(1);
            } else {
                // What was measured in the table before goes on in this one.
                let offset = column.work_min_x - previous_work_x;
                column.content_max_frozen += offset;
                column.content_max += offset;
                column.content_max_headers += offset;
                column.content_max_headers_ideal += offset;
            }

            x = column.max_x;
            if place < self.freeze_columns {
                clip[0] = (x + self.border_size).clamp(clip_min, clip_max);
            }
        }

        // The rows are needed for the scroll range, even if no column can be seen.
        if !any_wanted && let Some(first) = self.first_enabled {
            self.columns[first].is_wanted = true;
        }

        // The space after the last column counts as another one, for menus.
        let end = self
            .last_enabled
            .map_or(clip_max_x, |last| self.columns[last].clip_x[1]);
        let unused_x = end.max(self.work_rect.min.x);
        if self.hovered_column.is_none() && mouse_x.is_some_and(|x| x >= unused_x) {
            self.hovered_column = Some(self.columns.len());
        }

        // Only as wide as the columns.
        if self.last_stretched.is_some() {
            self.flags -= TableFlags::FIT_WIDTH;
        }
        if self.flags.contains(TableFlags::FIT_WIDTH) {
            let border = self.outer_border[1].x;
            let max_x = self.outer_rect.max.x.min(unused_x + border);
            self.outer_rect.max.x = max_x;
            self.work_rect.max.x = max_x;
            let clip = &mut self.inner_clip;
            clip.max.x = (max_x - border).min(clip.max.x).max(clip.min.x);
        }
        self.border_x = [self.inner_clip.min.x, self.inner_clip.max.x];
    }

    /// How wide the table has to be to show everything.
    pub(super) fn find_auto_fit_width(&mut self) {
        let (mut fixed, mut stretched, mut stretched_min): (f32, f32, f32) = (0.0, 0.0, 0.0);
        for column in self.columns.iter().filter(|column| column.is_enabled) {
            let auto = self.column_width_auto(column);
            if !column.stretches {
                fixed += match column.width_request {
                    Some(width) if column.can_resize => width,
                    _ => auto,
                };
                continue;
            }
            stretched += auto;
            if !column.can_resize {
                let part = column.stretch_weight.unwrap_or(1.0) / self.stretch_weights;
                stretched_min = stretched_min.max(auto / part);
            }
        }
        let count = self.enabled_count as f32;
        let gaps = (self.cell_spacing[0] + self.cell_spacing[1]) * (count - 1.0).max(0.0);
        self.auto_fit_width = self.outer_padding * 2.0
            + gaps
            + self.cell_padding * 2.0 * count
            + fixed
            + stretched.max(stretched_min);
    }

    /// Whether the next frame will look different without anything happening. To be asked when all
    /// of the tables with this ID have been shown.
    pub(super) fn needs_another_frame(&self) -> bool {
        let grid = self.grid;
        let is_unsettled = |column: &ColumnState| {
            if column.is_user_enabled != column.is_user_enabled_next {
                return true;
            }
            if !column.is_enabled {
                return false;
            }
            let fits = !column.can_resize
                && (!column.stretches
                    || self.sizing == TableSizing::StretchProportional
                        && column.init_width.is_none());
            let auto = self.column_width_auto(column);
            column.auto_fit_frames > 0
                || column.wanted_frames > 0
                || fits && column.is_wanted && (auto - column.width_auto).abs() > grid.pixel() * 0.5
        };
        self.columns.iter().any(is_unsettled)
            || self.auto_fit_column.is_some()
            || self.reorder_to.is_some()
            || self.resets_order
            || self.resets_visibility
            || self.resets_sizes
            || self.is_sort_dirty && self.flags.contains(TableFlags::SORTABLE)
            // It may be impossible, so only if the user wants something else than before.
            || self.resized_width.is_some() && self.resized_width != self.resized_width_previous
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::WindowIdx;

    fn ids(names: &[&str]) -> Vec<Option<Id>> {
        let id = |name: &&str| (!name.is_empty()).then(|| Id::new(name));
        names.iter().map(id).collect()
    }

    #[test]
    fn columns_are_found_by_name() {
        let old = ids(&["a", "b", "c"]);
        let found = |new: &[&str]| match_columns(&old, &ids(new));
        assert_eq!(found(&["a", "b", "c"]), [Some(0), Some(1), Some(2)]);
        assert_eq!(found(&["c", "a"]), [Some(2), Some(0)]);
        // A new one in between.
        assert_eq!(
            found(&["a", "x", "b", "c"]),
            [Some(0), None, Some(1), Some(2)]
        );
        // One that was renamed.
        assert_eq!(found(&["a", "x", "c"]), [Some(0), Some(1), Some(2)]);
        assert_eq!(found(&["", "", ""]), [Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn stuck_columns_and_frozen_ones_are_not_passed() {
        let window = WindowIdx::for_test();
        let mut table = TableState::new(Id::new("t"), String::new(), window);
        table.flags = TableFlags::REORDERABLE;
        table.columns = (0..6).map(ColumnState::new).collect();
        table.columns[4].flags = ColumnFlags::NO_REORDER;
        table.fix_order();
        assert_eq!(table.allowed_order(1, 0), 0);
        assert_eq!(table.allowed_order(1, 5), 3);
        assert_eq!(table.allowed_order(5, 0), 5);
        assert_eq!(table.allowed_order(4, 2), 4);
        table.freeze_columns_wanted = 2;
        assert_eq!(table.allowed_order(1, 3), 1);
        assert_eq!(table.allowed_order(3, 0), 2);
    }
}
