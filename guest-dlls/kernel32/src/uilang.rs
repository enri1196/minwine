//! kernel32's own UI-language entries (M9 Task 41, D667 item 1): 26100's
//! kernel32 exports these as code, not forwarders (native run r1 of
//! `m9_uilang_probe`, `exports-kernel32-*`). Each runs kernelbase's
//! function of the same name; the ANSI enumerations and
//! `NotifyUILanguageChange` are kernel32's alone.

use nt_types::{NtStatus, Ptr};

use crate::error::*;
use crate::handle::HModule;
use crate::imports;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};

// kernel32's entries that run kernelbase's function of the same name are
// `exports.def`'s `<name> = k32_<name>` lines, labels guest-build generates
// (D860; `lib.rs`).

/// `UILANGUAGE_ENUMPROC`, of either character.
pub type Languages<T, P> = extern "system" fn(GuestPtr<T>, P) -> u32;
/// `LANGGROUPLOCALE_ENUMPROC`, of either character.
pub type Locales<T, P> = extern "system" fn(u32, u32, GuestPtr<T>, P) -> u32;

/// The caller's ANSI callback and its `lParam`, on the A function's stack: its
/// address is the `lParam` of kernelbase's W enumeration, which hands it back to
/// the thunk unread.
#[derive(Clone, Copy, Debug)]
pub struct Caller<F> {
    callback: FnPtr<F>,
    param: Ptr, // raw-address: the program's own value, which its callback gets back
}

/// Where the thunks below get theirs.
pub type OfLanguages = GuestPtr<Caller<Languages<u8, Ptr>>>;
pub type OfLocales = GuestPtr<Caller<Locales<u8, Ptr>>>;

/// The ASCII text at `w` (a language name, LANGID or LCID: never
/// anything else) as bytes with a NUL.
fn narrow(w: GuestPtr<u16>) -> [u8; 32] {
    let mut out = [0u8; 32];
    let text = GuestSlice::new(w, 31).iter().take_while(|&unit| unit != 0);
    out.iter_mut().zip(text).for_each(|(to, unit)| *to = unit as u8);
    out
}

/// `UILANGUAGE_ENUMPROCW` for `EnumUILanguagesA`: the caller's procedure
/// with the name in ANSI.
extern "system" fn language(name: GuestPtr<u16>, caller: OfLanguages) -> u32 {
    let (caller, mut name) = (caller.read(), narrow(name));
    let callback = caller.callback.get();
    callback.map_or(0, |callback| callback.call((ptr::start_of_mut(&mut name), caller.param)))
}

/// `LANGGROUPLOCALE_ENUMPROCW` for `EnumLanguageGroupLocalesA`.
extern "system" fn group_locale(group: u32, lcid: u32, name: GuestPtr<u16>, caller: OfLocales) -> u32 {
    let (caller, mut name) = (caller.read(), narrow(name));
    let callback = caller.callback.get();
    callback.map_or(0, |callback| callback.call((group, lcid, ptr::start_of_mut(&mut name), caller.param)))
}

/// `BOOL EnumUILanguagesA(UILANGUAGE_ENUMPROCA, DWORD, LONG_PTR)`:
/// kernelbase's W enumeration, each name passed on in ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn EnumUILanguagesA(
    callback: FnPtr<Languages<u8, Ptr>>,
    flags: u32,
    param: Ptr, // raw-address: the program's own value, which its callback gets back
) -> u32 {
    if callback.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let mut caller = Caller { callback, param };
    imports::EnumUILanguagesW(FnPtr::of(language as Languages<u16, OfLanguages>), flags, GuestPtr::of(&mut caller))
}

/// `BOOL EnumLanguageGroupLocalesA(LANGGROUPLOCALE_ENUMPROCA, LGRPID, DWORD, LONG_PTR)`
#[unsafe(no_mangle)]
pub extern "system" fn EnumLanguageGroupLocalesA(
    callback: FnPtr<Locales<u8, Ptr>>,
    group: u32,
    flags: u32,
    param: Ptr, // raw-address: the program's own value, which its callback gets back
) -> u32 {
    if callback.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let mut caller = Caller { callback, param };
    imports::EnumLanguageGroupLocalesW(
        FnPtr::of(group_locale as Locales<u16, OfLocales>),
        group,
        flags,
        GuestPtr::of(&mut caller),
    )
}

