//! Windows and child windows: their state, order and lifetime.
//!
//! Ported from `imgui.cpp`, "MAIN CODE", "WINDOW FOCUS" and "SCROLLING", and from `ImGuiWindow`
//! in `imgui_internal.h`. Upstream's windows point at each other; here they are kept in one
//! place and refer to each other by [`WindowIdx`].

mod begin;
mod builder;
mod decorations;
mod describe;
mod focus;
mod hover;
mod named;
mod query;
mod resize;
mod scroll;
mod size;

use std::ops::{Index, IndexMut};

pub(crate) use builder::WindowRequest;
pub use builder::{Child, Window};
pub(crate) use describe::WindowRect;
pub use query::FocusedFlags;
pub(crate) use scroll::ScrollAlign;

use crate::context::WindowSettings;
use crate::docking::WindowDock;
use crate::draw::{DrawData, DrawList, DrawShared, Splitter};
use crate::id::{Id, Storage};
use crate::item::{ItemStatus, LastItem};
use crate::layout::LayoutState;
use crate::math::{PixelGrid, Rect, Vec2};
use crate::viewport::{EnteredViewport, ViewportId};

bitflags::bitflags! {
    /// What a window looks like and can do. Methods of [`Window`] set the common ones.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct WindowFlags: u32 {
        const NO_TITLE_BAR = 1 << 0;
        /// The user cannot change the size.
        const NO_RESIZE = 1 << 1;
        /// The user cannot move the window.
        const NO_MOVE = 1 << 2;
        /// No scrollbars. The window can still be scrolled with the mouse wheel.
        const NO_SCROLLBAR = 1 << 3;
        /// Turning the mouse wheel does not scroll. In a child window it scrolls the parent.
        const NO_SCROLL_WITH_MOUSE = 1 << 4;
        /// The user cannot collapse the window to its title bar.
        const NO_COLLAPSE = 1 << 5;
        /// Always as large as the content.
        const ALWAYS_AUTO_RESIZE = 1 << 6;
        /// Neither a background nor a border.
        const NO_BACKGROUND = 1 << 7;
        /// Position and size are not part of the settings.
        const NO_SAVED_SETTINGS = 1 << 8;
        /// The mouse goes through the window as if it was not there.
        const NO_MOUSE_INPUTS = 1 << 9;
        /// Allow scrolling horizontally. Without this, content that is too wide is cut off.
        const HORIZONTAL_SCROLLBAR = 1 << 10;
        /// Do not take the focus when appearing.
        const NO_FOCUS_ON_APPEARING = 1 << 11;
        /// Stay behind other windows when clicked.
        const NO_BRING_TO_FRONT_ON_FOCUS = 1 << 12;
        const ALWAYS_VERTICAL_SCROLLBAR = 1 << 13;
        const ALWAYS_HORIZONTAL_SCROLLBAR = 1 << 14;
        /// Show a dot next to the title.
        const UNSAVED_DOCUMENT = 1 << 15;
        /// Leave space for a menu bar, which [`Ui::menu_bar`](crate::Ui::menu_bar) fills.
        const MENU_BAR = 1 << 16;
        /// The keyboard cannot be used to move around in the window.
        const NO_NAV_INPUTS = 1 << 17;
        /// The window cannot be chosen with Ctrl+Tab.
        const NO_NAV_FOCUS = 1 << 18;
        /// The window cannot be docked, and no other can be docked with it.
        const NO_DOCKING = 1 << 19;

        const NO_NAV = Self::NO_NAV_INPUTS.bits() | Self::NO_NAV_FOCUS.bits();
        const NO_INPUTS = Self::NO_MOUSE_INPUTS.bits() | Self::NO_NAV.bits();

        const NO_DECORATION = Self::NO_TITLE_BAR.bits()
            | Self::NO_RESIZE.bits()
            | Self::NO_SCROLLBAR.bits()
            | Self::NO_COLLAPSE.bits();
    }
}

