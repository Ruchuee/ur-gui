//! Dock spaces, and the kinds of windows that go together.
//!
//! Ported from `DockSpace` and `DockSpaceOverViewport` in `imgui.cpp`, and `ImGuiWindowClass`.

use super::{DockFlags, DockLayout};
use crate::Ui;
use crate::id::Id;
use crate::item::ItemStatus;
use crate::math::{Rect, Vec2, vec2};
use crate::style::StyleVar;
use crate::viewport::{ViewportFlags, ViewportId};
use crate::widgets::TabFlags;
use crate::window::{ChildFlags, Cond, WindowFlags, WindowRequest};

/// What kind of window it is, for docking and for viewports. See [`Window::class`](crate::Window::class).
///
/// ```
/// # use ur_gui::{Ui, WindowClass};
/// # fn example(ui: &mut Ui) {
/// // Documents can only be docked with other documents.
/// let class = WindowClass::new("document").exclusive();
/// ui.dock_space("documents").class(class).show();
/// ui.window("Untitled").class(class).show(|ui| ui.text("..."));
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowClass {
    id: Option<Id>,
    pub(super) is_exclusive: bool,
    pub(super) always_tab_bar: bool,
    pub(super) dock_flags: DockFlags,
    pub(super) tab_flags: TabFlags,
    pub(crate) wants_own_viewport: bool,
    pub(crate) parent_viewport: Option<ViewportId>,
    pub(crate) viewport_flags: ViewportFlags,
    pub(crate) viewport_flags_removed: ViewportFlags,
}

impl WindowClass {
    /// Windows of different classes cannot be docked together. Those without a class go with all.
    pub fn new(name: &str) -> Self {
        Self {
            id: Some(Id::new(name)),
            ..Self::default()
        }
    }

    /// They do not go with windows that have no class either.
    pub fn exclusive(mut self) -> Self {
        self.is_exclusive = true;
        self
    }

    /// Show them with a tab even if they are not docked. See also
    /// [`Config::docking_always_tab_bar`](crate::Config::docking_always_tab_bar).
    pub fn always_tab_bar(mut self) -> Self {
        self.always_tab_bar = true;
        self
    }

    /// Flags for wherever a window of this class is docked.
    pub fn dock_flags(mut self, flags: DockFlags) -> Self {
        self.dock_flags = flags;
        self
    }

    /// Flags for the tabs of these windows, for example [`TabFlags::LEADING`].
    pub fn tab_flags(mut self, flags: TabFlags) -> Self {
        self.tab_flags = flags;
        self
    }

    /// Always give them a window of the system of their own, even if they are inside of the
    /// application's window. See also
    /// [`Config::viewports_merge`](crate::Config::viewports_merge).
    pub fn own_viewport(mut self) -> Self {
        self.wants_own_viewport = true;
        self
    }

    /// The viewport that they belong to, and stay in front of. Not possible on all platforms.
    pub fn parent_viewport(mut self, parent: ViewportId) -> Self {
        self.parent_viewport = Some(parent);
        self
    }

    /// Changes what their viewports are like, by flags to add and flags to remove.
    pub fn viewport_flags(mut self, add: ViewportFlags, remove: ViewportFlags) -> Self {
        self.viewport_flags = add;
        self.viewport_flags_removed = remove;
        self
    }

    /// Whether windows of the two can be docked together.
    pub(super) fn goes_with(self, other: Self) -> bool {
        match (self.id, other.id) {
            (Some(_), None) => !self.is_exclusive,
            (None, Some(_)) => !other.is_exclusive,
            (a, b) => a == b,
        }
    }
}

/// What a [`DockSpace`] is asked to be like, apart from its layout.
#[derive(Clone, Copy, Debug)]
struct SpaceRequest {
    id: Id,
    /// It covers all of the application, instead of a part of a window.
    is_main: bool,
    size: Vec2,
    flags: DockFlags,
    class: WindowClass,
    resets: bool,
}

/// A function that does nothing, as long as there is no layout.
type NoLayout = fn(&mut DockLayout<'_>);

/// A place in a window where other windows can be docked. See [`Ui::dock_space`].
#[must_use = "a dock space is not shown until `show` is called"]
pub struct DockSpace<'u, L = NoLayout> {
    ui: &'u mut Ui,
    request: SpaceRequest,
    layout: Option<L>,
}

impl<L> std::fmt::Debug for DockSpace<'_, L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DockSpace")
            .field("request", &self.request)
            .finish_non_exhaustive()
    }
}

