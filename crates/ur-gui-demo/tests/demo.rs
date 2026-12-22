//! The demo as a whole: it looks right, sleeps when untouched, and survives being used.

use std::path::Path;

use ur_gui::draw::{ScissorRect, Subpixels};
use ur_gui::input::{Key, Modifiers, MouseButton};
use ur_gui::math::{Rect, vec2};
use ur_gui::{Monitor, Repaint};
use ur_gui_demo::Demo;
use ur_gui_test::{Harness, Image, Tolerance, assert_golden};

const SIZE: [f32; 2] = [900.0, 680.0];

#[test]
fn looks_as_before() {
    let mut demo = Demo::new();
    let mut ui = Harness::new(SIZE, 1.0);
    demo.configure(&mut ui.ctx);
    ui.settle(|ui| demo.show(ui));
    // The counter in the overlay would differ whenever a frame more or less is needed.
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let image = ui.image([70, 78, 90, 255]);
    assert_golden(&directory, "demo", &image, Tolerance::SAME_RENDERER);
}

#[test]
fn sleeps_when_untouched() {
    let mut demo = Demo::new();
    let mut ui = Harness::new(SIZE, 1.0);
    demo.configure(&mut ui.ctx);
    let frames = ui.settle(|ui| demo.show(ui));
    assert!(frames < 10, "{frames}");
    ui.sleep(60.0);
    ui.settle(|ui| demo.show(ui));
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
}

const KEYS: [Key; 18] = [
    Key::Tab,
    Key::LeftArrow,
    Key::RightArrow,
    Key::UpArrow,
    Key::DownArrow,
    Key::PageUp,
    Key::PageDown,
    Key::Home,
    Key::End,
    Key::Delete,
    Key::Backspace,
    Key::Space,
    Key::Enter,
    Key::Escape,
    Key::LeftAlt,
    Key::A,
    Key::V,
    Key::Z,
];

const TEXTS: [&str; 6] = ["1", "2.5", "-", "word ", "é", "日本"];

/// With seeds from here on, the mouse goes far beyond the application's window.
const OUTSIDE: u64 = 1000;

/// Clicks, drags, scrolls and types all over the place. Debug assertions would notice
/// inconsistencies.
fn use_at_random(section: Option<&'static str>, seed: u64) {
    use_at_random_with(seed, 3000, |demo| {
        if let Some(section) = section {
            demo.open_section(section);
        }
    });
}

fn use_at_random_with(seed: u64, steps: usize, open: impl Fn(&mut Demo)) {
    use_at_random_in(seed, steps, || Harness::new(SIZE, 1.25), open, |_| {});
}

fn use_at_random_in(
    seed: u64,
    steps: usize,
    harness: impl Fn() -> Harness,
    open: impl Fn(&mut Demo),
    mut look: impl FnMut(&Harness),
) {
    let mut demo = Demo::new();
    let mut ui = harness();
    // How far the mouse may go beyond the window.
    let margin = if seed >= OUTSIDE { 400 } else { 20 };
    // A simple generator, so that every run is the same.
    let mut state = 0x2545_f491_4f6c_dd1d_u64 ^ seed;
    let mut random = move |below: u32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 33) as u32 % below
    };
    for step in 0..steps {
        if step % 500 == 0 {
            open(&mut demo);
        }
        match random(20) {
            0..=6 => ui.move_mouse(vec2(
                random(910 + margin * 2) as f32 - margin as f32,
                random(680 + margin * 2) as f32 - margin as f32,
            )),
            7..=8 => ui.press(MouseButton::Left),
            9..=10 => ui.release(MouseButton::Left),
            11 => ui.wheel([0.0, random(5) as f32 - 2.0]),
            12 => ui.press(MouseButton::Right),
            13 => ui.release(MouseButton::Right),
            14 => ui.type_text(TEXTS[random(TEXTS.len() as u32) as usize]),
            15 => ui.sleep(0.3),
            _ => {
                let key = KEYS[random(KEYS.len() as u32) as usize];
                let modifiers = match random(8) {
                    0 => Modifiers::CTRL,
                    1 => Modifiers::SHIFT,
                    2 => Modifiers::CTRL | Modifiers::SHIFT,
                    3 => Modifiers::ALT,
                    _ => Modifiers::empty(),
                };
                ui.key(modifiers + key);
            }
        }
        demo.configure(&mut ui.ctx);
        ui.ctx.config_mut().track_changes = true;
        ui.frame(|ui| demo.show(ui));
        look(&ui);
    }
    // It still comes to rest, unless the animation was turned on.
    let settings = ui.ctx.save_settings();
    let mut other = harness();
    other.ctx.load_settings(&settings);
    // How far a window can go depends on the height of its title bar, and on whether it is moved by
    // that.
    *other.ctx.style_mut() = ui.ctx.style().clone();
    other.ctx.config_mut().clone_from(ui.ctx.config());
    let mut demo = Demo::new();
    other.settle(|ui| demo.show(ui));
    assert_eq!(other.ctx.save_settings(), settings);
}

