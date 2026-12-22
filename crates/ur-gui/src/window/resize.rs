//! Ported from `UpdateWindowManualResize` in `imgui.cpp`.

use super::{ChildFlags, WindowFlags, WindowIdx, WindowRequest};
use crate::Ui;
use crate::context::MouseCursor;
use crate::draw::inner_rounding;
use crate::input::MouseButton;
use crate::math::{Color, Dir, Rect, Vec2, vec2};
use crate::style::Col;
use crate::widgets::ButtonFlags;

/// An edge is only highlighted once the mouse has been over it for this long, to keep things
/// calm when it passes by.
const FEEDBACK_DELAY: f32 = 0.04;

/// A corner to resize by.
pub(super) struct Corner {
    /// Where it is in the window: 0 is left or up, 1 right or down.
    pub at: Vec2,
    /// Towards the inside.
    pub inward: Vec2,
    /// The part of a circle that rounds it, see `Path::arc_to_fast`.
    pub arc: (i32, i32),
}

pub(super) const CORNERS: [Corner; 2] = [
    Corner {
        at: vec2(1.0, 1.0),
        inward: vec2(-1.0, -1.0),
        arc: (0, 3),
    },
    Corner {
        at: vec2(0.0, 1.0),
        inward: vec2(1.0, -1.0),
        arc: (3, 6),
    },
];

/// The colors of the resize grips, for each of [`CORNERS`].
#[derive(Debug, Default)]
pub(super) struct Grips(pub [Option<Color>; 2]);

#[derive(Debug, Default)]
pub(super) struct Resizing {
    /// Where the edge that is being dragged should be in the next frame.
    expected: Rect,
    /// The edge is moved by as much as the mouse, not to where it is.
    is_relative: bool,
}

/// A strip around an edge.
fn border_rect(rect: Rect, side: Dir, inset: f32, thickness: f32) -> Rect {
    let (min, max, t) = (rect.min, rect.max, thickness);
    match side {
        Dir::Left => Rect::new([min.x - t, min.y + inset], [min.x + t, max.y - inset]),
        Dir::Right => Rect::new([max.x - t, min.y + inset], [max.x + t, max.y - inset]),
        Dir::Up => Rect::new([min.x + inset, min.y - t], [max.x - inset, min.y + t]),
        Dir::Down => Rect::new([min.x + inset, max.y - t], [max.x - inset, max.y + t]),
    }
}

impl Ui {
    /// How far around a window its edges can be grabbed.
    pub(crate) fn border_hover_padding(&self) -> f32 {
        let style = &self.style;
        style
            .window_border_hover_padding
            .max(style.touch_extra_padding.x)
            .max(style.touch_extra_padding.y)
    }

