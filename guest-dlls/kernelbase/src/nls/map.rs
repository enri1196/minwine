//! Texts made of others: their case (`LCMapString`), what their characters are
//! (`GetStringType`), `FoldString`, the normalization forms and the internationalized
//! domain names. `ntdll` has the normalization and the names, `crt` and `rtl` the tables.

use nt_types::NtStatus;
use nt_types::abi::NlsVersionInfoEx;
use rtl::normalize::{Form as Normal, encode, ligature};

use super::{
    Form, INVALID_FLAGS, Lcid, NO_UNICODE_TRANSLATION, Name, USE_CP_ACP, answer_start, composed, room, size, upto_nul,
};
use crate::ansi::Page;
use crate::answer::*;
use crate::nt::{Param, imports as ntdll};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::text::{Units, zeroed};

// ------------------------------------------------------------ LCMapString

const LCMAP_LOWERCASE: u32 = 0x100;
const LCMAP_UPPERCASE: u32 = 0x200;
const LCMAP_LINGUISTIC_CASING: u32 = 0x0100_0000;
const LCMAP_SORTKEY: u32 = 0x400;
/// The other mappings of characters: the two kana, the two widths, the two Chinese scripts.
const LCMAP_CHARACTERS: u32 = 0x0010_0000 | 0x0020_0000 | 0x0040_0000 | 0x0080_0000 | 0x0200_0000 | 0x0400_0000;
/// `NORM_IGNORENONSPACE` and `NORM_IGNORESYMBOLS`, which go without a sort key too, but not
/// beside a mapping of characters.
const LCMAP_LEFT_OUT: u32 = 0x2 | 0x4;
/// The rest of `NORM_*`, `LINGUISTIC_*` and `SORT_*`, which are for sort keys only.
const LCMAP_KEYS: u32 = 0x1 | 0x8 | 0x10 | 0x20 | 0x1000 | 0x0001_0000 | 0x0002_0000 | 0x0800_0000;
/// `LCMAP_BYTEREV`, `LCMAP_SORTHANDLE` and `LCMAP_HASH`.
const LCMAP_OTHERS: u32 = 0x800 | 0x0004_0000 | 0x2000_0000;

/// Where `LCMAP_LINGUISTIC_CASING` differs from the file system's rules (run B34): the
/// upper and the lower case.
const LINGUISTIC_UPPER: [(u16, u16); 18] = [
    (0x00B5, 0x039C),
    (0x0131, 0x0049),
    (0x017F, 0x0053),
    (0x01C5, 0x01C4),
    (0x01C8, 0x01C7),
    (0x01CB, 0x01CA),
    (0x01F2, 0x01F1),
    (0x0345, 0x0399),
    (0x03C2, 0x03A3),
    (0x03D0, 0x0392),
    (0x03D1, 0x0398),
    (0x03D5, 0x03A6),
    (0x03D6, 0x03A0),
    (0x03F0, 0x039A),
    (0x03F1, 0x03A1),
    (0x03F5, 0x0395),
    (0x1E9B, 0x1E60),
    (0x1FBE, 0x0399),
];
const LINGUISTIC_LOWER: [(u16, u16); 13] = [
    (0x0130, 0x0069),
    (0x01C5, 0x01C6),
    (0x01C8, 0x01C9),
    (0x01CB, 0x01CC),
    (0x01F2, 0x01F3),
    (0x03D2, 0x03C5),
    (0x03D3, 0x03CD),
    (0x03D4, 0x03CB),
    (0x03F4, 0x03B8),
    (0x1E9E, 0x00DF),
    (0x2126, 0x03C9),
    (0x212A, 0x006B),
    (0x212B, 0x00E5),
];

/// A mapping to one of the two cases, unit by unit.
#[derive(Clone, Copy)]
struct Casing {
    upper: bool,
    linguistic: bool,
}

