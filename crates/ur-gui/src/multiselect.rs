//! Selecting several items of a list, with the mouse and the keyboard, and finding items by
//! typing.
//!
//! Ported from `imgui_widgets.cpp`, "Typing-Select support", "Box-Select support" and
//! "Multi-Select support". Upstream returns requests that the application applies to whatever it
//! stores the selection in. Here that is the trait [`SelectionStorage`], and [`Ui::multi_select`]
//! applies them by itself.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::RangeInclusive;

use crate::Ui;
use crate::debug::{Entry, log, shown_id, shown_rect};
use crate::id::{Id, Storage};
use crate::input::{Key, Modifiers, MouseButton, Route};
use crate::item::{HoveredFlags, ItemStatus};
use crate::math::{Rect, Vec2, vec2};
use crate::nav::{ActivateFlags, MoveFlags, NavLayer};
use crate::style::Col;
use crate::widgets::ButtonFlags;
use crate::window::WindowIdx;

bitflags::bitflags! {
    /// How a [`MultiSelect`] behaves.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct MultiSelectFlags: u32 {
        /// Only one item can be selected.
        const SINGLE_SELECT = 1 << 0;
        /// Ctrl+A does not select everything.
        const NO_SELECT_ALL = 1 << 1;
        /// Shift does not select everything in between.
        const NO_RANGE_SELECT = 1 << 2;
        /// Moving with the arrow keys does not select. For lists of checkboxes.
        const NO_AUTO_SELECT = 1 << 3;
        /// Selecting an item leaves the others selected. For lists of checkboxes.
        const NO_AUTO_CLEAR = 1 << 4;
        /// Clicking an item that is selected leaves the others selected.
        const NO_AUTO_CLEAR_ON_RESELECT = 1 << 5;
        /// Dragging the mouse over items selects them. This one is for items below each other that
        /// all have the same width.
        const BOX_SELECT_1D = 1 << 6;
        /// The same for items in a grid or of different widths, which is slower.
        const BOX_SELECT_2D = 1 << 7;
        /// Do not scroll when a box is dragged beyond the edge.
        const BOX_SELECT_NO_SCROLL = 1 << 8;
        /// Escape clears the selection.
        const CLEAR_ON_ESCAPE = 1 << 9;
        /// Clicking an empty place clears the selection.
        const CLEAR_ON_CLICK_VOID = 1 << 10;
        /// Only the area of the items is concerned, and not all of the window. For several lists
        /// in one window.
        const SCOPE_RECT = 1 << 11;
        /// Select when the mouse button is pressed, also on items that are selected already. The
        /// default waits for the release then, so that several items can be dragged.
        const SELECT_ON_CLICK_ALWAYS = 1 << 12;
        /// Select when the mouse button is released, so that an item can be dragged without
        /// selecting it.
        const SELECT_ON_CLICK_RELEASE = 1 << 13;
        /// The arrow keys go from the end of a line to the start of the next.
        const NAV_WRAP_X = 1 << 14;
        /// The right mouse button does not select what it clicks.
        const NO_SELECT_ON_RIGHT_CLICK = 1 << 15;
        /// Clicking an item toggles it. For lists of checkboxes.
        const TOGGLE = 1 << 16;

        const BOX_SELECT = Self::BOX_SELECT_1D.bits() | Self::BOX_SELECT_2D.bits();
    }
}

/// Where a selection is stored: which of a number of items, known by their index, are selected.
///
/// It is implemented by [`Selection`], for sets of indices, and for a slice with a `bool` for each
/// item. Implement it for selections that go by something else, such as the ID of a record.
pub trait SelectionStorage {
    /// Whether an item is selected.
    fn contains(&self, index: usize) -> bool;

    /// How many items are selected.
    fn count(&self) -> usize;

    /// Selects or clears all of `count` items.
    fn set_all(&mut self, count: usize, selected: bool);

    /// Selects or clears some of them.
    fn set_range(&mut self, range: RangeInclusive<usize>, selected: bool);
}

/// The selected items of a list, by their index. It also knows in which order they were selected.
///
/// Indices change when items are added, removed or sorted; call
/// [`map_indices`](Self::map_indices) then.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// With a number that grows for each item that is selected.
    items: BTreeMap<usize, u64>,
    next: u64,
}

impl Selection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains(&self, index: usize) -> bool {
        self.items.contains_key(&index)
    }

    /// How many items are selected.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn set(&mut self, index: usize, selected: bool) {
        if selected {
            let next = self.next;
            self.items.entry(index).or_insert(next);
            self.next += 1;
        } else {
            self.items.remove(&index);
        }
    }

    /// The selected items from the first to the last.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.items.keys().copied()
    }

    /// The selected items in the order in which they were selected.
    pub fn in_order(&self) -> Vec<usize> {
        let mut items: Vec<_> = self
            .items
            .iter()
            .map(|(index, order)| (*order, *index))
            .collect();
        items.sort_unstable();
        items.into_iter().map(|(_, index)| index).collect()
    }

    /// Gives the selected items other indices, or drops them, after the list has been changed.
    ///
    /// ```
    /// # use ur_gui::Selection;
    /// let mut selection = Selection::new();
    /// selection.set(2, true);
    /// selection.set(5, true);
    /// // Item 2 has been removed from the list.
    /// selection.map_indices(|i| match i {
    ///     2 => None,
    ///     i if i > 2 => Some(i - 1),
    ///     i => Some(i),
    /// });
    /// assert!(selection.iter().eq([4]));
    /// ```
    pub fn map_indices(&mut self, mut map: impl FnMut(usize) -> Option<usize>) {
        let items = std::mem::take(&mut self.items);
        self.items = items
            .into_iter()
            .filter_map(|(index, order)| Some((map(index)?, order)))
            .collect();
    }
}

