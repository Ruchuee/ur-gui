//! Ported from `CalcWindow*` in `imgui.cpp`.

use super::{ChildFlags, Role, WindowFlags, WindowIdx, WindowRequest, WindowState};
use crate::Ui;
use crate::math::{PixelGrid, Vec2, vec2};

/// Below this windows get hard to find, for whoever wonders where their empty one is.
const HARD_MIN_SIZE: f32 = 4.0;

impl WindowState {
    /// The size of the content, and what it would like to be, going by the last items added.
    pub(super) fn content_sizes(&self, grid: PixelGrid) -> (Vec2, Vec2) {
        let was_skipped = self.collapsed && !self.is_auto_fitting()
            || self.hidden && self.hidden_frames_measure == 0 && self.hidden_frames_skip > 0;
        if was_skipped {
            return (self.content_size, self.ideal_content_size);
        }
        let layout = &self.layout;
        let explicit = self.explicit_content_size;
        let resolve = |measured: Vec2| {
            let measured = grid.floor(measured);
            vec2(
                if explicit.x == 0.0 {
                    measured.x
                } else {
                    explicit.x
                },
                if explicit.y == 0.0 {
                    measured.y
                } else {
                    explicit.y
                },
            )
        };
        (
            resolve(layout.cursor_max - layout.cursor_start),
            resolve(layout.cursor_max.max(layout.ideal_max) - layout.cursor_start),
        )
    }

    /// What title bar and scrollbars take away from the content.
    pub(super) fn decoration_size(&self) -> Vec2 {
        vec2(0.0, self.title_bar_height + self.menu_bar_height) + self.scrollbar_sizes
    }
}

impl Ui {
    fn window_min_size(&self, idx: WindowIdx) -> Vec2 {
        let window = &self.windows[idx];
        let style = &self.style;
        let min = if window.is_child {
            let pick = |flag, min| {
                if window.child_flags.contains(flag) {
                    min
                } else {
                    HARD_MIN_SIZE
                }
            };
            vec2(
                pick(ChildFlags::RESIZE_X, style.window_min_size.x),
                pick(ChildFlags::RESIZE_Y, style.window_min_size.y),
            )
        } else if window.auto_resizes() {
            Vec2::splat(HARD_MIN_SIZE)
        } else {
            style.window_min_size
        };
        // Rounded corners need some room.
        let bars = window.title_bar_height + window.menu_bar_height;
        if window.dock.is_active {
            // The size of the node counts, however small that is.
            return vec2(1.0, bars.max(1.0));
        }
        let min_height = bars + (style.window_rounding - 1.0).max(0.0);
        vec2(min.x, min.y.max(min_height))
    }

    pub(super) fn constrain_window_size(
        &self,
        idx: WindowIdx,
        size: Vec2,
        request: &WindowRequest<'_>,
    ) -> Vec2 {
        let mut size = size;
        if let Some(limits) = request.limits {
            size = size.min(limits.max).max(limits.min);
        }
        if let Some(constrain) = request.constrain {
            size = constrain(size);
        }
        self.grid.round(size).max(self.window_min_size(idx))
    }

    /// The size that a window which fits its content will have, going by what is in it now.
    ///
    /// Ported from `CalcWindowNextAutoFitSize`.
    pub(crate) fn next_auto_fit_size(&self, idx: WindowIdx, request: &WindowRequest<'_>) -> Vec2 {
        let (_, content) = self.windows[idx].content_sizes(self.grid);
        let size = self.auto_fit_window_size(idx, content, [true, true], request);
        self.constrain_window_size(idx, size, request)
    }

    /// The size that shows all of the content, for the axes in `axes`.
    pub(super) fn auto_fit_window_size(
        &self,
        idx: WindowIdx,
        content: Vec2,
        axes: [bool; 2],
        request: &WindowRequest<'_>,
    ) -> Vec2 {
        let window = &self.windows[idx];
        let bars = window.title_bar_height + window.menu_bar_height;
        let around = window.padding * 2.0 + vec2(0.0, bars);
        let desired = vec2(
            if axes[0] {
                content.x + around.x
            } else {
                window.size.x
            },
            if axes[1] {
                content.y + around.y
            } else {
                window.size.y
            },
        );
        let max = if window.is_child {
            Vec2::splat(f32::INFINITY)
        } else {
            self.available_for_window(idx) - self.style.display_safe_area_padding * 2.0
        };
        if window.role == Role::Tooltip {
            return desired.min(max);
        }
        let min = self.window_min_size(idx).min(max);
        let mut size = desired.min(max).max(min);

        // If something will have to be scrolled, make space for the scrollbar.
        let constrained = self.constrain_window_size(idx, size, request);
        let needed = vec2(
            if axes[0] {
                content.x
            } else {
                window.content_size.x
            },
            if axes[1] {
                content.y
            } else {
                window.content_size.y
            },
        ) + around;
        let flags = window.flags;
        let allowed = !flags.contains(WindowFlags::NO_SCROLLBAR);
        let horizontal = flags.contains(WindowFlags::ALWAYS_HORIZONTAL_SCROLLBAR)
            || allowed
                && flags.contains(WindowFlags::HORIZONTAL_SCROLLBAR)
                && self.grid.exceeds(needed.x, constrained.x);
        let vertical = flags.contains(WindowFlags::ALWAYS_VERTICAL_SCROLLBAR)
            || allowed && self.grid.exceeds(needed.y, constrained.y);
        if horizontal {
            size.y += self.style.scrollbar_size;
        }
        if vertical {
            size.x += self.style.scrollbar_size;
        }
        size
    }

    /// Keeps a part of the window visible that the user can move it by.
    pub(super) fn clamp_window_pos(&mut self, idx: WindowIdx) {
        let visible = self.window_visibility_rect(idx);
        let by_title_bar = self.moves_by_title_bar(idx);
        let frame_height = self.frame_height();
        let window = &mut self.windows[idx];
        let height = if by_title_bar && window.dock.is_host {
            // The tabs take the place of it.
            frame_height
        } else if by_title_bar {
            window.title_bar_height
        } else {
            window.size.y
        };
        let grip = vec2(window.size.x, height);
        window.pos = window.pos.min(visible.max).max(visible.min - grip);
    }

    /// Whether only the title bar moves the window.
    pub(super) fn moves_by_title_bar(&self, idx: WindowIdx) -> bool {
        let window = &self.windows[idx];
        let has_title = window.has_title_bar() || window.dock.is_active || window.dock.is_host;
        !self.config.move_windows_from_anywhere && has_title
    }

    /// A window has to reach into this.
    pub(super) fn window_visibility_rect(&self, idx: WindowIdx) -> crate::math::Rect {
        let style = &self.style;
        let margin = style
            .display_window_padding
            .max(style.display_safe_area_padding);
        self.window_limits(idx).expand(-margin)
    }
}
