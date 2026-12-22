//! Ported from `imgui.cpp`, "SCROLLING" and `UpdateMouseWheel`. Smooth scrolling is new.

use super::{WindowFlags, WindowIdx, WindowState};
use crate::Ui;
use crate::item::LastItem;
use crate::math::{PixelGrid, Rect, Vec2, vec2};

/// The mouse wheel keeps scrolling the same window for this long, even if another one gets
/// under the mouse by that, unless the mouse moves.
const WHEEL_LOCK: f32 = 0.70;
/// How fast the content glides: in this time it covers 63 % of the way, in three times as long
/// 95 %.
const GLIDE_TIME: f32 = 0.035;
/// Lines of text that a notch of the mouse wheel scrolls.
const LINES_PER_NOTCH: Vec2 = vec2(2.0, 5.0);

/// Where to put what is scrolled to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScrollAlign {
    /// Only move as far as necessary.
    Edge,
    Center,
}

/// A position to scroll to.
#[derive(Clone, Copy, Debug)]
pub(super) struct ScrollTarget {
    pos: f32,
    /// Where in the window the position should be: 0 is the top, 1 the bottom.
    ratio: f32,
    /// Go all the way to the end if it is no further than this.
    snap: f32,
}

/// Where the content is on its way to. Stays around after it has arrived, since it knows the
/// position more precisely than `WindowState::scroll`, which is always a whole pixel: slow
/// movements on a touchpad would otherwise get lost.
#[derive(Clone, Copy, Debug)]
pub(super) struct Glide {
    to: f32,
    at: f32,
}

#[derive(Debug, Default)]
pub(super) struct Wheeling {
    window: Option<WindowIdx>,
    mouse_pos: Vec2,
    release_in: f32,
    /// How much the wheel has been moved in each direction recently, to find out which one is
    /// meant.
    average: Vec2,
    /// The frame in which something was scrolled last.
    pub scrolled_frame: u64,
}

impl WindowState {
    /// Applies what was asked for in the last frame, and the glide. Returns whether the
    /// content is still moving.
    ///
    /// Ported from `CalcNextScrollFromScrollTargetAndClamp`.
    pub(super) fn update_scroll(&mut self, seconds: f32, grid: PixelGrid) -> bool {
        let mut is_moving = false;
        for axis in 0..2 {
            let get = |v: Vec2| if axis == 0 { v.x } else { v.y };
            let max = get(self.scroll_max);
            let mut scroll = get(self.scroll);
            if let Some(target) = self.scroll_target[axis].take() {
                self.glide[axis] = None;
                scroll = self.resolve_scroll_target(axis, target);
            }
            // While it is collapsed the size says nothing about where the content ends.
            let is_measured = !self.collapsed && !self.skip_items;
            let max = if is_measured { max } else { f32::INFINITY };
            if let Some(glide) = &mut self.glide[axis] {
                glide.to = glide.to.clamp(0.0, max);
                let before = glide.at;
                glide.at += (glide.to - glide.at) * (1.0 - (-seconds / GLIDE_TIME).exp());
                // Millions of pixels down, a step may be too small to make a difference.
                let is_stuck = seconds > 0.0 && glide.at == before;
                if is_stuck || (glide.to - glide.at).abs() < 0.5 * grid.pixel() {
                    glide.at = glide.to;
                    scroll = glide.to;
                } else {
                    scroll = glide.at;
                    is_moving = true;
                }
            }
            let scroll = grid.round1(scroll.clamp(0.0, max));
            match axis {
                0 => self.scroll.x = scroll,
                _ => self.scroll.y = scroll,
            }
        }
        is_moving
    }

    fn resolve_scroll_target(&self, axis: usize, target: ScrollTarget) -> f32 {
        let get = |v: Vec2| if axis == 0 { v.x } else { v.y };
        let visible = get(self.full_size - self.decoration_size() - self.frozen_size);
        let end = get(self.scroll_max) + visible;
        let mut pos = target.pos;
        if target.snap > 0.0 {
            if pos <= target.snap {
                pos *= target.ratio;
            } else if pos >= end - target.snap {
                pos += (end - pos) * target.ratio;
            }
        }
        pos - target.ratio * visible
    }