impl SelectionStorage for Selection {
    fn contains(&self, index: usize) -> bool {
        self.contains(index)
    }

    fn count(&self) -> usize {
        self.len()
    }

    fn set_all(&mut self, count: usize, selected: bool) {
        self.clear();
        if selected {
            self.set_range(0..=count.saturating_sub(1), count > 0);
        }
    }

    fn set_range(&mut self, range: RangeInclusive<usize>, selected: bool) {
        range.for_each(|index| self.set(index, selected));
    }
}

macro_rules! selection_in_sets {
    ($($set:ident)*) => {$(
        impl SelectionStorage for $set<usize> {
            fn contains(&self, index: usize) -> bool {
                $set::contains(self, &index)
            }

            fn count(&self) -> usize {
                self.len()
            }

            fn set_all(&mut self, count: usize, selected: bool) {
                self.clear();
                if selected {
                    self.extend(0..count);
                }
            }

            fn set_range(&mut self, range: RangeInclusive<usize>, selected: bool) {
                for index in range {
                    if selected {
                        self.insert(index);
                    } else {
                        self.remove(&index);
                    }
                }
            }
        }
    )*};
}

selection_in_sets!(BTreeSet HashSet);

impl SelectionStorage for [bool] {
    fn contains(&self, index: usize) -> bool {
        self.get(index).copied().unwrap_or(false)
    }

    fn count(&self) -> usize {
        self.iter().filter(|selected| **selected).count()
    }

    fn set_all(&mut self, count: usize, selected: bool) {
        let count = count.min(self.len());
        self[..count].fill(selected);
    }

    fn set_range(&mut self, range: RangeInclusive<usize>, selected: bool) {
        let end = range.end().saturating_add(1).min(self.len());
        let start = (*range.start()).min(end);
        self[start..end].fill(selected);
    }
}

impl SelectionStorage for Vec<bool> {
    fn contains(&self, index: usize) -> bool {
        SelectionStorage::contains(self.as_slice(), index)
    }

    fn count(&self) -> usize {
        SelectionStorage::count(self.as_slice())
    }

    fn set_all(&mut self, count: usize, selected: bool) {
        self.as_mut_slice().set_all(count, selected);
    }

    fn set_range(&mut self, range: RangeInclusive<usize>, selected: bool) {
        self.as_mut_slice().set_range(range, selected);
    }
}

/// A change of the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    All(bool),
    Range {
        first: usize,
        last: usize,
        selected: bool,
    },
}

/// What is remembered of a list.
#[derive(Clone, Copy, Debug, Default)]
struct ListState {
    /// Where a selection with Shift starts, and whether that item was selected.
    range_start: Option<usize>,
    range_selected: Option<bool>,
    /// The item with the focus.
    focused: Option<usize>,
    last_frame: u64,
}

/// A list that is being shown.
#[derive(Clone, Debug)]
struct Current {
    id: Id,
    flags: MultiSelectFlags,
    count: usize,
    /// How many items were selected at first.
    selected_count: usize,
    has_focus: bool,
    /// As they were when the key was pressed that has moved the focus.
    modifiers: Modifiers,
    /// The upper left corner of the items.
    start: Vec2,
    box_id: Option<Id>,
    /// Shift and an arrow key: everything between the start of the range and the focus.
    sets_range: bool,
    passed_start: bool,
    passed_end: bool,
    passed_focused: bool,
    /// Everything is selected, or nothing, before any item has done something else.
    sets_all: Option<bool>,
    requests: Vec<Request>,
}

/// A box that is dragged over items.
#[derive(Clone, Copy, Debug)]
struct BoxSelect {
    id: Id,
    window: WindowIdx,
    /// The mouse has been moved far enough.
    is_active: bool,
    started_on_item: bool,
    /// The first item in the box gets the focus.
    sets_focus: bool,
    modifiers: Modifiers,
    /// Relative to the content.
    start: Vec2,
    end: Vec2,
    previous: Rect,
    current: Rect,
    /// Items in here have to be submitted although they cannot be seen.
    unclipped: Option<Rect>,
    /// Scrolling by less than a pixel adds up.
    scrolled: Vec2,
}

#[derive(Debug, Default)]
pub(crate) struct MultiSelectState {
    lists: Storage<ListState>,
    current: Option<Current>,
    drag: Option<BoxSelect>,
    typed: TypedText,
    /// Empty ones, for the next list.
    request_buffer: Vec<Request>,
}

impl MultiSelectState {
    /// For the debug window.
    ///
    /// Ported from `DebugNodeMultiSelectState` and `DebugNodeTypingSelectState`.
    pub fn describe(&self) -> Entry {
        let mut entry = Entry::new("Selecting several items");
        for (id, list) in self.lists.iter() {
            entry.line(format!(
                "List {}: focus on {:?}, range from {:?}, which was selected: {:?}",
                shown_id(Some(id)),
                list.focused,
                list.range_start,
                list.range_selected
            ));
        }
        if let Some(drag) = &self.drag {
            entry.line(format!(
                "Box in {}: {}, {}",
                shown_id(Some(drag.id)),
                shown_rect(drag.current),
                if drag.is_active {
                    "being drawn"
                } else {
                    "not started"
                }
            ));
        }
        entry.line(format!("Typed to find an item: {:?}", self.typed.text));
        entry
    }

    pub fn begin_frame(&mut self, frame: u64) {
        self.lists.retain(|_, list| list.last_frame + 1 >= frame);
        self.current = None;
    }

    /// Whether an item has to react although it is out of sight, because the box was over it.
    pub fn box_covers(&self, rect: Rect) -> bool {
        self.unclipped_rect()
            .is_some_and(|unclipped| unclipped.overlaps(rect))
    }

    pub fn is_box_active_in(&self, window: WindowIdx) -> bool {
        self.drag
            .is_some_and(|drag| drag.is_active && drag.window == window)
    }

