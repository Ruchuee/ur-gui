//! What an application can find out and change beyond showing widgets.

mod common;

use std::cell::{Cell, RefCell};

use common::{Places, keys, press_twice, right_click};
use ur_gui::id::Id;
use ur_gui::input::{Event, Key, Modifiers, MouseButton};
use ur_gui::math::{Color, vec2};
use ur_gui::{MouseCursor, NavCursor, Repaint, TreeNode, Ui};
use ur_gui_test::{Harness, Tolerance, assert_golden};

const LEFT: MouseButton = MouseButton::Left;

fn harness() -> Harness {
    Harness::new([800.0, 600.0], 1.0)
}

fn window(ui: &mut Ui, show: impl FnOnce(&mut Ui)) {
    ui.window("w")
        .default_pos([20.0, 20.0])
        .default_size([300.0, 300.0])
        .show(show);
}

#[test]
fn windows_are_changed_by_their_name() {
    let rects = RefCell::new(Vec::new());
    let focused = Cell::new("");
    let build = |ui: &mut Ui| {
        rects.borrow_mut().clear();
        focused.set("");
        for (i, name) in ["One", "Two###second"].into_iter().enumerate() {
            let shown = ui
                .window(name)
                .default_pos([10.0 + 300.0 * i as f32, 10.0])
                .default_size([200.0, 200.0])
                .show(|ui| {
                    if ui.is_window_focused() {
                        focused.set(name);
                    }
                    ui.window_rect()
                });
            rects.borrow_mut().push(shown);
        }
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(focused.get(), "Two###second");

    ui.frame(|ui| {
        build(ui);
        ui.focus_window("One");
        ui.move_window("One", [50.0, 60.0]);
        // The part of the name that is not shown is what counts.
        ui.resize_window("Another name###second", [250.0, 120.0]);
        ui.focus_window("There is no such window");
    });
    ui.settle(build);
    assert_eq!(focused.get(), "One");
    let one = rects.borrow()[0].unwrap();
    let two = rects.borrow()[1].unwrap();
    assert_eq!(
        (one.min, one.size()),
        (vec2(50.0, 60.0), vec2(200.0, 200.0))
    );
    assert_eq!(two.size(), vec2(250.0, 120.0));

    ui.frame(|ui| {
        build(ui);
        ui.collapse_window("One", true);
        ui.clear_focus();
    });
    ui.settle(build);
    assert_eq!(rects.borrow()[0], None);
    assert_eq!(focused.get(), "");
    assert!(!ui.ctx.output().wants_keyboard);
}

#[test]
fn a_single_click_waits_for_a_second_one() {
    let places = Places::default();
    let counts = RefCell::new(Vec::new());
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            ui.selectable("name", false);
            places.note(ui, "it");
            let count = ui.delayed_click_count(LEFT);
            if count > 0 {
                counts.borrow_mut().push(count);
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("it"), build);
    assert!(counts.borrow().is_empty());
    // It does not have to be drawn all the time to find out.
    let Repaint::After(delay) = ui.ctx.output().repaint else {
        panic!("nothing is waited for: {:?}", ui.ctx.output().repaint);
    };
    assert!(delay.as_secs_f32() > 0.3 && delay.as_secs_f32() <= 0.6);
    ui.sleep(delay.as_secs_f32());
    ui.settle(build);
    assert_eq!(*counts.borrow(), [1]);
    ui.sleep(2.0);
    ui.settle(build);
    assert_eq!(*counts.borrow(), [1]);

    press_twice(&mut ui, places.at("it"), build);
    ui.sleep(2.0);
    ui.settle(build);
    assert_eq!(*counts.borrow(), [1, 2]);
}

#[test]
fn an_item_keeps_a_key_for_itself() {
    let places = Places::default();
    let (pressed, claims) = (Cell::new(0), Cell::new(false));
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            if ui.button("press") {
                pressed.set(pressed.get() + 1);
            }
            ui.set_default_focus();
            ui.button("map");
            places.note(ui, "map");
            if claims.get() {
                ui.claim_key(Key::Space);
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse(places.at("map"));
    ui.settle(build);
    keys(&mut ui, [Key::Space], build);
    assert_eq!(pressed.get(), 1);
    claims.set(true);
    ui.settle(build);
    keys(&mut ui, [Key::Space], build);
    assert_eq!(pressed.get(), 1);
}

#[test]
fn the_application_decides_who_gets_the_mouse() {
    let mut ui = harness();
    let build = |ui: &mut Ui| window(ui, |_| {});
    ui.settle(build);
    ui.move_mouse([100.0, 100.0]);
    ui.settle(build);
    let output = ui.ctx.output();
    assert!(output.wants_mouse && output.wants_keyboard);
    ui.frame(|ui| {
        build(ui);
        ui.set_wants_mouse(false);
        ui.set_wants_keyboard(false);
    });
    let output = ui.ctx.output();
    assert!(!output.wants_mouse && !output.wants_keyboard);
    // Only for one frame.
    ui.frame(build);
    let output = ui.ctx.output();
    assert!(output.wants_mouse && output.wants_keyboard);

    ui.ctx.config_mut().navigation_captures_keyboard = false;
    ui.frame(build);
    assert!(!ui.ctx.output().wants_keyboard);
}

#[test]
fn widgets_remember_something() {
    #[derive(Default)]
    struct Count(u32);
    let mut ui = harness();
    let counts = Cell::new((0, 0));
    for _ in 0..3 {
        ui.frame(|ui| {
            window(ui, |ui| {
                let (a, b) = (ui.id("a"), ui.id("b"));
                ui.state::<Count>(a).0 += 1;
                ui.state::<Count>(b).0 += 2;
                counts.set((ui.state::<Count>(a).0, ui.state::<Count>(b).0));
            });
        });
    }
    assert_eq!(counts.get(), (3, 6));
    ui.frame(|ui| {
        let id = ui.id("a");
        assert_eq!(*ui.state::<String>(id), "");
    });
}

#[test]
fn tree_nodes_are_open_wherever_they_are() {
    let places = Places::default();
    let parent = Cell::new("a");
    let shown = Cell::new(false);
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            shown.set(false);
            ui.with_id(parent.get(), |ui| {
                let node = TreeNode::new("node").open_id(Id::new("data 17"));
                node.show(ui, |_| shown.set(true));
                places.note(ui, "node");
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(!shown.get());
    ui.click(places.at("node"), build);
    assert!(shown.get());
    parent.set("b");
    ui.settle(build);
    assert!(shown.get());

    let is_open = Cell::new((false, false));
    ui.frame(|ui| {
        window(ui, |ui| {
            let before = ui.is_tree_node_open("other");
            ui.set_tree_node_open("other", true);
            is_open.set((before, ui.is_tree_node_open("other")));
        });
    });
    assert_eq!(is_open.get(), (false, true));
}

#[test]
fn a_window_is_copied_as_text() {
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            ui.text("What it says");
            ui.child("child").show(|ui| ui.button("Press"));
        });
    };
    let copied = |ui: &mut Harness| {
        let text = RefCell::new(None);
        ui.frame(|ui| *text.borrow_mut() = ui.clipboard_text());
        text.into_inner()
    };
    let mut ui = harness();
    let copy = Modifiers::COMMAND + Key::C;
    ui.settle(build);
    keys(&mut ui, [copy], build);
    assert_eq!(copied(&mut ui), None);
    ui.ctx.config_mut().copy_windows_as_text = true;
    ui.settle(build);
    keys(&mut ui, [copy], build);
    let text = copied(&mut ui).unwrap();
    assert!(
        text.contains("What it says\n") && text.contains("[Press]"),
        "{text}"
    );
}

#[test]
fn a_context_menu_knows_where_it_was_opened() {
    let pos = Cell::new(None);
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            assert_eq!(ui.popup_mouse_pos(), None);
            ui.window_context_menu(|ui| {
                pos.set(ui.popup_mouse_pos());
                ui.menu_item("Add");
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    right_click(&mut ui, [123.0, 145.0], build);
    ui.move_mouse([140.0, 160.0]);
    ui.settle(build);
    assert_eq!(pos.get(), Some(vec2(123.0, 145.0)));
}

#[test]
fn the_focus_is_marked_as_configured() {
    let is_marked = Cell::new(false);
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            ui.button("one");
            ui.button("two");
            is_marked.set(ui.is_nav_cursor_visible());
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let marked = |ui: &mut Harness, mode| {
        ui.ctx.config_mut().nav_cursor = mode;
        ui.click([200.0, 200.0], build);
        let before = is_marked.get();
        keys(ui, [Key::DownArrow], build);
        (before, is_marked.get())
    };
    assert_eq!(marked(&mut ui, NavCursor::Auto), (false, true));
    assert_eq!(marked(&mut ui, NavCursor::Always), (true, true));
    ui.ctx.config_mut().nav_cursor = NavCursor::Auto;
    ui.click([200.0, 200.0], build);
    assert_eq!(marked(&mut ui, NavCursor::Manual), (false, false));
    ui.frame(|ui| ui.set_nav_cursor_visible(true));
    ui.settle(build);
    assert!(is_marked.get());
}

#[test]
fn escape_gives_the_keyboard_back() {
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            ui.button("one");
        });
    };
    let is_focused = |ui: &mut Harness| {
        let focused = Cell::new((false, false));
        ui.frame(|ui| {
            window(ui, |ui| {
                ui.button("one");
                focused.set((ui.item().focused(), ui.is_window_focused()));
            });
        });
        focused.get()
    };
    let mut ui = harness();
    ui.settle(build);
    keys(&mut ui, [Key::DownArrow], build);
    assert_eq!(is_focused(&mut ui), (true, true));
    ui.ctx.config_mut().escape_clears_item_focus = false;
    keys(&mut ui, [Key::Escape], build);
    assert_eq!(is_focused(&mut ui), (true, true));
    ui.ctx.config_mut().escape_clears_window_focus = true;
    keys(&mut ui, [Key::Escape], build);
    assert_eq!(is_focused(&mut ui), (false, false));
    assert!(!ui.ctx.output().wants_keyboard);
}

