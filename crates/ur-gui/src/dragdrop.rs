//! Dragging a value from one item to another.
//!
//! Ported from `imgui.cpp`, "DRAG AND DROP". Upstream copies bytes and tells their type by a
//! name. Here the payload is any value, and what can be dropped where follows from its type.

use std::any::Any;

use crate::Ui;
use crate::debug::{Entry, shown_id};
use crate::docking::DraggedWindow;
use crate::id::Id;
use crate::input::{Key, MouseButton};
use crate::item::ItemStatus;
use crate::math::{Rect, Vec2};
use crate::style::Col;
use crate::viewport::ViewportId;

bitflags::bitflags! {
    /// How [`Ui::drag_source_with`] and [`Ui::drop_target_with`] behave.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct DragDropFlags: u16 {
        /// Source: show nothing next to the mouse.
        const NO_PREVIEW = 1 << 0;
        /// Source: the item still counts as hovered while it is dragged.
        const KEEP_HOVER = 1 << 1;
        /// Source: tree nodes do not open when the payload is held over them.
        const NO_HOLD_TO_OPEN = 1 << 2;
        /// Source: the payload is gone when the source is not shown any more. Otherwise it stays
        /// until the mouse button is released.
        const AUTO_EXPIRE = 1 << 3;
        /// Target: do not draw a frame around it.
        const NO_HIGHLIGHT = 1 << 4;
        /// Target: hide what the source shows next to the mouse.
        const HIDE_PREVIEW = 1 << 5;
        /// Target: look as if it was hovered.
        const DRAW_AS_HOVERED = 1 << 6;
    }
}

/// What is known about a value that is being dragged.
struct Active {
    source: Id,
    /// `None` for something from outside of the application.
    button: Option<MouseButton>,
    flags: DragDropFlags,
    /// The last frame in which the source was shown.
    source_frame: u64,
    payload: Option<Box<dyn Any + Send>>,
    is_delivered: bool,

    accepted_by: Option<Id>,
    /// The same in the last frame, when it is known who has the smallest area.
    accepted_by_previous: Option<Id>,
    accept_flags: DragDropFlags,
    accept_flags_previous: DragDropFlags,
    /// The area of the smallest target under the mouse.
    accepted_area: f32,
}

/// What comes of a value being dragged over something that would take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Drop {
    /// Nothing, for example because something smaller in the same place takes it.
    No,
    /// It would be dropped here if the mouse button was released.
    Later,
    Now,
}

#[derive(Default)]
pub(crate) struct DragDrop {
    active: Option<Active>,
    /// That of the last window that was dragged, whose memory the next one can use.
    spare_payload: Option<Box<dyn Any + Send>>,
    in_source: bool,
    in_target: bool,
    /// Pressed by holding the payload over it, in this frame.
    pub hold_pressed: Option<Id>,
}

impl std::fmt::Debug for DragDrop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let source = self.active.as_ref().map(|active| active.source);
        f.debug_struct("DragDrop")
            .field("source", &source)
            .finish_non_exhaustive()
    }
}

impl DragDrop {
    /// For the debug window.
    pub fn describe(&self) -> Entry {
        let mut entry = Entry::new("Drag and drop");
        let Some(active) = &self.active else {
            entry.line("Nothing is being dragged");
            return entry;
        };
        entry.line(format!("From {}", shown_id(Some(active.source))));
        entry.line(format!(
            "Accepted by {}",
            shown_id(active.accepted_by_previous)
        ));
        entry
    }