bitflags::bitflags! {
    /// What a child window looks like and can do. Methods of [`Child`] set the common ones.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct ChildFlags: u16 {
        /// Draw a border, and keep the content away from it.
        const BORDER = 1 << 0;
        /// Keep the content away from the edge even without a border.
        const ALWAYS_USE_WINDOW_PADDING = 1 << 1;
        /// Let the user change the width, by the right edge. It becomes part of the settings.
        const RESIZE_X = 1 << 2;
        /// Let the user change the height, by the lower edge. It becomes part of the settings.
        const RESIZE_Y = 1 << 3;
        /// As wide as the content. It is only measured while the child window can be seen.
        const AUTO_RESIZE_X = 1 << 4;
        /// As high as the content. It is only measured while the child window can be seen.
        const AUTO_RESIZE_Y = 1 << 5;
        /// Measure the content even if it cannot be seen, which is slower.
        const ALWAYS_AUTO_RESIZE = 1 << 6;
        /// Look like a widget with a frame.
        const FRAME_STYLE = 1 << 7;
        /// Let the arrow keys go from the parent into the child window and back as if there was no
        /// border between them.
        const NAV_FLATTENED = 1 << 8;
    }
}

/// When to apply a position, a size and so on given by the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cond {
    /// In every frame. The user cannot change it.
    Always,
    /// Once each time the application runs.
    Once,
    /// If the window has never been shown before, going by the settings.
    FirstUseEver,
    /// Whenever the window is shown after it was not.
    Appearing,
}

impl Cond {
    const fn bit(self) -> u8 {
        1 << self as u8
    }

    const ALL: u8 =
        Self::Always.bit() | Self::Once.bit() | Self::FirstUseEver.bit() | Self::Appearing.bit();
}

/// The conditions under which something may still be set. Starts out with all.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Allowed(u8);

impl Allowed {
    pub const ALL: Self = Self(Cond::ALL);

    fn allows(self, cond: Cond) -> bool {
        self.0 & cond.bit() != 0
    }

    fn set(&mut self, cond: Cond, allowed: bool) {
        if allowed {
            self.0 |= cond.bit();
        } else {
            self.0 &= !cond.bit();
        }
    }

    /// Whether something may be set now, which it is then not for the next time.
    pub fn take(&mut self, cond: Cond) -> bool {
        let allowed = self.allows(cond);
        if allowed {
            self.0 = Cond::Always.bit();
        }
        allowed
    }
}

/// What a window is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Role {
    /// Including child windows.
    #[default]
    Window,
    Popup,
    Modal,
    /// Opened by an entry of a menu bar.
    Menu,
    /// Opened by an entry of another menu.
    Submenu,
    Tooltip,
}

impl Role {
    pub fn is_popup(self) -> bool {
        !matches!(self, Self::Window | Self::Tooltip)
    }

    pub fn is_menu(self) -> bool {
        matches!(self, Self::Menu | Self::Submenu)
    }
}

/// Refers to a window. Windows are never removed, only their buffers are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WindowIdx(u32);

impl WindowIdx {
    /// For going through all windows, see [`Windows::len`].
    pub fn from_index(index: usize) -> Self {
        Self(index as u32)
    }

    #[cfg(test)]
    pub fn for_test() -> Self {
        Self(0)
    }
}

/// What a window around a dock node is drawn in: backgrounds below everything else, since the
/// docked windows come later.
pub(crate) const HOST_BACKGROUND: usize = 0;
pub(crate) const HOST_CONTENT: usize = 1;

/// The ID of the tab that a window has when it is docked.
pub(crate) fn tab_id_of(window: Id) -> Id {
    window.child("#TAB")
}

/// The part of a window's name that is part of the settings. What comes before the marker may be
/// different every time.
pub(crate) fn saved_name(name: &str) -> &str {
    name.rfind("###").map_or(name, |at| &name[at..])
}

/// Everything that is remembered of a window. All rectangles and positions count from the main
/// viewport, whichever one the window is in.
///
/// ```text
/// outer rect:     pos and size
/// inner_rect:     without title bar and scrollbars
/// inner_clip:     without the border, cut off at the parent and the viewport
/// work_rect:      what the content may use, moves with scrolling
/// ```
#[derive(Debug)]
pub(crate) struct WindowState {
    pub name: String,
    pub id: Id,
    /// Active while the window is moved, and the item of its title bar.
    pub move_id: Id,
    pub tab_id: Id,
    pub flags: WindowFlags,
    pub child_flags: ChildFlags,
    /// It is laid out like an item in its parent.
    pub is_child: bool,
    pub role: Role,
    /// Which one of the popups that share this window it shows.
    pub popup_id: Option<Id>,

