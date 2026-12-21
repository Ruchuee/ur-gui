use std::hash::{BuildHasherDefault, Hasher};

use crate::id::short_to_u64;

/// A map for the small keys that are looked up for every character: far faster than the
/// standard library's default, which defends against keys chosen by an attacker.
pub(crate) type FastMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<FastHasher>>;

/// Multiplication by an odd constant, as in rustc's own hasher.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FastHasher(u64);

impl Hasher for FastHasher {
    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0xf135_7aea_2e62_a9c5);
    }

    #[inline]
    fn write_u32(&mut self, value: u32) {
        self.write_u64(value.into());
    }

    #[inline]
    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }

    fn write(&mut self, bytes: &[u8]) {
        let (chunks, tail) = bytes.as_chunks::<8>();
        for chunk in chunks {
            self.write_u64(u64::from_le_bytes(*chunk));
        }
        if !tail.is_empty() {
            self.write_u64(short_to_u64(tail));
        }
    }

    #[inline]
    fn finish(&self) -> u64 {
        // The map uses the lowest bits, and multiplication puts its best ones on top.
        self.0.rotate_left(26)
    }
}