impl Casing {
    /// The one that `flags` ask for (D178). What is documented but not here is
    /// `ERROR_CALL_NOT_IMPLEMENTED`: the title case (both cases at once), sort keys,
    /// widths, kana, Chinese and what `NORM_*` leaves out, and the linguistic case of a
    /// language with rules of its own. What Windows refuses together is an error here too
    /// (runs B34 and B37).
    fn of(flags: u32, own_rules: impl FnOnce() -> bool) -> R<Casing> {
        let asked = flags & !LCMAP_LINGUISTIC_CASING;
        let characters = LCMAP_LOWERCASE | LCMAP_UPPERCASE | LCMAP_CHARACTERS;
        let has = |f: u32| flags & f != 0;
        let refused = if has(LCMAP_SORTKEY) {
            characters | LCMAP_LINGUISTIC_CASING
        } else if has(LCMAP_LEFT_OUT) {
            characters | LCMAP_KEYS
        } else {
            LCMAP_KEYS
        };
        let known = characters | LCMAP_SORTKEY | LCMAP_LEFT_OUT | LCMAP_KEYS | LCMAP_OTHERS;
        if asked == 0 || asked & !known != 0 || has(refused) {
            return Err(INVALID_FLAGS);
        }
        let casing = Casing { upper: asked == LCMAP_UPPERCASE, linguistic: asked != flags };
        if !matches!(asked, LCMAP_LOWERCASE | LCMAP_UPPERCASE) || (casing.linguistic && own_rules()) {
            return Err(Win32::CALL_NOT_IMPLEMENTED);
        }
        Ok(casing)
    }

    /// The case of `unit`, which stands behind `before`. Of the pairs only the Deseret
    /// letters have one (run C35).
    fn map(self, before: u16, unit: u16) -> u16 {
        let extra: &[(u16, u16)] = if self.upper { &LINGUISTIC_UPPER } else { &LINGUISTIC_LOWER };
        match (unit, self.upper) {
            (0xDC28..=0xDC4F, true) if before == 0xD801 => unit - 0x28,
            (0xDC00..=0xDC27, false) if before == 0xD801 => unit + 0x28,
            _ if self.linguistic
                && let Some((_, to)) = extra.iter().find(|(from, _)| *from == unit) =>
            {
                *to
            }
            (_, true) => rtl::case::upcase(unit),
            // The table has letters newer than Windows' and letters whose capital is
            // another: those Windows leaves (run B34, every unit).
            (_, false) => {
                Some(rtl::case::downcase(unit)).filter(|&lower| rtl::case::upcase(lower) == unit).unwrap_or(unit)
            }
        }
    }

    /// `units` mapped, in order.
    fn each(self, units: impl Iterator<Item = u16>) -> impl Iterator<Item = u16> {
        let mut before = 0;
        units.map(move |unit| self.map(core::mem::replace(&mut before, unit), unit))
    }

