//! Scripts and NLS versions (D1279, D1404), by their Learn pages and native
//! run 51923981536 (probe `text`). The data and the rules are `rtl::scripts`.

use guest_common::field;
use nt_types::abi::NlsVersionInfoEx;
use rtl::scripts::{self, Found};

use super::{Form, INVALID_FLAGS, Lcid, Locale, composed, put, room, upto};
use crate::ansi::Page;
use crate::answer::*;
use crate::ptr::{GuestPtr, keeping};
use crate::text::Units;

const GSS_ALLOW_INHERITED_COMMON: u32 = 1;
const VS_ALLOW_LATIN: u32 = 1;
/// SYSNLS_FUNCTION's one value.
const COMPARE_STRING: u32 = 1;

/// `int GetStringScripts(DWORD dwFlags, LPCWSTR lpString, int cchString,
/// LPWSTR lpScripts, int cchScripts)` (Learn). A length of 0 is an empty
/// string, whose answer is an empty one. In a room too small stand the scripts that
/// fill it, or fewer units and a NUL (run B37).
#[unsafe(no_mangle)]
pub extern "system" fn GetStringScripts(
    flags: u32,
    text: GuestPtr<u16>,
    length: i32,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    let answer = || {
        if flags & !GSS_ALLOW_INHERITED_COMMON != 0 {
            return Err(INVALID_FLAGS);
        }
        given(text)?;
        let room = room(to, count)?;
        if length < -1 {
            return Err(Win32::INVALID_PARAMETER);
        }
        let found = Found::new(upto(text, length).iter());
        let mut names = composed(&[0], |out| {
            for name in found.names(flags & GSS_ALLOW_INHERITED_COMMON != 0) {
                name.iter().chain(b";").for_each(|&b| out(u16::from(b)));
            }
        })?;
        if room.is_empty() || names.len() <= room.len() {
            return u16::answer(names, Page::Latin1, room);
        }
        names.truncate(room.len());
        if !room.len().is_multiple_of(5) {
            names[room.len() - 1] = 0;
        }
        keeping(names, |names| put(room.ptr(), names));
        Err(Win32::INSUFFICIENT_BUFFER)
    };
    or(answer(), 0)
}

/// The program's list of scripts, and how many it has.
fn list(at: GuestPtr<u16>, length: i32) -> R<(Units, usize)> {
    let mut list = u16::taken(upto(at, length), Page::Latin1)?;
    list.truncate(list.iter().position(|&u| u == 0).unwrap_or(list.len()));
    let count = scripts::count(list.iter().copied()).ok_or(Win32::INVALID_PARAMETER)?;
    Ok((list, count))
}

/// `BOOL VerifyScripts(DWORD dwFlags, LPCWSTR lpLocaleScripts, int
/// cchLocaleScripts, LPCWSTR lpTestScripts, int cchTestScripts)` (Learn): a
/// test list that is not in the locale's is FALSE with `ERROR_SUCCESS`. An
/// empty list is one; that a length of 0 is an empty list, and that a counted
/// one may include its terminator, is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn VerifyScripts(
    flags: u32,
    locale: GuestPtr<u16>,
    locale_length: i32,
    test: GuestPtr<u16>,
    test_length: i32,
) -> u32 {
    let verify = || {
        if flags & !VS_ALLOW_LATIN != 0 {
            return Err(INVALID_FLAGS);
        }
        given(locale)?;
        given(test)?;
        crate::touch!(locale, test);
        let (locale, count) = list(locale, locale_length)?;
        let (test, tests) = list(test, test_length)?;
        // Four letters and a semicolon each, which the last may lack.
        fn name(list: &[u16], i: usize) -> &[u16] {
            list.get(5 * i..5 * i + 4).unwrap_or(&[])
        }
        let latin = |name: &[u16]| flags & VS_ALLOW_LATIN != 0 && "Latn".encode_utf16().eq(name.iter().copied());
        let known = |tested: &[u16]| (0..count).any(|k| name(&locale, k) == tested) || latin(tested);
        // Learn's text wants a test list that is not empty, its table answers
        // TRUE for an empty one: the table.
        if (0..tests).all(|i| known(name(&test, i))) { Ok(()) } else { Err(Win32::SUCCESS) }
    };
    boolean(verify())
}

/// The version of the comparisons (`dwNLSVersion`; Learn: the major version
/// from bit 8, the minor one below). It is minwine's own number, not
/// Windows' 0x60502 (native run 52106714478): its tables are not a Windows
/// version's throughout (D185, D214).
const VERSION: u32 = 0x0000_0100;

/// What `GetNLSVersion*` answer for a locale. The effective locale is the
/// one whose sort it has (inferred: its own).
fn version(locale: Locale) -> NlsVersionInfoEx {
    NlsVersionInfoEx {
        size: size_of::<NlsVersionInfoEx>() as u32,
        nls_version: VERSION,
        // Learn: deprecated, the same as dwNLSVersion.
        defined_version: VERSION,
        effective_id: locale.lcid().0,
        custom_version: [0; 4],
    }
}

