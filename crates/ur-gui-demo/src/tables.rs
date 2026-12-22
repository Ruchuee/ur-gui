//! Tables. Ported from `DemoWindowTables`.

use std::cmp::Ordering;

use ur_gui::math::Color;
use ur_gui::style::StyleVar;
use ur_gui::{
    Column, ColumnFlags, InputText, MultiSelectFlags, Selectable, SelectableFlags, Selection,
    Slider, TableFlags, TableSizing, TableSort, TreeNode, TreeNodeFlags, Ui,
};

/// Something that many tables show.
#[derive(Clone, Debug)]
struct Fruit {
    id: usize,
    name: &'static str,
    quantity: i32,
}

const NAMES: [&str; 12] = [
    "Banana",
    "Apple",
    "Cherry",
    "Watermelon",
    "Grapefruit",
    "Strawberry",
    "Mango",
    "Kiwi",
    "Orange",
    "Pineapple",
    "Blueberry",
    "Plum",
];

fn fruits(count: usize) -> Vec<Fruit> {
    (0..count)
        .map(|id| Fruit {
            id,
            name: NAMES[id % NAMES.len()],
            quantity: ((id * id + id) % 20) as i32,
        })
        .collect()
}

fn sort_fruits(fruits: &mut [Fruit], sort: &TableSort) {
    fruits.sort_by(|a, b| {
        sort.compare(|column| match column {
            0 => a.id.cmp(&b.id),
            1 => a.name.cmp(b.name),
            3 => a.quantity.cmp(&b.quantity),
            _ => Ordering::Equal,
        })
        // So that the order never depends on the one before.
        .then(a.id.cmp(&b.id))
    });
}

/// A file in the tree.
struct File {
    name: &'static str,
    kind: &'static str,
    size: u32,
    children: &'static [File],
}

impl File {
    /// A row for the file, and the rows of what is in it.
    fn show(&self, ui: &mut Ui) {
        ui.next_row();
        ui.next_column();
        let is_folder = !self.children.is_empty();
        let mut node = TreeNode::new(self.name)
            .flags(TreeNodeFlags::SPAN_ALL_COLUMNS)
            .default_open(true);
        if !is_folder {
            node = node.leaf().flags(TreeNodeFlags::BULLET);
        }
        let is_open = node.show(ui, |ui| {
            // The rest of the row comes first, since the children have rows of their own.
            self.show_details(ui);
            self.children.iter().for_each(|child| child.show(ui));
        });
        if is_open.is_none() {
            self.show_details(ui);
        }
    }

    fn show_details(&self, ui: &mut Ui) {
        ui.next_column();
        if self.children.is_empty() {
            ui.text_fmt(format_args!("{}", self.size));
        } else {
            ui.text_disabled("--");
        }
        ui.next_column();
        ui.text(self.kind);
    }
}

const fn file(name: &'static str, kind: &'static str, size: u32) -> File {
    File {
        name,
        kind,
        size,
        children: &[],
    }
}

const FILES: &[File] = &[File {
    name: "Root",
    kind: "Folder",
    size: 0,
    children: &[
        File {
            name: "Music",
            kind: "Folder",
            size: 0,
            children: &[
                file("File1.wav", "Audio file", 123_000),
                file("File2.wav", "Audio file", 456_000),
            ],
        },
        File {
            name: "Textures",
            kind: "Folder",
            size: 0,
            children: &[
                file("Image001.png", "Image file", 203_128),
                file("Copy of Image001.png", "Image file", 203_256),
                file("Copy of Image001 (Final2).png", "Image file", 203_512),
            ],
        },
        file("desktop.ini", "System file", 1024),
    ],
}];

#[derive(Debug)]
pub struct Tables {
    flags: TableFlags,
    sizing: TableSizing,
    padding: [f32; 2],
    texts: [String; 6],
    checked: [bool; 3],
    drags: [[f32; 3]; 3],
    settings: [[bool; 4]; 5],
    angle: f32,
    marks_rows: bool,
    column_menu: String,
    fruits: Vec<Fruit>,
    advanced: Advanced,
}

