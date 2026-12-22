//! Builds the same user interfaces with ur-gui and with Dear ImGui, and prints how long a frame
//! takes on the CPU. See `docs/performance.md`.
//!
//! ```sh
//! ./scripts/fetch-upstream.sh
//! cargo run --release --manifest-path bench/Cargo.toml
//! ```
//!
//! With `PROFILE=plain` or `PROFILE=default`, a scene is only drawn with ur-gui, in the style of Dear
//! ImGui or in the default one, for as long as a profiler needs to find out where the time goes:
//!
//! ```sh
//! PROFILE=plain perf record bench/target/release/ur-gui-bench widgets
//! ```

use std::ffi::c_int;
use std::time::{Duration, Instant};

use ur_gui::math::Dir;
use ur_gui::style::Style;
use ur_gui::{Context, ProgressBar, Selectable, Ui};
use ur_gui_test::fonts::load_fonts;

unsafe extern "C" {
    fn imgui_init();
    fn imgui_frame(scene: c_int, vertices: *mut c_int, commands: *mut c_int);
}

type Scene = fn(&mut Ui);

/// How often the two libraries take turns, so that a change of the processor's clock rate affects
/// both.
const ROUNDS: usize = 8;
/// The time spent on a library before it is the other one's turn.
const TURN: Duration = Duration::from_millis(150);

fn main() {
    // SAFETY: called once and on this thread only, as are the frames.
    unsafe { imgui_init() };
    // The same as what Dear ImGui draws, and with the shadows and round corners of the default style.
    let mut contexts = [Style::imgui_dark(), Style::dark()].map(|style| {
        let mut ctx = Context::new();
        load_fonts(ctx.fonts());
        ctx.set_display([1600.0, 1000.0], 1.0);
        ctx.config_mut().highlight_id_conflicts = false;
        *ctx.style_mut() = style;
        ctx
    });
    let mut time = Duration::ZERO;

    println!("Time of a frame, with vertices and draw commands:\n");
    println!(
        "{:<10} {:>32} {:>32} {:>8} {:>32}",
        "", "Dear ImGui", "ur-gui", "ratio", "default style"
    );
    let scenes: [(&str, Scene); 8] = [
        ("widgets", widgets),
        ("windows", windows),
        ("clipped", clipped),
        ("text", text),
        ("values", values),
        ("table", table),
        ("docked", docked),
        ("properties", properties),
    ];
    // Only the scenes given as arguments, or all.
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    for (i, (name, scene)) in scenes.into_iter().enumerate() {
        if !wanted.is_empty() && !wanted.iter().any(|w| w == name) {
            continue;
        }
        if let Some(only) = std::env::var_os("PROFILE") {
            let ctx = &mut contexts[usize::from(only == "default")];
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(3) {
                time += Duration::from_micros(16_667);
                ctx.set_time(time);
                ctx.frame(scene);
            }
            continue;
        }
        let (mut vertices, mut commands) = (0, 0);
        let (mut theirs, mut ours) = (Vec::new(), [Vec::new(), Vec::new()]);
        for _ in 0..ROUNDS {
            measure(&mut theirs, || {
                // SAFETY: as above. The pointers are valid during the call.
                unsafe { imgui_frame(i as c_int, &mut vertices, &mut commands) };
            });
            for (ctx, times) in contexts.iter_mut().zip(&mut ours) {
                measure(times, || {
                    time += Duration::from_micros(16_667);
                    ctx.set_time(time);
                    ctx.frame(scene);
                });
            }
        }
        let theirs = typical(theirs);
        let ours = ours.map(typical);
        let show = |time: Duration, vertices: usize, commands: usize| {
            format!(
                "{:>8.1} µs {vertices:>7} v {commands:>4} c",
                time.as_secs_f64() * 1e6
            )
        };
        let show_ours = |i: usize| {
            let data = &contexts[i].output().draw_data;
            let commands = data.lists().iter().map(|l| l.commands.len());
            show(ours[i], data.total_vertices(), commands.sum())
        };
        println!(
            "{name:<10} {:>32} {:>32} {:>8.2} {:>32}",
            show(theirs, vertices as usize, commands as usize),
            show_ours(0),
            ours[0].as_secs_f64() / theirs.as_secs_f64(),
            show_ours(1),
        );
    }
}

/// Notes how long frames take.
fn measure(times: &mut Vec<Duration>, mut frame: impl FnMut()) {
    // Everything is allocated and all glyphs are there after this.
    (0..20).for_each(|_| frame());
    let start = Instant::now();
    while start.elapsed() < TURN {
        let start = Instant::now();
        frame();
        times.push(start.elapsed());
    }
}

/// The time that a tenth of all frames stay below. What makes frames take longer than that is
/// other programs, and would only be noise.
fn typical(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[times.len() / 10]
}

