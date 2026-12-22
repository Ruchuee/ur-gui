//! Golden images of whole user interfaces, in `tests/golden/ui`.

use std::path::Path;

use ur_gui::draw::Corners;
use ur_gui::input::{Key, Modifiers, MouseButton};
use ur_gui::math::{Color, Dir, Rect, vec2};
use ur_gui::style::{Col, Style, StyleVar, TreeLines};
use ur_gui::{
    Button, ChildFlags, ColorPicker, Column, ItemFlags, MenuItem, Plot, ProgressBar, Selectable,
    SelectableFlags, TabFlags, TableFlags, TableSizing, TreeNode, TreeNodeFlags, Ui, WindowFlags,
};
use ur_gui_test::{Harness, Tolerance, assert_golden};

const BACKGROUND: [u8; 4] = [70, 78, 90, 255];

/// Shows `build` at several scales after `act` has done something with it.
fn golden(
    name: &str,
    size: [f32; 2],
    style: &Style,
    act: impl Fn(&mut Harness, &mut dyn FnMut(&mut Ui)),
    build: impl Fn(&mut Ui),
) {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/ui");
    for (suffix, scale) in [("1x", 1.0), ("1.25x", 1.25), ("2x", 2.0)] {
        let mut ui = Harness::new(size, scale);
        *ui.ctx.style_mut() = style.clone();
        ui.settle(&build);
        act(&mut ui, &mut |ui| build(ui));
        ui.settle(&build);
        let name = format!("{name}@{suffix}");
        assert_golden(
            &directory,
            &name,
            &ui.image(BACKGROUND),
            Tolerance::SAME_RENDERER,
        );
    }
}

fn nothing(_: &mut Harness, _: &mut dyn FnMut(&mut Ui)) {}

fn widgets(ui: &mut Ui) {
    let mut open = true;
    ui.window("Widgets")
        .pos([10.0, 10.0])
        .size([300.0, 430.0])
        .open(&mut open)
        .show(|ui| {
            ui.text("Text");
            ui.same_line();
            ui.text_colored(Color::rgb(1.0, 0.6, 0.2), "in color");
            ui.same_line();
            ui.text_disabled("disabled");
            ui.text_wrapped("This text is too long for a single line, so it goes on in the next.");
            ui.bullet_text("Bullet");
            ui.separator_text("Buttons");
            ui.button("Button");
            ui.same_line();
            ui.small_button("Small");
            ui.same_line();
            ui.arrow_button("left", Dir::Left);
            ui.same_line();
            ui.arrow_button("right", Dir::Right);
            ui.same_line();
            ui.text("baseline");
            Button::new("Wide").size([-1.0, 0.0]).show(ui);
            ui.disabled(true, |ui| ui.button("Disabled"));
            ui.separator();
            ui.checkbox("On", &mut true);
            ui.same_line();
            ui.checkbox("Off", &mut false);
            ui.same_line();
            ui.with_item_flags(ItemFlags::MIXED_VALUE, true, |ui| {
                ui.checkbox("Mixed", &mut false)
            });
            ui.radio_button("Chosen", true);
            ui.same_line();
            ui.radio_button("Not", false);
            ui.progress_bar(0.4);
            ProgressBar::new(1.0).overlay("Done").show(ui);
            ui.label_text("Label", "Value");
            ui.text_link("A link");
            ui.text_aligned(1.0, 0.0, "To the right");
            ui.text_aligned(0.0, 100.0, "Too long for its space");
            ui.group(|ui| {
                ui.text("A group");
                ui.text("of lines");
            });
            ui.same_line();
            ui.with_font_size(28.0, |ui| ui.text("Large"));
            ui.same_line();
            ui.text("small");
        });
}

