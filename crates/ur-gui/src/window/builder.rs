use super::{ChildFlags, Cond, Role, WindowFlags, WindowIdx};
use crate::Ui;
use crate::docking::WindowClass;
use crate::draw::Painter;
use crate::id::Id;
use crate::item::ItemStatus;
use crate::math::{Rect, Vec2, vec2};
use crate::style::{Col, StyleVar};
use crate::viewport::ViewportId;

/// What a window was asked to be like in this frame.
///
/// Ported from `ImGuiNextWindowData`.
#[derive(Clone, Copy, Default)]
pub(crate) struct WindowRequest<'a> {
    /// Along with the point of the window that is put there, from (0, 0) to (1, 1).
    pub pos: Option<(Vec2, Cond, Vec2)>,
    /// 0 fits the content.
    pub size: Option<(Vec2, Cond)>,
    /// The smallest and the largest size.
    pub limits: Option<Rect>,
    pub constrain: Option<&'a dyn Fn(Vec2) -> Vec2>,
    pub content_size: Vec2,
    pub collapsed: Option<(bool, Cond)>,
    pub focus: bool,
    pub background_alpha: Option<f32>,
    pub scroll: [Option<f32>; 2],
    /// Space around the menus in a menu bar.
    pub menu_bar_offset: Vec2,
    pub role: Role,
    /// Instead of one that follows from the name.
    pub id: Option<Id>,
    pub popup_id: Option<Id>,
    /// The ID of the item in the parent, for child windows.
    pub child: Option<(Id, ChildFlags)>,
    /// Where to dock it. Without an ID it is undocked.
    pub dock: Option<(Option<Id>, Cond)>,
    pub class: WindowClass,
    /// Where it has to be.
    pub viewport: Option<ViewportId>,
    /// It is there for a dock node.
    pub is_dock_host: bool,
}

/// A window about to be shown. See [`Ui::window`].
#[must_use = "a window is not shown until `show` is called"]
pub struct Window<'u, 'a> {
    ui: &'u mut Ui,
    name: &'a str,
    open: Option<&'a mut bool>,
    flags: WindowFlags,
    request: WindowRequest<'a>,
}

impl std::fmt::Debug for Window<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Window")
            .field("name", &self.name)
            .field("open", &self.open)
            .field("flags", &self.flags)
            .finish_non_exhaustive()
    }
}

impl Ui {
    /// A window. The name is its title and identifies it: showing another one with the same
    /// name adds to the first. To change the title, put something that stays the same after
    /// `###`.
    ///
    /// ```
    /// # let mut ctx = ur_gui::Context::new();
    /// # let mut show_settings = true;
    /// # let mut fullscreen = false;
    /// # ctx.frame(|ui| {
    /// ui.window("Settings")
    ///     .default_size([400.0, 300.0])
    ///     .open(&mut show_settings)
    ///     .show(|ui| {
    ///         ui.checkbox("Fullscreen", &mut fullscreen);
    ///     });
    /// # });
    /// ```
    ///
    /// # Panics
    ///
    /// When it is shown, if the name is empty.
    pub fn window<'a>(&mut self, name: &'a str) -> Window<'_, 'a> {
        Window {
            ui: self,
            name,
            open: None,
            flags: WindowFlags::empty(),
            request: WindowRequest::default(),
        }
    }

    /// A part of the window with its own scrolling and clipping. It is laid out like any other
    /// item, and takes all of the space that is left unless given a [`size`](Child::size).
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// ui.child("log").size([0.0, 200.0]).border().show(|ui| {
    ///     for i in 0..100 {
    ///         ui.text_fmt(format_args!("Line {i}"));
    ///     }
    /// });
    /// # }
    /// ```
    pub fn child<'a>(&mut self, name: &'a str) -> Child<'_, 'a> {
        Child {
            ui: self,
            name,
            size: Vec2::ZERO,
            flags: ChildFlags::empty(),
            window_flags: WindowFlags::empty(),
            request: WindowRequest::default(),
        }
    }
}

