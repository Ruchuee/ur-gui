//! Using the interface with the keyboard: which item has the focus, where the arrow keys and Tab
//! lead to, and what Space and Enter do.
//!
//! Ported from `imgui.cpp`, "KEYBOARD/GAMEPAD NAVIGATION", without the gamepad. A key that is
//! pressed becomes a request. While the frame is built, each item of the focused window tells
//! where it is ([`Ui::nav_process_item`]), and the best one gets the focus when the next frame
//! begins.

mod request;
mod score;
mod windowing;

pub(crate) use windowing::Windowing;

use crate::Ui;
use crate::id::Id;
use crate::input::{Key, Modifiers, Owner};
use crate::item::ItemFlags;
use crate::math::{Dir, Rect, Vec2, vec2};
use crate::style::Col;
use crate::window::{WindowFlags, WindowIdx};

/// An item that was activated with the keyboard is highlighted for this long.
const ACTIVATED_HIGHLIGHT: f64 = 0.10;

/// Menu bar and title bar are apart from the content of a window. Alt switches between the two.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum NavLayer {
    #[default]
    Main,
    Menu,
}

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) struct MoveFlags: u16 {
        /// If there is nothing in that direction, go on from the opposite side.
        const LOOP_X = 1 << 0;
        const LOOP_Y = 1 << 1;
        /// The same, but in the next line.
        const WRAP_X = 1 << 2;
        const ANY_WRAP = Self::LOOP_X.bits() | Self::LOOP_Y.bits() | Self::WRAP_X.bits();
        /// The focused item itself may be the result.
        const ALLOW_CURRENT = 1 << 3;
        /// Prefer items that can be seen already.
        const ALSO_SCORE_VISIBLE = 1 << 4;
        /// Scroll all the way to the top or the bottom.
        const SCROLL_TO_EDGE = 1 << 5;
        /// Continues a request of the last frame.
        const FORWARDED = 1 << 6;
        /// Asked for by the application, so any item will do.
        const FROM_APPLICATION = 1 << 7;
        const TABBING = 1 << 8;
        const PAGE = 1 << 9;
        const ACTIVATE = 1 << 10;
        /// The move does not change a selection.
        const NO_SELECT = 1 << 11;
        const KEEP_CURSOR = 1 << 12;
    }
}

bitflags::bitflags! {
    /// How an item was activated.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) struct ActivateFlags: u8 {
        /// To type a value. This is what Enter does.
        const PREFER_INPUT = 1 << 0;
        /// To change a value with the arrow keys. This is what Space does.
        const PREFER_TWEAK = 1 << 1;
        /// Keep the cursor and the selection of a text input.
        const KEEP_STATE = 1 << 2;
        const FROM_TABBING = 1 << 3;
        const FROM_SHORTCUT = 1 << 4;
        const FROM_APPLICATION = 1 << 5;
    }
}

/// What is remembered of an item that may get the focus.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NavItem {
    pub window: Option<WindowIdx>,
    pub id: Option<Id>,
    pub scope: Option<Id>,
    /// Relative to the content of its window.
    pub rect: Rect,
    /// It takes text, so that Tab should start typing.
    pub inputable: bool,
    pub selection: Option<usize>,
    /// How far away it is, by different measures.
    dist_box: f32,
    dist_center: f32,
    dist_axial: f32,
}

impl Default for NavItem {
    fn default() -> Self {
        Self {
            window: None,
            id: None,
            scope: None,
            rect: Rect::default(),
            inputable: false,
            selection: None,
            dist_box: f32::MAX,
            dist_center: f32::MAX,
            dist_axial: f32::MAX,
        }
    }
}

/// A change of the focus by the keyboard that has just taken effect.
#[derive(Clone, Copy, Debug)]
pub(crate) struct JustMoved {
    pub id: Id,
    pub from_scope: Option<Id>,
    pub to_scope: Option<Id>,
    pub modifiers: Modifiers,
    pub is_tabbing: bool,
    /// The window has only appeared.
    pub is_init: bool,
    pub has_selection: bool,
}

