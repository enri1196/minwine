//! A `struct _stat64` as the older `_stat*` structures (D892, D893, D897,
//! moved here from ucrtbase by D1328).

use crt::abi::{Stat32, Stat32i64, Stat64, Stat64i32};
use crt::fileinfo::time32;
use guest_common::ptr::{GuestPtr, Pod};

use crate::Crt;
use crate::errno::{self, EINVAL};

/// One of the structures that a `_stat*` function fills.
pub trait Status: Pod + Default {
    /// `full` as one of these at `buffer`: 0, or -1 with the error in `st`.
    fn store(st: impl Crt, full: &Stat64, buffer: GuestPtr<Self>) -> i32;
}

impl Status for Stat64 {
    fn store(_: impl Crt, full: &Stat64, buffer: GuestPtr<Stat64>) -> i32 {
        buffer.write(*full);
        0
    }
}

impl Status for Stat32 {
    fn store(st: impl Crt, full: &Stat64, buffer: GuestPtr<Stat32>) -> i32 {
        store_stat32(st, full, buffer)
    }
}

impl Status for Stat32i64 {
    fn store(st: impl Crt, full: &Stat64, buffer: GuestPtr<Stat32i64>) -> i32 {
        store_stat32i64(st, full, buffer)
    }
}

impl Status for Stat64i32 {
    fn store(st: impl Crt, full: &Stat64, buffer: GuestPtr<Stat64i32>) -> i32 {
        store_stat64i32(st, full, buffer)
    }
}

/// `full` as a `_stat32i64`: each time past 2038 -1 (D892's rule).
pub fn to_stat32i64(full: &Stat64) -> Stat32i64 {
    Stat32i64 {
        dev: full.dev,
        ino: full.ino,
        mode: full.mode,
        nlink: full.nlink,
        uid: full.uid,
        gid: full.gid,
        _pad0: 0,
        rdev: full.rdev,
        _pad1: 0,
        size: full.size,
        atime: time32(full.atime),
        mtime: time32(full.mtime),
        ctime: time32(full.ctime),
        _pad2: 0,
    }
}

/// `full` as a `_stat32i64` at `buffer`, 0: a time that does not fit in 32
/// bits is -1 and sets `EINVAL` in `st` without the handler, the call still
/// succeeding (D897, r3 `misc-stat32i64 result=0 errno=22 iph=0/0
/// ... mtime=0xffffffff` for `_stat32i64`; the wide and descriptor forms
/// inferred the same).
pub fn store_stat32i64(st: impl Crt, full: &Stat64, buffer: GuestPtr<Stat32i64>) -> i32 {
    if [full.atime, full.mtime, full.ctime].iter().any(|&t| i32::try_from(t).is_err()) {
        errno::set_in(st, EINVAL);
    }
    buffer.write(to_stat32i64(full));
    0
}

/// `full` as a `_stat32` at `buffer` (D893): a size above 2 GiB - 1 is
/// `EOVERFLOW` in `st`, as `_stat64i32`'s; each time past 2038 -1.
pub fn store_stat32<S: Crt>(st: S, full: &Stat64, buffer: GuestPtr<Stat32>) -> i32 {
    if !S::LEGACY_TEXT && full.size as u64 > i32::MAX as u64 {
        errno::set_in(st, EOVERFLOW);
        return -1;
    }
    buffer.write(Stat32 {
        dev: full.dev,
        ino: full.ino,
        mode: full.mode,
        nlink: full.nlink,
        uid: full.uid,
        gid: full.gid,
        _pad0: 0,
        rdev: full.rdev,
        size: full.size as i32,
        atime: time32(full.atime),
        mtime: time32(full.mtime),
        ctime: time32(full.ctime),
    });
    0
}

/// `full` as a `_stat64i32` at `buffer`: a size above 2 GiB - 1 is
/// `EOVERFLOW` in `st` (unverified choice, D892); msvcrt succeeds (native run
/// 52106714478, D1418), with the size's low half (inferred from its `_filelength`).
pub fn store_stat64i32<S: Crt>(st: S, full: &Stat64, buffer: GuestPtr<Stat64i32>) -> i32 {
    if !S::LEGACY_TEXT && full.size as u64 > i32::MAX as u64 {
        errno::set_in(st, EOVERFLOW);
        return -1;
    }
    buffer.write(Stat64i32 {
        dev: full.dev,
        ino: full.ino,
        mode: full.mode,
        nlink: full.nlink,
        uid: full.uid,
        gid: full.gid,
        _pad0: full._pad0,
        rdev: full.rdev,
        size: full.size as i32,
        atime: full.atime,
        mtime: full.mtime,
        ctime: full.ctime,
    });
    0
}

/// `EOVERFLOW` (`errno.h`).
const EOVERFLOW: i32 = 132;
