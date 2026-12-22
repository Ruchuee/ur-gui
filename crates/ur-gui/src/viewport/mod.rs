//! Viewports: the windows of the operating system that windows of ur-gui are in.
//!
//! Ported from `imgui.cpp`, "VIEWPORTS, PLATFORM WINDOWS", and `ImGuiViewport` in `imgui.h`.
//! There always is the *main viewport*, which is the application's own window. If the platform
//! allows it, a window that does not fit into that gets a viewport of its own.
//!
//! Upstream calls functions of the backends to create and move windows, and to ask them how they
//! are doing. Here each frame results in a list of the windows that there should be, and what
//! happens to them is reported by [`ViewportEvent`]s. The other difference is where positions are
//! counted from: always from the main viewport, and not from the corner of a monitor if there can
//! be several. So nothing in an application depends on that, and moving its window moves everything
//! in it without anybody having to know.

mod select;
mod update;

use std::ops::{Index, IndexMut};

use crate::Ui;
use crate::context::CurrentFont;
use crate::draw::{DrawData, DrawList, DrawShared, ListOwner, Painter, Subpixels};
use crate::math::{PixelGrid, Rect, Vec2};
use crate::style::Style;
use crate::window::WindowIdx;

/// Identifies a [`Viewport`]. It is not used again after that is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ViewportId(u32);

impl ViewportId {
    /// The application's own window, which is always there.
    pub const MAIN: Self = Self(0);
}

/// A window of the operating system that windows of ur-gui are in. See [`Ui::viewport`].
///
/// Positions are in logical pixels, and count from the upper left corner of the main viewport's
/// content.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Viewport {
    pub id: ViewportId,
    /// Everything inside of its frame, if it has one.
    pub rect: Rect,
    /// What a [`main_menu_bar`](Ui::main_menu_bar) leaves of it.
    pub work_rect: Rect,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    /// How the pixels are made up, if text in it can make use of that.
    pub subpixels: Subpixels,
}

/// A monitor, for keeping windows on the screen. See
/// [`Context::set_monitors`](crate::Context::set_monitors).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    /// Where it is, in logical pixels, counted from the upper left corner of the main viewport's
    /// content.
    pub rect: Rect,
    /// The part that is not used by the system, for example for a task bar.
    pub work_rect: Rect,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    /// How the pixels are made up, for text in windows on it that are not the main one.
    pub subpixels: Subpixels,
}

bitflags::bitflags! {
    /// What the window of a viewport should be like.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct ViewportFlags: u16 {
        /// Without the title bar and the border of the system.
        const NO_DECORATION = 1 << 0;
        /// Do not list it in the task bar.
        const NO_TASK_BAR_ICON = 1 << 1;
        /// It does not get the focus when it appears.
        const NO_FOCUS_ON_APPEARING = 1 << 2;
        /// It does not get the focus when it is clicked. Not possible on all platforms.
        const NO_FOCUS_ON_CLICK = 1 << 3;
        /// The mouse goes through it.
        const NO_INPUTS = 1 << 4;
        /// It is in front of all others.
        const TOP_MOST = 1 << 5;
    }
}

/// What has happened to the window of a viewport. See
/// [`Context::push_viewport_event`](crate::Context::push_viewport_event).
///
/// Only what the user or the system has done is worth reporting, not that a wish of ur-gui has come
/// true.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ViewportEvent {
    /// Not for the main viewport, whose position is always zero.
    Moved {
        /// Of its content.
        pos: Vec2,
        /// Which one of the monitors that is on. Its scale is used from now on.
        monitor: Option<usize>,
    },
    /// Not for the main viewport, see [`Context::set_display`](crate::Context::set_display).
    Resized(Vec2),
    /// It has got the keyboard focus, or lost it.
    Focused(bool),
    Minimized(bool),
    /// Its close button was pressed. This closes the windows in it that can be closed.
    CloseRequested,
}