    /// Whether what was asked for in this frame will make a difference in the next one. An
    /// application may ask for the same position over and over.
    pub(super) fn is_about_to_scroll(&self, grid: PixelGrid) -> bool {
        [0, 1].into_iter().any(|axis| {
            let get = |v: Vec2| if axis == 0 { v.x } else { v.y };
            self.scroll_target[axis].is_some_and(|target| {
                let scroll = self.resolve_scroll_target(axis, target);
                grid.round1(scroll.clamp(0.0, get(self.scroll_max))) != get(self.scroll)
            })
        })
    }

    /// How far it will be scrolled in the next frame.
    pub(crate) fn next_scroll(&self) -> Vec2 {
        let next = |axis: usize, now: f32, max: f32| match self.scroll_target[axis] {
            Some(target) => self.resolve_scroll_target(axis, target).clamp(0.0, max),
            None => now,
        };
        vec2(
            next(0, self.scroll.x, self.scroll_max.x),
            next(1, self.scroll.y, self.scroll_max.y),
        )
    }

    pub(crate) fn set_scroll(&mut self, axis: usize, pos: f32) {
        self.scroll_target[axis] = Some(ScrollTarget {
            pos,
            ratio: 0.0,
            snap: 0.0,
        });
    }

    /// Scrolls so that a position in the coordinates of the viewport is at `ratio`.
    pub(crate) fn set_scroll_from_pos(&mut self, axis: usize, pos: f32, ratio: f32, snap: f32) {
        let start = self.inner_rect.min + self.frozen_size - self.scroll;
        let start = if axis == 0 { start.x } else { start.y };
        self.scroll_target[axis] = Some(ScrollTarget {
            pos: pos - start,
            ratio,
            snap,
        });
    }

    /// Stops the content where it is.
    pub(super) fn stop_glide(&mut self, axis: usize) {
        self.glide[axis] = None;
    }
}

impl Ui {
    /// How far the current window is scrolled.
    pub fn scroll(&self) -> Vec2 {
        self.windows[self.current_window()].scroll
    }

    /// How far the current window can be scrolled.
    pub fn max_scroll(&self) -> Vec2 {
        self.windows[self.current_window()].scroll_max
    }

    /// Scrolls the current window horizontally, from the next frame on.
    pub fn set_scroll_x(&mut self, x: f32) {
        let current = self.current_window();
        self.windows[current].set_scroll(0, x);
    }

    /// Scrolls the current window vertically, from the next frame on.
    pub fn set_scroll_y(&mut self, y: f32) {
        let current = self.current_window();
        self.windows[current].set_scroll(1, y);
    }

    /// Scrolls horizontally to where the last item is. `ratio` says where it should end up: 0
    /// is the left edge of the window, 0.5 the center, 1 the right edge.
    pub fn scroll_here_x(&mut self, ratio: f32) {
        let current = self.current_window();
        let LastItem { rect, .. } = self.items.last;
        let window = &mut self.windows[current];
        let spacing = window.padding.x.max(self.style.item_spacing.x);
        let (left, right) = (rect.min.x - spacing, rect.max.x + spacing);
        let snap = (window.padding.x - spacing).max(0.0);
        window.set_scroll_from_pos(0, left + (right - left) * ratio, ratio, snap);
    }

    /// Scrolls vertically to the line of the last item. `ratio` says where it should end up: 0
    /// is the top of the window, 0.5 the center, 1 the bottom.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, lines: &[String], has_new_line: bool) {
    /// ui.child("log").show(|ui| {
    ///     lines.iter().for_each(|line| ui.text(line));
    ///     if has_new_line {
    ///         ui.scroll_here_y(1.0);
    ///     }
    /// });
    /// # }
    /// ```
    pub fn scroll_here_y(&mut self, ratio: f32) {
        let current = self.current_window();
        let window = &mut self.windows[current];
        let spacing = window.padding.y.max(self.style.item_spacing.y);
        let layout = &window.layout;
        let top = layout.previous_cursor.y - spacing;
        let bottom = layout.previous_cursor.y + layout.previous_line_height + spacing;
        let snap = (window.padding.y - spacing).max(0.0);
        window.set_scroll_from_pos(1, top + (bottom - top) * ratio, ratio, snap);
    }

