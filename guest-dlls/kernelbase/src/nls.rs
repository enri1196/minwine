//! Texts and locales (NLS). minwine has two locales, English (United States) and the
//! invariant one (D107), so the functions take the names and numbers that mean one of
//! them; what Windows answers for each is in `docs/m11-evidence/typed/B34` and `B35`.
//!
//! One function serves the A and the W form of an export, and those that name the locale
//! by its number or by its name: [`Form`] and [`Locale`]. The program's texts are read
//! once, before anything is opened, and an answer is made as a whole before any of it is
//! written.

mod calendar;
mod compare;
mod format;
mod geo;
mod info;
mod map;
mod scripts;
mod user;

use core::ops::Deref;

use guest_common::field;
use nt_types::abi::Teb;

pub(crate) use compare::{CompareStringA, CompareStringW, Compared, compare};
pub use map::NormForm;
pub(crate) use map::is_space;

use crate::ansi::Page;
use crate::answer::*;
use crate::nt::Param;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, Pod};
use crate::text::{Bytes, Char, Units, copy_in, put, with_room};

/// `ERROR_INVALID_FLAGS`.
pub(crate) const INVALID_FLAGS: Win32 = Win32(1004);
/// `ERROR_NO_UNICODE_TRANSLATION`.
pub(crate) const NO_UNICODE_TRANSLATION: Win32 = Win32(1113);
/// `ERROR_CANNOT_COPY`: what Windows' `GetUserDefaultLocaleName` answers for a buffer too
/// small (native run 48553838401, D784), not Learn's `ERROR_INSUFFICIENT_BUFFER`.
const CANNOT_COPY: Win32 = Win32(266);

/// `LOCALE_NOUSEROVERRIDE`, `LOCALE_USE_CP_ACP`: they combine with the flags of the most
/// functions, and with an `LCTYPE` and a `CALTYPE`.
pub(crate) const NO_USER_OVERRIDE: u32 = 0x8000_0000;
pub(crate) const USE_CP_ACP: u32 = 0x4000_0000;
/// `LOCALE_ALLOW_NEUTRAL_NAMES`.
const ALLOW_NEUTRAL_NAMES: u32 = 0x0800_0000;

// ------------------------------------------------------------ locales

/// An `LCID`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Lcid(pub u32);

impl Lcid {
    pub const EN_US: Lcid = Lcid(0x409);
    pub const INVARIANT: Lcid = Lcid(0x7F);

    /// The locale it means: the defaults and "English" are English (United States).
    pub(crate) fn locale(self) -> R<Locale> {
        match self.0 {
            // LOCALE_NEUTRAL, _USER_DEFAULT, _SYSTEM_DEFAULT, _CUSTOM_DEFAULT; English.
            0 | 0x400 | 0x800 | 0xC00 | 0x9 | 0x409 => Ok(Locale::EnUs),
            0x7F => Ok(Locale::Invariant),
            _ => Err(Win32::INVALID_PARAMETER),
        }
    }

    /// The language, its country left out (`PRIMARYLANGID`).
    pub(crate) fn language(self) -> u32 {
        self.0 & 0x3FF
    }

    /// Whether it can be a locale, for what is the same in all of them. Run B35 has the
    /// numbers that Windows takes; here every country of a language it knows is one.
    pub(crate) fn plausible(self) -> bool {
        match self.language() {
            0 => matches!(self.0, 0 | 0x400 | 0x800 | 0xC00 | 0x1000),
            0x7F => self == Lcid::INVARIANT,
            0x01..=0x7A | 0x7C | 0x7E..=0x88 | 0x8C | 0x91 | 0x92 => self.0 >> 20 == 0,
            _ => false,
        }
    }
}

/// The locales minwine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Locale {
    EnUs,
    Invariant,
}

impl Locale {
    /// The one that `at` names: NULL is the user's.
    pub(crate) fn named(at: GuestPtr<u16>) -> R<Locale> {
        if at.is_null() { Ok(Locale::EnUs) } else { Name::read(at).ok_or(Win32::INVALID_PARAMETER)?.locale() }
    }

