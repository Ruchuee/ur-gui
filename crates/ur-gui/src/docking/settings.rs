//! Saving how windows are docked.
//!
//! Ported from `imgui.cpp`, "Docking: Settings". The text looks the same as there, except that
//! the ID of the window around a dock space is left out. Nodes that are of no use to anyone are
//! not written, instead of being thrown away when they are read.

use std::fmt::Write;

use super::{Authority, Axis, DockFlags};
use crate::Ui;
use crate::context::{SettingsWriter, WindowSettings, parse_pair};
use crate::id::{Id, Storage};
use crate::math::Vec2;
use crate::window::WindowIdx;

/// What is saved of a node.
#[derive(Clone, Debug)]
pub(crate) struct NodeSettings {
    id: Id,
    parent: Option<Id>,
    is_space: bool,
    is_center: bool,
    has_layout: bool,
    axis: Option<Axis>,
    flags: DockFlags,
    selected: Option<Id>,
    pos: Vec2,
    size: Vec2,
    wanted_size: Vec2,
}

const FLAG_NAMES: [(&str, DockFlags); 7] = [
    ("NoResize", DockFlags::NO_RESIZE),
    ("NoResizeX", DockFlags::NO_RESIZE_X),
    ("NoResizeY", DockFlags::NO_RESIZE_Y),
    ("NoTabBar", DockFlags::NO_TAB_BAR),
    ("HiddenTabBar", DockFlags::HIDDEN_TAB_BAR),
    ("NoWindowMenuButton", DockFlags::NO_MENU_BUTTON),
    ("NoCloseButton", DockFlags::NO_CLOSE_BUTTON),
];

fn parse_id(text: &str) -> Option<Id> {
    let digits = text.strip_prefix("0x")?;
    u32::from_str_radix(digits, 16).ok().and_then(Id::from_raw)
}

/// The value of `DockId` for a window: the node, and the place among the tabs.
pub(crate) fn parse_dock_id(text: &str) -> Option<(Id, Option<u16>)> {
    match text.split_once(',') {
        Some((id, order)) => Some((parse_id(id)?, order.parse().ok())),
        None => Some((parse_id(text)?, None)),
    }
}

impl NodeSettings {
    /// Ported from `DockSettingsHandler_ReadLine`.
    fn parse(line: &str) -> Option<Self> {
        let mut words = line.split_ascii_whitespace();
        let is_space = match words.next()? {
            "DockSpace" => true,
            "DockNode" => false,
            _ => return None,
        };
        let mut id = None;
        let mut node = Self {
            id: Id::new(""),
            parent: None,
            is_space,
            is_center: false,
            has_layout: false,
            axis: None,
            flags: DockFlags::empty(),
            selected: None,
            pos: Vec2::ZERO,
            size: Vec2::ZERO,
            wanted_size: Vec2::ZERO,
        };
        for word in words {
            let Some((key, value)) = word.split_once('=') else {
                continue;
            };
            let positive =
                |value| parse_pair(value).map_or(Vec2::ZERO, |size: Vec2| size.max(Vec2::ZERO));
            match key {
                "ID" => id = parse_id(value),
                "Parent" => node.parent = Some(parse_id(value)?),
                "Pos" => node.pos = parse_pair(value)?,
                "Size" => node.size = positive(value),
                "SizeRef" => node.wanted_size = positive(value),
                "Split" => {
                    node.axis = match value {
                        "X" => Some(Axis::X),
                        "Y" => Some(Axis::Y),
                        _ => None,
                    };
                }
                "CentralNode" => node.is_center = value == "1",
                "Layout" => node.has_layout = value == "1",
                "Selected" => node.selected = parse_id(value),
                _ => {
                    let flag = FLAG_NAMES.iter().find(|(name, _)| *name == key);
                    if let Some((_, flag)) = flag {
                        node.flags.set(*flag, value == "1");
                    }
                }
            }
        }
        node.id = id?;
        Some(node)
    }

    fn write(&self, depth: usize, out: &mut SettingsWriter<'_>) {
        let kind = if self.is_space {
            "DockSpace"
        } else {
            "DockNode"
        };
        // Writing to a string does not fail.
        let _ = write!(
            out,
            "{:indent$}{kind} ID=0x{:08X}",
            "",
            self.id.raw(),
            indent = depth * 2
        );
        let _ = match self.parent {
            Some(parent) => write!(
                out,
                " Parent=0x{:08X} SizeRef={},{}",
                parent.raw(),
                self.wanted_size.x,
                self.wanted_size.y
            ),
            None => write!(
                out,
                " Pos={},{} Size={},{}",
                self.pos.x, self.pos.y, self.size.x, self.size.y
            ),
        };
        let _ = match self.axis {
            Some(Axis::X) => write!(out, " Split=X"),
            Some(Axis::Y) => write!(out, " Split=Y"),
            None => Ok(()),
        };
        for (name, flag) in FLAG_NAMES {
            if self.flags.contains(flag) {
                let _ = write!(out, " {name}=1");
            }
        }
        if self.is_center {
            let _ = write!(out, " CentralNode=1");
        }
        if self.has_layout {
            let _ = write!(out, " Layout=1");
        }
        if let Some(selected) = self.selected {
            let _ = write!(out, " Selected=0x{:08X}", selected.raw());
        }
        let _ = writeln!(out);
    }
}

