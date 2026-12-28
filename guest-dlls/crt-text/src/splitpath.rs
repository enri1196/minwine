//! `_splitpath`, `_makepath` and their forms (D780, D865, D893, moved here
//! from ucrtbase by D1328): `crt::splitpath` finds the components; this module
//! reads the guest's path and writes the buffers.

use crt::secure::{EINVAL, ERANGE};
use crt::splitpath::{self, Split};
use guest_common::ptr::GuestPtr;

use crate::mbcs::ismbstrail_in;
use crate::unit::Unit;
use crate::{Crt, errno, invalid};

/// The path's components.
fn split_path<U: Unit>(path: GuestPtr<U>) -> Split {
    splitpath::split_by(U::length(path), |i| path.add(i).read().code().into())
}

fn write_parts<U: Unit>(path: GuestPtr<U>, s: &Split, out: [GuestPtr<U>; 4]) {
    for (dst, (a, b)) in out.into_iter().zip([s.drive, s.dir, s.fname, s.ext]) {
        if dst.is_null() {
            continue;
        }
        for i in a..b {
            dst.add(i - a).write(path.add(i).read());
        }
        dst.add(b - a).write(U::NUL);
    }
}

/// `_splitpath_s` and `_wsplitpath_s`: the buffers and their sizes.
pub fn split_s<U: Unit>(st: impl Crt, path: GuestPtr<U>, bufs: [(GuestPtr<U>, usize); 4]) -> i32 {
    let given = bufs.map(|(p, n)| (!p.is_null(), n));
    if path.is_null() || !splitpath::arguments_ok(given) {
        return invalid::fail_in(st, EINVAL);
    }
    let s = split_path(path);
    if !splitpath::fits(&s, given) {
        // Learn: every buffer is cleared, errno is ERANGE.
        for (p, _) in bufs {
            if !p.is_null() {
                p.write(U::NUL);
            }
        }
        errno::set_in(st, ERANGE);
        return ERANGE;
    }
    write_parts(path, &s, bufs.map(|(p, _)| p));
    0
}

/// `_splitpath` and `_wsplitpath`; a buffer may be NULL.
pub fn split_unbounded<U: Unit>(st: impl Crt, path: GuestPtr<U>, out: [GuestPtr<U>; 4]) {
    if path.is_null() {
        invalid::fail_in(st, ());
        return;
    }
    write_parts(path, &split_path(path), out);
}

/// `_makepath_s` and `_wmakepath_s` (D893).
pub fn makepath_s_at<U: Unit>(st: impl Crt, path: GuestPtr<U>, size: usize, parts: [GuestPtr<U>; 4]) -> i32 {
    if path.is_null() || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let mut lens = parts.map(|p| if p.is_null() { 0 } else { U::length(p) });
    let (dir, len) = (parts[1], lens[1]);
    // The second byte of a character is no separator, though it be a `\` (native run C26).
    if !U::WIDE && len != 0 && ismbstrail_in(st, dir.cast(), dir.add(len - 1).cast(), GuestPtr::null()) != 0 {
        lens[1] += 1;
    }
    let made = splitpath::make_by(
        lens,
        |k, i| if (k, i) == (1, len) { b'\\'.into() } else { parts[k].add(i).read().code().into() },
        size,
        // The parts are read once for the length and once for the text: one that
        // changes in between can need a separator more.
        |i, u| {
            if i < size {
                path.add(i).write(U::of(u as u16));
            }
        },
    );
    if made.is_none() {
        path.write(U::NUL);
        return invalid::fail_with(st, ERANGE, ERANGE);
    }
    0
}