    /// Scrolls as little as possible to make all of a rectangle visible, in the current window
    /// and its parents.
    ///
    /// Ported from `ScrollToRectEx`.
    pub fn scroll_to_rect(&mut self, rect: Rect) {
        self.scroll_window_to_rect(self.current_window(), rect, ScrollAlign::Edge);
    }

    pub(crate) fn scroll_window_to_rect(&mut self, idx: WindowIdx, rect: Rect, align: ScrollAlign) {
        let spacing = self.style.item_spacing;
        let grid = self.grid;
        let mut rect = rect;
        let mut align = align;
        let mut next = Some(idx);
        while let Some(idx) = next {
            let window = &mut self.windows[idx];
            let mut view = window.inner_rect.expand(Vec2::splat(grid.pixel()));
            view.min = (view.min + window.frozen_size).min(view.max);
            let before = window.scroll;
            let mut after = before;
            let fits = |size: f32, space: f32, view: f32| size + space * 2.0 <= view;
            if window.has_scrollbar[0] {
                let start = view.min.x - before.x;
                let is_visible = rect.min.x >= view.min.x && rect.max.x <= view.max.x;
                let is_wide = !fits(rect.width(), spacing.x, view.width());
                if !is_visible && (rect.min.x < view.min.x || is_wide) {
                    after.x = rect.min.x - spacing.x - start;
                } else if rect.max.x > view.max.x {
                    after.x = rect.max.x + spacing.x - start - view.width();
                }
            }
            let start = view.min.y - before.y;
            let is_visible = rect.min.y >= view.min.y && rect.max.y <= view.max.y;
            let is_high = !fits(rect.height(), spacing.y, view.height());
            if align == ScrollAlign::Center && !is_high {
                after.y = grid.round1(rect.center().y - start - view.height() * 0.5);
            } else if !is_visible && (rect.min.y < view.min.y || is_high) {
                after.y = rect.min.y - spacing.y - start;
            } else if rect.max.y > view.max.y {
                after.y = rect.max.y + spacing.y - start - view.height();
            }
            let after = after.min(window.scroll_max).max(Vec2::ZERO);
            if after.x != before.x {
                window.set_scroll(0, after.x);
            }
            if after.y != before.y {
                window.set_scroll(1, after.y);
            }
            rect = rect.translate(before - after);
            align = ScrollAlign::Edge;
            next = window.parent.filter(|_| window.is_child);
        }
    }