    pub fn unclipped_rect(&self) -> Option<Rect> {
        self.drag
            .filter(|drag| drag.is_active)
            .and_then(|drag| drag.unclipped)
    }
}

/// A list of which several items can be selected. See [`Ui::multi_select`].
#[must_use = "it does nothing until `show` is called"]
#[derive(Debug)]
pub struct MultiSelect<'u> {
    ui: &'u mut Ui,
    count: usize,
    flags: MultiSelectFlags,
}

impl MultiSelect<'_> {
    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: MultiSelectFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Lets the user select items by dragging a box over them.
    pub fn box_select(self) -> Self {
        self.flags(MultiSelectFlags::BOX_SELECT_1D)
    }

    /// Calls `content` to show the items, and changes the selection as the user wants it.
    pub fn show<S: SelectionStorage + ?Sized, R>(
        self,
        selection: &mut S,
        content: impl FnOnce(&mut Ui, &S) -> R,
    ) -> R {
        let Self { ui, count, flags } = self;
        let outer = ui.multi_select.current.take();
        let id = ui.id_scope().child("##MultiSelect");
        let selected_count = selection.count();
        ui.begin_multi_select(id, count, selected_count, flags);
        ui.apply_requests(selection, count);

        let result = ui.with_focus_scope(id, |ui| content(ui, selection));

        ui.end_multi_select();
        ui.apply_requests(selection, count);
        if let Some(current) = ui.multi_select.current.take() {
            ui.multi_select.request_buffer = current.requests;
        }
        ui.multi_select.current = outer;
        result
    }
}

