//! Values that change over time instead of at once. New in ur-gui.
//!
//! Widgets keep nothing between frames, so what is moving is remembered here, by ID. While
//! something moves, frames are requested; see `docs/performance.md`.

use crate::Ui;
use crate::id::{Id, Storage};

#[derive(Clone, Copy, Debug)]
struct Animation {
    from: f32,
    to: f32,
    /// From 0 to 1.
    progress: f32,
    last_frame: u64,
}

impl Animation {
    fn value(&self) -> f32 {
        // Fast at first, then settling down.
        let rest = 1.0 - self.progress;
        let eased = 1.0 - rest * rest * rest;
        self.from + (self.to - self.from) * eased
    }
}

#[derive(Debug, Default)]
pub(crate) struct Animations {
    entries: Storage<Animation>,
}

impl Animations {
    /// Forgets what was not asked for in the last frame.
    pub fn begin_frame(&mut self, frame: u64) {
        self.entries
            .retain(|_, animation| animation.last_frame + 1 >= frame);
    }
}

impl Ui {
    /// Follows `target` smoothly: when it changes, the result gets there within `duration`
    /// seconds. The first time, and after a frame in which it was not asked for, the result is
    /// `target` itself.
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// # fn sidebar(ui: &mut Ui, open: bool) {
    /// let id = ui.id("sidebar");
    /// let width = ui.animate(id, if open { 200.0 } else { 0.0 }, 0.15);
    /// # }
    /// ```
    pub fn animate(&mut self, id: Id, target: f32, duration: f32) -> f32 {
        let frame = self.frame_count;
        let animation = self
            .animations
            .entries
            .get_or_insert_with(id, || Animation {
                from: target,
                to: target,
                progress: 1.0,
                last_frame: frame,
            });
        if animation.to != target {
            *animation = Animation {
                from: animation.value(),
                to: target,
                progress: 0.0,
                last_frame: animation.last_frame,
            };
        }
        // Once per frame, however often it is asked for.
        if animation.progress < 1.0 && animation.last_frame != frame {
            animation.progress = if duration > 0.0 {
                (animation.progress + self.animation_time / duration).min(1.0)
            } else {
                1.0
            };
        }
        animation.last_frame = frame;
        if animation.progress < 1.0 {
            self.repaint.now();
            animation.value()
        } else {
            animation.to
        }
    }

    /// [`animate`](Self::animate) between 0 for `false` and 1 for `true`.
    pub fn animate_bool(&mut self, id: Id, on: bool, duration: f32) -> f32 {
        self.animate(id, if on { 1.0 } else { 0.0 }, duration)
    }
}
