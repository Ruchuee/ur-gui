//! Ported from `imgui_widgets.cpp`, "BeginTabBar, EndTabBar, etc." and "BeginTabItem, EndTabItem,
//! etc."

use crate::Ui;
use crate::debug::{Entry, shown_flags, shown_id, shown_rect};
use crate::draw::{Corners, inner_rounding};
use crate::id::{Id, visible_label};
use crate::input::MouseButton;
use crate::item::{HoveredFlags, ItemFlags, ItemStatus};
use crate::math::{Dir, Rect, Vec2, vec2};
use crate::style::Col;
use crate::widgets::combo::ComboHeight;
use crate::widgets::{ButtonFlags, Selectable};
use crate::window::WindowIdx;

bitflags::bitflags! {
    /// How a [`TabBar`] behaves.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct TabBarFlags: u16 {
        /// Tabs can be dragged to other places. New ones are added at the end.
        const REORDERABLE = 1 << 0;
        /// Tabs are selected when they appear.
        const AUTO_SELECT_NEW_TABS = 1 << 1;
        /// A button at the left opens a list of all tabs.
        const LIST_BUTTON = 1 << 2;
        /// The middle mouse button does not close tabs.
        const NO_CLOSE_WITH_MIDDLE_BUTTON = 1 << 3;
        /// No buttons for scrolling if there are too many tabs.
        const NO_SCROLL_BUTTONS = 1 << 4;
        /// Tabs that are too long do not have a tooltip with the whole label.
        const NO_TOOLTIP = 1 << 5;
        /// Draw a line on top of the selected tab.
        const SELECTED_OVERLINE = 1 << 6;
        /// When the tabs do not fit, make them narrower, however narrow that is.
        const FIT_SHRINK = 1 << 7;
        /// When the tabs do not fit, scroll them. The default is to make them narrower at first,
        /// and to scroll when that is not enough.
        const FIT_SCROLL = 1 << 8;
    }
}

bitflags::bitflags! {
    /// How a [`Tab`] behaves.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct TabFlags: u16 {
        /// Show a dot next to the label. Closing it only selects it, so that the application can
        /// ask what to do.
        const UNSAVED_DOCUMENT = 1 << 0;
        /// Select it now.
        const SELECT = 1 << 1;
        const NO_CLOSE_WITH_MIDDLE_BUTTON = 1 << 2;
        const NO_TOOLTIP = 1 << 3;
        /// It stays where it is, and others cannot be dragged past it.
        const NO_REORDER = 1 << 4;
        /// Always at the left.
        const LEADING = 1 << 5;
        /// Always at the right.
        const TRAILING = 1 << 6;
        /// It may still be there after it was closed, if the application wants that.
        const MAY_STAY_OPEN = 1 << 7;
    }
}

/// Where a tab is, for scrolling and for dragging.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Leading,
    Central,
    Trailing,
}

fn section_of(flags: TabFlags) -> Section {
    if flags.contains(TabFlags::LEADING) {
        Section::Leading
    } else if flags.contains(TabFlags::TRAILING) {
        Section::Trailing
    } else {
        Section::Central
    }
}

#[derive(Clone, Debug)]
struct TabState {
    id: Id,
    label: String,
    flags: TabFlags,
    is_button: bool,
    /// It stands for a docked window.
    is_window: bool,
    /// It has only been added at the end, but may belong somewhere else.
    is_unsorted: bool,
    has_close_button: bool,
    last_visible: u64,
    last_selected: u64,
    offset: f32,
    width: f32,
    /// What the label and the button need.
    content_width: f32,
    /// When it was submitted in relation to the others.
    order: usize,
    wants_close: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TabBarState {
    /// In the order in which they are shown.
    tabs: Vec<TabState>,
    flags: TabBarFlags,
    selected: Option<Id>,
    next_selected: Option<Id>,
    /// The one whose content is shown. Changes only once per frame.
    visible: Option<Id>,
    was_visible_submitted: bool,
    rect: Rect,
    /// The window is in use. Otherwise the tabs are less colorful.
    is_focused: bool,
    previous_width: f32,
    frame: u64,
    previous_frame: u64,
    wants_layout: bool,
    added_new: bool,
    /// How many tabs were submitted in this frame.
    count: usize,
    begin_count: u32,
    content_height: f32,
    previous_content_height: f32,
    all_width: f32,
    ideal_width: f32,
    scroll: f32,
    scroll_target: f32,
    /// Tabs in the middle are cut off here.
    scroll_area: (f32, f32),
    reorder: Option<(Id, isize)>,
    /// The line at the selected tab.
    line: TabLine,
}

/// The line at the selected tab, which moves when another one is selected. Positions are relative to
/// the tab bar.
#[derive(Clone, Copy, Debug, Default)]
struct TabLine {
    tab: Option<Id>,
    /// Where it started, from left to right.
    from: [f32; 2],
    at: [f32; 2],
}

/// Where a tab bar goes, and what it looks like there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TabBarPlace {
    pub rect: Rect,
    /// The ends of the line below the tabs.
    pub line: [f32; 2],
    pub is_focused: bool,
}

/// For docking, where windows are added to a tab bar before it is shown.
impl TabBarState {
    /// For the debug window.
    ///
    /// Ported from `DebugNodeTabBar`.
    pub fn describe(&self, id: Id, frame: u64) -> Entry {
        let is_shown = self.frame + 1 >= frame;
        let mut entry = Entry::new(format!(
            "{} with {} tabs{}",
            shown_id(Some(id)),
            self.tabs.len(),
            if is_shown { "" } else { ", not shown" }
        ))
        .dimmed(!is_shown);
        entry.line(format!("Flags: {}", shown_flags(self.flags)));
        entry.line(format!("At {}", shown_rect(self.rect)));
        entry.line(format!(
            "Scrolled to {:.1}, on the way to {:.1}, tabs are {:.1} wide, ideally {:.1}",
            self.scroll, self.scroll_target, self.all_width, self.ideal_width
        ));
        let tabs = self.tabs.iter().map(|tab| {
            let is_selected = self.selected == Some(tab.id);
            let mut entry = Entry::new(format!(
                "{:?} {}, at {:.1}, {:.1} wide, ideally {:.1}",
                tab.label,
                shown_id(Some(tab.id)),
                tab.offset,
                tab.width,
                tab.content_width
            ))
            .selected(is_selected);
            entry.line(format!("Flags: {}", shown_flags(tab.flags)));
            entry
        });
        entry.group("Tabs", tabs);
        entry
    }

    pub fn has(&self, id: Id) -> bool {
        self.find(id).is_some()
    }

    pub fn is_shown_in(&self, frame: u64) -> bool {
        self.frame == frame
    }

    /// Whether it has been shown at any time.
    pub fn was_shown(&self) -> bool {
        self.frame > 0
    }

    pub fn selected(&self) -> Option<Id> {
        self.selected
    }

    pub fn next_selected(&self) -> Option<Id> {
        self.next_selected
    }

    pub fn next_or_selected(&self) -> Option<Id> {
        self.next_selected.or(self.selected)
    }

    pub fn select(&mut self, tab: Option<Id>) {
        self.selected = tab;
    }

    /// Selects it in the next frame, and scrolls to it.
    pub fn select_next(&mut self, tab: Option<Id>) {
        self.next_selected = tab;
    }

    pub fn select_at_start(&mut self, tab: Option<Id>) {
        self.selected = tab;
        self.next_selected = tab;
    }

