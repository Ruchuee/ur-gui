//! Choosing colors.
//!
//! Ported from `imgui_widgets.cpp`, "ColorEdit, ColorPicker, ColorButton, etc." Upstream can also
//! edit colors that are stored as hue, saturation and value. Here a color is always red, green and
//! blue, and [`Color::hsv`] and [`Color::to_hsv`] convert it.

use std::f32::consts::{FRAC_1_SQRT_2, TAU};
use std::fmt::Write;

use crate::Ui;
use crate::draw::{Corners, Painter, Vertex};
use crate::id::{Id, visible_label};
use crate::input::MouseButton;
use crate::item::{ItemFlags, ItemStatus};
use crate::math::geometry::{
    triangle_barycentric_coords, triangle_closest_point, triangle_contains_point,
};
use crate::math::{Color, Dir, Rect, Vec2, vec2};
use crate::style::Col;
use crate::widgets::drag::DragOptions;
use crate::widgets::scalar::{Number, NumberFormat};
use crate::widgets::slider::COMPONENT_COLORS;
use crate::widgets::{Button, ButtonFlags, InputText, InputTextFlags, Selectable, SliderFlags};

bitflags::bitflags! {
    /// What a [`ColorEdit`], a [`ColorPicker`] and a [`ColorButton`] look like.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct ColorEditFlags: u32 {
        /// Do not show or change the opacity.
        const NO_ALPHA = 1 << 0;
        /// Clicking the colored square does not open a picker.
        const NO_PICKER = 1 << 1;
        /// The right mouse button does not open the options.
        const NO_OPTIONS = 1 << 2;
        /// No colored square next to the numbers.
        const NO_SMALL_PREVIEW = 1 << 3;
        /// No numbers, only the square or the picker.
        const NO_INPUTS = 1 << 4;
        const NO_TOOLTIP = 1 << 5;
        /// Do not show the label. It is still in the tooltip and in the picker.
        const NO_LABEL = 1 << 6;
        /// No large preview next to a picker.
        const NO_SIDE_PREVIEW = 1 << 7;
        /// The color cannot be dragged to another widget.
        const NO_DRAG_DROP = 1 << 8;
        const NO_BORDER = 1 << 9;
        /// No strips in red, green and blue next to the numbers.
        const NO_MARKERS = 1 << 10;

        /// Show the color without its opacity.
        const ALPHA_OPAQUE = 1 << 11;
        /// No checkerboard behind transparent colors.
        const ALPHA_NO_BACKGROUND = 1 << 12;
        /// Show the color with and without its opacity next to each other.
        const ALPHA_PREVIEW_HALF = 1 << 13;
        /// A bar for the opacity in the picker.
        const ALPHA_BAR = 1 << 14;
        /// Red, green and blue may be larger than 1.
        const HDR = 1 << 15;

        /// Show red, green and blue. In a picker, several of these can be set.
        const DISPLAY_RGB = 1 << 16;
        /// Show hue, saturation and value.
        const DISPLAY_HSV = 1 << 17;
        /// Show it as in `#4296FA`.
        const DISPLAY_HEX = 1 << 18;
        const DISPLAY_MASK =
            Self::DISPLAY_RGB.bits() | Self::DISPLAY_HSV.bits() | Self::DISPLAY_HEX.bits();

        /// Show numbers from 0 to 255.
        const UINT8 = 1 << 19;
        /// Show numbers from 0 to 1.
        const FLOAT = 1 << 20;
        const TYPE_MASK = Self::UINT8.bits() | Self::FLOAT.bits();

        /// A bar for the hue, and a square for the rest.
        const PICKER_HUE_BAR = 1 << 21;
        /// A wheel for the hue, and a triangle for the rest.
        const PICKER_HUE_WHEEL = 1 << 22;
        const PICKER_MASK = Self::PICKER_HUE_BAR.bits() | Self::PICKER_HUE_WHEEL.bits();
        /// The triangle does not turn with the hue.
        const PICKER_NO_ROTATE = 1 << 23;

        const DEFAULT_OPTIONS =
            Self::UINT8.bits() | Self::DISPLAY_RGB.bits() | Self::PICKER_HUE_BAR.bits();
    }
}

impl ColorEditFlags {
    /// How transparency is shown, which a part of a widget takes from the whole.
    const ALPHA_MASK: Self = Self::NO_ALPHA
        .union(Self::ALPHA_OPAQUE)
        .union(Self::ALPHA_NO_BACKGROUND)
        .union(Self::ALPHA_PREVIEW_HALF);

    fn has_alpha(self) -> bool {
        !self.contains(Self::NO_ALPHA)
    }

    /// Fills in what is not decided with the choice of the user.
    fn or(self, options: Self, mask: Self) -> Self {
        if self.intersects(mask) {
            self
        } else {
            self | (options & mask)
        }
    }
}

mod sealed {
    pub trait Sealed {}
}

/// What can be edited as a color: a [`Color`], or an array of three or four `f32`.
pub trait ColorValue: sealed::Sealed {
    #[doc(hidden)]
    const HAS_ALPHA: bool;
    #[doc(hidden)]
    fn to_color(&self) -> Color;
    #[doc(hidden)]
    fn set_color(&mut self, color: Color);
}

impl sealed::Sealed for Color {}
impl ColorValue for Color {
    const HAS_ALPHA: bool = true;

    fn to_color(&self) -> Color {
        *self
    }

    fn set_color(&mut self, color: Color) {
        *self = color;
    }
}

impl sealed::Sealed for [f32; 4] {}
impl ColorValue for [f32; 4] {
    const HAS_ALPHA: bool = true;

    fn to_color(&self) -> Color {
        (*self).into()
    }

    fn set_color(&mut self, color: Color) {
        *self = color.into();
    }
}

impl sealed::Sealed for [f32; 3] {}
impl ColorValue for [f32; 3] {
    const HAS_ALPHA: bool = false;

    fn to_color(&self) -> Color {
        (*self).into()
    }

    fn set_color(&mut self, color: Color) {
        *self = [color.r, color.g, color.b];
    }
}

/// Grey has no hue, and black no saturation. So that these do not get lost when a color passes
/// through there, they are remembered.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ColorEditState {
    /// The outermost widget that is being shown.
    current: Option<Id>,
    saved_for: Option<Id>,
    hue: f32,
    saturation: f32,
    color: [u8; 4],
    /// What the color was when the picker was opened.
    reference: Color,
}

impl ColorEditState {
    fn save(&mut self, hue: f32, saturation: f32, color: Color) {
        self.saved_for = self.current;
        self.hue = hue;
        self.saturation = saturation;
        self.color = color.with_alpha(0.0).to_rgba8();
    }