#[test]
fn keys_stay_down_for_a_debugger() {
    let is_down = Cell::new(false);
    let build = |ui: &mut Ui| is_down.set(ui.input().is_key_down(Key::A));
    let mut ui = harness();
    for (ignores, stays) in [(true, true), (false, false)] {
        ui.ctx.config_mut().ignore_focus_loss = ignores;
        ui.press_key(Key::A, true);
        ui.settle(build);
        ui.ctx.push_event(Event::Focus(false));
        ui.settle(build);
        assert_eq!(is_down.get(), stays);
        ui.ctx.push_event(Event::Focus(true));
        ui.settle(build);
    }
}

#[test]
fn old_settings_are_forgotten() {
    let settings = "[Window][old]\nPos=1,1\nLastUsed=100\n\n\
                    [Window][undated]\nPos=2,2\n\n\
                    [Window][future]\nPos=3,3\nLastUsed=900000\n\n\
                    [Table][0000ABCD old]\nColumn ID=00000001 Width=50\nLastUsed=100\n";
    let saved = |days| {
        let mut ui = harness();
        ui.ctx.config_mut().settings_kept_days = days;
        ui.ctx.load_settings(settings);
        ui.settle(|ui| window(ui, |_| {}));
        ui.ctx.save_settings()
    };
    let text = saved(Some(30));
    assert!(!text.contains("old"), "{text}");
    assert!(text.contains("LastUsed=900000"), "{text}");
    // The others have today's date.
    assert_eq!(text.matches("LastUsed=").count(), 3, "{text}");
    let text = saved(None);
    assert!(
        text.contains("[old]") && !text.contains("LastUsed"),
        "{text}"
    );
}

