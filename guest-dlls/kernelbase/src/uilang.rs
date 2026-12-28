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

use nt_types::NtStatus;
use rtl::uilang::{self, Form};

use crate::answer::*;
use crate::nt::{Param, imports as ntdll};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::*;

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
    let mut language = 0u16;
    ntdll::NtQueryDefaultUILanguage(GuestPtr::of(&mut language));
    language
}

/// `LANGID GetSystemDefaultUILanguage(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDefaultUILanguage() -> u16 {
    let mut language = 0u16;
    ntdll::NtQueryInstallUILanguage(GuestPtr::of(&mut language));
    language
}

/// The first LANGID of the thread list `flags` selects (0: none).
fn first_of(flags: u32) -> u16 {
    let mut units = [0u16; 5 * uilang::MAX_LIST + 1];
    let (mut count, mut size) = (0u32, units.len() as u32);
    let status = ntdll::RtlGetThreadPreferredUILanguages(
        flags | MUI_LANGUAGE_ID,
        GuestPtr::of(&mut count),
        ptr::start_of_mut(&mut units),
        GuestPtr::of(&mut size),
    );
    if status != NtStatus::SUCCESS || count == 0 {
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
        boolean(set_thread(id));
    }
    GetThreadUILanguage()
}

fn set_thread(id: u16) -> R<()> {
    if uilang::by_id(id).is_none() {
        return Err(Win32::FILE_NOT_FOUND);
    }
    let mut one = [0u16; 16];
    uilang::write_one(id, Form::Id, &mut one);
    check(ntdll::RtlSetThreadPreferredUILanguages(MUI_LANGUAGE_ID, ptr::start_of(&one), GuestPtr::null()))
}

/// `BOOL GetThreadPreferredUILanguages(DWORD dwFlags, PULONG
/// pulNumLanguages, PZZWSTR pwszLanguagesBuffer, PULONG pcchLanguagesBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadPreferredUILanguages(
    flags: u32,
    count: GuestPtr<u32>,
    list: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> u32 {
    let query = || {
        let room = room_at(list, given(size)?.read());
        if list.is_null() && size.read() != 0 {
            return Err(Win32::INVALID_PARAMETER);
        }
        // Without a count the list may still be too long for the room (run B29).
        let mut there = 0;
        let at = if count.is_null() { GuestPtr::of(&mut there) } else { count };
        check(ntdll::RtlGetThreadPreferredUILanguages(flags, at, list, size))
            .inspect_err(|_| GuestSlice::new(list, room.len().min(2)).fill(0))?;
        given(count).map(|_| ())
    };
    boolean(query())
}

/// `BOOL GetProcessPreferredUILanguages(DWORD dwFlags, PULONG
/// pulNumLanguages, PZZWSTR pwszLanguagesBuffer, PULONG pcchLanguagesBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessPreferredUILanguages(
    flags: u32,
    count: GuestPtr<u32>,
    list: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> u32 {
    let query = || check(ntdll::RtlGetProcessPreferredUILanguages(flags, given(count)?, list, given(size)?));
    boolean(query())
}

/// ntdll's query of the user's or the system's list.
type Query = fn(u32, GuestPtr<u16>, GuestPtr<u32>, GuestPtr<u16>, GuestPtr<u32>) -> NtStatus;

/// The user or system query: the count reaches the caller on success only.
fn user_or_system(query: Query, flags: u32, count: GuestPtr<u32>, list: GuestPtr<u16>, size: GuestPtr<u32>) -> R<()> {
    let (count, size) = (given(count)?, given(size)?);
    let mut there = 0u32;
    check(query(flags, GuestPtr::null(), GuestPtr::of(&mut there), list, size))?;
    count.write(there);
    Ok(())
}

