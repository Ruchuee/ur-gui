//! Mouse cursors, for when the platform does not draw them.
//!
//! Takes the place of `RenderMouseCursor` in `imgui.cpp` and the picture in `imgui_draw.cpp` that it
//! uses. These are shapes instead, so that they are sharp at any scale.

use std::f32::consts::{FRAC_PI_4, PI, TAU};

use super::Painter;
use crate::MouseCursor;
use crate::math::{Color, Rect, Vec2, vec2};

/// How wide the dark edge is.
const EDGE: f32 = 1.0;
const FILL: Color = Color::WHITE;
const BORDER: Color = Color::BLACK;

/// The usual pointer. Its tip is what counts.
const POINTER: [Vec2; 7] = [
    vec2(0.0, 0.0),
    vec2(0.0, 16.0),
    vec2(3.6, 12.6),
    vec2(6.2, 18.6),
    vec2(8.8, 17.5),
    vec2(6.2, 11.6),
    vec2(11.2, 11.6),
];

/// Two arrows that point away from each other, to the left and to the right.
const DOUBLE_ARROW: [Vec2; 10] = [
    vec2(-10.0, 0.0),
    vec2(-5.5, -4.5),
    vec2(-5.5, -1.2),
    vec2(5.5, -1.2),
    vec2(5.5, -4.5),
    vec2(10.0, 0.0),
    vec2(5.5, 4.5),
    vec2(5.5, 1.2),
    vec2(-5.5, 1.2),
    vec2(-5.5, 4.5),
];

/// Where to draw it.
#[derive(Clone, Copy)]
struct Place {
    pos: Vec2,
    scale: f32,
}

impl Place {
    fn rect(&self, min: Vec2, max: Vec2, expand: f32) -> Rect {
        let min = self.pos + (min - Vec2::splat(expand)) * self.scale;
        let max = self.pos + (max + Vec2::splat(expand)) * self.scale;
        Rect::new(min, max)
    }
}

impl Painter<'_> {
    /// A mouse cursor whose tip or middle is at `pos`. `time` in seconds is for those that move.
    pub fn mouse_cursor(
        &mut self,
        cursor: MouseCursor,
        pos: impl Into<Vec2>,
        scale: f32,
        time: f64,
    ) {
        let place = Place {
            pos: pos.into(),
            scale,
        };
        match cursor {
            MouseCursor::Hidden => {}
            MouseCursor::Arrow => self.pointer(place),
            MouseCursor::Wait | MouseCursor::Progress => {
                self.pointer(place);
                let center = place.pos + vec2(15.0, 3.0) * scale;
                let start = (time * 5.0).rem_euclid(f64::from(TAU)) as f32;
                for (color, thickness) in [(BORDER, 4.0), (FILL, 2.0)] {
                    self.path()
                        .arc_to(center, 5.0 * scale, start, start + PI * 1.5)
                        .stroke(color, thickness * scale);
                }
            }
            MouseCursor::TextInput => {
                // The bar, and the feet at its ends.
                let parts = [
                    (vec2(-0.5, -8.0), vec2(0.5, 8.0)),
                    (vec2(-3.0, -8.0), vec2(3.0, -7.0)),
                    (vec2(-3.0, 7.0), vec2(3.0, 8.0)),
                ];
                for (color, expand) in [(BORDER, EDGE), (FILL, 0.0)] {
                    for (min, max) in parts {
                        self.rect(place.rect(min, max, expand)).fill(color);
                    }
                }
            }
            MouseCursor::ResizeHorizontal => self.double_arrows(place, &[0.0]),
            MouseCursor::ResizeVertical => self.double_arrows(place, &[PI * 0.5]),
            MouseCursor::ResizeNwse => self.double_arrows(place, &[FRAC_PI_4]),
            MouseCursor::ResizeNesw => self.double_arrows(place, &[-FRAC_PI_4]),
            MouseCursor::ResizeAll => self.double_arrows(place, &[0.0, PI * 0.5]),
            MouseCursor::Hand => self.hand(place),
            MouseCursor::NotAllowed => {
                let radius = 7.0 * scale;
                let slash = Vec2::splat(radius * std::f32::consts::FRAC_1_SQRT_2);
                for (color, thickness) in [(BORDER, 4.5), (FILL, 2.5)] {
                    self.circle(place.pos, radius)
                        .stroke(color, thickness * scale);
                    self.line(place.pos - slash, place.pos + slash)
                        .stroke(color, thickness * scale);
                }
            }
        }
    }

    fn pointer(&mut self, place: Place) {
        let at = |offset: Vec2| POINTER.map(|p| place.pos + (p + offset) * place.scale);
        self.concave_polygon(&at(vec2(1.0, 1.0)))
            .fill(Color::BLACK.with_alpha(0.25));
        let points = at(Vec2::ZERO);
        self.concave_polygon(&points).fill(FILL);
        self.polyline(&points)
            .closed()
            .stroke(BORDER, EDGE * place.scale);
    }

    /// One for each angle. All edges are below all fills, so that they become one shape.
    fn double_arrows(&mut self, place: Place, angles: &[f32]) {
        let turned = |angle: f32| {
            let (sin, cos) = angle.sin_cos();
            DOUBLE_ARROW.map(|p| {
                place.pos + vec2(p.x * cos - p.y * sin, p.x * sin + p.y * cos) * place.scale
            })
        };
        for &angle in angles {
            self.polyline(&turned(angle))
                .closed()
                .stroke(BORDER, EDGE * 2.0 * place.scale);
        }
        for &angle in angles {
            self.concave_polygon(&turned(angle)).fill(FILL);
        }
    }

    /// A finger that points upwards, whose tip is what counts.
    fn hand(&mut self, place: Place) {
        // The palm, the fingers from left to right, and the thumb.
        let parts = [
            (vec2(-2.0, 8.0), vec2(9.0, 17.0), 3.0),
            (vec2(-1.5, 0.0), vec2(1.5, 12.0), 1.5),
            (vec2(1.0, 5.5), vec2(4.0, 12.0), 1.5),
            (vec2(3.5, 6.0), vec2(6.5, 12.0), 1.5),
            (vec2(6.0, 7.0), vec2(9.0, 13.0), 1.5),
            (vec2(-4.5, 8.0), vec2(-1.0, 13.0), 1.5),
        ];
        for (color, expand) in [(BORDER, EDGE), (FILL, 0.0)] {
            for (min, max, rounding) in parts {
                self.rect(place.rect(min, max, expand))
                    .rounding((rounding + expand) * place.scale)
                    .fill(color);
            }
        }
        // Between the fingers.
        for x in [1.25, 3.75, 6.25] {
            self.rect(place.rect(vec2(x - 0.25, 8.5), vec2(x + 0.25, 11.5), 0.0))
                .fill(BORDER);
        }
    }
}