    fn lcid(self) -> Lcid {
        match self {
            Locale::EnUs => Lcid::EN_US,
            Locale::Invariant => Lcid::INVARIANT,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Locale::EnUs => "en-US",
            Locale::Invariant => "",
        }
    }
}

/// `LOCALE_NAME_MAX_LENGTH`, the NUL included.
const NAME_MAX: usize = 85;

/// A name that the program gave, read once.
pub(crate) struct Name(Short<NAME_MAX>);

impl Name {
    /// The one at `at`, which is not NULL; `None` if it is longer than names can be.
    pub(crate) fn read(at: GuestPtr<u16>) -> Option<Name> {
        Short::read(at).map(Name)
    }

    /// Whether it is `name`, in ASCII whatever case.
    pub(crate) fn is(&self, name: &str) -> bool {
        let lower = |u: u16| u8::try_from(u).map_or(u, |b| u16::from(b.to_ascii_lowercase()));
        self.0.iter().map(|&u| lower(u)).eq(name.bytes().map(|b| u16::from(b.to_ascii_lowercase())))
    }

    /// The neutral "en".
    fn is_neutral(&self) -> bool {
        self.is("en")
    }

    fn locale(&self) -> R<Locale> {
        // LOCALE_NAME_SYSTEM_DEFAULT; "en" and "en_US" as run 48995863837 has them.
        if ["en-US", "en", "en_US", "!x-sys-default-locale"].iter().any(|n| self.is(n)) {
            Ok(Locale::EnUs)
        } else if self.0.is_empty() {
            Ok(Locale::Invariant)
        } else {
            Err(Win32::INVALID_PARAMETER)
        }
    }

    /// The words between '-' and '_'.
    fn words(&self) -> impl Iterator<Item = &[u16]> {
        self.0.split(|&u| u == u16::from(b'-') || u == u16::from(b'_'))
    }

    /// Whether Windows takes it for a locale's name, known or not (run B35): words of
    /// letters and digits, the first no longer than a language's (that three is the most
    /// is inferred; eight are too many).
    fn well_formed(&self) -> bool {
        let word =
            |w: &[u16]| !w.is_empty() && w.iter().all(|&u| u8::try_from(u).is_ok_and(|b| b.is_ascii_alphanumeric()));
        self.0.is_empty()
            || self.0.len() > 1 && self.words().all(word) && self.words().next().is_some_and(|w| w.len() <= 3)
    }

    /// As [`Lcid::plausible`].
    pub(crate) fn plausible(&self) -> bool {
        self.well_formed() || self.locale().is_ok()
    }

    /// Whether the language is one of `languages`.
    pub(crate) fn speaks(&self, languages: &[&str]) -> bool {
        self.words().next().is_some_and(|w| languages.iter().any(|l| l.encode_utf16().eq(w.iter().map(|u| u | 0x20))))
    }
}

/// At most `MAX` units of a text, on the stack.
#[derive(Clone, Copy)]
pub(crate) struct Short<const MAX: usize> {
    units: [u16; MAX],
    len: usize,
}

impl<const MAX: usize> Short<MAX> {
    pub(crate) const EMPTY: Self = Short { units: [0; MAX], len: 0 };

    /// The program's text at `at`, which is not NULL; `None` if it and its NUL are more
    /// than `MAX`.
    pub(crate) fn read(at: GuestPtr<u16>) -> Option<Self> {
        let mut text = Self::EMPTY;
        loop {
            match at.add(text.len).read() {
                0 => return Some(text),
                _ if text.len + 1 >= MAX => return None,
                unit => text.push(unit),
            }
        }
    }

    /// The first `MAX` of `units`.
    pub(crate) fn of(units: impl IntoIterator<Item = u16>) -> Self {
        let mut text = Self::EMPTY;
        units.into_iter().take(MAX).for_each(|u| text.push(u));
        text
    }

