//! UI languages (M9 Task 41, D667 items 2 and 3): the Win32 face of
//! ntdll's settings (`ntdll/src/uilang.rs`), as native run r1 of
//! `m9_uilang_probe` shows 10.0.26100's.
//!
//! - **Queries** call `RtlGet*PreferredUILanguages`. The thread query
//!   writes its count even when the buffer is too small, and its failures
//!   clear the buffer's first two units (r1 `0xc-big`: `data=[\0\0]`); the
//!   user and system queries write their count only on success.
//! - **Sets** call ntdll's `RtlSet*PreferredUILanguages(2)` and
//!   `RtlRestoreThreadPreferredUILanguages` (D668 item 4).
//! - **Information.** `GetUILanguageInfo` checks its flags (names or IDs
//!   only) and keeps the documented attribute bits of
//!   `RtlGetUILanguageInfo`'s; `EnumUILanguages` gives the installed
//!   language (en-US); `IsValidLanguageGroup` knows the 17 groups;
//!   `EnumLanguageGroupLocales` gives minwine's one locale (D107) in its
//!   group; `VerLanguageName` and `GetAcceptLanguages` as r1 shows.

use guest_common::ptr::{self, GuestPtr, read_u32, write_u32};
use rtl::uilang::{self, Form};

use crate::base::{FALSE, TRUE, err, fail, nt_error, set_error};
use crate::imports;
use nt_types::{Ptr, SPtr};

/// `MUI_*` flags (`winnls.h`).
const MUI_LANGUAGE_ID: u32 = uilang::MUI_LANGUAGE_ID;
const MUI_LANGUAGE_NAME: u32 = uilang::MUI_LANGUAGE_NAME;
const MUI_MERGE: u32 = 0x30;
const MUI_THREAD_LANGUAGES: u32 = 0x40;

/// The attribute bits `GetUILanguageInfo` documents: `MUI_FULL_LANGUAGE`,
/// `MUI_PARTIAL_LANGUAGE`, `MUI_LIP_LANGUAGE`, `MUI_LANGUAGE_INSTALLED`,
/// `MUI_LANGUAGE_LICENSED` (r1: ntdll's 0x171 is kernelbase's 0x61).
const DOCUMENTED_ATTRIBUTES: u32 = 0x67;

// ------------------------------------------------------------ queries

/// `LANGID GetUserDefaultUILanguage(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetUserDefaultUILanguage() -> u16 {
    let mut v = 0u16;
    imports::NtQueryDefaultUILanguage(ptr::addr_of(&mut v));
    v
}

/// `LANGID GetSystemDefaultUILanguage(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDefaultUILanguage() -> u16 {
    let mut v = 0u16;
    imports::NtQueryInstallUILanguage(ptr::addr_of(&mut v));
    v
}

/// The first LANGID of the thread list `flags` selects (0: none).
fn first_of(flags: u32) -> u16 {
    let mut units = [0u16; 5 * uilang::MAX_LIST + 1];
    let (mut num, mut len) = (0u32, units.len() as u32);
    let s = imports::RtlGetThreadPreferredUILanguages(
        flags | MUI_LANGUAGE_ID,
        ptr::addr_of(&mut num),
        ptr::addr_of(&mut units),
        ptr::addr_of(&mut len),
    );
    if s != 0 || num == 0 {
        return 0;
    }
    uilang::parse_one(&units[..4], Form::Id).unwrap_or(0)
}

/// `LANGID GetThreadUILanguage(void)`: the first language of the
/// thread's own list, else of its merged list (which the TEB then keeps,
/// r1 `teb-tui-0`).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadUILanguage() -> u16 {
    match first_of(MUI_THREAD_LANGUAGES) {
        0 => first_of(MUI_MERGE),
        id => id,
    }
}

