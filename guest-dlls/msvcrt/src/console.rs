//! msvcrt's console functions (D1328): `crt_text::conio`, ucrtbase's (D656),
//! with a console handle, a lock and pushed-back characters of msvcrt's own.
//! They never go through stdin or stdout; without a console, input is `EOF`
//! or `WEOF` and output fails.

use crt::conio::WEOF;
use crt_text::conio::*;
use nt_types::{Ptr, wide};

use crate::imports::Sleep;
use crate::text::Vc;

/// `int _getch(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getch() -> i32 {
    locked(|| getch_impl(false))
}

/// `int _getche(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getche() -> i32 {
    locked(|| getch_impl(true))
}

/// `wint_t _getwch(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwch() -> u16 {
    locked(|| getwch_impl(false))
}

/// `wint_t _getwche(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwche() -> u16 {
    locked(|| getwch_impl(true))
}

/// `int _ungetch(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _ungetch(c: i32) -> i32 {
    locked(|| ungetch_impl(c))
}

/// `wint_t _ungetwch(wint_t c)`: keeps the low byte alone (native run 52106714478,
/// D1418).
#[unsafe(no_mangle)]
pub extern "C" fn _ungetwch(c: u16) -> u16 {
    locked(|| ungetwch_impl(if c == WEOF { c } else { c & 0xff }))
}

/// `int _kbhit(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _kbhit() -> i32 {
    locked(kbhit_impl)
}

/// `int _putch(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putch(c: i32) -> i32 {
    locked(|| putch_impl(Vc, c))
}

/// `wint_t _putwch(wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putwch(c: u16) -> u16 {
    locked(|| putwch_impl(c))
}

/// `int _cputs(const char *str)`: 0, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn _cputs(str: Ptr) -> i32 {
    cputs_in(Vc, Vc, wide(str))
}

/// `int _cputws(const wchar_t *str)`: 0, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn _cputws(str: Ptr) -> i32 {
    cputws_in(Vc, wide(str))
}

/// `char *_cgets(char *buffer)`: element 0 is the size, element 1 gets the
/// count, the line starts at element 2.
#[unsafe(no_mangle)]
pub extern "C" fn _cgets(buffer: Ptr) -> u64 {
    cgets_legacy(Vc, wide(buffer), false)
}

/// `wchar_t *_cgetws(wchar_t *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn _cgetws(buffer: Ptr) -> u64 {
    cgets_legacy(Vc, wide(buffer), true)
}

/// `void _beep(unsigned frequency, unsigned duration)`: waits `duration`
/// milliseconds without a tone, as in ucrtbase (D656 item 6).
#[unsafe(no_mangle)]
pub extern "C" fn _beep(_frequency: u32, duration: u32) {
    Sleep(duration);
}
