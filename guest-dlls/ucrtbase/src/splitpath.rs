//! `_splitpath_s`, `_wsplitpath_s`, `_splitpath` and `_wsplitpath` (M10,
//! D780): `crt::splitpath` finds the components; this module reads the
//! guest's path and writes the buffers. The narrow forms split bytes: the
//! separators, colon and dot are ASCII, and minwine's ANSI code page has no
//! double-byte characters whose trail byte could be one (D107). Each `_o_`
//! twin runs the same core on the OS CRT state (D154, D887).

use guest_common::ptr::GuestPtr;

use crt_text::splitpath::{makepath_s_at, split_s, split_unbounded};
use crt_text::unit::Unit;

use crate::errno::State;

/// `errno_t _splitpath_s(const char *path, char *drive, size_t
/// driveNumberOfElements, char *dir, size_t dirNumberOfElements, char
/// *fname, size_t nameNumberOfElements, char *ext, size_t
/// extNumberOfElements)`: Learn's error table; a buffer too small clears
/// them all and is ERANGE (Learn: no handler).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _splitpath_s(
    path: GuestPtr<u8>,
    d: GuestPtr<u8>,
    dn: usize,
    r: GuestPtr<u8>,
    rn: usize,
    f: GuestPtr<u8>,
    fne: usize,
    e: GuestPtr<u8>,
    en: usize,
) -> i32 {
    split_s(State::App, path, [(d, dn), (r, rn), (f, fne), (e, en)])
}

/// `_splitpath_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _o__splitpath_s(
    path: GuestPtr<u8>,
    d: GuestPtr<u8>,
    dn: usize,
    r: GuestPtr<u8>,
    rn: usize,
    f: GuestPtr<u8>,
    fne: usize,
    e: GuestPtr<u8>,
    en: usize,
) -> i32 {
    split_s(State::Os, path, [(d, dn), (r, rn), (f, fne), (e, en)])
}

/// `errno_t _wsplitpath_s(...)`: as `_splitpath_s`, in UTF-16 units.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _wsplitpath_s(
    path: GuestPtr<u16>,
    d: GuestPtr<u16>,
    dn: usize,
    r: GuestPtr<u16>,
    rn: usize,
    f: GuestPtr<u16>,
    fne: usize,
    e: GuestPtr<u16>,
    en: usize,
) -> i32 {
    split_s(State::App, path, [(d, dn), (r, rn), (f, fne), (e, en)])
}

/// `_wsplitpath_s`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _o__wsplitpath_s(
    path: GuestPtr<u16>,
    d: GuestPtr<u16>,
    dn: usize,
    r: GuestPtr<u16>,
    rn: usize,
    f: GuestPtr<u16>,
    fne: usize,
    e: GuestPtr<u16>,
    en: usize,
) -> i32 {
    split_s(State::Os, path, [(d, dn), (r, rn), (f, fne), (e, en)])
}

fn splitpath_in<U: Unit>(st: State, path: GuestPtr<U>, d: GuestPtr<U>, r: GuestPtr<U>, f: GuestPtr<U>, e: GuestPtr<U>) {
    split_unbounded(st, path, [d, r, f, e])
}

twin! {
    /// `void _splitpath(const char *path, char *drive, char *dir, char *fname,
    /// char *ext)`: each buffer may be NULL; sizes are the caller's
    /// (`_MAX_DRIVE` and so on). A NULL path is the invalid parameter (Learn).
    _splitpath, _o__splitpath => splitpath_in(path: GuestPtr<u8>, d: GuestPtr<u8>, r: GuestPtr<u8>, f: GuestPtr<u8>, e: GuestPtr<u8>)
}

twin! {
    /// `void _wsplitpath(...)`: as `_splitpath`, in UTF-16 units.
    _wsplitpath, _o__wsplitpath => splitpath_in(path: GuestPtr<u16>, d: GuestPtr<u16>, r: GuestPtr<u16>, f: GuestPtr<u16>, e: GuestPtr<u16>)
}

twin! {
    /// `errno_t _wmakepath_s(wchar_t *path, size_t sizeInWords, const wchar_t
    /// *drive, const wchar_t *dir, const wchar_t *fname, const wchar_t *ext)`
    /// (D865): `crt::splitpath::make_by`'s path. Learn's table: a NULL path or
    /// a size of 0 is `EINVAL` through the handler, the buffer unchanged; each
    /// component may be NULL. A path too long for the buffer is `ERANGE`
    /// through the handler with an empty string left (inferred, as the other
    /// `_s` functions treat a destination too small).
    _wmakepath_s, _o__wmakepath_s => makepath_s_in(path: GuestPtr<u16>, size: usize, drive: GuestPtr<u16>, dir: GuestPtr<u16>, fname: GuestPtr<u16>, ext: GuestPtr<u16>) -> i32
}

twin! {
    /// `errno_t _makepath_s(char *path, size_t sizeInBytes, const char *drive,
    /// const char *dir, const char *fname, const char *ext)` (D893): as
    /// `_wmakepath_s`, in bytes (Learn "_makepath_s, _wmakepath_s").
    _makepath_s, _o__makepath_s => makepath_s_in(path: GuestPtr<u8>, size: usize, drive: GuestPtr<u8>, dir: GuestPtr<u8>, fname: GuestPtr<u8>, ext: GuestPtr<u8>) -> i32
}

fn makepath_s_in<U: Unit>(
    st: State,
    path: GuestPtr<U>,
    size: usize,
    drive: GuestPtr<U>,
    dir: GuestPtr<U>,
    fname: GuestPtr<U>,
    ext: GuestPtr<U>,
) -> i32 {
    makepath_s_at(st, path, size, [drive, dir, fname, ext])
}

/// `_makepath` and `_wmakepath` (D893, Learn "_makepath, _wmakepath"): the
/// `_s` form with no bound on `path`, which the caller sized (`_MAX_PATH`);
/// a NULL `path` is an invalid parameter.
fn makepath_in<U: Unit>(
    st: State,
    path: GuestPtr<U>,
    drive: GuestPtr<U>,
    dir: GuestPtr<U>,
    fname: GuestPtr<U>,
    ext: GuestPtr<U>,
) {
    makepath_s_at(st, path, usize::MAX, [drive, dir, fname, ext]);
}

twin! {
    /// `void _makepath(char *path, const char *drive, const char *dir, const
    /// char *fname, const char *ext)`: see [`makepath_in`].
    _makepath, _o__makepath => makepath_in(path: GuestPtr<u8>, drive: GuestPtr<u8>, dir: GuestPtr<u8>, fname: GuestPtr<u8>, ext: GuestPtr<u8>)
}

twin! {
    /// `void _wmakepath(wchar_t *path, const wchar_t *drive, const wchar_t
    /// *dir, const wchar_t *fname, const wchar_t *ext)`
    _wmakepath, _o__wmakepath => makepath_in(path: GuestPtr<u16>, drive: GuestPtr<u16>, dir: GuestPtr<u16>, fname: GuestPtr<u16>, ext: GuestPtr<u16>)
}
