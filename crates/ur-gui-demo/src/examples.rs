//! Windows as an application would have them. Ported from `ShowExampleApp*`.

use ur_gui::input::{Key, Modifiers, MouseButton};
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::style::{Col, StyleVar};
use ur_gui::{
    ChildFlags, Column, HoveredFlags, MultiSelectFlags, Selectable, Selection, TextFilter,
    TreeNode, TreeNodeFlags, Ui, WindowFlags,
};

/// A thing with properties, and others below it.
#[derive(Clone, Debug)]
struct Node {
    name: String,
    children: Vec<Node>,
    is_on: bool,
    count: i32,
    pos: [f32; 3],
}

impl Node {
    fn new(name: String, children: Vec<Self>) -> Self {
        Self {
            name,
            children,
            is_on: true,
            count: 128,
            pos: [0.0, 3.0, 1.5],
        }
    }

    fn at_mut(&mut self, path: &[usize]) -> Option<&mut Self> {
        match path {
            [] => Some(self),
            [first, rest @ ..] => self.children.get_mut(*first)?.at_mut(rest),
        }
    }
}

#[derive(Debug)]
pub struct Examples {
    show_layout: bool,
    show_properties: bool,
    show_assets: bool,
    show_long_text: bool,
    show_full_screen: bool,
    show_titles: bool,

    selected: usize,
    root: Node,
    chosen: Vec<usize>,
    filter: TextFilter,
    text: String,
    lines: usize,
    clips: bool,
    covers_menu_bar: bool,

    assets: Vec<u32>,
    asset_selection: Selection,
    next_asset: u32,
    icon_size: f32,
    /// What is left of a zoom step.
    zoom: f32,
}

impl Default for Examples {
    fn default() -> Self {
        let leaf = |name: String| Node::new(name, Vec::new());
        let group = |i: usize| {
            let children = (0..3).map(|j| {
                let inner = (0..if j == 0 { 2 } else { 0 }).map(|k| leaf(format!("Part {k}")));
                Node::new(format!("Child {j}"), inner.collect())
            });
            Node::new(format!("Object {i}"), children.collect())
        };
        Self {
            show_layout: false,
            show_properties: false,
            show_assets: false,
            show_long_text: false,
            show_full_screen: false,
            show_titles: false,
            selected: 0,
            root: Node::new("Scene".into(), (0..8).map(group).collect()),
            chosen: vec![0],
            filter: TextFilter::default(),
            text: String::new(),
            lines: 0,
            clips: true,
            covers_menu_bar: false,
            assets: (0..200).collect(),
            asset_selection: Selection::new(),
            next_asset: 200,
            icon_size: 32.0,
            zoom: 0.0,
        }
    }
}

impl Examples {
    pub fn menu(&mut self, ui: &mut Ui) {
        for (label, show) in [
            ("Simple layout", &mut self.show_layout),
            ("Properties", &mut self.show_properties),
            ("Assets", &mut self.show_assets),
            ("Long text", &mut self.show_long_text),
            ("Full screen", &mut self.show_full_screen),
            ("Titles", &mut self.show_titles),
        ] {
            ui.menu_item_toggle(label, show);
        }
    }