impl Ui {
    /// Lets the user select several items of a list: with Ctrl and Shift, with the arrow keys, and
    /// with Ctrl+A. `count` is how many items there are. Each of them needs its index.
    ///
    /// ```
    /// # use ur_gui::{Selectable, Selection, Ui};
    /// # fn example(ui: &mut Ui, files: &[String], selection: &mut Selection) {
    /// ui.child("files").show(|ui| {
    ///     ui.multi_select(files.len()).box_select().show(selection, |ui, selection| {
    ///         for (i, file) in files.iter().enumerate() {
    ///             Selectable::new(file)
    ///                 .selected(selection.contains(i))
    ///                 .selection_index(i)
    ///                 .show(ui);
    ///         }
    ///     });
    /// });
    /// # }
    /// ```
    ///
    /// With a [`clipper`](Self::clipper), include the item that
    /// [`selection_anchor`](Self::selection_anchor) returns.
    pub fn multi_select(&mut self, count: usize) -> MultiSelect<'_> {
        MultiSelect {
            ui: self,
            count,
            flags: MultiSelectFlags::empty(),
        }
    }

    /// Where a selection with Shift starts in the list that is being shown. That item has to be
    /// submitted even if it is out of sight.
    pub fn selection_anchor(&self) -> Option<usize> {
        let current = self.multi_select.current.as_ref()?;
        self.multi_select.lists.get(current.id)?.range_start
    }

    /// The item with the focus in the list that is being shown.
    pub fn selection_focus(&self) -> Option<usize> {
        let current = self.multi_select.current.as_ref()?;
        self.multi_select.lists.get(current.id)?.focused
    }

    /// Tells which item of a [`multi_select`](Self::multi_select) the next widget is.
    /// [`Selectable`] and [`TreeNode`] have an option for that.
    ///
    /// [`Selectable`]: crate::Selectable
    /// [`TreeNode`]: crate::TreeNode
    pub fn with_selection_index<R>(
        &mut self,
        index: usize,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.items.next_selection = Some(index);
        let result = content(self);
        self.items.next_selection = None;
        result
    }

    fn apply_requests<S: SelectionStorage + ?Sized>(&mut self, selection: &mut S, count: usize) {
        let Some(current) = &mut self.multi_select.current else {
            return;
        };
        let list = current.id;
        for request in current.requests.drain(..) {
            log!(self, SELECTION, "{}: {request:?}", shown_id(Some(list)));
            self.repaint.now();
            match request {
                Request::All(selected) => selection.set_all(count, selected),
                Request::Range {
                    first,
                    last,
                    selected,
                } => {
                    if count > 0 && first < count {
                        selection.set_range(first..=last.min(count - 1), selected);
                    }
                }
            }
        }
    }

    /// Whether the last item belongs to a list of which several can be selected.
    pub(crate) fn is_multi_select_item(&self) -> bool {
        self.items.last.selection.is_some() && self.multi_select.current.is_some()
    }

    /// Ported from `BeginMultiSelect`.
    fn begin_multi_select(
        &mut self,
        id: Id,
        count: usize,
        selected_count: usize,
        flags: MultiSelectFlags,
    ) {
        let mut flags = flags;
        if flags.contains(MultiSelectFlags::SINGLE_SELECT) {
            flags -= MultiSelectFlags::BOX_SELECT;
        }
        let frame = self.frame_count;
        if let Some(table) = self.current_table() {
            self.end_table_cell(table);
        }
        let window = self.current_window();
        let start = self.cursor_pos();
        let has_focus = self.nav.scope == Some(id);
        let list = self
            .multi_select
            .lists
            .get_or_insert_with(id, ListState::default);
        list.last_frame = frame;
        let has_range_start = list.range_start.is_some();

        // The window can be entered even if all items are out of sight.
        self.windows[window].nav.layers |= 1;
        let moved = self.nav.just_moved;
        let mut modifiers = match moved {
            Some(moved) if moved.is_tabbing => Modifiers::empty(),
            Some(moved) => moved.modifiers,
            None => self.input.modifiers(),
        };
        if flags.contains(MultiSelectFlags::NO_RANGE_SELECT) {
            modifiers -= Modifiers::SHIFT;
        }
        let is_plain = !modifiers.intersects(Modifiers::COMMAND | Modifiers::SHIFT);
        let clears_itself =
            !flags.intersects(MultiSelectFlags::NO_AUTO_CLEAR | MultiSelectFlags::NO_AUTO_SELECT);

        let mut clears = false;
        let mut selects_all = false;
        let mut sets_range = false;
        if let Some(moved) = moved {
            let moved_here = moved.to_scope == Some(id) && moved.has_selection;
            if moved_here {
                sets_range = modifiers.contains(Modifiers::SHIFT) && has_range_start;
            }
            if (moved_here || moved.from_scope == Some(id)) && !moved.is_init {
                clears = is_plain && clears_itself;
            }
        }

        let mut buffer = std::mem::take(&mut self.multi_select.request_buffer);
        buffer.clear();
        self.multi_select.current = Some(Current {
            id,
            flags,
            count,
            selected_count,
            has_focus,
            modifiers,
            start,
            box_id: None,
            sets_range,
            passed_start: false,
            passed_end: false,
            passed_focused: false,
            sets_all: None,
            requests: buffer,
        });
        if flags.intersects(MultiSelectFlags::BOX_SELECT) {
            let box_id = id.child("##BoxSelect");
            if let Some(current) = &mut self.multi_select.current {
                current.box_id = Some(box_id);
            }
            clears |= self.begin_box_select(box_id, window, flags);
        }

        if has_focus {
            let is_boxing = self.multi_select.drag.is_some_and(|drag| drag.is_active);
            // Without a selection, Escape is for whatever is around the list.
            if flags.contains(MultiSelectFlags::CLEAR_ON_ESCAPE)
                && (selected_count > 0 || is_boxing)
            {
                let owner = match self.multi_select.drag {
                    Some(drag) if is_boxing => drag.id,
                    _ => id,
                };
                if self.shortcut_for(Key::Escape.into(), Route::Focused, owner) {
                    clears = true;
                    if is_boxing {
                        self.end_drag_of_box();
                    }
                }
            }
            if !flags.intersects(MultiSelectFlags::SINGLE_SELECT | MultiSelectFlags::NO_SELECT_ALL)
                && self.shortcut_for(Modifiers::COMMAND + Key::A, Route::Focused, id)
            {
                selects_all = true;
            }
        }
        if let Some(current) = &mut self.multi_select.current
            && (clears || selects_all)
        {
            current.requests.clear();
            current.requests.push(Request::All(selects_all));
            current.sets_all = Some(selects_all);
            current.selected_count = if selects_all { count } else { 0 };
        }
    }

    /// Where clicks and boxes are for this list.
    fn multi_select_scope(&self, current: &Current) -> Rect {
        let window = &self.windows[self.current_window()];
        if current.flags.contains(MultiSelectFlags::SCOPE_RECT) {
            Rect::new(current.start, window.layout.cursor_max.max(current.start))
        } else {
            let clip = window.inner_clip;
            // Without the header of a table.
            Rect::new((clip.min + window.frozen_size).min(clip.max), clip.max)
        }
    }

    /// Ported from `EndMultiSelect`.
    fn end_multi_select(&mut self) {
        let Some(mut current) = self.multi_select.current.take() else {
            return;
        };
        let window = self.current_window();
        let scope = self.multi_select_scope(&current);
        if current.has_focus {
            if let Some(list) = self.multi_select.lists.get_mut(current.id) {
                // The items that these stand for are gone.
                if list.range_start.is_some_and(|start| start >= current.count) {
                    list.range_start = None;
                }
                if list.focused.is_some_and(|focused| focused >= current.count) {
                    list.focused = None;
                }
            }
            if let Some(drag) = self.multi_select.drag
                && Some(drag.id) == current.box_id
                && drag.is_active
            {
                self.end_box_select(scope, current.flags);
            }
        }

        let mouse = self.input.mouse_pos();
        let is_inside = |rect: Rect| mouse.is_some_and(|mouse| rect.contains(mouse));
        let mut is_hovered = is_inside(self.windows[window].inner_rect)
            && self.window_hovered(HoveredFlags::CHILD_WINDOWS);
        if current.flags.contains(MultiSelectFlags::SCOPE_RECT) {
            is_hovered &= is_inside(scope);
        }
        if is_hovered && self.items.hovered.is_none() && self.items.active.is_none() {
            if let Some(box_id) = current.box_id
                && self.multi_select.drag.is_none()
                && self.input.mouse_click_count(MouseButton::Left) == 1
            {
                self.prepare_box_select(box_id, false);
                self.focus_window_unless_below_modal(Some(window));
                self.set_hovered_id(box_id);
                if self.windows.focused == Some(window) {
                    let at = mouse.unwrap_or_default();
                    let rect = self.nav_relative(window, Rect::new(at, at));
                    self.set_nav_id(None, NavLayer::Main, Some(current.id), rect);
                }
            }
            if current
                .flags
                .contains(MultiSelectFlags::CLEAR_ON_CLICK_VOID)
                && self.input.is_mouse_released(MouseButton::Left)
                && self.input.mouse_drag_delta(MouseButton::Left) == Vec2::ZERO
                && self.input.modifiers().is_empty()
            {
                current.requests.clear();
                current.requests.push(Request::All(false));
            }
        }
        if current.flags.contains(MultiSelectFlags::NAV_WRAP_X) {
            self.nav_wrap(MoveFlags::WRAP_X);
        }
        if let Some(table) = self.current_table() {
            self.end_table_row(table);
        }
        self.multi_select.current = Some(current);
    }

    /// Before an item reacts to the mouse: finds out whether it is selected by now, and when it
    /// should react.
    ///
    /// Ported from `MultiSelectItemHeader`.
    pub(crate) fn multi_select_item_header(
        &mut self,
        id: Id,
        selected: bool,
        flags: ButtonFlags,
    ) -> (bool, ButtonFlags) {
        let Some(index) = self.items.last.selection else {
            return (selected, flags);
        };
        let moved_here = self.nav.just_moved.is_some_and(|moved| moved.id == id);
        let MultiSelectState { lists, current, .. } = &mut self.multi_select;
        let Some(current) = current else {
            return (selected, flags);
        };
        let Some(list) = lists.get_mut(current.id) else {
            return (selected, flags);
        };
        let mut selected = selected;
        if list.range_start == Some(index) {
            current.passed_start = true;
        }
        if current.has_focus {
            if let Some(all) = current.sets_all {
                selected = all;
            }
            // The application only finds out at the end of the list, but by then it has been
            // scrolled.
            if current.sets_range {
                let is_end = !current.passed_end && moved_here;
                current.passed_end |= is_end;
                let is_start = list.range_start == Some(index);
                if is_start || is_end || current.passed_start != current.passed_end {
                    selected = list.range_selected.unwrap_or(true);
                } else if !current.modifiers.contains(Modifiers::COMMAND)
                    && !current.flags.contains(MultiSelectFlags::NO_AUTO_CLEAR)
                {
                    selected = false;
                }
            }
        }

        let was_pressed = self.items.active == Some(id) && !self.items.active_just_activated;
        let mut flags = flags | ButtonFlags::NO_HOVERED_ON_FOCUS;
        flags -= ButtonFlags::ON_CLICK | ButtonFlags::ON_CLICK_RELEASE;
        flags |= if current
            .flags
            .contains(MultiSelectFlags::SELECT_ON_CLICK_ALWAYS)
        {
            ButtonFlags::ON_CLICK
        } else if current
            .flags
            .contains(MultiSelectFlags::SELECT_ON_CLICK_RELEASE)
        {
            ButtonFlags::ON_CLICK_RELEASE
        } else if !selected || was_pressed && self.items.active_was_pressed {
            // Right away, unless it is selected: then it may be the start of dragging all of the
            // selection.
            ButtonFlags::ON_CLICK
        } else {
            ButtonFlags::ON_CLICK_RELEASE
        };
        (selected, flags)
    }

    /// After an item has reacted to the mouse: changes the selection.
    ///
    /// ```text
    ///                     what is selected           the others
    /// arrow key           the item                   cleared
    ///   Ctrl              nothing                    kept
    ///   Shift             start of range to item     cleared
    ///   Ctrl+Shift        the same, as the start is  kept
    /// click, Space        the item                   cleared
    ///   Ctrl              the item, or not any more  kept
    ///   Shift             start of range to item     cleared
    ///   Ctrl+Shift        the same, as the start is  kept
    /// ```
    ///
    /// Ported from `MultiSelectItemFooter`.
    pub(crate) fn multi_select_item_footer(
        &mut self,
        id: Id,
        selected: bool,
        pressed: bool,
    ) -> (bool, bool) {
        let (Some(index), Some(mut current)) =
            (self.items.last.selection, self.multi_select.current.take())
        else {
            return (selected, pressed);
        };
        let result = self.change_selection(id, index, selected, pressed, &mut current);
        self.multi_select.current = Some(current);
        result
    }

    fn change_selection(
        &mut self,
        id: Id,
        index: usize,
        selected: bool,
        pressed: bool,
        current: &mut Current,
    ) -> (bool, bool) {
        let (mut selected, mut pressed) = (selected, pressed);
        if pressed {
            current.has_focus = true;
        }
        let last = self.items.last;
        let hovered = last.status.contains(ItemStatus::HOVERED_RECT)
            && self.item_hovered_now(HoveredFlags::WHEN_BLOCKED_BY_POPUP);
        if !current.has_focus && !hovered {
            return (selected, pressed);
        }
        let mut list = self
            .multi_select
            .lists
            .get(current.id)
            .copied()
            .unwrap_or_default();
        let flags = current.flags;
        let is_single = flags.contains(MultiSelectFlags::SINGLE_SELECT);
        let toggles = flags.contains(MultiSelectFlags::TOGGLE);
        let mut ctrl = current.modifiers.contains(Modifiers::COMMAND);
        let mut shift = current.modifiers.contains(Modifiers::SHIFT);
        let moved_here = self
            .nav
            .just_moved
            .is_some_and(|moved| moved.id == id && !moved.is_init);

        let mut starts_range = self.items.focused == Some(id) && list.range_start.is_none();
        if moved_here {
            if !flags.contains(MultiSelectFlags::NO_AUTO_SELECT) {
                if ctrl && shift {
                    pressed = true;
                } else if !ctrl {
                    selected = true;
                    pressed = true;
                }
            } else if shift {
                pressed = true;
            } else if !ctrl {
                starts_range = true;
            }
        }
        if starts_range {
            list.range_start = Some(index);
            list.range_selected = Some(selected);
        }

        // Items reach over the edge of their column by some pixels, but cannot be seen there.
        let mut boxed = last.rect;
        if last.clip.is_none()
            && let Some([left, right]) = self.current_column_range()
        {
            boxed.min.x = boxed.min.x.max(left);
            boxed.max.x = boxed.max.x.min(right);
        }
        // Items that have come into the box or left it since the last frame.
        if let Some(drag) = &mut self.multi_select.drag
            && Some(drag.id) == current.box_id
            && drag.is_active
        {
            let is_in = drag.current.overlaps(boxed);
            let was_in = drag.previous.overlaps(boxed);
            if is_in && !was_in && !selected || was_in && !is_in {
                if current.selected_count == 0 && drag.sets_focus {
                    pressed = true;
                    drag.sets_focus = false;
                } else {
                    selected = !selected;
                    current.requests.push(Request::Range {
                        first: index,
                        last: index,
                        selected,
                    });
                }
                current.selected_count += 1;
            }
        }

        if hovered
            && self.input.is_mouse_clicked(MouseButton::Right)
            && !flags.intersects(
                MultiSelectFlags::NO_AUTO_SELECT | MultiSelectFlags::NO_SELECT_ON_RIGHT_CLICK,
            )
        {
            if self.items.active.is_some() && self.items.active != Some(id) {
                self.clear_active_id();
            }
            let window = self.current_window();
            self.set_focus_id(id, window);
            if !pressed && !selected {
                pressed = true;
                ctrl = false;
                shift = false;
            }
        }

        // Enter opens something, and only selects it if it is not.
        let by_enter = pressed
            && self.nav.activate == Some(id)
            && self
                .nav
                .activate_flags
                .contains(ActivateFlags::PREFER_INPUT);
        if pressed && !(by_enter && selected) {
            let by_activation = self.nav.activate == Some(id);
            let by_mouse = !moved_here && !by_activation;
            if let Some(box_id) = current.box_id
                && self.multi_select.drag.is_none()
                && by_mouse
                && self.input.mouse_click_count(MouseButton::Left) == 1
            {
                self.prepare_box_select(box_id, true);
            }

            if !flags.contains(MultiSelectFlags::NO_AUTO_CLEAR) {
                let clears = if is_single {
                    true
                } else if (by_mouse || by_activation) && !ctrl {
                    !(flags.contains(MultiSelectFlags::NO_AUTO_CLEAR_ON_RESELECT) && selected)
                } else {
                    moved_here && shift && !ctrl
                };
                if clears {
                    current.requests.clear();
                    current.requests.push(Request::All(false));
                }
            }

            let range_selected;
            let from;
            if shift && !is_single {
                from = *list.range_start.get_or_insert(index);
                range_selected = if toggles {
                    if current.sets_range {
                        list.range_selected.unwrap_or(true)
                    } else {
                        !selected
                    }
                } else {
                    !ctrl || list.range_selected.unwrap_or(true)
                };
                selected = range_selected;
            } else {
                selected = if toggles || ctrl { !selected } else { true };
                list.range_start = Some(index);
                range_selected = selected;
                from = index;
            }
            current.requests.push(Request::Range {
                first: from.min(index),
                last: from.max(index),
                selected: range_selected,
            });
        }

        if list.range_start == Some(index) {
            list.range_selected = Some(selected);
        }
        if self.items.focused == Some(id) {
            list.focused = Some(index);
        }
        if list.focused == Some(index) {
            current.passed_focused = true;
        }
        if let Some(stored) = self.multi_select.lists.get_mut(current.id) {
            *stored = list;
        }
        (selected, pressed)
    }

    /// Notes that a box may be about to be dragged.
    ///
    /// Ported from `BoxSelectPreStartDrag`.
    fn prepare_box_select(&mut self, id: Id, started_on_item: bool) {
        let window = self.current_window();
        let mouse = self.input.mouse_pos().unwrap_or_default();
        let start = mouse - self.windows[window].layout.cursor_start;
        self.multi_select.drag = Some(BoxSelect {
            id,
            window,
            is_active: false,
            started_on_item,
            sets_focus: !started_on_item,
            modifiers: self.input.modifiers(),
            start,
            end: start,
            previous: Rect::default(),
            current: Rect::default(),
            unclipped: None,
            scrolled: Vec2::ZERO,
        });
    }

    fn end_drag_of_box(&mut self) {
        if let Some(drag) = self.multi_select.drag.take()
            && self.items.active == Some(drag.id)
        {
            self.clear_active_id();
        }
    }

    /// Finds out which items the box has reached or left. Returns whether the selection should be
    /// cleared.
    ///
    /// Ported from `BeginBoxSelect`.
    fn begin_box_select(&mut self, id: Id, window: WindowIdx, flags: MultiSelectFlags) -> bool {
        self.items.keep_alive(id);
        let Some(mut drag) = self.multi_select.drag.filter(|drag| drag.id == id) else {
            return false;
        };
        let mut clears = false;
        if !self.input.is_mouse_down(MouseButton::Left) {
            self.end_drag_of_box();
            return false;
        }
        if !drag.is_active {
            if !self.input.is_mouse_dragging(MouseButton::Left) || self.drag_drop.is_active() {
                return false;
            }
            drag.is_active = true;
            self.set_active_id(id);
            self.items.active_button = Some(MouseButton::Left);
            self.items.active_uses_keyboard = true;
            self.nav.cancel_move();
            clears = !drag.started_on_item
                && !drag
                    .modifiers
                    .intersects(Modifiers::COMMAND | Modifiers::SHIFT);
        }

        // The box moves along with the content, so where it was has to be found out anew.
        let origin = self.windows[window].layout.cursor_start;
        let (start, before) = (drag.start + origin, drag.end + origin);
        let mut now = self.input.last_mouse_pos();
        if !flags.contains(MultiSelectFlags::SCOPE_RECT) {
            let scope = self.windows[window].inner_clip;
            now = now.max(scope.min).min(scope.max);
        }
        drag.previous = Rect::new(start.min(before), start.max(before));
        drag.current = Rect::new(start.min(now), start.max(now));
        drag.unclipped = changed_area(
            drag.previous,
            drag.current,
            flags.contains(MultiSelectFlags::BOX_SELECT_2D),
        )
        .filter(|area| !self.windows[window].clip_rect.contains_rect(*area));
        self.multi_select.drag = Some(drag);
        if let Some(table) = self.current_table() {
            self.unclip_table_columns(table);
        }
        clears
    }

    /// Draws the box, and scrolls when it is dragged beyond the edge.
    ///
    /// Ported from `EndBoxSelect`.
    fn end_box_select(&mut self, scope: Rect, flags: MultiSelectFlags) {
        let Some(mut drag) = self.multi_select.drag else {
            return;
        };
        let window = drag.window;
        let origin = self.windows[window].layout.cursor_start;
        let mouse = self.input.last_mouse_pos();
        drag.end = mouse.max(scope.min).min(scope.max) - origin;
        drag.unclipped = None;
        let rect = drag.current.intersect(scope);
        if !rect.is_inverted() {
            let rect = Rect::new(self.grid.round(rect.min), self.grid.round(rect.max));
            let fill = self.color(Col::SeparatorHovered).multiply_alpha(0.30);
            let stroke = self.color(Col::NavCursor);
            let thickness = self.grid.length(1.0);
            let mut p = self.draw_list();
            p.rect(rect).fill(fill);
            p.rect(rect).stroke(stroke, thickness);
        }
        let can_scroll = !flags
            .intersects(MultiSelectFlags::SCOPE_RECT | MultiSelectFlags::BOX_SELECT_NO_SCROLL);
        if can_scroll {
            let line_height = self.font.line_height;
            let inner = scope.expand(Vec2::splat(-line_height));
            let beyond = |v: f32, min: f32, max: f32| {
                if v > max {
                    v - max
                } else if v < min {
                    v - min
                } else {
                    0.0
                }
            };
            // The further away, the faster.
            let speed = |distance: f32| {
                let t = (distance.abs() / line_height - 1.0) / 4.0;
                line_height * 35.0 * (1.0 + t.clamp(0.0, 1.0) * 3.0) * distance.signum()
            };
            let distance = [
                beyond(mouse.x, inner.min.x, inner.max.x),
                beyond(mouse.y, inner.min.y, inner.max.y),
            ];
            let seconds = self.animation_time;
            let state = &mut self.windows[window];
            let mut scrolls = false;
            for (axis, distance) in distance.into_iter().enumerate() {
                let pick = |v: Vec2| if axis == 0 { v.x } else { v.y };
                let (scroll, max) = (pick(state.scroll), pick(state.scroll_max));
                if distance == 0.0
                    || distance < 0.0 && scroll <= 0.0
                    || distance > 0.0 && scroll >= max
                {
                    continue;
                }
                scrolls = true;
                let step = speed(distance) * seconds + pick(drag.scrolled);
                let whole = self.grid.floor1(step);
                let rest = step - whole;
                drag.scrolled = if axis == 0 {
                    vec2(rest, drag.scrolled.y)
                } else {
                    vec2(drag.scrolled.x, rest)
                };
                state.set_scroll(axis, scroll + whole);
            }
            if scrolls {
                self.repaint.now();
            }
        }
        self.multi_select.drag = Some(drag);
    }

    /// Marks the focused item of a list even while the mouse is used, since that is where Shift
    /// and the arrow keys start from.
    pub(crate) fn draw_nav_cursor_always(&mut self, rect: Rect, id: Id, rounding: f32) {
        let current = self.current_window();
        if self.items.focused != Some(id) || self.windows.focused != Some(current) {
            return;
        }
        let is_visible = std::mem::replace(&mut self.nav.cursor_visible, true);
        self.draw_nav_cursor_with(rect, id, rounding, true);
        self.nav.cursor_visible = is_visible;
    }

    /// Finds an item of a list by typing the beginning of its name, while something in the list has
    /// the focus. Typing the same letter again goes to the next item that starts with it. Returns
    /// the item to go to.
    ///
    /// ```
    /// # use ur_gui::{Selectable, Selection, Ui};
    /// # fn example(ui: &mut Ui, files: &[String], selection: &mut Selection) {
    /// ui.multi_select(files.len()).show(selection, |ui, selection| {
    ///     let found = ui.typing_select(files.len(), |i| &files[i]);
    ///     for (i, file) in files.iter().enumerate() {
    ///         let is_selected = selection.contains(i);
    ///         let entry = Selectable::new(file).selected(is_selected);
    ///         entry.selection_index(i).show(ui);
    ///         if found == Some(i) {
    ///             ui.focus_last_item();
    ///         }
    ///     }
    /// });
    /// # }
    /// ```
    ///
    /// Ported from `GetTypingSelectRequest` and `TypingSelectFindMatch`.
    pub fn typing_select<'t>(
        &mut self,
        count: usize,
        name: impl Fn(usize) -> &'t str,
    ) -> Option<usize> {
        let scope = self.focus_scope();
        if self.nav.scope != Some(scope) || self.is_typing() {
            return None;
        }
        let focused = self.selection_focus().or(self.nav.last_selection);
        let ends = self.nav.any_request
            || self.input.is_key_pressed(Key::Escape)
            || self.input.is_key_pressed(Key::Enter)
            || self.input.is_key_pressed(Key::Backspace);
        let typed = &mut self.multi_select.typed;
        if ends || typed.scope != Some(scope) || self.time > typed.time + TYPING_PAUSE {
            typed.text.clear();
            typed.is_locked = false;
        }
        typed.scope = Some(scope);
        let text = self.input.text();
        if text.is_empty() || !typed.push(text) {
            return None;
        }
        typed.time = self.time;
        let found = typed.find(count, name, focused);
        if found.is_some() {
            self.nav_show_cursor();
            self.repaint.now();
        }
        found
    }
}

