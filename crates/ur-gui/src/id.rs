//! Widget identifiers and storage keyed by them.
//!
//! Ported from `imgui.cpp`, "MISC HELPERS/UTILITIES (String, Format, Hash functions)" and
//! "ImGuiStorage". The hash itself is ur-gui's own: upstream's CRC32 goes byte by byte,
//! this one takes eight at a time.

use std::hash::{Hash, Hasher};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU32, Ordering};

/// Identifies a widget, a window or any other piece of state across frames.
///
/// An ID is a hash of a label or key, combined with the ID of the scope it is in. There is
/// no "null" ID: absence is `Option<Id>`, which is no larger.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(NonZeroU32);

impl Id {
    /// The ID of a label outside any scope.
    ///
    /// Everything up to and including the last `###` is ignored, so that `"Frame 1###main"`
    /// and `"Frame 2###main"` are the same widget.
    pub fn new(label: &str) -> Self {
        Self::hash_label(0, label)
    }

    /// The ID of a label inside the scope this ID stands for. See [`Id::new`].
    #[must_use]
    pub fn child(self, label: &str) -> Self {
        Self::hash_label(self.raw(), label)
    }

    /// The ID of any hashable key inside the scope this ID stands for.
    #[must_use]
    pub fn key(self, key: impl Hash) -> Self {
        // The extra bit keeps a key apart from the label that consists of the same bytes.
        let mut hasher = IdHasher(u64::from(self.raw()) | 1 << 32);
        key.hash(&mut hasher);
        Self::from_hash(hasher.0)
    }

    #[inline]
    pub const fn raw(self) -> u32 {
        self.0.get()
    }

    /// Rebuilds an ID from [`raw`](Self::raw), for instance out of a settings file.
    /// 0 is not an ID.
    #[inline]
    pub const fn from_raw(raw: u32) -> Option<Self> {
        match NonZeroU32::new(raw) {
            Some(raw) => Some(Self(raw)),
            None => None,
        }
    }

    fn hash_label(seed: u32, label: &str) -> Self {
        Self::from_hash(hash_bytes(u64::from(seed), hashed_part(label).as_bytes()))
    }

    #[inline]
    fn from_hash(hash: u64) -> Self {
        let folded = (hash >> 32) as u32 ^ hash as u32;
        Self(NonZeroU32::new(folded).unwrap_or(NonZeroU32::MIN))
    }
}

impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Id({:#010X})", self.raw())
    }
}

/// The part of a label that is shown: everything before the first `##`.
pub fn visible_label(label: &str) -> &str {
    match find_marker(label.as_bytes(), 2) {
        Some(at) => &label[..at],
        None => label,
    }
}

/// The part of a label that identifies the widget: everything after the last `###`.
fn hashed_part(label: &str) -> &str {
    let mut rest = label;
    while let Some(at) = find_marker(rest.as_bytes(), 3) {
        rest = &rest[at + 3..];
    }
    rest
}

/// Where there are this many `#` in a row for the first time.
#[inline]
fn find_marker(bytes: &[u8], count: usize) -> Option<usize> {
    // Nearly all labels are done here, and this is much faster than looking for all of it.
    if !has_byte(bytes, b'#') {
        return None;
    }
    let mut found = 0;
    bytes.iter().enumerate().find_map(|(i, &byte)| {
        found = if byte == b'#' { found + 1 } else { 0 };
        (found == count).then(|| i + 1 - count)
    })
}

/// Whether a byte is part of a text, eight at a time. The search of the standard library is made for
/// long texts, and labels are short.
#[inline]
pub(crate) fn has_byte(bytes: &[u8], byte: u8) -> bool {
    const LOW: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = LOW << 7;
    let wanted = LOW * u64::from(byte);
    // Has a bit for a byte that is zero.
    let find = |word: u64| {
        let rest = word ^ wanted;
        rest.wrapping_sub(LOW) & !rest & HIGH
    };
    let (chunks, tail) = bytes.as_chunks::<8>();
    if let Some(last) = bytes.last_chunk::<8>() {
        // The last ones overlap those before.
        let words = chunks.iter().chain([last]);
        return words.fold(0, |found, word| found | find(u64::from_le_bytes(*word))) != 0;
    }
    // What is beyond the end is zero, and that is not looked for.
    find(short_to_u64(tail)) != 0
}

