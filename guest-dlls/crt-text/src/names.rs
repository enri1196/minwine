//! Names of files and directories (D105, D182, D893, moved here from ucrtbase
//! by D1328): narrow names in the file code page of the calling runtime's
//! locale, current directories, temporary names and `_searchenv`, over
//! kernelbase's wide functions. An OS error goes through the runtime's
//! [`Crt::os_error`].

use core::sync::atomic::{AtomicU32, Ordering};

use crt::abi::Diskfree;
use crt::fileinfo;
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EACCES, EEXIST, EINVAL, ENOENT, ENOMEM, ERANGE};
use crate::imports::*;
use crate::locale::file_codepage_in;
use crate::{Crt, heap, invalid};

const INVALID_ATTRIBUTES: u32 = u32::MAX;

/// `MAX_PATH`, the size `_fullpath` allocates when given no buffer.
pub const MAX_PATH: u64 = 260;

/// The narrow name at `path` in UTF-16, in a heap block the caller frees, or 0:
/// the file code page of `st`'s locale, a
/// failure recorded in `st` (D888, D890).
pub fn widen_in(st: impl Crt, path: u64) -> u64 {
    let cp = file_codepage_in(st);
    let n = MultiByteToWideChar(cp, 0, path, -1, 0, 0);
    if n <= 0 {
        st.os_error(GetLastError());
        return 0;
    }
    let w = heap::alloc_in(st, 2 * n as u64, false);
    if w != 0 {
        MultiByteToWideChar(cp, 0, path, -1, w, n);
    }
    w
}

/// Run `f` on the wide form of the narrow name `path` ([`widen_in`]).
pub fn with_wide_in<T>(st: impl Crt, path: u64, fail: T, f: impl FnOnce(u64) -> T) -> T {
    let w = widen_in(st, path);
    if w == 0 {
        return fail;
    }
    let r = f(w);
    st.free(w);
    r
}

/// 0 if the call succeeded, else -1 with the OS error recorded in `st`.
pub fn os(st: impl Crt, ok: u32) -> i32 {
    if ok != 0 {
        0
    } else {
        st.os_error(GetLastError());
        -1
    }
}

/// A wide string from `get(n, buffer)`, a Win32 "fill this buffer or say
/// how big it must be" call, in a heap block the caller frees; a failure is
/// recorded in `st`.
pub fn wide_result(st: impl Crt, get: impl Fn(u32, u64) -> u32) -> Option<u64> {
    let mut size = MAX_PATH as u32;
    loop {
        let w = heap::alloc_in(st, 2 * u64::from(size), false);
        if w == 0 {
            return None;
        }
        let n = get(size, w);
        if n == 0 {
            st.free(w);
            st.os_error(GetLastError());
            return None;
        }
        if n < size {
            return Some(w);
        }
        st.free(w);
        size = n + 1;
    }
}

pub fn getdrive_in(st: impl Crt) -> i32 {
    let Some(cwd) = wide_result(st, GetCurrentDirectoryW) else { return 0 };
    let c = ptr::read_u16(cwd) as u8;
    let d = if GuestPtr::<u16>::new(cwd).add(1).read() == u16::from(b':') && c.is_ascii_alphabetic() {
        i32::from(c.to_ascii_uppercase() - b'A') + 1
    } else {
        0
    };
    st.free(cwd);
    d
}

/// `ERROR_INVALID_DRIVE`.
const ERROR_INVALID_DRIVE: u32 = 15;

/// `_chdrive` (D893, Learn "_chdrive"): drive 1 to 26 (A: to Z:) becomes
/// the current drive, its own current directory the current directory
/// (`SetCurrentDirectoryW("X:")`); 0 or -1. Any other drive is an invalid
/// parameter with `EACCES` and `_doserrno` `ERROR_INVALID_DRIVE`.
pub fn chdrive_in(st: impl Crt, drive: i32) -> i32 {
    if !(1..=26).contains(&drive) {
        invalid::parameter_for(st);
        st.doserrno().write(ERROR_INVALID_DRIVE);
        errno::set_in(st, EACCES);
        return -1;
    }
    let name = [u16::from(b'A') + drive as u16 - 1, u16::from(b':'), 0];
    os(st, SetCurrentDirectoryW(name.as_ptr() as u64))
}

