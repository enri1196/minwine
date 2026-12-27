//! Scripts and NLS versions (D1279, D1404), by their Learn pages and native
//! run 51923981536 (probe `text`). The data and the rules are `rtl::scripts`.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;
use nt_types::abi::NlsVersionInfoEx;
use rtl::scripts::{self, Found};

use crate::base::{TRUE, err, fail};
use crate::nls::{Which, emit_into, which_ex_name, which_lcid};

const GSS_ALLOW_INHERITED_COMMON: u32 = 1;
const VS_ALLOW_LATIN: u32 = 1;
/// SYSNLS_FUNCTION's one value.
const COMPARE_STRING: u32 = 1;

/// The units of a string of `n`, or up to its terminator for -1 (any
/// negative count, inferred).
fn units(at: u64, n: i32) -> impl Iterator<Item = u16> + Clone {
    let n = if n < 0 { ptr::wcslen(at) } else { n as usize };
    (0..n).map(move |i| GuestPtr::<u16>::new(at).add(i).read())
}

/// `int GetStringScripts(DWORD dwFlags, LPCWSTR lpString, int cchString,
/// LPWSTR lpScripts, int cchScripts)` (Learn). A length of 0 is an empty
/// string, whose answer is an empty one.
#[unsafe(no_mangle)]
pub extern "system" fn GetStringScripts(flags: u32, string: Ptr, n: i32, buf: Ptr, cch: i32) -> i32 {
    let (string, buf) = (nt_types::wide(string), nt_types::wide(buf));
    if flags & !GSS_ALLOW_INHERITED_COMMON != 0 {
        fail(err::INVALID_FLAGS);
        return 0;
    }
    if string == 0 || cch < 0 || (buf == 0 && cch > 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let found = Found::new(units(string, n));
    emit_into(buf, cch, |out| {
        for name in found.names(flags & GSS_ALLOW_INHERITED_COMMON != 0) {
            name.iter().for_each(|&c| out(u16::from(c)));
            out(u16::from(b';'));
        }
    })
}

/// `BOOL VerifyScripts(DWORD dwFlags, LPCWSTR lpLocaleScripts, int
/// cchLocaleScripts, LPCWSTR lpTestScripts, int cchTestScripts)` (Learn): a
/// test list that is not in the locale's is FALSE with `ERROR_SUCCESS`. An
/// empty list is one; that a length of 0 is an empty list, and that a counted
/// one may include its terminator, is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn VerifyScripts(flags: u32, locale: Ptr, locale_n: i32, test: Ptr, test_n: i32) -> u32 {
    let (locale, test) = (nt_types::wide(locale), nt_types::wide(test));
    if flags & !VS_ALLOW_LATIN != 0 {
        return fail(err::INVALID_FLAGS);
    }
    if locale == 0 || test == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let list = |at: u64, n: i32| units(at, n).take_while(|&c| c != 0);
    let (locale, test) = (list(locale, locale_n), list(test, test_n));
    let (Some(locale_count), Some(count)) = (scripts::count(locale.clone()), scripts::count(test.clone())) else {
        return fail(err::INVALID_PARAMETER);
    };
    let known = |i: usize| {
        let name = || test.clone().skip(5 * i).take(4);
        (0..locale_count).any(|k| locale.clone().skip(5 * k).take(4).eq(name()))
            || flags & VS_ALLOW_LATIN != 0 && name().eq("Latn".encode_utf16())
    };
    // Learn's text wants a test list that is not empty, its table answers
    // TRUE for an empty one: the table.
    if (0..count).all(known) { TRUE } else { fail(0) }
}

/// The version of the comparisons (`dwNLSVersion`; Learn: the major version
/// from bit 8, the minor one below). It is minwine's own number, not
/// Windows' 0x60502 (native run 52106714478): its tables are not a Windows
/// version's throughout (D185, D214).
const VERSION: u32 = 0x0000_0100;

/// What `GetNLSVersion*` answer for a locale. The effective locale is the
/// one whose sort it has (inferred: its own).
fn version(which: Which) -> NlsVersionInfoEx {
    NlsVersionInfoEx {
        size: size_of::<NlsVersionInfoEx>() as u32,
        nls_version: VERSION,
        // Learn: deprecated, the same as dwNLSVersion.
        defined_version: VERSION,
        effective_id: if which == Which::Invariant { 0x7f } else { 0x409 },
        custom_version: [0; 4],
    }
}

