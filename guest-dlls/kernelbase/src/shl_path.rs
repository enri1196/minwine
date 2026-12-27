//! shlwapi's newer path helpers (`api-ms-win-downlevel-shlwapi-l1-1-0`, M11,
//! D1324): kernelbase's copy, which shlwapi.dll forwards to. The rules are
//! `shell::paths`'; a NULL path is no path (inferred).

use alloc::vec::Vec;

use guest_common::ptr;
use guest_common::{exports, exports_aw};
use nt_types::narrow;
use shell::text::{Text, TextMut};
use shell::{hr, matchspec, paths};

use crate::base::{self, Wide};
use crate::imports::ProcessHeap;
use crate::pathcch::G;
use crate::shl_str::{fold, g};

const FALSE: u32 = 0;

/// An argument in UTF-16: its own text, or a copy of an ANSI one.
pub(crate) fn widened(p: u64, wide: bool) -> Option<(u64, Option<Wide>)> {
    if wide {
        return Some((p, None));
    }
    let w = Wide::from_ansi(p)?;
    Some((w.ptr(), Some(w)))
}

/// `text` with its terminator at `dst` when it fits in `cch` characters:
/// their count without it.
pub(crate) fn put_whole(text: &[u16], dst: u64, cch: usize, wide: bool) -> Option<usize> {
    let src = text.as_ptr() as u64;
    let n = if wide { base::copy_wide(src, text.len(), dst, cch) } else { base::to_ansi(src, text.len(), dst, cch) };
    (dst != 0 && n < cch).then_some(n)
}

/// The text a function with `GetFullPathName`'s size protocol writes.
fn sized(call: impl Fn(u32, u64) -> u32) -> Option<Vec<u16, ProcessHeap>> {
    let mut size = paths::MAX_PATH as u32;
    loop {
        let mut v = base::zeros::<u16>(size as usize)?;
        let n = call(size, v.as_mut_ptr() as u64);
        if n < size {
            v.truncate(n as usize);
            return (n > 0).then_some(v);
        }
        size = n + 1;
    }
}

/// The environment variable `name`, if it is set to something.
fn environment(name: &str) -> Option<Vec<u16, ProcessHeap>> {
    let mut z = base::zeros::<u16>(name.len() + 1)?;
    z.iter_mut().zip(name.bytes()).for_each(|(u, b)| *u = u16::from(b));
    sized(|size, buf| crate::env::GetEnvironmentVariableW(narrow(z.as_ptr() as u64), narrow(buf), size))
}

/// The variables of Learn's table that name a folder, longest match first,
/// then in this order (inferred).
const FOLDERS: [&str; 6] = ["ALLUSERSPROFILE", "APPDATA", "ProgramFiles", "SystemRoot", "SystemDrive", "USERPROFILE"];

/// `path` with its first folders as an environment string; `None` when no
/// variable's value begins it.
fn unexpand(path: &G) -> Option<Vec<u16, ProcessHeap>> {
    let up = fold(true);
    let mut best: Option<(usize, usize, &str)> = None;
    for name in FOLDERS {
        let Some(value) = environment(name) else { continue };
        if let Some(n) = paths::env_prefix(path, &value[..], up)
            && best.is_none_or(|(_, b, _)| n > b)
        {
            best = Some((0, n, name));
        }
    }
    // The system's name is a server's: `\\name\share` (inferred).
    if best.is_none() && path.at(0) == 0x5C && path.at(1) == 0x5C {
        let name = environment("COMPUTERNAME")?;
        let server = G::w(path.at_addr(2));
        best = paths::env_prefix(&server, &name[..], up).map(|n| (2, n + 2, "COMPUTERNAME"));
    }
    let (start, end, name) = best?;
    let mut out = Vec::new_in(ProcessHeap::new());
    out.try_reserve(path.len() - end + start + name.len() + 2).ok()?;
    out.extend((0..start).map(|i| path.at(i)));
    out.push(u16::from(b'%'));
    out.extend(name.bytes().map(u16::from));
    out.push(u16::from(b'%'));
    out.extend((end..path.len()).map(|i| path.at(i)));
    Some(out)
}

