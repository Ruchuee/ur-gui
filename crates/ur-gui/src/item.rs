//! What widgets have in common: being submitted, hovered, active and focused.
//!
//! Ported from `imgui.cpp`, "ITEM SUBMISSION" and the parts of "MAIN CODE" about the hovered and
//! the active ID.

use crate::Ui;
use crate::draw::Painter;
use crate::id::Id;
use crate::input::MouseButton;
use crate::math::{Color, Rect, Vec2};
use crate::window::WindowIdx;

/// The hover delay runs on for this long after leaving an item, so that the mouse can cross gaps.
const HOVER_DELAY_KEPT: f32 = 0.25;

bitflags::bitflags! {
    /// Options that all widgets understand. See [`Ui::with_item_flags`].
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct ItemFlags: u16 {
        /// Buttons react again and again while they are held.
        const BUTTON_REPEAT = 1 << 0;
        /// Several items with the same ID are intended.
        const ALLOW_DUPLICATE_ID = 1 << 1;
        /// Another item may be put on top of this one and gets the mouse there.
        const ALLOW_OVERLAP = 1 << 2;
        /// Clicking the item does not give its window the focus.
        const NO_FOCUS = 1 << 3;
        /// The value is not the same for everything it stands for, for example a checkbox for
        /// several objects of which only some have the property.
        const MIXED_VALUE = 1 << 4;
        /// Does not react to anything. Set by [`Ui::disabled`], and only there.
        const DISABLED = 1 << 5;
    }
}

bitflags::bitflags! {
    /// What [`Ui::item_hovered`] and [`Ui::window_hovered`] put up with, and wait for.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct HoveredFlags: u16 {
        /// For windows: also if one of its child windows is hovered.
        const CHILD_WINDOWS = 1 << 0;
        /// For windows: ask about the outermost window instead of the current child window.
        const ROOT_WINDOW = 1 << 1;
        /// For windows: any will do.
        const ANY_WINDOW = 1 << 2;
        const ROOT_AND_CHILD_WINDOWS = Self::ROOT_WINDOW.bits() | Self::CHILD_WINDOWS.bits();

        /// Even if another item is being used.
        const WHEN_BLOCKED_BY_ACTIVE_ITEM = 1 << 3;
        /// Even if an item is on top that got the mouse because of
        /// [`ItemFlags::ALLOW_OVERLAP`].
        const WHEN_OVERLAPPED_BY_ITEM = 1 << 4;
        /// Even if a window is on top.
        const WHEN_OVERLAPPED_BY_WINDOW = 1 << 5;
        const WHEN_DISABLED = 1 << 6;

        /// Only once the mouse has rested on it. After that it may move.
        const STATIONARY = 1 << 7;
        /// Only after [`Style::hover_delay_short`](crate::style::Style::hover_delay_short).
        const DELAY_SHORT = 1 << 8;
        /// Only after [`Style::hover_delay_normal`](crate::style::Style::hover_delay_normal).
        const DELAY_NORMAL = 1 << 9;
        /// Start waiting anew for each item. Otherwise the mouse can go from one item to the
        /// next without another delay.
        const NO_SHARED_DELAY = 1 << 10;
    }
}

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) struct ItemStatus: u8 {
        /// The mouse is inside the rectangle, although something else may be in front.
        const HOVERED_RECT = 1 << 0;
        /// Count as hovered even though the mouse is over another window: a child, or a window
        /// within a group.
        const HOVERED_WINDOW = 1 << 1;
        const EDITED = 1 << 2;
        const VISIBLE = 1 << 3;
        /// For groups, which are not deactivated themselves.
        const HAS_DEACTIVATED = 1 << 4;
        const DEACTIVATED = 1 << 5;
    }
}

/// What was submitted last.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LastItem {
    pub id: Option<Id>,
    pub rect: Rect,
    pub flags: ItemFlags,
    pub status: ItemStatus,
}

