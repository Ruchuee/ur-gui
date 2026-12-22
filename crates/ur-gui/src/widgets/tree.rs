use crate::Ui;
use crate::id::{Id, visible_label};
use crate::input::MouseButton;
use crate::item::{ItemOptions, ItemStatus, LastItem};
use crate::math::{Dir, Rect, Vec2, vec2};
use crate::style::{Col, TreeLines};
use crate::widgets::ButtonFlags;
use crate::window::Cond;

bitflags::bitflags! {
    /// What a [`TreeNode`] looks like and how it is opened.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct TreeNodeFlags: u16 {
        /// Only a double click opens it. Together with `OPEN_ON_ARROW`, both do.
        const OPEN_ON_DOUBLE_CLICK = 1 << 0;
        /// Only a click on the arrow opens it.
        const OPEN_ON_ARROW = 1 << 1;
        /// It has no children, and no arrow. The content is always shown.
        const LEAF = 1 << 2;
        /// A dot instead of the arrow.
        const BULLET = 1 << 3;
        /// Its text is on the same height as that of widgets with a frame.
        const FRAME_PADDING = 1 << 4;
        /// The mouse can hit it up to the right edge, and not only on the text. Then nothing can
        /// follow it on the same line.
        const SPAN_AVAILABLE_WIDTH = 1 << 5;
        /// The same, and also on the left where the tree is indented.
        const SPAN_FULL_WIDTH = 1 << 6;
        /// The mouse can hit it on the text only, and only that is highlighted.
        const SPAN_LABEL_WIDTH = 1 << 7;
        /// Later items on top of this one get the mouse.
        const ALLOW_OVERLAP = 1 << 8;
        /// The content is not indented and has no ID scope of its own.
        const NO_SCOPE = 1 << 9;
        /// Is not opened for [`Ui::capture_text`]. For content that is long or slow to make.
        const NO_CAPTURE = 1 << 10;
        /// In a table: all of the row reacts, not only the column that it is in.
        const SPAN_ALL_COLUMNS = 1 << 11;
        /// In a table: the text may go beyond the column. For nodes that have nothing in the other
        /// columns.
        const LABEL_SPANS_ALL_COLUMNS = 1 << 12;
    }
}

/// An open node around the current item.
#[derive(Clone, Copy, Debug)]
struct Level {
    id: Id,
    nav_rect: Rect,
    /// The focus was not in the tree up to here.
    nav_not_reached: bool,
    lines: TreeLines,
    /// Where the vertical line is, and how far down.
    line_x: f32,
    line_end: f32,
    /// The column of a table that the line is in.
    column: Option<usize>,
}

/// The nodes around the current item of a window, from the outside in.
#[derive(Clone, Debug, Default)]
pub(crate) struct TreeState {
    levels: Vec<Level>,
}

impl TreeState {
    pub fn clear(&mut self) {
        self.levels.clear();
    }
}

/// The content of a node that is unfolding or folding up.
#[derive(Clone, Copy, Debug)]
struct Fold {
    id: Id,
    /// How much of it can be seen, from 0 to 1.
    shown: f32,
    start: f32,
    /// Outside of it.
    clip: Rect,
    cursor_max: f32,
    ideal_max: f32,
}

/// A line that shows more below it when it is opened. See [`Ui::tree_node`] and
/// [`Ui::collapsing_header`].
#[must_use = "a node is not shown until `show` is called"]
#[derive(Debug)]
pub struct TreeNode<'a> {
    label: &'a str,
    text: Option<&'a str>,
    flags: TreeNodeFlags,
    selected: bool,
    framed: bool,
    default_open: bool,
    open: Option<(bool, Cond)>,
    lines: Option<TreeLines>,
    selection_index: Option<usize>,
    visible: Option<&'a mut bool>,
    open_id: Option<Id>,
}