/// Everything at once.
#[derive(Debug)]
struct Advanced {
    flags: TableFlags,
    fruits: Vec<Fruit>,
    selection: Selection,
    count: usize,
    frozen_columns: usize,
    row_height: f32,
    needs_sort: bool,
}

impl Default for Tables {
    fn default() -> Self {
        Self {
            flags: TableFlags::BORDERS | TableFlags::STRIPED,
            sizing: TableSizing::StretchSame,
            padding: [4.0, 2.0],
            texts: std::array::from_fn(|i| format!("edit me {i}")),
            checked: [false; 3],
            drags: [[0.0; 3]; 3],
            settings: std::array::from_fn(|row| std::array::from_fn(|i| (row + i) % 3 == 0)),
            angle: 35.0,
            marks_rows: true,
            column_menu: String::new(),
            fruits: fruits(50),
            advanced: Advanced {
                flags: TableFlags::RESIZABLE
                    | TableFlags::REORDERABLE
                    | TableFlags::HIDEABLE
                    | TableFlags::SORTABLE
                    | TableFlags::SORT_MULTI
                    | TableFlags::STRIPED
                    | TableFlags::BORDERS
                    | TableFlags::NO_BORDERS_IN_BODY
                    | TableFlags::SCROLL_X
                    | TableFlags::SCROLL_Y,
                fruits: fruits(300),
                selection: Selection::new(),
                count: 300,
                frozen_columns: 1,
                row_height: 0.0,
                needs_sort: false,
            },
        }
    }
}

/// Fills a table with where each cell is.
fn cells(ui: &mut Ui, rows: usize) {
    for row in 0..rows {
        ui.next_row();
        for column in 0..ui.table_column_count() {
            ui.set_column(column);
            ui.text_fmt(format_args!("Hello {column},{row}"));
        }
    }
}

/// The tree nodes of the section.
pub const PARTS: [&str; 21] = [
    "Basic",
    "Borders and background",
    "Resizing",
    "Reordering and hiding",
    "Padding",
    "Column widths",
    "Vertical scrolling",
    "Horizontal scrolling",
    "Tables in tables",
    "Row height",
    "Size",
    "Colors",
    "Trees",
    "Other widgets",
    "Aligned columns",
    "Custom headers",
    "Angled headers",
    "Context menus",
    "Tables that share their columns",
    "Sorting",
    "Everything at once",
];

const ABC: [&str; 3] = ["One", "Two", "Three"];

