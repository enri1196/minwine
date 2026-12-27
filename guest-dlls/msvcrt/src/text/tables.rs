//! The tables and variables programs read behind the class functions,
//! `setlocale` and `strerror` (D1329): `_ctype`, `_pctype`, `_wctype`,
//! `_pwctype`, `__lc_handle` and its kin, `_sys_errlist`.
//!
//! Learn ("_pctype, _pwctype, _wctype, _mbctype, _mbcasemap", "Internal CRT
//! globals and functions") names them for internal use; their layouts are the
//! ones Visual C++'s and mingw-w64's `<ctype.h>` and `<locale.h>` declare.
//! `_ctype` and `_wctype` begin with EOF's entry, and `_pctype` and `_pwctype`
//! point past it, so that `_pctype[c]` works from -1.

use core::sync::atomic::{AtomicI32, AtomicU16, AtomicU32, Ordering};

use crt::errtext::MESSAGES;
use crt::locale::{Locale, State};
use crt_text::string::narrow_at;
use guest_common::sync::AtomicPointer;

use super::Vc;

const NONE: u32 = 0xffff;
type Table = [AtomicU16; 257];

/// `unsigned short _ctype[257]`: the classes of EOF and each byte in the "C"
/// locale.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _ctype: Table = [const { AtomicU16::new(0) }; 257];
/// `unsigned short _wctype[257]`: those of the wide characters 0 to 255.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _wctype: Table = [const { AtomicU16::new(0) }; 257];
/// [`_ctype`] of the English locale's code page, 1252.
static ANSI: Table = [const { AtomicU16::new(0) }; 257];
/// And of its other one, 437.
static OEM: Table = [const { AtomicU16::new(0) }; 257];

/// `const unsigned short *_pctype`: the table of the `LC_CTYPE` locale.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _pctype: AtomicPointer = AtomicPointer::new(0);
/// `const wctype_t *_pwctype`
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _pwctype: AtomicPointer = AtomicPointer::new(0);

/// `LCID __lc_handle[6]`: each category's locale, 0 for "C". `LC_ALL`'s entry
/// is 0 (inferred: it names no locale of its own).
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __lc_handle: [AtomicU32; 6] = [const { AtomicU32::new(0) }; 6];
/// `UINT __lc_codepage`: the code page of `LC_CTYPE`, 0 for "C".
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __lc_codepage: AtomicU32 = AtomicU32::new(0);
/// `UINT __lc_collate_cp`: that of `LC_COLLATE`.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static __lc_collate_cp: AtomicU32 = AtomicU32::new(0);

/// `char *_sys_errlist[]`: `strerror`'s messages by `errno`, and the one it has
/// for every other value.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _sys_errlist: [AtomicPointer; MESSAGES.len() + 1] = [const { AtomicPointer::new(0) }; MESSAGES.len() + 1];
/// `int _sys_nerr`: the entries of [`_sys_errlist`] for an `errno`.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _sys_nerr: AtomicI32 = AtomicI32::new(MESSAGES.len() as i32);

/// Entry 0 of `table`, EOF's being before it.
fn entries(table: &'static Table) -> u64 {
    &table[1] as *const AtomicU16 as u64
}

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    for c in 0..256 {
        let store = |table: &Table, bits: u32| table[c + 1].store(bits as u16, Ordering::Relaxed);
        store(&_ctype, narrow_at(Vc, Locale::C, c as i32, NONE) as u32);
        store(&ANSI, narrow_at(Vc, Locale::Ansi, c as i32, NONE) as u32);
        store(&OEM, narrow_at(Vc, Locale::Oem, c as i32, NONE) as u32);
        store(&_wctype, crt::classification::msvcrt_wide_class(c as u32));
    }
    _pwctype.store(entries(&_wctype), Ordering::Release);
    for (i, slot) in _sys_errlist.iter().enumerate() {
        slot.store(crt::errtext::message(i as i32).as_ptr() as u64, Ordering::Relaxed);
    }
    follow(State(0));
}

/// The variables of the locale `state`, which `setlocale` set.
pub fn follow(state: State) {
    let ctype = state.get(2);
    let table = match ctype {
        Locale::C => &_ctype,
        Locale::Oem => &OEM,
        Locale::Ansi | Locale::Utf8 => &ANSI,
    };
    _pctype.store(entries(table), Ordering::Release);
    __lc_codepage.store(ctype.codepage(), Ordering::Release);
    __lc_collate_cp.store(state.get(1).codepage(), Ordering::Release);
    for (category, slot) in (1..).zip(&__lc_handle[1..]) {
        /// English (United States), the one locale besides "C" (D107).
        const ENGLISH: u32 = 0x409;
        slot.store(if state.get(category) == Locale::C { 0 } else { ENGLISH }, Ordering::Release);
    }
}

/// `const unsigned short *__pctype_func(void)`: `_pctype`.
#[unsafe(no_mangle)]
pub extern "C" fn __pctype_func() -> u64 {
    _pctype.load(Ordering::Acquire)
}

/// `const wctype_t *__pwctype_func(void)`: `_pwctype`.
#[unsafe(no_mangle)]
pub extern "C" fn __pwctype_func() -> u64 {
    _pwctype.load(Ordering::Acquire)
}

/// `LCID *___lc_handle_func(void)`: `__lc_handle`.
#[unsafe(no_mangle)]
pub extern "C" fn ___lc_handle_func() -> u64 {
    __lc_handle.as_ptr() as u64
}

/// `UINT ___lc_collate_cp_func(void)`: `__lc_collate_cp`.
#[unsafe(no_mangle)]
pub extern "C" fn ___lc_collate_cp_func() -> u32 {
    __lc_collate_cp.load(Ordering::Acquire)
}
