use std::time::Duration;

use ur_gui::draw::TextGamma;
use ur_gui::input::{Event, Key, KeyChord, Modifiers, MouseButton, WheelDelta};
use ur_gui::math::{Rect, Vec2};
use ur_gui::style::Style;
use ur_gui::{Context, FrameOutput, Repaint, Ui};

use crate::{Image, SoftwareRenderer, fonts};

/// The time between two frames.
const STEP: Duration = Duration::from_nanos(16_666_667);
/// More frames than anything needs to come to rest.
const MAX_FRAMES: usize = 200;

/// A user interface without a window, for tests that act like a user: they move the mouse,
/// run frames and look at what happened. Time only passes with frames, the fonts are those of the
/// tests, and the style is that of Dear ImGui.
#[derive(Debug)]
pub struct Harness {
    pub ctx: Context,
    time: Duration,
    renderer: SoftwareRenderer,
}

impl Harness {
    pub fn new(size: impl Into<Vec2>, scale: f32) -> Self {
        let mut ctx = Context::new();
        fonts::load_fonts(ctx.fonts());
        // Things are where they are because of its sizes, and nothing takes any time.
        *ctx.style_mut() = Style::imgui_dark();
        ctx.set_display(size, scale);
        ctx.set_time(Duration::ZERO);
        ctx.set_text_gamma(TextGamma::default());
        Self {
            ctx,
            time: Duration::ZERO,
            renderer: SoftwareRenderer::new(),
        }
    }

    /// Lets time pass without a frame, as when the application sleeps.
    pub fn sleep(&mut self, seconds: f32) {
        self.time += Duration::from_secs_f32(seconds);
        self.ctx.set_time(self.time);
    }

    pub fn frame(&mut self, build: impl FnOnce(&mut Ui)) -> &FrameOutput {
        self.time += STEP;
        self.ctx.set_time(self.time);
        self.ctx.frame(build);
        for request in &self.ctx.output().texture_requests {
            self.renderer.apply(request);
        }
        self.ctx.output()
    }

    /// Runs frames for as long as the user interface asks for another one right away, and
    /// returns how many that were.
    ///
    /// # Panics
    ///
    /// If it never comes to rest.
    pub fn settle(&mut self, mut build: impl FnMut(&mut Ui)) -> usize {
        for count in 1..=MAX_FRAMES {
            if self.frame(&mut build).repaint != Repaint::Now {
                return count;
            }
        }
        panic!("still not at rest after {MAX_FRAMES} frames");
    }

    /// Runs a number of frames, for something that never comes to rest.
    pub fn settle_for(&mut self, frames: usize, mut build: impl FnMut(&mut Ui)) {
        for _ in 0..frames {
            self.frame(&mut build);
        }
    }

    /// What the last frame looks like.
    pub fn image(&self, background: [u8; 4]) -> Image {
        let data = &self.ctx.output().draw_data;
        let [width, height] = data.target_size();
        let mut image = Image::new(width, height, background);
        self.renderer.render(data, &mut image);
        image
    }

    /// What the last frame looks like on a desktop, of which `area` is shown, at a scale of 1. The
    /// main viewport is drawn first.
    pub fn desktop_image(&self, area: Rect, background: [u8; 4]) -> Image {
        let output = self.ctx.output();
        let size = area.size();
        let mut image = Image::new(size.x as u32, size.y as u32, [90, 90, 110, 255]);
        let others = output.viewports.iter().map(|viewport| &viewport.draw_data);
        for data in std::iter::once(&output.draw_data).chain(others) {
            let [width, height] = data.target_size();
            let mut window = Image::new(width, height, background);
            self.renderer.render(data, &mut window);
            let at = data.pos - area.min;
            for y in 0..image.height {
                for x in 0..image.width {
                    let from = (Vec2::new(x as f32, y as f32) - at) * data.scale;
                    if from.x >= 0.0
                        && from.y >= 0.0
                        && from.x < width as f32
                        && from.y < height as f32
                    {
                        image.set(x, y, window.get(from.x as u32, from.y as u32));
                    }
                }
            }
        }
        image
    }

    pub fn move_mouse(&mut self, pos: impl Into<Vec2>) {
        self.ctx.push_event(Event::MouseMove { pos: pos.into() });
    }

    pub fn press(&mut self, button: MouseButton) {
        self.ctx.push_event(Event::MouseButton {
            button,
            pressed: true,
        });
    }

    pub fn release(&mut self, button: MouseButton) {
        self.ctx.push_event(Event::MouseButton {
            button,
            pressed: false,
        });
    }

    /// Moves the mouse to a position and clicks there with the left button.
    pub fn click(&mut self, pos: impl Into<Vec2>, mut build: impl FnMut(&mut Ui)) {
        self.move_mouse(pos);
        self.settle(&mut build);
        self.press(MouseButton::Left);
        self.release(MouseButton::Left);
        self.settle(&mut build);
    }

    /// Presses the left button at one position and releases it at another.
    pub fn drag(
        &mut self,
        from: impl Into<Vec2>,
        to: impl Into<Vec2>,
        mut build: impl FnMut(&mut Ui),
    ) {
        let (from, to) = (from.into(), to.into());
        self.move_mouse(from);
        self.settle(&mut build);
        self.press(MouseButton::Left);
        self.frame(&mut build);
        for step in 1..=4 {
            self.move_mouse(from.lerp(to, step as f32 / 4.0));
            self.frame(&mut build);
        }
        self.release(MouseButton::Left);
        self.settle(&mut build);
    }

    pub fn wheel(&mut self, lines: impl Into<Vec2>) {
        let delta = WheelDelta::Lines(lines.into());
        self.ctx.push_event(Event::MouseWheel { delta });
    }

    /// Presses and releases a key, with modifiers.
    pub fn key(&mut self, chord: impl Into<KeyChord>) {
        let KeyChord { modifiers, key } = chord.into();
        self.ctx.push_event(Event::Modifiers(modifiers));
        self.press_key(key, true);
        self.press_key(key, false);
        self.ctx.push_event(Event::Modifiers(Default::default()));
    }

    /// Holds these modifiers from now on.
    pub fn hold(&mut self, modifiers: Modifiers) {
        self.ctx.push_event(Event::Modifiers(modifiers));
    }

    /// Types a text, one character after the other.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.ctx.push_event(Event::Text(c.to_string()));
        }
    }

    pub fn press_key(&mut self, key: Key, pressed: bool) {
        self.ctx.push_event(Event::Key { key, pressed });
    }
}
