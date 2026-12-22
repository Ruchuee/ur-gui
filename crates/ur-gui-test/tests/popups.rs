//! Popups, modal windows, menus and tooltips, as someone uses them.

mod common;

use std::cell::{Cell, RefCell};

use common::{Places, keys, right_click};
use ur_gui::input::{Key, Modifiers, MouseButton};
use ur_gui::math::{Vec2, vec2};
use ur_gui::{HoveredFlags, MenuItem, PopupFlags, Repaint, Ui, WindowFlags};
use ur_gui_test::Harness;

/// A place where nothing is.
const NOWHERE: Vec2 = vec2(700.0, 550.0);

fn harness() -> Harness {
    Harness::new([800.0, 600.0], 1.0)
}

fn window(ui: &mut Ui, show: impl FnOnce(&mut Ui)) {
    ui.window("w")
        .pos([20.0, 20.0])
        .size([400.0, 300.0])
        .show(show);
}

/// Buttons and other things that were clicked.
#[derive(Default)]
struct Log(RefCell<Vec<String>>);

impl Log {
    fn add(&self, name: &str) {
        self.0.borrow_mut().push(name.to_owned());
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

/// A button that can be found and notes that it was clicked.
fn button(ui: &mut Ui, places: &Places, log: &Log, name: &str) -> bool {
    let clicked = ui.button(name);
    places.note(ui, name);
    if clicked {
        log.add(name);
    }
    clicked
}

fn item(ui: &mut Ui, places: &Places, log: &Log, name: &str) {
    if ui.menu_item(name) {
        log.add(name);
    }
    places.note(ui, name);
}

#[test]
fn a_popup_closes_when_something_else_is_clicked() {
    let (places, log) = (Places::default(), Log::default());
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            if button(ui, &places, &log, "Open") {
                ui.open_popup("p");
            }
            ui.same_line();
            ui.dummy([150.0, 1.0]);
            ui.same_line();
            button(ui, &places, &log, "Other");
            ui.popup("p").show(|ui| {
                ui.text("Hello");
                button(ui, &places, &log, "Inside");
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(!places.has("Inside"));
    ui.click(places.at("Open"), build);
    assert!(places.has("Inside"));
    // It appears at the mouse, on the screen.
    assert!(places.rect("Inside").min.x > places.at("Open").x);
    // Its own buttons leave it open.
    ui.click(places.at("Inside"), build);
    assert!(places.has("Inside"));
    // A click outside closes it, and does nothing else.
    log.take();
    ui.click(places.at("Other"), build);
    assert!(!places.has("Inside"));
    ui.click(places.at("Other"), build);
    assert_eq!(log.take().last().map(String::as_str), Some("Other"));
    for by_key in [true, false] {
        ui.click(places.at("Open"), build);
        assert!(places.has("Inside"));
        if by_key {
            keys(&mut ui, [Key::Escape], build);
        } else {
            ui.click(NOWHERE, build);
        }
        assert!(!places.has("Inside"));
    }
    // One that is open can stay where it is.
    ui.click(places.at("Open"), build);
    ui.frame(|ui| {
        window(ui, |ui| {
            assert!(ui.is_popup_open("p"));
            assert!(!ui.open_popup_with("p", PopupFlags::NO_REOPEN));
            ui.popup("p").show(|ui| ui.close_popup());
        });
    });
    ui.settle(build);
    assert!(!places.has("Inside"));
}

#[test]
fn a_popup_closes_when_it_is_no_longer_shown() {
    let shown = Cell::new(true);
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            if shown.get() {
                ui.popup("p").show(|ui| ui.text("Hello"));
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.frame(|ui| {
        window(ui, |ui| {
            ui.open_popup("p");
            ui.popup("p").show(|ui| ui.text("Hello"));
        });
    });
    ui.settle(build);
    assert!(ui.frame(build).wants_mouse, "the next click is for it");
    shown.set(false);
    ui.settle(build);
    ui.settle(build);
    shown.set(true);
    ui.settle(build);
    let is_open = Cell::new(true);
    ui.frame(|ui| is_open.set(ui.is_any_popup_open()));
    assert!(!is_open.get());
}

#[test]
fn choosing_something_closes_the_popup() {
    let (places, chosen) = (Places::default(), Cell::new(None));
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            ui.button("Choose");
            places.note(ui, "Choose");
            if ui.item().clicked(MouseButton::Left) {
                ui.open_popup("fruit");
            }
            ui.popup("fruit").show(|ui| {
                for name in ["Apple", "Banana"] {
                    if ui.selectable(name, false) {
                        chosen.set(Some(name));
                    }
                    places.note(ui, name);
                }
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("Choose"), build);
    ui.click(places.at("Banana"), build);
    assert_eq!(chosen.get(), Some("Banana"));
    assert!(!places.has("Banana"));
}

#[test]
fn a_modal_window_blocks_everything_else() {
    let (places, log) = (Places::default(), Log::default());
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            if button(ui, &places, &log, "Delete") {
                ui.open_popup("Sure?");
            }
            ui.modal("Sure?").auto_resize().show(|ui| {
                ui.text("This cannot be undone.");
                if button(ui, &places, &log, "OK") {
                    ui.close_popup();
                }
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let bright = ui.image([255; 4]);
    ui.click(places.at("Delete"), build);
    // In the middle of the screen, with everything behind it dimmed.
    let ok = places.rect("OK");
    assert!((300.0..500.0).contains(&ok.min.x) && (200.0..400.0).contains(&ok.min.y));
    ui.sleep(1.0);
    ui.settle(build);
    let dark = ui.image([255; 4]);
    let corner = |image: &ur_gui_test::Image| image.get(790, 590)[0];
    assert!(corner(&dark) < corner(&bright));

    log.take();
    ui.click(places.at("Delete"), build);
    ui.click(NOWHERE, build);
    keys(&mut ui, [Key::Escape], build);
    assert!(log.take().is_empty());
    assert!(places.has("OK"), "it asks for an answer");
    ui.click(places.at("OK"), build);
    assert!(!places.has("OK"));
    ui.sleep(1.0);
    ui.settle(build);
    assert_eq!(ui.frame(build).repaint, Repaint::Idle);
    ui.click(places.at("Delete"), build);
    assert!(places.has("OK"));
}

#[test]
fn a_modal_window_can_have_a_close_button() {
    let (places, open) = (Places::default(), Cell::new(true));
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            let mut o = open.get();
            if o && !ui.is_popup_open("Settings") {
                ui.open_popup("Settings");
            }
            let modal = ui.modal("Settings").open(&mut o).size([200.0, 100.0]);
            modal.show(|ui| {
                ui.text("Hello");
                places.note(ui, "Hello");
            });
            open.set(o);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(places.has("Hello"));
    // The top right corner.
    let start = places.rect("Hello").min;
    ui.click([start.x - 8.0 + 200.0 - 11.0, start.y - 8.0 - 11.0], build);
    assert!(!open.get());
    ui.settle(build);
    assert!(!places.has("Hello"));
}

#[test]
fn popups_can_open_others() {
    let (places, log) = (Places::default(), Log::default());
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            if button(ui, &places, &log, "One") {
                ui.open_popup("one");
            }
            ui.popup("one").show(|ui| {
                ui.dummy([100.0, 60.0]);
                if button(ui, &places, &log, "Two") {
                    ui.open_popup("two");
                }
                ui.popup("two").show(|ui| {
                    ui.dummy([100.0, 60.0]);
                    if button(ui, &places, &log, "Three") {
                        ui.close_popup();
                    }
                });
            });
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let open = |ui: &mut Harness| {
        ui.click(places.at("One"), build);
        ui.click(places.at("Two"), build);
        assert!(places.has("Three"));
    };
    open(&mut ui);
    // Only the last one closes.
    ui.click(places.at("Three"), build);
    assert!(places.has("Two") && !places.has("Three"));
    ui.click(places.at("Two"), build);
    // A click into the first one closes the second one, and Escape one after the other.
    let empty = places.rect("Two").min - vec2(0.0, 40.0);
    ui.click(empty, build);
    assert!(places.has("Two") && !places.has("Three"));
    ui.click(places.at("Two"), build);
    keys(&mut ui, [Key::Escape], build);
    assert!(places.has("Two") && !places.has("Three"));
    keys(&mut ui, [Key::Escape], build);
    assert!(!places.has("Two"));
    open(&mut ui);
    ui.click(NOWHERE, build);
    assert!(!places.has("Two") && !places.has("Three"));
}

#[test]
fn the_right_button_opens_context_menus() {
    let (places, log) = (Places::default(), Log::default());
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            ui.text("Text");
            places.note(ui, "Text");
            ui.popup("text")
                .open_on_item_click(MouseButton::Right)
                .show(|ui| item(ui, &places, &log, "Of the text"));
            // A menu appears below, so what is clicked next is above.
            button(ui, &places, &log, "Item");
            ui.item_context_menu(|ui| item(ui, &places, &log, "Of the item"));
            ui.window_context_menu(|ui| item(ui, &places, &log, "Of the window"));
        });
        ui.background_context_menu(|ui| item(ui, &places, &log, "Of the background"));
    };
    let mut ui = harness();
    ui.settle(build);
    let window = vec2(200.0, 250.0);
    let of_window = "Of the window";
    let spots = [
        (places.at("Item"), "Of the item"),
        (places.at("Text"), "Of the text"),
        (window, of_window),
        (NOWHERE, "Of the background"),
    ];
    // From one to the next, without closing anything in between.
    for (pos, name) in spots {
        right_click(&mut ui, pos, build);
        assert!(places.has(name), "{name}");
        let open = spots.iter().filter(|(_, name)| places.has(name)).count();
        assert_eq!(open, 1, "{name}");
    }
    ui.click(places.at("Of the background"), build);
    assert_eq!(log.take(), ["Of the background"]);
    assert!(!places.has("Of the background"));
}

/// A window with a menu bar.
fn menus(ui: &mut Ui, places: &Places, log: &Log) {
    places.forget();
    ui.window("w")
        .pos([20.0, 20.0])
        .size([400.0, 300.0])
        .flags(WindowFlags::MENU_BAR)
        .show(|ui| {
            ui.menu_bar(|ui| {
                ui.menu("File").show(|ui| {
                    item(ui, places, log, "New");
                    ui.menu("Recent").show(|ui| {
                        item(ui, places, log, "A");
                        item(ui, places, log, "B");
                        ui.menu("More").show(|ui| item(ui, places, log, "C"));
                        places.note(ui, "More");
                    });
                    places.note(ui, "Recent");
                    if MenuItem::new("Save").enabled(false).show(ui) {
                        log.add("Save");
                    }
                    places.note(ui, "Save");
                    if MenuItem::new("Grid").keep_open().show(ui) {
                        log.add("Grid");
                    }
                    places.note(ui, "Grid");
                });
                places.note(ui, "File");
                ui.menu("Edit").show(|ui| item(ui, places, log, "Undo"));
                places.note(ui, "Edit");
            });
            ui.button("Button");
            places.note(ui, "Button");
        });
}

#[test]
fn menus_follow_the_mouse() {
    let (places, log) = (Places::default(), Log::default());
    let build = |ui: &mut Ui| menus(ui, &places, &log);
    let mut ui = harness();
    ui.settle(build);
    // Only a click opens the first one.
    ui.move_mouse(places.at("File"));
    ui.settle(build);
    assert!(!places.has("New"));
    ui.click(places.at("File"), build);
    assert!(places.has("New"));
    // Then it is enough to go to the next one.
    ui.move_mouse(places.at("Edit"));
    ui.settle(build);
    assert!(places.has("Undo") && !places.has("New"));
    ui.move_mouse(places.at("File"));
    ui.settle(build);
    assert!(places.has("New") && !places.has("Undo"));

    // Menus in menus.
    ui.move_mouse(places.at("Recent"));
    ui.settle(build);
    assert!(places.has("A"));
    // On the way there, other items may be in between.
    let (from, to) = (places.rect("Recent").center(), places.rect("B").center());
    for step in 1..=20 {
        ui.move_mouse(from.lerp(to, step as f32 / 20.0));
        ui.frame(build);
        assert!(places.has("B"), "closed on the way");
    }
    ui.move_mouse(places.at("More"));
    ui.settle(build);
    assert!(places.has("C"));
    // Another item closes what belongs to a different one.
    ui.move_mouse(places.at("A"));
    ui.settle(build);
    assert!(places.has("A") && !places.has("C"));
    ui.move_mouse(places.at("More"));
    ui.settle(build);
    ui.click(places.at("C"), build);
    assert_eq!(log.take(), ["C"]);
    // All of them are gone.
    for name in ["C", "A", "New"] {
        assert!(!places.has(name), "{name}");
    }
}

#[test]
fn menu_items_that_do_not_close_the_menu() {
    let (places, log) = (Places::default(), Log::default());
    let build = |ui: &mut Ui| menus(ui, &places, &log);
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("File"), build);
    ui.click(places.at("Save"), build);
    assert!(places.has("New"));
    ui.click(places.at("Grid"), build);
    ui.click(places.at("Grid"), build);
    assert_eq!(log.take(), ["Grid", "Grid"]);
    assert!(places.has("New"));
    // The name of the menu closes it again.
    ui.click(places.at("File"), build);
    assert!(!places.has("New"));
}

#[test]
fn choosing_with_one_press() {
    let (places, log) = (Places::default(), Log::default());
    let build = |ui: &mut Ui| menus(ui, &places, &log);
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse(places.at("File"));
    ui.settle(build);
    ui.press(MouseButton::Left);
    ui.settle(build);
    assert!(places.has("New"));
    ui.move_mouse(places.at("New"));
    ui.settle(build);
    ui.sleep(0.5);
    ui.release(MouseButton::Left);
    ui.settle(build);
    assert_eq!(log.take(), ["New"]);
    assert!(!places.has("New"));
}

#[test]
fn menus_with_the_keyboard() {
    let (places, log) = (Places::default(), Log::default());
    let build = |ui: &mut Ui| menus(ui, &places, &log);
    let mut ui = harness();
    ui.settle(build);
    // Alt goes to the menu bar.
    let alt = |ui: &mut Harness| {
        ui.hold(Modifiers::ALT);
        ui.press_key(Key::LeftAlt, true);
        ui.settle(build);
        ui.press_key(Key::LeftAlt, false);
        ui.hold(Modifiers::empty());
        ui.settle(build);
    };
    alt(&mut ui);
    keys(&mut ui, [Key::DownArrow], build);
    assert!(places.has("New"));
    // To the next one and back.
    keys(&mut ui, [Key::RightArrow], build);
    assert!(places.has("Undo") && !places.has("New"));
    keys(&mut ui, [Key::LeftArrow], build);
    assert!(places.has("New") && !places.has("Undo"));
    // The first one comes after the last.
    keys(&mut ui, [Key::RightArrow, Key::RightArrow], build);
    assert!(places.has("New") && !places.has("Undo"));
    keys(&mut ui, [Key::LeftArrow], build);
    assert!(places.has("Undo") && !places.has("New"));
    keys(&mut ui, [Key::LeftArrow], build);
    assert!(places.has("New"));
    keys(&mut ui, [Key::DownArrow, Key::RightArrow], build);
    assert!(places.has("A"));
    keys(&mut ui, [Key::DownArrow, Key::LeftArrow], build);
    assert!(!places.has("A") && places.has("New"));
    keys(
        &mut ui,
        [Key::RightArrow, Key::DownArrow, Key::Enter],
        build,
    );
    assert_eq!(log.take(), ["B"]);
    assert!(!places.has("New"));
    // Escape goes back one step at a time.
    alt(&mut ui);
    keys(
        &mut ui,
        [Key::DownArrow, Key::DownArrow, Key::RightArrow],
        build,
    );
    assert!(places.has("A"));
    keys(&mut ui, [Key::Escape], build);
    assert!(!places.has("A") && places.has("New"));
    keys(&mut ui, [Key::Escape], build);
    assert!(!places.has("New"));
}

#[test]
fn the_main_menu_bar_makes_room() {
    let (places, log) = (Places::default(), Log::default());
    let build = |ui: &mut Ui| {
        places.forget();
        ui.main_menu_bar(|ui| {
            ui.menu("File").show(|ui| item(ui, &places, &log, "New"));
            places.note(ui, "File");
        });
        window(ui, |ui| ui.text("Hello"));
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(places.rect("File").min.y < 4.0);
    ui.click(places.at("File"), build);
    ui.click(places.at("New"), build);
    assert_eq!(log.take(), ["New"]);
}

#[test]
fn shortcuts_work_while_the_menu_is_closed() {
    let log = Log::default();
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            let save = Modifiers::COMMAND + Key::S;
            if ui.shortcut(save) {
                log.add("Save");
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    keys(&mut ui, [Modifiers::COMMAND + Key::S], build);
    assert_eq!(log.take(), ["Save"]);
}

#[test]
fn tooltips_wait_for_the_mouse_to_rest() {
    let (places, shown) = (Places::default(), Cell::new(0));
    let build = |ui: &mut Ui| {
        shown.set(0);
        window(ui, |ui| {
            for (i, name) in ["A", "B"].into_iter().enumerate() {
                ui.button(name);
                places.note(ui, name);
                ui.item_tooltip_with(|ui| {
                    ui.text("Explained");
                    shown.set(i + 1);
                });
            }
            ui.disabled(true, |ui| ui.button("C"));
            places.note(ui, "C");
            ui.item_tooltip_with(|_| shown.set(3));
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse(places.at("A"));
    ui.settle(build);
    assert_eq!(shown.get(), 0);
    // It wakes the application when it is time.
    let mut slept = 0.0;
    while shown.get() == 0 {
        match ui.frame(build).repaint {
            Repaint::Now => {}
            Repaint::After(delay) => {
                ui.sleep(delay.as_secs_f32());
                slept += delay.as_secs_f32();
            }
            Repaint::Idle => panic!("would never appear"),
        }
        assert!(slept < 2.0);
    }
    assert!(slept > 0.1);
    ui.settle(build);
    assert_eq!(ui.frame(build).repaint, Repaint::Idle);
    // The next one is there sooner, since one is reading tooltips.
    ui.move_mouse(places.at("B"));
    ui.settle(build);
    ui.sleep(0.2);
    ui.settle(build);
    ui.settle(build);
    assert_eq!(shown.get(), 2);
    // Disabled items can explain why they are.
    ui.move_mouse(places.at("C"));
    ui.settle(build);
    ui.sleep(0.5);
    ui.settle(build);
    ui.sleep(0.5);
    ui.settle(build);
    assert_eq!(shown.get(), 3);
    ui.move_mouse(NOWHERE);
    ui.settle(build);
    assert_eq!(shown.get(), 0);
}

#[test]
fn tooltips_stay_on_the_screen() {
    let rect = Cell::new(None);
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([600.0, 500.0])
            .size([190.0, 90.0])
            .show(|ui| {
                ui.button("Wide enough");
                if ui.item_hovered(HoveredFlags::empty()) {
                    ui.tooltip(|ui| {
                        ui.dummy([300.0, 120.0]);
                        rect.set(Some(ui.item().rect()));
                    });
                }
                rect.set(rect.get());
            });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse([640.0, 535.0]);
    ui.settle(build);
    let rect = rect.get().expect("it is shown");
    assert!(rect.max.x <= 800.0 && rect.max.y <= 600.0, "{rect:?}");
    assert!(!rect.contains([640.0, 535.0].into()), "not under the mouse");
}