impl<'a> TreeNode<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            text: None,
            flags: TreeNodeFlags::empty(),
            selected: false,
            framed: false,
            default_open: false,
            open: None,
            lines: None,
            selection_index: None,
            visible: None,
            open_id: None,
        }
    }

    /// A header for a part of a window, which can be closed. See [`Ui::collapsing_header`].
    pub fn header(label: &'a str) -> Self {
        let mut node = Self::new(label).flags(TreeNodeFlags::NO_SCOPE);
        node.framed = true;
        node
    }

    /// Shows this text instead of the label, which still identifies the node.
    pub fn text(mut self, text: &'a str) -> Self {
        self.text = Some(text);
        self
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: TreeNodeFlags) -> Self {
        self.flags |= flags;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A node without children. The content is shown right away, and there is no arrow.
    pub fn leaf(self) -> Self {
        self.flags(TreeNodeFlags::LEAF)
    }

    /// Whether it is open until the user changes that.
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Opens or closes it now. The user cannot change it if this is done in every frame.
    pub fn open(self, open: bool) -> Self {
        self.open_when(Cond::Always, open)
    }

    /// Opens or closes it under a certain condition. What the user has opened is not saved, so
    /// [`Cond::FirstUseEver`] is the same as [`Cond::Once`].
    pub fn open_when(mut self, when: Cond, open: bool) -> Self {
        self.open = Some((open, when));
        self
    }

    /// Nodes with the same ID here are open or closed together, wherever they are. Usually it is an ID
    /// of the application's data, so that a node stays open when it moves to another parent.
    pub fn open_id(mut self, id: Id) -> Self {
        self.open_id = Some(id);
        self
    }

    /// Whether lines connect it to its children, instead of what the style says.
    pub fn lines(mut self, lines: TreeLines) -> Self {
        self.lines = Some(lines);
        self
    }

    /// Which item this is, inside of a [`Ui::multi_select`].
    pub fn selection_index(mut self, index: usize) -> Self {
        self.selection_index = Some(index);
        self
    }

    /// Adds a button at the right end that sets `visible` to false. While that is false, nothing
    /// is shown. For headers.
    pub fn closable(mut self, visible: &'a mut bool) -> Self {
        self.visible = Some(visible);
        self
    }

    /// Shows it, and what `content` adds below it if it is open. Returns the result of `content`.
    /// After that, [`Ui::item`] is about the node itself.
    ///
    /// The content unfolds when the node is opened, and folds up when it is closed. That is why it
    /// is still there for a moment then. See
    /// [`Style::open_duration`](crate::style::Style::open_duration).
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        if ui.is_skipping() || self.visible.as_deref() == Some(&false) {
            return None;
        }
        let id = ui.id(self.label);
        let has_scope = !self.flags.contains(TreeNodeFlags::NO_SCOPE);
        let (is_open, level) = self.node(ui, id);
        let last = ui.items.last;
        let fold = ui.begin_fold(id, is_open);
        if !is_open && fold.is_none() {
            return None;
        }
        if !has_scope {
            let result = content(ui);
            ui.end_fold(fold);
            ui.items.last = last;
            return Some(result);
        }
        ui.layout().tree.levels.push(level);
        ui.change_capture_level(1);
        let result = ui.indent(|ui| ui.with_raw_id(id, content));
        ui.change_capture_level(-1);
        ui.end_tree_level();
        ui.end_fold(fold);
        ui.items.last = last;
        Some(result)
    }

    /// Ported from `TreeNodeUpdateNextOpen`.
    fn is_open(&self, ui: &mut Ui, id: Id) -> bool {
        if self.flags.contains(TreeNodeFlags::LEAF) {
            return true;
        }
        let stays_closed = self.framed || self.flags.contains(TreeNodeFlags::NO_CAPTURE);
        if !stays_closed && ui.capture_opens_node() {
            return true;
        }
        let stored = ui.tree_open.get(id).copied();
        match self.open {
            Some((open, Cond::Always)) => {
                if stored != Some(open) {
                    ui.tree_open.insert(id, open);
                }
                open
            }
            Some((open, Cond::Appearing)) => {
                if ui.is_window_appearing() {
                    ui.tree_open.insert(id, open);
                    open
                } else {
                    stored.unwrap_or(self.default_open)
                }
            }
            Some((open, Cond::Once | Cond::FirstUseEver)) => stored.unwrap_or_else(|| {
                ui.tree_open.insert(id, open);
                open
            }),
            None => stored.unwrap_or(self.default_open),
        }
    }

    /// The line itself. Returns whether it is open, and what its children need to know.
    ///
    /// Ported from `TreeNodeBehavior`.
    fn node(self, ui: &mut Ui, id: Id) -> (bool, Level) {
        let mut flags = self.flags;
        let has = |flag: TreeNodeFlags| flags.contains(flag);
        let is_leaf = has(TreeNodeFlags::LEAF);
        let framed = self.framed;
        // A frame with neither arrow nor dot has its text at the left.
        let is_plain_frame = framed && is_leaf && !has(TreeNodeFlags::BULLET);
        let use_padding = framed || has(TreeNodeFlags::FRAME_PADDING);

        let label = self.text.unwrap_or_else(|| visible_label(self.label));
        let label_size = ui.text_size(label);
        let line_height = ui.font.line_height;
        let ascent = ui.font.ascent;
        let line_offset = (ui.layout().baseline - ascent).max(0.0);
        let frame_padding = ui.style.frame_padding;
        let padding = if use_padding {
            frame_padding
        } else {
            vec2(frame_padding.x, line_offset.min(frame_padding.y))
        };
        let icon_width = if is_plain_frame {
            padding.x
        } else {
            line_height + padding.x * 2.0
        };
        let text_x = if framed {
            icon_width + padding.x
        } else {
            icon_width
        };
        let text_y = if use_padding {
            padding.y.max(line_offset)
        } else {
            line_offset
        };
        let text_width = icon_width + label_size.x + if framed { padding.x * 2.0 } else { 0.0 };
        let height = label_size.y + padding.y * 2.0;

        let pos = ui.cursor_pos();
        let work = ui.windows[ui.current_window()].work_rect;
        let reaches_over = has(TreeNodeFlags::SPAN_ALL_COLUMNS);
        let label_reaches_over = has(TreeNodeFlags::LABEL_SPANS_ALL_COLUMNS);
        let span = ui
            .table_span()
            .filter(|_| reaches_over || label_reaches_over);
        let left = if let Some([left, _]) = span.filter(|_| reaches_over) {
            left
        } else if has(TreeNodeFlags::SPAN_FULL_WIDTH) {
            work.min.x
        } else {
            pos.x
        };
        let right = if let Some([_, right]) = span.filter(|_| reaches_over) {
            right
        } else if has(TreeNodeFlags::SPAN_LABEL_WIDTH) {
            pos.x + text_width + padding.x
        } else {
            work.max.x
        };
        let top = pos.y + text_y - padding.y;
        let mut frame = Rect::new([left, top], [right, top + height]);
        let text_pos = pos + vec2(text_x, text_y);
        ui.item_size([text_width, height], Some(padding.y + ascent));

        // Behind the text, other items may follow on the same line.
        let mut hit = frame;
        let spans = TreeNodeFlags::SPAN_AVAILABLE_WIDTH
            | TreeNodeFlags::SPAN_FULL_WIDTH
            | TreeNodeFlags::SPAN_LABEL_WIDTH
            | TreeNodeFlags::SPAN_ALL_COLUMNS;
        if !framed && !flags.intersects(spans) {
            let slack = if label_size.x > 0.0 {
                ui.style.item_spacing.x * 2.0
            } else {
                0.0
            };
            hit.max.x = frame.min.x + text_width + slack;
        }

        let open_id = self.open_id.unwrap_or(id);
        let mut is_open = self.is_open(ui, open_id);
        if self.selection_index.is_some() {
            ui.items.next_selection = self.selection_index;
        }
        let nav_was_alive = ui.nav.is_alive;
        let is_visible = ui.item_add_spanning(hit, id, ItemOptions::default(), span);
        ui.items.last.display_rect = Some(frame);

        let lines = self.lines.unwrap_or(ui.style.tree_lines);
        let has_lines = lines != TreeLines::None
            && ui.style.tree_lines_size > 0.0
            && frame.min.y < ui.clip_rect().max.y;
        let level = Level {
            id,
            nav_rect: hit,
            nav_not_reached: !nav_was_alive && !ui.nav.is_alive,
            lines: if has_lines { lines } else { TreeLines::None },
            line_x: pos.x + line_height * 0.5 + frame_padding.x,
            line_end: f32::NEG_INFINITY,
            column: ui.column_index(),
        };
        let is_multi_select = ui.is_multi_select_item();
        if !is_visible && !(is_multi_select && ui.multi_select.box_covers(hit)) {
            let y = ui.cursor_pos().y;
            if let Some(parent) = ui.layout().tree.levels.last_mut()
                && parent.lines == TreeLines::ToNodes
            {
                // The line has to reach out of sight.
                parent.line_end = parent.line_end.max(y);
            }
            return (is_open, level);
        }

        let mut outside = span.and_then(|_| ui.enter_table_background());

        let touch = ui.style.touch_extra_padding.x;
        let over_arrow = ui.input.mouse_pos().is_some_and(|mouse| {
            mouse.x >= pos.x - touch && mouse.x < pos.x + line_height + padding.x * 2.0 + touch
        });
        let open_on = TreeNodeFlags::OPEN_ON_ARROW | TreeNodeFlags::OPEN_ON_DOUBLE_CLICK;
        if is_multi_select {
            // Selecting and opening have to be told apart.
            flags |= if flags.intersects(open_on) {
                TreeNodeFlags::OPEN_ON_ARROW
            } else {
                open_on
            };
        }
        let mut button_flags = if over_arrow {
            ButtonFlags::ON_CLICK
        } else if flags.contains(TreeNodeFlags::OPEN_ON_DOUBLE_CLICK) {
            // It is active from the first click on, so that it can be dragged.
            ButtonFlags::ON_CLICK_RELEASE | ButtonFlags::ON_DOUBLE_CLICK
        } else {
            ButtonFlags::ON_CLICK_RELEASE
        };
        if !is_leaf {
            button_flags |= ButtonFlags::ON_DRAG_HOLD;
        }
        if flags.contains(TreeNodeFlags::ALLOW_OVERLAP) || self.visible.is_some() {
            button_flags |= ButtonFlags::ALLOW_OVERLAP;
        }
        let was_selected = self.selected;
        let mut selected = self.selected;
        if is_multi_select {
            (selected, button_flags) = ui.multi_select_item_header(id, selected, button_flags);
            if over_arrow {
                button_flags |= ButtonFlags::ON_CLICK;
                button_flags -= ButtonFlags::ON_CLICK_RELEASE;
            }
        } else if !over_arrow {
            button_flags |= ButtonFlags::NO_MODIFIERS;
        }

        let button = ui.button_behavior(hit, id, button_flags);
        let mut pressed = button.pressed;
        let mut toggled = false;
        if !is_leaf {
            if pressed && ui.drag_drop.hold_pressed == Some(id) {
                // Holding something over it opens it, but never closes it.
                toggled = !is_open;
                pressed = toggled;
            } else if pressed {
                let by_keyboard = ui.nav.activate == Some(id) && !is_multi_select;
                toggled = !flags.intersects(open_on) || by_keyboard;
                if flags.contains(TreeNodeFlags::OPEN_ON_ARROW) {
                    toggled |= over_arrow && !ui.nav.overrides_mouse;
                }
                if flags.contains(TreeNodeFlags::OPEN_ON_DOUBLE_CLICK) {
                    toggled |= ui.input.is_mouse_double_clicked(MouseButton::Left);
                }
            }
            if ui.items.focused == Some(id) && ui.nav.move_submitted {
                let wanted = if is_open { Dir::Left } else { Dir::Right };
                if ui.nav.move_dir == Some(wanted) {
                    toggled = true;
                    ui.nav.cancel_move();
                    ui.nav_show_cursor();
                }
            }
            if toggled {
                is_open = !is_open;
                ui.tree_open.insert(open_id, is_open);
                ui.start_fold(id, is_open);
                ui.items.last.status |= ItemStatus::TOGGLED_OPEN;
                ui.repaint.now();
            }
        }
        if is_multi_select {
            (selected, _) = ui.multi_select_item_footer(id, selected, pressed && !toggled);
            if pressed {
                ui.focus_item_quietly(id, hit);
            }
        }
        let status = &mut ui.items.last.status;
        status.set(ItemStatus::TOGGLED_SELECTION, selected != was_selected);
        if !is_visible {
            if let Some(outside) = outside {
                ui.leave_table_background(outside);
            }
            return (is_open, level);
        }

        let rounding = if framed {
            ui.style.frame_rounding
        } else {
            ui.style.selectable_rounding
        };
        let color = if framed {
            let colors = [
                Col::CollapsingHeader,
                Col::CollapsingHeaderHovered,
                Col::CollapsingHeaderActive,
            ];
            ui.button_color(id, button, colors[0], colors[1], colors[2])
        } else {
            ui.header_color(id, button.level(), selected)
        };
        ui.draw_list().rect(frame).rounding(rounding).fill(color);
        if framed {
            ui.draw_frame_border(frame, rounding);
        }
        if is_multi_select {
            ui.draw_nav_cursor_always(frame, id, rounding);
        } else {
            ui.draw_nav_cursor_with(frame, id, rounding, true);
        }
        if !label_reaches_over && let Some(outside) = outside.take() {
            ui.leave_table_background(outside);
        }
        if flags.contains(TreeNodeFlags::BULLET) {
            let color = ui.color(Col::Text);
            let part = if framed { 0.60 } else { 0.5 };
            let center = text_pos + vec2(-text_x * part, line_height * 0.5);
            ui.draw_list().bullet(center, line_height, color);
        } else if !is_leaf {
            let arrow = vec2(pos.x + padding.x, text_pos.y);
            let target = f32::from(u8::from(is_open));
            let turned = ui.switch_value(id, target, ui.style.open_duration);
            if turned == target {
                let dir = if is_open { Dir::Down } else { Dir::Right };
                ui.draw_arrow(arrow, line_height, dir);
            } else {
                ui.draw_turned_arrow(arrow, line_height, turned);
            }
        }
        ui.draw_line_to_node(vec2(pos.x + padding.x, text_pos.y + line_height * 0.5));

        if self.visible.is_some() {
            frame.max.x -= line_height + frame_padding.x;
        }
        ui.mark_next_text(
            if framed { "###" } else { ">" },
            if framed { "###" } else { "" },
        );
        if framed {
            let area = Rect::new(text_pos, [frame.max.x, frame.max.y]);
            ui.draw_text_aligned(area, label, label_size, Vec2::ZERO, area);
        } else {
            ui.note_text(text_pos, label);
            let color = ui.color(Col::Text);
            ui.draw_list().text(text_pos, label).fill(color);
        }
        if let Some(outside) = outside {
            ui.leave_table_background(outside);
        }
        if let Some(visible) = self.visible {
            let last: LastItem = ui.items.last;
            let x = (last.rect.max.x - frame_padding.x - line_height).max(last.rect.min.x);
            let button_pos = vec2(x, last.rect.min.y + frame_padding.y);
            if ui.close_button(id.child("#CLOSE"), button_pos) {
                *visible = false;
            }
            ui.items.last = last;
        }
        (is_open, level)
    }
}

