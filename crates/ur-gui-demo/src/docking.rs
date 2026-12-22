//! Ported from `ShowExampleAppDockSpace` and `ShowExampleAppDocuments`.

use ur_gui::id::Id;
use ur_gui::input::{Key, Modifiers};
use ur_gui::math::{Color, Dir};
use ur_gui::{
    DockFlags, DockLayout, InputText, MenuItem, PopupFlags, Slider, Ui, WindowClass, WindowFlags,
};

#[derive(Debug)]
pub struct Docking {
    pub show_space: bool,
    /// Behind all windows, instead of in one of its own.
    pub fills_screen: bool,
    flags: DockFlags,
    resets: bool,
    objects: Vec<Object>,
    chosen: usize,
    output: Vec<&'static str>,
    command: String,

    pub show_documents: bool,
    documents: Vec<Document>,
    /// The document that is about to be closed without having been saved.
    closing: Option<usize>,
    gathers: bool,
}

#[derive(Debug)]
struct Object {
    name: &'static str,
    color: Color,
    size: f32,
}

#[derive(Debug)]
struct Document {
    name: &'static str,
    color: Color,
    is_open: bool,
    is_unsaved: bool,
}

impl Default for Docking {
    fn default() -> Self {
        let object = |name, color, size| Object { name, color, size };
        let document = |name, color, is_open| Document {
            name,
            color,
            is_open,
            is_unsaved: false,
        };
        let green = Color::rgb(0.4, 0.8, 0.4);
        let purple = Color::rgb(0.8, 0.5, 1.0);
        let orange = Color::rgb(1.0, 0.8, 0.5);
        let red = Color::rgb(1.0, 0.3, 0.4);
        Self {
            show_space: false,
            fills_screen: false,
            flags: DockFlags::empty(),
            resets: false,
            objects: vec![
                object("Sun", orange, 40.0),
                object("Earth", green, 12.0),
                object("Mars", red, 8.0),
            ],
            chosen: 0,
            output: vec!["Hello"],
            command: String::new(),
            show_documents: false,
            documents: vec![
                document("Lettuce", green, true),
                document("Eggplant", purple, true),
                document("Carrot", orange, true),
                document("Tomato", red, false),
                document("A rather long title", Color::WHITE, false),
            ],
            closing: None,
            gathers: false,
        }
    }
}

fn layout(dock: &mut DockLayout<'_>) {
    let right = dock.split(Dir::Right, 0.3);
    let below = dock.split_area(right, Dir::Down, 0.5);
    let bottom = dock.split(Dir::Down, 0.3);
    dock.add(right, "Objects");
    dock.add(below, "Properties");
    dock.add(bottom, "Output");
    dock.add(bottom, "Notes");
    dock.add(dock.center(), "Scene");
}

impl Docking {
    /// Has to come before all other windows, since those can be docked here.
    pub fn show(&mut self, ui: &mut Ui) {
        if self.show_space {
            self.space(ui);
            self.tools(ui);
        }
        if self.show_documents {
            self.documents(ui);
        }
    }

    fn space(&mut self, ui: &mut Ui) {
        let resets = std::mem::take(&mut self.resets);
        if self.fills_screen {
            ui.main_dock_space()
                .flags(self.flags)
                .default_layout(layout)
                .reset(resets)
                .show();
            return;
        }
        let mut open = true;
        ui.window("Dock space")
            .default_pos([60.0, 60.0])
            .default_size([640.0, 480.0])
            .open(&mut open)
            // It would be confusing if other windows could be docked with it and in it.
            .dockable(false)
            .menu_bar()
            .show(|ui| {
                ui.menu_bar(|ui| self.options(ui));
                ui.dock_space("space")
                    .flags(self.flags - DockFlags::PASS_THROUGH_CENTER)
                    .default_layout(layout)
                    .reset(resets)
                    .show();
            });
        self.show_space = open;
    }

    fn options(&mut self, ui: &mut Ui) {
        ui.menu("Options").show(|ui| {
            ui.menu_item_toggle("Fill the screen", &mut self.fills_screen);
            for (label, flag) in [
                ("See through the center", DockFlags::PASS_THROUGH_CENTER),
                ("Keep the center empty", DockFlags::NO_DOCKING_OVER_CENTER),
                ("No splitting", DockFlags::NO_SPLIT),
                ("No resizing", DockFlags::NO_RESIZE),
                ("No undocking", DockFlags::NO_UNDOCKING),
                ("Hide single tabs", DockFlags::AUTO_HIDE_TAB_BAR),
                ("No menu button", DockFlags::NO_MENU_BUTTON),
                ("No close button", DockFlags::NO_CLOSE_BUTTON),
            ] {
                let mut is_on = self.flags.contains(flag);
                if ui.menu_item_toggle(label, &mut is_on) {
                    self.flags.set(flag, is_on);
                }
            }
            ui.separator();
            self.resets |= ui.menu_item("Reset the layout");
            if self.fills_screen && ui.menu_item("Close") {
                self.show_space = false;
            }
        });
        ui.menu("Help").show(|ui| {
            for line in [
                "Drag a window by its title bar or its tab to dock it, or to pull it out.",
                "Drag the button at the left, or the space next to the tabs, to do that with all \
                 of a group.",
                "Hold Shift to move a window without docking it.",
            ] {
                ui.bullet_text(line);
            }
        });
    }

