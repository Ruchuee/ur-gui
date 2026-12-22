//! Lists, trees and tabs. Ported from `DemoWindowWidgets*`.

use ur_gui::style::TreeLines;
use ur_gui::{
    ComboHeight, MultiSelectFlags, Selectable, SelectableFlags, Selection, SelectionStorage,
    TabBarFlags, TabFlags, TextFilter, TreeNode, TreeNodeFlags, Ui, WindowFlags,
};

const FRUITS: [&str; 14] = [
    "Apple",
    "Apricot",
    "Banana",
    "Blackberry",
    "Blueberry",
    "Cherry",
    "Grape",
    "Kiwi",
    "Lemon",
    "Mango",
    "Orange",
    "Peach",
    "Pear",
    "Plum",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quality {
    Low,
    Medium,
    High,
}

impl Quality {
    const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    fn name(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

/// An item that is dragged to another place in its list.
struct Moved(usize);

#[derive(Debug)]
pub struct Lists {
    quality: Quality,
    fruit: usize,
    filter: TextFilter,
    toggles: [bool; 5],
    grid: [bool; 16],
    lines: TreeLines,
    selected_node: usize,
    documents: Vec<Document>,
    next_document: usize,
    asked_to_close: Option<usize>,
    selection: Selection,
    checked: Vec<bool>,
    icons: Selection,
    order: Vec<&'static str>,
    header_visible: bool,
}

#[derive(Debug)]
struct Document {
    name: String,
    open: bool,
    changed: bool,
}

impl Document {
    fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            open: true,
            changed: false,
        }
    }
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            quality: Quality::Medium,
            fruit: 3,
            filter: TextFilter::default(),
            toggles: [false, true, false, false, true],
            grid: std::array::from_fn(|i| i % 5 == 0),
            lines: TreeLines::Full,
            selected_node: 2,
            documents: ["Lettuce", "Eggplant", "Carrot"].map(Document::new).into(),
            next_document: 1,
            asked_to_close: None,
            selection: Selection::new(),
            checked: vec![false; 12],
            icons: Selection::new(),
            order: vec!["First", "Second", "Third", "Fourth", "Fifth"],
            header_visible: true,
        }
    }
}