    pub pos: Vec2,
    /// As it is shown: only the title bar if it is collapsed.
    pub size: Vec2,
    pub full_size: Vec2,
    /// Of the last frame, without padding.
    pub content_size: Vec2,
    /// Including what would like to have more space than it was given.
    pub ideal_content_size: Vec2,
    /// Set by the application. 0 is not set.
    pub explicit_content_size: Vec2,

    // Fixed at the beginning of a frame, so that changes to the style within the window do
    // not affect it.
    pub padding: Vec2,
    pub rounding: f32,
    pub border_size: f32,
    pub title_bar_height: f32,
    /// 0 if there is none.
    pub menu_bar_height: f32,
    /// How far the first menu is from the upper left corner of the bar.
    pub menu_bar_offset: Vec2,
    /// Of the current font.
    pub line_height: f32,

    pub scroll: Vec2,
    pub scroll_max: Vec2,
    /// Where to scroll to in the next frame, for each axis.
    scroll_target: [Option<scroll::ScrollTarget>; 2],
    /// Where the content is gliding to.
    glide: [Option<scroll::Glide>; 2],
    /// Which scrollbars are shown: the horizontal one and the vertical one.
    pub has_scrollbar: [bool; 2],
    /// The width of the vertical one and the height of the horizontal one.
    pub scrollbar_sizes: Vec2,
    /// A bit for each of the last frames, set if the horizontal scrollbar came or went.
    scrollbar_toggles: u8,

    /// The user can close it.
    pub has_close_button: bool,
    /// Shown in this frame.
    pub active: bool,
    pub was_active: bool,
    /// It was shown at some time, and not only created for widgets that might come.
    was_shown: bool,
    /// Something was added to it in this frame.
    pub write_accessed: bool,
    pub collapsed: bool,
    pub wants_collapse_toggle: bool,
    /// Items have no effect, since they could not be seen.
    pub skip_items: bool,
    /// It can be seen after it could not. For a docked window that is also when its tab is
    /// selected.
    pub appearing: bool,
    /// The same without that: it was not shown in the last frame.
    is_opened: bool,
    /// Exists, but is not drawn.
    pub hidden: bool,
    /// While it appears.
    entrance: Option<Entrance>,
    /// How many more frames to be hidden for, without needing the items.
    hidden_frames_skip: u8,
    /// How many more frames to be hidden for, but with items, to measure them.
    hidden_frames_measure: u8,
    /// How many more frames to adjust the size to the content for.
    auto_fit_frames: [u8; 2],
    auto_fit_only_grows: bool,
    /// How often it was begun in this frame.
    pub begin_count: u32,
    /// How many windows were begun before it in this frame.
    pub begin_order: u32,

    /// The edge that can be, or is being dragged.
    border_hovered: Option<crate::math::Dir>,
    border_held: Option<crate::math::Dir>,

    /// The mouse goes through it here.
    pub hole: Option<Rect>,
    pub dock: WindowDock,

    /// `None` if that has to be decided when it begins.
    pub viewport: Option<ViewportId>,
    /// The viewport is there for this window.
    pub owns_viewport: bool,
    /// It may reach beyond the viewport, on this monitor.
    pub monitor: Option<usize>,
    /// That of the viewport.
    grid: PixelGrid,

    pos_allowed: Allowed,
    size_allowed: Allowed,
    collapsed_allowed: Allowed,
    /// A position given with a pivot, which needs the size to be known.
    pivot_pos: Option<(Vec2, Vec2)>,
    /// On which side of what it belongs to a popup was put.
    pub auto_pos_side: Option<crate::math::Dir>,

    pub ids: Vec<Id>,
    pub layout: LayoutState,

    /// Space at the upper left that does not scroll, for the frozen rows and columns of a table.
    pub frozen_size: Vec2,