/// The index of the outermost node around another one. Parents come before their children.
fn root_of(nodes: &[NodeSettings], i: usize) -> usize {
    let mut i = i;
    while let Some(parent) = nodes[i].parent
        && let Some(at) = nodes[..i].iter().position(|node| node.id == parent)
    {
        i = at;
    }
    i
}

/// Makes a list of nodes a proper one, whatever somebody has done to the file: parents come before
/// their children, of which there are two or none, and each dock space has one center.
fn repair(nodes: &mut Vec<NodeSettings>, windows: &mut Storage<WindowSettings>) {
    // Without a parent before it, or with a parent that has two children already, a node is of no
    // use.
    let mut i = 0;
    while i < nodes.len() {
        let (before, node) = (&nodes[..i], &nodes[i]);
        let siblings = before
            .iter()
            .filter(|other| node.parent.is_some() && other.parent == node.parent);
        let has_place = match node.parent {
            Some(parent) => before.iter().any(|other| other.id == parent) && siblings.count() < 2,
            None => true,
        };
        if before.iter().any(|other| other.id == node.id) || !has_place {
            nodes.remove(i);
        } else {
            i += 1;
        }
    }

    // An only child takes the place of its parent.
    let children_of = |nodes: &[NodeSettings], id: Id| -> Vec<usize> {
        (0..nodes.len())
            .filter(|&i| nodes[i].parent == Some(id))
            .collect()
    };
    for i in (0..nodes.len()).rev() {
        if i >= nodes.len() {
            continue;
        }
        let id = nodes[i].id;
        if let [only] = children_of(nodes, id)[..] {
            let child = nodes.remove(only);
            for node in nodes
                .iter_mut()
                .filter(|node| node.parent == Some(child.id))
            {
                node.parent = Some(id);
            }
            for (_, window) in windows.iter_mut() {
                if window.dock_id == Some(child.id) {
                    window.dock_id = Some(id);
                }
            }
            let node = &mut nodes[i];
            node.axis = child.axis;
            node.flags |= child.flags;
            node.is_center |= child.is_center;
            node.selected = child.selected;
        }
    }

    for i in 0..nodes.len() {
        let is_split = !children_of(nodes, nodes[i].id).is_empty();
        nodes[i].axis = is_split.then(|| nodes[i].axis.unwrap_or(Axis::X));
        nodes[i].is_center &= !is_split && nodes[root_of(nodes, i)].is_space;
        nodes[i].is_space &= nodes[i].parent.is_none();
    }
    for root in 0..nodes.len() {
        if !nodes[root].is_space {
            continue;
        }
        let leaves: Vec<usize> = (0..nodes.len())
            .filter(|&i| nodes[i].axis.is_none() && root_of(nodes, i) == root)
            .collect();
        let center = leaves.iter().copied().find(|&i| nodes[i].is_center);
        for &i in &leaves {
            nodes[i].is_center = false;
        }
        if let Some(center) = center.or(leaves.last().copied()) {
            nodes[center].is_center = true;
        }
    }
}

