//! shlwapi's URL functions (`api-ms-win-core-url-l1-1-0`, M9 Task 22, D325; M11,
//! D1324, D1450): kernelbase's copy, which shlwapi.dll forwards to. The rules are
//! `shell::urls`' and `shell::url`'s. The A forms work on bytes, as a URL's escape
//! sequences do; only what is UTF-8 by a flag goes through UTF-16.
//!
//! All of them answer by [`SizedRoom`]. A NULL argument is `E_INVALIDARG` (inferred).

use guest_common::field;
use nt_types::registry::value_type;
use shell::text::{SLASH, SPACE, upper};
use shell::urls::{self, Part};
use shell::{hr, url};

use crate::answer::*;
use crate::memory::LocalBlock;
use crate::ptr::{GuestPtr, GuestSlice, keeping, start_of};
use crate::registry;
use crate::shl_str::compare_counted;
use crate::shl_text::{FALSE, InPlace, SizedRoom, Unit, characters, copy_of, measured, optional, place, widths};
use crate::text::{Units, put, units_with, with_room, zeroed};

/// `URL_E_INVALID_SYNTAX` (intshcut.h).
const INVALID_SYNTAX: HResult = HResult(0x8004_1001);
const INVALID_ARG: HResult = HResult::INVALID_ARG;

/// Either answer is the function's.
fn hresult(answer: Result<HResult, HResult>) -> HResult {
    answer.unwrap_or_else(|e| e)
}

/// A URL that a function makes of others.
type Url = Result<Units, HResult>;

/// What `make` writes to a buffer for the result of `n` units, given a scratch
/// buffer of the same size.
fn made(n: usize, make: impl FnOnce(&mut [u16], &mut [u16]) -> Option<usize>) -> Url {
    let room = || zeroed::<u16>(urls::bound(n)).map_err(HResult::no_memory);
    let (mut scratch, mut out) = (room()?, room()?);
    let n = make(&mut scratch, &mut out).ok_or(INVALID_ARG)?;
    out.truncate(n);
    Ok(out)
}

/// The units of a text, or its characters when `utf8` says that the function needs them.
fn read<T: Unit>(text: GuestSlice<T>, utf8: bool) -> Url {
    if utf8 { characters(text) } else { T::copied(text) }.map_err(HResult::no_memory)
}

/// `text`, which [`read`] and the same `utf8` gave, to the program.
fn tell<T: Unit>(text: Units, utf8: bool, room: SizedRoom<T>) -> HResult {
    if utf8 { room.give_characters(text) } else { room.give(text) }
}

/// `urls::clean` of a copy of an argument.
fn clean(text: &[u16], flags: u32, path: bool) -> Url {
    made(text.len(), |scratch, out| Some(urls::clean(text, flags, path, scratch, out)))
}

/// `relative` as seen from `base`, which may be none.
fn combined<T: Unit>(base: GuestPtr<T>, relative: GuestPtr<T>, flags: u32) -> Url {
    let (base, relative) = (optional(base), measured(relative));
    let utf8 = flags & urls::AS_UTF8 != 0;
    let start = match base {
        Some(base) => Some(clean(&read(base, utf8)?, flags, true)?),
        None => None,
    };
    let relative = read(relative, utf8)?;
    // The URL of a path has its percent signs escaped already (run B39).
    let blanks = relative.iter().take_while(|&&c| c <= SPACE).count();
    let flags = if urls::has_drive(&relative[blanks..]) { flags & !url::URL_ESCAPE_PERCENT } else { flags };
    let relative = clean(&relative, flags, start.is_none())?;
    let start = start.as_deref().unwrap_or(&[]);
    made(start.len() + relative.len(), |scratch, out| Some(urls::combine(start, &relative, flags, scratch, out)))
}

/// The room for a function's answer; `None`, which is `E_INVALIDARG`, for any NULL and for
/// room of no size (runs r2 and B39).
fn room_for<T: Unit>(url: GuestPtr<T>, to: GuestPtr<T>, count: GuestPtr<u32>) -> Option<SizedRoom<T>> {
    if url.is_null() || to.is_null() || count.is_null() {
        return None;
    }
    Some(SizedRoom::new(to, count)).filter(|room| !room.is_empty())
}

