//! Typing text that is read from right to left, and text that has both directions.

mod common;

use std::cell::RefCell;

use common::{Places, keys};
use ur_gui::input::{Key, KeyChord, Modifiers};
use ur_gui::math::{Rect, Vec2, vec2};
use ur_gui::{InputText, InputTextFlags, Ui};
use ur_gui_test::Harness;

struct Input {
    text: RefCell<String>,
    places: Places,
    ui: RefCell<Harness>,
    /// 0 is a single line.
    lines: usize,
}

impl Input {
    /// An input that is being edited, with the cursor at the start.
    fn new(text: &str, lines: usize) -> Self {
        let input = Self {
            text: RefCell::new(text.to_owned()),
            places: Places::default(),
            ui: RefCell::new(Harness::new([800.0, 600.0], 1.0)),
            lines,
        };
        input.settle();
        let rect = input.places.rect("it");
        let at = vec2(rect.min.x + 6.0, rect.min.y + 8.0);
        input.click(at);
        input.press(Modifiers::CTRL + Key::Home);
        if lines == 0 {
            input.press(Key::Home);
        }
        input
    }

    fn build(&self, ui: &mut Ui) {
        ui.window("w")
            .pos([20.0, 20.0])
            .size([300.0, 300.0])
            .show(|ui| {
                let text = &mut self.text.borrow_mut();
                let mut input = InputText::new("##it", text);
                if self.lines > 0 {
                    input = input
                        .multiline([-1.0, self.lines as f32 * 20.0])
                        .flags(InputTextFlags::WORD_WRAP);
                }
                ui.with_item_width(-1.0, |ui| input.show(ui));
                self.places.note(ui, "it");
            });
    }

    fn settle(&self) {
        self.ui.borrow_mut().settle(|ui| self.build(ui));
    }

    fn click(&self, at: Vec2) {
        // Not a double click.
        self.ui.borrow_mut().sleep(1.0);
        self.ui.borrow_mut().click(at, |ui| self.build(ui));
    }

    fn press(&self, chord: impl Into<KeyChord>) {
        keys(&mut self.ui.borrow_mut(), [chord], |ui| self.build(ui));
    }

    fn type_text(&self, text: &str) {
        self.ui.borrow_mut().type_text(text);
        self.settle();
    }

    fn text(&self) -> String {
        self.text.borrow().clone()
    }

    fn cursor(&self) -> Rect {
        let ui = self.ui.borrow();
        let area = ui.ctx.output().text_input;
        area.expect("the text is being edited").cursor
    }

    fn x(&self) -> f32 {
        self.cursor().min.x
    }

    /// What is selected. Replaces it.
    fn cut(&self) -> String {
        let before = self.text();
        self.press(Key::Delete);
        let after = self.text();
        let is_same = |(a, b): &(char, char)| a == b;
        let start: usize = before
            .chars()
            .zip(after.chars())
            .take_while(is_same)
            .map(|(c, _)| c.len_utf8())
            .sum();
        before[start..start + before.len() - after.len()].to_owned()
    }
}

#[test]
fn hebrew_starts_at_the_right() {
    let input = Input::new("", 0);
    let rect = input.places.rect("it");
    assert!(input.x() < rect.min.x + 10.0);
    let mut x = rect.max.x;
    for letter in ["ש", "ל", "ו", "ם"] {
        input.type_text(letter);
        assert!(input.x() < x, "{} after {x}", input.x());
        x = input.x();
    }
    assert!(x > rect.center().x);
    assert_eq!(input.text(), "שלום");
    input.press(Key::Home);
    assert!(input.x() > rect.max.x - 10.0);
    // The left arrow key goes on.
    input.press(Key::LeftArrow);
    input.type_text("x");
    assert_eq!(input.text(), "שxלום");
    input.press(Key::End);
    assert_eq!(input.x(), {
        input.press(Key::LeftArrow);
        input.x()
    });
    input.press(Key::Backspace);
    assert_eq!(input.text(), "שxלו");
}

#[test]
fn the_arrow_keys_go_where_they_point() {
    for text in ["abc שלום def", "שלום abc 123 עולם", "a שb", "(שלום)"] {
        let input = Input::new(text, 0);
        let count = text.chars().count();
        // To the left end, wherever that is in the text.
        for _ in 0..=count {
            input.press(Key::LeftArrow);
        }
        for key in [Key::RightArrow, Key::LeftArrow] {
            let mut x = input.x();
            for i in 0..count {
                input.press(key);
                let is_further = if key == Key::RightArrow {
                    input.x() > x
                } else {
                    input.x() < x
                };
                assert!(is_further, "{text:?}, step {i}: {x} to {}", input.x());
                x = input.x();
            }
            // That was all.
            input.press(key);
            assert_eq!(input.x(), x, "{text:?}");
        }
    }
}

