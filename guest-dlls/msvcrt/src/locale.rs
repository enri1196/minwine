//! msvcrt's own locale (D177): one for all threads, by category, and what follows
//! from it: `localeconv`'s conventions, `__mb_cur_max` and the class tables.

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

use crt::abi::Lconv;
use crt::locale::{Locale, State};
use crt_text::block::Block;
use crt_text::conventions::Conventions;
use crt_text::invalid;
use crt_text::ptr::cstr;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, Ptd};
use crate::imports::{LCMapStringEx, LCMapStringW};
use crate::lock::{self, SETLOCALE_LOCK};
use crate::text::Vc;

/// `int __mb_cur_max`: `MB_CUR_MAX`.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __mb_cur_max: AtomicI32 = AtomicI32::new(1);
/// The locale's [`State`]. It and the variables that follow it change under
/// [`SETLOCALE_LOCK`].
static GLOBAL: AtomicU32 = AtomicU32::new(0);
/// `localeconv`'s objects. As ucrtbase's (native run C16): a program keeps the one it
/// has when `setlocale` changes the numbers or the money.
static CONVENTIONS: Conventions = Conventions::new();
/// Whether [`__lconv_init`] ran: "C"'s `char` fields are `UCHAR_MAX`.
static UNSIGNED: AtomicBool = AtomicBool::new(false);

/// Called from `DLL_PROCESS_ATTACH`: the tables and variables of "C".
pub fn init() {
    CONVENTIONS.build(false);
    crate::text::tables::init();
}

pub fn state() -> State {
    State(GLOBAL.load(Ordering::Acquire))
}

pub fn file_codepage() -> u32 {
    if state().get(2) == Locale::Utf8 { 65001 } else { 0 }
}

/// `char *setlocale(int category, const char *locale)`. The name is copied before the
/// lock is taken: it is the program's.
#[unsafe(no_mangle)]
pub extern "C" fn setlocale(category: i32, name: GuestPtr<u8>) -> GuestPtr<u8> {
    if !(0..=5).contains(&category) {
        return invalid::fail_in(Vc, GuestPtr::null());
    }
    if name.is_null() {
        return query(category);
    }
    let given = cstr(name);
    let mut text = [0; 64];
    if let Some(text) = text.get_mut(..given.len()) {
        text.copy_from_slice(given);
        return set(category, text);
    }
    // One that names every category may be of any length (native run C13).
    let Some(copy) = Block::<_, u8>::zeroed(Vc, given.len() + 1) else { return GuestPtr::null() };
    ptr::write_bytes(copy.ptr(), given);
    set(category, cstr(copy.ptr()))
}

/// `category` of the locale to `name`'s, and what `setlocale` answers.
fn set(category: i32, name: &[u8]) -> GuestPtr<u8> {
    let _held = lock::hold(SETLOCALE_LOCK);
    let old = state();
    looked_up(category, name);
    let Some(new) = old.set_old(category, name) else { return GuestPtr::null() };
    CONVENTIONS.changed(old, new, UNSIGNED.load(Ordering::Acquire));
    GLOBAL.store(new.0, Ordering::Release);
    __mb_cur_max.store(new.get(2).mb_max(), Ordering::Release);
    crate::text::tables::follow(new);
    query(category)
}

/// The code page of the last locale that a name was looked up for.
static LAST: AtomicU32 = AtomicU32::new(0);

/// Windows sets `errno` to 0 where it looks for the locale of a name: one that begins with a
/// point, or a language's. The name that it gave the last one is not looked up again, nor is
/// "C" (native runs C11 and C13).
pub fn looked_up(category: i32, name: &[u8]) {
    let several = category == 0 && name.contains(&b'=');
    for part in name.split(|&c| several && c == b';') {
        let part = match part.iter().position(|&c| c == b'=') {
            Some(at) if several => &part[at + 1..],
            None if several => continue,
            _ => part,
        };
        let found = State(0).set_old(2, part).map_or(Locale::C, |state| state.get(2));
        if found == Locale::C && part.first() != Some(&b'.') {
            continue;
        }
        let page = found.codepage();
        if found.name().strip_suffix(b"\0") != Some(part) || LAST.load(Ordering::Relaxed) != page {
            errno::set(0);
        }
        LAST.store(page, Ordering::Relaxed);
    }
}

/// The name of `category` of the locale; that of all of them is in a buffer of
/// the thread's.
fn query(category: i32) -> GuestPtr<u8> {
    let s = state();
    if category != 0 {
        return ptr::start_of(s.get(category).name());
    }
    let buf = field!(errno::ptd(), Ptd.locale_query).cast();
    let mut text = [0; 256];
    let n = s.describe(&mut text);
    ptr::write_bytes(buf, &text[..n]);
    buf
}

/// `struct lconv *localeconv(void)`
#[unsafe(no_mangle)]
pub extern "C" fn localeconv() -> GuestPtr<Lconv> {
    CONVENTIONS.of(state())
}

/// `int __lconv_init(void)`: the startup code of a program with unsigned `char` calls
/// it: "C"'s eight `char` fields become 255, also in the object that a program
/// already has.
#[unsafe(no_mangle)]
pub extern "C" fn __lconv_init() -> i32 {
    let _held = lock::hold(SETLOCALE_LOCK);
    UNSIGNED.store(true, Ordering::Release);
    CONVENTIONS.build(true);
    0
}

/// `UINT ___lc_codepage_func(void)`: the `LC_CTYPE` code page, 0 in "C".
#[unsafe(no_mangle)]
pub extern "C" fn ___lc_codepage_func() -> u32 {
    state().get(2).codepage()
}

/// `int ___mb_cur_max_func(void)`
#[unsafe(no_mangle)]
pub extern "C" fn ___mb_cur_max_func() -> i32 {
    state().get(2).mb_max()
}

/// `wchar_t *_wsetlocale(int category, const wchar_t *locale)`: `setlocale`
/// with the name and the result in UTF-16.
#[unsafe(no_mangle)]
pub extern "C" fn _wsetlocale(category: i32, name: GuestPtr<u16>) -> GuestPtr<u16> {
    let buf = field!(errno::ptd(), Ptd.wlocale);
    crt_text::locale::wsetlocale(category, name, buf, |name| setlocale(category, name))
}

/// `int __crtLCMapStringW(LCID Locale, DWORD dwMapFlags, LPCWSTR lpSrcStr, int
/// cchSrc, LPWSTR lpDestStr, int cchDest)` (Learn): `LCMapStringW`; a string
/// that ends before `cchSrc` characters is taken to its end. The LCID that Learn
/// names ends the program on Windows (native run 52106714478), so a value that can
/// be a pointer is taken for a locale's name (inferred, D1418).
#[unsafe(no_mangle)]
pub extern "C" fn __crtLCMapStringW(
    locale: GuestPtr<u16>,
    flags: u32,
    src: GuestPtr<u16>,
    n: i32,
    dst: GuestPtr<u16>,
    room: i32,
) -> i32 {
    let n = match usize::try_from(n) {
        Ok(most) if !src.is_null() => crt_text::unit::length_within(src, most) as i32,
        _ => n,
    };
    let number = locale.addr();
    if number >= 0x10000 {
        return LCMapStringEx(locale, flags, src, n, dst, room, GuestPtr::null(), GuestPtr::null(), 0);
    }
    LCMapStringW(number as u32, flags, src, n, dst, room)
}
