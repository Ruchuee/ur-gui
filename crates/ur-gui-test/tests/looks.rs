//! Animations, and how text is smoothed. What it all looks like is in the golden images.

use std::cell::Cell;

use ur_gui::draw::{RendererCapabilities, Subpixels};
use ur_gui::input::MouseButton;
use ur_gui::math::{Color, Rect};
use ur_gui::style::{Col, Style};
use ur_gui::text::Antialiasing;
use ur_gui::{Easing, Monitor, ProgressBar, Repaint, Transition, Ui, ViewportId, WindowFlags};
use ur_gui_test::{Harness, Image};

const BLACK: [u8; 4] = [0, 0, 0, 255];

/// With the default style, which has animations.
fn animated(size: [f32; 2]) -> Harness {
    let mut ui = Harness::new(size, 1.0);
    *ui.ctx.style_mut() = Style::dark();
    ui
}

fn in_window(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.window("w")
        .pos([0.0, 0.0])
        .size([300.0, 300.0])
        .show(content);
}

fn brightness(image: &Image, [x, y]: [u32; 2]) -> u32 {
    image.get(x, y)[..3].iter().map(|&c| u32::from(c)).sum()
}

#[test]
fn colors_change_gradually() {
    let mut ui = animated([300.0, 300.0]);
    let build = |ui: &mut Ui| in_window(ui, |ui| _ = ui.button("Button"));
    ui.settle(build);
    // Inside of the button, next to its text.
    let at = [14, 40];
    let normal = brightness(&ui.image(BLACK), at);
    ui.move_mouse([40.0, 45.0]);
    let mut seen = Vec::new();
    while seen.is_empty() || ui.ctx.output().repaint == Repaint::Now {
        ui.frame(build);
        seen.push(brightness(&ui.image(BLACK), at));
        assert!(seen.len() < 30);
    }
    assert!(seen.is_sorted(), "{seen:?}");
    assert!((5..=10).contains(&seen.len()), "{seen:?}");
    let hovered = seen[seen.len() - 1];
    assert!(seen.iter().any(|&v| v > normal && v < hovered), "{seen:?}");
    // On the way back, it starts from where it is.
    ui.move_mouse([200.0, 200.0]);
    ui.settle(build);
    assert_eq!(brightness(&ui.image(BLACK), at), normal);
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
}

#[test]
fn without_durations_nothing_takes_time() {
    let count = |hover_duration: f32| {
        let mut ui = animated([300.0, 300.0]);
        ui.ctx.style_mut().hover_duration = hover_duration;
        let build = |ui: &mut Ui| in_window(ui, |ui| _ = ui.button("Button"));
        ui.settle(build);
        ui.move_mouse([40.0, 45.0]);
        ui.settle(build)
    };
    assert!(count(0.0) <= 3);
    assert!(count(0.5) > 25);
}

#[test]
fn content_of_a_tree_node_unfolds() {
    let mut ui = animated([300.0, 300.0]);
    // Where the item below the node is, and whether the content was there.
    let (below, had_content) = (Cell::new(0.0), Cell::new(false));
    let build = |ui: &mut Ui| {
        in_window(ui, |ui| {
            let content = ui.collapsing_header("Node", |ui| {
                for i in 0..4 {
                    ui.text_fmt(format_args!("Line {i}"));
                }
            });
            had_content.set(content.is_some());
            below.set(ui.cursor_pos().y);
            ui.text("Below");
        });
    };
    ui.settle(build);
    let closed = below.get();
    let click = |ui: &mut Harness| {
        ui.press(MouseButton::Left);
        ui.release(MouseButton::Left);
    };
    ui.move_mouse([100.0, 45.0]);
    ui.settle(build);
    click(&mut ui);
    let mut seen = Vec::new();
    for _ in 0..40 {
        ui.frame(build);
        seen.push(below.get());
    }
    let open = below.get();
    assert_eq!(open - closed, 4.0 * 23.0);
    assert!(seen.is_sorted(), "{seen:?}");
    assert!(seen.iter().filter(|&&y| y > closed && y < open).count() > 5);
    assert!(had_content.get());
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);

    // It takes the content a moment to be gone.
    click(&mut ui);
    let mut seen = Vec::new();
    while seen.is_empty() || ui.ctx.output().repaint == Repaint::Now {
        ui.frame(build);
        seen.push((below.get(), had_content.get()));
        assert!(seen.len() < 40);
    }
    assert!(seen.iter().filter(|(_, content)| *content).count() > 5);
    assert_eq!(seen.last(), Some(&(closed, false)));
    let heights = seen.iter().map(|(y, _)| -y);
    assert!(heights.is_sorted(), "{seen:?}");
}

