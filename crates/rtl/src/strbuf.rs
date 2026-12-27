//! Growing Unicode strings (`RtlMultiAppendUnicodeStringBuffer`,
//! `RtlAppendPathElement`, D1277) over a program's
//! `RTL_UNICODE_STRING_BUFFER`: a string whose bytes are the program's
//! static buffer until they do not fit, then a heap block.
//!
//! The structure and its rules are phnt's: the string is what is in the
//! buffer, always with a terminator behind it; a block that is not the
//! static buffer is the heap's.

use nt_types::NtStatus;

use crate::field;
use crate::mem::{At, Heap, Memory, Word};

/// `RTL_UNICODE_STRING_BUFFER`: a `UNICODE_STRING` and an `RTL_BUFFER`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct StringBuffer<P> {
    pub length: u16,
    pub maximum_length: u16,
    pub text: P,
    pub buffer: P,
    pub static_buffer: P,
    pub size: P,
    pub static_size: P,
    pub minimum: [u8; 2],
}

type Buffer<M> = StringBuffer<<M as Memory>::Ptr>;

const _: () = assert!(size_of::<StringBuffer<u64>>() == 56 && size_of::<StringBuffer<u32>>() == 28);

/// The longest string: its terminator is still in `MaximumLength`.
const LONGEST: u64 = 0xFFFC;

/// Make the buffer hold `len` bytes and keep what it holds.
fn ensure<M: Heap>(m: &mut M, at: u64, len: u64) -> Result<(), NtStatus> {
    let size_at = field!(at, Buffer<M>, size);
    if m.ptr(size_at) >= len {
        return Ok(());
    }
    let buffer_at = field!(at, Buffer<M>, buffer);
    let (old, fixed) = (m.ptr(buffer_at), m.ptr(field!(at, Buffer<M>, static_buffer)));
    if old == fixed && m.ptr(field!(at, Buffer<M>, static_size)) >= len {
        m.set_ptr(size_at, len);
        return Ok(());
    }
    let new = m.allocate(len);
    if new == 0 {
        return Err(NtStatus::NO_MEMORY);
    }
    let held = u64::from(m.get(field!(at, Buffer<M>, length)));
    m.copy(new, old, held);
    if old != fixed {
        m.free(old);
    }
    m.set_ptr(buffer_at, new);
    m.set_ptr(size_at, len);
    Ok(())
}

/// Append the pieces, each an address and its bytes.
fn append<M: Heap>(m: &mut M, at: u64, pieces: impl Fn(&M, u64) -> (u64, u64), count: u64) -> Result<(), NtStatus> {
    let length_at = field!(at, Buffer<M>, length);
    let mut len = u64::from(m.get(length_at));
    let total = (0..count).try_fold(len, |sum, i| Some(sum + pieces(m, i).1).filter(|&n| n <= LONGEST));
    let total = total.ok_or(NtStatus::NAME_TOO_LONG)?;
    // A piece may be the string itself: read them all before it moves.
    let own = m.ptr(field!(at, Buffer<M>, buffer));
    ensure(m, at, total + 2)?;
    let text = m.ptr(field!(at, Buffer<M>, buffer));
    for i in 0..count {
        let (from, n) = pieces(m, i);
        let from = if (own..own + len.max(1)).contains(&from) { from - own + text } else { from };
        m.copy(text + len, from, n);
        len += n;
    }
    m.set(At::<u16>::new(text).add(len / 2), 0);
    let size = m.ptr(field!(at, Buffer<M>, size)).min(0xFFFE);
    m.set(length_at, len as u16);
    m.set(field!(at, Buffer<M>, maximum_length), size as u16);
    m.set_ptr(field!(at, Buffer<M>, text), text);
    Ok(())
}

/// The buffer and length of the `UNICODE_STRING` at `at`.
fn string<M: Memory>(m: &M, at: u64) -> (u64, u64) {
    let text = m.ptr(crate::mem::At::new(at + M::Ptr::BYTES));
    (text, u64::from(m.read_u16(at) & !1))
}

/// `RtlMultiAppendUnicodeStringBuffer`: the `count` `UNICODE_STRING`s at
/// `sources` behind the string at `at`; nothing changes on a failure.
pub fn append_strings<M: Heap>(m: &mut M, at: u64, sources: u64, count: u32) -> Result<(), NtStatus> {
    append(m, at, |m, i| string(m, sources + i * 2 * M::Ptr::BYTES), count.into())
}

