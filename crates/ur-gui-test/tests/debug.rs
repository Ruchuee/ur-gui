//! The debug tools: the window, the log, and finding out where a widget comes from.

mod common;

use std::cell::{Cell, RefCell};

use common::Places;
use ur_gui::input::{Key, Modifiers, MouseButton};
use ur_gui::style::{Col, Style};
use ur_gui::{LogEvents, Repaint, Ui};
use ur_gui_test::Harness;

const TABS: [&str; 9] = [
    "Overview", "Item", "Windows", "State", "Input", "Drawing", "Text", "Settings", "Log",
];

fn window_of(tab: &str) -> String {
    format!("{tab}###ur-gui debug {}", tab.to_lowercase())
}

/// Something to look at.
fn application(ui: &mut Ui, places: &Places) {
    ui.window("Application")
        .default_pos([10.0, 10.0])
        .default_size([240.0, 300.0])
        .show(|ui| {
            ui.with_id(("row", 7), |ui| {
                if ui.button("Press##it") {
                    panic!("the button is not meant to notice");
                }
                places.note(ui, "it");
            });
            ui.table("table", &["A", "B"]).show(|ui| {
                ui.table_headers_row();
                ui.next_column();
                ui.text("one");
            });
            ui.tab_bar("tabs").show(|ui| ui.tab("Tab").show(|_| {}));
            let mut text = "שלום".to_owned();
            ui.input_text("text", &mut text);
        });
}

fn harness() -> Harness {
    Harness::new([1000.0, 700.0], 1.0)
}

fn build(ui: &mut Ui, places: &Places, open: &Cell<bool>) {
    application(ui, places);
    let mut is_open = open.get();
    ui.debug_window(&mut is_open);
    open.set(is_open);
}

/// What a tab shows.
fn text_of(ui: &mut Harness, tab: &str, places: &Places) -> String {
    let open = Cell::new(true);
    ui.settle_for(4, |ui| {
        build(ui, places, &open);
        ui.focus_window(&window_of(tab));
    });
    ui.ctx.config_mut().copy_windows_as_text = true;
    ui.settle_for(3, |ui| build(ui, places, &open));
    ui.key(Modifiers::COMMAND + Key::C);
    ui.settle_for(3, |ui| build(ui, places, &open));
    let text = RefCell::new(String::new());
    ui.frame(|ui| *text.borrow_mut() = ui.clipboard_text().unwrap_or_default());
    text.into_inner()
}

#[test]
fn every_tab_has_something_to_say() {
    for docks in [true, false] {
        for tab in TABS {
            let mut ui = harness();
            let places = Places::default();
            ui.ctx.config_mut().docking = docks;
            if !docks {
                // There is only one window then, whose first tab is shown.
                let open = Cell::new(true);
                ui.settle_for(5, |ui| build(ui, &places, &open));
                continue;
            }
            let text = text_of(&mut ui, tab, &places);
            let expected = match tab {
                "Overview" => "ms to build a frame",
                "Item" => "Pick a widget",
                "Windows" => "By display order",
                "State" => "Tab bars",
                "Input" => "Mouse",
                "Drawing" => "\"Application\"",
                "Text" => "Inter",
                "Settings" => "Of the application",
                _ => "All",
            };
            assert!(text.contains(expected), "{tab}:\n{text}");
        }
    }
}

#[test]
fn it_can_be_closed() {
    let mut ui = harness();
    let (places, open) = (Places::default(), Cell::new(true));
    ui.settle_for(4, |ui| build(ui, &places, &open));
    let with = ui.ctx.output().draw_data.total_vertices();
    open.set(false);
    ui.settle(|ui| build(ui, &places, &open));
    assert!(ui.ctx.output().draw_data.total_vertices() < with / 2);
    // Nothing goes on in the background.
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
}

