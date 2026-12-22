use crate::Ui;
use crate::id::visible_label;
use crate::input::Modifiers;
use crate::item::ItemFlags;
use crate::math::vec2;
use crate::style::StyleVar;
use crate::widgets::scalar::{Number, NumberFormat, from_number, to_number};
use crate::widgets::slider::NumberFrame;
use crate::widgets::{Button, InputText, InputTextFlags, Scalar, ScalarValue};

/// A box for typing a number. See [`Ui::input_number`].
///
/// ```
/// # use ur_gui::{InputNumber, Ui};
/// # fn example(ui: &mut Ui, port: &mut u16) {
/// InputNumber::new("Port", port).no_steps().show(ui);
/// # }
/// ```
#[must_use = "it is not shown until `show` is called"]
#[derive(Debug)]
pub struct InputNumber<'a, V: ScalarValue> {
    label: &'a str,
    value: &'a mut V,
    steps: Option<(V::Item, V::Item)>,
    format: &'a str,
    flags: InputTextFlags,
    empty: Option<V::Item>,
}

impl<'a, V: ScalarValue> InputNumber<'a, V> {
    pub fn new(label: &'a str, value: &'a mut V) -> Self {
        Self {
            label,
            value,
            steps: None,
            format: V::Item::FORMAT,
            flags: InputTextFlags::empty(),
            empty: None,
        }
    }

    /// Adds buttons that change the value by `step`, and by `fast` if Ctrl is held.
    pub fn steps(mut self, step: V::Item, fast: V::Item) -> Self {
        self.steps = Some((step, fast));
        self
    }

    pub fn no_steps(mut self) -> Self {
        self.steps = None;
        self
    }

    /// How the value is shown, as for `printf`. With `"%X"`, it is also read as hexadecimal.
    pub fn format(mut self, format: &'a str) -> Self {
        self.format = format;
        self
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: InputTextFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Shows nothing while the value is this, and sets it when the text is deleted.
    pub fn empty_value(mut self, value: V::Item) -> Self {
        self.empty = Some(value);
        self
    }

    /// Returns whether the value was changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        let Self {
            label,
            value,
            steps,
            format,
            flags,
            empty,
        } = self;
        let format = NumberFormat::parse(format);
        let steps = steps.map(|(step, fast)| [step, fast].map(to_number));
        let empty = empty.map(to_number);
        let is_line = steps.is_none();
        ui.components(label, value.components(), is_line, |ui, label, v, _| {
            let mut number = to_number(*v);
            let changed = ui.input_scalar(label, &mut number, steps, &format, flags, empty);
            if changed {
                *v = from_number(number);
            }
            changed
        })
    }
}

/// Finds the number in a text that someone has typed. `None` leaves the value as it is.
fn read_number(
    text: &str,
    format: &NumberFormat<'_>,
    is_float: bool,
    empty: Option<Number>,
) -> Option<Number> {
    if text.trim().is_empty() {
        return empty;
    }
    format.read(text, is_float)
}

impl Ui {
    /// A box for typing a number. Whole numbers have buttons to change them by one, or by a
    /// hundred if Ctrl is held. Returns whether the value was changed, which happens when the user
    /// is done typing.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, count: &mut i32, position: &mut [f64; 2]) {
    /// ui.input_number("Count", count);
    /// ui.input_number("Position", position);
    /// # }
    /// ```
    pub fn input_number<V: ScalarValue>(&mut self, label: &str, value: &mut V) -> bool {
        let mut input = InputNumber::new(label, value);
        if input.value.components().len() == 1 {
            input.steps = V::Item::STEPS;
        }
        input.show(self)
    }

