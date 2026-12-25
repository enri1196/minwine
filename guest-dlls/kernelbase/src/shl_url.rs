//! shlwapi's URL functions but `UrlEscape` (`api-ms-win-core-url-l1-1-0`, M11,
//! D1324): kernelbase's copy, which shlwapi.dll forwards to. The rules are
//! `shell::urls`'. The A forms work on bytes, as a URL's escape sequences do;
//! only what is UTF-8 by a flag goes through UTF-16.
//!
//! Learn's size protocol, for all of them: with room for the result and its
//! terminator S_OK and the count without it, else `E_POINTER` and the count
//! with it, nothing written. A NULL argument is `E_INVALIDARG` (inferred).

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of};
use guest_common::{exports, exports_aw, field};
use nt_types::{Ptr, SPtr, narrow};
use shell::text::{Text, TextMut, upper};
use shell::urls::{self, Part};
use shell::{hr, paths, utf16z};

use crate::base::{self, Wide};
use crate::imports::ProcessHeap;
use crate::memory::LocalBlock;
use crate::registry;
use crate::shl_path::widened;
use crate::shl_str::g;

const FALSE: u32 = 0;
/// `URL_E_INVALID_SYNTAX` (intshcut.h).
const INVALID_SYNTAX: u32 = 0x8004_1001;
const HKEY_LOCAL_MACHINE: u64 = 0xFFFF_FFFF_8000_0002;

type Units = Vec<u16, ProcessHeap>;

/// The units of a guest string, a byte each of an ANSI one.
fn units(p: u64, wide: bool) -> Option<Units> {
    let t = g(p, wide);
    let mut v = base::zeros::<u16>(t.len())?;
    v.iter_mut().enumerate().for_each(|(i, u)| *u = t.at(i));
    Some(v)
}

/// [`units`], but UTF-16 of an ANSI string when `utf8` says that the function
/// needs its characters.
fn characters(p: u64, wide: bool, utf8: bool) -> Option<Units> {
    let (p, _w) = if utf8 { widened(p, wide)? } else { (p, None::<Wide>) };
    units(p, wide || utf8)
}

/// The result by the size protocol; `utf8` as in [`characters`].
fn answer(text: &[u16], dst: u64, pcch: u64, wide: bool, utf8: bool) -> u32 {
    let have = if dst == 0 { 0 } else { ptr::read_u32(pcch) as usize };
    let src = text.as_ptr() as u64;
    let n = if utf8 && !wide { base::to_ansi(src, text.len(), dst, have) } else { text.len() };
    if n >= have {
        let need = if utf8 && !wide { n } else { n + 1 };
        ptr::write_u32(pcch, need as u32);
        return hr::E_POINTER;
    }
    if wide || !utf8 {
        let mut d = g(dst, wide);
        text.iter().enumerate().for_each(|(i, &u)| d.put(i, u));
        d.put(n, 0);
    }
    ptr::write_u32(pcch, n as u32);
    hr::S_OK
}

/// What `make` writes to a buffer for the result of `n` units, given a scratch
/// buffer of the same size.
fn made(n: usize, make: impl FnOnce(&mut [u16], &mut [u16]) -> Option<usize>) -> Result<Units, u32> {
    let (Some(mut scratch), Some(mut out)) = (base::zeros(urls::bound(n)), base::zeros(urls::bound(n))) else {
        return Err(hr::E_OUTOFMEMORY);
    };
    let n = make(&mut scratch, &mut out).ok_or(hr::E_INVALIDARG)?;
    out.truncate(n);
    Ok(out)
}

/// `urls::clean` of an argument.
fn clean(p: u64, wide: bool, flags: u32, path: bool) -> Result<Units, u32> {
    let t = characters(p, wide, flags & urls::AS_UTF8 != 0).ok_or(hr::E_OUTOFMEMORY)?;
    made(t.len(), |scratch, out| Some(urls::clean(&t, flags, path, scratch, out)))
}

fn combined(base: u64, relative: u64, wide: bool, flags: u32) -> Result<Units, u32> {
    let b = if base == 0 { Units::new_in(ProcessHeap::new()) } else { clean(base, wide, flags, true)? };
    let r = clean(relative, wide, flags, base == 0)?;
    made(b.len() + r.len(), |scratch, out| Some(urls::combine(&b, &r, flags, scratch, out)))
}

fn give(text: Result<Units, u32>, dst: u64, pcch: u64, wide: bool, utf8: bool) -> u32 {
    match text {
        Ok(t) => answer(&t, dst, pcch, wide, utf8),
        Err(e) => e,
    }
}

