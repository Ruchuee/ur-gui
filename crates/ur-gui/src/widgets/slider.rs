use std::ops::RangeInclusive;

use crate::Ui;
use crate::draw::Corners;
use crate::id::{Id, visible_label};
use crate::input::{Key, Modifiers, MouseButton, Owner, Route};
use crate::item::{ItemFlags, ItemOptions};
use crate::math::{Color, Dir, Rect, Vec2, vec2};
use crate::nav::ActivateFlags;
use crate::style::Col;
use crate::widgets::scalar::{Number, NumberFormat, from_number, to_number};
use crate::widgets::{Scalar, ScalarValue};

/// Between the frame and the grab.
const GRAB_PADDING: f32 = 2.0;

bitflags::bitflags! {
    /// How a [`Slider`] or a [`Drag`](crate::Drag) behaves.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct SliderFlags: u16 {
        /// Small values have as much space as large ones.
        const LOGARITHMIC = 1 << 0;
        /// Do not round the value to what the format shows.
        const NO_ROUND_TO_FORMAT = 1 << 1;
        /// The value cannot be typed in with Ctrl+click or Enter.
        const NO_INPUT = 1 << 2;
        /// For drags: beyond one end of the range it goes on at the other.
        const WRAP_AROUND = 1 << 3;
        /// A value that is typed in has to be in the range as well.
        const CLAMP_ON_INPUT = 1 << 4;
        /// Holding Shift or Alt does not change the speed.
        const NO_SPEED_TWEAKS = 1 << 5;
        /// Mark the parts of an array in red, green, blue and white.
        const COLOR_MARKERS = 1 << 6;
    }
}

/// What is remembered of the number that is being changed.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct NumberEdit {
    /// To go back to with Escape.
    initial: Option<Number>,
    /// How far it was moved without that making a difference so far.
    pub accumulated: f64,
    pub is_dirty: bool,
    /// From the center of the grab to where it was clicked.
    grab_offset: f32,
}

/// The part of a slider or a drag that comes before the two differ.
pub(crate) struct NumberFrame {
    pub id: Id,
    pub frame: Rect,
    pub hovered: bool,
    /// A text input takes its place.
    pub is_typing: bool,
}

/// How values are spread over the length of a slider.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scale {
    pub min: Number,
    pub max: Number,
    /// Values this close to zero cannot be told apart. 0 if the scale is linear.
    pub epsilon: f64,
    /// Half of the part around zero that is exactly zero.
    pub deadzone: f64,
}

impl Scale {
    pub fn new(min: Number, max: Number, format: &NumberFormat<'_>, logarithmic: bool) -> Self {
        let decimals = if min.is_float() {
            format.precision().unwrap_or(3)
        } else {
            1
        };
        Self {
            min,
            max,
            epsilon: if logarithmic {
                0.1_f64.powi(decimals as i32)
            } else {
                0.0
            },
            deadzone: 0.0,
        }
    }

    /// Logarithms need a distance from zero.
    fn fudged(&self) -> (f64, f64) {
        let (min, max) = (self.min.to_f64(), self.max.to_f64());
        let (min, max) = (min.min(max), min.max(max));
        let fudge = |v: f64| {
            if v.abs() < self.epsilon {
                self.epsilon.copysign(v)
            } else {
                v
            }
        };
        // From -100 to 0 means to -epsilon.
        let fudged_max = if max == 0.0 && min < 0.0 {
            -self.epsilon
        } else {
            fudge(max)
        };
        (fudge(min), fudged_max)
    }

    /// Where zero is, if that is inside of the range.
    fn zero_center(&self) -> Option<f64> {
        let (min, max) = (self.min.to_f64(), self.max.to_f64());
        let (min, max) = (min.min(max), min.max(max));
        (min * max < 0.0).then(|| -min / (max - min))
    }