const ERROR_INVALID_PARAMETER: u32 = 87;

/// `_getdiskfree` (D893, Learn "_getdiskfree"): drive 0 (the current one)
/// or 1 to 26; the clusters and sector sizes `GetDiskFreeSpaceW` gives, 0;
/// else the operating system's error, recorded in `_doserrno` and `errno`.
/// A NULL `driveinfo` or a drive above 26 is an invalid parameter
/// returning `EINVAL`, in msvcrt `ERROR_INVALID_PARAMETER` (native run
/// 52106714478, D1418).
pub fn getdiskfree_in<S: Crt>(st: S, drive: u32, out: u64) -> u32 {
    if out == 0 || drive > 26 {
        return invalid::fail_in(st, if S::LEGACY_TEXT { ERROR_INVALID_PARAMETER } else { EINVAL as u32 });
    }
    let root = [u16::from(b'A') + drive as u16 - 1, u16::from(b':'), u16::from(b'\\'), 0];
    let at = if drive == 0 { 0 } else { root.as_ptr() as u64 };
    let mut d = Diskfree::default();
    if GetDiskFreeSpaceW(
        at,
        ptr::addr_of(&mut d.sectors_per_cluster),
        ptr::addr_of(&mut d.bytes_per_sector),
        ptr::addr_of(&mut d.avail_clusters),
        ptr::addr_of(&mut d.total_clusters),
    ) == 0
    {
        let e = GetLastError();
        st.os_error(e);
        return e;
    }
    GuestPtr::<Diskfree>::new(out).write(d);
    0
}

/// The wide directory `dir` (a heap block, freed here) into `buffer`, or a
/// new block of at least `maxlen` units if `buffer` is NULL; `ERANGE` when
/// it does not fit (`_wgetcwd`, `_wgetdcwd`).
pub fn wide_dir_into(st: impl Crt, buffer: u64, maxlen: i32, dir: Option<u64>) -> u64 {
    let Some(cwd) = dir else { return 0 };
    let n = ptr::wcslen(cwd) as u64 + 1;
    let r = if buffer == 0 {
        let size = n.max(maxlen.max(0) as u64);
        let p = heap::alloc_in(st, 2 * size, false);
        if p == 0 {
            errno::set_in(st, ENOMEM);
        } else {
            ptr::copy(p, cwd, 2 * n);
        }
        p
    } else if n > maxlen as u64 {
        errno::set_in(st, ERANGE);
        0
    } else {
        ptr::copy(buffer, cwd, 2 * n);
        buffer
    };
    st.free(cwd);
    r
}

/// The wide directory `dir` (a heap block, freed here) converted with the
/// file code page of `st`'s locale into `buffer`, or a new block of at
/// least `maxlen` bytes if `buffer` is NULL; `ERANGE` when it does not fit
/// (`_getcwd`, `_getdcwd`).
pub fn narrow_dir_into(st: impl Crt, buffer: u64, maxlen: i32, dir: Option<u64>) -> u64 {
    let Some(cwd) = dir else { return 0 };
    let cp = file_codepage_in(st);
    let need = WideCharToMultiByte(cp, 0, cwd, -1, 0, 0, 0, 0);
    let r = if need <= 0 {
        st.os_error(GetLastError());
        0
    } else if buffer == 0 {
        let p = heap::alloc_in(st, (need as u64).max(maxlen.max(0) as u64), false);
        if p != 0 {
            WideCharToMultiByte(cp, 0, cwd, -1, p, need, 0, 0);
        }
        p
    } else if need > maxlen {
        errno::set_in(st, ERANGE);
        0
    } else {
        WideCharToMultiByte(cp, 0, cwd, -1, buffer, need, 0, 0);
        buffer
    };
    st.free(cwd);
    r
}

