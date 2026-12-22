//! The parts of `DemoWindowWidgets*` that go beyond single widgets.

use std::ops::RangeInclusive;

use ur_gui::draw::Painter;
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::style::Col;
use ur_gui::{
    Drag, Image, ImageButton, InputText, ItemFlags, Plot, Selectable, Slider, SliderFlags,
    TextFilter, TreeNode, Ui,
};

const LINES: [&str; 7] = [
    "aaa1.c", "bbb1.c", "ccc1.c", "aaa2.cpp", "bbb2.cpp", "ccc2.cpp", "abc.h",
];

/// Someone whose properties are edited along with those of others.
#[derive(Clone, Debug)]
struct Person {
    name: &'static str,
    is_selected: bool,
    is_member: bool,
    age: i32,
    nick: String,
}

#[derive(Debug)]
pub struct More {
    filter: TextFilter,
    pressed: u32,
    people: Vec<Person>,
    slider_flags: SliderFlags,
    values: [f32; 4],
    drag: f32,
    amount: i32,
    live_text: bool,
    live_numbers: bool,
    live: (String, f32, u32),
    vertical: [[f32; 7]; 2],
    number_types: (i8, u8, i16, u16, i32, u32, i64, u64, f32, f64),
}

impl Default for More {
    fn default() -> Self {
        let person = |name, is_selected, is_member, age, nick: &str| Person {
            name,
            is_selected,
            is_member,
            age,
            nick: nick.into(),
        };
        Self {
            filter: TextFilter::default(),
            pressed: 0,
            people: vec![
                person("Ada", true, true, 36, "countess"),
                person("Grace", true, false, 85, "amazing"),
                person("Alan", false, true, 41, "prof"),
            ],
            slider_flags: SliderFlags::empty(),
            values: [0.1, 0.4, 0.6, 1.0],
            drag: 0.5,
            amount: 50,
            live_text: true,
            live_numbers: false,
            live: (String::new(), 1.0, 0),
            vertical: std::array::from_fn(|row| {
                std::array::from_fn(|i| (row * 7 + i) as f32 / 14.0)
            }),
            number_types: (
                127, 255, 32767, 65535, -1, 1, -9_000_000, 9_000_000, 0.123, 9e4,
            ),
        }
    }
}