    pub fn begin_frame(&mut self) {
        self.hold_pressed = None;
        self.in_source = false;
        self.in_target = false;
        if let Some(active) = &mut self.active {
            active.accepted_by_previous = active.accepted_by.take();
            active.accept_flags_previous = std::mem::take(&mut active.accept_flags);
            active.accepted_area = f32::MAX;
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// It has been dropped.
    pub fn finish(&mut self) {
        let active = self.active.take();
        // Values of the application are its own business.
        self.spare_payload = active
            .and_then(|active| active.payload)
            .filter(|payload| payload.is::<DraggedWindow>());
    }

    fn set_payload<T: Any + Send>(&mut self, value: T) {
        let Some(active) = &mut self.active else {
            return;
        };
        // Only the first time is there anything to allocate.
        if active.payload.is_none() {
            active.payload = self.spare_payload.take();
        }
        let payload = active.payload.as_mut();
        match payload.and_then(|payload| payload.downcast_mut::<T>()) {
            Some(payload) => *payload = value,
            None => active.payload = Some(Box::new(value)),
        }
    }

    /// Whether something would take the value.
    pub fn is_accepted(&self) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active.accepted_by.is_some() || active.accepted_by_previous.is_some()
        })
    }

    pub fn is_in_source_or_target(&self) -> bool {
        self.in_source || self.in_target
    }

    /// Whether the item does not count as hovered because it is being dragged.
    pub fn hides_hover_of(&self, id: Id) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active.source == id && !active.flags.contains(DragDropFlags::KEEP_HOVER)
        })
    }

    /// Whether holding the payload over something opens that.
    pub fn opens_others(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| !active.flags.contains(DragDropFlags::NO_HOLD_TO_OPEN))
    }

    pub fn shows_as_hovered(&self, id: Id) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active.accepted_by_previous == Some(id)
                && active
                    .accept_flags_previous
                    .contains(DragDropFlags::DRAW_AS_HOVERED)
        })
    }
}

impl Ui {
    /// Lets the last item be dragged with the mouse. While that happens, `content` is called: it
    /// shows what is being dragged, next to the mouse, and returns the value to drop.
    ///
    /// ```
    /// # struct Task { name: String }
    /// # struct Dragged(usize);
    /// # fn example(ui: &mut ur_gui::Ui, tasks: &mut Vec<Task>) {
    /// for i in 0..tasks.len() {
    ///     ui.with_id(i, |ui| ui.button(&tasks[i].name));
    ///     ui.drag_source(|ui| {
    ///         ui.text(&tasks[i].name);
    ///         Dragged(i)
    ///     });
    ///     if let Some(Dragged(from)) = ui.drop_target() {
    ///         tasks.swap(from, i);
    ///     }
    /// }
    /// # }
    /// ```
    ///
    /// Returns whether it is being dragged.
    ///
    /// Ported from `BeginDragDropSource`, `SetDragDropPayload` and `EndDragDropSource`.
    pub fn drag_source<T: Any + Send>(&mut self, content: impl FnOnce(&mut Self) -> T) -> bool {
        self.drag_source_with(DragDropFlags::empty(), content)
    }

    /// [`drag_source`](Self::drag_source) with options.
    pub fn drag_source_with<T: Any + Send>(
        &mut self,
        flags: DragDropFlags,
        content: impl FnOnce(&mut Self) -> T,
    ) -> bool {
        let current = self.current_window();
        let last = self.items.last;
        let (id, button) = match last.id {
            Some(id) => {
                if self.items.active != Some(id) {
                    return false;
                }
                let button = self.items.active_button.unwrap_or(MouseButton::Left);
                if !self.input.is_mouse_down(button) || self.windows[current].skip_items {
                    return false;
                }
                self.items.active_allows_overlap = false;
                (id, button)
            }
            None => {
                // Text, images and the like have no ID. This one follows from their place, so
                // they must not move while they are dragged.
                let button = MouseButton::Left;
                let is_near = last.status.contains(ItemStatus::HOVERED_RECT)
                    || self.items.active_window == Some(current);
                if !self.input.is_mouse_down(button) || self.windows[current].skip_items || !is_near
                {
                    return false;
                }
                let id = self.id_from_place(last.rect);
                self.items.last.id = Some(id);
                self.items.keep_alive(id);
                let hovered = self.item_hoverable(last.rect, id);
                if hovered && self.input.is_mouse_clicked(button) {
                    self.set_active_id(id);
                    self.items.active_button = Some(button);
                    self.focus_window_at(Some(current));
                }
                if self.items.active == Some(id) {
                    self.items.active_allows_overlap = hovered;
                }
                (id, button)
            }
        };
        if self.items.active != Some(id) {
            return false;
        }
        self.items.active_uses_keyboard = true;
        self.nav.cancel_move();
        if !self.input.is_mouse_dragging(button) {
            return false;
        }
        if self.drag_drop.active.is_none() {
            self.items.active_survives_focus_loss = true;
        }
        self.show_drag_source(id, Some(button), flags, content);
        if !flags.contains(DragDropFlags::KEEP_HOVER) {
            self.items.last.status -= ItemStatus::HOVERED_RECT;
        }
        true
    }

