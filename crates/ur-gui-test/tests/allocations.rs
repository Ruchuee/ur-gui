//! A frame that shows the same as the last one must not allocate memory.
//!
//! In a file of its own, because the allocator is that of the whole program, and everything in
//! one test, because tests run at the same time.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use ur_gui::draw::{Gradient, RendererCapabilities, Shadow, Subpixels};
use ur_gui::id::Id;
use ur_gui::input::{Key, Modifiers, MouseButton, Route};
use ur_gui::math::{Color, Dir, Rect, vec2};
use ur_gui::style::{Col, Style, StyleVar};
use ur_gui::{
    Button, ChildFlags, Column, HoveredFlags, InputText, Monitor, MultiSelectFlags, Plot,
    ProgressBar, Selectable, SelectableFlags, Selection, Ui,
};
use ur_gui_test::Harness;

struct Counting;

static COUNT: AtomicUsize = AtomicUsize::new(0);

// SAFETY: passes everything on to the system's allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.fetch_add(1, Ordering::Relaxed);
        // SAFETY: as above.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        COUNT.fetch_add(1, Ordering::Relaxed);
        // SAFETY: as above.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn build(ui: &mut Ui) {
    let mut open = true;
    ui.shortcut_with(Modifiers::CTRL + Key::Q, Route::Global);
    ui.background_draw_list()
        .circle([400.0, 300.0], 50.0)
        .fill(Color::WHITE);
    for i in 0..4 {
        let name = ["One", "Two", "Three", "Four"][i];
        let pos = vec2(20.0 + i as f32 * 150.0, 20.0 + i as f32 * 60.0);
        let window = ui
            .window(name)
            .default_pos(pos)
            .default_size([260.0, 300.0]);
        window.open(&mut open).show(|ui| {
            ui.shortcut(Modifiers::CTRL + Key::S);
            ui.text_wrapped("Text that is long enough to need more than one line.");
            // Repeats, since a digit that has not been in this place before is a new glyph.
            ui.text_fmt(format_args!("Frame {}, number {i}", ui.frame_count() % 20));
            ui.button("Button");
            ui.item_hovered(HoveredFlags::DELAY_SHORT);
            ui.same_line();
            ui.arrow_button("arrow", Dir::Right);
            ui.checkbox("Checkbox", &mut true);
            ui.radio_button("Radio button", true);
            ProgressBar::new(0.3).show(ui);
            ui.separator_text("Separator");
            ui.with_color(Col::Button, Color::rgb(0.6, 0.2, 0.2), |ui| {
                ui.with_style(StyleVar::FrameRounding(4.0), |ui| {
                    Button::new("Red").size([-1.0, 0.0]).show(ui)
                })
            });
            let id = ui.id("fade");
            ui.animate_bool(id, ui.frame_count() % 40 < 20, 0.2);
            ui.text_aligned(0.5, 60.0, "Shortened text");
            ui.child("child")
                .size([0.0, 120.0])
                .flags(ChildFlags::BORDER | ChildFlags::RESIZE_Y)
                .show(|ui| {
                    for line in 0..30 {
                        ui.with_id(line, |ui| {
                            ui.text_fmt(format_args!("Line {line}"));
                            ui.same_line();
                            ui.small_button("x");
                        });
                    }
                });
        });
    }
}

struct Values {
    number: f32,
    numbers: [i32; 3],
    text: String,
    lines: String,
    color: Color,
    choice: usize,
    selection: Selection,
}

