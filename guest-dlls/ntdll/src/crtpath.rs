//! ntdll's `_splitpath`, `_splitpath_s`, `_wsplitpath_s`, `_makepath_s`
//! and `_wmakepath_s` (M11, D1271) over `crt::splitpath`, by Learn's error
//! tables (D780, D865).

use crt::cstring::{self, Char, Mem};
use crt::secure::{EINVAL, ERANGE};
use crt::splitpath::{self, Split};
use nt_types::{Ptr, wide};

use crate::crtmem::Guest;

fn split<C: Char>(path: u64) -> Split {
    splitpath::split_by(cstring::len::<C>(&Guest, path), |i| Guest.get::<C>(path, i).into())
}

/// Each component into its buffer, where there is one.
fn store<C: Char>(path: u64, s: &Split, buffers: [u64; 4]) {
    for (d, (from, to)) in buffers.into_iter().zip([s.drive, s.dir, s.fname, s.ext]) {
        if d == 0 {
            continue;
        }
        for i in from..to {
            let c: C = Guest.get(path, i);
            Guest.put(d, i - from, c);
        }
        Guest.put(d, to - from, C::from_u32(0));
    }
}

/// The `_s` forms, `buffers` with their sizes: a NULL path or a buffer
/// given without a size (or the reverse) is `EINVAL`; when one is too
/// small, all are emptied and the result is `ERANGE`.
fn split_s<C: Char>(path: Ptr, buffers: [(Ptr, Ptr); 4]) -> i32 {
    let path = wide(path);
    let given = buffers.map(|(p, n)| (p != 0, n as usize));
    if path == 0 || !splitpath::arguments_ok(given) {
        return EINVAL;
    }
    let s = split::<C>(path);
    let at = buffers.map(|(p, _)| wide(p));
    if !splitpath::fits(&s, given) {
        for d in at.into_iter().filter(|&d| d != 0) {
            Guest.put(d, 0, C::from_u32(0));
        }
        return ERANGE;
    }
    store::<C>(path, &s, at);
    0
}

/// `void _splitpath(const char *path, char *drive, char *dir, char *fname,
/// char *ext)`: each buffer may be NULL.
#[unsafe(no_mangle)]
pub extern "C" fn _splitpath(path: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) {
    let path = wide(path);
    if path != 0 {
        store::<u8>(path, &split::<u8>(path), [drive, dir, fname, ext].map(wide));
    }
}

/// `errno_t _splitpath_s(const char *path, char *drive, size_t driveSize,
/// char *dir, size_t dirSize, char *fname, size_t nameSize, char *ext,
/// size_t extSize)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _splitpath_s(path: Ptr, d: Ptr, dn: Ptr, r: Ptr, rn: Ptr, f: Ptr, fnn: Ptr, e: Ptr, en: Ptr) -> i32 {
    split_s::<u8>(path, [(d, dn), (r, rn), (f, fnn), (e, en)])
}

/// `errno_t _wsplitpath_s(...)`: as [`_splitpath_s`], in UTF-16 units.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn _wsplitpath_s(path: Ptr, d: Ptr, dn: Ptr, r: Ptr, rn: Ptr, f: Ptr, fnn: Ptr, e: Ptr, en: Ptr) -> i32 {
    split_s::<u16>(path, [(d, dn), (r, rn), (f, fnn), (e, en)])
}

/// A NULL path or a size of 0 is `EINVAL`; a path too long is `ERANGE`,
/// the buffer emptied.
fn make_s<C: Char>(path: Ptr, size: Ptr, parts: [Ptr; 4]) -> i32 {
    let (path, parts) = (wide(path), parts.map(wide));
    if path == 0 || size == 0 {
        return EINVAL;
    }
    let made = splitpath::make_by(
        parts.map(|p| if p == 0 { 0 } else { cstring::len::<C>(&Guest, p) }),
        |k, i| Guest.get::<C>(parts[k], i).into(),
        size as usize,
        |i, u| Guest.put(path, i, C::from_u32(u)),
    );
    if made.is_none() {
        Guest.put(path, 0, C::from_u32(0));
        return ERANGE;
    }
    0
}

/// `errno_t _makepath_s(char *path, size_t size, const char *drive, const
/// char *dir, const char *fname, const char *ext)`
#[unsafe(no_mangle)]
pub extern "C" fn _makepath_s(path: Ptr, size: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) -> i32 {
    make_s::<u8>(path, size, [drive, dir, fname, ext])
}

/// `errno_t _wmakepath_s(...)`: as [`_makepath_s`], in UTF-16 units.
#[unsafe(no_mangle)]
pub extern "C" fn _wmakepath_s(path: Ptr, size: Ptr, drive: Ptr, dir: Ptr, fname: Ptr, ext: Ptr) -> i32 {
    make_s::<u16>(path, size, [drive, dir, fname, ext])
}