    /// From 0 at the minimum to 1 at the maximum.
    ///
    /// Ported from `ScaleRatioFromValueT`.
    pub fn ratio_of(&self, v: Number) -> f64 {
        if self.min == self.max {
            return 0.0;
        }
        let is_flipped = self.max < self.min;
        if self.epsilon <= 0.0 {
            // Integers are subtracted first, so that large ones stay exact.
            let ratio = match (v, self.min, self.max) {
                (Number::Int(v), Number::Int(min), Number::Int(max)) => {
                    (v - min) as f64 / (max - min) as f64
                }
                _ => {
                    let (min, max) = (self.min.to_f64(), self.max.to_f64());
                    (v.to_f64() - min) / (max - min)
                }
            };
            return if ratio.is_nan() {
                0.0
            } else {
                ratio.clamp(0.0, 1.0)
            };
        }
        let v = v.to_f64();
        let (min, max) = self.fudged();
        let ratio = if v <= min {
            0.0
        } else if v >= max {
            1.0
        } else if let Some(zero) = self.zero_center() {
            let (left, right) = (zero - self.deadzone, zero + self.deadzone);
            if v == 0.0 {
                zero
            } else if v < 0.0 {
                let part = (-v / self.epsilon).ln() / (-min / self.epsilon).ln();
                (1.0 - part.max(0.0)) * left
            } else {
                let part = (v / self.epsilon).ln() / (max / self.epsilon).ln();
                right + part.max(0.0) * (1.0 - right)
            }
        } else if max < 0.0 {
            1.0 - (-v / -max).ln() / (-min / -max).ln()
        } else {
            (v / min).ln() / (max / min).ln()
        };
        if is_flipped { 1.0 - ratio } else { ratio }
    }

    /// The opposite.
    ///
    /// Ported from `ScaleValueFromRatioT`.
    pub fn value_at(&self, ratio: f64) -> Number {
        // The ends are exact.
        if ratio <= 0.0 || self.min == self.max {
            return self.min;
        }
        if ratio >= 1.0 {
            return self.max;
        }
        let value = if self.epsilon <= 0.0 {
            match (self.min, self.max) {
                (Number::Int(min), Number::Int(max)) => {
                    let offset = ((max - min) as f64 * ratio).round();
                    return Number::Int(min + offset as i128);
                }
                (min, max) => {
                    let (min, max) = (min.to_f64(), max.to_f64());
                    // The difference may be too large for the type.
                    min * (1.0 - ratio) + max * ratio
                }
            }
        } else {
            let t = if self.max < self.min {
                1.0 - ratio
            } else {
                ratio
            };
            let (min, max) = self.fudged();
            if let Some(zero) = self.zero_center() {
                let (left, right) = (zero - self.deadzone, zero + self.deadzone);
                if t >= left && t <= right {
                    0.0
                } else if t < zero {
                    -(self.epsilon * (-min / self.epsilon).powf(1.0 - t / left))
                } else {
                    self.epsilon * (max / self.epsilon).powf((t - right) / (1.0 - right))
                }
            } else if max < 0.0 {
                -(-max * (-min / -max).powf(1.0 - t))
            } else {
                min * (max / min).powf(t)
            }
        };
        if self.min.is_float() {
            Number::Float(value)
        } else {
            Number::Int(value.round() as i128)
        }
    }
}

/// A bar with a grab that moves between two values. See [`Ui::slider`].
///
/// ```
/// # use ur_gui::{Slider, Ui};
/// # fn example(ui: &mut Ui, frequency: &mut f32) {
/// Slider::new("Frequency", frequency, 20.0..=20_000.0)
///     .format("%.0f Hz")
///     .logarithmic()
///     .show(ui);
/// # }
/// ```
#[must_use = "a slider is not shown until `show` is called"]
#[derive(Debug)]
pub struct Slider<'a, V: ScalarValue> {
    label: &'a str,
    value: &'a mut V,
    range: RangeInclusive<V::Item>,
    format: &'a str,
    flags: SliderFlags,
    vertical: Option<Vec2>,
}

impl<'a, V: ScalarValue> Slider<'a, V> {
    pub fn new(label: &'a str, value: &'a mut V, range: RangeInclusive<V::Item>) -> Self {
        Self {
            label,
            value,
            range,
            format: V::Item::FORMAT,
            flags: SliderFlags::empty(),
            vertical: None,
        }
    }