/// Everything that has a value or opens.
fn build_values(ui: &mut Ui, v: &mut Values) {
    ui.window("Values")
        .pos([10.0, 10.0])
        .size([380.0, 580.0])
        .menu_bar()
        .show(|ui| {
            ui.menu_bar(|ui| {
                ui.menu("File").show(|ui| {
                    ur_gui::MenuItem::new("Open")
                        .shortcut(Modifiers::COMMAND + Key::O)
                        .show(ui);
                    ui.menu("More").show(|ui| ui.menu_item("Item"));
                });
            });
            ui.slider("Slider", &mut v.number, 0.0..=1.0);
            ui.drag("Drag", &mut v.numbers);
            ui.input_number("Number", &mut v.number);
            ui.input_text("Text", &mut v.text);
            InputText::new("Lines", &mut v.lines)
                .multiline([200.0, 60.0])
                .show(ui);
            ui.combo_index("Combo", &mut v.choice, &["One", "Two", "Three"]);
            ui.color_edit("Color", &mut v.color);
            Plot::lines("Plot", &[0.1, 0.9, 0.4]).show(ui);
            ui.tree_node("Tree", |ui| ui.text("Inside"));
            ui.collapsing_header("Header", |ui| ui.text("Inside"));
            ui.tab_bar("tabs").reorderable().show(|ui| {
                ui.tab("First").show(|ui| ui.text("1"));
                ui.tab("Second").show(|ui| ui.text("2"));
            });
            ui.child("list").border().show(|ui| {
                ui.multi_select(1000)
                    .flags(MultiSelectFlags::BOX_SELECT_1D)
                    .show(&mut v.selection, |ui, selection| {
                        let mut clipper = ui.clipper(1000);
                        while let Some(range) = clipper.step(ui) {
                            for i in range {
                                ui.with_id(i, |ui| {
                                    Selectable::new("Line")
                                        .selected(selection.contains(i))
                                        .selection_index(i)
                                        .show(ui);
                                });
                            }
                        }
                    });
            });
        });
}

#[test]
fn a_steady_frame_does_not_allocate() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    // Comparing one frame with the next does not need memory, either.
    ui.ctx.config_mut().track_changes = true;
    // Scrolls through everything and back, because a glyph that is new does need memory.
    for i in 0..200 {
        ui.move_mouse([100.0, 280.0]);
        ui.wheel([0.0, if i < 100 { -1.0 } else { 1.0 }]);
        ui.frame(build);
    }
    let mut count = |what: &str, frames: usize, act: &mut dyn FnMut(&mut Harness, usize)| {
        // All buffers get to their size, and all glyphs are drawn once.
        for i in 0..frames {
            act(&mut ui, i);
            ui.frame(build);
        }
        let before = COUNT.load(Ordering::Relaxed);
        for i in 0..frames {
            act(&mut ui, i);
            ui.frame(build);
        }
        let count = COUNT.load(Ordering::Relaxed) - before;
        assert_eq!(count, 0, "{count} allocations with {what}");
    };
    count("no input", 100, &mut |_, _| {});
    count("a moving mouse", 200, &mut |ui, i| {
        ui.move_mouse([50.0 + i as f32 * 3.0, 80.0 + i as f32]);
    });
    count("a window being dragged", 200, &mut |ui, i| {
        let x = 60.0 + (i as f32 * 0.1).sin() * 30.0;
        match i {
            0 => ui.move_mouse([60.0, 30.0]),
            1 => ui.press(MouseButton::Left),
            199 => ui.release(MouseButton::Left),
            _ => ui.move_mouse([x, 30.0]),
        }
    });
    count("a turning mouse wheel", 100, &mut |ui, i| {
        if i == 0 {
            ui.move_mouse([100.0, 280.0]);
        } else if i % 10 == 0 {
            ui.wheel([0.0, if i % 20 == 0 { 1.0 } else { -1.0 }]);
        }
    });

    editing_hebrew_does_not_allocate();
    values_do_not_allocate();
    tables_do_not_allocate();
    docking_does_not_allocate();
    viewports_do_not_allocate();
    looks_do_not_allocate();
}

fn build_docking(ui: &mut Ui) {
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
        let mut window = ui
            .window(name)
            .default_pos([400.0, 100.0])
            .default_size([200.0, 150.0])
            .open(&mut open);
        if matches!(name, "Tools" | "Colors") {
            window = window.default_dock(Id::new("floating"));
        }
        window.show(|ui| ui.button("Button"));
    }
}

