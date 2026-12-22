//! All that can be drawn. Ported from `ShowExampleAppCustomRendering`.

use std::f32::consts::{PI, TAU};

use ur_gui::draw::Corners;
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::style::Col;
use ur_gui::{ColorEdit, ColorEditFlags, Ui};

#[derive(Debug)]
pub struct Drawing {
    size: f32,
    thickness: f32,
    color: Color,
    shows_background: bool,
    shows_foreground: bool,
    uses_channels: bool,
}

impl Default for Drawing {
    fn default() -> Self {
        Self {
            size: 36.0,
            thickness: 3.0,
            color: Color::rgb(1.0, 1.0, 0.4),
            shows_background: false,
            shows_foreground: false,
            uses_channels: true,
        }
    }
}

impl Drawing {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("Shapes", |ui| self.shapes(ui));
        ui.tree_node("Behind and in front of all windows", |ui| self.layers(ui));
        ui.tree_node("Out of order", |ui| self.channels(ui));
    }

    fn shapes(&mut self, ui: &mut Ui) {
        ui.with_item_width(150.0, |ui| {
            ui.slider("Size", &mut self.size, 10.0..=80.0);
            ui.slider("Thickness", &mut self.thickness, 1.0..=8.0);
            ColorEdit::new("Color", &mut self.color)
                .flags(ColorEditFlags::NO_INPUTS)
                .show(ui);
        });
        let (size, thickness, color) = (self.size, self.thickness, self.color);
        let half = Vec2::splat(size * 0.5);
        let start = ui.cursor_pos() + vec2(4.0, 4.0);
        let step = size + 10.0;
        let columns = ((ui.available_size().x / step) as usize).max(1);
        let mut count = 0;
        // The middle of the next place.
        let mut next = || {
            let at = vec2((count % columns) as f32, (count / columns) as f32) * step;
            count += 1;
            start + at + half
        };
        let around = |center: Vec2| Rect::from_center_size(center, half * 2.0);
        let mut p = ui.draw_list();

        // Outlines, and then the same filled.
        for sides in [5, 8] {
            p.ngon(next(), size * 0.5, sides).stroke(color, thickness);
        }
        p.circle(next(), size * 0.5).stroke(color, thickness);
        p.ellipse(next(), [size * 0.5, size * 0.3])
            .rotation(-0.3)
            .stroke(color, thickness);
        p.rect(around(next())).stroke(color, thickness);
        p.rect(around(next()))
            .rounding(size / 5.0)
            .stroke(color, thickness);
        p.rect(around(next()))
            .rounding(size / 3.0)
            .corners(Corners::TOP_LEFT | Corners::BOTTOM_RIGHT)
            .stroke(color, thickness);
        let triangle = |center: Vec2| {
            [
                center + vec2(0.0, -half.y),
                center + vec2(half.x, half.y),
                center + vec2(-half.x, half.y),
            ]
        };
        p.triangle(triangle(next())).stroke(color, thickness);
        let star = |center: Vec2| {
            std::array::from_fn::<_, 10, _>(|i| {
                let radius = size * if i % 2 == 0 { 0.5 } else { 0.22 };
                center + Vec2::from_angle(i as f32 / 10.0 * TAU - PI * 0.5) * radius
            })
        };
        p.polyline(&star(next())).closed().stroke(color, thickness);
        let line = |center: Vec2| {
            (
                center + vec2(-half.x, half.y),
                center + vec2(half.x, -half.y),
            )
        };
        let (from, to) = line(next());
        p.line(from, to).stroke(color, thickness);
        let bends = |center: Vec2| {
            [
                center + vec2(-half.x, -half.y),
                center + vec2(half.x, -half.y),
                center + vec2(-half.x, half.y),
                center + vec2(half.x, half.y),
            ]
        };
        p.bezier_cubic(bends(next())).stroke(color, thickness);
        let [a, b, _, d] = bends(next());
        p.bezier_quadratic([a, b, d]).stroke(color, thickness);
        let center = next();
        p.path()
            .arc_to(center, size * 0.5, 0.0, PI * 1.5)
            .stroke(color, thickness);

        for sides in [5, 8] {
            p.ngon(next(), size * 0.5, sides).fill(color);
        }
        p.circle(next(), size * 0.5).fill(color);
        p.ellipse(next(), [size * 0.5, size * 0.3])
            .rotation(-0.3)
            .fill(color);
        p.rect(around(next())).fill(color);
        p.rect(around(next())).rounding(size / 5.0).fill(color);
        p.rect(around(next()))
            .rounding(size / 3.0)
            .corners(Corners::TOP_LEFT | Corners::BOTTOM_RIGHT)
            .fill(color);
        p.triangle(triangle(next())).fill(color);
        p.concave_polygon(&star(next())).fill(color);
        p.rect(around(next())).fill_corners([
            Color::BLACK,
            Color::rgb(1.0, 0.0, 0.0),
            Color::rgb(1.0, 1.0, 0.0),
            Color::rgb(0.0, 1.0, 0.0),
        ]);
        let center = next();
        p.path()
            .line_to(center)
            .arc_to(center, size * 0.5, 0.0, PI * 1.5)
            .fill_concave(color);
        ui.dummy([columns as f32 * step, count.div_ceil(columns) as f32 * step]);
    }

    fn layers(&mut self, ui: &mut Ui) {
        ui.checkbox("Behind all windows", &mut self.shows_background);
        ui.checkbox("In front of all windows", &mut self.shows_foreground);
        let center = ui.window_rect().center();
        if self.shows_background {
            ui.background_draw_list()
                .circle(center, 380.0)
                .stroke(Color::rgba(1.0, 0.0, 0.0, 0.8), 10.0);
        }
        if self.shows_foreground {
            ui.foreground_draw_list()
                .circle(center, 200.0)
                .stroke(Color::rgba(0.0, 1.0, 0.0, 0.8), 10.0);
        }
    }

    /// The text is drawn first, but its background needs to know how large it is.
    fn channels(&mut self, ui: &mut Ui) {
        ui.text_wrapped(
            "In each column, the first shape is drawn before the second. With channels, the second \
             goes behind it.",
        );
        ui.checkbox("Use channels", &mut self.uses_channels);
        let start = ui.cursor_pos();
        let colors = [
            Color::rgb(0.8, 0.2, 0.2),
            Color::rgb(0.2, 0.7, 0.2),
            Color::rgb(0.3, 0.4, 1.0),
        ];
        let first = Rect::from_min_size(start, [50.0, 50.0]);
        let second = first.translate(vec2(25.0, 25.0));
        let border = ui.color(Col::Text);
        let uses_channels = self.uses_channels;
        let mut p = ui.draw_list();
        p.with_channels(2, |channels| {
            for (i, color) in colors.into_iter().enumerate() {
                let offset = vec2(100.0 * i as f32, 0.0);
                let front = usize::from(uses_channels);
                let p = channels.channel(front);
                p.rect(first.translate(offset)).fill(color);
                p.rect(first.translate(offset)).stroke(border, 1.0);
                let p = channels.channel(0);
                p.rect(second.translate(offset))
                    .fill(color.multiply_alpha(0.7));
            }
        });
        ui.dummy([300.0, 80.0]);
    }
}