#[test]
fn whole_words_too() {
    let input = Input::new("one שלום עולם two", 0);
    let mut xs = vec![input.x()];
    let ctrl = Modifiers::CTRL;
    for _ in 0..5 {
        input.press(ctrl + Key::RightArrow);
        xs.push(input.x());
    }
    assert!(xs.is_sorted_by(|a, b| a < b), "{xs:?}");
    let end = *xs.last().unwrap();
    input.press(Key::End);
    assert_eq!(input.x(), end);
    for _ in 0..4 {
        input.press(ctrl + Key::LeftArrow);
    }
    assert_eq!(input.x(), xs[0]);
}

#[test]
fn typing_goes_on_next_to_what_was_typed() {
    let input = Input::new("abc ", 0);
    input.press(Key::End);
    let end = input.x();
    input.type_text("ש");
    // To its left, which is where the next letter will be.
    assert!((input.x() - end).abs() < 1.0, "{} {end}", input.x());
    input.type_text("לd");
    // On the other side of the Hebrew letters.
    assert!(input.x() > end + 10.0);
    assert_eq!(input.text(), "abc שלd");
}

#[test]
fn a_selection_has_two_ends() {
    let shift = Modifiers::SHIFT;
    let input = Input::new("אבגד", 0);
    input.press(Key::LeftArrow);
    input.press(shift + Key::LeftArrow);
    input.press(shift + Key::LeftArrow);
    let left = input.x();
    // Without Shift, the cursor goes to the end that the key points to.
    input.press(Key::LeftArrow);
    assert_eq!(input.x(), left);
    input.press(shift + Key::RightArrow);
    input.press(shift + Key::RightArrow);
    let right = input.x();
    input.press(Key::RightArrow);
    assert_eq!(input.x(), right);
    assert!(right > left);
    input.press(shift + Key::LeftArrow);
    input.press(shift + Key::LeftArrow);
    assert_eq!(input.cut(), "בג");
}

#[test]
fn a_click_goes_where_the_mouse_is() {
    let text = "abc שלום def";
    let input = Input::new(text, 0);
    let y = input.cursor().center().y;
    let mut xs = vec![input.x()];
    for _ in 0..text.chars().count() {
        input.press(Key::RightArrow);
        xs.push(input.x());
    }
    for x in xs {
        input.click(vec2(x, y));
        assert!((input.x() - x).abs() < 1.0, "{x}: {}", input.x());
    }
}

#[test]
fn long_text_is_scrolled_from_the_right() {
    let input = Input::new(&"שלום עולם ".repeat(12), 0);
    let rect = input.places.rect("it");
    assert!(input.x() > rect.max.x - 10.0);
    let is_inside = |x: f32| x >= rect.min.x && x <= rect.max.x;
    for _ in 0..200 {
        input.press(Key::LeftArrow);
        assert!(is_inside(input.x()), "{}", input.x());
    }
    input.press(Key::Home);
    assert!(input.x() > rect.max.x - 10.0);
}

#[test]
fn lines_have_the_direction_of_their_paragraph() {
    // The second line starts with English, but the paragraph is Hebrew.
    let text = "שלום עולם שלום עולם שלום עולם \
                and English in the second line שלום עולם, and more of it here.\nabc";
    let input = Input::new(text, 8);
    let rect = input.places.rect("it");
    let first = input.cursor();
    assert!(first.min.x > rect.max.x - 30.0);
    // To the left through all of it.
    let mut rows = vec![vec![first.min.x]];
    let mut y = first.min.y;
    for _ in 0..text.chars().count() + 10 {
        input.press(Key::LeftArrow);
        let cursor = input.cursor();
        if cursor.min.y > y {
            rows.push(Vec::new());
            y = cursor.min.y;
        }
        rows.last_mut().unwrap().push(cursor.min.x);
    }
    assert_eq!(rows.len(), 4, "{rows:?}");
    for row in &rows[..3] {
        assert!(row[0] > rect.max.x - 30.0, "{row:?}");
        assert!(row.is_sorted_by(|a, b| a > b), "{row:?}");
    }
    // The last paragraph starts at the left. From there, the way to the left is back.
    assert!(rows[3][0] < rect.min.x + 10.0, "{rows:?}");
    input.press(Modifiers::CTRL + Key::End);
    for _ in 0..text.chars().count() + 10 {
        input.press(Key::RightArrow);
    }
    // To the right it goes nowhere from the end.
    assert_eq!(input.cursor().min.y, y);
    // And the last paragraph is at the left.
    input.press(Modifiers::CTRL + Key::End);
    assert!(input.x() < rect.center().x);
    // Up and down stay where they are, more or less.
    input.press(Modifiers::CTRL + Key::Home);
    for _ in 0..8 {
        input.press(Key::LeftArrow);
    }
    let x = input.x();
    input.press(Key::DownArrow);
    assert!((input.x() - x).abs() < 8.0, "{x} {}", input.x());
    input.press(Key::UpArrow);
    assert_eq!(input.x(), x);
}
