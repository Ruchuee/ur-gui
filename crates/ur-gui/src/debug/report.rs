//! What a part of ur-gui tells the debug window about itself.

use super::HIGHLIGHT;
use crate::id::Id;
use crate::math::{Rect, Vec2};
use crate::style::Col;
use crate::viewport::ViewportId;
use crate::{HoveredFlags, TreeNode, TreeNodeFlags, Ui};

/// A line of text, and what is below it. It is made anew in every frame in which it is shown, and does
/// not borrow anything, so that the window can be drawn while looking at it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Entry {
    text: String,
    /// It is not in use.
    is_dimmed: bool,
    /// Something is about it right now.
    is_selected: bool,
    /// Marked while the mouse is over the line.
    area: Option<(ViewportId, Rect)>,
    children: Vec<Self>,
}

impl Entry {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn dimmed(mut self, is_dimmed: bool) -> Self {
        self.is_dimmed = is_dimmed;
        self
    }

    pub fn selected(mut self, is_selected: bool) -> Self {
        self.is_selected = is_selected;
        self
    }

    /// Where it is on the screen.
    pub fn area(mut self, viewport: Option<ViewportId>, rect: Rect) -> Self {
        self.area = viewport.map(|viewport| (viewport, rect));
        self
    }

    /// Adds a line below it.
    pub fn line(&mut self, text: impl Into<String>) -> &mut Self {
        self.push(Self::new(text))
    }

    pub fn push(&mut self, child: Self) -> &mut Self {
        self.children.push(child);
        self
    }

    /// Only what is below it.
    pub fn into_children(self) -> Vec<Self> {
        self.children
    }

    /// Adds several entries with a common name, which says how many they are.
    pub fn group(&mut self, name: &str, entries: impl IntoIterator<Item = Self>) -> &mut Self {
        let entries: Vec<_> = entries.into_iter().collect();
        let mut group = Self::new(format!("{name} ({})", entries.len()));
        group.children = entries;
        self.push(group)
    }
}

/// The first ID in a text.
fn find_id(text: &str) -> Option<Id> {
    let (_, rest) = text.split_once("0x")?;
    let digits = rest.get(..8)?;
    Id::from_raw(u32::from_str_radix(digits, 16).ok()?)
}

impl Ui {
    /// Shows entries as a tree. `is_open` is for those of the first level.
    pub(super) fn show_entries(&mut self, entries: &[Entry], is_open: bool) {
        for (i, entry) in entries.iter().enumerate() {
            let show = |ui: &mut Self| {
                let node = TreeNode::new("##entry")
                    .text(&entry.text)
                    .selected(entry.is_selected)
                    .default_open(is_open)
                    .flags(TreeNodeFlags::SPAN_AVAILABLE_WIDTH);
                if entry.children.is_empty() {
                    node.flags(TreeNodeFlags::BULLET).leaf().show(ui, |_| {});
                } else {
                    node.show(ui, |ui| ui.show_entries(&entry.children, false));
                }
            };
            self.with_id(i, |ui| {
                if entry.is_dimmed {
                    let color = ui.color(Col::TextDisabled);
                    ui.with_color(Col::Text, color, show);
                } else {
                    show(ui);
                }
                ui.mark_entry(entry);
            });
        }
    }

    /// Marks what an entry is about while the mouse is over it.
    fn mark_entry(&mut self, entry: &Entry) {
        if !self.item_hovered(HoveredFlags::empty()) {
            return;
        }
        if let Some((viewport, rect)) = entry.area
            && self.viewports.get(viewport).is_some()
        {
            self.foreground_of(viewport)
                .rect(rect.expand(Vec2::splat(1.0)))
                .stroke(HIGHLIGHT, 2.0);
        } else if let Some(id) = find_id(&entry.text) {
            self.locate_item(id);
        }
    }

    /// Text that marks the item whose ID is in it while the mouse is over it.
    ///
    /// Ported from `DebugTextUnformattedWithLocateItem`.
    pub(super) fn text_with_id(&mut self, text: &str) {
        self.text(text);
        if self.item_hovered(HoveredFlags::empty())
            && let Some(id) = find_id(text)
        {
            self.locate_item(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_found_in_text() {
        let id = Id::new("x");
        let text = format!("item {} is active", super::super::shown_id(Some(id)));
        assert_eq!(find_id(&text), Some(id));
        assert_eq!(find_id("0x12"), None);
        assert_eq!(find_id("0x00000000"), None);
        assert_eq!(find_id("nothing"), None);
    }
}
