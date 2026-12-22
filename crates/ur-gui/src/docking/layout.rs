//! Layouts that the application chooses.
//!
//! Ported from `imgui.cpp`, "Docking: Builder Functions".

use super::requests::Split;
use super::{DockFlags, Docking};
use crate::Ui;
use crate::id::Id;
use crate::math::{Dir, Vec2};
use crate::window::{Allowed, Cond};

/// A part of a [`DockLayout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DockArea(Id);

/// Describes where windows are docked at first. See
/// [`DockSpace::default_layout`](super::DockSpace::default_layout).
///
/// It starts out with the center. Each [`split`](Self::split) takes a part away from that.
///
/// ```
/// # use ur_gui::math::Dir;
/// # fn example(ui: &mut ur_gui::Ui) {
/// ui.dock_space("main")
///     .default_layout(|dock| {
///         let left = dock.split(Dir::Left, 0.2);
///         let bottom = dock.split(Dir::Down, 0.3);
///         dock.add(left, "Files");
///         // Two tabs, of which the first one is in front.
///         dock.add(bottom, "Log");
///         dock.add(bottom, "Console");
///         dock.add(dock.center(), "Editor");
///     })
///     .show();
/// # }
/// ```
#[derive(Debug)]
pub struct DockLayout<'u> {
    ui: &'u mut Ui,
    center: Id,
    /// Areas that were split, and what is left of them.
    replaced: Vec<(Id, Id)>,
}

impl<'u> DockLayout<'u> {
    pub(super) fn new(ui: &'u mut Ui, node: Id) -> Self {
        Self {
            ui,
            center: node,
            replaced: Vec::new(),
        }
    }

    /// Takes a part of the center away, on this side of it. `share` says how much, from 0 to 1.
    pub fn split(&mut self, side: Dir, share: f32) -> DockArea {
        self.split_area(DockArea(self.center), side, share)
    }

    /// What is left in the middle.
    pub fn center(&self) -> DockArea {
        DockArea(self.center)
    }

    /// Takes a part of any area away. Returns that part.
    pub fn split_area(&mut self, area: DockArea, side: Dir, share: f32) -> DockArea {
        let node = self.node_of(area);
        let (rest, new) = self.ui.split_dock_area(node, side, share);
        self.replaced.push((node, rest));
        if self.center == node {
            self.center = rest;
        }
        DockArea(new)
    }

    fn node_of(&self, area: DockArea) -> Id {
        let mut node = area.0;
        while let Some((_, rest)) = self.replaced.iter().find(|(old, _)| *old == node) {
            node = *rest;
        }
        node
    }

    /// Puts a window there. It does not have to exist yet. The first one of an area is in front.
    pub fn add(&mut self, area: DockArea, window: &str) {
        let node = self.node_of(area);
        self.ui.dock_window_in(window, node, None);
    }

    /// Adds flags to an area, for example [`DockFlags::HIDDEN_TAB_BAR`].
    pub fn set_flags(&mut self, area: DockArea, flags: DockFlags) {
        let node = self.node_of(area);
        self.ui.dock[node].local_flags |= flags;
    }
}

impl Docking {
    fn set_size(&mut self, node: Id, size: Vec2) {
        let node = &mut self[node];
        node.size = size;
        node.wanted_size = size;
    }
}

impl Ui {
    /// Returns the nodes for what was there and for the new part.
    ///
    /// Ported from `DockBuilderSplitNode`.
    fn split_dock_area(&mut self, node: Id, side: Dir, share: f32) -> (Id, Id) {
        let share = share.clamp(0.0, 1.0);
        let is_first = matches!(side, Dir::Left | Dir::Up);
        let split: Split = (side, if is_first { share } else { 1.0 - share });
        self.dock_into_node(node, None, Some(split));
        let children = self.dock[node].children.unwrap_or([node; 2]);
        // Those that will be split next need their size.
        for child in children {
            let size = self.dock[child].wanted_size;
            self.dock.set_size(child, size);
        }
        if is_first {
            (children[1], children[0])
        } else {
            (children[0], children[1])
        }
    }