    /// Hue, saturation and value of a color, with what was remembered of it.
    fn hsv_of(&self, color: Color) -> [f32; 3] {
        let [mut hue, mut saturation, value] = color.to_hsv();
        if self.current == self.saved_for && self.color == color.with_alpha(0.0).to_rgba8() {
            // 1 is the same hue as 0, but at the other end of the bar.
            if saturation == 0.0 || hue == 0.0 && self.hue == 1.0 {
                hue = self.hue;
            }
            if value == 0.0 {
                saturation = self.saturation;
            }
        }
        [hue, saturation, value]
    }
}

/// Numbers for a color along with a square that opens a [`ColorPicker`]. See [`Ui::color_edit`].
#[must_use = "it is not shown until `show` is called"]
#[derive(Debug)]
pub struct ColorEdit<'a, C: ColorValue> {
    label: &'a str,
    color: &'a mut C,
    flags: ColorEditFlags,
}

impl<'a, C: ColorValue> ColorEdit<'a, C> {
    pub fn new(label: &'a str, color: &'a mut C) -> Self {
        Self {
            label,
            color,
            flags: ColorEditFlags::empty(),
        }
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: ColorEditFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Returns whether the color was changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        let mut flags = self.flags;
        flags.set(
            ColorEditFlags::NO_ALPHA,
            !C::HAS_ALPHA || self.flags.contains(ColorEditFlags::NO_ALPHA),
        );
        let mut color = self.color.to_color();
        let changed = ui.color_edit_with(self.label, &mut color, flags);
        if changed {
            self.color.set_color(color);
        }
        changed
    }
}

/// A square and a bar, or a wheel and a triangle, for choosing a color. See
/// [`Ui::color_picker`].
#[must_use = "it is not shown until `show` is called"]
#[derive(Debug)]
pub struct ColorPicker<'a, C: ColorValue> {
    label: &'a str,
    color: &'a mut C,
    flags: ColorEditFlags,
    reference: Option<Color>,
}

impl<'a, C: ColorValue> ColorPicker<'a, C> {
    pub fn new(label: &'a str, color: &'a mut C) -> Self {
        Self {
            label,
            color,
            flags: ColorEditFlags::empty(),
            reference: None,
        }
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: ColorEditFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Shows this color next to the chosen one. Clicking it goes back to it.
    pub fn reference(mut self, color: Color) -> Self {
        self.reference = Some(color);
        self
    }

    /// Returns whether the color was changed.
    pub fn show(self, ui: &mut Ui) -> bool {
        let mut flags = self.flags;
        flags.set(
            ColorEditFlags::NO_ALPHA,
            !C::HAS_ALPHA || self.flags.contains(ColorEditFlags::NO_ALPHA),
        );
        let mut color = self.color.to_color();
        let changed = ui.color_picker_with(self.label, &mut color, flags, self.reference);
        if changed {
            self.color.set_color(color);
        }
        changed
    }
}

/// A colored square that can be pressed. See [`Ui::color_button`].
#[must_use = "it is not shown until `show` is called"]
#[derive(Clone, Copy, Debug)]
pub struct ColorButton<'a> {
    name: &'a str,
    color: Color,
    flags: ColorEditFlags,
    size: Vec2,
}

impl<'a> ColorButton<'a> {
    pub fn new(name: &'a str, color: impl Into<Color>) -> Self {
        Self {
            name,
            color: color.into(),
            flags: ColorEditFlags::empty(),
            size: Vec2::ZERO,
        }
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: ColorEditFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// 0 is the height of other widgets, for each axis.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.size = size.into();
        self
    }

    /// Returns whether it was pressed.
    ///
    /// Ported from `ColorButton`.
    pub fn show(self, ui: &mut Ui) -> bool {
        if ui.is_skipping() {
            return false;
        }
        let id = ui.id(self.name);
        let height = ui.frame_height();
        let size = vec2(
            if self.size.x == 0.0 {
                height
            } else {
                self.size.x
            },
            if self.size.y == 0.0 {
                height
            } else {
                self.size.y
            },
        );
        let size = ui.grid.round(size);
        let rect = Rect::from_min_size(ui.cursor_pos(), size);
        let baseline = (size.y >= height).then(|| ui.frame_baseline());
        ui.item_size(size, baseline);
        if !ui.item_add(rect, Some(id)) {
            return false;
        }
        let button = ui.button_behavior(rect, id, ButtonFlags::empty());

        let mut flags = self.flags;
        if flags.intersects(ColorEditFlags::NO_ALPHA | ColorEditFlags::ALPHA_OPAQUE) {
            flags -= ColorEditFlags::ALPHA_NO_BACKGROUND | ColorEditFlags::ALPHA_PREVIEW_HALF;
        }
        let color = if flags.has_alpha() {
            self.color
        } else {
            self.color.with_alpha(1.0)
        };
        let step = size.x.min(size.y) / 2.99;
        let rounding = ui.style.frame_rounding.min(step * 0.5);
        // Dimming it would make it another color.
        let alpha = ui.alpha_without_disabled();
        let has_grid = !flags.contains(ColorEditFlags::ALPHA_NO_BACKGROUND);
        let is_mixed = ui.items.last.flags.contains(ItemFlags::MIXED_VALUE);
        if is_mixed {
            let background = ui.color(Col::FrameBg);
            ui.draw_list()
                .rect(rect)
                .rounding(rounding)
                .fill(background);
            let text_size = ui.text_size("-");
            ui.draw_text_aligned(rect, "-", text_size, vec2(0.5, 0.5), rect);
        } else {
            let grid = ui.grid;
            let snap = |v: f32| grid.round1(v);
            let mut p = ui.draw_list();
            if flags.contains(ColorEditFlags::ALPHA_PREVIEW_HALF) && color.a < 1.0 {
                let middle = snap(rect.center().x);
                let left = Rect::new(rect.min, [middle, rect.max.y]);
                let right = Rect::new([middle, rect.min.y], rect.max);
                p.color_rect(
                    right,
                    color,
                    alpha,
                    step,
                    rounding,
                    Corners::RIGHT,
                    has_grid,
                    &snap,
                );
                p.rect(left)
                    .rounding(rounding)
                    .corners(Corners::LEFT)
                    .fill(color.with_alpha(alpha));
            } else {
                let color = if flags.contains(ColorEditFlags::ALPHA_OPAQUE) {
                    color.with_alpha(1.0)
                } else {
                    color
                };
                p.color_rect(
                    rect,
                    color,
                    alpha,
                    step,
                    rounding,
                    Corners::ALL,
                    has_grid,
                    &snap,
                );
            }
        }
        ui.draw_nav_cursor(rect, id);
        if !flags.contains(ColorEditFlags::NO_BORDER) {
            if ui.style.frame_border_size > 0.0 {
                ui.draw_frame_border(rect, rounding);
            } else {
                // Otherwise a color like that of the window could not be seen.
                let border = ui.color(Col::FrameBg);
                let thickness = ui.grid.length(1.0);
                ui.draw_list()
                    .rect(rect)
                    .rounding(rounding)
                    .stroke(border, thickness);
            }
        }

        if !flags.contains(ColorEditFlags::NO_DRAG_DROP) {
            ui.drag_source(|ui| {
                let flags = ColorEditFlags::NO_TOOLTIP | (flags & ColorEditFlags::ALPHA_MASK);
                ColorButton::new("##preview", color).flags(flags).show(ui);
                ui.same_line();
                ui.text("Color");
                color
            });
        }
        if !flags.contains(ColorEditFlags::NO_TOOLTIP)
            && button.hovered
            && !is_mixed
            && ui.item_hovered(crate::HoveredFlags::FOR_TOOLTIP)
        {
            ui.color_tooltip(self.name, color, flags & ColorEditFlags::ALPHA_MASK);
        }
        button.pressed
    }
}