/// `units` as a text of our own, `None` for an empty one.
fn some(units: impl Iterator<Item = u16> + Clone) -> Option<Units> {
    let mut text = with_room(units.clone().count()).ok()?;
    text.extend(units);
    (!text.is_empty()).then_some(text)
}

/// The start of a URL that the registry gives a host's name, whose values are
/// the names' beginnings, or else that `urls::guess` does.
fn guessed_prefix(text: &[u16]) -> Option<Units> {
    let begins = |name: &[u16]| {
        !name.is_empty() && name.len() <= text.len() && name.iter().zip(text).all(|(&a, &b)| upper(a) == upper(b))
    };
    let found = registry::machine_key(r"SOFTWARE\Microsoft\Windows\CurrentVersion\URL\Prefixes").ok().and_then(|key| {
        let mut values = (0..).map_while(|index| key.nth_value(index).ok());
        let value = values.find(|value| value.kind == value_type::SZ && begins(value.name()))?;
        some(value.text().iter().copied())
    });
    found.or_else(|| some(urls::guess(text)?.bytes().map(u16::from)))
}

/// The scheme of a URL that says nothing: the registry's, "typically http"
/// (Learn).
fn default_prefix() -> Option<Units> {
    let key = registry::machine_key(r"SOFTWARE\Microsoft\Windows\CurrentVersion\URL\DefaultPrefix");
    let value = key.and_then(|key| key.value(&[])).ok().filter(|value| value.kind == value_type::SZ);
    let prefix = value.and_then(|value| some(value.text().iter().copied()));
    prefix.or_else(|| some("http://".bytes().map(u16::from)))
}

/// `URL_APPLY_*`.
mod apply {
    pub const DEFAULT: u32 = 1;
    pub const GUESSSCHEME: u32 = 2;
    pub const GUESSFILE: u32 = 4;
    pub const FORCEAPPLY: u32 = 8;
}

/// The URL that `UrlApplyScheme` makes of a text; `None` for one that has a
/// scheme already, or gets none. No flags are the default's, which drops two slashes at the
/// start (run B39).
fn applied(text: &[u16], flags: u32) -> Option<Units> {
    if urls::is_url(text) && flags & apply::FORCEAPPLY == 0 {
        return None;
    }
    let text = if text.starts_with(&[SLASH, SLASH]) { &text[2..] } else { text };
    if flags & apply::GUESSFILE != 0 && urls::looks_like_path(text) {
        return made(text.len(), |scratch, out| Some(urls::from_path(text, scratch, out))).ok();
    }
    let guess = (flags & apply::GUESSSCHEME != 0).then(|| guessed_prefix(text)).flatten();
    let prefix = match guess {
        Some(prefix) => prefix,
        None if flags == 0 || flags & apply::DEFAULT != 0 => default_prefix()?,
        None => return None,
    };
    let mut url = units_with(&prefix, text.len()).ok()?;
    url.extend_from_slice(text);
    Some(url)
}

/// `URLIS`: not 0 for yes, and 4 for a URL without history, as Windows answers
/// (run 51923981536). `URLIS_APPLIABLE` is no for every text, a path and `www.` among them
/// (run B39).
fn is<T: Unit>(url: GuestPtr<T>, what: u32) -> u32 {
    if url.is_null() {
        return FALSE;
    }
    let Ok(text) = copy_of(url) else { return FALSE };
    let text = &text[..];
    let yes = match what {
        0 => urls::is_url(text),
        1 => urls::is_opaque(text),
        2 if urls::has_scheme(text, &urls::NO_HISTORY) => return 4,
        3 => urls::has_scheme(text, &["file"]),
        5 => urls::is_directory(text),
        6 => urls::has_query(text),
        _ => false,
    };
    yes.into()
}

/// `PARSEDURLA` and `PARSEDURLW`.
#[repr(C)]
struct ParsedUrl<T: Unit> {
    size: u32,
    protocol: GuestPtr<T>,
    protocol_len: u32,
    suffix: GuestPtr<T>,
    suffix_len: u32,
    scheme: u32,
}