/// Methods that [`Window`] and [`Child`] have in common.
macro_rules! common_options {
    ($flags:ident) => {
        /// Never smaller than `min` or larger than `max`. Use `f32::INFINITY` for no limit.
        pub fn size_limits(mut self, min: impl Into<Vec2>, max: impl Into<Vec2>) -> Self {
            self.request.limits = Some(Rect::new(min, max));
            self
        }

        /// Adjusts each size that the window is about to get, for example to a fixed aspect
        /// ratio.
        pub fn constrain_size(mut self, constrain: &'a dyn Fn(Vec2) -> Vec2) -> Self {
            self.request.constrain = Some(constrain);
            self
        }

        /// The size of the content, instead of finding out from the items. 0 finds out, for
        /// each axis.
        pub fn content_size(mut self, size: impl Into<Vec2>) -> Self {
            self.request.content_size = size.into();
            self
        }

        /// Scrolls horizontally to this position.
        pub fn scroll_x(mut self, x: f32) -> Self {
            self.request.scroll[0] = Some(x);
            self
        }

        /// Scrolls vertically to this position.
        pub fn scroll_y(mut self, y: f32) -> Self {
            self.request.scroll[1] = Some(y);
            self
        }

        /// Allow scrolling horizontally. Without this, content that is too wide is cut off.
        pub fn horizontal_scrollbar(mut self) -> Self {
            self.$flags |= WindowFlags::HORIZONTAL_SCROLLBAR;
            self
        }

        /// How opaque the background is, instead of what the style says.
        pub fn background_alpha(mut self, alpha: f32) -> Self {
            self.request.background_alpha = Some(alpha);
            self
        }
    };
}

