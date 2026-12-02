//! kernel32's own UI-language entries (M9 Task 41, D667 item 1): 26100's
//! kernel32 exports these as code, not forwarders (native run r1 of
//! `m9_uilang_probe`, `exports-kernel32-*`). Each runs kernelbase's
//! function of the same name; the ANSI enumerations and
//! `NotifyUILanguageChange` are kernel32's alone.

use guest_common::ptr;

use crate::imports;

const ERROR_INVALID_PARAMETER: u32 = 87;

/// kernel32's entries that run kernelbase's function of the same name: an
/// assembly label `k32_<name>` that jumps through kernel32's import of it,
/// exported as `<name>` (`exports.def`'s `<name> = k32_<name>`). A Rust
/// function of that name would be the import's own symbol, so the entry
/// would call itself.
macro_rules! entries {
    ($($name:ident),* $(,)?) => {
        $(
            #[cfg(windows)]
            core::arch::global_asm!(
                ".text",
                concat!(".globl k32_", stringify!($name)),
                concat!(".def k32_", stringify!($name), "; .scl 2; .type 32; .endef"),
                ".p2align 4",
                concat!("k32_", stringify!($name), ":"),
                concat!("jmp qword ptr [rip + __imp_", stringify!($name), "]"),
            );
        )*
    };
}

entries! {
    EnumLanguageGroupLocalesW,
    EnumUILanguagesW,
    GetProcessPreferredUILanguages,
    GetSystemDefaultUILanguage,
    GetSystemPreferredUILanguages,
    GetThreadPreferredUILanguages,
    GetThreadUILanguage,
    GetUILanguageInfo,
    GetUserDefaultUILanguage,
    GetUserPreferredUILanguages,
    IsValidLanguageGroup,
    SetProcessPreferredUILanguages,
    SetThreadPreferredUILanguages,
    SetThreadUILanguage,
    VerLanguageNameA,
    VerLanguageNameW,
}

/// The ASCII string at `w` (a language name, LANGID or LCID: never
/// anything else) as bytes with a NUL.
fn narrow(w: u64) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().take(31).enumerate() {
        let u = ptr::read_u16(w + 2 * i as u64);
        if u == 0 {
            break;
        }
        *slot = u as u8;
    }
    out
}

/// `UILANGUAGE_ENUMPROCW` for `EnumUILanguagesA`: the caller's procedure
/// with the name in ANSI.
extern "system" fn ui_thunk(name: u64, cb: u64) -> u32 {
    let c = ptr::read_u64(cb);
    let lparam = ptr::read_u64(cb + 8);
    let mut a = narrow(name);
    ptr::call2(c, ptr::addr_of(&mut a), lparam) as u32
}

/// `LANGGROUPLOCALE_ENUMPROCW` for `EnumLanguageGroupLocalesA`.
extern "system" fn lgl_thunk(group: u32, lcid: u32, name: u64, cb: u64) -> u32 {
    let c = ptr::read_u64(cb);
    let lparam = ptr::read_u64(cb + 8);
    let mut a = narrow(name);
    ptr::call4(c, u64::from(group), u64::from(lcid), ptr::addr_of(&mut a), lparam) as u32
}

/// `BOOL EnumUILanguagesA(UILANGUAGE_ENUMPROCA, DWORD, LONG_PTR)`:
/// kernelbase's W enumeration, each name passed on in ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn EnumUILanguagesA(proc_: u64, flags: u32, lparam: u64) -> u32 {
    if proc_ == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    // The caller's ANSI callback and its lParam, which kernelbase's W
    // enumeration hands back to the thunk.
    let mut cb = [proc_, lparam];
    let thunk = ui_thunk as extern "system" fn(u64, u64) -> u32;
    imports::EnumUILanguagesW(thunk as usize as u64, flags, ptr::addr_of(&mut cb))
}

/// `BOOL EnumLanguageGroupLocalesA(LANGGROUPLOCALE_ENUMPROCA, LGRPID, DWORD, LONG_PTR)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumLanguageGroupLocalesA(proc_: u64, group: u32, flags: u32, lparam: u64) -> u32 {
    if proc_ == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    // The caller's ANSI callback and its lParam, which kernelbase's W
    // enumeration hands back to the thunk.
    let mut cb = [proc_, lparam];
    let thunk = lgl_thunk as extern "system" fn(u32, u32, u64, u64) -> u32;
    imports::EnumLanguageGroupLocalesW(thunk as usize as u64, group, flags, ptr::addr_of(&mut cb))
}

/// `BOOL NotifyUILanguageChange(DWORD dwFlags, PCWSTR pcwstrNewLanguage,
/// PCWSTR pcwstrPreviousLanguage, DWORD dwReserved, PDWORD pdwStatusRtrn)`:
/// ERROR_INVALID_PARAMETER with the status `STATUS_INVALID_PARAMETER`, for
/// every argument r1 tried (D667 item 3).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyUILanguageChange(_flags: u32, _new: u64, _prev: u64, _reserved: u32, status: u64) -> u32 {
    if status != 0 {
        ptr::write_u32(status, 0xC000_000D);
    }
    imports::SetLastError(ERROR_INVALID_PARAMETER);
    0
}
