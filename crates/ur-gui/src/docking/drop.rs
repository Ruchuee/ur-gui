//! Dragging a window over another one, and where it would go.
//!
//! Ported from `imgui.cpp`: `DockNodePreviewDock*`, `DockNodeCalcDropRectsAndTestMousePos` and
//! `BeginDockableDragDrop*`.

use super::requests::DockRequest;
use super::{Axis, DockFlags, tab_bar_id};
use crate::Ui;
use crate::dragdrop::Drop;
use crate::draw::Corners;
use crate::id::Id;
use crate::input::{Modifiers, MouseButton};
use crate::math::{Dir, Rect, Vec2, vec2};
use crate::style::Col;
use crate::viewport::ViewportId;
use crate::window::{Role, WindowFlags, WindowIdx};

/// The window that is being dragged: one by itself, or the one around a floating node.
pub(crate) struct DraggedWindow(WindowIdx);

/// The time for which the mouse has to rest while a window is moved, before the hint appears that
/// Shift is needed.
const HINT_DELAY: f32 = 1.0;

/// Where a window can be dropped on another one. `None` is the center.
const PLACES: [Option<Dir>; 5] = [
    None,
    Some(Dir::Left),
    Some(Dir::Right),
    Some(Dir::Up),
    Some(Dir::Down),
];

/// What would happen if the window was dropped now.
#[derive(Clone, Copy, Debug, Default)]
struct DropPreview {
    /// Where the window would be.
    rect: Rect,
    has_menu_button: bool,
    has_close_button: bool,
    is_allowed: bool,
    is_center_allowed: bool,
    split: Option<Dir>,
    ratio: f32,
    /// The mouse is over one of the boxes.
    is_over_box: bool,
    /// The boxes to drop it on, for each of [`PLACES`].
    boxes: [Option<Rect>; 5],
}

impl Ui {
    /// Lets the current window, which is being moved, be dropped somewhere.
    ///
    /// Ported from `BeginDockableDragDropSource`.
    pub(crate) fn drag_window_to_dock(&mut self, window: WindowIdx) {
        let root = self.windows[window].dock_root;
        let state = &self.windows[root];
        if state.flags.contains(WindowFlags::NO_DOCKING) || state.role != Role::Window {
            return;
        }
        let holds_shift = self.input.modifiers().contains(Modifiers::SHIFT);
        if self.config.docking_with_shift != holds_shift {
            if self.config.docking_with_shift {
                self.hint_at_shift();
            }
            return;
        }
        // When windows can be moved by any place in them, only the title bar docks them.
        let title = Rect::from_min_size([0.0, 0.0], [state.full_size.x, self.frame_height()]);
        let grabbed = self.items.active_click_offset;
        if self.config.docking_with_shift || title.expand([1.0, 1.0]).contains(grabbed) {
            let id = self.windows[window].move_id;
            if self.drag_value(id, MouseButton::Left, DraggedWindow(root)) {
                self.store_dock_colors(root);
            }
        }
    }

    fn hint_at_shift(&mut self) {
        let rested = self.input.stationary_time();
        if rested < HINT_DELAY {
            self.repaint.after(HINT_DELAY - rested);
            return;
        }
        let messages = std::mem::take(&mut self.config.messages);
        self.tooltip(|ui| ui.text(&messages.dock_hold_shift));
        self.config.messages = messages;
    }

    /// Whether the window that is being dragged can be docked in this one.
    pub(super) fn is_window_droppable(&self, target: WindowIdx) -> bool {
        self.drag_payload::<DraggedWindow>()
            .is_some_and(|payload| self.is_drop_allowed(target, payload.0))
    }

    /// Whether this is the window that is being dragged, and something wants it.
    pub(crate) fn is_accepted_payload(&self, window: WindowIdx) -> bool {
        self.config.docking_transparent_window
            && self.drag_drop.is_accepted()
            && self
                .drag_payload::<DraggedWindow>()
                .is_some_and(|payload| payload.0 == self.windows[window].dock_root)
    }

    /// Ported from `DockNodeIsDropAllowedOne`.
    fn is_single_drop_allowed(&self, target: WindowIdx, payload: WindowIdx) -> bool {
        let (host, window) = (&self.windows[target], &self.windows[payload]);
        let node = host.dock.hosts.map(|id| &self.dock[id]);
        // A dock space has to come before the windows in it.
        if node.is_some_and(|node| node.is_space) && window.begin_order < host.begin_order {
            return false;
        }
        let class = node.map_or(host.dock.class, |node| node.class);
        if !class.goes_with(window.dock.class) {
            return false;
        }
        // A window that was opened by a popup would go away along with that.
        !self.popups.open.iter().any(|popup| {
            popup
                .window
                .is_some_and(|popup| self.windows.is_within(payload, popup))
        })
    }