/// Leaves out nodes that no window remembers, and floating ones with a single window, which does
/// not need it.
///
/// Ported from `DockContextPruneUnusedSettingsNodes`.
fn prune(nodes: &mut Vec<NodeSettings>, windows: &mut Storage<WindowSettings>) {
    let known: Vec<Id> = nodes.iter().map(|node| node.id).collect();
    for (_, window) in windows.iter_mut() {
        if window.dock_id.is_some_and(|id| !known.contains(&id)) {
            window.dock_id = None;
            window.dock_order = None;
        }
    }
    let count_in = |windows: &Storage<WindowSettings>, id: Id| {
        let docked = windows
            .iter()
            .filter(|(_, window)| window.dock_id == Some(id));
        docked.count()
    };
    let roots: Vec<usize> = (0..nodes.len()).map(|i| root_of(nodes, i)).collect();
    let mut is_kept = vec![true; nodes.len()];
    for root in (0..nodes.len()).filter(|&i| roots[i] == i) {
        let tree: Vec<usize> = (0..nodes.len()).filter(|&i| roots[i] == root).collect();
        let count: usize = tree.iter().map(|&i| count_in(windows, nodes[i].id)).sum();
        let is_needed = if nodes[root].is_space {
            // That it is empty may be what the user wants.
            count > 0 || nodes[root].has_layout
        } else {
            count > 1 || count == 1 && tree.len() > 1
        };
        if is_needed && count > 0 {
            continue;
        }
        for &i in &tree {
            is_kept[i] = is_needed && i == root;
            for (_, window) in windows.iter_mut() {
                if window.dock_id == Some(nodes[i].id) {
                    window.dock_id = None;
                    window.dock_order = None;
                }
            }
        }
        nodes[root].axis = None;
        nodes[root].is_center = nodes[root].is_space;
    }
    let mut is_kept = is_kept.into_iter();
    nodes.retain(|_| is_kept.next().unwrap_or(false));
}

impl Ui {
    /// Reads the nodes. The windows still have to be told.
    pub(crate) fn read_dock_settings(lines: &mut dyn Iterator<Item = &str>) -> Vec<NodeSettings> {
        lines.filter_map(NodeSettings::parse).collect()
    }

    /// Forgets how windows are docked, before something else is loaded.
    pub(crate) fn forget_docking(&mut self) {
        self.clear_dock_nodes();
    }

    /// Creates the nodes that were read, and docks the windows that remember them.
    ///
    /// Ported from `DockContextBuildNodesFromSettings` and `DockContextBuildAddWindowsToNodes`.
    pub(crate) fn apply_dock_settings(&mut self, nodes: Vec<NodeSettings>) {
        let mut nodes = nodes;
        repair(&mut nodes, &mut self.settings.windows);
        // Windows that are there already were given what is in the settings.
        prune(&mut nodes, &mut self.settings.windows);
        for node in &nodes {
            let id = self.dock.add(Some(node.id));
            let state = &mut self.dock[id];
            state.parent = node.parent;
            state.is_space = node.is_space;
            state.is_center = node.is_center;
            state.has_layout = node.has_layout;
            state.axis = node.axis;
            state.local_flags = node.flags;
            state.selected_tab = node.selected;
            state.pos = node.pos;
            state.size = node.size;
            state.wanted_size = node.wanted_size;
            state.pos_authority = Authority::Node;
            state.size_authority = Authority::Node;
            // Until a window comes.
            state.is_visible = node.is_space;
        }
        for node in &nodes {
            let mut children = nodes.iter().filter(|other| other.parent == Some(node.id));
            if let (Some(first), Some(second)) = (children.next(), children.next()) {
                self.dock[node.id].children = Some([first.id, second.id]);
            }
        }
        for i in 0..self.windows.len() {
            let window = WindowIdx::from_index(i);
            let settings = self.settings.windows.get(self.windows[window].id);
            let (id, order) =
                settings.map_or((None, None), |window| (window.dock_id, window.dock_order));
            let dock = &mut self.windows[window].dock;
            dock.id = id;
            dock.order = order;
        }
    }

    /// Writes the nodes that are of use to `windows`, and makes those forget the others.
    ///
    /// Ported from `DockSettingsHandler_WriteAll`.
    pub(crate) fn write_dock_settings(
        &self,
        windows: &mut Storage<WindowSettings>,
        text: &mut String,
    ) {
        let mut nodes = Vec::new();
        for (id, node) in self.dock.nodes.iter() {
            if node.is_root() {
                self.list_node_settings(id, &mut nodes);
            }
        }
        prune(&mut nodes, windows);
        if nodes.is_empty() {
            return;
        }
        let mut out = SettingsWriter::new("Docking", text);
        out.entry("Data");
        for i in 0..nodes.len() {
            let parents = std::iter::successors(nodes[i].parent, |id| {
                nodes.iter().find(|node| node.id == *id)?.parent
            });
            nodes[i].write(parents.count(), &mut out);
        }
    }

    fn list_node_settings(&self, id: Id, out: &mut Vec<NodeSettings>) {
        let node = &self.dock[id];
        out.push(NodeSettings {
            id,
            parent: node.parent,
            is_space: node.is_space,
            is_center: node.is_center,
            has_layout: node.has_layout,
            axis: node.axis,
            flags: node.local_flags & DockFlags::SAVED,
            selected: node.selected_tab.filter(|_| !node.is_split()),
            pos: node.pos,
            size: node.size,
            wanted_size: node.wanted_size,
        });
        for child in node.children.into_iter().flatten() {
            self.list_node_settings(child, out);
        }
    }
}