    /// Something that is dragged in from outside of the application, for example a file. Call it
    /// in each frame for as long as that goes on.
    pub fn external_drag_source<T: Any + Send>(
        &mut self,
        flags: DragDropFlags,
        content: impl FnOnce(&mut Self) -> T,
    ) {
        let id = Id::new("#SourceExtern");
        let button = self
            .input
            .is_mouse_down(MouseButton::Left)
            .then_some(MouseButton::Left);
        self.items.keep_alive(id);
        self.set_active_id(id);
        self.items.active_uses_keyboard = true;
        self.show_drag_source(id, button, flags, content);
    }

    fn show_drag_source<T: Any + Send>(
        &mut self,
        id: Id,
        button: Option<MouseButton>,
        flags: DragDropFlags,
        content: impl FnOnce(&mut Self) -> T,
    ) {
        let active = self.keep_dragging(id, button, flags);
        let is_hidden = flags.contains(DragDropFlags::NO_PREVIEW)
            || active.accepted_by_previous.is_some()
                && active
                    .accept_flags_previous
                    .contains(DragDropFlags::HIDE_PREVIEW);
        self.drag_drop.in_source = true;
        let last = self.items.last;
        let value = self.drag_preview(is_hidden, content);
        self.items.last = last;
        self.drag_drop.in_source = false;
        self.drag_drop.set_payload(value);
    }

    fn keep_dragging(
        &mut self,
        id: Id,
        button: Option<MouseButton>,
        flags: DragDropFlags,
    ) -> &mut Active {
        let frame = self.frame_count;
        let active = self.drag_drop.active.get_or_insert_with(|| Active {
            source: id,
            button,
            flags,
            source_frame: frame,
            payload: None,
            is_delivered: false,
            accepted_by: None,
            accepted_by_previous: None,
            accept_flags: DragDropFlags::empty(),
            accept_flags_previous: DragDropFlags::empty(),
            accepted_area: f32::MAX,
        });
        active.source_frame = frame;
        active
    }

    /// Drags a value along with something that the user can see anyway, for as long as this is
    /// called. Returns whether the mouse has moved far enough for that.
    pub(crate) fn drag_value<T: Any + Send>(
        &mut self,
        id: Id,
        button: MouseButton,
        value: T,
    ) -> bool {
        if self.items.active != Some(id) || !self.input.is_mouse_dragging(button) {
            return false;
        }
        let flags =
            DragDropFlags::NO_PREVIEW | DragDropFlags::NO_HOLD_TO_OPEN | DragDropFlags::AUTO_EXPIRE;
        self.keep_dragging(id, Some(button), flags);
        self.drag_drop.set_payload(value);
        true
    }

    /// Makes the last item a place where values of type `T` can be dropped. Returns the value
    /// when that happens. For several types, call it several times.
    ///
    /// Ported from `BeginDragDropTarget`, `AcceptDragDropPayload` and `EndDragDropTarget`.
    pub fn drop_target<T: Any + Send>(&mut self) -> Option<T> {
        self.drop_target_with(DragDropFlags::empty())
    }

    /// [`drop_target`](Self::drop_target) with options.
    pub fn drop_target_with<T: Any + Send>(&mut self, flags: DragDropFlags) -> Option<T> {
        let (rect, id) = self.last_drop_target::<T>()?;
        let clip = self.items.last.clip.unwrap_or(self.clip_rect());
        self.accept_drop(rect, clip, id, flags)
    }