/// The item that has just stopped being active.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Deactivated {
    pub id: Option<Id>,
    /// The frame in which the item finds out.
    until: u64,
    pub edited: bool,
    pub alive: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Items {
    pub hovered: Option<Id>,
    pub hovered_previous: Option<Id>,
    hovered_allows_overlap: bool,
    /// The mouse is over something that does not react to it. `hovered` may not be set.
    pub hovered_is_disabled: bool,
    pub hovered_time: f32,
    /// How many items have had the ID `hovered_previous` in this frame.
    hovered_count: u32,
    /// The ID that several items share.
    pub conflicting: Option<Id>,

    /// The item that is being used: a button that is held, a window that is moved.
    pub active: Option<Id>,
    pub active_previous: Option<Id>,
    pub active_window: Option<WindowIdx>,
    /// Is `active` if that item was submitted in this frame.
    pub active_alive: Option<Id>,
    pub active_just_activated: bool,
    pub active_allows_overlap: bool,
    pub active_survives_focus_loss: bool,
    pub active_uses_keyboard: bool,
    active_was_edited: bool,
    /// The disabled item whose click made the window active instead.
    pub active_disabled: Option<Id>,
    /// Where in the item the mouse was when it became active.
    pub active_click_offset: Vec2,
    pub active_button: Option<MouseButton>,
    /// Any item was edited in this frame.
    pub any_edited: bool,
    pub deactivated: Deactivated,

    /// The item clicked last, in the focused window.
    pub focused: Option<Id>,

    pub last: LastItem,
    /// For the items to come.
    pub flags: ItemFlags,
    delay_id: Option<Id>,
    delay_id_previous: Option<Id>,
    delay_time: f32,
    delay_clear_time: f32,
    /// The mouse has rested on this item.
    stationary_id: Option<Id>,
    /// The mouse has rested while over the same window.
    pub stationary_window: Option<WindowIdx>,
}

impl Items {
    pub fn begin_frame(
        &mut self,
        frame: u64,
        delta_time: f32,
        is_stationary: bool,
        over_window: bool,
    ) {
        self.conflicting = self.hovered_previous.filter(|_| self.hovered_count > 1);
        self.hovered_count = 0;

        if self.hovered_previous.is_none() {
            self.hovered_time = 0.0;
        }
        if self.hovered.is_some() {
            self.hovered_time += delta_time;
        }
        self.hovered_previous = self.hovered.take();
        self.hovered_allows_overlap = false;
        self.hovered_is_disabled = false;

        // The active item has not been submitted any more.
        if self.active.is_some()
            && self.active_alive != self.active
            && self.active_previous == self.active
        {
            self.set_active(None, None, frame);
        }
        self.active_previous = self.active;
        self.active_alive = None;
        self.active_just_activated = false;
        self.any_edited = false;
        if self.deactivated.until < frame {
            self.deactivated.id = None;
        }
        self.deactivated.alive = false;

        // That the mouse has rested stays true while it is over the same item.
        match self.delay_id {
            Some(_) if is_stationary => self.stationary_id = self.delay_id,
            None => self.stationary_id = None,
            _ => {}
        }
        if !over_window {
            self.stationary_window = None;
        }

        self.delay_id_previous = self.delay_id.take();
        if self.delay_id_previous.is_some() {
            self.delay_time += delta_time;
            self.delay_clear_time = 0.0;
        } else if self.delay_time > 0.0 {
            self.delay_clear_time += delta_time;
            if self.delay_clear_time >= HOVER_DELAY_KEPT.max(delta_time * 2.0) {
                self.delay_time = 0.0;
                self.delay_clear_time = 0.0;
            }
        }
    }

    /// Whether the next frame may look different because of what was found out in this one.
    pub fn needs_another_frame(&self) -> bool {
        self.hovered != self.hovered_previous
            || self.active != self.active_previous
            || (self.hovered_count > 1) != self.conflicting.is_some()
    }

    /// Ported from `SetActiveID`, except for what concerns moving windows.
    fn set_active(&mut self, id: Option<Id>, window: Option<WindowIdx>, frame: u64) {
        if self.active.is_some() {
            self.deactivated = Deactivated {
                id: self.active,
                until: if self.last.id == self.active {
                    frame
                } else {
                    frame + 1
                },
                edited: self.active_was_edited,
                alive: self.active_alive == self.active,
            };
        }
        self.active_just_activated = self.active != id;
        if self.active_just_activated {
            self.active_was_edited = false;
            self.active_button = None;
        }
        self.active = id;
        self.active_window = window;
        self.active_allows_overlap = false;
        self.active_survives_focus_loss = false;
        self.active_uses_keyboard = false;
        self.active_disabled = None;
        if id.is_some() {
            self.active_alive = id;
        }
    }

    /// Items that are not submitted with [`Ui::item_add`] have to be kept active by this.
    pub fn keep_alive(&mut self, id: Id) {
        if self.active == Some(id) {
            self.active_alive = self.active;
        }
        if self.deactivated.id == Some(id) {
            self.deactivated.alive = true;
        }
    }

