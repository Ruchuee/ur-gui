//! Docking: windows that share a place as tabs, or lie next to each other.
//!
//! Ported from `imgui.cpp`, "DOCKING". A *node* is a place for windows. It either has windows,
//! which are shown as tabs, or it is split into two other nodes. The outermost node of such a tree
//! is either *floating*, with a window of its own around it, or a *dock space* that the
//! application has put into one of its windows.
//!
//! The windows know their node, and it is remembered by its ID when they are not shown. A window
//! that is alone in a floating node looks like any other window.

mod begin;
mod describe;
mod drop;
mod layout;
mod node;
mod requests;
mod settings;
mod space;
mod tab_bar;
mod tree;

use std::ops::{Index, IndexMut};

pub(crate) use drop::DraggedWindow;
pub use layout::{DockArea, DockLayout};
pub(crate) use node::fill_around;
use requests::DockRequest;
pub(crate) use settings::parse_dock_id;
pub use space::{DockSpace, WindowClass};

use crate::Ui;
use crate::id::{Id, Storage};
use crate::item::ItemStatus;
use crate::math::{Color, Dir, Rect, Vec2};
use crate::style::Col;
use crate::viewport::ViewportId;
use crate::window::{Allowed, WindowIdx};

bitflags::bitflags! {
    /// What can be done with a [`DockSpace`] or a part of one.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct DockFlags: u32 {
        /// Nothing can be docked in the center, so that it stays empty.
        const NO_DOCKING_OVER_CENTER = 1 << 0;
        /// While the center is empty, one can see through it, and the mouse reaches what is behind.
        const PASS_THROUGH_CENTER = 1 << 1;
        /// Nothing can be docked next to it, only as another tab.
        const NO_SPLIT = 1 << 2;
        /// The user cannot move the lines between the windows.
        const NO_RESIZE = 1 << 3;
        const NO_RESIZE_X = 1 << 4;
        const NO_RESIZE_Y = 1 << 5;
        /// Hide the tabs where there is only one. A small triangle in the corner brings them back.
        const AUTO_HIDE_TAB_BAR = 1 << 6;
        /// Windows cannot be dragged out of it.
        const NO_UNDOCKING = 1 << 7;
        /// There are no tabs at all.
        const NO_TAB_BAR = 1 << 8;
        /// The tabs are hidden for now. A small triangle in the corner brings them back.
        const HIDDEN_TAB_BAR = 1 << 9;
        /// No button at the left of the tabs, which opens a list of them.
        const NO_MENU_BUTTON = 1 << 10;
        /// No button at the right that closes the window in front. The tabs keep theirs.
        const NO_CLOSE_BUTTON = 1 << 11;
        /// What is in it cannot be docked next to something else.
        const NO_SPLITTING_OTHERS = 1 << 12;
        /// Nothing can be docked into the same place.
        const NO_DOCKING_OVER = 1 << 13;
        /// What is in it cannot be docked into the same place as something else.
        const NO_DOCKING_OVER_OTHERS = 1 << 14;
        /// What is in it cannot be docked where there is nothing.
        const NO_DOCKING_OVER_EMPTY = 1 << 15;
        const NO_DOCKING = Self::NO_SPLIT.bits()
            | Self::NO_SPLITTING_OTHERS.bits()
            | Self::NO_DOCKING_OVER.bits()
            | Self::NO_DOCKING_OVER_OTHERS.bits()
            | Self::NO_DOCKING_OVER_EMPTY.bits();
    }
}

impl DockFlags {
    /// Those that go along with the windows when a node is split or merged.
    const MOVED: Self = Self::NO_SPLIT
        .union(Self::AUTO_HIDE_TAB_BAR)
        .union(Self::SAVED);
    const SAVED: Self = Self::NO_RESIZE
        .union(Self::NO_RESIZE_X)
        .union(Self::NO_RESIZE_Y)
        .union(Self::NO_TAB_BAR)
        .union(Self::HIDDEN_TAB_BAR)
        .union(Self::NO_MENU_BUTTON)
        .union(Self::NO_CLOSE_BUTTON);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    X,
    Y,
}

impl Axis {
    /// The one along which a node is split to put something on this side.
    fn of_side(dir: Dir) -> Self {
        match dir {
            Dir::Left | Dir::Right => Self::X,
            Dir::Up | Dir::Down => Self::Y,
        }
    }

    pub fn of(self, v: Vec2) -> f32 {
        match self {
            Self::X => v.x,
            Self::Y => v.y,
        }
    }

    pub fn of_mut(self, v: &mut Vec2) -> &mut f32 {
        match self {
            Self::X => &mut v.x,
            Self::Y => &mut v.y,
        }
    }
}

/// Who decides about the position or the size of a floating node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Authority {
    /// The window around it, which the user moves.
    #[default]
    Host,
    Node,
    /// The first of its windows, which was there before the node was shown.
    Window,
}