impl<'a> Window<'_, 'a> {
    common_options!(flags);

    /// Where the window is when it is shown for the first time. After that it is where the user
    /// has moved it, and the settings remember that.
    pub fn default_pos(self, pos: impl Into<Vec2>) -> Self {
        self.pos_when(Cond::FirstUseEver, pos)
    }

    /// Where the window is. The user cannot move it.
    pub fn pos(self, pos: impl Into<Vec2>) -> Self {
        self.pos_when(Cond::Always, pos)
    }

    /// Moves the window under a certain condition.
    pub fn pos_when(mut self, when: Cond, pos: impl Into<Vec2>) -> Self {
        let pivot = self.request.pos.map_or(Vec2::ZERO, |(_, _, pivot)| pivot);
        self.request.pos = Some((pos.into(), when, pivot));
        self
    }

    /// Keeps it in a viewport, for example in the application's window with [`ViewportId::MAIN`].
    /// Otherwise, a window that does not fit into that gets one of its own.
    pub fn viewport(mut self, viewport: ViewportId) -> Self {
        self.request.viewport = Some(viewport);
        self
    }

    /// Which point of the window the position is about: (0, 0) is the upper left corner,
    /// (0.5, 0.5) the center, (1, 1) the lower right corner.
    ///
    /// ```
    /// # let mut ctx = ur_gui::Context::new();
    /// # ctx.frame(|ui| {
    /// let center = ui.display_size() * 0.5;
    /// ui.window("Hello").default_pos(center).pivot([0.5, 0.5]).show(|ui| ui.text("Hello!"));
    /// # });
    /// ```
    pub fn pivot(mut self, pivot: impl Into<Vec2>) -> Self {
        let pivot = pivot.into();
        let (pos, when, _) = self
            .request
            .pos
            .unwrap_or((Vec2::ZERO, Cond::Always, pivot));
        self.request.pos = Some((pos, when, pivot));
        self
    }

    /// How large the window is when it is shown for the first time. After that it is as large
    /// as the user has made it, and the settings remember that. 0 fits the content, for each
    /// axis, which is also what happens without this.
    pub fn default_size(self, size: impl Into<Vec2>) -> Self {
        self.size_when(Cond::FirstUseEver, size)
    }

    /// How large the window is. The user cannot change it.
    pub fn size(self, size: impl Into<Vec2>) -> Self {
        self.size_when(Cond::Always, size)
    }

    /// Resizes the window under a certain condition.
    pub fn size_when(mut self, when: Cond, size: impl Into<Vec2>) -> Self {
        self.request.size = Some((size.into(), when));
        self
    }

    /// Whether only the title bar is shown when the window is shown for the first time.
    pub fn default_collapsed(self, collapsed: bool) -> Self {
        self.collapsed_when(Cond::FirstUseEver, collapsed)
    }

    /// Collapses or expands the window under a certain condition.
    pub fn collapsed_when(mut self, when: Cond, collapsed: bool) -> Self {
        self.request.collapsed = Some((collapsed, when));
        self
    }

    /// Adds a button to the title bar that sets `open` to false. While that is false, the
    /// window is not shown.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Gives the window the focus and brings it to the front.
    pub fn focus(mut self) -> Self {
        self.request.focus = true;
        self
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: WindowFlags) -> Self {
        self.flags |= flags;
        self
    }

    fn flag_unless(mut self, enabled: bool, flag: WindowFlags) -> Self {
        self.flags.set(flag, !enabled);
        self
    }

    pub fn title_bar(self, show: bool) -> Self {
        self.flag_unless(show, WindowFlags::NO_TITLE_BAR)
    }

    /// Whether the user can change the size.
    pub fn resizable(self, enabled: bool) -> Self {
        self.flag_unless(enabled, WindowFlags::NO_RESIZE)
    }

    /// Whether the user can move the window.
    pub fn movable(self, enabled: bool) -> Self {
        self.flag_unless(enabled, WindowFlags::NO_MOVE)
    }

    /// Whether the user can collapse the window to its title bar.
    pub fn collapsible(self, enabled: bool) -> Self {
        self.flag_unless(enabled, WindowFlags::NO_COLLAPSE)
    }

    /// Whether the window can be docked, and others with it.
    pub fn dockable(self, enabled: bool) -> Self {
        self.flag_unless(enabled, WindowFlags::NO_DOCKING)
    }

    /// Where the window is docked when it is shown for the first time: the ID of a
    /// [`dock_space`](Ui::dock_space), or what [`Ui::window_dock_id`] says about another window.
    /// After that it is where the user has put it, and the settings remember that.
    pub fn default_dock(self, place: Id) -> Self {
        self.dock_when(Cond::FirstUseEver, Some(place))
    }

    /// Where the window is docked. The user cannot take it out.
    pub fn dock(self, place: Id) -> Self {
        self.dock_when(Cond::Always, Some(place))
    }

    /// Docks the window under a certain condition. `None` takes it out.
    pub fn dock_when(mut self, when: Cond, place: Option<Id>) -> Self {
        self.request.dock = Some((place, when));
        self
    }

    /// What kind of window it is, which says what it can be docked with.
    pub fn class(mut self, class: WindowClass) -> Self {
        self.request.class = class;
        self
    }

    /// Keep the window as large as its content.
    pub fn auto_resize(self) -> Self {
        self.flags(WindowFlags::ALWAYS_AUTO_RESIZE)
    }

    /// Leaves space for a menu bar, which [`Ui::menu_bar`] fills.
    pub fn menu_bar(self) -> Self {
        self.flags(WindowFlags::MENU_BAR)
    }

    /// Shows the window with what `content` adds to it. Returns the result of `content`, or
    /// `None` if it was not called, because the window is closed or collapsed.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let Self {
            ui,
            name,
            open,
            flags,
            request,
        } = self;
        if open.as_deref() == Some(&false) {
            return None;
        }
        let visible = ui.begin_window(name, open, flags, &request);
        let result = visible.then(|| {
            let copies = ui.config.copy_windows_as_text && ui.wants_copy_of_window();
            let (result, text) = ui.capture_text(copies, content);
            if let Some(text) = text {
                ui.set_clipboard_text(&text);
            }
            result
        });
        ui.end_window();
        result
    }
}

/// A child window about to be shown. See [`Ui::child`].
#[must_use = "a child window is not shown until `show` is called"]
pub struct Child<'u, 'a> {
    ui: &'u mut Ui,
    name: &'a str,
    size: Vec2,
    flags: ChildFlags,
    window_flags: WindowFlags,
    request: WindowRequest<'a>,
}