impl Painter<'_> {
    /// A rectangle in a color, on a checkerboard if that is transparent.
    ///
    /// Ported from `RenderColorRectWithAlphaCheckerboard`.
    #[expect(clippy::too_many_arguments)]
    fn color_rect(
        &mut self,
        rect: Rect,
        color: Color,
        alpha: f32,
        step: f32,
        rounding: f32,
        corners: Corners,
        checkerboard: bool,
        snap: &dyn Fn(f32) -> f32,
    ) {
        if color.a >= 1.0 || !checkerboard {
            self.rect(rect)
                .rounding(rounding)
                .corners(corners)
                .fill(color.multiply_alpha(alpha));
            return;
        }
        let [dark, light] =
            [128, 204].map(|grey| Color::rgb8(grey, grey, grey).blend(color).with_alpha(alpha));
        self.rect(rect)
            .rounding(rounding)
            .corners(corners)
            .fill(dark);
        // Every other square in a lighter color, which covers the other one.
        let columns = (rect.width() / step).ceil() as i32;
        let rows = (rect.height() / step).ceil() as i32;
        let edge = |start: f32, i: i32, end: f32| snap(start + i as f32 * step).min(end);
        for row in 0..rows {
            for column in (0..columns).filter(|column| (column + row) % 2 == 1) {
                let cell = Rect::new(
                    [
                        edge(rect.min.x, column, rect.max.x),
                        edge(rect.min.y, row, rect.max.y),
                    ],
                    [
                        edge(rect.min.x, column + 1, rect.max.x),
                        edge(rect.min.y, row + 1, rect.max.y),
                    ],
                );
                if cell.width() > 0.0 && cell.height() > 0.0 {
                    let shared = Corners::shared_with(cell, rect, 0.01) & corners;
                    self.rect(cell)
                        .rounding(rounding)
                        .corners(shared)
                        .fill(light);
                }
            }
        }
    }

    /// A pair of arrows that point at a height in a bar.
    fn bar_arrows(&mut self, bar: Rect, y: f32, size: f32, alpha: f32) {
        let (black, white) = (
            Color::BLACK.with_alpha(alpha),
            Color::WHITE.with_alpha(alpha),
        );
        for (x, side) in [(bar.min.x, 1.0), (bar.max.x, -1.0)] {
            for (color, grow) in [(black, 1.0), (white, 0.0)] {
                let tip = vec2(x + side * (size + grow * 1.5), y);
                let back = x - side * grow;
                let half = size + grow * 1.5;
                self.triangle([vec2(back, y - half), tip, vec2(back, y + half)])
                    .fill(color);
            }
        }
    }
}

fn to_byte(v: f32) -> i128 {
    (v * 255.0 + 0.5).floor() as i128
}

/// Writes a color as `#4296FA`, with the opacity after that if it has one.
fn write_hex(color: Color, has_alpha: bool, out: &mut String) {
    let [r, g, b, a] = color.to_rgba8();
    // Writing to a string does not fail.
    let _ = write!(out, "#{r:02X}{g:02X}{b:02X}");
    if has_alpha {
        let _ = write!(out, "{a:02X}");
    }
}

/// Reads `#4296FA`, `4296FA80` and the short form `#48F`. What is missing is 0, but the opacity
/// is 1 then.
fn read_hex(text: &str) -> Option<Color> {
    let digits = text.trim().trim_start_matches('#');
    let count = digits
        .bytes()
        .take_while(|digit| digit.is_ascii_hexdigit())
        .count();
    if count == 0 {
        return None;
    }
    let digit = |i: usize| {
        let digit = digits.as_bytes()[..count].get(i).copied()?;
        (digit as char).to_digit(16).map(|digit| digit as u8)
    };
    let mut parts = [0, 0, 0, 255];
    for (i, part) in parts.iter_mut().enumerate() {
        if count == 3 || count == 4 {
            if let Some(digit) = digit(i) {
                *part = digit * 17;
            }
        } else if let Some(high) = digit(i * 2) {
            *part = digit(i * 2 + 1).map_or(high, |low| high * 16 + low);
        }
    }
    let [r, g, b, a] = parts;
    Some(Color::rgba8(r, g, b, a))
}

impl Ui {
    /// Numbers for a color along with a square that shows it and opens a picker. The right mouse
    /// button chooses between red, green and blue, hue, saturation and value, and hexadecimal
    /// numbers. Returns whether the color was changed.
    ///
    /// ```
    /// # use ur_gui::math::Color;
    /// # fn example(ui: &mut ur_gui::Ui, color: &mut Color, opaque: &mut [f32; 3]) {
    /// ui.color_edit("Color", color);
    /// // Without opacity.
    /// ui.color_edit("Background", opaque);
    /// # }
    /// ```
    pub fn color_edit<C: ColorValue>(&mut self, label: &str, color: &mut C) -> bool {
        ColorEdit::new(label, color).show(self)
    }

    /// A square for choosing a color, with a bar for the hue. Returns whether the color was
    /// changed.
    pub fn color_picker<C: ColorValue>(&mut self, label: &str, color: &mut C) -> bool {
        ColorPicker::new(label, color).show(self)
    }

    /// A colored square that can be pressed. Its tooltip shows the numbers, and it can be dragged
    /// to a [`color_edit`](Self::color_edit). Returns whether it was pressed.
    pub fn color_button(&mut self, name: &str, color: impl Into<Color>) -> bool {
        ColorButton::new(name, color).show(self)
    }

    /// The opacity that things would have if they were not disabled.
    fn alpha_without_disabled(&self) -> f32 {
        if self.items.flags.contains(ItemFlags::DISABLED) {
            self.alpha_before_disabled
        } else {
            self.style.alpha
        }
    }