    /// Opens all of them.
    pub fn open(&mut self) {
        for show in [
            &mut self.show_layout,
            &mut self.show_properties,
            &mut self.show_assets,
            &mut self.show_long_text,
            &mut self.show_titles,
        ] {
            *show = true;
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.layout(ui);
        self.properties(ui);
        self.asset_browser(ui);
        self.long_text(ui);
        self.full_screen(ui);
        if self.show_titles {
            titles(ui);
        }
    }

    /// A list on the left, and what was chosen in it on the right.
    fn layout(&mut self, ui: &mut Ui) {
        ui.window("Simple layout")
            .default_size([500.0, 440.0])
            .open(&mut self.show_layout)
            .show(|ui| {
                ui.child("list")
                    .size([150.0, 0.0])
                    .flags(ChildFlags::BORDER | ChildFlags::RESIZE_X)
                    .show(|ui| {
                        for i in 0..100 {
                            ui.selectable_value(&format!("Object {i}"), &mut self.selected, i);
                        }
                    });
                ui.same_line();
                ui.group(|ui| {
                    // Leaves room for a line below.
                    let below = ui.frame_height() + ui.style().item_spacing.y;
                    ui.child("item").size([0.0, -below]).show(|ui| {
                        ui.text_fmt(format_args!("Object {}", self.selected));
                        ui.separator();
                        ui.tab_bar("tabs").show(|ui| {
                            ui.tab("Description").show(|ui| {
                                ui.text_wrapped(
                                    "This is a description that is long enough to need more than \
                                     a single line in most windows.",
                                );
                            });
                            ui.tab("Details").show(|ui| {
                                ui.text_fmt(format_args!("ID: {:08}", self.selected * 12345));
                            });
                        });
                    });
                    ui.button("Revert");
                    ui.same_line();
                    ui.button("Save");
                });
            });
    }

    /// A tree on the left, and the properties of the chosen node on the right.
    fn properties(&mut self, ui: &mut Ui) {
        let (root, chosen) = (&mut self.root, &mut self.chosen);
        let filter = &mut self.filter;
        ui.window("Properties")
            .default_size([460.0, 420.0])
            .open(&mut self.show_properties)
            .show(|ui| {
                ui.child("tree")
                    .size([200.0, 0.0])
                    .flags(ChildFlags::BORDER | ChildFlags::RESIZE_X)
                    .show(|ui| {
                        if ui.shortcut(Modifiers::COMMAND + Key::F) {
                            ui.focus_next_item();
                        }
                        ui.with_item_width(-1.0, |ui| {
                            filter.show_with_hint(ui, "##filter", "Search, or Ctrl+F");
                        });
                        for (i, node) in root.children.iter().enumerate() {
                            if filter.passes(&node.name) {
                                show_node(ui, node, &mut vec![i], chosen);
                            }
                        }
                    });
                ui.same_line();
                ui.group(|ui| {
                    let Some(node) = root.at_mut(chosen) else {
                        return;
                    };
                    ui.text(&node.name);
                    ui.separator();
                    let columns = [Column::new("Name").fit(), Column::new("Value").stretch(1.0)];
                    ui.table("properties", &columns).scroll_y().show(|ui| {
                        ui.with_id(chosen.as_slice(), |ui| edit_node(ui, node));
                    });
                });
            });
    }

    fn asset_browser(&mut self, ui: &mut Ui) {
        let mut open = self.show_assets;
        ui.window("Assets")
            .default_size([560.0, 420.0])
            .open(&mut open)
            .menu_bar()
            .show(|ui| {
                self.asset_menu(ui);
                self.asset_grid(ui);
                ui.text_fmt(format_args!(
                    "{} of {} selected, Ctrl with the mouse wheel changes the size",
                    self.asset_selection.len(),
                    self.assets.len()
                ));
            });
        self.show_assets = open;
    }

    fn asset_menu(&mut self, ui: &mut Ui) {
        ui.menu_bar(|ui| {
            ui.menu("File").show(|ui| {
                if ui.menu_item("Add 200") {
                    let start = self.next_asset;
                    self.assets.extend(start..start + 200);
                    self.next_asset += 200;
                }
                if ui.menu_item("Remove all") {
                    self.assets.clear();
                    self.asset_selection.clear();
                }
            });
            ui.menu("Edit").show(|ui| {
                let delete = ur_gui::MenuItem::new("Delete").shortcut(Key::Delete);
                if delete.enabled(!self.asset_selection.is_empty()).show(ui) {
                    self.delete_assets();
                }
            });
            ui.menu("View").show(|ui| {
                ui.slider("Size", &mut self.icon_size, 16.0..=128.0);
            });
        });
    }

    fn delete_assets(&mut self) {
        let selection = std::mem::take(&mut self.asset_selection);
        let mut i = 0;
        self.assets.retain(|_| {
            i += 1;
            !selection.contains(i - 1)
        });
    }

    /// Only the rows that can be seen are submitted.
    fn asset_grid(&mut self, ui: &mut Ui) {
        let mut deletes = false;
        let below = ui.text_line_height() + ui.style().item_spacing.y;
        ui.child("grid")
            .size([0.0, -below])
            .border()
            .window_flags(WindowFlags::NO_MOVE)
            .show(|ui| {
                let spacing = 10.0;
                let side = self.icon_size.floor();
                let width = ui.available_size().x;
                let columns = ((width + spacing) / (side + spacing)).floor().max(1.0) as usize;
                let rows = self.assets.len().div_ceil(columns);
                deletes = ui.shortcut(Key::Delete);
                // While Ctrl is held, the wheel does not scroll.
                if ui.window_hovered(HoveredFlags::empty())
                    && ui.input().modifiers().contains(Modifiers::CTRL)
                {
                    self.zoom += ui.input().wheel().y;
                    let steps = self.zoom.trunc();
                    self.zoom -= steps;
                    self.icon_size = (self.icon_size * 1.1_f32.powf(steps)).clamp(16.0, 128.0);
                }
                let assets = &self.assets;
                let flags = MultiSelectFlags::CLEAR_ON_ESCAPE
                    | MultiSelectFlags::CLEAR_ON_CLICK_VOID
                    | MultiSelectFlags::BOX_SELECT_2D
                    | MultiSelectFlags::NAV_WRAP_X;
                ui.with_style(StyleVar::ItemSpacing(Vec2::splat(spacing)), |ui| {
                    ui.multi_select(assets.len()).flags(flags).show(
                        &mut self.asset_selection,
                        |ui, selection| {
                            let mut clipper = ui.clipper(rows).item_height(side + spacing);
                            if let Some(i) = ui.selection_anchor() {
                                clipper.include(i / columns..i / columns + 1);
                            }
                            while let Some(range) = clipper.step(ui) {
                                for row in range {
                                    let first = row * columns;
                                    let last = (first + columns).min(assets.len());
                                    for (i, &asset) in
                                        assets.iter().enumerate().take(last).skip(first)
                                    {
                                        if i > first {
                                            ui.same_line();
                                        }
                                        asset_icon(ui, i, asset, side, selection);
                                    }
                                }
                            }
                        },
                    );
                });
            });
        if deletes {
            self.delete_assets();
        }
    }

    /// Without the clipper, all of it is laid out in every frame.
    fn long_text(&mut self, ui: &mut Ui) {
        ui.window("Long text")
            .default_size([520.0, 400.0])
            .open(&mut self.show_long_text)
            .show(|ui| {
                ui.checkbox("Only what can be seen", &mut self.clips);
                ui.text_fmt(format_args!(
                    "{} lines, {} bytes",
                    self.lines,
                    self.text.len()
                ));
                if ui.button("Clear") {
                    self.text.clear();
                    self.lines = 0;
                }
                ui.same_line();
                if ui.button("Add 1000 lines") {
                    for i in self.lines..self.lines + 1000 {
                        self.text += &format!("{i} The quick brown fox jumps over the lazy dog\n");
                    }
                    self.lines += 1000;
                }
                ui.child("text").border().show(|ui| {
                    let spacing = vec2(ui.style().item_spacing.x, 0.0);
                    ui.with_style(StyleVar::ItemSpacing(spacing), |ui| {
                        if !self.clips {
                            // Skips what is out of sight as well, but has to look at all lines.
                            ui.text(&self.text);
                            return;
                        }
                        let mut clipper = ui.clipper(self.lines);
                        while let Some(range) = clipper.step(ui) {
                            let lines = self.text.lines().skip(range.start);
                            lines.take(range.len()).for_each(|line| ui.text(line));
                        }
                    });
                });
            });
    }

    fn full_screen(&mut self, ui: &mut Ui) {
        if !self.show_full_screen {
            return;
        }
        let viewport = ui.main_viewport();
        let rect = if self.covers_menu_bar {
            viewport.rect
        } else {
            viewport.work_rect
        };
        let mut open = true;
        ui.window("Full screen")
            .pos(rect.min)
            .size(rect.size())
            .viewport(viewport.id)
            .flags(
                WindowFlags::NO_DECORATION | WindowFlags::NO_MOVE | WindowFlags::NO_SAVED_SETTINGS,
            )
            .show(|ui| {
                ui.checkbox("Also below the main menu bar", &mut self.covers_menu_bar);
                if ui.button("Close") {
                    open = false;
                }
            });
        self.show_full_screen = open;
    }
}

fn show_node(ui: &mut Ui, node: &Node, path: &mut Vec<usize>, chosen: &mut Vec<usize>) {
    let mut row = TreeNode::new(&node.name).selected(path == chosen).flags(
        TreeNodeFlags::OPEN_ON_ARROW
            | TreeNodeFlags::OPEN_ON_DOUBLE_CLICK
            | TreeNodeFlags::SPAN_AVAILABLE_WIDTH,
    );
    if node.children.is_empty() {
        row = row.leaf();
    }
    let color = ui.color(if node.is_on {
        Col::Text
    } else {
        Col::TextDisabled
    });
    let mut children = Vec::new();
    ui.with_color(Col::Text, color, |ui| {
        row.show(ui, |ui| {
            for (i, child) in node.children.iter().enumerate() {
                path.push(i);
                show_node(ui, child, path, chosen);
                path.pop();
            }
        });
        children.push(ui.item());
    });
    // The keyboard chooses as well.
    let item = children[0];
    if item.clicked(MouseButton::Left) && !item.toggled_open()
        || item.focused() && ui.is_nav_cursor_visible()
    {
        chosen.clone_from(path);
    }
}

fn edit_node(ui: &mut Ui, node: &mut Node) {
    let mut property = |name: &str, edit: &mut dyn FnMut(&mut Ui)| {
        ui.next_column();
        ui.align_text_to_frame();
        ui.text(name);
        ui.next_column();
        ui.with_item_width(-1.0, |ui| ui.with_id(name, |ui| edit(ui)));
    };
    property("Name", &mut |ui| {
        ui.input_text("##value", &mut node.name);
    });
    property("Shown", &mut |ui| {
        ui.checkbox("##value", &mut node.is_on);
    });
    property("Count", &mut |ui| {
        ui.drag("##value", &mut node.count);
    });
    property("Position", &mut |ui| {
        ui.drag("##value", &mut node.pos);
    });
}

fn asset_icon(ui: &mut Ui, index: usize, asset: u32, side: f32, selection: &Selection) {
    ui.with_id(asset, |ui| {
        let pos = ui.cursor_pos();
        Selectable::new("")
            .selected(selection.contains(index))
            .selection_index(index)
            .size([side, side])
            .show(ui);
        ui.drag_source(|ui| {
            let count = selection.len().max(1);
            ui.text_fmt(format_args!("{count} assets"));
            count
        });
        if !ui.item().visible() {
            return;
        }
        let rect = Rect::from_min_size(pos, Vec2::splat(side)).expand(vec2(-1.0, -1.0));
        let (back, text) = (ui.color(Col::FrameBg), ui.color(Col::Text));
        let kind = Color::hsv((asset % 7) as f32 / 7.0, 0.6, 0.8);
        let label = asset.to_string();
        let mut p = ui.draw_list();
        p.rect(rect).fill(back);
        let mark = Rect::from_min_size([rect.max.x - 8.0, rect.min.y + 2.0], [6.0, 6.0]);
        p.rect(mark).fill(kind);
        if side >= 26.0 {
            p.text([rect.min.x + 2.0, rect.max.y - 17.0], &label)
                .clip_rect(rect)
                .fill(text);
        }
    });
}

/// What comes after `##` is not shown, and what comes after `###` is all that counts.
fn titles(ui: &mut Ui) {
    let places = [100.0, 200.0, 300.0];
    let window = |ui: &mut Ui, name: &str, y: f32, text: &str| {
        ui.window(name)
            .default_pos([100.0, y])
            .default_size([360.0, 80.0])
            .show(|ui| ui.text(text));
    };
    window(
        ui,
        "The same title##1",
        places[0],
        "This is \"The same title##1\"",
    );
    window(
        ui,
        "The same title##2",
        places[1],
        "And this is \"The same title##2\"",
    );
    let frame = ui.frame_count();
    let title = format!("A title that changes: {frame}###changing");
    window(ui, &title, places[2], "It is always the same window");
}
