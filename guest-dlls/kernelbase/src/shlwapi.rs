//! shlwapi's `Path*` helpers (`api-ms-win-core-shlwapi-legacy-l1-1-0`,
//! M9 Task 22, D325, D327): kernelbase's copy, which shlwapi.dll forwards
//! to. The rules are `shell::legacy`'s over the caller's own buffer; the A
//! forms are the same rules on bytes, without `\\?\` (D327). A NULL
//! argument is answered as run r2 measured, without a fault.

use guest_common::ptr;
use nt_types::Ptr;
use shell::legacy;
use shell::text::{Text, TextMut};

use crate::base;
use crate::imports::HeapBlock;
use crate::pathcch::G;

const FALSE: u32 = 0;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;

fn g(p: u64, wide: bool) -> G {
    G { p, wide }
}

fn addr(p: u64, wide: bool, i: Option<usize>) -> u64 {
    i.map_or(0, |i| g(p, wide).at_addr(i))
}

macro_rules! both {
    ($w:ident, $a:ident, |$p:ident, $wide:ident| $body:expr, $ret:ty) => {
        #[unsafe(no_mangle)]
        pub extern "system" fn $w($p: Ptr) -> $ret {
            let $p = nt_types::wide($p);
            let $wide = true;
            $body
        }
        #[unsafe(no_mangle)]
        pub extern "system" fn $a($p: Ptr) -> $ret {
            let $p = nt_types::wide($p);
            let $wide = false;
            $body
        }
    };
}

// `LPWSTR PathAddBackslash(LPWSTR pszPath)`
both!(
    PathAddBackslashW,
    PathAddBackslashA,
    |p, wide| if p == 0 { 0 } else { addr(p, wide, legacy::add_backslash(&mut g(p, wide))) },
    u64
);

// `LPWSTR PathRemoveBackslash(LPWSTR pszPath)`
both!(
    PathRemoveBackslashW,
    PathRemoveBackslashA,
    |p, wide| if p == 0 { 0 } else { addr(p, wide, Some(legacy::remove_backslash(&mut g(p, wide), wide))) },
    u64
);

// `void PathRemoveExtension(LPWSTR pszPath)`
both!(
    PathRemoveExtensionW,
    PathRemoveExtensionA,
    |p, wide| if p != 0 {
        legacy::remove_extension(&mut g(p, wide))
    },
    ()
);

// `BOOL PathRemoveFileSpec(LPWSTR pszPath)`
both!(
    PathRemoveFileSpecW,
    PathRemoveFileSpecA,
    |p, wide| (p != 0 && legacy::remove_file_spec(&mut g(p, wide), wide)) as u32,
    u32
);

// `BOOL PathStripToRoot(LPWSTR pszPath)`
both!(
    PathStripToRootW,
    PathStripToRootA,
    |p, wide| (p != 0 && legacy::strip_to_root(&mut g(p, wide), wide)) as u32,
    u32
);

// `void PathStripPath(LPWSTR pszPath)` (D962): the file name
// `PathFindFileName` finds, moved to the start; NULL does nothing
// (inferred).
both!(
    PathStripPathW,
    PathStripPathA,
    |p, wide| if p != 0 {
        legacy::strip_path(&mut g(p, wide))
    },
    ()
);

// `BOOL PathUnquoteSpaces(LPWSTR lpsz)`
both!(
    PathUnquoteSpacesW,
    PathUnquoteSpacesA,
    |p, wide| (p != 0 && legacy::unquote_spaces(&mut g(p, wide))) as u32,
    u32
);

// `BOOL PathQuoteSpaces(LPWSTR lpsz)`
both!(PathQuoteSpacesW, PathQuoteSpacesA, |p, wide| (p != 0 && legacy::quote_spaces(&mut g(p, wide))) as u32, u32);

// `LPWSTR PathFindExtension(LPCWSTR pszPath)`
both!(
    PathFindExtensionW,
    PathFindExtensionA,
    |p, wide| if p == 0 { 0 } else { addr(p, wide, Some(legacy::find_extension(&g(p, wide)))) },
    u64
);

// `LPWSTR PathFindFileName(LPCWSTR pszPath)`
both!(
    PathFindFileNameW,
    PathFindFileNameA,
    |p, wide| if p == 0 { 0 } else { addr(p, wide, Some(legacy::find_file_name(&g(p, wide)))) },
    u64
);

// `LPWSTR PathSkipRoot(LPCWSTR pszPath)`
both!(
    PathSkipRootW,
    PathSkipRootA,
    |p, wide| if p == 0 { 0 } else { addr(p, wide, legacy::skip_root(&g(p, wide), wide)) },
    u64
);

