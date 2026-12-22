use super::WindowIdx;
use crate::Ui;
use crate::item::HoveredFlags;
use crate::math::{Rect, Vec2};

bitflags::bitflags! {
    /// Which windows [`Ui::window_focused`] is about.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct FocusedFlags: u8 {
        /// Also if one of the current window's children has the focus.
        const CHILD_WINDOWS = 1 << 0;
        /// Ask about the outermost window instead of the current child window.
        const ROOT_WINDOW = 1 << 1;
        /// Any window will do.
        const ANY_WINDOW = 1 << 2;
        const ROOT_AND_CHILD_WINDOWS = Self::ROOT_WINDOW.bits() | Self::CHILD_WINDOWS.bits();
        /// Popups do not count as children of the window that they were opened from.
        const NO_POPUP_HIERARCHY = 1 << 3;
        /// Docked windows count as children of the window that they are docked in.
        const DOCK_HIERARCHY = 1 << 4;
    }
}

impl Ui {
    /// The size of the application's window, in logical pixels.
    pub fn display_size(&self) -> Vec2 {
        self.display_size
    }

    /// Where the current window is, including its title bar.
    pub fn window_rect(&self) -> Rect {
        self.windows[self.current_window()].rect()
    }

    /// Whether the current window is shown after it was not in the last frame.
    pub fn is_window_appearing(&self) -> bool {
        self.windows[self.current_window()].appearing
    }

    /// Whether the current window has the keyboard focus.
    pub fn is_window_focused(&self) -> bool {
        self.window_focused(FocusedFlags::empty())
    }

    /// Whether a window has the keyboard focus.
    pub fn window_focused(&self, flags: FocusedFlags) -> bool {
        let Some(focused) = self.windows.focused else {
            return false;
        };
        flags.contains(FocusedFlags::ANY_WINDOW)
            || self.is_meant(
                focused,
                flags.contains(FocusedFlags::ROOT_WINDOW),
                flags.contains(FocusedFlags::CHILD_WINDOWS),
                !flags.contains(FocusedFlags::NO_POPUP_HIERARCHY),
                flags.contains(FocusedFlags::DOCK_HIERARCHY),
            )
    }

    /// Whether the mouse is over the current window, and not over a child window or used by an
    /// item. To find out whether the mouse is meant for the application's own content, use
    /// [`FrameOutput::wants_mouse`](crate::FrameOutput::wants_mouse).
    pub fn is_window_hovered(&mut self) -> bool {
        self.window_hovered(HoveredFlags::empty())
    }

    /// Whether the mouse is over a window. Of the flags, only those for windows,
    /// `WHEN_BLOCKED_BY_POPUP`, `WHEN_BLOCKED_BY_ACTIVE_ITEM` and `STATIONARY` have a meaning.
    ///
    /// Ported from `IsWindowHovered`.
    pub fn window_hovered(&mut self, flags: HoveredFlags) -> bool {
        let Some(hovered) = self.windows.hovered else {
            return false;
        };
        let is_meant = flags.contains(HoveredFlags::ANY_WINDOW)
            || self.is_meant(
                hovered,
                flags.contains(HoveredFlags::ROOT_WINDOW),
                flags.contains(HoveredFlags::CHILD_WINDOWS),
                !flags.contains(HoveredFlags::NO_POPUP_HIERARCHY),
                flags.contains(HoveredFlags::DOCK_HIERARCHY),
            );
        if !is_meant || !self.is_content_hoverable(hovered, flags) {
            return false;
        }
        let items = &self.items;
        if !flags.contains(HoveredFlags::WHEN_BLOCKED_BY_ACTIVE_ITEM)
            && items.active.is_some()
            && !items.active_allows_overlap
            && items.active != Some(self.windows[hovered].move_id)
        {
            return false;
        }
        if flags.contains(HoveredFlags::STATIONARY) && items.stationary_window != Some(hovered) {
            let rested = self.input.stationary_time();
            self.repaint
                .after(self.style.hover_stationary_delay - rested);
            return false;
        }
        true
    }

    fn is_meant(
        &self,
        window: WindowIdx,
        from_root: bool,
        with_children: bool,
        with_popups: bool,
        with_docked: bool,
    ) -> bool {
        let mut current = self.current_window();
        if from_root {
            current = self.windows.root_with_popups(current, with_popups);
            if with_docked {
                current = self.windows[current].dock_root;
            }
        }
        if with_children {
            self.windows.is_child_of(window, current)
                || with_docked && self.windows.is_dock_child_of(window, current)
                || with_popups && self.windows.is_popup_of(window, current)
        } else {
            window == current
        }
    }
}
