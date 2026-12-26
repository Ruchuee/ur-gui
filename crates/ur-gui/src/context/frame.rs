use super::{FrameOutput, MouseCursor, Repaint, Ui};
use crate::math::{Color, Rect, Vec2, vec2};
use crate::viewport::ViewportId;
use crate::window::{Cond, WindowFlags, WindowRequest};

/// Frames are assumed to be no further apart than this when something starts to move.
const FIRST_STEP: f32 = 1.0 / 60.0;
/// Nothing moves further than it would in this time, however long a frame has taken.
const LONGEST_STEP: f32 = 0.1;

impl Ui {
    /// Ported from `NewFrame`.
    pub(super) fn begin_frame(&mut self, time: f64, was_active: bool) {
        self.delta_time = if self.frame_count == 0 {
            FIRST_STEP
        } else {
            (time - self.time).max(0.0) as f32
        };
        self.time = time;
        // The last frame may be long ago. Something that only starts moving now has not been
        // moving since then.
        self.animation_time = if was_active {
            self.delta_time.min(LONGEST_STEP)
        } else {
            self.delta_time.min(FIRST_STEP)
        };
        self.frame_count += 1;

        self.style.snap(self.grid);
        self.style.configure(&mut self.shared);
        self.shared.begin_frame();
        self.set_font(Default::default(), self.style.font_size_base);

        // The mouse is on the pixels of the viewport that it is in.
        let mouse = self.viewports.get(self.viewports.under_mouse);
        let grid = mouse
            .filter(|viewport| viewport.id != ViewportId::MAIN)
            .map_or(self.grid, |viewport| viewport.grid);
        let is_typing = self.is_typing();
        let had_events =
            self.input
                .begin_frame(&self.config, is_typing, time, self.delta_time, grid);
        if had_events {
            // Widgets see the effect of what comes after them only in the next frame.
            self.repaint.now();
        }
        self.router.begin_frame(&mut self.input);
        self.nav_note_mouse();
        self.multi_select.begin_frame(self.frame_count);
        self.drag_drop.begin_frame();
        self.popups.begin_frame();
        self.menus_shown.clear();
        self.tab_bar_stack.clear();
        self.text_input_area = None;
        self.open_url = None;
        self.alpha_before_disabled = self.style.alpha;
        let frame = self.frame_count;
        self.tab_bars.retain(|_, bar| !bar.is_forgotten(frame));
        self.animations.begin_frame(self.frame_count);
        self.items.begin_frame(
            self.frame_count,
            self.delta_time,
            self.input.stationary_time() >= self.style.hover_stationary_delay,
            self.windows.hovered.is_some(),
        );
        self.cursor = MouseCursor::Arrow;

        let compact_before = self.time - f64::from(self.config.memory_compact_delay);
        self.windows.begin_frame(compact_before);
        self.tables.begin_frame(compact_before);
        self.cancel_drag_drop();
        self.update_viewports();
        self.nav_update();
        self.update_undocking();
        self.update_hovered_window();
        self.update_moving_window_begin_frame();
        self.update_dim_ratio();
        self.update_mouse_wheel();

        // When the focused window has been closed, the one below it gets the focus.
        if let Some(focused) = self.windows.focused
            && !self.windows[focused].was_active
        {
            self.focus_topmost_window();
        }
        self.update_docking();

        self.begin_debug_frame();

        // Widgets that are not inside of a window go to this one. It is only shown if there
        // are any.
        self.begin_window(
            "Debug##Default",
            None,
            WindowFlags::NO_DOCKING,
            &WindowRequest {
                size: Some((vec2(400.0, 400.0), Cond::FirstUseEver)),
                ..WindowRequest::default()
            },
        );
    }

    /// Ported from `EndFrame` and `Render`.
    pub(super) fn end_frame(&mut self, output: &mut FrameOutput) {
        self.draw_id_conflict();

        let fallback = self.windows.current();
        debug_assert_eq!(self.windows.depth(), 1);
        if !self.windows[fallback].write_accessed {
            self.windows[fallback].active = false;
            if self.windows.focused_root() == Some(fallback) {
                self.focus_window_at(None);
            }
        }
        self.nav_end_frame();
        self.show_windowing_list();
        self.end_drag_drop();
        self.end_window();

        self.update_moving_window_end_frame();
        self.close_popups_by_right_click();
        self.windows.sort_by_parent();
        self.finish_docking();
        self.request_repaint_to_settle();

        self.draw_dim_background();
        self.draw_picker();
        self.draw_mouse_cursor();
        let size = if self.is_main_minimized() {
            Vec2::ZERO
        } else {
            self.display_size
        };
        output.draw_data.track_changes(self.config.track_changes);
        output
            .draw_data
            .begin(Vec2::ZERO, size, self.grid.density());
        output.draw_data.subpixels = self.viewports.main().subpixels;
        self.draw_viewport(ViewportId::MAIN, &mut output.draw_data);
        let is_any_gone = self.finish_viewports(&mut output.viewports, &output.draw_data);
        output.focus_viewport = self.viewports.wants_focus;
        output.texture_requests.clear();
        self.shared
            .take_texture_requests(&mut output.texture_requests);
        let has_new_textures = !output.texture_requests.is_empty();
        let others = output.viewports.iter_mut().map(|out| &mut out.draw_data);
        output.is_unchanged = !is_any_gone;
        for data in std::iter::once(&mut output.draw_data).chain(others) {
            data.finish(has_new_textures, |id| self.still_textures.contains(&id));
            output.is_unchanged &= data.changes().is_nothing();
        }

        output.cursor = if self.config.draw_mouse_cursor && self.is_mouse_over_ui() {
            MouseCursor::Hidden
        } else {
            self.cursor
        };
        let wants_mouse = self.is_mouse_over_ui();
        let wants_keyboard = self.items.active.is_some()
            || self.config.navigation_captures_keyboard && self.nav_is_active()
            || self.popups.top_modal(&self.windows).is_some();
        output.wants_mouse = self.forced_wants_mouse.take().unwrap_or(wants_mouse);
        output.wants_keyboard = self.forced_wants_keyboard.take().unwrap_or(wants_keyboard);
        output.text_input = self.text_input_area;
        output.set_mouse_pos = self.nav.set_mouse_pos;
        output.open_url = self.open_url.take();
        output.save_settings = self.update_settings();
        if self.input.has_queued_events() {
            self.repaint.now();
        }
        self.end_debug_frame(output);
        output.repaint = self.repaint.take();
        self.input.end_frame();
    }