    /// How the value is shown, as for `printf`: `"%.2f m"` has two decimal places and a unit. The
    /// value is rounded to that.
    pub fn format(mut self, format: &'a str) -> Self {
        self.format = format;
        self
    }

    /// Small values have as much space as large ones.
    pub fn logarithmic(self) -> Self {
        self.flags(SliderFlags::LOGARITHMIC)
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: SliderFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Lets it go from the bottom to the top, with this size.
    pub fn vertical(mut self, size: impl Into<Vec2>) -> Self {
        self.vertical = Some(size.into());
        self
    }

    /// Returns whether the value was changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        let Self {
            label,
            value,
            range,
            format,
            flags,
            vertical,
        } = self;
        let format = NumberFormat::parse(format);
        let limits = [*range.start(), *range.end()].map(to_number);
        let has_markers = flags.contains(SliderFlags::COLOR_MARKERS);
        let is_line = vertical.is_none();
        ui.components(label, value.components(), is_line, |ui, label, v, i| {
            let mut number = to_number(*v);
            let marker = has_markers.then(|| COMPONENT_COLORS[i % 4]);
            let changed =
                ui.slider_number(label, &mut number, limits, &format, flags, vertical, marker);
            if changed {
                *v = from_number(number);
            }
            changed
        })
    }
}

/// Red, green, blue and alpha.
pub(crate) const COMPONENT_COLORS: [Color; 4] = [
    Color::rgb8(240, 20, 20),
    Color::rgb8(20, 240, 20),
    Color::rgb8(20, 20, 240),
    Color::rgb8(140, 140, 140),
];

impl Ui {
    /// A bar with a grab that moves between two values. Returns whether the value was changed.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, volume: &mut f32, size: &mut [i32; 2]) {
    /// ui.slider("Volume", volume, 0.0..=1.0);
    /// // Arrays have a slider for each number.
    /// ui.slider("Size", size, 0..=100);
    /// # }
    /// ```
    ///
    /// Ctrl+click lets the user type a value, which may also be outside of the range.
    pub fn slider<V: ScalarValue>(
        &mut self,
        label: &str,
        value: &mut V,
        range: RangeInclusive<V::Item>,
    ) -> bool {
        Slider::new(label, value, range).show(self)
    }

    /// A slider for an angle in radians that shows degrees.
    pub fn slider_angle(
        &mut self,
        label: &str,
        radians: &mut f32,
        degrees: RangeInclusive<f32>,
    ) -> bool {
        let mut value = radians.to_degrees();
        let slider = Slider::new(label, &mut value, degrees);
        let changed = slider.format("%.0f deg").show(self);
        if changed {
            *radians = value.to_radians();
        }
        changed
    }

    /// Shows one widget, or several next to each other that share the space and the label.
    pub(crate) fn components<T>(
        &mut self,
        label: &str,
        values: &mut [T],
        is_line: bool,
        mut show: impl FnMut(&mut Self, &str, &mut T, usize) -> bool,
    ) -> bool {
        if let [value] = values {
            return show(self, label, value, 0);
        }
        if self.is_skipping() {
            return false;
        }
        let spacing = self.style.item_inner_spacing.x;
        let count = values.len();
        let shown = visible_label(label);
        self.group(|ui| {
            let mut changed = false;
            ui.with_id(label, |ui| {
                let total = ui.item_width() - spacing * count.saturating_sub(1) as f32;
                // Each edge is on a whole pixel, and all together are exactly as wide.
                let edge = |i: usize| (total * i as f32 / count as f32).max(0.0);
                let gaps = spacing * count.saturating_sub(1) as f32;
                let size = vec2(ui.grid.floor1(edge(count)) + gaps, ui.frame_height());
                if is_line && edge(1) >= 1.0 && ui.are_components_out_of_reach(size, count) {
                    ui.item_size(size, Some(ui.frame_baseline()));
                    return;
                }
                for (i, value) in values.iter_mut().enumerate() {
                    if i > 0 {
                        ui.same_line_with_spacing(spacing);
                    }
                    let width = ui.grid.floor1(edge(i + 1)) - ui.grid.floor1(edge(i));
                    let width = width.max(1.0);
                    changed |= ui.with_id(i, |ui| {
                        ui.with_item_width(width, |ui| show(ui, "", value, i))
                    });
                }
            });
            if !shown.is_empty() {
                ui.same_line_with_spacing(spacing);
                ui.text(shown);
            }
            changed
        })
    }