impl std::fmt::Debug for Child<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Child")
            .field("name", &self.name)
            .field("size", &self.size)
            .field("flags", &self.flags)
            .field("window_flags", &self.window_flags)
            .finish_non_exhaustive()
    }
}

impl<'a> Child<'_, 'a> {
    common_options!(window_flags);

    /// The size. For each axis, 0 takes the space that is left, and a negative value leaves
    /// that much of it. On an axis that the user can [resize](ChildFlags::RESIZE_X), this is
    /// only where it starts.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.size = size.into();
        self
    }

    /// Draws a border, and keeps the content away from it.
    pub fn border(self) -> Self {
        self.flags(ChildFlags::BORDER)
    }

    /// As high as the content.
    pub fn auto_height(self) -> Self {
        self.flags(ChildFlags::AUTO_RESIZE_Y)
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: ChildFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Adds flags that child windows have in common with other windows.
    pub fn window_flags(mut self, flags: WindowFlags) -> Self {
        self.window_flags |= flags;
        self
    }

    /// Shows the child window with what `content` adds to it. Returns the result of `content`,
    /// or `None` if it was not called, because the child window cannot be seen.
    ///
    /// Ported from `BeginChildEx` and `EndChild`.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let id = self.ui.id(self.name);
        self.show_as(id, false, content)
    }

    /// The same with another ID than the name has. If `always`, the content is also wanted when it
    /// cannot be seen, to measure it.
    pub(crate) fn show_as<R>(
        self,
        id: Id,
        always: bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<R> {
        let Self {
            ui,
            name,
            size,
            mut flags,
            mut window_flags,
            mut request,
        } = self;
        let parent = ui.current_window();

        // What fits the content cannot be resized.
        flags.set(
            ChildFlags::RESIZE_X,
            flags.contains(ChildFlags::RESIZE_X) && !flags.contains(ChildFlags::AUTO_RESIZE_X),
        );
        flags.set(
            ChildFlags::RESIZE_Y,
            flags.contains(ChildFlags::RESIZE_Y) && !flags.contains(ChildFlags::AUTO_RESIZE_Y),
        );
        window_flags |= WindowFlags::NO_TITLE_BAR | WindowFlags::NO_COLLAPSE;
        window_flags |= ui.windows[parent].flags & WindowFlags::NO_MOVE;
        let auto = ChildFlags::AUTO_RESIZE_X | ChildFlags::AUTO_RESIZE_Y;
        window_flags.set(
            WindowFlags::ALWAYS_AUTO_RESIZE,
            flags.intersects(auto | ChildFlags::ALWAYS_AUTO_RESIZE),
        );
        if !flags.intersects(ChildFlags::RESIZE_X | ChildFlags::RESIZE_Y) {
            window_flags |= WindowFlags::NO_RESIZE | WindowFlags::NO_SAVED_SETTINGS;
        }

        let framed = flags.contains(ChildFlags::FRAME_STYLE);
        if framed {
            flags |= ChildFlags::BORDER | ChildFlags::ALWAYS_USE_WINDOW_PADDING;
        }

        let available = ui.available_size();
        let default = vec2(
            if flags.contains(ChildFlags::AUTO_RESIZE_X) {
                0.0
            } else {
                available.x
            },
            if flags.contains(ChildFlags::AUTO_RESIZE_Y) {
                0.0
            } else {
                available.y
            },
        );
        request.size = Some((ui.resolve_size(size, default), Cond::Always));
        request.child = Some((id, flags));

        let begin = |ui: &mut Ui| {
            let border = if flags.contains(ChildFlags::BORDER) {
                ui.style.child_border_size
            } else {
                0.0
            };
            ui.with_style(StyleVar::ChildBorderSize(border), |ui| {
                ui.begin_window(name, None, window_flags, &request)
            })
        };
        // Only for the window itself, not for what is inside.
        let visible = if framed {
            let style = &ui.style;
            let color = style.colors[Col::FrameBg];
            let vars = [
                StyleVar::ChildRounding(style.frame_rounding),
                StyleVar::ChildBorderSize(style.frame_border_size),
                StyleVar::WindowPadding(style.frame_padding),
            ];
            ui.with_color(Col::ChildBg, color, |ui| ui.with_styles(&vars, begin))
        } else {
            begin(ui)
        };

        let child = ui.current_window();
        let visible = visible || always;
        ui.windows[child].skip_items &= !always;
        let is_flattened = flags.contains(ChildFlags::NAV_FLATTENED);
        ui.enter_child_by_keyboard(child, id, is_flattened);

        let result = visible.then(|| content(ui));

        let (size, is_first) = {
            let window = &ui.windows[child];
            (window.size, window.begin_count == 1)
        };
        ui.end_window();
        if is_first {
            let rect = Rect::from_min_size(ui.cursor_pos(), size);
            ui.item_size(size, None);
            let nav = &ui.windows[child].nav;
            if nav.is_enterable() && !is_flattened {
                let has_items = nav.layers != 0;
                ui.item_add(rect, Some(id));
                ui.draw_nav_cursor(rect, id);
                if !has_items && ui.windows.focused == Some(child) {
                    // There is nothing in it to mark, but it can be scrolled.
                    ui.draw_child_cursor(rect);
                }
            } else {
                let layers = nav.next_layers;
                ui.item_add_no_nav(rect, id);
                if is_flattened {
                    ui.windows[parent].nav.next_layers |= layers;
                }
            }
            if ui.windows.hovered == Some(child) {
                ui.items.last.status |= ItemStatus::HOVERED_WINDOW;
            }
            ui.windows[child].child_status = ui.items.last.status;
        } else {
            // More was added to a child window that is already in the layout.
            let window = &ui.windows[child];
            ui.items.last.id = Some(window.child_id);
            ui.items.last.rect = window.rect();
            ui.items.last.status = window.child_status;
        }
        result
    }
}

