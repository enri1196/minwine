//! `RtlConsoleMultiByteToUnicodeN` (M9 Task 40, D664): the console's
//! conversion of multibyte text to UTF-16, without guest memory.
//!
//! Native run 46888626043 (windows-2025, 10.0.26100; D663, D664):
//! - the bytes go through the ANSI code page, as `RtlMultiByteToUnicodeN`
//!   converts them (1252, or UTF-8 when the process manifest selects it,
//!   D314): controls stay controls, UTF-8 is not decoded under 1252;
//! - the output holds what fits in whole units and the status is always
//!   `STATUS_SUCCESS`; `ResultSize` (optional) is the bytes written;
//! - the sixth argument (required) is 1 when a converted byte is below
//!   0x20, else 0; with no input, or no room, it is 0.
//!
//! The caller's pointers are written in the native order the run's faults
//! show: the flag first (a NULL flag faults before anything else is
//! written), then `ResultSize`, then the output (a NULL output faults
//! after both), then the flag again when a control was converted.

use crate::{cp1252, utf8};

/// The caller's out-pointers.
pub trait Out {
    /// The sixth argument.
    fn flag(&mut self, v: u32);
    /// `ResultSize`, bytes written; called only when the caller passed one.
    fn result(&mut self, bytes: u32);
    /// Output unit `i`.
    fn unit(&mut self, i: usize, u: u16);
}