    /// Whether several numbers next to each other cannot be seen and nothing happens to them, so that
    /// they only take their space. In a long list of properties that is so for nearly all of them.
    fn are_components_out_of_reach(&mut self, size: Vec2, count: usize) -> bool {
        let current = self.current_window();
        let window = &mut self.windows[current];
        let rect = Rect::from_min_size(window.layout.cursor, size);
        let (items, nav) = (&self.items, &self.nav);
        let is_idle = items.active.is_none()
            && items.active_previous.is_none()
            && items.deactivated.id.is_none()
            && items.next_shortcut.is_none()
            && nav.activate.is_none()
            && !nav.any_request;
        let is_observed = self.capture.is_some() || self.debug.is_watching || self.debug.ids.is_on;
        if rect.overlaps(window.clip_rect) || !is_idle || is_observed {
            return false;
        }
        // The keyboard could go there.
        if !items.flags.contains(ItemFlags::NO_NAV) {
            window.nav.next_layers |= 1 << window.layout.nav_layer as u8;
        }
        let scope = self.id_scope();
        let has_focus = |focused: Id| (0..count).any(|i| scope.key(i).child("") == focused);
        !self.items.focused.is_some_and(has_focus)
    }

    /// Submits the item of a slider or a drag and finds out whether it is about to be used.
    pub(crate) fn number_frame(
        &mut self,
        label: &str,
        value: Number,
        size: Option<Vec2>,
        flags: SliderFlags,
        double_click_types: bool,
    ) -> Option<NumberFrame> {
        if self.is_skipping() {
            return None;
        }
        let (id, shown) = self.id_and_visible(label);
        // There is one only for the last of several numbers.
        let label_size = if shown.is_empty() {
            Vec2::ZERO
        } else {
            self.text_size(shown)
        };
        let default = vec2(self.item_width(), self.frame_height());
        let size = size.map_or(default, |size| self.resolve_size(size, default));
        let frame = Rect::from_min_size(self.cursor_pos(), size);
        let total = self.rect_with_label(frame, label_size);
        let can_type = !flags.contains(SliderFlags::NO_INPUT);
        self.item_size(total.size(), Some(self.frame_baseline()));
        let options = ItemOptions {
            nav_rect: Some(frame),
            inputable: can_type,
            ..ItemOptions::default()
        };
        if !self.item_add_with(total, Some(id), options) {
            return None;
        }
        let hovered = self.item_hoverable(frame, id);
        let mut is_typing = can_type && self.text_edit.is_typing_number(id);
        if !is_typing {
            let clicked = hovered
                && self.input.is_mouse_clicked(MouseButton::Left)
                && self.input.button_allows(MouseButton::Left, Owner::Id(id));
            let double_clicked = double_click_types
                && clicked
                && self.input.is_mouse_double_clicked(MouseButton::Left);
            let by_keyboard = self.nav.activate == Some(id);
            if clicked {
                self.input.set_button_owner(MouseButton::Left, id);
            }
            if can_type {
                let by_ctrl = clicked && self.input.modifiers().contains(Modifiers::COMMAND);
                let by_enter = by_keyboard
                    && self
                        .nav
                        .activate_flags
                        .contains(ActivateFlags::PREFER_INPUT);
                is_typing = by_ctrl || double_clicked || by_enter;
                // A click that does not move it.
                if double_click_types
                    && self.config.drag_click_to_input_text
                    && self.items.active == Some(id)
                    && hovered
                    && self.input.is_mouse_released(MouseButton::Left)
                    && self.input.mouse_drag_delta(MouseButton::Left) == Vec2::ZERO
                {
                    is_typing = true;
                }
            }
            if clicked || by_keyboard {
                self.number_edit = NumberEdit {
                    initial: Some(value),
                    ..NumberEdit::default()
                };
                if !is_typing {
                    let current = self.current_window();
                    self.set_active_id(id);
                    self.items.active_button = (!by_keyboard).then_some(MouseButton::Left);
                    self.set_focus_id(id, current);
                    self.focus_window_at(Some(current));
                    self.items.claim_dirs(&[Dir::Left, Dir::Right]);
                }
            }
        }
        Some(NumberFrame {
            id,
            frame,
            hovered,
            is_typing,
        })
    }