    /// What `fill` puts there and says the length of.
    pub(crate) fn filled(fill: impl FnOnce(&mut [u16; MAX]) -> Option<usize>) -> Option<Self> {
        let mut text = Self::EMPTY;
        text.len = fill(&mut text.units)?.min(MAX);
        Some(text)
    }

    /// Add `unit`, if there is room.
    pub(crate) fn push(&mut self, unit: u16) {
        if let Some(to) = self.units.get_mut(self.len) {
            *to = unit;
            self.len += 1;
        }
    }
}

impl<const MAX: usize> Deref for Short<MAX> {
    type Target = [u16];

    fn deref(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// A picture as `crt::nls` reads it: 0 behind its end.
pub(crate) fn ended(units: &[u16]) -> impl Fn(usize) -> u16 {
    move |i| units.get(i).copied().unwrap_or(0)
}

// ------------------------------------------------------------ the two forms

/// The program's room for `count` characters at `to`. None asks for the size.
pub(crate) fn room<T: Pod>(to: GuestPtr<T>, count: i32) -> R<GuestSlice<T>> {
    let n = usize::try_from(count).map_err(|_| Win32::INVALID_PARAMETER)?;
    if n > 0 {
        given(to)?;
    }
    Ok(GuestSlice::new(to, n))
}

/// `count` characters at `from`; for a negative count those up to the NUL.
pub(crate) fn upto<T: Char>(from: GuestPtr<T>, count: i32) -> GuestSlice<T> {
    GuestSlice::new(from, usize::try_from(count).unwrap_or_else(|_| T::length(from)))
}

/// The same with the NUL.
pub(crate) fn upto_nul<T: Char>(from: GuestPtr<T>, count: i32) -> GuestSlice<T> {
    GuestSlice::new(from, usize::try_from(count).unwrap_or_else(|_| T::length(from) + 1))
}

/// A form of an export: its texts are in the page that the function's flags mean, or
/// UTF-16.
pub(crate) trait Form: Char {
    /// The page of the texts under `flags`: the locale's, 1252, or the process's with
    /// `LOCALE_USE_CP_ACP`. Nothing to the W form.
    fn page(flags: u32) -> Page {
        if flags & USE_CP_ACP != 0 { Page::process() } else { Page::Latin1 }
    }

    /// The program's text `from` as UTF-16, with room for a NUL.
    fn taken(from: GuestSlice<Self>, page: Page) -> R<Units>;

    /// `text` to `room`, its NUL being part of it: how many characters it has. If they do
    /// not fit, it is an error; the A form writes as many as do, the W form none (run
    /// B34). No room asks how many.
    fn answer(text: Units, page: Page, room: GuestSlice<Self>) -> R<i32>;
}

impl Form for u8 {
    fn taken(from: GuestSlice<u8>, page: Page) -> R<Units> {
        let bytes = copy_in(from, 0)?;
        // No character has more units than bytes, and an invalid one is one unit.
        let mut units = with_room(bytes.len() + 1)?;
        page.widen(&bytes, |u| units.push(u));
        Ok(units)
    }

    fn answer(text: Units, page: Page, room: GuestSlice<u8>) -> R<i32> {
        let n = page.count(&text);
        if room.is_empty() {
            return size(n);
        }
        let start = page.start_of(&text, room.len());
        let mut bytes: Bytes = with_room(page.count(start))?;
        page.encode(start.iter().copied(), |b| bytes.push(b));
        drop(text);
        ptr::keeping(bytes, |bytes| put(room.ptr(), bytes));
        if n > room.len() { Err(Win32::INSUFFICIENT_BUFFER) } else { size(n) }
    }
}

impl Form for u16 {
    fn taken(from: GuestSlice<u16>, _: Page) -> R<Units> {
        copy_in(from, 1)
    }

    fn answer(text: Units, _: Page, room: GuestSlice<u16>) -> R<i32> {
        let n = size(text.len())?;
        if room.is_empty() {
            return Ok(n);
        }
        if text.len() > room.len() {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        ptr::keeping(text, |text| put(room.ptr(), text));
        Ok(n)
    }
}

/// The start of `text` that fits in `room`, as the few W forms do that write it.
pub(crate) fn answer_start(text: Units, room: GuestSlice<u16>) -> R<i32> {
    if room.is_empty() || text.len() <= room.len() {
        return u16::answer(text, Page::Latin1, room);
    }
    ptr::keeping(text, |text| put(room.ptr(), &text[..room.len()]));
    Err(Win32::INSUFFICIENT_BUFFER)
}

/// A length as the functions answer it.
pub(crate) fn size(n: usize) -> R<i32> {
    i32::try_from(n).map_err(|_| Win32::NOT_ENOUGH_MEMORY)
}

/// The units that `emit` gives, which are the same each time, and `more` behind them.
pub(crate) fn composed(more: &[u16], emit: impl Fn(&mut dyn FnMut(u16))) -> R<Units> {
    let mut n = 0;
    emit(&mut |_| n += 1);
    let mut units = with_room(n + more.len())?;
    emit(&mut |u| units.push(u));
    units.extend_from_slice(more);
    Ok(units)
}

/// `units` and a NUL.
pub(crate) fn with_nul(units: &[u16]) -> R<Units> {
    composed(&[0], |put| units.iter().for_each(|&u| put(u)))
}

// ------------------------------------------------------------ which locale

/// `LCID GetUserDefaultLCID(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetUserDefaultLCID() -> Lcid {
    Lcid::EN_US
}

/// `LCID GetSystemDefaultLCID(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDefaultLCID() -> Lcid {
    Lcid::EN_US
}

/// `LANGID GetUserDefaultLangID(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetUserDefaultLangID() -> u16 {
    Lcid::EN_US.0 as u16
}

