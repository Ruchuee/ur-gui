//! What happens to viewports between frames.
//!
//! Ported from `UpdateViewportsNewFrame` and `UpdateViewportsEndFrame`, and from
//! `UpdatePlatformWindows` as far as it decides which windows there should be.

use super::{ViewportEvent, ViewportFlags, ViewportId, ViewportOutput, ViewportState};
use crate::Ui;
use crate::debug::log;
use crate::draw::{DrawData, Subpixels};
use crate::id::visible_label;
use crate::math::{PixelGrid, Rect, Vec2};
use crate::window::{WindowFlags, WindowIdx};

impl Ui {
    /// Has to come before anything is asked about the mouse, and before windows are moved.
    pub(crate) fn update_viewports(&mut self) {
        let is_on = self.config.viewports && self.viewports.is_supported;
        let was_on = std::mem::replace(&mut self.viewports.is_on, is_on);
        self.viewports.current = ViewportId::MAIN;
        // Only if the application did not get to the end of the last frame.
        self.viewports.outside.clear();
        self.viewports.wants_focus = None;

        let main = self.viewports.main_mut();
        main.size = self.display_size;
        main.grid = self.grid;
        main.last_active = self.frame_count;
        if is_on {
            self.follow_main_viewport();
            self.apply_viewport_events();
            self.remove_unused_viewports();
            self.update_viewport_monitors();
        } else {
            self.viewports.events.clear();
            self.viewports.main_moved_by = Vec2::ZERO;
            self.viewports.main_mut().is_minimized = false;
            if was_on {
                self.leave_other_viewports();
            }
        }
        let subpixels = self.viewports.main_subpixels;
        self.viewports.main_mut().subpixels = match self.config.subpixels {
            // What is behind it shows through, which only works with one opacity for all colors.
            _ if !self.viewports.is_main_opaque => Subpixels::Unknown,
            Some(chosen) => chosen,
            None => subpixels,
        };
        let main = self.viewports.main_mut();
        main.subpixels = self.shared.usable(main.subpixels);
        for viewport in &mut self.viewports.list {
            viewport.reset_lists(&mut self.shared);
            viewport.dim_behind = None;
        }
        self.viewports.main().configure(&mut self.shared);
        self.update_mouse_viewport();
    }

    /// Everything that is not in the main viewport has stayed where it was on the desktop, so
    /// its position has changed.
    ///
    /// Upstream has desktop coordinates, and moves the windows in the main viewport instead
    /// (`TranslateWindowsInViewport`).
    fn follow_main_viewport(&mut self) {
        let offset = -std::mem::take(&mut self.viewports.main_moved_by);
        if offset == Vec2::ZERO {
            return;
        }
        for viewport in &mut self.viewports.list[1..] {
            viewport.pos += offset;
        }
        for i in 0..self.windows.len() {
            let idx = WindowIdx::from_index(i);
            let viewport = self.windows[idx].viewport;
            if viewport.is_some_and(|id| id != ViewportId::MAIN) {
                self.windows[idx].translate(offset);
            }
        }
        for popup in &mut self.popups.open {
            let viewport = popup.window.and_then(|idx| self.windows[idx].viewport);
            if viewport.is_some_and(|id| id != ViewportId::MAIN) {
                popup.pos += offset;
            }
        }
    }