const MIX: u64 = 0x9E37_79B9_7F4A_7C15;

/// Multiplies to 128 bits and folds the halves together, which spreads every input bit
/// over the whole result.
#[inline]
fn mix(a: u64, b: u64) -> u64 {
    let product = u128::from(a) * u128::from(b);
    product as u64 ^ (product >> 64) as u64
}

/// Up to eight bytes as a number, as if followed by zeros. Copying them into an array first would
/// make the processor wait for that.
#[inline]
pub(crate) fn short_to_u64(bytes: &[u8]) -> u64 {
    let len = bytes.len();
    if let (Some(first), Some(last)) = (bytes.first_chunk::<4>(), bytes.last_chunk::<4>()) {
        // The two overlap, where they agree.
        let [first, last] = [first, last].map(|part| u64::from(u32::from_le_bytes(*part)));
        first | last << ((len - 4) * 8)
    } else if len > 0 {
        let at = |i: usize| u64::from(bytes[i]) << (i * 8);
        at(0) | at(len / 2) | at(len - 1)
    } else {
        0
    }
}

#[inline]
fn hash_bytes(seed: u64, bytes: &[u8]) -> u64 {
    // The length keeps inputs apart that only differ in trailing zeros.
    let mut hash = mix(seed ^ MIX, (bytes.len() as u64) ^ 0xD6E8_FEB8_6659_FD93);
    let (chunks, tail) = bytes.as_chunks::<8>();
    for chunk in chunks {
        hash = mix(hash ^ u64::from_le_bytes(*chunk), MIX);
    }
    if !tail.is_empty() {
        hash = mix(hash ^ short_to_u64(tail), MIX);
    }
    mix(hash, 0xA076_1D64_78BD_642F)
}

/// For finding out whether a text has changed.
pub(crate) fn hash_text(text: &str) -> u64 {
    hash_bytes(MIX, text.as_bytes())
}

struct IdHasher(u64);

impl Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        self.0 = hash_bytes(self.0, bytes);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// A map from [`Id`] to a value.
///
/// A sorted array: lookups are a binary search over contiguous memory, and insertion, which
/// is rare for widget state, shifts the entries behind it. Asking again for one of the last few is
/// even faster.
pub struct Storage<T> {
    entries: Vec<(Id, T)>,
    /// Where those were that have been asked for, by the lowest bits of their IDs. Any value is fine,
    /// so threads do not have to agree on it.
    guesses: [AtomicU32; GUESSES],
}

const GUESSES: usize = 16;

impl<T: std::fmt::Debug> std::fmt::Debug for Storage<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<T: Clone> Clone for Storage<T> {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            guesses: Default::default(),
        }
    }
}

impl<T> Default for Storage<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            guesses: Default::default(),
        }
    }
}

impl<T> Storage<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, id: Id) -> Option<&T> {
        self.search(id).ok().map(|at| &self.entries[at].1)
    }

    pub fn get_mut(&mut self, id: Id) -> Option<&mut T> {
        self.search(id).ok().map(|at| &mut self.entries[at].1)
    }

    /// The value for `id`, inserting `default()` first when there is none.
    pub fn get_or_insert_with(&mut self, id: Id, default: impl FnOnce() -> T) -> &mut T {
        let at = match self.search(id) {
            Ok(at) => at,
            Err(at) => {
                self.entries.insert(at, (id, default()));
                at
            }
        };
        &mut self.entries[at].1
    }

    /// Sets the value for `id` and returns the previous one.
    pub fn insert(&mut self, id: Id, value: T) -> Option<T> {
        match self.search(id) {
            Ok(at) => Some(std::mem::replace(&mut self.entries[at].1, value)),
            Err(at) => {
                self.entries.insert(at, (id, value));
                None
            }
        }
    }

    pub fn remove(&mut self, id: Id) -> Option<T> {
        self.search(id).ok().map(|at| self.entries.remove(at).1)
    }

    /// Drops the entries for which `keep` returns false.
    pub fn retain(&mut self, mut keep: impl FnMut(Id, &mut T) -> bool) {
        self.entries.retain_mut(|(id, value)| keep(*id, value));
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// All entries, ordered by ID.
    pub fn iter(&self) -> impl Iterator<Item = (Id, &T)> {
        self.entries.iter().map(|(id, value)| (*id, value))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Id, &mut T)> {
        self.entries.iter_mut().map(|(id, value)| (*id, value))
    }

    #[inline]
    fn search(&self, id: Id) -> Result<usize, usize> {
        let guess = &self.guesses[id.raw() as usize % GUESSES];
        let at = guess.load(Ordering::Relaxed) as usize;
        if self.entries.get(at).is_some_and(|entry| entry.0 == id) {
            return Ok(at);
        }
        let found = self.entries.binary_search_by_key(&id, |entry| entry.0);
        if let Ok(at) = found {
            guess.store(at as u32, Ordering::Relaxed);
        }
        found
    }
}

