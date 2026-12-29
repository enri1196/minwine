//! Growing Unicode strings (`RtlMultiAppendUnicodeStringBuffer`,
//! `RtlAppendPathElement`, D1277) over a program's
//! `RTL_UNICODE_STRING_BUFFER`: a string whose bytes are the program's
//! static buffer until they do not fit, then a heap block.
//!
//! The structure and its rules are phnt's: the string is what is in the
//! buffer, always with a terminator behind it; a block that is not the
//! static buffer is the heap's.

use nt_types::NtStatus;
use nt_types::layout::PAGE_SIZE;

use crate::field;
use crate::mem::{At, Heap, Memory};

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

/// A text of the process's.
#[derive(Clone, Copy, Debug)]
pub struct Text {
    pub at: At<u16>,
    pub units: u32,
}

/// What goes behind the string.
#[derive(Clone, Copy, Debug)]
enum Piece {
    Text(Text),
    Unit(u16),
}

impl Piece {
    fn bytes(self) -> u64 {
        match self {
            Piece::Text(text) => 2 * u64::from(text.units),
            Piece::Unit(_) => 2,
        }
    }
}

/// Look at a byte of every page of `bytes` bytes at `at`, for a fault now.
fn touch<M: Memory>(m: &M, at: At<u16>, bytes: u64) {
    let Some(last) = bytes.checked_sub(1) else { return };
    for i in (0..last).step_by(PAGE_SIZE as usize).chain([last]) {
        core::hint::black_box(m.get(at.cast::<u8>().add(i)));
    }
}

/// A [`StringBuffer`]'s fields, each read once (D1429).
#[derive(Clone, Copy)]
struct State {
    /// The bytes that it holds.
    length: u64,
    buffer: At<u16>,
    fixed: At<u16>,
    size: u64,
    fixed_size: u64,
}

impl State {
    fn read<M: Memory>(m: &M, at: At<Buffer<M>>) -> State {
        let at = at.addr();
        State {
            length: m.get(field!(at, Buffer<M>, length)).into(),
            buffer: At::new(m.ptr(field!(at, Buffer<M>, buffer))),
            fixed: At::new(m.ptr(field!(at, Buffer<M>, static_buffer))),
            size: m.ptr(field!(at, Buffer<M>, size)),
            fixed_size: m.ptr(field!(at, Buffer<M>, static_size)),
        }
    }

    /// Has it a block of the heap's?
    fn has_block(&self) -> bool {
        self.buffer.addr() != self.fixed.addr()
    }

    /// Append the pieces. What the call reads and writes of the program's is looked at
    /// before a block is made, and the structure names the new block before the old one
    /// is freed.
    fn append<M: Heap>(
        self,
        m: &mut M,
        at: At<Buffer<M>>,
        pieces: impl Iterator<Item = Piece> + Clone,
    ) -> Result<(), NtStatus> {
        let total = |sum: u64, piece: Piece| Some(sum + piece.bytes()).filter(|&n| n <= LONGEST);
        let need = 2 + pieces.clone().try_fold(self.length, total).ok_or(NtStatus::NAME_TOO_LONG)?;
        for piece in pieces.clone() {
            if let Piece::Text(text) = piece {
                touch(m, text.at, piece.bytes());
            }
        }
        let length_at = field!(at.addr(), Buffer<M>, length);
        let (text, size) = if self.size >= need {
            (self.buffer, self.size)
        } else if !self.has_block() && self.fixed_size >= need {
            (self.buffer, need)
        } else {
            touch(m, self.buffer, self.length);
            m.set(length_at, self.length as u16);
            let new = m.allocate(need);
            if new == 0 {
                return Err(NtStatus::NO_MEMORY);
            }
            m.copy(new, self.buffer.addr(), self.length);
            (At::new(new), need)
        };
        // A piece may be the string itself, whose old block is still there.
        let mut len = self.length;
        for piece in pieces {
            let to = text.cast::<u8>().add(len);
            match piece {
                Piece::Text(from) => m.copy(to.addr(), from.at.addr(), piece.bytes()),
                Piece::Unit(unit) => m.set(to.cast(), unit),
            }
            len += piece.bytes();
        }
        m.set(text.cast::<u8>().add(len).cast(), 0u16);
        let at = at.addr();
        m.set_ptr(field!(at, Buffer<M>, buffer), text.addr());
        m.set_ptr(field!(at, Buffer<M>, size), size);
        m.set_ptr(field!(at, Buffer<M>, text), text.addr());
        m.set(field!(at, Buffer<M>, maximum_length), size.min(0xFFFE) as u16);
        m.set(length_at, len as u16);
        if text.addr() != self.buffer.addr() && self.has_block() {
            m.free(self.buffer.addr());
        }
        Ok(())
    }
}

/// `RtlMultiAppendUnicodeStringBuffer`: the texts of `sources` behind the string at
/// `at`; nothing changes on a failure.
pub fn append_strings<M: Heap>(
    m: &mut M,
    at: At<StringBuffer<M::Ptr>>,
    sources: impl Iterator<Item = Text> + Clone,
) -> Result<(), NtStatus> {
    State::read(m, at).append(m, at, sources.map(Piece::Text))
}