fn windows(ui: &mut Ui) {
    ui.window("Behind")
        .default_pos([20.0, 20.0])
        .default_size([200.0, 140.0])
        .show(|ui| {
            for i in 0..20 {
                ui.text_fmt(format_args!("Line {i}"));
            }
        });
    ui.window("Collapsed")
        .default_pos([260.0, 20.0])
        .default_size([150.0, 100.0])
        .default_collapsed(true)
        .show(|_| unreachable!());
    ui.window("Unsaved, and with a title that is too long")
        .default_pos([260.0, 50.0])
        .default_size([150.0, 60.0])
        .flags(WindowFlags::UNSAVED_DOCUMENT)
        .show(|ui| ui.text("Text"));
    ui.window("Children")
        .default_pos([120.0, 120.0])
        .default_size([290.0, 170.0])
        .show(|ui| {
            ui.child("left").size([110.0, 0.0]).border().show(|ui| {
                for i in 0..20 {
                    ui.button(&format!("Button {i}"));
                }
            });
            ui.same_line();
            ui.group(|ui| {
                ui.child("wide")
                    .size([0.0, 60.0])
                    .flags(ChildFlags::FRAME_STYLE)
                    .horizontal_scrollbar()
                    .show(|ui| ui.text("A long line in a child window, to be scrolled"));
                ui.child("auto").auto_height().border().show(|ui| {
                    ui.text("As high as");
                    ui.text("its content");
                });
            });
        });
}

#[test]
fn widgets_dark() {
    golden(
        "widgets_dark",
        [320.0, 450.0],
        &Style::imgui_dark(),
        nothing,
        widgets,
    );
}

#[test]
fn widgets_light_rounded() {
    let mut style = Style::imgui_light();
    style.window_rounding = 8.0;
    style.frame_rounding = 5.0;
    style.frame_border_size = 1.0;
    golden(
        "widgets_light_rounded",
        [320.0, 450.0],
        &style,
        nothing,
        widgets,
    );
}

#[test]
fn windows_dark() {
    golden(
        "windows_dark",
        [430.0, 310.0],
        &Style::imgui_dark(),
        nothing,
        windows,
    );
}

#[test]
fn windows_rounded() {
    let mut style = Style::imgui_classic();
    style.window_rounding = 10.0;
    style.child_rounding = 6.0;
    style.frame_rounding = 4.0;
    style.window_border_size = 2.0;
    golden("windows_rounded", [430.0, 310.0], &style, nothing, windows);
}

#[test]
fn window_in_use() {
    // Scrolled, and with the lower edge about to be dragged.
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        ui.move_mouse([100.0, 100.0]);
        ui.settle(&mut *build);
        ui.wheel([0.0, -1.0]);
        ui.settle(&mut *build);
        ui.move_mouse([100.0, 159.0]);
        ui.settle(&mut *build);
        ui.sleep(0.1);
        ui.settle(&mut *build);
        ui.press(MouseButton::Left);
    };
    golden(
        "window_in_use",
        [430.0, 310.0],
        &Style::imgui_dark(),
        act,
        windows,
    );
}

#[test]
fn progress_bar_ends() {
    let mut style = Style::imgui_dark();
    style.frame_rounding = 9.0;
    golden("progress_bar_ends", [240.0, 260.0], &style, nothing, |ui| {
        ui.window("Bars")
            .pos([0.0, 0.0])
            .size([240.0, 260.0])
            .show(|ui| {
                for percent in [0, 1, 3, 6, 50, 94, 97, 99, 100] {
                    ProgressBar::new(percent as f32 / 100.0)
                        .size([-1.0, 0.0])
                        .overlay("")
                        .show(ui);
                }
            });
    });
}

#[test]
fn custom_widget() {
    golden(
        "custom_widget",
        [200.0, 120.0],
        &Style::imgui_dark(),
        nothing,
        |ui| {
            let flags = WindowFlags::NO_DECORATION;
            let window = ui
                .window("w")
                .pos([10.0, 10.0])
                .size([180.0, 100.0])
                .flags(flags);
            window.show(|ui| {
                let color = ui.color(Col::Header);
                let rect = Rect::from_min_size(ui.cursor_pos(), [120.0, 40.0]);
                ui.draw_list()
                    .rect(rect)
                    .rounding(8.0)
                    .corners(Corners::TOP)
                    .fill(color);
                // Text without a size has that of the text around it.
                ui.with_font_size(20.0, |ui| {
                    ui.draw_list()
                        .text(rect.min + vec2(8.0, 8.0), "Custom")
                        .fill(Color::WHITE);
                });
                ui.dummy(rect.size());
                ui.with_style(StyleVar::FramePadding(vec2(20.0, 4.0)), |ui| {
                    ui.button("Padded")
                });
            });
        },
    );
}

