//! Using everything with the keyboard only.

mod common;

use std::cell::{Cell, RefCell};

use common::{Places, keys};
use ur_gui::input::{Key, KeyChord, Modifiers};
use ur_gui::{ChildFlags, ItemFlags, Repaint, Ui, WindowFlags};
use ur_gui_test::Harness;

fn harness() -> Harness {
    Harness::new([800.0, 600.0], 1.0)
}

/// Which item has the focus, and what was pressed.
#[derive(Default)]
struct Seen {
    focused: Cell<&'static str>,
    pressed: RefCell<Vec<&'static str>>,
    places: Places,
}

impl Seen {
    fn note(&self, ui: &Ui, name: &'static str) {
        if ui.item().focused() {
            self.focused.set(name);
        }
        self.places.note(ui, name);
    }

    fn button(&self, ui: &mut Ui, name: &'static str) {
        if ui.button(name) {
            self.pressed.borrow_mut().push(name);
        }
        self.note(ui, name);
    }

    fn after(
        &self,
        ui: &mut Harness,
        chord: impl Into<KeyChord>,
        mut build: impl FnMut(&mut Ui),
    ) -> &'static str {
        keys(ui, [chord], &mut build);
        self.focused.set("");
        ui.frame(build);
        self.focused.get()
    }
}

/// A grid of buttons.
fn grid(ui: &mut Ui, seen: &Seen) {
    ui.window("grid")
        .pos([20.0, 20.0])
        .size([300.0, 200.0])
        .show(|ui| {
            for row in [["a1", "a2", "a3"], ["b1", "b2", "b3"], ["c1", "c2", "c3"]] {
                for (i, name) in row.into_iter().enumerate() {
                    if i > 0 {
                        ui.same_line();
                    }
                    seen.button(ui, name);
                }
            }
        });
}

#[test]
fn the_arrow_keys_go_to_the_next_item() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| grid(ui, &seen);
    let mut ui = harness();
    ui.settle(build);
    let hidden = ui.image([0; 4]);
    let mut go = |key: Key| seen.after(&mut ui, key, build);
    // The first key only shows where the focus is.
    assert_eq!(go(Key::RightArrow), "a1");
    assert_eq!(go(Key::RightArrow), "a2");
    assert_eq!(go(Key::DownArrow), "b2");
    assert_eq!(go(Key::RightArrow), "b3");
    assert_eq!(go(Key::RightArrow), "b3", "there is nothing more");
    assert_eq!(go(Key::DownArrow), "c3");
    assert_eq!(go(Key::LeftArrow), "c2");
    assert_eq!(go(Key::Home), "a2");
    assert_eq!(go(Key::End), "c2");
    assert_eq!(go(Key::UpArrow), "b2");
    assert!(ui.image([0; 4]) != hidden, "a frame around it");
    for key in [Key::Space, Key::Enter] {
        keys(&mut ui, [key], build);
    }
    assert_eq!(seen.pressed.take(), ["b2", "b2"]);
    ui.sleep(1.0);
    ui.settle(build);
    assert_eq!(ui.frame(build).repaint, Repaint::Idle);
    assert!(ui.frame(build).wants_keyboard);
}