/// A window that the platform should show in addition to the main one, and what to draw into it.
#[derive(Clone, Debug)]
pub struct ViewportOutput {
    pub id: ViewportId,
    /// Of its content, in logical pixels, counted from the upper left corner of the main viewport's
    /// content.
    pub pos: Vec2,
    /// Of its content, in logical pixels.
    pub size: Vec2,
    /// Physical pixels per logical pixel, which is that of the monitor.
    pub scale: f32,
    /// Which one of the monitors it is on. The position has to be understood in that one's terms:
    /// between monitors with different scales, there may be gaps.
    pub monitor: Option<usize>,
    pub title: String,
    pub flags: ViewportFlags,
    /// The one that it belongs to, and should be in front of.
    pub parent: Option<ViewportId>,
    /// The texture requests in the [`FrameOutput`](crate::FrameOutput) come first.
    pub draw_data: DrawData,
}

/// Ported from `ImGuiViewportP`.
#[derive(Debug)]
pub(crate) struct ViewportState {
    pub id: ViewportId,
    /// The window that it is there for. The main viewport has none.
    pub window: Option<WindowIdx>,
    pub pos: Vec2,
    pub size: Vec2,
    pub grid: PixelGrid,
    pub monitor: Option<usize>,
    /// Of the pixels that text in it is drawn to.
    pub subpixels: Subpixels,
    pub flags: ViewportFlags,
    pub parent: Option<ViewportId>,
    last_active: u64,
    /// Higher for those that had the focus later. That is what is known about which one is in front.
    stamp: u32,
    /// One of its windows had the focus when it last had that of the system.
    had_focused_window: bool,
    /// The platform knows about it.
    is_shown: bool,
    is_minimized: bool,
    // Set by the platform, for one frame.
    was_moved: bool,
    was_resized: bool,
    pub wants_close: bool,

    /// Everything behind this window is darkened.
    pub dim_behind: Option<WindowIdx>,
    /// Behind all windows.
    pub background: DrawList,
    /// In front of all windows.
    pub foreground: DrawList,
    /// Darkens what is behind a modal window.
    pub dim: DrawList,
}

impl ViewportState {
    fn new(id: ViewportId, shared: &DrawShared) -> Self {
        Self {
            id,
            window: None,
            pos: Vec2::ZERO,
            size: Vec2::ZERO,
            grid: PixelGrid::new(1.0),
            monitor: None,
            subpixels: Subpixels::Unknown,
            flags: ViewportFlags::empty(),
            parent: None,
            last_active: 0,
            stamp: 0,
            had_focused_window: false,
            is_shown: id == ViewportId::MAIN,
            is_minimized: false,
            was_moved: false,
            was_resized: false,
            wants_close: false,
            dim_behind: None,
            background: DrawList::new(shared, 1.0),
            foreground: DrawList::new(shared, 1.0),
            dim: DrawList::new(shared, 1.0),
        }
    }

    pub fn rect(&self) -> Rect {
        Rect::from_min_size(self.pos, self.size)
    }

    /// Prepares for drawing into it.
    pub fn configure(&self, shared: &mut DrawShared) {
        shared.set_full_clip_rect(self.rect());
        shared.set_subpixels(self.subpixels);
    }

    /// Empties the lists that do not belong to a window.
    fn reset_lists(&mut self, shared: &mut DrawShared) {
        self.configure(shared);
        let density = self.grid.density();
        self.background.reset(shared, density);
        self.foreground.reset(shared, density);
        self.dim.reset(shared, density);
        self.background.set_owner(ListOwner::Background);
        self.foreground.set_owner(ListOwner::Foreground);
        self.dim.set_owner(ListOwner::Dim);
    }
}

/// What the style and the font were like outside of a window with another scale.
#[derive(Debug)]
struct Outside {
    style: Style,
    font: CurrentFont,
    grid: PixelGrid,
}