/// The hash of `data` to `to`.
fn hash(data: impl Iterator<Item = u8>, to: GuestSlice<u8>) {
    // Windows fills it from its end: one that is too small faults before anything is written
    // (run B39).
    if let Some(last) = to.len().checked_sub(1) {
        to.set(last, 0);
    }
    urls::hash(data, to.len(), |i, byte| to.set(i, byte));
}

/// The DOS path of a file URL.
fn path_of<T: Unit>(url: GuestPtr<T>) -> Url {
    let text = read(measured(url), false)?;
    made(text.len(), |_, out| urls::to_path(&text, out))
}

widths! {
    /// `HRESULT UrlEscape(PCTSTR pszUrl, PTSTR pszEscaped, DWORD *pcchEscaped, DWORD
    /// dwFlags)`: the A form has neither UTF-8 nor `URL_ESCAPE_ASCII_URI_COMPONENT`, and says
    /// `S_FALSE` of an empty text (run B39).
    fn UrlEscapeA/UrlEscapeW(url: GuestPtr<T>, to: GuestPtr<T>, count: GuestPtr<u32>, flags: u32) -> HResult {
        const E_NOTIMPL: HResult = HResult(0x8000_4001);
        let Some(room) = room_for(url, to, count) else { return INVALID_ARG };
        if !T::WIDE && flags & (url::URL_ESCAPE_AS_UTF8 | url::URL_ESCAPE_ASCII_URI_COMPONENT) != 0 {
            return E_NOTIMPL;
        }
        hresult(read(measured(url), flags & url::URL_ESCAPE_AS_UTF8 != 0).and_then(|text| {
            let mut n = 0;
            url::escape(&text[..], flags, |_| n += 1);
            let mut escaped = with_room(n).map_err(HResult::no_memory)?;
            url::escape(&text[..], flags, |c| escaped.push(c));
            drop(text);
            // What is escaped is ASCII, and the rest the form's own units.
            Ok(or_false(room.give(escaped), !T::WIDE && n == 0))
        }))
    }
    /// `HRESULT UrlCanonicalize(PCTSTR pszUrl, PTSTR pszCanonicalized, DWORD
    /// *pcchCanonicalized, DWORD dwFlags)`: `S_FALSE` when nothing is left, by the flags as
    /// Windows has it (run B39).
    fn UrlCanonicalizeA/UrlCanonicalizeW(
        url: GuestPtr<T>,
        to: GuestPtr<T>,
        count: GuestPtr<u32>,
        flags: u32,
    ) -> HResult {
        let Some(room) = room_for(url, to, count) else { return INVALID_ARG };
        hresult(combined(GuestPtr::null(), url, flags).map(|made| {
            let told = if T::WIDE {
                flags & url::URL_ESCAPE_SPACES_ONLY != 0
            } else {
                flags & urls::URL_PLUGGABLE_PROTOCOL == 0
            };
            let empty = told && made.is_empty();
            or_false(tell(made, flags & urls::AS_UTF8 != 0, room), empty)
        }))
    }
    /// `HRESULT UrlCombine(PCTSTR pszBase, PCTSTR pszRelative, PTSTR
    /// pszCombined, DWORD *pcchCombined, DWORD dwFlags)`: the buffer may be
    /// NULL (Learn: optional), which asks for the count.
    fn UrlCombineA/UrlCombineW(
        base: GuestPtr<T>,
        relative: GuestPtr<T>,
        to: GuestPtr<T>,
        count: GuestPtr<u32>,
        flags: u32,
    ) -> HResult {
        if base.is_null() || relative.is_null() || count.is_null() {
            return INVALID_ARG;
        }
        let room = SizedRoom::new(to, count);
        hresult(combined(base, relative, flags).map(|url| tell(url, flags & urls::AS_UTF8 != 0, room)))
    }
    /// `HRESULT UrlCreateFromPath(PCTSTR pszPath, PTSTR pszUrl, DWORD
    /// *pcchUrl, DWORD dwFlags)`: `S_FALSE` and the text itself when it is a URL.
    fn UrlCreateFromPathA/UrlCreateFromPathW(
        path: GuestPtr<T>,
        to: GuestPtr<T>,
        count: GuestPtr<u32>,
        _reserved: u32,
    ) -> HResult {
        let Some(room) = room_for(path, to, count) else { return INVALID_ARG };
        hresult(read(measured(path), false).and_then(|path| {
            if urls::is_url(&path) {
                return Ok(or_false(room.give(path), true));
            }
            let url = made(path.len(), |scratch, out| Some(urls::from_path(&path, scratch, out)))?;
            drop(path);
            Ok(room.give(url))
        }))
    }
    /// `HRESULT PathCreateFromUrl(PCTSTR pszUrl, PTSTR pszPath, DWORD
    /// *pcchPath, DWORD dwFlags)`: `E_INVALIDARG` when it is no file URL, as a path is
    /// (run B39).
    fn PathCreateFromUrlA/PathCreateFromUrlW(
        url: GuestPtr<T>,
        to: GuestPtr<T>,
        count: GuestPtr<u32>,
        _reserved: u32,
    ) -> HResult {
        let Some(room) = room_for(url, to, count) else { return INVALID_ARG };
        hresult(path_of(url).map(|path| room.give(path)))
    }
    /// `HRESULT UrlUnescape(PTSTR pszUrl, PTSTR pszUnescaped, DWORD
    /// *pcchUnescaped, DWORD dwFlags)`: the A form has no UTF-8, which it ignores in place
    /// and refuses else. In place, NULL faults (run B39).
    fn UrlUnescapeA/UrlUnescapeW(url: GuestPtr<T>, to: GuestPtr<T>, count: GuestPtr<u32>, flags: u32) -> HResult {
        const IN_PLACE: u32 = 0x10_0000;
        let in_place = flags & IN_PLACE != 0;
        let utf8 = flags & urls::AS_UTF8 != 0;
        let room = if in_place { Some(SizedRoom::over(measured(url))) } else { room_for(url, to, count) };
        let Some(room) = room.filter(|_| T::WIDE || in_place || !utf8) else { return INVALID_ARG };
        let utf8 = T::WIDE && utf8;
        let url = measured(url);
        hresult(read(url, utf8).and_then(|text| {
            // What is decoded is never longer than its sequences.
            let mut decoded = with_room(text.len()).map_err(HResult::no_memory)?;
            let flags = if utf8 { flags } else { flags & !urls::AS_UTF8 };
            urls::unescape(&text, flags, |_| false, |c| decoded.push(c));
            drop(text);
            Ok(tell(decoded, utf8, room))
        }))
    }
    /// `HRESULT UrlApplyScheme(PCTSTR pszIn, PTSTR pszOut, DWORD *pcchOut,
    /// DWORD dwFlags)`: with S_FALSE nothing is written (run B39).
    fn UrlApplySchemeA/UrlApplySchemeW(url: GuestPtr<T>, to: GuestPtr<T>, count: GuestPtr<u32>, flags: u32) -> HResult {
        let Some(room) = room_for(url, to, count) else { return INVALID_ARG };
        hresult(read(measured(url), false).map(|text| {
            let url = applied(&text, flags);
            drop(text);
            url.map_or(HResult(hr::S_FALSE), |url| room.give(url))
        }))
    }
    /// `HRESULT UrlGetPart(PCTSTR pszIn, PTSTR pszOut, DWORD *pcchOut, DWORD
    /// dwPart, DWORD dwFlags)`: an empty answer is `S_FALSE` of the A form (run
    /// B39), a part that is missing an error ([`urls::part`]); part 0 is `E_INVALIDARG`, one after
    /// the query `E_UNEXPECTED` (all in run 51923981536).
    fn UrlGetPartA/UrlGetPartW(
        url: GuestPtr<T>,
        to: GuestPtr<T>,
        count: GuestPtr<u32>,
        part: u32,
        flags: u32,
    ) -> HResult {
        const KEEPSCHEME: u32 = 1;
        let Some(room) = room_for(url, to, count).filter(|_| part != 0) else { return INVALID_ARG };
        let Some(part) = Part::from_number(part) else { return HResult(hr::E_UNEXPECTED) };
        hresult(read(measured(url), false).and_then(|url| {
            let (found, scheme) = urls::part(&url, part).map_err(HResult)?;
            let scheme = if flags & KEEPSCHEME != 0 { scheme } else { &[] };
            let empty = !T::WIDE && found.is_empty() && scheme.is_empty();
            let mut text = with_room(scheme.len() + 1 + found.len()).map_err(HResult::no_memory)?;
            text.extend_from_slice(scheme);
            text.extend((!scheme.is_empty()).then_some(u16::from(b':')));
            text.extend_from_slice(found);
            drop(url);
            Ok(or_false(room.give(text), empty))
        }))
    }
    /// `PCTSTR UrlGetLocation(PCTSTR pszURL)`
    fn UrlGetLocationA/UrlGetLocationW(url: GuestPtr<T>) -> GuestPtr<T> {
        if url.is_null() { url } else { place(url, urls::location(&InPlace(url))) }
    }
    /// `int UrlCompare(PCTSTR psz1, PCTSTR psz2, BOOL fIgnoreSlash)`: the order that
    /// `StrCmp` has of the unescaped URLs. Without one of the two the last error is
    /// `ERROR_INVALID_PARAMETER`, and the answer `StrCmp`'s or, of the A form, that of nothing
    /// before something (run B39).
    fn UrlCompareA/UrlCompareW(a: GuestPtr<T>, b: GuestPtr<T>, ignore_slash: u32) -> i32 {
        const NO_ANSWER: i32 = -2;
        if a.is_null() || b.is_null() {
            set_last(Win32::INVALID_PARAMETER);
            return if T::WIDE { NO_ANSWER } else { i32::from(!a.is_null()) - i32::from(!b.is_null()) };
        }
        let (a, b) = (measured(a), measured(b));
        let decoded = |url| -> R<Units> {
            let url = characters(url)?;
            let mut text = with_room(url.len())?;
            urls::unescape(&url, 0, |_| false, |c| text.push(c));
            Ok(text)
        };
        let order = decoded(a).and_then(|a| {
            let b = decoded(b)?;
            let text = |url: &Units| (start_of(url), urls::compared(&url[..], ignore_slash != 0) as i32);
            Ok(compare_counted(text(&a), text(&b), 0))
        });
        order.unwrap_or(NO_ANSWER)
    }
    /// `HRESULT UrlHash(PCTSTR pszUrl, BYTE *pbHash, DWORD cbHash)`: of the
    /// URL as ANSI text, so that both forms agree (inferred).
    fn UrlHashA/UrlHashW(url: GuestPtr<T>, to: GuestPtr<u8>, count: u32) -> HResult {
        if url.is_null() || to.is_null() {
            return INVALID_ARG;
        }
        hresult(read(measured(url), false).and_then(|url| {
            let bytes = if T::WIDE { u8::encoded(url).map_err(HResult::no_memory)? } else { url };
            keeping(bytes, |bytes| hash(bytes.iter().map(|&b| b as u8), GuestSlice::new(to, count as usize)));
            Ok(HResult::OK)
        }))
    }
    /// `BOOL UrlIs(PCTSTR pszUrl, URLIS UrlIs)`
    fn UrlIsA/UrlIsW(url: GuestPtr<T>, what: u32) -> u32 {
        is(url, what)
    }
    /// `BOOL UrlIsNoHistory(PCTSTR pszURL)`
    fn UrlIsNoHistoryA/UrlIsNoHistoryW(url: GuestPtr<T>) -> u32 {
        is(url, 2)
    }
    /// `BOOL UrlIsOpaque(PCTSTR pszURL)`
    fn UrlIsOpaqueA/UrlIsOpaqueW(url: GuestPtr<T>) -> u32 {
        is(url, 1)
    }
    /// `BOOL PathIsURL(PCTSTR pszPath)`
    fn PathIsURLA/PathIsURLW(path: GuestPtr<T>) -> u32 {
        is(path, 0)
    }
    /// `HRESULT ParseURL(PCTSTR pcszURL, PARSEDURL *ppu)`: a structure of
    /// another size is `E_INVALIDARG` (inferred).
    fn ParseURLA/ParseURLW(url: GuestPtr<T>, to: GuestPtr<ParsedUrl<T>>) -> HResult {
        const SIZE: u32 = size_of::<ParsedUrl<T>>() as u32;
        if url.is_null() || to.is_null() || field!(to, ParsedUrl<T>.size).read() != SIZE {
            return INVALID_ARG;
        }
        hresult(read(measured(url), false).and_then(|text| {
            let (protocol, suffix, scheme) = urls::parse(&text).ok_or(INVALID_SYNTAX)?;
            let suffix_len = (text.len() - suffix) as u32;
            drop(text);
            field!(to, ParsedUrl<T>.protocol).write(url);
            field!(to, ParsedUrl<T>.protocol_len).write(protocol as u32);
            field!(to, ParsedUrl<T>.suffix).write(url.add(suffix));
            field!(to, ParsedUrl<T>.suffix_len).write(suffix_len);
            field!(to, ParsedUrl<T>.scheme).write(scheme as u32);
            Ok(HResult::OK)
        }))
    }
}

