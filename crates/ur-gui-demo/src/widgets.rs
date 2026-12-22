//! Ported from `DemoWindowWidgets*`.

use ur_gui::math::{Color, Dir};
use ur_gui::style::{Col, StyleVar};
use ur_gui::{Button, ItemFlags, ProgressBar, Ui};

const LANGUAGES: [&str; 5] = [
    "السلام عليكم",
    "שלום עולם",
    "नमस्ते दुनिया",
    "สวัสดีชาวโลก",
    "日本語の文字",
];

#[derive(Debug, Default)]
pub struct Widgets {
    clicks: u32,
    checked: bool,
    switched: bool,
    choice: u32,
    counter: i32,
    flags: u32,
    animated: bool,
    disabled: bool,
}

impl Widgets {
    pub fn show(&mut self, ui: &mut Ui) {
        self.basic(ui);
        self.text(ui);
        self.states(ui);
    }

    fn basic(&mut self, ui: &mut Ui) {
        ui.separator_text("Basic");
        ui.checkbox("Disable all of this", &mut self.disabled);
        ui.disabled(self.disabled, |ui| {
            if ui.button("Button") {
                self.clicks += 1;
            }
            if self.clicks % 2 == 1 {
                ui.same_line();
                ui.text("Thanks for clicking me!");
            }
            ui.checkbox("Checkbox", &mut self.checked);
            ui.same_line();
            ui.switch("Switch", &mut self.switched);
            for (i, name) in ["Radio a", "Radio b", "Radio c"].into_iter().enumerate() {
                if i > 0 {
                    ui.same_line();
                }
                ui.radio_value(name, &mut self.choice, i as u32);
            }

            // Several buttons in their own colors.
            for i in 0..7 {
                if i > 0 {
                    ui.same_line();
                }
                let hue = i as f32 / 7.0;
                ui.with_id(i, |ui| {
                    ui.with_color(Col::Button, Color::hsv(hue, 0.6, 0.6), |ui| {
                        ui.with_color(Col::ButtonHovered, Color::hsv(hue, 0.7, 0.7), |ui| {
                            ui.with_color(Col::ButtonActive, Color::hsv(hue, 0.8, 0.8), |ui| {
                                ui.button("Click")
                            })
                        })
                    })
                });
            }

            ui.align_text_to_frame();
            ui.text("Hold to repeat:");
            ui.with_item_flags(ItemFlags::BUTTON_REPEAT, true, |ui| {
                ui.same_line();
                if ui.arrow_button("less", Dir::Left) {
                    self.counter -= 1;
                }
                ui.same_line();
                if ui.arrow_button("more", Dir::Right) {
                    self.counter += 1;
                }
            });
            ui.same_line();
            ui.text_fmt(format_args!("{}", self.counter));

            // Some, all or none of the bits.
            ui.checkbox_flags("All", &mut self.flags, 0b111);
            for (name, bit) in [("First", 0b001), ("Second", 0b010), ("Third", 0b100)] {
                ui.same_line();
                ui.checkbox_flags(name, &mut self.flags, bit);
            }
        });

        ui.checkbox(
            "Animate, which keeps the application awake",
            &mut self.animated,
        );
        ui.progress_bar(0.65);
        if self.animated {
            ProgressBar::indeterminate().size([-1.0, 0.0]).show(ui);
        }
    }

    fn text(&mut self, ui: &mut Ui) {
        ui.separator_text("Text");
        ui.text_colored(Color::rgb(1.0, 0.4, 0.8), "Pink");
        ui.same_line();
        ui.text_disabled("Disabled");
        ui.same_line();
        ui.text_link_url("Link", "https://github.com/ocornut/imgui");
        ui.bullet_text("Bullet point 1");
        ui.indent(|ui| ui.bullet_text("Bullet point 2\non two lines"));
        ui.bullet();
        ui.small_button("Button after a bullet");
        ui.text_wrapped(
            "This text wraps at the right edge of the window. Words that are longer than a line \
             are cut: Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichenhalterung.",
        );
        ui.label_text("Label", "Value");
        ui.text("Sizes on one");
        for size in [10.0, 18.0, 26.0] {
            ui.same_line();
            ui.with_font_size(size, |ui| ui.text("baseline"));
        }
        ui.text("Normal,");
        ui.same_line();
        ui.with_bold(|ui| ui.text("bold,"));
        ui.same_line();
        ui.with_italic(|ui| ui.text("italic"));
        ui.same_line();
        ui.with_bold(|ui| ui.with_italic(|ui| ui.text("and both")));

        ui.text("Emoji 😀 👍🏽 👩‍🚀 🇩🇪 ❤️ are part of the text.");

        // From fonts of the system, if there are any for them.
        ui.separator_text("Languages");
        for (i, text) in LANGUAGES.into_iter().enumerate() {
            if i % 3 > 0 {
                ui.same_line();
            }
            ui.button(text);
        }
        ui.text_wrapped(
            "Text can mix them: שלום is Hebrew, السلام عليكم is Arabic, and both are read from \
             right to left.",
        );
    }

    fn states(&mut self, ui: &mut Ui) {
        ui.separator_text("Item state");
        ui.with_style(StyleVar::FrameRounding(8.0), |ui| {
            Button::new("Watch me").size([-1.0, 40.0]).show(ui)
        });
        let item = ui.item();
        let size = item.rect().size();
        ui.text_fmt(format_args!(
            "hovered {}, active {}, focused {}\n{} x {} pixels",
            u8::from(item.hovered()),
            u8::from(item.active()),
            u8::from(item.focused()),
            size.x,
            size.y,
        ));
    }
}