    /// Lets the user drag the corners and edges.
    pub(super) fn update_window_resize(
        &mut self,
        idx: WindowIdx,
        use_current_size: &mut [bool; 2],
        request: &WindowRequest<'_>,
    ) -> Grips {
        let mut grips = Grips::default();
        let window = &mut self.windows[idx];
        window.border_hovered = None;
        window.border_held = None;
        let (is_child, child_flags) = (window.is_child, window.child_flags);
        let can_resize = child_flags.intersects(ChildFlags::RESIZE_X | ChildFlags::RESIZE_Y);
        if window.flags.contains(WindowFlags::NO_RESIZE)
            || window.is_auto_fitting()
            || window.auto_resizes() && !can_resize
            || window.collapsed
            || !window.was_active
        {
            return grips;
        }
        if let Some(parent) = window.parent
            && self.windows[parent].skip_items
        {
            return grips;
        }

        let from_edges = self.config.resize_windows_from_edges;
        let corner_count = if is_child {
            usize::from(child_flags.contains(ChildFlags::RESIZE_X | ChildFlags::RESIZE_Y))
        } else if from_edges {
            2
        } else {
            1
        };
        let line_height = self.font.line_height;
        let grip_size =
            (line_height * 1.35).max(self.windows[idx].rounding + 1.0 + line_height * 0.2);
        let inner = if corner_count > 0 {
            self.grid.floor1(grip_size * 0.75)
        } else {
            0.0
        };
        let outer = self.border_hover_padding();

        // That is six items for each window, of which all but one are far away from the mouse.
        let area = self.windows[idx].rect().expand(Vec2::splat(outer));
        let is_reached = self.input.mouse_is_in(area, self.style.touch_extra_padding);
        if !is_reached && self.items.active_window != Some(idx) {
            if corner_count > 0 && !is_child {
                grips.0[0] = Some(self.color(Col::ResizeGrip));
            }
            return grips;
        }

        // Edges that are moved out of sight could not be moved back.
        let mut limits = self.window_visibility_rect(idx);
        if self.moves_by_title_bar(idx) {
            limits.min.y -= self.windows[idx].title_bar_height;
        }
        self.windows[idx].clip_rect = self.viewport_rect();
        let id = self.windows[idx].id.part("#RESIZE");
        let flags = ButtonFlags::FLATTEN_CHILDREN | ButtonFlags::KEEP_FOCUSED_ITEM;

        let mut target: Option<(Vec2, Vec2)> = None;
        for (n, corner) in CORNERS.iter().enumerate().take(corner_count) {
            let window = self.windows[idx].rect();
            let pos = window.min + window.size() * corner.at;
            let rect = Rect::bounding(&[pos - corner.inward * outer, pos + corner.inward * inner]);
            let id = id.key(n);
            self.item_add_no_nav(rect, id);
            let button = self.button_behavior(rect, id, flags);
            if button.hovered || button.held {
                self.cursor = [MouseCursor::ResizeNwse, MouseCursor::ResizeNesw][n];
            }
            if button.held && self.input.is_mouse_double_clicked(MouseButton::Left) {
                target = Some((window.min, self.fitting_size(idx, [true, true], request)));
                *use_current_size = [true, true];
                self.clear_active_id();
            } else if button.held
                && let Some(mouse) = self.input.mouse_pos()
            {
                // By the position of the mouse and not by its movement, so that the corner
                // stays with it when the size has reached a limit.
                let grabbed_at = rect.min + self.items.active_click_offset;
                let mouse = mouse - grabbed_at + self.grabbed_corner(idx, corner.at);
                let min = vec2(
                    if corner.at.x == 1.0 {
                        limits.min.x
                    } else {
                        f32::NEG_INFINITY
                    },
                    limits.min.y,
                );
                let max = vec2(
                    if corner.at.x == 0.0 {
                        limits.max.x
                    } else {
                        f32::INFINITY
                    },
                    f32::INFINITY,
                );
                target = Some(self.resize_to(idx, mouse.max(min).min(max), corner.at, request));
            }
            if n == 0 && !is_child || button.hovered || button.held {
                grips.0[n] = Some(self.color(if button.held {
                    Col::ResizeGripActive
                } else if button.hovered {
                    Col::ResizeGripHovered
                } else {
                    Col::ResizeGrip
                }));
            }
        }

        for (n, side) in [Dir::Left, Dir::Right, Dir::Up, Dir::Down]
            .into_iter()
            .enumerate()
        {
            let enabled = match side {
                Dir::Right if is_child => child_flags.contains(ChildFlags::RESIZE_X),
                Dir::Down if is_child => child_flags.contains(ChildFlags::RESIZE_Y),
                _ => !is_child && from_edges,
            };
            if !enabled {
                continue;
            }
            let window = self.windows[idx].rect();
            let rect = border_rect(window, side, inner, outer);
            let id = id.key(n + CORNERS.len());
            self.item_add_no_nav(rect, id);
            let mut button = self.button_behavior(rect, id, flags);
            if button.hovered && !button.held && self.items.hovered_time <= FEEDBACK_DELAY {
                button.hovered = false;
                self.repaint.after(FEEDBACK_DELAY - self.items.hovered_time);
            }
            let axis = match side {
                Dir::Left | Dir::Right => 0,
                Dir::Up | Dir::Down => 1,
            };
            if button.hovered || button.held {
                self.cursor = [MouseCursor::ResizeHorizontal, MouseCursor::ResizeVertical][axis];
            }
            if button.held && self.input.is_mouse_double_clicked(MouseButton::Left) {
                if matches!(side, Dir::Right | Dir::Down) {
                    let fit = self.fitting_size(idx, [axis == 0, axis == 1], request);
                    target = Some((window.min, fit));
                    use_current_size[axis] = true;
                    // It is about to be somewhere else.
                    button.hovered = false;
                    button.held = false;
                }
                self.clear_active_id();
            } else if button.held
                && let Some(mouse) = self.input.mouse_pos()
            {
                // The far side of the window stays where it is.
                let at = match side {
                    Dir::Left | Dir::Up => vec2(0.0, 0.0),
                    Dir::Right => vec2(1.0, 0.0),
                    Dir::Down => vec2(0.0, 1.0),
                };
                let mut to = mouse - self.items.active_click_offset + Vec2::splat(outer);
                if axis == 0 {
                    to.y = window.min.y;
                } else {
                    to.x = window.min.x;
                }

                // Resizing a child window may scroll its parent, which moves the edge away from
                // the mouse, which resizes it further. In that case only movements count.
                let just_scrolled = self.is_wheeling_around(idx);
                let resizing = &mut self.windows.resizing;
                if self.items.active_just_activated || just_scrolled {
                    resizing.expected = rect;
                    resizing.is_relative = false;
                }
                resizing.is_relative |= is_child && resizing.expected != rect;
                let mut ignore = false;
                if resizing.is_relative {
                    let edge = window.min + window.size() * at;
                    let moved = self.input.mouse_delta();
                    let (delta, by_movement, by_position) = if axis == 0 {
                        (moved.x, edge.x + moved.x, to.x)
                    } else {
                        (moved.y, edge.y + moved.y, to.y)
                    };
                    // Not before the mouse has come back to where the edge is.
                    ignore = delta == 0.0 || (delta > 0.0) == (by_movement > by_position);
                    if axis == 0 {
                        to.x = by_movement;
                    } else {
                        to.y = by_movement;
                    }
                }
                match side {
                    Dir::Left => to.x = to.x.min(limits.max.x),
                    Dir::Right => to.x = to.x.max(limits.min.x),
                    Dir::Up => to.y = to.y.max(limits.min.y).min(limits.max.y),
                    Dir::Down => to.y = to.y.max(limits.min.y),
                }
                if !ignore {
                    target = Some(self.resize_to(idx, to, at, request));
                }
            }
            let window = &mut self.windows[idx];
            if button.hovered {
                window.border_hovered = Some(side);
            }
            if button.held {
                window.border_held = Some(side);
            }
        }

        if let Some((pos, size)) = target {
            let (pos, size) = (self.grid.round(pos), self.grid.round(size));
            let window = &mut self.windows[idx];
            if window.pos != pos || window.full_size != size {
                // The content moves along, so that its size stays right.
                if !is_child {
                    self.set_window_pos(idx, pos);
                }
                let window = &mut self.windows[idx];
                window.full_size = size;
                window.size = size;
                self.mark_window_changed(idx);
            }
        }
        if let Some(side) = self.windows[idx].border_held {
            let rect = border_rect(self.windows[idx].rect(), side, inner, outer);
            self.windows.resizing.expected = rect;
        }
        grips
    }

