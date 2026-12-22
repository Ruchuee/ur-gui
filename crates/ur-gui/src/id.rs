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
    #[inline]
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

    /// The [`child`](Self::child) for a name that is in the code of ur-gui. It never has the `###` that
    /// the user of a label may put there, so nobody has to look for it.
    #[inline]
    pub(crate) fn part(self, name: &'static str) -> Self {
        debug_assert!(!name.contains("###"));
        Self::from_hash(hash_bytes(self.raw().into(), name.as_bytes()))
    }

    /// The same as [`child`](Self::child), along with the [`visible_label`]. Nearly every widget
    /// needs both, and this looks at the label only once.
    #[inline]
    pub(crate) fn child_and_visible(self, label: &str) -> (Self, &str) {
        let (hash, has_marker) = hash_and_find::<b'#'>(self.raw().into(), label.as_bytes());
        if has_marker {
            return (self.child(label), visible_label(label));
        }
        (Self::from_hash(hash), label)
    }

    fn hash_label(seed: u32, label: &str) -> Self {
        let (hash, has_marker) = hash_and_find::<b'#'>(seed.into(), label.as_bytes());
        if has_marker {
            let hash = hash_bytes(seed.into(), hashed_part(label).as_bytes());
            return Self::from_hash(hash);
        }
        Self::from_hash(hash)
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

/// Not zero if this is one of the eight bytes.
#[inline]
fn find_in_word(word: u64, byte: u8) -> u64 {
    const LOW: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = LOW << 7;
    // Has a bit for a byte that is zero.
    let rest = word ^ (LOW * u64::from(byte));
    rest.wrapping_sub(LOW) & !rest & HIGH
}

/// Whether a byte is part of a text, eight at a time. The search of the standard library is made for
/// long texts, and labels are short.
#[inline]
pub(crate) fn has_byte(bytes: &[u8], byte: u8) -> bool {
    let find = |word: u64| find_in_word(word, byte);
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

/// Whether two short texts are the same. Longer ones are left to the standard library, which calls a
/// function for it that takes longer to get going than this takes.
#[inline]
pub(crate) fn is_same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let ends = |bytes: &[u8]| {
        let (first, last) = (bytes.first_chunk::<8>()?, bytes.last_chunk::<8>()?);
        Some([first, last].map(|part| u64::from_le_bytes(*part)))
    };
    match (ends(a), ends(b)) {
        // The two parts overlap or touch.
        (Some(a), Some(b)) if a[0] != b[0] || a[1] != b[1] => false,
        (Some(_), Some(_)) => a.len() <= 16 || a == b,
        _ => short_to_u64(a) == short_to_u64(b),
    }
}

#[inline]
fn hash_bytes(seed: u64, bytes: &[u8]) -> u64 {
    hash_and_find::<0>(seed, bytes).0
}

/// The hash of a text, and whether a byte is part of it.
#[inline]
fn hash_and_find<const BYTE: u8>(seed: u64, bytes: &[u8]) -> (u64, bool) {
    // The length keeps inputs apart that only differ in trailing zeros.
    let mut hash = mix(seed ^ MIX, (bytes.len() as u64) ^ 0xD6E8_FEB8_6659_FD93);
    let mut found = 0;
    let mut add = |word: u64| {
        hash = mix(hash ^ word, MIX);
        found |= find_in_word(word, BYTE);
    };
    let (chunks, tail) = bytes.as_chunks::<8>();
    for chunk in chunks {
        add(u64::from_le_bytes(*chunk));
    }
    if !tail.is_empty() {
        // Zeros are added to it, and nobody looks for these.
        add(short_to_u64(tail));
    }
    (mix(hash, 0xA076_1D64_78BD_642F), found != 0)
}

/// For finding out whether a text has changed.
pub(crate) fn hash_text(text: &str) -> u64 {
    hash_bytes(MIX, text.as_bytes())
}

struct IdHasher(u64);

impl Hasher for IdHasher {
    // Most keys are numbers, for which little of it is left when it is put right there.
    #[inline]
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

const GUESSES: usize = 64;

impl<T: std::fmt::Debug> std::fmt::Debug for Storage<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<T: Clone> Clone for Storage<T> {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            guesses: [const { AtomicU32::new(0) }; GUESSES],
        }
    }
}

impl<T> Default for Storage<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            guesses: [const { AtomicU32::new(0) }; GUESSES],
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
    fn texts_are_compared_whole() {
        for len in 0..40 {
            let text = "x".repeat(len);
            assert!(is_same_text(&text, &text.clone()), "{len}");
            assert!(!is_same_text(&text, &"x".repeat(len + 1)), "{len}");
            for at in 0..len {
                let other: String = (0..len).map(|i| if i == at { 'y' } else { 'x' }).collect();
                assert!(!is_same_text(&text, &other), "{at} of {len}");
            }
        }
    }

    #[test]
    fn id_and_visible_label_agree_with_asking_for_them_one_by_one() {
        let scope = Id::new("scope");
        let labels = [
            "",
            "Save",
            "Save##2",
            "Frame 1###main",
            "a###b###c",
            "C# code",
            "#",
            "##",
            "###",
            "A label that is longer than others",
            "A label that is longer than others##1",
        ];
        for label in labels {
            let expected = (scope.child(label), visible_label(label));
            assert_eq!(scope.child_and_visible(label), expected, "{label}");
            let hash = hash_bytes(scope.raw().into(), hashed_part(label).as_bytes());
            assert_eq!(expected.0, Id::from_hash(hash), "{label}");
        }
        for name in ["#CLOSE", "##ComboPopup", "a name of a part"] {
            assert_eq!(scope.part(name), scope.child(name), "{name}");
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