impl<T> Extend<(Id, T)> for Storage<T> {
    /// Adds many entries and sorts once, which beats inserting them one by one. When an ID
    /// occurs more than once, the last value wins.
    fn extend<I: IntoIterator<Item = (Id, T)>>(&mut self, iter: I) {
        self.entries.extend(iter);
        // The sort is stable, so equal IDs stay in insertion order. `dedup_by` hands us the
        // later entry first and removes it: keep its value.
        self.entries.sort_by_key(|entry| entry.0);
        self.entries.dedup_by(|later, earlier| {
            let same = later.0 == earlier.0;
            if same {
                std::mem::swap(later, earlier);
            }
            same
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn short_strings_are_read_whole() {
        let bytes = [1, 2, 3, 4, 5, 6, 7, 8];
        for len in 0..=8 {
            let mut padded = [0; 8];
            padded[..len].copy_from_slice(&bytes[..len]);
            assert_eq!(short_to_u64(&bytes[..len]), u64::from_le_bytes(padded));
        }
    }

    #[test]
    fn bytes_are_found_wherever_they_are() {
        for len in 0..40 {
            let mut bytes = vec![b'"'; len];
            assert!(!has_byte(&bytes, b'#'), "{len}");
            for at in 0..len {
                bytes[at] = b'#';
                assert!(has_byte(&bytes, b'#'), "{at} of {len}");
                bytes[at] = 0xff;
            }
        }
    }

    #[test]
    fn labels_follow_the_marker_rules() {
        assert_ne!(Id::new("Save"), Id::new("Save##2"));
        assert_eq!(Id::new("Frame 1###main"), Id::new("Frame 2###main"));
        assert_eq!(Id::new("a###b###main"), Id::new("main"));
        assert_eq!(visible_label("Save##2"), "Save");
        assert_eq!(visible_label("Save###2"), "Save");
        assert_eq!(visible_label("C# code"), "C# code");
        assert_eq!(visible_label("Größe##ü"), "Größe");
    }

    #[test]
    fn scopes_separate_equal_labels() {
        let (a, b) = (Id::new("a"), Id::new("b"));
        assert_ne!(a.child("x"), b.child("x"));
        assert_ne!(a.key(1), a.key(2));
        assert_ne!(a.key(1), b.key(1));
        assert_eq!(a.key("row"), a.key("row"));
    }

    #[test]
    fn hashes_do_not_collide_on_typical_labels() {
        let mut seen = HashSet::new();
        let root = Id::new("window");
        for i in 0..5000 {
            assert!(seen.insert(root.child(&format!("Item {i}"))));
            assert!(seen.insert(root.key(i)));
        }
        // Lengths around the 8-byte block size, including trailing zeros.
        for len in 0..32 {
            assert!(seen.insert(root.child(&"\0".repeat(len))));
        }
    }

    #[test]
    fn storage_keeps_the_last_value() {
        let (a, b) = (Id::new("a"), Id::new("b"));
        let mut storage = Storage::new();
        assert_eq!(storage.insert(a, 1), None);
        assert_eq!(storage.insert(a, 2), Some(1));
        *storage.get_or_insert_with(b, || 10) += 1;
        assert_eq!((storage.get(a), storage.get(b)), (Some(&2), Some(&11)));
        storage.extend([(b, 5), (a, 6), (b, 7)]);
        assert_eq!((storage.get(a), storage.get(b)), (Some(&6), Some(&7)));
        assert_eq!(storage.len(), 2);
        assert_eq!(storage.remove(a), Some(6));
        assert_eq!(storage.get(a), None);
    }
}