    /// The windows that the layout is about.
    fn tools(&mut self, ui: &mut Ui) {
        ui.window("Scene").default_size([300.0, 200.0]).show(|ui| {
            if self.fills_screen {
                // There is no window around it that could have them.
                ui.popup("options").show(|ui| self.options(ui));
                if ui.button("Options") {
                    ui.open_popup("options");
                }
            }
            let start = ui.cursor_pos();
            let size = ui.available_size().max([50.0, 50.0].into());
            ui.dummy(size);
            let center = start + size * 0.5;
            let mut x = center.x - size.x * 0.25;
            let mut p = ui.draw_list();
            for object in &self.objects {
                p.circle([x, center.y], object.size).fill(object.color);
                x += object.size + size.x * 0.15;
            }
        });
        ui.window("Objects")
            .default_size([200.0, 200.0])
            .show(|ui| {
                for (i, object) in self.objects.iter().enumerate() {
                    if ui.selectable(object.name, i == self.chosen) {
                        self.chosen = i;
                        self.output.push(object.name);
                    }
                }
            });
        ui.window("Properties")
            .default_size([250.0, 200.0])
            .show(|ui| {
                if let Some(object) = self.objects.get_mut(self.chosen) {
                    ui.text(object.name);
                    ui.color_edit("Color", &mut object.color);
                    Slider::new("Size", &mut object.size, 2.0..=60.0).show(ui);
                }
            });
        ui.window("Output").default_size([300.0, 150.0]).show(|ui| {
            if ui.button("Clear") {
                self.output.clear();
            }
            ui.child("lines").show(|ui| {
                for line in &self.output {
                    ui.text(line);
                }
            });
        });
        ui.window("Notes").default_size([300.0, 150.0]).show(|ui| {
            InputText::new("##notes", &mut self.command)
                .multiline([-1.0, -1.0])
                .show(ui);
        });
    }

    fn documents(&mut self, ui: &mut Ui) {
        let mut open = true;
        // They only go with each other.
        let class = WindowClass::new("document").exclusive();
        let place = ui.id("documents");
        ui.window("Documents")
            .default_pos([120.0, 100.0])
            .default_size([500.0, 400.0])
            .open(&mut open)
            .menu_bar()
            .show(|ui| {
                ui.menu_bar(|ui| {
                    ui.menu("File").show(|ui| {
                        let has_closed = self.documents.iter().any(|document| !document.is_open);
                        ui.disabled(!has_closed, |ui| {
                            ui.menu("Open").show(|ui| {
                                for document in &mut self.documents {
                                    if !document.is_open && ui.menu_item(document.name) {
                                        document.is_open = true;
                                    }
                                }
                            });
                        });
                        if ui.menu_item("Close all") {
                            for document in &mut self.documents {
                                // Those with changes have to be asked about one by one.
                                document.is_open &= document.is_unsaved;
                            }
                        }
                    });
                });
                for (i, document) in self.documents.iter_mut().enumerate() {
                    if i > 0 {
                        ui.same_line();
                    }
                    let was_open = document.is_open;
                    ui.checkbox(document.name, &mut document.is_open);
                    if was_open && !document.is_open {
                        document.is_unsaved = false;
                        // Without this, its tab would be there for a frame longer.
                        ui.close_tab(document.name);
                    }
                }
                self.gathers = ui.button("Gather all");
                ui.dock_space("space").id(place).class(class).show();
                self.confirm(ui);
            });

        for i in 0..self.documents.len() {
            let document = &mut self.documents[i];
            if !document.is_open {
                continue;
            }
            let mut is_open = true;
            let mut window = ui
                .window(document.name)
                .class(class)
                .default_size([300.0, 200.0])
                .default_dock(place)
                .open(&mut is_open);
            if self.gathers {
                window = window.dock(place);
            }
            if document.is_unsaved {
                window = window.flags(WindowFlags::UNSAVED_DOCUMENT);
            }
            window.show(|ui| document.content(ui));
            if !is_open {
                if document.is_unsaved {
                    self.closing = Some(i);
                } else {
                    document.is_open = false;
                }
            }
        }
        self.show_documents = open;
    }

    /// Asks about changes that would be lost.
    fn confirm(&mut self, ui: &mut Ui) {
        let Some(document) = self.closing.map(|i| &mut self.documents[i]) else {
            return;
        };
        ui.open_popup_with("Save?", PopupFlags::NO_REOPEN);
        let mut is_done = false;
        ui.modal("Save?").auto_resize().show(|ui| {
            ui.text("There are changes in:");
            ui.bullet_text(document.name);
            // Nothing is really saved here, so both do the same.
            for label in ["Save", "Don't save"] {
                if ui.button(label) {
                    document.is_unsaved = false;
                    document.is_open = false;
                    is_done = true;
                }
                ui.same_line();
            }
            is_done |= ui.button("Cancel");
            ui.set_default_focus();
            if is_done {
                ui.close_popup();
            }
        });
        if is_done || !ui.is_popup_open("Save?") {
            self.closing = None;
        }
    }
}

impl Document {
    fn content(&mut self, ui: &mut Ui) {
        ui.with_id(Id::new(self.name), |ui| {
            ui.text_fmt(format_args!("This is \"{}\".", self.name));
            ui.with_color(ur_gui::style::Col::Text, self.color, |ui| {
                ui.text_wrapped(
                    "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod \
                     tempor incididunt ut labore et dolore magna aliqua.",
                );
            });
            let save = Modifiers::COMMAND + Key::S;
            if ui.button("Change something") {
                self.is_unsaved = true;
            }
            ui.same_line();
            if ui.button("Save") || ui.shortcut(save) {
                self.is_unsaved = false;
            }
            ui.color_edit("Color", &mut self.color);
        });
        ui.window_context_menu(|ui| {
            if MenuItem::new("Save").show(ui) {
                self.is_unsaved = false;
            }
        });
    }
}
