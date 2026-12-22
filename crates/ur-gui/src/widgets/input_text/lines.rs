//! Where the lines of a text begin, so that one can get from a position to a line and back.

use std::ops::Range;

use super::edit::Editor;
use crate::id::{Id, hash_text};
use crate::text::{Fonts, TextRequest};

/// What the lines were found for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    revision: u64,
    is_multiline: bool,
    /// The width to wrap at, and the size of the text.
    layout: Option<(u32, u32, u32)>,
}

#[derive(Clone, Copy, Debug)]
struct Start {
    at: usize,
    /// The line before was only wrapped, without a line break in the text.
    is_wrapped: bool,
    /// Whether it starts at the right, if it has to be told.
    is_rtl: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Lines {
    /// Always at least one after an update.
    starts: Vec<Start>,
    length: usize,
    key: Option<Key>,
    /// For text that is not being edited: whose it is and what it was.
    owner: Option<(Id, usize, u64)>,
}

fn layout_key(request: &TextRequest<'_>) -> Option<(u32, u32, u32)> {
    let width = request.wrap_width?;
    let size = request.size.to_bits();
    Some((width.to_bits(), size, request.density.to_bits()))
}

impl Lines {
    /// Finds the lines, if they are not up to date.
    pub fn update(
        &mut self,
        text: &str,
        revision: u64,
        is_multiline: bool,
        request: &TextRequest<'_>,
        fonts: &mut Fonts,
    ) {
        let key = Key {
            revision,
            is_multiline,
            layout: layout_key(request),
        };
        if self.key == Some(key) && self.length == text.len() {
            return;
        }
        self.key = Some(key);
        self.owner = None;
        self.find(text, is_multiline, request, fonts);
    }

    /// The same for text whose changes nobody counts.
    pub fn update_for(&mut self, id: Id, text: &str, request: &TextRequest<'_>, fonts: &mut Fonts) {
        let key = Key {
            revision: 0,
            is_multiline: true,
            layout: layout_key(request),
        };
        let owner = (id, text.len(), hash_text(text));
        if self.key == Some(key) && self.owner == Some(owner) {
            return;
        }
        self.key = Some(key);
        self.owner = Some(owner);
        self.find(text, true, request, fonts);
    }

    fn find(
        &mut self,
        text: &str,
        is_multiline: bool,
        request: &TextRequest<'_>,
        fonts: &mut Fonts,
    ) {
        self.length = text.len();
        self.starts.clear();
        if !is_multiline {
            self.starts.push(Start {
                at: 0,
                is_wrapped: false,
                is_rtl: None,
            });
            return;
        }
        let mut start = 0;
        for line in text.split('\n') {
            if request.wrap_width.is_some() && !line.is_empty() {
                let request = TextRequest {
                    text: line,
                    ..*request
                };
                let first = self.starts.len();
                let is_rtl = fonts.line_starts(&request, |at| {
                    self.starts.push(Start {
                        at: start + at,
                        is_wrapped: at > 0,
                        is_rtl: None,
                    });
                });
                for start in &mut self.starts[first..] {
                    start.is_rtl = is_rtl;
                }
            } else {
                self.starts.push(Start {
                    at: start,
                    is_wrapped: false,
                    is_rtl: None,
                });
            }
            start += line.len() + 1;
        }
    }

    pub fn count(&self) -> usize {
        self.starts.len().max(1)
    }

    /// Whether the text goes on in the next line without a line break.
    pub fn is_wrapped(&self, row: usize) -> bool {
        self.starts.get(row + 1).is_some_and(|next| next.is_wrapped)
    }

    /// Whether a line starts at the right, if that has to be said because it is only a part of a
    /// paragraph.
    pub fn is_rtl(&self, row: usize) -> Option<bool> {
        self.starts.get(row).and_then(|start| start.is_rtl)
    }

    /// The bytes of a line, without the line break.
    pub fn range(&self, row: usize) -> Range<usize> {
        let row = row.min(self.count() - 1);
        let start = self.starts.get(row).map_or(0, |start| start.at);
        let end = match self.starts.get(row + 1) {
            Some(next) if next.is_wrapped => next.at,
            Some(next) => next.at - 1,
            None => self.length,
        };
        start..end.max(start)
    }

    /// The line that the cursor is in.
    pub fn row_of(&self, editor: &Editor) -> usize {
        self.row_at(editor.cursor, editor.prefers_line_end)
    }

    /// The line that a place in the text is in. Where a line is wrapped, that can be two.
    pub fn row_at(&self, at: usize, prefers_line_end: bool) -> usize {
        let after = self.starts.partition_point(|start| start.at <= at);
        let row = after.saturating_sub(1);
        let is_at_start = self
            .starts
            .get(row)
            .is_some_and(|start| start.is_wrapped && start.at == at);
        if is_at_start && prefers_line_end {
            row - 1
        } else {
            row
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Lines {
        let mut lines = Lines::default();
        let request = TextRequest {
            text: "",
            font: Default::default(),
            style: Default::default(),
            size: 14.0,
            density: 1.0,
            wrap_width: None,
            is_rtl: None,
        };
        lines.update(text, 1, true, &request, &mut Fonts::new());
        lines
    }

    fn row_at(lines: &Lines, text: &str, cursor: usize) -> usize {
        let mut editor = Editor::default();
        editor.reset(text);
        editor.move_to(cursor, false);
        lines.row_of(&editor)
    }

    #[test]
    fn positions_belong_to_lines() {
        let text = "ab\n\ncde\n";
        let lines = lines(text);
        assert_eq!(lines.count(), 4);
        let ranges: Vec<_> = (0..4).map(|row| lines.range(row)).collect();
        assert_eq!(ranges, [0..2, 3..3, 4..7, 8..8]);
        let rows: Vec<_> = (0..=8).map(|at| row_at(&lines, text, at)).collect();
        assert_eq!(rows, [0, 0, 0, 1, 2, 2, 2, 2, 3]);
        // Beyond the end is the last line.
        assert_eq!(lines.range(99), 8..8);
    }

    #[test]
    fn no_text_is_one_line() {
        let lines = lines("");
        assert_eq!((lines.count(), lines.range(0)), (1, 0..0));
    }
}