/// `S_FALSE` for `S_OK` when `no`.
fn or_false(answer: HResult, no: bool) -> HResult {
    if no && answer == HResult::OK { HResult(hr::S_FALSE) } else { answer }
}

/// `HRESULT PathCreateFromUrlAlloc(PCWSTR pszIn, PWSTR *ppszOut, DWORD
/// dwFlags)`: Learn does not say what frees the path; it is a `LocalAlloc`
/// block of just its size (run B38), which is a block of the process heap as
/// `CoTaskMemAlloc`'s are. The flags change nothing.
#[unsafe(no_mangle)]
pub extern "system" fn PathCreateFromUrlAlloc(url: GuestPtr<u16>, to: GuestPtr<GuestPtr<u16>>, _flags: u32) -> HResult {
    to.write(GuestPtr::null());
    if url.is_null() {
        return INVALID_ARG;
    }
    hresult(path_of(url).and_then(|path| {
        let units = path.len() + 1;
        let block = LocalBlock::new((units * size_of::<u16>()) as u64).ok_or(HResult(hr::E_OUTOFMEMORY))?;
        let text = block.ptr::<u16>();
        put(text, &path);
        text.add(path.len()).write(0);
        drop(path);
        let (block, ()) = keeping(block, |_| to.write(text));
        block.into_ptr::<u16>();
        Ok(HResult::OK)
    }))
}