/// The longest name and value of a prefix that is looked at.
const PREFIX: usize = 64;

/// The units of a registry string in `buf`, up to its terminator.
fn string(buf: &[u16; PREFIX]) -> Option<Units> {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(PREFIX);
    text(buf[..n].iter().copied())
}

fn text(units: impl Iterator<Item = u16> + Clone) -> Option<Units> {
    let mut v = Units::new_in(ProcessHeap::new());
    v.try_reserve(units.clone().count()).ok()?;
    v.extend(units);
    (!v.is_empty()).then_some(v)
}

/// The start of a URL that the registry gives a host's name, whose values are
/// the names' beginnings, or else that `urls::guess` does.
fn guessed_prefix(t: &[u16]) -> Option<Units> {
    const KEY_READ: u32 = 0x2_0019;
    const REG_SZ: u32 = 1;
    let mut key: SPtr = 0;
    let hklm = narrow(HKEY_LOCAL_MACHINE);
    let path = narrow(utf16z!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\URL\Prefixes"));
    let mut found = None;
    if registry::RegOpenKeyExW(hklm, path, 0, KEY_READ, narrow(addr_of(&mut key))) == 0 {
        for index in 0.. {
            let (mut name, mut data) = ([0u16; PREFIX], [0u16; PREFIX]);
            let (mut cch, mut size, mut kind) = (PREFIX as u32, 2 * PREFIX as u32, 0u32);
            let r = registry::RegEnumValueW(
                key,
                index,
                narrow(addr_of(&mut name)),
                narrow(addr_of(&mut cch)),
                0,
                narrow(addr_of(&mut kind)),
                narrow(addr_of(&mut data)),
                narrow(addr_of(&mut size)),
            );
            // The end, or a value too long to be a prefix.
            if r != 0 {
                break;
            }
            let n = cch as usize;
            let fits = 0 < n && n <= t.len() && (0..n).all(|i| upper(name[i]) == upper(t[i]));
            if kind == REG_SZ && fits {
                found = string(&data);
                break;
            }
        }
        registry::RegCloseKey(key);
    }
    found.or_else(|| text(urls::guess(t)?.bytes().map(u16::from)))
}

/// The scheme of a URL that says nothing: the registry's, "typically http"
/// (Learn).
fn default_prefix() -> Option<Units> {
    const REG_SZ_ONLY: u32 = 2;
    let mut data = [0u16; PREFIX];
    let mut size = 2 * PREFIX as u32;
    let (hklm, path) =
        (narrow(HKEY_LOCAL_MACHINE), narrow(utf16z!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\URL\DefaultPrefix")));
    let (to, bytes) = (narrow(addr_of(&mut data)), narrow(addr_of(&mut size)));
    if registry::RegGetValueW(hklm, path, 0, REG_SZ_ONLY, 0, to, bytes) == 0
        && let Some(prefix) = string(&data)
    {
        return Some(prefix);
    }
    text("http://".bytes().map(u16::from))
}

/// `URL_APPLY_*`.
mod apply {
    pub const DEFAULT: u32 = 1;
    pub const GUESSSCHEME: u32 = 2;
    pub const GUESSFILE: u32 = 4;
    pub const FORCEAPPLY: u32 = 8;
}

/// The URL that `UrlApplyScheme` makes of a text; `None` for one that has a
/// scheme already, or gets none.
fn applied(t: &[u16], flags: u32) -> Option<Units> {
    if urls::is_url(t) && flags & apply::FORCEAPPLY == 0 {
        return None;
    }
    if flags & apply::GUESSFILE != 0 && urls::looks_like_path(t) {
        return made(t.len(), |scratch, out| urls::from_path(t, scratch, out)).ok();
    }
    let guess = (flags & apply::GUESSSCHEME != 0).then(|| guessed_prefix(t)).flatten();
    let mut url = match guess {
        Some(p) => p,
        None if flags & apply::DEFAULT != 0 => default_prefix()?,
        None => return None,
    };
    url.try_reserve(t.len()).ok()?;
    url.extend(t.iter().copied());
    Some(url)
}

/// `URLIS`.
fn is(t: &[u16], what: u32) -> bool {
    match what {
        0 => urls::is_url(t),
        1 => urls::is_opaque(t),
        // Learn does not name them; the schemes whose URLs do something
        // rather than show something (inferred).
        2 => urls::has_scheme(t, &["javascript", "vbscript", "mailto"]),
        3 => urls::has_scheme(t, &["file"]),
        4 => urls::is_url(t) || applied(t, apply::GUESSSCHEME | apply::GUESSFILE).is_some(),
        5 => urls::is_directory(t),
        6 => urls::has_query(t),
        _ => false,
    }
}

fn url_is(p: u64, what: u32, wide: bool) -> u32 {
    if p == 0 {
        return FALSE;
    }
    u32::from(units(p, wide).is_some_and(|t| is(&t, what)))
}

/// `PARSEDURLA` and `PARSEDURLW`.
#[repr(C)]
struct ParsedUrl {
    size: u32,
    protocol: Ptr,
    protocol_len: u32,
    suffix: Ptr,
    suffix_len: u32,
    scheme: u32,
}

fn hash_to(data: impl Iterator<Item = u8>, out: u64, count: u32) {
    urls::hash(data, count as usize, |i, b| GuestPtr::<u8>::new(out).add(i).write(b));
}

/// The DOS path of a file URL.
fn path_of(url: u64, wide: bool) -> Result<Units, u32> {
    let t = clean(url, wide, 0, false)?;
    made(t.len(), |_, out| urls::to_path(&t, out))
}

exports_aw! {
    /// `HRESULT UrlCanonicalize(PCTSTR pszUrl, PTSTR pszCanonicalized, DWORD
    /// *pcchCanonicalized, DWORD dwFlags)`
    fn UrlCanonicalizeA/UrlCanonicalizeW(url: Ptr, out: Ptr, pcch: Ptr, flags: u32; wide) -> u32 {
        if url == 0 || out == 0 || pcch == 0 {
            return hr::E_INVALIDARG;
        }
        give(combined(0, url, wide, flags), out, pcch, wide, flags & urls::AS_UTF8 != 0)
    }
    /// `HRESULT UrlCombine(PCTSTR pszBase, PCTSTR pszRelative, PTSTR
    /// pszCombined, DWORD *pcchCombined, DWORD dwFlags)`: the buffer may be
    /// NULL (Learn: optional), which asks for the count.
    fn UrlCombineA/UrlCombineW(base: Ptr, relative: Ptr, out: Ptr, pcch: Ptr, flags: u32; wide) -> u32 {
        if base == 0 || relative == 0 || pcch == 0 {
            return hr::E_INVALIDARG;
        }
        give(combined(base, relative, wide, flags), out, pcch, wide, flags & urls::AS_UTF8 != 0)
    }
    /// `HRESULT UrlCreateFromPath(PCTSTR pszPath, PTSTR pszUrl, DWORD
    /// *pcchUrl, DWORD dwFlags)`: `E_INVALIDARG` for a `\\?\` path (Learn: not
    /// supported; the error is inferred).
    fn UrlCreateFromPathA/UrlCreateFromPathW(path: Ptr, out: Ptr, pcch: Ptr, _reserved: u32; wide) -> u32 {
        if path == 0 || out == 0 || pcch == 0 {
            return hr::E_INVALIDARG;
        }
        let Some(t) = units(path, wide) else { return hr::E_OUTOFMEMORY };
        if urls::is_url(&t) {
            let r = answer(&t, out, pcch, wide, false);
            return if r == hr::S_OK { hr::S_FALSE } else { r };
        }
        give(made(t.len(), |scratch, out| urls::from_path(&t, scratch, out)), out, pcch, wide, false)
    }
    /// `HRESULT PathCreateFromUrl(PCTSTR pszUrl, PTSTR pszPath, DWORD
    /// *pcchPath, DWORD dwFlags)`: `E_INVALIDARG` when it is no file URL
    /// (inferred).
    fn PathCreateFromUrlA/PathCreateFromUrlW(url: Ptr, out: Ptr, pcch: Ptr, _reserved: u32; wide) -> u32 {
        if url == 0 || out == 0 || pcch == 0 {
            return hr::E_INVALIDARG;
        }
        give(path_of(url, wide), out, pcch, wide, false)
    }
    /// `HRESULT UrlUnescape(PTSTR pszUrl, PTSTR pszUnescaped, DWORD
    /// *pcchUnescaped, DWORD dwFlags)`
    fn UrlUnescapeA/UrlUnescapeW(url: Ptr, out: Ptr, pcch: Ptr, flags: u32; wide) -> u32 {
        const INPLACE: u32 = 0x10_0000;
        let in_place = flags & INPLACE != 0;
        if url == 0 || (!in_place && (out == 0 || pcch == 0)) {
            return hr::E_INVALIDARG;
        }
        let utf8 = flags & urls::AS_UTF8 != 0;
        let Some(t) = characters(url, wide, utf8) else { return hr::E_OUTOFMEMORY };
        let Some(mut u) = base::zeros::<u16>(t.len()) else { return hr::E_OUTOFMEMORY };
        let mut n = 0;
        urls::unescape(&t, flags, |_| false, |c| {
            u[n] = c;
            n += 1;
        });
        if !in_place {
            return answer(&u[..n], out, pcch, wide, utf8);
        }
        // What is decoded is never longer than its sequences.
        let mut room = g(url, wide).len() as u32 + 1;
        answer(&u[..n], url, addr_of(&mut room), wide, utf8)
    }
    /// `HRESULT UrlApplyScheme(PCTSTR pszIn, PTSTR pszOut, DWORD *pcchOut,
    /// DWORD dwFlags)`: with S_FALSE nothing is written (inferred).
    fn UrlApplySchemeA/UrlApplySchemeW(url: Ptr, out: Ptr, pcch: Ptr, flags: u32; wide) -> u32 {
        if url == 0 || out == 0 || pcch == 0 {
            return hr::E_INVALIDARG;
        }
        let Some(t) = units(url, wide) else { return hr::E_OUTOFMEMORY };
        applied(&t, flags).map_or(hr::S_FALSE, |u| answer(&u, out, pcch, wide, false))
    }
    /// `HRESULT UrlGetPart(PCTSTR pszIn, PTSTR pszOut, DWORD *pcchOut, DWORD
    /// dwPart, DWORD dwFlags)`: a part that is empty is an empty string and
    /// S_FALSE, one that is missing an error ([`urls::part`]); an unknown part
    /// is `E_INVALIDARG` (inferred).
    fn UrlGetPartA/UrlGetPartW(url: Ptr, out: Ptr, pcch: Ptr, part: u32, flags: u32; wide) -> u32 {
        const KEEPSCHEME: u32 = 1;
        let Some(which) = Part::from_number(part) else { return hr::E_INVALIDARG };
        if url == 0 || out == 0 || pcch == 0 {
            return hr::E_INVALIDARG;
        }
        let Some(t) = units(url, wide) else { return hr::E_OUTOFMEMORY };
        let (found, scheme) = match urls::part(&t, which) {
            Ok(p) => p,
            Err(e) => return e,
        };
        if found.is_empty() {
            let r = answer(&[], out, pcch, wide, false);
            return if r == hr::S_OK { hr::S_FALSE } else { r };
        }
        if flags & KEEPSCHEME == 0 || which == Part::Scheme || scheme.is_empty() {
            return answer(found, out, pcch, wide, false);
        }
        let colon = [u16::from(b':')];
        match text(scheme.iter().chain(&colon).chain(found).copied()) {
            Some(u) => answer(&u, out, pcch, wide, false),
            None => hr::E_OUTOFMEMORY,
        }
    }
    /// `PCTSTR UrlGetLocation(PCTSTR pszURL)`
    fn UrlGetLocationA/UrlGetLocationW(url: Ptr; wide) -> u64 {
        if url == 0 { 0 } else { urls::location(&g(url, wide)).map_or(0, |i| g(url, wide).at_addr(i)) }
    }
    /// `int UrlCompare(PCTSTR psz1, PCTSTR psz2, BOOL fIgnoreSlash)`: NULL is
    /// an empty string (inferred).
    fn UrlCompareA/UrlCompareW(a: Ptr, b: Ptr, ignore_slash: u32; wide) -> i32 {
        let read = |p| if p == 0 { Some(Units::new_in(ProcessHeap::new())) } else { units(p, wide) };
        match (read(a), read(b)) {
            (Some(a), Some(b)) => urls::compare(&a, &b, ignore_slash != 0),
            // No memory: not equal.
            _ => -1,
        }
    }
    /// `HRESULT UrlHash(PCTSTR pszUrl, BYTE *pbHash, DWORD cbHash)`: of the
    /// URL as ANSI text, so that both forms agree (inferred).
    fn UrlHashA/UrlHashW(url: Ptr, out: Ptr, count: u32; wide) -> u32 {
        if url == 0 || out == 0 || count > 256 {
            return hr::E_INVALIDARG;
        }
        if !wide {
            let t = g(url, false);
            hash_to((0..t.len()).map(|i| t.at(i) as u8), out, count);
            return hr::S_OK;
        }
        let n = g(url, true).len();
        let size = base::to_ansi(url, n, 0, 0);
        let Some(mut b) = base::zeros::<u8>(size) else { return hr::E_OUTOFMEMORY };
        base::to_ansi(url, n, b.as_mut_ptr() as u64, size);
        hash_to(b[..size - 1].iter().copied(), out, count);
        hr::S_OK
    }
    /// `BOOL UrlIs(PCTSTR pszUrl, URLIS UrlIs)`
    fn UrlIsA/UrlIsW(url: Ptr, what: u32; wide) -> u32 { url_is(url, what, wide) }
    /// `BOOL UrlIsNoHistory(PCTSTR pszURL)`
    fn UrlIsNoHistoryA/UrlIsNoHistoryW(url: Ptr; wide) -> u32 { url_is(url, 2, wide) }
    /// `BOOL UrlIsOpaque(PCTSTR pszURL)`
    fn UrlIsOpaqueA/UrlIsOpaqueW(url: Ptr; wide) -> u32 { url_is(url, 1, wide) }
    /// `BOOL PathIsURL(PCTSTR pszPath)`
    fn PathIsURLA/PathIsURLW(path: Ptr; wide) -> u32 { url_is(path, 0, wide) }
    /// `HRESULT ParseURL(PCTSTR pcszURL, PARSEDURL *ppu)`: a structure of
    /// another size is `E_INVALIDARG` (inferred).
    fn ParseURLA/ParseURLW(url: Ptr, out: Ptr; wide) -> u32 {
        let p = GuestPtr::<ParsedUrl>::new(out);
        if url == 0 || out == 0 || field!(p, ParsedUrl.size).read() != size_of::<ParsedUrl>() as u32 {
            return hr::E_INVALIDARG;
        }
        let Some(t) = units(url, wide) else { return hr::E_OUTOFMEMORY };
        let Some((protocol, suffix, scheme)) = urls::parse(&t) else { return INVALID_SYNTAX };
        field!(p, ParsedUrl.protocol).write(narrow(url));
        field!(p, ParsedUrl.protocol_len).write(protocol as u32);
        field!(p, ParsedUrl.suffix).write(narrow(g(url, wide).at_addr(suffix)));
        field!(p, ParsedUrl.suffix_len).write((t.len() - suffix) as u32);
        field!(p, ParsedUrl.scheme).write(scheme as u32);
        hr::S_OK
    }
}

exports! {
    /// `HRESULT PathCreateFromUrlAlloc(PCWSTR pszIn, PWSTR *ppszOut, DWORD
    /// dwFlags)`: Learn does not say what frees the path; it is a `LocalAlloc`
    /// block (inferred), which is a block of the process heap as
    /// `CoTaskMemAlloc`'s are.
    fn PathCreateFromUrlAlloc(url: Ptr, out: Ptr, flags: u32) -> u32 {
        if out == 0 {
            return hr::E_INVALIDARG;
        }
        ptr::write_ptr(out, 0);
        if url == 0 || flags != 0 {
            return hr::E_INVALIDARG;
        }
        let path = match path_of(url, true) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let bytes = 2 * path.len().max(paths::MAX_PATH) as u64 + 2;
        let Some(block) = LocalBlock::new(bytes) else { return hr::E_OUTOFMEMORY };
        let mut size = bytes as u32 / 2;
        let r = answer(&path, block.addr(), addr_of(&mut size), true, false);
        ptr::write_ptr(out, block.into_raw());
        r
    }
    /// `HRESULT UrlFixupW(PCWSTR pcszUrl, PWSTR pszTranslatedUrl, DWORD
    /// cchMax)`: S_FALSE copies the URL as it is; a buffer too small is
    /// `STRSAFE_E_INSUFFICIENT_BUFFER` and an empty string (both inferred).
    fn UrlFixupW(url: Ptr, out: Ptr, cch: u32) -> u32 {
        if url == 0 || out == 0 || cch == 0 {
            return hr::E_INVALIDARG;
        }
        let Some(t) = units(url, true) else { return hr::E_OUTOFMEMORY };
        let fixed = made(t.len(), |_, out| urls::fixup(&t, out));
        let (text, r) = match &fixed {
            Ok(u) => (&u[..], hr::S_OK),
            Err(hr::E_INVALIDARG) => (&t[..], hr::S_FALSE),
            Err(e) => return *e,
        };
        let mut room = cch;
        if answer(text, out, addr_of(&mut room), true, false) != hr::S_OK {
            g(out, true).put(0, 0);
            return hr::INSUFFICIENT_BUFFER;
        }
        r
    }
    /// `HRESULT HashData(BYTE *pbData, DWORD cbData, BYTE *pbHash, DWORD
    /// cbHash)`: more than 256 bytes are `E_INVALIDARG` (inferred).
    fn HashData(data: Ptr, size: u32, out: Ptr, count: u32) -> u32 {
        if data == 0 || out == 0 || count > 256 {
            return hr::E_INVALIDARG;
        }
        hash_to(GuestSlice::new(GuestPtr::<u8>::new(data), size as usize).iter(), out, count);
        hr::S_OK
    }
}