/// `GetDriveTypeW`'s `DRIVE_NO_ROOT_DIR`: no such drive.
const DRIVE_NO_ROOT_DIR: u32 = 1;

/// The current directory of `drive` (0 the current drive's) as a wide heap
/// block, or `None` with the failure reported in `st` (`_wgetdcwd`,
/// `_getdcwd`): a drive outside A: to Z: or one that does not exist is an
/// invalid parameter with `EACCES`.
pub fn drive_dir(st: impl Crt, drive: i32) -> Option<u64> {
    if drive == 0 {
        return wide_result(st, GetCurrentDirectoryW);
    }
    let letter = if (1..=26).contains(&drive) { u16::from(b'A') + drive as u16 - 1 } else { 0 };
    let root = [letter, u16::from(b':'), u16::from(b'\\'), 0];
    if letter == 0 || GetDriveTypeW(root.as_ptr() as u64) <= DRIVE_NO_ROOT_DIR {
        invalid::parameter_for(st);
        errno::set_in(st, EACCES);
        return None;
    }
    let name = [letter, u16::from(b':'), u16::from(b'.'), 0];
    wide_result(st, |n, b| GetFullPathNameW(name.as_ptr() as u64, n, b, 0))
}

/// `wchar_t *_wgetcwd(wchar_t *buffer, int maxlen)`: with a NULL buffer, a
/// new block of at least `maxlen` units the caller frees; `ERANGE` when the
/// directory does not fit.
pub fn wgetcwd_in(st: impl Crt, buffer: u64, maxlen: i32) -> u64 {
    if buffer != 0 && maxlen <= 0 {
        return invalid::fail_in(st, 0);
    }
    wide_dir_into(st, buffer, maxlen, wide_result(st, GetCurrentDirectoryW))
}

/// `char *_getcwd(char *buffer, int maxlen)` (D892): `_wgetcwd` with the
/// directory converted as every narrow name is (the file code page of the
/// state's locale, D888, D890); `maxlen` counts bytes.
pub fn getcwd_in(st: impl Crt, buffer: u64, maxlen: i32) -> u64 {
    if buffer != 0 && maxlen <= 0 {
        return invalid::fail_in(st, 0);
    }
    narrow_dir_into(st, buffer, maxlen, wide_result(st, GetCurrentDirectoryW))
}

/// `wchar_t *_wgetdcwd(int drive, wchar_t *buffer, int maxlen)` (D892): the
/// current directory of `drive` (A: is 1, 0 the current drive's, which is
/// `_wgetcwd`). A drive outside A: to Z: or one that does not exist is an
/// invalid parameter with `EACCES` (Learn "_getdcwd, _wgetdcwd"); the rest
/// as `_wgetcwd`, but in msvcrt a buffer of 0 is one too small, `ERANGE` (native
/// run 52106714478 for the narrow form, D1418). The directory is
/// `GetFullPathNameW` of "X:.".
pub fn wgetdcwd_in<S: Crt>(st: S, drive: i32, buffer: u64, maxlen: i32) -> u64 {
    if buffer != 0 && maxlen < i32::from(!S::LEGACY_TEXT) {
        return invalid::fail_in(st, 0);
    }
    wide_dir_into(st, buffer, maxlen, drive_dir(st, drive))
}

/// `_getdcwd` (D893): `_wgetdcwd` with the directory converted as
/// `_getcwd`'s; `maxlen` counts bytes.
pub fn getdcwd_in<S: Crt>(st: S, drive: i32, buffer: u64, maxlen: i32) -> u64 {
    if buffer != 0 && maxlen < i32::from(!S::LEGACY_TEXT) {
        return invalid::fail_in(st, 0);
    }
    narrow_dir_into(st, buffer, maxlen, drive_dir(st, drive))
}