    pub fn select_like(&mut self, other: &Self) {
        self.selected = other.selected;
    }

    /// The tabs that stand for windows, in the order in which they are shown.
    pub fn window_tabs(&self) -> impl Iterator<Item = Id> {
        self.tabs
            .iter()
            .filter(|tab| tab.is_window)
            .map(|tab| tab.id)
    }

    pub fn place(&self) -> Rect {
        self.rect
    }

    /// How much space all tabs take.
    pub fn all_width(&self) -> f32 {
        self.all_width
    }

    pub fn position(&self, id: Id) -> Option<usize> {
        self.find(id)
    }

    /// The tab that was selected last, of those that `is_wanted`.
    pub fn most_recent(&self, is_wanted: impl Fn(Id) -> bool) -> Option<Id> {
        let tabs = self.tabs.iter().filter(|tab| is_wanted(tab.id));
        tabs.max_by_key(|tab| tab.last_selected).map(|tab| tab.id)
    }

    /// Ported from `TabBarRemoveTab`.
    pub fn remove_tab(&mut self, id: Id) {
        self.tabs.retain(|tab| tab.id != id);
        self.forget(id);
    }

    /// Those that have been added stay where they are.
    pub fn keep_order(&mut self) {
        for tab in &mut self.tabs {
            tab.is_unsorted = false;
        }
    }

    /// Puts those that have been added since the last time into order. `place` tells where a tab
    /// was the last time it was there, and what decides between two that were in the same place.
    pub fn sort_unsorted(&mut self, place: impl Fn(Id) -> (Option<u16>, u32)) {
        let start = self.tabs.iter().rposition(|tab| !tab.is_unsorted);
        let start = start.map_or(0, |at| at + 1);
        self.tabs[start..].sort_by_key(|tab| {
            let (order, second) = place(tab.id);
            (order.unwrap_or(u16::MAX), second)
        });
        for at in start..self.tabs.len() {
            if let (Some(order), _) = place(self.tabs[at].id)
                && usize::from(order) < at
            {
                self.tabs[usize::from(order)..=at].rotate_right(1);
            }
        }
        self.keep_order();
    }
}

impl TabBarState {
    fn find(&self, id: Id) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    fn forget(&mut self, id: Id) {
        for reference in [
            &mut self.visible,
            &mut self.selected,
            &mut self.next_selected,
        ] {
            if *reference == Some(id) {
                *reference = None;
            }
        }
    }

    /// Whether it has not been shown for a while. What was selected is kept for a time, since a
    /// tab bar may itself be in a tab.
    pub fn is_forgotten(&self, frame: u64) -> bool {
        self.frame + 100_000 < frame
    }

    /// Whether it was not there in the last frame.
    fn is_appearing(&self) -> bool {
        self.previous_frame + 1 < self.frame
    }

    /// Ported from `TabBarProcessReorder`.
    fn apply_reorder(&mut self, id: Id, by: isize) -> bool {
        let Some(from) = self.find(id) else {
            return false;
        };
        let Some(to) = from
            .checked_add_signed(by)
            .filter(|to| *to < self.tabs.len())
        else {
            return false;
        };
        let (a, b) = (&self.tabs[from], &self.tabs[to]);
        let is_fixed = (a.flags | b.flags).contains(TabFlags::NO_REORDER);
        if is_fixed || section_of(a.flags) != section_of(b.flags) {
            return false;
        }
        if from < to {
            self.tabs[from..=to].rotate_left(1);
        } else {
            self.tabs[to..=from].rotate_right(1);
        }
        true
    }

    /// How far a tab should go when the mouse is dragging it there.
    ///
    /// Ported from `TabBarQueueReorderFromMousePos`.
    fn reorder_to(&self, from: usize, mouse_x: f32, spacing: f32) -> Option<isize> {
        let tab = &self.tabs[from];
        let is_central = section_of(tab.flags) == Section::Central;
        let start = self.rect.min.x - if is_central { self.scroll_target } else { 0.0 };
        let forward = start + tab.offset <= mouse_x;
        let mut to = from;
        let mut at = from;
        loop {
            let other = &self.tabs[at];
            if other.flags.contains(TabFlags::NO_REORDER)
                || section_of(other.flags) != section_of(tab.flags)
            {
                break;
            }
            to = at;
            let left = start + other.offset - spacing;
            let right = start + other.offset + other.width + spacing;
            if !forward && mouse_x > left || forward && mouse_x < right {
                break;
            }
            let next = if forward {
                at.checked_add(1).filter(|at| *at < self.tabs.len())
            } else {
                at.checked_sub(1)
            };
            let Some(next) = next else {
                break;
            };
            at = next;
        }
        (to != from).then_some(to as isize - from as isize)
    }

    fn max_scroll(&self) -> f32 {
        (self.all_width - self.rect.width()).max(0.0)
    }
}

/// Makes the widest ones narrower until all together are narrower by `excess`, but none narrower
/// than `min`.
///
/// Ported from `ShrinkWidths`.
fn shrink_widths(widths: &mut [f32], excess: f32, min: f32) {
    let total: f32 = widths.iter().sum();
    let target = total - excess;
    // All get the same share at first. What the narrow ones do not need is for the others.
    let mut limit = target / widths.len().max(1) as f32;
    loop {
        let narrow = widths.iter().filter(|width| **width <= limit);
        let (count, sum) = narrow.fold((0, 0.0), |(count, sum), width| (count + 1, sum + width));
        if count == widths.len() {
            break;
        }
        let next = (target - sum) / (widths.len() - count) as f32;
        if next <= limit {
            break;
        }
        limit = next;
    }
    let limit = limit.max(min);
    for width in widths {
        *width = width.min(limit);
    }
}

/// A row of tabs, of which one shows its content. See [`Ui::tab_bar`].
#[must_use = "a tab bar is not shown until `show` is called"]
#[derive(Debug)]
pub struct TabBar<'u, 'a> {
    ui: &'u mut Ui,
    name: &'a str,
    flags: TabBarFlags,
}

impl TabBar<'_, '_> {
    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: TabBarFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Lets the user drag tabs to other places.
    pub fn reorderable(self) -> Self {
        self.flags(TabBarFlags::REORDERABLE)
    }

    /// Shows it with the [`tab`](Ui::tab)s that `content` adds. Returns the result of `content`.
    ///
    /// Ported from `BeginTabBar` and `EndTabBar`.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let Self { ui, name, flags } = self;
        if ui.is_skipping() {
            return None;
        }
        let id = ui.id(name);
        let backup = ui.cursor_pos();
        ui.begin_tab_bar(id, flags);
        ui.tab_bar_stack.push(id);
        let result = ui.with_raw_id(id, content);
        ui.tab_bar_stack.pop();
        ui.end_tab_bar(id, backup);
        Some(result)
    }
}