    /// The body of the W forms, with the casing that `of` makes of the flags after the rest
    /// was looked at (run B37). The program's units are read and written one at a time, so
    /// that a text can be mapped where it is (Learn).
    fn text(
        of: impl FnOnce() -> R<Casing>,
        (from, n): (GuestPtr<u16>, i32),
        (to, count): (GuestPtr<u16>, i32),
    ) -> R<i32> {
        if n == 0 {
            return Err(Win32::INVALID_PARAMETER);
        }
        let room = room(to, count)?;
        let from = given(from)?;
        let casing = of()?;
        let from = upto_nul(from, n);
        let answer = size(from.len())?;
        if room.is_empty() {
            return Ok(answer);
        }
        if room.len() < from.len() {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        casing.each(from.iter()).enumerate().for_each(|(i, u)| room.ptr().add(i).write(u));
        Ok(answer)
    }
}

/// Whether the linguistic case has rules that minwine lacks: Turkish and Azeri.
fn dotted_i(lcid: Lcid) -> bool {
    matches!(lcid.language(), 0x1F | 0x2C)
}

/// `int LCMapStringW(LCID Locale, DWORD dwMapFlags, LPCWSTR lpSrcStr, int
/// cchSrc, LPWSTR lpDestStr, int cchDest)`: case mapping only (D178), which is the same in
/// all locales, known to minwine or not (run B34).
#[unsafe(no_mangle)]
pub extern "system" fn LCMapStringW(
    lcid: Lcid,
    flags: u32,
    from: GuestPtr<u16>,
    n: i32,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    let map = || {
        if !lcid.plausible() {
            return Err(Win32::INVALID_PARAMETER);
        }
        Casing::text(|| Casing::of(flags, || dotted_i(lcid)), (from, n), (to, count))
    };
    or(map(), 0)
}

/// `int LCMapStringA(LCID Locale, DWORD dwMapFlags, LPCSTR lpSrcStr, int
/// cchSrc, LPSTR lpDestStr, int cchDest)` (D880): in a room too small it writes what fits.
#[unsafe(no_mangle)]
pub extern "system" fn LCMapStringA(
    lcid: Lcid,
    flags: u32,
    from: GuestPtr<u8>,
    n: i32,
    to: GuestPtr<u8>,
    count: i32,
) -> i32 {
    let map = || {
        if n == 0 || from.is_null() || !lcid.plausible() {
            return Err(Win32::INVALID_PARAMETER);
        }
        let room = room(to, count)?;
        // The A form has no title case (run B37).
        if flags & (LCMAP_LOWERCASE | LCMAP_UPPERCASE) == LCMAP_LOWERCASE | LCMAP_UPPERCASE {
            return Err(INVALID_FLAGS);
        }
        let casing = Casing::of(flags & !USE_CP_ACP, || dotted_i(lcid))?;
        let page = u8::page(flags);
        let mut text = u8::taken(upto_nul(from, n), page)?;
        let mut before = 0;
        text.iter_mut().for_each(|u| *u = casing.map(core::mem::replace(&mut before, *u), *u));
        u8::answer(text, page, room)
    };
    or(map(), 0)
}

/// `int LCMapStringEx(LPCWSTR lpLocaleName, DWORD dwMapFlags, LPCWSTR
/// lpSrcStr, int cchSrc, LPWSTR lpDestStr, int cchDest, LPNLSVERSIONINFO
/// lpVersionInformation, LPVOID lpReserved, LPARAM sortHandle)`: Windows reads the version
/// and does not look at `lpReserved`; a sort handle is an error (run B34).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn LCMapStringEx(
    name: GuestPtr<u16>,
    flags: u32,
    from: GuestPtr<u16>,
    n: i32,
    to: GuestPtr<u16>,
    count: i32,
    version: GuestPtr<NlsVersionInfoEx>,
    _reserved: GuestPtr<u8>,
    sort: Param,
) -> i32 {
    let map = || {
        let name = if name.is_null() { None } else { Some(Name::read(name).ok_or(Win32::INVALID_PARAMETER)?) };
        if name.as_ref().is_some_and(|name| !name.plausible()) || sort != Param::NONE {
            return Err(Win32::INVALID_PARAMETER);
        }
        if !version.is_null() {
            version.cast::<u32>().read_once();
        }
        let turkic = || name.is_some_and(|name| name.speaks(&["tr", "az"]));
        Casing::text(|| Casing::of(flags, turkic), (from, n), (to, count))
    };
    or(map(), 0)
}

// ------------------------------------------------------------ GetStringType

/// The values of `CT_CTYPE1`, `CT_CTYPE2` and `CT_CTYPE3`.
#[derive(Clone, Copy)]
enum Kind {
    Class,
    Direction,
    Text,
}

impl Kind {
    fn of(number: u32) -> R<Kind> {
        match number {
            1 => Ok(Kind::Class),
            2 => Ok(Kind::Direction),
            4 => Ok(Kind::Text),
            _ => Err(INVALID_FLAGS),
        }
    }

    /// What `unit` is; `None` for what the tables do not have.
    fn mask(self, unit: u16) -> Option<u16> {
        match self {
            Kind::Class => crt::classification::ctype1(unit),
            Kind::Direction => Some(crt::classification::ctype2(unit)),
            Kind::Text => Some(crt::classification::ctype3(unit)),
        }
    }
}

/// Whether `unit` is white space (`C1_SPACE`).
pub(crate) fn is_space(unit: u16) -> bool {
    const C1_SPACE: u16 = 8;
    Kind::Class.mask(unit).is_some_and(|mask| mask & C1_SPACE != 0)
}

/// The body of `GetStringType*`: a `WORD` at `to` for each character of `from`, whose units
/// `unit` makes. Nothing is written if one of them is in no table.
fn string_type<T: Form>(kind: u32, from: GuestPtr<T>, n: i32, to: GuestPtr<u16>, unit: impl Fn(T) -> u16) -> R<()> {
    if from.is_null() || to.is_null() || from.addr() == to.addr() || n == 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let kind = Kind::of(kind)?;
    let from = upto_nul(from, n);
    let masks = || from.iter().map(|c| kind.mask(unit(c)));
    if masks().any(|mask| mask.is_none()) {
        return Err(Win32::CALL_NOT_IMPLEMENTED);
    }
    masks().enumerate().for_each(|(i, mask)| to.add(i).write(mask.unwrap_or(0)));
    Ok(())
}

