//! What the debug window shows of windows.
//!
//! Ported from `DebugNodeWindow` in `imgui.cpp`.

use super::{WindowIdx, WindowState, Windows};
use crate::debug::{Entry, shown_flags, shown_id, shown_rect, shown_vec};
use crate::math::Rect;

/// A rectangle of a window that can be drawn over all windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WindowRect {
    Outer,
    OuterClipped,
    Inner,
    InnerClip,
    #[default]
    Work,
    Content,
    IdealContent,
    ContentRegion,
}

impl WindowRect {
    pub const ALL: [(&'static str, Self); 8] = [
        ("Outer", Self::Outer),
        ("Outer, clipped", Self::OuterClipped),
        ("Inner", Self::Inner),
        ("Inner, clipped", Self::InnerClip),
        ("Work", Self::Work),
        ("Content", Self::Content),
        ("Ideal content", Self::IdealContent),
        ("Content region", Self::ContentRegion),
    ];
}

impl WindowState {
    pub fn rect_of_kind(&self, kind: WindowRect) -> Rect {
        let content = self.inner_rect.min - self.scroll + self.padding;
        match kind {
            WindowRect::Outer => self.rect(),
            WindowRect::OuterClipped => self.outer_clipped,
            WindowRect::Inner => self.inner_rect,
            WindowRect::InnerClip => self.inner_clip,
            WindowRect::Work => self.work_rect,
            WindowRect::Content => Rect::from_min_size(content, self.content_size),
            WindowRect::IdealContent => Rect::from_min_size(content, self.ideal_content_size),
            WindowRect::ContentRegion => self.content_region,
        }
    }
}

impl Windows {
    /// Its name in quotation marks, or "none".
    pub fn name_of(&self, idx: Option<WindowIdx>) -> String {
        idx.map_or_else(|| "none".into(), |idx| format!("{:?}", self[idx].name))
    }

    /// `with_children` also lists the child windows, with all that is known about them.
    fn describe(&self, idx: WindowIdx, with_children: bool) -> Entry {
        let window = &self[idx];
        let state = if window.was_active { "" } else { ", not shown" };
        let mut entry = Entry::new(format!(
            "{:?} {}{state}",
            window.name,
            shown_id(Some(window.id))
        ))
        .dimmed(!window.was_active)
        .selected(self.focused == Some(idx))
        .area(window.viewport.filter(|_| window.was_active), window.rect());

        entry.line(format!(
            "At {}, size {} (in full {}), content {} (ideally {})",
            shown_vec(window.pos),
            shown_vec(window.size),
            shown_vec(window.full_size),
            shown_vec(window.content_size),
            shown_vec(window.ideal_content_size)
        ));
        entry.line(format!(
            "{:?}, begun as number {}, {} times",
            window.role, window.begin_order, window.begin_count
        ));
        entry.line(format!("Flags: {}", shown_flags(window.flags)));
        if window.is_child {
            entry.line(format!("As a child: {}", shown_flags(window.child_flags)));
        }
        entry.line(format!(
            "Scrolled to {} of {}, scrollbars: {}",
            shown_vec(window.scroll),
            shown_vec(window.scroll_max),
            match window.has_scrollbar {
                [false, false] => "none",
                [true, false] => "horizontal",
                [false, true] => "vertical",
                [true, true] => "both",
            }
        ));
        let states = [
            (window.active, "active"),
            (window.appearing, "appearing"),
            (window.hidden, "hidden"),
            (window.collapsed, "collapsed"),
            (window.skip_items, "skips items"),
            (window.write_accessed, "has items"),
            (window.is_compacted, "memory freed"),
        ];
        let states: Vec<_> = states.iter().filter(|s| s.0).map(|s| s.1).collect();
        entry.line(format!(
            "State: {}, waits for {} frames and {} to be measured",
            states.join(", "),
            window.hidden_frames_skip,
            window.hidden_frames_measure
        ));
        for (layer, name) in ["content", "menu bar"].into_iter().enumerate() {
            entry.line(format!(
                "Focus in the {name}: {} at {}",
                shown_id(window.nav.last_ids[layer]),
                shown_rect(window.nav.rects[layer])
            ));
        }
        entry.line(format!(
            "Last focused child: {}",
            self.name_of(window.last_focused_child)
        ));
        entry.line(format!(
            "Viewport: {:?}{}, monitor {:?}, {} pixels per unit",
            window.viewport,
            if window.owns_viewport {
                " of its own"
            } else {
                ""
            },
            window.monitor,
            window.grid.density()
        ));
        entry.line(format!(
            "Docked in {}{}{}",
            shown_id(window.dock.id),
            if window.dock.is_active {
                ", in place"
            } else {
                ""
            },
            if window.dock.is_tab_visible {
                ", in front"
            } else {
                ""
            }
        ));
        entry.line(format!(
            "Parent: {}, root: {}, with docking: {}, begun in: {}",
            self.name_of(window.parent),
            self.name_of(Some(window.root)),
            self.name_of(Some(window.dock_root)),
            self.name_of(window.opener)
        ));
        let mut rects = Entry::new("Rectangles");
        for (name, kind) in WindowRect::ALL {
            let rect = window.rect_of_kind(kind);
            rects.push(
                Entry::new(format!("{name}: {}", shown_rect(rect)))
                    .area(window.viewport.filter(|_| window.was_active), rect),
            );
        }
        entry.push(rects);
        let children = &window.layout.children;
        if with_children && !children.is_empty() {
            let children = children.iter().map(|&child| self.describe(child, true));
            entry.group("Children", children);
        }
        entry
    }

    /// All windows, in several orders.
    pub fn describe_all(&self) -> Vec<Entry> {
        let mut all = Entry::default();
        // The one in front first.
        let shown = self.display_order.iter().rev();
        all.group(
            "By display order",
            shown.map(|&idx| self.describe(idx, true)),
        );
        let focused = self.focus_order.iter().rev();
        all.group("By focus", focused.map(|&idx| self.describe(idx, false)));
        let mut begun: Vec<_> = self.display_order.clone();
        begun.retain(|&idx| self[idx].was_active);
        begun.sort_by_key(|&idx| self[idx].begin_order);
        all.group(
            "By the order of code",
            begun.into_iter().map(|idx| self.describe(idx, false)),
        );
        all.into_children()
    }

    /// What the mouse and the focus are about.
    pub fn describe_state(&self) -> Entry {
        let mut entry = Entry::new("Windows");
        entry.line(format!("Under the mouse: {}", self.name_of(self.hovered)));
        entry.line(format!("With the focus: {}", self.name_of(self.focused)));
        entry.line(format!("Being moved: {}", self.name_of(self.moving)));
        entry.group(
            "The way from the focus to the outside",
            self.focus_path
                .iter()
                .map(|&id| Entry::new(shown_id(Some(id)))),
        );
        entry
    }
}