/// `RtlAppendPathElement`: the `UNICODE_STRING` at `element` behind the path
/// at `at`, with one separator between them: the path's own `\` or `/`, else the
/// element's, else a `\`. The result ends with one if the path or the element
/// did; an empty element changes nothing (native run 52106714478, D1416). The
/// separator put at the end is a `\` for a path that had one and a `/` for one
/// that had that (only the two were seen). No flag is known.
pub fn append_path<M: Heap>(m: &mut M, flags: u32, at: u64, element: u64) -> Result<(), NtStatus> {
    const BACKSLASH: u16 = b'\\' as u16;
    let separator = |c: u16| (c == BACKSLASH || c == u16::from(b'/')).then_some(c);
    if flags != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let held = u64::from(m.get(field!(at, Buffer<M>, length)));
    let (from, n) = string(m, element);
    if n == 0 {
        return append(m, at, |_, _| (from, n), 1);
    }
    let text = At::<u16>::new(m.ptr(field!(at, Buffer<M>, buffer)));
    let ends = if held == 0 { None } else { separator(m.get(text.add(held / 2 - 1))) };
    let units = At::<u16>::new(from);
    let (starts, closed) = (separator(m.get(units)), separator(m.get(units.add(n / 2 - 1))));
    let block = m.allocate(4);
    if block == 0 {
        return Err(NtStatus::NO_MEMORY);
    }
    let two = At::<u16>::new(block);
    m.set(two, BACKSLASH);
    m.set(two.add(1), ends.unwrap_or(BACKSLASH));
    let between = if ends.is_none() && starts.is_none() { 2 } else { 0 };
    let skip = if ends.is_some() && starts.is_some() { 2 } else { 0 };
    let after = if ends.is_some() && closed.is_none() { 2 } else { 0 };
    let r = append(m, at, |_, i| [(block, between), (from + skip, n - skip), (block + 2, after)][i as usize], 3);
    m.free(block);
    r
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::String;
    use std::vec::Vec;

    use super::*;
    use crate::mem::testing::Fake;

    fn put(m: &mut Fake<impl Word>, s: &str) -> u64 {
        let units: Vec<u16> = s.encode_utf16().collect();
        let at = m.alloc(2 * units.len() as u64);
        for (i, u) in units.iter().enumerate() {
            m.set(At::<u16>::new(at).add(i as u64), *u);
        }
        at
    }

    fn strings<P: Word>(m: &mut Fake<P>, texts: &[&str]) -> u64 {
        let at = m.alloc(2 * P::BYTES * texts.len() as u64);
        for (i, s) in texts.iter().enumerate() {
            let (one, text) = (at + 2 * P::BYTES * i as u64, put(m, s));
            m.write_u16(one, 2 * s.encode_utf16().count() as u16);
            m.set_ptr(crate::mem::At::new(one + P::BYTES), text);
        }
        at
    }

    /// An empty string over a static buffer of `room` bytes.
    fn buffer<P: Word>(m: &mut Fake<P>, room: u64) -> u64 {
        let (at, fixed) = (m.alloc(size_of::<StringBuffer<P>>() as u64), m.alloc(room));
        m.fill(at, size_of::<StringBuffer<P>>() as u64, 0);
        for p in [
            field!(at, StringBuffer<P>, text),
            field!(at, StringBuffer<P>, buffer),
            field!(at, StringBuffer<P>, static_buffer),
        ] {
            m.set_ptr(p, fixed);
        }
        m.set_ptr(field!(at, StringBuffer<P>, size), room);
        m.set_ptr(field!(at, StringBuffer<P>, static_size), room);
        at
    }

    fn text<P: Word>(m: &Fake<P>, at: u64) -> String {
        let (s, n) = string(m, at);
        assert_eq!(m.get(At::<u16>::new(s).add(n / 2)), 0, "no terminator");
        assert!(u64::from(m.get(At::<u16>::new(at).add(1))) >= n + 2);
        let units: Vec<u16> = (0..n / 2).map(|i| m.get(At::<u16>::new(s).add(i))).collect();
        String::from_utf16(&units).unwrap()
    }

    fn run<P: Word>() {
        let mut m = Fake::<P>::default();
        let at = buffer(&mut m, 16);
        let three = strings(&mut m, &["ab", "", "cde"]);
        append_strings(&mut m, at, three, 3).unwrap();
        assert_eq!((text(&m, at).as_str(), m.blocks.len()), ("abcde", 0));
        append_strings(&mut m, at, three, 3).unwrap();
        assert_eq!((text(&m, at).as_str(), m.blocks.len()), ("abcdeabcde", 1));
        // Itself, while it moves to a bigger block.
        append_strings(&mut m, at, at, 1).unwrap();
        assert_eq!((text(&m, at).as_str(), m.blocks.len()), ("abcdeabcdeabcdeabcde", 1));
        m.fail_after = Some(0);
        assert_eq!(append_strings(&mut m, at, at, 1), Err(NtStatus::NO_MEMORY));
        assert_eq!(text(&m, at).len(), 20);
        m.fail_after = None;
        let long = strings(&mut m, &[&"x".repeat(0x7FFE)]);
        assert_eq!(append_strings(&mut m, at, long, 1), Err(NtStatus::NAME_TOO_LONG));

        let at = buffer(&mut m, 8);
        for (element, path) in [
            ("", ""),
            ("a", "\\a"),
            ("\\b", "\\a\\b"),
            ("", "\\a\\b"),
            ("c", "\\a\\b\\c"),
            ("dir\\", "\\a\\b\\c\\dir\\"),
            ("\\d", "\\a\\b\\c\\dir\\d\\"),
        ] {
            let e = strings(&mut m, &[element]);
            append_path(&mut m, 0, at, e).unwrap();
            assert_eq!(text(&m, at), path);
        }
        // Run 52106714478's.
        for (start, element, path) in [
            ("C:", "a", "C:\\a"),
            ("C:", "b\\", "C:\\b\\"),
            ("C:\\", "a", "C:\\a\\"),
            ("a", "b\\", "a\\b\\"),
            ("a", "\\b", "a\\b"),
            ("a\\", "\\b", "a\\b\\"),
            ("a", "", "a"),
            ("", "a", "\\a"),
            ("", "\\", "\\"),
            ("a/", "b", "a/b/"),
            ("a", "/b", "a/b"),
        ] {
            let (at, both) = (buffer(&mut m, 32), strings(&mut m, &[start, element]));
            append_strings(&mut m, at, both, 1).unwrap();
            append_path(&mut m, 0, at, both + 2 * P::BYTES).unwrap();
            assert_eq!(text(&m, at), path, "{start} {element}");
        }
        assert_eq!(append_path(&mut m, 1, at, long), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(m.blocks.len(), 2, "one block for each string");
    }

    #[test]
    fn strings_grow_in_both_widths() {
        run::<u32>();
        run::<u64>();
    }
}