/// `LANGID SetThreadUILanguage(LANGID LangId)`: 0 asks; a LANGID of the
/// table becomes the thread's list; another is ERROR_FILE_NOT_FOUND. The
/// thread UI language either way (r1 `set-tui-*`).
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadUILanguage(id: u16) -> u16 {
    if id != 0 {
        if uilang::by_id(id).is_none() {
            set_error(err::FILE_NOT_FOUND);
        } else {
            let mut one = [0u16; 16];
            uilang::write_one(id, Form::Id, &mut one);
            let s = imports::RtlSetThreadPreferredUILanguages(MUI_LANGUAGE_ID, ptr::addr_of(&mut one), 0);
            if s != 0 {
                nt_error(s);
            }
        }
    }
    GetThreadUILanguage()
}

/// The units a buffer of `*cch` units at `buf` holds (0 for none).
fn capacity(buf: u64, cch: u64) -> u32 {
    if buf == 0 { 0 } else { read_u32(cch) }
}

/// `BOOL GetThreadPreferredUILanguages(DWORD dwFlags, PULONG
/// pulNumLanguages, PZZWSTR pwszLanguagesBuffer, PULONG pcchLanguagesBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadPreferredUILanguages(flags: u32, num: Ptr, buf: Ptr, cch: Ptr) -> u32 {
    let num = nt_types::wide(num);
    let buf = nt_types::wide(buf);
    let cch = nt_types::wide(cch);
    if num == 0 || cch == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let cap = capacity(buf, cch);
    let s = imports::RtlGetThreadPreferredUILanguages(flags, num, buf, cch);
    if s == 0 {
        return TRUE;
    }
    for i in 0..cap.min(2) {
        GuestPtr::<u16>::new(buf).add(i as usize).write(0);
    }
    nt_error(s);
    FALSE
}

/// `BOOL GetProcessPreferredUILanguages(DWORD dwFlags, PULONG
/// pulNumLanguages, PZZWSTR pwszLanguagesBuffer, PULONG pcchLanguagesBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessPreferredUILanguages(flags: u32, num: Ptr, buf: Ptr, cch: Ptr) -> u32 {
    let num = nt_types::wide(num);
    let buf = nt_types::wide(buf);
    let cch = nt_types::wide(cch);
    if num == 0 || cch == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    match imports::RtlGetProcessPreferredUILanguages(flags, num, buf, cch) {
        0 => TRUE,
        s => {
            nt_error(s);
            FALSE
        }
    }
}

/// The user or system query: the count reaches the caller on success only.
fn user_or_system(system: bool, flags: u32, num: u64, buf: u64, cch: u64) -> u32 {
    if num == 0 || cch == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut n = 0u32;
    let s = if system {
        imports::RtlGetSystemPreferredUILanguages(flags, 0, ptr::addr_of(&mut n), buf, cch)
    } else {
        imports::RtlGetUserPreferredUILanguages(flags, 0, ptr::addr_of(&mut n), buf, cch)
    };
    if s != 0 {
        nt_error(s);
        return FALSE;
    }
    write_u32(num, n);
    TRUE
}

/// `BOOL GetUserPreferredUILanguages(DWORD dwFlags, PULONG
/// pulNumLanguages, PZZWSTR pwszLanguagesBuffer, PULONG pcchLanguagesBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetUserPreferredUILanguages(flags: u32, num: Ptr, buf: Ptr, cch: Ptr) -> u32 {
    let num = nt_types::wide(num);
    let buf = nt_types::wide(buf);
    let cch = nt_types::wide(cch);
    user_or_system(false, flags, num, buf, cch)
}

/// `BOOL GetSystemPreferredUILanguages(DWORD dwFlags, PULONG
/// pulNumLanguages, PZZWSTR pwszLanguagesBuffer, PULONG pcchLanguagesBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemPreferredUILanguages(flags: u32, num: Ptr, buf: Ptr, cch: Ptr) -> u32 {
    let num = nt_types::wide(num);
    let buf = nt_types::wide(buf);
    let cch = nt_types::wide(cch);
    user_or_system(true, flags, num, buf, cch)
}

// ------------------------------------------------------------ sets