    /// Ends using a number when the mouse button is released or Enter is pressed again. Escape
    /// and the right mouse button go back to the value from before, which is returned then.
    ///
    /// Ported from the first part of `DragBehavior` and `SliderBehavior`.
    pub(crate) fn number_release(&mut self, id: Id) -> Option<Number> {
        if self.items.active != Some(id) {
            return None;
        }
        let ends = if self.items.active_by_keyboard {
            self.nav.activate_pressed == Some(id) && !self.items.active_just_activated
        } else {
            !self.input.is_mouse_down(MouseButton::Left)
        };
        if ends {
            self.clear_active_id();
            return None;
        }
        let owner = Owner::Id(id);
        let by_mouse = self.input.is_mouse_clicked(MouseButton::Right)
            && self.input.button_allows(MouseButton::Right, owner);
        if by_mouse {
            self.input.set_button_owner(MouseButton::Right, id);
        }
        if by_mouse || self.shortcut_for(Key::Escape.into(), Route::Focused, id) {
            self.clear_active_id();
            return self.number_edit.initial;
        }
        None
    }

    /// How often an arrow key was pressed along the axis, right and down being positive.
    pub(crate) fn nav_tweak(&self, is_vertical: bool) -> f32 {
        let keys = if is_vertical {
            [Key::UpArrow, Key::DownArrow]
        } else {
            [Key::LeftArrow, Key::RightArrow]
        };
        let [less, more] =
            keys.map(|key| f32::from(u8::from(self.input.is_key_pressed_or_repeated(key))));
        let [less_down, more_down] = keys.map(|key| self.input.is_key_down(key));
        if less_down && more_down {
            0.0
        } else {
            more - less
        }
    }

    /// The frame, with everything that sliders and drags have in common.
    pub(crate) fn draw_number_frame(&mut self, number: &NumberFrame, marker: Option<Color>) {
        let is_active = self.items.active == Some(number.id);
        let level = if is_active {
            2
        } else {
            u8::from(number.hovered || self.is_nav_highlighted(number.id))
        };
        let colors = [Col::FrameBg, Col::FrameBgHovered, Col::FrameBgActive];
        let colors = colors.map(|col| self.color(col));
        let color = self.level_color(number.id, level, colors);
        let rounding = self.style.frame_rounding;
        self.draw_nav_cursor(number.frame, number.id);
        self.draw_list()
            .rect(number.frame)
            .rounding(rounding)
            .fill(color);
        self.draw_component_marker(number.frame, marker);
        self.draw_frame_border(number.frame, rounding);
    }

    /// Whether the keyboard has just used the item.
    fn is_nav_highlighted(&self, id: Id) -> bool {
        self.nav.is_highlighted(id)
            || self.items.focused == Some(id) && self.nav.cursor_visible && self.nav.overrides_mouse
    }

    /// A strip in a color at the left edge.
    pub(crate) fn draw_component_marker(&mut self, frame: Rect, marker: Option<Color>) {
        let size = self.style.color_marker_size;
        let (Some(marker), true) = (marker, size > 0.0) else {
            return;
        };
        let rounding = self.style.frame_rounding;
        let color = self.with_opacity(marker);
        let right = (frame.min.x + size).min(frame.max.x);
        self.draw_list()
            .rect_part(frame, [frame.min.x, right], rounding, color);
    }

