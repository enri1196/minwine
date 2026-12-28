//! Environment blocks (`RtlQueryEnvironmentVariable_U`,
//! `RtlSetEnvironmentVariable`, `RtlExpandEnvironmentStrings_U`).
//!
//! A block is UTF-16 `NAME=value\0`... `\0`. Names compare
//! case-insensitively (upcased units). A name may start with `=` (the
//! per-drive `=C:` variables), so the separator is the first `=` after the
//! first unit. Blocks are read as UTF-16LE bytes, because guest buffers may
//! be unaligned.

use crate::case::upcase;

const EQ: u16 = b'=' as u16;
const PCT: u16 = b'%' as u16;

fn unit(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[2 * i], b[2 * i + 1]])
}

/// The entries of a block: (start, end) of each `NAME=value`, in units.
/// The block ends at an empty entry or at the end of the slice.
pub fn entries(block: &[u8]) -> impl Iterator<Item = (usize, usize)> + '_ {
    let n = block.len() / 2;
    let mut i = 0;
    core::iter::from_fn(move || {
        if i >= n || unit(block, i) == 0 {
            return None;
        }
        let start = i;
        while i < n && unit(block, i) != 0 {
            i += 1;
        }
        let end = i;
        i += 1;
        Some((start, end))
    })
}

/// The size of a block in units, including the final empty entry's NUL.
pub fn block_units(block: &[u8]) -> usize {
    let mut last = 0;
    for (_, end) in entries(block) {
        last = end + 1;
    }
    (last + 1).min(block.len() / 2)
}

/// Where the `=` of the entry `start..end` is.
fn separator(block: &[u8], start: usize, end: usize) -> Option<usize> {
    (start + 1..end).find(|&i| unit(block, i) == EQ)
}

fn name_eq(block: &[u8], start: usize, sep: usize, name: &[u16]) -> bool {
    sep - start == name.len() && (start..sep).zip(name).all(|(i, &c)| upcase(unit(block, i)) == upcase(c))
}

/// The value of `name`: its (start, length) in units.
pub fn find(block: &[u8], name: &[u16]) -> Option<(usize, usize)> {
    entries(block).find_map(|(s, e)| {
        let sep = separator(block, s, e)?;
        name_eq(block, s, sep, name).then_some((sep + 1, e - sep - 1))
    })
}

/// Is `name` a valid variable name to set: not empty, no `=` after the
/// first unit, no NUL?
pub fn valid_name(name: &[u16]) -> bool {
    !name.is_empty() && !name[1..].contains(&EQ) && !name.contains(&0)
}

/// Units the block produced by [`set`] needs at most.
pub fn set_len(block: &[u8], name: &[u16], value: Option<&[u16]>) -> usize {
    block_units(block) + name.len() + value.map_or(0, |v| v.len()) + 2
}

/// A copy of `block` with `name` set to `value` (or removed when `None`)
/// into `out` (at least [`set_len`] units, as bytes). A new variable goes
/// where it sorts (case-insensitively), as Windows keeps blocks sorted; one that
/// is there keeps its name as it is written there (native run 52290304004).
/// Returns the units written.
pub fn set(block: &[u8], name: &[u16], value: Option<&[u16]>, out: &mut [u8]) -> usize {
    let mut w = 0;
    let mut put = |out: &mut [u8], c: u16| {
        out[2 * w..2 * w + 2].copy_from_slice(&c.to_le_bytes());
        w += 1;
    };
    let mut done = value.is_none();
    let write_value = |out: &mut [u8], put: &mut dyn FnMut(&mut [u8], u16)| {
        put(out, EQ);
        for &c in value.unwrap_or(&[]) {
            put(out, c);
        }
        put(out, 0);
    };
    let write_new = |out: &mut [u8], put: &mut dyn FnMut(&mut [u8], u16)| {
        for &c in name {
            put(out, c);
        }
        write_value(out, put);
    };
    for (s, e) in entries(block) {
        let sep = separator(block, s, e).unwrap_or(e);
        if name_eq(block, s, sep, name) {
            // The new value (or nothing) takes the entry's place.
            if !done {
                for i in s..sep {
                    put(out, unit(block, i));
                }
                write_value(out, &mut put);
                done = true;
            }
            continue;
        }
        if !done {
            let this = (s..sep).map(|i| upcase(unit(block, i)));
            if name.iter().map(|&c| upcase(c)).cmp(this) == core::cmp::Ordering::Less {
                write_new(out, &mut put);
                done = true;
            }
        }
        for i in s..e {
            put(out, unit(block, i));
        }
        put(out, 0);
    }
    if !done {
        write_new(out, &mut put);
    }
    put(out, 0);
    w
}