    fn apply_viewport_events(&mut self) {
        let mut events = std::mem::take(&mut self.viewports.events);
        let mut focused = None;
        for (id, event) in events.drain(..) {
            if self.viewports.get(id).is_none() {
                continue;
            }
            log!(self, VIEWPORTS, "{id:?}: {event:?}");
            let viewport = &mut self.viewports[id];
            let is_main = id == ViewportId::MAIN;
            match event {
                ViewportEvent::Moved { pos, monitor } if !is_main => {
                    viewport.pos = pos;
                    viewport.monitor = monitor;
                    viewport.was_moved = true;
                }
                ViewportEvent::Resized(size) if !is_main => {
                    viewport.size = size.max(Vec2::ONE);
                    viewport.was_resized = true;
                }
                ViewportEvent::Moved { .. } | ViewportEvent::Resized(_) => {}
                ViewportEvent::Focused(true) => focused = Some(id),
                ViewportEvent::Focused(false) => {
                    focused = focused.filter(|other| *other != id);
                }
                ViewportEvent::Minimized(is_minimized) => viewport.is_minimized = is_minimized,
                ViewportEvent::CloseRequested => viewport.wants_close = !is_main,
            }
            self.repaint.now();
        }
        self.viewports.events = events;

        if let Some(id) = focused.filter(|id| self.viewports.focused != Some(*id)) {
            self.note_focused_viewport(id);
        }
        // What to go back to when the focus comes back.
        if let Some(id) = self.viewports.focused
            && self.viewports.get(id).is_some()
        {
            let window = self.windows.focused;
            let is_inside = window.is_some_and(|idx| self.windows[idx].viewport == Some(id));
            self.viewports[id].had_focused_window = is_inside;
        }
    }

    /// A window that the user has gone to by means of the system also gets the focus of ur-gui.
    fn note_focused_viewport(&mut self, id: ViewportId) {
        let previous = self.viewports.focused.replace(id);
        self.viewports.bring_to_front(id);
        // The focus also moves when a window goes away, which is not what anybody wanted, and with
        // a click, which has its own effect.
        let is_wanted = self.config.viewports_focus_windows
            && !self.input.is_any_mouse_down()
            && previous.is_some_and(|id| self.viewports.get(id).is_some_and(|v| v.is_shown));
        if !is_wanted {
            return;
        }
        let focused = self.windows.focused;
        if focused.is_some_and(|idx| self.windows[idx].viewport == Some(id)) {
            return;
        }
        if let Some(window) = self.viewports[id].window {
            let inside = self.focused_in_dock_host(window).unwrap_or(window);
            let inside = self.windows.last_focused_child(inside);
            self.focus_window_unless_below_modal(Some(inside));
        } else if self.viewports[id].had_focused_window {
            self.focus_topmost_window_in(id);
        } else {
            self.focus_window_unless_below_modal(None);
        }
    }

    fn remove_unused_viewports(&mut self) {
        let frame = self.frame_count;
        let mut i = 1;
        while i < self.viewports.list.len() {
            let viewport = &self.viewports.list[i];
            // A window may skip a frame, for example because it was begun before the one that it
            // is docked in.
            if viewport.last_active + 2 >= frame {
                i += 1;
                continue;
            }
            let id = viewport.id;
            log!(self, VIEWPORTS, "{id:?} is removed");
            self.viewports.list.remove(i);
            for window in self.windows.iter_mut() {
                if window.viewport == Some(id) {
                    window.viewport = None;
                    window.owns_viewport = false;
                }
            }
        }
        if self.viewports.get(self.viewports.under_mouse).is_none() {
            self.viewports.under_mouse = ViewportId::MAIN;
        }
    }

    /// There is only the main viewport from now on.
    fn leave_other_viewports(&mut self) {
        self.viewports.list.truncate(1);
        self.viewports.focused = None;
        self.viewports.under_mouse = ViewportId::MAIN;
        for window in self.windows.iter_mut() {
            window.viewport = Some(ViewportId::MAIN);
            window.owns_viewport = false;
            window.monitor = None;
        }
    }

    fn update_viewport_monitors(&mut self) {
        let main = self.viewports.main().rect();
        self.viewports.main_mut().monitor = self.viewports.monitor_of(main);
        for i in 1..self.viewports.list.len() {
            let id = self.viewports.list[i].id;
            self.update_viewport_monitor(id);
        }
    }