/// `BOOL GetStringTypeW(DWORD dwInfoType, LPCWCH lpSrcStr, int cchSrc, LPWORD lpCharType)`
#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeW(kind: u32, from: GuestPtr<u16>, n: i32, to: GuestPtr<u16>) -> u32 {
    boolean(string_type(kind, from, n, to, |u| u))
}

/// `BOOL GetStringTypeA(LCID Locale, DWORD dwInfoType, LPCSTR lpSrcStr, int cchSrc, LPWORD
/// lpCharType)`: the bytes are in page 1252, also in a process whose page is UTF-8 (run
/// B35).
#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeA(lcid: Lcid, kind: u32, from: GuestPtr<u8>, n: i32, to: GuestPtr<u16>) -> u32 {
    let known = if lcid.plausible() { Ok(()) } else { Err(Win32::INVALID_PARAMETER) };
    boolean(known.and_then(|()| string_type(kind, from, n, to, rtl::cp1252::to_unicode)))
}

/// `BOOL GetStringTypeExW(LCID Locale, DWORD dwInfoType, LPCWCH lpSrcStr, int cchSrc, LPWORD
/// lpCharType)`
#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeExW(lcid: Lcid, kind: u32, from: GuestPtr<u16>, n: i32, to: GuestPtr<u16>) -> u32 {
    let known = if lcid.plausible() { Ok(()) } else { Err(Win32::INVALID_PARAMETER) };
    boolean(known.and_then(|()| string_type(kind, from, n, to, |u| u)))
}

// ------------------------------------------------------------ FoldString

const MAP_FOLDCZONE: u32 = 0x10;
const MAP_PRECOMPOSED: u32 = 0x20;
const MAP_COMPOSITE: u32 = 0x40;
const MAP_FOLDDIGITS: u32 = 0x80;
const MAP_EXPAND_LIGATURES: u32 = 0x2000;

/// What `FoldString` does to a text: the normalization form that the flags ask for, if any
/// (Learn), then the digits and ligatures of what that gives (inferred order; the
/// compatibility forms leave few of either).
struct Fold {
    form: Option<Normal>,
    digits: bool,
    ligatures: bool,
}

impl Fold {
    fn of(flags: u32) -> R<Fold> {
        let all = MAP_FOLDCZONE | MAP_PRECOMPOSED | MAP_COMPOSITE | MAP_FOLDDIGITS | MAP_EXPAND_LIGATURES;
        let has = |f: u32| flags & f != 0;
        if flags & all == 0
            || flags & !all != 0
            || (has(MAP_COMPOSITE) && has(MAP_PRECOMPOSED | MAP_EXPAND_LIGATURES))
            || (has(MAP_PRECOMPOSED) && has(MAP_EXPAND_LIGATURES))
        {
            return Err(INVALID_FLAGS);
        }
        let form = match (has(MAP_FOLDCZONE), has(MAP_COMPOSITE), has(MAP_PRECOMPOSED)) {
            (true, true, _) => Some(Normal::Kd),
            (true, false, _) => Some(Normal::Kc),
            (false, true, _) => Some(Normal::D),
            (false, false, true) => Some(Normal::C),
            _ => None,
        };
        Ok(Fold { form, digits: has(MAP_FOLDDIGITS), ligatures: has(MAP_EXPAND_LIGATURES) })
    }

    fn text(&self, text: Units) -> R<Units> {
        let text = match self.form {
            None => text,
            Some(form) => normalized(NormForm(form as u32), &text)?,
        };
        if !self.digits && !self.ligatures {
            return Ok(text);
        }
        composed(&[], |mut put| {
            for &u in &text {
                if let Some(d) = digit(u).filter(|_| self.digits) {
                    put(u16::from(b'0') + d as u16);
                } else if let Some(parts) = ligature(u).filter(|_| self.ligatures) {
                    parts.iter().for_each(|&c| encode(c, &mut put));
                } else {
                    put(u);
                }
            }
        })
    }
}