    fn color_tooltip(&mut self, name: &str, color: Color, flags: ColorEditFlags) {
        self.tooltip_with(true, |ui| {
            let name = visible_label(name);
            if !name.is_empty() {
                ui.text(name);
                ui.separator();
            }
            let side = ui.font.line_height * 3.0 + ui.style.frame_padding.y * 2.0;
            ColorButton::new("##preview", color)
                .flags(flags | ColorEditFlags::NO_TOOLTIP)
                .size([side, side])
                .show(ui);
            ui.same_line();
            let mut text = std::mem::take(&mut ui.scratch);
            text.clear();
            let has_alpha = flags.has_alpha();
            write_hex(color, has_alpha, &mut text);
            let [r, g, b, a] = color.to_rgba8();
            // Writing to a string does not fail.
            let _ = write!(text, "\nR: {r}, G: {g}, B: {b}");
            if has_alpha {
                let _ = write!(text, ", A: {a}");
            }
            let _ = write!(text, "\n({:.3}, {:.3}, {:.3}", color.r, color.g, color.b);
            if has_alpha {
                let _ = write!(text, ", {:.3}", color.a);
            }
            text.push(')');
            ui.text(&text);
            ui.scratch = text;
        });
    }

    /// Makes this the widget that hue and saturation are remembered for, unless it is a part of
    /// another one.
    fn with_color_id<R>(&mut self, id: Id, content: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.color_edit.current;
        self.color_edit.current = outer.or(Some(id));
        let result = content(self);
        self.color_edit.current = outer;
        result
    }

    /// Ported from `ColorEdit4`.
    fn color_edit_with(&mut self, label: &str, color: &mut Color, flags: ColorEditFlags) -> bool {
        if self.is_skipping() {
            return false;
        }
        let (id, shown) = self.id_and_visible(label);
        let before = self.items.any_edited;
        let mut changed = self.group(|ui| {
            ui.with_id(label, |ui| {
                ui.with_color_id(id, |ui| ui.color_edit_parts(shown, color, flags))
            })
        });
        // Colors can be dropped on it.
        if !flags.contains(ColorEditFlags::NO_DRAG_DROP)
            && let Some(dropped) = self.drop_target::<Color>()
        {
            let alpha = if flags.has_alpha() {
                dropped.a
            } else {
                color.a
            };
            *color = dropped.with_alpha(alpha);
            changed = true;
        }
        if changed {
            if let Some(id) = self.items.last.id {
                self.mark_edited(id);
            }
            self.items.last.status.insert(ItemStatus::EDITED);
            self.items.any_edited = true;
        } else {
            self.items.any_edited = before;
        }
        changed
    }

    fn color_edit_parts(&mut self, label: &str, color: &mut Color, flags: ColorEditFlags) -> bool {
        let untouched = flags;
        let mut flags = flags;
        if flags.contains(ColorEditFlags::NO_INPUTS) {
            flags -= ColorEditFlags::DISPLAY_MASK;
            flags |= ColorEditFlags::DISPLAY_RGB | ColorEditFlags::NO_OPTIONS;
        }
        let has_options = !flags.contains(ColorEditFlags::NO_OPTIONS);
        if has_options {
            self.color_edit_options(*color, flags);
        }
        let options = self.config.color_edit;
        let flags = flags
            .or(options, ColorEditFlags::DISPLAY_MASK)
            .or(options, ColorEditFlags::TYPE_MASK)
            .or(options, ColorEditFlags::PICKER_MASK);
        let choices =
            ColorEditFlags::DISPLAY_MASK | ColorEditFlags::TYPE_MASK | ColorEditFlags::PICKER_MASK;
        let flags = flags | (options - choices);

        let spacing = self.style.item_inner_spacing.x;
        let has_preview = !flags.contains(ColorEditFlags::NO_SMALL_PREVIEW);
        let has_inputs = !flags.contains(ColorEditFlags::NO_INPUTS);
        let button_width = if has_preview {
            self.frame_height() + spacing
        } else {
            0.0
        };
        let inputs_width = (self.item_width() - button_width).max(1.0);
        let is_left = self.style.color_button_position == Dir::Left;

        let mut changed = false;
        let start = self.cursor_pos();
        if has_inputs {
            if is_left && has_preview {
                self.layout().cursor.x += button_width;
            }
            changed |= if flags.contains(ColorEditFlags::DISPLAY_HEX) {
                self.color_hex_input(color, inputs_width, flags)
            } else {
                self.color_number_inputs(color, inputs_width, flags)
            };
            if has_options {
                self.open_color_options();
            }
        }
        if has_preview {
            let x = if has_inputs && !is_left {
                start.x + inputs_width + spacing
            } else {
                start.x
            };
            if has_inputs {
                self.same_line_with_spacing(0.0);
            }
            self.layout().cursor.x = x;
            changed |= self.color_preview(label, color, flags, untouched);
        }
        if !label.is_empty() && !flags.contains(ColorEditFlags::NO_LABEL) {
            self.same_line_with_spacing(spacing);
            let width = if has_inputs {
                button_width + inputs_width + spacing
            } else {
                button_width
            };
            self.layout().cursor.x = start.x + width;
            self.text(label);
        }
        changed
    }

    fn open_color_options(&mut self) {
        let _ = self.popup("context").open_on_item_click(MouseButton::Right);
    }

    /// Numbers for red, green and blue, or for hue, saturation and value.
    fn color_number_inputs(
        &mut self,
        color: &mut Color,
        width: f32,
        flags: ColorEditFlags,
    ) -> bool {
        let is_hsv = flags.contains(ColorEditFlags::DISPLAY_HSV);
        let is_float = flags.contains(ColorEditFlags::FLOAT);
        let is_hdr = flags.contains(ColorEditFlags::HDR);
        let count = if flags.has_alpha() { 4 } else { 3 };
        let [a, b, c] = if is_hsv {
            self.color_edit.hsv_of(*color)
        } else {
            [color.r, color.g, color.b]
        };
        let mut parts = [a, b, c, color.a];

        let spacing = self.style.item_inner_spacing.x;
        let has_markers = !is_hsv
            && !flags.contains(ColorEditFlags::NO_MARKERS)
            && self.style.color_marker_size > 0.0;
        let each = (width - spacing * (count - 1) as f32) / count as f32;
        let widest = if is_float { "M:0.000" } else { "M:000" };
        // If there is room for them, letters say which number is which.
        let has_letters = !has_markers && each > self.text_size(widest).x;
        let formats = match (has_letters, is_hsv, is_float) {
            (false, _, false) => ["%3d"; 4],
            (false, _, true) => ["%0.3f"; 4],
            (true, false, false) => ["R:%3d", "G:%3d", "B:%3d", "A:%3d"],
            (true, false, true) => ["R:%0.3f", "G:%0.3f", "B:%0.3f", "A:%0.3f"],
            (true, true, false) => ["H:%3d", "S:%3d", "V:%3d", "A:%3d"],
            (true, true, true) => ["H:%0.3f", "S:%0.3f", "V:%0.3f", "A:%0.3f"],
        };
        let changed = self.with_item_width(width, |ui| {
            ui.components(
                "##parts",
                &mut parts[..count],
                true,
                |ui, label, part, i| {
                    let format = NumberFormat::parse(formats[i]);
                    let (mut number, max, speed) = if is_float {
                        (
                            Number::Float((*part).into()),
                            Number::Float(1.0),
                            1.0 / 255.0,
                        )
                    } else {
                        (Number::Int(to_byte(*part)), Number::Int(255), 1.0)
                    };
                    let zero = if is_float {
                        Number::Float(0.0)
                    } else {
                        Number::Int(0)
                    };
                    let highest = if is_float {
                        Number::Float(f32::MAX.into())
                    } else {
                        Number::Int(i32::MAX.into())
                    };
                    let options = DragOptions {
                        speed,
                        limits: [Some(zero), (!is_hdr || i == 3).then_some(max)],
                        bounds: [zero, highest],
                        flags: SliderFlags::empty(),
                        marker: has_markers.then(|| COMPONENT_COLORS[i]),
                    };
                    let changed = ui.drag_number(label, &mut number, &format, &options);
                    if changed {
                        *part = match number {
                            Number::Int(v) => v as f32 / 255.0,
                            Number::Float(v) => v as f32,
                        };
                    }
                    changed
                },
            )
        });
        if !changed {
            return false;
        }
        let [a, b, c, alpha] = parts;
        if is_hsv {
            *color = Color::hsv(a, b, c).with_alpha(alpha);
            self.color_edit.save(a, b, *color);
        } else {
            *color = Color::rgba(a, b, c, alpha);
        }
        if !flags.has_alpha() {
            // What is not shown stays.
            color.a = parts[3];
        }
        true
    }

