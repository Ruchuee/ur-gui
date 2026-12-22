//! What the debug window shows of tables.
//!
//! Ported from `DebugNodeTable` in `imgui_tables.cpp`.

use super::{TableState, Tables};
use crate::debug::{Entry, shown_flags, shown_id, shown_rect};
use crate::math::Rect;
use crate::viewport::ViewportId;
use crate::window::Windows;

/// A rectangle of a table that can be drawn over all tables. The last ones are for each column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TableRect {
    Outer,
    Inner,
    #[default]
    Work,
    HostClip,
    InnerClip,
    BackgroundClip,
    Columns,
    ColumnsWork,
    ColumnsClip,
    ColumnsContent,
    ColumnsHeaders,
}

impl TableRect {
    pub const ALL: [(&'static str, Self); 11] = [
        ("Outer", Self::Outer),
        ("Inner", Self::Inner),
        ("Work", Self::Work),
        ("Clip of the window", Self::HostClip),
        ("Inner clip", Self::InnerClip),
        ("Clip of the background", Self::BackgroundClip),
        ("Columns", Self::Columns),
        ("Work of the columns", Self::ColumnsWork),
        ("Clip of the columns", Self::ColumnsClip),
        ("Content of the columns", Self::ColumnsContent),
        ("Headers of the columns", Self::ColumnsHeaders),
    ];
}

impl TableState {
    fn rects(&self, kind: TableRect) -> Vec<Rect> {
        let (top, bottom) = (self.inner_clip.min.y, self.inner_clip.max.y);
        let column = |range: &dyn Fn(&super::ColumnState) -> [f32; 2]| {
            let shown = self.columns.iter().filter(|column| column.is_enabled);
            let ranges = shown.map(range);
            ranges
                .map(|[left, right]| Rect::new([left, top], [right, bottom]))
                .collect()
        };
        match kind {
            TableRect::Outer => vec![self.outer_rect],
            TableRect::Inner => vec![self.inner_rect],
            TableRect::Work => vec![self.work_rect],
            TableRect::HostClip => vec![self.host_clip],
            TableRect::InnerClip => vec![self.inner_clip],
            TableRect::BackgroundClip => vec![self.background_clip],
            TableRect::Columns => column(&|c| [c.min_x, c.max_x]),
            TableRect::ColumnsWork => column(&|c| [c.work_min_x, c.work_max_x]),
            TableRect::ColumnsClip => column(&|c| c.clip_x),
            TableRect::ColumnsContent => {
                column(&|c| [c.work_min_x, c.content_max.max(c.content_max_frozen)])
            }
            TableRect::ColumnsHeaders => column(&|c| [c.work_min_x, c.content_max_headers]),
        }
    }

    fn describe(&self, viewport: Option<ViewportId>, frame: u64) -> Entry {
        let is_shown = self.last_frame_active + 1 >= frame;
        let mut entry = Entry::new(format!(
            "{} {}, {} columns{}",
            self.name,
            shown_id(Some(self.id)),
            self.columns.len(),
            if is_shown { "" } else { ", not shown" }
        ))
        .dimmed(!is_shown)
        .area(viewport.filter(|_| is_shown), self.outer_rect);
        entry.line(format!(
            "Flags: {}, sizing: {:?}",
            shown_flags(self.flags),
            self.sizing
        ));
        entry.line(format!("Outside: {}", shown_rect(self.outer_rect)));
        entry.line(format!(
            "Needs a width of {:.1}, padding of cells {:.1}, between them {:.1} and {:.1}, \
             outside {:.1}",
            self.auto_fit_width,
            self.cell_padding,
            self.cell_spacing[0],
            self.cell_spacing[1],
            self.outer_padding
        ));
        entry.line(format!(
            "Under the mouse: column {:?}, border {:?}. Resized: {:?}",
            self.hovered_column, self.hovered_border, self.resized
        ));
        let instances = self.instances.iter().map(|instance| {
            Entry::new(format!(
                "{}, {:.1} high, headers {:.1}, frozen {:.1}, row {:?} under the mouse",
                shown_id(Some(instance.id)),
                instance.outer_height,
                instance.headers_height,
                instance.frozen_height,
                instance.hovered_row
            ))
        });
        entry.group("Instances", instances);

        let columns = self.columns.iter().enumerate().map(|(i, column)| {
            let name = self.names.get(column.name.clone()).unwrap_or_default();
            let rect = Rect::new(
                [column.min_x, self.outer_rect.min.y],
                [column.max_x, self.outer_rect.max.y],
            );
            let mut entry = Entry::new(format!(
                "{i} {name:?}, in place {}, {:.1} to {:.1}, {:.1} wide{}",
                column.display_order,
                column.min_x,
                column.max_x,
                column.width_given,
                match (column.is_enabled, column.is_visible) {
                    (false, _) => ", hidden",
                    (true, false) => ", out of sight",
                    (true, true) => "",
                }
            ))
            .dimmed(!column.is_enabled)
            .area(viewport.filter(|_| is_shown && column.is_enabled), rect);
            entry.line(format!("Flags: {}", shown_flags(column.flags)));
            entry.line(format!(
                "Wanted width: {:?}, share: {:?}, for all of the content: {:.1}, at most {:.1}",
                column.width_request, column.stretch_weight, column.width_auto, column.width_max
            ));
            entry.line(format!(
                "Content from {:.1} to {:.1}, the space for it ends at {:.1}",
                column.work_min_x, column.content_max, column.work_max_x
            ));
            entry.line(format!("Sorted: {:?}", column.sort));
            entry
        });
        entry.group("Columns", columns);
        entry
    }
}

impl Tables {
    pub fn describe(&self, windows: &Windows, frame: u64) -> Vec<Entry> {
        let tables = self.arena.iter();
        tables
            .map(|table| table.describe(windows[table.outer].viewport, frame))
            .collect()
    }

    /// The rectangles of all tables that are shown.
    pub fn all_rects(
        &self,
        kind: TableRect,
        windows: &Windows,
        frame: u64,
    ) -> Vec<(ViewportId, Rect)> {
        let shown = self
            .arena
            .iter()
            .filter(|t| t.last_frame_active + 1 >= frame);
        shown
            .filter_map(|table| Some((windows[table.outer].viewport?, table)))
            .flat_map(|(viewport, table)| {
                let rects = table.rects(kind).into_iter();
                rects.map(move |rect| (viewport, rect))
            })
            .collect()
    }
}
