//! Popups, modal windows, tooltips and menus. Ported from `DemoWindowPopups` and
//! `ShowExampleMenuFile`.

use ur_gui::input::{Key, Modifiers, MouseButton};
use ur_gui::{ColorEditFlags, HoveredFlags, MenuItem, Popup, Ui};

const FISH: [&str; 5] = ["Bream", "Haddock", "Mackerel", "Pollock", "Tilefish"];

#[derive(Debug)]
pub struct Popups {
    fish: Option<usize>,
    toggles: [bool; 5],
    value: f32,
    name: String,
    do_not_ask: bool,
    color: ur_gui::math::Color,
    choice: usize,
    grid: bool,
    pub quits: bool,
}

impl Default for Popups {
    fn default() -> Self {
        Self {
            fish: None,
            toggles: [true, false, false, false, false],
            value: 0.5,
            name: "Label 1".into(),
            do_not_ask: false,
            color: ur_gui::math::Color::rgba(0.4, 0.7, 0.0, 0.5),
            choice: 0,
            grid: true,
            quits: false,
        }
    }
}

impl Popups {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("Popups", |ui| self.popups(ui));
        ui.tree_node("Context menus", |ui| self.context_menus(ui));
        ui.tree_node("Modal windows", |ui| self.modals(ui));
        ui.tree_node("Tooltips", |ui| tooltips(ui, self.value));
    }

    fn popups(&mut self, ui: &mut Ui) {
        if ui.button("Select...") {
            ui.open_popup("fish");
        }
        ui.same_line();
        ui.text(self.fish.map_or("<None>", |i| FISH[i]));
        ui.popup("fish").show(|ui| {
            ui.separator_text("Aquarium");
            for (i, name) in FISH.iter().enumerate() {
                if ui.selectable(name, self.fish == Some(i)) {
                    self.fish = Some(i);
                }
            }
        });

        if ui.button("Toggle...") {
            ui.open_popup("toggles");
        }
        ui.popup("toggles").show(|ui| {
            for (name, on) in FISH.iter().zip(&mut self.toggles) {
                ui.menu_item_toggle(name, on);
            }
            ui.menu("Submenu").show(|ui| ui.menu_item("Click me"));
            ui.separator();
            ui.text("Tooltip here");
            ui.item_tooltip("I am a tooltip over a popup");
            if ui.button("Another popup") {
                ui.open_popup("another");
            }
            ui.popup("another").show(|ui| {
                for (name, on) in FISH.iter().zip(&mut self.toggles) {
                    ui.menu_item_toggle(name, on);
                }
            });
        });
    }

    fn context_menus(&mut self, ui: &mut Ui) {
        ui.text_fmt(format_args!("Value = {:.3}, right-click me", self.value));
        let menu: Popup<'_, '_> = ui.popup("value");
        menu.open_on_item_click(MouseButton::Right).show(|ui| {
            if ui.selectable("Set to zero", false) {
                self.value = 0.0;
            }
            if ui.selectable("Set to pi", false) {
                self.value = std::f32::consts::PI;
            }
            ui.with_item_width(-1.0, |ui| ui.drag("##value", &mut self.value));
        });

        let label = format!("Button: {}###button", self.name);
        ui.button(&label);
        ui.item_context_menu(|ui| {
            ui.text("Edit name:");
            ui.input_text("##edit", &mut self.name);
            if ui.button("Close") {
                ui.close_popup();
            }
        });
        ui.same_line();
        ui.text("(right-click here)");
    }

    fn modals(&mut self, ui: &mut Ui) {
        if ui.button("Delete...") {
            ui.open_popup("Delete?");
        }
        ui.modal("Delete?").auto_resize().show(|ui| {
            ui.text("All those beautiful files will be deleted.\nThis cannot be undone.");
            ui.separator();
            ui.checkbox("Do not ask me next time", &mut self.do_not_ask);
            if ui.button("OK") {
                ui.close_popup();
            }
            ui.same_line();
            if ui.button("Cancel") {
                ui.close_popup();
            }
            ui.set_default_focus();
        });

        ui.same_line();
        if ui.button("Stacked...") {
            ui.open_popup("First");
        }
        ui.modal("First").auto_resize().menu_bar().show(|ui| {
            ui.menu_bar(|ui| {
                ui.menu("File").show(|ui| ui.menu_item("Some entry"));
            });
            ui.text("One modal window can open another.");
            ui.combo_index("Fish", &mut self.choice, &FISH);
            ui.color_edit("Color", &mut self.color);
            if ui.button("Another one...") {
                ui.open_popup("Second");
            }
            let mut open = ui.is_popup_open("Second");
            ui.modal("Second").open(&mut open).auto_resize().show(|ui| {
                ui.text("Hello from the second!");
                if ui.button("Close") {
                    ui.close_popup();
                }
            });
            ui.same_line();
            if ui.button("Close") {
                ui.close_popup();
            }
        });
    }

    /// The menu of a window or of the whole application.
    pub fn file_menu(&mut self, ui: &mut Ui) {
        ui.menu("File").show(|ui| {
            ui.menu_item("New");
            MenuItem::new("Open")
                .shortcut(Modifiers::COMMAND + Key::O)
                .show(ui);
            ui.menu("Open recent").show(|ui| {
                for name in FISH {
                    ui.menu_item(name);
                }
                ui.menu("More").show(|ui| {
                    ui.menu_item("Hello");
                    ui.menu("More still").show(|ui| ui.menu_item("The end"));
                });
            });
            MenuItem::new("Save")
                .shortcut(Modifiers::COMMAND + Key::S)
                .show(ui);
            ui.separator();
            ui.menu("Options").show(|ui| {
                ui.menu_item_toggle("Grid", &mut self.grid);
                ui.slider("Value", &mut self.value, 0.0..=1.0);
                ui.combo_index("Fish", &mut self.choice, &FISH);
                ur_gui::ColorEdit::new("Color", &mut self.color)
                    .flags(ColorEditFlags::NO_INPUTS)
                    .show(ui);
            });
            ui.menu("Not available").enabled(false).show(|_| {});
            ui.separator();
            let quit = MenuItem::new("Quit").shortcut(Modifiers::COMMAND + Key::Q);
            self.quits |= quit.show(ui);
        });
        ui.menu("Edit").show(|ui| {
            for (name, key) in [("Undo", Key::Z), ("Redo", Key::Y)] {
                MenuItem::new(name)
                    .shortcut(Modifiers::COMMAND + key)
                    .enabled(name == "Undo")
                    .show(ui);
            }
        });
    }
}

fn tooltips(ui: &mut Ui, value: f32) {
    ui.button("Text");
    ui.item_tooltip("A tooltip");
    ui.same_line();
    ui.button("More");
    ui.item_tooltip_with(|ui| {
        ui.text("Anything can be in here:");
        ui.progress_bar(value);
    });
    ui.same_line();
    ui.button("At once");
    if ui.item_hovered(HoveredFlags::FOR_TOOLTIP | HoveredFlags::DELAY_NONE) {
        ui.tooltip(|ui| ui.text("Without waiting"));
    }
    ui.same_line();
    ui.disabled(true, |ui| ui.button("Disabled"));
    ui.item_tooltip("Even this one can be explained");
}