/// Everything with a value.
fn values(ui: &mut Ui) {
    ui.window("Values")
        .pos([10.0, 10.0])
        .size([340.0, 400.0])
        .show(|ui| {
            ui.with_item_width(200.0, |ui| {
                ui.slider("Slider", &mut 0.3_f32, 0.0..=1.0);
                ui.slider("Three", &mut [10, 50, 90], 0..=100);
                ui.drag("Drag", &mut 12.5_f32);
                ui.input_number("Number", &mut 42);
                ui.input_text("Text", &mut "Hello".into());
                ur_gui::InputText::new("Hint", &mut String::new())
                    .hint("Type here")
                    .show(ui);
                ur_gui::InputText::new("Lines", &mut "One\nTwo\nThree".into())
                    .multiline([200.0, 60.0])
                    .show(ui);
                ui.combo_index("Combo", &mut 0, &["First", "Second"]);
                ui.color_edit("Color", &mut Color::rgba(0.4, 0.7, 0.2, 0.6));
                let points = [0.2_f32, 0.8, 0.4, 0.6, 0.1, 0.9];
                Plot::lines("Curve", &points).show(ui);
                Plot::histogram("Bars", &points).overlay("overlay").show(ui);
            });
        });
}

/// Trees, lists and tabs.
fn lists(ui: &mut Ui) {
    ui.window("Lists")
        .pos([10.0, 10.0])
        .size([300.0, 420.0])
        .show(|ui| {
            TreeNode::header("Header").show(ui, |_| {});
            TreeNode::new("Root")
                .open(true)
                .lines(TreeLines::ToNodes)
                .show(ui, |ui| {
                    ui.tree_node("Closed", |_| {});
                    let open = TreeNode::new("Open").open(true);
                    open.show(ui, |ui| ui.text("Inside"));
                    let leaf = TreeNode::new("Leaf").leaf().selected(true);
                    leaf.flags(TreeNodeFlags::SPAN_AVAILABLE_WIDTH)
                        .show(ui, |_| {});
                });
            ui.list_box_index("List", &mut 1, &["Apple", "Banana", "Cherry"], 3);
            ui.tab_bar("tabs").reorderable().show(|ui| {
                let mut open = true;
                ui.tab("First").open(&mut open).show(|ui| ui.text("One"));
                let second = ui.tab("Second").open(&mut open).unsaved(true);
                second.show(|ui| ui.text("Two"));
                ui.tab("A tab with a long name").show(|_| {});
                ui.tab_button_with("+", TabFlags::TRAILING);
            });
            for i in 0..8 {
                if i % 4 > 0 {
                    ui.same_line();
                }
                let label = format!("{i}##tile");
                let tile = Selectable::new(&label).selected(i % 3 == 0);
                tile.size([40.0, 40.0]).show(ui);
            }
        });
}

#[test]
fn values_dark() {
    golden(
        "values_dark",
        [360.0, 420.0],
        &Style::imgui_dark(),
        nothing,
        values,
    );
}

#[test]
fn values_light_rounded() {
    let mut style = Style::imgui_light();
    style.frame_rounding = 6.0;
    style.grab_rounding = 6.0;
    style.frame_border_size = 1.0;
    golden(
        "values_light_rounded",
        [360.0, 420.0],
        &style,
        nothing,
        values,
    );
}

#[test]
fn text_being_edited() {
    // The second line, with a selection.
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        ui.click([40.0, 214.0], &mut *build);
        for chord in [
            Modifiers::empty() + Key::DownArrow,
            Modifiers::empty() + Key::Home,
            Modifiers::SHIFT + Key::RightArrow,
            Modifiers::SHIFT + Key::RightArrow,
        ] {
            ui.key(chord);
            ui.settle(&mut *build);
        }
    };
    golden(
        "text_being_edited",
        [360.0, 420.0],
        &Style::imgui_dark(),
        act,
        values,
    );
}