/// For going back to where a viewport was entered from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EnteredViewport {
    previous: ViewportId,
    /// The scale has changed, so there is an [`Outside`] to go back to.
    has_outside: bool,
}

#[derive(Debug)]
pub(crate) struct Viewports {
    /// The main viewport is the first.
    list: Vec<ViewportState>,
    pub monitors: Vec<Monitor>,
    /// The platform can show more than one.
    pub is_supported: bool,
    /// There can be more than one in this frame.
    pub is_on: bool,
    /// Reported since the last frame.
    pub events: Vec<(ViewportId, ViewportEvent)>,
    /// How far the main viewport was moved since the last frame.
    pub main_moved_by: Vec2,
    /// Of the screen that the main viewport is on.
    pub main_subpixels: Subpixels,
    /// The main viewport goes to the screen as it is, without anything behind it.
    pub is_main_opaque: bool,
    /// The one that is being added to.
    pub current: ViewportId,
    /// The one that the mouse is used in, and the only one with windows that can be hovered.
    pub mouse: ViewportId,
    /// The one that is under the mouse, or was the last time. Not that of a window that is being
    /// moved.
    pub under_mouse: ViewportId,
    /// The one that has the focus of the system.
    focused: Option<ViewportId>,
    /// The one that should get it.
    pub wants_focus: Option<ViewportId>,
    last_id: u32,
    last_stamp: u32,
    outside: Vec<Outside>,
}

impl Index<ViewportId> for Viewports {
    type Output = ViewportState;
    #[inline]
    fn index(&self, id: ViewportId) -> &ViewportState {
        self.get(id)
            .expect("windows only refer to viewports that exist")
    }
}

impl IndexMut<ViewportId> for Viewports {
    #[inline]
    fn index_mut(&mut self, id: ViewportId) -> &mut ViewportState {
        (self.list.iter_mut().find(|viewport| viewport.id == id))
            .expect("windows only refer to viewports that exist")
    }
}

impl Viewports {
    pub fn new(shared: &DrawShared) -> Self {
        Self {
            list: vec![ViewportState::new(ViewportId::MAIN, shared)],
            monitors: Vec::new(),
            is_supported: false,
            is_on: false,
            events: Vec::new(),
            main_moved_by: Vec2::ZERO,
            main_subpixels: Subpixels::Unknown,
            is_main_opaque: true,
            current: ViewportId::MAIN,
            mouse: ViewportId::MAIN,
            under_mouse: ViewportId::MAIN,
            focused: None,
            wants_focus: None,
            last_id: 0,
            last_stamp: 0,
            outside: Vec::new(),
        }
    }

    #[inline]
    pub fn get(&self, id: ViewportId) -> Option<&ViewportState> {
        self.list.iter().find(|viewport| viewport.id == id)
    }

    pub fn main(&self) -> &ViewportState {
        &self.list[0]
    }

    pub fn main_mut(&mut self) -> &mut ViewportState {
        &mut self.list[0]
    }

    pub fn iter(&self) -> impl Iterator<Item = &ViewportState> {
        self.list.iter()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn at_mut(&mut self, index: usize) -> &mut ViewportState {
        &mut self.list[index]
    }

    /// The one that is there for this window.
    fn owned_by(&self, window: WindowIdx) -> Option<ViewportId> {
        let mut owned = self.list.iter().filter(|v| v.window == Some(window));
        owned.next().map(|viewport| viewport.id)
    }

    /// The monitor that a position is on.
    ///
    /// Ported from `FindPlatformMonitorForPos`.
    fn monitor_at(&self, pos: Vec2) -> Option<usize> {
        let mut monitors = self.monitors.iter();
        monitors.position(|monitor| monitor.rect.contains(pos))
    }

    /// The monitor that most of a rectangle is on, or the first one if it is on none.
    ///
    /// Ported from `FindPlatformMonitorForRect`.
    fn monitor_of(&self, rect: Rect) -> Option<usize> {
        // What is empty is still somewhere.
        let rect = Rect::new(rect.min, rect.max.max(rect.min + Vec2::ONE));
        let shared = |monitor: &Monitor| {
            let shared = monitor.rect.intersect(rect);
            shared.size().max(Vec2::ZERO).x * shared.size().max(Vec2::ZERO).y
        };
        let mut best = None;
        for (i, monitor) in self.monitors.iter().enumerate() {
            let area = shared(monitor);
            if best.is_none_or(|(_, most)| area > most) {
                best = Some((i, area));
            }
        }
        best.map(|(i, _)| i)
    }

    /// All of the monitors together.
    fn all_work_rects(&self) -> Rect {
        let rects = self.monitors.iter().map(|monitor| monitor.work_rect);
        rects.reduce(|a, b| a.union(b)).unwrap_or(Rect::EVERYTHING)
    }
}

impl Ui {
    /// The viewport that the current window is in: the application's window, or one that was
    /// created for windows outside of it.
    pub fn viewport(&self) -> Viewport {
        self.describe_viewport(self.viewports.current)
    }

