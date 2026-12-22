//! What the debug window shows of the mouse and the keyboard.
//!
//! Ported from the part "Inputs" of `ShowMetricsWindow` in `imgui.cpp`.

use super::{Input, Key, MouseButton, Router};
use crate::debug::{Entry, shown_flags, shown_id, shown_vec};

/// The keys for which something is true, one after another.
fn keys(input: &Input, is_meant: impl Fn(&super::state::KeyState) -> bool) -> String {
    let names: Vec<_> = Key::ALL
        .iter()
        .filter(|&&key| is_meant(input.key_state(key)))
        .map(|key| format!("{key:?}"))
        .collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

impl Input {
    pub(crate) fn describe(&self) -> Vec<Entry> {
        let mut mouse = Entry::new("Mouse");
        mouse.line(match self.mouse_pos() {
            Some(pos) => format!("At {}", shown_vec(pos)),
            None => "Outside of all windows".into(),
        });
        mouse.line(format!(
            "Moved by {}, at rest for {:.2} s",
            shown_vec(self.mouse_delta()),
            self.stationary_time()
        ));
        mouse.line(format!(
            "Wheel: {} lines, {} pixels",
            shown_vec(self.wheel()),
            shown_vec(self.smooth_wheel())
        ));
        for button in MouseButton::ALL {
            let held = match self.mouse_down_duration(button) {
                Some(duration) => format!("held for {duration:.2} s"),
                None => "not held".into(),
            };
            mouse.line(format!(
                "{button:?}: {held}, pressed {} times in a row, last at {}, belongs to {}",
                self.last_click_count(button),
                self.mouse_clicked_pos(button)
                    .map_or_else(|| "none".into(), shown_vec),
                shown_id(self.button_owner(button))
            ));
        }

        let mut keyboard = Entry::new("Keyboard");
        keyboard.line(format!("Held: {}", keys(self, |key| key.down)));
        keyboard.line(format!(
            "Pressed: {}",
            keys(self, |key| key.pressed || key.repeated)
        ));
        keyboard.line(format!("Released: {}", keys(self, |key| key.released)));
        keyboard.line(format!("Modifiers: {}", shown_flags(self.modifiers())));
        keyboard.line(format!("Typed: {:?}", self.text()));
        keyboard.line(format!(
            "Being composed: {:?}, cursor {:?}",
            self.composition(),
            self.composition_cursor()
        ));
        keyboard.line(format!("The window has the focus: {}", self.has_focus()));
        let owned = Key::ALL.iter().filter_map(|&key| {
            let owner = self.key_owner(key)?;
            Some(Entry::new(format!("{key:?}: {}", shown_id(Some(owner)))))
        });
        keyboard.group("Keys that belong to someone", owned);
        vec![mouse, keyboard]
    }
}

impl Router {
    /// Which shortcuts there are, and who has them.
    pub(crate) fn describe(&self) -> Entry {
        let mut shortcuts: Vec<_> = self
            .routes()
            .map(|(chord, owner)| format!("{chord}: {}", shown_id(owner)))
            .collect();
        shortcuts.sort_unstable();
        let mut entry = Entry::default();
        entry.group("Shortcuts", shortcuts.into_iter().map(Entry::new));
        entry.into_children().remove(0)
    }
}