/// After this many seconds, typing starts anew.
const TYPING_PAUSE: f64 = 1.8;
/// After the same letter was typed this often, it is only looked at the first letter.
const LOCK_AFTER: usize = 4;

/// What was typed to find an item.
#[derive(Clone, Debug, Default)]
struct TypedText {
    scope: Option<Id>,
    /// In lower case.
    text: String,
    time: f64,
    is_locked: bool,
}

impl TypedText {
    /// Adds what was typed. Returns whether there is anything to look for.
    fn push(&mut self, text: &str) -> bool {
        let mut is_new = false;
        for c in text.chars().flat_map(char::to_lowercase) {
            if self.text.is_empty() && c.is_whitespace() {
                continue;
            }
            if self.is_locked {
                if self.text.starts_with(c) {
                    is_new = true;
                    continue;
                }
                self.text.clear();
                self.is_locked = false;
            }
            self.text.push(c);
            is_new = true;
        }
        if let Some(c) = self.repeated()
            && self.text.chars().count() >= LOCK_AFTER
        {
            self.is_locked = true;
            self.text.truncate(c.len_utf8());
        }
        is_new
    }

    /// The letter, if there is only one, once or several times.
    fn repeated(&self) -> Option<char> {
        let first = self.text.chars().next()?;
        self.text.chars().all(|c| c == first).then_some(first)
    }