/// `BOOL SetThreadPreferredUILanguages(DWORD dwFlags, PCZZWSTR
/// pwszLanguagesBuffer, PULONG pulNumLanguages)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadPreferredUILanguages(flags: u32, list: Ptr, num: Ptr) -> u32 {
    let list = nt_types::wide(list);
    let num = nt_types::wide(num);
    crate::base::bool_of(imports::RtlSetThreadPreferredUILanguages(flags, list, num))
}

/// `BOOL SetThreadPreferredUILanguages2(ULONG flags, PCZZWSTR languages,
/// PULONG numLanguagesSet, PHSAVEDUILANGUAGES snapshot)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadPreferredUILanguages2(flags: u32, list: Ptr, num: Ptr, snapshot: Ptr) -> u32 {
    let list = nt_types::wide(list);
    let num = nt_types::wide(num);
    let snapshot = nt_types::wide(snapshot);
    crate::base::bool_of(imports::RtlSetThreadPreferredUILanguages2(flags, list, num, snapshot))
}

/// `void RestoreThreadPreferredUILanguages(const HSAVEDUILANGUAGES snapshot)`
#[unsafe(no_mangle)]
pub extern "system" fn RestoreThreadPreferredUILanguages(snapshot: Ptr) {
    let snapshot = nt_types::wide(snapshot);
    imports::RtlRestoreThreadPreferredUILanguages(snapshot);
}

/// `BOOL SetProcessPreferredUILanguages(DWORD dwFlags, PCZZWSTR
/// pwszLanguagesBuffer, PULONG pulNumLanguages)`
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessPreferredUILanguages(flags: u32, list: Ptr, num: Ptr) -> u32 {
    let list = nt_types::wide(list);
    let num = nt_types::wide(num);
    crate::base::bool_of(imports::RtlSetProcessPreferredUILanguages(flags, list, num))
}

// ------------------------------------------------------------ information

/// `BOOL GetUILanguageInfo(DWORD dwFlags, PCZZWSTR pwmszLanguage, PZZWSTR
/// pwszFallbackLanguages, PDWORD pcchFallbackLanguages, PDWORD pAttributes)`:
/// flags other than one form are ERROR_INVALID_PARAMETER with nothing
/// written (r1 `0xc`, `0x10`, `0x1008`).
#[unsafe(no_mangle)]
pub extern "system" fn GetUILanguageInfo(flags: u32, langs: Ptr, fallback: Ptr, cch: Ptr, attrs: Ptr) -> u32 {
    let langs = nt_types::wide(langs);
    let fallback = nt_types::wide(fallback);
    let cch = nt_types::wide(cch);
    let attrs = nt_types::wide(attrs);
    if !matches!(flags, 0 | MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) || cch == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut a = 0u32;
    let s = imports::RtlGetUILanguageInfo(flags, langs, fallback, cch, ptr::addr_of(&mut a));
    if s != 0 {
        nt_error(s);
        return FALSE;
    }
    if attrs != 0 {
        write_u32(attrs, a & DOCUMENTED_ATTRIBUTES);
    }
    TRUE
}

/// The flags `EnumUILanguages` takes: one form, `MUI_ALL_INSTALLED_LANGUAGES`
/// (0x20), `MUI_LICENSED_LANGUAGES` (0x40) and 0x10 (r1); others are
/// ERROR_INVALID_FLAGS.
const ENUM_UI_FLAGS: u32 = 0x7C;