    /// The part of the window that is not cut off by the parent or the viewport.
    pub outer_clipped: Rect,
    pub inner_rect: Rect,
    pub inner_clip: Rect,
    pub work_rect: Rect,
    /// Like `work_rect`, but no larger than what can be seen without scrolling.
    pub content_region: Rect,
    /// What is drawn is cut off here.
    pub clip_rect: Rect,

    last_frame_active: u64,
    last_time_active: f64,
    /// The last frame in which it was given the focus.
    last_frame_focused: u64,

    pub draw_list: DrawList,
    /// For a window around dock nodes, see [`HOST_BACKGROUND`].
    pub channels: Splitter,
    is_compacted: bool,

    /// For child windows and submenus, which are drawn along with it. For a docked window, this is
    /// the one around its node.
    pub parent: Option<WindowIdx>,
    /// The outermost window, which is itself if there is no parent, or if it is docked.
    pub root: WindowIdx,
    /// The same, but for a docked window it is the one that it is docked in. That is what is moved,
    /// and brought to the front.
    pub dock_root: WindowIdx,
    /// The window that this one was begun in.
    pub opener: Option<WindowIdx>,
    /// The child window that had the focus last.
    pub last_focused_child: Option<WindowIdx>,
    pub nav: crate::nav::WindowNav,
    /// How the last item in the parent is doing, if that is this window.
    child_status: ItemStatus,
    pub child_id: Id,
}

/// How a window is drawn while it appears.
#[derive(Clone, Copy, Debug)]
struct Entrance {
    /// What it grows from.
    origin: Vec2,
    scale: f32,
    alpha: f32,
}

impl WindowState {
    fn new(name: &str, id: Id, idx: WindowIdx, shared: &DrawShared) -> Self {
        let zero = Rect::default();
        Self {
            name: name.to_owned(),
            id,
            move_id: id.child("#MOVE"),
            tab_id: tab_id_of(id),
            flags: WindowFlags::empty(),
            child_flags: ChildFlags::empty(),
            is_child: false,
            role: Role::Window,
            popup_id: None,
            pos: Vec2::ZERO,
            size: Vec2::ZERO,
            full_size: Vec2::ZERO,
            content_size: Vec2::ZERO,
            ideal_content_size: Vec2::ZERO,
            explicit_content_size: Vec2::ZERO,
            padding: Vec2::ZERO,
            rounding: 0.0,
            border_size: 0.0,
            title_bar_height: 0.0,
            menu_bar_height: 0.0,
            menu_bar_offset: Vec2::ZERO,
            line_height: 0.0,
            scroll: Vec2::ZERO,
            scroll_max: Vec2::ZERO,
            scroll_target: [None; 2],
            glide: [None; 2],
            has_scrollbar: [false; 2],
            scrollbar_sizes: Vec2::ZERO,
            scrollbar_toggles: 0,
            has_close_button: false,
            active: false,
            was_active: false,
            was_shown: false,
            write_accessed: false,
            collapsed: false,
            wants_collapse_toggle: false,
            skip_items: false,
            appearing: false,
            is_opened: false,
            hidden: false,
            entrance: None,
            hidden_frames_skip: 0,
            hidden_frames_measure: 0,
            auto_fit_frames: [0; 2],
            auto_fit_only_grows: false,
            begin_count: 0,
            begin_order: 0,
            hole: None,
            dock: WindowDock::default(),
            viewport: None,
            owns_viewport: false,
            monitor: None,
            grid: PixelGrid::new(1.0),
            border_hovered: None,
            border_held: None,
            pos_allowed: Allowed(Cond::ALL),
            size_allowed: Allowed(Cond::ALL),
            collapsed_allowed: Allowed(Cond::ALL),
            pivot_pos: None,
            auto_pos_side: None,
            ids: vec![id],
            layout: LayoutState::default(),
            frozen_size: Vec2::ZERO,
            outer_clipped: zero,
            inner_rect: zero,
            inner_clip: zero,
            work_rect: zero,
            content_region: zero,
            clip_rect: zero,
            last_frame_active: 0,
            last_time_active: 0.0,
            last_frame_focused: 0,
            draw_list: DrawList::new(shared, 1.0),
            channels: Splitter::default(),
            is_compacted: false,
            parent: None,
            root: idx,
            dock_root: idx,
            opener: None,
            last_focused_child: None,
            nav: crate::nav::WindowNav::new(id, idx),
            child_status: ItemStatus::empty(),
            child_id: id,
        }
    }