    /// Ported from `UpdateMouseWheel`.
    pub(crate) fn update_mouse_wheel(&mut self) {
        let wheeling = &mut self.windows.wheeling;
        if wheeling.window.is_some() {
            wheeling.release_in -= self.delta_time;
            let threshold = self.config.drag_threshold;
            let has_moved = self
                .input
                .mouse_pos()
                .is_some_and(|pos| (pos - wheeling.mouse_pos).length() > threshold);
            if has_moved || wheeling.release_in <= 0.0 {
                wheeling.window = None;
                wheeling.average = Vec2::ZERO;
            }
        }

        let (mut lines, mut pixels) = (self.input.wheel(), self.input.smooth_wheel());
        if lines == Vec2::ZERO && pixels == Vec2::ZERO {
            return;
        }
        let modifiers = self.input.modifiers();
        // With Ctrl it is meant to zoom.
        if modifiers.contains(crate::input::Modifiers::COMMAND) {
            return;
        }
        // Shift turns the usual wheel into a horizontal one. macOS does so by itself.
        if modifiers.contains(crate::input::Modifiers::SHIFT) && !cfg!(target_os = "macos") {
            lines = vec2(lines.x + lines.y, 0.0);
            pixels = vec2(pixels.x + pixels.y, 0.0);
        }

        let wheeling = &mut self.windows.wheeling;
        let amount = vec2(lines.x.abs(), lines.y.abs())
            + vec2(pixels.x.abs(), pixels.y.abs()) / self.font.line_height;
        wheeling.average = wheeling.average.lerp(amount, 0.3);
        let prefers_x = wheeling.average.x > wheeling.average.y;

        let target = match wheeling.window {
            Some(window) => Some(window),
            None => self.find_wheeling_window(if prefers_x { 0 } else { 1 }),
        };
        let Some(idx) = target else {
            return;
        };
        let window = &self.windows[idx];
        let blocked = WindowFlags::NO_SCROLL_WITH_MOUSE | WindowFlags::NO_MOUSE_INPUTS;
        if window.collapsed || window.flags.intersects(blocked) {
            return;
        }
        // Fingers never move exactly straight. Only one direction is meant.
        let can_scroll = [
            amount.x > 0.0 && window.scroll_max.x > 0.0,
            amount.y > 0.0 && window.scroll_max.y > 0.0,
        ];
        let axis = match can_scroll {
            [true, true] => usize::from(!prefers_x),
            [true, false] => 0,
            [false, true] => 1,
            [false, false] => return,
        };
        let pick = |v: Vec2| if axis == 0 { v.x } else { v.y };
        let (lines, pixels, amount) = (pick(lines), pick(pixels), pick(amount));

        let page = pick(window.inner_rect.size());
        let step = (pick(LINES_PER_NOTCH) * window.line_height).min(page * 0.67);
        let step = self.grid.floor1(step);
        let mouse_pos = self.input.mouse_pos().unwrap_or_default();
        let window = &mut self.windows[idx];
        let (scroll, max) = (pick(window.scroll), pick(window.scroll_max));
        let mut glide = window.glide[axis].unwrap_or(Glide {
            to: scroll,
            at: scroll,
        });
        glide.to = (glide.to - lines * step).clamp(0.0, max);
        if pixels != 0.0 {
            // Exactly as far as the fingers, right away.
            glide.at = (glide.at - pixels).clamp(0.0, max);
            glide.to = glide.at;
        }
        if !self.config.smooth_scrolling {
            glide.at = glide.to;
        }
        window.glide[axis] = Some(glide);
        window.scroll_target[axis] = None;

        let wheeling = &mut self.windows.wheeling;
        if wheeling.window.is_none() {
            wheeling.window = Some(idx);
            wheeling.mouse_pos = mouse_pos;
            wheeling.release_in = 0.0;
        }
        wheeling.release_in = (wheeling.release_in + amount * WHEEL_LOCK).min(WHEEL_LOCK);
        wheeling.scrolled_frame = self.frame_count;
    }

    /// The innermost window under the mouse that can be scrolled along the axis.
    fn find_wheeling_window(&self, axis: usize) -> Option<WindowIdx> {
        let mut idx = self.windows.hovered?;
        loop {
            let window = &self.windows[idx];
            let max = window.scroll_max;
            let can_scroll = if axis == 0 { max.x } else { max.y } > 0.0;
            let is_blocked = window.flags.contains(WindowFlags::NO_SCROLL_WITH_MOUSE)
                && !window.flags.contains(WindowFlags::NO_MOUSE_INPUTS);
            match window.parent {
                Some(parent) if window.is_child && (!can_scroll || is_blocked) => idx = parent,
                _ => return Some(idx),
            }
        }
    }

    /// Whether the mouse wheel has scrolled the window or one of its parents in this frame.
    pub(super) fn is_wheeling_around(&self, idx: WindowIdx) -> bool {
        let wheeling = &self.windows.wheeling;
        wheeling.scrolled_frame == self.frame_count
            && wheeling
                .window
                .is_some_and(|window| self.windows.is_child_of(idx, window))
    }
}
