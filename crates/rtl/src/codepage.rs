//! Code page tables (`RtlInitCodePageTable`, the `*CustomCP*` functions,
//! D1167): a `CPTABLEINFO` (phnt, ntifs.h) that points into the words of an
//! NLS code page file.
//!
//! The file's words (a rule seen only by running Wine, whose tables Windows'
//! programs read): a header (its size in words, the code page, the bytes of its longest
//! character, four default characters, twelve lead byte limits), the count
//! of words from the next one to the reverse table, 256 characters, a count
//! of glyphs with as many words behind it, and the count and offsets of the
//! lead bytes. The place of each table was seen by handing Wine a table of
//! our own; Wine's source was not read.

use crate::field;
use crate::mem::{At, Memory};

/// `CPTABLEINFO`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct CpTableInfo<P> {
    pub code_page: u16,
    pub maximum_character_size: u16,
    pub default_char: u16,
    pub uni_default_char: u16,
    pub trans_default_char: u16,
    pub trans_uni_default_char: u16,
    pub dbcs_code_page: u16,
    pub lead_byte: [u8; 12],
    pub multi_byte_table: P,
    pub wide_char_table: P,
    pub dbcs_ranges: P,
    pub dbcs_offsets: P,
}

const _: () = assert!(size_of::<CpTableInfo<u64>>() == 64 && size_of::<CpTableInfo<u32>>() == 44);

type Table<M> = CpTableInfo<<M as Memory>::Ptr>;

/// `CP_UTF8`.
pub const UTF8: u16 = 65001;

/// `RtlInitCodePageTable`: fill the table at `out` from the file at `base`.
pub fn init<M: Memory>(m: &mut M, base: u64, out: u64) {
    let word = |i: u64| base + 2 * i;
    m.fill(out, size_of::<Table<M>>() as u64, 0);
    m.copy(out, word(1), 12);
    let lead = core::mem::offset_of!(Table<M>, lead_byte) as u64;
    m.copy(out + lead, word(7), 12);
    if m.read_u16(word(1)) == UTF8 {
        return;
    }
    let tables = u64::from(m.read_u16(word(0)));
    let chars = tables + 1;
    let glyphs = chars + 256;
    let ranges = glyphs + 1 + u64::from(m.read_u16(word(glyphs)));
    let dbcs = m.read_u16(word(ranges)) != 0;
    m.set(field!(out, Table<M>, dbcs_code_page), dbcs.into());
    m.set_ptr(field!(out, Table<M>, multi_byte_table), word(chars));
    m.set_ptr(field!(out, Table<M>, wide_char_table), word(chars + u64::from(m.read_u16(word(tables)))));
    m.set_ptr(field!(out, Table<M>, dbcs_ranges), word(ranges));
    m.set_ptr(field!(out, Table<M>, dbcs_offsets), if dbcs { word(ranges + 1) } else { 0 });
}

/// Whether the table at `table` is UTF-8's.
pub fn is_utf8<M: Memory>(m: &M, table: u64) -> bool {
    m.get(field!(table, Table<M>, code_page)) == UTF8
}

/// What a conversion did: the bytes written, and whether they are all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Done {
    pub bytes: u32,
    pub whole: bool,
}

/// `RtlCustomCPToUnicodeN`: the `len` bytes at `src` to at most `room` bytes
/// of units at `dst`. A lead byte without its trail byte is U+0000
/// *(inferred)*.
pub fn to_unicode<M: Memory>(m: &mut M, table: u64, dst: u64, room: u32, src: u64, len: u32) -> Done {
    let chars = m.ptr(field!(table, Table<M>, multi_byte_table));
    let offsets = m.ptr(field!(table, Table<M>, dbcs_offsets));
    let dbcs = m.get(field!(table, Table<M>, dbcs_code_page)) != 0;
    let (mut i, mut n) = (0, 0);
    while i < len && n < room / 2 {
        let b = u64::from(m.get(At::<u8>::new(src).add(u64::from(i))));
        i += 1;
        let page = if dbcs { m.get(At::<u16>::new(offsets).add(b)) } else { 0 };
        let u = if page == 0 {
            m.get(At::<u16>::new(chars).add(b))
        } else if i < len {
            let trail = u64::from(m.get(At::<u8>::new(src).add(u64::from(i))));
            i += 1;
            m.get(At::<u16>::new(offsets).add(u64::from(page) + trail))
        } else {
            0
        };
        m.set(At::<u16>::new(dst).add(u64::from(n)), u);
        n += 1;
    }
    Done { bytes: 2 * n, whole: i == len }
}

