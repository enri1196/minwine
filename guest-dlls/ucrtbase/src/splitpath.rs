//! `_splitpath_s`, `_wsplitpath_s`, `_splitpath` and `_wsplitpath` (M10,
//! D780): `crt::splitpath` finds the components; this module reads the
//! guest's path and writes the buffers. The narrow forms split bytes: the
//! separators, colon and dot are ASCII, and minwine's ANSI code page has no
//! double-byte characters whose trail byte could be one (D107). Each `_o_`
//! twin runs the same core on the OS CRT state (D154, D887).

use crt::secure::{EINVAL, ERANGE};
use crt::splitpath::{self, Split};
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, State};
use crate::invalid;

fn unit_at(s: u64, i: usize, unit: u64) -> u32 {
    if unit == 2 {
        u32::from(GuestPtr::<u16>::new(s).add(i).read())
    } else {
        u32::from(GuestPtr::<u8>::new(s).add(i).read())
    }
}

fn put(dst: u64, i: usize, v: u32, unit: u64) {
    if unit == 2 {
        GuestPtr::<u16>::new(dst).add(i).write(v as u16)
    } else {
        GuestPtr::<u8>::new(dst).add(i).write(v as u8)
    }
}

/// The path's components.
fn split_path(path: u64, unit: u64) -> Split {
    let n = if unit == 2 { ptr::wcslen(path) } else { ptr::strlen(path) };
    splitpath::split_by(n, |i| unit_at(path, i, unit))
}

fn write_parts(path: u64, s: &Split, out: [u64; 4], unit: u64) {
    for (&dst, (a, b)) in out.iter().zip([s.drive, s.dir, s.fname, s.ext]) {
        if dst == 0 {
            continue;
        }
        for i in a..b {
            put(dst, i - a, unit_at(path, i, unit), unit);
        }
        put(dst, b - a, 0, unit);
    }
}

fn split_s(st: State, path: u64, bufs: [(u64, u64); 4], unit: u64) -> i32 {
    let given = bufs.map(|(p, n)| (p != 0, n as usize));
    if path == 0 || !splitpath::arguments_ok(given) {
        return invalid::fail_in(st, EINVAL);
    }
    let s = split_path(path, unit);
    if !splitpath::fits(&s, given) {
        // Learn: every buffer is cleared, errno is ERANGE.
        for (p, _) in bufs {
            if p != 0 {
                put(p, 0, 0, unit);
            }
        }
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    write_parts(path, &s, bufs.map(|(p, _)| p), unit);
    0
}

fn split_unbounded(st: State, path: u64, out: [u64; 4], unit: u64) {
    if path == 0 {
        invalid::fail_in(st, ());
        return;
    }
    write_parts(path, &split_path(path, unit), out, unit);
}

/// `errno_t _splitpath_s(const char *path, char *drive, size_t
/// driveNumberOfElements, char *dir, size_t dirNumberOfElements, char
/// *fname, size_t nameNumberOfElements, char *ext, size_t
/// extNumberOfElements)`: Learn's error table; a buffer too small clears
/// them all and is ERANGE (Learn: no handler).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _splitpath_s(path: u64, d: u64, dn: u64, r: u64, rn: u64, f: u64, fne: u64, e: u64, en: u64) -> i32 {
    split_s(State::App, path, [(d, dn), (r, rn), (f, fne), (e, en)], 1)
}

/// `_splitpath_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _o__splitpath_s(
    path: u64,
    d: u64,
    dn: u64,
    r: u64,
    rn: u64,
    f: u64,
    fne: u64,
    e: u64,
    en: u64,
) -> i32 {
    split_s(State::Os, path, [(d, dn), (r, rn), (f, fne), (e, en)], 1)
}

/// `errno_t _wsplitpath_s(...)`: as `_splitpath_s`, in UTF-16 units.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _wsplitpath_s(path: u64, d: u64, dn: u64, r: u64, rn: u64, f: u64, fne: u64, e: u64, en: u64) -> i32 {
    split_s(State::App, path, [(d, dn), (r, rn), (f, fne), (e, en)], 2)
}

/// `_wsplitpath_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _o__wsplitpath_s(
    path: u64,
    d: u64,
    dn: u64,
    r: u64,
    rn: u64,
    f: u64,
    fne: u64,
    e: u64,
    en: u64,
) -> i32 {
    split_s(State::Os, path, [(d, dn), (r, rn), (f, fne), (e, en)], 2)
}

fn splitpath_in(st: State, path: u64, d: u64, r: u64, f: u64, e: u64) {
    split_unbounded(st, path, [d, r, f, e], 1)
}

fn wsplitpath_in(st: State, path: u64, d: u64, r: u64, f: u64, e: u64) {
    split_unbounded(st, path, [d, r, f, e], 2)
}

twin! {
    /// `void _splitpath(const char *path, char *drive, char *dir, char *fname,
    /// char *ext)`: each buffer may be NULL; sizes are the caller's
    /// (`_MAX_DRIVE` and so on). A NULL path is the invalid parameter (Learn).
    _splitpath, _o__splitpath => splitpath_in(path: u64, d: u64, r: u64, f: u64, e: u64)
}

twin! {
    /// `void _wsplitpath(...)`: as `_splitpath`, in UTF-16 units.
    _wsplitpath, _o__wsplitpath => wsplitpath_in(path: u64, d: u64, r: u64, f: u64, e: u64)
}

/// `errno_t _wmakepath_s(wchar_t *path, size_t sizeInWords, const wchar_t
/// *drive, const wchar_t *dir, const wchar_t *fname, const wchar_t *ext)`
/// (D865): `crt::splitpath::make_by`'s path. Learn's table: a NULL path or
/// a size of 0 is `EINVAL` through the handler, the buffer unchanged; each
/// component may be NULL. A path too long for the buffer is `ERANGE`
/// through the handler with an empty string left (inferred, as the other
/// `_s` functions treat a destination too small).
#[unsafe(no_mangle)]
pub extern "C" fn _wmakepath_s(path: u64, size: u64, drive: u64, dir: u64, fname: u64, ext: u64) -> i32 {
    wmakepath_s_in(State::App, path, size, drive, dir, fname, ext)
}

/// `_wmakepath_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
pub extern "C" fn _o__wmakepath_s(path: u64, size: u64, drive: u64, dir: u64, fname: u64, ext: u64) -> i32 {
    wmakepath_s_in(State::Os, path, size, drive, dir, fname, ext)
}

#[allow(clippy::too_many_arguments)]
fn wmakepath_s_in(st: State, path: u64, size: u64, drive: u64, dir: u64, fname: u64, ext: u64) -> i32 {
    if path == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let parts = [drive, dir, fname, ext];
    let lens = parts.map(|p| if p == 0 { 0 } else { ptr::wcslen(p) });
    let made = splitpath::make_by(
        lens,
        |k, i| unit_at(parts[k], i, 2),
        usize::try_from(size).unwrap_or(usize::MAX),
        |i, u| put(path, i, u, 2),
    );
    if made.is_none() {
        put(path, 0, 0, 2);
        invalid::parameter_for(st);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    0
}
