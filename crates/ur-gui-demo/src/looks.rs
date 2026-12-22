//! What Dear ImGui does not have: shadows, gradients and animated values.

use ur_gui::draw::{Gradient, Shadow};
use ur_gui::math::{Color, Rect, vec2};
use ur_gui::style::Col;
use ur_gui::{ColorEdit, ColorEditFlags, Easing, Slider, Transition, Ui};

const EASINGS: [(&str, Easing); 3] = [
    ("Linear", Easing::Linear),
    ("Out", Easing::Out),
    ("In and out", Easing::InOut),
];

#[derive(Debug)]
pub struct Looks {
    shadow: Shadow,
    rounding: f32,
    colors: [Color; 3],
    middle: f32,
    is_radial: bool,
    duration: f32,
    at_end: bool,
}

impl Default for Looks {
    fn default() -> Self {
        Self {
            shadow: Shadow::new(Color::BLACK.with_alpha(0.6), 24.0).offset([0.0, 8.0]),
            rounding: 8.0,
            colors: [
                Color::hex(0x6D5AE6),
                Color::hex(0xE0567A),
                Color::hex(0xFFB454),
            ],
            middle: 0.5,
            is_radial: false,
            duration: 0.4,
            at_end: false,
        }
    }
}

impl Looks {
    pub fn show(&mut self, ui: &mut Ui) {
        self.shadow(ui);
        self.gradient(ui);
        self.animation(ui);
    }

    fn shadow(&mut self, ui: &mut Ui) {
        ui.separator_text("Shadow");
        let area = vec2(ui.available_size().x, 120.0);
        let pos = ui.cursor_pos();
        ui.dummy(area);
        let center = pos + area * 0.5;
        let card = Rect::new(center - vec2(60.0, 30.0), center + vec2(60.0, 30.0));
        let color = ui.color(Col::PopupBg);
        let mut p = ui.draw_list();
        let mut card = p.rect(card).rounding(self.rounding);
        card.shadow(self.shadow);
        card.fill(color);
        ui.slider("Blur", &mut self.shadow.blur, 0.0..=60.0);
        ui.slider("Spread", &mut self.shadow.spread, -10.0..=20.0);
        let mut offset = [self.shadow.offset.x, self.shadow.offset.y];
        if ui.slider("Offset", &mut offset, -20.0..=20.0) {
            self.shadow.offset = offset.into();
        }
        ui.slider("Rounding", &mut self.rounding, 0.0..=30.0);
        ui.color_edit("Color", &mut self.shadow.color);
    }

    fn gradient(&mut self, ui: &mut Ui) {
        ui.separator_text("Gradient");
        let size = vec2(ui.available_size().x, 60.0);
        let rect = Rect::from_min_size(ui.cursor_pos(), size);
        ui.dummy(size);
        let [start, middle, end] = self.colors;
        let stops = [(0.0, start), (self.middle, middle), (1.0, end)];
        let gradient = if self.is_radial {
            Gradient::radial(rect.center(), size.x * 0.5, &stops)
        } else {
            Gradient::linear(rect.min, rect.max, &stops)
        };
        let font_size = ui.font_size();
        let mut p = ui.draw_list();
        p.rect(rect).rounding(8.0).fill(gradient);
        let title = p.text(rect.min, "Text, too").size(font_size * 2.0);
        let title_size = title.measure();
        let below = vec2(rect.min.x, rect.max.y + 8.0);
        p.text(below, "Text, too")
            .size(font_size * 2.0)
            .fill(gradient);
        ui.dummy(title_size + vec2(0.0, 8.0));
        for (i, color) in self.colors.iter_mut().enumerate() {
            ui.with_id(i, |ui| {
                ColorEdit::new("Color", color)
                    .flags(ColorEditFlags::NO_INPUTS | ColorEditFlags::NO_LABEL)
                    .show(ui);
            });
            ui.same_line();
        }
        ui.checkbox("Radial", &mut self.is_radial);
        ui.slider("Middle", &mut self.middle, 0.0..=1.0);
    }

    fn animation(&mut self, ui: &mut Ui) {
        ui.separator_text("Animation");
        if ui.button("Go") {
            self.at_end = !self.at_end;
        }
        ui.same_line();
        Slider::new("Seconds", &mut self.duration, 0.0..=2.0)
            .format("%.1f")
            .show(ui);
        let end = ui.available_size().x - 90.0;
        for (name, easing) in EASINGS {
            let id = ui.id(name);
            let transition = Transition::new(self.duration, easing);
            let at = ui.animate_bool(id, self.at_end, transition);
            let height = ui.font_size();
            let pos = ui.cursor_pos() + vec2(80.0 + at * end, height * 0.5);
            let color = ui.color(Col::CheckboxSelectedBg);
            ui.text(name);
            ui.draw_list()
                .circle(pos + vec2(height * 0.5, 2.0), height * 0.5)
                .fill(color);
        }
    }
}
