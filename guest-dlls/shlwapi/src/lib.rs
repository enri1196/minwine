//! Our shlwapi.dll (M9 Task 22, D325): the `Path*` helpers forward to
//! kernelbase's (`exports.def`), and `PathIsDirectoryA/W`, shlwapi's alone
//! on Windows, is here, as are `GetAcceptLanguagesA/W` at Windows' ordinals
//! 14 and 15 (M9 Task 41, D667 item 1) and `SHLoadIndirectString` at
//! 487 (slice 3), shlwapi's own entries over kernelbase's. The other shlwapi functions the approved programs import
//! are missing exports (a logging thunk for a static import).

#![no_std]
#![allow(non_snake_case)]

mod imports;

use imports as k;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// `FILE_ATTRIBUTE_DIRECTORY` for a directory, else FALSE; the last error
/// is the attribute query's on failure and untouched otherwise (run r2).
fn is_directory(attrs: impl FnOnce() -> u32) -> u32 {
    let saved = k::GetLastError();
    let a = attrs();
    if a == INVALID_FILE_ATTRIBUTES {
        return 0;
    }
    k::SetLastError(saved);
    a & FILE_ATTRIBUTE_DIRECTORY
}

/// `BOOL PathIsDirectoryW(LPCWSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathIsDirectoryW(path: u64) -> u32 {
    if path == 0 {
        return 0;
    }
    is_directory(|| k::GetFileAttributesW(path))
}

/// `BOOL PathIsDirectoryA(LPCSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathIsDirectoryA(path: u64) -> u32 {
    if path == 0 {
        return 0;
    }
    is_directory(|| k::GetFileAttributesA(path))
}

/// `GetAcceptLanguagesA` (ordinal 14) and `GetAcceptLanguagesW` (ordinal
/// 15), `HRESULT (LPSTR|LPWSTR pszLanguages, DWORD *pcchLanguages)`:
/// shlwapi's own entries (D667 item 1), each an assembly label
/// `shlwapi_<name>` that jumps through shlwapi's import of kernelbase's
/// function of the same name (r1 found their answers identical), exported
/// as `<name> = shlwapi_<name> @N`. A Rust function of that name would be
/// the import's own symbol.
macro_rules! entries {
    ($($name:ident),* $(,)?) => {
        $(
            #[cfg(windows)]
            core::arch::global_asm!(
                ".text",
                concat!(".globl shlwapi_", stringify!($name)),
                concat!(".def shlwapi_", stringify!($name), "; .scl 2; .type 32; .endef"),
                ".p2align 4",
                concat!("shlwapi_", stringify!($name), ":"),
                concat!("jmp qword ptr [rip + __imp_", stringify!($name), "]"),
            );
        )*
    };
}

entries! {
    GetAcceptLanguagesA,
    GetAcceptLanguagesW,
    // `SHLoadIndirectString` (ordinal 487, M9 Task 41 slice 3): shlwapi's
    // own entry over kernelbase's, whose answers r2 found identical.
    SHLoadIndirectString,
}
