//! Background, border, title bar, scrollbars and resize grips.
//!
//! Ported from `RenderWindowDecorations` and `RenderWindowTitleBarContents` in `imgui.cpp`, and
//! `Scrollbar` in `imgui_widgets.cpp`.

use super::resize::{CORNERS, Grips};
use super::{Role, WindowFlags, WindowIdx, WindowRequest};
use crate::Ui;
use crate::draw::{Corners, Painter, ShapeKind, below_border};
use crate::input::{Modifiers, MouseButton};
use crate::item::ItemFlags;
use crate::math::{Color, Dir, Rect, Vec2, vec2};
use crate::nav::NavLayer;
use crate::style::Col;
use crate::widgets::ButtonFlags;

/// How the scrollbar is being used since the mouse button was pressed on it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ScrollbarDrag {
    /// Not 0: a page at a time in this direction.
    page_direction: i32,
    /// From the center of the grab to the mouse, relative to the length of the scrollbar.
    offset: f32,
}

impl Ui {
    fn painter_of(&mut self, idx: WindowIdx) -> Painter<'_> {
        Painter::new(&mut self.windows[idx].draw_list, &mut self.shared)
    }

    /// Whether the title bar shows that the window is in use: it has the focus, or something in
    /// it, or a popup that was opened from there.
    fn is_window_highlighted(&self, idx: WindowIdx) -> bool {
        let shown = self.nav.windowing.target.or(self.windows.focused);
        shown.is_some_and(|shown| {
            let own = self.windows.title_root(idx);
            own == self.windows.title_root(shown)
        })
    }

    pub(super) fn draw_window_decorations(
        &mut self,
        idx: WindowIdx,
        gets_focus: bool,
        grips: &Grips,
        request: &WindowRequest<'_>,
    ) {
        // Drawing them as part of the parent saves a draw call. If child windows overlap that
        // would be the wrong order.
        let mut list = idx;
        if self.windows[idx].is_child
            && let Some(parent) = self.windows[idx].parent
        {
            let siblings = &self.windows[parent].layout.children;
            let overlaps = siblings.last().is_some_and(|&previous| {
                self.windows[previous]
                    .rect()
                    .overlaps(self.windows[idx].rect())
            });
            if !overlaps && !self.windows[parent].draw_list.is_empty() {
                list = parent;
            }
        }

        let window = &self.windows[idx];
        let (flags, rounding, border) = (window.flags, window.rounding, window.border_size);
        let role = window.role;
        let docked_in = window.parent.filter(|_| window.dock.is_active);
        if window.dock.is_active && !window.dock.is_tab_visible {
            return;
        }
        let menu_bar = window.menu_bar_rect();
        let rect = window.rect();
        let title_bar = window.title_bar_rect();
        let is_child = window.is_child;
        let is_highlighted = gets_focus || self.is_window_highlighted(idx);
        let border_color = self.color(Col::Border);
        // Outside of the application's window, there is nothing that could shine through.
        let is_outside = !is_child && self.windows[window.dock_root].owns_viewport;
        let opaque = |color: Color| {
            let alpha = if is_outside { 1.0 } else { color.a };
            Color { a: alpha, ..color }
        };

        if !is_child
            && !is_outside
            && docked_in.is_none()
            && !flags.contains(WindowFlags::NO_BACKGROUND)
        {
            let mut shadow = if matches!(role, Role::Window | Role::Modal) {
                self.style.window_shadow
            } else {
                self.style.popup_shadow
            };
            shadow.color = self.with_opacity(shadow.color);
            let mut p = self.painter_of(list);
            // Most of the screen would be behind a window that fills it.
            if !rect.contains_rect(p.clip_rect()) {
                p.rect(rect).rounding(rounding).shadow(shadow);
            }
        }

        if self.windows[idx].collapsed {
            let color = opaque(self.color(if is_highlighted {
                Col::TitleBgActive
            } else {
                Col::TitleBgCollapsed
            }));
            let mut p = self.painter_of(list);
            p.rect(title_bar).rounding(rounding).fill(color);
            if border > 0.0 {
                p.rect(title_bar)
                    .rounding(rounding)
                    .stroke(border_color, border);
            }
            return;
        }

        if !flags.contains(WindowFlags::NO_BACKGROUND) {
            let mut color = self.color(if is_child {
                Col::ChildBg
            } else if matches!(role, Role::Window | Role::Modal) {
                Col::WindowBg
            } else {
                Col::PopupBg
            });
            if let Some(alpha) = request.background_alpha {
                color.a = alpha * self.style.alpha;
            }
            if self.is_accepted_payload(idx) {
                // One can see where it will go.
                color.a *= 0.5;
            }
            let color = opaque(color);
            let below = Rect::new([rect.min.x, title_bar.max.y], rect.max);
            let corners = if window_has_title(flags) {
                Corners::BOTTOM
            } else {
                Corners::ALL
            };
            if let Some(host) = docked_in {
                self.note_docked_background(idx, color);
                self.fill_docked_background(host, below, color);
            } else if !self.windows[idx].dock.is_host {
                self.painter_of(list)
                    .rect(below)
                    .rounding(rounding)
                    .corners(corners)
                    .fill(color);
            }
        } else if docked_in.is_some() {
            self.note_docked_background(idx, crate::math::Color::TRANSPARENT);
        }
        if window_has_title(flags) && docked_in.is_none() {
            let color = opaque(self.color(if is_highlighted {
                Col::TitleBgActive
            } else {
                Col::TitleBg
            }));
            self.painter_of(list)
                .rect(title_bar)
                .rounding(rounding)
                .corners(Corners::TOP)
                .fill(color);
        }

        if menu_bar.height() > 0.0 {
            let menu_bar = menu_bar.intersect(rect);
            let (color, line) = (self.color(Col::MenuBarBg), self.style.frame_border_size);
            let corners = if window_has_title(flags) {
                Corners::empty()
            } else {
                Corners::TOP
            };
            let mut p = self.painter_of(list);
            p.rect(menu_bar)
                .rounding(rounding)
                .corners(corners)
                .fill(color);
            if line > 0.0 && menu_bar.max.y < rect.max.y {
                p.line_h(menu_bar.min.x, menu_bar.max.x, menu_bar.max.y - line)
                    .stroke(border_color, line);
            }
        }

        if docked_in.is_some() {
            self.show_unhide_triangle(idx);
        }
        for axis in 0..2 {
            if self.windows[idx].has_scrollbar[axis] {
                self.scrollbar(idx, axis, list);
            }
        }
        if docked_in.is_some() {
            return;
        }

        // After the input, so that they are in their new place.
        let line_height = self.font.line_height;
        let size = self
            .grid
            .floor1((line_height * 1.1).max(rounding + 1.0 + line_height * 0.2));
        for (i, (corner, color)) in CORNERS.iter().zip(grips.0).enumerate() {
            let Some(color) = color else {
                continue;
            };
            let rect = self.windows[idx].rect();
            let pos = rect.min + rect.size() * corner.at;
            let (inset, radius) = below_border(rounding, border);
            let ends = [vec2(size, inset), vec2(inset, size)];
            // Clockwise around the window.
            let ends = if corner.at.x == 1.0 {
                ends
            } else {
                [ends[1], ends[0]]
            };
            let mut p = self.painter_of(list);
            let sizes = [size, border, rounding];
            p.repeated(ShapeKind::ResizeGrip(i as u8), sizes, pos, color, |p| {
                let mut path = p.path();
                for end in ends {
                    path.line_to(pos + corner.inward * end);
                }
                path.arc_to_fast(
                    pos + corner.inward * (radius + inset),
                    radius,
                    corner.arc.0,
                    corner.arc.1,
                );
                path.fill(color);
            });
        }

        if self.windows[idx].dock.is_host {
            // After the tabs, which would cover it.
            return;
        }
        self.draw_window_border(idx, list);
        let frame_border = self.style.frame_border_size;
        if frame_border > 0.0 && window_has_title(flags) {
            let bar = self.windows[idx].title_bar_rect();
            self.painter_of(list)
                .line_h(
                    bar.min.x + border,
                    bar.max.x - border,
                    bar.max.y - frame_border,
                )
                .stroke(border_color, frame_border);
        }
        self.draw_resize_border(idx);
    }

    fn draw_window_border(&mut self, idx: WindowIdx, list: WindowIdx) {
        let window = &self.windows[idx];
        let (rect, rounding, border) = (window.rect(), window.rounding, window.border_size);
        if border > 0.0 && !window.flags.contains(WindowFlags::NO_BACKGROUND) {
            let color = self.color(Col::Border);
            self.painter_of(list)
                .rect(rect)
                .rounding(rounding)
                .stroke(color, border);
        }
    }

    /// The border of the window around dock nodes, once everything else in it has been drawn.
    pub(crate) fn draw_dock_host_border(&mut self, host: WindowIdx) {
        self.draw_window_border(host, host);
        self.draw_resize_border(host);
    }

    /// Lets the user scroll, and draws the scrollbar.
    fn scrollbar(&mut self, idx: WindowIdx, axis: usize, list: WindowIdx) {
        let pick = |v: Vec2| if axis == 0 { v.x } else { v.y };
        let window = &self.windows[idx];
        let id = window.id.child(["#SCROLLX", "#SCROLLY"][axis]);
        let (outer, inner, border) = (window.rect(), window.inner_rect, window.border_size);
        let sizes = window.scrollbar_sizes;
        let rect = if axis == 0 {
            Rect::new(
                [
                    inner.min.x + border,
                    (outer.max.y - border - sizes.y).max(outer.min.y + border),
                ],
                [inner.max.x - border, outer.max.y - border],
            )
        } else {
            let has_bar = window.has_title_bar() || window.menu_bar_height > 0.0;
            let top = if has_bar { 0.0 } else { border };
            Rect::new(
                [
                    (outer.max.x - border - sizes.x).max(outer.min.x),
                    inner.min.y + top,
                ],
                [outer.max.x - border, inner.max.y - border],
            )
        };
        let (width, height) = (rect.width(), rect.height());
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        // In a very small window, fade out to leave the space to the resize grip.
        let alpha = if axis == 1 && height < width {
            (height / (width * 2.0)).clamp(0.0, 1.0)
        } else {
            1.0
        };

        let padding = self
            .style
            .scrollbar_padding
            .min(self.grid.floor1(width.min(height) * 0.5));
        let track = rect.expand(Vec2::splat(-padding));
        let length = pick(track.size());
        if length < self.grid.pixel() {
            return;
        }

        // The grab is as long, in relation to the track, as what can be seen is to all of it.
        // It never gets too small to be hit.
        let window = &self.windows[idx];
        let visible = pick(inner.size());
        let content = pick(window.content_size + window.padding * 2.0);
        let max = pick(window.scroll_max);
        let all = content.max(visible).max(1.0);
        let shortest = self.style.grab_min_size.min(length);
        let grab = self
            .grid
            .floor1((length * visible / all).clamp(shortest, length));
        let grab_ratio = grab / length;

        // At the edge of the screen, the mouse can be thrown against it.
        let mut target = rect;
        let viewport = self.viewport_rect();
        let root = self.windows[window.root].rect();
        if axis == 1 && root.max.x == viewport.max.x && rect.max.x + border >= root.max.x {
            target.max.x = root.max.x;
        }
        if axis == 0 && root.max.y == viewport.max.y && rect.max.y + border >= root.max.y {
            target.max.y = root.max.y;
        }

        self.item_add_no_nav(target, id);
        let button = self.button_behavior(target, id, ButtonFlags::KEEP_FOCUSED_ITEM);
        let mut scroll = pick(self.windows[idx].scroll);
        let grab_start = |scroll: f32| (scroll / max.max(1.0)).clamp(0.0, 1.0) * (1.0 - grab_ratio);
        if button.held
            && alpha >= 1.0
            && grab_ratio < 1.0
            && let Some(mouse) = self.input.mouse_pos()
        {
            let at = ((pick(mouse) - pick(track.min)) / length).clamp(0.0, 1.0);
            let start = grab_start(scroll);
            let direction = i32::from(at > start + grab_ratio) - i32::from(at < start);
            if self.items.active_just_activated {
                let shift = self.input.modifiers().contains(Modifiers::SHIFT);
                let by_page = self.config.scrollbar_scrolls_by_page != shift;
                self.windows.scrollbar = ScrollbarDrag {
                    page_direction: if by_page { direction } else { 0 },
                    // A click next to the grab puts it there. Otherwise it stays where it is
                    // in relation to the mouse.
                    offset: if direction == 0 {
                        at - start - grab_ratio * 0.5
                    } else {
                        0.0
                    },
                };
            }
            let drag = self.windows.scrollbar;
            if drag.page_direction == 0 {
                let start = at - drag.offset - grab_ratio * 0.5;
                scroll = (start / (1.0 - grab_ratio)).clamp(0.0, 1.0) * max;
            } else if self.is_mouse_clicked_or_repeated(MouseButton::Left)
                && direction == drag.page_direction
            {
                scroll = (scroll + drag.page_direction as f32 * visible).clamp(0.0, max);
            }
            scroll = self.grid.round1(scroll);
            let window = &mut self.windows[idx];
            window.stop_glide(axis);
            match axis {
                0 => window.scroll.x = scroll,
                _ => window.scroll.y = scroll,
            }
        }

        let background = self.color(Col::ScrollbarBg);
        let level = if button.held {
            2
        } else {
            u8::from(button.hovered)
        };
        let colors = [
            Col::ScrollbarGrab,
            Col::ScrollbarGrabHovered,
            Col::ScrollbarGrabActive,
        ];
        let colors = colors.map(|col| self.color(col));
        let color = self.level_color(id, level, colors).multiply_alpha(alpha);
        let corners = Corners::shared_with(rect, outer, border);
        let (inset, rounding) = below_border(self.windows[idx].rounding, border);
        let below = border - inset;
        let below_at = |corner| if corners.contains(corner) { below } else { 0.0 };
        let background_rect = if axis == 0 {
            Rect::new(
                [rect.min.x - below_at(Corners::BOTTOM_LEFT), rect.min.y],
                [
                    rect.max.x + below_at(Corners::BOTTOM_RIGHT),
                    rect.max.y + below,
                ],
            )
        } else {
            Rect::new(
                [rect.min.x, rect.min.y - below_at(Corners::TOP_RIGHT)],
                [
                    rect.max.x + below,
                    rect.max.y + below_at(Corners::BOTTOM_RIGHT),
                ],
            )
        };
        let start = self.grid.round1(grab_start(scroll) * length);
        let grab_rect = if axis == 0 {
            Rect::from_min_size([track.min.x + start, track.min.y], [grab, track.height()])
        } else {
            Rect::from_min_size([track.min.x, track.min.y + start], [track.width(), grab])
        };
        let grab_rounding = self.style.scrollbar_rounding;
        let mut p = self.painter_of(list);
        p.rect(background_rect)
            .rounding(rounding)
            .corners(corners)
            .fill(background);
        p.rect(grab_rect).rounding(grab_rounding).fill(color);
    }

    /// The title and the buttons next to it.
    pub(super) fn draw_title_bar(&mut self, idx: WindowIdx, name: &str, open: Option<&mut bool>) {
        let window = &self.windows[idx];
        let flags = window.flags;
        let bar = window.title_bar_rect();
        let bar = Rect::new(
            bar.min + vec2(window.border_size, 0.0),
            bar.max - vec2(window.border_size, 0.0),
        );
        let id = window.id;
        let style = &self.style;
        let (padding, inner_spacing) = (style.frame_padding, style.item_inner_spacing.x);
        let button_size = self.font.line_height;
        let collapse_side = style
            .window_menu_button_position
            .filter(|_| !flags.contains(WindowFlags::NO_COLLAPSE));

        // From the outside in.
        let mut left = bar.min.x + padding.x;
        let mut right = bar.max.x - padding.x;
        let top = bar.min.y + padding.y;
        let step = button_size + inner_spacing;
        let close_pos = open.is_some().then(|| {
            right -= step;
            vec2(right + inner_spacing, top)
        });
        let collapse_pos = collapse_side.map(|side| {
            if side == Dir::Right {
                right -= step;
                vec2(right + inner_spacing, top)
            } else {
                left += step;
                vec2(left - step, top)
            }
        });

        // What is in the title bar can be used even if the content is not to react.
        let item_flags = self.items.flags;
        self.items.flags = ItemFlags::NO_NAV_DEFAULT_FOCUS;
        let layer = std::mem::replace(&mut self.windows[idx].layout.nav_layer, NavLayer::Menu);
        if let Some(pos) = collapse_pos
            && self.collapse_button(idx, id.part("#COLLAPSE"), pos, None)
        {
            // Not before the next frame, since most of this one is done.
            self.windows[idx].wants_collapse_toggle = true;
        }
        if let Some(pos) = close_pos {
            self.items.flags = ItemFlags::NO_NAV_DEFAULT_FOCUS | ItemFlags::NO_FOCUS;
            if self.close_button(id.part("#CLOSE"), pos)
                && let Some(open) = open
            {
                *open = false;
            }
        }
        self.items.flags = item_flags;
        self.windows[idx].layout.nav_layer = layer;

        if collapse_side.is_some_and(|side| side != Dir::Right) {
            left += inner_spacing;
        }
        if close_pos.is_some() || collapse_side == Some(Dir::Right) {
            right -= inner_spacing;
        }
        let area = Rect::new([left, bar.min.y], [right, bar.max.y]);
        match self.style.window_title_weight {
            Some(weight) => {
                self.with_font_weight(weight, |ui| ui.draw_title(name, flags, bar, area))
            }
            None => self.draw_title(name, flags, bar, area),
        }
    }

    /// The title itself, in the space that the buttons leave of the title bar.
    fn draw_title(&mut self, name: &str, flags: WindowFlags, bar: Rect, area: Rect) {
        let (mut left, mut right) = (area.min.x, area.max.x);
        let align = self.style.window_title_align;
        let button_size = self.font.line_height;
        let title = crate::id::visible_label(name);
        let marker_size = if flags.contains(WindowFlags::UNSAVED_DOCUMENT) {
            button_size * 0.8
        } else {
            0.0
        };
        let text_size = self.text_size(title);
        // A centered title should be in the center of the window, and not only of what the
        // buttons leave.
        if align.x > 0.0 && align.x < 1.0 {
            let centered = 1.0 - (align.x - 0.5).abs() * 2.0;
            let free = right - left - text_size.x - marker_size;
            let (pad_left, pad_right) = (left - bar.min.x, bar.max.x - right);
            let pad = pad_left
                .max(pad_right)
                .min(bar.width() - pad_left - pad_right - text_size.x - marker_size)
                * centered;
            if free > 0.0 {
                left = bar.min.x + pad_left.max(pad);
                right = bar.max.x - pad_right.max(pad);
            }
        }
        let area = Rect::new([left, bar.min.y], [right - marker_size, bar.max.y]);
        let free = (area.size() - text_size).max(Vec2::ZERO);
        let pos = self.grid.round(area.min + free * align);
        let shown = self.draw_text_ellipsis(pos, area.max.x, title, text_size);
        if marker_size > 0.0 {
            let color = self.color(Col::UnsavedMarker);
            let center = vec2(pos.x + shown + marker_size * 0.5, bar.center().y);
            self.draw_list().bullet(center, button_size, color);
        }
    }
}

fn window_has_title(flags: WindowFlags) -> bool {
    !flags.contains(WindowFlags::NO_TITLE_BAR)
}