    /// Makes any rectangle a place where values of type `T` can be dropped.
    pub fn drop_target_in<T: Any + Send>(
        &mut self,
        rect: Rect,
        id: Id,
        flags: DragDropFlags,
    ) -> Option<T> {
        let is_source = self.drag_drop.active.as_ref()?.source == id;
        if !self.is_dragging::<T>()
            || is_source
            || !self.is_mouse_in(rect)
            || !self.is_drop_window()
        {
            return None;
        }
        let clip = self.clip_rect();
        self.accept_drop(rect, clip, id, flags)
    }

    /// Makes everything that is not covered by a window a place where values of type `T` can be
    /// dropped.
    pub fn drop_target_background<T: Any + Send>(&mut self, flags: DragDropFlags) -> Option<T> {
        if !self.is_dragging::<T>()
            || self.windows.hovered.is_some()
            || self.viewports.under_mouse != ViewportId::MAIN
        {
            return None;
        }
        let screen = Rect::from_min_size(Vec2::ZERO, self.display_size);
        if !self.is_mouse_in(screen) {
            return None;
        }
        self.accept_drop(screen, screen, Id::new("#Background"), flags)
    }

    /// The value that would be dropped on the last item if the mouse button was released now.
    pub fn drop_preview<T: Any + Send>(&self) -> Option<&T> {
        self.last_drop_target::<T>()?;
        self.drag_payload()
    }

    /// The value that is being dragged, wherever the mouse is.
    pub fn drag_payload<T: Any + Send>(&self) -> Option<&T> {
        let active = self.drag_drop.active.as_ref()?;
        active.payload.as_ref()?.downcast_ref()
    }

    /// Whether anything is being dragged. Windows do not count.
    pub fn is_drag_drop_active(&self) -> bool {
        self.drag_drop.is_active() && !self.is_dragging::<DraggedWindow>()
    }

    fn is_dragging<T: Any + Send>(&self) -> bool {
        self.drag_payload::<T>().is_some()
    }

    fn is_drop_window(&self) -> bool {
        let current = &self.windows[self.current_window()];
        self.windows
            .hovered_under_moving
            .is_some_and(|hovered| self.windows[hovered].dock_root == current.dock_root)
            && !current.skip_items
    }

    fn id_from_place(&self, rect: Rect) -> Id {
        let window = &self.windows[self.current_window()];
        let (min, size) = (rect.min - window.pos, rect.size());
        window
            .id
            .key([min.x, min.y, size.x, size.y].map(f32::to_bits))
    }

    /// The last item, if the mouse has something of type `T` over it.
    fn last_drop_target<T: Any + Send>(&self) -> Option<(Rect, Id)> {
        let source = self.drag_drop.active.as_ref()?.source;
        let last = &self.items.last;
        if !last.status.contains(ItemStatus::HOVERED_RECT)
            || !self.is_dragging::<T>()
            || !self.is_drop_window()
        {
            return None;
        }
        let rect = last.display_rect.unwrap_or(last.rect);
        let id = last.id.unwrap_or_else(|| self.id_from_place(rect));
        (id != source).then_some((rect, id))
    }

    fn accept_drop<T: Any + Send>(
        &mut self,
        rect: Rect,
        clip: Rect,
        id: Id,
        flags: DragDropFlags,
    ) -> Option<T> {
        let drop = self.accept_later(rect, id, flags);
        if drop != Drop::No && !flags.contains(DragDropFlags::NO_HIGHLIGHT) {
            self.draw_drop_target(rect, clip);
        }
        if drop != Drop::Now {
            return None;
        }
        let payload = self.drag_drop.active.take()?.payload?;
        payload.downcast().ok().map(|payload| *payload)
    }

    /// Makes a rectangle a place where values of type `T` can be dropped, without showing that.
    /// The value has to be taken from [`drag_payload`](Self::drag_payload).
    pub(crate) fn offer_drop<T: Any + Send>(&mut self, rect: Rect, id: Id) -> Drop {
        if !self.is_dragging::<T>() || !self.is_mouse_in(rect) || !self.is_drop_window() {
            return Drop::No;
        }
        self.accept_later(rect, id, DragDropFlags::NO_HIGHLIGHT)
    }