#[test]
fn a_node_that_unfolds_covers_nothing() {
    let mut ui = animated([300.0, 300.0]);
    let clicks = Cell::new(0);
    let build = |ui: &mut Ui| {
        in_window(ui, |ui| {
            ui.tree_node("Node", |ui| {
                if ui.button("Hidden for now") {
                    clicks.set(100);
                }
            });
            if ui.button("Below") {
                clicks.set(clicks.get() + 1);
            }
        });
    };
    ui.settle(build);
    ui.click([40.0, 40.0], build);
    // Close it, and hit what comes up from below.
    ui.press(MouseButton::Left);
    ui.release(MouseButton::Left);
    ui.settle(build);
    ui.click([40.0, 62.0], build);
    assert_eq!(clicks.get(), 1);
}

#[test]
fn popups_can_be_used_while_they_appear() {
    let mut ui = animated([300.0, 300.0]);
    let chosen = Cell::new(false);
    let build = |ui: &mut Ui| {
        in_window(ui, |ui| {
            ui.combo("Combo", "...").show(|ui| {
                if ui.selectable("One", false) {
                    chosen.set(true);
                }
            });
        });
    };
    ui.settle(build);
    ui.move_mouse([60.0, 45.0]);
    ui.settle(build);
    ui.press(MouseButton::Left);
    ui.release(MouseButton::Left);
    // It is measured first, and can be seen from the second frame on.
    let at = [150, 80];
    let mut seen = Vec::new();
    while seen.is_empty() || ui.ctx.output().repaint == Repaint::Now {
        ui.frame(build);
        seen.push(ui.image(BLACK).get(at[0], at[1])[0]);
        assert!(seen.len() < 40);
    }
    let mut different = seen.clone();
    different.dedup();
    assert!(different.len() > 4, "{seen:?}");
    ui.key(ur_gui::input::Key::Escape);
    ui.settle(build);

    ui.press(MouseButton::Left);
    ui.release(MouseButton::Left);
    for _ in 0..3 {
        ui.frame(build);
    }
    ui.move_mouse([60.0, 78.0]);
    ui.frame(build);
    ui.press(MouseButton::Left);
    ui.release(MouseButton::Left);
    ui.frame(build);
    ui.frame(build);
    assert!(chosen.get());
}

#[test]
fn switches_and_marks_come_to_rest() {
    let mut ui = animated([300.0, 300.0]);
    let (on, checked, choice) = (Cell::new(false), Cell::new(false), Cell::new(0));
    let build = |ui: &mut Ui| {
        in_window(ui, |ui| {
            let mut value = on.get();
            ui.switch("Switch", &mut value);
            on.set(value);
            let mut value = checked.get();
            ui.checkbox("Checkbox", &mut value);
            checked.set(value);
            let mut value = choice.get();
            ui.radio_value("One", &mut value, 1);
            choice.set(value);
        });
    };
    ui.settle(build);
    let before = ui.image(BLACK);
    for y in [45.0, 76.0, 107.0] {
        ui.click([20.0, y], build);
    }
    assert!(on.get() && checked.get() && choice.get() == 1);
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
    ui.move_mouse([250.0, 250.0]);
    ui.settle(build);
    let after = ui.image(BLACK);
    // The same as if they had been like that from the start.
    let mut other = animated([300.0, 300.0]);
    other.move_mouse([250.0, 250.0]);
    other.settle(build);
    assert!(other.image(BLACK) == after);
    assert!(before != after);
}

#[test]
fn values_follow_their_easing() {
    let mut ui = Harness::new([100.0, 100.0], 1.0);
    let (on, value) = (Cell::new(false), Cell::new(0.0));
    let build = |ui: &mut Ui| {
        let id = ui.id("value");
        let transition = Transition::new(0.5, Easing::InOut);
        value.set(ui.animate_bool(id, on.get(), transition));
    };
    ui.settle(build);
    on.set(true);
    let mut seen = vec![value.get()];
    for _ in 0..40 {
        ui.frame(build);
        seen.push(value.get());
    }
    let steps: Vec<f32> = seen.windows(2).map(|v| v[1] - v[0]).collect();
    let fastest = steps.iter().copied().fold(0.0, f32::max);
    // Slow at the start and at the end.
    assert!(
        steps[2] < fastest * 0.2 && steps[27] < fastest * 0.2,
        "{steps:?}"
    );
    assert_eq!(value.get(), 1.0);
}