impl Ui {
    /// A line with an arrow that shows `content` below it, indented, when it is clicked. Returns
    /// the result of `content` if it is open.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// ui.tree_node("Animals", |ui| {
    ///     ui.tree_node("Birds", |ui| ui.text("Owl"));
    ///     ui.tree_node("Fish", |ui| ui.text("Pike"));
    /// });
    /// # }
    /// ```
    ///
    /// For nodes that have options, or that can be selected, there is [`TreeNode`].
    pub fn tree_node<R>(&mut self, label: &str, content: impl FnOnce(&mut Self) -> R) -> Option<R> {
        TreeNode::new(label).show(self, content)
    }

    /// A header with an arrow that shows `content` below it when it is clicked. Unlike with
    /// [`tree_node`](Self::tree_node), the content is not indented and has no ID scope of its own.
    pub fn collapsing_header<R>(
        &mut self,
        label: &str,
        content: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        TreeNode::header(label).show(self, content)
    }

    /// Whether a node with this label in the current scope is open. One that was not shown yet and
    /// that nobody has opened is not, even if it will be by default.
    pub fn is_tree_node_open(&self, label: &str) -> bool {
        self.tree_open.get(self.id(label)) == Some(&true)
    }

    /// Opens or closes a node with this label in the current scope.
    pub fn set_tree_node_open(&mut self, label: &str, open: bool) {
        let id = self.id(label);
        if self.tree_open.insert(id, open) == Some(!open) {
            self.start_fold(id, open);
        }
        self.repaint.now();
    }