impl Ui {
    /// A place in the current window where others can be docked. It is laid out like any other
    /// item, and takes all of the space that is left unless given a [`size`](DockSpace::size).
    ///
    /// The part in the middle is the *center*: it is there even if nothing is docked, and changes
    /// its size along with the dock space, while the others keep theirs.
    ///
    /// It has to come before the windows that are docked in it, so show it early in the frame. For
    /// one that covers everything, there is [`main_dock_space`](Self::main_dock_space).
    ///
    /// ```
    /// # let mut ctx = ur_gui::Context::new();
    /// # ctx.frame(|ui| {
    /// ui.window("Editor").dockable(false).show(|ui| {
    ///     ui.dock_space("editor").show();
    /// });
    /// ui.window("Tools").show(|ui| ui.text("Drag me there"));
    /// # });
    /// ```
    pub fn dock_space(&mut self, name: &str) -> DockSpace<'_> {
        let id = self.id(name);
        self.dock_space_with(id, false)
    }

    /// A place for windows that covers all of the application, behind the windows that are not
    /// docked and below a [`main_menu_bar`](Self::main_menu_bar).
    ///
    /// ```
    /// # use ur_gui::math::Dir;
    /// # let mut ctx = ur_gui::Context::new();
    /// # ctx.frame(|ui| {
    /// ui.main_dock_space()
    ///     .default_layout(|dock| {
    ///         let left = dock.split(Dir::Left, 0.2);
    ///         dock.add(left, "Files");
    ///         dock.add(dock.center(), "Editor");
    ///     })
    ///     .show();
    /// ui.window("Files").show(|ui| ui.text("..."));
    /// ui.window("Editor").show(|ui| ui.text("..."));
    /// # });
    /// ```
    ///
    /// Ported from `DockSpaceOverViewport`.
    pub fn main_dock_space(&mut self) -> DockSpace<'_> {
        self.dock_space_with(Id::new("##MainDockSpace").child("space"), true)
    }

    fn dock_space_with(&mut self, id: Id, is_main: bool) -> DockSpace<'_> {
        DockSpace {
            ui: self,
            request: SpaceRequest {
                id,
                is_main,
                size: Vec2::ZERO,
                flags: DockFlags::empty(),
                class: WindowClass::default(),
                resets: false,
            },
            layout: None,
        }
    }
}

impl<'u, L: FnOnce(&mut DockLayout<'_>)> DockSpace<'u, L> {
    /// The size. For each axis, 0 takes the space that is left, and a negative value leaves that
    /// much of it.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.request.size = size.into();
        self
    }

    /// Adds flags to those that are set. They are for all of its parts.
    pub fn flags(mut self, flags: DockFlags) -> Self {
        self.request.flags |= flags;
        self
    }

    /// While nothing is docked in the center, one can see through it, and the mouse reaches what is
    /// behind. This is for something that the application draws itself, such as a 3D scene.
    pub fn pass_through_center(self) -> Self {
        self.flags(DockFlags::PASS_THROUGH_CENTER)
    }

    /// Only windows that go with this class can be docked here.
    pub fn class(mut self, class: WindowClass) -> Self {
        self.request.class = class;
        self
    }

    /// Uses another ID than the one that follows from the name and the scope, for example to
    /// [`keep`](Self::keep) it from outside of the tab that it is in.
    pub fn id(mut self, id: Id) -> Self {
        self.request.id = id;
        self
    }

    /// Where the windows are at first. After that it is where the user has put them, and the
    /// settings remember that. See [`DockLayout`].
    pub fn default_layout<F: FnOnce(&mut DockLayout<'_>)>(self, layout: F) -> DockSpace<'u, F> {
        DockSpace {
            ui: self.ui,
            request: self.request,
            layout: Some(layout),
        }
    }

    /// Goes back to the [`default_layout`](Self::default_layout), if this is true.
    pub fn reset(mut self, reset: bool) -> Self {
        self.request.resets = reset;
        self
    }

    /// Does not show it, but keeps the windows that are docked in it, which are hidden then.
    /// Without it, they would come out. This is for a dock space in a tab that is not selected. If
    /// its window is collapsed or behind another one, there is no need to do anything.
    pub fn keep(self) {
        let Self { ui, request, .. } = self;
        if ui.config.docking {
            ui.keep_dock_space(request);
        }
    }

    /// Shows it. Returns its ID, for docking windows in it with
    /// [`Window::dock`](crate::Window::dock).
    pub fn show(self) -> Id {
        let Self {
            ui,
            request,
            layout,
        } = self;
        if !ui.config.docking {
            return request.id;
        }
        if !request.is_main {
            ui.show_dock_space(request, layout);
            return request.id;
        }
        let area = ui.work_rect();
        let mut flags = WindowFlags::NO_DECORATION
            | WindowFlags::NO_MOVE
            | WindowFlags::NO_DOCKING
            | WindowFlags::NO_SAVED_SETTINGS
            | WindowFlags::NO_BRING_TO_FRONT_ON_FOCUS
            | WindowFlags::NO_NAV_FOCUS;
        if request.flags.contains(DockFlags::PASS_THROUGH_CENTER) {
            flags |= WindowFlags::NO_BACKGROUND;
        }
        let window = WindowRequest {
            pos: Some((area.min, Cond::Always, Vec2::ZERO)),
            size: Some((area.size().max(vec2(1.0, 1.0)), Cond::Always)),
            viewport: Some(ViewportId::MAIN),
            ..WindowRequest::default()
        };
        let vars = [
            StyleVar::WindowRounding(0.0),
            StyleVar::WindowBorderSize(0.0),
            StyleVar::WindowPadding(Vec2::ZERO),
            StyleVar::WindowMinSize(Vec2::ZERO),
        ];
        ui.with_styles(&vars, |ui| {
            ui.begin_window("##MainDockSpace", None, flags, &window)
        });
        ui.show_dock_space(request, layout);
        ui.end_window();
        request.id
    }
}