    /// Finds the monitor that a viewport is on, and takes over its scale.
    ///
    /// Upstream goes by the largest part. Between two monitors with different scales, a window
    /// then changes its size while it is moved, which can move the largest part back to where it
    /// was. Here the mouse decides while a window is moved, and after that it stays.
    ///
    /// Ported from `UpdateViewportPlatformMonitor`.
    pub(super) fn update_viewport_monitor(&mut self, id: ViewportId) {
        let viewport = &self.viewports[id];
        let rect = viewport.rect();
        let moving = self.windows.moving.map(|idx| self.windows[idx].dock_root);
        let mouse = self.input.mouse_pos();
        let by_mouse = mouse
            .filter(|_| moving.is_some() && viewport.window == moving)
            .and_then(|pos| self.viewports.monitor_at(pos));
        let monitors = &self.viewports.monitors;
        let current = viewport.monitor.filter(|&index| {
            (monitors.get(index)).is_some_and(|monitor| monitor.rect.overlaps(rect))
        });
        let monitor = by_mouse
            .or(current)
            .or_else(|| self.viewports.monitor_of(rect));
        let scale = monitor.map(|index| monitors[index].scale);
        let grid = scale.map_or(self.viewports.main().grid, PixelGrid::new);
        let subpixels = monitor.map_or(Subpixels::Unknown, |index| monitors[index].subpixels);
        let subpixels = self.config.subpixels.unwrap_or(subpixels);
        let viewport = &mut self.viewports[id];
        viewport.subpixels = self.shared.usable(subpixels);
        viewport.monitor = monitor;
        viewport.grid = grid;
    }

    /// Finds out which viewport the mouse is in.
    fn update_mouse_viewport(&mut self) {
        if !self.viewports.is_on {
            self.viewports.mouse = ViewportId::MAIN;
            self.viewports.under_mouse = ViewportId::MAIN;
            return;
        }
        let moving = self.windows.moving.map(|idx| self.windows[idx].dock_root);
        let can_be_hovered = |viewport: &&ViewportState| {
            viewport.is_shown
                && !viewport.flags.contains(ViewportFlags::NO_INPUTS)
                && (moving.is_none() || viewport.window != moving)
        };
        let reported = self.input.mouse_viewport();
        let reported = reported.and_then(|id| self.viewports.get(id));
        let hovered = reported.filter(can_be_hovered).or_else(|| {
            // Going by which one had the focus last. This is wrong where a window of another
            // application is in between.
            let mouse = self.input.mouse_pos()?;
            self.viewports
                .iter()
                .filter(can_be_hovered)
                .filter(|viewport| !viewport.is_minimized && viewport.rect().contains(mouse))
                .max_by_key(|viewport| viewport.stamp)
        });
        let hovered = hovered.map(|viewport| viewport.id);
        if let Some(id) = hovered {
            self.viewports.under_mouse = id;
        }

        // Whatever is held stays where it is, except if the point is to drag it somewhere.
        let is_free = self.drag_drop.is_active()
            || self.items.active.is_none()
            || !self.input.is_any_mouse_down();
        let of_moving = moving.and_then(|idx| self.windows[idx].viewport);
        self.viewports.mouse = match (of_moving, hovered) {
            (_, Some(hovered)) if is_free => hovered,
            (Some(moving), _) if self.viewports.get(moving).is_some() => moving,
            _ => self.viewports.under_mouse,
        };
    }