/// Many visible widgets.
fn widgets(ui: &mut Ui) {
    let window = ui.window("Widgets").pos([10.0, 10.0]);
    window.size([1500.0, 980.0]).show(|ui| {
        for i in 0..30 {
            ui.with_id(i, |ui| {
                ui.text("Row");
                ui.same_line();
                ui.button("Button");
                ui.same_line();
                ui.checkbox("Checkbox", &mut true);
                ui.same_line();
                ui.radio_button("One", true);
                ui.same_line();
                ui.radio_button("Two", false);
                ui.same_line();
                ProgressBar::new(0.4)
                    .size([200.0, 0.0])
                    .overlay("")
                    .show(ui);
                ui.same_line();
                ui.small_button("Small");
            });
        }
    });
}

/// Many windows with little in them.
fn windows(ui: &mut Ui) {
    use std::fmt::Write;
    let mut name = String::new();
    for i in 0..100 {
        name.clear();
        write!(name, "Window {i}").unwrap();
        let pos = [
            10.0 + (i % 10) as f32 * 158.0,
            10.0 + (i / 10) as f32 * 98.0,
        ];
        ui.window(&name).pos(pos).size([150.0, 90.0]).show(|ui| {
            ui.text("Text");
            ui.button("Button");
        });
    }
}

/// 48 windows, three to a place.
fn docked(ui: &mut Ui) {
    use std::fmt::Write;
    let mut name = String::new();
    ui.main_dock_space()
        .default_layout(|dock| {
            for column in 0..4 {
                let mut area = dock.center();
                if column < 3 {
                    area = dock.split(Dir::Left, 1.0 / (4 - column) as f32);
                }
                for row in 0..4 {
                    let mut place = area;
                    if row < 3 {
                        place = dock.split_area(area, Dir::Up, 1.0 / (4 - row) as f32);
                    }
                    for tab in 0..3 {
                        dock.add(place, &format!("Docked {}", (column * 4 + row) * 3 + tab));
                    }
                }
            }
        })
        .show();
    for i in 0..48 {
        name.clear();
        write!(name, "Docked {i}").unwrap();
        ui.window(&name).show(|ui| {
            ui.text("Text");
            ui.button("Button");
        });
    }
}

/// Many widgets of which nearly all are out of sight.
fn clipped(ui: &mut Ui) {
    let window = ui.window("Clipped").pos([10.0, 10.0]);
    window.size([400.0, 900.0]).show(|ui| {
        for i in 0..5000 {
            ui.with_id(i, |ui| ui.button("Button"));
        }
    });
}

/// A long list of properties, of which most are out of sight.
fn properties(ui: &mut Ui) {
    let window = ui.window("Properties").pos([10.0, 10.0]);
    window.size([400.0, 900.0]).show(|ui| {
        for i in 0..500 {
            ui.with_id(i, |ui| ui.drag("Position", &mut [0.1_f32, 0.5, 0.9]));
        }
    });
}

/// A window full of text.
fn text(ui: &mut Ui) {
    let window = ui.window("Text").pos([10.0, 10.0]);
    window.size([1500.0, 980.0]).show(|ui| {
        for i in 0..45 {
            ui.text_fmt(format_args!(
                "{i:04}: The quick brown fox jumps over the lazy dog, and then it does so once \
                 more, just to be sure of it."
            ));
        }
    });
}

/// A long table with all the usual features, of which some hundred cells can be seen.
fn table(ui: &mut Ui) {
    const NAMES: [&str; 10] = [
        "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten",
    ];
    let window = ui.window("Table").pos([10.0, 10.0]);
    window.size([1500.0, 980.0]).show(|ui| {
        ui.table("table", &NAMES)
            .borders()
            .striped()
            .resizable()
            .reorderable()
            .hideable()
            .scroll_y()
            .headers()
            .show(|ui| {
                let mut clipper = ui.clipper(100_000);
                while let Some(rows) = clipper.step(ui) {
                    for row in rows {
                        for column in 0..10 {
                            ui.next_column();
                            ui.text_fmt(format_args!("Cell {column},{row}"));
                        }
                    }
                }
            });
    });
}

thread_local! {
    /// It belongs to the application, and is not made anew in each frame.
    static INPUT: std::cell::RefCell<String> = "Some text".to_owned().into();
}

/// Widgets with a value that can be changed.
fn values(ui: &mut Ui) {
    let window = ui.window("Values").pos([10.0, 10.0]);
    window.size([1500.0, 980.0]).show(|ui| {
        ui.with_item_width(180.0, |ui| {
            for i in 0..35 {
                ui.with_id(i, |ui| {
                    ui.slider("Slider", &mut 0.4_f32, 0.0..=1.0);
                    ui.same_line();
                    ui.drag("Drag", &mut [0.1_f32, 0.5, 0.9]);
                    ui.same_line();
                    INPUT.with_borrow_mut(|text| ui.input_text("Text", text));
                    ui.same_line();
                    ui.combo_index("Combo", &mut 1, &["One", "Two"]);
                    ui.same_line();
                    let selectable = Selectable::new("Selectable").selected(i % 3 == 0);
                    selectable.size([80.0, 0.0]).show(ui);
                    ui.same_line();
                    ui.tree_node("Tree", |_| {});
                });
            }
        });
    });
}
