//! What windows and widgets do when someone uses them.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ur_gui::input::{Event, Key, Modifiers, MouseButton, Route, WheelDelta};
use ur_gui::math::{Rect, Vec2, vec2};
use ur_gui::{
    Button, ButtonFlags, ChildFlags, Cond, HoveredFlags, ItemFlags, MouseCursor, Repaint,
    SettingsHandler, SettingsWriter, Ui, WindowFlags,
};
use ur_gui_test::Harness;

fn harness() -> Harness {
    Harness::new([800.0, 600.0], 1.0)
}

/// Where the last item is.
fn place(ui: &Ui, rect: &Cell<Rect>) {
    rect.set(ui.item().rect());
}

const LEFT: MouseButton = MouseButton::Left;

#[test]
fn a_button_reacts_once_per_click() {
    let (rect, count) = (Cell::default(), Cell::new(0));
    let build = |ui: &mut Ui| {
        ui.window("w").show(|ui| {
            if ui.button("Press") {
                count.set(count.get() + 1);
            }
            place(ui, &rect);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    // Press and release arrive together, but both are seen.
    ui.click(rect.get().center(), build);
    assert_eq!(count.get(), 1);

    // Not when released somewhere else.
    ui.drag(rect.get().center(), [700.0, 500.0], build);
    assert_eq!(count.get(), 1);
    // Nor when pressed somewhere else.
    ui.drag([700.0, 500.0], rect.get().center(), build);
    assert_eq!(count.get(), 1);
    // But when it leaves and comes back.
    ui.move_mouse(rect.get().center());
    ui.press(LEFT);
    ui.settle(build);
    ui.move_mouse([700.0, 500.0]);
    ui.settle(build);
    ui.move_mouse(rect.get().center());
    ui.release(LEFT);
    ui.settle(build);
    assert_eq!(count.get(), 2);
}

#[test]
fn button_flags() {
    let (rect, pressed) = (Cell::default(), Cell::new(0));
    let flags = Cell::new(ButtonFlags::empty());
    let build = |ui: &mut Ui| {
        ui.window("w").show(|ui| {
            if Button::new("Press").flags(flags.get()).show(ui) {
                pressed.set(pressed.get() + 1);
            }
            place(ui, &rect);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse(rect.get().center());
    ui.settle(build);

    flags.set(ButtonFlags::ON_CLICK);
    ui.press(LEFT);
    ui.settle(build);
    assert_eq!(pressed.take(), 1);
    ui.release(LEFT);
    ui.settle(build);
    assert_eq!(pressed.take(), 0);

    flags.set(ButtonFlags::MOUSE_RIGHT);
    ui.sleep(1.0);
    ui.click(rect.get().center(), build);
    assert_eq!(pressed.take(), 0);
    ui.press(MouseButton::Right);
    ui.release(MouseButton::Right);
    ui.settle(build);
    assert_eq!(pressed.take(), 1);

    flags.set(ButtonFlags::ON_DOUBLE_CLICK);
    ui.sleep(1.0);
    ui.click(rect.get().center(), build);
    assert_eq!(pressed.get(), 0);
    ui.click(rect.get().center(), build);
    assert_eq!(pressed.take(), 1);

    flags.set(ButtonFlags::ON_RELEASE);
    ui.sleep(1.0);
    ui.click(rect.get().center(), build);
    assert_eq!(pressed.take(), 1);
}

#[test]
fn a_held_button_repeats_and_asks_for_frames_to_do_so() {
    let (rect, count) = (Cell::default(), Cell::new(0));
    let build = |ui: &mut Ui| {
        ui.window("w").show(|ui| {
            ui.with_item_flags(ItemFlags::BUTTON_REPEAT, true, |ui| {
                if ui.button("More") {
                    count.set(count.get() + 1);
                }
                place(ui, &rect);
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse(rect.get().center());
    ui.press(LEFT);
    ui.settle(build);
    assert_eq!(count.get(), 1);
    // Sleep only for as long as told, for about a second.
    let mut slept = 0.0;
    let mut frames = 0;
    while slept < 1.0 {
        let Repaint::After(delay) = ui.ctx.output().repaint else {
            panic!("{:?}", ui.ctx.output().repaint);
        };
        ui.sleep(delay.as_secs_f32());
        slept += delay.as_secs_f32() + 1.0 / 60.0;
        ui.frame(build);
        frames += 1;
    }
    assert!((14..=17).contains(&count.get()), "{}", count.get());
    assert!(frames < 40, "{frames}");
    let before = count.get();
    ui.release(LEFT);
    ui.settle(build);
    assert_eq!(count.get(), before);
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
}

#[test]
fn only_the_window_in_front_gets_the_mouse() {
    let hovered = Cell::new([false; 2]);
    let build = |ui: &mut Ui| {
        for (i, name) in ["behind", "front"].into_iter().enumerate() {
            let window = ui.window(name).default_pos([50.0, 50.0]);
            window.default_size([200.0, 200.0]).show(|ui| {
                ui.button("Button");
                let mut all = hovered.get();
                all[i] = ui.item().hovered();
                hovered.set(all);
            });
        }
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse([75.0, 90.0]);
    ui.settle(build);
    assert_eq!(hovered.get(), [false, true]);
}

#[test]
fn a_click_brings_a_window_to_the_front() {
    let (focused, show_b) = (Cell::new(""), Cell::new(true));
    let build = |ui: &mut Ui| {
        focused.set("");
        for (name, x) in [("a", 50.0), ("b", 150.0)] {
            if name == "b" && !show_b.get() {
                continue;
            }
            let window = ui.window(name).default_pos([x, 50.0]);
            window.default_size([200.0, 200.0]).show(|ui| {
                if ui.is_window_focused() {
                    focused.set(name);
                }
            });
        }
    };
    let mut ui = harness();
    ui.settle(build);
    // The one shown last starts out with the focus.
    assert_eq!(focused.get(), "b");
    ui.click([60.0, 200.0], build);
    assert_eq!(focused.get(), "a");
    // Now it is on top where they overlap.
    ui.click([200.0, 200.0], build);
    assert_eq!(focused.get(), "a");
    ui.click([300.0, 200.0], build);
    assert_eq!(focused.get(), "b");
    // When a window is gone, the one before gets the focus back.
    show_b.set(false);
    ui.settle(build);
    assert_eq!(focused.get(), "a");
    // A click next to all windows takes it away.
    ui.click([700.0, 500.0], build);
    assert_eq!(focused.get(), "");
}

/// A window of which position and size are watched.
fn watched<'a>(rect: &'a Cell<Rect>, flags: WindowFlags) -> impl Fn(&mut Ui) + Copy + 'a {
    move |ui| {
        ui.window("w")
            .default_pos([100.0, 100.0])
            .default_size([200.0, 150.0])
            .flags(flags)
            .show(|ui| {
                rect.set(ui.window_rect());
                ui.dummy([50.0, 50.0]);
            });
    }
}

#[test]
fn windows_are_moved_by_their_title_bar() {
    let rect = Cell::default();
    let build = watched(&rect, WindowFlags::empty());
    let mut ui = harness();
    ui.settle(build);
    let start = Rect::from_min_size([100.0, 100.0], [200.0, 150.0]);
    assert_eq!(rect.get(), start);

    ui.drag([200.0, 110.0], [250.0, 170.0], build);
    assert_eq!(rect.get(), start.translate([50.0, 60.0]));
    // Not by the inside, unless asked for.
    ui.drag([300.0, 280.0], [250.0, 220.0], build);
    assert_eq!(rect.get(), start.translate([50.0, 60.0]));
    ui.ctx.config_mut().move_windows_from_anywhere = true;
    ui.drag([300.0, 280.0], [250.0, 220.0], build);
    assert_eq!(rect.get(), start);

    // Some of the title bar always stays visible.
    ui.drag([200.0, 110.0], [2000.0, 2000.0], build);
    let pos = rect.get().min;
    assert!(pos.x < 800.0 && pos.y < 600.0, "{pos:?}");
    assert!(pos.x > 700.0 && pos.y > 500.0, "{pos:?}");
}

#[test]
fn windows_without_a_title_bar_are_moved_by_the_inside() {
    let rect = Cell::default();
    let build = watched(&rect, WindowFlags::NO_TITLE_BAR);
    let mut ui = harness();
    ui.settle(build);
    ui.drag([200.0, 200.0], [220.0, 210.0], build);
    assert_eq!(rect.get().min, vec2(120.0, 110.0));

    let build = watched(&rect, WindowFlags::NO_TITLE_BAR | WindowFlags::NO_MOVE);
    ui.drag([220.0, 200.0], [240.0, 210.0], build);
    assert_eq!(rect.get().min, vec2(120.0, 110.0));
}

#[test]
fn windows_are_resized_by_edges_and_corners() {
    let rect = Cell::default();
    let build = watched(&rect, WindowFlags::empty());
    let mut ui = harness();
    ui.settle(build);
    let check = |min: [f32; 2], max: [f32; 2]| assert_eq!(rect.get(), Rect::new(min, max));
    check([100.0, 100.0], [300.0, 250.0]);
    // Right, left, bottom, top.
    ui.drag([301.0, 180.0], [331.0, 200.0], build);
    check([100.0, 100.0], [330.0, 250.0]);
    ui.drag([98.0, 180.0], [78.0, 200.0], build);
    check([80.0, 100.0], [330.0, 250.0]);
    ui.drag([200.0, 251.0], [250.0, 301.0], build);
    check([80.0, 100.0], [330.0, 300.0]);
    ui.drag([200.0, 98.0], [250.0, 88.0], build);
    check([80.0, 90.0], [330.0, 300.0]);
    // Lower right, lower left.
    ui.drag([325.0, 295.0], [345.0, 285.0], build);
    check([80.0, 90.0], [350.0, 290.0]);
    ui.drag([82.0, 288.0], [102.0, 298.0], build);
    check([100.0, 90.0], [350.0, 300.0]);

    // It does not get smaller than allowed, and does not move then either.
    ui.drag([99.0, 180.0], [700.0, 180.0], build);
    let min = ui.ctx.style().window_min_size;
    assert_eq!(rect.get().max, vec2(350.0, 300.0));
    assert_eq!(rect.get().width(), min.x);

    // A double click fits the content.
    ui.drag([317.0, 180.0], [117.0, 180.0], build);
    let corner = rect.get().max - vec2(3.0, 3.0);
    ui.sleep(1.0);
    ui.click(corner, build);
    ui.click(corner, build);
    let line = ui
        .ctx
        .fonts()
        .metrics(Default::default(), 14.0, 1.0)
        .line_height;
    assert_eq!(
        rect.get().size(),
        vec2(50.0 + 16.0, 50.0 + 16.0 + line + 6.0)
    );

    let build = watched(&rect, WindowFlags::NO_RESIZE);
    let before = rect.get();
    ui.drag(before.max, before.max + vec2(50.0, 50.0), build);
    assert_eq!(rect.get(), before);
}

#[test]
fn the_cursor_shows_what_can_be_dragged() {
    let rect = Cell::default();
    let build = watched(&rect, WindowFlags::empty());
    let mut ui = harness();
    ui.settle(build);
    let mut cursor_at = |pos: [f32; 2]| {
        ui.move_mouse(pos);
        ui.settle(build);
        // Edges only show it after a moment, and ask for a frame at the right time.
        if let Repaint::After(delay) = ui.ctx.output().repaint {
            ui.sleep(delay.as_secs_f32());
            ui.settle(build);
        }
        ui.ctx.output().cursor
    };
    assert_eq!(cursor_at([200.0, 200.0]), MouseCursor::Arrow);
    assert_eq!(cursor_at([301.0, 180.0]), MouseCursor::ResizeHorizontal);
    assert_eq!(cursor_at([200.0, 251.0]), MouseCursor::ResizeVertical);
    assert_eq!(cursor_at([298.0, 248.0]), MouseCursor::ResizeNwse);
    assert_eq!(cursor_at([102.0, 248.0]), MouseCursor::ResizeNesw);
}

#[test]
fn a_double_click_on_the_title_bar_collapses() {
    let shown = Cell::new(false);
    let build = |ui: &mut Ui| {
        let window = ui.window("w").default_pos([100.0, 100.0]);
        let result = window.default_size([200.0, 150.0]).show(|_| 5);
        shown.set(result == Some(5));
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(shown.get());
    ui.click([220.0, 110.0], build);
    ui.click([220.0, 110.0], build);
    assert!(!shown.get());
    // What was below the title bar is no longer part of the window.
    ui.move_mouse([200.0, 200.0]);
    ui.settle(build);
    assert!(!ui.ctx.output().wants_mouse);
    // The button does the same.
    ui.click([112.0, 110.0], build);
    assert!(shown.get());
}

#[test]
fn the_close_button_closes() {
    let open = Cell::new(true);
    let count = Cell::new(0);
    let build = |ui: &mut Ui| {
        let mut is_open = open.get();
        let window = ui.window("w").default_pos([100.0, 100.0]);
        window
            .default_size([200.0, 150.0])
            .open(&mut is_open)
            .show(|_| count.set(count.get() + 1));
        open.set(is_open);
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click([290.0, 111.0], build);
    assert!(!open.get());
    count.set(0);
    ui.settle(build);
    assert_eq!(count.get(), 0);
    assert!(!ui.ctx.output().wants_mouse);
}

#[test]
fn sizes_and_positions_follow_their_condition() {
    let rect = Cell::default();
    let show = |ui: &mut Ui, when: Cond, size: [f32; 2]| {
        let window = ui.window("w").pos_when(when, [50.0, 60.0]);
        window.size_when(when, size).show(|ui| {
            rect.set(ui.window_rect());
            ui.text("Text");
        });
    };
    let mut ui = harness();
    ui.settle(|ui| show(ui, Cond::FirstUseEver, [200.0, 150.0]));
    assert_eq!(rect.get().size(), vec2(200.0, 150.0));
    ui.settle(|ui| show(ui, Cond::FirstUseEver, [300.0, 150.0]));
    assert_eq!(rect.get().size(), vec2(200.0, 150.0));
    ui.settle(|ui| show(ui, Cond::Always, [300.0, 150.0]));
    assert_eq!(rect.get().size(), vec2(300.0, 150.0));
    // Forced means that the user has no say.
    ui.drag([200.0, 70.0], [300.0, 100.0], |ui| {
        show(ui, Cond::Always, [300.0, 150.0])
    });
    assert_eq!(rect.get().min, vec2(50.0, 60.0));

    ui.settle(|ui| show(ui, Cond::Appearing, [250.0, 150.0]));
    assert_eq!(rect.get().size(), vec2(300.0, 150.0));
    ui.settle(|_| {});
    ui.settle(|ui| show(ui, Cond::Appearing, [250.0, 150.0]));
    assert_eq!(rect.get().size(), vec2(250.0, 150.0));
}

#[test]
fn a_window_fits_its_content_and_is_not_seen_before() {
    let (rect, lines) = (Cell::<Rect>::default(), Cell::new(2));
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([400.0, 300.0])
            .pivot([0.5, 0.5])
            .auto_resize()
            .show(|ui| {
                rect.set(ui.window_rect());
                for _ in 0..lines.get() {
                    ui.text("A line of text");
                }
            });
    };
    let mut ui = harness();
    // Its size is not known in the first frame.
    ui.frame(build);
    assert_eq!(ui.ctx.output().draw_data.lists().len(), 0);
    ui.settle(build);
    let small = rect.get();
    // Give or take a pixel that cannot be split.
    assert!((small.center() - vec2(400.0, 300.0)).length() < 1.0);
    lines.set(10);
    ui.settle(build);
    assert!(rect.get().height() > small.height() * 2.0);
    lines.set(2);
    ui.settle(build);
    assert_eq!(rect.get().size(), small.size());
}

#[test]
fn size_limits_and_constraints() {
    let rect = Cell::<Rect>::default();
    let build = |ui: &mut Ui| {
        let square = |size: Vec2| Vec2::splat(size.x.max(size.y));
        ui.window("w")
            .default_pos([100.0, 100.0])
            .default_size([150.0, 100.0])
            .size_limits([100.0, 100.0], [200.0, 200.0])
            .constrain_size(&square)
            .show(|ui| rect.set(ui.window_rect()));
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(rect.get().size(), vec2(150.0, 150.0));
    ui.drag([247.0, 247.0], [500.0, 260.0], build);
    assert_eq!(rect.get().size(), vec2(200.0, 200.0));
}

#[test]
fn the_wheel_scrolls_smoothly() {
    let (scroll, max) = (Cell::new(0.0), Cell::new(0.0));
    let build = |ui: &mut Ui| {
        let window = ui.window("w").default_pos([0.0, 0.0]);
        window.default_size([200.0, 200.0]).show(|ui| {
            scroll.set(ui.scroll().y);
            max.set(ui.max_scroll().y);
            for i in 0..100 {
                ui.text_fmt(format_args!("Line {i}"));
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse([50.0, 100.0]);
    ui.settle(build);
    assert_eq!(scroll.get(), 0.0);
    let line = ui
        .ctx
        .fonts()
        .metrics(Default::default(), 14.0, 1.0)
        .line_height;

    // However long nothing has happened, it starts slowly.
    ui.sleep(100.0);
    ui.wheel([0.0, -1.0]);
    let mut positions = vec![0.0];
    while ui.frame(build).repaint == Repaint::Now {
        positions.push(scroll.get());
    }
    assert_eq!(scroll.get(), line * 5.0);
    assert!(
        positions[1] > 0.0 && positions[1] < line * 3.0,
        "{positions:?}"
    );
    assert!(positions.is_sorted(), "{positions:?}");
    assert!((6..20).contains(&positions.len()), "{positions:?}");
    assert!(positions.iter().all(|p| p.fract() == 0.0), "{positions:?}");

    // Not beyond the ends.
    ui.wheel([0.0, 100.0]);
    ui.settle(build);
    assert_eq!(scroll.get(), 0.0);
    ui.wheel([0.0, -1000.0]);
    ui.settle(build);
    assert_eq!(scroll.get(), max.get());

    // All at once.
    ui.ctx.config_mut().smooth_scrolling = false;
    ui.wheel([0.0, 1.0]);
    ui.frame(build);
    assert_eq!(scroll.get(), max.get() - line * 5.0);

    // A touchpad is followed exactly, and many small movements are not lost.
    ui.ctx.config_mut().smooth_scrolling = true;
    let before = scroll.get();
    for _ in 0..10 {
        ui.ctx.push_event(Event::MouseWheel {
            delta: WheelDelta::Pixels(vec2(0.0, 0.3)),
        });
        ui.frame(build);
    }
    assert_eq!(scroll.get(), before - 3.0);
}

#[test]
fn the_wheel_scrolls_what_can_be_scrolled() {
    let (outer, inner, child_lines) = (Cell::new(0.0), Cell::new(0.0), Cell::new(50));
    let build = |ui: &mut Ui| {
        let window = ui.window("w").default_pos([0.0, 0.0]);
        window.default_size([300.0, 300.0]).show(|ui| {
            outer.set(ui.scroll().y);
            ui.child("c").size([200.0, 100.0]).show(|ui| {
                inner.set(ui.scroll().y);
                (0..child_lines.get()).for_each(|_| ui.text("Line"));
            });
            ui.dummy([10.0, 1000.0]);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse([50.0, 80.0]);
    ui.settle(build);
    ui.wheel([0.0, -1.0]);
    ui.settle(build);
    assert_eq!(outer.get(), 0.0);
    assert!(inner.get() > 0.0);
    // Without anything to scroll in the child window, its parent does.
    child_lines.set(1);
    ui.sleep(1.0);
    ui.settle(build);
    ui.wheel([0.0, -1.0]);
    ui.settle(build);
    assert!(outer.get() > 0.0);
    // By now something else is under the mouse, but the window that was scrolled goes on.
    child_lines.set(50);
    let before = (outer.get(), inner.get());
    ui.wheel([0.0, 1.0]);
    ui.settle(build);
    assert!(outer.get() < before.0);
    assert_eq!(inner.get(), 0.0);
}

#[test]
fn shift_turns_the_wheel_sideways() {
    let scroll = Cell::new(Vec2::ZERO);
    let build = |ui: &mut Ui| {
        let window = ui
            .window("w")
            .default_pos([0.0, 0.0])
            .horizontal_scrollbar();
        window.default_size([200.0, 200.0]).show(|ui| {
            scroll.set(ui.scroll());
            ui.dummy([1000.0, 1000.0]);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse([50.0, 100.0]);
    ui.ctx.push_event(Event::Modifiers(Modifiers::SHIFT));
    ui.settle(build);
    ui.wheel([0.0, -1.0]);
    ui.settle(build);
    assert!(scroll.get().x > 0.0);
    assert_eq!(scroll.get().y, 0.0);
}

#[test]
fn scrollbars_can_be_dragged_and_clicked() {
    let (scroll, max) = (Cell::new(0.0), Cell::new(0.0));
    let build = |ui: &mut Ui| {
        let window = ui.window("w").default_pos([0.0, 0.0]);
        window.default_size([200.0, 220.0]).show(|ui| {
            scroll.set(ui.scroll().y);
            max.set(ui.max_scroll().y);
            ui.dummy([10.0, 1000.0]);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.drag([192.0, 40.0], [192.0, 90.0], build);
    let dragged = scroll.get();
    assert!(dragged > 200.0 && dragged < 350.0, "{dragged}");
    // To the end, even beyond the window.
    ui.drag([192.0, 90.0], [192.0, 500.0], build);
    assert_eq!(scroll.get(), max.get());
    // A click puts the middle of the grab there.
    ui.click([192.0, 121.0], build);
    let middle = scroll.get() / max.get();
    assert!((middle - 0.5).abs() < 0.03, "{middle}");
    // Or goes a page further.
    ui.ctx.config_mut().scrollbar_scrolls_by_page = true;
    let before = scroll.get();
    ui.click([192.0, 180.0], build);
    let page = scroll.get() - before;
    assert!((190.0..200.0).contains(&page), "{page}");
}

#[test]
fn scrolling_to_an_item() {
    let (scroll, max, follow) = (Cell::new(0.0), Cell::new(0.0), Cell::new(false));
    let target = Cell::new(None);
    let visible = Cell::new(false);
    let build = |ui: &mut Ui| {
        let window = ui.window("w").default_pos([0.0, 0.0]);
        window.default_size([200.0, 200.0]).show(|ui| {
            scroll.set(ui.scroll().y);
            max.set(ui.max_scroll().y);
            for i in 0..100 {
                ui.text("Line");
                if target.get() == Some(i) {
                    let rect = ui.item().rect();
                    ui.scroll_to_rect(rect);
                    visible.set(ui.clip_rect().contains_rect(rect));
                }
            }
            if follow.get() {
                ui.scroll_here_y(1.0);
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    follow.set(true);
    ui.settle(build);
    // All the way to the end, with the padding below the last line.
    assert_eq!(scroll.get(), max.get());
    follow.set(false);
    // No further than necessary, and not at all if it can be seen already.
    target.set(Some(50));
    ui.settle(build);
    assert!(visible.get());
    let there = scroll.get();
    target.set(Some(51));
    ui.settle(build);
    assert!(visible.get());
    assert_eq!(scroll.get(), there);
}

#[test]
fn a_child_window_can_be_resized_and_that_is_saved() {
    let rect = Cell::<Rect>::default();
    let build = |ui: &mut Ui| {
        let window = ui.window("w").default_pos([0.0, 0.0]);
        window.default_size([300.0, 300.0]).show(|ui| {
            ui.child("c")
                .size([100.0, 80.0])
                .flags(ChildFlags::RESIZE_X | ChildFlags::RESIZE_Y | ChildFlags::BORDER)
                .show(|ui| rect.set(ui.window_rect()));
        });
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(rect.get().size(), vec2(100.0, 80.0));
    let edge = vec2(rect.get().max.x, rect.get().center().y);
    ui.drag(edge, edge + vec2(40.0, 0.0), build);
    assert_eq!(rect.get().size(), vec2(140.0, 80.0));
    let corner = rect.get().max - vec2(2.0, 2.0);
    ui.drag(corner, corner + vec2(-20.0, 30.0), build);
    assert_eq!(rect.get().size(), vec2(120.0, 110.0));

    let settings = ui.ctx.save_settings();
    let mut other = harness();
    other.ctx.load_settings(&settings);
    other.settle(build);
    assert_eq!(rect.get().size(), vec2(120.0, 110.0));
}

#[test]
fn settings_survive() {
    struct Zoom(Arc<AtomicUsize>);
    impl SettingsHandler for Zoom {
        fn section(&self) -> &str {
            "Zoom"
        }
        fn read(&mut self, name: &str, lines: &mut dyn Iterator<Item = &str>) {
            assert_eq!(name, "Editor");
            let value = lines.next().and_then(|line| line.strip_prefix("Level="));
            self.0
                .store(value.unwrap().parse().unwrap(), Ordering::Relaxed);
        }
        fn write(&self, out: &mut SettingsWriter<'_>) {
            use std::fmt::Write;
            let level = self.0.load(Ordering::Relaxed);
            writeln!(out.entry("Editor"), "Level={level}").unwrap();
        }
    }

    let rect = Cell::default();
    let build = watched(&rect, WindowFlags::empty());
    let mut ui = harness();
    ui.ctx
        .add_settings_handler(Zoom(Arc::new(AtomicUsize::new(7))));
    ui.settle(build);
    ui.drag([200.0, 110.0], [250.0, 170.0], build);
    // It asks to be saved, but only some time after the change and only once.
    assert!(!ui.ctx.output().save_settings);
    let Repaint::After(delay) = ui.ctx.output().repaint else {
        panic!("{:?}", ui.ctx.output().repaint);
    };
    assert!(delay > Duration::from_secs(3), "{delay:?}");
    ui.sleep(delay.as_secs_f32());
    assert!(ui.frame(build).save_settings);
    assert!(!ui.frame(build).save_settings);
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);

    let settings = ui.ctx.save_settings();
    assert_eq!(
        settings,
        "[Window][w]\nPos=150,160\nSize=200,150\n\n[Zoom][Editor]\nLevel=7\n"
    );
    let level = Arc::new(AtomicUsize::new(0));
    let mut other = harness();
    other.ctx.add_settings_handler(Zoom(level.clone()));
    other.ctx.load_settings(&settings);
    other.settle(build);
    assert_eq!(
        rect.get(),
        Rect::from_min_size([150.0, 160.0], [200.0, 150.0])
    );
    assert_eq!(level.load(Ordering::Relaxed), 7);
    // Windows that were not shown are not forgotten.
    let mut third = harness();
    third.ctx.load_settings(&settings);
    third.settle(|_| {});
    assert!(third.ctx.save_settings().contains("Pos=150,160"));
    // Nonsense does no harm.
    third
        .ctx
        .load_settings("[Window][w]\nPos=x,y\nSize=-1,NaN\n[[]\n[Child][zz]\n=\n[Window]");
    third.settle(build);
}

#[test]
fn an_untouched_interface_sleeps() {
    let build = |ui: &mut Ui| {
        ui.window("a").show(|ui| {
            ui.button("Button");
            ui.child("c")
                .show(|ui| (0..50).for_each(|_| ui.text("Line")));
        });
        ui.window("b")
            .auto_resize()
            .show(|ui| ui.text_wrapped("Text"));
    };
    let mut ui = harness();
    assert!(ui.settle(build) <= 5);
    ui.sleep(10.0);
    ui.settle(build);
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
    // Something happens, and then nothing again.
    ui.move_mouse([100.0, 100.0]);
    assert!(ui.settle(build) <= 3);
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
}

#[test]
fn frames_can_be_requested() {
    let mut ui = harness();
    ui.settle(|_| {});
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    ui.ctx.set_waker(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let handle = ui.ctx.repaint_handle();
    std::thread::spawn({
        let handle = handle.clone();
        move || (0..3).for_each(|_| handle.request())
    })
    .join()
    .unwrap();
    // Once is enough until the frame comes.
    assert_eq!(woken.load(Ordering::Relaxed), 1);
    assert_eq!(ui.frame(|_| {}).repaint, Repaint::Idle);
    // What changes during a frame needs another one.
    assert_eq!(ui.frame(|_| handle.request()).repaint, Repaint::Now);
    assert_eq!(woken.load(Ordering::Relaxed), 2);
    assert_eq!(ui.frame(|_| {}).repaint, Repaint::Idle);

    ui.frame(|ui| ui.request_repaint_after(Duration::from_secs(2)));
    assert!(matches!(ui.ctx.output().repaint, Repaint::After(d) if d.as_secs() == 2));
}

#[test]
fn hovering_can_wait() {
    let (rect, hovered) = (Cell::default(), Cell::new(false));
    let build = |ui: &mut Ui| {
        ui.window("w").show(|ui| {
            ui.button("Button");
            place(ui, &rect);
            let flags = HoveredFlags::STATIONARY | HoveredFlags::DELAY_NORMAL;
            hovered.set(ui.item_hovered(flags));
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse(rect.get().center());
    ui.settle(build);
    let mut waited = 0.0;
    while !hovered.get() {
        let Repaint::After(delay) = ui.ctx.output().repaint else {
            panic!("{:?}", ui.ctx.output().repaint);
        };
        ui.sleep(delay.as_secs_f32());
        waited += delay.as_secs_f32();
        ui.settle(build);
        assert!(waited < 2.0);
    }
    assert!(waited > 0.3, "{waited}");
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
}

#[test]
fn values_animate() {
    let (on, value) = (Cell::new(false), Cell::new(0.0));
    let build = |ui: &mut Ui| {
        let id = ui.id("x");
        value.set(ui.animate_bool(id, on.get(), 0.2));
    };
    let mut ui = harness();
    ui.settle(build);
    on.set(true);
    ui.sleep(50.0);
    let mut values = Vec::new();
    while ui.frame(build).repaint == Repaint::Now {
        values.push(value.get());
    }
    assert_eq!(value.get(), 1.0);
    assert!(values.is_sorted() && values[0] < 0.4, "{values:?}");
    assert!((10..=13).contains(&values.len()), "{values:?}");
    // Turning back starts from where it is.
    on.set(false);
    ui.frame(build);
    ui.frame(build);
    let middle = value.get();
    on.set(true);
    ui.frame(build);
    assert!(value.get() >= middle && value.get() < 1.0);
}

#[test]
fn equal_ids_are_pointed_out() {
    let rect = Cell::<Rect>::default();
    let show = |ui: &mut Ui, unique: bool| {
        ui.window("w").pos([10.0, 10.0]).show(|ui| {
            for i in 0..2 {
                ui.with_id(if unique { i } else { 0 }, |ui| ui.button("Delete"));
                place(ui, &rect);
            }
        });
    };
    let vertices = |ui: &Harness| ui.ctx.output().draw_data.total_vertices();
    for (unique, is_marked) in [(true, false), (false, true)] {
        let mut ui = harness();
        ui.ctx.config_mut().highlight_id_conflicts = true;
        ui.settle(|ui| show(ui, unique));
        let before = vertices(&ui);
        ui.move_mouse(rect.get().center());
        ui.settle(|ui| show(ui, unique));
        assert_eq!(vertices(&ui) > before + 100, is_marked);
    }
}

#[test]
fn disabled_items_do_not_react() {
    let (rect, value) = (Cell::default(), Cell::new(false));
    let hovered = Cell::new((false, false));
    let build = |ui: &mut Ui| {
        ui.window("w").show(|ui| {
            ui.disabled(true, |ui| {
                let mut checked = value.get();
                // Not turned on again by an inner scope.
                ui.disabled(false, |ui| ui.checkbox("Check", &mut checked));
                value.set(checked);
                place(ui, &rect);
                let anyway = ui.item_hovered(HoveredFlags::WHEN_DISABLED);
                hovered.set((ui.item().hovered(), anyway));
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(rect.get().center(), build);
    assert!(!value.get());
    assert_eq!(hovered.get(), (false, true));
}

#[test]
fn items_know_their_state() {
    let (rect, value, log) = (Cell::default(), Cell::new(false), Cell::new(Vec::new()));
    let build = |ui: &mut Ui| {
        ui.window("w").show(|ui| {
            // A group stands for what is inside.
            ui.group(|ui| {
                ui.text("Text");
                let mut checked = value.get();
                ui.checkbox("Check", &mut checked);
                value.set(checked);
                place(ui, &rect);
            });
            let item = ui.item();
            let mut events = log.take();
            for (name, happened) in [
                ("clicked", item.clicked(LEFT)),
                ("activated", item.activated()),
                ("edited", item.edited()),
                ("deactivated", item.deactivated()),
                ("after edit", item.deactivated_after_edit()),
            ] {
                if happened {
                    events.push(name);
                }
            }
            log.set(events);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(log.take(), [""; 0]);
    ui.click(rect.get().center(), build);
    assert!(value.get());
    assert_eq!(
        log.take(),
        [
            "clicked",
            "activated",
            "edited",
            "deactivated",
            "after edit"
        ]
    );
    // Let go somewhere else: nothing was edited.
    ui.drag(rect.get().center(), [700.0, 500.0], build);
    assert_eq!(log.take(), ["clicked", "activated", "deactivated"]);
}

#[test]
fn an_item_on_top_can_take_the_mouse() {
    let pressed = Cell::new([0, 0]);
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([0.0, 0.0])
            .size([300.0, 200.0])
            .show(|ui| {
                let mut counts = pressed.get();
                let start = ui.cursor_pos();
                ui.with_item_flags(ItemFlags::ALLOW_OVERLAP, true, |ui| {
                    counts[0] += u32::from(ui.invisible_button("large", [200.0, 100.0]));
                });
                ui.set_cursor_pos(start + vec2(50.0, 30.0));
                counts[1] += u32::from(Button::new("small").size([50.0, 30.0]).show(ui));
                pressed.set(counts);
            });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click([80.0, 80.0], build);
    assert_eq!(pressed.get(), [0, 1]);
    ui.click([180.0, 100.0], build);
    assert_eq!(pressed.get(), [1, 1]);
}

#[test]
fn what_is_cut_off_cannot_be_clicked() {
    let (count, button) = (Cell::new(0), Cell::<Rect>::default());
    let build = |ui: &mut Ui| {
        let window = ui.window("w").pos([0.0, 0.0]);
        window.size([300.0, 300.0]).show(|ui| {
            let visible = Rect::from_min_size(ui.cursor_pos(), [50.0, 100.0]);
            ui.with_clip_rect(visible, |ui| {
                if Button::new("Wide").size([200.0, 40.0]).show(ui) {
                    count.set(count.get() + 1);
                }
                place(ui, &button);
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let left = button.get().min;
    ui.click(left + vec2(100.0, 20.0), build);
    assert_eq!(count.get(), 0);
    ui.click(left + vec2(20.0, 20.0), build);
    assert_eq!(count.get(), 1);
}

#[test]
fn shortcuts_go_to_the_focused_window() {
    let log = Cell::new(Vec::new());
    let note = |name: &'static str, happened: bool| {
        if happened {
            let mut events = log.take();
            events.push(name);
            log.set(events);
        }
    };
    let save = Modifiers::COMMAND + Key::S;
    let build = |ui: &mut Ui| {
        note("app", ui.shortcut_with(save, Route::Global));
        for (name, x) in [("a", 0.0), ("b", 300.0)] {
            let window = ui.window(name).default_pos([x, 0.0]);
            window
                .default_size([200.0, 200.0])
                .show(|ui| note(name, ui.shortcut(save)));
        }
    };
    let mut ui = harness();
    ui.settle(build);
    for (click, expected) in [
        ([50.0, 100.0], "a"),
        ([350.0, 100.0], "b"),
        ([700.0, 500.0], "app"),
    ] {
        ui.click(click, build);
        ui.key(save);
        ui.settle(build);
        assert_eq!(log.take(), [expected]);
        ui.key(Key::S);
        ui.settle(build);
        assert_eq!(log.take(), [""; 0]);
    }
}

#[test]
fn shortcuts_need_the_modifiers_from_when_the_key_was_pressed() {
    let count = Cell::new(0);
    let save = Modifiers::COMMAND + Key::S;
    let build = |ui: &mut Ui| {
        if ui.shortcut_with(save, Route::Global) {
            count.set(count.get() + 1);
        }
    };
    let mut ui = harness();
    ui.settle(build);
    // All of it arrives before the next frame, and Ctrl is released first.
    ui.press_key(Key::LeftCtrl, true);
    ui.hold(Modifiers::COMMAND);
    ui.press_key(Key::S, true);
    ui.press_key(Key::LeftCtrl, false);
    ui.hold(Modifiers::empty());
    ui.press_key(Key::S, false);
    // Neither the modifier nor its key puts the shortcut off.
    ui.frame(build);
    assert_eq!(count.get(), 1);
    ui.settle(build);
    assert_eq!(count.get(), 1);

    // Ctrl was held before.
    ui.hold(Modifiers::COMMAND);
    ui.settle(build);
    ui.press_key(Key::S, true);
    ui.hold(Modifiers::empty());
    ui.settle(build);
    ui.press_key(Key::S, false);
    ui.settle(build);
    assert_eq!(count.replace(0), 2);

    // Ctrl only came after the key.
    ui.press_key(Key::S, true);
    ui.hold(Modifiers::COMMAND);
    ui.settle(build);
    assert_eq!(count.get(), 0);
}

#[test]
fn the_application_gets_the_mouse_next_to_windows() {
    let hovered = Cell::new(false);
    let build = |ui: &mut Ui| {
        let window = ui.window("w").pos([0.0, 0.0]);
        window
            .size([200.0, 200.0])
            .show(|ui| hovered.set(ui.is_window_hovered()));
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse([400.0, 400.0]);
    ui.settle(build);
    assert!(!ui.ctx.output().wants_mouse);
    // Also while it drags something across a window.
    ui.press(LEFT);
    ui.settle(build);
    ui.move_mouse([100.0, 100.0]);
    ui.settle(build);
    assert!(!ui.ctx.output().wants_mouse && !hovered.get());
    ui.release(LEFT);
    ui.settle(build);
    assert!(ui.ctx.output().wants_mouse && hovered.get());
    // And the other way round.
    ui.press(LEFT);
    ui.settle(build);
    ui.move_mouse([400.0, 400.0]);
    ui.settle(build);
    assert!(ui.ctx.output().wants_mouse);
    // Without the focus, buttons are not held.
    ui.ctx.push_event(Event::Focus(false));
    ui.settle(build);
    assert!(!ui.ctx.output().wants_mouse);
}

#[test]
fn widgets_outside_of_windows_go_to_a_default_one() {
    let mut ui = harness();
    ui.settle(|_| {});
    assert_eq!(ui.ctx.output().draw_data.lists().len(), 0);
    ui.settle(|ui| ui.text("Hello"));
    assert_eq!(ui.ctx.output().draw_data.lists().len(), 1);
    ui.settle(|_| {});
    assert_eq!(ui.ctx.output().draw_data.lists().len(), 0);
}

#[test]
fn a_window_can_be_added_to_and_renamed() {
    let (first, second) = (Cell::<Rect>::default(), Cell::<Rect>::default());
    let mut n = 0;
    let mut ui = harness();
    ui.settle(|ui| {
        n += 1;
        let name = format!("Frame {n}###main");
        ui.window(&name).show(|ui| {
            ui.text("First");
            place(ui, &first);
        });
        ui.window("other").show(|ui| ui.text("Other"));
        ui.window(&name).show(|ui| {
            ui.text("Second");
            place(ui, &second);
        });
    });
    assert_eq!(second.get().min.x, first.get().min.x);
    assert!(second.get().min.y > first.get().max.y);
    let settings = ui.ctx.save_settings();
    assert_eq!(settings.matches("[Window]").count(), 2, "{settings}");
    assert!(settings.contains("[Window][###main]"), "{settings}");
}

#[test]
fn long_text_is_laid_out_like_short_text() {
    let (short, long) = (Cell::<Rect>::default(), Cell::<Rect>::default());
    let line = "The quick brown fox\n";
    let mut ui = harness();
    ui.settle(|ui| {
        ui.window("w").size([300.0, 300.0]).show(|ui| {
            ui.text(line.repeat(10).trim_end());
            place(ui, &short);
            // Long enough to only be looked at where it is visible.
            ui.text(&line.repeat(1000));
            place(ui, &long);
        });
    });
    assert_eq!(long.get().height(), short.get().height() * 100.0);
    assert_eq!(long.get().width(), short.get().width());
    assert!(ui.ctx.output().draw_data.total_vertices() < 3000);
}

#[test]
fn everything_stays_on_the_pixel_grid() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let mut ui = Harness::new([800.0, 600.0], scale);
        let check = |ui: &Ui| {
            let rect = ui.item().rect();
            for v in [rect.min.x, rect.min.y, rect.max.y] {
                let v = v * scale;
                assert!((v - v.round()).abs() < 0.01, "{rect:?} at {scale}");
            }
        };
        ui.settle(|ui| {
            ui.window("w").default_pos([13.3, 17.7]).show(|ui| {
                for _ in 0..5 {
                    ui.button("Button");
                    check(ui);
                    ui.text("Text");
                    check(ui);
                    ui.checkbox("Check", &mut true);
                    check(ui);
                    ui.separator();
                    check(ui);
                }
            });
        });
        assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
    }
}

#[test]
fn text_styles_apply_to_what_is_inside() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    ui.frame(|ui| {
        ui.window("w").show(|ui| {
            let text = "Some text of some length";
            let font_size = ui.font_size();
            let normal = ui.text_size(text);
            ui.with_bold(|ui| {
                let bold = ui.text_size(text);
                assert!(bold.x > normal.x);
                assert_eq!(bold.y, normal.y);
                // Another size or font is bold too, and what widgets draw is what was measured.
                ui.with_font_size(font_size * 2.0, |ui| {
                    assert!(ui.text_size(text).x > normal.x * 2.0);
                });
                ui.with_italic(|ui| assert_eq!(ui.text_size(text), bold));
                assert_eq!(ui.text_size(text), bold);
                assert_eq!(ui.draw_list().text([0.0; 2], text).measure(), bold);
                ui.with_font_weight(400, |ui| assert_eq!(ui.text_size(text), normal));
            });
            assert_eq!(ui.text_size(text), normal);
            assert_eq!(ui.draw_list().text([0.0; 2], text).measure(), normal);
        });
    });
}
