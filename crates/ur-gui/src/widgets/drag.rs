use std::ops::RangeBounds;

use crate::Ui;
use crate::input::{Modifiers, MouseButton};
use crate::item::ItemFlags;
use crate::math::Color;
use crate::widgets::scalar::{Number, NumberFormat, from_number, limits_of, to_number};
use crate::widgets::slider::{COMPONENT_COLORS, NumberFrame, Scale};
use crate::widgets::{Scalar, ScalarValue, SliderFlags};

/// Unless told otherwise, dragging this many pixels goes through all of the range.
const PIXELS_PER_RANGE: f64 = 100.0;

/// A number that is changed by dragging it to the left and right. See [`Ui::drag`].
///
/// ```
/// # use ur_gui::{Drag, Ui};
/// # fn example(ui: &mut Ui, distance: &mut f32) {
/// Drag::new("Distance", distance)
///     .speed(0.01)
///     .range(0.0..)
///     .format("%.2f m")
///     .show(ui);
/// # }
/// ```
#[must_use = "it is not shown until `show` is called"]
#[derive(Debug)]
pub struct Drag<'a, V: ScalarValue> {
    label: &'a str,
    value: &'a mut V,
    speed: f32,
    limits: (Option<V::Item>, Option<V::Item>),
    format: &'a str,
    flags: SliderFlags,
}

impl<'a, V: ScalarValue> Drag<'a, V> {
    pub fn new(label: &'a str, value: &'a mut V) -> Self {
        Self {
            label,
            value,
            speed: 1.0,
            limits: (None, None),
            format: V::Item::FORMAT,
            flags: SliderFlags::empty(),
        }
    }

    /// How much the value changes per pixel. 0 goes by the size of the range.
    pub fn speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// Keeps the value in a range, which can be open at either end.
    pub fn range(mut self, range: impl RangeBounds<V::Item>) -> Self {
        self.limits = limits_of(&range);
        self
    }

    /// How the value is shown, as for `printf`: `"%.2f m"` has two decimal places and a unit. The
    /// value is rounded to that.
    pub fn format(mut self, format: &'a str) -> Self {
        self.format = format;
        self
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: SliderFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Returns whether the value was changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        let Self {
            label,
            value,
            speed,
            limits,
            format,
            flags,
        } = self;
        let format = NumberFormat::parse(format);
        let limits = [limits.0.map(to_number), limits.1.map(to_number)];
        let bounds = [V::Item::LOWEST, V::Item::HIGHEST].map(to_number);
        let has_markers = flags.contains(SliderFlags::COLOR_MARKERS);
        ui.components(label, value.components(), true, |ui, label, v, i| {
            let mut number = to_number(*v);
            let options = DragOptions {
                speed,
                limits,
                bounds,
                flags,
                marker: has_markers.then(|| COMPONENT_COLORS[i % 4]),
            };
            let changed = ui.drag_number(label, &mut number, &format, &options);
            if changed {
                *v = from_number(number);
            }
            changed
        })
    }
}

/// How a number reacts to being dragged.
pub(crate) struct DragOptions {
    pub speed: f32,
    pub limits: [Option<Number>; 2],
    /// Those of the type.
    pub bounds: [Number; 2],
    pub flags: SliderFlags,
    pub marker: Option<Color>,
}

impl Ui {
    /// A number that is changed by dragging it to the left and right, by one per pixel. Holding
    /// Shift is ten times as fast, Alt a hundred times slower. Returns whether it was changed.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, count: &mut u32, position: &mut [f32; 3]) {
    /// ui.drag("Count", count);
    /// ui.drag("Position", position);
    /// # }
    /// ```
    ///
    /// A double click lets the user type a value.
    pub fn drag<V: ScalarValue>(&mut self, label: &str, value: &mut V) -> bool {
        Drag::new(label, value).show(self)
    }

    /// Two numbers that are the ends of a range: neither can be dragged past the other.
    ///
    /// Ported from `DragFloatRange2` and `DragIntRange2`.
    pub fn drag_range<T: Scalar>(
        &mut self,
        label: &str,
        start: &mut T,
        end: &mut T,
        speed: f32,
        limits: impl RangeBounds<T>,
    ) -> bool {
        let (min, max) = limits_of(&limits);
        let format = NumberFormat::parse(T::FORMAT);
        let bounds = [T::LOWEST, T::HIGHEST].map(to_number);
        let mut values = [*start, *end];
        let changed = self.components(label, &mut values, true, |ui, label, v, i| {
            let limits = if i == 0 {
                [
                    min,
                    Some(max.map_or(*end, |max| if max < *end { max } else { *end })),
                ]
            } else {
                [
                    Some(min.map_or(*start, |min| if min > *start { min } else { *start })),
                    max,
                ]
            };
            let options = DragOptions {
                speed,
                limits: limits.map(|limit| limit.map(to_number)),
                bounds,
                flags: SliderFlags::empty(),
                marker: None,
            };
            let mut number = to_number(*v);
            let changed = ui.drag_number(label, &mut number, &format, &options);
            if changed {
                *v = from_number(number);
            }
            changed
        });
        [*start, *end] = values;
        changed
    }

    /// Ported from `DragScalar`.
    pub(crate) fn drag_number(
        &mut self,
        label: &str,
        value: &mut Number,
        format: &NumberFormat<'_>,
        options: &DragOptions,
    ) -> bool {
        let Some(number) = self.number_frame(label, *value, None, options.flags, true) else {
            return false;
        };
        if number.is_typing {
            let clamps = options.flags.contains(SliderFlags::CLAMP_ON_INPUT);
            let [min, max] = options.limits;
            let limits = clamps.then(|| {
                [
                    min.unwrap_or(options.bounds[0]),
                    max.unwrap_or(options.bounds[1]),
                ]
            });
            return self.type_number(&number, label, value, format, limits);
        }
        self.draw_number_frame(&number, options.marker);
        let changed = self.drag_behavior(&number, value, format, options);
        if changed {
            self.mark_edited(number.id);
        }
        self.draw_number_text(&number, *value, format, label);
        changed
    }