/// Whether there is a window around a floating node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum HostState {
    #[default]
    Unknown,
    /// There is not more than one window in it, which is shown by itself.
    HiddenForSingleWindow,
    /// The windows in it do not have a size yet.
    HiddenForMeasuring,
    Visible,
}

/// Ported from `ImGuiDockNode`.
#[derive(Debug, Default)]
pub(crate) struct DockNode {
    /// The same for all of a tree, set by the dock space.
    shared_flags: DockFlags,
    local_flags: DockFlags,
    /// What the classes of its windows add.
    window_flags: DockFlags,
    /// The application has put it into a window. Otherwise it is part of another one, or floating.
    is_space: bool,
    /// It is there even if it is empty, and gets the space that the others leave.
    is_center: bool,
    /// The application's layout has been applied, so it does not have to be again.
    has_layout: bool,

    parent: Option<Id>,
    children: Option<[Id; 2]>,
    /// Along which the children are next to each other.
    axis: Option<Axis>,
    /// In no particular order. That of the tabs is known by the tab bar.
    windows: Vec<WindowIdx>,

    pos: Vec2,
    size: Vec2,
    /// The size that it was given last. If not all of it is there, what matters is the ratio to its
    /// sibling.
    wanted_size: Vec2,
    pos_authority: Authority,
    size_authority: Authority,

    /// That of the window whose place it has taken, until there is one around it.
    viewport: Option<ViewportId>,
    /// The window that it is drawn in.
    host: Option<WindowIdx>,
    host_state: HostState,
    /// The window in front, which is that of the selected tab, except for a moment while another
    /// one is chosen with Ctrl+Tab.
    visible_window: Option<WindowIdx>,
    selected_tab: Option<Id>,
    /// The tab whose close button was pressed in this frame.
    closed_tab: Option<Id>,

    // Only for the outermost node.
    class: WindowClass,
    center: Option<Id>,
    /// Set if there are windows in one node only.
    only_with_windows: Option<Id>,
    /// Of all nodes in the tree, the one that had the focus last.
    last_focused: Option<Id>,

    /// The last frame in which it was updated, or kept without being shown.
    last_alive: u64,
    last_active: u64,
    /// The last frame in which a dock space was not shown, but should keep its windows.
    last_kept: u64,
    background: Color,

    is_visible: bool,
    is_focused: bool,
    is_background_drawn: bool,
    has_close_button: bool,
    has_menu_button: bool,
    /// It is the center, or the center is inside of it.
    has_center: bool,
    /// Keep the size when the sibling's edge is moved.
    keeps_size_once: bool,
    /// It was pulled out, and the mouse goes on moving it.
    wants_move: bool,
    wants_tab_bar_check: bool,
    wants_tab_bar_toggle: bool,
}

impl DockNode {
    fn flags(&self) -> DockFlags {
        self.shared_flags | self.local_flags | self.window_flags
    }

    fn is_root(&self) -> bool {
        self.parent.is_none()
    }

    fn is_floating(&self) -> bool {
        self.is_root() && !self.is_space
    }

    fn is_split(&self) -> bool {
        self.children.is_some()
    }

    fn is_empty(&self) -> bool {
        !self.is_split() && self.windows.is_empty()
    }

    /// Whether there are tabs that can be seen.
    fn shows_tab_bar(&self) -> bool {
        !self
            .flags()
            .intersects(DockFlags::HIDDEN_TAB_BAR | DockFlags::NO_TAB_BAR)
    }

    fn rect(&self) -> Rect {
        Rect::from_min_size(self.pos, self.size)
    }
}

/// The colors of the style that a tab keeps from when its window was begun.
const TAB_COLORS: [Col; 10] = [
    Col::Text,
    Col::TabHovered,
    Col::Tab,
    Col::TabSelected,
    Col::TabSelectedOverline,
    Col::TabDimmed,
    Col::TabDimmedSelected,
    Col::TabDimmedSelectedOverline,
    Col::UnsavedMarker,
    Col::TabText,
];

/// What is remembered of a window about docking.
#[derive(Debug)]
pub(crate) struct WindowDock {
    /// The node that it is in.
    pub node: Option<Id>,
    /// The same, but it stays when the window is not shown, and is part of the settings.
    pub id: Option<Id>,
    /// Which one of the tabs it was, for when it comes back.
    pub order: Option<u16>,
    /// The node that is drawn in this window.
    pub hosts: Option<Id>,
    /// It exists for a node.
    pub is_host: bool,
    /// It is in the place of its node, instead of being a window by itself.
    pub is_active: bool,
    pub is_node_visible: bool,
    /// It is the one in front.
    pub is_tab_visible: bool,
    /// The application docks it in every frame, so the user cannot take it out.
    pub is_pinned: bool,
    /// The application has said that it will not be shown any more.
    pub wants_close: bool,
    pub allowed: Allowed,
    pub class: WindowClass,
    colors: [Color; TAB_COLORS.len()],
    /// How the tab is doing, which stands for the title bar.
    pub tab_status: ItemStatus,
    pub tab_rect: Rect,
    /// How large it was before it was docked.
    pub floating_size: Option<Vec2>,
}

