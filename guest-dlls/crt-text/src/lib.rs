//! The text functions ucrtbase.dll and msvcrt.dll share (D1322): strings,
//! character classes, multibyte code pages, conversions between multibyte and
//! wide text, numbers to and from text, and formatting into and scanning from
//! the caller's strings.
//!
//! Each function is a core that takes the C runtime it serves first
//! ([`Crt`]): ucrtbase's application and OS states (D154, D887) and msvcrt's
//! own (D107, D115). What the two runtimes keep apart (`errno`, the locale,
//! the multibyte code page, the saved `strtok` positions, the heap, what a
//! bad argument does) is only reached through that trait, so neither DLL
//! reads the other's state. The exports are the DLLs' own: this crate defines
//! no exported name.
//!
//! - [`string`]: strings, memory and character classes; [`secure`]: the `_s`
//!   copies and tokens; [`mbcs`]: the multibyte-code-page functions;
//! - [`locale`]: conversions in the locale's code page;
//! - [`convert`]: numbers and text;
//! - [`printf`], [`scanf`]: over the caller's strings; [`time`]: `wcsftime`,
//!   `_strdate` and `_strtime`;
//! - [`names`], [`findfile`], [`stat`], [`splitpath`]: files by name;
//!   [`conio`]: the console (D1328). These call kernelbase, whose import
//!   library both DLLs list in their `build.rs`.
//!
//! D1329 added the functions beyond text that both runtimes have, over the
//! larger trait [`runtime::Runtime`]: [`math`]'s error reports, the [`clock`]
//! and calendar time, argv and the environment ([`environ`]), child processes
//! ([`process`]), the heap ([`memory`]), sorting and searching ([`search`]),
//! [`signal`]s and [`thread`]s.

#![no_std]

extern crate alloc;

/// An export's parameter as its core takes it: a pointer-wide one (`Ptr`)
/// widened to 64 bits (D1150), with its sign for an `intptr_t` (`SPtr`), any
/// other unchanged.
#[macro_export]
macro_rules! arg {
    (Ptr, $a:ident) => {
        $crate::nt_types::wide($a)
    };
    (SPtr, $a:ident) => {
        $crate::nt_types::wide_s($a)
    };
    ($t:tt, $a:ident) => {
        $a
    };
}

#[doc(hidden)]
pub use nt_types;

pub mod clock;
pub mod conio;
pub mod convert;
pub mod cvt;
pub mod environ;
pub mod errno;
pub mod findfile;
mod heap;
#[allow(non_snake_case)]
mod imports;
pub mod invalid;
pub mod locale;
pub mod math;
pub mod mbcs;
pub mod memory;
pub mod names;
pub mod printf;
pub mod process;
pub mod ptr;
pub mod runtime;
pub mod scanf;
pub mod search;
pub mod secure;
pub mod signal;
pub mod splitpath;
pub mod stat;
pub mod string;
pub mod thread;
pub mod time;

use core::sync::atomic::AtomicU8;
use crt::calendar::{TimeLocale, Zone};
use guest_common::ptr::GuestPtr;

/// A C runtime's state, as its text functions need it.
pub trait Crt: Copy {
    /// Classes, case, comparisons, integers from text and the `_s` functions'
    /// leftovers as msvcrt.dll has them in the native run r1 (D1402).
    const LEGACY_TEXT: bool = false;
    /// Text to `double` as the C runtimes before Visual Studio 2015 do it: no
    /// hexadecimal floats, infinities or NaNs, and `d` as well as `e` before
    /// an exponent (D1322), rounded as msvcrt.dll does it (D1402).
    const LEGACY_FLOATS: bool = false;
    /// `strftime`'s conversions as they were before Visual Studio 2015
    /// ([`crt::calendar::Context::legacy`], D1323).
    const LEGACY_DATES: bool = false;
    /// `tmpnam`'s names as they were before Visual Studio 2015: in the root of
    /// the current drive, the first without a number (D1328).
    const LEGACY_NAMES: bool = false;

    /// The class bits of the UTF-16 unit `c`.
    fn wide_class(c: u32) -> u32 {
        crt::classification::wide_class(c)
    }

    /// This thread's `errno`.
    fn errno(self) -> GuestPtr<i32>;
    /// Record the OS error `os` in this thread's `_doserrno` and `errno`.
    fn os_error(self, os: u32);
    /// This thread's `_doserrno`.
    fn doserrno(self) -> GuestPtr<u32>;
    /// Report an invalid parameter to the runtime's handler. Returns when it
    /// has none, or the handler returned.
    fn invalid_parameter(self);
    /// The runtime's slot in this crate's per-state pairs: 0 or 1.
    fn index(self) -> usize;

    /// The addresses of this thread's saved `strtok`, `wcstok` and `_mbstok`
    /// positions, each a pointer.
    fn strtok_slot(self) -> u64;
    fn wcstok_slot(self) -> u64;
    fn mbstok_slot(self) -> u64;
    /// This thread's `_strerror` text: 136 bytes.
    fn strerror_buf(self) -> u64;
    /// This thread's `_wcserror` text: 136 units.
    fn wcserror_buf(self) -> u64;

    /// The locale on this thread.
    fn locale(self) -> crt::locale::State;
    /// The multibyte code page (`_setmbcp`), 0 for a single-byte one.
    fn mbcp(self) -> u32;
    /// The `_mbctype` table: entry 0 for EOF, entry `b + 1` byte `b`'s `_MS`,
    /// `_MP`, `_M1`, `_M2`, `_SBUP` and `_SBLOW` bits on [`Crt::mbcp`]'s page
    /// (D896).
    fn mbctype(self) -> &'static [AtomicU8; 257];
    /// The `_mbcasemap` table.
    fn casemap(self) -> &'static [AtomicU8; 256];

    /// A block of `size` bytes as `malloc` gives it, zeroed if asked, or 0
    /// with `ENOMEM`.
    fn alloc(self, size: u64, zero: bool) -> u64;

    /// Give back a block of [`Crt::alloc`]; 0 is none.
    fn free(self, block: u64);

    /// The time zone, after `_tzset` if nobody ran it.
    fn zone(self) -> Zone;
    /// The name of standard time (0) or daylight time (1), a narrow string.
    fn zone_name(self, daylight: usize) -> u64;
    /// The operating system's local time: month (1 to 12), day, year, hour,
    /// minute, second.
    fn local_time(self) -> [u16; 6];
    /// The `n` bytes at `src` in the ANSI code page as UTF-16 at `dst`, at
    /// most `room` units: how many, or 0.
    fn ansi_to_wide(self, src: u64, n: i32, dst: u64, room: i32) -> i32;

    /// The `LC_TIME` conventions of a `_locale_t`, or of the runtime's locale
    /// for NULL.
    fn time_locale(self, locale: u64) -> TimeLocale {
        match locale::locale_of(self, locale).get(5) {
            crt::locale::Locale::C => TimeLocale::C,
            _ => TimeLocale::EnglishUs,
        }
    }
}