/// `RtlUnicodeToCustomCPN` and, with `upcase`, `RtlUpcaseUnicodeToCustomCPN`:
/// the `len` bytes of units at `src` to at most `room` bytes at `dst`; a
/// character of two bytes that does not fit is left out.
pub fn from_unicode<M: Memory>(m: &mut M, table: u64, dst: u64, room: u32, src: u64, len: u32, upcase: bool) -> Done {
    let reverse = m.ptr(field!(table, Table<M>, wide_char_table));
    let dbcs = m.get(field!(table, Table<M>, dbcs_code_page)) != 0;
    let (mut i, mut n) = (0, 0);
    while i < len / 2 {
        let u = m.get(At::<u16>::new(src).add(u64::from(i)));
        let u = u64::from(if upcase { crate::case::upcase(u) } else { u });
        let c = if dbcs { m.get(At::<u16>::new(reverse).add(u)) } else { m.get(At::<u8>::new(reverse).add(u)).into() };
        let [low, high] = c.to_le_bytes();
        let size = if high == 0 { 1 } else { 2 };
        if room - n < size {
            break;
        }
        if high != 0 {
            m.set(At::<u8>::new(dst).add(u64::from(n)), high);
        }
        m.set(At::<u8>::new(dst).add(u64::from(n + size - 1)), low);
        n += size;
        i += 1;
    }
    Done { bytes: n, whole: i == len / 2 }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;
    use crate::mem::Word;
    use crate::mem::testing::Fake;

    /// A code page of ours: ASCII, and from 0x80 the characters from U+0500
    /// up; with `dbcs`, 0x81 leads to 256 characters from U+4000.
    fn file(dbcs: bool) -> Vec<u16> {
        let mut f = vec![13, 9001, if dbcs { 2 } else { 1 }, 0x3F, 0x3F, 0x3F, 0x3F, if dbcs { 0x8181 } else { 0 }];
        f.resize(13, 0);
        f.push(0);
        f.extend((0..256).map(|b| if b < 0x80 { b } else { 0x480 + b }));
        f.push(0);
        f.push(u16::from(dbcs));
        if dbcs {
            // The offsets, then the one table of trail bytes.
            f.extend((0..256).map(|b| if b == 0x81 { 256 } else { 0 }));
            f.extend((0..256).map(|t| 0x4000 + t));
        }
        f[13] = f.len() as u16 - 14;
        let code = |u: u32| match u {
            0..0x80 => u as u16,
            0x4000..0x4100 if dbcs => 0x8100 | (u - 0x4000) as u16,
            0x500..0x580 => (u - 0x480) as u16,
            _ => 0x3F,
        };
        if dbcs {
            f.extend((0..0x1_0000).map(code));
        } else {
            f.extend((0..0x8000).map(|i| code(2 * i) | code(2 * i + 1) << 8));
        }
        f
    }

    fn put(m: &mut Fake<impl Word>, bytes: &[u8]) -> u64 {
        let at = m.alloc(bytes.len() as u64);
        m.at_mut(at, bytes.len() as u64).copy_from_slice(bytes);
        at
    }

    fn words(m: &mut Fake<impl Word>, w: &[u16]) -> u64 {
        let bytes: Vec<u8> = w.iter().flat_map(|u| u.to_le_bytes()).collect();
        put(m, &bytes)
    }

    fn run<P: Word>() {
        for dbcs in [false, true] {
            let mut m = Fake::<P>::default();
            let base = words(&mut m, &file(dbcs));
            let t = m.alloc(size_of::<CpTableInfo<P>>() as u64);
            init(&mut m, base, t);
            assert_eq!(m.get(field!(t, CpTableInfo<P>, code_page)), 9001);
            assert_eq!(m.get(field!(t, CpTableInfo<P>, trans_uni_default_char)), 0x3F);
            assert_eq!(m.get(field!(t, CpTableInfo<P>, dbcs_code_page)), u16::from(dbcs));
            let text: &[u8] = if dbcs { b"K\x80\x81\x07k\x81" } else { b"K\x80\xFFk" };
            let wide: &[u16] = if dbcs { &[0x4B, 0x500, 0x4007, 0x6B, 0] } else { &[0x4B, 0x500, 0x57F, 0x6B] };
            let src = put(&mut m, text);
            let out = m.alloc(16);
            let done = to_unicode(&mut m, t, out, 16, src, text.len() as u32);
            assert_eq!(done, Done { bytes: 2 * wide.len() as u32, whole: true });
            for (i, &u) in wide.iter().enumerate() {
                assert_eq!(m.get(At::<u16>::new(out).add(i as u64)), u);
            }
            assert_eq!(to_unicode(&mut m, t, out, 5, src, 3), Done { bytes: 4, whole: false });
            // And back, into ever more room.
            let n = 4;
            let src = words(&mut m, &wide[..n]);
            let whole = if dbcs { 5 } else { 4 };
            for room in 0..=6 {
                let out = m.alloc(8);
                let done = from_unicode(&mut m, t, out, room, src, 2 * n as u32, false);
                let cut = if dbcs && room == 3 { 2 } else { room.min(whole) };
                assert_eq!(done, Done { bytes: cut, whole: room >= whole }, "{dbcs} {room}");
                assert_eq!(m.at(out, cut.into()), &text[..cut as usize]);
                assert_eq!(m.get(At::<u8>::new(out).add(u64::from(cut))), 0xCC, "nothing behind it");
            }
            let out = m.alloc(8);
            from_unicode(&mut m, t, out, 8, src + 6, 2, true);
            assert_eq!(m.read_u8(out), b'K');
        }
    }

    #[test]
    fn single_and_double_byte_pages_in_both_widths() {
        run::<u32>();
        run::<u64>();
    }

    #[test]
    fn a_utf8_page_has_no_tables() {
        let mut m = Fake::<u64>::default();
        let base = words(&mut m, &[13, UTF8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let t = m.alloc(64);
        init(&mut m, base, t);
        assert!(is_utf8(&m, t));
        assert_eq!(m.ptr(field!(t, CpTableInfo<u64>, multi_byte_table)), 0);
    }
}
