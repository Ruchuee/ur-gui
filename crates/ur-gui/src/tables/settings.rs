//! What the user has done to the columns, as it is saved.
//!
//! Ported from `imgui_tables.cpp`, "Tables: Settings (.ini data)". A table has its own state,
//! which is only compared with what was saved when it is shown for the first time and when the
//! settings are written.

use std::fmt::Write;

use super::layout::match_columns;
use super::{ColumnState, SortDirection, TableFlags, TableState, Tables};
use crate::context::{SettingsWriter, write_last_used};
use crate::id::{Id, Storage};

/// What is saved of a table. `None` is what the application says.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TableSettings {
    /// Only to tell entries apart when reading the file.
    pub name: String,
    /// The font size that the widths are for.
    font_size: f32,
    columns: Vec<ColumnSettings>,
    /// The day when it was shown the last time, if that is known and not today.
    pub last_used: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ColumnSettings {
    id: Option<Id>,
    width: Option<f32>,
    weight: Option<f32>,
    order: Option<usize>,
    is_shown: Option<bool>,
    sort: Option<(usize, SortDirection)>,
}

impl TableSettings {
    /// Whether there is anything that differs from what the application says.
    fn is_empty(&self) -> bool {
        self.columns.iter().all(|column| {
            let id = column.id;
            *column
                == ColumnSettings {
                    id,
                    ..ColumnSettings::default()
                }
        })
    }

    pub fn read(name: &str, lines: &mut dyn Iterator<Item = &str>) -> Self {
        let mut settings = Self {
            name: name.to_owned(),
            ..Self::default()
        };
        for line in lines {
            if let Some(size) = line.strip_prefix("FontSize=") {
                settings.font_size = size.parse().unwrap_or(0.0);
            } else if let Some(day) = line.strip_prefix("LastUsed=") {
                settings.last_used = day.parse().ok();
            } else if let Some(line) = line.strip_prefix("Column") {
                settings.columns.push(ColumnSettings::read(line));
            }
        }
        settings
    }

    /// If `is_dated`, along with the day when it was used.
    pub fn write(&self, id: Id, is_dated: bool, out: &mut SettingsWriter<'_>) {
        if self.is_empty() {
            return;
        }
        out.entry(&format!("{:08X} {}", id.raw(), self.name));
        // Writing to a string does not fail.
        if self.columns.iter().any(|column| column.width.is_some()) {
            let _ = writeln!(out, "FontSize={}", self.font_size);
        }
        for column in &self.columns {
            let _ = column.write(out);
        }
        if is_dated {
            write_last_used(out, self.last_used);
        }
    }
}

impl ColumnSettings {
    /// Reads what [`write`](Self::write) has written. What cannot be understood is left out.
    fn read(line: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in line.split(' ').filter_map(|part| part.split_once('=')) {
            let positive = || {
                value
                    .parse()
                    .ok()
                    .filter(|v: &f32| v.is_finite() && *v > 0.0)
            };
            match key {
                "ID" => {
                    let id = u32::from_str_radix(value, 16).ok();
                    settings.id = id.and_then(Id::from_raw);
                }
                "Width" => settings.width = positive(),
                "Weight" => settings.weight = positive(),
                "Order" => settings.order = value.parse().ok(),
                "Visible" => settings.is_shown = Some(value == "1"),
                "Sort" => {
                    let (place, direction) = match value.strip_suffix('v') {
                        Some(place) => (place, SortDirection::Descending),
                        None => (value.trim_end_matches('^'), SortDirection::Ascending),
                    };
                    settings.sort = place.parse().ok().map(|place| (place, direction));
                }
                _ => {}
            }
        }
        settings
    }

    fn write(&self, out: &mut SettingsWriter<'_>) -> std::fmt::Result {
        out.write_str("Column")?;
        if let Some(id) = self.id {
            write!(out, " ID={:08X}", id.raw())?;
        }
        if let Some(width) = self.width {
            write!(out, " Width={width}")?;
        }
        if let Some(weight) = self.weight {
            write!(out, " Weight={weight:.4}")?;
        }
        if let Some(is_shown) = self.is_shown {
            write!(out, " Visible={}", u8::from(is_shown))?;
        }
        if let Some(order) = self.order {
            write!(out, " Order={order}")?;
        }
        if let Some((place, direction)) = self.sort {
            let arrow = match direction {
                SortDirection::Ascending => '^',
                SortDirection::Descending => 'v',
            };
            write!(out, " Sort={place}{arrow}")?;
        }
        writeln!(out)
    }
}

