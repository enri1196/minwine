//! msvcrt's scanf family on strings, streams and the console (D1328) over
//! `crt_text::scanf`; `sscanf` is in [`crate::printf`] and `swscanf` in
//! [`crate::text::format`].
//!
//! All are variadic: the exports are the thunks in [`crate::ptr`], which call
//! the functions here with a `va_list`. `_l` takes a locale; after a `_s`
//! form's `%c`, `%s` and `%[` destination comes the size of the buffer. A
//! stream is locked for the call and gets back what the scan read but did not
//! consume; the console's goes to its pushback, which holds only a few
//! characters. In a wide function a text stream's bytes are characters of the
//! locale's code page and a binary stream's are UTF-16 units (Learn, "Unicode
//! stream I/O in text and binary modes").

use crt::scanf::{Config, EOF};
use crt_text::conio::vcscanf_in;
use crt_text::locale::LocalePtr;
use crt_text::printf::VaPtr;
use crt_text::scanf::{Read, Source, common_vsscanf, scan_source};
use crt_text::unit::Unit;
use guest_common::ptr::GuestPtr;
use nt_types::Ptr;

use crate::errno::{self, EINVAL};
use crate::stdio::{self, Stream, stdin};
use crate::text::{Msvcrt, Vc};

const NARROW: Config = Config { wide: false, secure: false, legacy_wide: false };
const NARROW_S: Config = Config { secure: true, ..NARROW };
/// `%s` and `%c` are wide in the wide functions.
const WIDE: Config = Config { wide: true, secure: false, legacy_wide: true };
const WIDE_S: Config = Config { secure: true, ..WIDE };

/// A locked stream as the scanner's input.
struct Input {
    st: Msvcrt,
    s: Stream,
    wide: bool,
}

impl Source for Input {
    fn next(&self) -> Option<Read> {
        if self.wide {
            self.s.get_wide(self.st).ok()
        } else {
            let b = self.s.read_byte()?;
            Some(Read { unit: u32::from(b), bytes: [b, 0, 0, 0], len: 1 })
        }
    }

    /// The last character first; C guarantees one, our buffer usually takes
    /// more.
    fn give_back(&self, reads: &mut dyn DoubleEndedIterator<Item = Read>) {
        for r in reads.rev() {
            if !self.s.unread(&r.bytes[..usize::from(r.len)]) {
                break;
            }
        }
    }
}

fn from_stream<U: Unit>(st: Msvcrt, cfg: Config, file: Ptr, format: GuestPtr<U>, va: VaPtr) -> i32 {
    if format.is_null() {
        errno::set(EINVAL);
        return EOF;
    }
    stdio::with(nt_types::wide(file), EOF, |s| scan_source(st, cfg, &Input { st, s, wide: cfg.wide }, format, va))
}

/// The bodies of the variadic exports.
macro_rules! scans {
    ($($name:ident($($a:ident: $t:ty),*) => $body:expr;)*) => {$(
        pub extern "C" fn $name($($a: $t),*) -> i32 {
            $body
        }
    )*};
}

/// A wide text of at most `count` characters: `swscanf`, `_snwscanf` and their
/// kin. A text that ends before the first conversion gives 0, not `EOF` as in
/// the narrow functions: native run 51923981536 shows it for `swscanf` of an
/// empty text; the other forms and a text of spaces are inferred. For a stream
/// Learn's `EOF` stands ("fwscanf").
pub fn wide_text(
    st: Msvcrt,
    secure: bool,
    input: GuestPtr<u16>,
    count: usize,
    format: GuestPtr<u16>,
    va: VaPtr,
) -> i32 {
    let result = common_vsscanf(st, Config { secure, ..WIDE }, input, count, format, va);
    if result == EOF && !input.is_null() && !format.is_null() && count != 0 { 0 } else { result }
}