/// `%NAME%` references in `src` expanded with `lookup`, into `out`. A
/// reference to a missing variable, or a `%` without a closing one, stays
/// as it is. Returns the units the full result needs, and how many are in `out`:
/// those before the first value, or unit of `src`, that does not fit whole
/// (native run 52290304004).
pub fn expand(
    src: &[u16],
    lookup: impl Fn(&[u16]) -> Option<(usize, usize)>,
    block: &[u8],
    out: &mut [u16],
) -> (usize, usize) {
    let (mut n, mut written) = (0, 0);
    let mut push = |len: usize, at: &dyn Fn(usize) -> u16| {
        if n == written
            && let Some(to) = out.get_mut(n..n + len)
        {
            to.iter_mut().enumerate().for_each(|(i, u)| *u = at(i));
            written += len;
        }
        n += len;
    };
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        if c == PCT
            && let Some(len) = src[i + 1..].iter().position(|&x| x == PCT)
            && len > 0
            && let Some((vs, vl)) = lookup(&src[i + 1..i + 1 + len])
        {
            push(vl, &|i| unit(block, vs + i));
            i += len + 2;
            continue;
        }
        push(1, &|_| c);
        i += 1;
    }
    (n, written)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    fn block(vars: &[&str]) -> Vec<u8> {
        let mut b = Vec::new();
        for v in vars {
            b.extend(v.encode_utf16().flat_map(u16::to_le_bytes));
            b.extend([0, 0]);
        }
        b.extend([0, 0]);
        b
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn get(b: &[u8], name: &str) -> Option<String> {
        let (s, l) = find(b, &w(name))?;
        Some(String::from_utf16(&(s..s + l).map(|i| unit(b, i)).collect::<Vec<_>>()).unwrap())
    }

    fn names(b: &[u8]) -> Vec<String> {
        entries(b).map(|(s, e)| String::from_utf16(&(s..e).map(|i| unit(b, i)).collect::<Vec<_>>()).unwrap()).collect()
    }

    #[test]
    fn find_is_case_insensitive_and_handles_drive_variables() {
        let b = block(&["=C:=C:\\work", "Path=C:\\x", "TEMP=C:\\work", "EMPTY="]);
        assert_eq!(get(&b, "PATH").as_deref(), Some("C:\\x"));
        assert_eq!(get(&b, "temp").as_deref(), Some("C:\\work"));
        assert_eq!(get(&b, "=C:").as_deref(), Some("C:\\work"));
        assert_eq!(get(&b, "EMPTY").as_deref(), Some(""));
        assert_eq!(get(&b, "TEM"), None);
        assert_eq!(get(&b, "C:"), None);
        assert_eq!(block_units(&b), b.len() / 2);
    }

    #[test]
    fn set_replaces_inserts_sorted_and_removes() {
        let b = block(&["A=1", "C=3"]);
        let run = |name: &str, value: Option<&str>| {
            let (n, v) = (w(name), value.map(w));
            let mut out = std::vec![0u8; 2 * set_len(&b, &n, v.as_deref())];
            let len = set(&b, &n, v.as_deref(), &mut out);
            out.truncate(2 * len);
            out
        };
        assert_eq!(names(&run("b", Some("2"))), ["A=1", "b=2", "C=3"]);
        assert_eq!(names(&run("a", Some("x"))), ["A=x", "C=3"]);
        assert_eq!(names(&run("Z", Some(""))), ["A=1", "C=3", "Z="]);
        assert_eq!(names(&run("C", None)), ["A=1"]);
        assert_eq!(names(&run("Q", None)), ["A=1", "C=3"], "removing a missing variable");
        let out = run("A", None);
        assert_eq!(&out[out.len() - 4..], &[0, 0, 0, 0], "double NUL at the end");
        assert!(valid_name(&w("=C:")));
        assert!(!valid_name(&w("A=B")));
        assert!(!valid_name(&[]));
    }

    #[test]
    fn expansion() {
        let b = block(&["HOME=C:\\work", "X=%Y%"]);
        let src = w("%home%\\a;%missing%;%;100%;%X%");
        let mut out = std::vec![0u16; 64];
        let (n, written) = expand(&src, |name| find(&b, name), &b, &mut out);
        assert_eq!(n, written);
        assert_eq!(String::from_utf16(&out[..n]).unwrap(), "C:\\work\\a;%missing%;%;100%;%Y%");
        let mut small = [0u16; 4];
        assert_eq!(expand(&src, |name| find(&b, name), &b, &mut small), (n, 0), "the needed size");
        // A value is there whole or not at all, and nothing comes after it then.
        for (room, there) in [(0, ""), (1, "<"), (4, "<"), (8, "<C:\\work"), (9, "<C:\\work>")] {
            let mut out = std::vec![0u16; room];
            let (n, written) = expand(&w("<%HOME%>"), |name| find(&b, name), &b, &mut out);
            assert_eq!((n, String::from_utf16(&out[..written]).unwrap().as_str()), (9, there));
        }
    }
}
