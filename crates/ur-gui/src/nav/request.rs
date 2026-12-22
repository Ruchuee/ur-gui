//! Keys become requests, and items answer them.

use super::{ActivateFlags, InitKind, JustMoved, MoveFlags, Nav, NavCursor, NavItem, NavLayer};
use crate::Ui;
use crate::debug::{log, shown_id};
use crate::id::Id;
use crate::input::{Key, Modifiers};
use crate::item::ItemFlags;
use crate::math::{Dir, Rect, Vec2};
use crate::window::{ScrollAlign, WindowFlags, WindowIdx};

/// Which part of an item has to be in sight for Page Up and Page Down to go there first.
const VISIBLE_PART: f32 = 0.70;

fn is_vertical(dir: Dir) -> bool {
    matches!(dir, Dir::Up | Dir::Down)
}

/// Whether `rect` was set to say where it goes on, which has no size.
fn center(rect: Rect, axis: usize) -> f32 {
    let center = rect.center();
    if axis == 0 { center.x } else { center.y }
}

impl Ui {
    /// The last item as a target of the focus.
    pub(super) fn nav_last_item(&self) -> NavItem {
        let last = &self.items.last;
        let current = self.current_window();
        NavItem {
            window: Some(current),
            id: last.id,
            scope: Some(self.focus_scope()),
            rect: self.nav_relative(current, last.nav_rect),
            inputable: last.inputable,
            selection: last.selection,
            ..NavItem::default()
        }
    }

    /// Looks at an item because it has the focus or because there is a request.
    ///
    /// Ported from `NavProcessItem`.
    #[cold]
    pub(crate) fn nav_process_item(&mut self) {
        let current = self.current_window();
        let window = &self.windows[current];
        let (last, layer) = (self.items.last, window.layout.nav_layer);
        let Some(id) = last.id else {
            return;
        };
        let mut rect = last.nav_rect;
        if window.layout.nav_clips_x {
            let clip = window.clip_rect;
            rect.min.x = rect.min.x.max(clip.min.x).min(clip.max.x);
            rect.max.x = rect.max.x.max(clip.min.x).min(clip.max.x);
        }
        let inner = window.inner_rect;
        let is_disabled = last.flags.contains(ItemFlags::DISABLED);

        if self.nav.init_request && self.nav.layer == layer && !is_disabled {
            // The buttons in a title bar only if there is nothing else.
            let is_candidate = !last.flags.contains(ItemFlags::NO_NAV_DEFAULT_FOCUS);
            if is_candidate || self.nav.init_result.id.is_none() {
                self.nav.init_result = self.nav_last_item();
            }
            if is_candidate {
                self.nav.init_request = false;
                self.nav.update_any_request();
            }
        }

        let takes_nav = !window.flags.contains(WindowFlags::NO_NAV_INPUTS);
        let from_application = self.nav.move_flags.contains(MoveFlags::FROM_APPLICATION);
        if self.nav.move_scoring && !is_disabled && (from_application || takes_nav) {
            if self.nav.move_flags.contains(MoveFlags::TABBING) {
                self.nav_process_item_for_tabbing(id, layer);
            } else if self.items.focused != Some(id)
                || self.nav.move_flags.contains(MoveFlags::ALLOW_CURRENT)
            {
                let is_local = self.windows.focused == Some(current);
                let mut best = if is_local {
                    self.nav.result_local
                } else {
                    self.nav.result_other
                };
                if self.nav_score_item(&mut best, rect) {
                    best = self.nav_scored(best);
                }
                if is_local {
                    self.nav.result_local = best;
                } else {
                    self.nav.result_other = best;
                }

                let checks_visible = self.nav.move_flags.contains(MoveFlags::ALSO_SCORE_VISIBLE)
                    && inner.overlaps(rect);
                if checks_visible {
                    let visible = rect.max.y.min(inner.max.y) - rect.min.y.max(inner.min.y);
                    let mut best = self.nav.result_visible;
                    if visible >= rect.height() * VISIBLE_PART
                        && self.nav_score_item(&mut best, rect)
                    {
                        best = self.nav_scored(best);
                    }
                    self.nav.result_visible = best;
                }
            }
        }

        if self.items.focused == Some(id) {
            if self.windows.focused != Some(current) {
                self.set_nav_window(Some(current));
            }
            self.nav.layer = layer;
            let scope = self.focus_scope();
            self.set_nav_scope(Some(scope));
            self.nav.is_alive = true;
            if last.selection.is_some() {
                self.nav.last_selection = last.selection;
            }
            let rect = self.nav_relative(current, rect);
            self.windows[current].nav.rects[layer as usize] = rect;
        }
    }

