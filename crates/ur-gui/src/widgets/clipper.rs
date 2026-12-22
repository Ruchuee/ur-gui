use std::ops::Range;

use crate::Ui;
use crate::debug::log;
use crate::math::Dir;
use crate::nav::MoveFlags;

/// Lines of which only those in sight are submitted. See [`Ui::clipper`].
///
/// Ported from `imgui.cpp`, "ImGuiListClipper".
#[derive(Debug)]
pub struct Clipper {
    count: usize,
    /// 0 if it is not known yet.
    item_height: f32,
    start_y: f64,
    /// What to submit, in order and without overlaps once `is_resolved`.
    ranges: [Range<usize>; MAX_RANGES],
    range_count: usize,
    next: usize,
    /// How many of the first items were submitted to find out their height.
    measured: usize,
    /// How many of the first items were submitted without looking, because rows at the top of a
    /// table do not scroll.
    frozen: usize,
    /// How far the item that is measured has been moved to where that is possible.
    moved: f64,
    /// The focus had already been found before that item.
    focus_was_found: bool,
    is_started: bool,
    is_resolved: bool,
}

/// Further away than this, positions are not precise enough to measure an item. An error of a pixel
/// would add up to many rows.
const FAR_AWAY: f64 = (1 << 20) as f64;
/// How far out of sight an item is measured in that case.
const OUT_OF_SIGHT: f32 = 10_000.0;

/// What can be seen, the focus and where it may move, and what the application wants.
const MAX_RANGES: usize = 10;

impl Ui {
    /// For long lists of items that all have the same height: goes through only those that can be
    /// seen, and leaves the space for the others.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, lines: &[String]) {
    /// let mut clipper = ui.clipper(lines.len());
    /// while let Some(range) = clipper.step(ui) {
    ///     for line in &lines[range] {
    ///         ui.text(line);
    ///     }
    /// }
    /// # }
    /// ```
    pub fn clipper(&self, count: usize) -> Clipper {
        Clipper {
            count,
            item_height: 0.0,
            start_y: f64::from(self.cursor_pos().y),
            ranges: Default::default(),
            range_count: 0,
            next: 0,
            measured: 0,
            frozen: 0,
            moved: 0.0,
            focus_was_found: false,
            is_started: false,
            is_resolved: false,
        }
    }
}

impl Clipper {
    /// The distance from one item to the next, if it is known. Otherwise the first one is always
    /// submitted, to measure it.
    pub fn item_height(mut self, height: f32) -> Self {
        self.item_height = height;
        self
    }

    /// Submits these items even if they are out of sight. Only before the first
    /// [`step`](Self::step).
    pub fn include(&mut self, items: Range<usize>) {
        debug_assert!(!self.is_started, "`include` has to come before `step`");
        let end = items.end.min(self.count);
        if items.start < end {
            self.push(items.start..end);
        }
    }

    fn push(&mut self, range: Range<usize>) {
        if self.range_count < MAX_RANGES {
            self.ranges[self.range_count] = range;
            self.range_count += 1;
        } else {
            // More than can be kept apart.
            let last = &mut self.ranges[MAX_RANGES - 1];
            *last = last.start.min(range.start)..last.end.max(range.end);
        }
    }

    /// The items to submit next. `None` when that was all. Has to be called until then.
    pub fn step(&mut self, ui: &mut Ui) -> Option<Range<usize>> {
        let range = self.find_next(ui);
        if let Some(range) = &range {
            log!(ui, CLIPPER, "Items {range:?} of {}", self.count);
        }
        range
    }

    fn find_next(&mut self, ui: &mut Ui) -> Option<Range<usize>> {
        if self.count == 0 {
            return None;
        }
        if ui.current_table().is_some() {
            // Between two rows, nothing can be added to a table.
            if ui.end_row_for_clipper() && self.frozen < self.count && !self.is_started {
                self.frozen += 1;
                self.measured = self.frozen;
                return Some(self.frozen - 1..self.frozen);
            }
        } else if ui.is_skipping() {
            return None;
        }
        if !self.is_started {
            self.is_started = true;
            self.start_y = f64::from(ui.cursor_pos().y);
            if self.item_height <= 0.0 && self.frozen < self.count {
                self.measured = self.frozen + 1;
                self.move_first_closer(ui);
                return Some(self.frozen..self.frozen + 1);
            }
        }
        if self.frozen == self.count {
            return None;
        }
        if !self.is_resolved {
            if self.item_height <= 0.0 {
                self.item_height = self.measure(ui);
                debug_assert!(
                    self.item_height > 0.0,
                    "nothing was added for the first item, so its height is unknown"
                );
                if self.item_height <= 0.0 {
                    return None;
                }
            }
            // Where the first item would be if it had scrolled with the others.
            self.start_y -= self.frozen as f64 * f64::from(self.item_height);
            self.find_ranges(ui);
            self.is_resolved = true;
        }
        while self.next < self.range_count {
            let range = self.ranges[self.next].clone();
            self.next += 1;
            let start = range.start.max(self.measured);
            if start < range.end {
                self.seek(ui, start);
                return Some(start..range.end);
            }
        }
        self.seek(ui, self.count);
        None
    }

    /// Ported from the part about `LossynessOffset`. Upstream then assumes that the item has a
    /// single line.
    fn move_first_closer(&mut self, ui: &mut Ui) {
        self.focus_was_found = ui.nav.is_alive;
        if self.start_y.abs() < FAR_AWAY {
            return;
        }
        // It cannot be seen in either place.
        let y = ui.clip_rect().min.y - OUT_OF_SIGHT;
        self.moved = f64::from(y) - self.start_y;
        ui.layout().cursor.y = y;
        ui.skip_rows_for_clipper(0);
    }