impl Ui {
    /// A row of tabs, of which one shows its content.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// ui.tab_bar("settings").show(|ui| {
    ///     ui.tab("General").show(|ui| ui.text("..."));
    ///     ui.tab("Advanced").show(|ui| ui.text("..."));
    /// });
    /// # }
    /// ```
    pub fn tab_bar<'a>(&mut self, name: &'a str) -> TabBar<'_, 'a> {
        TabBar {
            ui: self,
            name,
            flags: TabBarFlags::empty(),
        }
    }

    fn begin_tab_bar(&mut self, id: Id, flags: TabBarFlags) {
        let start = self.cursor_pos();
        let window = &self.windows[self.current_window()];
        let right = window.work_rect.max.x.max(start.x);
        let outside = self.grid.floor1(window.padding.x * 0.5);
        let place = TabBarPlace {
            rect: Rect::new(start, [right, start.y + self.frame_height()]),
            line: [start.x - outside, right + outside],
            is_focused: true,
        };
        self.begin_tab_bar_in(id, flags, place);
    }

    /// Ported from `BeginTabBarEx`.
    pub(crate) fn begin_tab_bar_in(&mut self, id: Id, flags: TabBarFlags, place: TabBarPlace) {
        let frame = self.frame_count;
        let spacing = self.style.item_spacing.y;
        let bar = self.tab_bars.get_or_insert_with(id, TabBarState::default);
        if bar.frame == frame {
            // More tabs for one that has been shown already.
            bar.begin_count += 1;
            let below = vec2(bar.rect.min.x, bar.rect.max.y + spacing);
            self.layout().cursor = below;
            return;
        }
        let toggled = (flags ^ bar.flags).contains(TabBarFlags::REORDERABLE);
        if toggled || bar.added_new && !flags.contains(TabBarFlags::REORDERABLE) {
            bar.tabs.sort_by_key(|tab| tab.order);
        }
        bar.added_new = false;
        bar.flags = flags;
        bar.rect = place.rect;
        bar.is_focused = place.is_focused;
        bar.wants_layout = true;
        bar.previous_frame = bar.frame;
        bar.frame = frame;
        bar.previous_content_height = std::mem::take(&mut bar.content_height);
        bar.count = 0;
        bar.begin_count = 1;
        let rect = bar.rect;
        let border = self.style.tab_bar_border_size;
        self.layout().cursor = vec2(rect.min.x, rect.max.y + spacing);
        if border > 0.0 {
            let [left, right] = place.line;
            let line = Rect::new([left, rect.max.y - border], [right, rect.max.y]);
            let color = self.color(if self.style.tab_underline {
                Col::Border
            } else if place.is_focused {
                Col::TabSelected
            } else {
                Col::TabDimmedSelected
            });
            self.draw_list().rect(line).fill(color);
        }
    }

    pub(crate) fn end_tab_bar(&mut self, id: Id, backup: Vec2) {
        // In case there were no tabs at all.
        self.layout_tab_bar(id);
        let y = self.cursor_pos().y;
        let Some(bar) = self.tab_bars.get_mut(id) else {
            return;
        };
        let bottom = bar.rect.max.y;
        // When the visible tab has just been closed, the next one is only shown in the next
        // frame. What is below should not jump up and down for that.
        let height = if bar.was_visible_submitted || bar.visible.is_none() || bar.is_appearing() {
            bar.content_height = bar.content_height.max(y - bottom);
            bar.content_height
        } else {
            self.repaint.now();
            bar.previous_content_height
        };
        let is_first = bar.begin_count == 1;
        let layout = self.layout();
        if is_first {
            layout.cursor.y = bottom + height;
        } else {
            layout.cursor = backup;
        }
    }

    pub(crate) fn tab_width(&mut self, label: &str, has_button: bool) -> f32 {
        let padding = self.style.frame_padding.x;
        let line_height = self.font.line_height;
        let mut width = self.text_size(visible_label(label)).x + padding * 2.0;
        width += if has_button {
            self.style.item_inner_spacing.x + line_height
        } else {
            self.grid.pixel()
        };
        width.min(line_height * 20.0)
    }

    /// Decides where each tab goes. That is done once per frame, when the first one is submitted.
    ///
    /// Ported from `TabBarLayout`.
    fn layout_tab_bar(&mut self, id: Id) {
        let Some(bar) = self.tab_bars.get_mut(id) else {
            return;
        };
        if !std::mem::take(&mut bar.wants_layout) {
            return;
        }
        let mut bar = std::mem::take(bar);

        let is_narrower = bar.previous_width > bar.rect.width();
        bar.previous_width = bar.rect.width();

        // Those that are gone.
        let mut i = 0;
        while i < bar.tabs.len() {
            let tab = &bar.tabs[i];
            if tab.last_visible < bar.previous_frame || tab.wants_close {
                let id = tab.id;
                bar.tabs.remove(i);
                bar.forget(id);
            } else {
                i += 1;
            }
        }
        // Stable, so that the order within each section stays.
        if !bar.tabs.is_sorted_by_key(|tab| section_of(tab.flags)) {
            bar.tabs.sort_by_key(|tab| section_of(tab.flags));
        }

        let mut scroll_to = None;
        if let Some(next) = bar.next_selected.take() {
            bar.selected = Some(next);
            scroll_to = Some(next);
        }
        if let Some((tab, by)) = bar.reorder.take()
            && bar.apply_reorder(tab, by)
            && bar.selected == Some(tab)
        {
            scroll_to = Some(tab);
        }
        if bar.flags.contains(TabBarFlags::LIST_BUTTON)
            && let Some(chosen) = self.tab_list_button(&mut bar)
        {
            bar.selected = Some(chosen);
            scroll_to = Some(chosen);
        }
        if scroll_to.is_none()
            && let Some(moved) = self.nav.just_moved
            && bar.find(moved.id).is_some()
        {
            scroll_to = Some(moved.id);
        }

        // Labels may have become longer, and the font larger.
        let min_base = self.style.tab_min_width_base;
        for tab in &mut bar.tabs {
            let has_button = tab.has_close_button || tab.flags.contains(TabFlags::UNSAVED_DOCUMENT);
            let width = self.tab_width(&tab.label, has_button);
            tab.content_width = if tab.is_button {
                width
            } else {
                width.max(min_base)
            };
            tab.width = tab.content_width.max(1.0);
        }

        let gap = self.style.item_inner_spacing.x;
        let is_scroll = bar.flags.contains(TabBarFlags::FIT_SCROLL);
        let is_shrink = bar.flags.contains(TabBarFlags::FIT_SHRINK);
        let min_width = if is_scroll || is_shrink {
            1.0
        } else {
            self.style.tab_min_width_shrink
        };
        let measure = |tabs: &[TabState], section: Section, width: &dyn Fn(&TabState) -> f32| {
            let mut count = 0;
            let mut total = 0.0;
            for tab in tabs.iter().filter(|tab| section_of(tab.flags) == section) {
                total += width(tab) + if count > 0 { gap } else { 0.0 };
                count += 1;
            }
            (count, total)
        };
        let sections = [Section::Leading, Section::Central, Section::Trailing];
        let widths = |tabs: &[TabState], width: &dyn Fn(&TabState) -> f32| {
            sections.map(|section| measure(tabs, section, width))
        };
        let current = widths(&bar.tabs, &|tab| tab.width);
        let counts = current.map(|(count, _)| count);
        let spacing_after = [
            if counts[0] > 0 && counts[1] + counts[2] > 0 {
                gap
            } else {
                0.0
            },
            if counts[1] > 0 && counts[2] > 0 {
                gap
            } else {
                0.0
            },
        ];
        let spacing: f32 = spacing_after.iter().sum();
        let sum = |sections: [(usize, f32); 3]| -> f32 {
            sections.iter().map(|(_, width)| width).sum::<f32>() + spacing
        };
        bar.ideal_width = sum(current);

        let narrowest = widths(&bar.tabs, &|tab| tab.width.min(min_width));
        let needed = if is_scroll {
            sum(current)
        } else {
            sum(narrowest)
        };
        if needed > bar.rect.width()
            && bar.tabs.len() > 1
            && !is_shrink
            && !bar.flags.contains(TabBarFlags::NO_SCROLL_BUTTONS)
            && let Some((tab, is_button)) = self.tab_scroll_buttons(&mut bar)
        {
            if !is_button {
                bar.selected = Some(tab);
            }
            scroll_to = Some(tab);
        }
        if scroll_to.is_none() && is_narrower {
            scroll_to = bar.selected;
        }

        // Those in the middle first, and the others only if nothing is left of the middle.
        let sides = current[0].1 + current[2].1 + spacing;
        let has_center = sides < bar.rect.width();
        let excess = if has_center {
            current[1].1 - (bar.rect.width() - sides)
        } else {
            sides - bar.rect.width()
        };
        if excess >= 1.0 && (!is_scroll || !has_center) {
            let shrinks =
                |tab: &TabState| (section_of(tab.flags) == Section::Central) == has_center;
            let mut widths = std::mem::take(&mut self.width_buffer);
            widths.clear();
            widths.extend(
                bar.tabs
                    .iter()
                    .filter(|tab| shrinks(tab))
                    .map(|tab| tab.width),
            );
            shrink_widths(&mut widths, excess, min_width);
            let tabs = bar.tabs.iter_mut().filter(|tab| shrinks(tab));
            for (tab, width) in tabs.zip(&widths) {
                tab.width = self.grid.floor1(*width).max(1.0);
            }
            self.width_buffer = widths;
        }

        let sized = widths(&bar.tabs, &|tab| tab.width);
        bar.all_width = sum(sized);
        let mut offset = 0.0;
        let mut previous = Section::Leading;
        let mut is_first = true;
        for tab in &mut bar.tabs {
            let section = section_of(tab.flags);
            if !is_first {
                offset += gap;
            }
            if section == Section::Trailing && (previous != section || is_first) {
                // At the right edge, or at the end of the others if those are not that long.
                offset = offset.min((bar.rect.width() - sized[2].1).max(0.0));
            }
            tab.offset = offset;
            offset += tab.width;
            previous = section;
            is_first = false;
        }

        // The one selected before, if the selected one is gone.
        let is_there = bar.selected.is_some_and(|id| bar.find(id).is_some());
        if !is_there && !bar.is_appearing() {
            bar.selected = None;
        }
        if bar.selected.is_none() {
            let recent = bar
                .tabs
                .iter()
                .filter(|tab| !tab.is_button)
                .rev()
                .max_by_key(|tab| tab.last_selected);
            if let Some(recent) = recent {
                bar.selected = Some(recent.id);
                scroll_to = bar.selected;
            }
        }
        bar.visible = bar.selected;
        bar.was_visible_submitted = false;
        // Ctrl+Tab shows what a window looks like before it is chosen.
        if let Some(target) = self.nav.windowing.target
            && bar.has(self.windows[target].tab_id)
        {
            bar.visible = Some(self.windows[target].tab_id);
            scroll_to = bar.visible;
        }

        bar.scroll_area = (
            bar.rect.min.x + sized[0].1 + spacing_after[0],
            bar.rect.max.x - sized[2].1 - spacing_after[1],
        );
        self.scroll_tab_bar(&mut bar, scroll_to, sized[0].1);

        // Where it was put.
        let current = self.current_window();
        self.layout().cursor = bar.rect.min;
        let size = vec2(bar.all_width.min(bar.rect.width()), bar.rect.height());
        let baseline = self.frame_baseline();
        self.item_size(size, Some(baseline));
        let layout = &mut self.windows[current].layout;
        layout.ideal_max.x = layout.ideal_max.x.max(bar.rect.min.x + bar.ideal_width);
        if let Some(place) = self.tab_bars.get_mut(id) {
            *place = bar;
        }
    }

    /// Moves the tabs so that the wanted one can be seen, or as far as the mouse wheel is turned.
    fn scroll_tab_bar(&mut self, bar: &mut TabBarState, scroll_to: Option<Id>, leading: f32) {
        let (left, right) = bar.scroll_area;
        let visible = right - left;
        let central = |tab: &TabState| section_of(tab.flags) == Section::Central;
        if let Some(index) = scroll_to.and_then(|id| bar.find(id))
            && central(&bar.tabs[index])
        {
            // A part of the next one shows that there are more.
            let tab = &bar.tabs[index];
            let line_height = self.font.line_height;
            let min_margin = self.style.item_inner_spacing.x;
            let margin = (visible - tab.width).min(line_height).max(min_margin);
            let has = |other: Option<&TabState>| other.is_some_and(central);
            let before = has(index.checked_sub(1).and_then(|at| bar.tabs.get(at)));
            let after = has(bar.tabs.get(index + 1));
            let from = tab.offset - leading - if before { margin } else { 0.0 };
            let to = tab.offset - leading + tab.width + if after { margin } else { 1.0 };
            if bar.scroll_target > from || to - from >= visible {
                bar.scroll_target = from;
            } else if bar.scroll_target < to - visible {
                bar.scroll_target = to - visible;
            }
        } else if bar.max_scroll() > 0.0
            && self.is_mouse_in(bar.rect)
            && self.windows.hovered == Some(self.current_window())
        {
            let (wheel, smooth) = (self.input.wheel(), self.input.smooth_wheel());
            // Only sideways, since the usual direction scrolls the window.
            bar.scroll_target -= wheel.x * visible / 3.0 + smooth.x;
        }
        let max = bar.max_scroll();
        bar.scroll_target = bar.scroll_target.clamp(0.0, max);
        bar.scroll = bar.scroll.clamp(0.0, max);
        if bar.is_appearing() {
            bar.scroll = bar.scroll_target;
        }
        let distance = bar.scroll_target - bar.scroll;
        if distance != 0.0 {
            // A third of a second at most.
            let line_height = self.font.line_height;
            let speed = (70.0 * line_height).max(distance.abs() / 0.3);
            let step = (self.animation_time * speed).min(distance.abs());
            bar.scroll += step.copysign(distance);
            if bar.scroll != bar.scroll_target {
                self.repaint.now();
            }
        }
    }

    /// Ported from `TabBarTabListPopupButton`.
    fn tab_list_button(&mut self, bar: &mut TabBarState) -> Option<Id> {
        let backup = self.cursor_pos();
        let padding = self.style.frame_padding.y;
        self.layout().cursor = bar.rect.min - vec2(padding, 0.0);
        bar.rect.min.x += self.font.line_height + padding;
        let faint = self.style.colors[Col::Text].multiply_alpha(0.5);
        let mut chosen = None;
        let clear = crate::math::Color::TRANSPARENT;
        let text = self.style.colors[Col::Text];
        let cursor_max = self.layout().cursor_max;
        self.with_color(Col::Text, faint, |ui| {
            ui.with_color(Col::Button, clear, |ui| {
                ui.combo("##v", "")
                    .without_preview()
                    .height(ComboHeight::Largest)
                    .show(|ui| {
                        ui.with_color(Col::Text, text, |ui| {
                            for tab in bar.tabs.iter().filter(|tab| !tab.is_button) {
                                let entry = Selectable::new(&tab.label);
                                if entry.selected(bar.selected == Some(tab.id)).show(ui) {
                                    chosen = Some(tab.id);
                                }
                            }
                        });
                    });
            });
        });
        let layout = self.layout();
        layout.cursor = backup;
        layout.cursor_max = cursor_max;
        chosen
    }

    /// Returns the tab to go to, and whether that is only a button.
    ///
    /// Ported from `TabBarScrollingButtons`.
    fn tab_scroll_buttons(&mut self, bar: &mut TabBarState) -> Option<(Id, bool)> {
        let line_height = self.font.line_height;
        let size = vec2(line_height - 2.0, bar.rect.height());
        let width = size.x * 2.0;
        let backup = self.cursor_pos();
        let cursor_max = self.layout().cursor_max;
        let faint = self.style.colors[Col::Text].multiply_alpha(0.5);
        let clear = crate::math::Color::TRANSPARENT;
        let x = (bar.rect.max.x - width).max(bar.rect.min.x);
        let top = bar.rect.min.y;
        let mut direction = 0_isize;
        let flags = ItemFlags::BUTTON_REPEAT | ItemFlags::NO_NAV;
        // Slower than other buttons, since each step is a tab.
        let (delay, interval) = (self.config.repeat_delay, self.config.repeat_interval);
        self.config.repeat_delay = 0.25;
        self.config.repeat_interval = 0.2;
        self.with_color(Col::Text, faint, |ui| {
            ui.with_color(Col::Button, clear, |ui| {
                ui.with_item_flags(flags, true, |ui| {
                    for (name, dir, step) in [("##<", Dir::Left, -1), ("##>", Dir::Right, 1)] {
                        let shift = if step > 0 { size.x } else { 0.0 };
                        ui.layout().cursor = vec2(x + shift, top);
                        if ui.arrow_button_with(name, dir, size, ButtonFlags::ON_CLICK) {
                            direction = step;
                        }
                    }
                });
            });
        });
        self.config.repeat_delay = delay;
        self.config.repeat_interval = interval;
        let layout = self.layout();
        layout.cursor = backup;
        layout.cursor_max = cursor_max;
        bar.rect.max.x -= width + 1.0;

        let selected = bar.selected.and_then(|id| bar.find(id))?;
        if direction == 0 {
            return None;
        }
        // Buttons are passed over, except at the end, where they should be seen at least.
        let mut at = selected;
        while let Some(next) = at
            .checked_add_signed(direction)
            .filter(|next| *next < bar.tabs.len())
        {
            at = next;
            if !bar.tabs[at].is_button {
                break;
            }
        }
        Some((bar.tabs[at].id, bar.tabs[at].is_button))
    }

    /// A tab in a [`tab_bar`](Self::tab_bar).
    pub fn tab<'a>(&mut self, label: &'a str) -> Tab<'_, 'a> {
        Tab {
            ui: self,
            label,
            open: None,
            flags: TabFlags::empty(),
        }
    }

    /// A tab that is only a button. Returns whether it was pressed.
    pub fn tab_button(&mut self, label: &str) -> bool {
        self.tab_button_with(label, TabFlags::empty())
    }

    /// [`tab_button`](Self::tab_button) with options, for example [`TabFlags::TRAILING`].
    pub fn tab_button_with(&mut self, label: &str, flags: TabFlags) -> bool {
        if self.is_skipping() {
            return false;
        }
        self.tab_item(label, None, flags | TabFlags::NO_REORDER, true)
            .is_some_and(|(_, pressed)| pressed)
    }

    /// Takes note that a tab is not there any more. Without this, that is only found out in the
    /// next frame, and the bar shows it until then. Outside of a tab bar, this is about the window
    /// with this name, if it is docked.
    pub fn close_tab(&mut self, label: &str) {
        let id = self.id(label);
        if let Some(bar) = self.tab_bar_stack.last().copied() {
            if let Some(bar) = self.tab_bars.get_mut(bar)
                && let Some(index) = bar.find(id)
            {
                bar.tabs[index].wants_close = true;
                self.repaint.now();
            }
        } else if let Some(window) = self.windows.find(Id::new(label))
            && self.windows[window].dock.is_active
        {
            self.windows[window].dock.wants_close = true;
            self.repaint.now();
        }
    }

    /// Makes room for a docked window. If `is_unsorted`, it is put into its place among others of
    /// that kind once all have been added.
    ///
    /// Ported from `TabBarAddTab`.
    pub(crate) fn add_window_tab(&mut self, bar: Id, window: WindowIdx, is_unsorted: bool) {
        let frame = self.frame_count;
        let state = &self.windows[window];
        let Some(bar) = self.tab_bars.get_mut(bar) else {
            return;
        };
        if bar.has(state.tab_id) {
            return;
        }
        bar.tabs.push(TabState {
            id: state.tab_id,
            label: state.name.clone(),
            flags: TabFlags::empty(),
            is_button: false,
            is_window: true,
            is_unsorted,
            has_close_button: state.has_close_button,
            // Or it would be taken for one that is not there any more.
            last_visible: if bar.was_shown() {
                bar.frame
            } else {
                frame - 1
            },
            last_selected: 0,
            offset: 0.0,
            width: 1.0,
            content_width: 1.0,
            order: 0,
            wants_close: false,
        });
    }

    /// The tab of a docked window. Returns whether that is the one to be seen.
    pub(crate) fn docked_tab(
        &mut self,
        bar: Id,
        window: WindowIdx,
        label: &str,
        open: Option<&mut bool>,
        flags: TabFlags,
    ) -> bool {
        let id = self.windows[window].tab_id;
        self.items.keep_alive(id);
        self.tab_item_in(bar, id, label, open, flags, false, Some(window))
            .is_some_and(|(_, is_visible)| is_visible)
    }

    /// Shows a tab. Returns its ID and whether its content is shown, or, for a button, whether it
    /// was pressed.
    ///
    /// Ported from `TabItemEx`.
    fn tab_item(
        &mut self,
        label: &str,
        open: Option<&mut bool>,
        flags: TabFlags,
        is_button: bool,
    ) -> Option<(Id, bool)> {
        let bar_id = self.tab_bar_stack.last().copied();
        debug_assert!(
            bar_id.is_some(),
            "the tab \"{label}\" is not in a tab bar; use `ui.tab_bar(name).show(...)`"
        );
        let id = self.id(label);
        self.tab_item_in(bar_id?, id, label, open, flags, is_button, None)
    }

    /// `window` is the one that the tab stands for.
    #[expect(clippy::too_many_arguments)]
    fn tab_item_in(
        &mut self,
        bar_id: Id,
        id: Id,
        label: &str,
        open: Option<&mut bool>,
        flags: TabFlags,
        is_button: bool,
        window: Option<WindowIdx>,
    ) -> Option<(Id, bool)> {
        self.layout_tab_bar(bar_id);
        if open.as_deref() == Some(&false) {
            self.item_add_no_nav(Rect::default(), id);
            return Some((id, false));
        }
        let has_button = open.is_some() || flags.contains(TabFlags::UNSAVED_DOCUMENT);
        let content_width = self.tab_width(label, has_button);
        let frame = self.frame_count;
        let bar = self.tab_bars.get_mut(bar_id)?;

        let mut is_new = false;
        let index = bar.find(id).unwrap_or_else(|| {
            is_new = true;
            bar.added_new = true;
            bar.tabs.push(TabState {
                id,
                label: String::new(),
                flags,
                is_button,
                is_window: window.is_some(),
                is_unsorted: false,
                has_close_button: open.is_some(),
                last_visible: 0,
                last_selected: 0,
                offset: 0.0,
                width: content_width.max(1.0),
                content_width,
                order: 0,
                wants_close: false,
            });
            bar.tabs.len() - 1
        });
        let is_bar_appearing = bar.is_appearing();
        let order = bar.count;
        bar.count += 1;
        let tab = &mut bar.tabs[index];
        let is_appearing = tab.last_visible + 1 < frame;
        let just_unsaved = flags.contains(TabFlags::UNSAVED_DOCUMENT)
            && !tab.flags.contains(TabFlags::UNSAVED_DOCUMENT);
        if tab.label != label {
            label.clone_into(&mut tab.label);
        }
        tab.flags = flags;
        tab.is_button = is_button;
        tab.has_close_button = open.is_some();
        tab.last_visible = frame;
        tab.order = order;
        let (offset, width) = (tab.offset, tab.width);

        if !is_button {
            let is_wanted = flags.contains(TabFlags::SELECT) && bar.selected != Some(id);
            let selects_new = is_appearing
                && bar.flags.contains(TabBarFlags::AUTO_SELECT_NEW_TABS)
                && bar.next_selected.is_none()
                && (!is_bar_appearing || bar.selected.is_none());
            if is_wanted || selects_new {
                bar.next_selected = Some(id);
                self.repaint.now();
            }
            // In the first frame, the first one, so that the bar does not appear empty.
            if bar.visible.is_none()
                && bar.selected.is_none()
                && is_bar_appearing
                && bar.tabs.len() == 1
                && !bar.flags.contains(TabBarFlags::AUTO_SELECT_NEW_TABS)
            {
                bar.visible = Some(id);
            }
        }
        let is_visible = bar.visible == Some(id);
        bar.was_visible_submitted |= is_visible;
        if bar.selected == Some(id) {
            bar.tabs[index].last_selected = frame;
        }
        // Its place is only known in the next frame.
        if is_appearing && (!is_bar_appearing || is_new) {
            self.repaint.now();
            self.item_add_no_nav(Rect::default(), id);
            return Some((id, is_visible && !is_button));
        }

        let is_central = section_of(flags) == Section::Central;
        let scroll = if is_central { bar.scroll } else { 0.0 };
        let (bar_rect, bar_flags, is_focused) = (bar.rect, bar.flags, bar.is_focused);
        let area = bar.scroll_area;
        let pos = bar_rect.min + vec2(self.grid.round1(offset - scroll), 0.0);
        let rect = Rect::from_min_size(pos, [width, bar_rect.height()]);
        let clip = if is_central && (rect.min.x < area.0 || rect.max.x > area.1) {
            Rect::new([area.0, rect.min.y], [area.1.max(area.0), rect.max.y])
        } else {
            Rect::EVERYTHING
        };

        let backup = (self.layout().cursor, self.layout().cursor_max);
        let shown = TabItem {
            id,
            rect,
            flags,
            is_button,
            is_visible,
            is_focused,
            window,
            is_cut: false,
            shows_dot: flags.contains(TabFlags::UNSAVED_DOCUMENT) && !just_unsaved,
        };
        let pressed = self.with_clip_rect(clip, |ui| {
            ui.tab_header(bar_id, shown, label, open, bar_flags, is_appearing)
        });
        let layout = self.layout();
        (layout.cursor, layout.cursor_max) = backup;
        Some((id, if is_button { pressed } else { is_visible }))
    }

    fn tab_header(
        &mut self,
        bar_id: Id,
        tab: TabItem,
        label: &str,
        open: Option<&mut bool>,
        bar_flags: TabBarFlags,
        is_appearing: bool,
    ) -> bool {
        let (id, rect) = (tab.id, tab.rect);
        if !self.item_add(rect, Some(id)) {
            return false;
        }
        let mut flags = if tab.is_button {
            ButtonFlags::ON_CLICK_RELEASE
        } else {
            ButtonFlags::ON_CLICK
        };
        flags |= ButtonFlags::ALLOW_OVERLAP | ButtonFlags::ON_DRAG_HOLD;
        let button = self.button_behavior(rect, id, flags);
        let mut selects = button.pressed && !tab.is_button;

        if let Some(window) = tab.window
            && button.held
            && self.items.active == Some(id)
            && self.items.active_just_activated
        {
            // So that it does not lose the mouse when the window gets the focus.
            self.items.active_window = Some(window);
        }
        if let Some(window) = tab.window.filter(|&window| self.is_alone_in_node(window)) {
            if button.held && self.input.was_dragged_past(MouseButton::Left, 0.0) {
                self.start_moving_window(window, true);
            }
        } else if button.held
            && !is_appearing
            && self.input.is_mouse_dragging(MouseButton::Left)
            && let Some(window) = tab.window
            && self.pulls_out_tab(bar_id, tab)
        {
            self.pull_out_tab(window, rect);
        } else if button.held
            && !is_appearing
            && !self.drag_drop.is_active()
            && bar_flags.contains(TabBarFlags::REORDERABLE)
            && self.input.is_mouse_dragging(MouseButton::Left)
            && let Some(mouse) = self.input.mouse_pos()
        {
            // A wider tab moves to the other side of the mouse, so its direction counts as well.
            let moved = self.input.mouse_delta().x;
            let crosses =
                moved < 0.0 && mouse.x < rect.min.x || moved > 0.0 && mouse.x > rect.max.x;
            let spacing = self.style.item_inner_spacing.x;
            if crosses
                && let Some(bar) = self.tab_bars.get_mut(bar_id)
                && let Some(index) = bar.find(id)
                && let Some(by) = bar.reorder_to(index, mouse.x, spacing)
            {
                bar.reorder = Some((id, by));
                self.repaint.now();
            }
        }

        let idle = match (tab.is_visible, tab.is_focused) {
            (true, true) => Col::TabSelected,
            (true, false) => Col::TabDimmedSelected,
            (false, true) => Col::Tab,
            (false, false) => Col::TabDimmed,
        };
        let is_used = button.held || button.hovered;
        let colors = [idle, Col::TabHovered, Col::TabHovered].map(|col| self.color(col));
        let color = self.level_color(id, is_used.into(), colors);
        self.draw_tab(rect, tab.is_button, color);
        let has_line =
            self.style.tab_underline || bar_flags.contains(TabBarFlags::SELECTED_OVERLINE);
        if tab.is_visible && has_line {
            let color = self.color(if tab.is_focused {
                Col::TabSelectedOverline
            } else {
                Col::TabDimmedSelectedOverline
            });
            if self.style.tab_underline {
                self.draw_tab_underline(bar_id, tab, color);
            } else {
                self.draw_tab_overline(rect, color);
            }
        }
        self.draw_nav_cursor(rect, id);

        // The right mouse button selects it as well, since a context menu may follow.
        if !tab.is_button
            && self.item_hovered_now(HoveredFlags::WHEN_BLOCKED_BY_POPUP)
            && (self.input.is_mouse_clicked(MouseButton::Right)
                || self.input.is_mouse_released(MouseButton::Right))
        {
            selects = true;
        }
        if selects
            && let Some(bar) = self.tab_bars.get_mut(bar_id)
            && bar.selected != Some(id)
        {
            bar.next_selected = Some(id);
            self.repaint.now();
        }

        let last = self.items.last;
        let mut tab = tab;
        if bar_flags.contains(TabBarFlags::NO_CLOSE_WITH_MIDDLE_BUTTON) {
            tab.flags |= TabFlags::NO_CLOSE_WITH_MIDDLE_BUTTON;
        }
        let is_closed = self.tab_label(&mut tab, label, open.is_some());
        self.items.last = last;
        if tab.window.is_some() && (button.hovered || self.items.hovered == Some(id.part("#CLOSE")))
        {
            // The question will be asked from inside the window.
            self.items.last.status |= ItemStatus::HOVERED_WINDOW;
        }
        if is_closed && let Some(open) = open {
            *open = false;
            self.close_tab_by_user(bar_id, id);
        }
        if tab.is_cut
            && self.items.hovered == Some(id)
            && !button.held
            && !bar_flags.contains(TabBarFlags::NO_TOOLTIP)
            && !tab.flags.contains(TabFlags::NO_TOOLTIP)
        {
            self.item_tooltip(visible_label(label));
        }
        button.pressed
    }

    /// Whether a tab was dragged so far that its window leaves the tab bar, instead of only going
    /// to another place in it.
    fn pulls_out_tab(&self, bar: Id, tab: TabItem) -> bool {
        let (Some(bar), Some(mouse), Some(window)) =
            (self.tab_bars.get(bar), self.input.mouse_pos(), tab.window)
        else {
            return false;
        };
        if self.drag_drop.is_active() || !self.can_undock_by_tab(window) {
            return false;
        }
        let (rect, size) = (tab.rect, self.font.line_height);
        // Sideways, the hand does not stay at the same height.
        let sideways = self.input.mouse_drag_delta(MouseButton::Left).x.abs();
        let slack = ((sideways - size * 2.0) * 0.2).clamp(0.0, size * 4.0);
        let vertical = (rect.min.y - mouse.y).max(mouse.y - rect.max.y);
        let at = bar.find(tab.id);
        let threshold = size * 2.2;
        vertical >= size * 1.5 + slack
            || at == Some(0) && rect.min.x - mouse.x > threshold
            || at.map(|at| at + 1) == Some(bar.tabs.len()) && mouse.x - rect.max.x > threshold
    }

    /// The window comes along with the mouse, starting with the next frame.
    fn pull_out_tab(&mut self, window: WindowIdx, rect: Rect) {
        let offset = self.items.active_click_offset;
        self.queue_undock_window(window);
        self.set_active_id_in(self.windows[window].move_id, window);
        let state = &self.windows[window];
        let offset = offset + rect.min - state.pos;
        let size = state.dock.floating_size.unwrap_or(state.full_size);
        self.items.active_click_offset = self.limit_grab(offset, size);
        self.items.active_survives_focus_loss = true;
        self.items.active_uses_keyboard = true;
        self.windows.moving = Some(window);
    }

    /// Ported from `TabBarCloseTab`.
    pub(crate) fn close_tab_by_user(&mut self, bar: Id, id: Id) {
        let Some(bar) = self.tab_bars.get_mut(bar) else {
            return;
        };
        let Some(index) = bar.find(id) else {
            return;
        };
        self.repaint.now();
        let tab = &mut bar.tabs[index];
        if tab
            .flags
            .intersects(TabFlags::UNSAVED_DOCUMENT | TabFlags::MAY_STAY_OPEN)
        {
            // The application will ask, and it should be clear what about.
            if bar.visible != Some(id) {
                bar.next_selected = Some(id);
            }
            return;
        }
        tab.wants_close = true;
        if bar.visible == Some(id) {
            tab.last_visible = 0;
            bar.selected = None;
            bar.next_selected = None;
        }
    }

    /// Ported from `TabItemBackground`.
    pub(crate) fn draw_tab(&mut self, rect: Rect, is_button: bool, color: crate::math::Color) {
        let style = &self.style;
        let rounding = if is_button {
            style.frame_rounding
        } else {
            style.tab_rounding
        };
        let rounding = rounding.min(rect.width() * 0.5 - 1.0).max(0.0);
        let border = style.tab_border_size;
        // A little lower than the title bar above it.
        let top = rect.min.y + self.grid.length(1.0);
        let bottom = rect.max.y - style.tab_bar_border_size;
        let shape = Rect::new([rect.min.x, top], [rect.max.x, bottom]);
        self.draw_list()
            .rect(shape)
            .rounding(rounding)
            .corners(Corners::TOP)
            .fill(color);
        if border > 0.0 {
            let color = self.color(Col::Border);
            // The middle of the stroke, which stays inside.
            let line = shape.expand([-border * 0.5, -border * 0.5]);
            let rounding = inner_rounding(rounding, border * 0.5);
            let mut p = self.draw_list();
            let mut path = p.path();
            path.line_to([line.min.x, bottom]);
            path.arc_to_fast(line.min + Vec2::splat(rounding), rounding, 6, 9);
            path.arc_to_fast(
                [line.max.x - rounding, line.min.y + rounding],
                rounding,
                9,
                12,
            );
            path.line_to([line.max.x, bottom]);
            path.stroke(color, border);
        }
    }

    /// The line below the selected tab. When another tab is selected, it goes there.
    fn draw_tab_underline(&mut self, bar_id: Id, tab: TabItem, color: crate::math::Color) {
        let size = self.style.tab_bar_overline_size;
        let Some(bar) = self.tab_bars.get_mut(bar_id) else {
            return;
        };
        let start = bar.rect.min.x;
        let place = [tab.rect.min.x - start, tab.rect.max.x - start];
        let line_id = bar_id.part("##Line");
        let was_elsewhere = bar.line.tab.is_some_and(|other| other != tab.id);
        let duration = self.style.toggle_duration;
        if was_elsewhere && !bar.is_appearing() && duration > 0.0 {
            bar.line.from = bar.line.at;
            self.animations.restart(line_id, 0.0, self.frame_count);
        }
        let from = bar.line.from;
        bar.line.tab = Some(tab.id);
        let moved = self.switch_value(line_id, 1.0, duration);
        let at = [0, 1].map(|i| from[i] + (place[i] - from[i]) * moved);
        if let Some(bar) = self.tab_bars.get_mut(bar_id) {
            bar.line.at = at;
        }
        let bottom = tab.rect.max.y;
        let line = Rect::new([start + at[0], bottom - size], [start + at[1], bottom]);
        self.draw_list().rect(line).fill(color);
    }

    fn draw_tab_overline(&mut self, rect: Rect, color: crate::math::Color) {
        let size = self.style.tab_bar_overline_size;
        if size <= 0.0 {
            return;
        }
        let rounding = self
            .style
            .tab_rounding
            .min(rect.width() * 0.5 - 1.0)
            .max(0.0);
        let y = rect.min.y + size * 0.5;
        let mut p = self.draw_list();
        if rounding > 0.0 {
            let mut path = p.path();
            path.arc_to_fast([rect.min.x + rounding, y + rounding], rounding, 7, 9);
            path.arc_to_fast([rect.max.x - rounding, y + rounding], rounding, 9, 11);
            path.stroke(color, size);
        } else {
            p.rect(Rect::new(rect.min, [rect.max.x, rect.min.y + size]))
                .fill(color);
        }
    }

    /// The label, and a button or a dot next to it. Returns whether the tab was closed.
    ///
    /// Ported from `TabItemLabelAndCloseButton`.
    fn tab_label(&mut self, tab: &mut TabItem, label: &str, can_close: bool) -> bool {
        let (rect, id) = (tab.rect, tab.id);
        let label = visible_label(label);
        let label_size = self.text_size(label);
        let padding = self.style.frame_padding;
        if rect.width() <= 1.0 {
            return false;
        }
        let size = self.font.line_height;
        let mut right = rect.max.x - padding.x;
        tab.is_cut = rect.min.x + padding.x + label_size.x > right;
        let button_pos = vec2(
            (rect.max.x - padding.x - size).max(rect.min.x),
            rect.min.y + padding.y,
        );

        // Not in all tabs all the time, or there would be hardly any space for labels.
        let close_id = id.part("#CLOSE");
        let is_over = self.items.hovered == Some(id)
            || self.items.hovered == Some(close_id)
            || self.items.hovered_previous == Some(close_id)
            || self.items.active == Some(id)
            || self.items.active == Some(close_id);
        let min_width = if tab.is_visible {
            self.style.tab_close_button_min_width_selected
        } else {
            self.style.tab_close_button_min_width_unselected
        };
        let shows_button = can_close
            && if min_width < 0.0 {
                true
            } else if min_width == f32::MAX {
                tab.is_visible
            } else {
                is_over && rect.width() >= size.max(min_width)
            };
        // The dot makes way for the button when the mouse is there.
        let shows_dot =
            tab.shows_dot && button_pos.x + size <= rect.max.x && !(shows_button && is_over);

        let mut is_closed = false;
        if shows_dot {
            let color = self.color(Col::UnsavedMarker);
            let center = button_pos + Vec2::splat(size * 0.5);
            self.draw_list().bullet(center, size, color);
        } else if shows_button {
            is_closed = self.with_item_flags(ItemFlags::NO_NAV, true, |ui| {
                ui.close_button(close_id, button_pos)
            });
        }
        if can_close
            && is_over
            && !tab.flags.contains(TabFlags::NO_CLOSE_WITH_MIDDLE_BUTTON)
            && self.input.is_mouse_clicked(MouseButton::Middle)
        {
            is_closed = true;
        }
        if shows_button || shows_dot {
            right = button_pos.x - self.style.item_inner_spacing.x * 0.5;
        }
        let pos = rect.min + padding;
        self.mark_next_text("/", "\\");
        let is_marked = tab.is_visible || is_over || tab.is_button;
        let color = if is_marked { Col::Text } else { Col::TabText };
        let color = self.style.colors[color];
        self.with_color(Col::Text, color, |ui| {
            ui.draw_text_ellipsis(pos, right.max(pos.x), label, label_size);
        });
        is_closed
    }
}