    fn set_hovered(&mut self, id: Id) {
        self.hovered = Some(id);
        self.hovered_allows_overlap = false;
        if self.hovered_previous != self.hovered {
            self.hovered_time = 0.0;
        }
    }
}

/// How the last item is doing. See [`Ui::item`].
#[derive(Clone, Copy, Debug)]
pub struct Item {
    last: LastItem,
    hovered: bool,
    /// A bit for each button.
    clicked: u8,
    active: bool,
    activated: bool,
    deactivated: bool,
    deactivated_after_edit: bool,
    focused: bool,
}

impl Item {
    /// `None` for items that cannot be interacted with, such as text.
    pub fn id(&self) -> Option<Id> {
        self.last.id
    }

    /// Where it is, in logical pixels.
    pub fn rect(&self) -> Rect {
        self.last.rect
    }

    /// Whether the mouse is over it and can use it. For more precise questions there is
    /// [`Ui::item_hovered`].
    pub fn hovered(&self) -> bool {
        self.hovered
    }

    /// Whether a mouse button was pressed over it in this frame. Buttons react to the release
    /// instead, and return `true` themselves.
    pub fn clicked(&self, button: MouseButton) -> bool {
        self.clicked & (1 << button as u8) != 0
    }

    /// Whether it is being used, for example because it is held with the mouse.
    pub fn active(&self) -> bool {
        self.active
    }

    /// Whether it became active in this frame.
    pub fn activated(&self) -> bool {
        self.activated
    }

    /// Whether it stopped being active in this frame.
    pub fn deactivated(&self) -> bool {
        self.deactivated
    }

    /// Whether it stopped being active in this frame and its value was changed before: the time
    /// to store a step for undoing.
    pub fn deactivated_after_edit(&self) -> bool {
        self.deactivated_after_edit
    }

    /// Whether its value was changed in this frame.
    pub fn edited(&self) -> bool {
        self.last.status.contains(ItemStatus::EDITED)
    }

    /// Whether it is the one used last in the focused window.
    pub fn focused(&self) -> bool {
        self.focused
    }

    /// Whether any part of it can be seen, except if another window is in front.
    pub fn visible(&self) -> bool {
        self.last.status.contains(ItemStatus::VISIBLE)
    }

    pub fn disabled(&self) -> bool {
        self.last.flags.contains(ItemFlags::DISABLED)
    }
}

impl Ui {
    /// The state of the item that was submitted last. After a group or a child window, that is
    /// all of it; at the beginning of a window, its title bar.
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// # use ur_gui::input::MouseButton;
    /// # fn example(ui: &mut Ui) {
    /// ui.text("Right click here");
    /// if ui.item().clicked(MouseButton::Right) {
    ///     println!("Thank you.");
    /// }
    /// # }
    /// ```
    pub fn item(&self) -> Item {
        let items = &self.items;
        let last = items.last;
        let hovered = self.item_hovered_now(HoveredFlags::empty());
        let is = |id: Option<Id>| id.is_some() && id == last.id;
        let deactivated = if last.status.contains(ItemStatus::HAS_DEACTIVATED) {
            last.status.contains(ItemStatus::DEACTIVATED)
        } else {
            is(items.deactivated.id) && items.deactivated.until >= self.frame_count
        };
        let clicked = MouseButton::ALL
            .into_iter()
            .filter(|&button| hovered && self.input.is_mouse_clicked(button))
            .fold(0, |mask, button| mask | 1 << button as u8);
        Item {
            last,
            hovered,
            clicked,
            active: is(items.active),
            activated: is(items.active) && !is(items.active_previous),
            deactivated,
            deactivated_after_edit: deactivated && items.deactivated.edited,
            focused: is(items.focused) && self.windows.focused == Some(self.current_window()),
        }
    }