/// `RtlAppendPathElement`: `element` behind the path
/// at `at`, with one separator between them: the path's own `\` or `/`, else the
/// element's, else a `\`. The result ends with one if the path or the element
/// did; an empty element changes nothing (native run 52106714478, D1416). The
/// separator put at the end is a `\` for a path that had one and a `/` for one
/// that had that (only the two were seen). No flag is known.
pub fn append_path<M: Heap>(
    m: &mut M,
    flags: u32,
    at: At<StringBuffer<M::Ptr>>,
    element: Text,
) -> Result<(), NtStatus> {
    const BACKSLASH: u16 = b'\\' as u16;
    let separator = |c: u16| (c == BACKSLASH || c == u16::from(b'/')).then_some(c);
    if flags != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let state = State::read(m, at);
    let Some(last) = element.units.checked_sub(1) else {
        return state.append(m, at, [Piece::Text(element)].into_iter());
    };
    let ends = if state.length < 2 { None } else { separator(m.get(state.buffer.add(state.length / 2 - 1))) };
    let (starts, closed) = (separator(m.get(element.at)), separator(m.get(element.at.add(last.into()))));
    let between = if ends.is_none() && starts.is_none() { Some(Piece::Unit(BACKSLASH)) } else { None };
    let skip = u32::from(ends.is_some() && starts.is_some());
    let rest = Text { at: element.at.add(skip.into()), units: element.units - skip };
    let after = ends.filter(|_| closed.is_none()).map(Piece::Unit);
    state.append(m, at, [between, Some(Piece::Text(rest)), after].into_iter().flatten())
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::String;
    use std::vec::Vec;

    use super::*;
    use crate::mem::Word;
    use crate::mem::testing::Fake;

    fn put(m: &mut Fake<impl Word>, s: &str) -> u64 {
        let units: Vec<u16> = s.encode_utf16().collect();
        let at = m.alloc(2 * units.len() as u64);
        for (i, u) in units.iter().enumerate() {
            m.set(At::<u16>::new(at).add(i as u64), *u);
        }
        at
    }

    fn strings(m: &mut Fake<impl Word>, texts: &[&str]) -> Vec<Text> {
        let one = |s: &&str| Text { at: At::new(put(m, s)), units: s.encode_utf16().count() as u32 };
        texts.iter().map(one).collect()
    }

    /// The string of the buffer at `at`.
    fn string<P: Word>(m: &Fake<P>, at: At<StringBuffer<P>>) -> Text {
        let text = m.ptr(field!(at.addr(), StringBuffer<P>, text));
        Text { at: At::new(text), units: u32::from(m.get(field!(at.addr(), StringBuffer<P>, length))) / 2 }
    }

    fn append<P: Word>(m: &mut Fake<P>, at: At<StringBuffer<P>>, texts: &[Text]) -> Result<(), NtStatus> {
        append_strings(m, at, texts.iter().copied())
    }

    /// An empty string over a static buffer of `room` bytes.
    fn buffer<P: Word>(m: &mut Fake<P>, room: u64) -> At<StringBuffer<P>> {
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
        At::new(at)
    }

    fn text<P: Word>(m: &Fake<P>, at: At<StringBuffer<P>>) -> String {
        let s = string(m, at);
        let n = u64::from(s.units);
        assert_eq!(m.get(s.at.add(n)), 0, "no terminator");
        assert!(u64::from(m.get(field!(at.addr(), StringBuffer<P>, maximum_length))) >= 2 * n + 2);
        let units: Vec<u16> = (0..n).map(|i| m.get(s.at.add(i))).collect();
        String::from_utf16(&units).unwrap()
    }

    fn run<P: Word>() {
        let mut m = Fake::<P>::default();
        let at = buffer(&mut m, 16);
        let three = strings(&mut m, &["ab", "", "cde"]);
        append(&mut m, at, &three).unwrap();
        assert_eq!((text(&m, at).as_str(), m.blocks.len()), ("abcde", 0));
        append(&mut m, at, &three).unwrap();
        assert_eq!((text(&m, at).as_str(), m.blocks.len()), ("abcdeabcde", 1));
        // Itself, while it moves to a bigger block.
        let own = string(&m, at);
        append(&mut m, at, &[own]).unwrap();
        assert_eq!((text(&m, at).as_str(), m.blocks.len()), ("abcdeabcdeabcdeabcde", 1));
        m.fail_after = Some(0);
        let own = string(&m, at);
        assert_eq!(append(&mut m, at, &[own]), Err(NtStatus::NO_MEMORY));
        assert_eq!(text(&m, at).len(), 20);
        m.fail_after = None;
        let long = strings(&mut m, &[&"x".repeat(0x7FFE)]);
        assert_eq!(append(&mut m, at, &long), Err(NtStatus::NAME_TOO_LONG));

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
            append_path(&mut m, 0, at, e[0]).unwrap();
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
            append(&mut m, at, &both[..1]).unwrap();
            append_path(&mut m, 0, at, both[1]).unwrap();
            assert_eq!(text(&m, at), path, "{start} {element}");
        }
        assert_eq!(append_path(&mut m, 1, at, long[0]), Err(NtStatus::INVALID_PARAMETER));
        assert_eq!(m.blocks.len(), 2, "one block for each string");
    }

    #[test]
    fn strings_grow_in_both_widths() {
        run::<u32>();
        run::<u64>();
    }
}