    /// Ported from `InputScalar`.
    fn input_scalar(
        &mut self,
        label: &str,
        value: &mut Number,
        steps: Option<[Number; 2]>,
        format: &NumberFormat<'_>,
        flags: InputTextFlags,
        empty: Option<Number>,
    ) -> bool {
        if self.is_skipping() {
            return false;
        }
        let mut text = std::mem::take(&mut self.input_text_buffer);
        text.clear();
        if empty != Some(*value) {
            format.write(*value, &mut text);
        }
        let is_float = value.is_float();
        let kind = if format.is_hexadecimal() {
            InputTextFlags::CHARS_HEXADECIMAL
        } else if is_float {
            InputTextFlags::CHARS_SCIENTIFIC
        } else {
            InputTextFlags::CHARS_DECIMAL
        };
        let flags = flags | InputTextFlags::AUTO_SELECT_ALL | kind | InputTextFlags::NUMBER;
        let live = self.items.flags.contains(ItemFlags::LIVE_EDIT_NUMBERS);

        let mut changed = false;
        // Returns whether it is another number by that.
        let apply = |text: &str, value: &mut Number| {
            let new = read_number(text, format, is_float, empty).unwrap_or(*value);
            std::mem::replace(value, new) != new
        };
        let Some([step, fast]) = steps else {
            let response = self.with_item_flags(ItemFlags::NO_LIVE_EDIT, !live, |ui| {
                InputText::new(label, &mut text).flags(flags).show(ui)
            });
            if response.changed {
                changed = apply(&text, value);
            }
            self.input_text_buffer = text;
            self.fix_edited(changed);
            return changed;
        };

        let size = self.frame_height();
        let spacing = self.style.item_inner_spacing.x;
        let shown = visible_label(label);
        let is_read_only = flags.contains(InputTextFlags::READ_ONLY);
        let padding = self.style.frame_padding.y;
        self.group(|ui| {
            ui.with_id(label, |ui| {
                let width = (ui.item_width() - (size + spacing) * 2.0).max(1.0);
                let response = ui.with_item_flags(ItemFlags::NO_LIVE_EDIT, !live, |ui| {
                    ui.with_item_width(width, |ui| {
                        InputText::new("", &mut text).flags(flags).show(ui)
                    })
                });
                if response.changed {
                    changed = apply(&text, value);
                }
                ui.fix_edited(changed);
                let step = if ui.input.modifiers().contains(Modifiers::COMMAND) {
                    fast
                } else {
                    step
                };
                let narrow = StyleVar::FramePadding(vec2(padding, padding));
                ui.with_style(narrow, |ui| {
                    ui.disabled(is_read_only, |ui| {
                        ui.with_item_flags(ItemFlags::BUTTON_REPEAT, true, |ui| {
                            for (name, step) in [("-", step.negate()), ("+", step)] {
                                ui.same_line_with_spacing(spacing);
                                if Button::new(name).size([size, size]).show(ui) {
                                    *value = value.add(step);
                                    changed = true;
                                    if let Some(id) = ui.items.last.id {
                                        ui.mark_edited(id);
                                    }
                                }
                            }
                        });
                    });
                });
            });
            if !shown.is_empty() {
                ui.same_line_with_spacing(spacing);
                ui.text(shown);
            }
        });
        self.input_text_buffer = text;
        changed
    }

    /// The text input has noted that its text has changed. What counts is whether the number has.
    fn fix_edited(&mut self, changed: bool) {
        self.items
            .last
            .status
            .set(crate::item::ItemStatus::EDITED, changed);
    }

    /// Shows a text input in place of a slider or a drag.
    ///
    /// Ported from `TempInputScalar`.
    pub(crate) fn type_number(
        &mut self,
        number: &NumberFrame,
        label: &str,
        value: &mut Number,
        format: &NumberFormat<'_>,
        limits: Option<[Number; 2]>,
    ) -> bool {
        let format = format.without_text();
        let mut text = std::mem::take(&mut self.input_text_buffer);
        text.clear();
        format.write(*value, &mut text);
        text.truncate(text.trim_end().len());
        let is_float = value.is_float();
        let kind = if format.is_hexadecimal() {
            InputTextFlags::CHARS_HEXADECIMAL
        } else if is_float {
            InputTextFlags::CHARS_SCIENTIFIC
        } else {
            InputTextFlags::CHARS_DECIMAL
        };
        let live = self.items.flags.contains(ItemFlags::LIVE_EDIT_NUMBERS);
        let flags = InputTextFlags::AUTO_SELECT_ALL | InputTextFlags::NUMBER | kind;
        let last = self.items.last;
        let response = self.with_item_flags(ItemFlags::NO_LIVE_EDIT, !live, |ui| {
            InputText::new(label, &mut text)
                .flags(flags)
                .in_place_of(number)
                .show(ui)
        });
        self.items.last = last;
        let mut changed = false;
        if response.changed
            && let Some(mut new) = read_number(&text, &format, is_float, None)
        {
            if let Some([min, max]) = limits {
                let (min, max) = if min <= max { (min, max) } else { (max, min) };
                if new < min {
                    new = min;
                } else if new > max {
                    new = max;
                }
            }
            changed = new != *value;
            *value = new;
        }
        self.input_text_buffer = text;
        if changed {
            self.mark_edited(number.id);
        }
        changed
    }
}

const _: () = {
    // The buttons of whole numbers.
    assert!(<i32 as Scalar>::STEPS.is_some() && <f32 as Scalar>::STEPS.is_none());
};