impl Tables {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("Basic", |ui| {
            ui.text_wrapped("Next column by column:");
            ui.table("basic", 3).show(|ui| {
                for i in 0..12 {
                    ui.next_column();
                    ui.text_fmt(format_args!("Item {i}"));
                }
            });
            ui.text_wrapped("Or with rows and columns by number:");
            ui.table("numbered", 3).show(|ui| cells(ui, 3));
        });
        ui.tree_node("Borders and background", |ui| self.borders(ui));
        ui.tree_node("Resizing", |ui| self.resizing(ui));
        ui.tree_node("Reordering and hiding", |ui| {
            ui.text_wrapped(
                "Drag a header to move the column. Click it with the right mouse button to hide \
                 columns.",
            );
            ui.table("reorder", &ABC)
                .resizable()
                .reorderable()
                .hideable()
                .borders()
                .headers()
                .show(|ui| cells(ui, 4));
        });
        ui.tree_node("Padding", |ui| self.padding(ui));
        ui.tree_node("Column widths", |ui| self.widths(ui));
        // Nobody wants to have a million rows as text.
        let scrolling = TreeNode::new("Vertical scrolling").flags(TreeNodeFlags::NO_CAPTURE);
        scrolling.show(ui, |ui| {
            ui.text_wrapped("A million rows. Only those that can be seen are submitted.");
            let height = ui.text_line_height() * 9.0;
            ui.table("scroll_y", &ABC)
                .scroll_y()
                .size([0.0, height])
                .resizable()
                .reorderable()
                .hideable()
                .borders()
                .striped()
                .headers()
                .show(|ui| {
                    let mut clipper = ui.clipper(1_000_000);
                    while let Some(rows) = clipper.step(ui) {
                        for row in rows {
                            for column in 0..3 {
                                ui.next_column();
                                ui.text_fmt(format_args!("Hello {column},{row}"));
                            }
                        }
                    }
                });
        });
        ui.tree_node("Horizontal scrolling", |ui| self.scroll_x(ui));
        ui.tree_node("Tables in tables", |ui| {
            ui.table("outer", &["A0", "A1"])
                .borders()
                .headers()
                .show(|ui| {
                    ui.next_column();
                    ui.text("A0 Row 0");
                    ui.table("inner", &["B0", "B1"])
                        .borders()
                        .resizable()
                        .headers()
                        .show(|ui| cells(ui, 2));
                    ui.next_column();
                    ui.text("A1 Row 0");
                    ui.next_column();
                    ui.text("A0 Row 1");
                    ui.next_column();
                    ui.text("A1 Row 1");
                });
        });
        ui.tree_node("Row height", |ui| {
            ui.table("height", 2).borders().show(|ui| {
                for row in 0..6 {
                    let height = (ui.text_line_height() * 0.5 * row as f32).floor();
                    ui.next_row_with_height(height);
                    ui.next_column();
                    ui.text_fmt(format_args!("At least {height}"));
                }
            });
            ui.text("Text of any size has the same baseline:");
            ui.table("baseline", 2).borders().show(|ui| {
                ui.next_column();
                ui.with_font_size(28.0, |ui| ui.text("Large"));
                ui.next_column();
                ui.text("Small");
                ui.same_line();
                ui.small_button("Button");
            });
        });
        ui.tree_node("Size", |ui| {
            ui.text("As wide as the columns, next to each other:");
            for name in ["left", "right"] {
                ui.table(name, 3)
                    .flags(TableFlags::FIT_WIDTH)
                    .sizing(TableSizing::FixedFit)
                    .borders()
                    .show(|ui| cells(ui, 4));
                ui.same_line();
            }
            ui.new_line();
            ui.text("Exactly as high as asked for:");
            ui.table("exact", 3)
                .flags(TableFlags::EXACT_HEIGHT)
                .size([0.0, ui_height(3.5)])
                .borders()
                .striped()
                .show(|ui| cells(ui, 10));
        });
        ui.tree_node("Colors", |ui| self.colors(ui));
        ui.tree_node("Trees", Self::trees);
        ui.tree_node("Other widgets", |ui| self.widgets(ui));
        ui.tree_node("Aligned columns", |ui| {
            ui.table(
                "aligned",
                &[
                    Column::new("Left"),
                    Column::new("Center").align_center(),
                    Column::new("Right").align_right(),
                ],
            )
            .borders()
            .resizable()
            .headers()
            .show(|ui| {
                for (name, share, price) in [
                    ("Tea", "12 %", 4.20),
                    ("Coffee", "80 %", 1999.95),
                    ("Water", "8 %", 0.0),
                ] {
                    ui.next_column();
                    ui.text(name);
                    ui.next_column();
                    ui.text(share);
                    ui.next_column();
                    ui.text_fmt(format_args!("{price:.2}"));
                }
            });
        });
        ui.tree_node("Custom headers", |ui| self.custom_headers(ui));
        ui.tree_node("Angled headers", |ui| self.angled_headers(ui));
        ui.tree_node("Context menus", |ui| self.menus(ui));
        ui.tree_node("Tables that share their columns", |ui| {
            ui.text_wrapped("They have the same name, so resizing one resizes the others.");
            for i in 0..3 {
                ui.text_fmt(format_args!("Table {i}"));
                ui.table("shared", &ABC)
                    .resizable()
                    .reorderable()
                    .borders()
                    .headers()
                    .show(|ui| cells(ui, 1 + i));
            }
        });
        ui.tree_node("Sorting", |ui| self.sorting(ui));
        ui.tree_node("Everything at once", |ui| self.advanced.show(ui));
    }

    fn borders(&mut self, ui: &mut Ui) {
        for (label, flag) in [
            ("Between rows", TableFlags::BORDERS_INNER_H),
            ("Above and below", TableFlags::BORDERS_OUTER_H),
            ("Between columns", TableFlags::BORDERS_INNER_V),
            ("Left and right", TableFlags::BORDERS_OUTER_V),
            ("Only in the header", TableFlags::NO_BORDERS_IN_BODY),
            ("Stripes", TableFlags::STRIPED),
        ] {
            ui.checkbox_flags(label, &mut self.flags, flag);
        }
        ui.table("borders", &ABC)
            .flags(self.flags)
            .headers()
            .show(|ui| cells(ui, 5));
    }

    fn resizing(&mut self, ui: &mut Ui) {
        ui.text_wrapped(
            "Drag the lines. A double click on one fits the content. Columns that stretch share \
             the width of the table:",
        );
        ui.table("stretch", 3)
            .resizable()
            .borders()
            .show(|ui| cells(ui, 3));
        ui.text_wrapped("Fixed ones keep their width when the window is resized:");
        ui.table("fixed", 3)
            .resizable()
            .borders()
            .sizing(TableSizing::FixedFit)
            .show(|ui| cells(ui, 3));
        ui.text_wrapped("Both:");
        ui.table(
            "mixed",
            &[
                Column::new("Fixed").fit(),
                Column::new("Also fixed").fit(),
                Column::new("Stretches").stretch(1.0),
            ],
        )
        .resizable()
        .borders()
        .striped()
        .headers()
        .show(|ui| cells(ui, 3));

        ui.separator_text("Sizing");
        for (label, sizing) in [
            ("Fixed, to fit", TableSizing::FixedFit),
            ("Fixed, all the same", TableSizing::FixedSame),
            ("Stretched by content", TableSizing::StretchProportional),
            ("Stretched equally", TableSizing::StretchSame),
        ] {
            ui.radio_value(label, &mut self.sizing, sizing);
        }
        ui.table("sizing", 3)
            .sizing(self.sizing)
            .borders()
            .show(|ui| {
                for _ in 0..3 {
                    for text in ["Oh dear", "Oh dear, oh dear", "Oh"] {
                        ui.next_column();
                        ui.text(text);
                    }
                }
            });
    }

    fn padding(&mut self, ui: &mut Ui) {
        Slider::new("Cell padding", &mut self.padding, 0.0..=16.0)
            .format("%.0f")
            .show(ui);
        ui.with_style(StyleVar::CellPadding(self.padding.into()), |ui| {
            ui.table("padding", 3).borders().show(|ui| cells(ui, 3));
            ui.spacing();
            ui.table("no_borders", 3)
                .flags(TableFlags::PAD_OUTER_X)
                .striped()
                .show(|ui| cells(ui, 3));
        });
        ui.text("Without any space, buttons fill the cells:");
        ui.with_style(StyleVar::CellPadding([0.0, 0.0].into()), |ui| {
            ui.table("buttons", 3)
                .flags(TableFlags::BORDERS | TableFlags::NO_PAD_OUTER_X)
                .show(|ui| {
                    for i in 0..6 {
                        ui.next_column();
                        ui.with_id(i, |ui| {
                            ur_gui::Button::new("Fill").size([-1.0, 0.0]).show(ui);
                        });
                    }
                });
        });
    }

    fn widths(&mut self, ui: &mut Ui) {
        ui.table(
            "widths",
            &[
                Column::new("100").fixed(100.0),
                Column::new("Fits").fit(),
                Column::new("Rest").stretch(1.0),
                Column::new("Twice").stretch(2.0),
            ],
        )
        .borders()
        .headers()
        .show(|ui| {
            for _ in 0..2 {
                for _ in 0..4 {
                    ui.next_column();
                    let width = ui.available_size().x;
                    ui.text_fmt(format_args!("{width:.0}"));
                }
            }
        });
    }

    fn scroll_x(&mut self, ui: &mut Ui) {
        ui.text_wrapped("The first column and the header stay where they are.");
        let columns: [Column<'_>; 7] = std::array::from_fn(|i| {
            const NAMES: [&str; 7] = ["Line #", "One", "Two", "Three", "Four", "Five", "Six"];
            let column = Column::new(NAMES[i]);
            if i == 0 {
                column.hideable(false).reorderable(false)
            } else {
                column
            }
        });
        ui.table("scroll_x", &columns)
            .scroll_x()
            .scroll_y()
            .size([0.0, ui_height(8.0)])
            .freeze_columns(1)
            .resizable()
            .reorderable()
            .hideable()
            .borders()
            .striped()
            .headers()
            .show(|ui| {
                for row in 0..20 {
                    for column in 0..7 {
                        // What cannot be seen does not have to be there, if it is no higher than the
                        // rest.
                        if !ui.next_column() && column > 0 {
                            continue;
                        }
                        if column == 0 {
                            ui.text_fmt(format_args!("Line {row}"));
                        } else {
                            ui.text_fmt(format_args!("Hello world {column},{row}"));
                        }
                    }
                }
            });
    }

    fn colors(&mut self, ui: &mut Ui) {
        ui.checkbox("Mark every third row", &mut self.marks_rows);
        ui.table("colors", 5).striped().borders().show(|ui| {
            for row in 0..6 {
                ui.next_row();
                if self.marks_rows && row % 3 == 0 {
                    ui.tint_row(Color::rgba(0.7, 0.3, 0.3, 0.65));
                }
                for column in 0..5 {
                    ui.next_column();
                    let letter = char::from(b'A' + row as u8);
                    ui.text_fmt(format_args!("{letter}{column}"));
                    if (1..=2).contains(&row) && (1..=2).contains(&column) {
                        ui.set_cell_color(Color::rgba(0.3, 0.3, 0.7, 0.65));
                    }
                }
            }
        });
    }

    fn trees(ui: &mut Ui) {
        ui.table(
            "tree",
            &[
                Column::new("Name").hideable(false),
                Column::new("Size").fixed(70.0).align_right(),
                Column::new("Type").fixed(90.0),
            ],
        )
        .flags(TableFlags::BORDERS_V | TableFlags::BORDERS_OUTER_H)
        .flags(TableFlags::NO_BORDERS_IN_BODY)
        .resizable()
        .striped()
        .headers()
        .show(|ui| {
            for file in FILES {
                file.show(ui);
            }
        });
    }

    fn widgets(&mut self, ui: &mut Ui) {
        ui.text_wrapped("Each column says how wide sliders and the like are in it.");
        ui.table(
            "widgets",
            &[
                Column::new("Small").item_width(48.0),
                Column::new("Half"),
                Column::new("All of it").item_width(-1.0),
            ],
        )
        .borders()
        .headers()
        .show(|ui| {
            for (i, row) in self.drags.iter_mut().enumerate() {
                for (column, value) in row.iter_mut().enumerate() {
                    ui.next_column();
                    ui.with_id((i, column), |ui| ui.slider("##value", value, 0.0..=1.0));
                }
            }
        });
        ui.table("inputs", 3).borders().show(|ui| {
            for (i, text) in self.texts.iter_mut().enumerate() {
                ui.next_column();
                ui.with_id(i, |ui| {
                    ui.with_item_width(-1.0, |ui| InputText::new("##text", text).show(ui));
                });
            }
        });
    }

    fn custom_headers(&mut self, ui: &mut Ui) {
        ui.table("custom", &["Apricot", "Banana", "Cherry"])
            .borders()
            .reorderable()
            .hideable()
            .show(|ui| {
                ui.next_header_row();
                for (i, name) in ["Apricot", "Banana", "Cherry"].into_iter().enumerate() {
                    ui.next_column();
                    ui.with_id(i, |ui| {
                        ui.with_style(StyleVar::FramePadding([0.0, 0.0].into()), |ui| {
                            ui.checkbox("##check", &mut self.checked[i]);
                        });
                        ui.same_line();
                        ui.table_header(name);
                    });
                }
                cells(ui, 4);
            });
    }

    fn angled_headers(&mut self, ui: &mut Ui) {
        Slider::new("Angle", &mut self.angle, -50.0..=50.0)
            .format("%.0f°")
            .show(ui);
        let mut columns = vec![
            Column::new("Track").hideable(false),
            Column::new("Cabasa"),
            Column::new("Ride").angled(),
            Column::new("Smash").angled(),
            Column::new("Tom-Hi").angled(),
            Column::new("Tom-Mid").angled(),
        ];
        columns[1] = columns[1].angled();
        let angle = StyleVar::TableAngledHeadersAngle(self.angle.to_radians());
        ui.with_style(angle, |ui| {
            ui.table("angled", &columns)
                .sizing(TableSizing::FixedFit)
                .flags(TableFlags::BORDERS_OUTER | TableFlags::BORDERS_INNER_H)
                .flags(TableFlags::HIGHLIGHT_HOVERED_COLUMN)
                .hideable()
                .reorderable()
                .resizable()
                .headers()
                .show(|ui| {
                    for (row, values) in self.settings.iter_mut().enumerate() {
                        ui.next_column();
                        ui.align_text_to_frame();
                        ui.text_fmt(format_args!("Track {row}"));
                        for column in 1..6 {
                            if ui.next_column() {
                                let value = &mut values[(column - 1) % 4];
                                ui.with_id((row, column), |ui| ui.checkbox("##on", value));
                            }
                        }
                    }
                });
        });
    }

    fn menus(&mut self, ui: &mut Ui) {
        ui.text_wrapped(
            "The right mouse button opens the menu of the table on a header and in the space \
             between cells, and another one on the buttons.",
        );
        let chosen = &mut self.column_menu;
        ui.table("menus", &ABC)
            .resizable()
            .reorderable()
            .hideable()
            .borders()
            .flags(TableFlags::CONTEXT_MENU_IN_BODY)
            .headers()
            .context_menu(&mut |ui, column| {
                if ui.menu_item("An entry of the application") {
                    *chosen = match column {
                        Some(column) => format!("Chosen for column {column}"),
                        None => "Chosen for the table".into(),
                    };
                }
            })
            .show(|ui| {
                for row in 0..4 {
                    for column in 0..3 {
                        ui.next_column();
                        ui.text_fmt(format_args!("Cell {column},{row}"));
                        ui.same_line();
                        ui.with_id((row, column), |ui| {
                            ui.small_button("..");
                            ui.item_context_menu(|ui| {
                                ui.text_fmt(format_args!("The menu of cell {column},{row}"));
                            });
                        });
                    }
                }
            });
        ui.text(&self.column_menu);
    }

    fn sorting(&mut self, ui: &mut Ui) {
        ui.text_wrapped("Click a header, or hold Shift to sort by several columns.");
        ui.table(
            "sorting",
            &[
                Column::new("ID").fit().default_sort(),
                Column::new("Name").fit(),
                Column::new("Action").fit().sortable(false),
                Column::new("Quantity")
                    .align_right()
                    .first_sort(ur_gui::SortDirection::Descending),
            ],
        )
        .sortable()
        .flags(TableFlags::SORT_MULTI)
        .resizable()
        .reorderable()
        .hideable()
        .borders()
        .striped()
        .scroll_y()
        .size([0.0, ui_height(12.0)])
        .headers()
        .show(|ui| {
            if let Some(sort) = ui.table_sort_changed() {
                sort_fruits(&mut self.fruits, sort);
            }
            let mut clipper = ui.clipper(self.fruits.len());
            while let Some(rows) = clipper.step(ui) {
                for fruit in &self.fruits[rows] {
                    ui.next_column();
                    ui.text_fmt(format_args!("{:04}", fruit.id));
                    ui.next_column();
                    ui.text(fruit.name);
                    ui.next_column();
                    ui.text("None");
                    ui.next_column();
                    ui.text_fmt(format_args!("{}", fruit.quantity));
                }
            }
        });
    }
}

