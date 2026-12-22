//! Text that is being edited: cursor, selection and undo, without anything on the screen.
//!
//! Takes the place of `imstb_textedit.h`. That works on bytes, and leaves it to the user of the
//! library to find the characters in them. This works on what people see as characters: an emoji
//! made of several parts, or a letter with an accent, is one step for the cursor.

use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::text::Caret;

/// More steps than this are forgotten, the oldest first.
const MAX_UNDO: usize = 1000;

/// What kind of change it is. Several of the same kind in a row are undone together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Typing,
    Deleting,
    Other,
}

/// A part of the text that was replaced.
#[derive(Clone, Debug)]
struct Change {
    at: usize,
    removed: String,
    inserted: String,
    /// The selection before: where it starts, and the cursor.
    before: (usize, usize),
    kind: Kind,
}

/// Whether the character is part of a word.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Editor {
    text: String,
    pub cursor: usize,
    /// The other end of the selection.
    pub anchor: usize,
    /// Where the cursor would like to be horizontally when it moves up and down.
    pub wanted_x: Option<f32>,
    /// Where a line is wrapped, the cursor can be at the end of the one or at the start of the
    /// next.
    pub prefers_line_end: bool,
    /// Where the direction of the text changes, the cursor is next to the character before it, and
    /// not next to the one after it.
    pub is_after: bool,
    undo: Vec<Change>,
    redo: Vec<Change>,
    /// Counts the changes.
    pub revision: u64,
}

impl Editor {
    /// Starts anew with another text.
    pub fn reset(&mut self, text: &str) {
        text.clone_into(&mut self.text);
        self.cursor = 0;
        self.anchor = 0;
        self.wanted_x = None;
        self.prefers_line_end = false;
        self.is_after = false;
        self.undo.clear();
        self.redo.clear();
        self.revision += 1;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    pub fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }

    /// Moves the cursor. If `select`, everything on the way is selected.
    pub fn move_to(&mut self, pos: usize, select: bool) {
        self.cursor = self.boundary(pos);
        if !select {
            self.anchor = self.cursor;
        }
        self.wanted_x = None;
        self.prefers_line_end = false;
        self.is_after = false;
    }

    /// The same, next to a certain character.
    pub fn move_to_caret(&mut self, caret: Caret, select: bool) {
        self.move_to(caret.at, select);
        self.is_after = caret.is_after;
    }

    pub fn caret(&self) -> Caret {
        Caret {
            at: self.cursor,
            is_after: self.is_after,
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
        self.is_after = true;
        self.wanted_x = None;
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.anchor = self.boundary(range.start);
        self.cursor = self.boundary(range.end);
        self.is_after = true;
        self.wanted_x = None;
    }

    /// The closest place at or before `pos` that is between two characters of UTF-8.
    fn boundary(&self, pos: usize) -> usize {
        let mut pos = pos.min(self.text.len());
        while !self.text.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    }

    /// The place after the character that starts at `pos`.
    pub fn next(&self, pos: usize) -> usize {
        // Most text is ASCII, for which this is one step, except for a line break of two bytes.
        let bytes = self.text.as_bytes();
        if let (Some(a), Some(b)) = (bytes.get(pos), bytes.get(pos + 1))
            && a.is_ascii()
            && b.is_ascii()
            && *a != b'\r'
        {
            return pos + 1;
        }
        let mut cursor = GraphemeCursor::new(pos, self.text.len(), true);
        cursor
            .next_boundary(&self.text, 0)
            .ok()
            .flatten()
            .unwrap_or(self.text.len())
    }

    /// The place before the character that ends at `pos`.
    pub fn previous(&self, pos: usize) -> usize {
        let mut cursor = GraphemeCursor::new(pos, self.text.len(), true);
        cursor
            .prev_boundary(&self.text, 0)
            .ok()
            .flatten()
            .unwrap_or(0)
    }

    /// The start of the word before `pos`, or that `pos` is in.
    pub fn word_start(&self, pos: usize) -> usize {
        let before = &self.text[..pos];
        // First whatever is no word, then the word.
        let end = before.trim_end_matches(|c: char| !is_word(c)).len();
        let start = before[..end]
            .split_word_bound_indices()
            .next_back()
            .map_or(0, |(at, _)| at);
        // What is one word to Unicode may consist of several, such as "can't".
        let word = &before[start..end];
        let within = word
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word(*c) || *c == '\'' || *c == '’')
            .last();
        start + within.map_or(0, |(at, _)| at)
    }

    /// The end of the word at or after `pos`.
    pub fn word_end(&self, pos: usize) -> usize {
        let rest = &self.text[pos..];
        let skipped = rest.find(is_word).unwrap_or(rest.len());
        pos + skipped + word_length(&rest[skipped..])
    }

    /// The start of the next word, which is where Ctrl+Right goes on Windows and Linux.
    pub fn next_word_start(&self, pos: usize) -> usize {
        let rest = &self.text[pos..];
        let word = if rest.starts_with(is_word) {
            word_length(rest)
        } else {
            0
        };
        let after = &rest[word..];
        pos + word + after.find(is_word).unwrap_or(after.len())
    }

