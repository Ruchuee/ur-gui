//! Values that change over time instead of at once. New in ur-gui.
//!
//! Widgets keep nothing between frames, so what is moving is remembered here, by ID. While
//! something moves, frames are requested; see `docs/performance.md`. What has come to rest is
//! forgotten, so an interface that nobody uses has nothing here.

use crate::Ui;
use crate::id::{Id, Storage};
use crate::math::Color;
use crate::style::Col;
use crate::widgets::ButtonResponse;

/// How a value gets from the start to the end of a [`Transition`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Easing {
    /// Always at the same speed. For colors and opacity, if at all: things do not move like that.
    Linear,
    /// Fast at first, then settling down. For what appears, and for what answers to the user.
    #[default]
    Out,
    /// Slow at both ends. For what goes from one place to another.
    InOut,
}

impl Easing {
    /// How far the value has got after a part of the time, both from 0 to 1.
    pub fn apply(self, progress: f32) -> f32 {
        let cube = |v: f32| v * v * v;
        match self {
            Self::Linear => progress,
            Self::Out => 1.0 - cube(1.0 - progress),
            Self::InOut if progress < 0.5 => 4.0 * cube(progress),
            Self::InOut => 1.0 - 4.0 * cube(1.0 - progress),
        }
    }
}

/// How a value changes. A number of seconds will do where one is expected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    /// In seconds. With 0, the value changes at once.
    pub duration: f32,
    pub easing: Easing,
}

impl Transition {
    pub fn new(duration: f32, easing: Easing) -> Self {
        Self { duration, easing }
    }
}

impl From<f32> for Transition {
    fn from(duration: f32) -> Self {
        Self::new(duration, Easing::default())
    }
}

#[derive(Clone, Copy, Debug)]
struct Animation {
    from: f32,
    to: f32,
    /// From 0 to 1.
    progress: f32,
    easing: Easing,
    last_frame: u64,
    /// Something that is only known once it has been shown, such as the height of what is
    /// unfolding.
    extent: f32,
}

impl Animation {
    fn at_rest(value: f32, frame: u64) -> Self {
        Self {
            from: value,
            to: value,
            progress: 1.0,
            easing: Easing::default(),
            last_frame: frame,
            extent: 0.0,
        }
    }

    fn value(&self) -> f32 {
        if self.progress >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * self.easing.apply(self.progress)
    }

    /// Goes on towards `target`. Returns whether it is there.
    fn advance(&mut self, target: f32, transition: Transition, frame: u64, time: f32) -> bool {
        if self.to != target {
            self.from = self.value();
            self.to = target;
            self.progress = 0.0;
        }
        self.easing = transition.easing;
        // Once per frame, however often it is asked for.
        if self.progress < 1.0 && self.last_frame != frame {
            self.progress = if transition.duration > 0.0 {
                (self.progress + time / transition.duration).min(1.0)
            } else {
                1.0
            };
        }
        self.last_frame = frame;
        self.progress >= 1.0
    }
}

#[derive(Debug, Default)]
pub(crate) struct Animations {
    /// Those of the application.
    entries: Storage<Animation>,
    /// How much widgets react to the mouse: 0 for not at all, 1 for hovered, 2 for pressed.
    levels: Storage<Animation>,
    /// What is switched on or off, opens or appears, as long as it takes.
    switches: Storage<Animation>,
}

impl Animations {
    /// Forgets what was not asked for in the last frame.
    pub fn begin_frame(&mut self, frame: u64) {
        for entries in [&mut self.entries, &mut self.levels, &mut self.switches] {
            entries.retain(|_, animation| animation.last_frame + 1 >= frame);
        }
    }

    /// Lets something start from this value. The next one that [`Ui::switch_value`] is asked for is
    /// where it goes. Until then, it was at rest.
    pub fn start(&mut self, id: Id, from: f32, frame: u64) {
        match self.switches.get_mut(id) {
            // It turns around where it is.
            Some(running) => running.last_frame = frame,
            None => {
                self.switches.insert(id, Animation::at_rest(from, frame));
            }
        }
    }