    pub fn rect(&self) -> Rect {
        Rect::from_min_size(self.pos, self.size)
    }

    /// Moves it along with everything that is known about it from the last frame.
    pub fn translate(&mut self, offset: Vec2) {
        self.pos += offset;
        self.layout.translate(offset);
        for rect in [
            &mut self.outer_clipped,
            &mut self.inner_rect,
            &mut self.inner_clip,
            &mut self.work_rect,
            &mut self.content_region,
            &mut self.clip_rect,
        ] {
            *rect = rect.translate(offset);
        }
        self.hole = self.hole.map(|hole| hole.translate(offset));
    }

    pub fn title_bar_rect(&self) -> Rect {
        Rect::from_min_size(self.pos, [self.full_size.x, self.title_bar_height])
    }

    /// Where the menu bar is, inside of the border.
    pub fn menu_bar_rect(&self) -> Rect {
        let top = self.pos.y + self.title_bar_height;
        Rect::new(
            [self.pos.x + self.border_size, top],
            [
                self.pos.x + self.size.x - self.border_size,
                top + self.menu_bar_height,
            ],
        )
    }

    pub fn has_title_bar(&self) -> bool {
        !self.flags.contains(WindowFlags::NO_TITLE_BAR)
    }

    /// Whether the size follows from the content.
    fn auto_resizes(&self) -> bool {
        self.flags.contains(WindowFlags::ALWAYS_AUTO_RESIZE)
    }

    /// Whether the size is still being adjusted to the content.
    pub fn is_auto_fitting(&self) -> bool {
        self.auto_fit_frames != [0, 0]
    }

    pub fn is_visible(&self) -> bool {
        self.active && !self.hidden
    }

    /// Whether it was begun in this frame, or whenever that was.
    pub fn is_begun_in(&self, frame: u64) -> bool {
        self.last_frame_active == frame
    }

    pub fn is_pos_allowed(&self, cond: Cond) -> bool {
        self.pos_allowed.allows(cond)
    }

    /// It is laid out inside of its parent, as a child window or as a docked one.
    pub fn is_inside_parent(&self) -> bool {
        self.is_child || self.dock.is_active
    }

    /// Hides it for some frames, in which its items do not matter.
    pub fn hide_without_items(&mut self, frames: u8) {
        self.hidden_frames_skip = frames;
    }

    fn set_cond_allowed(&mut self, cond: Cond, allowed: bool) {
        self.pos_allowed.set(cond, allowed);
        self.size_allowed.set(cond, allowed);
        self.collapsed_allowed.set(cond, allowed);
        self.dock.allowed.set(cond, allowed);
    }

    /// Position and size as saved, or `None` to start afresh.
    ///
    /// Ported from `ApplyWindowSettings`.
    fn apply_settings(&mut self, settings: Option<&WindowSettings>, grid: PixelGrid) {
        if let Some(settings) = settings {
            if let Some(pos) = settings.pos {
                self.pos = grid.round(pos);
            }
            if let Some(size) = settings.size {
                self.full_size = grid.round(size);
                self.size = self.full_size;
            }
            self.collapsed = settings.collapsed;
            self.dock.id = settings.dock_id;
            self.dock.order = settings.dock_order;
            // A layout only knows where it is docked, and not how large it is otherwise.
            if settings.pos.is_some() || settings.size.is_some() {
                self.set_cond_allowed(Cond::FirstUseEver, false);
            }
            // That it is not docked may be what the user wants.
            self.dock.allowed.set(Cond::FirstUseEver, false);
        }
        // Otherwise the size of the content would be a random value the first time.
        self.layout.cursor_start = self.pos;
        self.layout.cursor_max = self.pos;
        self.layout.ideal_max = self.pos;
        if self.auto_resizes() {
            self.auto_fit_frames = [2, 2];
            self.auto_fit_only_grows = false;
        } else {
            self.auto_fit_frames = [self.size.x, self.size.y].map(|s| if s <= 0.0 { 2 } else { 0 });
            self.auto_fit_only_grows = self.is_auto_fitting();
        }
    }
}