/// NLSVERSIONINFO's bytes, the first three members.
const OLD_SIZE: u32 = 12;

/// The caller's structure: its members, those the shorter one lacks as 0.
fn read(info: GuestPtr<NlsVersionInfoEx>) -> R<NlsVersionInfoEx> {
    match field!(given(info)?, NlsVersionInfoEx.size).read() {
        OLD_SIZE => Ok(NlsVersionInfoEx {
            size: OLD_SIZE,
            nls_version: field!(info, NlsVersionInfoEx.nls_version).read(),
            defined_version: field!(info, NlsVersionInfoEx.defined_version).read(),
            ..NlsVersionInfoEx::default()
        }),
        // The size may be another one by now.
        32 => Ok(NlsVersionInfoEx { size: 32, ..info.read() }),
        _ => Err(Win32::INSUFFICIENT_BUFFER),
    }
}

fn get_version(function: u32, locale: R<Locale>, info: GuestPtr<NlsVersionInfoEx>) -> R<()> {
    if function != COMPARE_STRING {
        return Err(INVALID_FLAGS);
    }
    let version = version(locale?);
    if read(info)?.size == OLD_SIZE {
        field!(info, NlsVersionInfoEx.nls_version).write(version.nls_version);
        field!(info, NlsVersionInfoEx.defined_version).write(version.defined_version);
    } else {
        info.write(version);
    }
    Ok(())
}

/// `BOOL GetNLSVersion(NLS_FUNCTION Function, LCID Locale, LPNLSVERSIONINFO
/// lpVersionInformation)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetNLSVersion(function: u32, lcid: Lcid, info: GuestPtr<NlsVersionInfoEx>) -> u32 {
    boolean(get_version(function, lcid.locale(), info))
}

/// `BOOL GetNLSVersionEx(NLS_FUNCTION function, LPCWSTR lpLocaleName,
/// LPNLSVERSIONINFOEX lpVersionInformation)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetNLSVersionEx(function: u32, name: GuestPtr<u16>, info: GuestPtr<NlsVersionInfoEx>) -> u32 {
    boolean(get_version(function, Locale::named(name), info))
}

/// Whether a version a program kept is this one: the shorter structure has
/// no locale or custom sort to compare.
fn current(locale: Locale, info: &NlsVersionInfoEx) -> bool {
    let v = version(locale);
    info.nls_version == v.nls_version
        && (info.size == OLD_SIZE || (info.effective_id, info.custom_version) == (v.effective_id, v.custom_version))
}

/// `DWORD IsValidNLSVersion(NLS_FUNCTION function, LPCWSTR lpLocaleName,
/// LPNLSVERSIONINFOEX lpVersionInformation)` (Learn): the versions Windows
/// keeps are many, minwine has the current one. The answer is the version's
/// number; 0 for another version leaves `ERROR_SUCCESS`. The version 0 is the current one,
/// whatever sort is named beside it (run B37).
#[unsafe(no_mangle)]
pub extern "system" fn IsValidNLSVersion(function: u32, name: GuestPtr<u16>, info: GuestPtr<NlsVersionInfoEx>) -> u32 {
    let valid = || {
        let locale = Locale::named(name)?;
        if function != COMPARE_STRING {
            return Err(Win32::INVALID_PARAMETER);
        }
        let kept = read(info)?;
        if kept.nls_version == 0 {
            return Ok(VERSION);
        }
        if current(locale, &kept) { Ok(kept.nls_version) } else { Err(Win32::SUCCESS) }
    };
    or(valid(), 0)
}

/// `BOOL IsNLSDefinedString(NLS_FUNCTION Function, DWORD dwFlags,
/// LPNLSVERSIONINFO lpVersionInformation, LPCWSTR lpString, INT cchStr)`
/// (Learn): FALSE for a string with an undefined character leaves the last
/// error as it was. No character is `ERROR_INVALID_PARAMETER`, and so
/// (inferred) is another version than the current one, which 0 means too (run B37).
#[unsafe(no_mangle)]
pub extern "system" fn IsNLSDefinedString(
    function: u32,
    flags: u32,
    info: GuestPtr<NlsVersionInfoEx>,
    text: GuestPtr<u16>,
    length: i32,
) -> u32 {
    let defined = || {
        given(text)?;
        if function != COMPARE_STRING || flags != 0 {
            return Err(INVALID_FLAGS);
        }
        let known = info.is_null() || matches!(read(info)?.nls_version, 0 | VERSION);
        if length < -1 || length == 0 || !known {
            return Err(Win32::INVALID_PARAMETER);
        }
        Ok(scripts::all_defined(upto(text, length).iter()).into())
    };
    or(defined(), 0)
}
