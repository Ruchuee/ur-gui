//! A window for changing the style. Ported from `ShowStyleEditor`.

use std::fmt::Write;

use ur_gui::math::{Color, Vec2};
use ur_gui::style::{Col, Style, TreeLines};
use ur_gui::text::Weight;
use ur_gui::{ColorEdit, ColorEditFlags, Drag, Slider, TextFilter, Ui};

type Float = (&'static str, fn(&mut Style) -> &mut f32, f32);
type Pair = (&'static str, fn(&mut Style) -> &mut Vec2, f32);
type Switch = (&'static str, fn(&mut Style) -> &mut bool);

/// The name of a field, a way to get to it, and how large it can be.
macro_rules! fields {
    ($($name:ident: $max:expr),* $(,)?) => {
        &[$((stringify!($name), |style| &mut style.$name, $max)),*]
    };
}

macro_rules! switches {
    ($($name:ident),* $(,)?) => {
        &[$((stringify!($name), |style| &mut style.$name)),*]
    };
}

const SPACING: &[Pair] = fields![
    window_padding: 20.0,
    frame_padding: 20.0,
    item_spacing: 20.0,
    item_inner_spacing: 20.0,
    cell_padding: 20.0,
    touch_extra_padding: 10.0,
    separator_text_padding: 40.0,
    display_window_padding: 30.0,
    display_safe_area_padding: 30.0,
];
const ALIGNMENT: &[Pair] = fields![
    window_title_align: 1.0,
    button_text_align: 1.0,
    selectable_text_align: 1.0,
    separator_text_align: 1.0,
    table_angled_headers_text_align: 1.0,
];
const SIZES: &[Float] = fields![
    indent_spacing: 30.0,
    scrollbar_size: 20.0,
    scrollbar_padding: 10.0,
    grab_min_size: 20.0,
    toggle_size: 1.5,
    radio_mark_size: 1.0,
    color_marker_size: 8.0,
    input_text_cursor_size: 4.0,
    docking_separator_size: 12.0,
    log_slider_deadzone: 12.0,
];
const ROUNDING: &[Float] = fields![
    window_rounding: 12.0,
    child_rounding: 12.0,
    popup_rounding: 12.0,
    frame_rounding: 12.0,
    scrollbar_rounding: 12.0,
    grab_rounding: 12.0,
    tab_rounding: 12.0,
    menu_item_rounding: 12.0,
    selectable_rounding: 12.0,
    image_rounding: 12.0,
    tree_lines_rounding: 12.0,
    drag_drop_target_rounding: 12.0,
];
const BORDERS: &[Float] = fields![
    window_border_size: 2.0,
    child_border_size: 2.0,
    popup_border_size: 2.0,
    frame_border_size: 2.0,
    image_border_size: 2.0,
    tab_border_size: 2.0,
    tab_bar_border_size: 2.0,
    tab_bar_overline_size: 3.0,
    separator_size: 10.0,
    separator_text_border_size: 10.0,
    tree_lines_size: 2.0,
    drag_drop_target_border_size: 10.0,
];
const TIMES: &[Float] = fields![
    hover_duration: 1.0,
    toggle_duration: 1.0,
    open_duration: 1.0,
    popup_duration: 1.0,
    hover_stationary_delay: 1.0,
    hover_delay_short: 1.0,
    hover_delay_normal: 2.0,
];
const DRAWING: &[Float] = fields![
    alpha: 1.0,
    disabled_alpha: 1.0,
    mouse_cursor_scale: 4.0,
    curve_tessellation_max_error: 10.0,
    circle_tessellation_max_error: 5.0,
];
const SWITCHES: &[Switch] = switches![
    slider_filled,
    tab_underline,
    docking_node_has_close_button,
    anti_aliased_lines,
    anti_aliased_line_ends,
    anti_aliased_fill,
];

/// Lets the user change every part of a [`Style`], and copy the result as code. An application can
/// use it, too:
///
/// ```
/// # let mut ctx = ur_gui::Context::new();
/// let mut style = ctx.style().clone();
/// let mut editor = ur_gui_demo::StyleEditor::new(&style);
/// ctx.frame(|ui| {
///     ui.window("Style").show(|ui| editor.show(ui, &mut style));
/// });
/// *ctx.style_mut() = style;
/// ```
#[derive(Clone, Debug)]
pub struct StyleEditor {
    /// To go back to, and to compare with.
    saved: Style,
    filter: TextFilter,
    only_changes: bool,
}

impl StyleEditor {
    /// `saved` is what [`show`](Self::show) can go back to, until the user saves another one.
    pub fn new(saved: &Style) -> Self {
        Self {
            saved: saved.clone(),
            filter: TextFilter::default(),
            only_changes: true,
        }
    }

    /// Shows it in the current window.
    pub fn show(&mut self, ui: &mut Ui, style: &mut Style) {
        if ui.button("Save") {
            self.saved = style.clone();
        }
        ui.item_tooltip("Remembers the style until the application ends.");
        ui.same_line();
        if ui.button("Go back") {
            *style = self.saved.clone();
        }
        ui.same_line();
        if ui.button("Copy as code") {
            ui.set_clipboard_text(&self.code(style));
        }
        ui.same_line();
        ui.checkbox("Only changes", &mut self.only_changes);
        ui.item_tooltip("The code has only what differs from what was saved.");
        ui.separator();
        ui.tab_bar("parts").show(|ui| {
            ui.tab("Colors").show(|ui| self.colors(ui, style));
            ui.tab("Sizes").show(|ui| {
                ui.child("sizes").show(|ui| self.sizes(ui, style));
            });
            ui.tab("Text").show(|ui| self.text(ui, style));
            ui.tab("Drawing").show(|ui| self.drawing(ui, style));
        });
    }

    fn colors(&mut self, ui: &mut Ui, style: &mut Style) {
        ui.with_item_width(ui.font_size() * 12.0, |ui| {
            self.filter.show_with_hint(ui, "##filter", "Search");
        });
        ui.same_line();
        ui.text_disabled("The ? lets a color blink where it is used.");
        ui.child("colors").border().show(|ui| {
            ui.with_item_width(ui.font_size() * -13.0, |ui| {
                for &col in Col::ALL {
                    let name = format!("{col:?}");
                    if !self.filter.passes(&name) {
                        continue;
                    }
                    ui.with_id(&name, |ui| {
                        if ui.button("?") {
                            ui.flash_color(col);
                        }
                        ui.same_line();
                        ColorEdit::new("##color", &mut style.colors[col])
                            .flags(ColorEditFlags::ALPHA_BAR)
                            .show(ui);
                        if style.colors[col] != self.saved.colors[col] {
                            ui.same_line();
                            if ui.button("Go back") {
                                style.colors[col] = self.saved.colors[col];
                            }
                        }
                        ui.same_line();
                        ui.text(&name);
                    });
                }
            });
        });
    }

    fn sizes(&mut self, ui: &mut Ui, style: &mut Style) {
        ui.separator_text("Rounding");
        self.floats(ui, style, ROUNDING);
        ui.separator_text("Borders and lines");
        self.floats(ui, style, BORDERS);
        ui.separator_text("Space");
        self.pairs(ui, style, SPACING, "%.0f");
        ui.separator_text("Size");
        self.floats(ui, style, SIZES);
        ui.separator_text("Alignment, from 0 to 1");
        self.pairs(ui, style, ALIGNMENT, "%.2f");
        ui.separator_text("Trees");
        for (name, lines) in [
            ("No lines", TreeLines::None),
            ("All the way", TreeLines::Full),
            ("To the nodes", TreeLines::ToNodes),
        ] {
            ui.radio_value(name, &mut style.tree_lines, lines);
            ui.same_line();
        }
        ui.new_line();
    }

    fn text(&mut self, ui: &mut Ui, style: &mut Style) {
        Drag::new("Font size", &mut style.font_size_base)
            .speed(0.2)
            .range(5.0..=60.0)
            .format("%.1f")
            .show(ui);
        ui.item_tooltip("The size of the em square, as in CSS, in logical pixels.");
        Drag::new("Scale", &mut style.font_scale)
            .speed(0.01)
            .range(0.5..=3.0)
            .show(ui);
        let mut weight = style.window_title_weight.map_or(0, Weight::get);
        if Slider::new("Weight of titles", &mut weight, 0..=900).show(ui) {
            style.window_title_weight = (weight >= 100).then(|| Weight::from(weight));
        }
        ui.item_tooltip("400 is normal and 700 is bold. 0 is that of the rest.");
        ui.separator_text("How it looks");
        for size in [10.0, 12.0, 14.0, 18.0, 24.0, 36.0] {
            ui.with_font_size(size, |ui| {
                ui.text_fmt(format_args!(
                    "{size}: The quick brown fox jumps over the lazy dog"
                ));
            });
        }
    }

    fn drawing(&mut self, ui: &mut Ui, style: &mut Style) {
        ui.separator_text("Times, in seconds");
        self.floats(ui, style, TIMES);
        ui.separator_text("Drawing");
        self.floats(ui, style, DRAWING);
        ui.separator_text("Shadows");
        for (name, shadow) in [
            ("Windows", &mut style.window_shadow),
            ("Popups", &mut style.popup_shadow),
        ] {
            ui.with_id(name, |ui| {
                ColorEdit::new(name, &mut shadow.color)
                    .flags(ColorEditFlags::ALPHA_BAR)
                    .show(ui);
                ui.slider("Blur", &mut shadow.blur, 0.0..=60.0);
                let mut offset = [shadow.offset.x, shadow.offset.y];
                if ui.slider("Offset", &mut offset, -30.0..=30.0) {
                    shadow.offset = offset.into();
                }
                ui.slider("Spread", &mut shadow.spread, -20.0..=20.0);
            });
        }
        ui.separator_text("Options");
        for (name, get) in SWITCHES {
            ui.checkbox(&title(name), get(style));
        }
    }

    fn floats(&mut self, ui: &mut Ui, style: &mut Style, fields: &[Float]) {
        for (name, get, max) in fields {
            let format = if *max > 5.0 { "%.0f" } else { "%.2f" };
            Slider::new(&title(name), get(style), 0.0..=*max)
                .format(format)
                .show(ui);
        }
    }

    fn pairs(&mut self, ui: &mut Ui, style: &mut Style, fields: &[Pair], format: &str) {
        for (name, get, max) in fields {
            let value = get(style);
            let mut both = [value.x, value.y];
            let title = title(name);
            let slider = Slider::new(&title, &mut both, 0.0..=*max);
            if slider.format(format).show(ui) {
                *value = both.into();
            }
        }
    }

    /// Rust code that makes the style.
    fn code(&self, style: &Style) -> String {
        let mut code = String::from("let mut style = ctx.style_mut();\n");
        let (mut new, mut old) = (style.clone(), self.saved.clone());
        let all = !self.only_changes;
        // Writing to a string does not fail.
        for (name, get, _) in [ROUNDING, BORDERS, SIZES, TIMES, DRAWING].concat() {
            let value = *get(&mut new);
            if all || value != *get(&mut old) {
                let _ = writeln!(code, "style.{name} = {value:?};");
            }
        }
        for (name, get, _) in [SPACING, ALIGNMENT].concat() {
            let value = *get(&mut new);
            if all || value != *get(&mut old) {
                let _ = writeln!(code, "style.{name} = vec2({:?}, {:?});", value.x, value.y);
            }
        }
        for (name, get) in SWITCHES {
            let value = *get(&mut new);
            if all || value != *get(&mut old) {
                let _ = writeln!(code, "style.{name} = {value};");
            }
        }
        for &col in Col::ALL {
            let value = style.colors[col];
            if all || value != self.saved.colors[col] {
                let _ = writeln!(code, "style.colors[Col::{col:?}] = {};", color(value));
            }
        }
        code
    }
}

/// `window_padding` as "Window padding".
fn title(name: &str) -> String {
    let mut title = name.replace('_', " ");
    if let Some(first) = title.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    title
}

fn color(color: Color) -> String {
    let Color { r, g, b, a } = color;
    format!("Color::rgba({r:.3}, {g:.3}, {b:.3}, {a:.3})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_has_what_was_changed() {
        let mut style = Style::dark();
        let mut editor = StyleEditor::new(&style);
        style.window_rounding = 7.5;
        style.item_spacing = Vec2::new(1.0, 2.0);
        style.colors[Col::Text] = Color::rgb(1.0, 0.0, 0.5);
        assert_eq!(
            editor.code(&style),
            "let mut style = ctx.style_mut();\n\
             style.window_rounding = 7.5;\n\
             style.item_spacing = vec2(1.0, 2.0);\n\
             style.colors[Col::Text] = Color::rgba(1.000, 0.000, 0.500, 1.000);\n"
        );
        editor.only_changes = false;
        assert!(editor.code(&style).lines().count() > Col::COUNT + 50);
    }
}