/// `LANGID GetSystemDefaultLangID(void)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDefaultLangID() -> u16 {
    Lcid::EN_US.0 as u16
}

/// `LCID ConvertDefaultLocale(LCID Locale)`: the default locales become the
/// user's, and a neutral language its default locale. Any other value comes
/// back as it is (Learn), `LOCALE_INVARIANT` and `LOCALE_CUSTOM_UI_DEFAULT`
/// too. A native run shows the languages 0x4, 0x9, 0x10, 0x14, 0x1A and
/// 0x7C04 (D1159); the others are inferred, and only those minwine knows
/// change.
#[unsafe(no_mangle)]
pub extern "system" fn ConvertDefaultLocale(lcid: Lcid) -> Lcid {
    // LOCALE_NEUTRAL, LOCALE_USER_DEFAULT, LOCALE_SYSTEM_DEFAULT,
    // LOCALE_CUSTOM_DEFAULT and _UNSPECIFIED; Chinese, simplified and
    // traditional, and Spanish; Norwegian, which `uilang` lacks. Then those
    // whose first country is not the default (D1262): Irish, Central Atlas
    // Tamazight, Nynorsk and Serbian in Latin letters.
    Lcid(match lcid.0 {
        0 | 0x400 | 0x800 | 0xC00 | 0x1000 => return Lcid::EN_US,
        0x4 => 0x804,
        0x7C04 => 0xC04,
        0xA => 0xC0A,
        0x14 => 0x414,
        0x3C => 0x83C,
        0x5F => 0x85F,
        0x7814 => 0x814,
        0x7C1A => 0x241A,
        language @ 1..=0x3FF if rtl::uilang::by_id(language as u16).is_some() => language | 0x400,
        other => other,
    })
}

/// `BOOL IsValidLocale(LCID Locale, DWORD dwFlags)`: the two locales that are here, not a
/// default or a neutral one. Flags are none, `LCID_INSTALLED` or `LCID_SUPPORTED`; any
/// other is FALSE too, and no answer sets the last error (run B34).
#[unsafe(no_mangle)]
pub extern "system" fn IsValidLocale(lcid: Lcid, flags: u32) -> u32 {
    u32::from(flags <= 2 && matches!(lcid, Lcid::EN_US | Lcid::INVARIANT))
}