fn docking_does_not_allocate() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    let mut count = |what: &str, act: &mut dyn FnMut(&mut Harness, usize)| {
        const FRAMES: usize = 120;
        for i in 0..FRAMES * 2 {
            act(&mut ui, i % FRAMES);
            ui.frame(build_docking);
        }
        let before = COUNT.load(Ordering::Relaxed);
        for i in 0..FRAMES {
            act(&mut ui, i);
            ui.frame(build_docking);
        }
        let count = COUNT.load(Ordering::Relaxed) - before;
        assert_eq!(count, 0, "{count} allocations with {what}");
    };
    count("docked windows", &mut |_, _| {});
    count("a moving mouse over docked windows", &mut |ui, i| {
        ui.move_mouse([10.0 + i as f32 * 5.0, 11.0 + (i % 20) as f32]);
    });
    count(
        "a floating group over places to dock it",
        &mut |ui, i| match i {
            0 => ui.move_mouse([560.0, 111.0]),
            1 => ui.press(MouseButton::Left),
            // Back where it was, and not in one of these places.
            118 => ui.move_mouse([560.0, 111.0]),
            119 => ui.release(MouseButton::Left),
            _ => ui.move_mouse([560.0 - (i % 60) as f32 * 5.0, 180.0]),
        },
    );
    count("a line between docked windows", &mut |ui, i| match i {
        0 => ui.move_mouse([240.0, 300.0]),
        1 => ui.press(MouseButton::Left),
        118 => ui.move_mouse([240.0, 300.0]),
        119 => ui.release(MouseButton::Left),
        _ => ui.move_mouse([240.0 + (i % 40) as f32, 300.0]),
    });
}

fn build_looks(ui: &mut Ui) {
    let stops = [
        (0.0, Color::WHITE),
        (0.3, Color::BLACK),
        (1.0, Color::WHITE),
    ];
    for i in 0..3 {
        let name = ["One", "Two", "Three"][i];
        let pos = vec2(20.0 + i as f32 * 180.0, 20.0 + i as f32 * 60.0);
        let window = ui.window(name).default_pos(pos);
        window.default_size([260.0, 400.0]).show(|ui| {
            ui.collapsing_header("Header", |ui| {
                ui.tree_node("Node", |ui| ui.text("Content"));
                ui.button("Button");
            });
            ui.checkbox("Checkbox", &mut (ui.frame_count() % 40 < 20));
            ui.combo("Combo", "\u{1f44d}")
                .show(|ui| ui.text("\u{1f680}"));
            ui.tab_bar("tabs").show(|ui| {
                ui.tab("Tab").show(|ui| ui.text("a"));
                ui.tab("Other").show(|ui| ui.text("b"));
            });
            let center = ui.cursor_pos() + vec2(40.0, 40.0);
            let mut p = ui.draw_list();
            p.circle(center, 30.0)
                .shadow(Shadow::new(Color::BLACK, 12.0));
            p.circle(center, 30.0)
                .fill(Gradient::radial(center, 30.0, &stops));
            p.text(center, "Text")
                .fill(Gradient::linear(center, center + vec2(30.0, 0.0), &stops));
        });
    }
}

/// The default style, with text for the stripes of the screen.
fn looks_do_not_allocate() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    *ui.ctx.style_mut() = Style::dark();
    ui.ctx.set_renderer(RendererCapabilities {
        dual_source_blending: true,
        max_texture_size: 4096,
    });
    ui.ctx.set_subpixels(Subpixels::Rgb);
    let mut count = |what: &str, act: &mut dyn FnMut(&mut Harness, usize)| {
        for i in 0..240 {
            act(&mut ui, i);
            ui.frame(build_looks);
        }
        let before = COUNT.load(Ordering::Relaxed);
        for i in 0..240 {
            act(&mut ui, i);
            ui.frame(build_looks);
        }
        let count = COUNT.load(Ordering::Relaxed) - before;
        assert_eq!(count, 0, "{count} allocations with {what}");
    };
    count("the default style", &mut |_, _| {});
    count("changing colors", &mut |ui, i| {
        ui.move_mouse([30.0 + i as f32 * 2.0, 40.0 + i as f32 * 1.5]);
    });
    let click_every = |pos: [f32; 2], frames: usize| {
        move |ui: &mut Harness, i: usize| match i % frames {
            0 => ui.move_mouse(pos),
            1 => ui.press(MouseButton::Left),
            2 => ui.release(MouseButton::Left),
            _ => {}
        }
    };
    count(
        "a header that folds and unfolds",
        &mut click_every([450.0, 185.0], 30),
    );
    count(
        "a popup that comes and goes",
        &mut click_every([450.0, 245.0], 30),
    );
}

