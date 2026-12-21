//! Ported from `DemoWindowLayout`.

use ur_gui::{Button, ChildFlags, Ui};

#[derive(Debug, Default)]
pub struct Layout {
    track: Option<u32>,
}

impl Layout {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.separator_text("Child windows");
        ui.text("Drag the lower edge:");
        ui.child("resizable")
            .size([0.0, 100.0])
            .flags(ChildFlags::BORDER | ChildFlags::RESIZE_Y)
            .show(|ui| {
                for i in 0..30 {
                    ui.text_fmt(format_args!("{i:04}: scrollable region"));
                }
            });
        ui.child("framed")
            .flags(ChildFlags::FRAME_STYLE | ChildFlags::AUTO_RESIZE_Y)
            .show(|ui| ui.text("As high as its content,\nwith the look of an input"));

        ui.separator_text("Groups");
        ui.group(|ui| {
            ui.button("AAA");
            ui.button("BBB");
        });
        ui.same_line();
        ui.group(|ui| {
            Button::new("CCC").size([60.0, 0.0]).show(ui);
            Button::new("DDD").size([60.0, 0.0]).show(ui);
        });
        ui.same_line();
        ui.text("next to the groups");

        ui.separator_text("Scrolling");
        let mut jump = None;
        for (label, line) in [("Top", 0), ("Middle", 25), ("Bottom", 49)] {
            if ui.button(label) {
                jump = Some(line);
                self.track = Some(line);
            }
            ui.same_line();
        }
        ui.text("marks a line and scrolls to it");
        let (track, width) = (self.track, (ui.available_size().x - 16.0) / 3.0);
        for (name, ratio) in [
            ("At the top", 0.0),
            ("Centered", 0.5),
            ("At the bottom", 1.0),
        ] {
            if ratio > 0.0 {
                ui.same_line();
            }
            ui.group(|ui| {
                ui.text(name);
                ui.child(name).size([width, 120.0]).border().show(|ui| {
                    for i in 0..50 {
                        if track == Some(i) {
                            let color = ur_gui::math::Color::rgb(1.0, 0.7, 0.1);
                            ui.with_color(ur_gui::style::Col::Text, color, |ui| {
                                ui.text_fmt(format_args!("Line {i}"));
                            });
                        } else {
                            ui.text_fmt(format_args!("Line {i}"));
                        }
                        if jump == Some(i) {
                            ui.scroll_here_y(ratio);
                        }
                    }
                });
            });
        }
        ui.child("horizontal")
            .size([0.0, 70.0])
            .border()
            .horizontal_scrollbar()
            .show(|ui| {
                for line in 0..3 {
                    for i in 0..15 {
                        if i > 0 {
                            ui.same_line();
                        }
                        ui.with_id((line, i), |ui| ui.small_button("scroll sideways"));
                    }
                }
            });
    }
}