fn both_directions(ui: &mut Ui) {
    ui.window("Hebrew and Arabic")
        .pos([10.0, 10.0])
        .size([280.0, 250.0])
        .show(|ui| {
            ui.with_item_width(-1.0, |ui| {
                let mut text = "abc שלום עולם def".to_owned();
                ui.input_text("##mixed", &mut text);
                let mut text = "שלום עולם abc (45)!".to_owned();
                ui.input_text("##hebrew", &mut text);
                let mut text = "السلام عليكم ".repeat(6);
                ui.input_text("##long", &mut text);
                let mut text = String::new();
                ur_gui::InputText::new("##hint", &mut text)
                    .hint("שלום")
                    .show(ui);
                let mut text = "שלום עולם means hello world, and this goes on for longer than a \
                                line עולם שלום.\nabc\nשלום"
                    .to_owned();
                ur_gui::InputText::new("##lines", &mut text)
                    .multiline([-1.0, 110.0])
                    .flags(ur_gui::InputTextFlags::WORD_WRAP)
                    .show(ui);
            });
        });
}

#[test]
fn text_in_both_directions() {
    let select = |at: [f32; 2], count: usize| {
        move |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
            ui.click(at, &mut *build);
            ui.key(Modifiers::CTRL + Key::Home);
            ui.settle(&mut *build);
            if at[1] < 60.0 {
                ui.key(Key::Home);
                ui.settle(&mut *build);
                for _ in 0..2 {
                    ui.key(Key::RightArrow);
                    ui.settle(&mut *build);
                }
            }
            for _ in 0..count {
                ui.key(Modifiers::SHIFT + Key::RightArrow);
                ui.settle(&mut *build);
            }
            if at[1] > 60.0 {
                for _ in 0..5 {
                    ui.key(Modifiers::SHIFT + Key::DownArrow);
                    ui.settle(&mut *build);
                }
            }
        }
    };
    let style = Style::imgui_dark();
    let size = [300.0, 270.0];
    let act = select([40.0, 45.0], 5);
    golden("both_directions", size, &style, act, both_directions);
    let act = select([40.0, 160.0], 0);
    golden("both_directions_lines", size, &style, act, both_directions);
}

#[test]
fn lists_dark() {
    golden(
        "lists_dark",
        [320.0, 440.0],
        &Style::imgui_dark(),
        nothing,
        lists,
    );
}

#[test]
fn lists_with_the_keyboard() {
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        for _ in 0..4 {
            ui.key(Key::DownArrow);
            ui.settle(&mut *build);
        }
    };
    let mut style = Style::imgui_light();
    style.frame_rounding = 4.0;
    golden(
        "lists_with_the_keyboard",
        [320.0, 440.0],
        &style,
        act,
        lists,
    );
}

fn menus(ui: &mut Ui) {
    ui.window("Menus")
        .pos([10.0, 10.0])
        .size([330.0, 230.0])
        .menu_bar()
        .show(|ui| {
            ui.menu_bar(|ui| {
                ui.menu("File").show(|ui| {
                    let open = Modifiers::COMMAND + Key::O;
                    MenuItem::new("Open").shortcut(open).show(ui);
                    MenuItem::new("Save").enabled(false).show(ui);
                    ui.separator();
                    MenuItem::new("Checked").selected(true).show(ui);
                    ui.menu("More").show(|ui| {
                        ui.menu_item("One");
                        ui.menu_item("Two");
                    });
                });
                ui.menu("Edit").show(|_| {});
            });
            ui.text("Behind the menu");
        });
}

#[test]
fn menu_open() {
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        ui.click([30.0, 45.0], &mut *build);
        for _ in 0..3 {
            ui.key(Key::DownArrow);
            ui.settle(&mut *build);
        }
        ui.key(Key::RightArrow);
        ui.settle(&mut *build);
    };
    // The names of keys are different on macOS.
    if !cfg!(target_os = "macos") {
        golden(
            "menu_open",
            [350.0, 250.0],
            &Style::imgui_dark(),
            act,
            menus,
        );
    }
}

