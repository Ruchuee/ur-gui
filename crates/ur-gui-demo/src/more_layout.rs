//! More of `DemoWindowLayout`.

use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::style::Col;
use ur_gui::{Button, ItemFlags, Plot, Selectable, SelectableFlags, TreeNode, Ui};

#[derive(Debug)]
pub struct MoreLayout {
    value: f32,
    size: [f32; 2],
    offset: Vec2,
    allows_overlap: bool,
    checked: [bool; 3],
}

impl Default for MoreLayout {
    fn default() -> Self {
        Self {
            value: 0.123,
            size: [100.0, 100.0],
            offset: vec2(30.0, 30.0),
            allows_overlap: true,
            checked: [false; 3],
        }
    }
}

impl MoreLayout {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("Widths", |ui| self.widths(ui));
        ui.tree_node("Side by side", |ui| self.side_by_side(ui));
        ui.tree_node("Groups as one item", groups);
        ui.tree_node("Lines of text and widgets", |ui| self.baselines(ui));
        ui.tree_node("Cutting off text", |ui| self.clipping(ui));
        ui.tree_node("Items on top of others", |ui| self.overlap(ui));
    }

    fn widths(&mut self, ui: &mut Ui) {
        let available = ui.available_size().x;
        for (name, width) in [
            ("100 pixels", 100.0),
            ("Up to 100 from the right edge", -100.0),
            ("Half of the space", available * 0.5),
            (
                "Leaving as much as this label needs",
                -ui.font_size() * 17.0,
            ),
            ("All of it", -1.0),
        ] {
            ui.text(name);
            ui.with_item_width(width, |ui| {
                ui.with_id(name, |ui| ui.drag("##value", &mut self.value))
            });
        }
    }

    fn side_by_side(&mut self, ui: &mut Ui) {
        ui.text("Text");
        ui.same_line();
        ui.text_colored(Color::rgb(1.0, 1.0, 0.0), "next to text");
        ui.text("With more space");
        ui.same_line_with_spacing(20.0);
        ui.text("in between");
        ui.text("From a position");
        ui.same_line_at(150.0);
        ui.button("At 150");
        ui.same_line_at(250.0);
        ui.button("At 250");
        ui.with_item_width(60.0, |ui| {
            for (i, checked) in self.checked.iter_mut().enumerate() {
                if i > 0 {
                    ui.same_line();
                }
                ui.checkbox(["One", "Two", "Three"][i], checked);
            }
        });
        ui.text("Some space:");
        ui.same_line();
        ui.dummy([80.0, 20.0]);
        ui.same_line();
        ui.button("After it");

        // As many in a line as there is room for.
        ui.text("Going on in the next line:");
        let size = vec2(48.0, 32.0);
        let right = ui.cursor_pos().x + ui.available_size().x;
        for i in 0..20 {
            ui.with_id(i, |ui| Button::new("Box").size(size).show(ui));
            let next = ui.item().rect().max.x + ui.style().item_spacing.x + size.x;
            if i + 1 < 20 && next < right {
                ui.same_line();
            }
        }
    }

    fn baselines(&mut self, ui: &mut Ui) {
        ui.text("Lines with a widget are higher:");
        ui.text("Text");
        ui.same_line();
        ui.button("Button");
        ui.same_line();
        ui.text("is on one line with it.");
        ui.text("If text comes first, it has to be told:");
        ui.align_text_to_frame();
        ui.text("Text");
        ui.same_line();
        ui.button("Button##2");
        ui.text("A small button needs nothing:");
        ui.same_line();
        ui.small_button("Small");
        ui.text("Other sizes:");
        ui.button("High\nbutton");
        ui.same_line();
        ui.text("Text next to it");
        ui.same_line();
        TreeNode::new("A node").show(ui, |ui| ui.text("Its content"));
    }

    fn clipping(&mut self, ui: &mut Ui) {
        ui.drag("Size", &mut self.size);
        ui.text_wrapped("Drag these. The first cuts off all that is drawn, the second only text.");
        let size = Vec2::from(self.size).max(vec2(10.0, 10.0));
        let text = "Line 1 of a text\nLine 2 of a text\nLine 3 of a text";
        for i in 0..2 {
            if i > 0 {
                ui.same_line();
            }
            ui.with_id(i, |ui| ui.invisible_button("##canvas", size));
            if ui.item().active() {
                self.offset += ui.input().mouse_delta();
            }
            let rect = ui.item().rect();
            let at = rect.min + self.offset;
            let mut p = ui.draw_list();
            p.rect(rect).fill(Color::rgb(0.35, 0.35, 0.45));
            if i == 0 {
                p.with_clip_rect(rect, |p| p.text(at, text).fill(Color::WHITE));
            } else {
                // Without a draw call of its own.
                p.text(at, text).clip_rect(rect).fill(Color::WHITE);
            }
        }
    }

    fn overlap(&mut self, ui: &mut Ui) {
        ui.checkbox("Allow it", &mut self.allows_overlap);
        ui.text_wrapped(
            "An item gets the mouse although there is another one on top of it, unless it allows \
             that one to take it.",
        );
        let start = ui.cursor_pos();
        let size = vec2(80.0, 80.0);
        let flags = ItemFlags::ALLOW_OVERLAP;
        for i in 0..3 {
            ui.set_cursor_pos(start + vec2(50.0, 25.0) * i as f32);
            ui.with_item_flags(flags, self.allows_overlap, |ui| {
                Button::new(&format!("Button {i}")).size(size).show(ui)
            });
        }
        ui.set_cursor_pos(start + vec2(0.0, 145.0));
        let mut row = SelectableFlags::empty();
        row.set(SelectableFlags::ALLOW_OVERLAP, self.allows_overlap);
        Selectable::new("A selectable").flags(row).show(ui);
        ui.same_line();
        ui.small_button("with a button on top");
    }
}

fn groups(ui: &mut Ui) {
    let values = [0.5, 0.2, 0.8, 0.6, 0.25];
    ui.group(|ui| {
        ui.group(|ui| {
            for name in ["AAA", "BBB", "CCC"] {
                ui.button(name);
                ui.same_line();
            }
            ui.group(|ui| {
                ui.button("DDD");
                ui.button("EEE");
            });
        });
        ui.item_tooltip("All of the group");
        // As wide as that.
        let size = ui.item().rect().size();
        Plot::histogram("##values", &values)
            .range(0.0..=1.0)
            .size(size)
            .show(ui);
        let half = (size.x - ui.style().item_spacing.x) * 0.5;
        Button::new("Action").size([half, size.y]).show(ui);
        ui.same_line();
        Button::new("Reaction").size([half, size.y]).show(ui);
    });
    let size = ui.item().rect().size();
    let rect = Rect::from_min_size(ui.item().rect().min, size).expand(vec2(3.0, 3.0));
    let color = ui.color(Col::Border);
    ui.draw_list().rect(rect).stroke(color, 1.0);
    ui.same_line_with_spacing(12.0);
    Button::new("As high as\nthe group")
        .size([100.0, size.y])
        .show(ui);
}
