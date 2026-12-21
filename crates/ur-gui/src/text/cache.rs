//! Remembers how text was laid out. Most of what a user interface shows in a frame was there in the
//! last one too, and shaping is far more work than looking it up.

use std::hash::Hasher;
use std::ops::{Index, IndexMut};

use super::font::TextStyle;
use super::hash::{FastHasher, FastMap};
use super::layout::Paragraph;
use super::{FontId, Fonts, TextRequest};
use crate::math::{F26Dot6, Vec2};

/// What was not used for this many frames is dropped. That is also how often it is looked for.
const UNUSED_FRAMES: u64 = 8;

/// All that glyphs depend on, apart from the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Key {
    font: FontId,
    style: TextStyle,
    size: u32,
    density: u32,
}

impl Key {
    fn new(request: &TextRequest<'_>) -> Self {
        Self {
            font: request.font,
            style: request.style,
            size: request.size.to_bits(),
            density: request.density.to_bits(),
        }
    }

    fn hash(&self, text: &str) -> u64 {
        let mut hasher = FastHasher::default();
        let weight = self.style.weight.map_or(0, |weight| weight.get());
        let italic = match self.style.italic {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        };
        hasher.write_u32(self.font.0);
        hasher.write_u32(u32::from(weight) << 2 | italic);
        hasher.write_u64(u64::from(self.size) << 32 | u64::from(self.density));
        hasher.write_usize(text.len());
        hasher.write(text.as_bytes());
        hasher.finish()
    }
}

#[derive(Debug, Default)]
struct Entry {
    key: Key,
    text: String,
    hash: u64,
    /// `None` if it is free.
    last_used: Option<u64>,
    paragraph: Paragraph,
}

/// Paragraphs by their text. Two of them with the same hash take turns, which is slow but does not
/// happen.
#[derive(Debug, Default)]
pub(super) struct ParagraphCache {
    entries: Vec<Entry>,
    index: FastMap<u64, usize>,
    /// Entries to use again, along with their memory.
    free: Vec<usize>,
    /// The one asked for last. Text is often measured right before it is drawn.
    last: usize,
}

impl Entry {
    #[inline]
    fn is(&self, key: Key, text: &str) -> bool {
        self.last_used.is_some() && self.key == key && self.text == text
    }
}

impl ParagraphCache {
    /// The paragraph asked for last, if it is this one.
    #[inline]
    pub fn last(&mut self, request: &TextRequest<'_>, frame: u64) -> Option<&Paragraph> {
        let entry = self.entries.get_mut(self.last)?;
        if !entry.is(Key::new(request), request.text) {
            return None;
        }
        entry.last_used = Some(frame);
        Some(&entry.paragraph)
    }

    /// Notes the size of the paragraph asked for last.
    pub fn set_size(&mut self, size: Vec2) {
        self.entries[self.last].paragraph.size = Some(size);
    }

    fn find(&mut self, key: Key, text: &str, frame: u64) -> Option<usize> {
        let last = self.entries.get(self.last);
        if !last.is_some_and(|entry| entry.is(key, text)) {
            self.last = *self.index.get(&key.hash(text))?;
            if !self.entries[self.last].is(key, text) {
                return None;
            }
        }
        self.entries[self.last].last_used = Some(frame);
        Some(self.last)
    }

    /// An entry for a text that is not there yet. What it contains is of another one.
    fn insert(&mut self, key: Key, text: &str, frame: u64) -> usize {
        let hash = key.hash(text);
        let index = self.index.get(&hash).copied().or_else(|| self.free.pop());
        let index = index.unwrap_or_else(|| {
            self.entries.push(Entry {
                text: String::with_capacity(32),
                paragraph: Paragraph::for_label(),
                ..Entry::default()
            });
            // All of them may become free at once.
            self.free.reserve(self.entries.capacity());
            self.entries.len() - 1
        });
        let entry = &mut self.entries[index];
        entry.key = key;
        entry.text.clear();
        entry.text.push_str(text);
        entry.hash = hash;
        entry.last_used = Some(frame);
        self.index.insert(hash, index);
        self.last = index;
        index
    }