/// `BOOL NotifyUILanguageChange(DWORD dwFlags, PCWSTR pcwstrNewLanguage,
/// PCWSTR pcwstrPreviousLanguage, DWORD dwReserved, PDWORD pdwStatusRtrn)`:
/// ERROR_INVALID_PARAMETER with the status `STATUS_INVALID_PARAMETER`, for
/// every argument r1 tried (D667 item 3).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyUILanguageChange(
    _flags: u32,
    _new: GuestPtr<u16>,
    _previous: GuestPtr<u16>,
    _reserved: u32,
    status: GuestPtr<NtStatus>,
) -> u32 {
    if !status.is_null() {
        status.write(NtStatus::INVALID_PARAMETER);
    }
    boolean(Err(Win32::INVALID_PARAMETER))
}

// ------------------------------------------------------------ string loaders

guest_common::handle_types! {
    /// An `HRSRC`: where a resource's entry is.
    Resource;
}

/// The string `id` of `module` in language `lang`, as it stands in its block of
/// 16: each is a length and as many units.
fn string(module: HModule, id: u16, lang: u16) -> Option<GuestSlice<u16>> {
    /// `RT_STRING`, and the number of a block, stand for their names' addresses.
    const RT_STRING: GuestPtr<u16> = GuestPtr::new(6);
    let block = GuestPtr::new(u64::from((id >> 4) + 1));
    let entry = imports::FindResourceExW(module, RT_STRING, block, lang);
    if entry.is_null() {
        return None;
    }
    let units = imports::SizeofResource(module, entry) as usize / 2;
    let block = imports::LoadResource(module, entry);
    if block.is_null() {
        return None;
    }
    let mut at = 0;
    for _ in 0..id & 15 {
        at += 1 + if at < units { usize::from(block.add(at).read()) } else { return None };
    }
    let n = if at < units { usize::from(block.add(at).read()) } else { return None };
    (at + 1 + n <= units).then(|| GuestSlice::new(block.add(at + 1), n))
}

/// `LoadStringW` over kernelbase's resource functions, in language
/// `lang` (r2 `fallback-*-lsbw`, `-lsbexw`, `fallback-lsbexw-lang410`): a
/// NULL buffer is 87, a missing block 0 with FindResource's error, an
/// empty string 0 with the last error untouched, a zero size the string's
/// read-only address and its length.
fn load_string(module: HModule, id: u32, buffer: GuestPtr<u16>, max: i32, lang: u16) -> i32 {
    if buffer.is_null() {
        return or(Err(Win32::INVALID_PARAMETER), 0);
    }
    // Windows takes the low 16 bits of an id, and empties the buffer when there
    // is no such string (native run 52184860305).
    let Some(text) = string(module, id as u16, lang) else {
        if max > 0 {
            buffer.write(0);
        }
        return 0;
    };
    match usize::try_from(max) {
        Err(_) => 0,
        Ok(0) => {
            buffer.cast().write(text.ptr());
            text.len() as i32
        }
        Ok(max) => {
            let n = text.len().min(max - 1);
            (0..n).for_each(|i| buffer.add(i).write(text.ptr().add(i).read()));
            buffer.add(n).write(0);
            n as i32
        }
    }
}

/// `int LoadStringBaseW(HINSTANCE, UINT, LPWSTR, int)`: kernel32's own
/// (D667 item 1; no public declaration, r2 calls it with `LoadStringW`'s
/// arguments and it answers as `LoadStringW` does).
#[unsafe(no_mangle)]
pub extern "system" fn LoadStringBaseW(module: HModule, id: u32, buffer: GuestPtr<u16>, max: i32) -> i32 {
    load_string(module, id, buffer, max, 0)
}

/// `int LoadStringBaseExW(HINSTANCE, UINT, LPWSTR, int, LANGID)`:
/// kernel32's own; the fifth argument is the language
/// (`fallback-lsbexw-lang410`: 0x0410 finds it-IT's strings or fails with
/// 1815, as `FindResourceExW` of 0x0410 does).
#[unsafe(no_mangle)]
pub extern "system" fn LoadStringBaseExW(module: HModule, id: u32, buffer: GuestPtr<u16>, max: i32, lang: u32) -> i32 {
    load_string(module, id, buffer, max, lang as u16)
}
