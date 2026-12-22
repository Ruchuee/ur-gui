use std::fmt::Write;
use std::ops::{BitAnd, BitOr, Not};

use crate::Ui;
use crate::anim::mix;
use crate::draw::below_border;
use crate::id::{Id, visible_label};
use crate::item::ItemFlags;
use crate::math::{Color, Rect, Vec2, vec2};
use crate::style::Col;
use crate::widgets::{ButtonFlags, ButtonResponse};

/// A square or round box with a label.
struct ToggleBox {
    id: Id,
    rect: Rect,
    response: ButtonResponse,
}

impl Ui {
    /// What checkboxes and radio buttons have in common. `None` if it cannot be seen.
    ///
    /// `mark` stands for its state where there is only text, and `width` is how wide the box is
    /// compared to its height.
    fn toggle_box(&mut self, label: &str, mark: &'static str, width: f32) -> Option<ToggleBox> {
        if self.is_skipping() {
            return None;
        }
        let (id, label) = self.id_and_visible(label);
        let label_size = self.text_size(label);
        let frame_height = self.frame_height();
        let side = self.grid.length(frame_height * self.style.toggle_size);
        let box_size = vec2(self.grid.round1(side * width), side);
        let spacing = self.style.item_inner_spacing.x;
        let width = if label.is_empty() {
            box_size.x
        } else {
            box_size.x + spacing + label_size.x
        };
        let pos = self.cursor_pos();
        let height = label_size.y + self.style.frame_padding.y * 2.0;
        let rect = Rect::from_min_size(pos, [width, height]);
        self.item_size(rect.size(), Some(self.frame_baseline()));
        if !self.item_add(rect, Some(id)) {
            return None;
        }
        let response = self.button_behavior(rect, id, ButtonFlags::empty());
        if response.pressed {
            self.mark_edited(id);
        }
        self.draw_nav_cursor(rect, id);
        let color = self.color(Col::Text);
        let label_pos = pos + vec2(box_size.x + spacing, self.style.frame_padding.y);
        self.mark_next_text(mark, "");
        self.note_text(label_pos, label);
        self.draw_list().text(label_pos, label).fill(color);
        let top = self.grid.round1((frame_height - side) * 0.5);
        Some(ToggleBox {
            id,
            rect: Rect::from_min_size(pos + vec2(0.0, top), box_size),
            response,
        })
    }

    /// How far something is on, from 0 to 1, right after it may have been `pressed`.
    fn toggled(&mut self, id: Id, on: bool, pressed: bool) -> f32 {
        let target = f32::from(u8::from(on));
        let duration = self.style.toggle_duration;
        if pressed && duration > 0.0 {
            self.start_switch(id, 1.0 - target);
        }
        self.switch_value(id, target, duration)
    }

    /// The background of something that is on, off or in between.
    fn toggle_color(&mut self, id: Id, response: ButtonResponse, on: f32) -> Color {
        let selected = self.color(Col::CheckboxSelectedBg);
        let text = self.color(Col::Text);
        // It stays recognizable as being on, and gets a little lighter, or darker if text is dark.
        let selected = [0.0, 0.12, 0.2].map(|t| selected.lerp(text.with_alpha(selected.a), t));
        let normal = [Col::FrameBg, Col::FrameBgHovered, Col::FrameBgActive];
        let normal = normal.map(|col| self.color(col));
        let colors = std::array::from_fn(|i| mix(normal[i], selected[i], on));
        self.level_color(id, response.level(), colors)
    }

    /// A box to be ticked. Returns whether it was clicked, and thereby `value` changed.
    pub fn checkbox(&mut self, label: &str, value: &mut bool) -> bool {
        let mark = if self.items.flags.contains(ItemFlags::MIXED_VALUE) {
            "[~]"
        } else if *value {
            "[x]"
        } else {
            "[ ]"
        };
        let Some(ToggleBox { id, rect, response }) = self.toggle_box(label, mark, 1.0) else {
            return false;
        };
        if response.pressed {
            *value = !*value;
        }
        let is_mixed = self.items.last.flags.contains(ItemFlags::MIXED_VALUE);
        let on = self.toggled(id, *value || is_mixed, response.pressed && !is_mixed);
        let background = self.toggle_color(id, response, on);
        self.draw_frame(rect, background, self.style.frame_rounding);
        let color = self.color(Col::CheckMark);
        let side = rect.width();
        let inset = |part: f32| self.grid.floor1(side / part).max(self.grid.pixel());
        let (large, small) = (inset(3.6), inset(6.0));
        if is_mixed {
            let square = rect.expand(Vec2::splat(-large));
            self.draw_list().rect(square).fill(color);
        } else if on > 0.0 {
            // It grows while it appears.
            let size = (side - small * 2.0) * (0.6 + 0.4 * on);
            let pos = if on < 1.0 {
                rect.center() - Vec2::splat(size * 0.5)
            } else {
                rect.min + Vec2::splat(small)
            };
            self.draw_list()
                .check_mark(pos, size, color.multiply_alpha(on));
        }
        response.pressed
    }