#[test]
fn modal_window() {
    let build = |ui: &mut Ui| {
        ui.window("Behind")
            .pos([10.0, 10.0])
            .size([330.0, 230.0])
            .show(|ui| {
                ui.button("Button");
                if !ui.is_popup_open("Delete?") {
                    ui.open_popup("Delete?");
                }
                ui.modal("Delete?").auto_resize().show(|ui| {
                    ui.text("This cannot be undone.");
                    ui.button("Delete");
                    ui.same_line();
                    ui.button("Cancel");
                    ui.set_default_focus();
                });
            });
    };
    golden(
        "modal_window",
        [350.0, 250.0],
        &Style::imgui_dark(),
        nothing,
        build,
    );
}

#[test]
fn tooltip_next_to_the_mouse() {
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        ui.move_mouse([40.0, 45.0]);
        for _ in 0..3 {
            ui.settle(&mut *build);
            ui.sleep(0.5);
        }
    };
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([10.0, 10.0])
            .size([180.0, 100.0])
            .show(|ui| {
                ui.button("Button");
                ui.item_tooltip("Explains it");
            });
    };
    golden("tooltip", [200.0, 120.0], &Style::imgui_dark(), act, build);
}

#[test]
fn color_pickers() {
    let build = |ui: &mut Ui| {
        ui.window("Pickers")
            .pos([10.0, 10.0])
            .size([480.0, 330.0])
            .show(|ui| {
                ui.with_item_width(200.0, |ui| {
                    let mut color = Color::rgba(0.2, 0.5, 0.9, 0.7);
                    ColorPicker::new("##bar", &mut color).show(ui);
                    ui.same_line();
                    ColorPicker::new("##wheel", &mut color)
                        .flags(ur_gui::ColorEditFlags::PICKER_HUE_WHEEL)
                        .show(ui);
                });
            });
    };
    golden(
        "color_pickers",
        [500.0, 350.0],
        &Style::imgui_dark(),
        nothing,
        build,
    );
}

/// Two tables: one with most of what they can look like, and one with a tree.
fn tables(ui: &mut Ui) {
    ui.window("Tables")
        .pos([10.0, 10.0])
        .size([400.0, 330.0])
        .show(|ui| {
            ui.table(
                "files",
                &[
                    Column::new("Name").default_sort(),
                    Column::new("Size").align_right().fixed(70.0),
                    Column::new("A long name").align_center().fixed(60.0),
                ],
            )
            .borders()
            .striped()
            .resizable()
            .sortable()
            .hideable()
            .headers()
            .show(|ui| {
                for (row, name) in ["One", "Two", "Three", "Four"].into_iter().enumerate() {
                    ui.next_column();
                    Selectable::new(name)
                        .selected(row == 1)
                        .flags(SelectableFlags::SPAN_ALL_COLUMNS)
                        .show(ui);
                    ui.next_column();
                    ui.text_fmt(format_args!("{}", row * 1234));
                    if row == 2 {
                        ui.set_cell_color(Color::rgba(0.8, 0.3, 0.3, 0.6));
                    }
                    ui.next_column();
                    ui.text(if row == 3 { "too long for it" } else { "Text" });
                }
            });
            ui.spacing();
            ui.table("tree", &["Name", "Kind"])
                .flags(TableFlags::BORDERS_OUTER | TableFlags::BORDERS_V)
                .flags(TableFlags::NO_BORDERS_IN_BODY)
                .headers()
                .show(|ui| {
                    ui.next_column();
                    TreeNode::new("Folder")
                        .default_open(true)
                        .lines(TreeLines::Full)
                        .show(ui, |ui| {
                            ui.next_column();
                            ui.text("Folder");
                            for name in ["First", "Second"] {
                                ui.next_column();
                                TreeNode::new(name).leaf().show(ui, |_| {});
                                ui.next_column();
                                ui.with_font_size(20.0, |ui| ui.text("File"));
                            }
                        });
                });
        });
}

#[test]
fn tables_in_dark_and_light() {
    golden(
        "tables",
        [420.0, 350.0],
        &Style::imgui_dark(),
        nothing,
        tables,
    );
    // With the mouse on a line between two columns, which can be dragged.
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        ui.move_mouse([254.0, 80.0]);
        ui.settle(&mut *build);
        ui.sleep(0.1);
    };
    golden(
        "tables_light",
        [420.0, 350.0],
        &Style::imgui_light(),
        act,
        tables,
    );
}