    /// Lists the windows that the platform has to show, with what to draw into them.
    pub(crate) fn finish_viewports(
        &mut self,
        output: &mut Vec<ViewportOutput>,
        main: &DrawData,
    ) -> bool {
        let frame = self.frame_count;
        let mut count = 0;
        for i in 1..self.viewports.list.len() {
            let viewport = &mut self.viewports.list[i];
            let window = viewport.window;
            let is_shown = viewport.last_active == frame
                && viewport.size.x > 0.0
                && viewport.size.y > 0.0
                && window.is_some_and(|idx| self.windows[idx].is_visible());
            viewport.is_shown = is_shown;
            viewport.was_moved = false;
            viewport.was_resized = false;
            viewport.wants_close = false;
            let (true, Some(window)) = (is_shown, window) else {
                continue;
            };

            let viewport = &self.viewports.list[i];
            // The buffers of the last frame are used again.
            let previous = output[count..].iter().position(|out| out.id == viewport.id);
            match previous {
                Some(at) => output.swap(count, count + at),
                None => output.insert(
                    count,
                    ViewportOutput {
                        id: viewport.id,
                        pos: Vec2::ZERO,
                        size: Vec2::ZERO,
                        scale: 1.0,
                        monitor: None,
                        title: String::new(),
                        flags: ViewportFlags::empty(),
                        parent: None,
                        draw_data: DrawData::default(),
                    },
                ),
            }
            let out = &mut output[count];
            count += 1;
            out.pos = viewport.pos;
            out.size = viewport.size;
            out.scale = viewport.grid.density();
            out.monitor = viewport.monitor;
            out.flags = viewport.flags;
            out.parent = viewport.parent;
            let named = self.visible_in_dock_host(window).unwrap_or(window);
            out.title.clear();
            out.title.push_str(visible_label(&self.windows[named].name));
            out.draw_data.text_gamma = main.text_gamma;
            out.draw_data.subpixels = viewport.subpixels;
            let size = if viewport.is_minimized {
                Vec2::ZERO
            } else {
                viewport.size
            };
            out.draw_data.track_changes(self.config.track_changes);
            out.draw_data.begin(viewport.pos, size, out.scale);
            let id = viewport.id;
            self.draw_viewport(id, &mut out.draw_data);
        }
        let is_any_gone = output.len() > count;
        output.truncate(count);
        self.viewports.main_mut().wants_close = false;
        is_any_gone
    }

    /// Hands over everything that is in a viewport, from back to front.
    pub(crate) fn draw_viewport(&mut self, id: ViewportId, data: &mut DrawData) {
        let front = self.nav_windows_in_front();
        let viewport = &mut self.viewports[id];
        data.add_list(&mut viewport.background);
        let dim = viewport.dim_behind.map(|idx| (idx, &mut viewport.dim));
        self.windows.draw(id, data, dim, front);
        data.add_list(&mut self.viewports[id].foreground);
    }

    /// The main viewport is not shown, so there is no point in drawing it.
    pub(crate) fn is_main_minimized(&self) -> bool {
        self.viewports.main().is_minimized
    }

    /// What a window has to reach into so that it can be found and moved.
    pub(crate) fn window_limits(&self, idx: WindowIdx) -> Rect {
        let window = &self.windows[idx];
        let root = window.dock_root;
        if !self.windows[root].owns_viewport {
            let id = window.viewport.unwrap_or(ViewportId::MAIN);
            return self.viewport_work_rect(id);
        }
        let moving = self.windows.moving.map(|idx| self.windows[idx].dock_root);
        if moving == Some(root) {
            // On its way from one monitor to another.
            return self.viewports.all_work_rects();
        }
        let monitor = window.viewport.and_then(|id| self.viewports[id].monitor);
        monitor
            .and_then(|index| self.viewports.monitors.get(index))
            .map_or(Rect::EVERYTHING, |monitor| monitor.work_rect)
    }

    /// The largest size for a window that fits its content.
    pub(crate) fn available_for_window(&self, idx: WindowIdx) -> Vec2 {
        let monitor = self.windows[idx].monitor;
        let monitor = monitor.and_then(|index| self.viewports.monitors.get(index));
        monitor.map_or(self.display_size, |monitor| monitor.work_rect.size())
    }
}

impl super::Viewports {
    /// Notes that it is in front of the others now.
    pub(super) fn bring_to_front(&mut self, id: ViewportId) {
        self.last_stamp += 1;
        self[id].stamp = self.last_stamp;
    }
}

/// Whether the mouse or the keyboard can be used in a window.
pub(super) fn takes_inputs(flags: WindowFlags) -> bool {
    !flags.contains(WindowFlags::NO_MOUSE_INPUTS | WindowFlags::NO_NAV_INPUTS)
}