/// The height of so many lines, for the font size that the demo starts with.
fn ui_height(lines: f32) -> f32 {
    (lines * 21.0).round()
}

impl Advanced {
    fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("Options", |ui| {
            for (label, flag) in [
                ("Resizable", TableFlags::RESIZABLE),
                ("Reorderable", TableFlags::REORDERABLE),
                ("Hideable", TableFlags::HIDEABLE),
                ("Sortable", TableFlags::SORTABLE),
                ("By several columns", TableFlags::SORT_MULTI),
                ("Not at all is possible", TableFlags::SORT_OPTIONAL),
                ("Stripes", TableFlags::STRIPED),
                ("No lines in the body", TableFlags::NO_BORDERS_IN_BODY),
                (
                    "Except when resizing",
                    TableFlags::NO_BORDERS_IN_BODY_UNTIL_RESIZE,
                ),
                ("Scroll horizontally", TableFlags::SCROLL_X),
                ("Scroll vertically", TableFlags::SCROLL_Y),
                ("Let the header scroll", TableFlags::NO_FREEZE_HEADERS),
                ("Highlight the column", TableFlags::HIGHLIGHT_HOVERED_COLUMN),
                ("Menu everywhere", TableFlags::CONTEXT_MENU_IN_BODY),
                ("No clipping", TableFlags::NO_CLIP),
            ] {
                ui.checkbox_flags(label, &mut self.flags, flag);
            }
            ui.slider("Frozen columns", &mut self.frozen_columns, 0..=3);
            Slider::new("Row height", &mut self.row_height, 0.0..=40.0)
                .format("%.0f")
                .show(ui);
            if ui.slider("Rows", &mut self.count, 0..=1000) {
                self.fruits = fruits(self.count);
                self.selection.clear();
                self.needs_sort = true;
            }
        });