/// The same with windows that can leave the application's window, to monitors with different scales.
fn use_outside_at_random(seed: u64, open: impl Fn(&mut Demo)) {
    let harness = || {
        let mut ui = Harness::new(SIZE, 1.25);
        ui.ctx.set_viewports_supported(true);
        let place = |x: f32, scale| {
            let rect = Rect::from_min_size([x, -500.0], [1100.0, 1700.0]);
            Monitor {
                rect,
                work_rect: rect,
                scale,
                subpixels: Subpixels::Unknown,
            }
        };
        ui.ctx
            .set_monitors([place(-500.0, 1.25), place(600.0, 2.0)]);
        ui
    };
    use_at_random_in(OUTSIDE + seed, 3000, harness, open, |_| {});
}

#[test]
fn survives_random_use_outside() {
    use_outside_at_random(0, |demo| demo.open_section("Popups and tooltips"));
}

#[test]
fn survives_random_use_of_values_outside() {
    use_outside_at_random(1, |demo| demo.open_section("Numbers, text and colors"));
}

#[test]
fn survives_random_docking_outside() {
    use_outside_at_random(2, |demo| demo.open_dock_space(false));
    use_outside_at_random(3, |demo| demo.open_documents());
}

#[test]
fn survives_random_use() {
    use_at_random(None, 0);
}

#[test]
fn survives_random_use_of_values() {
    use_at_random(Some("Numbers, text and colors"), 1);
}

#[test]
fn survives_random_use_of_lists() {
    use_at_random(Some("Lists, trees and tabs"), 2);
}

#[test]
fn survives_random_use_of_popups() {
    use_at_random(Some("Popups and tooltips"), 3);
}

#[test]
fn survives_random_use_of_the_rest() {
    use_at_random(Some("Configuration"), 4);
    use_at_random(Some("Layout and scrolling"), 5);
}

#[test]
fn survives_random_use_of_widgets() {
    use_at_random(Some("Basic widgets"), 9);
    use_at_random(Some("Drawing and animation"), 10);
}

#[test]
fn survives_random_use_of_inputs() {
    use_at_random(Some("Mouse, keyboard and focus"), 11);
}

#[test]
fn survives_random_use_of_the_debug_window() {
    use_at_random_with(12, 1500, Demo::open_debug_window);
}

#[test]
fn survives_random_use_of_the_debug_window_outside() {
    use_outside_at_random(13, Demo::open_debug_window);
}

#[test]
fn survives_random_use_of_the_style_editor() {
    use_at_random_with(14, 1500, Demo::open_style_editor);
}

#[test]
fn survives_random_use_of_examples() {
    use_at_random_with(15, 3000, Demo::open_examples);
}

/// Only what is in the settings of the application is needed to have everything back.
fn use_docking_at_random(seed: u64, open: impl Fn(&mut Demo)) {
    use_at_random_with(seed, 3000, open);
}

#[test]
fn survives_random_docking() {
    use_docking_at_random(6, |demo| demo.open_dock_space(false));
}

#[test]
fn survives_random_docking_everywhere() {
    use_docking_at_random(7, |demo| demo.open_dock_space(true));
}

#[test]
fn survives_random_docking_of_documents() {
    use_docking_at_random(8, Demo::open_documents);
}

/// Every kind of table by itself, since there is not enough space for more of them. In parts that
/// can run at the same time.
fn use_tables_at_random(part: usize) {
    for (i, name) in Demo::TABLES.into_iter().enumerate() {
        if i % 4 == part {
            use_at_random_with(100 + i as u64, 1500, |demo| demo.open_table(name));
        }
    }
}