    /// The last item, with the distances from `score`.
    fn nav_scored(&self, score: NavItem) -> NavItem {
        NavItem {
            dist_box: score.dist_box,
            dist_center: score.dist_center,
            dist_axial: score.dist_axial,
            ..self.nav_last_item()
        }
    }

    /// Tab goes by the order in which items are submitted, not by where they are.
    ///
    /// - Forward: takes the item after the focused one, or the first if that was the last.
    /// - Backward: remembers each item until the focused one comes. If that was the first, the
    ///   last item in the window remains.
    ///
    /// Ported from `NavProcessItemForTabbingRequest`.
    fn nav_process_item_for_tabbing(&mut self, id: Id, layer: NavLayer) {
        let last = &self.items.last;
        let from_application = self.nav.move_flags.contains(MoveFlags::FROM_APPLICATION);
        let can_stop = if from_application {
            true
        } else {
            if self.nav.layer != layer || self.nav.scope != Some(self.focus_scope()) {
                return;
            }
            !last.flags.contains(ItemFlags::NO_TAB_STOP)
                && (self.config.keyboard_navigation || last.inputable)
        };
        let is_focused = self.items.focused == Some(id);
        match self.nav.tabbing_dir {
            1 => {
                if can_stop && self.nav.tabbing_first.id.is_none() {
                    self.nav.tabbing_first = self.nav_last_item();
                }
                if can_stop && self.nav.tabbing_counter > 0 {
                    self.nav.tabbing_counter -= 1;
                    if self.nav.tabbing_counter == 0 {
                        self.nav_resolve_with_last_item();
                        return;
                    }
                }
                if is_focused && !from_application {
                    self.nav.tabbing_counter = 1;
                }
            }
            -1 => {
                if is_focused {
                    if self.nav.result_local.id.is_some() {
                        self.nav.move_scoring = false;
                        self.nav.update_any_request();
                    }
                } else if can_stop {
                    self.nav.result_local = self.nav_last_item();
                }
            }
            _ => {
                if can_stop && is_focused {
                    self.nav_resolve_with_last_item();
                } else if can_stop && self.nav.tabbing_first.id.is_none() {
                    self.nav.tabbing_first = self.nav_last_item();
                }
            }
        }
    }

    /// Ported from `NavMoveRequestSubmit`.
    pub(super) fn nav_submit_move(&mut self, clip_dir: Option<Dir>, flags: MoveFlags) {
        let nav = &mut self.nav;
        nav.move_submitted = true;
        nav.move_scoring = true;
        nav.clip_dir = clip_dir;
        nav.move_flags = flags;
        if flags.contains(MoveFlags::TABBING) {
            nav.move_flags |= MoveFlags::ALLOW_CURRENT;
            nav.move_dir = None;
        }
        nav.move_forward = false;
        nav.move_modifiers = if flags.contains(MoveFlags::FROM_APPLICATION) {
            Modifiers::empty()
        } else {
            self.input.modifiers()
        };
        nav.result_local = NavItem::default();
        nav.result_visible = NavItem::default();
        nav.result_other = NavItem::default();
        nav.tabbing_counter = 0;
        nav.tabbing_first = NavItem::default();
        nav.update_any_request();
    }

    /// Ported from `NavMoveRequestResolveWithLastItem`.
    pub(crate) fn nav_resolve_with_last_item(&mut self) {
        self.nav.move_scoring = false;
        self.nav.result_local = self.nav_last_item();
        self.nav.update_any_request();
    }

    /// Answers the request with an item that was submitted earlier.
    pub(crate) fn nav_resolve_with(&mut self, id: Id, rect: Rect) {
        self.nav.move_scoring = false;
        let current = self.current_window();
        self.nav.result_local = NavItem {
            window: Some(current),
            id: Some(id),
            scope: Some(self.focus_scope()),
            rect: self.nav_relative(current, rect),
            ..NavItem::default()
        };
        self.clear_preferred_pos();
        self.nav.update_any_request();
    }