    /// Whether a part of the text has more than spaces and punctuation.
    pub fn has_word(&self, range: Range<usize>) -> bool {
        self.text[range].contains(is_word)
    }

    /// The word or the space around a position, for a double click.
    pub fn word_at(&self, pos: usize) -> Range<usize> {
        let line = self.line_at(pos);
        let mut found = line.clone();
        for (at, part) in self.text[line.clone()].split_word_bound_indices() {
            let start = line.start + at;
            if start <= pos {
                found = start..start + part.len();
            }
        }
        // At the end of a word it is that word.
        if pos == found.start && pos > line.start && !self.text[pos..].starts_with(is_word) {
            let before = self.previous(pos);
            if self.text[before..].starts_with(is_word) {
                return self.word_start(pos)..pos;
            }
        }
        found
    }

    /// The line around a position, without the line break.
    pub fn line_at(&self, pos: usize) -> Range<usize> {
        let start = self.text[..pos].rfind('\n').map_or(0, |at| at + 1);
        let end = self.text[pos..]
            .find('\n')
            .map_or(self.text.len(), |at| pos + at);
        start..end
    }

    /// Replaces a part of the text, and puts the cursor behind it.
    pub fn replace(&mut self, range: Range<usize>, with: &str) {
        self.change(range, with, Kind::Other);
    }

    fn change(&mut self, range: Range<usize>, with: &str, kind: Kind) {
        let range = self.boundary(range.start)..self.boundary(range.end.max(range.start));
        if range.is_empty() && with.is_empty() {
            return;
        }
        let before = (self.anchor, self.cursor);
        self.redo.clear();
        if !self.merge(&range, with, kind) {
            if self.undo.len() >= MAX_UNDO {
                self.undo.remove(0);
            }
            self.undo.push(Change {
                at: range.start,
                removed: self.text[range.clone()].to_owned(),
                inserted: with.to_owned(),
                before,
                kind,
            });
        }
        self.text.replace_range(range.clone(), with);
        self.cursor = range.start + with.len();
        self.anchor = self.cursor;
        self.wanted_x = None;
        self.prefers_line_end = false;
        // Next to what was typed.
        self.is_after = true;
        self.revision += 1;
    }

    /// Makes it part of the last change, if it continues that.
    fn merge(&mut self, range: &Range<usize>, with: &str, kind: Kind) -> bool {
        let removed = &self.text[range.clone()];
        let Some(last) = self.undo.last_mut().filter(|last| last.kind == kind) else {
            return false;
        };
        match kind {
            Kind::Typing => {
                // Each word and each line is a step of its own.
                let starts_word = with.starts_with(is_word) && !last.inserted.ends_with(is_word);
                let continues = range.is_empty()
                    && range.start == last.at + last.inserted.len()
                    && !starts_word
                    && !with.contains('\n');
                if continues {
                    last.inserted.push_str(with);
                }
                continues
            }
            Kind::Deleting if range.end == last.at => {
                last.removed.insert_str(0, removed);
                last.at = range.start;
                true
            }
            Kind::Deleting if range.start == last.at => {
                last.removed.push_str(removed);
                true
            }
            _ => false,
        }
    }

    /// Types text in place of the selection. If `overwrite`, it also replaces as many characters
    /// after the cursor.
    pub fn insert(&mut self, text: &str, overwrite: bool) {
        let mut range = self.selection();
        if overwrite && range.is_empty() {
            for _ in text.graphemes(true) {
                if self.text[range.end..].starts_with('\n') {
                    break;
                }
                range.end = self.next(range.end);
            }
        }
        self.change(range, text, Kind::Typing);
    }

    /// Inserts text as one step of its own.
    pub fn paste(&mut self, text: &str) {
        self.change(self.selection(), text, Kind::Other);
    }

    /// Deletes the selection, or everything up to `to` if there is none.
    pub fn delete_to(&mut self, to: usize) {
        if self.has_selection() {
            self.change(self.selection(), "", Kind::Other);
        } else {
            let range = self.cursor.min(to)..self.cursor.max(to);
            self.change(range, "", Kind::Deleting);
        }
    }

    /// What is typed next is a step of its own.
    pub fn end_step(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.kind = Kind::Other;
        }
    }

    /// How many steps can be undone, and done again.
    pub fn steps(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }

    pub fn undo(&mut self) -> bool {
        let Some(change) = self.undo.pop() else {
            return false;
        };
        let end = change.at + change.inserted.len();
        self.text.replace_range(change.at..end, &change.removed);
        (self.anchor, self.cursor) = change.before;
        self.redo.push(change);
        self.after_undo();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(change) = self.redo.pop() else {
            return false;
        };
        let end = change.at + change.removed.len();
        self.text.replace_range(change.at..end, &change.inserted);
        self.cursor = change.at + change.inserted.len();
        self.anchor = self.cursor;
        self.undo.push(change);
        self.end_step();
        self.after_undo();
        true
    }

    fn after_undo(&mut self) {
        self.wanted_x = None;
        self.prefers_line_end = false;
        self.is_after = true;
        self.revision += 1;
    }
}