/// `LCID GetThreadLocale(void)` (D862): the TEB's `CurrentLocale`, which
/// the host sets to the user's default LCID for each new thread
/// (`Teb::DEFAULT_LOCALE`; focus probe run r3 `thread-locale 0x409`).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadLocale() -> Lcid {
    Lcid(field!(ptr::this_teb(), Teb.current_locale).read())
}

/// `BOOL SetThreadLocale(LCID Locale)` (D862): a default is stored as the locale it stands
/// for, "English" and the two locales as they are (run B34). Any other is
/// `ERROR_INVALID_PARAMETER`: minwine has none (D107), Windows takes all it knows.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadLocale(lcid: Lcid) -> u32 {
    let stored = match lcid.0 {
        0 | 0x400 | 0x800 | 0xC00 | 0x1000 => Ok(Lcid::EN_US),
        _ => lcid.locale().map(|_| lcid),
    };
    boolean(stored.map(|lcid| field!(ptr::this_teb(), Teb.current_locale).write(lcid.0)))
}

// ------------------------------------------------------------ names

/// `int GetUserDefaultLocaleName(LPWSTR lpLocaleName, int cchLocaleName)` (D780): a room
/// too small gets the start of the name and is `ERROR_CANNOT_COPY` (D784, run B34). No
/// size can be asked for.
#[unsafe(no_mangle)]
pub extern "system" fn GetUserDefaultLocaleName(to: GuestPtr<u16>, count: i32) -> i32 {
    let answer = || {
        let n = usize::try_from(count).map_err(|_| Win32::INVALID_PARAMETER)?;
        name_to(Locale::EnUs.name(), GuestSlice::new(to, n), true).map_err(|_| CANNOT_COPY)
    };
    or(answer(), 0)
}

/// `int GetSystemDefaultLocaleName(LPWSTR lpLocaleName, int cchLocaleName)` (D780): in a
/// room too small nothing is written, and it is `ERROR_INSUFFICIENT_BUFFER` (D786).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDefaultLocaleName(to: GuestPtr<u16>, count: i32) -> i32 {
    let answer = || {
        let n = usize::try_from(count).map_err(|_| Win32::INVALID_PARAMETER)?;
        name_to(Locale::EnUs.name(), GuestSlice::new(to, n), false)
    };
    or(answer(), 0)
}

/// `name` and a NUL to `to`: their number. If they do not fit it is an error, with the
/// start of the name written if `start`.
fn name_to(name: &str, to: GuestSlice<u16>, start: bool) -> R<i32> {
    let mut text = Short::<NAME_MAX>::of(name.encode_utf16());
    text.push(0);
    if text.len() <= to.len() {
        put(to.ptr(), &text);
        return size(text.len());
    }
    if start && !to.is_empty() {
        put(to.ptr(), &text[..to.len() - 1]);
        to.set(to.len() - 1, 0);
    }
    Err(Win32::INSUFFICIENT_BUFFER)
}

/// `LCID LocaleNameToLCID(LPCWSTR lpName, DWORD dwFlags)` (D780): NULL is the user's
/// locale. "en" is English (United States), or with `LOCALE_ALLOW_NEUTRAL_NAMES` the
/// neutral 9. Any other name is `ERROR_INVALID_PARAMETER`, as minwine has no other locale
/// (D107; Windows knows every name it ships), and so is any other flag (run B34).
#[unsafe(no_mangle)]
pub extern "system" fn LocaleNameToLCID(name: GuestPtr<u16>, flags: u32) -> Lcid {
    let find = || {
        if name.is_null() {
            return Ok(Lcid::EN_US);
        }
        let name = Name::read(name).ok_or(Win32::INVALID_PARAMETER)?;
        let lcid = name.locale()?.lcid();
        match flags {
            ALLOW_NEUTRAL_NAMES if name.is_neutral() => Ok(Lcid(9)),
            0 | ALLOW_NEUTRAL_NAMES => Ok(lcid),
            _ => Err(Win32::INVALID_PARAMETER),
        }
    };
    or(find(), Lcid(0))
}

