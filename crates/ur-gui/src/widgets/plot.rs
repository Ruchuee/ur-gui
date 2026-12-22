use std::fmt::Write;
use std::ops::RangeInclusive;

use crate::Ui;
use crate::id::visible_label;
use crate::item::{ItemFlags, ItemOptions};
use crate::math::{Rect, Vec2, vec2};
use crate::style::Col;
use crate::widgets::ButtonFlags;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Lines,
    Histogram,
}

/// A small chart of some values. See [`Ui::plot_lines`] and [`Ui::plot_histogram`].
///
/// ```
/// # use ur_gui::{Plot, Ui};
/// # fn example(ui: &mut Ui, frame_times: &[f32], next: usize) {
/// // A ring buffer, of which `next` is the oldest entry.
/// Plot::lines("Frame times", frame_times)
///     .offset(next)
///     .range(0.0..=33.0)
///     .size([0.0, 80.0])
///     .show(ui);
/// # }
/// ```
#[must_use = "a plot is not shown until `show` is called"]
#[derive(Clone, Debug)]
pub struct Plot<'a> {
    kind: Kind,
    label: &'a str,
    values: &'a [f32],
    offset: usize,
    range: Option<RangeInclusive<f32>>,
    size: Vec2,
    overlay: &'a str,
}

impl<'a> Plot<'a> {
    /// A line from value to value.
    pub fn lines(label: &'a str, values: &'a [f32]) -> Self {
        Self {
            kind: Kind::Lines,
            label,
            values,
            offset: 0,
            range: None,
            size: Vec2::ZERO,
            overlay: "",
        }
    }

    /// A bar for each value.
    pub fn histogram(label: &'a str, values: &'a [f32]) -> Self {
        Self {
            kind: Kind::Histogram,
            ..Self::lines(label, values)
        }
    }

    /// Which value comes first. The ones before it follow after the last.
    pub fn offset(mut self, offset: usize) -> Self {
        self.offset = offset;
        self
    }

    /// The values at the lower and the upper edge. Without this, the smallest and the largest.
    pub fn range(mut self, range: RangeInclusive<f32>) -> Self {
        self.range = Some(range);
        self
    }