/// `BOOL GetUserPreferredUILanguages(DWORD dwFlags, PULONG
/// pulNumLanguages, PZZWSTR pwszLanguagesBuffer, PULONG pcchLanguagesBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetUserPreferredUILanguages(
    flags: u32,
    count: GuestPtr<u32>,
    list: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> u32 {
    boolean(user_or_system(ntdll::RtlGetUserPreferredUILanguages, flags, count, list, size))
}

/// `BOOL GetSystemPreferredUILanguages(DWORD dwFlags, PULONG
/// pulNumLanguages, PZZWSTR pwszLanguagesBuffer, PULONG pcchLanguagesBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemPreferredUILanguages(
    flags: u32,
    count: GuestPtr<u32>,
    list: GuestPtr<u16>,
    size: GuestPtr<u32>,
) -> u32 {
    boolean(user_or_system(ntdll::RtlGetSystemPreferredUILanguages, flags, count, list, size))
}

// ------------------------------------------------------------ sets

/// `HSAVEDUILANGUAGES`: the lists that a thread had, kept by ntdll.
pub enum SavedLanguages {}

/// `BOOL SetThreadPreferredUILanguages(DWORD dwFlags, PCZZWSTR
/// pwszLanguagesBuffer, PULONG pulNumLanguages)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadPreferredUILanguages(flags: u32, list: GuestPtr<u16>, count: GuestPtr<u32>) -> u32 {
    boolean(check(ntdll::RtlSetThreadPreferredUILanguages(flags, list, count)))
}

/// `BOOL SetThreadPreferredUILanguages2(ULONG flags, PCZZWSTR languages,
/// PULONG numLanguagesSet, PHSAVEDUILANGUAGES snapshot)`
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadPreferredUILanguages2(
    flags: u32,
    list: GuestPtr<u16>,
    count: GuestPtr<u32>,
    snapshot: GuestPtr<GuestPtr<SavedLanguages>>,
) -> u32 {
    boolean(check(ntdll::RtlSetThreadPreferredUILanguages2(flags, list, count, snapshot)))
}

/// `void RestoreThreadPreferredUILanguages(const HSAVEDUILANGUAGES snapshot)`
#[unsafe(no_mangle)]
pub extern "system" fn RestoreThreadPreferredUILanguages(snapshot: GuestPtr<SavedLanguages>) {
    ntdll::RtlRestoreThreadPreferredUILanguages(snapshot);
}

/// `BOOL SetProcessPreferredUILanguages(DWORD dwFlags, PCZZWSTR
/// pwszLanguagesBuffer, PULONG pulNumLanguages)`
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessPreferredUILanguages(flags: u32, list: GuestPtr<u16>, count: GuestPtr<u32>) -> u32 {
    boolean(check(ntdll::RtlSetProcessPreferredUILanguages(flags, list, count)))
}

// ------------------------------------------------------------ information

/// `BOOL GetUILanguageInfo(DWORD dwFlags, PCZZWSTR pwmszLanguage, PZZWSTR
/// pwszFallbackLanguages, PDWORD pcchFallbackLanguages, PDWORD pAttributes)`:
/// flags other than one form are ERROR_INVALID_PARAMETER with nothing
/// written (r1 `0xc`, `0x10`, `0x1008`).
#[unsafe(no_mangle)]
pub extern "system" fn GetUILanguageInfo(
    flags: u32,
    languages: GuestPtr<u16>,
    fallback: GuestPtr<u16>,
    size: GuestPtr<u32>,
    attributes: GuestPtr<u32>,
) -> u32 {
    let information = || {
        if !matches!(flags, 0 | MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) {
            return Err(Win32::INVALID_PARAMETER);
        }
        let mut all = 0u32;
        check(ntdll::RtlGetUILanguageInfo(flags, languages, fallback, given(size)?, GuestPtr::of(&mut all)))?;
        if !attributes.is_null() {
            attributes.write(all & DOCUMENTED_ATTRIBUTES);
        }
        Ok(())
    };
    boolean(information())
}

