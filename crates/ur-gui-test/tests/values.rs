//! Numbers, text and colors, as someone uses them.

mod common;

use std::cell::{Cell, RefCell};

use common::{Places, keys, right_click};
use ur_gui::input::{Event, Key, Modifiers, MouseButton};
use ur_gui::math::{Color, Dir, vec2};
use ur_gui::{
    ColorEdit, ColorEditFlags, Drag, InputNumber, InputText, InputTextFlags, ItemFlags, Repaint,
    Slider, SliderFlags, Ui,
};
use ur_gui_test::Harness;

const LEFT: MouseButton = MouseButton::Left;

fn harness() -> Harness {
    Harness::new([800.0, 600.0], 1.0)
}

/// A window with one widget.
fn window(ui: &mut Ui, places: &Places, show: impl FnOnce(&mut Ui)) {
    ui.window("w")
        .pos([20.0, 20.0])
        .size([500.0, 400.0])
        .show(|ui| {
            show(ui);
            places.note(ui, "it");
        });
}

#[test]
fn a_slider_follows_the_mouse() {
    let (value, places) = (Cell::new(0.0_f32), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let mut v = value.get();
            ui.slider("##v", &mut v, 0.0..=10.0);
            value.set(v);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let rect = places.rect("it");
    ui.click([rect.center().x, rect.center().y], build);
    assert!((value.get() - 5.0).abs() < 0.05, "{}", value.get());
    // Beyond the end is the end, and exactly so.
    ui.drag(rect.center(), [rect.max.x + 100.0, rect.center().y], build);
    assert_eq!(value.get(), 10.0);
    ui.drag(rect.center(), [rect.min.x - 100.0, 500.0], build);
    assert_eq!(value.get(), 0.0);
}

#[test]
fn escape_and_the_right_button_take_back_a_change() {
    let (value, places) = (Cell::new(3), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let mut v = value.get();
            ui.slider("##v", &mut v, 0..=100);
            value.set(v);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let rect = places.rect("it");
    for by_mouse in [false, true] {
        ui.move_mouse(rect.center());
        ui.press(LEFT);
        ui.settle(build);
        assert_eq!(value.get(), 50);
        if by_mouse {
            ui.press(MouseButton::Right);
            ui.release(MouseButton::Right);
        } else {
            ui.key(Key::Escape);
        }
        ui.settle(build);
        assert_eq!(value.get(), 3);
        // Letting go changes nothing any more.
        ui.move_mouse([rect.max.x, rect.center().y]);
        ui.release(LEFT);
        ui.settle(build);
        assert_eq!(value.get(), 3);
    }
}

#[test]
fn a_value_can_be_typed_into_a_slider() {
    let (value, places) = (Cell::new(1.0_f32), Places::default());
    let clamps = Cell::new(false);
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let mut v = value.get();
            let mut slider = Slider::new("Weight", &mut v, 0.0..=10.0).format("%.1f kg");
            if clamps.get() {
                slider = slider.flags(SliderFlags::CLAMP_ON_INPUT);
            }
            slider.show(ui);
            value.set(v);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.hold(Modifiers::COMMAND);
    ui.click(places.at("it"), build);
    ui.hold(Modifiers::empty());
    ui.settle(build);
    // Everything is selected, so that typing replaces it.
    ui.type_text("7.55");
    ui.settle(build);
    assert_eq!(value.get(), 1.0, "only when done");
    keys(&mut ui, [Key::Enter], build);
    assert_eq!(value.get(), 7.55);

    // The range is only for the mouse, unless told otherwise.
    for (limit, typed, expected) in [(false, "99,0", 99.0), (true, "88,0", 10.0)] {
        clamps.set(limit);
        ui.hold(Modifiers::COMMAND);
        ui.click(places.at("it"), build);
        ui.hold(Modifiers::empty());
        ui.type_text(typed);
        keys(&mut ui, [Key::Enter], build);
        assert_eq!(value.get(), expected);
    }
    // Escape leaves the value alone.
    ui.hold(Modifiers::COMMAND);
    ui.click(places.at("it"), build);
    ui.hold(Modifiers::empty());
    ui.type_text("5");
    keys(&mut ui, [Key::Escape], build);
    assert_eq!(value.get(), 10.0);
}

#[test]
fn the_arrow_keys_move_a_slider() {
    let (value, places) = (Cell::new(5), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let mut v = value.get();
            ui.slider("##v", &mut v, 0..=20);
            value.set(v);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    // The first key shows where the focus is, and Space starts changing the value.
    keys(&mut ui, [Key::DownArrow], build);
    ui.press_key(Key::Space, true);
    ui.settle(build);
    ui.press_key(Key::Space, false);
    keys(&mut ui, [Key::RightArrow, Key::RightArrow], build);
    assert_eq!(value.get(), 7);
    keys(&mut ui, [Key::LeftArrow], build);
    assert_eq!(value.get(), 6);
    ui.key(Modifiers::SHIFT + Key::RightArrow);
    ui.settle(build);
    assert_eq!(value.get(), 16);
    // Escape goes back to the start.
    keys(&mut ui, [Key::Escape], build);
    assert_eq!(value.get(), 5);
}

#[test]
fn a_drag_adds_up_small_movements() {
    let (value, places) = (Cell::new(0), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let mut v = value.get();
            Drag::new("##v", &mut v).speed(0.25).range(-5..).show(ui);
            value.set(v);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let start = places.rect("it").center();
    ui.move_mouse(start);
    ui.press(LEFT);
    ui.settle(build);
    for step in 1..=40 {
        ui.move_mouse(start + vec2(step as f32, 0.0));
        ui.frame(build);
    }
    // The first pixels are needed to tell that it is dragged.
    assert!((8..=10).contains(&value.get()), "{}", value.get());
    // The mouse can go anywhere, but not the value.
    ui.move_mouse(start - vec2(200.0, 0.0));
    ui.frame(build);
    assert_eq!(value.get(), -5);
    // Back from the limit, it reacts at once.
    ui.move_mouse(start - vec2(192.0, 0.0));
    ui.frame(build);
    assert_eq!(value.get(), -3);
    ui.release(LEFT);
    ui.settle(build);
}

#[test]
fn a_range_cannot_be_turned_around() {
    let (range, places) = (Cell::new([20.0_f32, 60.0]), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let [mut a, mut b] = range.get();
            ui.drag_range("##r", &mut a, &mut b, 1.0, 0.0..=100.0);
            range.set([a, b]);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let rect = places.rect("it");
    let first = vec2(rect.min.x + 20.0, rect.center().y);
    ui.drag(first, first + vec2(300.0, 0.0), build);
    assert_eq!(range.get(), [60.0, 60.0]);
    let second = vec2(rect.max.x - 20.0, rect.center().y);
    ui.drag(second, second + vec2(300.0, 0.0), build);
    assert_eq!(range.get(), [60.0, 100.0]);
}

#[test]
fn number_inputs_take_what_was_typed_at_the_end() {
    let (value, places) = (Cell::new(5_u8), Places::default());
    let changes = Cell::new(0);
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let mut v = value.get();
            if InputNumber::new("Number", &mut v).steps(1, 10).show(ui) {
                changes.set(changes.get() + 1);
            }
            value.set(v);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("it"), build);
    ui.type_text("1x2-");
    ui.settle(build);
    assert_eq!((value.get(), changes.get()), (5, 0));
    // Clicking elsewhere is as good as Enter.
    ui.click([400.0, 350.0], build);
    assert_eq!((value.get(), changes.get()), (12, 1));
    // More than the type can hold.
    ui.click(places.at("it"), build);
    ui.type_text("1000");
    keys(&mut ui, [Key::Enter], build);
    assert_eq!(value.get(), 255);

    // The buttons.
    let rect = places.rect("it");
    let label = ui.ctx.output().draw_data.target_size()[0] as f32;
    assert!(rect.max.x < label);
    let minus = vec2(rect.min.x + 325.0 - 23.0 - 4.0 - 12.0, rect.center().y);
    ui.click(minus, build);
    assert_eq!(value.get(), 254);
    ui.hold(Modifiers::COMMAND);
    ui.click(minus, build);
    assert_eq!(value.get(), 244);
}

#[test]
fn numbers_can_take_effect_while_they_are_typed() {
    let (values, places) = (Cell::new((1.0_f32, 2.0_f32)), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let (mut a, mut b) = values.get();
            ui.with_item_flags(ItemFlags::LIVE_EDIT_NUMBERS, true, |ui| {
                ui.slider("Slider", &mut a, 0.0..=10.0);
                places.note(ui, "slider");
                ui.input_number("Number", &mut b);
                places.note(ui, "number");
            });
            values.set((a, b));
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.hold(Modifiers::COMMAND);
    ui.click(places.at("slider"), build);
    ui.hold(Modifiers::empty());
    ui.type_text("7.5555");
    ui.settle(build);
    assert_eq!(values.get(), (7.5555, 2.0));
    ui.click(places.at("number"), build);
    ui.type_text("4.");
    ui.settle(build);
    assert_eq!(values.get(), (7.5555, 4.0));
    ui.type_text("25");
    ui.settle(build);
    assert_eq!(values.get(), (7.5555, 4.25));
    keys(&mut ui, [Key::Escape], build);
    assert_eq!(values.get(), (7.5555, 2.0));
}

/// A text input along with what it has returned.
struct Input {
    text: RefCell<String>,
    places: Places,
    changed: Cell<u32>,
    submitted: Cell<u32>,
}

impl Input {
    fn new(text: &str) -> Self {
        Self {
            text: RefCell::new(text.to_owned()),
            places: Places::default(),
            changed: Cell::new(0),
            submitted: Cell::new(0),
        }
    }

    fn show(&self, ui: &mut Ui, change: impl FnOnce(InputText<'_>) -> InputText<'_>) {
        window(ui, &self.places, |ui| {
            let mut text = self.text.borrow_mut();
            let response = change(InputText::new("Text", &mut text)).show(ui);
            self.changed
                .set(self.changed.get() + u32::from(response.changed));
            self.submitted
                .set(self.submitted.get() + u32::from(response.submitted));
        });
    }

    fn text(&self) -> String {
        self.text.borrow().clone()
    }
}

#[test]
fn typing_changes_the_text() {
    let input = Input::new("");
    let build = |ui: &mut Ui| input.show(ui, |input| input);
    let mut ui = harness();
    ui.settle(build);
    ui.type_text("nobody listens");
    ui.settle(build);
    assert_eq!(input.text(), "");

    ui.click(input.places.at("it"), build);
    ui.type_text("Hélló");
    ui.settle(build);
    assert_eq!(input.text(), "Hélló");
    assert!(input.changed.get() > 0 && input.submitted.get() == 0);
    keys(&mut ui, [Key::Backspace, Key::Backspace], build);
    assert_eq!(input.text(), "Hél");
    keys(&mut ui, [Key::Home, Key::Delete], build);
    assert_eq!(input.text(), "él");
    keys(&mut ui, [Key::Enter], build);
    assert_eq!(input.submitted.get(), 1);
    // It is not being edited any more.
    ui.type_text("x");
    ui.settle(build);
    assert_eq!(input.text(), "él");
}

#[test]
fn the_keyboard_moves_and_selects() {
    let input = Input::new("one two three");
    let build = |ui: &mut Ui| input.show(ui, |input| input);
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    let ctrl = Modifiers::CTRL;
    keys(
        &mut ui,
        [Modifiers::empty() + Key::Home, ctrl + Key::RightArrow],
        build,
    );
    // Over the next word, and replace it.
    ui.key((ctrl | Modifiers::SHIFT) + Key::RightArrow);
    ui.type_text("2 ");
    ui.settle(build);
    assert_eq!(input.text(), "one 2 three");
    keys(
        &mut ui,
        [Modifiers::empty() + Key::End, ctrl + Key::Backspace],
        build,
    );
    assert_eq!(input.text(), "one 2 ");
    // Without Shift, the cursor goes to the end of the selection.
    keys(&mut ui, [Modifiers::COMMAND + Key::A], build);
    keys(&mut ui, [Key::LeftArrow], build);
    ui.type_text("> ");
    ui.settle(build);
    assert_eq!(input.text(), "> one 2 ");
}

#[test]
fn the_mouse_selects() {
    let input = Input::new("one two three");
    let build = |ui: &mut Ui| input.show(ui, |input| input);
    let mut ui = harness();
    ui.settle(build);
    let rect = input.places.rect("it");
    let (start, y) = (rect.min.x + 4.0, rect.center().y);
    // From the start to far beyond the end.
    ui.drag([start, y], [start + 300.0, y], build);
    ui.type_text("x");
    ui.settle(build);
    assert_eq!(input.text(), "x");

    ui.click([600.0, 500.0], build);
    *input.text.borrow_mut() = "one two three".into();
    ui.sleep(1.0);
    // A double click selects a word.
    let two = start + 38.0;
    ui.click([two, y], build);
    ui.click([two, y], build);
    ui.type_text("2");
    ui.settle(build);
    assert_eq!(input.text(), "one 2 three");
    // Three clicks select everything.
    ui.sleep(1.0);
    for _ in 0..3 {
        ui.click([two, y], build);
    }
    ui.type_text("!");
    ui.settle(build);
    assert_eq!(input.text(), "!");
}

#[test]
fn copy_cut_paste_and_undo() {
    let input = Input::new("abc def");
    let build = |ui: &mut Ui| input.show(ui, |input| input);
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    let command = Modifiers::COMMAND;
    keys(&mut ui, [Modifiers::empty() + Key::Home], build);
    keys(&mut ui, [Modifiers::SHIFT + Key::RightArrow; 3], build);
    keys(&mut ui, [command + Key::X], build);
    assert_eq!(input.text(), " def");
    keys(
        &mut ui,
        [
            Modifiers::empty() + Key::End,
            command + Key::V,
            command + Key::V,
        ],
        build,
    );
    assert_eq!(input.text(), " defabcabc");
    keys(
        &mut ui,
        [command + Key::Z, command + Key::Z, command + Key::Z],
        build,
    );
    assert_eq!(input.text(), "abc def");
    keys(&mut ui, [command + Key::Y], build);
    assert_eq!(input.text(), " def");
    // Several lines become one.
    ui.frame(|ui| {
        ui.set_clipboard_text("1\r\n2\n3");
        build(ui);
    });
    keys(&mut ui, [command + Key::A, command + Key::V], build);
    assert_eq!(input.text(), "1 2 3");
}

#[test]
fn escape_goes_back_to_the_text_from_before() {
    let input = Input::new("before");
    let clears = Cell::new(false);
    let build = |ui: &mut Ui| {
        input.show(ui, |input| {
            if clears.get() {
                input.flags(InputTextFlags::ESCAPE_CLEARS)
            } else {
                input
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    ui.type_text("typed ");
    ui.settle(build);
    assert_ne!(input.text(), "before");
    keys(&mut ui, [Key::Escape], build);
    assert_eq!(input.text(), "before");

    clears.set(true);
    ui.click(input.places.at("it"), build);
    keys(&mut ui, [Key::Escape], build);
    assert_eq!(input.text(), "");
    // It is still being edited, until Escape is pressed again.
    ui.type_text("x");
    ui.settle(build);
    assert_eq!(input.text(), "x");
}

#[test]
fn what_can_be_typed_can_be_limited() {
    let input = Input::new("");
    let build = |ui: &mut Ui| {
        input.show(ui, |input| {
            input
                .flags(InputTextFlags::CHARS_UPPERCASE | InputTextFlags::CHARS_NO_BLANK)
                .filter(&|c| if c == 'X' { Some('*') } else { Some(c) })
                .max_length(6)
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    ui.type_text("a bxäcdefg");
    ui.settle(build);
    assert_eq!(input.text(), "AB*ÄC");
}

#[test]
fn passwords_cannot_be_copied() {
    let input = Input::new("secret");
    let build = |ui: &mut Ui| input.show(ui, |input| input.password());
    let copied = Cell::new(false);
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    keys(
        &mut ui,
        [
            Modifiers::COMMAND + Key::A,
            Modifiers::COMMAND + Key::C,
            Modifiers::COMMAND + Key::X,
        ],
        build,
    );
    ui.frame(|ui| {
        copied.set(ui.clipboard_text().is_some());
        build(ui);
    });
    assert!(!copied.get());
    assert_eq!(input.text(), "secret");
}

#[test]
fn read_only_text_can_be_copied_but_not_changed() {
    let input = Input::new("fixed");
    let build = |ui: &mut Ui| input.show(ui, |input| input.read_only(true));
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    ui.type_text("x");
    keys(
        &mut ui,
        [
            Modifiers::empty() + Key::Delete,
            Modifiers::COMMAND + Key::A,
            Modifiers::COMMAND + Key::C,
        ],
        build,
    );
    assert_eq!(input.text(), "fixed");
    let copied = RefCell::new(None);
    ui.frame(|ui| *copied.borrow_mut() = ui.clipboard_text());
    assert_eq!(copied.take().as_deref(), Some("fixed"));
}

#[test]
fn several_lines() {
    let input = Input::new("first\nsecond line\nx");
    let build = |ui: &mut Ui| input.show(ui, |input| input.multiline([300.0, 100.0]));
    let mut ui = harness();
    ui.settle(build);
    let rect = input.places.rect("it");
    // Into the second line, and down past a shorter one.
    ui.click([rect.min.x + 57.0, rect.min.y + 3.0 + 17.0 * 1.5], build);
    ui.type_text("|");
    ui.settle(build);
    assert_eq!(input.text(), "first\nsecond |line\nx");
    keys(&mut ui, [Key::DownArrow], build);
    ui.type_text("y");
    ui.settle(build);
    assert_eq!(input.text(), "first\nsecond |line\nxy");
    // Enter starts a new line, and Ctrl+Enter is done.
    keys(&mut ui, [Key::Enter], build);
    ui.type_text("z");
    ui.settle(build);
    assert_eq!(input.text(), "first\nsecond |line\nxy\nz");
    assert_eq!(input.submitted.get(), 0);
    keys(&mut ui, [Modifiers::CTRL + Key::Enter], build);
    assert_eq!(input.submitted.get(), 1);
}

#[test]
fn the_cursor_keeps_its_column() {
    let input = Input::new("a long line\nb\nanother long line");
    let build = |ui: &mut Ui| input.show(ui, |input| input.multiline([300.0, 100.0]));
    let mut ui = harness();
    ui.settle(build);
    let rect = input.places.rect("it");
    ui.click([rect.min.x + 250.0, rect.min.y + 8.0], build);
    keys(
        &mut ui,
        [Key::LeftArrow, Key::DownArrow, Key::DownArrow],
        build,
    );
    ui.type_text("|");
    ui.settle(build);
    let text = input.text();
    let last = text.lines().last().unwrap();
    let at = last.find('|').unwrap();
    assert!((7..=11).contains(&at), "{last}");
}

#[test]
fn long_lines_are_wrapped() {
    let input = Input::new("one two three four five six seven eight nine ten");
    let wraps = Cell::new(true);
    let build = |ui: &mut Ui| {
        input.show(ui, |input| {
            let input = input.multiline([150.0, 120.0]);
            if wraps.get() {
                input.word_wrap()
            } else {
                input
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let rect = input.places.rect("it");
    ui.click([rect.min.x + 5.0, rect.min.y + 3.0 + 17.0 * 1.5], build);
    ui.type_text("|");
    ui.settle(build);
    let at = input.text().find('|').unwrap();
    assert!(at > 10, "the second line of the screen: {}", input.text());
    assert!(!input.text().contains('\n'));
    // Home and End go by what is seen.
    keys(&mut ui, [Key::End], build);
    ui.type_text("<");
    keys(&mut ui, [Key::Home], build);
    ui.type_text(">");
    ui.settle(build);
    let text = input.text();
    let (start, end) = (text.find('>').unwrap(), text.find('<').unwrap());
    assert!(start < end && start >= at && end < text.len() - 1, "{text}");
}

#[test]
fn long_text_scrolls_with_the_cursor() {
    let input = Input::new(&"word ".repeat(200));
    let build = |ui: &mut Ui| input.show(ui, |input| input);
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    keys(&mut ui, [Key::End], build);
    // What is seen now is the end, so a click there is near the end as well.
    let rect = input.places.rect("it");
    ui.click([rect.min.x + 10.0, rect.center().y], build);
    ui.type_text("|");
    ui.settle(build);
    assert!(input.text().find('|').unwrap() > 900);
}

#[test]
fn input_methods_show_what_they_compose() {
    let input = Input::new("ab");
    let build = |ui: &mut Ui| input.show(ui, |input| input);
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(ui.ctx.output().text_input, None);
    ui.click(input.places.at("it"), build);
    let area = ui.ctx.output().text_input.expect("text is being typed");
    assert!(input.places.rect("it").contains_rect(area.cursor));

    let before = ui.image([0; 4]);
    ui.ctx.push_event(Event::Compose {
        text: "ni".into(),
        cursor: Some((2, 2)),
    });
    ui.settle(build);
    assert_eq!(input.text(), "ab", "not part of the text yet");
    assert!(ui.image([0; 4]) != before);
    // Enter chooses something in the input method, and is not for the text input.
    keys(&mut ui, [Key::Enter], build);
    assert_eq!(input.submitted.get(), 0);
    ui.ctx.push_event(Event::Compose {
        text: String::new(),
        cursor: None,
    });
    ui.ctx.push_event(Event::Text("日本".into()));
    ui.settle(build);
    assert_eq!(input.text().chars().count(), 4);
    keys(&mut ui, [Key::Enter], build);
    assert_eq!(ui.ctx.output().text_input, None);
}

#[test]
fn functions_can_complete_and_go_through_the_history() {
    let input = Input::new("");
    let history = ["first", "second"];
    let at = Cell::new(2_usize);
    let build = |ui: &mut Ui| {
        window(ui, &input.places, |ui| {
            let mut text = input.text.borrow_mut();
            InputText::new("Text", &mut text)
                .on_tab(&mut |editor| {
                    if editor.text() == "he" {
                        editor.insert("llo");
                    }
                })
                .on_history(&mut |editor, dir| {
                    at.set(match dir {
                        Dir::Up => at.get().saturating_sub(1),
                        _ => (at.get() + 1).min(2),
                    });
                    editor.set_text(history.get(at.get()).copied().unwrap_or(""));
                })
                .on_edit(&mut |editor| {
                    if editor.text().ends_with(":)") {
                        let end = editor.text().len();
                        editor.replace(end - 2..end, "☺");
                    }
                })
                .show(ui);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    ui.type_text("he");
    keys(&mut ui, [Key::Tab], build);
    assert_eq!(input.text(), "hello");
    ui.type_text(" :)");
    ui.settle(build);
    assert_eq!(input.text(), "hello ☺");
    keys(&mut ui, [Key::UpArrow], build);
    assert_eq!(input.text(), "second");
    keys(&mut ui, [Key::UpArrow], build);
    assert_eq!(input.text(), "first");
    keys(&mut ui, [Key::DownArrow, Key::DownArrow], build);
    assert_eq!(input.text(), "");
}

#[test]
fn text_only_takes_effect_at_the_end_if_wanted() {
    let input = Input::new("old");
    let build = |ui: &mut Ui| {
        ui.with_item_flags(ItemFlags::NO_LIVE_EDIT, true, |ui| {
            input.show(ui, |input| input.flags(InputTextFlags::AUTO_SELECT_ALL));
        });
        ui.window("other").pos([550.0, 20.0]).show(|ui| {
            ui.button("Other");
            input.places.note(ui, "other");
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    ui.type_text("new");
    ui.settle(build);
    assert_eq!((input.text().as_str(), input.changed.get()), ("old", 0));
    // Even if it is another window that ends it.
    ui.click(input.places.at("other"), build);
    assert_eq!((input.text().as_str(), input.changed.get()), ("new", 1));
}

#[test]
fn the_cursor_blinks_and_lets_the_application_sleep() {
    let input = Input::new("abc");
    let build = |ui: &mut Ui| input.show(ui, |input| input);
    let mut ui = harness();
    ui.settle(build);
    ui.click(input.places.at("it"), build);
    ui.move_mouse([700.0, 550.0]);
    ui.settle(build);
    let mut images = Vec::new();
    let mut slept = 0.0;
    for _ in 0..6 {
        let Repaint::After(delay) = ui.ctx.output().repaint else {
            panic!("{:?}", ui.ctx.output().repaint);
        };
        assert!(delay.as_secs_f32() > 0.1);
        slept += delay.as_secs_f32();
        ui.sleep(delay.as_secs_f32() + 0.01);
        ui.frame(build);
        images.push(ui.image([0; 4]));
    }
    assert!(slept > 3.0, "{slept}");
    assert!(images.windows(2).all(|pair| pair[0] != pair[1]));
    assert!(images[0] == images[2] && images[1] == images[3]);
}

#[test]
fn colors_can_be_typed_picked_and_dropped() {
    let color = Cell::new(Color::rgb8(10, 20, 30));
    let places = Places::default();
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            ui.color_button("source", Color::rgb8(200, 100, 50));
            places.note(ui, "source");
            let mut value = color.get();
            ColorEdit::new("##c", &mut value)
                .flags(ColorEditFlags::DISPLAY_HEX | ColorEditFlags::NO_ALPHA)
                .show(ui);
            color.set(value);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("it"), build);
    keys(&mut ui, [Modifiers::COMMAND + Key::A], build);
    ui.type_text("#4296fa");
    keys(&mut ui, [Key::Enter], build);
    assert_eq!(color.get(), Color::hex(0x4296FA));

    ui.drag(places.at("source"), places.rect("it").center(), build);
    assert_eq!(color.get(), Color::rgb8(200, 100, 50));

    // The square opens a picker, and a click in it changes the color.
    let rect = places.rect("it");
    ui.click([rect.max.x - 5.0, rect.center().y], build);
    let below = rect.max + vec2(0.0, 80.0);
    ui.click(below, build);
    assert_ne!(color.get(), Color::rgb8(200, 100, 50));
}

#[test]
fn how_colors_are_shown_is_up_to_the_user() {
    let color = Cell::new(Color::rgb8(10, 20, 30));
    let places = Places::default();
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let mut value = color.get();
            ui.color_edit("##c", &mut value);
            color.set(value);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let before = ui.ctx.config().color_edit;
    assert!(before.contains(ColorEditFlags::DISPLAY_RGB));
    let pos = places.at("it");
    right_click(&mut ui, pos, build);
    // The second of the options.
    ui.click(pos + vec2(20.0, 45.0), build);
    let after = ui.ctx.config().color_edit;
    assert!(after.contains(ColorEditFlags::DISPLAY_HSV), "{after:?}");
    assert_eq!(color.get(), Color::rgb8(10, 20, 30));
}

#[test]
fn keys_follow_what_is_typed_in_the_same_frame() {
    let (text, places) = (RefCell::new(String::new()), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            ui.input_text("##t", &mut text.borrow_mut());
        });
    };
    let cases = [
        (Key::LeftArrow, "héa|ü"),
        (Key::RightArrow, "héaü|"),
        (Key::Home, "|héaü"),
        (Key::End, "héaü|"),
    ];
    for (key, expected) in cases {
        text.borrow_mut().clear();
        let mut ui = harness();
        ui.settle(build);
        ui.click(places.at("it"), build);
        ui.type_text("hé");
        ui.settle(build);
        ui.type_text("aü");
        keys(&mut ui, [key], build);
        ui.type_text("|");
        ui.settle(build);
        assert_eq!(*text.borrow(), expected, "{key:?}");
    }
    // The text gets shorter, because all of it was selected.
    *text.borrow_mut() = "hello".to_owned();
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("it"), build);
    ui.key(Modifiers::COMMAND + Key::A);
    ui.settle(build);
    ui.type_text("a");
    keys(&mut ui, [Key::LeftArrow], build);
    assert_eq!(*text.borrow(), "a");
}

#[test]
fn text_and_keys_keep_their_order() {
    let (text, places) = (RefCell::new(String::new()), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            ui.input_text("##t", &mut text.borrow_mut());
        });
    };
    let press = |ui: &mut Harness, key: Key| ui.press_key(key, true);
    // Everything arrives before the next frame. The keys are still held when the text is typed.
    type Act<'a> = &'a dyn Fn(&mut Harness);
    let cases: [(&str, Act<'_>, &str); 7] = [
        ("left", &|ui| press(ui, Key::LeftArrow), "hellX|o"),
        ("home", &|ui| press(ui, Key::Home), "X|hello"),
        ("backspace", &|ui| press(ui, Key::Backspace), "hellX|"),
        // Held, so that it is repeated.
        (
            "backspace twice",
            &|ui| {
                press(ui, Key::Backspace);
                ui.frame(build);
                press(ui, Key::Backspace);
            },
            "helX|",
        ),
        ("a letter", &|ui| press(ui, Key::X), "helloX|"),
        ("escape", &|ui| press(ui, Key::Escape), ""),
        ("enter", &|ui| press(ui, Key::Enter), "hello"),
    ];
    for (name, act, expected) in cases {
        text.borrow_mut().clear();
        let mut ui = harness();
        ui.settle(build);
        ui.click(places.at("it"), build);
        ui.type_text("hello");
        ui.settle(build);
        act(&mut ui);
        ui.type_text("X");
        ui.settle(build);
        ui.type_text("|");
        ui.settle(build);
        assert_eq!(*text.borrow(), expected, "{name}");
    }

    // With Ctrl nothing is typed, but it was not held yet.
    *text.borrow_mut() = "hello".to_owned();
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("it"), build);
    keys(&mut ui, [Key::End], build);
    ui.type_text("X");
    ui.hold(Modifiers::CTRL);
    ui.settle(build);
    ui.hold(Modifiers::empty());
    ui.settle(build);
    assert_eq!(*text.borrow(), "helloX");
}

#[test]
fn keys_follow_a_tab_that_is_typed_in_the_same_frame() {
    // Both are keys, so nothing keeps them apart.
    let (text, places) = (RefCell::new("hello".to_owned()), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, &places, |ui| {
            let mut text = text.borrow_mut();
            let input = InputText::new("##t", &mut text);
            input.flags(InputTextFlags::ALLOW_TAB).show(ui);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("it"), build);
    keys(&mut ui, [Modifiers::COMMAND + Key::A], build);
    ui.press_key(Key::Tab, true);
    ui.press_key(Key::LeftArrow, true);
    ui.settle(build);
    ui.type_text("|");
    ui.settle(build);
    assert_eq!(*text.borrow(), "|\t");
}
