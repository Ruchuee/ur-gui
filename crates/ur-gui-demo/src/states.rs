//! What can be asked about items and windows. Ported from the parts "Querying Item Status" and
//! "Querying Window Status" of `DemoWindowWidgets*`.

use ur_gui::input::MouseButton;
use ur_gui::{FocusedFlags, HoveredFlags, TreeNode, Ui};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    Text,
    #[default]
    Button,
    RepeatingButton,
    Checkbox,
    Slider,
    TextInput,
    MultiLineInput,
    ColorEdit,
    Selectable,
    Tree,
    Combo,
    ListBox,
}

const KINDS: [(&str, Kind); 12] = [
    ("Text", Kind::Text),
    ("Button", Kind::Button),
    ("Button that repeats", Kind::RepeatingButton),
    ("Checkbox", Kind::Checkbox),
    ("Slider for three", Kind::Slider),
    ("Text input", Kind::TextInput),
    ("Text input with several lines", Kind::MultiLineInput),
    ("Color", Kind::ColorEdit),
    ("Selectable", Kind::Selectable),
    ("Tree node", Kind::Tree),
    ("Combo box", Kind::Combo),
    ("List box", Kind::ListBox),
];

const DRINKS: [&str; 4] = ["Espresso", "Latte", "Cappuccino", "Mocha"];

#[derive(Debug, Default)]
pub struct States {
    kind: Kind,
    disabled: bool,
    checked: bool,
    values: [f32; 3],
    text: String,
    color: [f32; 4],
    drink: usize,
    is_child: bool,
    /// How often something happened that is only true for one frame.
    activated: u32,
    deactivated: u32,
    deactivated_after_edit: u32,
}

/// As a list of what is true and what is not.
fn list(ui: &mut Ui, states: &[(&str, bool)]) {
    for (name, value) in states {
        if *value {
            ui.bullet_text(name);
        } else {
            ui.text_disabled(&format!("   {name}"));
        }
    }
}

impl States {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("State of an item", |ui| self.item(ui));
        ui.tree_node("State of a window", |ui| self.window(ui));
        ui.tree_node("Clicks after some time", |ui| {
            ui.text_wrapped(
                "A single click counts after it is clear that it is not the first of a double \
                 click.",
            );
            ui.button("Click once or twice");
            let count = ui.delayed_click_count(MouseButton::Left);
            if count > 0 {
                self.activated = count;
            }
            ui.same_line();
            ui.text_fmt(format_args!("{} times", self.activated));
        });
    }

    fn item(&mut self, ui: &mut Ui) {
        let name = KINDS.iter().find(|(_, kind)| *kind == self.kind);
        ui.combo("Kind", name.map_or("", |(name, _)| name))
            .show(|ui| {
                for (name, kind) in KINDS {
                    ui.selectable_value(name, &mut self.kind, kind);
                }
            });
        ui.checkbox("Disabled", &mut self.disabled);
        ui.separator();
        let result = ui.disabled(self.disabled, |ui| self.shown(ui));
        let item = ui.item();
        self.activated += u32::from(item.activated());
        self.deactivated += u32::from(item.deactivated());
        self.deactivated_after_edit += u32::from(item.deactivated_after_edit());
        let blocked = HoveredFlags::WHEN_BLOCKED_BY_POPUP;
        let states = [
            ("Returned true", result),
            ("Focused", item.focused()),
            ("Hovered", item.hovered()),
            (
                "Hovered, after a moment",
                ui.item_hovered(HoveredFlags::DELAY_NORMAL),
            ),
            ("Hovered, even behind a popup", ui.item_hovered(blocked)),
            (
                "Hovered, even while another one is used",
                ui.item_hovered(HoveredFlags::WHEN_BLOCKED_BY_ACTIVE_ITEM),
            ),
            (
                "Hovered, even if disabled",
                ui.item_hovered(HoveredFlags::WHEN_DISABLED),
            ),
            ("In use", item.active()),
            ("Edited", item.edited()),
            ("Clicked", item.clicked(MouseButton::Left)),
            ("Visible", item.visible()),
            ("Opened or closed", item.toggled_open()),
        ];
        list(ui, &states);
        ui.text_fmt(format_args!(
            "Started to be used {} times, stopped {} times, {} of these after a change",
            self.activated, self.deactivated, self.deactivated_after_edit
        ));
        let rect = item.rect();
        ui.text_fmt(format_args!("{} x {}", rect.width(), rect.height()));
    }

    fn shown(&mut self, ui: &mut Ui) -> bool {
        match self.kind {
            Kind::Text => {
                ui.text("Some text");
                false
            }
            Kind::Button => ui.button("A button"),
            Kind::RepeatingButton => {
                let repeat = ur_gui::ItemFlags::BUTTON_REPEAT;
                ui.with_item_flags(repeat, true, |ui| ui.button("Hold me"))
            }
            Kind::Checkbox => ui.checkbox("A checkbox", &mut self.checked),
            Kind::Slider => ui.slider("Three", &mut self.values, 0.0..=1.0),
            Kind::TextInput => ui.input_text("Text", &mut self.text),
            Kind::MultiLineInput => ui.input_text_multiline("Lines", &mut self.text, [0.0, 60.0]),
            Kind::ColorEdit => ui.color_edit("Color", &mut self.color),
            Kind::Selectable => ui.selectable("A selectable", false),
            Kind::Tree => TreeNode::new("A node").show(ui, |_| {}).is_some(),
            Kind::Combo => ui.combo_index("Drink", &mut self.drink, &DRINKS),
            Kind::ListBox => ui.list_box_index("Drink", &mut self.drink, &DRINKS, 3),
        }
    }

    fn window(&mut self, ui: &mut Ui) {
        ui.checkbox("In a child window of its own", &mut self.is_child);
        if self.is_child {
            ui.child("outer")
                .size([0.0, 340.0])
                .border()
                .show(window_state);
        } else {
            window_state(ui);
        }
    }
}

fn window_state(ui: &mut Ui) {
    let focused = [
        ("Focused", FocusedFlags::empty()),
        ("... or one of its children", FocusedFlags::CHILD_WINDOWS),
        ("... or the one around it", FocusedFlags::ROOT_WINDOW),
        ("... or any window", FocusedFlags::ANY_WINDOW),
    ];
    let hovered = [
        ("Hovered", HoveredFlags::empty()),
        ("... or one of its children", HoveredFlags::CHILD_WINDOWS),
        ("... or the one around it", HoveredFlags::ROOT_WINDOW),
        ("... or any window", HoveredFlags::ANY_WINDOW),
        (
            "... even behind a popup",
            HoveredFlags::WHEN_BLOCKED_BY_POPUP,
        ),
        (
            "... even while an item is used",
            HoveredFlags::WHEN_BLOCKED_BY_ACTIVE_ITEM,
        ),
        ("... after the mouse has rested", HoveredFlags::STATIONARY),
    ];
    let focused = focused.map(|(name, flags)| (name, ui.window_focused(flags)));
    let hovered = hovered.map(|(name, flags)| (name, ui.window_hovered(flags)));
    list(ui, &focused);
    list(ui, &hovered);
    ui.child("inner")
        .size([0.0, 50.0])
        .border()
        .show(|ui| ui.text("Another child window"));
}