/// What each window remembers.
#[derive(Clone, Debug)]
pub(crate) struct WindowNav {
    /// The window that the keyboard sees as one with this one. Usually itself.
    pub root: WindowIdx,
    /// The focus scope of the items at the root of the window.
    pub scope: Id,
    /// The item that had the focus last, for each layer.
    pub last_ids: [Option<Id>; 2],
    pub rects: [Rect; 2],
    /// The column to stay in when moving up and down, and the row when moving left and right.
    preferred: [[Option<f32>; 2]; 2],
    /// Which layers have any items: a bit for each. The first is that of the last frame.
    pub layers: u8,
    pub next_layers: u8,
    pub can_scroll_y: bool,
    /// Do not show the cursor in this frame.
    pub hide_cursor: bool,
}

impl WindowNav {
    pub fn new(id: Id, idx: WindowIdx) -> Self {
        Self {
            root: idx,
            scope: id,
            last_ids: [None; 2],
            rects: [Rect::default(); 2],
            preferred: [[None; 2]; 2],
            layers: 0,
            next_layers: 0,
            can_scroll_y: false,
            hide_cursor: false,
        }
    }

    /// Whether the focus can go into the window.
    pub fn is_enterable(&self) -> bool {
        self.layers != 0 || self.can_scroll_y
    }
}

/// The focused window is `Windows::focused`, the focused item `Items::focused`.
/// Why the first focused item of a window is what it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum InitKind {
    #[default]
    First,
    /// The application wants it.
    Default,
    /// It is what was chosen from a list before, which can be seen already.
    Selected,
}

#[derive(Debug, Default)]
pub(crate) struct Nav {
    pub layer: NavLayer,
    /// The focus scope that the focused item is in.
    pub scope: Option<Id>,
    /// The focused item was submitted in this frame.
    pub is_alive: bool,
    /// Whether the focused item is marked. Not while only the mouse is used.
    pub cursor_visible: bool,
    /// The keyboard was used last, so the focused item counts as hovered instead of the one
    /// under the mouse.
    pub overrides_mouse: bool,
    mouse_pos_dirty: bool,

    /// The item that Space or Enter was pressed on in this frame, or that code has activated.
    pub activate: Option<Id>,
    /// The one that a key is held on.
    pub activate_down: Option<Id>,
    pub activate_pressed: Option<Id>,
    pub activate_flags: ActivateFlags,
    pub next_activate: Option<(Id, ActivateFlags)>,
    /// Along with the time when that ends.
    highlight_activated: Option<(Id, f64)>,

    /// Any item may matter to one of the requests.
    pub any_request: bool,
    /// The first item in the window should get the focus.
    pub init_request: bool,
    init_from_move: bool,
    init_kind: InitKind,
    pub init_result: NavItem,
    /// The focused item was chosen automatically, and nothing on the screen has shown that.
    is_unseen: bool,

    pub move_submitted: bool,
    /// Items are still being compared.
    pub move_scoring: bool,
    move_forward: bool,
    pub move_flags: MoveFlags,
    pub move_dir: Option<Dir>,
    clip_dir: Option<Dir>,
    move_modifiers: Modifiers,
    /// Where the move starts from.
    scoring_rect: Rect,
    /// The item that has the focus while the results are looked at.
    scoring_from: Option<Id>,
    /// Items in it must not be left out, although they cannot be seen.
    pub no_clip_rect: Option<Rect>,
    pub result_local: NavItem,
    result_visible: NavItem,
    /// In another window, by way of [`ChildFlags::NAV_FLATTENED`].
    ///
    /// [`ChildFlags::NAV_FLATTENED`]: crate::ChildFlags::NAV_FLATTENED
    result_other: NavItem,
    tabbing_dir: i32,
    tabbing_counter: i32,
    tabbing_first: NavItem,

    /// The arrow keys are going from one open menu to the next one in this menu bar, which will
    /// open then. Also whether they have gone beyond the last one, to the first.
    pub menu_switch: Option<(WindowIdx, bool)>,

    pub just_moved: Option<JustMoved>,
    pub last_selection: Option<usize>,
    /// The item and the window whose context menu was asked for with the keyboard.
    pub context_menu_item: Option<Id>,
    pub context_menu_window: Option<WindowIdx>,
    pub windowing: Windowing,
    /// Where the mouse should be put.
    pub set_mouse_pos: Option<Vec2>,
}

impl Nav {
    pub fn update_any_request(&mut self) {
        self.any_request = self.move_scoring || self.init_request;
    }