/// A window that is being added to.
#[derive(Debug)]
struct StackEntry {
    window: WindowIdx,
    /// Restored when the window ends.
    parent_last_item: LastItem,
    clip_rect: Rect,
    entered: EnteredViewport,
}

#[derive(Debug, Default)]
pub(crate) struct Windows {
    arena: Vec<WindowState>,
    by_id: Storage<WindowIdx>,
    /// All windows from back to front, children after their parents.
    display_order: Vec<WindowIdx>,
    /// For sorting, kept so that it does not allocate.
    sort_buffer: Vec<WindowIdx>,
    /// Windows without a parent, the one focused last at the end.
    pub focus_order: Vec<WindowIdx>,
    stack: Vec<StackEntry>,
    /// How many windows were begun in this frame.
    begun: u32,
    /// Which ones, and beyond that those of the last frame.
    last_begun: Vec<WindowIdx>,

    /// The window under the mouse.
    pub hovered: Option<WindowIdx>,
    /// The same, but without the one that is being moved.
    pub hovered_under_moving: Option<WindowIdx>,
    /// The window with the keyboard focus, possibly a child.
    pub focused: Option<WindowIdx>,
    /// The focused window and its parents, from the inside out.
    pub focus_path: Vec<Id>,
    /// The window the mouse moves. This may be a child, in which case its root moves.
    pub moving: Option<WindowIdx>,
    wheeling: scroll::Wheeling,
    resizing: resize::Resizing,
    scrollbar: decorations::ScrollbarDrag,
}

impl Index<WindowIdx> for Windows {
    type Output = WindowState;
    #[inline]
    fn index(&self, idx: WindowIdx) -> &WindowState {
        &self.arena[idx.0 as usize]
    }
}

impl IndexMut<WindowIdx> for Windows {
    #[inline]
    fn index_mut(&mut self, idx: WindowIdx) -> &mut WindowState {
        &mut self.arena[idx.0 as usize]
    }
}

impl Windows {
    /// The window that is being added to.
    ///
    /// # Panics
    ///
    /// Outside of a frame.
    #[inline]
    pub fn current(&self) -> WindowIdx {
        self.stack
            .last()
            .expect("there is no window outside of a frame")
            .window
    }

    pub fn current_or_none(&self) -> Option<WindowIdx> {
        self.stack.last().map(|entry| entry.window)
    }

    pub fn is_being_added_to(&self, idx: WindowIdx) -> bool {
        self.stack.iter().any(|entry| entry.window == idx)
    }

    /// The popup that is being added to.
    pub fn innermost_popup(&self) -> Option<WindowIdx> {
        let mut windows = self.stack.iter().rev().map(|entry| entry.window);
        windows.find(|&idx| self[idx].role.is_popup())
    }