    /// Drops everything, for when fonts change.
    pub fn clear(&mut self) {
        self.retain(|_| false);
    }

    /// Drops what is no longer in use, from time to time.
    pub fn begin_frame(&mut self, frame: u64) {
        if frame.is_multiple_of(UNUSED_FRAMES) {
            self.retain(|last_used| last_used + UNUSED_FRAMES >= frame);
        }
    }

    fn retain(&mut self, keep: impl Fn(u64) -> bool) {
        for (i, entry) in self.entries.iter_mut().enumerate() {
            if entry.last_used.is_some_and(|last_used| !keep(last_used)) {
                entry.last_used = None;
                self.index.remove(&entry.hash);
                self.free.push(i);
            }
        }
    }
}

impl Index<usize> for ParagraphCache {
    type Output = Paragraph;

    fn index(&self, index: usize) -> &Paragraph {
        &self.entries[index].paragraph
    }
}

impl IndexMut<usize> for ParagraphCache {
    fn index_mut(&mut self, index: usize) -> &mut Paragraph {
        &mut self.entries[index].paragraph
    }
}

impl Fonts {
    /// The layout of text without line breaks. That of the request does not matter.
    pub(crate) fn paragraph(&mut self, request: &TextRequest<'_>, text: &str) -> &Paragraph {
        let index = self.find_paragraph(request, text);
        &self.cache[index]
    }

    pub(super) fn find_paragraph(&mut self, request: &TextRequest<'_>, text: &str) -> usize {
        let key = Key::new(request);
        let index = match self.cache.find(key, text, self.frame) {
            Some(index) => index,
            None => self.make_paragraph(request, key, text),
        };
        let width = request.wrap_width;
        let width = width.map(|width| F26Dot6::from_f32(width * request.density));
        self.cache[index].wrap(text, width);
        index
    }

    #[cold]
    fn make_paragraph(&mut self, request: &TextRequest<'_>, key: Key, text: &str) -> usize {
        let index = self.cache.insert(key, text, self.frame);
        let mut paragraph = std::mem::take(&mut self.cache[index]);
        let (glyphs, runs) = (&mut paragraph.glyphs, &mut paragraph.runs);
        let is_rtl = self.shape(request, text, glyphs, runs);
        paragraph.reset(is_rtl);
        self.cache[index] = paragraph;
        index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a paragraph is, and whether it was there before.
    fn find(cache: &mut ParagraphCache, key: Key, text: &str, frame: u64) -> (usize, bool) {
        match cache.find(key, text, frame) {
            Some(index) => (index, true),
            None => (cache.insert(key, text, frame), false),
        }
    }

    #[test]
    fn what_is_not_used_makes_room() {
        let key = Key::default();
        let other = Key { size: 1, ..key };
        let mut cache = ParagraphCache::default();
        let used = find(&mut cache, key, "used", 1);
        assert_eq!(find(&mut cache, key, "used", 1), (used.0, true));
        let unused = find(&mut cache, key, "unused", 1);
        assert!(!unused.1);
        // The same text in another size is another one.
        assert!(!find(&mut cache, other, "used", 1).1);
        assert_eq!(find(&mut cache, key, "used", 2), (used.0, true));

        for frame in 3..40 {
            assert_eq!(find(&mut cache, key, "used", frame), (used.0, true));
            if frame % 2 == 0 {
                assert!(find(&mut cache, other, "used", frame).1);
            }
            cache.begin_frame(frame + 1);
        }
        // Its memory goes to the next one.
        assert_eq!(find(&mut cache, key, "new", 40), (unused.0, false));
        assert!(!find(&mut cache, key, "unused", 40).1);
        // Asking for the same one again counts too.
        let request = TextRequest {
            text: "used",
            font: FontId::DEFAULT,
            style: TextStyle::default(),
            size: 0.0,
            density: 0.0,
            wrap_width: None,
        };
        find(&mut cache, key, "used", 40);
        for frame in 41..80 {
            assert!(cache.last(&request, frame).is_some());
            cache.begin_frame(frame + 1);
        }
        cache.clear();
        assert_eq!(cache.find(key, "used", 81), None);
    }
}