    /// Lets the arrow keys go on from the other side of a window if there is nothing left. Has to
    /// be called in it, after its items.
    ///
    /// Ported from `NavMoveRequestTryWrapping`.
    pub(crate) fn nav_wrap(&mut self, flags: MoveFlags) {
        let current = self.current_window();
        if self.windows.focused == Some(current)
            && self.nav.move_scoring
            && self.nav.layer == self.windows[current].layout.nav_layer
        {
            self.nav.move_flags -= MoveFlags::ANY_WRAP;
            self.nav.move_flags |= flags;
        }
    }

    /// Ported from `NavEndFrame` and `NavUpdateCreateWrappingRequest`.
    pub(crate) fn nav_end_frame(&mut self) {
        let flags = self.nav.move_flags;
        let (Some(idx), Some(dir)) = (self.windows.focused, self.nav.move_dir) else {
            return;
        };
        if !self.nav.is_unanswered()
            || !flags.intersects(MoveFlags::ANY_WRAP)
            || flags.contains(MoveFlags::FORWARDED)
        {
            return;
        }
        let layer = self.nav.layer;
        let window = &mut self.windows[idx];
        let mut rect = window.nav.rects[layer as usize];
        let (size, padding) = (window.content_size + window.padding, window.padding);
        let size = if layer == NavLayer::Menu {
            window.size
        } else {
            size
        };
        let mut clip_dir = dir;
        let wraps = flags.contains(MoveFlags::WRAP_X);
        let height = rect.height();
        match dir {
            Dir::Left | Dir::Right if flags.intersects(MoveFlags::LOOP_X | MoveFlags::WRAP_X) => {
                let is_left = dir == Dir::Left;
                let x = if is_left { size.x } else { -padding.x };
                (rect.min.x, rect.max.x) = (x, x);
                if wraps {
                    let shift = if is_left { -height } else { height };
                    rect = rect.translate([0.0, shift]);
                    clip_dir = if is_left { Dir::Up } else { Dir::Down };
                }
            }
            Dir::Up | Dir::Down if flags.contains(MoveFlags::LOOP_Y) => {
                let y = if dir == Dir::Up { size.y } else { -padding.y };
                (rect.min.y, rect.max.y) = (y, y);
            }
            _ => return,
        }
        window.nav.rects[layer as usize] = rect;
        self.clear_preferred_pos();
        self.nav_forward_move(dir, clip_dir, flags);
    }

    /// Asks again in the next frame.
    ///
    /// Ported from `NavMoveRequestForward`.
    pub(crate) fn nav_forward_move(&mut self, dir: Dir, clip_dir: Dir, flags: MoveFlags) {
        let nav = &mut self.nav;
        nav.cancel_move();
        nav.move_forward = true;
        nav.move_dir = Some(dir);
        nav.clip_dir = Some(clip_dir);
        nav.move_flags = flags | MoveFlags::FORWARDED;
    }