impl Ui {
    /// Makes a node a dock space, and creates it if there is none.
    fn claim_dock_space(&mut self, request: SpaceRequest) {
        let id = request.id;
        if !self.dock.contains(id) {
            self.dock.add(Some(id));
        }
        // Only if somebody has changed the settings.
        self.take_out_of_parent(id);
        let state = &mut self.dock[id];
        let was_space = std::mem::replace(&mut state.is_space, true);
        state.shared_flags = request.flags;
        state.class = request.class;
        if !state.is_split() {
            state.is_center = true;
        } else if !was_space {
            // It was floating, which has no center.
            let mut last = id;
            while let Some([_, second]) = self.dock[last].children {
                last = second;
            }
            self.dock[last].is_center = true;
        }
    }

    fn keep_dock_space(&mut self, request: SpaceRequest) {
        self.claim_dock_space(request);
        let frame = self.frame_count;
        let state = &mut self.dock[request.id];
        state.last_alive = frame;
        state.last_kept = frame;
    }

    /// Ported from `DockSpace`.
    fn show_dock_space<L>(&mut self, request: SpaceRequest, layout: Option<L>)
    where
        L: FnOnce(&mut DockLayout<'_>),
    {
        let id = request.id;
        if self.is_skipping() {
            self.keep_dock_space(request);
            return;
        }
        let was_space = self.dock.contains(id) && self.dock[id].is_space;
        self.claim_dock_space(request);
        let available = self.available_size();
        let size = self.resolve_size(request.size, available);
        let size = self.grid.round(size).max(vec2(4.0, 4.0));
        let pos = self.cursor_pos();
        let rect = Rect::from_min_size(pos, size);
        if self.dock[id].last_active == self.frame_count {
            // Windows were there before the dock space, so the node has had a window of its own at
            // the start of this frame.
            debug_assert!(!was_space, "there are two dock spaces with the same ID");
            self.repaint.now();
            self.item_size(size, None);
            self.item_add_no_nav(rect, id);
            return;
        }

        if request.resets {
            self.undock_all_from(id);
            self.remove_child_nodes(id);
            self.dock[id].has_layout = false;
            self.repaint.now();
        }
        let state = &mut self.dock[id];
        state.pos = pos;
        state.size = size;
        state.wanted_size = size;
        if let Some(layout) = layout
            && !std::mem::replace(&mut state.has_layout, true)
            && state.is_empty()
            && !self.is_dock_remembered(id)
        {
            layout(&mut DockLayout::new(self, id));
        }

        let window = WindowRequest {
            size: Some((size, Cond::Always)),
            child: Some((id, ChildFlags::empty())),
            is_dock_host: true,
            class: request.class,
            ..WindowRequest::default()
        };
        let flags = WindowFlags::NO_DECORATION
            | WindowFlags::NO_SCROLL_WITH_MOUSE
            | WindowFlags::NO_BACKGROUND
            | WindowFlags::NO_SAVED_SETTINGS;
        // At the edge of the screen there is nothing that corners could show.
        let rounding = if request.is_main {
            0.0
        } else {
            self.style.child_rounding
        };
        let vars = [
            StyleVar::ChildBorderSize(0.0),
            StyleVar::ChildRounding(rounding),
        ];
        self.with_styles(&vars, |ui| {
            ui.begin_window("##DockSpace", None, flags, &window)
        });
        let host = self.current_window();
        self.set_dock_host(id, host);
        self.update_dock_node(id);
        self.end_window();

        self.item_size(size, None);
        self.item_add_no_nav(rect, id);
        let is_inside = self
            .windows
            .hovered
            .is_some_and(|hovered| self.windows.is_dock_child_of(hovered, host));
        if is_inside {
            self.items.last.status |= ItemStatus::HOVERED_WINDOW;
        }
    }

    /// Whether any window remembers to be docked there.
    fn is_dock_remembered(&self, node: Id) -> bool {
        self.windows
            .iter()
            .any(|window| window.dock.id == Some(node))
            || (self.settings.windows.iter()).any(|(_, window)| window.dock_id == Some(node))
    }
}
