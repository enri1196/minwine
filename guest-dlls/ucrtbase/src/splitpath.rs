//! `_splitpath_s`, `_wsplitpath_s`, `_splitpath` and `_wsplitpath` (M10,
//! D780): `crt::splitpath` finds the components; this module reads the
//! guest's path and writes the buffers. The narrow forms split bytes: the
//! separators, colon and dot are ASCII, and minwine's ANSI code page has no
//! double-byte characters whose trail byte could be one (D107). Each `_o_`
//! twin runs the same core on the OS CRT state (D154, D887).

use crt::secure::{EINVAL, ERANGE};
use crt::splitpath::{self, Split};
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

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
pub extern "C" fn _splitpath_s(path: Ptr, d: Ptr, dn: Ptr, r: Ptr, rn: Ptr, f: Ptr, fne: Ptr, e: Ptr, en: Ptr) -> i32 {
    let path = nt_types::wide(path);
    let d = nt_types::wide(d);
    let dn = nt_types::wide(dn);
    let r = nt_types::wide(r);
    let rn = nt_types::wide(rn);
    let f = nt_types::wide(f);
    let fne = nt_types::wide(fne);
    let e = nt_types::wide(e);
    let en = nt_types::wide(en);
    split_s(State::App, path, [(d, dn), (r, rn), (f, fne), (e, en)], 1)
}

/// `_splitpath_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _o__splitpath_s(
    path: Ptr,
    d: Ptr,
    dn: Ptr,
    r: Ptr,
    rn: Ptr,
    f: Ptr,
    fne: Ptr,
    e: Ptr,
    en: Ptr,
) -> i32 {
    let path = nt_types::wide(path);
    let d = nt_types::wide(d);
    let dn = nt_types::wide(dn);
    let r = nt_types::wide(r);
    let rn = nt_types::wide(rn);
    let f = nt_types::wide(f);
    let fne = nt_types::wide(fne);
    let e = nt_types::wide(e);
    let en = nt_types::wide(en);
    split_s(State::Os, path, [(d, dn), (r, rn), (f, fne), (e, en)], 1)
}

/// `errno_t _wsplitpath_s(...)`: as `_splitpath_s`, in UTF-16 units.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _wsplitpath_s(path: Ptr, d: Ptr, dn: Ptr, r: Ptr, rn: Ptr, f: Ptr, fne: Ptr, e: Ptr, en: Ptr) -> i32 {
    let path = nt_types::wide(path);
    let d = nt_types::wide(d);
    let dn = nt_types::wide(dn);
    let r = nt_types::wide(r);
    let rn = nt_types::wide(rn);
    let f = nt_types::wide(f);
    let fne = nt_types::wide(fne);
    let e = nt_types::wide(e);
    let en = nt_types::wide(en);
    split_s(State::App, path, [(d, dn), (r, rn), (f, fne), (e, en)], 2)
}

/// `_wsplitpath_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _o__wsplitpath_s(
    path: Ptr,
    d: Ptr,
    dn: Ptr,
    r: Ptr,
    rn: Ptr,
    f: Ptr,
    fne: Ptr,
    e: Ptr,
    en: Ptr,
) -> i32 {
    let path = nt_types::wide(path);
    let d = nt_types::wide(d);
    let dn = nt_types::wide(dn);
    let r = nt_types::wide(r);
    let rn = nt_types::wide(rn);
    let f = nt_types::wide(f);
    let fne = nt_types::wide(fne);
    let e = nt_types::wide(e);
    let en = nt_types::wide(en);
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
    _splitpath, _o__splitpath => splitpath_in(path: Ptr, d: Ptr, r: Ptr, f: Ptr, e: Ptr)
}

twin! {
    /// `void _wsplitpath(...)`: as `_splitpath`, in UTF-16 units.
    _wsplitpath, _o__wsplitpath => wsplitpath_in(path: Ptr, d: Ptr, r: Ptr, f: Ptr, e: Ptr)
}