/// The length of the word at the start of a text.
fn word_length(text: &str) -> usize {
    let end = text
        .split_word_bound_indices()
        .take_while(|(at, part)| *at == 0 || part.starts_with(is_word))
        .take(1)
        .map(|(at, part)| at + part.len())
        .last()
        .unwrap_or(0);
    // Unicode keeps "a.b" together, but the cursor should stop in between.
    let word = &text[..end];
    word.find(|c: char| !is_word(c) && c != '\'' && c != '’')
        .unwrap_or(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(text: &str) -> Editor {
        let mut editor = Editor::default();
        editor.reset(text);
        editor
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut e = editor("hello world");
        e.select(0..5);
        e.insert("bye", false);
        assert_eq!(e.text(), "bye world");
        assert_eq!((e.cursor, e.anchor), (3, 3));
        e.insert("XY", true);
        assert_eq!(e.text(), "byeXYorld");
    }

    #[test]
    fn the_cursor_moves_by_what_people_see() {
        // A flag, a family, and a letter with an accent of its own.
        let text = "🇩🇪👨‍👩‍👧e\u{301}\r\nx";
        let mut e = editor(text);
        let mut stops = vec![0];
        while *stops.last().unwrap() < text.len() {
            stops.push(e.next(*stops.last().unwrap()));
        }
        assert_eq!(stops, [0, 8, 26, 29, 31, 32]);
        let mut back = vec![text.len()];
        while *back.last().unwrap() > 0 {
            back.push(e.previous(*back.last().unwrap()));
        }
        back.reverse();
        assert_eq!(back, stops);
        e.move_to(26, false);
        e.delete_to(e.previous(e.cursor));
        assert_eq!(e.text(), "🇩🇪e\u{301}\r\nx");
    }

    #[test]
    fn words() {
        let e = editor("let foo_bar = can't(x.y)");
        assert_eq!(e.next_word_start(0), 4);
        assert_eq!(e.next_word_start(4), 14);
        assert_eq!(e.word_end(0), 3);
        assert_eq!(e.word_end(3), 11);
        assert_eq!(e.word_end(14), 19);
        assert_eq!(e.word_end(19), 21);
        assert_eq!(e.word_start(24), 22);
        assert_eq!(e.word_start(22), 20);
        assert_eq!(e.word_start(14), 4);
        assert_eq!(e.word_start(4), 0);
        assert_eq!(e.word_start(0), 0);
        assert_eq!(e.word_at(6), 4..11);
        assert_eq!(e.word_at(11), 4..11);
        assert_eq!(e.word_at(12), 12..13);
    }

    #[test]
    fn words_of_other_languages() {
        let e = editor("grüße 日本");
        assert_eq!(e.next_word_start(0), 8);
        assert_eq!(e.word_at(1), 0..7);
        assert_eq!(e.word_start(e.text().len()), 11);
    }

    #[test]
    fn undo_goes_back_word_by_word() {
        let mut e = editor("");
        for c in "one two".chars() {
            e.insert(c.encode_utf8(&mut [0; 4]), false);
        }
        assert!(e.undo());
        assert_eq!(e.text(), "one ");
        assert!(e.undo());
        assert_eq!(e.text(), "");
        assert!(!e.undo());
        assert!(e.redo() && e.redo() && !e.redo());
        assert_eq!((e.text(), e.cursor), ("one two", 7));
        // Something new makes what was undone impossible to redo.
        e.undo();
        e.insert("x", false);
        assert!(!e.redo());
        assert_eq!(e.text(), "one x");
    }

    #[test]
    fn deleting_is_one_step() {
        let mut e = editor("abcdef");
        e.move_to(3, false);
        e.delete_to(e.previous(e.cursor));
        e.delete_to(e.previous(e.cursor));
        assert_eq!(e.text(), "adef");
        e.undo();
        assert_eq!((e.text(), e.cursor), ("abcdef", 3));
        e.delete_to(e.next(e.cursor));
        e.delete_to(e.next(e.cursor));
        assert_eq!(e.text(), "abcf");
        e.undo();
        assert_eq!((e.text(), e.cursor), ("abcdef", 3));
    }

    #[test]
    fn undo_restores_the_selection() {
        let mut e = editor("one two three");
        e.select(4..7);
        e.paste("2");
        e.undo();
        assert_eq!(e.selection(), 4..7);
    }

    #[test]
    fn lines() {
        let e = editor("ab\ncd\n");
        assert_eq!(e.line_at(1), 0..2);
        assert_eq!(e.line_at(2), 0..2);
        assert_eq!(e.line_at(3), 3..5);
        assert_eq!(e.line_at(6), 6..6);
    }
}