#[test]
fn the_mouse_and_the_keyboard_take_turns() {
    let seen = Seen::default();
    let hovered = Cell::new(false);
    let build = |ui: &mut Ui| {
        grid(ui, &seen);
        hovered.set(ui.is_nav_cursor_visible());
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(seen.places.at("c1"), build);
    assert!(!hovered.get());
    seen.pressed.take();
    // The keyboard goes on from what was clicked.
    assert_eq!(seen.after(&mut ui, Key::RightArrow, build), "c2");
    assert!(hovered.get());
    ui.click(seen.places.at("a1"), build);
    assert!(!hovered.get());
    assert_eq!(seen.pressed.take(), ["a1"]);
}

#[test]
fn tab_goes_through_everything() {
    let seen = Seen::default();
    let text = RefCell::new(String::from("text"));
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([20.0, 20.0])
            .size([300.0, 200.0])
            .show(|ui| {
                seen.button(ui, "first");
                ui.input_text("##t", &mut text.borrow_mut());
                seen.note(ui, "text");
                ui.with_item_flags(ItemFlags::NO_TAB_STOP, true, |ui| {
                    seen.button(ui, "skipped")
                });
                ui.disabled(true, |ui| seen.button(ui, "disabled"));
                seen.button(ui, "last");
            });
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(seen.after(&mut ui, Key::Tab, build), "first");
    assert_eq!(seen.after(&mut ui, Key::Tab, build), "text");
    // All of it is selected, as one would expect.
    ui.type_text("new");
    ui.settle(build);
    assert_eq!(*text.borrow(), "new");
    assert_eq!(seen.after(&mut ui, Key::Tab, build), "last");
    assert_eq!(seen.after(&mut ui, Key::Tab, build), "first");
    let back = Modifiers::SHIFT + Key::Tab;
    assert_eq!(seen.after(&mut ui, back, build), "last");
    assert_eq!(seen.after(&mut ui, back, build), "text");
    assert_eq!(seen.after(&mut ui, back, build), "first");
    assert!(seen.pressed.borrow().is_empty());
}

#[test]
fn it_scrolls_along() {
    const NAMES: [&str; 30] = [
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
        "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29",
    ];
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([20.0, 20.0])
            .size([300.0, 200.0])
            .show(|ui| {
                for name in NAMES {
                    seen.button(ui, name);
                }
            });
    };
    let mut ui = harness();
    ui.settle(build);
    let is_seen = |name| {
        let rect = seen.places.rect(name);
        rect.min.y >= 20.0 && rect.max.y <= 220.0
    };
    assert_eq!(seen.after(&mut ui, Key::DownArrow, build), "0");
    for name in &NAMES[1..12] {
        assert_eq!(seen.after(&mut ui, Key::DownArrow, build), *name);
        assert!(is_seen(name), "{name}");
    }
    let paged = seen.after(&mut ui, Key::PageDown, build);
    let paged = paged.parse::<usize>().unwrap();
    assert!((13..=25).contains(&paged), "{paged}");
    assert_eq!(seen.after(&mut ui, Key::End, build), "29");
    assert!(is_seen("29"));
    assert_eq!(seen.after(&mut ui, Key::Home, build), "0");
    assert!(is_seen("0"));
}

#[test]
fn child_windows_are_entered_with_enter() {
    let seen = Seen::default();
    let flattened = Cell::new(false);
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([20.0, 20.0])
            .size([300.0, 300.0])
            .show(|ui| {
                seen.button(ui, "above");
                let flags = if flattened.get() {
                    ChildFlags::NAV_FLATTENED
                } else {
                    ChildFlags::empty()
                };
                ui.child("child")
                    .size([0.0, 100.0])
                    .border()
                    .flags(flags)
                    .show(|ui| {
                        seen.button(ui, "in1");
                        seen.button(ui, "in2");
                    });
                seen.button(ui, "below");
            });
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(seen.after(&mut ui, Key::DownArrow, build), "above");
    // The child as a whole.
    assert_eq!(seen.after(&mut ui, Key::DownArrow, build), "");
    assert_eq!(seen.after(&mut ui, Key::DownArrow, build), "below");
    seen.after(&mut ui, Key::UpArrow, build);
    assert_eq!(seen.after(&mut ui, Key::Enter, build), "in1");
    assert_eq!(seen.after(&mut ui, Key::DownArrow, build), "in2");
    assert_eq!(seen.after(&mut ui, Key::DownArrow, build), "in2");
    seen.after(&mut ui, Key::Escape, build);
    assert_eq!(seen.after(&mut ui, Key::DownArrow, build), "below");
    // As if there were no child.
    flattened.set(true);
    ui.settle(build);
    assert_eq!(seen.after(&mut ui, Key::UpArrow, build), "in2");
    assert_eq!(seen.after(&mut ui, Key::UpArrow, build), "in1");
    assert_eq!(seen.after(&mut ui, Key::UpArrow, build), "above");
}