/// `errno_t _wmakepath_s(wchar_t *path, size_t sizeInWords, const wchar_t
/// *drive, const wchar_t *dir, const wchar_t *fname, const wchar_t *ext)`
/// (D865): `crt::splitpath::make_by`'s path. Learn's table: a NULL path or
/// a size of 0 is `EINVAL` through the handler, the buffer unchanged; each
/// component may be NULL. A path too long for the buffer is `ERANGE`
/// through the handler with an empty string left (inferred, as the other
/// `_s` functions treat a destination too small).
#[unsafe(no_mangle)]
pub extern "C" fn _wmakepath_s(path: Ptr, size: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) -> i32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let drive = nt_types::wide(drive);
    let dir = nt_types::wide(dir);
    let fname = nt_types::wide(fname);
    let ext = nt_types::wide(ext);
    wmakepath_s_in(State::App, path, size, drive, dir, fname, ext)
}

/// `_wmakepath_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
pub extern "C" fn _o__wmakepath_s(path: Ptr, size: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) -> i32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let drive = nt_types::wide(drive);
    let dir = nt_types::wide(dir);
    let fname = nt_types::wide(fname);
    let ext = nt_types::wide(ext);
    wmakepath_s_in(State::Os, path, size, drive, dir, fname, ext)
}

#[allow(clippy::too_many_arguments)]
fn wmakepath_s_in(st: State, path: u64, size: u64, drive: u64, dir: u64, fname: u64, ext: u64) -> i32 {
    makepath_s_at(st, path, size, [drive, dir, fname, ext], 2)
}

/// [`wmakepath_s_in`] in `unit`-byte units (D893: `_makepath_s` is the
/// same in bytes).
fn makepath_s_at(st: State, path: u64, size: u64, parts: [u64; 4], unit: u64) -> i32 {
    if path == 0 || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let lens = parts.map(|p| match p {
        0 => 0,
        p if unit == 2 => ptr::wcslen(p),
        p => ptr::strlen(p),
    });
    let made = splitpath::make_by(
        lens,
        |k, i| unit_at(parts[k], i, unit),
        usize::try_from(size).unwrap_or(usize::MAX),
        |i, u| put(path, i, u, unit),
    );
    if made.is_none() {
        put(path, 0, 0, unit);
        invalid::parameter_for(st);
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    0
}

/// `errno_t _makepath_s(char *path, size_t sizeInBytes, const char *drive,
/// const char *dir, const char *fname, const char *ext)` (D893): as
/// `_wmakepath_s`, in bytes (Learn "_makepath_s, _wmakepath_s").
#[unsafe(no_mangle)]
pub extern "C" fn _makepath_s(path: Ptr, size: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) -> i32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let drive = nt_types::wide(drive);
    let dir = nt_types::wide(dir);
    let fname = nt_types::wide(fname);
    let ext = nt_types::wide(ext);
    makepath_s_at(State::App, path, size, [drive, dir, fname, ext], 1)
}

/// `_makepath_s`'s OS-mode twin (D893): errno and the handler of the OS
/// state.
#[unsafe(no_mangle)]
pub extern "C" fn _o__makepath_s(path: Ptr, size: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) -> i32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let drive = nt_types::wide(drive);
    let dir = nt_types::wide(dir);
    let fname = nt_types::wide(fname);
    let ext = nt_types::wide(ext);
    makepath_s_at(State::Os, path, size, [drive, dir, fname, ext], 1)
}

/// `_makepath` and `_wmakepath` (D893, Learn "_makepath, _wmakepath"): the
/// `_s` form with no bound on `path`, which the caller sized (`_MAX_PATH`);
/// a NULL `path` is an invalid parameter.
fn makepath_in(st: State, path: u64, drive: u64, dir: u64, fname: u64, ext: u64) {
    makepath_s_at(st, path, u64::MAX, [drive, dir, fname, ext], 1);
}

fn wmakepath_in(st: State, path: u64, drive: u64, dir: u64, fname: u64, ext: u64) {
    makepath_s_at(st, path, u64::MAX, [drive, dir, fname, ext], 2);
}

twin! {
    /// `void _makepath(char *path, const char *drive, const char *dir, const
    /// char *fname, const char *ext)`: see [`makepath_in`].
    _makepath, _o__makepath => makepath_in(path: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr)
}

twin! {
    /// `void _wmakepath(wchar_t *path, const wchar_t *drive, const wchar_t
    /// *dir, const wchar_t *fname, const wchar_t *ext)`
    _wmakepath, _o__wmakepath => wmakepath_in(path: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr)
}