/// `UILANGUAGE_ENUMPROCW` and `LANGGROUPLOCALE_ENUMPROCW`.
pub type LanguagesProc = extern "system" fn(GuestPtr<u16>, Param) -> i32;
pub type GroupLocalesProc = extern "system" fn(u32, u32, GuestPtr<u16>, Param) -> i32;

const INVALID_FLAGS: Win32 = Win32(1004);

/// The flags `EnumUILanguages` takes: one form, `MUI_ALL_INSTALLED_LANGUAGES`
/// (0x20), `MUI_LICENSED_LANGUAGES` (0x40) and 0x10 (r1); others are
/// ERROR_INVALID_FLAGS.
const ENUM_UI_FLAGS: u32 = 0x7C;

/// `BOOL EnumUILanguagesW(UILANGUAGE_ENUMPROCW lpUILanguageEnumProc, DWORD
/// dwFlags, LONG_PTR lParam)`: the installed language, by name with
/// `MUI_LANGUAGE_NAME`, else as four hex digits (r1 `info-EnumUILanguages*`).
#[unsafe(no_mangle)]
pub extern "system" fn EnumUILanguagesW(callback: FnPtr<LanguagesProc>, flags: u32, param: Param) -> u32 {
    let enumerate = || {
        let callback = callback.get().ok_or(Win32::INVALID_PARAMETER)?;
        if flags & !ENUM_UI_FLAGS != 0 || flags & 0xC == 0xC {
            return Err(INVALID_FLAGS);
        }
        let form = if flags & MUI_LANGUAGE_NAME != 0 { Form::Name } else { Form::Id };
        let mut one = [0u16; 16];
        uilang::write_one(GetSystemDefaultUILanguage(), form, &mut one);
        callback.call((ptr::start_of_mut(&mut one), param));
        Ok(())
    };
    boolean(enumerate())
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
    (known_group(group) && flags <= 2).into()
}

/// `BOOL EnumLanguageGroupLocalesW(LANGGROUPLOCALE_ENUMPROCW
/// lpLangGroupLocaleEnumProc, LGRPID LanguageGroup, DWORD dwFlags, LONG_PTR
/// lParam)`: an unknown group is ERROR_INVALID_PARAMETER, then flags other
/// than 0 ERROR_INVALID_FLAGS (r1). minwine's one locale, English (United
/// States) (D107), is the only one, in group 1.
#[unsafe(no_mangle)]
pub extern "system" fn EnumLanguageGroupLocalesW(
    callback: FnPtr<GroupLocalesProc>,
    group: u32,
    flags: u32,
    param: Param,
) -> u32 {
    let enumerate = || {
        let callback = callback.get().filter(|_| known_group(group)).ok_or(Win32::INVALID_PARAMETER)?;
        if flags != 0 {
            return Err(INVALID_FLAGS);
        }
        if group == 1 {
            let mut name = b"00000409\0".map(u16::from);
            callback.call((group, 0x409, ptr::start_of_mut(&mut name), param));
        }
        Ok(())
    };
    boolean(enumerate())
}

/// `MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT)`, with the name of run B37.
const PROCESS_DEFAULT: u32 = 0x400;

/// The name of the language `language`, a LANGID, to `room`, as much of it as fits
/// with its NUL: its length.
fn language_name<T: Char>(language: u32, room: GuestSlice<T>) -> R<u32> {
    touch_room(room);
    // All of them are ASCII: a unit is a byte.
    let name = match language {
        PROCESS_DEFAULT => "Process Default Language",
        _ => uilang::display_name(u16::try_from(language).unwrap_or(0)),
    };
    let n = name.len().min(room.len() - 1);
    let mut units = units_with(&[], n)?;
    units.extend(name.bytes().take(n).map(u16::from));
    T::put(&units, room.ptr())?;
    room.set(n, T::default());
    Ok(n as u32)
}