    pub fn cancel_move(&mut self) {
        self.move_submitted = false;
        self.move_scoring = false;
        self.update_any_request();
    }

    /// Whether Shift+Tab was pressed.
    pub fn is_tabbing_back(&self) -> bool {
        self.tabbing_dir < 0
    }

    /// Whether there is a request in this direction that no item has met so far.
    pub fn is_unanswered(&self) -> bool {
        self.move_scoring && self.result_local.id.is_none() && self.result_other.id.is_none()
    }

    /// Whether the item was activated from the keyboard a moment ago.
    pub fn is_highlighted(&self, id: Id) -> bool {
        self.highlight_activated
            .is_some_and(|(activated, _)| activated == id)
    }

    /// Whether the last request has been met or given up.
    pub fn has_arrived(&self) -> bool {
        !self.move_submitted && !self.move_forward
    }

    /// Whether anything will be different in the next frame.
    pub fn needs_another_frame(&self) -> bool {
        !self.has_arrived()
            || self.init_result.id.is_some()
            || self.next_activate.is_some()
            || self.activate.is_some()
    }
}

/// When the item is marked that the keyboard is used with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NavCursor {
    /// After a key was pressed that moves the focus, until the mouse is used.
    #[default]
    Auto,
    /// Always, while a window has the focus.
    Always,
    /// When the application says so, with
    /// [`set_nav_cursor_visible`](crate::Ui::set_nav_cursor_visible).
    Manual,
}

/// Keys that move the focus, or start using what has it.
const NAV_KEYS: [Key; 7] = [
    Key::Space,
    Key::Enter,
    Key::Escape,
    Key::LeftArrow,
    Key::RightArrow,
    Key::UpArrow,
    Key::DownArrow,
];

impl Ui {
    /// Whether the keyboard moves around in the focused window.
    pub(crate) fn nav_is_active(&self) -> bool {
        self.config.keyboard_navigation
            && self
                .windows
                .focused
                .is_some_and(|idx| !self.windows[idx].flags.contains(WindowFlags::NO_NAV_INPUTS))
    }

    /// Whether a key was pressed that nothing else has a claim on.
    pub(crate) fn nav_key_pressed(&self, key: Key, repeat: bool) -> bool {
        let pressed = if repeat {
            self.input.is_key_pressed_or_repeated(key)
        } else {
            self.input.is_key_pressed(key)
        };
        pressed && self.nav_key_is_free(key)
    }

    fn nav_key_is_free(&self, key: Key) -> bool {
        self.input.key_allows(key, Owner::None)
            && !(self.items.active.is_some() && self.items.active_uses_keyboard)
    }

    /// Ported from `NavUpdate`.
    pub(crate) fn nav_update(&mut self) {
        self.nav.set_mouse_pos = None;
        self.nav.just_moved = None;
        if self.nav.init_result.id.is_some() {
            self.nav_apply_init_result();
        }
        self.nav.init_request = false;
        self.nav.init_from_move = false;
        self.nav.init_result = NavItem::default();
        if self.nav.move_submitted {
            self.nav_apply_move_result();
        }
        self.nav.tabbing_counter = 0;
        self.nav.move_submitted = false;
        self.nav.move_scoring = false;

        let nav = &mut self.nav;
        let wants_mouse_pos = std::mem::take(&mut nav.mouse_pos_dirty)
            && nav.is_alive
            && nav.cursor_visible
            && nav.overrides_mouse
            && self.windows.focused.is_some();

        self.nav_update_windowing();
        self.nav_update_cancel();
        self.nav_update_context_menu();
        self.nav_update_activation();
        self.nav_create_move_request();
        if self.nav.move_dir.is_none() {
            self.nav_create_tabbing_request();
        }
        self.nav.update_any_request();
        self.nav.is_alive = false;
        self.nav_scroll_without_items();

        if !self.config.keyboard_navigation {
            self.nav.cursor_visible = false;
            self.nav.overrides_mouse = false;
        } else if self.config.nav_cursor == NavCursor::Always {
            self.nav.cursor_visible = self.nav_is_active();
        }
        if wants_mouse_pos && self.config.keyboard_navigation && self.config.navigation_moves_mouse
        {
            self.nav.set_mouse_pos = Some(self.nav_reference_pos(false));
        }
    }