impl More {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("Images", |ui| self.images(ui));
        ui.tree_node("Filtering a list", |ui| self.filter(ui));
        ui.tree_node("Different values at once", |ui| self.mixed(ui));
        ui.tree_node("Options of sliders and drags", |ui| self.slider_options(ui));
        ui.tree_node("Types of numbers", |ui| self.types(ui));
        ui.tree_node("While something is typed", |ui| self.live(ui));
        ui.tree_node("Vertical sliders", |ui| self.vertical_sliders(ui));
    }

    /// There is always the texture with all glyphs.
    fn images(&mut self, ui: &mut Ui) {
        ui.text_wrapped(
            "An application can show textures of its own. This is the one with the glyphs of all \
             text, point at it for a closer look.",
        );
        let (texture, [width, height]) = {
            let p: Painter<'_> = ui.draw_list();
            let page = p.atlas().page(0);
            (page.id(), page.size())
        };
        // In textures of ur-gui, coordinates count texels.
        let whole = vec2(width as f32, height as f32);
        let size = whole * (ui.available_size().x.min(300.0) / whole.x).min(1.0);
        let (background, border) = (ui.color(Col::FrameBg), ui.color(Col::Text));
        Image::new(texture, size)
            .background(background)
            .tint(border)
            .show(ui);
        let rect = ui.item().rect();
        if let Some(mouse) = ui.mouse_pos_from(rect.min).filter(|_| ui.item().hovered()) {
            let part = Vec2::splat(32.0);
            let corner = mouse * (whole.x / size.x) - part * 0.5;
            let corner = corner.max(Vec2::ZERO).min(whole - part);
            ui.tooltip(|ui| {
                Image::new(texture, part * 4.0)
                    .uv(Rect::from_min_size(corner, part))
                    .background(background)
                    .tint(border)
                    .show(ui);
                ui.text_fmt(format_args!("From {:.0}, {:.0}", corner.x, corner.y));
            });
        }
        ui.text("As buttons:");
        for i in 0..6 {
            if i > 0 {
                ui.same_line();
            }
            let part = Rect::from_min_size([i as f32 * 32.0, 32.0], [32.0, 32.0]);
            let image = Image::new(texture, [32.0, 32.0]).uv(part).tint(border);
            if ImageButton::new(&format!("part {i}"), image).show(ui) {
                self.pressed += 1;
            }
        }
        ui.text_fmt(format_args!("Pressed {} times", self.pressed));
    }

    fn filter(&mut self, ui: &mut Ui) {
        ui.text_wrapped(
            "Lines with \"abc\": abc. With one of several: abc,def. Without: -abc. Upper and lower \
             case are the same.",
        );
        self.filter.show(ui, "Filter");
        for line in LINES {
            if self.filter.passes(line) {
                ui.bullet_text(line);
            }
        }
    }

    /// Ported from "Mixed Values".
    fn mixed(&mut self, ui: &mut Ui) {
        ui.text("Whoever is selected here is changed below:");
        for person in &mut self.people {
            let label = format!(
                "{}, {}, \"{}\", {}",
                person.name,
                person.age,
                person.nick,
                if person.is_member {
                    "a member"
                } else {
                    "no member"
                }
            );
            let id = format!("{label}###{}", person.name);
            if ui.selectable(&id, person.is_selected) {
                person.is_selected = !person.is_selected;
            }
        }
        ui.separator();
        let selected = || self.people.iter().filter(|person| person.is_selected);
        let Some(first) = selected().next().cloned() else {
            ui.text_disabled("Nobody is selected.");
            return;
        };
        // A value that not all have is shown as "-", until it is changed for all of them.
        let differs = [
            selected().any(|person| person.is_member != first.is_member),
            selected().any(|person| person.age != first.age),
            selected().any(|person| person.nick != first.nick),
        ];
        let mut new = first;
        let member = ui.with_item_flags(ItemFlags::MIXED_VALUE, differs[0], |ui| {
            ui.checkbox("Member", &mut new.is_member)
        });
        let age = ui.with_item_flags(ItemFlags::MIXED_VALUE, differs[1], |ui| {
            Drag::new("Age", &mut new.age).range(0..=120).show(ui)
        });
        let nick = ui.with_item_flags(ItemFlags::MIXED_VALUE, differs[2], |ui| {
            ui.input_text("Nickname", &mut new.nick)
        });
        for person in self.people.iter_mut().filter(|person| person.is_selected) {
            if member {
                person.is_member = new.is_member;
            }
            if age {
                person.age = new.age;
            }
            if nick {
                person.nick.clone_from(&new.nick);
            }
        }
    }

    fn slider_options(&mut self, ui: &mut Ui) {
        for (name, flag) in [
            ("Limit what is typed", SliderFlags::CLAMP_ON_INPUT),
            ("Logarithmic", SliderFlags::LOGARITHMIC),
            (
                "Do not round to the format",
                SliderFlags::NO_ROUND_TO_FORMAT,
            ),
            ("No typing", SliderFlags::NO_INPUT),
            (
                "No other speed with Shift and Alt",
                SliderFlags::NO_SPEED_TWEAKS,
            ),
            ("Go around at the ends", SliderFlags::WRAP_AROUND),
            ("Colors for the components", SliderFlags::COLOR_MARKERS),
        ] {
            ui.checkbox_flags(name, &mut self.slider_flags, flag);
        }
        let flags = self.slider_flags;
        ui.text_fmt(format_args!("The value of the drags: {}", self.drag));
        Drag::new("0 to 1", &mut self.drag)
            .speed(0.005)
            .range(0.0..=1.0)
            .flags(flags)
            .show(ui);
        Drag::new("From 0", &mut self.drag)
            .speed(0.005)
            .range(0.0..)
            .flags(flags)
            .show(ui);
        Drag::new("Without limits", &mut self.drag)
            .speed(0.005)
            .flags(flags)
            .show(ui);
        // Only drags can go around.
        let flags = flags - SliderFlags::WRAP_AROUND;
        Slider::new("Slider", &mut self.values, 0.0..=1.0)
            .flags(flags)
            .show(ui);
        Slider::new("Percent", &mut self.amount, 0..=100)
            .format("%d%%")
            .flags(flags)
            .show(ui);
    }

    fn types(&mut self, ui: &mut Ui) {
        fn row<T: ur_gui::Scalar>(
            ui: &mut Ui,
            name: &str,
            value: &mut T,
            range: RangeInclusive<T>,
        ) {
            ui.with_id(name, |ui| {
                let width = ui.item_width() / 2.0 - 4.0;
                ui.with_item_width(width, |ui| {
                    ui.drag("##drag", value);
                    ui.same_line();
                    ui.slider(name, value, range);
                });
            });
        }
        let (a, b, c, d, e, f, g, h, i, j) = &mut self.number_types;
        row(ui, "i8", a, i8::MIN..=i8::MAX);
        row(ui, "u8", b, 0..=u8::MAX);
        row(ui, "i16", c, i16::MIN..=i16::MAX);
        row(ui, "u16", d, 0..=u16::MAX);
        row(ui, "i32", e, -1000..=1000);
        row(ui, "u32", f, 0..=1000);
        row(ui, "i64", g, i64::MIN..=i64::MAX);
        row(ui, "u64", h, 0..=u64::MAX);
        row(ui, "f32", i, -1.0..=1.0);
        row(ui, "f64", j, -1e5..=1e5);
    }

    fn live(&mut self, ui: &mut Ui) {
        ui.text_wrapped(
            "Text changes with each key, and numbers when the user is done with them, since half a \
             number is of no use. Both can be changed.",
        );
        ui.checkbox("Text with each key", &mut self.live_text);
        ui.checkbox("Numbers with each key", &mut self.live_numbers);
        let (text, number, changes) = &mut self.live;
        let mut changed = false;
        ui.with_item_flags(ItemFlags::NO_LIVE_EDIT, !self.live_text, |ui| {
            changed |= InputText::new("Text", text).show(ui).changed;
        });
        ui.with_item_flags(ItemFlags::LIVE_EDIT_NUMBERS, self.live_numbers, |ui| {
            changed |= ui.input_number("Number", number);
        });
        *changes += u32::from(changed);
        ui.text_fmt(format_args!(
            "{text:?} and {number}, after {changes} changes"
        ));
    }

    fn vertical_sliders(&mut self, ui: &mut Ui) {
        for (row, values) in self.vertical.iter_mut().enumerate() {
            for (i, value) in values.iter_mut().enumerate() {
                if i > 0 {
                    ui.same_line();
                }
                ui.with_id((row, i), |ui| {
                    let hue = i as f32 / 7.0;
                    ui.with_color(Col::FrameBg, Color::hsv(hue, 0.5, 0.3), |ui| {
                        Slider::new("##v", value, 0.0..=1.0)
                            .vertical([24.0, 80.0])
                            .format("")
                            .show(ui);
                    });
                    ui.item_tooltip(&format!("{value:.2}"));
                });
            }
        }
        Plot::histogram("##all", &self.vertical[0]).show(ui);
        TreeNode::new("Selected ones").show(ui, |ui| {
            for (i, value) in self.vertical[1].iter_mut().enumerate() {
                let label = format!("Slider {i}");
                if Selectable::new(&label).selected(*value > 0.5).show(ui) {
                    *value = 1.0 - *value;
                }
            }
        });
    }
}
