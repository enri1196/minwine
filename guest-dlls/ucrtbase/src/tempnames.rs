//! `tmpnam`, `_tempnam` and their wide forms (D1271), over the names
//! [`crate::stdio::next_tmpnam`] makes (D893, D897) and the application's
//! environment.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

use crt_text::names::{tmpnam_s_at, widen_in};

use crate::errno::{self, EINVAL, Ptd, State};
use crate::heap;
use crate::imports::{GetFileAttributesW, WideCharToMultiByte};

/// `L_tmpnam`, `_MAX_PATH`: what a caller's buffer holds.
const ROOM: usize = 260;

/// `char *tmpnam(char *str)` (Learn "_wtempnam, _tempnam, _wtmpnam, tmpnam"):
/// `tmpnam_s`'s next name in `str`, `L_tmpnam` characters, or in the
/// thread's own buffer for NULL; NULL when no name can be made.
#[unsafe(no_mangle)]
pub extern "C" fn tmpnam(str: Ptr) -> u64 {
    tmpnam_at(nt_types::wide(str), false)
}

/// `wchar_t *_wtmpnam(wchar_t *str)`: see [`tmpnam`].
#[unsafe(no_mangle)]
pub extern "C" fn _wtmpnam(str: Ptr) -> u64 {
    tmpnam_at(nt_types::wide(str), true)
}

fn tmpnam_at(str: u64, wide: bool) -> u64 {
    let out = match (str, wide) {
        (0, false) => field!(errno::ptd(), Ptd.tmpnam).addr(),
        (0, true) => field!(errno::ptd(), Ptd.wtmpnam).addr(),
        (s, _) => s,
    };
    if tmpnam_s_at(State::App, out, ROOM as u64, wide) == 0 { out } else { 0 }
}

const INVALID_ATTRIBUTES: u32 = u32::MAX;
const DIRECTORY: u32 = 0x10;

/// Is the NUL-terminated `path` a directory?
fn is_directory(path: u64) -> bool {
    let a = GetFileAttributesW(path);
    a != INVALID_ATTRIBUTES && a & DIRECTORY != 0
}

/// `char *_tempnam(const char *dir, const char *prefix)`: see [`tempnam_w`].
#[unsafe(no_mangle)]
pub extern "C" fn _tempnam(dir: Ptr, prefix: Ptr) -> u64 {
    let (dir, prefix) = (nt_types::wide(dir), nt_types::wide(prefix));
    // NULL stays NULL.
    let widen = |s: u64| if s == 0 { Some(0) } else { Some(widen_in(State::App, s)).filter(|&w| w != 0) };
    let Some(d) = widen(dir) else { return 0 };
    let Some(p) = widen(prefix) else {
        heap::release(d);
        return 0;
    };
    let name = tempnam_w(d, p);
    heap::release(d);
    heap::release(p);
    if name == 0 {
        return 0;
    }
    let cp = crate::locale::file_codepage_in(State::App);
    let need = WideCharToMultiByte(cp, 0, name, -1, 0, 0, 0, 0);
    let out = if need > 0 { heap::alloc(need as u64, false) } else { 0 };
    if out != 0 {
        WideCharToMultiByte(cp, 0, name, -1, out, need, 0, 0);
    }
    heap::release(name);
    out
}

/// `wchar_t *_wtempnam(const wchar_t *dir, const wchar_t *prefix)`: see
/// [`tempnam_w`].
#[unsafe(no_mangle)]
pub extern "C" fn _wtempnam(dir: Ptr, prefix: Ptr) -> u64 {
    tempnam_w(nt_types::wide(dir), nt_types::wide(prefix))
}

/// A `malloc` block with a name no file has: the directory, a backslash, the
/// prefix and a number. Learn's rules give the directory: the one the `TMP`
/// variable names if it exists, else `dir` if it does; when both name
/// directories that do not exist the call fails (`EINVAL`, inferred).
/// Otherwise it is "the current working directory", for which the name
/// starts with a backslash, as `stdio.h`'s `_P_tmpdir` (inferred from Learn's
/// `\fname21`, D1272). The number counts up from 1 in one sequence for the
/// process, the names of files skipped (inferred: Learn says only that it is
/// sequential).
fn tempnam_w(dir: u64, prefix: u64) -> u64 {
    const TMP: [u16; 4] = [b'T' as u16, b'M' as u16, b'P' as u16, 0];
    const ROOT: [u16; 2] = [b'\\' as u16, 0];
    let tmp = crate::startup::wgetenv_in(State::App, TMP.as_ptr() as u64);
    let dir = match [tmp, dir].into_iter().find(|&d| d != 0 && is_directory(d)) {
        Some(d) => d,
        None if tmp != 0 && dir != 0 => {
            errno::set_in(State::App, EINVAL);
            return 0;
        }
        None => ROOT.as_ptr() as u64,
    };
    let (d, p) = (ptr::wcslen(dir), if prefix == 0 { 0 } else { ptr::wcslen(prefix) });
    // A backslash, ten digits and the NUL.
    let room = d + p + 12;
    let name = heap::alloc(2 * room as u64, false);
    if name == 0 {
        return 0;
    }
    let out = GuestPtr::<u16>::new(name);
    ptr::copy(name, dir, 2 * d as u64);
    let mut n = d;
    if d == 0 || !matches!(out.add(d - 1).read(), 0x5c | 0x2f) {
        out.add(n).write(b'\\'.into());
        n += 1;
    }
    ptr::copy(out.add(n).addr(), prefix, 2 * p as u64);
    n += p;
    for _ in 0..i32::MAX {
        let (digits, first) = crt::fileinfo::decimal(NUMBER.fetch_add(1, core::sync::atomic::Ordering::Relaxed));
        for (i, &c) in digits[first..].iter().enumerate() {
            out.add(n + i).write(c.into());
        }
        out.add(n + digits.len() - first).write(0);
        if GetFileAttributesW(name) == INVALID_ATTRIBUTES {
            return name;
        }
    }
    heap::release(name);
    errno::set_in(State::App, EINVAL);
    0
}

/// `_tempnam`'s next number.
static NUMBER: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);