    /// Lets something wait for its first step.
    pub fn hold(&mut self, id: Id, frame: u64) {
        if let Some(switch) = self.switches.get_mut(id) {
            switch.last_frame = frame;
        }
    }

    /// Like [`start`](Self::start), but also from there if it is already on its way.
    pub fn restart(&mut self, id: Id, from: f32, frame: u64) {
        self.switches.insert(id, Animation::at_rest(from, frame));
    }

    /// The height of what is unfolding, as far as it is known.
    pub fn extent(&self, id: Id) -> f32 {
        self.switches.get(id).map_or(0.0, |switch| switch.extent)
    }

    pub fn set_extent(&mut self, id: Id, extent: f32) {
        if let Some(switch) = self.switches.get_mut(id) {
            switch.extent = extent;
        }
    }
}

/// Between two colors, of which one can be transparent. Then the other one fades, and does not take
/// on whatever color the transparent one would have.
pub(crate) fn mix(a: Color, b: Color, t: f32) -> Color {
    let alpha = a.a + (b.a - a.a) * t;
    if alpha <= 0.0 {
        return Color::TRANSPARENT;
    }
    let channel = |a_channel: f32, b_channel: f32| {
        (a_channel * a.a * (1.0 - t) + b_channel * b.a * t) / alpha
    };
    Color::rgba(
        channel(a.r, b.r),
        channel(a.g, b.g),
        channel(a.b, b.b),
        alpha,
    )
}

impl Ui {
    /// Follows `target` smoothly: when it changes, the result gets there by the `transition`,
    /// which can be just a number of seconds. The first time, and after a frame in which it was
    /// not asked for, the result is `target` itself.
    ///
    /// ```
    /// # use ur_gui::{Easing, Transition, Ui};
    /// # fn sidebar(ui: &mut Ui, open: bool) {
    /// let id = ui.id("sidebar");
    /// let width = ui.animate(id, if open { 200.0 } else { 0.0 }, 0.15);
    /// # let id = ui.id("other");
    /// // Something that is there all the time and only moves.
    /// let x = ui.animate(id, if open { 200.0 } else { 0.0 }, Transition::new(0.3, Easing::InOut));
    /// # }
    /// ```
    pub fn animate(&mut self, id: Id, target: f32, transition: impl Into<Transition>) -> f32 {
        let (frame, time) = (self.frame_count, self.animation_time);
        let entries = &mut self.animations.entries;
        let animation = entries.get_or_insert_with(id, || Animation::at_rest(target, frame));
        if !animation.advance(target, transition.into(), frame, time) {
            self.repaint.now();
        }
        animation.value()
    }

    /// [`animate`](Self::animate) between 0 for `false` and 1 for `true`.
    pub fn animate_bool(&mut self, id: Id, on: bool, transition: impl Into<Transition>) -> f32 {
        self.animate(id, if on { 1.0 } else { 0.0 }, transition)
    }

    /// The color of something that is drawn like a button: one of three, or on the way from one to
    /// the other. How long that takes is up to
    /// [`Style::hover_duration`](crate::style::Style::hover_duration).
    pub fn button_color(
        &mut self,
        id: Id,
        button: ButtonResponse,
        normal: Col,
        hovered: Col,
        active: Col,
    ) -> Color {
        let colors = [normal, hovered, active].map(|col| self.color(col));
        self.level_color(id, button.level(), colors)
    }

    /// The same for other colors. `level` is 0, 1 or 2 for the first, second or third.
    pub(crate) fn level_color(&mut self, id: Id, level: u8, colors: [Color; 3]) -> Color {
        let duration = self.style.hover_duration;
        let levels = &mut self.animations.levels;
        // Most widgets are not being used.
        if duration <= 0.0 || level == 0 && levels.is_empty() {
            return colors[usize::from(level.min(2))];
        }
        let target = f32::from(level);
        let animation = match levels.get_mut(id) {
            Some(animation) => animation,
            None if level == 0 => return colors[0],
            None => levels.get_or_insert_with(id, || Animation::at_rest(0.0, self.frame_count)),
        };
        let transition = duration.into();
        let is_done = animation.advance(target, transition, self.frame_count, self.animation_time);
        let value = animation.value();
        if !is_done {
            self.repaint.now();
        } else if level == 0 {
            levels.remove(id);
            return colors[0];
        }
        if value <= 1.0 {
            mix(colors[0], colors[1], value)
        } else {
            mix(colors[1], colors[2], value - 1.0)
        }
    }