    fn color_hex_input(&mut self, color: &mut Color, width: f32, flags: ColorEditFlags) -> bool {
        let mut text = std::mem::take(&mut self.input_text_buffer);
        text.clear();
        write_hex(*color, flags.has_alpha(), &mut text);
        let response = self.with_item_width(width, |ui| {
            InputText::new("##Text", &mut text)
                .flags(InputTextFlags::CHARS_UPPERCASE)
                .show(ui)
        });
        let mut changed = false;
        if response.changed
            && let Some(new) = read_hex(&text)
        {
            let alpha = if flags.has_alpha() { new.a } else { color.a };
            *color = new.with_alpha(alpha);
            changed = true;
        }
        self.input_text_buffer = text;
        changed
    }

    /// The square, and the picker that it opens.
    fn color_preview(
        &mut self,
        label: &str,
        color: &mut Color,
        flags: ColorEditFlags,
        untouched: ColorEditFlags,
    ) -> bool {
        let button = ColorButton::new("##ColorButton", *color).flags(flags);
        if button.show(self) && !flags.contains(ColorEditFlags::NO_PICKER) {
            self.color_edit.reference = *color;
            self.open_popup("picker");
        }
        if !flags.contains(ColorEditFlags::NO_OPTIONS) {
            self.open_color_options();
        }
        let below = self.items.last.rect.bottom_left() + vec2(0.0, self.style.item_spacing.y);
        let last = self.items.last;
        let changed = self.popup("picker").pos(below).show(|ui| {
            if !label.is_empty() {
                ui.text(label);
                ui.spacing();
            }
            let forwarded = ColorEditFlags::TYPE_MASK
                | ColorEditFlags::PICKER_MASK
                | ColorEditFlags::HDR
                | ColorEditFlags::ALPHA_MASK
                | ColorEditFlags::ALPHA_BAR;
            let flags = (untouched & forwarded)
                | ColorEditFlags::DISPLAY_MASK
                | ColorEditFlags::NO_LABEL
                | ColorEditFlags::ALPHA_PREVIEW_HALF;
            let reference = ui.color_edit.reference;
            let width = ui.frame_height() * 12.0;
            ui.with_item_width(width, |ui| {
                ui.color_picker_with("##picker", color, flags, Some(reference))
            })
        });
        self.items.last = last;
        changed.unwrap_or(false)
    }

    /// Ported from `ColorEditOptionsPopup`.
    fn color_edit_options(&mut self, color: Color, flags: ColorEditFlags) {
        let can_choose_display = !flags.intersects(ColorEditFlags::DISPLAY_MASK);
        let can_choose_type = !flags.intersects(ColorEditFlags::TYPE_MASK);
        if !can_choose_display && !can_choose_type || !self.is_popup_open("context") {
            return;
        }
        self.popup("context").show(|ui| {
            let mut options = ui.config.color_edit;
            let mut choose = |ui: &mut Self, label, option, mask| {
                if ui.radio_button(label, options.contains(option)) {
                    options = (options - mask) | option;
                }
            };
            if can_choose_display {
                let mask = ColorEditFlags::DISPLAY_MASK;
                choose(ui, "RGB", ColorEditFlags::DISPLAY_RGB, mask);
                choose(ui, "HSV", ColorEditFlags::DISPLAY_HSV, mask);
                choose(ui, "Hex", ColorEditFlags::DISPLAY_HEX, mask);
                ui.separator();
            }
            if can_choose_type {
                let mask = ColorEditFlags::TYPE_MASK;
                choose(ui, "0..255", ColorEditFlags::UINT8, mask);
                choose(ui, "0.00..1.00", ColorEditFlags::FLOAT, mask);
                ui.separator();
            }
            ui.config.color_edit = options;

            let messages = std::mem::take(&mut ui.config.messages);
            if Button::new(&messages.copy_as).size([-1.0, 0.0]).show(ui) {
                ui.open_popup("copy");
            }
            ui.config.messages = messages;
            ui.popup("copy").show(|ui| {
                let [r, g, b, a] = color.to_rgba8();
                let has_alpha = flags.has_alpha();
                for i in 0..4 {
                    let mut text = std::mem::take(&mut ui.scratch);
                    text.clear();
                    // Writing to a string does not fail.
                    let _ = match i {
                        0 => write!(
                            text,
                            "({:.3}, {:.3}, {:.3}, {:.3})",
                            color.r, color.g, color.b, color.a
                        ),
                        1 => write!(text, "({r}, {g}, {b}, {a})"),
                        _ => {
                            write_hex(color, i == 3, &mut text);
                            Ok(())
                        }
                    };
                    if (i < 3 || has_alpha) && ui.selectable(&text, false) {
                        ui.clipboard.set_text(&text);
                    }
                    ui.scratch = text;
                }
            });
        });
    }