#[test]
fn ctrl_tab_goes_to_other_windows() {
    let (focused, listed) = (Cell::new(""), Cell::new(false));
    let build = |ui: &mut Ui| {
        for (i, name) in ["One", "Two", "Three"].into_iter().enumerate() {
            ui.window(name)
                .default_pos([20.0 + i as f32 * 150.0, 20.0])
                .default_size([140.0, 100.0])
                .show(|ui| {
                    ui.button("Button");
                    if ui.is_window_focused() {
                        focused.set(name);
                    }
                });
        }
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(focused.get(), "Three");
    let tab = |ui: &mut Harness, modifiers, times| {
        ui.hold(modifiers);
        for _ in 0..times {
            ui.press_key(Key::Tab, true);
            ui.press_key(Key::Tab, false);
            ui.frame(build);
        }
        ui.hold(Modifiers::empty());
        ui.settle(build);
        focused.get()
    };
    // The one used last, as in any window manager.
    assert_eq!(tab(&mut ui, Modifiers::CTRL, 1), "Two");
    assert_eq!(tab(&mut ui, Modifiers::CTRL, 1), "Three");
    assert_eq!(tab(&mut ui, Modifiers::CTRL, 2), "One");
    // Held for longer, a list appears in the middle.
    let before = ui.image([0; 4]);
    ui.hold(Modifiers::CTRL);
    ui.press_key(Key::Tab, true);
    ui.press_key(Key::Tab, false);
    for _ in 0..30 {
        ui.frame(build);
    }
    let after = ui.image([0; 4]);
    listed.set((250..350).any(|y| before.get(400, y) != after.get(400, y)));
    assert!(listed.get());
    ui.hold(Modifiers::empty());
    ui.settle(build);
    ui.sleep(1.0);
    ui.settle(build);
    assert_eq!(focused.get(), "Three");
    assert_eq!(ui.frame(build).repaint, Repaint::Idle);
}

#[test]
fn the_application_chooses_the_focus() {
    let seen = Seen::default();
    let (focuses, open) = (Cell::new(false), Cell::new(true));
    let text = RefCell::new(String::new());
    let build = |ui: &mut Ui| {
        if open.get() {
            ui.window("w")
                .pos([20.0, 20.0])
                .size([300.0, 200.0])
                .show(|ui| {
                    seen.button(ui, "Cancel");
                    seen.button(ui, "OK");
                    ui.set_default_focus();
                    if focuses.take() {
                        ui.focus_next_item();
                    }
                    ui.input_text("##t", &mut text.borrow_mut());
                    seen.note(ui, "text");
                });
        }
    };
    let mut ui = harness();
    ui.settle(build);
    seen.focused.set("");
    ui.frame(build);
    assert_eq!(seen.focused.get(), "OK");
    keys(&mut ui, [Key::Enter], build);
    assert_eq!(seen.pressed.take(), ["OK"]);
    // Typing goes there right away.
    focuses.set(true);
    ui.settle(build);
    ui.type_text("abc");
    ui.settle(build);
    assert_eq!(*text.borrow(), "abc");
    // When the window is shown again, it starts over.
    open.set(false);
    ui.settle(build);
    open.set(true);
    ui.settle(build);
    seen.focused.set("");
    ui.frame(build);
    assert_eq!(seen.focused.get(), "OK");
}

#[test]
fn it_can_be_turned_off() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| grid(ui, &seen);
    let mut ui = harness();
    ui.ctx.config_mut().keyboard_navigation = false;
    ui.settle(build);
    keys(&mut ui, [Key::DownArrow, Key::DownArrow, Key::Enter], build);
    assert!(seen.pressed.borrow().is_empty());
    assert!(!ui.frame(build).wants_keyboard);
}

#[test]
fn some_items_and_windows_are_left_out() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([20.0, 20.0])
            .size([300.0, 200.0])
            .show(|ui| {
                seen.button(ui, "one");
                ui.with_item_flags(ItemFlags::NO_NAV, true, |ui| seen.button(ui, "two"));
                seen.button(ui, "three");
            });
        ui.window("none")
            .pos([400.0, 20.0])
            .size([100.0, 200.0])
            .flags(WindowFlags::NO_NAV_INPUTS | WindowFlags::NO_NAV_FOCUS)
            .show(|ui| ui.button("x"));
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(seen.places.at("one"), build);
    assert_eq!(seen.after(&mut ui, Key::DownArrow, build), "three");
    assert_eq!(
        seen.after(&mut ui, Modifiers::CTRL + Key::Tab, build),
        "three"
    );
}

#[test]
fn a_held_key_keeps_going() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([20.0, 20.0])
            .size([300.0, 500.0])
            .show(|ui| {
                for name in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"] {
                    seen.button(ui, name);
                }
            });
    };
    let mut ui = harness();
    ui.settle(build);
    seen.after(&mut ui, Key::DownArrow, build);
    // The system repeats it.
    for _ in 0..6 {
        ui.press_key(Key::DownArrow, true);
        ui.settle(build);
        ui.sleep(0.05);
    }
    ui.press_key(Key::DownArrow, false);
    ui.settle(build);
    assert_eq!(seen.focused.get(), "6");
}