/// `HRESULT UrlFixupW(PCWSTR pcszUrl, PWSTR pszTranslatedUrl, DWORD
/// cchMax)`: with S_FALSE nothing is written, and a buffer that is too small gets what it has
/// room for, but of the scheme's colon and slashes all or nothing. One of 2 GiB gets an empty
/// text, and NULL faults (all in run B39).
#[unsafe(no_mangle)]
pub extern "system" fn UrlFixupW(url: GuestPtr<u16>, to: GuestPtr<u16>, size: u32) -> HResult {
    hresult(read(measured(url), false).and_then(|url| {
        let fixed = match made(url.len(), |_, out| urls::fixup(&url, out)) {
            Err(INVALID_ARG) => return Ok(HResult(hr::S_FALSE)),
            fixed => fixed?,
        };
        drop(url);
        if let Some(room) = (size as usize).checked_sub(1) {
            const MARK: usize = "://".len();
            keeping(fixed, |fixed| {
                let scheme = fixed.iter().position(|&c| c == u16::from(b':')).unwrap_or(0);
                let n = match room {
                    _ if i32::try_from(size).is_err() => 0,
                    _ if room < scheme + MARK => scheme.min(room),
                    _ => fixed.len().min(room),
                };
                put(to, &fixed[..n]);
                to.add(n).write(0);
            });
        }
        Ok(HResult::OK)
    }))
}

/// `HRESULT HashData(BYTE *pbData, DWORD cbData, BYTE *pbHash, DWORD
/// cbHash)`: of any number of bytes (run B38).
#[unsafe(no_mangle)]
pub extern "system" fn HashData(data: GuestPtr<u8>, size: u32, to: GuestPtr<u8>, count: u32) -> HResult {
    if data.is_null() || to.is_null() {
        return INVALID_ARG;
    }
    hash(GuestSlice::new(data, size as usize).iter(), GuestSlice::new(to, count as usize));
    HResult::OK
}
