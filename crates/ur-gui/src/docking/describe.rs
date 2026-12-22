//! What the debug window shows of dock nodes.
//!
//! Ported from `DebugNodeDockNode` in `imgui.cpp`.

use super::{Axis, Docking};
use crate::debug::{Entry, shown_flags, shown_id, shown_vec};
use crate::id::Id;
use crate::math::Rect;
use crate::viewport::ViewportId;
use crate::window::Windows;

impl Docking {
    /// All trees of nodes.
    pub fn describe(&self, windows: &Windows, frame: u64) -> Vec<Entry> {
        let roots = self.nodes.iter().filter(|(_, node)| node.parent.is_none());
        roots
            .map(|(id, _)| self.describe_node(id, windows, frame))
            .collect()
    }

    fn describe_node(&self, id: Id, windows: &Windows, frame: u64) -> Entry {
        let node = &self[id];
        let name = |idx| {
            let window: &crate::window::WindowState = &windows[idx];
            format!("{:?}", window.name)
        };
        let is_alive = node.last_alive + 1 >= frame;
        let is_shown = node.last_active + 1 >= frame;
        let kind = match node.axis {
            Some(Axis::X) => "side by side".to_owned(),
            Some(Axis::Y) => "above each other".to_owned(),
            None => format!("{} windows", node.windows.len()),
        };
        let roles = [
            (node.is_space, ", a dock space"),
            (node.is_center, ", the center"),
            (!is_alive, ", not in use"),
        ];
        let roles: String = roles.iter().filter(|r| r.0).map(|r| r.1).collect();
        let viewport = node.host.and_then(|idx| windows[idx].viewport);
        let mut entry = Entry::new(format!("{} {kind}{roles}", shown_id(Some(id))))
            .dimmed(!is_alive)
            .area(
                viewport.filter(|_| is_shown),
                Rect::from_min_size(node.pos, node.size),
            );
        entry.line(format!(
            "At {}, size {}, wanted {}",
            shown_vec(node.pos),
            shown_vec(node.size),
            shown_vec(node.wanted_size)
        ));
        entry.line(format!(
            "Drawn in {}, in front: {}",
            node.host.map_or_else(|| "none".into(), name),
            node.visible_window.map_or_else(|| "none".into(), name)
        ));
        entry.line(format!(
            "Selected tab: {}, last focused node: {}",
            shown_id(node.selected_tab),
            shown_id(node.last_focused)
        ));
        entry.line(format!(
            "Flags: {}, of its windows: {}, of the tree: {}",
            shown_flags(node.local_flags),
            shown_flags(node.window_flags),
            shown_flags(node.shared_flags)
        ));
        if !node.windows.is_empty() {
            let shown = node.windows.iter().map(|&idx| Entry::new(name(idx)));
            entry.group("Windows", shown);
        }
        for child in node.children.into_iter().flatten() {
            entry.push(self.describe_node(child, windows, frame));
        }
        entry
    }

    /// The node at a position that has no others in it, and how deep it is in its tree.
    pub fn node_at(
        &self,
        pos: crate::math::Vec2,
        viewport: ViewportId,
        windows: &Windows,
        frame: u64,
    ) -> Option<(Id, Rect, usize)> {
        self.nodes.iter().find_map(|(id, node)| {
            let rect = Rect::from_min_size(node.pos, node.size);
            let is_there = node.children.is_none()
                && node.last_active + 1 >= frame
                && rect.contains(pos)
                && node
                    .host
                    .is_some_and(|idx| windows[idx].viewport == Some(viewport));
            is_there.then(|| (id, rect, self.depth(id)))
        })
    }
}