        let columns = [
            Column::new("ID").fit().default_sort().hideable(false),
            Column::new("Name").fit(),
            Column::new("Action").fit().sortable(false),
            Column::new("Quantity").fit().align_right(),
            Column::new("Description").flags(ColumnFlags::NO_SORT),
            Column::new("Hidden").hidden().sortable(false),
        ];
        let (fruits, selection) = (&mut self.fruits, &mut self.selection);
        let mut bought = None;
        ui.table("advanced", &columns)
            .flags(self.flags)
            .freeze_columns(self.frozen_columns)
            .size([0.0, ui_height(14.0)])
            .headers()
            .show(|ui| {
                let sort = if std::mem::take(&mut self.needs_sort) {
                    ui.table_sort()
                } else {
                    ui.table_sort_changed()
                };
                if let Some(sort) = sort {
                    sort_fruits(fruits, sort);
                }
                ui.multi_select(fruits.len())
                    .flags(MultiSelectFlags::BOX_SELECT_1D | MultiSelectFlags::CLEAR_ON_ESCAPE)
                    .show(selection, |ui, selection| {
                        let mut clipper = ui.clipper(fruits.len());
                        if let Some(focus) = ui.selection_focus() {
                            clipper.include(focus..focus + 1);
                        }
                        if let Some(anchor) = ui.selection_anchor() {
                            clipper.include(anchor..anchor + 1);
                        }
                        while let Some(rows) = clipper.step(ui) {
                            for i in rows {
                                let fruit = &fruits[i];
                                ui.with_id(fruit.id, |ui| {
                                    ui.next_row_with_height(self.row_height);
                                    if fruit_row(ui, i, fruit, selection.contains(i)) {
                                        bought = Some(i);
                                    }
                                });
                            }
                        }
                    });
            });
        if let Some(i) = bought {
            self.fruits[i].quantity += 1;
        }
        ui.text_fmt(format_args!("{} selected", self.selection.len()));
    }
}

/// Returns whether one more was bought.
fn fruit_row(ui: &mut Ui, index: usize, fruit: &Fruit, selected: bool) -> bool {
    ui.next_column();
    let label = format!("{:04}", fruit.id);
    Selectable::new(&label)
        .selected(selected)
        .selection_index(index)
        .flags(SelectableFlags::SPAN_ALL_COLUMNS | SelectableFlags::ALLOW_OVERLAP)
        .show(ui);
    if ui.next_column() {
        ui.text(fruit.name);
    }
    let mut buys = false;
    if ui.next_column() {
        buys = ui.small_button("Buy");
    }
    if ui.next_column() {
        ui.text_fmt(format_args!("{}", fruit.quantity));
    }
    if ui.next_column() {
        ui.text("Lorem ipsum dolor sit amet");
    }
    if ui.next_column() {
        ui.text("1234");
    }
    buys
}