/// Convert `src` into `dst_bytes` of output. `result` says whether the
/// caller passed `ResultSize`, `utf8` whether the ANSI code page is UTF-8.
///
/// `src` yields the input a byte at a time and is cloned for the second
/// pass, so ntdll reads the program's buffer through its guest-pointer
/// reads and no Rust reference covers it while the output is written: the
/// two may overlap (D683).
pub fn multi_byte_to_unicode(
    src: impl ExactSizeIterator<Item = u8> + Clone,
    dst_bytes: u32,
    result: bool,
    utf8: bool,
    out: &mut impl Out,
) {
    let cap = dst_bytes as usize / 2;
    out.flag(0);
    let units = if utf8 { utf8::to_utf16(src.clone(), Some(cap), |_, _| {}).units } else { src.len().min(cap) };
    if result {
        out.result((2 * units) as u32);
    }
    let mut control = false;
    let mut put = |i: usize, u: u16| {
        control |= u < 0x20;
        out.unit(i, u);
    };
    if utf8 {
        utf8::to_utf16(src, Some(cap), &mut put);
    } else {
        for (i, b) in src.take(units).enumerate() {
            put(i, cp1252::to_unicode(b));
        }
    }
    if control {
        out.flag(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the caller's pointers hold after a call: the probe's
    /// sentinels before it (0xAAAA units, 0xCCCCCCCC sizes).
    struct Seen {
        flag: u32,
        result: u32,
        out: [u16; 8],
        writes: usize,
    }

    impl Out for Seen {
        fn flag(&mut self, v: u32) {
            self.flag = v;
        }
        fn result(&mut self, bytes: u32) {
            self.result = bytes;
        }
        fn unit(&mut self, i: usize, u: u16) {
            self.out[i] = u;
            self.writes += 1;
        }
    }

    fn run(src: &[u8], dst_bytes: u32, result: bool, utf8: bool) -> Seen {
        let mut s = Seen { flag: 0xCCCC_CCCC, result: 0xCCCC_CCCC, out: [0xAAAA; 8], writes: 0 };
        multi_byte_to_unicode(src.iter().copied(), dst_bytes, result, utf8, &mut s);
        s
    }

    #[test]
    fn every_byte_goes_through_1252_and_controls_set_the_flag() {
        for b in 0..=255u8 {
            let s = run(&[b], 16, true, false);
            assert_eq!(s.out[0], cp1252::to_unicode(b), "{b:#x}");
            assert_eq!(s.out[1], 0xAAAA);
            assert_eq!(s.result, 2);
            // byte-00..byte-1f six=0x1, byte-20..byte-ff six=0x0 (0x7F too).
            assert_eq!(s.flag, u32::from(b < 0x20), "{b:#x}");
        }
        // byte-80, byte-82; the undefined 0x81 maps to itself.
        assert_eq!(run(&[0x80], 16, true, false).out[0], 0x20AC);
        assert_eq!(run(&[0x82], 16, true, false).out[0], 0x201A);
        assert_eq!(run(&[0x81], 16, true, false).out[0], 0x81);
    }

    #[test]
    fn mixed_and_utf8_lines() {
        let s = run(b"AB\x01\x7f\x82\xff", 16, true, false);
        assert_eq!((s.result, s.flag), (12, 1));
        assert_eq!(s.out[..7], [0x41, 0x42, 0x1, 0x7F, 0x201A, 0xFF, 0xAAAA]);
        // UTF-8 is not decoded under 1252.
        let s = run(b"\xc3\xa9", 16, true, false);
        assert_eq!((s.result, s.flag), (4, 0));
        assert_eq!(s.out[..3], [0xC3, 0xA9, 0xAAAA]);
    }

    #[test]
    fn truncation_keeps_whole_units() {
        // outsize-0..outsize-4: res 0, 0, 2, 2, 4.
        for (bytes, res, units) in [(0, 0, 0), (1, 0, 0), (2, 2, 1), (3, 2, 1), (4, 4, 2)] {
            let s = run(b"ABCD", bytes, true, false);
            assert_eq!((s.result, s.flag, s.writes), (res, 0, units), "outsize-{bytes}");
            assert_eq!(s.out[units], 0xAAAA);
        }
        // The flag looks at converted bytes only.
        let s = run(b"A\x01", 2, true, false);
        assert_eq!((s.result, s.flag), (2, 0));
        let s = run(b"\x01A", 0, true, false);
        assert_eq!((s.result, s.flag, s.writes), (0, 0, 0));
    }

    #[test]
    fn a_null_result_size_is_not_written_and_no_input_converts_nothing() {
        // nullres: the output and the flag are written, ResultSize is not.
        let s = run(b"AB", 16, false, false);
        assert_eq!((s.result, s.flag), (0xCCCC_CCCC, 0));
        assert_eq!(s.out[..3], [0x41, 0x42, 0xAAAA]);
        // mbsize0.
        let s = run(b"", 16, true, false);
        assert_eq!((s.result, s.flag, s.writes), (0, 0, 0));
    }

    /// The source is read through the iterator only: the non-UTF-8 path
    /// reads just the bytes that fit, the UTF-8 path stops when full.
    #[test]
    fn the_source_is_read_only_as_far_as_the_output_needs() {
        for utf8 in [false, true] {
            let read = core::cell::Cell::new(0);
            let src = b"ABCDEFGH".iter().copied().inspect(|_| read.set(read.get() + 1));
            let mut s = Seen { flag: 0xCCCC_CCCC, result: 0xCCCC_CCCC, out: [0xAAAA; 8], writes: 0 };
            multi_byte_to_unicode(src, 4, true, utf8, &mut s);
            assert_eq!((s.result, s.writes), (4, 2));
            assert_eq!(s.out[..3], [0x41, 0x42, 0xAAAA]);
            // Two passes over two bytes, plus the byte that did not fit
            // for each UTF-8 pass.
            assert_eq!(read.get(), if utf8 { 6 } else { 2 }, "utf8 {utf8}");
        }
    }

    #[test]
    fn a_utf8_ansi_code_page_decodes_whole_characters() {
        let s = run(b"\xc3\xa9\x01", 16, true, true);
        assert_eq!((s.result, s.flag), (4, 1));
        assert_eq!(s.out[..3], [0xE9, 0x01, 0xAAAA]);
        // U+1F600 needs two units: with room for one, none is written.
        let s = run(b"A\xf0\x9f\x98\x80", 4, true, true);
        assert_eq!((s.result, s.writes), (2, 1));
    }
}