    /// `order` is its place among the tabs. Without it, it comes after those that were put there
    /// before.
    ///
    /// Ported from `DockBuilderDockWindow`.
    fn dock_window_in(&mut self, name: &str, node: Id, order: Option<u16>) {
        let id = Id::new(name);
        let order = order.unwrap_or_else(|| {
            let open = self.windows.iter().filter(|other| other.id != id);
            let open = open.filter(|other| other.dock.id == Some(node)).count();
            let known = self.settings.windows.iter().filter(|(other, settings)| {
                *other != id
                    && settings.dock_id == Some(node)
                    && self.windows.find(*other).is_none()
            });
            u16::try_from(open + known.count()).unwrap_or(u16::MAX)
        });
        let tab = match self.windows.find(id) {
            Some(window) => {
                self.windows[window].dock.allowed = Allowed::ALL;
                self.set_window_dock(window, Some(node), Cond::Always);
                self.windows[window].dock.order = Some(order);
                self.windows[window].tab_id
            }
            None => {
                let settings = self.settings.windows.get_or_insert_with(id, || {
                    crate::context::WindowSettings {
                        name: crate::window::saved_name(name).to_owned(),
                        ..Default::default()
                    }
                });
                settings.dock_id = Some(node);
                settings.dock_order = Some(order);
                crate::window::tab_id_of(id)
            }
        };
        self.dock[node].selected_tab.get_or_insert(tab);
    }

    /// Makes a dock space look like another one, for example for a second document. `windows` are
    /// the names of those in the first one, along with the ones that should go to the same places in
    /// the second one. What was docked there before comes out.
    ///
    /// Call it before the second one is shown.
    ///
    /// Ported from `DockBuilderCopyDockSpace`.
    pub fn copy_dock_space(&mut self, from: Id, to: Id, windows: &[(&str, &str)]) {
        if !self.dock.contains(from) || from == to {
            return;
        }
        if self.dock.contains(to) {
            self.undock_all_from(to);
            self.remove_child_nodes(to);
        } else {
            self.dock.add(Some(to));
        }
        let mut copies = Vec::new();
        self.copy_node(from, to, &mut copies);
        self.dock[to].is_space = true;
        self.dock[to].has_layout = true;
        for (old, new) in windows {
            let old = Id::new(old);
            let (node, order) = match self.windows.find(old) {
                Some(window) => {
                    let dock = &self.windows[window].dock;
                    (dock.id, dock.order)
                }
                None => match self.settings.windows.get(old) {
                    Some(settings) => (settings.dock_id, settings.dock_order),
                    None => continue,
                },
            };
            let copy = copies.iter().find(|(old, _)| Some(*old) == node);
            if let Some((_, copy)) = copy {
                self.dock_window_in(new, *copy, order);
            }
        }
        self.mark_settings_dirty();
    }

    /// Ported from `DockBuilderCopyNodeRec`.
    fn copy_node(&mut self, from: Id, to: Id, copies: &mut Vec<(Id, Id)>) {
        copies.push((from, to));
        let source = &self.dock[from];
        let copy = super::DockNode {
            shared_flags: source.shared_flags,
            local_flags: source.local_flags,
            is_center: source.is_center,
            axis: source.axis,
            pos: source.pos,
            size: source.size,
            wanted_size: source.wanted_size,
            parent: self.dock[to].parent,
            is_visible: true,
            ..Default::default()
        };
        let children = source.children;
        self.dock[to] = copy;
        if let Some(children) = children {
            let new = children.map(|_| self.dock.add(None));
            self.dock[to].children = Some(new);
            for (child, new) in children.into_iter().zip(new) {
                self.dock[new].parent = Some(to);
                self.copy_node(child, new, copies);
            }
        }
    }
}