impl TableState {
    /// Ported from `TableSaveSettings`.
    fn settings(&self) -> TableSettings {
        let has = |flag| self.flags.contains(flag);
        let is_sorted = has(TableFlags::SORTABLE);
        let save = |column: &ColumnState| {
            let resized = has(TableFlags::RESIZABLE) && column.can_resize;
            let default = column.init_width.or(column.stretches.then_some(1.0));
            let changed = |value: Option<f32>| {
                value.filter(|value| {
                    resized && default.is_none_or(|default| (value - default).abs() > 1e-4)
                })
            };
            let shows =
                has(TableFlags::HIDEABLE) && column.is_user_enabled == column.starts_hidden();
            ColumnSettings {
                id: column.id,
                width: changed(column.width_request).filter(|_| !column.stretches),
                weight: changed(column.stretch_weight).filter(|_| column.stretches),
                order: (!self.is_default_order).then_some(column.display_order),
                is_shown: shows.then_some(column.is_user_enabled),
                sort: column.sort.filter(|_| is_sorted),
            }
        };
        TableSettings {
            name: self.name.clone(),
            font_size: self.reference_size,
            columns: self.columns.iter().map(save).collect(),
            last_used: None,
        }
    }

    /// Ported from `TableLoadSettingsForColumns`.
    pub(super) fn apply_settings(&mut self, settings: &TableSettings) {
        let saved: Vec<_> = settings.columns.iter().map(|column| column.id).collect();
        let ids: Vec<_> = self.columns.iter().map(|column| column.id).collect();
        let is_sorted = settings.columns.iter().any(|column| column.sort.is_some());
        let is_ordered = settings.columns.iter().any(|column| column.order.is_some());
        // The next frame adjusts the widths if the font is another one by now.
        if settings.font_size > 0.0 {
            self.reference_size = settings.font_size;
        }
        for (column, from) in self.columns.iter_mut().zip(match_columns(&saved, &ids)) {
            let saved = from.map(|from| settings.columns[from]).unwrap_or_default();
            if let Some(width) = saved.width.filter(|_| !column.stretches) {
                column.width_request = Some(width);
                column.auto_fit_frames = 0;
            }
            if let Some(weight) = saved.weight.filter(|_| column.stretches) {
                column.stretch_weight = Some(weight);
                column.auto_fit_frames = 0;
            }
            if let Some(is_shown) = saved.is_shown {
                column.is_user_enabled = is_shown;
                column.is_user_enabled_next = is_shown;
            }
            if is_ordered {
                column.display_order = saved.order.unwrap_or(usize::MAX);
            }
            if is_sorted {
                column.sort = saved.sort;
            }
        }
        self.is_sort_dirty = true;
    }
}

impl Tables {
    /// Lets all tables take over settings that have just been loaded.
    pub fn reload_settings(&mut self) {
        for table in &mut self.arena {
            table.loads_settings = true;
        }
    }

    /// Brings the saved settings up to date.
    pub fn store_settings(&self, settings: &mut Storage<TableSettings>) {
        for table in &self.arena {
            // If it has not been shown since they were loaded, they are newer.
            if !table.flags.contains(TableFlags::NO_SAVED_SETTINGS) && !table.loads_settings {
                settings.insert(table.id, table.settings());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_can_be_read() {
        let column = ColumnSettings {
            id: Some(Id::new("Name")),
            width: Some(82.5),
            order: Some(3),
            is_shown: Some(false),
            sort: Some((1, SortDirection::Descending)),
            weight: None,
        };
        let settings = TableSettings {
            name: "Window/Files".into(),
            font_size: 14.0,
            columns: vec![column, ColumnSettings::default()],
            last_used: Some(20_000),
        };
        let mut text = String::new();
        let id = Id::new("table");
        settings.write(id, true, &mut SettingsWriter::new("Table", &mut text));
        let mut lines = text.lines();
        let header = format!("[Table][{:08X} Window/Files]", id.raw());
        assert_eq!(lines.next(), Some(header.as_str()));
        assert_eq!(TableSettings::read("Window/Files", &mut lines), settings);
    }

    #[test]
    fn nonsense_is_ignored() {
        let column =
            ColumnSettings::read(" Width=-4 Weight=NaN Order=x Sort=v ID=zz Visible Foo=1");
        assert_eq!(column, ColumnSettings::default());
    }

    #[test]
    fn what_was_not_changed_is_not_written() {
        let mut text = String::new();
        let settings = TableSettings {
            columns: vec![ColumnSettings {
                id: Some(Id::new("Name")),
                ..Default::default()
            }],
            ..Default::default()
        };
        settings.write(
            Id::new("table"),
            true,
            &mut SettingsWriter::new("Table", &mut text),
        );
        assert_eq!(text, "");
    }
}