#[test]
fn a_picked_widget_tells_where_it_comes_from() {
    let mut ui = harness();
    let (places, open) = (Places::default(), Cell::new(true));
    ui.settle_for(4, |ui| {
        build(ui, &places, &open);
        ui.focus_window(&window_of("Item"));
        ui.move_window("ur-gui debug", [300.0, 20.0]);
        ui.pick_item();
    });
    ui.move_mouse(places.at("it"));
    ui.settle_for(3, |ui| build(ui, &places, &open));
    // The button would panic if it noticed.
    ui.press(MouseButton::Left);
    ui.release(MouseButton::Left);
    ui.settle_for(3, |ui| build(ui, &places, &open));
    let text = text_of(&mut ui, "Item", &places);
    // The code of this file, and nothing of ur-gui.
    if cfg!(debug_assertions) {
        assert!(text.contains("tests/debug.rs:"), "{text}");
    } else {
        // Without debug information there are no files, and it says so.
        let explains = ["no file is known", "call stack has no names"];
        assert!(explains.iter().any(|part| text.contains(part)), "{text}");
    }
    assert!(!text.contains("src/widgets"), "{text}");
    for part in ["window \"Application\"", "\"row\", 7", "\"Press##it\""] {
        assert!(text.contains(part), "{part} in:\n{text}");
    }
}

#[test]
fn the_log_has_what_was_asked_for() {
    let places = Places::default();
    let lines = |events| {
        let mut ui = harness();
        ui.ctx.set_log(events, false);
        let open = Cell::new(false);
        ui.settle(|ui| build(ui, &places, &open));
        ui.move_mouse([20.0, 200.0]);
        ui.press(MouseButton::Left);
        ui.release(MouseButton::Left);
        // The first one only shows where the focus is.
        for _ in 0..2 {
            ui.key(Key::DownArrow);
            ui.settle(|ui| build(ui, &places, &open));
        }
        ui.frame(|ui| {
            build(ui, &places, &open);
            ui.open_popup("popup");
        });
        ui.ctx.log().collect::<Vec<_>>().join("\n")
    };
    assert_eq!(lines(LogEvents::empty()), "");
    assert_eq!(lines(LogEvents::ERRORS), "");
    let focus = lines(LogEvents::FOCUS);
    assert!(
        focus.contains("The focus goes to \"Application\""),
        "{focus}"
    );
    assert!(!focus.contains("MouseButton"));
    let all = lines(LogEvents::all());
    for part in [
        "is in use, by the mouse",
        "MouseButton",
        "Moved Some(Down)",
        "is opened",
    ] {
        assert!(all.contains(part), "{part} in:\n{all}");
    }
}

#[test]
fn conflicts_are_errors() {
    let mut ui = harness();
    ui.ctx.set_log(LogEvents::ERRORS, false);
    // By default only in debug builds.
    ui.ctx.config_mut().highlight_id_conflicts = true;
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([0.0, 0.0])
            .size([200.0, 200.0])
            .show(|ui| {
                ui.button("same");
                ui.button("same");
            });
    };
    ui.settle(build);
    ui.move_mouse([20.0, 40.0]);
    ui.settle_for(5, build);
    let lines: Vec<_> = ui.ctx.log().collect();
    // Once, not in every frame.
    assert_eq!(lines.len(), 1, "{lines:?}");
}

#[test]
fn a_color_blinks_where_it_is_used() {
    let mut ui = harness();
    let build = |ui: &mut Ui| {
        ui.window("w").show(|ui| ui.button("b"));
    };
    let color = Style::imgui_dark().colors[Col::Button];
    ui.settle(build);
    ui.frame(|ui| {
        build(ui);
        ui.flash_color(Col::Button);
    });
    let seen = Cell::new(color);
    ui.frame(|ui| seen.set(ui.style().colors[Col::Button]));
    assert_ne!(seen.get(), color);
    ui.sleep(1.0);
    ui.settle_for(2, build);
    ui.frame(|ui| seen.set(ui.style().colors[Col::Button]));
    assert_eq!(seen.get(), color);
}

#[test]
fn a_text_is_explained() {
    let mut ui = harness();
    let text = RefCell::new(None);
    ui.settle_for(3, |ui| {
        ui.window("w").size([700.0, 400.0]).show(|ui| {
            let (_, captured) = ui.capture_text(true, |ui| ui.explain_text("aש👍"));
            *text.borrow_mut() = captured;
        });
    });
    let text = text.into_inner().unwrap();
    for part in ["U+0061", "U+05E9", "D7 A9", "right to left", "U+1F44D"] {
        assert!(text.contains(part), "{part} in:\n{text}");
    }
}
