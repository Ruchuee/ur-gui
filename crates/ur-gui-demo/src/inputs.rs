//! The mouse, the keyboard and the focus. Ported from `DemoWindowInputs`.

use ur_gui::input::{Key, Modifiers, MouseButton, Route};
use ur_gui::math::{Color, Rect, vec2};
use ur_gui::style::Col;
use ur_gui::{ItemFlags, MouseCursor, Ui};

const CURSORS: [(&str, MouseCursor); 11] = [
    ("Arrow", MouseCursor::Arrow),
    ("Text input", MouseCursor::TextInput),
    ("Resize in all directions", MouseCursor::ResizeAll),
    ("Resize vertically", MouseCursor::ResizeVertical),
    ("Resize horizontally", MouseCursor::ResizeHorizontal),
    ("Resize, upper right to lower left", MouseCursor::ResizeNesw),
    ("Resize, upper left to lower right", MouseCursor::ResizeNwse),
    ("Hand", MouseCursor::Hand),
    ("Wait", MouseCursor::Wait),
    ("Progress", MouseCursor::Progress),
    ("Not allowed", MouseCursor::NotAllowed),
];

const ROUTES: [(&str, Route); 5] = [
    ("With the focus", Route::Focused),
    ("Everywhere", Route::Global),
    ("Before windows with the focus", Route::GlobalOverFocused),
    ("Before items that are used", Route::GlobalOverActive),
    ("In addition to others", Route::Unfiltered),
];

#[derive(Debug)]
pub struct Inputs {
    route: Route,
    presses: u32,
    texts: [String; 3],
    code: String,
    keeps_mouse: bool,
    keeps_keyboard: bool,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            route: Route::Focused,
            presses: 0,
            texts: ["One", "Two", "Three"].map(String::from),
            code: "Ctrl+K is for the shortcut unless this is in use.".into(),
            keeps_mouse: false,
            keeps_keyboard: false,
        }
    }
}

impl Inputs {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("What is pressed", pressed);
        ui.tree_node("Who gets the mouse and the keyboard", |ui| self.wants(ui));
        ui.tree_node("Shortcuts", |ui| self.shortcuts(ui));
        ui.tree_node("Mouse cursors", cursors);
        ui.tree_node("Tab", |ui| self.tabbing(ui));
        ui.tree_node("Focus from code", |ui| self.focus(ui));
        ui.tree_node("Dragging", dragging);
    }

    fn wants(&mut self, ui: &mut Ui) {
        ui.text_wrapped(
            "An application that draws something of its own below the windows needs to know whether \
             a click or a key is for that. FrameOutput has wants_mouse and wants_keyboard. While the \
             areas below are hovered, they decide that themselves.",
        );
        ui.checkbox("The mouse is for the user interface", &mut self.keeps_mouse);
        ui.checkbox(
            "The keyboard is for the user interface",
            &mut self.keeps_keyboard,
        );
        ui.color_button("##area", Color::rgb(0.7, 0.1, 0.7));
        ui.same_line();
        ui.text("Hover this square");
        if ui.is_mouse_in(ui.item().rect()) {
            ui.set_wants_mouse(self.keeps_mouse);
            ui.set_wants_keyboard(self.keeps_keyboard);
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui) {
        ui.text_wrapped(
            "If several places ask for the same shortcut, only one gets it. That is decided by \
             where the focus is, and by these options.",
        );
        for (name, route) in ROUTES {
            ui.radio_value(name, &mut self.route, route);
        }
        let chord = Modifiers::COMMAND + Key::K;
        if ui.shortcut_with(chord, self.route) {
            self.presses += 1;
        }
        ui.text_fmt(format_args!("{chord} was pressed {} times", self.presses));
        ui.input_text("Something else", &mut self.code);
        ui.child("child").size([0.0, 60.0]).border().show(|ui| {
            ui.text("Give this the focus, and the shortcut is for it.");
            if ui.shortcut(chord) {
                ui.open_popup("found");
            }
            ui.popup("found").show(|ui| ui.text("Here it is!"));
        });
        ur_gui::Button::new("A button with a shortcut")
            .shortcut(Modifiers::COMMAND + Key::J)
            .show(ui);
        ui.item_tooltip("Ctrl+J presses it while the window has the focus.");
    }

    fn tabbing(&mut self, ui: &mut Ui) {
        ui.text("Tab and Shift+Tab go through all but the second.");
        let [first, second, third] = &mut self.texts;
        ui.input_text("1", first);
        ui.with_item_flags(ItemFlags::NO_TAB_STOP, true, |ui| {
            ui.input_text("2, left out", second);
        });
        ui.input_text("3", third);
    }

    fn focus(&mut self, ui: &mut Ui) {
        let mut wanted = None;
        for i in 0..3 {
            if i > 0 {
                ui.same_line();
            }
            if ui.button(&format!("Focus on {}", i + 1)) {
                wanted = Some(i);
            }
        }
        let mut focused = None;
        for (i, text) in self.texts.iter_mut().enumerate() {
            if wanted == Some(i) {
                ui.focus_next_item();
            }
            ui.input_text(&format!("{}##focus", i + 1), text);
            if ui.item().active() {
                focused = Some(i + 1);
            }
        }
        match focused {
            Some(i) => ui.text_fmt(format_args!("{i} has the focus")),
            None => ui.text("None of them has the focus"),
        }
        if ui.button("Focus on the window \"Log\"") {
            ui.focus_window("Log");
        }
        ui.same_line();
        if ui.button("Focus on nothing") {
            ui.clear_focus();
        }
    }
}

