//! kernel32's own UI-language entries (M9 Task 41, D667 item 1): 26100's
//! kernel32 exports these as code, not forwarders (native run r1 of
//! `m9_uilang_probe`, `exports-kernel32-*`). Each runs kernelbase's
//! function of the same name; the ANSI enumerations and
//! `NotifyUILanguageChange` are kernel32's alone.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};

use crate::imports;
use nt_types::{Ptr, SPtr};

const ERROR_INVALID_PARAMETER: u32 = 87;

// kernel32's entries that run kernelbase's function of the same name are
// `exports.def`'s `<name> = k32_<name>` lines, labels guest-build generates
// (D860; `lib.rs`).

/// The ASCII string at `w` (a language name, LANGID or LCID: never
/// anything else) as bytes with a NUL.
fn narrow(w: u64) -> [u8; 32] {
    let w = GuestPtr::<u16>::new(w);
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().take(31).enumerate() {
        let u = w.add(i).read();
        if u == 0 {
            break;
        }
        *slot = u as u8;
    }
    out
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// The caller's ANSI callback and its lParam, on the A function's stack:
    /// its address is the `lParam` of kernelbase's W enumeration, which hands
    /// it back to the thunk unread.
    #[repr(C)]
    struct EnumThunk {
        proc_: u64 = 0,
        lparam: u64 = 8,
    }
}

/// `UILANGUAGE_ENUMPROCW` for `EnumUILanguagesA`: the caller's procedure
/// with the name in ANSI.
extern "system" fn ui_thunk(name: Ptr, cb: Ptr) -> u32 {
    let (name, cb) = (nt_types::wide(name), nt_types::wide(cb));
    let cb = GuestPtr::<EnumThunk>::new(cb);
    let c = field!(cb, EnumThunk.proc_).read();
    let lparam = field!(cb, EnumThunk.lparam).read();
    let mut a = narrow(name);
    ptr::call2(c, ptr::addr_of(&mut a), lparam) as u32
}

/// `LANGGROUPLOCALE_ENUMPROCW` for `EnumLanguageGroupLocalesA`.
extern "system" fn lgl_thunk(group: u32, lcid: u32, name: Ptr, cb: Ptr) -> u32 {
    let (name, cb) = (nt_types::wide(name), nt_types::wide(cb));
    let cb = GuestPtr::<EnumThunk>::new(cb);
    let c = field!(cb, EnumThunk.proc_).read();
    let lparam = field!(cb, EnumThunk.lparam).read();
    let mut a = narrow(name);
    ptr::call4(c, u64::from(group), u64::from(lcid), ptr::addr_of(&mut a), lparam) as u32
}

/// `BOOL EnumUILanguagesA(UILANGUAGE_ENUMPROCA, DWORD, LONG_PTR)`:
/// kernelbase's W enumeration, each name passed on in ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn EnumUILanguagesA(proc_: Ptr, flags: u32, lparam: SPtr) -> u32 {
    let proc_ = nt_types::wide(proc_);
    let lparam = nt_types::wide_s(lparam);
    if proc_ == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut cb = EnumThunk { proc_, lparam };
    let thunk = ui_thunk as extern "system" fn(Ptr, Ptr) -> u32;
    imports::EnumUILanguagesW(thunk as usize as u64, flags, ptr::addr_of(&mut cb))
}

/// `BOOL EnumLanguageGroupLocalesA(LANGGROUPLOCALE_ENUMPROCA, LGRPID, DWORD, LONG_PTR)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumLanguageGroupLocalesA(proc_: Ptr, group: u32, flags: u32, lparam: SPtr) -> u32 {
    let proc_ = nt_types::wide(proc_);
    let lparam = nt_types::wide_s(lparam);
    if proc_ == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut cb = EnumThunk { proc_, lparam };
    let thunk = lgl_thunk as extern "system" fn(u32, u32, Ptr, Ptr) -> u32;
    imports::EnumLanguageGroupLocalesW(thunk as usize as u64, group, flags, ptr::addr_of(&mut cb))
}

/// `BOOL NotifyUILanguageChange(DWORD dwFlags, PCWSTR pcwstrNewLanguage,
/// PCWSTR pcwstrPreviousLanguage, DWORD dwReserved, PDWORD pdwStatusRtrn)`:
/// ERROR_INVALID_PARAMETER with the status `STATUS_INVALID_PARAMETER`, for
/// every argument r1 tried (D667 item 3).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyUILanguageChange(_flags: u32, _new: Ptr, _prev: Ptr, _reserved: u32, status: Ptr) -> u32 {
    let _new = nt_types::wide(_new);
    let _prev = nt_types::wide(_prev);
    let status = nt_types::wide(status);
    if status != 0 {
        ptr::write_u32(status, 0xC000_000D);
    }
    imports::SetLastError(ERROR_INVALID_PARAMETER);
    0
}

// ------------------------------------------------------------ string loaders

const RT_STRING: u64 = 6;

/// `LoadStringW` over kernelbase's resource functions, in language
/// `lang` (r2 `fallback-*-lsbw`, `-lsbexw`, `fallback-lsbexw-lang410`): a
/// NULL buffer is 87, a missing block 0 with FindResource's error, an
/// empty string 0 with the last error untouched, a zero size the string's
/// read-only address and its length.
fn load_string(h: u64, id: u32, buf: u64, max: i32, lang: u16) -> i32 {
    if buf == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let r = imports::FindResourceExW(h, RT_STRING, u64::from((id >> 4) + 1), lang);
    if r == 0 {
        return 0;
    }
    let size = u64::from(imports::SizeofResource(h, r));
    let mut p = imports::LoadResource(h, r);
    if p == 0 {
        return 0;
    }
    let end = p + size;
    for _ in 0..(id & 15) {
        if p + 2 > end {
            return 0;
        }
        p += 2 + 2 * u64::from(ptr::read_u16(p));
    }
    if p + 2 > end {
        return 0;
    }
    let n = i32::from(ptr::read_u16(p));
    if p + 2 + 2 * n as u64 > end {
        return 0;
    }
    if max == 0 {
        ptr::write_ptr(buf, p + 2);
        return n;
    }
    if max < 0 {
        return 0;
    }
    let k = n.min(max - 1);
    ptr::copy(buf, p + 2, 2 * k as u64);
    GuestPtr::<u16>::new(buf).add(k as usize).write(0);
    k
}

/// `int LoadStringBaseW(HINSTANCE, UINT, LPWSTR, int)`: kernel32's own
/// (D667 item 1; no public declaration, r2 calls it with `LoadStringW`'s
/// arguments and it answers as `LoadStringW` does).
#[unsafe(no_mangle)]
pub extern "system" fn LoadStringBaseW(h: Ptr, id: u32, buf: Ptr, max: i32) -> i32 {
    load_string(nt_types::wide(h), id, nt_types::wide(buf), max, 0)
}

/// `int LoadStringBaseExW(HINSTANCE, UINT, LPWSTR, int, LANGID)`:
/// kernel32's own; the fifth argument is the language
/// (`fallback-lsbexw-lang410`: 0x0410 finds it-IT's strings or fails with
/// 1815, as `FindResourceExW` of 0x0410 does).
#[unsafe(no_mangle)]
pub extern "system" fn LoadStringBaseExW(h: Ptr, id: u32, buf: Ptr, max: i32, lang: Ptr) -> i32 {
    load_string(nt_types::wide(h), id, nt_types::wide(buf), max, lang as u16)
}
