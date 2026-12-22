//! What the example shows. It knows nothing about the window or the GPU.

use std::f32::consts::{PI, TAU};

use ur_gui::draw::{Corners, Painter, StrokePosition};
use ur_gui::input::{Event, Key, MouseButton, WheelDelta};
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::style::{Col, Style};
use ur_gui::text::Fonts;

use crate::text_page::{TextPage, centered};

const SHAPE: f32 = 36.0;
const GAP: f32 = 12.0;
const COLUMNS: usize = 14;
const ACCENT: Color = Color::rgb(1.0, 1.0, 0.4);

const ZOOM_STEP: f32 = 0.25;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    /// The primitives of Dear ImGui's "Custom rendering" demo, and a canvas to draw on.
    Shapes,
    Text,
}

pub struct Scene {
    style: Style,
    page: Page,
    text_page: TextPage,
    /// The font size of the text page. It changes while that is animated.
    font_size: f32,
    zoom: f32,
    thickness: f32,
    /// Where the primitives turn to, in radians. They only move while it is animated.
    angle: f32,
    animated: bool,
    mouse: Option<Vec2>,
    lines: Vec<Vec<Vec2>>,
    drawing: bool,
}

impl Scene {
    pub fn new(fonts: &mut Fonts) -> Self {
        Self {
            style: Style::imgui_dark(),
            page: Page::Shapes,
            text_page: TextPage::new(fonts),
            font_size: 14.0,
            zoom: 1.0,
            thickness: 3.0,
            angle: 0.0,
            animated: false,
            mouse: None,
            lines: Vec::new(),
            drawing: false,
        }
    }