/// `_mktemp_s` on a narrow or (`wide`) UTF-16 template, `size` in its
/// units (D893: `_wmktemp_s`, Learn "_mktemp_s, _wmktemp_s").
pub fn mktemp_at(st: impl Crt, template: u64, size: u64, wide: bool) -> i32 {
    if template == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let unit = |i: usize| -> u16 {
        if wide {
            GuestPtr::<u16>::new(template).add(i).read()
        } else {
            u16::from(GuestPtr::<u8>::new(template).add(i).read())
        }
    };
    let put = |i: usize, c: u8| {
        if wide {
            GuestPtr::<u16>::new(template).add(i).write(u16::from(c));
        } else {
            GuestPtr::<u8>::new(template).add(i).write(c);
        }
    };
    let mut len = 0u64;
    while len < size && unit(len as usize) != 0 {
        len += 1;
    }
    let tail = len.saturating_sub(fileinfo::MKTEMP_XS as u64) as usize;
    let xs = (tail..len as usize).filter(|&i| unit(i) == u16::from(b'X')).count();
    let Some(at) = fileinfo::mktemp_template(len, size, xs) else {
        if size != 0 {
            put(0, 0);
        }
        return invalid::fail_in(st, EINVAL);
    };
    for (i, d) in fileinfo::mktemp_digits(GetCurrentThreadId()).into_iter().enumerate() {
        put(at + 1 + i, d);
    }
    let saved = errno::get_in(st);
    for letter in b'a'..=b'z' {
        put(at, letter);
        let taken = if wide {
            GetFileAttributesW(template) != INVALID_ATTRIBUTES
        } else {
            with_wide_in(st, template, false, |w| GetFileAttributesW(w) != INVALID_ATTRIBUTES)
        };
        if !taken {
            errno::set_in(st, saved);
            return 0;
        }
    }
    put(0, 0);
    errno::set_in(st, EEXIST);
    EEXIST
}

/// `_mktemp` and `_wmktemp` (D893, Learn "_mktemp, _wmktemp"): the `_s`
/// form over the template's own length; the template, or NULL (a bad form
/// `EINVAL`, all 26 names taken `EEXIST` with an empty template). The
/// invalid-parameter handler runs where the `_s` form runs it (inferred:
/// Learn names no handler).
pub fn mktemp_plain(st: impl Crt, template: u64, wide: bool) -> u64 {
    let size = match template {
        0 => 0,
        t if wide => ptr::wcslen(t) as u64 + 1,
        t => ptr::strlen(t) as u64 + 1,
    };
    if mktemp_at(st, template, size, wide) == 0 { template } else { 0 }
}

/// `tmpnam_s`'s and `_wtmpnam_s`'s counters, the next suffix each tries:
/// one per width, each shared by the plain function and its twin (D897,
/// r3 `tmpnam-*-twin-after-plain continues`, `-plain-after-twin
/// after-twin`, `tmpnam-wide-first-counter-minus-narrow-last -4`).
static TMPNAM: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

/// `n` in base 32, digits `0`-`9` and `a`-`v`, into `out` from `at`;
/// returns the end.
fn base32(mut n: u32, out: &mut [u16], at: usize) -> usize {
    let mut d = [0u16; 7];
    let mut k = 0;
    loop {
        let v = (n % 32) as u8;
        d[k] = u16::from(if v < 10 { b'0' + v } else { b'a' + v - 10 });
        k += 1;
        n /= 32;
        if n == 0 {
            break;
        }
    }
    for i in 0..k {
        out[at + i] = d[k - 1 - i];
    }
    at + k
}

