//! Lists that do more. Ported from the parts "Selectables", "Selection State & Multi-Select" and "Drag
//! and Drop" of `DemoWindowWidgets*`.

use ur_gui::input::Key;
use ur_gui::math::vec2;
use ur_gui::style::StyleVar;
use ur_gui::{
    MultiSelectFlags, Selectable, SelectableFlags, Selection, TableFlags, TreeNode, TreeNodeFlags,
    Ui,
};

const VEGETABLES: [&str; 12] = [
    "Artichoke",
    "Bell pepper",
    "Broccoli",
    "Cabbage",
    "Carrot",
    "Celery",
    "Eggplant",
    "Garlic",
    "Leek",
    "Onion",
    "Potato",
    "Spinach",
];

/// What is dragged from one of the squares to another.
struct Square(usize);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DropMode {
    #[default]
    Copy,
    Move,
    Swap,
}

#[derive(Debug)]
pub struct MoreLists {
    selected: [bool; 10],
    aligned: [bool; 9],
    many: Selection,
    items: Vec<String>,
    item_selection: Selection,
    next_item: usize,
    /// By their place in [`VEGETABLES`]: on the left and on the right.
    sides: [Vec<usize>; 2],
    side_selection: [Selection; 2],
    rows: Selection,
    nodes: Selection,
    drop_mode: DropMode,
    squares: [&'static str; 9],
}

impl Default for MoreLists {
    fn default() -> Self {
        Self {
            selected: [false; 10],
            aligned: std::array::from_fn(|i| i % 2 == 0),
            many: Selection::new(),
            items: (0..12).map(|i| format!("Object {i:02}")).collect(),
            item_selection: Selection::new(),
            next_item: 12,
            sides: [(0..VEGETABLES.len()).collect(), Vec::new()],
            side_selection: Default::default(),
            rows: Selection::new(),
            nodes: Selection::new(),
            drop_mode: DropMode::default(),
            squares: [
                "Bobby", "Beatrice", "Betty", "Brianna", "Barry", "Bernard", "Bibi", "Blaine",
                "Bryn",
            ],
        }
    }
}

impl MoreLists {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("More about selectables", |ui| self.selectables(ui));
        ui.tree_node("Selecting several of 10,000", |ui| self.many(ui));
        ui.tree_node("Selecting several to delete them", |ui| self.deletion(ui));
        ui.tree_node("From one list to another", |ui| self.two_lists(ui));
        ui.tree_node("Selecting rows of a table", |ui| self.table(ui));
        ui.tree_node("Selecting nodes of a tree", |ui| self.tree(ui));
        ui.tree_node("Dragging between squares", |ui| self.squares(ui));
    }

    fn selectables(&mut self, ui: &mut Ui) {
        ui.text("With something else in the same line:");
        for (i, selected) in self.selected.iter_mut().take(3).enumerate() {
            Selectable::new(&format!("main{i}.c"))
                .selected(*selected)
                .flags(SelectableFlags::ALLOW_OVERLAP)
                .show(ui);
            ui.same_line();
            ui.with_id(i, |ui| {
                if ui.small_button("Select") {
                    *selected = !*selected;
                }
            });
        }
        ui.text("In the cells of a table, and over all of a row:");
        ui.table("cells", 3)
            .flags(TableFlags::BORDERS | TableFlags::NO_SAVED_SETTINGS)
            .show(|ui| {
                for (i, selected) in self.selected.iter_mut().enumerate() {
                    ui.next_column();
                    let whole = i == 9;
                    let label = if whole { "The whole row" } else { "Item" };
                    let flags = if whole {
                        SelectableFlags::SPAN_ALL_COLUMNS
                    } else {
                        SelectableFlags::empty()
                    };
                    ui.with_id(i, |ui| {
                        let cell = Selectable::new(label).selected(*selected);
                        if cell.flags(flags).show(ui) {
                            *selected = !*selected;
                        }
                    });
                }
            });
        ui.text("Where the text is:");
        for (i, selected) in self.aligned.iter_mut().enumerate() {
            let align = vec2((i % 3) as f32 / 2.0, (i / 3) as f32 / 2.0);
            if i % 3 > 0 {
                ui.same_line();
            }
            ui.with_style(StyleVar::SelectableTextAlign(align), |ui| {
                let label = format!("({:.1}, {:.1})", align.x, align.y);
                if Selectable::new(&label)
                    .selected(*selected)
                    .size([70.0, 50.0])
                    .show(ui)
                {
                    *selected = !*selected;
                }
            });
        }
    }

