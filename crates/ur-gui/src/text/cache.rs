//! Remembers how text was laid out. Most of what a user interface shows in a frame was there in the
//! last one too, and shaping is far more work than looking it up.

use std::hash::Hasher;
use std::ops::{Index, IndexMut};

use super::font::TextStyle;
use super::hash::{FastHasher, FastMap};
use super::layout::Paragraph;
use super::{FontId, Fonts, TextRequest};
use crate::id::is_same_text;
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
    is_rtl: Option<bool>,
}

impl Key {
    fn new(request: &TextRequest<'_>) -> Self {
        Self {
            font: request.font,
            style: request.style,
            size: request.size.to_bits(),
            density: request.density.to_bits(),
            is_rtl: request.is_rtl,
        }
    }

    /// Whether it is the one for a request. One after another, which is faster than making one to
    /// compare with.
    #[inline]
    fn is_for(&self, request: &TextRequest<'_>) -> bool {
        self.size == request.size.to_bits()
            && self.font == request.font
            && self.style == request.style
            && self.density == request.density.to_bits()
            && self.is_rtl == request.is_rtl
    }
}

/// The number of a [`Key`]. There are only a few of them, and a number is quick to compare.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct KeyId(u32);

impl KeyId {
    #[inline]
    fn hash(self, text: &str) -> u64 {
        let mut hasher = FastHasher::default();
        hasher.write_u64((text.len() as u64) << 32 | u64::from(self.0));
        hasher.write(text.as_bytes());
        hasher.finish()
    }
}

/// With more of them, for example while a size is being animated, all start over.
const MAX_KEYS: usize = 256;

#[derive(Debug, Default)]
struct Entry {
    key: KeyId,
    text: String,
    hash: u64,
    /// `None` if it is free.
    last_used: Option<u64>,
    paragraph: Paragraph,
}

/// Where the entry of a text was, by the address of the text. Labels are at the same one in every frame.
/// So this finds them without looking at all of their letters to find out where they might be.
#[derive(Debug)]
struct Recent([u32; RECENT]);

const RECENT: usize = 256;

impl Default for Recent {
    fn default() -> Self {
        Self([0; RECENT])
    }
}

impl Recent {
    #[inline]
    fn slot(text: &str) -> usize {
        let address = text.as_ptr() as u64 ^ (text.len() as u64) << 48;
        (address.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (u64::BITS - RECENT.ilog2())) as usize
    }
}

/// Paragraphs by their text. Two of them with the same hash take turns, which is slow but does not
/// happen.
#[derive(Debug, Default)]
pub(super) struct ParagraphCache {
    keys: Vec<Key>,
    /// The one asked for last, which is nearly always the next one too.
    last_key: usize,
    entries: Vec<Entry>,
    index: FastMap<u64, usize>,
    recent: Recent,
    /// Entries to use again, along with their memory.
    free: Vec<usize>,
    /// The one asked for last.
    last: usize,
    /// How many had to be shaped, in this frame and in the last one.
    shaped: usize,
    pub shaped_previous: usize,
}

impl Entry {
    #[inline]
    fn is(&self, key: KeyId, text: &str) -> bool {
        self.last_used.is_some() && self.key == key && is_same_text(&self.text, text)
    }
}

impl ParagraphCache {
    #[inline]
    fn key(&mut self, request: &TextRequest<'_>) -> KeyId {
        match self.keys.get(self.last_key) {
            Some(last) if last.is_for(request) => KeyId(self.last_key as u32),
            _ => self.find_key(request),
        }
    }

    #[cold]
    fn find_key(&mut self, request: &TextRequest<'_>) -> KeyId {
        let known = self.keys.iter().position(|key| key.is_for(request));
        self.last_key = known.unwrap_or_else(|| {
            if self.keys.len() == MAX_KEYS {
                self.clear();
                self.keys.clear();
            }
            self.keys.push(Key::new(request));
            self.keys.len() - 1
        });
        KeyId(self.last_key as u32)
    }

    /// The paragraph with all of the text of a request, if it is there.
    #[inline]
    pub fn whole(&mut self, request: &TextRequest<'_>, frame: u64) -> Option<&Paragraph> {
        let key = self.key(request);
        // Text with line breaks is never found, since only the parts of it are kept.
        let index = self.find(key, request.text, frame)?;
        Some(&self.entries[index].paragraph)
    }

    /// Notes the size of the paragraph asked for last.
    pub fn set_size(&mut self, size: Vec2) {
        self.entries[self.last].paragraph.size = Some(size);
    }

    #[inline]
    fn find(&mut self, key: KeyId, text: &str, frame: u64) -> Option<usize> {
        let slot = Recent::slot(text);
        let guess = self.recent.0[slot] as usize;
        if self.entries.get(guess).is_some_and(|e| e.is(key, text)) {
            self.last = guess;
        } else {
            self.last = *self.index.get(&key.hash(text))?;
            if !self.entries[self.last].is(key, text) {
                return None;
            }
            self.recent.0[slot] = self.last as u32;
        }
        self.entries[self.last].last_used = Some(frame);
        Some(self.last)
    }

    /// An entry for a text that is not there yet. What it contains is of another one.
    fn insert(&mut self, key: KeyId, text: &str, frame: u64) -> usize {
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
        self.shaped += 1;
        index
    }

    /// All that are kept, with the frame in which they were used last.
    pub fn iter(&self) -> impl Iterator<Item = (u64, &Paragraph)> {
        let entries = self.entries.iter();
        entries.filter_map(|entry| Some((entry.last_used?, &entry.paragraph)))
    }

    /// How many were used in the last frame, and how many there are.
    pub fn counts(&self, frame: u64) -> (usize, usize) {
        let kept = self.entries.iter().filter_map(|entry| entry.last_used);
        let used = kept.clone().filter(|&last| last + 1 >= frame).count();
        (used, kept.count())
    }

    /// Drops everything, for when fonts change.
    pub fn clear(&mut self) {
        self.retain(|_| false);
    }

    /// Drops what is no longer in use, from time to time.
    pub fn begin_frame(&mut self, frame: u64) {
        self.shaped_previous = std::mem::take(&mut self.shaped);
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
        let key = self.cache.key(request);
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
    fn make_paragraph(&mut self, request: &TextRequest<'_>, key: KeyId, text: &str) -> usize {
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
    fn find(cache: &mut ParagraphCache, key: KeyId, text: &str, frame: u64) -> (usize, bool) {
        match cache.find(key, text, frame) {
            Some(index) => (index, true),
            None => (cache.insert(key, text, frame), false),
        }
    }

    #[test]
    fn what_is_not_used_makes_room() {
        let mut cache = ParagraphCache::default();
        let request = TextRequest {
            text: "used",
            font: FontId::DEFAULT,
            style: TextStyle::default(),
            size: 0.0,
            density: 0.0,
            wrap_width: None,
            is_rtl: None,
        };
        let key = cache.key(&request);
        let other = cache.key(&TextRequest {
            size: 1.0,
            ..request
        });
        assert_eq!((cache.key(&request), key == other), (key, false));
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
        find(&mut cache, key, "used", 40);
        for frame in 41..80 {
            assert!(cache.whole(&request, frame).is_some());
            cache.begin_frame(frame + 1);
        }
        cache.clear();
        assert_eq!(cache.find(key, "used", 81), None);
    }
}