// Strings; the `_sn` forms read no more than `count` characters.
scans! {
    sscanf_s(input: GuestPtr<u8>, format: GuestPtr<u8>, va: VaPtr) => common_vsscanf(Vc, NARROW_S, input, usize::MAX, format, va);
    sscanf_l(input: GuestPtr<u8>, format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) =>
        common_vsscanf(Msvcrt(locale), NARROW, input, usize::MAX, format, va);
    sscanf_s_l(input: GuestPtr<u8>, format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) =>
        common_vsscanf(Msvcrt(locale), NARROW_S, input, usize::MAX, format, va);
    snscanf(input: GuestPtr<u8>, count: usize, format: GuestPtr<u8>, va: VaPtr) => common_vsscanf(Vc, NARROW, input, count, format, va);
    snscanf_l(input: GuestPtr<u8>, count: usize, format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) =>
        common_vsscanf(Msvcrt(locale), NARROW, input, count, format, va);
    snscanf_s(input: GuestPtr<u8>, count: usize, format: GuestPtr<u8>, va: VaPtr) => common_vsscanf(Vc, NARROW_S, input, count, format, va);
    snscanf_s_l(input: GuestPtr<u8>, count: usize, format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) =>
        common_vsscanf(Msvcrt(locale), NARROW_S, input, count, format, va);
    snwscanf(input: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, va: VaPtr) => wide_text(Vc, false, input, count, format, va);
    snwscanf_l(input: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) =>
        wide_text(Msvcrt(locale), false, input, count, format, va);
    snwscanf_s(input: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, va: VaPtr) => wide_text(Vc, true, input, count, format, va);
    snwscanf_s_l(input: GuestPtr<u16>, count: usize, format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) =>
        wide_text(Msvcrt(locale), true, input, count, format, va);
}

// Streams, and stdin.
scans! {
    fscanf(file: Ptr, format: GuestPtr<u8>, va: VaPtr) => from_stream(Vc, NARROW, file, format, va);
    fscanf_l(file: Ptr, format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) => from_stream(Msvcrt(locale), NARROW, file, format, va);
    fscanf_s(file: Ptr, format: GuestPtr<u8>, va: VaPtr) => from_stream(Vc, NARROW_S, file, format, va);
    fscanf_s_l(file: Ptr, format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) =>
        from_stream(Msvcrt(locale), NARROW_S, file, format, va);
    fwscanf(file: Ptr, format: GuestPtr<u16>, va: VaPtr) => from_stream(Vc, WIDE, file, format, va);
    fwscanf_l(file: Ptr, format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) => from_stream(Msvcrt(locale), WIDE, file, format, va);
    fwscanf_s(file: Ptr, format: GuestPtr<u16>, va: VaPtr) => from_stream(Vc, WIDE_S, file, format, va);
    fwscanf_s_l(file: Ptr, format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) =>
        from_stream(Msvcrt(locale), WIDE_S, file, format, va);
    scanf(format: GuestPtr<u8>, va: VaPtr) => from_stream(Vc, NARROW, nt_types::narrow(stdin()), format, va);
    scanf_l(format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) => from_stream(Msvcrt(locale), NARROW, nt_types::narrow(stdin()), format, va);
    scanf_s(format: GuestPtr<u8>, va: VaPtr) => from_stream(Vc, NARROW_S, nt_types::narrow(stdin()), format, va);
    scanf_s_l(format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) => from_stream(Msvcrt(locale), NARROW_S, nt_types::narrow(stdin()), format, va);
    wscanf(format: GuestPtr<u16>, va: VaPtr) => from_stream(Vc, WIDE, nt_types::narrow(stdin()), format, va);
    wscanf_l(format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) => from_stream(Msvcrt(locale), WIDE, nt_types::narrow(stdin()), format, va);
    wscanf_s(format: GuestPtr<u16>, va: VaPtr) => from_stream(Vc, WIDE_S, nt_types::narrow(stdin()), format, va);
    wscanf_s_l(format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) => from_stream(Msvcrt(locale), WIDE_S, nt_types::narrow(stdin()), format, va);
}

fn from_console<U: Unit>(st: Msvcrt, cfg: Config, format: GuestPtr<U>, va: VaPtr) -> i32 {
    vcscanf_in(st, st, cfg, format, va)
}

// The console, each character echoed.
scans! {
    cscanf(format: GuestPtr<u8>, va: VaPtr) => from_console(Vc, NARROW, format, va);
    cscanf_l(format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) => from_console(Msvcrt(locale), NARROW, format, va);
    cscanf_s(format: GuestPtr<u8>, va: VaPtr) => from_console(Vc, NARROW_S, format, va);
    cscanf_s_l(format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) => from_console(Msvcrt(locale), NARROW_S, format, va);
    cwscanf(format: GuestPtr<u16>, va: VaPtr) => from_console(Vc, WIDE, format, va);
    cwscanf_l(format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) => from_console(Msvcrt(locale), WIDE, format, va);
    cwscanf_s(format: GuestPtr<u16>, va: VaPtr) => from_console(Vc, WIDE_S, format, va);
    cwscanf_s_l(format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) => from_console(Msvcrt(locale), WIDE_S, format, va);
}