    /// Ported from `ColorPickerOptionsPopup`.
    fn color_picker_options(&mut self, color: Color, flags: ColorEditFlags) {
        let can_choose_picker = !flags.intersects(ColorEditFlags::PICKER_MASK);
        let can_choose_bar = flags.has_alpha() && !flags.contains(ColorEditFlags::ALPHA_BAR);
        if !can_choose_picker && !can_choose_bar || !self.is_popup_open("context") {
            return;
        }
        self.popup("context").show(|ui| {
            let side = ui.font.line_height * 8.0;
            let height = side - ui.frame_height() - ui.style.item_inner_spacing.x;
            if can_choose_picker {
                for (i, picker) in [
                    ColorEditFlags::PICKER_HUE_BAR,
                    ColorEditFlags::PICKER_HUE_WHEEL,
                ]
                .into_iter()
                .enumerate()
                {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.with_id(i, |ui| {
                        // A small picker that cannot be used, on something that can be chosen.
                        let pos = ui.cursor_pos();
                        let entry = Selectable::new("##selectable");
                        if entry.size([side, height.max(1.0)]).show(ui) {
                            let options = ui.config.color_edit;
                            ui.config.color_edit = (options - ColorEditFlags::PICKER_MASK) | picker;
                        }
                        ui.set_cursor_pos(pos);
                        let flags = picker
                            | ColorEditFlags::NO_INPUTS
                            | ColorEditFlags::NO_OPTIONS
                            | ColorEditFlags::NO_LABEL
                            | ColorEditFlags::NO_SIDE_PREVIEW
                            | (flags & ColorEditFlags::NO_ALPHA);
                        let mut color = color;
                        ui.with_item_width(side, |ui| {
                            ui.color_picker_with("##preview", &mut color, flags, None)
                        });
                    });
                }
            }
            if can_choose_bar {
                if can_choose_picker {
                    ui.separator();
                }
                let mut options = ui.config.color_edit;
                let messages = std::mem::take(&mut ui.config.messages);
                ui.checkbox_flags(&messages.alpha_bar, &mut options, ColorEditFlags::ALPHA_BAR);
                ui.config.messages = messages;
                ui.config.color_edit = options;
            }
        });
    }

    /// Ported from `ColorPicker4`.
    fn color_picker_with(
        &mut self,
        label: &str,
        color: &mut Color,
        flags: ColorEditFlags,
        reference: Option<Color>,
    ) -> bool {
        if self.is_skipping() {
            return false;
        }
        let (id, shown) = self.id_and_visible(label);
        let changed = self.group(|ui| {
            ui.with_id(label, |ui| {
                ui.with_color_id(id, |ui| {
                    ui.color_picker_parts(shown, color, flags, reference)
                })
            })
        });
        if changed {
            if let Some(id) = self.items.last.id {
                self.mark_edited(id);
            }
            self.items.last.status.insert(ItemStatus::EDITED);
        }
        changed
    }

    fn color_picker_parts(
        &mut self,
        label: &str,
        color: &mut Color,
        flags: ColorEditFlags,
        reference: Option<Color>,
    ) -> bool {
        let has_options = !flags.contains(ColorEditFlags::NO_OPTIONS);
        if has_options {
            self.color_picker_options(*color, flags);
        }
        let options = self.config.color_edit;
        let mut flags = flags
            .or(options, ColorEditFlags::PICKER_MASK)
            .or(ColorEditFlags::PICKER_HUE_BAR, ColorEditFlags::PICKER_MASK);
        if has_options {
            flags |= options & ColorEditFlags::ALPHA_BAR;
        }
        let has_side_preview = !flags.contains(ColorEditFlags::NO_SIDE_PREVIEW);
        let has_alpha_bar = flags.contains(ColorEditFlags::ALPHA_BAR) && flags.has_alpha();
        let is_wheel = flags.contains(ColorEditFlags::PICKER_HUE_WHEEL);

        let spacing = self.style.item_inner_spacing.x;
        let bar = self.frame_height();
        let bars = if has_alpha_bar { 2.0 } else { 1.0 };
        let side = self
            .grid
            .floor1((self.item_width() - bars * (bar + spacing)).max(bar));
        let origin = self.cursor_pos();
        let main = Rect::from_min_size(origin, [side, side]);
        let hue_bar = Rect::from_min_size([main.max.x + spacing, origin.y], [bar, side]);
        let alpha_bar = Rect::from_min_size([hue_bar.max.x + spacing, origin.y], [bar, side]);
        let wheel = Wheel::new(
            vec2(origin.x + (side + bar) * 0.5, origin.y + side * 0.5),
            side,
            !flags.contains(ColorEditFlags::PICKER_NO_ROTATE),
        );

        let [mut hue, mut saturation, mut value] = self.color_edit.hsv_of(*color);
        let is_read_only = self.items.flags.contains(ItemFlags::READ_ONLY);
        let mut picked = false;
        let mut alpha_picked = false;
        let mut hue_picked = false;
        let mouse = self.input.mouse_pos();
        // Along a side of the square or of a bar.
        let along = |v: f32, start: f32| ((v - start) / (side - 1.0).max(1.0)).clamp(0.0, 1.0);
        self.with_item_flags(ItemFlags::NO_NAV, true, |ui| {
            let use_area = |ui: &mut Self, name: &str, rect: Rect| {
                ui.set_cursor_pos(rect.min);
                ui.invisible_button(name, rect.size());
                let is_active = ui.items.last.id.is_some() && ui.items.active == ui.items.last.id;
                mouse.filter(|_| is_active && !is_read_only)
            };
            if is_wheel {
                let area = Rect::new(main.min, [hue_bar.max.x, main.max.y]);
                let used = use_area(ui, "hsv", area);
                if let Some(mouse) = used
                    && let Some(clicked) = ui.input.mouse_clicked_pos(MouseButton::Left)
                {
                    if wheel.is_on_ring(clicked) {
                        hue = wheel.hue_at(mouse);
                        picked = true;
                        hue_picked = true;
                    } else if let Some((s, v)) = wheel.pick(clicked, mouse, hue) {
                        (saturation, value) = (s, v);
                        picked = true;
                    }
                }
                if has_options {
                    ui.open_color_options();
                }
            } else {
                if let Some(mouse) = use_area(ui, "sv", main) {
                    saturation = along(mouse.x, origin.x);
                    value = 1.0 - along(mouse.y, origin.y);
                    picked = true;
                }
                if has_options {
                    ui.open_color_options();
                }
                if let Some(mouse) = use_area(ui, "hue", hue_bar) {
                    hue = along(mouse.y, origin.y);
                    picked = true;
                }
            }
            if has_alpha_bar && let Some(mouse) = use_area(ui, "alpha", alpha_bar) {
                color.a = 1.0 - along(mouse.y, origin.y);
                alpha_picked = true;
            }
        });

        let mut changed = alpha_picked;
        if has_side_preview {
            self.same_line_with_spacing(spacing);
            changed |= self.group(|ui| ui.color_side_preview(label, color, flags, reference));
        } else if !label.is_empty() && !flags.contains(ColorEditFlags::NO_LABEL) {
            self.same_line_with_spacing(spacing);
            self.text(label);
        }

        if picked {
            let new = Color::hsv(hue, saturation, value).with_alpha(color.a);
            if new != *color {
                *color = new;
                changed = true;
            }
            self.color_edit.save(hue, saturation, new);
        }

        if !flags.contains(ColorEditFlags::NO_INPUTS) {
            let right = if has_alpha_bar { alpha_bar } else { hue_bar }.max.x;
            changed |= self.color_picker_inputs(color, right - origin.x, flags);
        }
        if changed && !picked {
            [hue, saturation, value] = self.color_edit.hsv_of(*color);
        }

        // Last, so that it shows the color of this frame.
        let alpha = self.alpha_without_disabled();
        let step = bar / 2.99;
        let grid = self.grid;
        let mut p = self.draw_list();
        if is_wheel {
            wheel.draw(&mut p, hue, saturation, value, *color, alpha, hue_picked);
        } else {
            let radius = if picked { bar * 0.35 } else { bar * 0.25 };
            draw_square(&mut p, main, hue, saturation, value, *color, alpha, radius);
            draw_hue_bar(&mut p, hue_bar, hue, alpha, &|v| grid.round1(v));
        }
        if has_alpha_bar {
            p.color_rect(
                alpha_bar,
                Color::TRANSPARENT,
                alpha,
                step,
                0.0,
                Corners::ALL,
                true,
                &|v| grid.round1(v),
            );
            let solid = color.with_alpha(alpha);
            let clear = color.with_alpha(0.0);
            p.rect(alpha_bar).fill_corners([solid, solid, clear, clear]);
            let y = grid.round1(alpha_bar.min.y + (1.0 - color.a.clamp(0.0, 1.0)) * side);
            p.bar_arrows(alpha_bar, y, bar * 0.2, alpha);
        }
        changed
    }