impl Default for WindowDock {
    fn default() -> Self {
        Self {
            node: None,
            id: None,
            order: None,
            hosts: None,
            is_host: false,
            is_active: false,
            is_node_visible: false,
            is_tab_visible: false,
            is_pinned: false,
            wants_close: false,
            allowed: Allowed::ALL,
            class: WindowClass::default(),
            colors: [Color::TRANSPARENT; TAB_COLORS.len()],
            tab_status: ItemStatus::empty(),
            tab_rect: Rect::default(),
            floating_size: None,
        }
    }
}

/// All nodes, whether they are shown or not.
#[derive(Debug, Default)]
pub(crate) struct Docking {
    /// Boxed, since they are looked up by ID all the time, which is a search through this.
    nodes: Storage<Box<DockNode>>,
    requests: Vec<DockRequest>,
    /// Buffers for lists of nodes, kept so that they do not allocate.
    order: Vec<Id>,
    touching: [Vec<Id>; 2],
}

impl Index<Id> for Docking {
    type Output = DockNode;
    fn index(&self, id: Id) -> &DockNode {
        self.nodes.get(id).expect("there is no such dock node")
    }
}

impl IndexMut<Id> for Docking {
    fn index_mut(&mut self, id: Id) -> &mut DockNode {
        self.nodes.get_mut(id).expect("there is no such dock node")
    }
}

impl Docking {
    fn contains(&self, id: Id) -> bool {
        self.nodes.get(id).is_some()
    }

    /// The outermost node around `id`.
    fn root(&self, id: Id) -> Id {
        let mut id = id;
        while let Some(parent) = self[id].parent {
            id = parent;
        }
        id
    }

    fn is_within(&self, id: Id, parent: Id) -> bool {
        let mut next = Some(id);
        while let Some(id) = next {
            if id == parent {
                return true;
            }
            next = self[id].parent;
        }
        false
    }

    fn depth(&self, id: Id) -> usize {
        std::iter::successors(self[id].parent, |id| self[*id].parent).count()
    }

    /// Any ID will do that is not taken.
    fn new_id(&self) -> Id {
        (1..)
            .filter_map(Id::from_raw)
            .find(|id| !self.contains(*id))
            .expect("there are fewer nodes than IDs")
    }

    /// Ported from `DockContextAddNode`.
    fn add(&mut self, id: Option<Id>) -> Id {
        let id = id.unwrap_or_else(|| self.new_id());
        debug_assert!(!self.contains(id));
        let node = DockNode {
            is_visible: true,
            pos_authority: Authority::Node,
            size_authority: Authority::Node,
            ..DockNode::default()
        };
        self.nodes.insert(id, Box::new(node));
        id
    }

    /// The first node without children.
    fn first_leaf(&self, id: Id) -> Id {
        let mut id = id;
        while let Some([first, _]) = self[id].children {
            id = first;
        }
        id
    }

    /// Ported from `DockNodeTreeFindVisibleNodeByPos`.
    fn visible_at(&self, id: Id, pos: Vec2) -> Option<Id> {
        let node = &self[id];
        if !node.is_visible || !node.rect().contains(pos) {
            return None;
        }
        let inside = node
            .children
            .and_then(|children| children.into_iter().find_map(|id| self.visible_at(id, pos)));
        // Otherwise it is over the line between the two.
        inside.or(Some(id))
    }
}

/// The key under which the tab bar of a node is kept.
fn tab_bar_id(node: Id) -> Id {
    node.child("#TABS")
}

impl Ui {
    /// The part of the application's window that a [`main_menu_bar`](Self::main_menu_bar) leaves.
    pub fn work_rect(&self) -> Rect {
        let mut rect = Rect::from_min_size(Vec2::ZERO, self.display_size);
        let (frame, height) = self.main_menu_bar;
        // It may only come later in this frame, so that of the last one counts as well.
        if frame > 0 && frame + 1 >= self.frame_count {
            rect.min.y = height.min(rect.max.y);
        }
        rect
    }

    /// Whether the current window is docked, so that it has a tab instead of a title bar.
    pub fn is_window_docked(&self) -> bool {
        self.windows[self.windows[self.current_window()].root]
            .dock
            .is_active
    }

    /// The place that the current window is docked in, for docking another one there with
    /// [`Window::dock`](crate::Window::dock).
    pub fn window_dock_id(&self) -> Option<Id> {
        self.windows[self.windows[self.current_window()].root]
            .dock
            .id
    }
}