    /// Ported from `DragBehavior` and `DragBehaviorT`.
    fn drag_behavior(
        &mut self,
        number: &NumberFrame,
        value: &mut Number,
        format: &NumberFormat<'_>,
        options: &DragOptions,
    ) -> bool {
        if let Some(initial) = self.number_release(number.id) {
            let changed = *value != initial;
            *value = initial;
            return changed;
        }
        if self.items.active != Some(number.id)
            || self.items.last.flags.contains(ItemFlags::READ_ONLY)
        {
            return false;
        }
        let is_float = value.is_float();
        let flags = options.flags;
        let [min, max] = options.limits;
        let (low, high) = (
            min.unwrap_or(options.bounds[0]),
            max.unwrap_or(options.bounds[1]),
        );
        let has_range = min.is_some() && max.is_some() && low <= high;
        let range = high.to_f64() - low.to_f64();
        let mut speed = f64::from(options.speed);
        if speed == 0.0 {
            speed = if has_range {
                range / PIXELS_PER_RANGE
            } else {
                1.0
            };
        }

        let modifiers = self.input.modifiers();
        let tweaks = !flags.contains(SliderFlags::NO_SPEED_TWEAKS);
        let mut delta;
        if self.items.active_by_keyboard {
            delta = f64::from(self.nav_tweak(false));
            if tweaks && modifiers.contains(Modifiers::CTRL) {
                delta /= 10.0;
            }
            if tweaks && modifiers.contains(Modifiers::SHIFT) {
                delta *= 10.0;
            }
            // A press always makes a difference.
            let decimals = if is_float {
                format.precision().unwrap_or(3)
            } else {
                0
            };
            speed = speed.max(0.1_f64.powi(decimals as i32));
        } else {
            // Half of the usual distance, since nothing else can be meant.
            let threshold = self.config.drag_threshold * 0.5;
            delta = if self.input.was_dragged_past(MouseButton::Left, threshold) {
                f64::from(self.input.mouse_delta().x)
            } else {
                0.0
            };
            if tweaks && modifiers.contains(Modifiers::ALT) {
                delta /= 100.0;
            }
            if tweaks && modifiers.contains(Modifiers::SHIFT) {
                delta *= 10.0;
            }
        }
        delta *= speed;

        let is_logarithmic = flags.contains(SliderFlags::LOGARITHMIC) && has_range && range > 1e-6;
        if is_logarithmic {
            // It moves along the scale, which goes from 0 to 1.
            delta /= range;
        }
        let wraps = has_range && flags.contains(SliderFlags::WRAP_AROUND);
        let is_beyond = !wraps && (*value >= high && delta > 0.0 || *value <= low && delta < 0.0);
        let edit = &mut self.number_edit;
        if self.items.active_just_activated || is_beyond {
            edit.accumulated = 0.0;
            edit.is_dirty = false;
        } else if delta != 0.0 {
            edit.accumulated += delta;
            edit.is_dirty = true;
        }
        if !std::mem::take(&mut edit.is_dirty) {
            return false;
        }
        let accumulated = edit.accumulated;

        let round = !flags.contains(SliderFlags::NO_ROUND_TO_FORMAT);
        let new = if is_logarithmic {
            let scale = Scale::new(low, high, format, true);
            let before = scale.ratio_of(*value);
            let new = self.rounded(scale.value_at(before + accumulated), format, round);
            self.number_edit.accumulated -= scale.ratio_of(new) - before;
            new
        } else {
            let new = self.rounded(value.add(Number::Float(accumulated)), format, round);
            // What rounding has taken away is kept, so that slow movements add up.
            self.number_edit.accumulated -= match (new, *value) {
                (Number::Int(new), Number::Int(old)) => (new - old) as f64,
                (new, old) => new.to_f64() - old.to_f64(),
            };
            new
        };
        let new = if wraps {
            wrap(new, low, high)
        } else if new < low || new > high {
            // The way back starts here.
            self.number_edit.accumulated = 0.0;
            if new < low { low } else { high }
        } else {
            new
        };
        let changed = new != *value;
        *value = new;
        changed
    }
}

/// Beyond one end, it goes on at the other.
fn wrap(value: Number, min: Number, max: Number) -> Number {
    match (value, min, max) {
        (Number::Int(v), Number::Int(min), Number::Int(max)) => {
            Number::Int(min + (v - min).rem_euclid(max - min + 1))
        }
        _ => {
            let (v, min, max) = (value.to_f64(), min.to_f64(), max.to_f64());
            if v >= min && v <= max || max <= min {
                Number::Float(v)
            } else {
                Number::Float(min + (v - min).rem_euclid(max - min))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping() {
        let int = |v| wrap(Number::Int(v), Number::Int(0), Number::Int(359));
        assert_eq!(int(360), Number::Int(0));
        assert_eq!(int(-1), Number::Int(359));
        assert_eq!(int(100), Number::Int(100));
        let float = |v| wrap(Number::Float(v), Number::Float(0.0), Number::Float(1.0));
        assert_eq!(float(1.0), Number::Float(1.0));
        assert_eq!(float(1.25), Number::Float(0.25));
        assert_eq!(float(-0.25), Number::Float(0.75));
    }
}