    /// Whether the mouse is over the last item, with options for what may be in the way and for
    /// how long to wait.
    ///
    /// Ported from `IsItemHovered`.
    pub fn item_hovered(&mut self, flags: HoveredFlags) -> bool {
        if !self.item_hovered_now(flags) {
            return false;
        }
        let delay = if flags.contains(HoveredFlags::DELAY_NORMAL) {
            self.style.hover_delay_normal
        } else if flags.contains(HoveredFlags::DELAY_SHORT) {
            self.style.hover_delay_short
        } else {
            0.0
        };
        if delay <= 0.0 && !flags.contains(HoveredFlags::STATIONARY) {
            return true;
        }
        let last = self.items.last;
        // Items without an ID are told apart by their place.
        let id = last.id.unwrap_or_else(|| {
            let window = &self.windows[self.current_window()];
            let pos = last.rect.min - window.pos;
            window.id.key((pos.x.to_bits(), pos.y.to_bits()))
        });
        let items = &mut self.items;
        if flags.contains(HoveredFlags::NO_SHARED_DELAY) && items.delay_id_previous != Some(id) {
            items.delay_time = 0.0;
        }
        items.delay_id = Some(id);
        if flags.contains(HoveredFlags::STATIONARY) && items.stationary_id != Some(id) {
            let rested = self.input.stationary_time();
            self.repaint
                .after(self.style.hover_stationary_delay - rested);
            return false;
        }
        if items.delay_time < delay {
            self.repaint.after(delay - items.delay_time);
            return false;
        }
        true
    }

    /// [`item_hovered`](Self::item_hovered) without delays.
    fn item_hovered_now(&self, flags: HoveredFlags) -> bool {
        let (items, last) = (&self.items, self.items.last);
        if !last.status.contains(ItemStatus::HOVERED_RECT) {
            return false;
        }
        let current = self.current_window();
        if self.windows.hovered != Some(current)
            && !last.status.contains(ItemStatus::HOVERED_WINDOW)
            && !flags.contains(HoveredFlags::WHEN_OVERLAPPED_BY_WINDOW)
        {
            return false;
        }
        let window = &self.windows[current];
        if !flags.contains(HoveredFlags::WHEN_BLOCKED_BY_ACTIVE_ITEM)
            && items.active.is_some()
            && items.active != last.id
            && !items.active_allows_overlap
        {
            // A click on something that does not react makes the window active.
            let clicked_here = items.active == Some(window.move_id)
                && (last.id.is_none() || items.active_disabled == last.id);
            if !clicked_here {
                return false;
            }
        }
        if last.flags.contains(ItemFlags::DISABLED) && !flags.contains(HoveredFlags::WHEN_DISABLED)
        {
            return false;
        }
        // This is the title bar, but there have been items since that were skipped.
        if last.id == Some(window.move_id) && window.write_accessed {
            return false;
        }
        !(last.flags.contains(ItemFlags::ALLOW_OVERLAP)
            && last.id.is_some()
            && !flags.contains(HoveredFlags::WHEN_OVERLAPPED_BY_ITEM)
            && items.hovered_previous != last.id)
    }

    /// Submits an item: declares where it is and what its ID is, if it reacts to anything.
    /// Returns whether it can be seen; if not, there is no need to draw it.
    ///
    /// The rectangle can be different from the size given to [`item_size`](Self::item_size): an
    /// item that spreads over the available space takes part in the layout with its minimum
    /// size.
    ///
    /// Ported from `ItemAdd`.
    pub fn item_add(&mut self, rect: Rect, id: Option<Id>) -> bool {
        let current = self.current_window();
        let window = &mut self.windows[current];
        window.write_accessed = true;
        let clip = window.clip_rect;
        let items = &mut self.items;
        items.last = LastItem {
            id,
            rect,
            flags: items.flags,
            status: ItemStatus::empty(),
        };
        if let Some(id) = id {
            debug_assert!(
                id != window.id,
                "an item at the root of the window \"{}\" has an empty label; use \"##name\" for \
                 one that shows no text",
                window.name
            );
            items.keep_alive(id);
        }

        // Runs for every item, also for the ones out of sight.
        let is_visible = rect.overlaps(clip);
        let is_active = id.is_some() && (id == items.active || id == items.active_previous);
        if !is_visible && !is_active {
            return false;
        }
        if id.is_some() && items.deactivated.id == id {
            items.deactivated.until = self.frame_count;
        }
        if is_visible {
            items.last.status |= ItemStatus::VISIBLE;
        }
        if self
            .input
            .mouse_is_in(rect.intersect(clip), self.style.touch_extra_padding)
        {
            items.last.status |= ItemStatus::HOVERED_RECT;
        }
        true
    }