    /// The application's own window.
    pub fn main_viewport(&self) -> Viewport {
        self.describe_viewport(ViewportId::MAIN)
    }

    /// All viewports, the main one first.
    pub fn viewports(&self) -> impl Iterator<Item = Viewport> {
        self.viewports.iter().map(|v| self.describe_viewport(v.id))
    }

    fn describe_viewport(&self, id: ViewportId) -> Viewport {
        let state = &self.viewports[id];
        Viewport {
            id,
            rect: state.rect(),
            work_rect: self.viewport_work_rect(id),
            scale: state.grid.density(),
            subpixels: state.subpixels,
        }
    }

    /// Of the one that is being added to.
    pub(crate) fn viewport_rect(&self) -> Rect {
        self.viewports[self.viewports.current].rect()
    }

    pub(crate) fn viewport_work_rect(&self, id: ViewportId) -> Rect {
        if id == ViewportId::MAIN {
            self.work_rect()
        } else {
            self.viewports[id].rect()
        }
    }

    /// For drawing in front of all windows in a viewport.
    pub(crate) fn foreground_of(&mut self, id: ViewportId) -> Painter<'_> {
        Painter::new(&mut self.viewports[id].foreground, &mut self.shared)
    }

    /// Goes to a viewport, before adding to a window in it. If its scale is another, everything has
    /// to be put on its pixels.
    pub(crate) fn enter_viewport(&mut self, id: ViewportId) -> EnteredViewport {
        let mut entered = EnteredViewport {
            previous: self.viewports.current,
            has_outside: false,
        };
        self.switch_viewport(id, &mut entered);
        entered
    }

    /// Goes on with another one, since the window has moved there.
    ///
    /// Ported from `SetCurrentViewport`.
    pub(crate) fn switch_viewport(&mut self, id: ViewportId, entered: &mut EnteredViewport) {
        let viewport = &self.viewports[id];
        let grid = viewport.grid;
        viewport.configure(&mut self.shared);
        self.viewports.current = id;
        if grid == self.grid {
            return;
        }
        if entered.has_outside {
            if let Some(outside) = self.viewports.outside.last() {
                self.style.clone_from(&outside.style);
            }
        } else {
            self.viewports.outside.push(Outside {
                style: self.style.clone(),
                font: self.font,
                grid: self.grid,
            });
            entered.has_outside = true;
        }
        self.grid = grid;
        self.style.snap(grid);
        self.set_font(self.font.id, self.font.base_size);
    }

    /// Goes back to the viewport from before.
    pub(crate) fn leave_viewport(&mut self, entered: EnteredViewport) {
        self.viewports.current = entered.previous;
        self.viewports[entered.previous].configure(&mut self.shared);
        if entered.has_outside
            && let Some(outside) = self.viewports.outside.pop()
        {
            self.style = outside.style;
            self.grid = outside.grid;
            self.set_current_font(outside.font);
        }
    }
}