#[test]
fn table_with_a_menu() {
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        ui.move_mouse([40.0, 45.0]);
        ui.settle(&mut *build);
        ui.press(MouseButton::Right);
        ui.release(MouseButton::Right);
        ui.settle(&mut *build);
    };
    golden(
        "table_menu",
        [420.0, 350.0],
        &Style::imgui_dark(),
        act,
        tables,
    );
}

#[test]
fn table_that_is_scrolled() {
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        ui.move_mouse([100.0, 100.0]);
        ui.wheel([0.0, -1.0]);
        ui.settle(&mut *build);
        ui.wheel([-1.5, 0.0]);
        ui.settle(&mut *build);
    };
    let build = |ui: &mut Ui| {
        let names = ["Line", "One", "Two", "Three", "Four"];
        ui.window("Scrolled")
            .pos([10.0, 10.0])
            .size([300.0, 220.0])
            .show(|ui| {
                ui.table("table", &names)
                    .borders()
                    .striped()
                    .scroll_x()
                    .scroll_y()
                    .freeze_columns(1)
                    .headers()
                    .show(|ui| {
                        for row in 0..30 {
                            for column in 0..5 {
                                ui.next_column();
                                ui.text_fmt(format_args!("Cell {column},{row}"));
                            }
                        }
                    });
            });
    };
    golden(
        "table_scrolled",
        [320.0, 240.0],
        &Style::imgui_dark(),
        act,
        build,
    );
}

#[test]
fn table_with_angled_headers() {
    let build = |ui: &mut Ui| {
        ui.window("Angled")
            .pos([10.0, 10.0])
            .size([400.0, 330.0])
            .show(|ui| {
                for (name, angle) in [("right", 35.0_f32), ("left", -35.0)] {
                    let angle = StyleVar::TableAngledHeadersAngle(angle.to_radians());
                    let columns = [
                        Column::new("Name"),
                        Column::new("First").angled(),
                        Column::new("Second one").angled(),
                        Column::new("Two\nlines").angled(),
                    ];
                    ui.with_style(angle, |ui| {
                        ui.table(name, &columns)
                            .sizing(TableSizing::FixedFit)
                            .borders()
                            .headers()
                            .show(|ui| {
                                ui.next_column();
                                ui.text("Something longer");
                                for i in 0..3 {
                                    ui.next_column();
                                    ui.with_id(i, |ui| ui.checkbox("##on", &mut (i == 1)));
                                }
                            });
                    });
                }
            });
    };
    golden(
        "table_angled",
        [420.0, 350.0],
        &Style::imgui_dark(),
        nothing,
        build,
    );
}

/// An application with docked windows, and a floating group.
fn docking(ui: &mut Ui) {
    ui.main_dock_space()
        .default_layout(|dock| {
            let left = dock.split(Dir::Left, 0.3);
            let bottom = dock.split(Dir::Down, 0.4);
            dock.add(left, "Files");
            dock.add(left, "Search");
            dock.add(bottom, "Output");
            dock.add(dock.center(), "Editor");
        })
        .show();
    let mut open = true;
    for name in ["Files", "Search", "Output", "Editor", "Tools", "Colors"] {
        let is_floating = matches!(name, "Tools" | "Colors");
        let mut window = ui
            .window(name)
            .default_pos([250.0, 60.0])
            .default_size([230.0, 120.0])
            .open(&mut open);
        if name == "Editor" {
            window = window.menu_bar().flags(WindowFlags::UNSAVED_DOCUMENT);
        }
        if is_floating {
            window = window.default_dock(ur_gui::id::Id::new("floating"));
        }
        window.show(|ui| {
            if name == "Editor" {
                ui.menu_bar(|ui| {
                    ui.menu("File").show(|_| ());
                });
            }
            ui.text(name);
            ui.button("Button");
            if name == "Files" {
                for i in 0..20 {
                    ui.text_fmt(format_args!("File {i}"));
                }
            }
        });
    }
}

const DOCKING_SIZE: [f32; 2] = [500.0, 320.0];