    /// A switch, for something that takes effect right away. Otherwise it is like a
    /// [`checkbox`](Self::checkbox). Returns whether it was clicked, and thereby `value` changed.
    pub fn switch(&mut self, label: &str, value: &mut bool) -> bool {
        let mark = if *value { "[on]" } else { "[off]" };
        let Some(ToggleBox { id, rect, response }) = self.toggle_box(label, mark, 1.75) else {
            return false;
        };
        if response.pressed {
            *value = !*value;
        }
        let on = self.toggled(id, *value, response.pressed);
        let background = self.toggle_color(id, response, on);
        self.draw_frame(rect, background, rect.height() * 0.5);
        // In between, the knob is a little longer, as if it was made of something soft.
        let gap = self
            .grid
            .length(rect.height() * 0.15)
            .max(self.grid.pixel());
        let radius = rect.height() * 0.5 - gap;
        let stretch = radius * (1.0 - (on * 2.0 - 1.0).abs()) * 0.4;
        let left = rect.min.x + gap + (rect.width() - rect.height()) * on - stretch * on;
        let knob = Rect::new(
            [left, rect.min.y + gap],
            [left + radius * 2.0 + stretch, rect.max.y - gap],
        );
        let color = mix(
            self.color(Col::TextDisabled),
            self.color(Col::CheckMark),
            on,
        );
        self.draw_list().rect(knob).rounding(radius).fill(color);
        response.pressed
    }

    /// A checkbox for some bits of a number or of a type made with `bitflags`. It shows a square
    /// if only some of them are set.
    ///
    /// ```
    /// # use ur_gui::{Ui, WindowFlags};
    /// # fn example(ui: &mut Ui, flags: &mut WindowFlags) {
    /// ui.checkbox_flags("No title bar", flags, WindowFlags::NO_TITLE_BAR);
    /// # }
    /// ```
    pub fn checkbox_flags<T>(&mut self, label: &str, flags: &mut T, bits: T) -> bool
    where
        T: Copy + PartialEq + BitAnd<Output = T> + BitOr<Output = T> + Not<Output = T>,
    {
        let is_set = *flags & bits;
        let mut all = is_set == bits;
        let is_mixed = !all && is_set != bits & !bits;
        let changed = self.with_item_flags(ItemFlags::MIXED_VALUE, is_mixed, |ui| {
            ui.checkbox(label, &mut all)
        });
        if changed {
            *flags = if all { *flags | bits } else { *flags & !bits };
        }
        changed
    }

    /// One of several options, of which `selected` says whether it is the chosen one. Returns
    /// whether it was clicked.
    pub fn radio_button(&mut self, label: &str, selected: bool) -> bool {
        let mark = if selected { "(x)" } else { "( )" };
        let Some(ToggleBox { id, rect, response }) = self.toggle_box(label, mark, 1.0) else {
            return false;
        };
        let is_mixed = self.items.last.flags.contains(ItemFlags::MIXED_VALUE);
        // The application only knows in the next frame that it is the chosen one now.
        if response.pressed && !selected && self.style.toggle_duration > 0.0 {
            self.start_switch(id, 0.0);
        }
        let target = f32::from(u8::from(selected && !is_mixed));
        let on = self.switch_value(id, target, self.style.toggle_duration);
        let background = self.toggle_color(id, response, on);
        let color = self.color(Col::CheckMark);
        let border = self.style.frame_border_size;
        let (border_color, shadow) = (self.color(Col::Border), self.color(Col::BorderShadow));
        let pixel = self.grid.pixel();
        let (center, radius) = (rect.center(), (rect.width() - pixel) * 0.5);
        let mark = rect.width() * (1.0 - self.style.radio_mark_size) * 0.5;
        let inset = self.grid.floor1(mark).max(pixel);
        let mut p = self.draw_list();
        p.circle(center, radius).fill(background);
        if on > 0.0 {
            p.circle(center, (radius - inset) * on).fill(color);
        }
        if border > 0.0 {
            if !shadow.is_invisible() {
                p.circle(center + Vec2::splat(pixel), radius)
                    .stroke(shadow, border);
            }
            p.circle(center, radius).stroke(border_color, border);
        }
        response.pressed
    }

    /// A [`radio_button`](Self::radio_button) that sets `value` to `option`. Returns whether it
    /// was clicked.
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// #[derive(PartialEq)]
    /// enum Theme { Dark, Light }
    ///
    /// fn choose_theme(ui: &mut Ui, theme: &mut Theme) {
    ///     ui.radio_value("Dark", theme, Theme::Dark);
    ///     ui.radio_value("Light", theme, Theme::Light);
    /// }
    /// ```
    pub fn radio_value<T: PartialEq>(&mut self, label: &str, value: &mut T, option: T) -> bool {
        let pressed = self.radio_button(label, *value == option);
        if pressed {
            *value = option;
        }
        pressed
    }