/// `int LCIDToLocaleName(LCID Locale, LPWSTR lpName, int cchName, DWORD dwFlags)` (D780):
/// the other way. A room too small gets the start of the name (run B34).
#[unsafe(no_mangle)]
pub extern "system" fn LCIDToLocaleName(lcid: Lcid, to: GuestPtr<u16>, count: i32, flags: u32) -> i32 {
    let answer = || {
        let room = room(to, count)?;
        if flags & !ALLOW_NEUTRAL_NAMES != 0 {
            return Err(Win32::INVALID_PARAMETER);
        }
        let name = if lcid == Lcid(9) && flags != 0 { "en" } else { lcid.locale()?.name() };
        if room.is_empty() { size(name.len() + 1) } else { name_to(name, room, true) }
    };
    or(answer(), 0)
}

/// `BOOL IsValidLocaleName(LPCWSTR lpLocaleName)` (D780): of a name that minwine has,
/// `LOCALE_NAME_SYSTEM_DEFAULT` being none (run B34). Windows says yes to every name that
/// can be one, known or not (run B35); here it would fail in every other function (D107).
/// No answer sets the last error.
#[unsafe(no_mangle)]
pub extern "system" fn IsValidLocaleName(name: GuestPtr<u16>) -> u32 {
    let name = if name.is_null() { None } else { Name::read(name) };
    u32::from(name.is_some_and(|n| n.locale().is_ok() && n.well_formed()))
}

/// `int ResolveLocaleName(LPCWSTR lpNameToResolve, LPWSTR lpLocaleName, int
/// cchLocaleName)` (D838): the closest locale minwine has. A name whose language is
/// English ("en", "en-XX", "en_US", any case) is "en-US" (run 48995863837 for those;
/// "en-GB" is "en-GB" there, a locale minwine lacks), as is NULL, the user's. Every other,
/// the invariant one and "x-IV" included, is "", Windows' answer for no match. What can be
/// no name for its characters is `ERROR_INVALID_PARAMETER` (run B35). Without a buffer it
/// is the size, whatever `cchLocaleName`; one too small gets the start of the name.
#[unsafe(no_mangle)]
pub extern "system" fn ResolveLocaleName(name: GuestPtr<u16>, to: GuestPtr<u16>, count: i32) -> i32 {
    let answer = || {
        let resolved = if name.is_null() {
            "en-US"
        } else {
            let name = Name::read(name).ok_or(Win32::INVALID_PARAMETER)?;
            let possible = |u: &u16| u8::try_from(*u).is_ok_and(|b| b.is_ascii_alphanumeric() || b"-_!".contains(&b));
            if !name.0.iter().all(possible) {
                return Err(Win32::INVALID_PARAMETER);
            }
            if name.speaks(&["en"]) || name.is("!x-sys-default-locale") { "en-US" } else { "" }
        };
        if to.is_null() || count == 0 {
            return size(resolved.len() + 1);
        }
        // A negative count is an error that writes the NUL (runs B34 and B37).
        let Ok(count) = usize::try_from(count) else {
            to.write(0);
            return Err(Win32::INSUFFICIENT_BUFFER);
        };
        name_to(resolved, GuestSlice::new(to, count), true)
    };
    or(answer(), 0)
}

// ------------------------------------------------------------ enumerations

/// `LOCALE_ENUMPROC`: it gets the text of an `LCID`, which it may write.
pub type LocaleProc<T> = extern "system" fn(GuestPtr<T>) -> i32;
/// `LOCALE_ENUMPROCEX`: a name, its flags, the caller's parameter.
pub type LocaleProcEx = extern "system" fn(GuestPtr<u16>, u32, Param) -> i32;

