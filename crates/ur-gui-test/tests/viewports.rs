//! Windows that leave the application's window. The platform is only pretended to be there: its
//! windows are where they were asked to be.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::Path;

use ur_gui::draw::Subpixels;
use ur_gui::input::{Event, Key, Modifiers, MouseButton};
use ur_gui::math::{Dir, Rect, Vec2, vec2};
use ur_gui::{
    Cond, Monitor, Ui, ViewportEvent, ViewportFlags, ViewportId, ViewportOutput, WindowClass,
    WindowFlags,
};
use ur_gui_test::{Harness, Tolerance, assert_golden};

const LEFT: MouseButton = MouseButton::Left;
const MAIN: ViewportId = ViewportId::MAIN;

/// The height of a title bar, and of tabs.
const BAR: f32 = 23.0;

/// The application's window is in the middle of a monitor, with another one to the right of that.
fn monitors(second_scale: f32) -> [Monitor; 2] {
    let first = Rect::from_min_size([-600.0, -300.0], [1920.0, 1080.0]);
    let second = Rect::from_min_size([1320.0, -300.0], [1600.0, 900.0]);
    let mut work_rect = first;
    work_rect.max.y -= 40.0;
    [
        Monitor {
            rect: first,
            work_rect,
            scale: 1.0,
            subpixels: Subpixels::Unknown,
        },
        Monitor {
            rect: second,
            work_rect: second,
            scale: second_scale,
            subpixels: Subpixels::Unknown,
        },
    ]
}

fn harness() -> Harness {
    harness_with(1.0)
}

fn harness_with(second_scale: f32) -> Harness {
    let mut ui = Harness::new([600.0, 400.0], 1.0);
    ui.ctx.set_viewports_supported(true);
    ui.ctx.set_monitors(monitors(second_scale));
    ui
}

/// The windows whose content was called for in the last frame, and which viewport they are in.
#[derive(Default)]
struct Seen(RefCell<BTreeMap<&'static str, (Rect, ViewportId)>>);

impl Seen {
    fn start(&self) {
        self.0.borrow_mut().clear();
    }

    fn note(&self, ui: &Ui, name: &'static str) {
        let shown = (ui.window_rect(), ui.viewport().id);
        self.0.borrow_mut().insert(name, shown);
    }

    fn window(&self, ui: &mut Ui, name: &'static str, pos: [f32; 2]) {
        let window = ui.window(name).default_pos(pos);
        window.default_size([200.0, 150.0]).show(|ui| {
            ui.button("Button");
            self.note(ui, name);
        });
    }

    fn rect(&self, name: &str) -> Rect {
        self.0.borrow()[name].0
    }

    fn viewport(&self, name: &str) -> ViewportId {
        self.0.borrow()[name].1
    }

    /// Where a window is grabbed to move it.
    fn title(&self, name: &str) -> Vec2 {
        self.rect(name).min + vec2(100.0, 10.0)
    }
}

fn viewports(ui: &Harness) -> &[ViewportOutput] {
    &ui.ctx.output().viewports
}

/// The only viewport besides the main one.
fn other(ui: &Harness) -> &ViewportOutput {
    let [viewport] = viewports(ui) else {
        panic!("there are {} viewports", viewports(ui).len());
    };
    viewport
}

fn rect_of(viewport: &ViewportOutput) -> Rect {
    Rect::from_min_size(viewport.pos, viewport.size)
}

#[test]
fn a_window_can_leave_and_come_back() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "Tools", [50.0, 50.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(viewports(&ui).is_empty());
    let lists = ui.ctx.output().draw_data.lists().len();
    assert_eq!(lists, 1);

    // To the right, out of the window.
    let from = seen.title("Tools");
    ui.drag(from, from + vec2(700.0, 60.0), build);
    let expected = Rect::from_min_size([750.0, 110.0], [200.0, 150.0]);
    assert_eq!(seen.rect("Tools"), expected);
    let viewport = other(&ui);
    assert_eq!(rect_of(viewport), expected);
    assert_eq!(viewport.id, seen.viewport("Tools"));
    assert_eq!(viewport.title, "Tools");
    assert_eq!((viewport.scale, viewport.monitor), (1.0, Some(0)));
    assert!(viewport.flags.contains(ViewportFlags::NO_DECORATION));
    assert!(!viewport.flags.contains(ViewportFlags::NO_INPUTS));
    assert_eq!(viewport.draw_data.target_size(), [200, 150]);
    assert_eq!(viewport.draw_data.lists().len(), 1);
    assert!(ui.ctx.output().draw_data.lists().is_empty());

    // A part of it outside is enough to need a window for all of it.
    let from = seen.title("Tools");
    ui.drag(from, from - vec2(250.0, 0.0), build);
    assert_eq!(rect_of(other(&ui)).min, vec2(500.0, 110.0));

    let from = seen.title("Tools");
    ui.drag(from, from - vec2(200.0, 0.0), build);
    assert_eq!(seen.rect("Tools").min, vec2(300.0, 110.0));
    assert_eq!(seen.viewport("Tools"), MAIN);
    assert!(viewports(&ui).is_empty());
    assert_eq!(ui.ctx.output().draw_data.lists().len(), 1);
}

#[test]
fn while_it_is_moved_a_window_stays_in_its_viewport() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "Tools", [700.0, 50.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    let id = other(&ui).id;
    let from = seen.title("Tools");
    ui.move_mouse(from);
    ui.settle(build);
    ui.press(LEFT);
    ui.frame(build);
    for step in 0..20 {
        ui.move_mouse(from - vec2(step as f32 * 30.0, 0.0));
        ui.frame(build);
        assert_eq!(other(&ui).id, id, "step {step}");
        assert_eq!(rect_of(other(&ui)), seen.rect("Tools"));
    }
    ui.release(LEFT);
    ui.settle(build);
    assert!(viewports(&ui).is_empty());
}

#[test]
fn nothing_can_leave_without_support_or_without_monitors() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "Tools", [50.0, 50.0]);
    };
    let leave = |ui: &mut Harness| {
        ui.settle(build);
        let from = seen.title("Tools");
        ui.drag(from, from + vec2(700.0, 60.0), build);
        assert!(viewports(ui).is_empty());
        assert_eq!(seen.viewport("Tools"), MAIN);
        // It has stayed within reach.
        assert!(seen.rect("Tools").min.x < 600.0);
    };
    leave(&mut Harness::new([600.0, 400.0], 1.0));
    let mut ui = Harness::new([600.0, 400.0], 1.0);
    ui.ctx.set_viewports_supported(true);
    leave(&mut ui);
    let mut ui = harness();
    ui.ctx.config_mut().viewports = false;
    leave(&mut ui);
}