/// The digit `MAP_FOLDDIGITS` makes of `u`: a decimal digit's value, and that
/// of the digits in brackets or with a full stop, of which a native run shows
/// U+2488 (D1159; the others inferred).
fn digit(u: u16) -> Option<u32> {
    match u {
        0x2474..=0x247C => Some(u32::from(u) - 0x2473),
        0x2488..=0x2490 => Some(u32::from(u) - 0x2487),
        _ => crt::collation::digit(u32::from(u)),
    }
}

/// What the program wants folded, and where to.
fn fold<T: Form>(
    flags: u32,
    page: Page,
    (from, n): (GuestPtr<T>, i32),
    (to, count): (GuestPtr<T>, i32),
) -> R<(Units, GuestSlice<T>)> {
    if n == 0 || from.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let room = room(to, count)?;
    if !room.is_empty() && to == from {
        return Err(Win32::INVALID_PARAMETER);
    }
    let fold = Fold::of(flags)?;
    Ok((fold.text(T::taken(upto_nul(from, n), page)?)?, room))
}

/// `int FoldStringW(DWORD dwMapFlags, LPCWCH lpSrcStr, int cchSrc, LPWSTR
/// lpDestStr, int cchDest)`: Learn defines the accent and compatibility flags
/// as normalization forms. [`digit`] and `rtl::normalize`'s `ligature` have
/// what is a digit and a ligature. With `MAP_FOLDDIGITS` Learn lets the size
/// be more than needed; here it is exact. In a room too small `MAP_COMPOSITE` writes the
/// start (run B34).
#[unsafe(no_mangle)]
pub extern "system" fn FoldStringW(flags: u32, from: GuestPtr<u16>, n: i32, to: GuestPtr<u16>, count: i32) -> i32 {
    let answer = |(text, room)| {
        if flags & MAP_COMPOSITE != 0 { answer_start(text, room) } else { u16::answer(text, Page::Latin1, room) }
    };
    or(fold(flags, Page::Latin1, (from, n), (to, count)).and_then(answer), 0)
}

/// `int FoldStringA(DWORD dwMapFlags, LPCCH lpSrcStr, int cchSrc, LPSTR
/// lpDestStr, int cchDest)`: `FoldStringW` through the process's code page. What
/// the code page has no character for, such as the accents of
/// `MAP_COMPOSITE`, becomes its default character.
#[unsafe(no_mangle)]
pub extern "system" fn FoldStringA(flags: u32, from: GuestPtr<u8>, n: i32, to: GuestPtr<u8>, count: i32) -> i32 {
    let page = Page::process();
    or(fold(flags, page, (from, n), (to, count)).and_then(|(text, room)| u8::answer(text, page, room)), 0)
}

// ------------------------------------------------------------ normalization

/// A `NORM_FORM`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct NormForm(pub u32);

/// `text`, which is not empty, in `form`.
fn normalized(form: NormForm, text: &[u16]) -> R<Units> {
    let from = crate::ptr::start_of(text);
    let n = size(text.len())?;
    // Windows' estimate, which can be too small.
    let mut room = 0;
    check(ntdll::RtlNormalizeString(form, from, n, GuestPtr::null(), GuestPtr::of(&mut room)))?;
    loop {
        let mut to: Units = zeroed(room.max(1) as usize)?;
        let mut len = room.max(1);
        let status = ntdll::RtlNormalizeString(form, from, n, GuestPtr::of(&mut to[0]), GuestPtr::of(&mut len));
        if status == NtStatus::BUFFER_TOO_SMALL && len > room {
            room = len;
            continue;
        }
        check(status)?;
        to.truncate(len as usize);
        return Ok(to);
    }
}