/// `BOOL EnumUILanguagesW(UILANGUAGE_ENUMPROCW lpUILanguageEnumProc, DWORD
/// dwFlags, LONG_PTR lParam)`: the installed language, by name with
/// `MUI_LANGUAGE_NAME`, else as four hex digits (r1 `info-EnumUILanguages*`).
#[unsafe(no_mangle)]
pub extern "system" fn EnumUILanguagesW(proc_: Ptr, flags: u32, lparam: SPtr) -> u32 {
    let proc_ = nt_types::wide(proc_);
    let lparam = nt_types::wide_s(lparam);
    if proc_ == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    if flags & !ENUM_UI_FLAGS != 0 || flags & 0xC == 0xC {
        return fail(err::INVALID_FLAGS);
    }
    let form = if flags & MUI_LANGUAGE_NAME != 0 { Form::Name } else { Form::Id };
    let mut one = [0u16; 16];
    uilang::write_one(GetSystemDefaultUILanguage(), form, &mut one);
    ptr::call2(proc_, ptr::addr_of(&mut one), lparam);
    TRUE
}

/// `LGRPID_WESTERN_EUROPE` to `LGRPID_ARMENIAN`.
fn known_group(group: u32) -> bool {
    (1..=0x11).contains(&group)
}

/// `BOOL IsValidLanguageGroup(LGRPID LanguageGroup, DWORD dwFlags)`: the
/// 17 groups, with flags 0, `LGRPID_INSTALLED` or `LGRPID_SUPPORTED`; the
/// last error is left alone (r1 `info-IsValidLanguageGroup-*`).
#[unsafe(no_mangle)]
pub extern "system" fn IsValidLanguageGroup(group: u32, flags: u32) -> u32 {
    if known_group(group) && flags <= 2 { TRUE } else { FALSE }
}

/// `BOOL EnumLanguageGroupLocalesW(LANGGROUPLOCALE_ENUMPROCW
/// lpLangGroupLocaleEnumProc, LGRPID LanguageGroup, DWORD dwFlags, LONG_PTR
/// lParam)`: an unknown group is ERROR_INVALID_PARAMETER, then flags other
/// than 0 ERROR_INVALID_FLAGS (r1). minwine's one locale, English (United
/// States) (D107), is the only one, in group 1.
#[unsafe(no_mangle)]
pub extern "system" fn EnumLanguageGroupLocalesW(proc_: Ptr, group: u32, flags: u32, lparam: SPtr) -> u32 {
    let proc_ = nt_types::wide(proc_);
    let lparam = nt_types::wide_s(lparam);
    if proc_ == 0 || !known_group(group) {
        return fail(err::INVALID_PARAMETER);
    }
    if flags != 0 {
        return fail(err::INVALID_FLAGS);
    }
    if group == 1 {
        let mut name = [0x30u16, 0x30, 0x30, 0x30, 0x30, 0x34, 0x30, 0x39, 0];
        ptr::call4(proc_, 1, 0x409, ptr::addr_of(&mut name), lparam);
    }
    TRUE
}

/// `DWORD VerLanguageNameW(DWORD wLang, LPWSTR szLang, DWORD cchLang)`:
/// as much of the name as fits with its NUL; its length. A buffer of one
/// unit gets nothing (r1 `-1`: `r=0 data=[]`).
#[unsafe(no_mangle)]
pub extern "system" fn VerLanguageNameW(lang: u32, buf: Ptr, cch: u32) -> u32 {
    let buf = nt_types::wide(buf);
    let name = uilang::display_name(if lang > 0xFFFF { 0 } else { lang as u16 });
    if buf == 0 || cch <= 1 {
        return 0;
    }
    let n = name.len().min(cch as usize - 1);
    for (i, b) in name.bytes().take(n).enumerate() {
        GuestPtr::<u16>::new(buf).add(i).write(u16::from(b));
    }
    GuestPtr::<u16>::new(buf).add(n).write(0);
    n as u32
}

/// `DWORD VerLanguageNameA(DWORD wLang, LPSTR szLang, DWORD cchLang)`: as
/// the W form, but a buffer of one byte gets its NUL (r1 `-1`:
/// `data=[\0]`).
#[unsafe(no_mangle)]
pub extern "system" fn VerLanguageNameA(lang: u32, buf: Ptr, cch: u32) -> u32 {
    let buf = nt_types::wide(buf);
    let name = uilang::display_name(if lang > 0xFFFF { 0 } else { lang as u16 });
    if buf == 0 || cch == 0 {
        return 0;
    }
    let n = name.len().min(cch as usize - 1);
    for (i, b) in name.bytes().take(n).enumerate() {
        GuestPtr::<u8>::new(buf).add(i).write(b);
    }
    GuestPtr::<u8>::new(buf).add(n).write(0);
    n as u32
}