#[test]
fn turning_it_off_brings_everything_back() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "Tools", [700.0, 50.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(viewports(&ui).len(), 1);
    ui.ctx.config_mut().viewports = false;
    ui.settle(build);
    assert!(viewports(&ui).is_empty());
    assert_eq!(seen.viewport("Tools"), MAIN);
    assert!(seen.rect("Tools").min.x < 600.0);
}

#[test]
fn popups_and_menus_reach_beyond_the_window() {
    let seen = Seen::default();
    let combo = Cell::new(Vec2::ZERO);
    let menu = Cell::new(Vec2::ZERO);
    let submenu = Cell::new(Vec2::ZERO);
    let chosen = Cell::new(0);
    let build = |ui: &mut Ui| {
        seen.start();
        let window = ui.window("Tools").pos([350.0, 250.0]);
        window.size([240.0, 140.0]).menu_bar().show(|ui| {
            ui.menu_bar(|ui| {
                ui.menu("File").show(|ui| {
                    seen.note(ui, "menu");
                    ui.menu("Recent").show(|ui| {
                        seen.note(ui, "submenu");
                        for i in 0..20 {
                            ui.with_id(i, |ui| ui.menu_item("A document with a long name"));
                        }
                    });
                    submenu.set(ui.item().rect().center());
                });
                menu.set(ui.item().rect().center());
            });
            ui.dummy([10.0, 50.0]);
            let mut index = chosen.get();
            ui.combo("Number", "One").show(|ui| {
                seen.note(ui, "list");
                for i in 0..8 {
                    ui.with_id(i, |ui| ui.selectable_value("Entry", &mut index, i));
                }
            });
            chosen.set(index);
            combo.set(ui.item().rect().min + vec2(5.0, 5.0));
        });
    };
    let mut ui = harness();
    ui.ctx.config_mut().highlight_id_conflicts = false;
    ui.settle(build);
    ui.click(combo.get(), build);
    // Down from the box, although the window ends there.
    let rect = seen.rect("list");
    assert!(rect.max.y > 400.0, "{rect:?}");
    let viewport = other(&ui);
    assert_eq!(rect_of(viewport), rect);
    assert!(viewport.flags.contains(
        ViewportFlags::NO_DECORATION
            | ViewportFlags::NO_TASK_BAR_ICON
            | ViewportFlags::NO_FOCUS_ON_APPEARING
    ));
    assert_eq!(viewport.parent, Some(MAIN));

    // It can be used there, and closes.
    ui.click(vec2(rect.min.x + 20.0, rect.max.y - 15.0), build);
    assert_eq!(chosen.get(), 7);
    assert!(viewports(&ui).is_empty());

    ui.click(menu.get(), build);
    assert_eq!(seen.viewport("menu"), MAIN);
    ui.move_mouse(submenu.get());
    ui.settle(build);
    ui.settle(build);
    let rect = seen.rect("submenu");
    assert!(rect.max.y > 400.0 && rect.max.x > 600.0, "{rect:?}");
    assert_eq!(rect_of(other(&ui)), rect);
    // From one window to the other.
    for step in 0..10 {
        ui.move_mouse(submenu.get().lerp(rect.center(), step as f32 / 9.0));
        ui.settle(build);
        assert!(seen.0.borrow().contains_key("submenu"), "step {step}");
    }
}