    /// The content of a node starts to unfold or to fold up.
    fn start_fold(&mut self, id: Id, open: bool) {
        // While all is measured or copied, nothing moves.
        if self.style.open_duration > 0.0 && !self.is_capturing() {
            self.start_switch(id, f32::from(u8::from(!open)));
        }
    }

    /// Starts to show the content of a node that is on its way. `None` if it is not, so that all of
    /// it is there, or nothing.
    ///
    /// Rows of a table are drawn separately, so nothing moves there.
    fn begin_fold(&mut self, id: Id, is_open: bool) -> Option<Fold> {
        let target = f32::from(u8::from(is_open));
        let shown = self.switch_value(id, target, self.style.open_duration);
        if !self.is_switching(id) || self.layout().table.is_some() || self.is_capturing() {
            return None;
        }
        let clip = self.clip_rect();
        let start = self.cursor_pos().y;
        let height = self.grid.round1(self.animations.extent(id) * shown);
        let layout = self.layout();
        let fold = Fold {
            id,
            shown,
            start,
            clip,
            cursor_max: layout.cursor_max.y,
            ideal_max: layout.ideal_max.y,
        };
        let bottom = clip.max.y.min(start + height).max(clip.min.y);
        self.set_clip_rect(Rect::new(clip.min, [clip.max.x, bottom]));
        Some(fold)
    }