// `int PathGetDriveNumber(LPCWSTR pszPath)`
both!(
    PathGetDriveNumberW,
    PathGetDriveNumberA,
    |p, wide| if p == 0 { -1 } else { legacy::drive_number(&g(p, wide), wide) },
    i32
);

// `BOOL PathIsRelative(LPCWSTR pszPath)`: NULL is relative (run r2).
both!(PathIsRelativeW, PathIsRelativeA, |p, wide| (p == 0 || legacy::is_relative(&g(p, wide))) as u32, u32);

// `BOOL PathIsRoot(LPCWSTR pszPath)`
both!(PathIsRootW, PathIsRootA, |p, wide| (p != 0 && legacy::is_root(&g(p, wide), wide)) as u32, u32);

// `BOOL PathIsUNC(LPCWSTR pszPath)`
both!(PathIsUNCW, PathIsUNCA, |p, wide| (p != 0 && legacy::is_unc(&g(p, wide), wide)) as u32, u32);

fn add_extension(p: u64, ext: u64, wide: bool) -> u32 {
    if p == 0 {
        return FALSE;
    }
    let e = (ext != 0).then(|| g(ext, wide));
    legacy::add_extension(&mut g(p, wide), e.as_ref()) as u32
}

/// `BOOL PathAddExtensionW(LPWSTR pszPath, LPCWSTR pszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathAddExtensionW(p: Ptr, ext: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let ext = nt_types::wide(ext);
    add_extension(p, ext, true)
}

/// `BOOL PathAddExtensionA(LPSTR pszPath, LPCSTR pszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathAddExtensionA(p: Ptr, ext: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let ext = nt_types::wide(ext);
    add_extension(p, ext, false)
}

fn rename_extension(p: u64, ext: u64, wide: bool) -> u32 {
    if p == 0 || ext == 0 {
        return FALSE;
    }
    legacy::rename_extension(&mut g(p, wide), &g(ext, wide)) as u32
}

/// `BOOL PathRenameExtensionW(LPWSTR pszPath, LPCWSTR pszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathRenameExtensionW(p: Ptr, ext: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let ext = nt_types::wide(ext);
    rename_extension(p, ext, true)
}

/// `BOOL PathRenameExtensionA(LPSTR pszPath, LPCSTR pszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathRenameExtensionA(p: Ptr, ext: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let ext = nt_types::wide(ext);
    rename_extension(p, ext, false)
}

fn append(p: u64, more: u64, wide: bool) -> u32 {
    if p == 0 || more == 0 {
        return FALSE;
    }
    // `more` may lie in the path's buffer: read a copy of it.
    let n = g(more, wide).len();
    let unit = if wide { 2 } else { 1 };
    let Some(b) = HeapBlock::new(unit * (n as u64 + 1)) else { return FALSE };
    ptr::copy(b.addr(), more, unit * (n as u64 + 1));
    legacy::append(&mut g(p, wide), Some(&g(b.addr(), wide)), wide) as u32
}

/// `BOOL PathAppendW(LPWSTR pszPath, LPCWSTR pszMore)`
#[unsafe(no_mangle)]
pub extern "system" fn PathAppendW(p: Ptr, more: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let more = nt_types::wide(more);
    append(p, more, true)
}

/// `BOOL PathAppendA(LPSTR pszPath, LPCSTR pszMore)`
#[unsafe(no_mangle)]
pub extern "system" fn PathAppendA(p: Ptr, more: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let more = nt_types::wide(more);
    append(p, more, false)
}

/// A heap copy of a guest string of either width.
pub(crate) fn copy_of(p: u64, wide: bool) -> Option<HeapBlock> {
    let n = g(p, wide).len();
    let unit = if wide { 2 } else { 1 };
    let b = HeapBlock::new(unit * (n as u64 + 1))?;
    ptr::copy(b.addr(), p, unit * (n as u64 + 1));
    Some(b)
}

fn canonicalize(dst: u64, src: u64, wide: bool) -> u32 {
    if dst == 0 || src == 0 {
        if dst != 0 {
            g(dst, wide).put(0, 0);
        }
        base::set_error(base::err::INVALID_PARAMETER);
        return FALSE;
    }
    let Some(c) = copy_of(src, wide) else { return FALSE };
    legacy::canonicalize(&mut g(dst, wide), &g(c.addr(), wide), wide) as u32
}

/// `BOOL PathCanonicalizeW(LPWSTR pszBuf, LPCWSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCanonicalizeW(dst: Ptr, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    canonicalize(dst, src, true)
}