    /// Whether the mouse is for ur-gui, and not for what the application has below.
    fn is_mouse_over_ui(&self) -> bool {
        self.mouse_available
            && (self.windows.hovered.is_some()
                || self.input.is_any_mouse_down()
                || self.is_any_popup_open())
    }

    /// Draws the mouse cursor in front of everything else, if the platform does not.
    fn draw_mouse_cursor(&mut self) {
        let Some(mouse) = self.input.mouse_pos() else {
            return;
        };
        // Over the application's own content it is up to that.
        if !self.config.draw_mouse_cursor || !self.is_mouse_over_ui() {
            return;
        }
        if matches!(self.cursor, MouseCursor::Wait | MouseCursor::Progress) {
            self.repaint.now();
        }
        let (cursor, scale, time) = (self.cursor, self.style.mouse_cursor_scale, self.time);
        let viewport = self.viewports.mouse;
        self.foreground_of(viewport)
            .mouse_cursor(cursor, mouse, scale, time);
    }

    /// Asks for another frame if the next one will be different without anything happening. For
    /// example, a window only knows then how much was added to it in this one.
    fn request_repaint_to_settle(&mut self) {
        if self.items.needs_another_frame()
            || self.nav.needs_another_frame()
            || self.windows.needs_another_frame()
            || self.tables.needs_another_frame(self.frame_count)
        {
            self.repaint.now();
        }
    }

    /// Explains to the programmer what is wrong when several items have the same ID.
    ///
    /// Ported from `ErrorCheckEndFrameFinalizeErrorTooltip`.
    fn draw_id_conflict(&mut self) {
        let (Some(_), Some(mouse)) = (self.items.conflicting, self.input.mouse_pos()) else {
            return;
        };
        let text = "Several widgets here have the same ID, so they cannot be told apart.\n\
                    - In a loop, put each round into ui.with_id(i, |ui| ...).\n\
                    - Otherwise add \"##\" and something unique to the label, which is not shown.\n\
                    Turn this message off with Config::highlight_id_conflicts.";
        let font = self.font;
        let viewport = self.viewports.mouse;
        let limits = self.viewports[viewport].rect();
        let padding = vec2(8.0, 8.0);
        let mut p = self.foreground_of(viewport);
        let size = p
            .text([0.0, 0.0], text)
            .font(font.id)
            .size(font.size)
            .measure();
        let rect = Rect::from_min_size(mouse + vec2(16.0, 10.0), size + padding * 2.0);
        let shift = (rect.max - limits.max).max(vec2(0.0, 0.0));
        let rect = rect.translate(-shift);
        p.rect(rect).fill(Color::rgb(0.25, 0.05, 0.05));
        p.rect(rect).stroke(Color::rgb(1.0, 0.0, 0.0), 1.0);
        p.text(rect.min + padding, text)
            .font(font.id)
            .size(font.size)
            .fill(Color::WHITE);
    }

    /// Decides whether this frame says that the mouse is for ur-gui, instead of finding out by what is
    /// below it. That is [`FrameOutput::wants_mouse`].
    pub fn set_wants_mouse(&mut self, wanted: bool) {
        self.forced_wants_mouse = Some(wanted);
    }

    /// The same for the keyboard, which is [`FrameOutput::wants_keyboard`]. For example, a view that
    /// has the focus may want the application to react to keys all the same.
    pub fn set_wants_keyboard(&mut self, wanted: bool) {
        self.forced_wants_keyboard = Some(wanted);
    }

    /// Requests another frame right after this one, for something that moves by itself.
    pub fn request_repaint(&mut self) {
        self.repaint.now();
    }

    /// Requests a frame after some time, for something that will look different then.
    pub fn request_repaint_after(&mut self, delay: std::time::Duration) {
        self.repaint.after(delay.as_secs_f32());
    }
}

const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<super::Context>();
    is_send::<FrameOutput>();
    is_send::<Repaint>();
};