#[test]
fn popups_stay_on_the_monitor() {
    let seen = Seen::default();
    let combo = Cell::new(Vec2::ZERO);
    let build = |ui: &mut Ui| {
        seen.start();
        // Just above the task bar.
        let window = ui.window("Tools").pos([900.0, 640.0]);
        window.size([240.0, 90.0]).show(|ui| {
            ui.combo("Number", "One").show(|ui| {
                seen.note(ui, "list");
                for i in 0..8 {
                    ui.with_id(i, |ui| ui.selectable("Entry", false));
                }
            });
            combo.set(ui.item().rect().min + vec2(5.0, 5.0));
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(combo.get(), build);
    let rect = seen.rect("list");
    assert!(rect.max.y < combo.get().y, "{rect:?}");
    // It belongs to the window that it was opened from.
    let [tools, list] = viewports(&ui) else {
        panic!("two windows are outside");
    };
    assert_eq!(list.parent, Some(tools.id));
    assert_eq!(rect_of(list), rect);
}

#[test]
fn tooltips_get_a_window_that_the_mouse_goes_through() {
    let button = Cell::new(Vec2::ZERO);
    let build = |ui: &mut Ui| {
        let window = ui.window("Tools").pos([450.0, 340.0]).size([140.0, 60.0]);
        window.show(|ui| {
            ui.button("Button");
            button.set(ui.item().rect().center());
            ui.item_tooltip("This is explained\nin several\nlines.");
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse(button.get());
    ui.settle(build);
    for _ in 0..60 {
        ui.frame(build);
    }
    let viewport = other(&ui);
    assert!(
        viewport
            .flags
            .contains(ViewportFlags::NO_INPUTS | ViewportFlags::TOP_MOST)
    );
    assert!(viewport.pos.y + viewport.size.y > 400.0);
}

#[test]
fn moving_the_main_window_leaves_the_others_where_they_are() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "Inside", [50.0, 50.0]);
        seen.window(ui, "Outside", [700.0, 50.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    let shift = |by: Vec2| {
        monitors(1.0).map(|monitor| Monitor {
            rect: monitor.rect.translate(-by),
            work_rect: monitor.work_rect.translate(-by),
            ..monitor
        })
    };
    ui.ctx.move_main_viewport([30.0, -20.0]);
    ui.ctx.set_monitors(shift(vec2(30.0, -20.0)));
    ui.frame(build);
    assert_eq!(seen.rect("Inside").min, vec2(50.0, 50.0));
    assert_eq!(seen.rect("Outside").min, vec2(670.0, 70.0));
    assert_eq!(rect_of(other(&ui)), seen.rect("Outside"));
    assert_eq!(seen.rect("Outside").size(), vec2(200.0, 150.0));

    // When it is over the other one, that becomes a part of it.
    ui.ctx.move_main_viewport([400.0, 0.0]);
    ui.ctx.set_monitors(shift(vec2(430.0, -20.0)));
    ui.settle(build);
    assert_eq!(seen.rect("Outside").min, vec2(270.0, 70.0));
    assert!(viewports(&ui).is_empty());
}

#[test]
fn the_system_can_move_resize_and_close_a_window() {
    let seen = Seen::default();
    let open = Cell::new(true);
    let build = |ui: &mut Ui| {
        seen.start();
        let mut is_open = open.get();
        let window = ui.window("Tools").default_pos([700.0, 50.0]);
        let window = window.default_size([200.0, 150.0]).open(&mut is_open);
        window.show(|ui| seen.note(ui, "Tools"));
        open.set(is_open);
        seen.window(ui, "Inside", [50.0, 50.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    let id = other(&ui).id;
    let moved = ViewportEvent::Moved {
        pos: vec2(800.0, 300.0),
        monitor: Some(0),
    };
    ui.ctx.push_viewport_event(id, moved);
    ui.frame(build);
    assert_eq!(seen.rect("Tools").min, vec2(800.0, 300.0));
    let resized = ViewportEvent::Resized(vec2(320.0, 240.0));
    ui.ctx.push_viewport_event(id, resized);
    ui.settle(build);
    let expected = Rect::from_min_size([800.0, 300.0], [320.0, 240.0]);
    assert_eq!(seen.rect("Tools"), expected);
    assert_eq!(rect_of(other(&ui)), expected);

    ui.ctx
        .push_viewport_event(id, ViewportEvent::Minimized(true));
    ui.settle(build);
    assert_eq!(other(&ui).draw_data.target_size(), [0, 0]);
    ui.ctx
        .push_viewport_event(id, ViewportEvent::Minimized(false));
    ui.settle(build);

    ui.ctx
        .push_viewport_event(id, ViewportEvent::CloseRequested);
    ui.settle(build);
    assert!(!open.get());
    assert!(viewports(&ui).is_empty());
    assert!(seen.0.borrow().contains_key("Inside"));
    // What concerns a window that is gone is too late.
    ui.ctx.push_viewport_event(id, moved);
    ui.settle(build);
}

#[test]
fn the_focus_follows_that_of_the_system() {
    let focused = Cell::new("");
    let build = |ui: &mut Ui| {
        focused.set("none");
        for (name, pos) in [("Inside", [50.0, 50.0]), ("Outside", [700.0, 50.0])] {
            let window = ui.window(name).default_pos(pos);
            window.default_size([200.0, 150.0]).show(|ui| {
                ui.button("Button");
                if ui.is_window_focused() {
                    focused.set(name);
                }
            });
        }
    };
    let mut ui = harness();
    ui.settle(build);
    let id = other(&ui).id;
    let focus = |ui: &mut Harness, from: ViewportId, to: ViewportId| {
        let events = [
            (from, ViewportEvent::Focused(false)),
            (to, ViewportEvent::Focused(true)),
        ];
        for (id, event) in events {
            ui.ctx.push_viewport_event(id, event);
        }
        ui.settle(build);
    };
    focus(&mut ui, id, MAIN);
    ui.click([100.0, 150.0], build);
    assert_eq!(focused.get(), "Inside");
    focus(&mut ui, MAIN, id);
    assert_eq!(focused.get(), "Outside");
    focus(&mut ui, id, MAIN);
    assert_eq!(focused.get(), "Inside");
    // Nothing in the main window had it.
    ui.click([400.0, 300.0], build);
    assert_eq!(focused.get(), "none");
    focus(&mut ui, MAIN, id);
    focus(&mut ui, id, MAIN);
    assert_eq!(focused.get(), "none");
}

#[test]
fn choosing_a_window_with_the_keyboard_asks_the_system() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "Inside", [50.0, 50.0]);
        seen.window(ui, "Outside", [700.0, 50.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    let id = other(&ui).id;
    let mut wanted = Vec::new();
    for _ in 0..2 {
        ui.hold(Modifiers::CTRL);
        ui.press_key(Key::Tab, true);
        ui.press_key(Key::Tab, false);
        ui.settle(build);
        ui.hold(Modifiers::empty());
        for _ in 0..3 {
            wanted.extend(ui.frame(build).focus_viewport);
        }
        ui.settle(build);
    }
    assert_eq!(wanted, [MAIN, id]);
}

#[test]
fn only_the_window_in_front_is_hovered() {
    let seen = Seen::default();
    let hovered = Cell::new("");
    let build = |ui: &mut Ui| {
        seen.start();
        hovered.set("none");
        for (name, pos) in [("Inside", [300.0, 50.0]), ("Outside", [450.0, 80.0])] {
            let window = ui.window(name).default_pos(pos);
            window.default_size([250.0, 150.0]).show(|ui| {
                seen.note(ui, name);
                if ui.is_window_hovered() {
                    hovered.set(name);
                }
            });
        }
    };
    let mut ui = harness();
    ui.settle(build);
    let id = other(&ui).id;
    ui.move_mouse([500.0, 150.0]);
    ui.settle(build);
    assert_eq!(hovered.get(), "Outside");
    // The platform may know better.
    ui.ctx.push_event(Event::MouseViewport(Some(MAIN)));
    ui.settle(build);
    assert_eq!(hovered.get(), "Inside");
    ui.ctx.push_event(Event::MouseViewport(Some(id)));
    ui.settle(build);
    assert_eq!(hovered.get(), "Outside");
    // Or it has to be found out by which one had the focus last.
    ui.ctx.push_event(Event::MouseViewport(None));
    ui.ctx.push_viewport_event(id, ViewportEvent::Focused(true));
    ui.ctx
        .push_viewport_event(id, ViewportEvent::Focused(false));
    ui.ctx
        .push_viewport_event(MAIN, ViewportEvent::Focused(true));
    ui.settle(build);
    assert_eq!(hovered.get(), "Inside");
}

#[test]
fn windows_can_be_docked_outside() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "One", [700.0, 50.0]);
        seen.window(ui, "Two", [1000.0, 50.0]);
        seen.window(ui, "Inside", [50.0, 50.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    let first = seen.viewport("One");
    assert_eq!(viewports(&ui).len(), 2);

    // Next to the other one.
    let target = seen.rect("One");
    let box_right = target.center() + vec2(30.0, 0.0);
    ui.drag(seen.title("Two"), box_right, build);
    assert_eq!(viewports(&ui).len(), 1);
    // The window of the system that was there is still the same.
    assert_eq!(other(&ui).id, first);
    assert_eq!(rect_of(other(&ui)), target);
    assert_eq!(seen.viewport("Two"), first);
    assert!(seen.rect("Two").min.x > seen.rect("One").min.x);

    // Pulled out by its tab.
    let tab = seen.rect("Two").min + vec2(40.0, 10.0);
    ui.drag(tab, tab + vec2(300.0, 100.0), build);
    assert_eq!(viewports(&ui).len(), 2);
    assert_eq!(seen.viewport("One"), first);
    assert_ne!(seen.viewport("Two"), first);
    assert_eq!(seen.rect("One"), target);

    // Into the application's window, and out of there again.
    let inside = seen.rect("Inside");
    ui.drag(seen.title("Two"), inside.center(), build);
    assert_eq!(other(&ui).id, first);
    assert_eq!(seen.viewport("Two"), MAIN);
    assert_eq!(seen.rect("Two"), inside);
    let tab = seen.rect("Two").min + vec2(120.0, 10.0);
    ui.drag(tab, tab + vec2(800.0, 200.0), build);
    assert_ne!(seen.viewport("Two"), MAIN);
    assert_eq!(viewports(&ui).len(), 2);
}

#[test]
fn a_docked_group_can_leave_the_dock_space() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        ui.main_dock_space()
            .default_layout(|dock| {
                let left = dock.split(Dir::Left, 0.4);
                dock.add(left, "One");
                dock.add(left, "Two");
            })
            .show();
        seen.window(ui, "One", [0.0, 0.0]);
        seen.window(ui, "Two", [0.0, 0.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(viewports(&ui).is_empty());
    let shown = |seen: &Seen| {
        let names = ["One", "Two"];
        let shown = names.map(|name| seen.0.borrow().contains_key(name));
        names[usize::from(!shown[0])]
    };
    let rect = seen.rect(shown(&seen));
    let empty = vec2(rect.max.x - 40.0, rect.min.y + 10.0);
    ui.drag(empty, empty + vec2(700.0, 50.0), build);
    let name = shown(&seen);
    assert_eq!(rect_of(other(&ui)), seen.rect(name));
    assert_eq!(seen.viewport(name), other(&ui).id);
    assert_eq!(other(&ui).title, name);
}

#[test]
fn another_monitor_has_its_own_scale() {
    let seen = Seen::default();
    let line = Cell::new((0.0, 0.0));
    let build = |ui: &mut Ui| {
        seen.start();
        let window = ui.window("Tools").default_pos([700.0, 50.0]);
        window.default_size([200.0, 150.0]).show(|ui| {
            ui.button("Button");
            seen.note(ui, "Tools");
            line.set((ui.viewport().scale, ui.item().rect().height()));
        });
        // The rest is not affected.
        ui.window("Inside").pos([10.0, 10.0]).show(|ui| {
            ui.button("Button");
            assert_eq!(ui.viewport().scale, 1.0);
            assert_eq!(ui.item().rect().height(), BAR);
        });
    };
    let mut ui = harness_with(1.5);
    ui.settle(build);
    assert_eq!(other(&ui).scale, 1.0);
    assert_eq!(line.get(), (1.0, BAR));

    let from = seen.title("Tools");
    ui.drag(from, from + vec2(900.0, 0.0), build);
    let viewport = other(&ui);
    assert_eq!((viewport.scale, viewport.monitor), (1.5, Some(1)));
    assert_eq!(viewport.size, vec2(200.0, 150.0));
    assert_eq!(viewport.draw_data.target_size(), [300, 225]);
    let (scale, height) = line.get();
    assert_eq!(scale, 1.5);
    // Whole pixels there, which are not whole ones here.
    assert!((height * 1.5 - (height * 1.5).round()).abs() < 0.001);
    assert!((height - BAR).abs() < 1.0);

    // Between the two, the scale stays as it is once the mouse button is released.
    let from = seen.title("Tools");
    let to = vec2(1330.0, from.y);
    ui.drag(from, to, build);
    let viewport = other(&ui);
    assert_eq!((viewport.scale, viewport.monitor), (1.5, Some(1)));
    assert!(viewport.pos.x < 1320.0);
    let from = seen.title("Tools");
    ui.drag(from, from - vec2(30.0, 0.0), build);
    assert_eq!(other(&ui).scale, 1.0);
}

#[test]
fn settings_remember_windows_outside() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "One", [50.0, 50.0]);
        seen.window(ui, "Two", [50.0, 250.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    ui.drag(seen.title("One"), [-300.0, 100.0], build);
    let outside = seen.rect("One");
    assert_eq!(outside.min, vec2(-400.0, 90.0));
    let settings = ui.ctx.save_settings();

    let mut ui = harness();
    ui.ctx.load_settings(&settings);
    ui.settle(build);
    assert_eq!(seen.rect("One"), outside);
    assert_eq!(rect_of(other(&ui)), outside);

    // The monitor is gone, so it comes to where there is one.
    let mut ui = harness();
    let [monitor, _] = monitors(1.0);
    let rect = Rect::new([-100.0, -100.0], [1000.0, 700.0]);
    ui.ctx.set_monitors([Monitor {
        rect,
        work_rect: rect,
        ..monitor
    }]);
    ui.ctx.load_settings(&settings);
    ui.settle(build);
    assert!(seen.rect("One").overlaps(rect));
}

#[test]
fn a_window_can_be_kept_inside_or_outside() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        let window = ui.window("Kept").viewport(MAIN);
        window.default_pos([500.0, 50.0]).show(|ui| {
            ui.dummy([200.0, 50.0]);
            seen.note(ui, "Kept");
        });
        let class = WindowClass::new("own")
            .own_viewport()
            .viewport_flags(ViewportFlags::TOP_MOST, ViewportFlags::NO_DECORATION);
        let window = ui.window("Own").class(class);
        window.pos([50.0, 200.0]).show(|ui| seen.note(ui, "Own"));
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(seen.viewport("Kept"), MAIN);
    assert_ne!(seen.viewport("Own"), MAIN);
    let flags = other(&ui).flags;
    assert!(flags.contains(ViewportFlags::TOP_MOST));
    assert!(!flags.contains(ViewportFlags::NO_DECORATION));

    ui.ctx.config_mut().viewports_merge = false;
    ui.settle(build);
    assert_eq!(seen.viewport("Kept"), MAIN);
}

#[test]
fn a_modal_window_darkens_all_others() {
    let is_open = Cell::new(false);
    let build = |ui: &mut Ui| {
        let window = ui.window("Outside").pos([700.0, 50.0]);
        window.size([200.0, 150.0]).show(|ui| {
            if ui.button("Ask") || is_open.get() {
                ui.open_popup_with("Really?", ur_gui::PopupFlags::NO_REOPEN);
            }
            ui.modal("Really?").show(|ui| {
                ui.text("Yes");
                assert_ne!(ui.viewport().id, MAIN);
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let before = ui.ctx.output().draw_data.total_vertices();
    let outside = other(&ui).draw_data.total_vertices();
    is_open.set(true);
    ui.settle(build);
    // It is in the middle of the window that has opened it.
    assert!(ui.ctx.output().draw_data.total_vertices() > before);
    let shown = &viewports(&ui)[0];
    assert!(shown.draw_data.total_vertices() > outside);
}

#[test]
fn text_is_typed_into_the_right_window() {
    let place = Cell::new(Vec2::ZERO);
    let build = |ui: &mut Ui| {
        ui.window("Outside").pos([700.0, 50.0]).show(|ui| {
            let mut text = String::from("Text");
            ui.input_text("Name", &mut text);
            place.set(ui.item().rect().min + vec2(10.0, 10.0));
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(place.get(), build);
    let area = ui.ctx.output().text_input.expect("it is being edited");
    assert_eq!(area.viewport, other(&ui).id);
    assert!(rect_of(other(&ui)).contains_rect(area.cursor));
}

/// Does what users do, in any order, and looks at what must always be true.
fn use_at_random(seed: u32) {
    let mut state = seed.wrapping_mul(0x9E37_79B9) | 1;
    let mut random = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % limit
    };
    const NAMES: [&str; 4] = ["One", "Two", "Three", "Four"];
    let seen = Seen::default();
    let shown = [true; 4].map(Cell::new);
    let has_space = Cell::new(false);
    let build = |ui: &mut Ui| {
        seen.start();
        if has_space.get() {
            ui.main_dock_space().show();
        }
        for (i, name) in NAMES.into_iter().enumerate() {
            let mut is_open = shown[i].get();
            if !is_open {
                continue;
            }
            let window = ui.window(name).default_pos([20.0 + i as f32 * 220.0, 40.0]);
            let window = window.default_size([200.0, 150.0]).open(&mut is_open);
            window.show(|ui| {
                seen.note(ui, name);
                ui.button("Button");
                ui.item_tooltip("Explanation");
                ui.item_context_menu(|ui| ui.menu_item("Entry"));
                let mut index = 0;
                ui.combo_index("List", &mut index, &["A", "B", "C", "D"]);
            });
            shown[i].set(is_open);
        }
    };
    let mut ui = harness_with([1.0, 1.5, 2.0][random(3)]);
    let check = |ui: &Harness, what: &str| {
        let output = ui.ctx.output();
        for (i, viewport) in output.viewports.iter().enumerate() {
            let what = format!(
                "seed {seed}, {what}, {:?} {:?}",
                rect_of(viewport),
                viewport.scale
            );
            let others = &output.viewports[i + 1..];
            assert!(others.iter().all(|v| v.id != viewport.id), "{what}");
            assert_ne!(viewport.id, MAIN, "{what}");
            assert!(viewport.size.x > 0.0 && viewport.size.y > 0.0, "{what}");
            let pixels = viewport.pos * viewport.scale;
            assert!((pixels - pixels.round()).length() < 0.02, "{what}");
            assert!(!viewport.draw_data.lists().is_empty(), "{what}");
            assert_eq!(viewport.draw_data.pos, viewport.pos, "{what}");
        }
        for (name, (rect, id)) in &*seen.0.borrow() {
            let around = if *id == MAIN {
                Rect::from_min_size([0.0, 0.0], [600.0, 400.0])
            } else {
                let mut viewports = output.viewports.iter();
                match viewports.find(|viewport| viewport.id == *id) {
                    Some(viewport) => rect_of(viewport),
                    // It is still being measured.
                    None => continue,
                }
            };
            assert!(rect.overlaps(around), "seed {seed}, {what}, {name}");
        }
    };
    ui.settle(build);
    for step in 0..60 {
        let open: Vec<_> = seen.0.borrow().values().map(|(rect, _)| *rect).collect();
        let anywhere = vec2(random(2800) as f32 - 500.0, random(900) as f32 - 250.0);
        let what = random(12);
        let name = format!("step {step}, action {what}");
        match (what, open.is_empty()) {
            (0..=4, false) => {
                let rect = open[random(open.len())];
                let from = rect.min + vec2(20.0 + random(120) as f32, 10.0);
                let to = if random(2) == 0 {
                    let target = open[random(open.len())];
                    target.center() + vec2([0.0, 30.0, -30.0][random(3)], 0.0)
                } else {
                    anywhere
                };
                ui.move_mouse(from);
                ui.settle(build);
                ui.press(LEFT);
                ui.frame(build);
                for step in 1..=5 {
                    ui.move_mouse(from.lerp(to, step as f32 / 5.0).round());
                    ui.frame(build);
                    check(&ui, &name);
                }
                ui.release(LEFT);
            }
            (5, false) => {
                let rect = open[random(open.len())];
                let corner = rect.max - vec2(2.0, 2.0);
                ui.drag(
                    corner,
                    corner + vec2(random(200) as f32 - 100.0, 40.0),
                    build,
                );
            }
            (6 | 7, false) => {
                let rect = open[random(open.len())];
                let at = rect.min + vec2(20.0, 38.0 + random(40) as f32);
                ui.move_mouse(at);
                ui.press([LEFT, MouseButton::Right][random(2)]);
                ui.frame(build);
                ui.release(LEFT);
                ui.release(MouseButton::Right);
            }
            (8, _) => {
                let by = vec2(random(200) as f32 - 100.0, random(100) as f32 - 50.0);
                ui.ctx.move_main_viewport(by);
            }
            (9, _) => {
                let id = viewports(&ui).first().map(|viewport| viewport.id);
                let event = match random(4) {
                    0 => ViewportEvent::CloseRequested,
                    1 => ViewportEvent::Resized(vec2(250.0, 180.0)),
                    2 => ViewportEvent::Focused(true),
                    _ => ViewportEvent::Moved {
                        pos: anywhere,
                        monitor: None,
                    },
                };
                if let Some(id) = id {
                    ui.ctx.push_viewport_event(id, event);
                }
            }
            (10, _) => has_space.set(!has_space.get()),
            _ => shown[random(4)].set(true),
        }
        for _ in 0..4 {
            ui.frame(build);
            check(&ui, &name);
        }
        ui.settle(build);
        check(&ui, &name);
    }
}

#[test]
fn survives_random_use() {
    for seed in 0..40 {
        use_at_random(seed);
    }
}

#[test]
fn a_window_without_inputs_does_not_get_in_the_way() {
    let hovered = Cell::new(false);
    let build = |ui: &mut Ui| {
        let window = ui.window("Below").pos([700.0, 50.0]).size([200.0, 150.0]);
        window.show(|ui| hovered.set(ui.is_window_hovered()));
        ui.window("Above")
            .pos_when(Cond::Once, [750.0, 80.0])
            .size([200.0, 150.0])
            .flags(WindowFlags::NO_INPUTS)
            .show(|ui| ui.text("Text"));
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse([800.0, 130.0]);
    ui.settle(build);
    assert!(hovered.get());
}

#[test]
fn looks_like_windows_on_a_desktop() {
    let combo = Cell::new(Vec2::ZERO);
    let build = |ui: &mut Ui| {
        ui.window("Inside").pos([20.0, 20.0]).show(|ui| {
            ui.text("In the application's window");
            ui.button("Button");
        });
        for (name, pos) in [("Files", [340.0, 60.0]), ("Search", [100.0, 220.0])] {
            let window = ui.window(name).default_pos(pos);
            window.default_size([240.0, 130.0]).show(|ui| {
                ui.text_fmt(format_args!("{name} go here"));
                let mut index = 1;
                let names = ["One", "Two", "Three", "Four", "Five", "Six"];
                ui.combo_index("Number", &mut index, &names);
                if name == "Files" {
                    combo.set(ui.item().rect().min + vec2(8.0, 8.0));
                }
            });
        }
    };
    // Coarser and finer than the application's window.
    for (name, scale) in [("viewports", 1.0), ("viewports_scaled", 2.0)] {
        let mut ui = Harness::new([420.0, 260.0], 1.0);
        ui.ctx.set_viewports_supported(true);
        let rect = Rect::from_min_size([-100.0, -100.0], [1000.0, 700.0]);
        ui.ctx.set_monitors([Monitor {
            rect,
            work_rect: rect,
            scale,
            subpixels: Subpixels::Unknown,
        }]);
        ui.settle(build);
        ui.click(combo.get(), build);
        assert_eq!(viewports(&ui).len(), 3);
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/ui");
        let area = Rect::from_min_size([-20.0, -20.0], [640.0, 400.0]);
        let image = ui.desktop_image(area, [40, 44, 52, 255]);
        assert_golden(&directory, name, &image, Tolerance::SAME_RENDERER);
    }
}