    /// The number in the middle of the frame, and the label.
    pub(crate) fn draw_number_text(
        &mut self,
        number: &NumberFrame,
        value: Number,
        format: &NumberFormat<'_>,
        label: &str,
    ) {
        let is_mixed = self.items.last.flags.contains(ItemFlags::MIXED_VALUE);
        let mut buffer = std::mem::take(&mut self.scratch);
        buffer.clear();
        if is_mixed {
            buffer.push('-');
        } else {
            format.write(value, &mut buffer);
        }
        let size = self.text_size(&buffer);
        self.mark_next_text("{", "}");
        self.draw_text_aligned(number.frame, &buffer, size, vec2(0.5, 0.5), number.frame);
        self.scratch = buffer;
        self.draw_label(number.frame, visible_label(label));
    }

    /// Ported from `SliderScalar` and `VSliderScalar`.
    #[expect(clippy::too_many_arguments)]
    fn slider_number(
        &mut self,
        label: &str,
        value: &mut Number,
        [min, max]: [Number; 2],
        format: &NumberFormat<'_>,
        flags: SliderFlags,
        vertical: Option<Vec2>,
        marker: Option<Color>,
    ) -> bool {
        let flags = if vertical.is_some() {
            flags | SliderFlags::NO_INPUT
        } else {
            flags
        };
        let Some(number) = self.number_frame(label, *value, vertical, flags, false) else {
            return false;
        };
        if number.is_typing {
            let limits = flags
                .contains(SliderFlags::CLAMP_ON_INPUT)
                .then_some([min, max]);
            return self.type_number(&number, label, value, format, limits);
        }
        if vertical.is_some() && self.items.active == Some(number.id) {
            self.items.claim_dirs(&[Dir::Up, Dir::Down]);
        }
        self.draw_number_frame(&number, marker);
        let is_logarithmic = flags.contains(SliderFlags::LOGARITHMIC);
        let mut scale = Scale::new(min, max, format, is_logarithmic);
        let round = !flags.contains(SliderFlags::NO_ROUND_TO_FORMAT);
        let is_vertical = vertical.is_some();
        let (changed, grab) =
            self.slider_behavior(&number, value, &mut scale, format, round, is_vertical);
        if changed {
            self.mark_edited(number.id);
        }
        if grab.width() > 0.0 {
            let color = self.color(if self.items.active == Some(number.id) {
                Col::SliderGrabActive
            } else {
                Col::SliderGrab
            });
            if self.style.slider_filled {
                self.draw_slider_fill(number.frame, grab, is_vertical, color);
            } else {
                let rounding = self.style.grab_rounding;
                self.draw_list().rect(grab).rounding(rounding).fill(color);
            }
        }
        if is_vertical {
            // The number is at the top, where it is not covered by the grab most of the time.
            let mut buffer = std::mem::take(&mut self.scratch);
            buffer.clear();
            format.write(*value, &mut buffer);
            let size = self.text_size(&buffer);
            let padding = vec2(0.0, self.style.frame_padding.y);
            let area = Rect::new(number.frame.min + padding, number.frame.max);
            self.mark_next_text("{", "}");
            self.draw_text_aligned(area, &buffer, size, vec2(0.5, 0.0), number.frame);
            self.scratch = buffer;
            self.draw_label(number.frame, visible_label(label));
        } else {
            self.draw_number_text(&number, *value, format, label);
        }
        changed
    }

    /// The part of a slider from its start up to the grab, which is very narrow then.
    fn draw_slider_fill(&mut self, frame: Rect, grab: Rect, is_vertical: bool, color: Color) {
        let rounding = self.style.frame_rounding;
        let border = self.style.frame_border_size;
        let mut p = self.draw_list();
        if !is_vertical {
            if grab.min.x > frame.min.x {
                p.rect_part(frame, [frame.min.x, grab.max.x], rounding, color);
            }
        } else if grab.max.y < frame.max.y {
            // Close to the end, it has to fit into the round corners there.
            let is_full = grab.min.y < frame.min.y + rounding.max(border);
            let corners = if is_full {
                Corners::ALL
            } else {
                Corners::BOTTOM
            };
            p.rect(Rect::new([frame.min.x, grab.min.y], frame.max))
                .rounding(rounding)
                .corners(corners)
                .fill(color);
        }
        self.draw_frame_border(frame, rounding);
    }