    /// The color behind something that is only marked if it is selected or used.
    pub(crate) fn header_color(&mut self, id: Id, level: u8, is_selected: bool) -> Color {
        let idle = if is_selected {
            self.color(Col::Header)
        } else {
            Color::TRANSPARENT
        };
        let hovered = self.color(Col::HeaderHovered);
        let colors = [idle, hovered, self.color(Col::HeaderActive)];
        self.level_color(id, level, colors)
    }

    /// Lets [`switch_value`](Self::switch_value) go from `from` to what it will be asked for,
    /// starting with this frame.
    pub(crate) fn start_switch(&mut self, id: Id, from: f32) {
        self.animations.start(id, from, self.frame_count);
    }

    /// Follows something that is switched, but only after it was [started](Self::start_switch).
    /// Otherwise it is `target`.
    pub(crate) fn switch_value(&mut self, id: Id, target: f32, duration: f32) -> f32 {
        let switches = &mut self.animations.switches;
        if switches.is_empty() {
            return target;
        }
        let Some(animation) = switches.get_mut(id) else {
            return target;
        };
        let transition = duration.into();
        let (frame, time) = (self.frame_count, self.animation_time);
        if animation.advance(target, transition, frame, time) {
            // Nobody asks for it any more, so it is forgotten with the next frame.
            return target;
        }
        self.repaint.now();
        animation.value()
    }

    /// Whether something is on its way.
    pub(crate) fn is_switching(&self, id: Id) -> bool {
        let switch = self.animations.switches.get(id);
        switch.is_some_and(|switch| switch.progress < 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easings_start_and_end_where_they_should() {
        for easing in [Easing::Linear, Easing::Out, Easing::InOut] {
            assert_eq!(easing.apply(0.0), 0.0);
            assert_eq!(easing.apply(1.0), 1.0);
            let values = (0..=20).map(|i| easing.apply(i as f32 / 20.0));
            assert!(values.is_sorted(), "{easing:?}");
        }
        assert_eq!(Easing::InOut.apply(0.5), 0.5);
        assert!(Easing::Out.apply(0.2) > 0.4);
    }

    #[test]
    fn a_change_of_direction_is_smooth() {
        let mut animation = Animation::at_rest(0.0, 0);
        let transition = 1.0.into();
        assert!(animation.advance(0.0, transition, 1, 0.1));
        for frame in 2..5 {
            assert!(!animation.advance(1.0, transition, frame, 0.1));
        }
        let value = animation.value();
        assert!(value > 0.5 && value < 1.0);
        // The first step back is a small one.
        animation.advance(0.0, transition, 5, 0.01);
        assert!((animation.value() - value).abs() < 0.05);
        // More than once in a frame makes no difference.
        let value = animation.value();
        animation.advance(0.0, transition, 5, 0.5);
        assert_eq!(animation.value(), value);
        assert!(animation.advance(0.0, transition, 6, 2.0));
        assert_eq!(animation.value(), 0.0);
    }

    #[test]
    fn transparent_colors_do_not_show() {
        let red = Color::rgb(1.0, 0.0, 0.0);
        let half = mix(Color::TRANSPARENT, red, 0.5);
        assert_eq!(half, red.with_alpha(0.5));
        assert_eq!(mix(red, Color::WHITE, 0.0), red);
        assert_eq!(mix(red, Color::WHITE, 1.0), Color::WHITE);
        assert_eq!(
            mix(Color::TRANSPARENT, Color::TRANSPARENT, 0.3),
            Color::TRANSPARENT
        );
    }
}