fn char_type(c: u16) -> u32 {
    paths::char_type(c)
}

exports_aw! {
    /// `int PathCommonPrefix(PCTSTR pszFile1, PCTSTR pszFile2, PTSTR
    /// achPath)`: "set to NULL" without one (Learn) is an empty string.
    fn PathCommonPrefixA/PathCommonPrefixW(a: Ptr, b: Ptr, out: Ptr; wide) -> i32 {
        let n = if a == 0 || b == 0 { 0 } else { paths::common_prefix(&g(a, wide), &g(b, wide), fold(wide)) };
        if out != 0 {
            let n = n.min(paths::MAX_PATH - 1);
            let mut o = g(out, wide);
            (0..n).for_each(|i| o.put(i, g(a, wide).at(i)));
            o.put(n, 0);
        }
        n as i32
    }
    /// `BOOL PathIsPrefix(PCTSTR pszPrefix, PCTSTR pszPath)`
    fn PathIsPrefixA/PathIsPrefixW(prefix: Ptr, path: Ptr; wide) -> u32 {
        u32::from(prefix != 0 && path != 0 && paths::is_prefix(&g(prefix, wide), &g(path, wide), fold(wide)))
    }
    /// `BOOL PathIsSameRoot(PCTSTR pszPath1, PCTSTR pszPath2)`
    fn PathIsSameRootA/PathIsSameRootW(a: Ptr, b: Ptr; wide) -> u32 {
        u32::from(a != 0 && b != 0 && paths::is_same_root(&g(a, wide), &g(b, wide), wide, fold(wide)))
    }
    /// `BOOL PathRelativePathTo(PTSTR pszPath, PCTSTR pszFrom, DWORD
    /// dwAttrFrom, PCTSTR pszTo, DWORD dwAttrTo)`: `dwAttrTo` changes nothing.
    /// A result longer than `MAX_PATH` fails (inferred).
    fn PathRelativePathToA/PathRelativePathToW(out: Ptr, from: Ptr, from_attr: u32, to: Ptr, _to_attr: u32; wide) -> u32 {
        const DIRECTORY: u32 = 0x10;
        if out == 0 {
            return FALSE;
        }
        let mut o = g(out, wide);
        if from == 0 || to == 0 {
            o.put(0, 0);
            return FALSE;
        }
        let Some(target) = crate::shlwapi::copy_of(to, wide) else { return FALSE };
        let Some(start) = crate::shlwapi::copy_of(from, wide) else { return FALSE };
        let (from, to) = (g(start.addr(), wide), g(target.addr(), wide));
        let mut n = 0;
        if let Some(units) = paths::relative(&from, from_attr & DIRECTORY != 0, &to, fold(wide)) {
            for u in units {
                if n + 1 >= paths::MAX_PATH {
                    n = 0;
                    break;
                }
                o.put(n, u);
                n += 1;
            }
        }
        o.put(n, 0);
        u32::from(n > 0)
    }
    /// `PTSTR PathFindNextComponent(PCTSTR pszPath)`
    fn PathFindNextComponentA/PathFindNextComponentW(p: Ptr; wide) -> u64 {
        if p == 0 {
            return 0;
        }
        paths::next_component(&g(p, wide)).map_or(0, |i| g(p, wide).at_addr(i))
    }
    /// `PTSTR PathGetArgs(PCTSTR pszPath)`
    fn PathGetArgsA/PathGetArgsW(p: Ptr; wide) -> u64 {
        if p == 0 { 0 } else { g(p, wide).at_addr(paths::args(&g(p, wide))) }
    }
    /// `BOOL PathIsFileSpec(PCTSTR pszPath)`
    fn PathIsFileSpecA/PathIsFileSpecW(p: Ptr; wide) -> u32 {
        u32::from(p != 0 && paths::is_file_spec(&g(p, wide)))
    }
    /// `BOOL PathIsLFNFileSpec(PCTSTR pszName)`
    fn PathIsLFNFileSpecA/PathIsLFNFileSpecW(p: Ptr; wide) -> u32 {
        u32::from(p != 0 && paths::is_long_name(&g(p, wide)))
    }
    /// `BOOL PathIsUNCServer(PCTSTR pszPath)`
    fn PathIsUNCServerA/PathIsUNCServerW(p: Ptr; wide) -> u32 {
        u32::from(p != 0 && paths::unc_parts(&g(p, wide)) == Some(1))
    }
    /// `BOOL PathIsUNCServerShare(PCTSTR pszPath)`
    fn PathIsUNCServerShareA/PathIsUNCServerShareW(p: Ptr; wide) -> u32 {
        u32::from(p != 0 && paths::unc_parts(&g(p, wide)) == Some(2))
    }
    /// `int PathParseIconLocation(PTSTR pszIconFile)`
    fn PathParseIconLocationA/PathParseIconLocationW(p: Ptr; wide) -> i32 {
        if p == 0 { 0 } else { paths::icon_location(&mut g(p, wide)) }
    }
    /// `HRESULT PathMatchSpecEx(PCTSTR pszFile, PCTSTR pszSpec, DWORD
    /// dwFlags)`: an unknown flag, or a NULL string, is `E_INVALIDARG`
    /// (inferred).
    fn PathMatchSpecExA/PathMatchSpecExW(file: Ptr, spec: Ptr, flags: u32; wide) -> u32 {
        if file == 0 || spec == 0 || flags & !(matchspec::PMSF_MULTIPLE | matchspec::PMSF_DONT_STRIP_SPACES) != 0 {
            return hr::E_INVALIDARG;
        }
        let (Some((file, _f)), Some((spec, _s))) = (widened(file, wide), widened(spec, wide)) else {
            return hr::E_OUTOFMEMORY;
        };
        if matchspec::match_spec(&G::w(file), &G::w(spec), flags) { hr::S_OK } else { hr::S_FALSE }
    }
    /// `BOOL PathSearchAndQualify(PCTSTR pszPath, PTSTR pszBuf, UINT cchBuf)`:
    /// a name alone is searched for as `SearchPath` does, and anything not
    /// found that way gets its full path (inferred; Learn only says that the
    /// buffer receives "the path to be referenced"). FALSE when it does not
    /// fit.
    fn PathSearchAndQualifyA/PathSearchAndQualifyW(p: Ptr, buf: Ptr, cch: u32; wide) -> u32 {
        if p == 0 || buf == 0 {
            return FALSE;
        }
        let Some((path, _w)) = widened(p, wide) else { return FALSE };
        if paths::is_file_spec(&G::w(path))
            && !G::w(path).is_empty()
            && let Some(found) = sized(|size, out| crate::fileops::SearchPathW(0, narrow(path), 0, size, narrow(out), 0))
        {
            return u32::from(put_whole(&found, buf, cch as usize, wide).is_some());
        }
        let full = sized(|size, out| crate::fileops::GetFullPathNameW(narrow(path), size, narrow(out), 0));
        u32::from(full.is_some_and(|f| put_whole(&f, buf, cch as usize, wide).is_some()))
    }
    /// `BOOL PathUnExpandEnvStrings(PCTSTR pszPath, PTSTR pszBuf, UINT
    /// cchBuf)`: without a folder to replace, or room, the buffer is left
    /// alone (inferred).
    fn PathUnExpandEnvStringsA/PathUnExpandEnvStringsW(p: Ptr, buf: Ptr, cch: u32; wide) -> u32 {
        if p == 0 || buf == 0 {
            return FALSE;
        }
        let saved = ptr::last_error();
        let Some((path, _w)) = widened(p, wide) else { return FALSE };
        let text = unexpand(&G::w(path));
        // Variables that are not set are no error of the caller's.
        ptr::set_last_error(saved);
        u32::from(text.is_some_and(|t| put_whole(&t, buf, cch as usize, wide).is_some()))
    }
}

exports! {
    /// `UINT PathGetCharTypeW(WCHAR ch)`
    fn PathGetCharTypeW(c: u16) -> u32 { char_type(c) }
    /// `UINT PathGetCharTypeA(UCHAR ch)`
    fn PathGetCharTypeA(c: u8) -> u32 { char_type(u16::from(c)) }
}