    /// How much larger everything is than the display asks for. Mouse positions are expected to
    /// take it into account.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn event(&mut self, event: &Event) {
        match event {
            Event::MouseMove { pos } => {
                self.mouse = Some(*pos);
                if self.drawing
                    && let Some(line) = self.lines.last_mut()
                {
                    line.push(*pos);
                }
            }
            Event::MouseLeave => self.mouse = None,
            Event::MouseButton {
                button: MouseButton::Left,
                pressed,
            } => {
                self.drawing = *pressed && self.mouse.is_some() && self.page == Page::Shapes;
                if self.drawing {
                    self.lines.push(self.mouse.into_iter().collect());
                }
            }
            Event::MouseButton {
                button: MouseButton::Right,
                pressed: true,
            } => {
                self.lines.pop();
            }
            Event::MouseWheel { delta } => {
                let steps = match delta {
                    WheelDelta::Lines(lines) => lines.y,
                    WheelDelta::Pixels(pixels) => pixels.y / 40.0,
                };
                match self.page {
                    Page::Shapes => {
                        self.thickness = (self.thickness + steps * 0.5).clamp(0.5, 10.0);
                    }
                    Page::Text => self.font_size = (self.font_size + steps * 0.5).clamp(6.0, 40.0),
                }
            }
            Event::Key {
                key: Key::Space,
                pressed: true,
            } => self.animated = !self.animated,
            Event::Key { key, pressed: true } => match key {
                Key::Tab => {
                    self.page = match self.page {
                        Page::Shapes => Page::Text,
                        Page::Text => Page::Shapes,
                    };
                    self.drawing = false;
                }
                Key::Equal | Key::KeypadAdd => self.zoom = (self.zoom + ZOOM_STEP).min(4.0),
                Key::Minus | Key::KeypadSubtract => {
                    self.zoom = (self.zoom - ZOOM_STEP).max(0.5);
                }
                Key::Digit1 => self.style = Style::imgui_dark(),
                Key::Digit2 => self.style = Style::imgui_light(),
                Key::Digit3 => self.style = Style::imgui_classic(),
                _ => {}
            },
            Event::Focus(false) => self.drawing = false,
            _ => {}
        }
    }

    /// Moves on by some seconds. Returns whether the next frame will look different.
    pub fn advance(&mut self, seconds: f32) -> bool {
        if self.animated {
            self.angle = (self.angle + seconds) % TAU;
            if self.page == Page::Text {
                self.font_size = 20.0 - 8.0 * self.angle.cos();
            }
        }
        self.animated
    }

    pub fn background(&self) -> Color {
        let bg = self.style.colors[Col::WindowBg];
        // Something to see the window's edges against.
        Color::rgb(bg.r, bg.g, bg.b).lerp(Color::rgb(0.45, 0.55, 0.6), 0.35)
    }

    pub fn draw(&self, p: &mut Painter<'_>, size: Vec2) {
        match self.page {
            Page::Shapes => self.draw_shapes(p, size),
            Page::Text => {
                let title = 24.0;
                let window = Rect::new([20.0, 20.0], [size.x - 20.0, size.y - 20.0]);
                if window.width() < 200.0 || window.height() < 100.0 {
                    return;
                }
                let name = format!("Text at a scale of {}", p.pixel_density());
                self.window(p, window, title, &name);
                let area = Rect::new(
                    window.min + vec2(GAP, title + GAP),
                    window.max - vec2(GAP, GAP),
                );
                self.text_page.draw(p, &self.style, area, self.font_size);
            }
        }
    }

    fn draw_shapes(&self, p: &mut Painter<'_>, size: Vec2) {
        let width = COLUMNS as f32 * (SHAPE + GAP) + GAP;
        let title = 24.0;
        let window = Rect::from_min_size([20.0, 20.0], [width, title + 4.0 * (SHAPE + GAP) + GAP]);
        self.window(p, window, title, "Shapes");

        let origin = window.min + vec2(GAP, title + GAP);
        let row = |i: usize| origin + vec2(0.0, i as f32 * (SHAPE + GAP));
        self.strokes(p, row(0), 1.0);
        self.strokes(p, row(1), self.thickness);
        self.fills(p, row(2));
        self.lines(p, row(3));

        let canvas = Rect::new(
            [window.min.x, window.max.y + 20.0],
            [size.x - 20.0, size.y - 20.0],
        );
        if canvas.width() > 50.0 && canvas.height() > 50.0 {
            self.canvas(p, canvas);
        }
    }

    fn window(&self, p: &mut Painter<'_>, rect: Rect, title: f32, name: &str) {
        let colors = &self.style.colors;
        let bar = Rect::new(rect.min, [rect.max.x, rect.min.y + title]);
        p.rect(rect).rounding(8.0).fill(colors[Col::WindowBg]);
        p.rect(bar)
            .rounding(8.0)
            .corners(Corners::TOP)
            .fill(colors[Col::TitleBgActive]);
        p.rect(rect).rounding(8.0).stroke(colors[Col::Border], 1.0);
        let pos = centered(p, name, 14.0, bar.center());
        p.text(pos, name).fill(colors[Col::Text]);
        let c = vec2(rect.max.x - 14.0, bar.center().y);
        for direction in [vec2(4.0, 4.0), vec2(4.0, -4.0)] {
            p.line(c - direction, c + direction)
                .stroke(colors[Col::Text], 1.0);
        }
    }

    fn accent(&self) -> Color {
        // Yellow cannot be seen on white.
        if self.style.colors[Col::WindowBg].r > 0.5 {
            Color::rgb(0.7, 0.35, 0.0)
        } else {
            ACCENT
        }
    }

    fn strokes(&self, p: &mut Painter<'_>, origin: Vec2, th: f32) {
        let color = self.accent();
        let cell = |i: usize| {
            Rect::from_min_size(origin + vec2(i as f32 * (SHAPE + GAP), 0.0), [SHAPE, SHAPE])
        };
        let r = SHAPE * 0.5;
        p.with_transform(cell(0).center(), self.angle, [0.0, 0.0], |p| {
            p.ngon(cell(0).center(), r, 6).stroke(color, th);
        });
        p.circle(cell(1).center(), r).stroke(color, th);
        p.ellipse(cell(2).center(), [r, r * 0.5])
            .rotation(self.angle - 0.3)
            .stroke(color, th);
        p.rect(cell(3)).stroke(color, th);
        p.rect(cell(4)).rounding(10.0).stroke(color, th);
        p.rect(cell(5))
            .rounding(10.0)
            .corners(Corners::TOP_LEFT | Corners::BOTTOM_RIGHT)
            .stroke(color, th);
        p.triangle(triangle(cell(6))).stroke(color, th);
        p.concave_polygon(&arrow(cell(7), self.angle))
            .stroke(color, th);
        let c = cell(8);
        p.line_h(c.min.x, c.max.x, c.center().y).stroke(color, th);
        let c = cell(9);
        p.line_v(c.center().x, c.min.y, c.max.y).stroke(color, th);
        let c = cell(10);
        p.line(c.bottom_left(), c.top_right()).stroke(color, th);
        let c = cell(11);
        p.path()
            .arc_to(c.center(), r, self.angle + 0.6, self.angle + TAU - 0.6)
            .stroke(color, th);
        let c = cell(12);
        p.bezier_quadratic([
            vec2(c.min.x, c.min.y + SHAPE * 0.6),
            vec2(c.center().x, c.min.y - SHAPE * 0.4),
            c.max,
        ])
        .stroke(color, th);
        let c = cell(13);
        p.bezier_cubic([
            c.min,
            vec2(c.max.x + 10.0, c.min.y + SHAPE * 0.3),
            vec2(c.min.x - 10.0, c.max.y - SHAPE * 0.3),
            c.max,
        ])
        .stroke(color, th);
    }

    fn fills(&self, p: &mut Painter<'_>, origin: Vec2) {
        let color = self.accent();
        let cell = |i: usize| {
            Rect::from_min_size(origin + vec2(i as f32 * (SHAPE + GAP), 0.0), [SHAPE, SHAPE])
        };
        let r = SHAPE * 0.5;
        p.with_transform(cell(0).center(), self.angle, [0.0, 0.0], |p| {
            p.ngon(cell(0).center(), r, 6).fill(color);
        });
        p.circle(cell(1).center(), r).fill(color);
        p.ellipse(cell(2).center(), [r, r * 0.5])
            .rotation(self.angle - 0.3)
            .fill(color);
        p.rect(cell(3)).fill(color);
        p.rect(cell(4)).rounding(10.0).fill(color);
        p.rect(cell(5))
            .rounding(10.0)
            .corners(Corners::TOP_LEFT | Corners::BOTTOM_RIGHT)
            .fill(color);
        p.triangle(triangle(cell(6))).fill(color);
        p.concave_polygon(&arrow(cell(7), self.angle)).fill(color);
        p.rect(cell(8)).fill_corners([
            Color::rgb(1.0, 0.2, 0.2),
            Color::rgb(1.0, 1.0, 0.2),
            Color::rgb(0.2, 0.8, 0.3),
            Color::rgb(0.2, 0.4, 1.0),
        ]);
        let c = cell(9);
        p.with_gradient(
            (c.min, Color::rgb(0.9, 0.3, 0.9)),
            (c.max, Color::rgb(0.2, 0.8, 1.0)),
            |p| p.circle(c.center(), r).fill(Color::WHITE),
        );
        let c = cell(10);
        p.path()
            .line_to(c.center())
            .arc_to(c.center(), r, self.angle - 2.4, self.angle + 2.4)
            .fill(color);
        // Overlapping translucent circles.
        let c = cell(11);
        for i in 0..3 {
            let direction = Vec2::from_angle(self.angle + i as f32 * TAU / 3.0 - PI / 2.0);
            let hue = Color::hsv(i as f32 / 3.0, 0.7, 1.0);
            p.circle(c.center() + direction * 8.0, 10.0)
                .fill(hue.with_alpha(0.6));
        }
    }

    /// Lines of growing thickness, and where a stroke goes in relation to its path.
    fn lines(&self, p: &mut Painter<'_>, origin: Vec2) {
        let color = self.accent();
        let text = self.style.colors[Col::Text];
        for i in 0..12 {
            let x = origin.x + i as f32 * 14.0;
            p.line([x, origin.y + SHAPE], [x + 12.0, origin.y])
                .stroke(color, (i + 1) as f32 * 0.4);
        }
        let positions = [
            StrokePosition::Inside,
            StrokePosition::Center,
            StrokePosition::Outside,
        ];
        for (i, position) in positions.into_iter().enumerate() {
            let min = origin + vec2(210.0 + i as f32 * (SHAPE + 3.0 * GAP), 0.0);
            let rect = Rect::from_min_size(min, [SHAPE, SHAPE]);
            p.rect(rect)
                .rounding(6.0)
                .position(position)
                .stroke(color.with_alpha(0.5), self.thickness);
            p.rect(rect).rounding(6.0).centered().stroke(text, 1.0);
        }
    }

    fn canvas(&self, p: &mut Painter<'_>, rect: Rect) {
        let colors = &self.style.colors;
        p.rect(rect).fill(Color::rgb8(50, 50, 50));
        p.with_clip_rect(rect, |p| {
            let grid = Color::rgba8(200, 200, 200, 40);
            let mut x = rect.min.x + 64.0;
            while x < rect.max.x {
                p.line_v(x, rect.min.y, rect.max.y).stroke(grid, 1.0);
                x += 64.0;
            }
            let mut y = rect.min.y + 64.0;
            while y < rect.max.y {
                p.line_h(rect.min.x, rect.max.x, y).stroke(grid, 1.0);
                y += 64.0;
            }
            if self.lines.is_empty() {
                let hint = "Draw here";
                let pos = centered(p, hint, 14.0, rect.center());
                p.text(pos, hint).fill(Color::rgb8(160, 160, 160));
            }
            for line in &self.lines {
                p.polyline(line).stroke(ACCENT, self.thickness);
            }
            if let Some(mouse) = self.mouse {
                p.circle(mouse, 12.0 + self.thickness)
                    .stroke(Color::WHITE.with_alpha(0.7), 1.0);
            }
        });
        p.rect(rect).stroke(colors[Col::Border], 1.0);
    }
}

fn triangle(cell: Rect) -> [Vec2; 3] {
    [
        vec2(cell.center().x, cell.min.y),
        vec2(cell.max.x, cell.max.y - 1.0),
        vec2(cell.min.x, cell.max.y - 1.0),
    ]
}

fn arrow(cell: Rect, angle: f32) -> [Vec2; 4] {
    let c = cell.center();
    let corner = |a: f32, r: f32| c + Vec2::from_angle(angle + a - PI / 2.0) * r;
    let r = SHAPE * 0.5;
    [
        corner(0.0, r),
        corner(PI * 0.75, r),
        corner(PI, r * 0.3),
        corner(-PI * 0.75, r),
    ]
}