/// Whether some pixel has a color, although only gray was asked for.
fn has_color(image: &Image) -> bool {
    let is_gray = |[r, g, b, _]: [u8; 4]| r.abs_diff(g) < 3 && g.abs_diff(b) < 3;
    (0..image.height).any(|y| (0..image.width).any(|x| !is_gray(image.get(x, y))))
}

fn white_text(ui: &mut Ui) {
    let mut p = ui.background_draw_list();
    p.text([5.0, 5.0], "Illumination").fill(Color::WHITE);
}

/// A harness whose renderer can do everything.
fn with_dual_source(is_possible: bool) -> Harness {
    let mut ui = Harness::new([120.0, 40.0], 1.0);
    ui.ctx.set_renderer(RendererCapabilities {
        dual_source_blending: is_possible,
        max_texture_size: 4096,
    });
    ui
}

#[test]
fn text_uses_the_stripes_of_the_screen_if_it_can() {
    let uses_stripes = |is_possible: bool, act: &dyn Fn(&mut Harness)| {
        let mut ui = with_dual_source(is_possible);
        act(&mut ui);
        ui.settle(white_text);
        has_color(&ui.image(BLACK))
    };
    let rgb = |ui: &mut Harness| ui.ctx.set_subpixels(Subpixels::Rgb);
    // Nothing is known at first.
    assert!(!uses_stripes(true, &|_| ()));
    assert!(uses_stripes(true, &rgb));
    assert!(!uses_stripes(false, &rgb));
    // What is behind a transparent window is only known to the system.
    assert!(!uses_stripes(true, &|ui| {
        rgb(ui);
        ui.ctx.set_opaque(false);
    }));
    // The user has the last word, but not about that.
    let choose = |ui: &mut Harness| ui.ctx.config_mut().subpixels = Some(Subpixels::Bgr);
    assert!(uses_stripes(true, &choose));
    assert!(!uses_stripes(true, &|ui| {
        choose(ui);
        ui.ctx.set_opaque(false);
    }));
    assert!(!uses_stripes(true, &|ui| {
        rgb(ui);
        ui.ctx.config_mut().subpixels = Some(Subpixels::Unknown);
    }));
    assert!(!uses_stripes(true, &|ui| {
        rgb(ui);
        ui.ctx.style_mut().text_antialiasing = Antialiasing::Greyscale;
    }));
}

#[test]
fn the_order_of_the_stripes_mirrors_the_colors() {
    let image = |subpixels| {
        let mut ui = with_dual_source(true);
        ui.ctx.set_subpixels(subpixels);
        ui.settle(white_text);
        ui.image(BLACK)
    };
    let (rgb, bgr) = (image(Subpixels::Rgb), image(Subpixels::Bgr));
    for y in 0..rgb.height {
        for x in 0..rgb.width {
            let [r, g, b, _] = rgb.get(x, y);
            assert_eq!(bgr.get(x, y)[..3], [b, g, r]);
        }
    }
}

#[test]
fn smoothing_can_change_within_a_window() {
    let mut ui = with_dual_source(true);
    ui.ctx.set_subpixels(Subpixels::Rgb);
    let build = |ui: &mut Ui| {
        ui.with_text_antialiasing(Antialiasing::None, |ui| {
            let mut p = ui.background_draw_list();
            p.text([5.0, 5.0], "Sharp").fill(Color::WHITE);
        });
        let mut p = ui.background_draw_list();
        p.text([60.0, 5.0], "Smooth").fill(Color::WHITE);
    };
    ui.settle(build);
    let image = ui.image(BLACK);
    let pixels = |from: u32, to: u32| {
        let rows = 0..image.height;
        rows.flat_map(move |y| (from..to).map(move |x| [x, y]))
            .map(|[x, y]| image.get(x, y))
    };
    assert!(pixels(0, 58).all(|pixel| pixel == BLACK || pixel == [255; 4]));
    assert!(pixels(58, 120).any(|[r, _, b, _]| r.abs_diff(b) > 20));
}