    /// Ported from `DockNodeIsDropAllowed`.
    fn is_drop_allowed(&self, target: WindowIdx, payload: WindowIdx) -> bool {
        match self.windows[payload].dock.hosts {
            None => self.is_single_drop_allowed(target, payload),
            Some(node) => {
                let node = &self.dock[node];
                node.is_split()
                    || node
                        .windows
                        .iter()
                        .any(|&window| self.is_single_drop_allowed(target, window))
            }
        }
    }

    /// Lets windows be dropped on a window that begins, unless it is a part of another one.
    pub(crate) fn drop_on_window_to_dock(&mut self, window: WindowIdx) {
        let state = &self.windows[window];
        let moving = self.windows.moving.map(|idx| self.windows[idx].dock_root);
        if self.drag_drop.is_active()
            && state.role == Role::Window
            && !state.is_child
            && !state.dock.is_host
            && state.dock_root == window
            && !state.flags.contains(WindowFlags::NO_DOCKING)
            && moving != Some(window)
        {
            self.show_dock_target(window);
        }
    }

    /// Shows where a window can be dropped on the current one, and docks it there.
    ///
    /// Ported from `BeginDockableDragDropTarget`.
    pub(super) fn show_dock_target(&mut self, window: WindowIdx) {
        if !self.is_window_droppable(window) {
            return;
        }
        let Some(&DraggedWindow(payload)) = self.drag_payload::<DraggedWindow>() else {
            return;
        };
        let state = &self.windows[window];
        let (rect, id) = (state.rect(), state.id);
        let drop = self.offer_drop::<DraggedWindow>(rect, id.child("#DOCK"));
        let Some(mouse) = self.input.mouse_pos() else {
            return;
        };
        if drop == Drop::No {
            return;
        }

        let node = match self.windows[window].dock.hosts {
            Some(hosted) => {
                let Some(node) = self.dock.visible_at(hosted, mouse) else {
                    return;
                };
                // Of a dock space with windows of which none is shown, no part can be seen.
                let is_space = node == hosted && self.dock[node].is_space;
                let center = self.dock[node].center;
                Some(match center {
                    _ if !is_space => node,
                    Some(center) if !self.dock[node].is_split() => center,
                    _ => self.dock.first_leaf(node),
                })
            }
            None => self.windows[window].dock.node,
        };
        let bar = node
            .filter(|&node| self.dock[node].shows_tab_bar())
            .and_then(|node| self.tab_bars.get(tab_bar_id(node)))
            .map(|bar| bar.place());
        let title = Rect::from_min_size(rect.min, [rect.width(), self.frame_height()]);
        let is_over_title = self.is_mouse_in(bar.unwrap_or(title));

        // At the edge of a tree, a window can also be put next to all of it. Over a line between
        // two nodes, that is all there is.
        let is_leaf = node.is_none_or(|node| !self.dock[node].is_split());
        let mut inner = if is_leaf {
            self.preview_drop(window, node, payload, mouse, is_over_title, false)
        } else {
            DropPreview::default()
        };
        let has_outer = node.is_some_and(|node| {
            let state = &self.dock[node];
            !state.is_root() || state.is_center || state.is_split()
        });
        let root = node.map(|node| self.dock.root(node));
        let outer = if has_outer {
            self.preview_drop(window, root, payload, mouse, is_over_title, true)
        } else {
            DropPreview::default()
        };
        let (chosen, to) = if outer.is_over_box {
            inner.is_allowed = false;
            (outer, root)
        } else {
            (inner, node)
        };
        // The window that is dragged may have a viewport of its own in front.
        let below = self.viewports.current;
        let above = self.windows[payload].viewport.filter(|id| *id != below);
        let above = above.filter(|_| !self.config.docking_transparent_window);
        for viewport in [Some(below), above].into_iter().flatten() {
            self.draw_drop_preview(viewport, window, node, payload, &inner);
            self.draw_drop_preview(viewport, window, node, payload, &outer);
        }

        if drop == Drop::Now {
            // Only once, even if the mouse is over another target now.
            self.drag_drop.finish();
        }
        if chosen.is_allowed && drop == Drop::Now {
            self.queue_dock_request(DockRequest::Dock {
                window,
                node: to,
                payload,
                split: chosen.split.map(|dir| (dir, chosen.ratio)),
            });
        }
    }

