//! conio's exports (D656, amended by D658 item 6 and D660 item 2) over the
//! console code this DLL shares with msvcrt.dll (`crt_text::conio`, D1328).
//! The `_o_` forms are the same functions; those that report an invalid
//! parameter or set `errno` do so in the OS CRT state (D154), and convert in
//! the application's locale.

use crt_text::conio::*;
use crt_text::locale::LocalePtr;
use crt_text::printf::VaPtr;
use crt_text::unit::Unit;
use guest_common::ptr::GuestPtr;

use crate::errno::State;
use crate::imports::Sleep;
use crate::printf::{PrintfOptions, config, config_p, config_s};
use crate::scanf::ScanfOptions;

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
pub extern "C" fn _cputs(s: GuestPtr<u8>) -> i32 {
    cputs_in(State::App, State::App, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cputs(s: GuestPtr<u8>) -> i32 {
    cputs_in(State::App, State::Os, s)
}

twin! {
    /// `int _cputws(const wchar_t *s)`: 0, or -1.
    _cputws, _o__cputws => cputws_in(s: GuestPtr<u16>) -> i32
}

macro_rules! vcprintf_entries {
    ($( $name:ident, $o_name:ident, $unit:ty, $cfg:ident; )*) => {
        $(
            /// `int <name>(unsigned __int64 options, const <char> *format,
            /// _locale_t locale, va_list args)`: the count of characters
            /// written, or -1.
            #[unsafe(no_mangle)]
            pub extern "C" fn $name(options: PrintfOptions, format: GuestPtr<$unit>, _locale: LocalePtr, va: VaPtr) -> i32 {
                vcprintf_with(State::App, State::App, format, va, &$cfg(options))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn $o_name(options: PrintfOptions, format: GuestPtr<$unit>, _locale: LocalePtr, va: VaPtr) -> i32 {
                vcprintf_with(State::App, State::Os, format, va, &$cfg(options))
            }
        )*
    };
}

vcprintf_entries! {
    __conio_common_vcprintf, _o___conio_common_vcprintf, u8, config;
    __conio_common_vcprintf_p, _o___conio_common_vcprintf_p, u8, config_p;
    __conio_common_vcprintf_s, _o___conio_common_vcprintf_s, u8, config_s;
    __conio_common_vcwprintf, _o___conio_common_vcwprintf, u16, config;
    __conio_common_vcwprintf_p, _o___conio_common_vcwprintf_p, u16, config_p;
    __conio_common_vcwprintf_s, _o___conio_common_vcwprintf_s, u16, config_s;
}

fn vcscanf<U: Unit>(state: State, options: ScanfOptions, format: GuestPtr<U>, _locale: LocalePtr, va: VaPtr) -> i32 {
    vcscanf_in(State::App, state, options.config::<U>(), format, va)
}

twin! {
    /// `int __conio_common_vcscanf(unsigned __int64 options, const char
    /// *format, _locale_t locale, va_list args)`
    __conio_common_vcscanf, _o___conio_common_vcscanf =>
        vcscanf(options: ScanfOptions, format: GuestPtr<u8>, locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `int __conio_common_vcwscanf(unsigned __int64 options, const wchar_t
    /// *format, _locale_t locale, va_list args)`
    __conio_common_vcwscanf, _o___conio_common_vcwscanf =>
        vcscanf(options: ScanfOptions, format: GuestPtr<u16>, locale: LocalePtr, va: VaPtr) -> i32
}

twin! {
    /// `errno_t _cgets_s(char *buffer, size_t size, size_t *read)`
    _cgets_s, _o__cgets_s => cgets_in(buf: GuestPtr<u8>, size: usize, size_read: GuestPtr<usize>) -> i32
}

twin! {
    /// `errno_t _cgetws_s(wchar_t *buffer, size_t size, size_t *read)`
    _cgetws_s, _o__cgetws_s => cgets_in(buf: GuestPtr<u16>, size: usize, size_read: GuestPtr<usize>) -> i32
}

twin! {
    /// `char *_cgets(char *buffer)`
    _cgets, _o__cgets => cgets_legacy(buf: GuestPtr<u8>) -> GuestPtr<u8>
}

twin! {
    /// `wchar_t *_cgetws(wchar_t *buffer)`
    _cgetws, _o__cgetws => cgets_legacy(buf: GuestPtr<u16>) -> GuestPtr<u16>
}

/// `void _beep(unsigned frequency, unsigned duration)`: `Beep` is POST and
/// minwine plays no tones, so this waits `duration` milliseconds with no
/// sound and no audio device (D656 item 6).
#[unsafe(no_mangle)]
pub extern "C" fn _beep(_frequency: u32, duration: u32) {
    Sleep(duration);
}