/// `LCID_INSTALLED`, `LCID_SUPPORTED`, `LCID_ALTERNATE_SORTS`.
fn enum_locales<T: Form + From<u8>>(callback: FnPtr<LocaleProc<T>>, flags: u32) -> R<()> {
    let callback = callback.get().ok_or(Win32::INVALID_PARAMETER)?;
    if flags & !7 != 0 || flags & 3 == 3 {
        return Err(INVALID_FLAGS);
    }
    // LCID_ALTERNATE_SORTS alone asks only for other sorts, of which there are none.
    if flags != 4 {
        let mut lcid = b"00000409\0".map(T::from);
        callback.call((GuestPtr::of(&mut lcid).cast(),));
    }
    Ok(())
}

/// `BOOL EnumSystemLocalesW(LOCALE_ENUMPROCW lpLocaleEnumProc, DWORD dwFlags)` (D177)
#[unsafe(no_mangle)]
pub extern "system" fn EnumSystemLocalesW(callback: FnPtr<LocaleProc<u16>>, flags: u32) -> u32 {
    boolean(enum_locales(callback, flags))
}

/// `BOOL EnumSystemLocalesA(LOCALE_ENUMPROCA lpLocaleEnumProc, DWORD dwFlags)` (D880)
#[unsafe(no_mangle)]
pub extern "system" fn EnumSystemLocalesA(callback: FnPtr<LocaleProc<u8>>, flags: u32) -> u32 {
    boolean(enum_locales(callback, flags))
}

const LOCALE_WINDOWS: u32 = 0x1;
const LOCALE_SUPPLEMENTAL: u32 = 0x2;
const LOCALE_ALTERNATE_SORTS: u32 = 0x4;
const LOCALE_NEUTRALDATA: u32 = 0x10;
const LOCALE_SPECIFICDATA: u32 = 0x20;

/// The locales minwine has, in Windows' order, with the flags run
/// 48995863837 passes for them: the invariant locale (0x21, though listed
/// among the neutral ones), "en" (0x11) and "en-US" (0x21).
const ENUM_LOCALES: [(&str, u32, bool); 3] = [("", 0x21, true), ("en", 0x11, true), ("en-US", 0x21, false)];

/// `BOOL EnumSystemLocalesEx(LOCALE_ENUMPROCEX lpLocaleEnumProcEx, DWORD
/// dwFlags, LPARAM lParam, LPVOID lpReserved)` (D838): run 48995863837's
/// filters over minwine's three locales. `LOCALE_WINDOWS` lists every
/// Windows locale whatever the data bits; otherwise `LOCALE_NEUTRALDATA`
/// and `LOCALE_SPECIFICDATA` select, and 0 (`LOCALE_ALL`) lists all.
/// There are no supplemental locales or alternate sorts here; Windows'
/// `LOCALE_REPLACEMENT` and unknown bits are `ERROR_INVALID_FLAGS`. The
/// callback's FALSE stops the enumeration, which still returns TRUE.
#[unsafe(no_mangle)]
pub extern "system" fn EnumSystemLocalesEx(
    callback: FnPtr<LocaleProcEx>,
    flags: u32,
    param: Param,
    reserved: GuestPtr<u8>,
) -> u32 {
    let list = || {
        let callback = callback.get().filter(|_| reserved.is_null()).ok_or(Win32::INVALID_PARAMETER)?;
        let known =
            LOCALE_WINDOWS | LOCALE_SUPPLEMENTAL | LOCALE_ALTERNATE_SORTS | LOCALE_NEUTRALDATA | LOCALE_SPECIFICDATA;
        if flags & !known != 0 {
            return Err(INVALID_FLAGS);
        }
        for (name, locale_flags, neutral) in ENUM_LOCALES {
            let data = if neutral { LOCALE_NEUTRALDATA } else { LOCALE_SPECIFICDATA };
            if flags != 0 && flags & (LOCALE_WINDOWS | data) == 0 {
                continue;
            }
            let mut text = [0u16; 8];
            text.iter_mut().zip(name.encode_utf16()).for_each(|(to, u)| *to = u);
            if callback.call((GuestPtr::of(&mut text).cast(), locale_flags, param)) == 0 {
                break;
            }
        }
        Ok(())
    };
    boolean(list())
}