    /// Space and Enter, and what code has asked for.
    fn nav_update_activation(&mut self) {
        let is_active = self.nav_is_active();
        let nav = &mut self.nav;
        nav.activate = None;
        nav.activate_down = None;
        nav.activate_pressed = None;
        nav.activate_flags = ActivateFlags::empty();
        if let Some(id) = self.items.focused
            && is_active
            && self.nav.cursor_visible
            && self.nav.windowing.target.is_none()
        {
            let down = self.input.is_key_down(Key::Space) && self.nav_key_is_free(Key::Space);
            let pressed = down && self.input.is_key_pressed(Key::Space);
            let enter = self.nav_key_pressed(Key::Enter, false)
                || self.nav_key_pressed(Key::KeypadEnter, false);
            let active = self.items.active;
            let usable = active.is_none() || active == Some(id);
            if active.is_none() && pressed {
                self.nav.activate = Some(id);
                self.nav.activate_flags = ActivateFlags::PREFER_TWEAK;
            }
            if usable && enter {
                self.nav.activate = Some(id);
                self.nav.activate_flags = ActivateFlags::PREFER_INPUT;
            }
            if usable && (down || enter) {
                self.nav.activate_down = Some(id);
            }
            if usable && (pressed || enter) {
                self.nav.activate_pressed = Some(id);
                self.nav.highlight_activated = Some((id, self.time + ACTIVATED_HIGHLIGHT));
            }
        }
        if self.windows.focused.is_some() && !is_active {
            self.nav.cursor_visible = false;
        }

        if let Some((_, until)) = self.nav.highlight_activated {
            let rest = until - self.time;
            if rest > 0.0 {
                self.repaint.after(rest as f32);
            } else {
                self.nav.highlight_activated = None;
            }
        }
        let nav = &mut self.nav;
        if let Some((id, flags)) = nav.next_activate.take() {
            nav.activate = Some(id);
            nav.activate_down = Some(id);
            nav.activate_pressed = Some(id);
            nav.activate_flags = flags;
        }
    }

    pub(crate) fn nav_highlight_activated(&mut self, id: Id) {
        self.nav.highlight_activated = Some((id, self.time + ACTIVATED_HIGHLIGHT));
    }

    /// Without any items, the arrow keys scroll.
    fn nav_scroll_without_items(&mut self) {
        let Some(idx) = self.windows.focused else {
            return;
        };
        if !self.nav_is_active() || self.nav.windowing.target.is_some() {
            return;
        }
        let window = &mut self.windows[idx];
        if window.nav.layers != 0 || !window.nav.can_scroll_y {
            return;
        }
        let Some(dir) = self.nav.move_dir else {
            return;
        };
        let step = window.line_height * 3.0;
        let scroll = window.scroll;
        match dir {
            Dir::Left => window.set_scroll(0, scroll.x - step),
            Dir::Right => window.set_scroll(0, scroll.x + step),
            Dir::Up => window.set_scroll(1, scroll.y - step),
            Dir::Down => window.set_scroll(1, scroll.y + step),
        }
    }

    /// Escape: stops using an item, leaves a menu bar or a child window, closes a popup, and in
    /// the end takes the focus from the item.
    ///
    /// Ported from `NavUpdateCancelRequest`.
    fn nav_update_cancel(&mut self) {
        if !self.config.keyboard_navigation || !self.nav_key_pressed(Key::Escape, false) {
            return;
        }
        if self.items.active.is_some() {
            self.clear_active_id();
            return;
        }
        if self.nav.layer == NavLayer::Menu {
            self.nav_restore_layer(NavLayer::Main);
            self.nav_show_cursor();
            return;
        }
        if let Some(focused) = self.windows.focused {
            let child = self.windows[focused].nav.root;
            if self.windows[child].is_child
                && let Some(parent) = self.windows[child].parent
            {
                let id = self.windows[child].child_id;
                let rect = self.windows[child].rect();
                self.focus_window_at(Some(parent));
                let rect = self.nav_relative(parent, rect);
                let scope = self.windows[parent].nav.scope;
                self.set_nav_id(Some(id), NavLayer::Main, Some(scope), rect);
                self.nav_show_cursor();
                return;
            }
        }
        if self.popups.top_can_be_closed(&self.windows) {
            self.close_popup_to_level(self.popups.open.len() - 1, true);
            return;
        }
        if let Some(focused) = self.windows.focused
            && self.windows[focused].role.is_popup()
        {
            self.windows[focused].nav.last_ids[0] = None;
        }
        let (item, window) = (
            self.config.escape_clears_item_focus,
            self.config.escape_clears_window_focus,
        );
        if item || window {
            self.items.focused = None;
        }
        if window {
            self.focus_window_at(None);
        }
    }

