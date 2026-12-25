//! `_splitpath`, `_makepath` and their forms (D780, D865, D893, moved here
//! from ucrtbase by D1328): `crt::splitpath` finds the components; this module
//! reads the guest's path and writes the buffers, in `unit`-byte units.

use crt::secure::{EINVAL, ERANGE};
use crt::splitpath::{self, Split};
use guest_common::ptr::{self, GuestPtr};

use crate::{Crt, errno, invalid};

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

/// `_splitpath_s` and `_wsplitpath_s`: the buffers and their sizes.
pub fn split_s(st: impl Crt, path: u64, bufs: [(u64, u64); 4], unit: u64) -> i32 {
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

/// `_splitpath` and `_wsplitpath`; a buffer may be 0.
pub fn split_unbounded(st: impl Crt, path: u64, out: [u64; 4], unit: u64) {
    if path == 0 {
        invalid::fail_in(st, ());
        return;
    }
    write_parts(path, &split_path(path, unit), out, unit);
}

/// `_makepath_s` and `_wmakepath_s` in `unit`-byte units (D893).
pub fn makepath_s_at(st: impl Crt, path: u64, size: u64, parts: [u64; 4], unit: u64) -> i32 {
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