    /// The size that fits the content, for the axes in `axes`.
    fn fitting_size(&self, idx: WindowIdx, axes: [bool; 2], request: &WindowRequest<'_>) -> Vec2 {
        let content = self.windows[idx].ideal_content_size;
        let size = self.auto_fit_window_size(idx, content, axes, request);
        self.constrain_window_size(idx, size, request)
    }

    fn grabbed_corner(&self, idx: WindowIdx, at: Vec2) -> Vec2 {
        let window = self.windows[idx].rect();
        window.min + window.size() * at
    }

    /// Position and size of the window when its corner `at` is moved to a position. The opposite
    /// one stays.
    ///
    /// Ported from `CalcResizePosSizeFromAnyCorner`.
    fn resize_to(
        &self,
        idx: WindowIdx,
        target: Vec2,
        at: Vec2,
        request: &WindowRequest<'_>,
    ) -> (Vec2, Vec2) {
        let mut target = target;
        let window = &self.windows[idx];
        if let Some(parent) = window.parent {
            // What cannot be scrolled to in the parent could not be made smaller again.
            let parent = &self.windows[parent];
            let margin = parent.padding.max(Vec2::splat(parent.border_size));
            let limits = parent.inner_rect.expand(-margin);
            let scrolls = !parent.flags.contains(WindowFlags::NO_SCROLLBAR);
            let scrolls_x = scrolls
                && parent.flags.intersects(
                    WindowFlags::HORIZONTAL_SCROLLBAR | WindowFlags::ALWAYS_HORIZONTAL_SCROLLBAR,
                );
            if !scrolls_x {
                target.x = target.x.min(limits.max.x).max(limits.min.x);
            }
            if !scrolls {
                target.y = target.y.min(limits.max.y).max(limits.min.y);
            }
        }
        let rect = window.rect();
        let min = target + (rect.min - target) * at;
        let max = rect.max + (target - rect.max) * at;
        let wanted = max - min;
        let size = self.constrain_window_size(idx, wanted, request);
        let shift = (size - wanted) * (Vec2::ONE - at);
        (min - shift, size)
    }

    /// Highlights an edge that can be dragged, or is.
    pub(super) fn draw_resize_border(&mut self, idx: WindowIdx) {
        let window = &self.windows[idx];
        let held = window.border_held;
        let Some(side) = held.or(window.border_hovered) else {
            return;
        };
        let color = self.color(if held.is_some() {
            Col::SeparatorActive
        } else {
            Col::SeparatorHovered
        });
        let thickness = self.grid.length(2.0).max(window.border_size);
        self.draw_window_edge(idx, side, color, thickness);
    }

    /// One edge of the window's border, including half of the corners next to it.
    pub(super) fn draw_window_edge(
        &mut self,
        idx: WindowIdx,
        side: Dir,
        color: Color,
        thickness: f32,
    ) {
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
        let window = &mut self.windows[idx];
        // The middle of the stroke, which stays inside.
        let radius = inner_rounding(window.rounding, thickness * 0.5);
        let rect = window.rect().expand(Vec2::splat(-thickness * 0.5));
        let inner = rect.expand(Vec2::splat(-radius));
        // In the direction of the outline, which is clockwise.
        let (from, to, angle) = match side {
            Dir::Left => (inner.bottom_left(), inner.min, PI),
            Dir::Right => (inner.top_right(), inner.max, 0.0),
            Dir::Up => (inner.min, inner.top_right(), PI + FRAC_PI_2),
            Dir::Down => (inner.max, inner.bottom_left(), FRAC_PI_2),
        };
        let mut p = crate::draw::Painter::new(&mut window.draw_list, &mut self.shared);
        let mut path = p.path();
        if radius > 0.0 {
            path.arc_to(from, radius, angle - FRAC_PI_4, angle);
            path.arc_to(to, radius, angle, angle + FRAC_PI_4);
        } else {
            path.line_to(from).line_to(to);
        }
        path.stroke(color, thickness);
    }
}
