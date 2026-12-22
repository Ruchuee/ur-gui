//! What a table is sorted by. The sorting itself is up to the application.
//!
//! Ported from `imgui_tables.cpp`, "Tables: Sorting".

use std::cmp::Ordering;

use super::{ColumnFlags, TableFlags, TableIdx, TableState};
use crate::Ui;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortDirection {
    /// The smallest first.
    Ascending,
    /// The largest first.
    Descending,
}

/// A column that a table is sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortColumn {
    /// Its place in the list of columns that the table was given.
    pub column: usize,
    pub direction: SortDirection,
}

/// What a table is sorted by. See [`Ui::table_sort_changed`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableSort {
    pub(super) columns: Vec<SortColumn>,
}

impl TableSort {
    /// The columns, the most important one first. There is more than one only with
    /// [`TableFlags::SORT_MULTI`], and none only with [`TableFlags::SORT_OPTIONAL`] or if no
    /// column can be sorted by.
    pub fn columns(&self) -> &[SortColumn] {
        &self.columns
    }

    /// Compares two rows. `by_column` compares what they have in one of the columns, in ascending
    /// order.
    pub fn compare(&self, mut by_column: impl FnMut(usize) -> Ordering) -> Ordering {
        let mut orders = self.columns.iter().map(|sort| {
            let order = by_column(sort.column);
            match sort.direction {
                SortDirection::Ascending => order,
                SortDirection::Descending => order.reverse(),
            }
        });
        orders
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

/// What clicking a header goes through. `None` is not sorting by the column.
fn available_directions(
    flags: ColumnFlags,
    table_flags: TableFlags,
) -> impl Iterator<Item = Option<SortDirection>> + Clone {
    let ascending =
        (!flags.contains(ColumnFlags::NO_SORT_ASCENDING)).then_some(SortDirection::Ascending);
    let descending =
        (!flags.contains(ColumnFlags::NO_SORT_DESCENDING)).then_some(SortDirection::Descending);
    let directions = if flags.contains(ColumnFlags::PREFER_SORT_DESCENDING) {
        [descending, ascending]
    } else {
        [ascending, descending]
    };
    let has_none = table_flags.contains(TableFlags::SORT_OPTIONAL) || directions == [None; 2];
    directions
        .into_iter()
        .flatten()
        .map(Some)
        .chain(has_none.then_some(None))
}

impl TableState {
    pub(super) fn can_sort_by(&self, column: usize) -> bool {
        self.flags.contains(TableFlags::SORTABLE)
            && !self.columns[column].flags.contains(ColumnFlags::NO_SORT)
    }

    /// The direction after the current one. `None` stops sorting by the column.
    ///
    /// Ported from `TableGetColumnNextSortDirection`.
    pub(super) fn next_sort_direction(&self, column: usize) -> Option<SortDirection> {
        let column = &self.columns[column];
        let directions = available_directions(column.flags, self.flags);
        let current = column.sort.map(|(_, direction)| direction);
        let at = directions
            .clone()
            .position(|direction| current.is_some() && direction == current);
        directions.cycle().nth(at.map_or(0, |at| at + 1)).flatten()
    }

    /// Puts something possible in place of a direction that the column does not have any more.
    ///
    /// Ported from `TableFixColumnSortDirection`.
    pub(super) fn fix_sort_direction(&mut self, column: usize) {
        let flags = self.columns[column].flags;
        let Some((_, direction)) = &mut self.columns[column].sort else {
            return;
        };
        let mut available = available_directions(flags, self.flags);
        if available.clone().any(|other| other == Some(*direction)) {
            return;
        }
        match available.next().flatten() {
            Some(first) => *direction = first,
            None => self.columns[column].sort = None,
        }
        self.is_sort_dirty = true;
    }

    /// Sorts by a column, in addition to the others if `adds`.
    ///
    /// Ported from `TableSetColumnSortDirection`.
    pub(super) fn set_sort_direction(
        &mut self,
        column: usize,
        direction: Option<SortDirection>,
        adds: bool,
    ) {
        let adds = adds && self.flags.contains(TableFlags::SORT_MULTI);
        let last = self.columns.iter().filter_map(|c| Some(c.sort?.0)).max();
        let next = if adds { last.map_or(0, |at| at + 1) } else { 0 };
        for (i, state) in self.columns.iter_mut().enumerate() {
            if i == column {
                let place = state.sort.filter(|_| adds).map_or(next, |(place, _)| place);
                state.sort = direction.map(|direction| (place, direction));
            } else if !adds {
                state.sort = None;
            }
        }
        self.is_sort_dirty = true;
    }

    /// Finds out what the table is sorted by after something has changed.
    ///
    /// Ported from `TableSortSpecsSanitize` and `TableSortSpecsBuild`.
    pub(super) fn update_sort(&mut self) {
        if !self.is_sort_dirty || !self.flags.contains(TableFlags::SORTABLE) {
            return;
        }
        self.is_sort_dirty = false;
        std::mem::swap(&mut self.sort.columns, &mut self.previous_sort);

        let sort = &mut self.sort.columns;
        sort.clear();
        // By place, and those with the same place in the order of the columns.
        let mut next = Some((0, 0));
        while let Some(from) = next {
            let sorted = self.columns.iter().enumerate();
            let sorted = sorted.filter(|(_, state)| state.is_enabled);
            let first = sorted
                .filter_map(|(i, state)| Some(((state.sort?.0, i), state.sort?.1)))
                .filter(|(at, _)| *at >= from)
                .min_by_key(|(at, _)| *at);
            next = first.map(|((place, column), direction)| {
                sort.push(SortColumn { column, direction });
                (place, column + 1)
            });
        }
        if !self.flags.contains(TableFlags::SORT_MULTI) {
            sort.truncate(1);
        }
        if sort.is_empty() && !self.flags.contains(TableFlags::SORT_OPTIONAL) {
            let mut columns = self.columns.iter().enumerate();
            let first = columns.find_map(|(column, state)| {
                if !state.is_enabled || state.flags.contains(ColumnFlags::NO_SORT) {
                    return None;
                }
                let direction = available_directions(state.flags, self.flags).next()??;
                Some(SortColumn { column, direction })
            });
            sort.extend(first);
        }

        // Without gaps, and only those that there are.
        for column in &mut self.columns {
            column.sort = None;
        }
        for (place, sort) in sort.iter().enumerate() {
            self.columns[sort.column].sort = Some((place, sort.direction));
        }
        self.has_sort_changed |= *sort != self.previous_sort;
    }
}

impl Ui {
    fn updated_table_sort(&mut self) -> Option<TableIdx> {
        let idx = self.expect_table()?;
        let table = &mut self.tables[idx];
        table.update_sort();
        table.flags.contains(TableFlags::SORTABLE).then_some(idx)
    }

    /// What the current table is sorted by, if that has changed since the last call, or if this is
    /// the first one. It is time to sort then:
    ///
    /// ```
    /// # struct File { name: String, size: u64 }
    /// # fn example(ui: &mut ur_gui::Ui, files: &mut Vec<File>) {
    /// ui.table("Files", &["Name", "Size"]).sortable().headers().show(|ui| {
    ///     if let Some(sort) = ui.table_sort_changed() {
    ///         files.sort_by(|a, b| {
    ///             sort.compare(|column| match column {
    ///                 0 => a.name.cmp(&b.name),
    ///                 _ => a.size.cmp(&b.size),
    ///             })
    ///         });
    ///     }
    ///     for file in files.iter() {
    ///         ui.next_column();
    ///         ui.text(&file.name);
    ///         ui.next_column();
    ///         ui.text_fmt(format_args!("{}", file.size));
    ///     }
    /// });
    /// # }
    /// ```
    ///
    /// Ported from `TableGetSortSpecs`, where the application resets `SpecsDirty` itself.
    pub fn table_sort_changed(&mut self) -> Option<&TableSort> {
        let idx = self.updated_table_sort()?;
        let table = &mut self.tables[idx];
        std::mem::take(&mut table.has_sort_changed).then_some(&table.sort)
    }

    /// What the current table is sorted by, whether that has changed or not. For sorting again after
    /// the rows have changed.
    pub fn table_sort(&mut self) -> Option<&TableSort> {
        let idx = self.updated_table_sort()?;
        Some(&self.tables[idx].sort)
    }

    /// Sorts the current table by a column, as a click on its header would.
    pub fn set_table_sort(&mut self, column: usize, direction: SortDirection) {
        let Some(idx) = self.expect_table() else {
            return;
        };
        if column < self.tables[idx].columns.len() {
            self.tables[idx].set_sort_direction(column, Some(direction), false);
            self.repaint.now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directions(flags: ColumnFlags, table: TableFlags) -> Vec<Option<SortDirection>> {
        available_directions(flags, table).collect()
    }

    #[test]
    fn a_header_goes_through_the_directions() {
        use SortDirection::{Ascending, Descending};
        let (none, table) = (ColumnFlags::empty(), TableFlags::SORTABLE);
        assert_eq!(directions(none, table), [Some(Ascending), Some(Descending)]);
        let optional = table | TableFlags::SORT_OPTIONAL;
        assert_eq!(
            directions(ColumnFlags::PREFER_SORT_DESCENDING, optional),
            [Some(Descending), Some(Ascending), None]
        );
        assert_eq!(
            directions(ColumnFlags::NO_SORT_ASCENDING, table),
            [Some(Descending)]
        );
        let neither = ColumnFlags::NO_SORT_ASCENDING | ColumnFlags::NO_SORT_DESCENDING;
        assert_eq!(directions(neither, table), [None]);
    }

    #[test]
    fn the_first_column_that_differs_decides() {
        let sort = |directions: &[(usize, SortDirection)]| TableSort {
            columns: directions
                .iter()
                .map(|&(column, direction)| SortColumn { column, direction })
                .collect(),
        };
        let compare =
            |sort: &TableSort, a: [i32; 2], b: [i32; 2]| sort.compare(|i| a[i].cmp(&b[i]));
        let both = sort(&[
            (1, SortDirection::Descending),
            (0, SortDirection::Ascending),
        ]);
        assert_eq!(compare(&both, [1, 5], [2, 4]), Ordering::Less);
        assert_eq!(compare(&both, [1, 5], [2, 5]), Ordering::Less);
        assert_eq!(compare(&both, [2, 5], [2, 5]), Ordering::Equal);
        assert_eq!(compare(&sort(&[]), [1, 5], [2, 5]), Ordering::Equal);
    }
}
