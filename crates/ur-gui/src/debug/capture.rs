//! What is on the screen as text, for bug reports, tests and copying.

use crate::Ui;
use crate::input::{Key, Modifiers};
use crate::math::Vec2;

/// Spaces per level of a tree.
const INDENT: usize = 4;
/// Tree nodes above this level are opened to see what is in them.
const OPEN_LEVELS: usize = 2;

#[derive(Debug)]
pub(crate) struct Capture {
    text: String,
    /// Put around the next text, to tell a button from a label.
    marks: (&'static str, &'static str),
    /// How many tree nodes we are in.
    level: usize,
    line_y: f32,
    is_line_start: bool,
    /// The last piece was an opening bracket, which the text follows without a space.
    is_open: bool,
}

/// These are written without a space between them and what is inside.
const OPENING: [&str; 4] = ["[", "{", "(", "/"];
const CLOSING: [&str; 4] = ["]", "}", ")", "\\"];

impl Capture {
    fn new(level: usize) -> Self {
        Self {
            text: String::new(),
            marks: ("", ""),
            level,
            line_y: f32::MAX,
            is_line_start: true,
            is_open: false,
        }
    }

    fn new_line(&mut self) {
        self.text.push('\n');
        self.is_line_start = true;
    }

    fn push(&mut self, piece: &str) {
        if piece.is_empty() {
            return;
        }
        let spaces = if self.is_line_start {
            self.level * INDENT
        } else {
            usize::from(!self.is_open && !CLOSING.contains(&piece))
        };
        self.text.extend(std::iter::repeat_n(' ', spaces));
        self.text.push_str(piece);
        self.is_line_start = false;
        self.is_open = OPENING.contains(&piece);
    }

    /// Ported from `LogRenderedText`.
    fn add(&mut self, y: f32, line_gap: f32, text: &str) {
        if y > self.line_y + line_gap && !self.is_line_start {
            self.new_line();
        }
        self.line_y = y;
        let (before, after) = std::mem::take(&mut self.marks);
        self.push(before);
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.new_line();
            }
            self.push(line.trim_end_matches('\r'));
        }
        self.push(after);
    }
}

impl Capture {
    /// A line around the cells of a table. What follows is in the same line, wherever it is.
    fn add_cell(&mut self, y: f32, line_gap: f32) {
        self.add(y, line_gap, "|");
        self.line_y = f32::MAX;
    }
}

impl Ui {
    /// If `wanted`, also returns what `content` shows as text. That includes what has been
    /// scrolled out of sight, and what is in tree nodes that are closed, up to the second level.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// let copies = ui.button("Copy as text");
    /// let (_, text) = ui.capture_text(copies, |ui| {
    ///     ui.tree_node("System", |ui| ui.text("16 cores"));
    /// });
    /// if let Some(text) = text {
    ///     ui.set_clipboard_text(&text);
    /// }
    /// # }
    /// ```
    ///
    /// Ported from `LogBegin`, `LogToClipboard` and the like, which write it to a file or the
    /// clipboard themselves.
    pub fn capture_text<R>(
        &mut self,
        wanted: bool,
        content: impl FnOnce(&mut Self) -> R,
    ) -> (R, Option<String>) {
        if !wanted {
            return (content(self), None);
        }
        let outer = self.capture.replace(Capture::new(0));
        let result = content(self);
        let inner = std::mem::replace(&mut self.capture, outer);
        let mut text = inner.map_or_else(String::new, |capture| capture.text);
        if let Some(outer) = &mut self.capture {
            for line in text.lines() {
                outer.push(line);
                outer.new_line();
            }
        }
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        // Nodes that were opened for this close again.
        self.repaint.now();
        (result, Some(text))
    }

    /// Whether the user wants to have the text of the current window, which is at its beginning.
    pub(crate) fn wants_copy_of_window(&mut self) -> bool {
        let current = self.current_window();
        self.items.active.is_none()
            && self.windows.focused_root() == Some(self.windows[current].root)
            && self.shortcut(Modifiers::COMMAND + Key::C)
    }

    /// Whether everything has to be shown, even if it cannot be seen.
    #[inline]
    pub(crate) fn is_capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// Called for each text that is drawn.
    #[inline]
    pub(crate) fn note_text(&mut self, pos: Vec2, text: &str) {
        if let Some(capture) = &mut self.capture {
            let gap = self.style.frame_padding.y.max(self.style.item_spacing.y) + 1.0;
            capture.add(pos.y, gap, text);
        }
    }

    /// Called at the beginning of each cell of a table.
    pub(crate) fn begin_captured_cell(&mut self) {
        let pos = self.cursor_pos();
        if let Some(capture) = &mut self.capture {
            capture.add_cell(pos.y, self.style.cell_padding.y);
        }
    }

    /// Called at the end of each row of a table.
    pub(crate) fn end_captured_row(&mut self) {
        if let Some(capture) = &mut self.capture
            && !capture.is_line_start
        {
            capture.push("|");
            capture.new_line();
        }
    }

    /// Puts something around the next text.
    #[inline]
    pub(crate) fn mark_next_text(&mut self, before: &'static str, after: &'static str) {
        if let Some(capture) = &mut self.capture {
            capture.marks = (before, after);
        }
    }

    /// Whether a tree node opens so that its content is part of the text.
    pub(crate) fn capture_opens_node(&self) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|capture| capture.level < OPEN_LEVELS)
    }

    /// Goes into a tree node, or back out of it.
    pub(crate) fn change_capture_level(&mut self, by: isize) {
        if let Some(capture) = &mut self.capture {
            capture.level = capture.level.saturating_add_signed(by);
        }
    }
}