#[test]
fn mouse_cursors_look_as_before() {
    let cursors = [
        MouseCursor::Arrow,
        MouseCursor::TextInput,
        MouseCursor::ResizeAll,
        MouseCursor::ResizeVertical,
        MouseCursor::ResizeHorizontal,
        MouseCursor::ResizeNesw,
        MouseCursor::ResizeNwse,
        MouseCursor::Hand,
        MouseCursor::Wait,
        MouseCursor::NotAllowed,
    ];
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/ui");
    for (suffix, scale) in [("1x", 1.0), ("2x", 2.0)] {
        let mut ui = Harness::new([300.0, 34.0], scale);
        ui.settle(|ui| {
            let mut p = ui.background_draw_list();
            p.rect(ur_gui::math::Rect::new([150.0, 0.0], [300.0, 34.0]))
                .fill(Color::WHITE);
            for (i, cursor) in cursors.into_iter().enumerate() {
                let x = 14.0 + 28.0 * i as f32;
                p.mouse_cursor(cursor, [x, 12.0], 1.0, 0.0);
            }
        });
        assert_golden(
            &directory,
            &format!("mouse_cursors@{suffix}"),
            &ui.image([70, 78, 90, 255]),
            Tolerance::SAME_RENDERER,
        );
    }
}

#[test]
fn the_mouse_cursor_is_drawn_over_windows() {
    let build = |ui: &mut Ui| {
        window(ui, |ui| ui.set_mouse_cursor(MouseCursor::Hand));
    };
    let mut ui = harness();
    ui.ctx.config_mut().draw_mouse_cursor = true;
    ui.settle(build);
    ui.move_mouse([100.0, 100.0]);
    ui.settle(build);
    let output = ui.ctx.output();
    assert_eq!(output.cursor, MouseCursor::Hidden);
    let with = output.draw_data.total_vertices();
    ui.move_mouse([600.0, 500.0]);
    ui.settle(build);
    let output = ui.ctx.output();
    assert_ne!(output.cursor, MouseCursor::Hidden);
    assert!(output.draw_data.total_vertices() < with);
}

#[test]
fn a_finger_presses_what_it_touches() {
    let places = Places::default();
    let pressed = Cell::new(0);
    let hovered = Cell::new(false);
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            if ui.button("press") {
                pressed.set(pressed.get() + 1);
            }
            places.note(ui, "it");
            hovered.set(ui.item().hovered());
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let pos = places.at("it");
    // All at once, as if frames took long.
    for event in [
        Event::MouseMove { pos },
        Event::TouchStart,
        Event::MouseButton {
            button: LEFT,
            pressed: false,
        },
        Event::MouseLeave,
    ] {
        ui.ctx.push_event(event);
    }
    ui.frame(build);
    assert_eq!((pressed.get(), hovered.get()), (0, true));
    ui.settle(build);
    assert_eq!((pressed.get(), hovered.get()), (1, false));
}