#[test]
fn docking_looks_as_before() {
    golden(
        "docking",
        DOCKING_SIZE,
        &Style::imgui_dark(),
        nothing,
        docking,
    );
    let mut round = Style::imgui_light();
    round.window_rounding = 8.0;
    round.child_rounding = 6.0;
    round.frame_rounding = 4.0;
    round.frame_border_size = 1.0;
    golden("docking_light", DOCKING_SIZE, &round, nothing, docking);
}

#[test]
fn a_window_about_to_be_docked_looks_as_before() {
    let drag_to = |to: [f32; 2]| {
        move |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
            ui.move_mouse([435.0, 71.0]);
            ui.settle(&mut *build);
            ui.press(MouseButton::Left);
            ui.frame(&mut *build);
            ui.move_mouse([400.0, 90.0]);
            ui.frame(&mut *build);
            ui.move_mouse(to);
        }
    };
    let style = Style::imgui_dark();
    golden(
        "docking_split",
        DOCKING_SIZE,
        &style,
        drag_to([382.0, 95.0]),
        docking,
    );
    golden(
        "docking_tabs",
        DOCKING_SIZE,
        &style,
        drag_to([300.0, 11.0]),
        docking,
    );
}

#[test]
fn choosing_a_docked_window_looks_as_before() {
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        ui.click([300.0, 280.0], &mut *build);
        ui.click([100.0, 200.0], &mut *build);
        ui.hold(Modifiers::CTRL);
        ui.press_key(Key::Tab, true);
        ui.press_key(Key::Tab, false);
        for _ in 0..30 {
            ui.frame(&mut *build);
        }
    };
    golden(
        "docking_choose",
        DOCKING_SIZE,
        &Style::imgui_dark(),
        act,
        docking,
    );
}

/// A bit of everything, for the default style.
fn lamp(ui: &mut Ui) {
    ui.window("Lamp")
        .pos([20.0, 16.0])
        .size([300.0, 420.0])
        .open(&mut true)
        .show(|ui| {
            ui.tab_bar("tabs").show(|ui| {
                ui.tab("Object").show(|ui| {
                    ui.input_text("Name", &mut String::from("Desk lamp"));
                    ui.slider("Intensity", &mut 0.62_f32, 0.0..=1.0);
                    ui.combo("Falloff", "Soft light").show(|_| ());
                    ui.checkbox("Casts shadows", &mut true);
                    ui.same_line();
                    ui.checkbox("Locked", &mut false);
                    ui.switch("On", &mut true);
                    ui.same_line();
                    ui.switch("Off", &mut false);
                    ui.radio_button("Warm", true);
                    ui.same_line();
                    ui.radio_button("Cold", false);
                    ui.button("Apply");
                    ui.same_line();
                    ui.button("Reset");
                    ui.progress_bar(0.4);
                    ui.tree_node("Lights", |_| ());
                    for (name, selected) in [("Ceiling", false), ("Desk", true), ("Window", false)]
                    {
                        ui.selectable(name, selected);
                    }
                    ui.item_context_menu(|ui| {
                        ui.menu_item("Rename");
                        ui.menu_item("Duplicate");
                        ui.separator();
                        ui.menu_item("Delete");
                    });
                    ui.collapsing_header("More", |_| ());
                });
                ui.tab("Material").show(|_| ());
                ui.tab("Keys").show(|_| ());
            });
        });
}

#[test]
fn default_style() {
    let act = |ui: &mut Harness, build: &mut dyn FnMut(&mut Ui)| {
        ui.move_mouse([160.0, 410.0]);
        ui.settle(&mut *build);
        ui.press(MouseButton::Right);
        ui.release(MouseButton::Right);
        ui.settle(&mut *build);
        ui.move_mouse([190.0, 455.0]);
        ui.settle(&mut *build);
    };
    let size = [340.0, 520.0];
    golden("theme_dark", size, &Style::dark(), act, lamp);
    golden("theme_light", size, &Style::light(), act, lamp);
}

#[test]
fn default_style_of_docked_windows() {
    golden(
        "theme_docking",
        DOCKING_SIZE,
        &Style::dark(),
        nothing,
        docking,
    );
}

#[test]
fn default_style_of_tables() {
    golden(
        "theme_tables",
        [420.0, 420.0],
        &Style::light(),
        nothing,
        tables,
    );
}