/// `BOOL PathCanonicalizeA(LPSTR pszBuf, LPCSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCanonicalizeA(dst: Ptr, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    canonicalize(dst, src, false)
}

fn combine(dst: u64, a: u64, b: u64, wide: bool) -> u64 {
    if dst == 0 {
        return 0;
    }
    let ca = if a != 0 { copy_of(a, wide) } else { None };
    let cb = if b != 0 { copy_of(b, wide) } else { None };
    if (a != 0 && ca.is_none()) || (b != 0 && cb.is_none()) {
        return 0;
    }
    let ta = ca.as_ref().map(|c| g(c.addr(), wide));
    let tb = cb.as_ref().map(|c| g(c.addr(), wide));
    match legacy::combine(&mut g(dst, wide), ta.as_ref(), tb.as_ref(), wide) {
        Some(_) => dst,
        None => 0,
    }
}

/// `LPWSTR PathCombineW(LPWSTR pszDest, LPCWSTR pszDir, LPCWSTR pszFile)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCombineW(dst: Ptr, a: Ptr, b: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    combine(dst, a, b, true)
}

/// `LPSTR PathCombineA(LPSTR pszDest, LPCSTR pszDir, LPCSTR pszFile)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCombineA(dst: Ptr, a: Ptr, b: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    combine(dst, a, b, false)
}

/// The attributes of a path, or `INVALID_FILE_ATTRIBUTES` with the last
/// error set.
fn attributes(p: u64, wide: bool) -> u32 {
    if wide {
        crate::fileops::GetFileAttributesW(ptr::GuestPtr::new(p))
    } else {
        crate::fileops::GetFileAttributesA(ptr::GuestPtr::new(p))
    }
}

/// `BOOL PathFileExistsW(LPCWSTR pszPath)`: the last error is the
/// attribute query's on failure, untouched on success (run r2).
#[unsafe(no_mangle)]
pub extern "system" fn PathFileExistsW(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    file_exists(p, true)
}

/// `BOOL PathFileExistsA(LPCSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathFileExistsA(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    file_exists(p, false)
}

fn file_exists(p: u64, wide: bool) -> u32 {
    if p == 0 {
        return FALSE;
    }
    let saved = ptr::last_error();
    if attributes(p, wide) == INVALID_FILE_ATTRIBUTES {
        return FALSE;
    }
    ptr::set_last_error(saved);
    1
}

guest_common::exports_aw! {
    /// `HRESULT UrlEscapeW(PCWSTR pszUrl, PWSTR pszEscaped, DWORD *pcchEscaped,
    /// DWORD dwFlags)` (`api-ms-win-core-url-l1-1-0`, D962): `shell::url`'s
    /// escaping. Learn's size protocol: with room for the result and its NUL,
    /// S_OK and the units written without the NUL; else `E_POINTER` and the
    /// units needed with the NUL, nothing written. A NULL pointer or a count
    /// of 0 is `E_INVALIDARG` (inferred). The output may be the URL's own
    /// buffer (Learn, Windows 8 and later), so the URL is read from a copy.
    /// The A form escapes bytes, or with `URL_ESCAPE_AS_UTF8` its characters
    /// (D1324).
    fn UrlEscapeA/UrlEscapeW(url: Ptr, escaped: Ptr, pcch: Ptr, flags: u32; wide) -> u32 {
        if url == 0 || escaped == 0 || pcch == 0 {
            return shell::hr::E_INVALIDARG;
        }
        let have = ptr::read_u32(pcch) as usize;
        if have == 0 {
            return shell::hr::E_INVALIDARG;
        }
        let utf8 = flags & shell::url::URL_ESCAPE_AS_UTF8 != 0;
        let (from, _w) = match crate::shl_path::widened(url, wide || !utf8) {
            Some(w) => w,
            None => return shell::hr::E_OUTOFMEMORY,
        };
        let from_wide = wide || utf8;
        let Some(c) = copy_of(from, from_wide) else { return shell::hr::E_OUTOFMEMORY };
        let src = g(c.addr(), from_wide);
        let need = shell::url::escape(&src, flags, |_| {});
        if need >= have {
            ptr::write_u32(pcch, need.saturating_add(1).min(u32::MAX as usize) as u32);
            return shell::hr::E_POINTER;
        }
        let mut dst = g(escaped, wide);
        let mut i = 0;
        shell::url::escape(&src, flags, |u| {
            dst.put(i, u);
            i += 1;
        });
        dst.put(need, 0);
        ptr::write_u32(pcch, need as u32);
        shell::hr::S_OK
    }
}