    fn nav_update_context_menu(&mut self) {
        self.nav.context_menu_item = None;
        self.nav.context_menu_window = None;
        let Some(focused) = self.windows.focused else {
            return;
        };
        let by_f10 = self.input.modifiers() == Modifiers::SHIFT;
        let requested = self.input.is_key_released(Key::Menu)
            && self.input.has_focus()
            && self.nav_key_is_free(Key::Menu)
            || by_f10 && self.nav_key_pressed(Key::F10, false);
        if !self.config.keyboard_navigation || !requested {
            return;
        }
        self.nav.context_menu_item = self.items.focused;
        self.nav.context_menu_window = Some(focused);
        // The buttons of the title bar stand for all of it.
        let window = &self.windows[focused];
        let buttons = ["#CLOSE", "#COLLAPSE"].map(|name| Some(window.id.child(name)));
        if buttons.contains(&self.items.focused) {
            self.nav.context_menu_item = Some(window.move_id);
        }
        if self.windows[focused].dock.is_host
            && let Some(tab) = self.items.focused
            && let Some(docked) = self.windows.iter().find(|window| window.tab_id == tab)
        {
            // The tab of a docked window is its title bar.
            self.nav.context_menu_item = Some(docked.move_id);
        }
        self.nav_show_cursor();
    }

    /// Marks the focused item from now on, since the keyboard has been used.
    ///
    /// Ported from `SetNavCursorVisibleAfterMove`.
    pub(crate) fn nav_show_cursor(&mut self) {
        if self.config.nav_cursor != NavCursor::Manual {
            self.nav.cursor_visible = self.nav_is_active();
        }
        self.nav.is_unseen = false;
        self.nav.overrides_mouse = true;
        self.nav.mouse_pos_dirty = true;
    }

    /// Stops marking the focused item, since the mouse has been used.
    pub(crate) fn hide_nav_cursor(&mut self) {
        if self.config.nav_cursor == NavCursor::Auto {
            self.nav.cursor_visible = false;
        }
    }

    /// Ported from `SetNavWindow`.
    pub(crate) fn set_nav_window(&mut self, window: Option<WindowIdx>) {
        if self.windows.focused != window {
            self.windows.focused = window;
            self.nav.last_selection = None;
        }
        self.nav.init_request = false;
        self.nav.move_submitted = false;
        self.nav.move_scoring = false;
        self.nav.update_any_request();
    }

    fn clear_preferred_pos(&mut self) {
        if let Some(focused) = self.windows.focused {
            let root = self.windows[focused].nav.root;
            self.windows[root].nav.preferred[self.nav.layer as usize] = [None; 2];
        }
    }

    /// Ported from `SetNavID`.
    pub(crate) fn set_nav_id(
        &mut self,
        id: Option<Id>,
        layer: NavLayer,
        scope: Option<Id>,
        rect: Rect,
    ) {
        self.items.focused = id;
        self.nav.layer = layer;
        self.set_nav_scope(scope);
        if let Some(focused) = self.windows.focused {
            let nav = &mut self.windows[focused].nav;
            nav.last_ids[layer as usize] = id;
            nav.rects[layer as usize] = rect;
        }
        self.nav.is_unseen = false;
        self.clear_preferred_pos();
    }

