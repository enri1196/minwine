//! `__stdio_common_v*scanf`: `crt::scanf` over guest strings and streams
//! (D106, D183).
//!
//! The `va_list` is a pointer to 8-byte slots (Win64). The string
//! functions read `count` units, or up to the NUL when the count is
//! `(size_t)-1`; a NUL inside the count ends the input too. The stream
//! functions hold the stream's lock for the call, read through its
//! buffer, and give back the characters they read but did not consume
//! (the one that stopped a field). The wide stream function reads an
//! ANSI-mode stream's multibyte characters in the locale's code page
//! (Learn's fwscanf: "behave identically if the stream is opened in ANSI
//! mode"); Unicode stream modes are not supported (D183, partial). Each
//! entry point has an `_o_` twin over the same core (D154, D888, D890).

use nt_types::Ptr;

use crt::scanf::{Config, EOF};
// The cores this DLL shares with msvcrt.dll (D1322).
pub(crate) use crt_text::scanf::*;

use crate::errno::State;
use crate::stdio::{self, Stream};
use crate::{invalid, locale};

/// A stream as the scanner's input: a byte, or for a wide format the
/// character of the locale's code page the next bytes make.
struct StreamInput<'a> {
    st: State,
    stream: &'a Stream,
    wide: bool,
}

impl Source for StreamInput<'_> {
    fn next(&self) -> Option<Read> {
        let first = self.stream.read_byte_in(self.st)?;
        if !self.wide {
            return Some(Read { unit: u32::from(first), bytes: [first, 0, 0, 0], len: 1 });
        }
        let mut bytes = [first, 0, 0, 0];
        let mut n = 1usize;
        // Read the rest of a multibyte character, one byte at a time.
        loop {
            if let Some((u, 1, used)) = locale::mb_to_wide_in(self.st, &bytes[..n])
                && used == n
            {
                return Some(Read { unit: u32::from(u[0]), bytes, len: n as u8 });
            }
            let next = if n < 4 { self.stream.read_byte_in(self.st) } else { None };
            let Some(b) = next else {
                // Not one convertible character: the input ends here and
                // the bytes go back to the stream.
                for &b in bytes[..n].iter().rev() {
                    let _ = self.stream.unread_byte(b);
                }
                return None;
            };
            bytes[n] = b;
            n += 1;
        }
    }

    /// The last character first. Only one byte is guaranteed (C); our
    /// buffer usually takes more.
    fn give_back(&self, reads: impl DoubleEndedIterator<Item = Read>) {
        for r in reads.rev() {
            for &b in r.bytes[..usize::from(r.len)].iter().rev() {
                let _ = self.stream.unread_byte(b);
            }
        }
    }
}

fn common_vfscanf(st: State, options: u64, file: u64, format: u64, va: u64, wide: bool) -> i32 {
    if file == 0 || format == 0 {
        return invalid::fail_in(st, EOF);
    }
    stdio::with_in(st, file, EOF, |stream| {
        scan_source(st, Config::ucrt(options, wide), &StreamInput { st, stream, wide }, format, va)
    })
}

// Each entry point and its OS-mode twin run one core with the CRT state
// first (D154, D888, D890): the twin converts in the OS locale and reports
// through the OS `errno` and handler; the stream table is shared (D888).

fn vsscanf_in(st: State, options: u64, input: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsscanf(st, Config::ucrt(options, false), input, count, format, va)
}

twin! {
    /// `int __stdio_common_vsscanf(unsigned __int64 options, const char *input,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsscanf, _o___stdio_common_vsscanf =>
        vsscanf_in(options: u64, input: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vswscanf_in(st: State, options: u64, input: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsscanf(st, Config::ucrt(options, true), input, count, format, va)
}

twin! {
    /// `int __stdio_common_vswscanf(unsigned __int64 options, const wchar_t
    /// *input, size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswscanf, _o___stdio_common_vswscanf =>
        vswscanf_in(options: u64, input: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfscanf_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vfscanf(st, options, file, format, va, false)
}

twin! {
    /// `int __stdio_common_vfscanf(unsigned __int64 options, FILE *stream,
    /// const char *format, _locale_t locale, va_list args)`
    __stdio_common_vfscanf, _o___stdio_common_vfscanf =>
        vfscanf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfwscanf_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vfscanf(st, options, file, format, va, true)
}

twin! {
    /// `int __stdio_common_vfwscanf(unsigned __int64 options, FILE *stream,
    /// const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vfwscanf, _o___stdio_common_vfwscanf =>
        vfwscanf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}