    /// Lets what follows go right below the part that can be seen.
    fn end_fold(&mut self, fold: Option<Fold>) {
        let Some(fold) = fold else {
            return;
        };
        self.set_clip_rect(fold.clip);
        // What is out of sight does not need any time to get there.
        let visible = (fold.clip.max.y - fold.start).max(0.0);
        let height = (self.cursor_pos().y - fold.start).clamp(0.0, visible);
        self.animations.set_extent(fold.id, height);
        let end = fold.start + self.grid.round1(height * fold.shown);
        let layout = self.layout();
        layout.cursor.y = end;
        layout.previous_cursor.y = layout.previous_cursor.y.min(end);
        layout.cursor_max.y = fold.cursor_max.max(layout.cursor_max.y.min(end));
        layout.ideal_max.y = fold.ideal_max.max(layout.ideal_max.y.min(end));
    }

    /// How far the text of a tree node is from its left edge.
    pub fn tree_node_label_offset(&self) -> f32 {
        self.font.line_height + self.style.frame_padding.x * 2.0
    }

    /// The horizontal line from the parent to a node.
    ///
    /// Ported from `TreeNodeDrawLineToChildNode`.
    fn draw_line_to_node(&mut self, target: Vec2) {
        let (size, rounding) = (self.style.tree_lines_size, self.style.tree_lines_rounding);
        let gap = self.style.item_inner_spacing.x;
        let grid = self.grid;
        let Some(parent) = self.layout().tree.levels.last_mut() else {
            return;
        };
        if parent.lines == TreeLines::None {
            return;
        }
        let x = grid.floor1(parent.line_x - size * 0.5);
        let end = grid.floor1(target.x - gap);
        let y = grid.floor1(target.y - size * 0.5);
        let radius = rounding.min(end - x).max(0.0);
        parent.line_end = parent.line_end.max(y + size - radius);
        if x >= end {
            return;
        }
        let color = self.color(Col::TreeLines);
        let mut p = self.draw_list();
        if radius > size * 0.5 {
            // The middle of the line.
            let (x, y) = (x + size * 0.5, y + size * 0.5);
            let mut path = p.path();
            path.arc_to_fast([x + radius, y - radius], radius, 6, 3);
            path.line_to([end, y]);
            path.stroke(color, size);
        } else {
            p.rect(Rect::new([x + size, y], [end, y + size]))
                .fill(color);
        }
    }