/// Two windows docked outside of the application's window, and one with a menu that sticks out.
fn viewports_do_not_allocate() {
    let build = |ui: &mut Ui| {
        build_docking(ui);
        for (i, name) in ["Outside", "Next to it"].into_iter().enumerate() {
            let window = ui
                .window(name)
                .default_pos([1000.0, 40.0 + i as f32 * 300.0]);
            window.default_size([240.0, 200.0]).show(|ui| {
                ui.button("Button");
                ui.combo("List", "Entry").show(|ui| ui.text("Entry"));
            });
        }
    };
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    let rect = Rect::from_min_size([-200.0, -200.0], [1920.0, 1080.0]);
    ui.ctx.set_viewports_supported(true);
    ui.ctx.set_monitors([Monitor {
        rect,
        work_rect: rect,
        scale: 1.25,
        subpixels: Subpixels::Unknown,
    }]);
    ui.settle(build);
    ui.click([1020.0, 95.0], build);
    let mut count = |what: &str, act: &mut dyn FnMut(&mut Harness, usize)| {
        // The buffers get as large as they need to be.
        for i in 0..200 {
            act(&mut ui, i);
            ui.frame(build);
        }
        assert!(ui.ctx.output().viewports.len() >= 2);
        let before = COUNT.load(Ordering::Relaxed);
        for i in 0..200 {
            act(&mut ui, i);
            ui.frame(build);
        }
        let count = COUNT.load(Ordering::Relaxed) - before;
        assert_eq!(count, 0, "{count} allocations with {what}");
    };
    count("windows outside", &mut |_, _| {});
    count("a moving mouse over windows outside", &mut |ui, i| {
        ui.move_mouse([1010.0 + (i % 100) as f32, 60.0 + (i % 150) as f32]);
    });
    count("a window outside being dragged", &mut |ui, i| match i {
        0 => ui.move_mouse([1100.0, 350.0]),
        1 => ui.press(MouseButton::Left),
        199 => ui.release(MouseButton::Left),
        _ => ui.move_mouse([1100.0 + (i % 50) as f32, 350.0 + (i % 40) as f32]),
    });
}

fn build_table(ui: &mut Ui) {
    let columns = [
        Column::new("Name").fit().default_sort(),
        Column::new("Number").align_right(),
        Column::new("Angled").fit().angled(),
        Column::new("Hidden").hidden(),
    ];
    ui.window("Table")
        .pos([10.0, 10.0])
        .size([380.0, 580.0])
        .show(|ui| {
            for name in ["First", "Second"] {
                ui.table(name, &columns)
                    .borders()
                    .striped()
                    .resizable()
                    .reorderable()
                    .hideable()
                    .sortable()
                    .scroll_y()
                    .size([0.0, 260.0])
                    .headers()
                    .show(|ui| {
                        ui.table_sort_changed();
                        let mut clipper = ui.clipper(1000);
                        while let Some(rows) = clipper.step(ui) {
                            for row in rows {
                                ui.with_id(row, |ui| {
                                    ui.next_column();
                                    Selectable::new("Row")
                                        .flags(SelectableFlags::SPAN_ALL_COLUMNS)
                                        .show(ui);
                                    ui.next_column();
                                    ui.text_fmt(format_args!("{}", row % 10));
                                    ui.next_column();
                                    ui.small_button("x");
                                    ui.next_column();
                                    ui.table("Inner", 2).borders().show(|ui| {
                                        ui.next_column();
                                        ui.text("a");
                                    });
                                });
                            }
                        }
                    });
            }
        });
}

fn tables_do_not_allocate() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    let mut count = |what: &str, act: &mut dyn FnMut(&mut Harness, usize)| {
        const FRAMES: usize = 120;
        for i in 0..FRAMES {
            act(&mut ui, i);
            ui.frame(build_table);
        }
        let before = COUNT.load(Ordering::Relaxed);
        for i in 0..FRAMES {
            act(&mut ui, i);
            ui.frame(build_table);
        }
        let count = COUNT.load(Ordering::Relaxed) - before;
        assert_eq!(count, 0, "{count} allocations with {what}");
    };
    count("tables", &mut |_, _| {});
    count("a moving mouse over tables", &mut |ui, i| {
        ui.move_mouse([30.0 + i as f32 * 2.0, 40.0 + i as f32 * 4.0]);
    });
    count("a table being scrolled", &mut |ui, i| {
        if i == 0 {
            ui.move_mouse([100.0, 200.0]);
        } else if i % 10 == 0 {
            ui.wheel([0.0, if i <= 60 { -1.0 } else { 1.0 }]);
        }
    });
    count("a header being clicked", &mut |ui, i| {
        match i % 10 {
            0 => ui.move_mouse([40.0, 105.0]),
            4 => ui.press(MouseButton::Left),
            6 => ui.release(MouseButton::Left),
            _ => {}
        };
    });
}