    /// A bar that is filled up to `fraction`, from 0 to 1, with the percentage as text.
    pub fn progress_bar(&mut self, fraction: f32) {
        ProgressBar::new(fraction).show(self);
    }

    /// A dot. What comes next goes on the same line.
    pub fn bullet(&mut self) {
        if self.is_skipping() {
            return;
        }
        let line_height = self.font.line_height;
        let padding = self.style.frame_padding.x;
        let frame_height = self.frame_height();
        let height = self.layout().line_height.min(frame_height).max(line_height);
        let rect = Rect::from_min_size(self.cursor_pos(), [line_height, height]);
        self.item_size(rect.size(), None);
        if self.item_add(rect, None) {
            let color = self.color(Col::Text);
            let center = rect.min + vec2(padding + line_height * 0.5, height * 0.5);
            self.draw_list().bullet(center, line_height, color);
        }
        self.same_line_with_spacing(padding * 2.0);
    }

    /// The usual distance between two items, once more.
    pub fn spacing(&mut self) {
        self.item_size([0.0, 0.0], None);
    }

    /// An empty space. It counts as an item, so it can be asked about with
    /// [`item`](Self::item).
    pub fn dummy(&mut self, size: impl Into<Vec2>) {
        if self.is_skipping() {
            return;
        }
        let size = size.into();
        let rect = Rect::from_min_size(self.cursor_pos(), size);
        self.item_size(size, None);
        self.item_add(rect, None);
    }

    /// Ends a line that was continued with [`same_line`](Self::same_line), or adds an empty one.
    pub fn new_line(&mut self) {
        if self.is_skipping() {
            return;
        }
        let line_height = self.font.line_height;
        let layout = self.layout();
        let height = if layout.line_height > 0.0 {
            0.0
        } else {
            line_height
        };
        // The line that was started may be higher than the text in it.
        self.item_size([0.0, height], None);
    }

    /// Puts text that comes next on the same height as that in a button or another widget with a
    /// frame, which follows it on the same line.
    pub fn align_text_to_frame(&mut self) {
        if self.is_skipping() {
            return;
        }
        let (height, baseline) = (self.frame_height(), self.frame_baseline());
        let layout = self.layout();
        layout.line_height = layout.line_height.max(height);
        layout.baseline = layout.baseline.max(baseline);
    }

    /// A horizontal line across the window.
    pub fn separator(&mut self) {
        if self.is_skipping() {
            return;
        }
        let thickness = self.style.separator_size.max(self.grid.pixel());
        let cursor = self.cursor_pos();
        let right = self.windows[self.current_window()].work_rect.max.x;
        let rect = Rect::new(cursor, [right, cursor.y + thickness]);
        // The width is not part of the layout, or a window that fits its content would never
        // get narrower.
        self.item_size([0.0, thickness], None);
        if self.item_add(rect, None) {
            self.note_text(rect.min, "--------------------------------\n");
            let color = self.color(Col::Separator);
            self.draw_list().rect(rect).fill(color);
        }
    }

    /// A horizontal line with text in it.
    pub fn separator_text(&mut self, label: &str) {
        if self.is_skipping() {
            return;
        }
        let label = visible_label(label);
        let style = &self.style;
        let (padding, align) = (style.separator_text_padding, style.separator_text_align);
        let (thickness, spacing) = (style.separator_text_border_size, style.item_spacing.x);
        let label_size = self.text_size(label);
        let min_size = vec2(
            label_size.x + padding.x * 2.0,
            (label_size.y + padding.y * 2.0).max(thickness),
        );
        let pos = self.cursor_pos();
        let right = self.windows[self.current_window()].work_rect.max.x;
        let rect = Rect::new(pos, [right, pos.y + min_size.y]);
        let text_y = self.grid.round1((min_size.y - label_size.y) * align.y);
        self.item_size(min_size, Some(text_y + self.font.ascent));
        if !self.item_add(rect, None) {
            return;
        }
        let color = self.color(Col::Separator);
        let line_y = self.grid.round1(rect.center().y - thickness * 0.5);
        if label.is_empty() {
            self.draw_list()
                .line_h(rect.min.x, right, line_y)
                .stroke(color, thickness);
            return;
        }
        let free = (rect.width() - min_size.x).max(0.0);
        let label_pos = pos + vec2(padding.x + self.grid.round1(free * align.x), text_y);
        let (left_end, right_start) = (label_pos.x - spacing, label_pos.x + label_size.x + spacing);
        // `same_line` puts something behind the label.
        self.layout().previous_cursor.x = label_pos.x + label_size.x;
        if thickness > 0.0 {
            let mut p = self.draw_list();
            for (from, to) in [(rect.min.x, left_end), (right_start, right)] {
                if to > from {
                    p.line_h(from, to, line_y).stroke(color, thickness);
                }
            }
        }
        self.mark_next_text("---", "---");
        self.draw_text_ellipsis(label_pos, right, label, label_size);
    }
}