    /// Gives the focus to an item of the current window or of `window`, without bringing it to
    /// the front.
    ///
    /// Ported from `SetFocusID`.
    pub(crate) fn set_focus_id(&mut self, id: Id, window: WindowIdx) {
        if self.windows.focused != Some(window) {
            self.set_nav_window(Some(window));
        }
        let layer = self.windows[window].layout.nav_layer;
        self.items.focused = Some(id);
        self.nav.is_unseen = false;
        self.nav.layer = layer;
        let scope = self.focus_scope();
        self.set_nav_scope(Some(scope));
        let last = self.items.last;
        let rect = self.nav_relative(window, last.nav_rect);
        let nav = &mut self.windows[window].nav;
        nav.last_ids[layer as usize] = Some(id);
        if last.id == Some(id) {
            nav.rects[layer as usize] = rect;
        }
        if self.items.active_alive == Some(id) {
            self.nav.is_alive = true;
        }
        if self.items.active_by_keyboard {
            self.nav.overrides_mouse = true;
        } else {
            self.hide_nav_cursor();
        }
        self.clear_preferred_pos();
    }

    /// Notes the focus scope that shortcuts and selections go by, and those around it.
    ///
    /// Ported from `SetNavFocusScope`.
    pub(crate) fn set_nav_scope(&mut self, scope: Option<Id>) {
        self.nav.scope = scope;
        let windows = &mut self.windows;
        windows.focus_path.clear();
        let Some(scope) = scope else {
            return;
        };
        windows.focus_path.push(scope);
        let mut next = windows.focused;
        while let Some(idx) = next {
            let scope = windows[idx].nav.scope;
            if windows.focus_path.last() != Some(&scope) {
                windows.focus_path.push(scope);
            }
            next = windows[idx].parent;
        }
    }

    /// The focus scope that items are being added to.
    pub(crate) fn focus_scope(&self) -> Id {
        let window = &self.windows[self.current_window()];
        window.layout.focus_scope.unwrap_or(window.nav.scope)
    }

    /// Makes everything inside a scope of its own: Tab does not lead out of it, and shortcuts
    /// asked for inside only work while something in it has the focus.
    pub fn with_focus_scope<R>(&mut self, id: Id, content: impl FnOnce(&mut Self) -> R) -> R {
        let previous = self.layout().focus_scope.replace(id);
        let result = content(self);
        self.layout().focus_scope = previous;
        result
    }

    /// Relative to the content of a window, so that it stays right when that is scrolled.
    pub(crate) fn nav_relative(&self, window: WindowIdx, rect: Rect) -> Rect {
        rect.translate(-self.windows[window].layout.cursor_start)
    }

    fn nav_absolute(&self, window: WindowIdx, rect: Rect) -> Rect {
        rect.translate(self.windows[window].layout.cursor_start)
    }

    /// Goes back to where the focus was in this layer of the focused window.
    ///
    /// Ported from `NavRestoreLayer`.
    fn nav_restore_layer(&mut self, layer: NavLayer) {
        if layer == NavLayer::Main
            && let Some(focused) = self.windows.focused
        {
            let inside = self.focused_in_dock_host(focused).unwrap_or(focused);
            let window = self.windows.last_focused_child(inside);
            self.windows.focused = Some(window);
            self.nav.last_selection = None;
        }
        let Some(window) = self.windows.focused else {
            return;
        };
        let nav = &self.windows[window].nav;
        if let Some(id) = nav.last_ids[layer as usize] {
            let (scope, rect) = (nav.scope, nav.rects[layer as usize]);
            self.set_nav_id(Some(id), layer, Some(scope), rect);
        } else {
            self.nav.layer = layer;
            self.nav_init_window(window, true);
        }
    }

    /// Looks for the first item in the window to give the focus to. Has to be called before any
    /// is submitted.
    ///
    /// Ported from `NavInitWindow`.
    pub(crate) fn nav_init_window(&mut self, window: WindowIdx, force: bool) {
        let state = &self.windows[window];
        let scope = state.nav.scope;
        if state.flags.contains(WindowFlags::NO_NAV_INPUTS) {
            self.items.focused = None;
            self.set_nav_scope(Some(scope));
            return;
        }
        let starts_anew =
            !state.is_child || state.role.is_popup() || state.nav.last_ids[0].is_none() || force;
        if starts_anew {
            self.set_nav_id(None, self.nav.layer, Some(scope), Rect::default());
            self.nav.init_request = true;
            self.nav.init_from_move = false;
            self.nav.init_kind = InitKind::First;
            self.nav.init_result = NavItem::default();
            self.nav.update_any_request();
        } else {
            self.items.focused = state.nav.last_ids[0];
            self.set_nav_scope(Some(scope));
        }
    }