/// `int NormalizeString(NORM_FORM NormForm, LPCWSTR lpSrcString, int
/// cwSrcLength, LPWSTR lpDstString, int cwDstLength)`. Learn: 0 or less is a
/// failure, minus the length to try next for `ERROR_INSUFFICIENT_BUFFER` and
/// minus the index of what is wrong for `ERROR_NO_UNICODE_TRANSLATION`.
/// With no room, or NULL for it (run B37), the length is Windows' estimate (D1159).
#[unsafe(no_mangle)]
pub extern "system" fn NormalizeString(
    form: NormForm,
    from: GuestPtr<u16>,
    n: i32,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    let mut len = if to.is_null() { count.min(0) } else { count };
    match check(ntdll::RtlNormalizeString(form, from, n, to, GuestPtr::of(&mut len))) {
        Ok(()) => or(Err(Win32::SUCCESS), len),
        Err(e @ (Win32::INSUFFICIENT_BUFFER | NO_UNICODE_TRANSLATION)) => or(Err(e), -len),
        Err(e) => or(Err(e), 0),
    }
}

/// `BOOL IsNormalizedString(NORM_FORM NormForm, LPCWSTR lpString, int
/// cwLength)`: FALSE without an error is `ERROR_SUCCESS` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn IsNormalizedString(form: NormForm, text: GuestPtr<u16>, n: i32) -> u32 {
    let mut yes = 0u8;
    boolean(check(ntdll::RtlIsNormalizedString(form, text, n, GuestPtr::of(&mut yes))).and_then(|()| {
        set_last(Win32::SUCCESS);
        if yes != 0 { Ok(()) } else { Err(Win32::SUCCESS) }
    }))
}

// ------------------------------------------------------------ domain names

/// The flags of the three `IdnTo*` functions; `IDN_RAW_PUNYCODE` is
/// `IdnToUnicode`'s alone (D1159).
const IDN_FLAGS: u32 = {
    use rtl::idn::{ALLOW_UNASSIGNED, EMAIL_ADDRESS, USE_STD3_ASCII_RULES};
    ALLOW_UNASSIGNED | USE_STD3_ASCII_RULES | EMAIL_ADDRESS
};

/// One of ntdll's conversions of names.
type Convert = fn(u32, GuestPtr<u16>, i32, GuestPtr<u16>, GuestPtr<i32>) -> NtStatus;

/// The body of the `IdnTo*` functions around `convert`, whose flags are `all`.
fn idn(
    convert: Convert,
    all: u32,
    flags: u32,
    (from, n): (GuestPtr<u16>, i32),
    (to, count): (GuestPtr<u16>, i32),
) -> i32 {
    let mut len = count;
    let flags = if flags & !all == 0 { Ok(flags) } else { Err(INVALID_FLAGS) };
    or(flags.and_then(|flags| check(convert(flags, from, n, to, GuestPtr::of(&mut len)))).map(|()| len), 0)
}

/// `int IdnToAscii(DWORD dwFlags, LPCWSTR lpUnicodeCharStr, int
/// cchUnicodeChar, LPWSTR lpASCIICharStr, int cchASCIIChar)`: IDNA 2003 (the
/// flags are RFC 3490's). `rtl::idn` has the form of an address' local part.
#[unsafe(no_mangle)]
pub extern "system" fn IdnToAscii(flags: u32, from: GuestPtr<u16>, n: i32, to: GuestPtr<u16>, count: i32) -> i32 {
    idn(ntdll::RtlIdnToAscii, IDN_FLAGS, flags, (from, n), (to, count))
}

/// `int IdnToNameprepUnicode(DWORD dwFlags, LPCWSTR lpUnicodeCharStr, int
/// cchUnicodeChar, LPWSTR lpNameprepCharStr, int cchNameprepChar)`
#[unsafe(no_mangle)]
pub extern "system" fn IdnToNameprepUnicode(
    flags: u32,
    from: GuestPtr<u16>,
    n: i32,
    to: GuestPtr<u16>,
    count: i32,
) -> i32 {
    idn(ntdll::RtlIdnToNameprepUnicode, IDN_FLAGS, flags, (from, n), (to, count))
}

/// `int IdnToUnicode(DWORD dwFlags, LPCWSTR lpASCIICharStr, int cchASCIIChar,
/// LPWSTR lpUnicodeCharStr, int cchUnicodeChar)`
#[unsafe(no_mangle)]
pub extern "system" fn IdnToUnicode(flags: u32, from: GuestPtr<u16>, n: i32, to: GuestPtr<u16>, count: i32) -> i32 {
    idn(ntdll::RtlIdnToUnicode, IDN_FLAGS | rtl::idn::RAW_PUNYCODE, flags, (from, n), (to, count))
}