/// `E_INVALIDARG`, `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)` and
/// `HRESULT_FROM_WIN32(ERROR_CANNOT_COPY)`.
const E_INVALIDARG: u32 = 0x8007_0057;
const HR_FILE_NOT_FOUND: u32 = 0x8007_0002;
const HR_CANNOT_COPY: u32 = 0x8007_010A;
const ERROR_CANNOT_COPY: u32 = 266;
/// What a NULL buffer sets the size to (r1 `nullbuf`: `cch=85`).
const NULL_BUFFER_SIZE: u32 = 85;

/// The accept-language list: the user's UI language ("en-US", r1).
fn accept_language() -> ([u16; 16], usize) {
    let mut one = [0u16; 16];
    let n = uilang::write_one(GetUserDefaultUILanguage(), Form::Name, &mut one);
    (one, n)
}

/// `HRESULT GetAcceptLanguagesW(LPWSTR pszLanguages, DWORD *pcchLanguages)`:
/// a buffer too small takes what fits with a NUL, the size becomes 0 and
/// the result `HRESULT_FROM_WIN32(ERROR_CANNOT_COPY)` with that last error
/// (r1 `info-GetAcceptLanguagesW-*`).
#[unsafe(no_mangle)]
pub extern "system" fn GetAcceptLanguagesW(buf: Ptr, cch: Ptr) -> u32 {
    let buf = nt_types::wide(buf);
    let cch = nt_types::wide(cch);
    if cch == 0 {
        return E_INVALIDARG;
    }
    if buf == 0 {
        write_u32(cch, NULL_BUFFER_SIZE);
        return HR_FILE_NOT_FOUND;
    }
    let (s, n) = accept_language();
    let cap = read_u32(cch) as usize;
    if n + 1 > cap {
        if cap > 0 {
            for (i, &u) in s.iter().take(cap - 1).enumerate() {
                GuestPtr::<u16>::new(buf).add(i).write(u);
            }
            GuestPtr::<u16>::new(buf).add(cap - 1).write(0);
        }
        write_u32(cch, 0);
        set_error(ERROR_CANNOT_COPY);
        return HR_CANNOT_COPY;
    }
    for (i, &u) in s.iter().take(n + 1).enumerate() {
        GuestPtr::<u16>::new(buf).add(i).write(u);
    }
    write_u32(cch, n as u32);
    0
}

/// `HRESULT GetAcceptLanguagesA(LPSTR pszLanguages, DWORD *pcchLanguages)`:
/// a buffer too small gets nothing; one large enough also gets a NUL in
/// its last byte (r1 `info-GetAcceptLanguagesA-*-64`).
#[unsafe(no_mangle)]
pub extern "system" fn GetAcceptLanguagesA(buf: Ptr, cch: Ptr) -> u32 {
    let buf = nt_types::wide(buf);
    let cch = nt_types::wide(cch);
    if cch == 0 {
        return E_INVALIDARG;
    }
    if buf == 0 {
        write_u32(cch, NULL_BUFFER_SIZE);
        return HR_FILE_NOT_FOUND;
    }
    let (s, n) = accept_language();
    let cap = read_u32(cch) as usize;
    if n + 1 > cap {
        write_u32(cch, 0);
        set_error(ERROR_CANNOT_COPY);
        return HR_CANNOT_COPY;
    }
    for (i, &u) in s.iter().take(n + 1).enumerate() {
        GuestPtr::<u8>::new(buf).add(i).write(u as u8);
    }
    GuestPtr::<u8>::new(buf).add(cap as usize - 1).write(0);
    write_u32(cch, n as u32);
    0
}