/// NLSVERSIONINFO's bytes, the first three members.
const OLD_SIZE: u32 = 12;

/// The caller's structure: its members, those the shorter one lacks as 0.
fn read(at: u64) -> Result<NlsVersionInfoEx, u32> {
    if at == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    let info = GuestPtr::<NlsVersionInfoEx>::new(at);
    match field!(info, NlsVersionInfoEx.size).read() {
        OLD_SIZE => Ok(NlsVersionInfoEx {
            size: OLD_SIZE,
            nls_version: field!(info, NlsVersionInfoEx.nls_version).read(),
            defined_version: field!(info, NlsVersionInfoEx.defined_version).read(),
            ..NlsVersionInfoEx::default()
        }),
        32 => Ok(info.read()),
        _ => Err(err::INSUFFICIENT_BUFFER),
    }
}

fn get_version(function: u32, which: Which, info: u64) -> u32 {
    if function != COMPARE_STRING {
        return fail(err::INVALID_FLAGS);
    }
    if which == Which::Other {
        return fail(err::INVALID_PARAMETER);
    }
    let size = match read(info) {
        Ok(i) => i.size,
        Err(e) => return fail(e),
    };
    let v = version(which);
    let info = GuestPtr::<NlsVersionInfoEx>::new(info);
    if size == OLD_SIZE {
        field!(info, NlsVersionInfoEx.nls_version).write(v.nls_version);
        field!(info, NlsVersionInfoEx.defined_version).write(v.defined_version);
    } else {
        info.write(v);
    }
    TRUE
}

/// `BOOL GetNLSVersion(NLS_FUNCTION Function, LCID Locale, LPNLSVERSIONINFO
/// lpVersionInformation)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetNLSVersion(function: u32, lcid: u32, info: Ptr) -> u32 {
    get_version(function, which_lcid(lcid), nt_types::wide(info))
}

/// `BOOL GetNLSVersionEx(NLS_FUNCTION function, LPCWSTR lpLocaleName,
/// LPNLSVERSIONINFOEX lpVersionInformation)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetNLSVersionEx(function: u32, name: Ptr, info: Ptr) -> u32 {
    get_version(function, which_ex_name(nt_types::wide(name)), nt_types::wide(info))
}

/// Whether a version a program kept is this one: the shorter structure has
/// no locale or custom sort to compare.
fn current(which: Which, info: &NlsVersionInfoEx) -> bool {
    let v = version(which);
    info.nls_version == v.nls_version
        && (info.size == OLD_SIZE || (info.effective_id, info.custom_version) == (v.effective_id, v.custom_version))
}

/// `DWORD IsValidNLSVersion(NLS_FUNCTION function, LPCWSTR lpLocaleName,
/// LPNLSVERSIONINFOEX lpVersionInformation)` (Learn): the versions Windows
/// keeps are many, minwine has the current one. The answer is the version's
/// number; 0 for another version leaves `ERROR_SUCCESS`.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidNLSVersion(function: u32, name: Ptr, info: Ptr) -> u32 {
    let which = which_ex_name(nt_types::wide(name));
    if function != COMPARE_STRING || which == Which::Other {
        return fail(err::INVALID_PARAMETER);
    }
    match read(nt_types::wide(info)) {
        Ok(i) if current(which, &i) => i.nls_version,
        Ok(_) => fail(0),
        Err(e) => fail(e),
    }
}

/// `BOOL IsNLSDefinedString(NLS_FUNCTION Function, DWORD dwFlags,
/// LPNLSVERSIONINFO lpVersionInformation, LPCWSTR lpString, INT cchStr)`
/// (Learn): FALSE for a string with an undefined character leaves the last
/// error as it was. No character is `ERROR_INVALID_PARAMETER`, and so
/// (inferred) is another version than the current one.
#[unsafe(no_mangle)]
pub extern "system" fn IsNLSDefinedString(function: u32, flags: u32, info: Ptr, string: Ptr, n: i32) -> u32 {
    let (info, string) = (nt_types::wide(info), nt_types::wide(string));
    if function != COMPARE_STRING || flags != 0 {
        return fail(err::INVALID_FLAGS);
    }
    if string == 0 || n < -1 || n == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    if info != 0 {
        match read(info) {
            Ok(i) if i.nls_version == VERSION => {}
            Ok(_) => return fail(err::INVALID_PARAMETER),
            Err(e) => return fail(e),
        }
    }
    scripts::all_defined(units(string, n)).into()
}