#[test]
fn windows_outside_go_by_the_monitor_they_are_on() {
    let mut ui = with_dual_source(true);
    ui.ctx.set_viewports_supported(true);
    let rect = Rect::new([-1000.0, -1000.0], [1000.0, 1000.0]);
    ui.ctx.set_monitors([Monitor {
        rect,
        work_rect: rect,
        scale: 1.0,
        subpixels: Subpixels::Bgr,
    }]);
    ui.ctx.style_mut().colors[Col::WindowBg] = Color::BLACK;
    let build = |ui: &mut Ui| {
        ui.window("Outside")
            .pos([300.0, 300.0])
            .show(|ui| ui.text("Illumination"));
        white_text(ui);
    };
    ui.settle(build);
    let output = ui.ctx.output();
    assert_eq!(output.draw_data.subpixels, Subpixels::Unknown);
    let [outside] = &output.viewports[..] else {
        panic!("{} windows", output.viewports.len());
    };
    assert_ne!(outside.id, ViewportId::MAIN);
    assert_eq!(outside.draw_data.subpixels, Subpixels::Bgr);
    assert!(!has_color(&ui.image(BLACK)));
}

/// What is inside of a border follows it around the corners. The background is red, the border
/// green and what is inside blue, so red in a corner is a gap between the two.
#[test]
fn nothing_shows_between_a_border_and_what_it_surrounds() {
    let red = Color::rgb(1.0, 0.0, 0.0);
    let (green, blue) = (Color::rgb(0.0, 1.0, 0.0), Color::rgb(0.0, 0.0, 1.0));
    let rounding = 10.0;
    for (scale, border) in [(1.0, 1.0), (1.0, 2.0), (1.5, 1.0), (2.0, 1.0), (3.0, 3.0)] {
        let mut ui = Harness::new([420.0, 140.0], scale);
        let style = ui.ctx.style_mut();
        (style.window_rounding, style.window_border_size) = (rounding, border);
        (style.frame_rounding, style.frame_border_size) = (rounding, border);
        style.colors[Col::Border] = green;
        for col in [Col::WindowBg, Col::FrameBg] {
            style.colors[col] = red;
        }
        for col in [Col::ResizeGrip, Col::ScrollbarBg, Col::PlotHistogram] {
            style.colors[col] = blue;
        }
        let bar = Cell::new(Rect::default());
        ui.settle(|ui| {
            ui.window("grip")
                .pos([10.0, 10.0])
                .size([120.0, 120.0])
                .show(|_| {});
            ui.window("bar")
                .pos([280.0, 10.0])
                .size([130.0, 120.0])
                .flags(WindowFlags::NO_BACKGROUND)
                .show(|ui| {
                    let size = [90.0, 40.0];
                    bar.set(Rect::from_min_size(ui.cursor_pos(), size));
                    ProgressBar::new(1.0).size(size).show(ui);
                });
            ui.window("scrollbar")
                .pos([150.0, 10.0])
                .size([120.0, 120.0])
                .flags(WindowFlags::NO_RESIZE)
                .show(|ui| ui.dummy([10.0, 500.0]));
        });
        let image = ui.image(BLACK);
        let [min, max] = [bar.get().min, bar.get().max];
        let corners = [
            ("grip", [130.0, 130.0], [-1.0, -1.0]),
            ("scrollbar", [270.0, 130.0], [-1.0, -1.0]),
            ("start of the bar", [min.x, min.y], [1.0, 1.0]),
            ("end of the bar", [max.x, max.y], [-1.0, -1.0]),
        ];
        for (name, [x, y], [right, down]) in corners {
            // Diagonally into the corner, where the gap would be the widest.
            let steps = (rounding * 0.8 * scale) as u32;
            let pixels: Vec<_> = (0..steps)
                .map(|i| {
                    let along = i as f32 + 0.5;
                    let at = [x * scale + right * along, y * scale + down * along];
                    image.get(at[0] as u32, at[1] as u32)
                })
                .collect();
            // From the middle of the border on. Outside of it, there is its own smooth edge.
            let start = (0..pixels.len()).max_by_key(|&i| pixels[i][1]).unwrap();
            let gap = pixels[start..].iter().map(|pixel| pixel[0]).max().unwrap();
            assert!(gap <= 20, "{name}: {gap} at {scale} with {border}");
        }
    }
}