/// `DWORD VerLanguageNameW(DWORD wLang, LPWSTR szLang, DWORD cchLang)`:
/// as much of the name as fits with its NUL; its length. A buffer of one
/// unit gets nothing (r1 `-1`: `r=0 data=[]`).
#[unsafe(no_mangle)]
pub extern "system" fn VerLanguageNameW(language: u32, name: GuestPtr<u16>, size: u32) -> u32 {
    let room = room_at(name, size);
    if room.len() <= 1 { 0 } else { or_zero(language_name(language, room)) }
}

/// `DWORD VerLanguageNameA(DWORD wLang, LPSTR szLang, DWORD cchLang)`: as
/// the W form, but a buffer of one byte gets its NUL (r1 `-1`:
/// `data=[\0]`).
#[unsafe(no_mangle)]
pub extern "system" fn VerLanguageNameA(language: u32, name: GuestPtr<u8>, size: u32) -> u32 {
    let room = room_at(name, size);
    if room.is_empty() { 0 } else { or_zero(language_name(language, room)) }
}

const CANNOT_COPY: Win32 = Win32(266);
/// What a NULL buffer sets the size to (r1 `nullbuf`: `cch=85`).
const NULL_BUFFER_SIZE: u32 = 85;

/// The accept-language list, the user's UI language ("en-US", r1), to `list`, whose size
/// is at `size`. What does not fit is `ERROR_CANNOT_COPY`, the size then 0. The room is
/// also given to `fits` or to `short`, for what this form does with it.
fn accept_languages<T: Char>(
    list: GuestPtr<T>,
    size: GuestPtr<u32>,
    fits: impl FnOnce(GuestSlice<T>),
    short: impl FnOnce(GuestSlice<T>, &[u16]),
) -> R<HResult> {
    if size.is_null() {
        return Ok(HResult::INVALID_ARG);
    }
    if list.is_null() {
        size.write(NULL_BUFFER_SIZE);
        return Ok(Win32::FILE_NOT_FOUND.into());
    }
    let mut one = [0u16; 16];
    let length = uilang::write_one(GetUserDefaultUILanguage(), Form::Name, &mut one);
    let room = GuestSlice::new(list, size.read() as usize);
    if length >= room.len() {
        short(room, &one[..length]);
        size.write(0);
        return Err(CANNOT_COPY);
    }
    T::put(&one[..=length], list)?;
    fits(room);
    size.write(length as u32);
    Ok(HResult::OK)
}

/// The result, or the error's with that last error.
fn result(answer: R<HResult>) -> HResult {
    answer.unwrap_or_else(|e| {
        set_last(e);
        e.into()
    })
}

/// `HRESULT GetAcceptLanguagesW(LPWSTR pszLanguages, DWORD *pcchLanguages)`:
/// a buffer too small takes what fits with a NUL, the size becomes 0 and
/// the result `HRESULT_FROM_WIN32(ERROR_CANNOT_COPY)` with that last error
/// (r1 `info-GetAcceptLanguagesW-*`).
#[unsafe(no_mangle)]
pub extern "system" fn GetAcceptLanguagesW(list: GuestPtr<u16>, size: GuestPtr<u32>) -> HResult {
    let short = |room: GuestSlice<u16>, languages: &[u16]| {
        if let Some(most) = room.len().checked_sub(1) {
            put(room.ptr(), &languages[..most]);
            room.set(most, 0);
        }
    };
    result(accept_languages(list, size, |_| {}, short))
}

/// `HRESULT GetAcceptLanguagesA(LPSTR pszLanguages, DWORD *pcchLanguages)`:
/// a buffer too small gets nothing; one large enough also gets a NUL in
/// its last byte (r1 `info-GetAcceptLanguagesA-*-64`).
#[unsafe(no_mangle)]
pub extern "system" fn GetAcceptLanguagesA(list: GuestPtr<u8>, size: GuestPtr<u32>) -> HResult {
    result(accept_languages(list, size, |room| room.set(room.len() - 1, 0), |_, _| {}))
}