    /// Ported from `DockNodePreviewDockSetup`.
    fn preview_drop(
        &self,
        window: WindowIdx,
        node: Option<Id>,
        payload: WindowIdx,
        mouse: Vec2,
        is_over_title: bool,
        is_outer: bool,
    ) -> DropPreview {
        let (target, source) = (&self.windows[window], &self.windows[payload]);
        let to = node.map(|id| &self.dock[id]);
        let from = source.dock.hosts.map(|id| &self.dock[id]);
        let to_flags = to.map_or(target.dock.class.dock_flags, |node| node.flags());
        let from_flags = from.map_or(source.dock.class.dock_flags, |node| node.flags());
        let is_empty = to.is_some_and(|node| node.is_empty());
        // Its nodes cannot be put into a place that has windows already.
        let is_visibly_split =
            from.is_some_and(|node| node.is_split() && node.only_with_windows.is_none());
        let is_center = to.is_some_and(|node| node.is_center);

        let is_center_allowed = !is_outer
            && self.config.docking_tabs
            && !to_flags.contains(DockFlags::NO_DOCKING_OVER)
            && !(is_center && to_flags.contains(DockFlags::NO_DOCKING_OVER_CENTER))
            && (is_empty || !is_visibly_split)
            && (is_empty || !from_flags.contains(DockFlags::NO_DOCKING_OVER_OTHERS))
            && !(is_empty && from_flags.contains(DockFlags::NO_DOCKING_OVER_EMPTY));
        // For a dock space that is not split, the outer boxes do the same as the inner ones.
        let is_whole = is_center && to.is_some_and(|node| node.is_root());
        let are_sides_allowed = self.config.docking_splits
            && !to_flags.contains(DockFlags::NO_SPLIT)
            && (is_outer || !is_whole)
            && !from_flags.contains(DockFlags::NO_SPLITTING_OTHERS);

        // Parts of a tree that is not shown have no place yet.
        let placed = node.map(|id| {
            let is_visible = self.dock[id].is_visible;
            let shown = if is_visible { id } else { self.dock.root(id) };
            self.dock[shown].rect()
        });
        let mut preview = DropPreview {
            rect: placed.unwrap_or(target.rect()),
            has_close_button: to.map_or(target.has_close_button, |node| node.has_close_button)
                || source.has_close_button,
            has_menu_button: to.is_some() || !target.flags.contains(WindowFlags::NO_COLLAPSE),
            is_center_allowed,
            ..DropPreview::default()
        };
        if !target.collapsed {
            for (place, shown) in PLACES.into_iter().zip(&mut preview.boxes) {
                let is_place_allowed = match place {
                    None => is_center_allowed,
                    Some(_) => are_sides_allowed,
                };
                if is_place_allowed {
                    let rect = self.drop_box(preview.rect, place, is_outer);
                    *shown = Some(rect);
                    // In a small window, the boxes reach up to the tabs.
                    if is_center_allowed && is_over_title {
                        continue;
                    }
                    if self.is_over_drop_box(preview.rect, place, rect, is_outer, mouse) {
                        preview.split = place;
                        preview.is_over_box = true;
                    }
                }
            }
        }
        preview.is_allowed = (preview.split.is_some() || is_center_allowed)
            && (is_over_title || self.config.docking_with_shift || preview.is_over_box);
        if let Some(dir) = preview.split {
            let axis = Axis::of_side(dir);
            let whole = preview.rect;
            let part = self.split_rect(whole, dir, source.full_size);
            let share = axis.of(part.size()) / axis.of(whole.size()).max(1.0);
            let share = share.clamp(0.0, 1.0);
            preview.rect = part;
            preview.ratio = match dir {
                Dir::Left | Dir::Up => share,
                Dir::Right | Dir::Down => 1.0 - share,
            };
        }
        preview
    }

    /// The part of `rect` that a window gets next to what is there. That is as much as it has now,
    /// but no more than half.
    ///
    /// Ported from `DockNodeCalcSplitRects`.
    fn split_rect(&self, rect: Rect, dir: Dir, wanted: Vec2) -> Rect {
        let axis = Axis::of_side(dir);
        let available = (axis.of(rect.size()) - self.style.docking_separator_size).max(0.0);
        let half = self.grid.floor1(available * 0.5);
        let wanted = axis.of(wanted);
        let length = if wanted > 0.0 { wanted.min(half) } else { half };
        let mut part = rect;
        match dir {
            Dir::Left | Dir::Up => {
                *axis.of_mut(&mut part.max) = axis.of(rect.min) + length;
            }
            Dir::Right | Dir::Down => {
                *axis.of_mut(&mut part.min) = axis.of(rect.max) - length;
            }
        }
        part
    }