    /// Whether popups and tooltips go next to the focused item, and not next to the mouse.
    pub(crate) fn nav_places_popups(&self, is_popup: bool) -> bool {
        let by_shortcut = is_popup
            && self.items.active.is_some()
            && self.items.active_from_shortcut
            && self.items.active == self.items.last.id;
        by_shortcut
            || self.nav.cursor_visible && self.nav.overrides_mouse && self.windows.focused.is_some()
    }

    /// Where a popup or a tooltip belongs: the mouse, or the lower left corner of the focused
    /// item.
    ///
    /// Ported from `NavCalcPreferredRefPos`.
    pub(crate) fn nav_reference_pos(&self, is_popup: bool) -> Vec2 {
        if !self.nav_places_popups(is_popup) {
            return self.input.last_mouse_pos() + vec2(1.0, 0.0);
        }
        let by_shortcut = is_popup
            && self.items.active_from_shortcut
            && self.items.active.is_some()
            && self.items.active == self.items.last.id;
        let mut rect = self.items.last.nav_rect;
        if !by_shortcut && let Some(focused) = self.windows.focused {
            let window = &self.windows[focused];
            rect = self.nav_absolute(focused, window.nav.rects[self.nav.layer as usize]);
            // It is about to be somewhere else.
            if !window.active {
                rect = rect.translate(window.scroll - window.next_scroll());
            }
        }
        let padding = self.style.frame_padding;
        let pos = vec2(
            rect.min.x + (padding.x * 4.0).min(rect.width()),
            rect.max.y - padding.y.min(rect.height()),
        );
        let viewport = self
            .windows
            .focused
            .and_then(|idx| self.windows[idx].viewport);
        let limits = match viewport {
            Some(id) => self.viewports[id].rect(),
            None => self.viewport_rect(),
        };
        self.grid.floor(pos.max(limits.min).min(limits.max))
    }

    /// Marks an item if it has the focus and the keyboard is being used. Widgets call this after
    /// [`item_add`](Self::item_add), with the rectangle that they fill.
    ///
    /// Ported from `RenderNavCursor`.
    pub fn draw_nav_cursor(&mut self, rect: Rect, id: Id) {
        let rounding = self.style.frame_rounding;
        self.draw_nav_cursor_with(rect, id, rounding, false);
    }

