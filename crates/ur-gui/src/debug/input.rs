//! A keyboard that shows which keys are held.
//!
//! Ported from `DebugRenderKeyboardPreview` in `imgui.cpp`, with more keys.

use crate::Ui;
use crate::input::Key;
use crate::math::{Rect, vec2};
use crate::style::Col;

/// The keys of each row, and how wide they are. `None` leaves a gap.
const ROWS: [&[(Option<Key>, f32)]; 5] = {
    use Key::*;
    const fn k(key: Key) -> (Option<Key>, f32) {
        (Some(key), 1.0)
    }
    const fn wide(key: Key, width: f32) -> (Option<Key>, f32) {
        (Some(key), width)
    }
    [
        &[
            k(GraveAccent),
            k(Digit1),
            k(Digit2),
            k(Digit3),
            k(Digit4),
            k(Digit5),
            k(Digit6),
            k(Digit7),
            k(Digit8),
            k(Digit9),
            k(Digit0),
            k(Minus),
            k(Equal),
            wide(Backspace, 2.0),
        ],
        &[
            wide(Tab, 1.5),
            k(Q),
            k(W),
            k(E),
            k(R),
            k(T),
            k(Y),
            k(U),
            k(I),
            k(O),
            k(P),
            k(LeftBracket),
            k(RightBracket),
            wide(Backslash, 1.5),
        ],
        &[
            wide(CapsLock, 1.75),
            k(A),
            k(S),
            k(D),
            k(F),
            k(G),
            k(H),
            k(J),
            k(K),
            k(L),
            k(Semicolon),
            k(Apostrophe),
            wide(Enter, 2.25),
        ],
        &[
            wide(LeftShift, 2.25),
            k(Z),
            k(X),
            k(C),
            k(V),
            k(B),
            k(N),
            k(M),
            k(Comma),
            k(Period),
            k(Slash),
            wide(RightShift, 1.75),
            k(UpArrow),
        ],
        &[
            wide(LeftCtrl, 1.25),
            wide(LeftSuper, 1.25),
            wide(LeftAlt, 1.25),
            wide(Space, 5.75),
            wide(RightAlt, 1.25),
            wide(RightCtrl, 1.25),
            k(LeftArrow),
            k(DownArrow),
            k(RightArrow),
        ],
    ]
};

impl Ui {
    pub(super) fn debug_keyboard(&mut self) {
        let side = self.frame_height() + 6.0;
        let gap = 2.0;
        let start = self.cursor_pos();
        let size = self.font.size * 0.7;
        let (back, held, text) = (
            self.color(Col::FrameBg),
            self.color(Col::ButtonActive),
            self.color(Col::Text),
        );
        let mut width = 0.0_f32;
        for (row, keys) in ROWS.iter().enumerate() {
            let mut x = 0.0;
            for &(key, units) in *keys {
                if let Some(key) = key {
                    let rect = Rect::from_min_size(
                        start + vec2(x * side, row as f32 * side),
                        [units * side - gap, side - gap],
                    );
                    let is_down = self.input.is_key_down(key);
                    let label = key.to_string();
                    let mut p = self.draw_list();
                    p.rect(rect)
                        .rounding(3.0)
                        .fill(if is_down { held } else { back });
                    p.text(rect.min + vec2(4.0, 2.0), &label)
                        .size(size)
                        .clip_rect(rect)
                        .fill(text);
                }
                x += units;
            }
            width = width.max(x);
        }
        self.dummy([width * side, ROWS.len() as f32 * side]);
    }
}