    /// Half the size of the box in the center.
    fn drop_box_radius(&self, rect: Rect) -> f32 {
        let size = self.font.line_height;
        let smaller = rect.width().min(rect.height());
        (size * 1.5).min((smaller / 8.0).max(size * 0.5))
    }

    /// Ported from `DockNodeCalcDropRectsAndTestMousePos`.
    fn drop_box(&self, rect: Rect, place: Option<Dir>, is_outer: bool) -> Rect {
        let radius = self.drop_box_radius(rect);
        let floor = |v: f32| self.grid.floor1(v);
        // Across is towards the side that the box stands for.
        let (along, across, distance) = if is_outer {
            let across = floor(radius * 0.8);
            let distance = rect.size() * 0.5 - Vec2::splat(across);
            (floor(radius * 1.5), across, self.grid.floor(distance))
        } else {
            let along = floor(radius);
            let distance = Vec2::splat(floor(along * 2.4));
            (along, floor(radius * 0.9), distance)
        };
        let center = self.grid.floor(rect.center());
        let (offset, half) = match place {
            None => (Vec2::ZERO, vec2(along, along)),
            Some(Dir::Left) => (vec2(-distance.x, 0.0), vec2(across, along)),
            Some(Dir::Right) => (vec2(distance.x, 0.0), vec2(across, along)),
            Some(Dir::Up) => (vec2(0.0, -distance.y), vec2(along, across)),
            Some(Dir::Down) => (vec2(0.0, distance.y), vec2(along, across)),
        };
        let at = center + offset;
        Rect::new(at - half, at + half)
    }

    fn is_over_drop_box(
        &self,
        rect: Rect,
        place: Option<Dir>,
        shown: Rect,
        is_outer: bool,
        mouse: Vec2,
    ) -> bool {
        if is_outer {
            return shown.contains(mouse);
        }
        // The five in the middle react to directions, so that nothing flickers when the mouse goes
        // from one to the other.
        let radius = self.grid.floor1(self.drop_box_radius(rect));
        let offset = mouse - self.grid.floor(rect.center());
        let distance = offset.length();
        if distance < radius * 1.4 {
            place.is_none()
        } else if distance < radius * 2.6 {
            place == Some(main_direction(offset))
        } else {
            let margin = self.grid.floor1(radius * 0.3);
            shown.expand(Vec2::splat(margin)).contains(mouse)
        }
    }

    /// Ported from `DockNodePreviewDockRender`.
    fn draw_drop_preview(
        &mut self,
        viewport: ViewportId,
        window: WindowIdx,
        node: Option<Id>,
        payload: WindowIdx,
        preview: &DropPreview,
    ) {
        // The window that is dragged is in between, unless it is transparent.
        let strength = if self.config.docking_transparent_window {
            0.2
        } else {
            0.0
        };
        let color = self.style.colors[Col::DockingPreview];
        let shade = |alpha: f32| self.with_opacity(color.multiply_alpha(alpha + strength));
        let (area, idle, active) = (shade(0.4), shade(0.7), shade(1.0));
        let line = self.style.colors[Col::NavWindowingHighlight].multiply_alpha(0.6 + strength);
        let line = self.with_opacity(line);

        let payload_node = self.windows[payload].dock.hosts;
        let shows_tabs = payload_node.is_none_or(|node| !self.dock[node].windows.is_empty())
            && preview.split.is_none()
            && preview.is_center_allowed;
        if preview.is_allowed {
            let mut rect = preview.rect;
            if shows_tabs {
                rect.min.y = (rect.min.y + self.frame_height()).min(rect.max.y);
            }
            let (outer, rounding) = (self.windows[window].rect(), self.windows[window].rounding);
            let separator = self.style.docking_separator_size;
            let corners = Corners::shared_with(rect, outer, separator);
            self.foreground_of(viewport)
                .rect(rect)
                .rounding(rounding)
                .corners(corners)
                .fill(area);
            if shows_tabs {
                self.draw_future_tabs(viewport, window, node, payload, preview);
            }
        }

        let rounding = self.grid.length(3.0).max(self.style.frame_rounding);
        let (inset, thickness) = (self.grid.length(2.0), self.grid.length(1.0));
        for (place, rect) in PLACES.into_iter().zip(preview.boxes) {
            let Some(rect) = rect else {
                continue;
            };
            let is_chosen = preview.is_over_box && preview.split == place;
            let inner = rect.expand(Vec2::splat(-inset));
            let center = self.grid.floor(inner.center());
            let mut p = self.foreground_of(viewport);
            p.rect(rect)
                .rounding(rounding)
                .fill(if is_chosen { active } else { idle });
            p.rect(inner).rounding(rounding).stroke(line, thickness);
            match place {
                Some(Dir::Left | Dir::Right) => p
                    .line_v(center.x, inner.min.y, inner.max.y)
                    .stroke(line, thickness),
                Some(Dir::Up | Dir::Down) => p
                    .line_h(inner.min.x, inner.max.x, center.y)
                    .stroke(line, thickness),
                None => {}
            }
        }
    }