impl Lists {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("Combo boxes", |ui| self.combos(ui));
        ui.tree_node("List boxes", |ui| self.list_boxes(ui));
        ui.tree_node("Selectables", |ui| self.selectables(ui));
        ui.tree_node("Trees", |ui| self.trees(ui));
        ui.tree_node("Tabs", |ui| self.tabs(ui));
        ui.tree_node("Selecting several items", |ui| self.multi_select(ui));
        ui.tree_node("Drag and drop", |ui| self.drag_and_drop(ui));
        let lines = TreeNode::new("A million lines").flags(TreeNodeFlags::NO_CAPTURE);
        lines.show(ui, |ui| {
            ui.child("lines").size([0.0, 140.0]).border().show(|ui| {
                let mut clipper = ui.clipper(1_000_000);
                while let Some(range) = clipper.step(ui) {
                    for i in range {
                        ui.text_fmt(format_args!("Line {i}"));
                    }
                }
            });
        });
        let mut visible = self.header_visible;
        TreeNode::header("A header that can be closed")
            .closable(&mut visible)
            .show(ui, |ui| ui.text("Its content"));
        self.header_visible = visible;
    }

    fn combos(&mut self, ui: &mut Ui) {
        let quality = self.quality;
        ui.combo("Quality", quality.name()).show(|ui| {
            for option in Quality::ALL {
                ui.selectable_value(option.name(), &mut self.quality, option);
            }
        });
        ui.combo_index("Fruit", &mut self.fruit, &FRUITS);
        ui.combo("With a filter", FRUITS[self.fruit])
            .height(ComboHeight::Large)
            .show(|ui| {
                if ui.is_window_appearing() {
                    ui.focus_next_item();
                    self.filter.set("");
                }
                self.filter.show_with_hint(ui, "##filter", "Search");
                for (i, fruit) in FRUITS.iter().enumerate() {
                    if self.filter.passes(fruit) && ui.selectable(fruit, i == self.fruit) {
                        self.fruit = i;
                    }
                }
            });
    }

    fn list_boxes(&mut self, ui: &mut Ui) {
        ui.list_box_index("Fruit", &mut self.fruit, &FRUITS, 5);
    }

    fn selectables(&mut self, ui: &mut Ui) {
        for (i, selected) in self.toggles.iter_mut().enumerate() {
            let label = format!("Object {i}");
            if ui.selectable(&label, *selected) {
                *selected = !*selected;
            }
        }
        for (i, selected) in self.grid.iter_mut().enumerate() {
            if i % 8 > 0 {
                ui.same_line();
            }
            ui.with_id(i, |ui| {
                let tile = Selectable::new("Sun").selected(*selected);
                if tile.size([32.0, 32.0]).show(ui) {
                    *selected = !*selected;
                }
            });
        }
    }

    fn trees(&mut self, ui: &mut Ui) {
        ui.radio_value("No lines", &mut self.lines, TreeLines::None);
        ui.same_line();
        ui.radio_value("All the way", &mut self.lines, TreeLines::Full);
        ui.same_line();
        ui.radio_value("To the nodes", &mut self.lines, TreeLines::ToNodes);
        let lines = self.lines;
        TreeNode::new("Root")
            .default_open(true)
            .lines(lines)
            .show(ui, |ui| {
                for i in 0..5 {
                    let label = format!("Node {i}");
                    let mut node = TreeNode::new(&label)
                        .lines(lines)
                        .selected(self.selected_node == i)
                        .flags(
                            TreeNodeFlags::OPEN_ON_ARROW
                                | TreeNodeFlags::OPEN_ON_DOUBLE_CLICK
                                | TreeNodeFlags::SPAN_AVAILABLE_WIDTH,
                        );
                    if i >= 3 {
                        node = node.leaf();
                    }
                    node.show(ui, |ui| {
                        if i < 3 {
                            ui.text("Some text");
                            TreeNode::new("Another node")
                                .lines(lines)
                                .show(ui, |ui| ui.small_button("A button"));
                        }
                    });
                    let item = ui.item();
                    if item.clicked(ur_gui::input::MouseButton::Left) && !item.toggled_open() {
                        self.selected_node = i;
                    }
                }
            });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let flags = TabBarFlags::REORDERABLE
            | TabBarFlags::AUTO_SELECT_NEW_TABS
            | TabBarFlags::LIST_BUTTON
            | TabBarFlags::SELECTED_OVERLINE;
        ui.tab_bar("documents").flags(flags).show(|ui| {
            for (i, document) in self.documents.iter_mut().enumerate() {
                let was_open = document.open;
                ui.tab(&document.name)
                    .open(&mut document.open)
                    .unsaved(document.changed)
                    .show(|ui| {
                        ui.text_fmt(format_args!("This is the {} tab.", document.name));
                        ui.checkbox("Changed", &mut document.changed);
                    });
                if was_open && !document.open && document.changed {
                    document.open = true;
                    self.asked_to_close = Some(i);
                }
            }
            if ui.tab_button_with("+", TabFlags::TRAILING) {
                let name = format!("New {}", self.next_document);
                self.documents.push(Document::new(&name));
                self.next_document += 1;
            }
        });
        let mut asks = self.asked_to_close.is_some();
        let answer = ui
            .modal("Close without saving?")
            .open(&mut asks)
            .auto_resize()
            .show(|ui| {
                ui.text("The changes would be lost.");
                let closes = ui.button("Close");
                ui.same_line();
                let stays = ui.button("Keep");
                ui.set_default_focus();
                if closes || stays {
                    ui.close_popup();
                }
                closes
            });
        if let Some(i) = self.asked_to_close
            && !asks
        {
            if answer == Some(true) {
                self.documents[i].open = false;
            }
            self.asked_to_close = None;
        }
        self.documents.retain(|document| document.open);
    }

    fn multi_select(&mut self, ui: &mut Ui) {
        ui.text_wrapped(
            "Click with Ctrl or Shift, drag a box, use the arrow keys, press Ctrl+A or type the \
             beginning of a name.",
        );
        ui.text_fmt(format_args!("{} selected", self.selection.len()));
        ui.child("fruits").size([0.0, 130.0]).border().show(|ui| {
            ui.multi_select(FRUITS.len())
                .flags(
                    MultiSelectFlags::BOX_SELECT_1D
                        | MultiSelectFlags::CLEAR_ON_ESCAPE
                        | MultiSelectFlags::CLEAR_ON_CLICK_VOID,
                )
                .show(&mut self.selection, |ui, selection| {
                    let found = ui.typing_select(FRUITS.len(), |i| FRUITS[i]);
                    for (i, fruit) in FRUITS.iter().enumerate() {
                        Selectable::new(fruit)
                            .selected(selection.contains(i))
                            .selection_index(i)
                            .flags(SelectableFlags::ALLOW_DOUBLE_CLICK)
                            .show(ui);
                        if found == Some(i) {
                            ui.focus_last_item();
                        }
                    }
                });
        });
        ui.text("A grid:");
        ui.child("icons").size([0.0, 120.0]).border().show(|ui| {
            ui.multi_select(24)
                .flags(
                    MultiSelectFlags::BOX_SELECT_2D
                        | MultiSelectFlags::CLEAR_ON_CLICK_VOID
                        | MultiSelectFlags::NAV_WRAP_X,
                )
                .show(&mut self.icons, |ui, icons| {
                    for i in 0..24 {
                        if i % 8 > 0 {
                            ui.same_line();
                        }
                        let label = format!("{i:02}");
                        Selectable::new(&label)
                            .selected(icons.contains(i))
                            .selection_index(i)
                            .size([26.0, 26.0])
                            .show(ui);
                    }
                });
        });
        ui.text("Checkboxes that can be dragged over:");
        ui.multi_select(self.checked.len())
            .flags(
                MultiSelectFlags::TOGGLE
                    | MultiSelectFlags::NO_AUTO_SELECT
                    | MultiSelectFlags::NO_AUTO_CLEAR
                    | MultiSelectFlags::SCOPE_RECT,
            )
            .show(&mut self.checked, |ui, checked| {
                for i in 0..12 {
                    if i % 4 > 0 {
                        ui.same_line();
                    }
                    let label = format!("Option {i:02}");
                    let mut value = SelectionStorage::contains(checked, i);
                    ui.with_selection_index(i, |ui| ui.checkbox(&label, &mut value));
                }
            });
    }

    fn drag_and_drop(&mut self, ui: &mut Ui) {
        ui.text("Drag these to another place:");
        for i in 0..self.order.len() {
            let name = self.order[i];
            ui.selectable(name, false);
            ui.drag_source(|ui| {
                ui.text(name);
                Moved(i)
            });
            if let Some(Moved(from)) = ui.drop_target() {
                let moved = self.order.remove(from);
                self.order.insert(i, moved);
            }
        }
        ui.child("target")
            .size([0.0, 40.0])
            .border()
            .window_flags(WindowFlags::NO_SCROLLBAR)
            .show(|ui| match ui.drag_payload::<Moved>() {
                Some(Moved(i)) => {
                    let name = self.order[*i];
                    ui.text_fmt(format_args!("\"{name}\" is being dragged."));
                }
                None => ui.text("Nothing is being dragged."),
            });
    }
}
