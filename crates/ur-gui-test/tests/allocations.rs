//! A frame that shows the same as the last one must not allocate memory.
//!
//! In a file of its own, because the allocator is that of the whole program, and everything in
//! one test, because tests run at the same time.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use ur_gui::input::{Key, Modifiers, MouseButton, Route};
use ur_gui::math::{Color, Dir, vec2};
use ur_gui::style::{Col, StyleVar};
use ur_gui::{Button, ChildFlags, HoveredFlags, ProgressBar, Ui};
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

#[test]
fn a_steady_frame_does_not_allocate() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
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
}