    /// Lets the mouse and the keyboard change the value. Returns whether they did, and where the
    /// grab is.
    ///
    /// Ported from `SliderBehaviorT`.
    fn slider_behavior(
        &mut self,
        number: &NumberFrame,
        value: &mut Number,
        scale: &mut Scale,
        format: &NumberFormat<'_>,
        round: bool,
        is_vertical: bool,
    ) -> (bool, Rect) {
        let (id, frame) = (number.id, number.frame);
        let mut changed = false;
        if let Some(initial) = self.number_release(id) {
            changed = *value != initial;
            *value = initial;
        }

        let pick = |v: Vec2| if is_vertical { v.y } else { v.x };
        let is_filled = self.style.slider_filled;
        let padding = if is_filled {
            0.0
        } else {
            self.grid.length(GRAB_PADDING)
        };
        let length = pick(frame.size()) - padding * 2.0;
        let is_float = value.is_float();
        let range = (scale.max.to_f64() - scale.min.to_f64()).abs();
        let mut grab = if is_filled {
            self.grid.pixel()
        } else {
            self.style.grab_min_size
        };
        if !is_float && !is_filled {
            // If there is enough space, the grab is as long as one step.
            grab = grab.max((f64::from(length) / (range + 1.0)) as f32);
        }
        let grab = grab.min(length);
        let usable = length - grab;
        let first = pick(frame.min) + padding + grab * 0.5;
        if scale.epsilon > 0.0 {
            scale.deadzone = f64::from(self.style.log_slider_deadzone * 0.5 / usable.max(1.0));
        }
        // From the bottom to the top.
        let flip = |t: f64| if is_vertical { 1.0 - t } else { t };

        let can_change = !self.items.last.flags.contains(ItemFlags::READ_ONLY);
        let mut target = None;
        if self.items.active == Some(id) && !self.items.active_by_keyboard {
            if let Some(mouse) = self.input.mouse_pos().map(pick) {
                if self.items.active_just_activated {
                    let center = first + usable * flip(scale.ratio_of(*value)) as f32;
                    let on_grab = (mouse - center).abs() <= grab * 0.5 + 1.0;
                    // The grab does not jump when it is clicked off its center.
                    self.number_edit.grab_offset = if on_grab && is_float {
                        mouse - center
                    } else {
                        0.0
                    };
                }
                if usable > 0.0 {
                    let at = (mouse - self.number_edit.grab_offset - first) / usable;
                    target = Some(flip(f64::from(at.clamp(0.0, 1.0))));
                }
            }
        } else if self.items.active == Some(id) {
            target = self.slider_keys(value, scale, format, round, is_vertical, range);
        }
        if let Some(ratio) = target
            && can_change
        {
            let new = self.rounded(scale.value_at(ratio), format, round);
            if new != *value {
                *value = new;
                changed = true;
            }
        }

        if length < 1.0 {
            return (changed, Rect::from_min_size(frame.min, [0.0, 0.0]));
        }
        let center = first + usable * flip(scale.ratio_of(*value)) as f32;
        let start = self.grid.round1(center - grab * 0.5);
        let grab = self.grid.round1(grab);
        let rect = if is_vertical {
            Rect::new(
                [frame.min.x + padding, start],
                [frame.max.x - padding, start + grab],
            )
        } else {
            Rect::new(
                [start, frame.min.y + padding],
                [start + grab, frame.max.y - padding],
            )
        };
        (changed, rect)
    }

