//! conio's exports (D656, amended by D658 item 6 and D660 item 2) over the
//! console code this DLL shares with msvcrt.dll (`crt_text::conio`, D1328).
//! The `_o_` forms are the same functions; those that report an invalid
//! parameter or set `errno` do so in the OS CRT state (D154), and convert in
//! the application's locale.

use nt_types::Ptr;

use crt::scanf::Config;
use crt_text::conio::*;

use crate::errno::State;
use crate::imports::Sleep;
use crate::printf::{config, config_p};

/// `int _getch(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getch() -> i32 {
    locked(|| getch_impl(false))
}

/// `int _getch_nolock(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getch_nolock() -> i32 {
    getch_impl(false)
}

/// `int _getche(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getche() -> i32 {
    locked(|| getch_impl(true))
}

/// `int _getche_nolock(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getche_nolock() -> i32 {
    getch_impl(true)
}

/// `wint_t _getwch(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwch() -> u16 {
    locked(|| getwch_impl(false))
}

/// `wint_t _getwch_nolock(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwch_nolock() -> u16 {
    getwch_impl(false)
}

/// `wint_t _getwche(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwche() -> u16 {
    locked(|| getwch_impl(true))
}

/// `wint_t _getwche_nolock(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwche_nolock() -> u16 {
    getwch_impl(true)
}

/// `int _ungetch_nolock(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _ungetch_nolock(c: i32) -> i32 {
    ungetch_impl(c)
}

/// `int _ungetch(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _ungetch(c: i32) -> i32 {
    locked(|| _ungetch_nolock(c))
}

/// `wint_t _ungetwch_nolock(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _ungetwch_nolock(c: u16) -> u16 {
    ungetwch_impl(c)
}

/// `wint_t _ungetwch(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _ungetwch(c: u16) -> u16 {
    locked(|| _ungetwch_nolock(c))
}

/// `int _kbhit(void)`: 1 when pushback is pending or a queued key-down
/// record gives a character or an extended code; peeks without waiting.
#[unsafe(no_mangle)]
pub extern "C" fn _kbhit() -> i32 {
    locked(kbhit_impl)
}

/// `int _putch(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putch(c: i32) -> i32 {
    locked(|| putch_impl(State::App, c))
}

/// `int _putch_nolock(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putch_nolock(c: i32) -> i32 {
    putch_impl(State::App, c)
}

/// `wint_t _putwch(wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putwch(c: u16) -> u16 {
    locked(|| putwch_impl(c))
}

/// `wint_t _putwch_nolock(wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putwch_nolock(c: u16) -> u16 {
    putwch_impl(c)
}

/// `int _cputs(const char *s)`: 0, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn _cputs(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    cputs_in(State::App, State::App, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cputs(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    cputs_in(State::App, State::Os, s)
}

/// `int _cputws(const wchar_t *s)`: 0, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn _cputws(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    cputws_in(State::App, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cputws(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    cputws_in(State::Os, s)
}

macro_rules! vcprintf_entries {
    ($( $name:ident, $o_name:ident, $unit:ty, $cfg:ident; )*) => {
        $(
            /// `int <name>(unsigned __int64 options, const <char> *format,
            /// _locale_t locale, va_list args)`: the count of characters
            /// written, or -1.
            #[unsafe(no_mangle)]
            pub extern "C" fn $name(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
                vcprintf_with::<$unit>(State::App, State::App, nt_types::wide(format), nt_types::wide(va), &$cfg(options))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn $o_name(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
                vcprintf_with::<$unit>(State::App, State::Os, nt_types::wide(format), nt_types::wide(va), &$cfg(options))
            }
        )*
    };
}

vcprintf_entries! {
    __conio_common_vcprintf, _o___conio_common_vcprintf, u8, config;
    __conio_common_vcprintf_p, _o___conio_common_vcprintf_p, u8, config_p;
    __conio_common_vcprintf_s, _o___conio_common_vcprintf_s, u8, config;
    __conio_common_vcwprintf, _o___conio_common_vcwprintf, u16, config;
    __conio_common_vcwprintf_p, _o___conio_common_vcwprintf_p, u16, config_p;
    __conio_common_vcwprintf_s, _o___conio_common_vcwprintf_s, u16, config;
}

/// `int __conio_common_vcscanf(unsigned __int64 options, const char
/// *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __conio_common_vcscanf(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vcscanf_in(State::App, State::App, Config::ucrt(options, false), format, va)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o___conio_common_vcscanf(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vcscanf_in(State::App, State::Os, Config::ucrt(options, false), format, va)
}

/// `int __conio_common_vcwscanf(unsigned __int64 options, const wchar_t
/// *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __conio_common_vcwscanf(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vcscanf_in(State::App, State::App, Config::ucrt(options, true), format, va)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o___conio_common_vcwscanf(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vcscanf_in(State::App, State::Os, Config::ucrt(options, true), format, va)
}

/// `errno_t _cgets_s(char *buffer, size_t size, size_t *read)`
#[unsafe(no_mangle)]
pub extern "C" fn _cgets_s(buf: Ptr, size: Ptr, size_read: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let size_read = nt_types::wide(size_read);
    cgets_in(State::App, buf, size, size_read, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cgets_s(buf: Ptr, size: Ptr, size_read: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let size_read = nt_types::wide(size_read);
    cgets_in(State::Os, buf, size, size_read, false)
}

/// `errno_t _cgetws_s(wchar_t *buffer, size_t size, size_t *read)`
#[unsafe(no_mangle)]
pub extern "C" fn _cgetws_s(buf: Ptr, size: Ptr, size_read: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let size_read = nt_types::wide(size_read);
    cgets_in(State::App, buf, size, size_read, true)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cgetws_s(buf: Ptr, size: Ptr, size_read: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let size_read = nt_types::wide(size_read);
    cgets_in(State::Os, buf, size, size_read, true)
}

/// `char *_cgets(char *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn _cgets(buf: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    cgets_legacy(State::App, buf, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cgets(buf: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    cgets_legacy(State::Os, buf, false)
}

/// `wchar_t *_cgetws(wchar_t *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn _cgetws(buf: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    cgets_legacy(State::App, buf, true)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cgetws(buf: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    cgets_legacy(State::Os, buf, true)
}

/// `void _beep(unsigned frequency, unsigned duration)`: `Beep` is POST and
/// minwine plays no tones, so this waits `duration` milliseconds with no
/// sound and no audio device (D656 item 6).
#[unsafe(no_mangle)]
pub extern "C" fn _beep(_frequency: u32, duration: u32) {
    Sleep(duration);
}
