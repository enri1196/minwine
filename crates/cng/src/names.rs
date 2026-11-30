//! Comparing a program's NUL-terminated UTF-16 string with a list of names.
//!
//! The string is read through a callback, one unit at a time, and only as
//! far as a comparison needs: reading stops at the NUL or at the first unit
//! no name still matches, so a short or unterminated string next to an
//! unmapped page faults no sooner than a string compare would. At most 64
//! names, each at most 64 units.

/// How a string compared with a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matched {
    /// The empty string.
    Empty,
    /// Name `i`, exactly.
    Exact(usize),
    /// Name `i` in another ASCII case, with the mask of the units whose case
    /// differs (bit `j` for unit `j`).
    OtherCase(usize, u32),
    /// No name.
    None,
}

/// ASCII-insensitive equality of two units.
pub fn same_folded(a: u16, b: u16) -> bool {
    a == b || (a < 0x80 && b < 0x80 && (a as u8).eq_ignore_ascii_case(&(b as u8)))
}

/// Compare the string `read` gives with `names` (case-sensitively, and
/// case-insensitively in ASCII).
pub fn compare(names: &[&str], mut read: impl FnMut(usize) -> u16) -> Matched {
    debug_assert!(names.len() <= 64);
    let unit = |n: &str, i: usize| n.encode_utf16().nth(i);
    let all = if names.len() == 64 { u64::MAX } else { (1u64 << names.len()) - 1 };
    let (mut exact, mut folded) = (all, all);
    let mut flips = [0u32; 64];
    let mut i = 0usize;
    loop {
        let c = read(i);
        if c == 0 {
            if i == 0 {
                return Matched::Empty;
            }
            let ends = |k: usize| names[k].encode_utf16().count() == i;
            if let Some(k) = (0..names.len()).find(|&k| exact >> k & 1 != 0 && ends(k)) {
                return Matched::Exact(k);
            }
            if let Some(k) = (0..names.len()).find(|&k| folded >> k & 1 != 0 && ends(k)) {
                return Matched::OtherCase(k, flips[k]);
            }
            return Matched::None;
        }
        for (k, name) in names.iter().enumerate() {
            match unit(name, i) {
                Some(u) => {
                    if u != c {
                        exact &= !(1 << k);
                    }
                    if !same_folded(u, c) {
                        folded &= !(1 << k);
                    } else if u != c && i < 32 {
                        flips[k] |= 1 << i;
                    }
                }
                None => {
                    exact &= !(1 << k);
                    folded &= !(1 << k);
                }
            }
        }
        if exact | folded == 0 {
            return Matched::None;
        }
        i += 1;
    }
}

/// [`compare`] over a string held in memory (host tests, and names the DLL
/// has already copied), ending at its end or its first NUL.
pub fn compare_units(names: &[&str], s: &[u16]) -> Matched {
    compare(names, |i| s.get(i).copied().unwrap_or(0))
}