    /// The arrow keys.
    ///
    /// Ported from `NavUpdateCreateMoveRequest`.
    pub(super) fn nav_create_move_request(&mut self) {
        let focused = self.windows.focused;
        if !(self.nav.move_forward && focused.is_some()) {
            self.nav.move_dir = None;
            self.nav.move_flags = MoveFlags::empty();
            if self.nav_is_active() && self.nav.windowing.target.is_none() {
                for (dir, key) in [
                    (Dir::Left, Key::LeftArrow),
                    (Dir::Right, Key::RightArrow),
                    (Dir::Up, Key::UpArrow),
                    (Dir::Down, Key::DownArrow),
                ] {
                    if !self.items.active_uses_dir(dir) && self.nav_key_pressed(key, true) {
                        self.nav.move_dir = Some(dir);
                    }
                }
            }
            // Nobody knows yet where the focus is, so the first key shows that. Upstream goes to
            // the item after it.
            if self.nav.move_dir.is_some() && self.nav.is_unseen && !self.nav.cursor_visible {
                self.nav.move_dir = None;
                self.nav_show_cursor();
            }
            self.nav.clip_dir = self.nav.move_dir;
            self.nav.no_clip_rect = None;
        }

        let mut page_offset = 0.0;
        if let Some(focused) = focused
            && self.nav.move_dir.is_none()
            && self.nav_is_active()
        {
            page_offset = self.nav_page_keys(focused);
        }

        self.nav.move_forward = false;
        if self.nav.move_dir.is_some() {
            self.nav_submit_move(self.nav.clip_dir, self.nav.move_flags);
        }
        // Without a place to start from, the first item it is.
        if self.nav.move_submitted && self.items.focused.is_none() {
            self.nav.init_request = true;
            self.nav.init_from_move = true;
            self.nav.init_result = NavItem::default();
            self.nav_show_cursor();
        }

        let Some(focused) = focused else {
            return;
        };
        let layer = self.nav.layer as usize;
        let window = &self.windows[focused];
        let (inner, root) = (window.inner_rect, window.nav.root);
        let mut rect = self.nav_absolute(focused, window.nav.rects[layer]);
        if self.nav.move_flags.contains(MoveFlags::PAGE) {
            if inner.contains_rect(rect) {
                self.nav.move_flags |= MoveFlags::ALSO_SCORE_VISIBLE;
            }
            let moved = rect.translate([0.0, page_offset]);
            self.nav.no_clip_rect = Some(rect.union(moved));
            rect = moved;
        }
        if self.nav.move_submitted
            && let Some(dir) = self.nav.move_dir
        {
            // Stay in the same column when moving down through items of different widths. Each
            // move in one direction sets it for the other, until the mouse is used.
            let origin = self.windows[focused].layout.cursor_start;
            let preferred = &mut self.windows[root].nav.preferred[layer];
            if !self.nav.move_flags.contains(MoveFlags::FORWARDED) {
                preferred[0].get_or_insert((rect.min.x + 1.0).min(rect.max.x) - origin.x);
                preferred[1].get_or_insert(rect.center().y - origin.y);
            }
            if is_vertical(dir)
                && let Some(x) = preferred[0]
            {
                (rect.min.x, rect.max.x) = (x + origin.x, x + origin.x);
            } else if !is_vertical(dir)
                && let Some(y) = preferred[1]
            {
                (rect.min.y, rect.max.y) = (y + origin.y, y + origin.y);
            }
        }
        self.nav.scoring_rect = rect;
    }

    /// Page Up, Page Down, Home and End. Returns how far to look for an item from where the
    /// focus is.
    ///
    /// Ported from `NavUpdatePageUpPageDown`.
    fn nav_page_keys(&mut self, idx: WindowIdx) -> f32 {
        if self.nav.windowing.target.is_some() {
            return 0.0;
        }
        let pressed = [Key::PageUp, Key::PageDown, Key::Home, Key::End]
            .into_iter()
            .find(|&key| self.nav_key_pressed(key, true));
        let Some(key) = pressed else {
            return 0.0;
        };
        if self.nav.layer != NavLayer::Main {
            self.nav_restore_layer(NavLayer::Main);
        }
        let idx = self.windows.focused.unwrap_or(idx);
        let window = &mut self.windows[idx];
        let page = window.inner_rect.height();
        if window.nav.layers & 1 == 0 {
            if window.nav.can_scroll_y {
                let target = match key {
                    Key::PageUp => window.scroll.y - page,
                    Key::PageDown => window.scroll.y + page,
                    Key::Home => 0.0,
                    _ => window.scroll_max.y,
                };
                window.set_scroll(1, target);
            }
            return 0.0;
        }
        let bottom = window.content_size.y;
        let rect = &mut window.nav.rects[0];
        let offset = (page - window.line_height + rect.height()).max(0.0);
        // The place to look from is moved further than the page, so that the last item is always
        // on the way back.
        let (dir, clip_dir, offset) = match key {
            Key::PageUp => (Dir::Down, Dir::Up, -offset),
            Key::PageDown => (Dir::Up, Dir::Down, offset),
            Key::Home => {
                (rect.min.y, rect.max.y) = (0.0, 0.0);
                (Dir::Down, Dir::Up, 0.0)
            }
            _ => {
                (rect.min.y, rect.max.y) = (bottom, bottom);
                (Dir::Up, Dir::Down, 0.0)
            }
        };
        self.nav.move_dir = Some(dir);
        self.nav.clip_dir = Some(clip_dir);
        self.nav.move_flags = MoveFlags::ALLOW_CURRENT
            | if matches!(key, Key::PageUp | Key::PageDown) {
                MoveFlags::PAGE
            } else {
                MoveFlags::SCROLL_TO_EDGE
            };
        offset
    }