fn pressed(ui: &mut Ui) {
    let input = ui.input();
    let mouse = match input.mouse_pos() {
        Some(pos) => format!("The mouse is at {}, {}", pos.x, pos.y),
        None => "The mouse is somewhere else".to_owned(),
    };
    let moved = input.mouse_delta();
    let buttons = [MouseButton::Left, MouseButton::Middle, MouseButton::Right];
    let buttons: Vec<_> = buttons
        .into_iter()
        .filter(|&button| input.is_mouse_down(button))
        .map(|button| format!("{button:?}"))
        .collect();
    let keys: Vec<_> = Key::ALL
        .iter()
        .filter(|&&key| input.is_key_down(key))
        .map(|key| format!("{key:?}"))
        .collect();
    let (wheel, typed) = (input.wheel(), format!("{:?}", input.text()));
    ui.text(&mouse);
    ui.text_fmt(format_args!("It has moved by {}, {}", moved.x, moved.y));
    ui.text_fmt(format_args!("Buttons: {}", buttons.join(", ")));
    ui.text_fmt(format_args!("Wheel: {}", wheel.y));
    ui.text_fmt(format_args!("Keys: {}", keys.join(", ")));
    ui.text_fmt(format_args!("Typed: {typed}"));
    ui.text_disabled("The debug window has more of this.");
}

fn cursors(ui: &mut Ui) {
    ui.text("Point at one to see it:");
    for (name, cursor) in CURSORS {
        ui.bullet();
        ui.selectable(name, false);
        if ui.item().hovered() {
            ui.set_mouse_cursor(cursor);
        }
    }
    ui.text("Drawn by ur-gui, for where there are none:");
    let start = ui.cursor_pos();
    let time = ui.time();
    let mut p = ui.draw_list();
    for (i, (_, cursor)) in CURSORS.into_iter().enumerate() {
        let at = start + vec2(14.0 + 30.0 * i as f32, 12.0);
        p.mouse_cursor(cursor, at, 1.0, time);
    }
    ui.dummy([30.0 * CURSORS.len() as f32, 32.0]);
}

fn dragging(ui: &mut Ui) {
    ui.text_wrapped("Hold a button and move the mouse. A small distance does not count yet.");
    for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
        let delta = ui.input().mouse_drag_delta(button);
        let is_dragging = ui.input().is_mouse_dragging(button);
        ui.text_fmt(format_args!(
            "{button:?}: {}, by {}, {}",
            if is_dragging {
                "dragging"
            } else {
                "not dragging"
            },
            delta.x,
            delta.y
        ));
    }
    ui.button("Drag from here");
    if ui.item().active() {
        let from = ui.input().mouse_clicked_pos(MouseButton::Left);
        let to = ui.input().mouse_pos();
        let color = ui.color(Col::Button);
        if let (Some(from), Some(to)) = (from, to) {
            let mut p = ui.foreground_draw_list();
            p.line(from, to).stroke(color, 4.0);
            p.rect(Rect::from_center_size(to, vec2(8.0, 8.0)))
                .fill(color);
        }
    }
}