    /// Only what can be seen is submitted. The selection still works for all of it.
    fn many(&mut self, ui: &mut Ui) {
        const COUNT: usize = 10_000;
        ui.text_fmt(format_args!("{} of {COUNT} selected", self.many.len()));
        ui.child("many").size([0.0, 160.0]).border().show(|ui| {
            ui.multi_select(COUNT)
                .flags(MultiSelectFlags::CLEAR_ON_ESCAPE | MultiSelectFlags::BOX_SELECT_1D)
                .show(&mut self.many, |ui, selection| {
                    let mut clipper = ui.clipper(COUNT);
                    // Where a selection with Shift starts has to be there.
                    if let Some(i) = ui.selection_anchor() {
                        clipper.include(i..i + 1);
                    }
                    while let Some(range) = clipper.step(ui) {
                        for i in range {
                            Selectable::new(&format!("Object {i:05}"))
                                .selected(selection.contains(i))
                                .selection_index(i)
                                .show(ui);
                        }
                    }
                });
        });
    }

    fn deletion(&mut self, ui: &mut Ui) {
        let adds = ui.button("Add 10");
        if adds {
            let start = self.next_item;
            self.items
                .extend((start..start + 10).map(|i| format!("Object {i:02}")));
            self.next_item += 10;
        }
        ui.same_line();
        let count = self.item_selection.len();
        let mut deletes = ui.disabled(count == 0, |ui| ui.button("Delete"));
        ui.same_line();
        ui.text_fmt(format_args!("{count} selected, the Delete key does it too"));
        let mut focus = None;
        ui.child("items").size([0.0, 160.0]).border().show(|ui| {
            let items = &self.items;
            deletes |= ui.shortcut(Key::Delete);
            ui.multi_select(items.len())
                .flags(MultiSelectFlags::CLEAR_ON_ESCAPE)
                .show(&mut self.item_selection, |ui, selection| {
                    focus = ui.selection_focus();
                    for (i, item) in items.iter().enumerate() {
                        Selectable::new(item)
                            .selected(selection.contains(i))
                            .selection_index(i)
                            .show(ui);
                    }
                });
        });
        if deletes && !self.item_selection.is_empty() {
            let selection = std::mem::take(&mut self.item_selection);
            let mut i = 0;
            // What comes after the deleted ones is selected next.
            let next = focus.map(|focus| {
                let before = selection.iter().filter(|&i| i < focus).count();
                focus - before
            });
            self.items.retain(|_| {
                i += 1;
                !selection.contains(i - 1)
            });
            if let Some(next) = next.filter(|_| !self.items.is_empty()) {
                self.item_selection
                    .set(next.min(self.items.len() - 1), true);
            }
        }
    }

    fn two_lists(&mut self, ui: &mut Ui) {
        let mut moves = [false; 2];
        let width = (ui.available_size().x - 60.0) * 0.5;
        for side in 0..2 {
            if side == 1 {
                ui.same_line();
                ui.group(|ui| {
                    ui.dummy([0.0, 40.0]);
                    moves[0] |= ui.button(">>");
                    moves[1] |= ui.button("<<");
                });
                ui.same_line();
            }
            let (list, selection) = (&self.sides[side], &mut self.side_selection[side]);
            ui.group(|ui| {
                ui.text_fmt(format_args!(
                    "{} ({})",
                    ["Available", "In the basket"][side],
                    list.len()
                ));
                ui.child(["left", "right"][side])
                    .size([width, 170.0])
                    .border()
                    .show(|ui| {
                        // A double click and Enter move them right away.
                        moves[side] |= ui.shortcut(Key::Enter);
                        ui.multi_select(list.len())
                            .flags(MultiSelectFlags::BOX_SELECT_1D)
                            .show(selection, |ui, selection| {
                                for (i, &vegetable) in list.iter().enumerate() {
                                    let chosen = Selectable::new(VEGETABLES[vegetable])
                                        .selected(selection.contains(i))
                                        .selection_index(i)
                                        .flags(SelectableFlags::ALLOW_DOUBLE_CLICK)
                                        .show(ui);
                                    let left = ur_gui::input::MouseButton::Left;
                                    let is_double = ui.input().is_mouse_double_clicked(left);
                                    moves[side] |= chosen && is_double;
                                }
                            });
                    });
            });
        }
        for side in 0..2 {
            if !moves[side] {
                continue;
            }
            let selection = std::mem::take(&mut self.side_selection[side]);
            let moved: Vec<_> = selection.iter().map(|i| self.sides[side][i]).collect();
            self.sides[side].retain(|vegetable| !moved.contains(vegetable));
            let other = 1 - side;
            self.sides[other].extend(&moved);
            self.sides[other].sort_unstable();
            self.side_selection[other].clear();
            for (i, vegetable) in self.sides[other].iter().enumerate() {
                if moved.contains(vegetable) {
                    self.side_selection[other].set(i, true);
                }
            }
        }
    }