    /// Ported from `NavUpdateCreateTabbingRequest`.
    pub(super) fn nav_create_tabbing_request(&mut self) {
        let Some(idx) = self.windows.focused else {
            return;
        };
        let modifiers = self.input.modifiers();
        if self.nav.windowing.target.is_some()
            || self.windows[idx].flags.contains(WindowFlags::NO_NAV_INPUTS)
            || !self.nav_key_pressed(Key::Tab, true)
            || modifiers.intersects(Modifiers::CTRL | Modifiers::ALT | Modifiers::SUPER)
        {
            return;
        }
        // Without a mark, the first press only shows where the focus is.
        let shows_first = self.items.active.is_none()
            && !(self.config.keyboard_navigation && self.nav.cursor_visible);
        let dir = if modifiers.contains(Modifiers::SHIFT) {
            -1
        } else if shows_first {
            0
        } else {
            1
        };
        let clip_dir = if dir < 0 { Dir::Up } else { Dir::Down };
        self.nav_submit_move(Some(clip_dir), MoveFlags::TABBING | MoveFlags::ACTIVATE);
        self.nav.tabbing_dir = dir;
        self.nav.tabbing_counter = -1;
    }

    /// Ported from `NavInitRequestApplyResult`.
    pub(super) fn nav_apply_init_result(&mut self) {
        if self.windows.focused.is_none() {
            return;
        }
        let result = self.nav.init_result;
        if let Some(id) = result.id
            && self.items.focused != Some(id)
        {
            self.nav.just_moved = Some(JustMoved {
                id,
                from_scope: self.nav.scope,
                to_scope: result.scope,
                modifiers: Modifiers::empty(),
                is_tabbing: false,
                is_init: true,
                has_selection: result.selection.is_some(),
            });
        }
        log!(
            self,
            NAVIGATION,
            "Starts at {} in {:?}",
            shown_id(result.id),
            result.window.map(|idx| self.windows[idx].name.as_str())
        );
        self.set_nav_id(result.id, self.nav.layer, result.scope, result.rect);
        self.nav.is_alive = true;
        if result.selection.is_some() {
            self.nav.last_selection = result.selection;
        }
        if self.nav.init_from_move {
            self.nav_show_cursor();
        } else if self.nav.init_kind == InitKind::Default
            && self.config.nav_cursor != NavCursor::Manual
        {
            self.nav.cursor_visible = self.nav_is_active();
        } else {
            self.nav.is_unseen = self.nav.init_kind == InitKind::First && !self.nav.cursor_visible;
        }
    }

    fn nav_move_result(nav: &Nav) -> Option<NavItem> {
        let mut result = if nav.result_local.id.is_some() {
            nav.result_local
        } else if nav.result_other.id.is_some() {
            nav.result_other
        } else if nav.move_flags.contains(MoveFlags::TABBING)
            && (nav.tabbing_counter == 1 || nav.tabbing_dir == 0)
            && nav.tabbing_first.id.is_some()
        {
            nav.tabbing_first
        } else {
            return None;
        };
        // First to the edge of what can be seen, and only from there to the next page.
        if nav.move_flags.contains(MoveFlags::ALSO_SCORE_VISIBLE)
            && nav.result_visible.id.is_some()
            && nav.scoring_from != nav.result_visible.id
        {
            return Some(nav.result_visible);
        }
        let other = &nav.result_other;
        if other.id.is_some()
            && (other.dist_box, other.dist_center) < (result.dist_box, result.dist_center)
        {
            result = *other;
        }
        Some(result)
    }