    pub(crate) fn draw_nav_cursor_with(
        &mut self,
        rect: Rect,
        id: Id,
        rounding: f32,
        compact: bool,
    ) {
        // The first two checks are all that is done for nearly every item.
        if self.items.focused != Some(id) || !self.nav.cursor_visible {
            return;
        }
        let last = &self.items.last;
        if last.id == Some(id) && last.flags.contains(ItemFlags::NO_NAV) {
            return;
        }
        let window = &self.windows[self.current_window()];
        if window.nav.hide_cursor {
            return;
        }
        let clip = window.clip_rect;
        let rect = rect.intersect(clip);
        if rect.is_inverted() {
            return;
        }
        let color = self.color(Col::NavCursor);
        let thickness = self.grid.length(2.0);
        if compact {
            let mut p = self.draw_list();
            p.rect(rect).rounding(rounding).stroke(color, thickness);
            return;
        }
        let rect = rect.expand(Vec2::splat(self.grid.length(3.0) + thickness * 0.5));
        let rect = Rect::new(self.grid.round(rect.min), self.grid.round(rect.max));
        let mut p = self.draw_list();
        let draw = |p: &mut crate::draw::Painter<'_>| {
            p.rect(rect).rounding(rounding).stroke(color, thickness);
        };
        if clip.contains_rect(rect) {
            draw(&mut p);
        } else {
            // It may go beyond the edge that the item itself touches.
            p.with_absolute_clip_rect(rect, draw);
        }
    }

    /// Gives the keyboard focus to the last item, and scrolls to it. Unlike
    /// [`focus_next_item`](Self::focus_next_item) that does not start typing into it.
    ///
    /// Ported from `FocusItem`.
    pub fn focus_last_item(&mut self) {
        let flags = MoveFlags::TABBING
            | MoveFlags::FROM_APPLICATION
            | MoveFlags::KEEP_CURSOR
            | MoveFlags::NO_SELECT;
        if self.request_focus(flags) {
            self.nav_resolve_with_last_item();
        }
    }

    /// Starts using the last item with the keyboard: a text input is ready to be typed into.
    pub fn activate_last_item(&mut self) {
        let flags = MoveFlags::TABBING
            | MoveFlags::ACTIVATE
            | MoveFlags::FROM_APPLICATION
            | MoveFlags::KEEP_CURSOR;
        if self.request_focus(flags) {
            self.nav_resolve_with_last_item();
        }
    }

    /// Starts using the next item with the keyboard. In front of a text input, this lets the user
    /// type right away. Do it once, for example when a window appears, and not in each frame.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, name: &mut String) {
    /// ui.window("Rename").show(|ui| {
    ///     if ui.is_window_appearing() {
    ///         ui.focus_next_item();
    ///     }
    ///     ui.input_text("Name", name);
    /// });
    /// # }
    /// ```
    ///
    /// Ported from `SetKeyboardFocusHere`.
    pub fn focus_next_item(&mut self) {
        self.focus_item_after(0);
    }

    /// [`focus_next_item`](Self::focus_next_item), but leaves out a number of items first. A
    /// widget with several parts has as many items.
    pub fn focus_item_after(&mut self, skipped: usize) {
        let flags = MoveFlags::TABBING
            | MoveFlags::ACTIVATE
            | MoveFlags::FROM_APPLICATION
            | MoveFlags::KEEP_CURSOR;
        if self.request_focus(flags) {
            self.nav.tabbing_dir = 1;
            self.nav.tabbing_counter = i32::try_from(skipped).unwrap_or(i32::MAX - 1) + 1;
        }
    }

    fn request_focus(&mut self, flags: MoveFlags) -> bool {
        // What the mouse is dragging should not be let go of.
        if self.drag_drop.is_active() || self.windows.moving.is_some() {
            return false;
        }
        let current = self.current_window();
        self.set_nav_window(Some(current));
        self.nav_submit_move(None, flags);
        true
    }

    /// Lets the last item have the focus when its window appears, instead of the first one. It is
    /// marked, and it is what Enter presses.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// ui.modal("Delete?").show(|ui| {
    ///     ui.button("Delete");
    ///     ui.same_line();
    ///     ui.button("Cancel");
    ///     ui.set_default_focus();
    /// });
    /// # }
    /// ```
    ///
    /// Ported from `SetItemDefaultFocus`, which does not mark it, so that Enter does nothing until
    /// another key was used.
    pub fn set_default_focus(&mut self) {
        self.set_first_focus(InitKind::Default);
    }

    /// Lets the keyboard start at the last item, which is what was chosen from a list before.
    pub(crate) fn set_focus_on_selected(&mut self) {
        self.set_first_focus(InitKind::Selected);
    }

    fn set_first_focus(&mut self, kind: InitKind) {
        let current = self.current_window();
        let window = &self.windows[current];
        let is_wanted = self.nav.init_request || self.nav.init_result.id.is_some();
        if !window.appearing
            || self.windows.focused != Some(window.nav.root)
            || !is_wanted
            || self.nav.layer != window.layout.nav_layer
        {
            return;
        }
        self.nav.init_request = false;
        self.nav.init_kind = kind;
        self.nav.init_result = self.nav_last_item();
        self.nav.update_any_request();
        let rect = self.items.last.rect;
        if !self.windows[current].clip_rect.contains_rect(rect) {
            self.scroll_to_rect(rect);
        }
    }

    /// Whether the keyboard is used to move around, so that the focused item is marked.
    pub fn is_nav_cursor_visible(&self) -> bool {
        self.nav.cursor_visible
    }

    /// Shows or hides the mark around the focused item.
    pub fn set_nav_cursor_visible(&mut self, visible: bool) {
        self.nav.cursor_visible = visible && self.nav_is_active();
    }

    /// Notes that the mouse is in use again.
    pub(crate) fn nav_note_mouse(&mut self) {
        let used_keys = NAV_KEYS.iter().any(|&key| self.input.is_key_pressed(key));
        if self.input.mouse_delta() != Vec2::ZERO && !used_keys {
            self.nav.overrides_mouse = false;
        }
    }
}