    fn find<'t>(
        &self,
        count: usize,
        name: impl Fn(usize) -> &'t str,
        focused: Option<usize>,
    ) -> Option<usize> {
        let matched = |index: usize, text: &str| {
            let letters = name(index).chars().flat_map(char::to_lowercase);
            text.chars()
                .zip(letters)
                .take_while(|(a, b)| a == b)
                .count()
        };
        if let Some(letter) = self.repeated() {
            // The next one after the focused one, and then from the start.
            let mut buffer = [0; 4];
            let letter: &str = letter.encode_utf8(&mut buffer);
            let start = focused.map_or(0, |focused| focused + 1).min(count);
            return (start..count)
                .chain(0..start)
                .find(|&index| matched(index, letter) == 1);
        }
        let mut best = None;
        let mut longest = 0;
        for index in 0..count {
            let length = matched(index, &self.text);
            if length > longest {
                longest = length;
                best = Some(index);
            }
        }
        best
    }
}

/// Everything that is in only one of two boxes with a corner in common. If not `is_2d`, items are
/// as wide as the list, so what happens sideways does not matter.
fn changed_area(before: Rect, now: Rect, is_2d: bool) -> Option<Rect> {
    let all = before.union(now);
    let mut area: Option<Rect> = None;
    let mut add = |rect: Rect| area = Some(area.map_or(rect, |area| area.union(rect)));
    for (a, b) in [(before.min.y, now.min.y), (before.max.y, now.max.y)] {
        if a != b {
            add(Rect::new([all.min.x, a.min(b)], [all.max.x, a.max(b)]));
        }
    }
    if is_2d {
        for (a, b) in [(before.min.x, now.min.x), (before.max.x, now.max.x)] {
            if a != b {
                add(Rect::new([a.min(b), all.min.y], [a.max(b), all.max.y]));
            }
        }
    }
    area
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selections_remember_their_order() {
        let mut selection = Selection::new();
        for index in [5, 1, 3] {
            selection.set(index, true);
        }
        selection.set(1, true);
        assert_eq!(selection.in_order(), [5, 1, 3]);
        assert!(selection.iter().eq([1, 3, 5]));
        selection.set(5, false);
        assert_eq!(selection.len(), 2);
        SelectionStorage::set_all(&mut selection, 0, true);
        assert!(selection.is_empty());
        SelectionStorage::set_all(&mut selection, 4, true);
        assert_eq!(selection.len(), 4);
    }

    #[test]
    fn everything_that_stores_a_selection_does_the_same() {
        fn check(storage: &mut (impl SelectionStorage + ?Sized)) {
            storage.set_all(10, true);
            storage.set_range(2..=4, false);
            let left: Vec<_> = (0..10).filter(|i| storage.contains(*i)).collect();
            assert_eq!(left, [0, 1, 5, 6, 7, 8, 9]);
            assert_eq!(storage.count(), 7);
            storage.set_all(10, false);
            assert_eq!(storage.count(), 0);
        }
        check(&mut Selection::new());
        check(&mut BTreeSet::new());
        check(&mut HashSet::new());
        check(&mut vec![false; 10]);
        check(&mut [false; 10][..]);
        // Beyond the end there is nothing.
        [false; 2].set_range(1..=9, true);
    }

    const NAMES: [&str; 6] = ["Apple", "apricot", "Banana", "Blueberry", "Äpfel", "cherry"];

    fn typed(text: &str) -> TypedText {
        let mut typed = TypedText::default();
        typed.push(text);
        typed
    }

    #[test]
    fn typing_finds_the_best_match() {
        let find = |text: &str| typed(text).find(6, |i| NAMES[i], None);
        assert_eq!(find("apr"), Some(1));
        assert_eq!(find("BL"), Some(3));
        assert_eq!(find("ä"), Some(4));
        assert_eq!(find("x"), None);
        // As far as it goes.
        assert_eq!(find("bax"), Some(2));
    }

    #[test]
    fn the_same_letter_goes_on_to_the_next() {
        let find = |text: &str, from| typed(text).find(6, |i| NAMES[i], from);
        assert_eq!(find("a", None), Some(0));
        assert_eq!(find("a", Some(0)), Some(1));
        assert_eq!(find("aa", Some(1)), Some(0));
        let mut typed = typed("bbbb");
        assert!(typed.is_locked);
        assert!(typed.push("b") && typed.is_locked);
        assert!(typed.push("c") && !typed.is_locked);
        assert_eq!(typed.text, "c");
        assert!(!TypedText::default().push("  "));
    }

    #[test]
    fn only_what_has_changed_is_looked_at() {
        let from = Rect::new([0.0, 0.0], [10.0, 10.0]);
        let to = Rect::new([0.0, 0.0], [10.0, 50.0]);
        let below = Rect::new([0.0, 10.0], [10.0, 50.0]);
        assert_eq!(changed_area(from, to, false), Some(below));
        assert_eq!(changed_area(from, from, true), None);
        let wider = Rect::new([0.0, 0.0], [30.0, 10.0]);
        assert_eq!(changed_area(from, wider, false), None);
        let right = Rect::new([10.0, 0.0], [30.0, 10.0]);
        assert_eq!(changed_area(from, wider, true), Some(right));
    }
}