    /// For each axis, 0 is the usual size, and a negative value is the distance to keep from the
    /// lower right corner of the window.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.size = size.into();
        self
    }

    /// Text on top of the plot.
    pub fn overlay(mut self, text: &'a str) -> Self {
        self.overlay = text;
        self
    }

    fn scale(&self) -> (f32, f32) {
        if let Some(range) = &self.range {
            return (*range.start(), *range.end());
        }
        // Skips what is no number.
        let known = self.values.iter().copied().filter(|v| !v.is_nan());
        known.fold((f32::MAX, f32::MIN), |(min, max), v| {
            (min.min(v), max.max(v))
        })
    }

    /// Returns the index of the value under the mouse, if any.
    ///
    /// Ported from `PlotEx`.
    pub fn show(self, ui: &mut Ui) -> Option<usize> {
        if ui.is_skipping() {
            return None;
        }
        let id = ui.id(self.label);
        let label = visible_label(self.label);
        let label_size = ui.text_size(label);
        let default = vec2(ui.item_width(), ui.frame_height());
        let size = ui.resolve_size(self.size, default);
        let frame = Rect::from_min_size(ui.cursor_pos(), size);
        let inner = frame.expand(-ui.style.frame_padding);
        let total = ui.rect_with_label(frame, label_size);
        ui.item_size(total.size(), Some(ui.frame_baseline()));
        let options = ItemOptions {
            nav_rect: Some(frame),
            flags: ItemFlags::NO_NAV,
            ..ItemOptions::default()
        };
        if !ui.item_add_with(total, Some(id), options) {
            return None;
        }
        let button = ui.button_behavior(frame, id, ButtonFlags::empty());
        let background = ui.color(Col::FrameBg);
        ui.draw_frame(frame, background, ui.style.frame_rounding);

        let is_lines = self.kind == Kind::Lines;
        // Lines go from one value to the next, so there is one less.
        let missing = usize::from(is_lines);
        let count = self.values.len();
        let mut hovered = None;
        if count > missing && inner.width() > 0.0 {
            if button.hovered
                && let Some(mouse) = ui.input.mouse_pos()
                && inner.contains(mouse)
            {
                let t = ((mouse.x - inner.min.x) / inner.width()).clamp(0.0, 0.999_9);
                let index = (t * (count - missing) as f32) as usize;
                hovered = Some(index);
                self.show_tooltip(ui, index);
            }
            self.draw(ui, inner, hovered);
        }
        if !self.overlay.is_empty() {
            let size = ui.text_size(self.overlay);
            let padding = vec2(0.0, ui.style.frame_padding.y);
            let area = Rect::new(frame.min + padding, frame.max);
            ui.draw_text_aligned(area, self.overlay, size, vec2(0.5, 0.0), frame);
        }
        ui.draw_label(frame, label);
        hovered.map(|index| (index + self.offset) % count)
    }

    fn value(&self, index: usize) -> f32 {
        self.values[(index + self.offset) % self.values.len()]
    }

    fn show_tooltip(&self, ui: &mut Ui, index: usize) {
        let mut text = std::mem::take(&mut ui.scratch);
        text.clear();
        // Writing to a string does not fail.
        let _ = write!(text, "{index}: {:.4}", self.value(index));
        if self.kind == Kind::Lines {
            let _ = write!(text, "\n{}: {:.4}", index + 1, self.value(index + 1));
        }
        ui.tooltip_with(true, |ui| ui.text(&text));
        ui.scratch = text;
    }

    fn draw(&self, ui: &mut Ui, inner: Rect, hovered: Option<usize>) {
        let is_lines = self.kind == Kind::Lines;
        let missing = usize::from(is_lines);
        let steps = self.values.len() - missing;
        // There is no use in more than one per pixel.
        let pixels = (inner.width() * ui.grid.density()).max(1.0) as usize;
        let shown = steps.min(pixels);
        let (min, max) = self.scale();
        let range = max - min;
        // From 0 at the top to 1 at the bottom. No number is as good as the lowest one.
        let height_of = |v: f32| {
            if range == 0.0 || v.is_nan() {
                1.0
            } else {
                1.0 - ((v - min) / range).clamp(0.0, 1.0)
            }
        };
        // Bars start at zero, if that is in sight.
        let zero = height_of(0.0);
        let (base, highlight) = if is_lines {
            (Col::PlotLines, Col::PlotLinesHovered)
        } else {
            (Col::PlotHistogram, Col::PlotHistogramHovered)
        };
        let (base, highlight) = (ui.color(base), ui.color(highlight));
        let (grid, pixel) = (ui.grid, ui.grid.pixel());
        let thickness = grid.length(1.0);
        let place = |t: f32, height: f32| inner.min + inner.size() * vec2(t, height);
        let index_at = |i: usize| i * steps / shown;
        let mut p = ui.draw_list();
        if is_lines {
            let mut path = p.path();
            for i in 0..=shown {
                let index = if i == shown { steps } else { index_at(i) };
                let t = i as f32 / shown as f32;
                path.line_to(place(t, height_of(self.value(index))));
            }
            path.stroke(base, thickness);
            if let Some(index) = hovered {
                // The part between the two values.
                let i = index * shown / steps;
                let ends = [i, i + 1].map(|i| {
                    let index = if i >= shown { steps } else { index_at(i) };
                    place(i as f32 / shown as f32, height_of(self.value(index)))
                });
                p.line(ends[0], ends[1]).stroke(highlight, thickness);
            }
            return;
        }
        for i in 0..shown {
            let index = index_at(i);
            let left = grid.round1(place(i as f32 / shown as f32, 0.0).x);
            let mut right = grid.round1(place((i + 1) as f32 / shown as f32, 0.0).x);
            if right - left >= pixel * 2.0 {
                right -= pixel;
            }
            let height = height_of(self.value(index));
            let (top, bottom) = (height.min(zero), height.max(zero));
            let rect = Rect::new(
                [left, grid.round1(place(0.0, top).y)],
                [right, grid.round1(place(0.0, bottom).y)],
            );
            let is_hovered = hovered.is_some_and(|hovered| {
                index <= hovered && hovered < index_at(i + 1).max(index + 1)
            });
            let color = if is_hovered { highlight } else { base };
            if rect.height() > 0.0 {
                p.rect(rect).fill(color);
            }
        }
    }
}

impl Ui {
    /// A small line chart. For its options, see [`Plot`].
    pub fn plot_lines(&mut self, label: &str, values: &[f32]) {
        Plot::lines(label, values).show(self);
    }

    /// A small bar chart. For its options, see [`Plot`].
    pub fn plot_histogram(&mut self, label: &str, values: &[f32]) {
        Plot::histogram(label, values).show(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_ignores_what_is_no_number() {
        let values = [1.0, f32::NAN, -2.0];
        assert_eq!(Plot::lines("", &values).scale(), (-2.0, 1.0));
        assert_eq!(
            Plot::lines("", &values).range(0.0..=5.0).scale(),
            (0.0, 5.0)
        );
    }

    #[test]
    fn a_ring_buffer_starts_anywhere() {
        let values = [3.0, 4.0, 1.0, 2.0];
        let plot = Plot::histogram("", &values).offset(2);
        let order: Vec<_> = (0..4).map(|i| plot.value(i)).collect();
        assert_eq!(order, [1.0, 2.0, 3.0, 4.0]);
    }
}