    /// Ported from `NavMoveRequestApplyResult`.
    pub(super) fn nav_apply_move_result(&mut self) {
        let flags = self.nav.move_flags;
        let axis = usize::from(self.nav.move_dir.is_some_and(is_vertical));
        self.nav.scoring_from = self.items.focused;
        let (Some(result), Some(_)) = (Self::nav_move_result(&self.nav), self.windows.focused)
        else {
            // There is nothing in that direction. At least show where we are.
            if self.items.focused.is_some()
                && !flags.intersects(MoveFlags::TABBING | MoveFlags::KEEP_CURSOR)
            {
                self.nav_show_cursor();
            }
            if let Some(focused) = self.windows.focused {
                let root = self.windows[focused].nav.root;
                self.windows[root].nav.preferred[self.nav.layer as usize][axis] = None;
            }
            return;
        };
        let (Some(window), Some(id)) = (result.window, result.id) else {
            return;
        };

        if self.nav.layer == NavLayer::Main {
            let rect = self.nav_absolute(window, result.rect);
            let align = if self.windows[window].appearing && flags.contains(MoveFlags::TABBING) {
                ScrollAlign::Center
            } else {
                ScrollAlign::Edge
            };
            self.scroll_window_to_rect(window, rect, align);
            if flags.contains(MoveFlags::SCROLL_TO_EDGE) {
                let state = &mut self.windows[window];
                let target = if self.nav.move_dir == Some(Dir::Up) {
                    state.scroll_max.y
                } else {
                    0.0
                };
                state.set_scroll(1, target);
            }
        }

        log!(
            self,
            NAVIGATION,
            "Moved {:?} from {} to {} in {:?}",
            self.nav.move_dir,
            shown_id(self.items.focused),
            shown_id(Some(id)),
            self.windows[window].name
        );
        if self.windows.focused != Some(window) {
            self.windows.focused = Some(window);
            self.nav.last_selection = None;
        }
        if self.items.active.is_some() && self.items.active != Some(id) {
            self.clear_active_id();
        }
        // Page Up and Page Down always count as a move, as on Windows.
        if (self.items.focused != Some(id) || flags.contains(MoveFlags::PAGE))
            && !flags.contains(MoveFlags::NO_SELECT)
        {
            self.nav.just_moved = Some(JustMoved {
                id,
                from_scope: self.nav.scope,
                to_scope: result.scope,
                modifiers: self.nav.move_modifiers,
                is_tabbing: flags.contains(MoveFlags::TABBING),
                is_init: false,
                has_selection: result.selection.is_some(),
            });
        }

        let layer = self.nav.layer;
        let root = self.windows[window].nav.root;
        let mut preferred = self.windows[root].nav.preferred[layer as usize];
        self.set_nav_id(Some(id), layer, result.scope, result.rect);
        if result.selection.is_some() {
            self.nav.last_selection = result.selection;
        }
        if !flags.contains(MoveFlags::TABBING) {
            preferred[axis] = Some(center(result.rect, axis));
            self.windows[root].nav.preferred[layer as usize] = preferred;
        }

        // Tab starts typing into a text input, and only goes to everything else.
        let activates = flags.contains(MoveFlags::ACTIVATE)
            && (!flags.contains(MoveFlags::TABBING) || result.inputable);
        if activates {
            let mut activate = ActivateFlags::PREFER_INPUT
                | ActivateFlags::KEEP_STATE
                | ActivateFlags::FROM_TABBING;
            if flags.contains(MoveFlags::FROM_APPLICATION) {
                activate |= ActivateFlags::FROM_APPLICATION;
            }
            self.nav.next_activate = Some((id, activate));
        }
        if !flags.contains(MoveFlags::KEEP_CURSOR) {
            self.nav_show_cursor();
        }
    }

    /// Whether an item that cannot be seen still has to be submitted, because the focus may move
    /// there.
    pub(crate) fn nav_clip_dir(&self) -> Option<Dir> {
        self.nav.clip_dir
    }

    /// Where the search for the next item starts, in the coordinates of the viewport.
    pub(crate) fn nav_scoring_rect(&self) -> Rect {
        self.nav.scoring_rect
    }

    /// Scrolls so that the focused item can be seen.
    pub(crate) fn nav_rect_of_focused(&self) -> Option<(WindowIdx, Rect)> {
        let focused = self.windows.focused?;
        self.items.focused?;
        let rect = self.windows[focused].nav.rects[self.nav.layer as usize];
        (rect.size() != Vec2::ZERO).then(|| (focused, self.nav_absolute(focused, rect)))
    }
}