fn values_do_not_allocate() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    let mut values = Values {
        number: 0.5,
        numbers: [1, 2, 3],
        text: "Some text".into(),
        lines: "One\nTwo\nThree".into(),
        color: Color::rgb(0.2, 0.5, 0.8),
        choice: 1,
        selection: Selection::new(),
    };
    let mut count = |what: &str, act: &mut dyn FnMut(&mut Harness, usize)| {
        const FRAMES: usize = 120;
        for i in 0..FRAMES {
            act(&mut ui, i);
            ui.frame(|ui| build_values(ui, &mut values));
        }
        let before = COUNT.load(Ordering::Relaxed);
        for i in 0..FRAMES {
            act(&mut ui, i);
            ui.frame(|ui| build_values(ui, &mut values));
        }
        let count = COUNT.load(Ordering::Relaxed) - before;
        assert_eq!(count, 0, "{count} allocations with {what}");
    };
    count("values", &mut |_, _| {});
    count("a moving mouse over values", &mut |ui, i| {
        ui.move_mouse([60.0, 60.0 + i as f32 * 4.0]);
    });
    count("a slider being dragged", &mut |ui, i| match i {
        0 => ui.move_mouse([60.0, 68.0]),
        1 => ui.press(MouseButton::Left),
        119 => ui.release(MouseButton::Left),
        // From one end to the other and back, so that the same numbers come again.
        _ => ui.move_mouse([60.0 + (i % 40) as f32 * 4.0, 68.0]),
    });
    count("a text being edited", &mut |ui, i| match i {
        0 => ui.move_mouse([60.0, 149.0]),
        1 => ui.press(MouseButton::Left),
        2 => ui.release(MouseButton::Left),
        _ => {}
    });
    count("the keyboard moving around", &mut |ui, i| {
        if i == 0 {
            ui.key(Key::Escape);
        } else if i % 4 == 0 {
            ui.key(if i < 60 { Key::DownArrow } else { Key::UpArrow });
        }
    });
    count("an open menu", &mut |ui, i| match i {
        0 => ui.move_mouse([30.0, 44.0]),
        1 => ui.press(MouseButton::Left),
        2 => ui.release(MouseButton::Left),
        10 => ui.move_mouse([40.0, 90.0]),
        110 => ui.key(Key::Escape),
        112 => ui.key(Key::Escape),
        _ => {}
    });
    count("a list being scrolled", &mut |ui, i| {
        if i == 0 {
            ui.move_mouse([100.0, 500.0]);
        } else if i % 10 == 0 {
            ui.wheel([0.0, if i <= 60 { -1.0 } else { 1.0 }]);
        }
    });
}

/// Text in both directions, which has more to find out about the cursor and the selection.
fn editing_hebrew_does_not_allocate() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    let text = "abc שלום עולם def, שלום עולם 123 and more of it\nשלום";
    let (mut line, mut lines) = (text.replace('\n', " "), text.to_owned());
    let mut build = |ui: &mut Ui| {
        let window = ui.window("w").pos([0.0, 0.0]).size([260.0, 300.0]);
        window.show(|ui| {
            ui.input_text("##line", &mut line);
            InputText::new("##lines", &mut lines)
                .multiline([240.0, 120.0])
                .word_wrap()
                .show(ui);
        });
    };
    for y in [45.0, 80.0] {
        ui.sleep(1.0);
        ui.click([60.0, y], &mut build);
        for _ in 0..4 {
            ui.key(Modifiers::SHIFT + Key::RightArrow);
            ui.settle_for(2, &mut build);
        }
        // The cursor blinks meanwhile.
        ui.settle_for(100, &mut build);
        let before = COUNT.load(Ordering::Relaxed);
        ui.settle_for(100, &mut build);
        let count = COUNT.load(Ordering::Relaxed) - before;
        assert_eq!(count, 0, "{count} allocations in the input at {y}");
    }
}