#[test]
fn survives_random_use_of_tables_1() {
    use_tables_at_random(0);
}

#[test]
fn survives_random_use_of_tables_2() {
    use_tables_at_random(1);
}

#[test]
fn survives_random_use_of_tables_3() {
    use_tables_at_random(2);
}

#[test]
fn survives_random_use_of_tables_4() {
    use_tables_at_random(3);
}

/// All that is in the demo, as text.
#[test]
fn everything_can_be_shown_at_once() {
    let mut demo = Demo::new();
    let mut ui = Harness::new(SIZE, 1.0);
    let mut text = String::new();
    for section in Demo::SECTIONS {
        demo.open_section(section);
        ui.frame(|ui| demo.show(ui));
    }
    // All rows of an open table are part of the text, which is too much for a million of them.
    for table in Demo::TABLES {
        if table == "Vertical scrolling" {
            continue;
        }
        demo.open_table(table);
        ui.frame(|ui| demo.show(ui));
    }
    ui.settle(|ui| demo.show(ui));
    ui.frame(|ui| text = ui.capture_text(true, |ui| demo.show(ui)).1.unwrap());
    for part in ["### Popups and tooltips ###", "> Tabs", "> A million lines"] {
        assert!(text.contains(part), "{part}");
    }
    assert!(
        !text.contains("Line 999"),
        "nobody wants to read all of that"
    );
    ui.settle(|ui| demo.show(ui));
}

/// Compares each picture with the last one, to see whether they only differ where that is said.
fn changes_at_random(section: &'static str, seed: u64) {
    const BACKGROUND: [u8; 4] = [70, 78, 90, 255];
    let mut last: Option<Image> = None;
    let (mut frames, mut still_frames, mut drawn) = (0, 0, 0.0);
    let look = |ui: &Harness| {
        let data = &ui.ctx.output().draw_data;
        let changes = data.changes();
        let image = ui.image(BACKGROUND);
        let last = last.replace(image.clone());
        frames += 1;
        let Some(last) = last.filter(|_| !changes.is_everything()) else {
            drawn += 1.0;
            return;
        };
        still_frames += usize::from(changes.is_nothing());
        let areas = changes.areas().iter().map(|&area| {
            data.scissor(area)
                .expect("an area is outside of the picture")
        });
        let areas: Vec<_> = areas.collect();
        for (i, (now, before)) in image.pixels.iter().zip(&last.pixels).enumerate() {
            let (x, y) = (i as u32 % image.width, i as u32 / image.width);
            let is_inside = |area: &ScissorRect| {
                (area.x..area.x + area.width).contains(&x)
                    && (area.y..area.y + area.height).contains(&y)
            };
            assert!(
                now == before || areas.iter().any(is_inside),
                "({x}, {y}) has changed in frame {frames}, but not according to {areas:?}"
            );
        }
        let pixels: u32 = areas.iter().map(|area| area.width * area.height).sum();
        drawn += f64::from(pixels) / image.pixels.len() as f64;
    };
    // Fewer than usual, since drawing all of it takes long without a GPU.
    let harness = || Harness::new([600.0, 450.0], 1.25);
    use_at_random_in(seed, 150, harness, |demo| demo.open_section(section), look);
    let drawn = drawn / f64::from(frames);
    assert!(
        drawn < 0.6,
        "{drawn} of the picture had to be drawn on average"
    );
    println!("{section}: {drawn:.2} drawn on average, {still_frames} of {frames} frames the same");
}

#[test]
fn changes_are_known_for_widgets() {
    changes_at_random("Basic widgets", 20);
}

#[test]
fn changes_are_known_for_values() {
    changes_at_random("Numbers, text and colors", 21);
}

#[test]
fn changes_are_known_for_lists() {
    changes_at_random("Lists, trees and tabs", 22);
}

#[test]
fn changes_are_known_for_popups() {
    changes_at_random("Popups and tooltips", 23);
}

#[test]
fn changes_are_known_for_layout() {
    changes_at_random("Layout and scrolling", 24);
}

#[test]
fn changes_are_known_for_drawing() {
    changes_at_random("Drawing and animation", 25);
}
