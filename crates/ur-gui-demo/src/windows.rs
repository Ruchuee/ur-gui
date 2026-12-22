//! Ported from `ShowExampleApp*`.

use std::f32::consts::TAU;

use ur_gui::input::MouseButton;
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::style::Col;
use ur_gui::{ButtonFlags, Cond, Ui, ViewportId, WindowFlags};

#[derive(Debug)]
pub struct Windows {
    show_log: bool,
    show_auto_resize: bool,
    show_constrained: bool,
    show_drawing: bool,
    show_overlay: bool,

    log: Vec<String>,
    lines: usize,
    offset: Vec2,
    points: Vec<Vec2>,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            show_log: true,
            show_auto_resize: false,
            show_constrained: false,
            show_drawing: true,
            show_overlay: true,
            log: (0..5).map(|i| format!("[{i:05}] Hello")).collect(),
            lines: 6,
            offset: Vec2::ZERO,
            points: Vec::new(),
        }
    }
}

impl Windows {
    /// The entries that open the windows.
    pub fn menu(&mut self, ui: &mut Ui) {
        for (label, show) in [
            ("Log", &mut self.show_log),
            ("Drawing", &mut self.show_drawing),
            ("Overlay", &mut self.show_overlay),
            ("Automatic size", &mut self.show_auto_resize),
            ("Constrained size", &mut self.show_constrained),
        ] {
            ui.menu_item_toggle(label, show);
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.log(ui);
        self.auto_resize(ui);
        self.constrained(ui);
        self.drawing(ui);
        if self.show_overlay {
            overlay(ui);
        }
    }

    /// Follows new lines for as long as it is scrolled to the end.
    fn log(&mut self, ui: &mut Ui) {
        ui.window("Log")
            .default_pos([480.0, 20.0])
            .default_size([360.0, 240.0])
            .open(&mut self.show_log)
            .show(|ui| {
                if ui.button("Add 5 lines") {
                    let start = self.log.len();
                    for i in start..start + 5 {
                        let word =
                            ["Bumfuzzled", "Cattywampus", "Snickersnee", "Abibliophobia"][i % 4];
                        self.log
                            .push(format!("[{i:05}] Hello, here is a word: '{word}'"));
                    }
                }
                ui.same_line();
                if ui.button("Clear") {
                    self.log.clear();
                }
                ui.separator();
                ui.child("lines").horizontal_scrollbar().show(|ui| {
                    let at_end = ui.scroll().y >= ui.max_scroll().y;
                    for line in &self.log {
                        ui.text(line);
                    }
                    if at_end {
                        ui.scroll_here_y(1.0);
                    }
                });
            });
    }

    fn auto_resize(&mut self, ui: &mut Ui) {
        ui.window("Automatic size")
            .default_pos([480.0, 300.0])
            .open(&mut self.show_auto_resize)
            .auto_resize()
            .show(|ui| {
                ui.text("This window is as large as its content.");
                if ui.button("More") {
                    self.lines += 1;
                }
                ui.same_line();
                if ui.button("Less") {
                    self.lines = self.lines.saturating_sub(1);
                }
                for i in 0..self.lines {
                    ui.text_fmt(format_args!("{:width$}Line {i}", "", width = i * 4));
                }
            });
    }

    fn constrained(&mut self, ui: &mut Ui) {
        let steps = |size: Vec2| (size / 50.0).round() * 50.0;
        ui.window("Constrained size")
            .default_pos([600.0, 400.0])
            .default_size([250.0, 150.0])
            .size_limits([150.0, 100.0], [400.0, 300.0])
            .constrain_size(&steps)
            .open(&mut self.show_constrained)
            .show(|ui| {
                ui.text_wrapped("The size changes in steps of 50, up to 400 x 300.");
                let size = ui.window_rect().size();
                ui.text_fmt(format_args!("{} x {}", size.x, size.y));
            });
    }

    fn drawing(&mut self, ui: &mut Ui) {
        ui.window("Drawing")
            .default_pos([480.0, 280.0])
            .default_size([400.0, 380.0])
            .open(&mut self.show_drawing)
            .show(|ui| {
                ui.text("Left: draw, right: move, middle: clear");
                let rect = Rect::from_min_size(ui.cursor_pos(), ui.available_size());
                let rect = Rect::new(rect.min, rect.max.max(rect.min + vec2(50.0, 50.0)));
                let flags = ButtonFlags::MOUSE_LEFT | ButtonFlags::MOUSE_RIGHT;
                ui.invisible_button_with("canvas", rect.size(), flags);

                let item = ui.item();
                let origin = rect.min + self.offset;
                if item.active() {
                    if ui.input().is_mouse_down(MouseButton::Right) {
                        self.offset += ui.input().mouse_delta();
                    } else if let Some(pos) = ui.mouse_pos_from(origin)
                        && self.points.last() != Some(&pos)
                    {
                        self.points.push(pos);
                    }
                }
                if item.deactivated() {
                    // Ends the line.
                    self.points.push(vec2(f32::NAN, 0.0));
                }
                if item.clicked(MouseButton::Middle) {
                    self.points.clear();
                    self.offset = Vec2::ZERO;
                }

                let grid = ui.color(Col::Border);
                let (frame, line) = (ui.color(Col::FrameBg), ui.color(Col::PlotHistogram));
                let mut p = ui.draw_list();
                p.rect(rect).fill(frame);
                p.with_clip_rect(rect, |p| {
                    const STEP: f32 = 32.0;
                    let mut x = self.offset.x.rem_euclid(STEP);
                    while x < rect.width() {
                        p.line_v(rect.min.x + x, rect.min.y, rect.max.y)
                            .stroke(grid, 1.0);
                        x += STEP;
                    }
                    let mut y = self.offset.y.rem_euclid(STEP);
                    while y < rect.height() {
                        p.line_h(rect.min.x, rect.max.x, rect.min.y + y)
                            .stroke(grid, 1.0);
                        y += STEP;
                    }
                    for i in 0..12 {
                        let angle = i as f32 / 12.0;
                        let pos = vec2(80.0, 80.0) + Vec2::from_angle(angle * TAU) * 40.0;
                        p.circle(origin + pos, 10.0)
                            .fill(Color::hsv(angle, 0.7, 0.9));
                    }
                    for points in self.points.split(|p| p.x.is_nan()) {
                        let mut path = p.path();
                        for &point in points {
                            path.line_to(origin + point);
                        }
                        path.stroke(line, 3.0);
                    }
                });
                p.rect(rect).stroke(grid, 1.0);
            });
    }
}

/// A small window that cannot be interacted with.
fn overlay(ui: &mut Ui) {
    let corner = vec2(ui.display_size().x - 10.0, ui.display_size().y - 10.0);
    ui.window("Overlay")
        .pos_when(Cond::Always, corner)
        .pivot([1.0, 1.0])
        .viewport(ViewportId::MAIN)
        .background_alpha(0.5)
        .flags(
            WindowFlags::NO_DECORATION
                | WindowFlags::ALWAYS_AUTO_RESIZE
                | WindowFlags::NO_SAVED_SETTINGS
                | WindowFlags::NO_FOCUS_ON_APPEARING
                | WindowFlags::NO_NAV_INPUTS
                | WindowFlags::NO_NAV_FOCUS
                | WindowFlags::NO_MOUSE_INPUTS,
        )
        .show(|ui| {
            ui.text_fmt(format_args!("Frame {}", ui.frame_count()));
            ui.text("If this stands still, the application sleeps.");
        });
}