    /// The chosen color, and the one from before.
    fn color_side_preview(
        &mut self,
        label: &str,
        color: &mut Color,
        flags: ColorEditFlags,
        reference: Option<Color>,
    ) -> bool {
        let messages = std::mem::take(&mut self.config.messages);
        let has_label = !label.is_empty() && !flags.contains(ColorEditFlags::NO_LABEL);
        self.text(if has_label {
            label
        } else {
            &messages.current_color
        });
        let forwarded =
            ColorEditFlags::HDR | ColorEditFlags::ALPHA_MASK | ColorEditFlags::NO_TOOLTIP;
        let flags = flags & forwarded;
        let side = self.frame_height();
        let size = vec2(side * 3.0, side * 2.0);
        let mut changed = false;
        self.with_item_flags(ItemFlags::NO_NAV_DEFAULT_FOCUS, true, |ui| {
            let button = ColorButton::new("##current", *color).flags(flags);
            button.size(size).show(ui);
            if let Some(reference) = reference {
                ui.text(&messages.original_color);
                let button = ColorButton::new("##original", reference).flags(flags);
                if button.size(size).show(ui) {
                    let alpha = if flags.has_alpha() {
                        reference.a
                    } else {
                        color.a
                    };
                    *color = reference.with_alpha(alpha);
                    changed = true;
                }
            }
        });
        self.config.messages = messages;
        changed
    }

    fn color_picker_inputs(
        &mut self,
        color: &mut Color,
        width: f32,
        flags: ColorEditFlags,
    ) -> bool {
        let forwarded = ColorEditFlags::TYPE_MASK
            | ColorEditFlags::HDR
            | ColorEditFlags::ALPHA_MASK
            | ColorEditFlags::NO_OPTIONS
            | ColorEditFlags::NO_TOOLTIP
            | ColorEditFlags::NO_SMALL_PREVIEW;
        let mut part_flags = (flags & forwarded) | ColorEditFlags::NO_PICKER;
        if !flags.contains(ColorEditFlags::NO_SIDE_PREVIEW) {
            part_flags |= ColorEditFlags::NO_SMALL_PREVIEW;
        }
        let shows_all = !flags.intersects(ColorEditFlags::DISPLAY_MASK);
        let mut changed = false;
        self.with_item_width(width, |ui| {
            for (name, display) in [
                ("##rgb", ColorEditFlags::DISPLAY_RGB),
                ("##hsv", ColorEditFlags::DISPLAY_HSV),
                ("##hex", ColorEditFlags::DISPLAY_HEX),
            ] {
                if shows_all || flags.contains(display) {
                    changed |= ui.color_edit_with(name, color, part_flags | display);
                }
            }
        });
        changed
    }
}

/// Saturation from left to right, value from bottom to top.
#[expect(clippy::too_many_arguments)]
fn draw_square(
    p: &mut Painter<'_>,
    rect: Rect,
    hue: f32,
    saturation: f32,
    value: f32,
    color: Color,
    alpha: f32,
    radius: f32,
) {
    let white = Color::WHITE.with_alpha(alpha);
    let full = Color::hsv(hue, 1.0, 1.0).with_alpha(alpha);
    let (clear, black) = (Color::TRANSPARENT, Color::BLACK.with_alpha(alpha));
    p.rect(rect).fill_corners([white, full, full, white]);
    p.rect(rect).fill_corners([clear, clear, black, black]);
    let border = Color::rgba(0.0, 0.0, 0.0, 0.31 * alpha);
    p.rect(rect).stroke(border, 1.0);
    // The mark stays inside, where it can always be seen.
    let at = rect.min + rect.size() * vec2(saturation, 1.0 - value);
    let at = at
        .max(rect.min + Vec2::splat(2.0))
        .min(rect.max - Vec2::splat(2.0));
    draw_mark(p, at, radius, color, alpha);
}

fn draw_mark(p: &mut Painter<'_>, at: Vec2, radius: f32, color: Color, alpha: f32) {
    p.circle(at, radius).fill(color.with_alpha(alpha));
    let grey = Color::rgb(0.5, 0.5, 0.5).with_alpha(alpha);
    p.circle(at, radius + 1.0).stroke(grey, 1.0);
    p.circle(at, radius)
        .stroke(Color::WHITE.with_alpha(alpha), 1.0);
}

fn draw_hue_bar(p: &mut Painter<'_>, rect: Rect, hue: f32, alpha: f32, snap: &dyn Fn(f32) -> f32) {
    let edge = |i: i32| snap(rect.min.y + rect.height() * i as f32 / 6.0);
    for i in 0..6 {
        let [above, below] =
            [i, i + 1].map(|i| Color::hsv(i as f32 / 6.0, 1.0, 1.0).with_alpha(alpha));
        p.rect(Rect::new([rect.min.x, edge(i)], [rect.max.x, edge(i + 1)]))
            .fill_corners([above, above, below, below]);
    }
    let border = Color::rgba(0.0, 0.0, 0.0, 0.31 * alpha);
    p.rect(rect).stroke(border, 1.0);
    let y = snap(rect.min.y + hue * rect.height());
    p.bar_arrows(rect, y, rect.width() * 0.2, alpha);
}

/// A ring for the hue, around a triangle whose corners are the full color, black and white.
struct Wheel {
    center: Vec2,
    inner: f32,
    outer: f32,
    /// The corners, before they turn with the hue.
    triangle: [Vec2; 3],
    turns: bool,
}