/// A tab while it is shown.
#[derive(Clone, Copy, Debug)]
struct TabItem {
    id: Id,
    rect: Rect,
    flags: TabFlags,
    is_button: bool,
    is_visible: bool,
    is_focused: bool,
    window: Option<WindowIdx>,
    /// The label does not fit.
    is_cut: bool,
    shows_dot: bool,
}

/// A tab about to be shown. See [`Ui::tab`].
#[must_use = "a tab is not shown until `show` is called"]
#[derive(Debug)]
pub struct Tab<'u, 'a> {
    ui: &'u mut Ui,
    label: &'a str,
    open: Option<&'a mut bool>,
    flags: TabFlags,
}

impl<'a> Tab<'_, 'a> {
    /// Adds a button that sets `open` to false. While that is false, the tab is not shown.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: TabFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Selects it now, if this is true.
    pub fn select(mut self, select: bool) -> Self {
        self.flags.set(TabFlags::SELECT, select);
        self
    }

    /// Whether there is a dot next to the label.
    pub fn unsaved(mut self, unsaved: bool) -> Self {
        self.flags.set(TabFlags::UNSAVED_DOCUMENT, unsaved);
        self
    }

    /// Shows the tab, and what `content` adds if it is the selected one. Returns the result of
    /// `content`. After that, [`Ui::item`] is about the tab itself.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let Self {
            ui,
            label,
            open,
            flags,
        } = self;
        if ui.is_skipping() {
            return None;
        }
        let (id, is_visible) = ui.tab_item(label, open, flags, false)?;
        if !is_visible {
            return None;
        }
        let last = ui.items.last;
        let result = ui.with_raw_id(id, content);
        ui.items.last = last;
        ui.items.last.status -= ItemStatus::HOVERED_WINDOW;
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shrunk(widths: &[f32], excess: f32, min: f32) -> Vec<f32> {
        let mut widths = widths.to_vec();
        shrink_widths(&mut widths, excess, min);
        widths
    }

    #[test]
    fn the_widest_tabs_shrink_first() {
        assert_eq!(shrunk(&[100.0, 50.0], 30.0, 1.0), [70.0, 50.0]);
        assert_eq!(shrunk(&[100.0, 50.0], 70.0, 1.0), [40.0, 40.0]);
        assert_eq!(shrunk(&[100.0, 80.0, 20.0], 50.0, 1.0), [65.0, 65.0, 20.0]);
        assert_eq!(shrunk(&[40.0; 3], 30.0, 1.0), [30.0; 3]);
        let widths = shrunk(&[300.0, 200.0, 100.0, 50.0, 10.0], 420.0, 1.0);
        assert!(
            (widths.iter().sum::<f32>() - 240.0).abs() < 0.1,
            "{widths:?}"
        );
    }

    #[test]
    fn tabs_do_not_get_narrower_than_the_limit() {
        assert_eq!(
            shrunk(&[100.0, 90.0, 30.0], 150.0, 60.0),
            [60.0, 60.0, 30.0]
        );
    }

    fn bar(tabs: &[(f32, TabFlags)]) -> TabBarState {
        let mut offset = 0.0;
        let tabs = tabs.iter().enumerate().map(|(i, &(width, flags))| {
            let tab = TabState {
                id: Id::new(&i.to_string()),
                label: i.to_string(),
                flags,
                is_button: false,
                is_window: false,
                is_unsorted: false,
                has_close_button: false,
                last_visible: 1,
                last_selected: 0,
                offset,
                width,
                content_width: width,
                order: i,
                wants_close: false,
            };
            offset += width + 4.0;
            tab
        });
        TabBarState {
            tabs: tabs.collect(),
            rect: Rect::from_min_size([0.0, 0.0], [500.0, 20.0]),
            ..TabBarState::default()
        }
    }

    fn order(bar: &TabBarState) -> String {
        bar.tabs.iter().map(|tab| tab.label.as_str()).collect()
    }

    #[test]
    fn dragging_a_tab_moves_the_others() {
        let mut bar = bar(&[(50.0, TabFlags::empty()); 4]);
        assert_eq!(bar.reorder_to(0, 130.0, 4.0), Some(2));
        assert_eq!(bar.reorder_to(3, 60.0, 4.0), Some(-2));
        assert_eq!(bar.reorder_to(1, 60.0, 4.0), None);
        assert!(bar.apply_reorder(Id::new("0"), 2));
        assert_eq!(order(&bar), "1203");
        assert!(bar.apply_reorder(Id::new("3"), -2));
        assert_eq!(order(&bar), "1320");
        assert!(!bar.apply_reorder(Id::new("0"), 1));
    }

    #[test]
    fn some_tabs_stay_in_their_place() {
        let fixed = TabFlags::NO_REORDER;
        let mut bar = bar(&[
            (50.0, TabFlags::LEADING),
            (50.0, TabFlags::empty()),
            (50.0, fixed),
            (50.0, TabFlags::empty()),
        ]);
        assert_eq!(bar.reorder_to(1, 0.0, 4.0), None);
        assert_eq!(bar.reorder_to(3, 60.0, 4.0), None);
        assert!(!bar.apply_reorder(Id::new("1"), 1));
        assert_eq!(order(&bar), "0123");
    }
}