    pub fn len(&self) -> usize {
        self.arena.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &WindowState> {
        self.arena.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut WindowState> {
        self.arena.iter_mut()
    }

    /// The window whose title bar stands for this one, going from popups to where they were
    /// opened, and from docked windows to the one that they are docked in.
    pub fn title_root(&self, idx: WindowIdx) -> WindowIdx {
        let mut idx = self.title_root_in_tree(idx);
        while self[idx].dock.is_active
            && let Some(host) = self[idx].parent
        {
            idx = self.title_root_in_tree(host);
        }
        idx
    }

    /// The same, but not further than to a docked window.
    pub fn title_root_in_tree(&self, idx: WindowIdx) -> WindowIdx {
        let mut idx = self[idx].root;
        while self[idx].role != Role::Modal
            && self[idx].role != Role::Window
            && let Some(opener) = self[idx].opener
        {
            idx = self[opener].root;
        }
        idx
    }

    /// The outermost window around `idx`, or around the one that a popup was opened from.
    pub fn root_with_popups(&self, idx: WindowIdx, with_popups: bool) -> WindowIdx {
        let mut idx = self[idx].root;
        while with_popups
            && self[idx].role.is_popup()
            && let Some(opener) = self[idx].opener
        {
            idx = self[opener].root;
        }
        idx
    }

    /// Whether `idx` is in a popup that was opened from `parent`, or by such a popup.
    pub fn is_popup_of(&self, idx: WindowIdx, parent: WindowIdx) -> bool {
        let mut idx = self[idx].root;
        while self[idx].role.is_popup()
            && let Some(opener) = self[idx].opener
        {
            if self.is_child_of(opener, parent) {
                return true;
            }
            idx = self[opener].root;
        }
        false
    }

    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    pub fn find(&self, id: Id) -> Option<WindowIdx> {
        self.by_id.get(id).copied()
    }

    /// The same for the window that is begun next. That is nearly always the one that came at this
    /// place in the last frame.
    pub fn find_next(&self, id: Id) -> Option<WindowIdx> {
        let guess = self.last_begun.get(self.begun as usize).copied();
        guess
            .filter(|&idx| self[idx].id == id)
            .or_else(|| self.find(id))
    }

    /// Notes that a window is begun for the first time in this frame, and returns how many there were
    /// before.
    pub fn note_begun(&mut self, idx: WindowIdx) -> u32 {
        let order = self.begun;
        self.begun += 1;
        match self.last_begun.get_mut(order as usize) {
            Some(place) => *place = idx,
            None => self.last_begun.push(idx),
        }
        order
    }

    /// Ported from `CreateNewWindow`.
    fn create(&mut self, name: &str, id: Id, flags: WindowFlags, shared: &DrawShared) -> WindowIdx {
        let idx = WindowIdx(self.arena.len() as u32);
        let mut window = WindowState::new(name, id, idx, shared);
        window.flags = flags;
        self.arena.push(window);
        self.by_id.insert(id, idx);
        if flags.contains(WindowFlags::NO_BRING_TO_FRONT_ON_FOCUS) {
            self.display_order.insert(0, idx);
        } else {
            self.display_order.push(idx);
        }
        idx
    }

    /// Windows have to be shown again in each frame. Those that have not been since
    /// `compact_before` give back their memory.
    pub fn begin_frame(&mut self, compact_before: f64) {
        for window in &mut self.arena {
            window.was_active = window.active;
            window.was_shown |= window.active;
            window.active = false;
            window.write_accessed = false;
            window.begin_count = 0;
            if !window.was_active
                && !window.is_compacted
                && window.last_time_active < compact_before
            {
                window.is_compacted = true;
                window.draw_list.compact();
                window.ids.shrink_to_fit();
                window.layout.children = Vec::new();
                window.channels = Splitter::default();
            }
        }
        // Only if the application did not get to the end of the last frame.
        self.stack.clear();
        self.begun = 0;
    }

    /// Puts all child windows behind their parents, which is where they are drawn and looked
    /// for with the mouse. Not done when a window gets the focus, since its children may not
    /// exist yet.
    pub fn sort_by_parent(&mut self) {
        let order = std::mem::take(&mut self.display_order);
        let mut sorted = std::mem::take(&mut self.sort_buffer);
        sorted.clear();
        for &idx in &order {
            // An active child is added by its parent.
            if !(self[idx].active && self[idx].parent.is_some()) {
                self.add_with_children(idx, &mut sorted);
            }
        }
        debug_assert_eq!(sorted.len(), order.len());
        self.display_order = sorted;
        self.sort_buffer = order;
    }

    fn add_with_children(&self, idx: WindowIdx, out: &mut Vec<WindowIdx>) {
        out.push(idx);
        if self[idx].active {
            for &child in &self[idx].layout.children {
                if self[child].active {
                    self.add_with_children(child, out);
                }
            }
        }
    }

    /// Hands over the draw lists of all windows in a viewport, from back to front. `dim` is drawn
    /// right behind the window that goes with it.
    ///
    /// `front` are drawn after the others, whatever their order is.
    pub fn draw(
        &mut self,
        viewport: ViewportId,
        data: &mut DrawData,
        mut dim: Option<(WindowIdx, &mut DrawList)>,
        front: [Option<WindowIdx>; 2],
    ) {
        let layer_of = |windows: &Self, idx| match front.iter().position(|w| *w == Some(idx)) {
            Some(at) => at + 1,
            // Tooltips are in front of everything.
            None if windows[idx].role == Role::Tooltip => 3,
            None => 0,
        };
        for layer in 0..4 {
            for i in 0..self.display_order.len() {
                let idx = self.display_order[i];
                if self[idx].parent.is_some() || layer_of(self, idx) != layer {
                    continue;
                }
                if let Some((_, list)) = dim.take_if(|(behind, _)| *behind == idx) {
                    data.add_list(list);
                }
                self.draw_with_children(idx, viewport, data, None);
            }
        }
    }

    /// `entrance` is that of the window around it.
    fn draw_with_children(
        &mut self,
        idx: WindowIdx,
        viewport: ViewportId,
        data: &mut DrawData,
        entrance: Option<Entrance>,
    ) {
        if !self[idx].is_visible() {
            return;
        }
        // Menus may be somewhere else than the one that opens them.
        let is_inside = self[idx].is_inside_parent() || self[idx].dock.is_active;
        let entrance = entrance.filter(|_| is_inside).or(self[idx].entrance);
        if self[idx].viewport == Some(viewport) {
            let list = &mut self[idx].draw_list;
            if let Some(Entrance {
                origin,
                scale,
                alpha,
            }) = entrance
            {
                list.scale_and_fade(origin, scale, alpha);
            }
            data.add_list(list);
        }
        for i in 0..self[idx].layout.children.len() {
            self.draw_with_children(self[idx].layout.children[i], viewport, data, entrance);
        }
    }

    /// Puts what the windows around dock nodes have drawn into its final order.
    pub fn merge_channels(&mut self) {
        for window in &mut self.arena {
            if window.dock.is_host && window.active {
                window.channels.merge(&mut window.draw_list);
            }
        }
    }

    /// Of a window and those that are drawn along with it, the one drawn last.
    ///
    /// Ported from `FindFrontMostVisibleChildWindow`.
    pub fn frontmost_child(&self, idx: WindowIdx) -> WindowIdx {
        let children = self[idx].layout.children.iter().rev();
        let mut visible = children.filter(|child| self[**child].is_visible());
        visible
            .next()
            .map_or(idx, |&child| self.frontmost_child(child))
    }

    /// Whether a window has not come to rest: it has only appeared or gone, or the next frame
    /// will find its content larger or smaller than this one did.
    pub fn needs_another_frame(&self) -> bool {
        self.arena.iter().any(|window| {
            let grid = window.grid;
            if !window.active {
                return window.was_active;
            }
            window.hidden_frames_measure > 0
                || window.is_auto_fitting()
                || window.appearing
                || window.wants_collapse_toggle
                || window.dock.wants_close
                || window.is_about_to_scroll(grid)
                || window.content_sizes(grid) != (window.content_size, window.ideal_content_size)
        })
    }

    /// Changes a window for which settings have just been loaded.
    pub fn apply_settings(&mut self, id: Id, settings: &WindowSettings, grid: PixelGrid) {
        if let Some(idx) = self.find(id) {
            self[idx].apply_settings(Some(settings), grid);
        }
    }

    /// Brings the saved settings up to date.
    pub fn store_settings(&self, settings: &mut Storage<WindowSettings>) {
        for window in &self.arena {
            if window.flags.contains(WindowFlags::NO_SAVED_SETTINGS) || !window.was_shown {
                continue;
            }
            let name = if window.is_child {
                &window.name
            } else {
                saved_name(&window.name)
            };
            // How large it is without being docked is all that it does not know by itself.
            let size = if window.dock.is_active {
                window.dock.floating_size
            } else {
                Some(window.full_size)
            };
            settings.insert(
                window.id,
                WindowSettings {
                    name: name.to_owned(),
                    is_child: window.is_child,
                    pos: (!window.is_child).then_some(window.pos),
                    size: size.filter(|_| !window.auto_resizes()),
                    collapsed: window.collapsed,
                    dock_id: window.dock.id,
                    dock_order: window.dock.order.filter(|_| window.dock.id.is_some()),
                    last_used: None,
                },
            );
        }
    }
}