    fn table(&mut self, ui: &mut Ui) {
        let rows = &mut self.rows;
        ui.table("rows", &["Name", "Letters"])
            .flags(TableFlags::BORDERS | TableFlags::STRIPED)
            .scroll_y()
            .size([0.0, 150.0])
            .show(|ui| {
                ui.table_headers_row();
                ui.multi_select(VEGETABLES.len())
                    .flags(MultiSelectFlags::CLEAR_ON_ESCAPE | MultiSelectFlags::BOX_SELECT_1D)
                    .show(rows, |ui, rows| {
                        for (i, name) in VEGETABLES.iter().enumerate() {
                            ui.next_column();
                            Selectable::new(name)
                                .selected(rows.contains(i))
                                .selection_index(i)
                                .flags(
                                    SelectableFlags::SPAN_ALL_COLUMNS
                                        | SelectableFlags::ALLOW_OVERLAP,
                                )
                                .show(ui);
                            ui.next_column();
                            ui.text_fmt(format_args!("{}", name.len()));
                        }
                    });
            });
    }

    /// Nodes are numbered in the order they are in, whether they can be seen or not.
    fn tree(&mut self, ui: &mut Ui) {
        const CHILDREN: usize = 4;
        let count = 4 * (CHILDREN + 1);
        ui.multi_select(count)
            .flags(MultiSelectFlags::CLEAR_ON_ESCAPE | MultiSelectFlags::BOX_SELECT_2D)
            .show(&mut self.nodes, |ui, nodes| {
                for (group, name) in VEGETABLES.into_iter().take(4).enumerate() {
                    let index = group * (CHILDREN + 1);
                    let flags = TreeNodeFlags::OPEN_ON_ARROW
                        | TreeNodeFlags::OPEN_ON_DOUBLE_CLICK
                        | TreeNodeFlags::SPAN_AVAILABLE_WIDTH;
                    TreeNode::new(name)
                        .flags(flags)
                        .default_open(group == 0)
                        .selected(nodes.contains(index))
                        .selection_index(index)
                        .show(ui, |ui| {
                            for i in 1..=CHILDREN {
                                TreeNode::new(&format!("Recipe {i}"))
                                    .leaf()
                                    .flags(flags)
                                    .selected(nodes.contains(index + i))
                                    .selection_index(index + i)
                                    .show(ui, |_| {});
                            }
                        });
                }
            });
    }

    fn squares(&mut self, ui: &mut Ui) {
        for (name, mode) in [
            ("Copy", DropMode::Copy),
            ("Move", DropMode::Move),
            ("Swap", DropMode::Swap),
        ] {
            ui.radio_value(name, &mut self.drop_mode, mode);
            ui.same_line();
        }
        ui.new_line();
        for i in 0..self.squares.len() {
            if i % 3 > 0 {
                ui.same_line();
            }
            ui.with_id(i, |ui| {
                ur_gui::Button::new(self.squares[i])
                    .size([70.0, 50.0])
                    .show(ui);
                let (name, mode) = (self.squares[i], self.drop_mode);
                ui.drag_source(|ui| {
                    ui.text_fmt(format_args!("{mode:?} {name}"));
                    Square(i)
                });
                if let Some(Square(from)) = ui.drop_target() {
                    match self.drop_mode {
                        DropMode::Copy => self.squares[i] = self.squares[from],
                        DropMode::Move => {
                            self.squares[i] = self.squares[from];
                            if from != i {
                                self.squares[from] = "";
                            }
                        }
                        DropMode::Swap => self.squares.swap(i, from),
                    }
                }
            });
        }
    }
}