impl Ui {
    /// Enter on a child window moves the focus into it.
    fn enter_child_by_keyboard(&mut self, child: WindowIdx, id: Id, is_flattened: bool) {
        // Holds the key, so that it does not also press the first item in the window.
        let holder = id.child("##Child");
        if self.items.active == Some(holder) {
            self.clear_active_id();
        }
        if self.nav.activate == Some(id) && !is_flattened && self.windows[child].nav.is_enterable()
        {
            self.focus_window_at(Some(child));
            self.nav_init_window(child, false);
            self.set_active_id_in(holder, child);
            self.items.active_by_keyboard = true;
            self.nav_show_cursor();
        }
    }

    fn draw_child_cursor(&mut self, rect: Rect) {
        if !self.nav.cursor_visible {
            return;
        }
        let color = self.color(Col::NavCursor);
        let thickness = self.grid.length(2.0);
        let rounding = self.style.child_rounding;
        self.draw_list()
            .rect(rect)
            .rounding(rounding)
            .stroke(color, thickness);
    }

    /// For drawing into the current window, behind items that are submitted later.
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// # use ur_gui::math::{Color, Rect, vec2};
    /// # fn example(ui: &mut Ui) {
    /// let rect = Rect::from_min_size(ui.cursor_pos(), [100.0, 40.0]);
    /// ui.draw_list().rect(rect).rounding(6.0).fill(Color::hex(0x4296FA));
    /// ui.dummy(rect.size());
    /// # }
    /// ```
    pub fn draw_list(&mut self) -> Painter<'_> {
        let current = self.current_window();
        let window = &mut self.windows[current];
        window.write_accessed = true;
        Painter::new(&mut window.draw_list, &mut self.shared)
    }

    /// For drawing behind all windows in the current [`viewport`](Self::viewport).
    pub fn background_draw_list(&mut self) -> Painter<'_> {
        let current = self.viewports.current;
        Painter::new(&mut self.viewports[current].background, &mut self.shared)
    }

    /// For drawing in front of all windows in the current [`viewport`](Self::viewport).
    pub fn foreground_draw_list(&mut self) -> Painter<'_> {
        self.foreground_of(self.viewports.current)
    }
}