impl Wheel {
    fn new(center: Vec2, side: f32, turns: bool) -> Self {
        let outer = side * 0.5;
        let inner = outer - side * 0.08;
        let r = inner - (side * 0.027).floor();
        let half = 0.75_f32.sqrt();
        Self {
            center,
            inner,
            outer,
            triangle: if turns {
                [
                    vec2(r, 0.0),
                    vec2(-r * 0.5, -r * half),
                    vec2(-r * 0.5, r * half),
                ]
            } else {
                [
                    vec2(r * half, r * 0.5),
                    vec2(0.0, -r),
                    vec2(-r * half, r * 0.5),
                ]
            },
            turns,
        }
    }

    fn is_on_ring(&self, pos: Vec2) -> bool {
        let distance = (pos - self.center).length();
        distance >= self.inner - 1.0 && distance <= self.outer + 1.0
    }

    fn hue_at(&self, pos: Vec2) -> f32 {
        let offset = pos - self.center;
        (offset.y.atan2(offset.x) / TAU).rem_euclid(1.0)
    }

    fn rotation(&self, hue: f32) -> (f32, f32) {
        if self.turns {
            let (sin, cos) = (hue * TAU).sin_cos();
            (cos, sin)
        } else {
            (1.0, 0.0)
        }
    }

    /// Saturation and value at a position, if the mouse was pressed on the triangle.
    fn pick(&self, clicked: Vec2, mouse: Vec2, hue: f32) -> Option<(f32, f32)> {
        let (cos, sin) = self.rotation(hue);
        let [a, b, c] = self.triangle;
        let turned_back = |pos: Vec2| (pos - self.center).rotate(cos, -sin);
        if !triangle_contains_point(a, b, c, turned_back(clicked)) {
            return None;
        }
        let mut pos = turned_back(mouse);
        if !triangle_contains_point(a, b, c, pos) {
            pos = triangle_closest_point(a, b, c, pos);
        }
        let [full, black, _] = triangle_barycentric_coords(a, b, c, pos);
        let value = (1.0 - black).clamp(0.0001, 1.0);
        Some(((full / value).clamp(0.0001, 1.0), value))
    }

    #[expect(clippy::too_many_arguments)]
    fn draw(
        &self,
        p: &mut Painter<'_>,
        hue: f32,
        saturation: f32,
        value: f32,
        color: Color,
        alpha: f32,
        is_held: bool,
    ) {
        let thickness = self.outer - self.inner;
        let middle = (self.inner + self.outer) * 0.5;
        // Half a pixel more, so that there are no gaps.
        let overlap = 0.5 / self.outer;
        let on_ring = |angle: f32| self.center + Vec2::from_angle(angle) * self.inner;
        // Twice as many as upstream, where one can see corners at the outer edge.
        let segments = ((self.outer / 6.0) as u32).max(6);
        for i in 0..6 {
            let [from, to] = [i, i + 1].map(|i| i as f32 / 6.0);
            let (start, end) = (from * TAU - overlap, to * TAU + overlap);
            let colors = [from, to].map(|hue| Color::hsv(hue, 1.0, 1.0));
            p.with_gradient(
                (on_ring(start), colors[0]),
                (on_ring(end), colors[1]),
                |p| {
                    let mut path = p.path();
                    path.arc_to_n(self.center, middle, start, end, segments);
                    path.stroke(Color::WHITE.with_alpha(alpha), thickness);
                },
            );
        }
        let full = Color::hsv(hue, 1.0, 1.0);
        let at = self.center + Vec2::from_angle(hue * TAU) * middle;
        let part = if is_held { 0.65 } else { 0.55 };
        draw_mark(p, at, thickness * part, full, alpha);

        let (cos, sin) = self.rotation(hue);
        let corners = self
            .triangle
            .map(|corner| self.center + corner.rotate(cos, sin));
        let colors = [full, Color::BLACK, Color::WHITE].map(|color| color.with_alpha(alpha));
        let uv = p.white_uv();
        let vertices: [Vertex; 3] = std::array::from_fn(|i| Vertex {
            pos: corners[i],
            uv,
            color: colors[i].to_rgba8(),
        });
        p.mesh(&vertices, &[0, 1, 2]);
        let grey = Color::rgb(0.5, 0.5, 0.5).with_alpha(alpha);
        let [a, b, c] = corners;
        p.triangle(corners).stroke(grey, 1.5);
        let at = c.lerp(a, saturation).lerp(b, 1.0 - value);
        let radius = thickness * if is_held { FRAC_1_SQRT_2 } else { 0.55 };
        draw_mark(p, at, radius, color, alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hexadecimal_colors() {
        assert_eq!(read_hex("#4296FA"), Some(Color::hex(0x4296FA)));
        assert_eq!(
            read_hex(" 4296fa80 "),
            Some(Color::rgba8(0x42, 0x96, 0xFA, 0x80))
        );
        assert_eq!(read_hex("#48F"), Some(Color::rgb8(0x44, 0x88, 0xFF)));
        assert_eq!(read_hex("#FF"), Some(Color::rgb8(0xFF, 0, 0)));
        assert_eq!(read_hex("#"), None);
        assert_eq!(read_hex("red"), None);
        let mut text = String::new();
        write_hex(Color::rgba8(1, 2, 3, 4), true, &mut text);
        assert_eq!(text, "#01020304");
        assert_eq!(read_hex(&text), Some(Color::rgba8(1, 2, 3, 4)));
    }

    #[test]
    fn hue_survives_grey_and_black() {
        let mut state = ColorEditState {
            current: Some(Id::new("a")),
            ..ColorEditState::default()
        };
        let black = Color::hsv(0.4, 0.7, 0.0);
        state.save(0.4, 0.7, black);
        assert_eq!(state.hsv_of(black), [0.4, 0.7, 0.0]);
        // Another widget knows nothing of it.
        state.current = Some(Id::new("b"));
        assert_eq!(state.hsv_of(black), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn the_corners_of_the_triangle() {
        for turns in [true, false] {
            let wheel = Wheel::new(vec2(100.0, 100.0), 200.0, turns);
            for hue in [0.0, 0.3, 0.8] {
                let (cos, sin) = wheel.rotation(hue);
                let corner = |i: usize| wheel.center + wheel.triangle[i].rotate(cos, sin);
                let pick = |to: Vec2| wheel.pick(wheel.center, to, hue).unwrap();
                let near = |a: (f32, f32), b: (f32, f32)| {
                    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
                };
                assert!(near(pick(corner(0)), (1.0, 1.0)));
                assert!(pick(corner(1)).1 < 0.01);
                assert!(near(pick(corner(2)), (0.0, 1.0)));
            }
            let right = wheel.center + vec2(95.0, 0.0);
            assert!(wheel.is_on_ring(right) && !wheel.is_on_ring(wheel.center));
            assert_eq!(wheel.hue_at(right), 0.0);
        }
    }
}