    /// Whether an item can react to the mouse. Unlike [`item_hovered`](Self::item_hovered) this
    /// is part of submitting it, and makes it the hovered item if it can.
    ///
    /// Ported from `ItemHoverable`.
    pub fn item_hoverable(&mut self, rect: Rect, id: Id) -> bool {
        let current = self.current_window();
        let flags = self.items.last.flags;
        let window = &mut self.windows[current];
        let items = &mut self.items;

        // Comparing only with the hovered item finds conflicts at nearly no cost.
        if items.hovered_previous == Some(id) && !flags.contains(ItemFlags::ALLOW_DUPLICATE_ID) {
            if self.config.highlight_id_conflicts {
                items.hovered_count += 1;
            }
            if items.conflicting == Some(id) {
                Painter::new(&mut window.draw_list, &mut self.shared)
                    .rect(rect.expand([1.0, 1.0]))
                    .stroke(Color::rgb(1.0, 0.0, 0.0), 2.0);
            }
        }

        let clipped = rect.intersect(window.clip_rect);
        if self.windows.hovered != Some(current)
            || !self
                .input
                .mouse_is_in(clipped, self.style.touch_extra_padding)
        {
            return false;
        }
        if items.hovered.is_some_and(|hovered| hovered != id) && !items.hovered_allows_overlap {
            return false;
        }
        if items.active.is_some_and(|active| active != id) && !items.active_allows_overlap {
            return false;
        }
        items.set_hovered(id);
        if flags.contains(ItemFlags::ALLOW_OVERLAP) {
            // An item that comes later may take the mouse away. Whether one does is known from
            // the last frame.
            items.hovered_allows_overlap = true;
            if items.hovered_previous != Some(id) {
                return false;
            }
        }
        if flags.contains(ItemFlags::DISABLED) {
            items.hovered_is_disabled = true;
            if items.active == Some(id) {
                self.clear_active_id();
            }
            return false;
        }
        true
    }

    /// Makes an item of the current window the one that is being used. It stays that for as long
    /// as it is submitted, until [`clear_active_id`](Self::clear_active_id).
    pub fn set_active_id(&mut self, id: Id) {
        self.set_active_id_in(id, self.current_window());
    }

    pub(crate) fn set_active_id_in(&mut self, id: Id, window: WindowIdx) {
        self.cancel_moving_window();
        self.items
            .set_active(Some(id), Some(window), self.frame_count);
    }

    pub fn clear_active_id(&mut self) {
        self.cancel_moving_window();
        self.items.set_active(None, None, self.frame_count);
    }

    /// Something else is about to become active.
    fn cancel_moving_window(&mut self) {
        if let Some(moving) = self.windows.moving
            && self.items.active == Some(self.windows[moving].move_id)
        {
            self.windows.moving = None;
        }
    }

    /// Notes that the last item has changed its value.
    ///
    /// Ported from `MarkItemEdited`.
    pub fn mark_edited(&mut self, id: Id) {
        let items = &mut self.items;
        items.last.status |= ItemStatus::EDITED;
        if items.active == Some(id) || items.active.is_none() {
            items.any_edited = true;
            items.active_was_edited = true;
        }
        if items.deactivated.id == Some(id) {
            items.deactivated.edited = true;
        }
    }

    /// Changes options for all items submitted inside.
    ///
    /// ```
    /// # use ur_gui::{ItemFlags, Ui};
    /// # fn example(ui: &mut Ui, count: &mut u32) {
    /// ui.with_item_flags(ItemFlags::BUTTON_REPEAT, true, |ui| {
    ///     if ui.button("More") {
    ///         *count += 1;
    ///     }
    /// });
    /// # }
    /// ```
    pub fn with_item_flags<R>(
        &mut self,
        flags: ItemFlags,
        enabled: bool,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = self.items.flags;
        self.items.flags.set(flags - ItemFlags::DISABLED, enabled);
        let result = content(self);
        self.items.flags = previous;
        result
    }

    /// If `disabled`, everything inside is dimmed and does not react. Otherwise it is as it
    /// would be without this: `disabled(false, ...)` inside of `disabled(true, ...)` does not
    /// turn anything back on.
    pub fn disabled<R>(&mut self, disabled: bool, content: impl FnOnce(&mut Self) -> R) -> R {
        let previous = (self.items.flags, self.style.alpha);
        if disabled && !self.items.flags.contains(ItemFlags::DISABLED) {
            self.items.flags |= ItemFlags::DISABLED;
            self.style.alpha *= self.style.disabled_alpha;
        }
        let result = content(self);
        (self.items.flags, self.style.alpha) = previous;
        result
    }
}