/// The next name `tmpnam_s` (`wide` false) or `_wtmpnam_s` gives, in `out`
/// (NUL-terminated), its length; `None` when the temporary directory cannot
/// be read. The name is the directory `GetTempPathW` gives (Learn
/// "tmpnam_s": "unique in the designated Windows temporary directory
/// returned by GetTempPathW"), then [`crt::fileinfo::tmpnam_stem`]'s four
/// characters, a dot and the width's counter in base 32 from 0 (D897, r3
/// `form=class:a9aa.9`, `counter=0` first); names that exist are skipped.
///
/// With [`Crt::LEGACY_NAMES`] the directory is the headers' `P_tmpdir`, a `\\`,
/// and the first name has no number (Learn: "after the first call to tmpnam, a
/// file extension of sequential numbers"); the four characters are ucrtbase's
/// (inferred).
fn next_tmpnam<S: Crt>(out: &mut [u16; 300], wide: bool) -> Option<usize> {
    let n = if S::LEGACY_NAMES {
        out[0] = u16::from(b'\\');
        1
    } else {
        GetTempPathW(260, ptr::addr_of(out)) as usize
    };
    if n == 0 || n >= 260 {
        return None;
    }
    let stem = crt::fileinfo::tmpnam_stem(GetCurrentProcessId(), wide);
    for (i, &c) in stem.iter().enumerate() {
        out[n + i] = u16::from(c);
    }
    let dot = n + stem.len();
    out[dot] = u16::from(b'.');
    loop {
        let k = TMPNAM[usize::from(wide)].fetch_add(1, Ordering::Relaxed);
        let end = if S::LEGACY_NAMES && k == 0 { dot + 1 } else { base32(k, out, dot + 1) };
        out[end] = 0;
        if GetFileAttributesW(ptr::addr_of(out)) == u32::MAX {
            return Some(end);
        }
    }
}

/// `tmpnam_s` and `_wtmpnam_s` (D893, Learn "tmpnam_s, _wtmpnam_s") in CRT
/// state `st`: a NULL `str` is an invalid parameter (`EINVAL`); a buffer
/// too small for the name is `ERANGE`, the buffer unchanged and no handler
/// (Learn's table names no handler for it; inferred). The narrow name is
/// in the file code page of `st`'s locale. The twins share the plain
/// functions' counters (D897).
pub fn tmpnam_s_at<S: Crt>(st: S, str: u64, size: u64, wide: bool) -> i32 {
    if str == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let mut name = [0u16; 300];
    let Some(len) = next_tmpnam::<S>(&mut name, wide) else {
        st.os_error(GetLastError());
        return errno::get_in(st);
    };
    if wide {
        if len as u64 + 1 > size {
            errno::set_in(st, errno::ERANGE);
            return errno::ERANGE;
        }
        ptr::copy(str, ptr::addr_of(&mut name), 2 * (len as u64 + 1));
        return 0;
    }
    let cp = file_codepage_in(st);
    let need = WideCharToMultiByte(cp, 0, ptr::addr_of(&mut name), -1, 0, 0, 0, 0);
    if need <= 0 || need as u64 > size {
        errno::set_in(st, errno::ERANGE);
        return errno::ERANGE;
    }
    WideCharToMultiByte(cp, 0, ptr::addr_of(&mut name), -1, str, need, 0, 0);
    0
}

/// The longest path `_searchenv` composes, in UTF-16 units.
const SEARCH_MAX: usize = 1024;

/// What a search for a file found.
enum Search {
    /// The path, its length without the terminator in the buffer.
    Found(usize),
    /// Not in the current directory, and the variable is not defined.
    NoVariable,
    NotFound,
}

