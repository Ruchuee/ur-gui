//! The demo as a whole: it looks right, sleeps when untouched, and survives being used.

use std::path::Path;

use ur_gui::Repaint;
use ur_gui::input::MouseButton;
use ur_gui::math::vec2;
use ur_gui_demo::Demo;
use ur_gui_test::{Harness, Tolerance, assert_golden};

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

/// Clicks, drags and scrolls all over the place. Debug assertions would notice inconsistencies.
#[test]
fn survives_random_use() {
    let mut demo = Demo::new();
    let mut ui = Harness::new(SIZE, 1.25);
    // A simple generator, so that every run is the same.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = move |below: u32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 33) as u32 % below
    };
    for _ in 0..4000 {
        match random(12) {
            0..=4 => ui.move_mouse(vec2(random(950) as f32 - 20.0, random(720) as f32 - 20.0)),
            5..=6 => ui.press(MouseButton::Left),
            7..=8 => ui.release(MouseButton::Left),
            9 => ui.wheel([0.0, random(5) as f32 - 2.0]),
            10 => ui.press(MouseButton::Right),
            _ => ui.release(MouseButton::Right),
        }
        demo.configure(&mut ui.ctx);
        ui.frame(|ui| demo.show(ui));
    }
    // It still comes to rest, unless the animation was turned on.
    let settings = ui.ctx.save_settings();
    let mut other = Harness::new(SIZE, 1.25);
    other.ctx.load_settings(&settings);
    let mut demo = Demo::new();
    other.settle(|ui| demo.show(ui));
    assert_eq!(other.ctx.save_settings(), settings);
}
