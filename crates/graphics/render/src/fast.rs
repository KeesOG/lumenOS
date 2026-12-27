//! Hash maps for what is looked up many times a frame. The standard maps hash with SipHash: safe against chosen
//! keys, and the largest single item of the shell's own profile (docs/SPEED.md). Some keys here come from apps (a
//! node's id, a text), so a plain fast hash would let one app pick keys that all collide and stall the shell for
//! everyone. This one multiplies with secrets drawn at random in each process, and folds the whole 128-bit product:
//! as quick as a plain one, and which keys collide cannot be known from outside.

use std::hash::{BuildHasher, Hasher};
use std::sync::OnceLock;

pub type FastMap<K, V> = std::collections::HashMap<K, V, FastState>;
pub type FastSet<K> = std::collections::HashSet<K, FastState>;

#[derive(Clone, Copy, Debug)]
pub struct FastState([u64; 2]);

impl Default for FastState {
    fn default() -> FastState {
        static SECRET: OnceLock<[u64; 2]> = OnceLock::new();
        // The standard library's own keys are random in each process: two words out of them. Odd, so no
        // multiplication loses bits.
        FastState(*SECRET.get_or_init(|| {
            let s = std::collections::hash_map::RandomState::new();
            [s.hash_one(1u8) | 1, s.hash_one(2u8) | 1]
        }))
    }
}

impl BuildHasher for FastState {
    type Hasher = FastHasher;
    fn build_hasher(&self) -> FastHasher {
        FastHasher { at: self.0[0], by: self.0[1] }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FastHasher {
    at: u64,
    by: u64,
}

/// An even number (the secret is odd, so the two together stay odd) with bits all over: the golden ratio's.
const FINISH: u64 = 0x9E37_79B9_7F4A_7C14;

/// The whole 128-bit product, its halves laid over each other.
#[inline]
fn fold(a: u64, b: u64) -> u64 {
    let p = u128::from(a).wrapping_mul(u128::from(b));
    p as u64 ^ (p >> 64) as u64
}

impl Hasher for FastHasher {
    fn finish(&self) -> u64 {
        // Mixed once more: after one product, ids in a row still lie in a line, and with some secrets that line
        // falls on few of a table's buckets.
        fold(self.at, FINISH ^ self.by)
    }
    #[inline]
    fn write_u64(&mut self, v: u64) {
        // (Turned before the next word goes in: a zero product still depends on what came before.)
        self.at = fold(self.at ^ v, self.by).wrapping_add(self.by).rotate_left(23);
    }
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.write_u64(u64::from_le_bytes(*w));
        }
        // The tail, and how long it was: "a" and "a\0" are two keys.
        let mut last = [0u8; 8];
        for (to, from) in last.iter_mut().zip(rest) {
            *to = *from;
        }
        self.write_u64(u64::from_le_bytes(last) ^ (bytes.len() as u64) << 56);
    }
    #[inline]
    fn write_u8(&mut self, v: u8) {
        self.write_u64(u64::from(v));
    }
    #[inline]
    fn write_u16(&mut self, v: u16) {
        self.write_u64(u64::from(v));
    }
    #[inline]
    fn write_u32(&mut self, v: u32) {
        self.write_u64(u64::from(v));
    }
    #[inline]
    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }
    #[inline]
    fn write_isize(&mut self, v: isize) {
        self.write_u64(v as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ids in a row, ids far apart and texts spread over a table's buckets (its low bits) and its tags (the top 7
    /// bits) about as well as chance would, whatever secrets a process drew.
    #[test]
    fn keys_spread_with_any_secret() {
        let random = std::collections::hash_map::RandomState::new();
        let texts: Vec<String> = (0..4096).map(|i| format!("row {i}")).collect();
        for round in 0..300u64 {
            let s = FastState([random.hash_one(round) | 1, random.hash_one(!round) | 1]);
            let ids: Vec<u64> = (0..4096u64).map(|i| s.hash_one(i)).collect();
            let far: Vec<u64> = (0..4096u64).map(|i| s.hash_one(i << 41 | 1 << 40)).collect();
            let text: Vec<u64> = texts.iter().map(|t| s.hash_one(t)).collect();
            for (what, h) in [("ids", ids), ("far", far), ("text", text)] {
                for part in [0u32, 52] {
                    let mut n = [0u32; 4096];
                    h.iter().for_each(|h| n[(h >> part & 4095) as usize] += 1);
                    // By chance the fullest of 4096 holds 6 to 8, and one in a million sets holds over 12.
                    let most = n.iter().max().copied().unwrap_or(0);
                    assert!(most <= 16, "{what}, bits from {part}: {most} with {s:?}");
                }
            }
            assert_ne!(s.hash_one("a"), s.hash_one("a\0"));
        }
    }
}
