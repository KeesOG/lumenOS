//! Vendor edge (D78): memory tagging (Arm MTE) for the maker's programs (AUDIT S20).
//!
//! What it stops (D90): an attacker who sends a driver's program input that writes past a buffer or into memory already
//! freed, the commonest way in. With tagging the processor compares a tag in each heap pointer with the memory's, and
//! the program ends instead of being taken over.
//!
//! A program's own C library turns it on: Android's (12 and newer) reads this variable before anything else, ahead of
//! the system's properties and the program's own note (AOSP `libc/bionic/libc_init_mte.cpp`, `heap_tagging.cpp`). The
//! kernel forgets the mode at every `exec` (`Documentation/arch/arm64/memory-tagging-extension.rst`), so init cannot set
//! it for a program. An older library does not know the variable: nothing changes.

/// The variable, and the mode that costs least: a wrong access is seen at the next entry to the kernel, or at once on
/// the cores that prefer that (the C library allows both).
pub const ON: (&str, &str) = ("MEMTAG_OPTIONS", "async");

/// The processor and kernel both have it: the kernel's own word for it (`AT_HWCAP2`, `HWCAP2_MTE`), which a phone whose
/// bootloader keeps tagging off does not give.
pub fn here() -> bool {
    std::fs::read("/proc/self/auxv").is_ok_and(|a| in_auxv(&a))
}

fn in_auxv(auxv: &[u8]) -> bool {
    const AT_HWCAP2: u64 = 26;
    const MTE: u64 = 1 << 18;
    let (pairs, _) = auxv.as_chunks::<16>();
    let word = |b: &[u8]| b.first_chunk::<8>().map_or(0, |w| u64::from_le_bytes(*w));
    pairs.iter().any(|p| word(p) == AT_HWCAP2 && word(p.get(8..).unwrap_or(&[])) & MTE != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_kernels_word_counts() {
        let v = |pairs: &[(u64, u64)]| -> Vec<u8> {
            pairs.iter().flat_map(|(k, v)| [k.to_le_bytes(), v.to_le_bytes()].concat()).collect()
        };
        assert!(in_auxv(&v(&[(16, 0xff), (26, 1 << 18 | 3), (0, 0)])));
        // The same bit of the first word is something else; and a processor without it; and cut short.
        assert!(!in_auxv(&v(&[(16, 1 << 18), (26, 3), (0, 0)])));
        assert!(!in_auxv(&v(&[(26, 1 << 18)])[..12]));
        assert!(!in_auxv(&[]));
    }
}