    /// The tabs of the window that is dragged, next to those that are there.
    fn draw_future_tabs(
        &mut self,
        viewport: ViewportId,
        window: WindowIdx,
        node: Option<Id>,
        payload: WindowIdx,
        preview: &DropPreview,
    ) {
        let layout = self.dock_tab_bar_layout(
            preview.rect,
            preview.has_menu_button,
            preview.has_close_button,
        );
        let gap = self.style.item_inner_spacing.x;
        let bar = layout.tabs;
        let mut x = bar.min.x;
        let width = match node {
            Some(node) => {
                let state = &self.dock[node];
                let tabs = self.tab_bars.get(tab_bar_id(node));
                match (tabs, state.windows.first()) {
                    (Some(tabs), _) if state.shows_tab_bar() => Some(tabs.all_width()),
                    (_, Some(&first)) => Some(self.docked_tab_width(first)),
                    _ => None,
                }
            }
            None => Some(self.docked_tab_width(window)),
        };
        if let Some(width) = width.filter(|width| *width > 0.0) {
            x += width + gap;
        }

        let from = self.windows[payload].dock.hosts;
        let count = from.map_or(1, |node| self.dock[node].windows.len());
        for i in 0..count {
            let dragged = from.map_or(payload, |node| self.dock[node].windows[i]);
            if !self.is_single_drop_allowed(window, dragged) {
                continue;
            }
            let width = self.docked_tab_width(dragged);
            let rect = Rect::from_min_size([x, bar.min.y], [width, bar.height()]);
            x += width + gap;
            let colors = self.windows[dragged].dock.colors;
            let name = std::mem::take(&mut self.windows[dragged].name);
            let clip = Rect::new(bar.min, bar.max);
            self.draw_in_foreground(viewport, clip, |ui| {
                ui.with_color(Col::Text, colors[0], |ui| {
                    let color = ui.with_opacity(colors[3]);
                    ui.draw_tab(rect, false, color);
                    let pos = rect.min + ui.style.frame_padding;
                    let label = crate::id::visible_label(&name);
                    let size = ui.text_size(label);
                    let right = rect.max.x - ui.style.frame_padding.x;
                    ui.draw_text_ellipsis(pos, right, label, size);
                });
            });
            self.windows[dragged].name = name;
        }
    }

    fn docked_tab_width(&mut self, window: WindowIdx) -> f32 {
        let state = &mut self.windows[window];
        let has_button =
            state.has_close_button || state.flags.contains(WindowFlags::UNSAVED_DOCUMENT);
        let name = std::mem::take(&mut state.name);
        let width = self.tab_width(&name, has_button);
        self.windows[window].name = name;
        width
    }

    /// Lets functions that draw into the current window draw in front of everything in a viewport.
    fn draw_in_foreground(
        &mut self,
        viewport: ViewportId,
        clip: Rect,
        draw: impl FnOnce(&mut Self),
    ) {
        let current = self.current_window();
        let previous = self.windows[current].clip_rect;
        let foreground = &mut self.viewports[viewport].foreground;
        std::mem::swap(foreground, &mut self.windows[current].draw_list);
        self.set_clip_rect(clip);
        draw(self);
        let screen = self.viewports[viewport].rect();
        self.set_clip_rect(screen);
        let foreground = &mut self.viewports[viewport].foreground;
        std::mem::swap(foreground, &mut self.windows[current].draw_list);
        self.windows[current].clip_rect = previous;
    }

    /// The colors that the tab will have, which are those the window was begun with.
    pub(super) fn store_dock_colors(&mut self, window: WindowIdx) {
        let colors = super::TAB_COLORS.map(|col| self.style.colors[col]);
        self.windows[window].dock.colors = colors;
    }
}

/// The side that a position is closest to.
fn main_direction(offset: Vec2) -> Dir {
    if offset.x.abs() > offset.y.abs() {
        if offset.x > 0.0 {
            Dir::Right
        } else {
            Dir::Left
        }
    } else if offset.y > 0.0 {
        Dir::Down
    } else {
        Dir::Up
    }
}