    /// The arrow keys move the grab by a hundredth of the range, or by one if that is a small
    /// range of whole numbers. Returns where it should go.
    fn slider_keys(
        &mut self,
        value: &Number,
        scale: &Scale,
        format: &NumberFormat<'_>,
        round: bool,
        is_vertical: bool,
        range: f64,
    ) -> Option<f64> {
        let pressed = f64::from(self.nav_tweak(is_vertical));
        let mut delta = if is_vertical { -pressed } else { pressed };
        if delta != 0.0 {
            let modifiers = self.input.modifiers();
            let slow = modifiers.contains(Modifiers::CTRL);
            let decimals = if value.is_float() {
                format.precision().unwrap_or(3)
            } else {
                0
            };
            if decimals > 0 {
                delta /= if slow { 1000.0 } else { 100.0 };
            } else if range > 0.0 && (range <= 100.0 || slow) {
                delta = delta.signum() / range;
            } else {
                delta /= 100.0;
            }
            if modifiers.contains(Modifiers::SHIFT) {
                delta *= 10.0;
            }
            self.number_edit.accumulated += delta;
            self.number_edit.is_dirty = true;
        }
        if !std::mem::take(&mut self.number_edit.is_dirty) {
            return None;
        }
        let delta = self.number_edit.accumulated;
        let before = scale.ratio_of(*value);
        if before >= 1.0 && delta > 0.0 || before <= 0.0 && delta < 0.0 {
            self.number_edit.accumulated = 0.0;
            return None;
        }
        let target = (before + delta).clamp(0.0, 1.0);
        // What is lost by rounding is kept for the next time.
        let new = self.rounded(scale.value_at(target), format, round);
        let moved = scale.ratio_of(new) - before;
        self.number_edit.accumulated -= if delta > 0.0 {
            moved.min(delta)
        } else {
            moved.max(delta)
        };
        Some(target)
    }

    /// Rounds a value to what is shown of it.
    pub(crate) fn rounded(
        &mut self,
        value: Number,
        format: &NumberFormat<'_>,
        round: bool,
    ) -> Number {
        match value {
            Number::Float(v) if round => Number::Float(format.round(v, &mut self.number_text)),
            value => value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(min: f64, max: f64, logarithmic: bool) -> Scale {
        let format = NumberFormat::parse("%.3f");
        Scale::new(Number::Float(min), Number::Float(max), &format, logarithmic)
    }

    #[test]
    fn positions_and_values_belong_together() {
        for logarithmic in [false, true] {
            for (min, max) in [
                (0.0, 1.0),
                (-100.0, 100.0),
                (1.0, 0.0),
                (100.0, -100.0),
                (-100.0, 0.0),
                (0.0, 1000.0),
                (-1000.0, -10.0),
                (20.0, 20000.0),
            ] {
                let mut scale = scale(min, max, logarithmic);
                if logarithmic {
                    scale.deadzone = 0.01;
                }
                assert_eq!(scale.value_at(0.0), Number::Float(min));
                assert_eq!(scale.value_at(1.0), Number::Float(max));
                let mut last = min;
                for i in 1..100 {
                    let t = f64::from(i) / 100.0;
                    let v = scale.value_at(t).to_f64();
                    assert!((v - last) * (max - min) >= 0.0, "{min} {max} {t}");
                    last = v;
                    let is_near_zero = logarithmic && v.abs() < 0.002;
                    let back = scale.ratio_of(Number::Float(v));
                    assert!(
                        is_near_zero || (back - t).abs() < 1e-6,
                        "{min}..{max} {logarithmic}: {t} -> {v} -> {back}"
                    );
                }
            }
        }
    }

    #[test]
    fn large_integers_are_exact_at_the_ends() {
        let (min, max) = (Number::Int(i64::MIN.into()), Number::Int(i64::MAX.into()));
        let scale = Scale::new(min, max, &NumberFormat::parse("%d"), false);
        assert_eq!(scale.value_at(0.0), min);
        assert_eq!(scale.value_at(1.0), max);
        assert_eq!(scale.ratio_of(max), 1.0);
        assert_eq!(scale.ratio_of(Number::Int(0)), 0.5);
    }

    #[test]
    fn values_outside_of_the_range_are_at_its_end() {
        let scale = scale(0.0, 1.0, false);
        assert_eq!(scale.ratio_of(Number::Float(5.0)), 1.0);
        assert_eq!(scale.ratio_of(Number::Float(-5.0)), 0.0);
        assert_eq!(scale.ratio_of(Number::Float(f64::NAN)), 0.0);
    }
}
