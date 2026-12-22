//! For tests that use widgets like a person would, by what is written on them.

use std::cell::RefCell;
use std::collections::HashMap;

use ur_gui::Ui;
use ur_gui::input::{KeyChord, MouseButton};
use ur_gui::math::{Rect, Vec2};
use ur_gui_test::Harness;

/// Where the widgets are that were given a name.
#[derive(Default)]
pub struct Places(RefCell<HashMap<String, Rect>>);

impl Places {
    /// Notes where the last item is.
    pub fn note(&self, ui: &Ui, name: &str) {
        let rect = ui.item().rect();
        self.0.borrow_mut().insert(name.to_owned(), rect);
    }

    pub fn rect(&self, name: &str) -> Rect {
        let places = self.0.borrow();
        *places
            .get(name)
            .unwrap_or_else(|| panic!("\"{name}\" was not shown"))
    }

    /// The middle of its left part, where there is no label.
    #[allow(dead_code)]
    pub fn at(&self, name: &str) -> Vec2 {
        let rect = self.rect(name);
        Vec2::new(
            rect.min.x + 6.0_f32.min(rect.width() * 0.5),
            rect.center().y,
        )
    }

    #[allow(dead_code)]
    pub fn forget(&self) {
        self.0.borrow_mut().clear();
    }

    #[allow(dead_code)]
    pub fn has(&self, name: &str) -> bool {
        self.0.borrow().contains_key(name)
    }
}

#[allow(dead_code)]
pub fn keys(
    ui: &mut Harness,
    chords: impl IntoIterator<Item = impl Into<KeyChord>>,
    mut build: impl FnMut(&mut Ui),
) {
    for chord in chords {
        ui.key(chord);
        ui.settle(&mut build);
    }
}

#[allow(dead_code)]
pub fn right_click(ui: &mut Harness, pos: impl Into<Vec2>, mut build: impl FnMut(&mut Ui)) {
    ui.move_mouse(pos);
    ui.settle(&mut build);
    ui.press(MouseButton::Right);
    ui.release(MouseButton::Right);
    ui.settle(&mut build);
}

#[allow(dead_code)]
pub fn press_twice(ui: &mut Harness, pos: impl Into<Vec2>, mut build: impl FnMut(&mut Ui)) {
    let pos = pos.into();
    ui.click(pos, &mut build);
    ui.click(pos, &mut build);
}