    /// Ends the content of a node.
    ///
    /// Ported from `TreePop` and `TreeNodeDrawLineToTreePop`.
    fn end_tree_level(&mut self) {
        let current = self.current_window();
        let line_height = self.font.line_height;
        let spacing = self.style.item_spacing.y;
        let window = &mut self.windows[current];
        let Some(level) = window.layout.tree.levels.pop() else {
            return;
        };
        let cursor_y = window.layout.cursor.y;
        let clip = window.clip_rect;

        // From an item without anything to its left, the left arrow key goes to the parent. In
        // Dear ImGui this has to be turned on for each node.
        if level.nav_not_reached
            && self.nav.is_alive
            && self.nav.move_dir == Some(Dir::Left)
            && self.windows.focused == Some(current)
            && self.nav.is_unanswered()
        {
            self.nav_resolve_with(level.id, level.nav_rect);
        }

        // The next row of a table has not begun.
        let cursor_y = self
            .table_row_bottom()
            .map_or(cursor_y, |bottom| cursor_y.max(bottom));
        if level.lines == TreeLines::None || cursor_y < clip.min.y {
            return;
        }
        let (size, rounding) = (self.style.tree_lines_size, self.style.tree_lines_rounding);
        let top = level.nav_rect.max.y.max(clip.min.y);
        let mut bottom = level.line_end;
        if level.lines == TreeLines::Full {
            let full = self.grid.floor1(cursor_y - spacing - line_height * 0.5);
            // If the last node is nearly there, the line ends with it.
            if bottom + spacing + rounding < full {
                bottom = full;
            }
        }
        let bottom = bottom.min(clip.max.y);
        if bottom <= top {
            return;
        }
        let x = self.grid.floor1(level.line_x - size * 0.5);
        let color = self.color(Col::TreeLines);
        self.with_table_column_channel(level.column, |ui| {
            ui.draw_list()
                .rect(Rect::new([x, top], [x + size, bottom]))
                .fill(color);
        });
    }
}