/// A bar that shows how far something is. See [`Ui::progress_bar`].
///
/// ```
/// # use ur_gui::{ProgressBar, Ui};
/// # fn example(ui: &mut Ui, done: u32, all: u32) {
/// ProgressBar::new(done as f32 / all as f32)
///     .size([-1.0, 0.0])
///     .overlay(&format!("{done} of {all}"))
///     .show(ui);
/// # }
/// ```
#[must_use = "a progress bar is not shown until `show` is called"]
#[derive(Clone, Copy, Debug)]
pub struct ProgressBar<'a> {
    fraction: Option<f32>,
    size: Vec2,
    overlay: Option<&'a str>,
}

impl<'a> ProgressBar<'a> {
    /// `fraction` goes from 0 to 1.
    pub fn new(fraction: f32) -> Self {
        Self {
            // A division by zero can happen when nothing is known yet.
            fraction: Some(if fraction.is_nan() {
                0.0
            } else {
                fraction.clamp(0.0, 1.0)
            }),
            size: Vec2::ZERO,
            overlay: None,
        }
    }

    /// For when it is unknown how long it will take: a bar that moves all the time. That keeps
    /// the application from sleeping while it is visible.
    pub fn indeterminate() -> Self {
        Self {
            fraction: None,
            size: Vec2::ZERO,
            overlay: None,
        }
    }

    /// For each axis, 0 is the usual size, and a negative value is the distance to keep from the
    /// lower right corner of the window.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.size = size.into();
        self
    }

    /// Shows this text instead of the percentage.
    pub fn overlay(mut self, text: &'a str) -> Self {
        self.overlay = Some(text);
        self
    }

    pub fn show(self, ui: &mut Ui) {
        if ui.is_skipping() {
            return;
        }
        let default = vec2(ui.item_width(), ui.frame_height());
        let size = ui.resolve_size(self.size, default);
        let rect = Rect::from_min_size(ui.cursor_pos(), size);
        ui.item_size(size, Some(ui.frame_baseline()));
        if !ui.item_add(rect, None) {
            return;
        }
        let (from, to) = match self.fraction {
            Some(fraction) => (0.0, fraction),
            None => {
                ui.repaint.now();
                // All the way in and out again, once per second.
                let width = 0.2;
                let start = (ui.time % 1.0) as f32 * (1.0 + width) - width;
                (start.max(0.0), (start + width).min(1.0))
            }
        };
        let rounding = ui.style.frame_rounding;
        let (background, color) = (ui.color(Col::FrameBg), ui.color(Col::PlotHistogram));
        let border = ui.style.frame_border_size;
        let inner = rect.expand(Vec2::splat(-border));
        let [from, to] = [from, to].map(|t| ui.grid.round1(inner.min.x + inner.width() * t));
        let (inset, bar_rounding) = below_border(rounding, border);
        let bar = rect.expand(Vec2::splat(-inset));
        // At the ends, it goes below the border as well.
        let start = if from <= inner.min.x { bar.min.x } else { from };
        let end = if to >= inner.max.x { bar.max.x } else { to };
        let mut p = ui.draw_list();
        p.rect(rect).rounding(rounding).fill(background);
        if from < to {
            p.rect_part(bar, [start, end], bar_rounding, color);
        }
        ui.draw_frame_border(rect, rounding);

        let mut buffer = std::mem::take(&mut ui.scratch);
        buffer.clear();
        let text = match (self.overlay, self.fraction) {
            (Some(text), _) => text,
            (None, Some(fraction)) => {
                // Writing to a string does not fail.
                let _ = write!(buffer, "{:.0}%", fraction * 100.0);
                &buffer
            }
            (None, None) => "",
        };
        if !text.is_empty() {
            let text_size = ui.text_size(text);
            let spacing = (ui.style.item_spacing.x, ui.style.item_inner_spacing.x);
            // Follows the end of the bar for as long as there is room.
            let x = if self.fraction.is_some() {
                to + spacing.0
            } else {
                inner.center().x - text_size.x * 0.5
            };
            let x = x
                .min(inner.max.x - text_size.x - spacing.1)
                .max(inner.min.x);
            let area = Rect::new([x, inner.min.y], inner.max);
            ui.draw_text_aligned(area, text, text_size, vec2(0.0, 0.5), inner);
        }
        ui.scratch = buffer;
    }
}