/// Look for the wide name `file` (D893, Learn "_searchenv_s"): first in
/// the current directory (its full path), then in each `;`-separated
/// directory of the wide list `dirs` (that directory, a `\` when it has no
/// separator at its end, and the name). `dirs` is 0 when the variable is
/// not defined.
fn search_wide(file: u64, dirs: u64, out: &mut [u16; SEARCH_MAX]) -> Search {
    let at = ptr::addr_of(out);
    let n = GetFullPathNameW(file, SEARCH_MAX as u32, at, 0) as usize;
    if n > 0 && n < SEARCH_MAX && GetFileAttributesW(at) != INVALID_ATTRIBUTES {
        return Search::Found(n);
    }
    if dirs == 0 {
        return Search::NoVariable;
    }
    let flen = ptr::wcslen(file);
    let list = GuestPtr::<u16>::new(dirs);
    let mut i = 0usize;
    loop {
        let start = i;
        while !matches!(list.add(i).read(), 0 | 0x3b) {
            i += 1;
        }
        let end = i;
        if end > start {
            let last = list.add(end - 1).read();
            let sep = usize::from(last != u16::from(b'\\') && last != u16::from(b'/'));
            let len = end - start + sep + flen;
            if len < SEARCH_MAX {
                for k in start..end {
                    out[k - start] = list.add(k).read();
                }
                if sep == 1 {
                    out[end - start] = u16::from(b'\\');
                }
                for k in 0..flen {
                    out[end - start + sep + k] = GuestPtr::<u16>::new(file).add(k).read();
                }
                out[len] = 0;
                if GetFileAttributesW(at) != INVALID_ATTRIBUTES {
                    return Search::Found(len);
                }
            }
        }
        if list.add(i).read() == 0 {
            return Search::NotFound;
        }
        i += 1;
    }
}

/// `_searchenv_s` and `_wsearchenv_s` in `st` (D893, Learn "_searchenv_s,
/// _wsearchenv_s"). A NULL `pathname` or `filename`, or a size of 0, is an
/// invalid parameter (`EINVAL`, the buffer unchanged). An empty `filename`
/// is `ENOENT`. `value` is the variable's, of `file`'s width; 0, one that is
/// not defined, leaves `pathname` unchanged and returns 0 (Learn), but in msvcrt
/// is a file found nowhere (native run 52106714478, D1418). A file found nowhere
/// leaves an empty string and returns `ENOENT` (inferred: Learn says only
/// the empty string). A path too long for `pathname` leaves an empty
/// string and is `ERANGE` through the handler (inferred, as `_wmakepath_s`).
/// Narrow names convert with the file code page of `st`'s locale (D890).
pub fn searchenv_s_at<S: Crt>(st: S, file: u64, value: impl FnOnce() -> u64, path: u64, size: u64, wide: bool) -> i32 {
    if path == 0 || file == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let empty = |p: u64| if wide { ptr::write_u16(p, 0) } else { ptr::write_u8(p, 0) };
    if (if wide { u32::from(ptr::read_u16(file)) } else { u32::from(ptr::read_u8(file)) }) == 0 {
        empty(path);
        errno::set_in(st, ENOENT);
        return ENOENT;
    }
    let value = value();
    let mut out = [0u16; SEARCH_MAX];
    let found = if wide {
        search_wide(file, value, &mut out)
    } else {
        with_wide_in(st, file, None, |wf| {
            Some(if value == 0 {
                search_wide(wf, 0, &mut out)
            } else {
                with_wide_in(st, value, None, |wv| Some(search_wide(wf, wv, &mut out)))?
            })
        })
        .unwrap_or(Search::NotFound)
    };
    let n = match found {
        Search::Found(n) => n,
        Search::NoVariable if !S::LEGACY_TEXT => return 0,
        Search::NoVariable | Search::NotFound => {
            empty(path);
            errno::set_in(st, ENOENT);
            return ENOENT;
        }
    };
    let fits = if wide {
        if (n as u64) < size {
            ptr::copy(path, ptr::addr_of(&mut out), 2 * (n as u64 + 1));
            true
        } else {
            false
        }
    } else {
        let cp = file_codepage_in(st);
        let cap = i32::try_from(size).unwrap_or(i32::MAX);
        WideCharToMultiByte(cp, 0, ptr::addr_of(&mut out), -1, path, cap, 0, 0) > 0
    };
    if !fits {
        empty(path);
        invalid::parameter_for(st);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    0
}