    fn accept_later(&mut self, rect: Rect, id: Id, flags: DragDropFlags) -> Drop {
        let frame = self.frame_count;
        let Some(active) = self.drag_drop.active.as_mut() else {
            return Drop::No;
        };
        // Targets can be inside of each other. The smallest gets it, and which one that is is
        // only known in the next frame.
        let area = rect.area();
        if area > active.accepted_area {
            return Drop::No;
        }
        active.accepted_area = area;
        active.accepted_by = Some(id);
        active.accept_flags = flags;
        let was_accepted = active.accepted_by_previous == Some(id);
        let is_released = match active.button {
            Some(button) => !self.input.is_mouse_down(button),
            None => active.source_frame < frame,
        };
        active.is_delivered = was_accepted && is_released;
        let is_delivered = active.is_delivered;
        if !was_accepted {
            Drop::No
        } else if is_delivered {
            Drop::Now
        } else {
            Drop::Later
        }
    }

    fn draw_drop_target(&mut self, rect: Rect, clip: Rect) {
        let style = &self.style;
        let rounding = if style.drag_drop_target_rounding < 0.0 {
            style.frame_rounding
        } else {
            style.drag_drop_target_rounding
        };
        let (thickness, padding) = (
            style.drag_drop_target_border_size,
            style.drag_drop_target_padding,
        );
        let fill = self.color(Col::DragDropTargetBg);
        let stroke = self.color(Col::DragDropTarget);
        let main = Rect::from_min_size(Vec2::ZERO, self.display_size);
        let is_background = clip == main;
        let screen = if is_background {
            main
        } else {
            self.viewport_rect()
        };
        // Cut off first, so that one can see that there is more of it.
        let rect = rect.intersect(clip).expand(Vec2::splat(padding));
        let mut p = if is_background {
            self.foreground_of(ViewportId::MAIN)
        } else {
            self.draw_list()
        };
        let rect = if is_background {
            rect.expand(Vec2::splat(-padding * 2.0))
        } else {
            rect
        };
        p.with_absolute_clip_rect(screen, |p| {
            p.rect(rect).rounding(rounding).fill(fill);
            p.rect(rect).rounding(rounding).stroke(stroke, thickness);
        });
    }

    /// Escape puts back what is being dragged, as everywhere else. Upstream does not have this.
    pub(crate) fn cancel_drag_drop(&mut self) {
        let Some(active) = &self.drag_drop.active else {
            return;
        };
        if active.button.is_none() || !self.input.is_key_pressed(Key::Escape) {
            return;
        }
        let source = active.source;
        self.input.set_key_owner(Key::Escape, source);
        self.drag_drop.active = None;
        self.clear_active_id();
        self.repaint.now();
    }

    /// Forgets the payload when it has been dropped, or when the mouse button was released over
    /// something that does not want it.
    pub(crate) fn end_drag_drop(&mut self) {
        let frame = self.frame_count;
        let Some(active) = &self.drag_drop.active else {
            return;
        };
        if active.accepted_by != active.accepted_by_previous {
            // Only now is it known which target it is.
            self.repaint.now();
        }
        let is_source_gone = active.source_frame + 1 < frame;
        let is_released = active
            .button
            .is_none_or(|button| !self.input.is_mouse_down(button));
        let expires = active.flags.contains(DragDropFlags::AUTO_EXPIRE) || is_released;
        if is_source_gone && expires {
            self.drag_drop.finish();
            self.repaint.now();
            return;
        }
        if is_released {
            self.repaint.now();
        }
        if is_source_gone && !active.flags.contains(DragDropFlags::NO_PREVIEW) {
            // The source has been scrolled away, but it is still being dragged.
            self.drag_drop.in_source = true;
            self.tooltip_with(true, |ui| ui.text("..."));
            self.drag_drop.in_source = false;
        }
    }
}