    /// The height of the first item, after it has been submitted.
    fn measure(&mut self, ui: &mut Ui) -> f32 {
        let end = f64::from(ui.cursor_pos().y) - self.moved;
        if self.moved != 0.0 {
            // As if it had never been anywhere else.
            let moved = self.moved as f32;
            let current = ui.current_window();
            let layer = ui.windows[current].layout.nav_layer as usize;
            if ui.nav.is_alive && !self.focus_was_found {
                let rect = &mut ui.windows[current].nav.rects[layer];
                *rect = rect.translate([0.0, -moved]);
            }
            ui.layout().cursor.y = end as f32;
            ui.skip_rows_for_clipper(0);
        }
        // The layout only has whole pixels.
        ui.grid.round1((end - self.start_y) as f32)
    }

    /// Moves the cursor to where an item goes.
    fn seek(&self, ui: &mut Ui, index: usize) {
        let before = ui.cursor_pos().y;
        // Precise enough for millions of items.
        let y = self.start_y + index as f64 * f64::from(self.item_height);
        let spacing = ui.style.item_spacing.y;
        let height = self.item_height;
        let layout = ui.layout();
        let y = y as f32;
        layout.cursor.y = y;
        layout.cursor_max.y = layout.cursor_max.y.max(y - spacing);
        // As if the item before had just been added, for `scroll_here_y`.
        layout.previous_cursor.y = y - height;
        layout.previous_line_height = height - spacing;
        if ui.current_table().is_some() {
            let rows = f64::from(y - before) / f64::from(height);
            ui.skip_rows_for_clipper((rows + 0.5).max(0.0) as usize);
        }
    }

    /// The items between two positions, and some more before and after.
    fn at(&self, from: f32, to: f32, before: usize, after: usize) -> Range<usize> {
        let index = |y: f32| (f64::from(y) - self.start_y) / f64::from(self.item_height);
        let last = self.count - 1;
        let start = (index(from).max(0.0) as usize).saturating_sub(before);
        let start = start.min(last);
        let end = (index(to).max(0.0) + 0.999_999) as usize + after;
        start..end.clamp(start + 1, self.count)
    }

    fn find_ranges(&mut self, ui: &Ui) {
        if ui.is_capturing() {
            self.push(0..self.count);
            return;
        }
        let current = ui.current_window();
        let window = &ui.windows[current];
        let is_searched = ui.nav.move_scoring
            && ui
                .windows
                .focused
                .is_some_and(|focused| ui.windows[focused].nav.root == window.nav.root);
        let clip_dir = ui.nav_clip_dir();
        let before = usize::from(is_searched && clip_dir == Some(Dir::Up));
        let after = usize::from(is_searched && clip_dir == Some(Dir::Down));
        if is_searched {
            let from = ui.nav_scoring_rect();
            self.push(self.at(from.min.y, from.max.y, before, after));
            if let Some(rect) = ui.nav.no_clip_rect {
                self.push(self.at(rect.min.y, rect.max.y, before, after));
            }
            // From the first item, Shift+Tab goes to the last one.
            if ui.nav.move_flags.contains(MoveFlags::TABBING) && ui.nav.is_tabbing_back() {
                self.push(self.count - 1..self.count);
            }
        }
        if let Some((focused, rect)) = ui.nav_rect_of_focused()
            && focused == current
        {
            self.push(self.at(rect.min.y, rect.max.y, 0, 0));
        }
        let (mut top, mut bottom) = (window.clip_rect.min.y, window.clip_rect.max.y);
        if ui.multi_select.is_box_active_in(current) {
            // Items react a little beyond their line.
            let spacing = ui.style.item_spacing.y;
            top -= spacing;
            bottom += spacing;
            if let Some(rect) = ui.multi_select.unclipped_rect() {
                self.push(self.at(rect.min.y - spacing, rect.max.y + spacing, 0, 0));
            }
        }
        self.push(self.at(top, bottom, before, after));

        let ranges = &mut self.ranges[..self.range_count];
        ranges.sort_unstable_by_key(|range| range.start);
        let mut count = 0;
        for i in 0..ranges.len() {
            let range = ranges[i].clone();
            if count > 0 && ranges[count - 1].end >= range.start {
                ranges[count - 1].end = ranges[count - 1].end.max(range.end);
            } else {
                ranges[count] = range;
                count += 1;
            }
        }
        self.range_count = count;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clipper(count: usize) -> Clipper {
        Clipper {
            count,
            item_height: 10.0,
            start_y: 100.0,
            ranges: Default::default(),
            range_count: 0,
            next: 0,
            measured: 0,
            frozen: 0,
            moved: 0.0,
            focus_was_found: false,
            is_started: false,
            is_resolved: false,
        }
    }

    #[test]
    fn positions_become_items() {
        let clipper = clipper(100);
        assert_eq!(clipper.at(100.0, 130.0, 0, 0), 0..3);
        assert_eq!(clipper.at(105.0, 131.0, 0, 0), 0..4);
        assert_eq!(clipper.at(150.0, 160.0, 1, 1), 4..7);
        // There is always at least one, so that the end can be scrolled to.
        assert_eq!(clipper.at(5000.0, 6000.0, 0, 0), 99..100);
        assert_eq!(clipper.at(-50.0, -20.0, 0, 0), 0..1);
    }

    #[test]
    fn too_many_ranges_are_joined() {
        let mut clipper = clipper(1000);
        for i in 0..20 {
            clipper.include(i * 10..i * 10 + 1);
        }
        assert_eq!(clipper.range_count, MAX_RANGES);
        assert_eq!(clipper.ranges[MAX_RANGES - 1], 90..191);
    }
}
