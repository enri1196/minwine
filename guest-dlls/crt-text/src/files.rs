//! Files by name (D105, D178, D182, D893): `_open`, `_stat64`, `_unlink`, `_access`
//! and the others with their narrow and wide forms, over kernelbase's wide functions.
//!
//! A narrow name converts as every narrow name does ([`NameUnit`]). What a bad
//! argument does to `errno` and `_doserrno`, and whether the invalid-parameter handler
//! runs, is as the native runs C2 and C11 have it: a NULL name is an invalid
//! parameter to the functions that open or ask, and a file that is not there to
//! those that make, remove and rename.

use core::sync::atomic::{AtomicI32, Ordering};

use crt::abi::{Stat64, Utimbuf32, Utimbuf64};
use crt::fileinfo::{self, S_IREAD, S_IWRITE, oflag, share};
use guest_common::field;
use guest_common::handle::{FileHandle, Handle};
use guest_common::ptr::{GuestPtr, GuestSlice, Pod};
use nt_types::abi::{FileTime, Win32FileAttributeData};

use crate::clock::MAX_TIME32;
use crate::errno::{self, EACCES, EINVAL};
use crate::imports::*;
use crate::lowio::{self, Files, Flags, OwnedFile, Refusal, close_in, file_size, unix};
use crate::names::{MAX_PATH, NameUnit, dir_into, os, wide_result};
use crate::stat::Status;
use crate::unit::Unit;
use crate::{Crt, invalid};

const INVALID_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_DIR_NOT_EMPTY: u32 = 145;

const ENOTEMPTY: i32 = 41;

// ------------------------------------------------------------- opening

/// `_umask`'s mask, one for both CRT states of ucrtbase (D888); opening a file
/// clears these `pmode` bits.
static UMASK: AtomicI32 = AtomicI32::new(0);
const PERMISSIONS: i32 = S_IREAD | S_IWRITE;

/// `_umask`: the previous mask.
pub fn umask(mode: i32) -> i32 {
    UMASK.swap(mode & PERMISSIONS, Ordering::Relaxed)
}

/// `_umask_s` (D893, Learn's error table): a NULL `old` or a mode with bits other
/// than `_S_IREAD` and `_S_IWRITE` is an invalid parameter, the mask unchanged.
pub fn umask_s_in(st: impl Crt, mode: i32, old: GuestPtr<i32>) -> i32 {
    if old.is_null() || mode & !PERMISSIONS != 0 {
        return invalid::fail_in(st, EINVAL);
    }
    old.write(umask(mode));
    0
}

/// Open the wide name `name`: its descriptor, or `None` with the error in `st`.
pub(crate) fn open_wide(st: impl Files, name: GuestPtr<u16>, oflags: i32, shflag: i32, pmode: i32) -> Option<i32> {
    if oflags & (oflag::WTEXT | oflag::U16TEXT | oflag::U8TEXT) != 0 {
        // Unicode text modes come when a program needs them (D105).
        errno::set_in(st, EINVAL);
        return None;
    }
    let Some(args) = fileinfo::create_args(oflags, shflag, pmode & !UMASK.load(Ordering::Relaxed)) else {
        refuse_flags(st, name, oflags);
        return None;
    };
    let mut sa = lowio::inheritance(args.inherit);
    let file = CreateFileW(
        name,
        args.access,
        args.share,
        GuestPtr::of(&mut sa),
        args.disposition,
        args.attributes,
        Handle::NULL,
    );
    let Some(file) = OwnedFile::new(FileHandle::of(file)) else {
        st.os_error(GetLastError());
        return None;
    };
    let flags = Flags::of_open(file.handle(), oflags, st.fmode());
    if oflags & oflag::RDWR != 0 && flags.any(Flags::TEXT) && !flags.any(Flags::DEVICE.with(Flags::PIPE)) {
        lowio::cut_end_mark(st, file.handle())?;
    }
    lowio::allocate(st, file, flags)
}

/// The access or the sharing of an open is none there is: `EINVAL` through the
/// handler, then `_doserrno` 0. ucrtbase goes on after a bad access, so that a file
/// that is not there is `ENOENT` in the end (native run C11).
fn refuse_flags<S: Crt>(st: S, name: GuestPtr<u16>, oflags: i32) {
    const ACCESS: i32 = oflag::WRONLY | oflag::RDWR;
    invalid::fail_in(st, ());
    st.doserrno().write(0);
    if !S::LEGACY_TEXT && oflags & ACCESS == ACCESS && GetFileAttributesW(name) == INVALID_ATTRIBUTES {
        st.os_error(GetLastError());
    }
}

/// `_sopen` and `_wsopen` (Learn "_sopen, _wsopen"): the descriptor, or -1. The optional
/// `pmode` is in its register either way (D103).
pub fn sopen_in<U: NameUnit>(st: impl Files, name: GuestPtr<U>, oflags: i32, shflag: i32, pmode: i32) -> i32 {
    if name.is_null() {
        return invalid::fail_in(st, -1);
    }
    U::with_wide(st, name, |name| open_wide(st, name, oflags, shflag, pmode)).flatten().unwrap_or(-1)
}

/// `_open` and `_wopen`: others may read and write the file.
pub fn open_in<U: NameUnit>(st: impl Files, name: GuestPtr<U>, oflags: i32, pmode: i32) -> i32 {
    sopen_in(st, name, oflags, share::DENYNO, pmode)
}

/// `_creat` and `_wcreat` (D892, Learn "_creat, _wcreat").
pub fn creat_in<U: NameUnit>(st: impl Files, name: GuestPtr<U>, pmode: i32) -> i32 {
    open_in(st, name, oflag::CREAT | oflag::TRUNC | oflag::RDWR, pmode)
}

/// `_sopen_dispatch` and `_wsopen_dispatch` (D892, D893), which the SDK's inline
/// `_open` and `_sopen` reach: with `secure` a `pmode` that has other bits than
/// `_S_IREAD` and `_S_IWRITE` is refused (native run C11).
pub fn sopen_dispatch_in<U: NameUnit>(
    st: impl Files,
    name: GuestPtr<U>,
    oflags: i32,
    shflag: i32,
    pmode: i32,
    fd: GuestPtr<i32>,
    secure: i32,
) -> i32 {
    if fd.is_null() {
        return invalid::fail_in(st, EINVAL);
    }
    fd.write(-1);
    if name.is_null() || (secure != 0 && pmode & !PERMISSIONS != 0) {
        return invalid::fail_in(st, EINVAL);
    }
    let new = sopen_in(st, name, oflags, shflag, pmode);
    fd.write(new);
    if new < 0 { errno::get_in(st) } else { 0 }
}

/// `_sopen_s` and `_wsopen_s`.
pub fn sopen_s_in<U: NameUnit>(
    st: impl Files,
    fd: GuestPtr<i32>,
    name: GuestPtr<U>,
    oflags: i32,
    shflag: i32,
    pmode: i32,
) -> i32 {
    sopen_dispatch_in(st, name, oflags, shflag, pmode, fd, 1)
}

// ---------------------------------------------------------------- stat

/// The drive number (A: is 0) that the wide name `name` has, or the current
/// drive's; a failure to read the current directory is recorded in `st`.
pub fn drive_of(st: impl Crt, name: GuestPtr<u16>) -> u32 {
    let drive = |at: GuestPtr<u16>| {
        let letter = (at.read() as u8).to_ascii_uppercase();
        (letter.is_ascii_uppercase() && at.add(1).read() == u16::from(b':')).then(|| u32::from(letter - b'A'))
    };
    let current = || drive(wide_result(st, GetCurrentDirectoryW)?.ptr());
    drive(name).or_else(current).unwrap_or(0)
}

/// The extension of the wide `name` of `n` units in lower case, if it has three
/// letters or fewer.
fn extension(name: GuestPtr<u16>, n: usize, out: &mut [u8; 3]) -> &[u8] {
    for k in 1..=3.min(n.saturating_sub(1)) {
        if name.add(n - k - 1).read() == u16::from(b'.') {
            for (i, c) in out[..k].iter_mut().enumerate() {
                *c = (name.add(n - k + i).read() as u8).to_ascii_lowercase();
            }
            return &out[..k];
        }
    }
    &[]
}

/// What `_stat64` says of the wide name `name`, or `None` with the error in `st`. An
/// empty name and one with wildcards name no file (native run C11).
fn status(st: impl Crt, name: GuestPtr<u16>) -> Option<Stat64> {
    let n = u16::length(name);
    if n == 0 || GuestSlice::new(name, n).iter().any(|c| matches!(c, 0x2a | 0x3f)) {
        st.os_error(ERROR_FILE_NOT_FOUND);
        return None;
    }
    let mut data = Win32FileAttributeData::default();
    if GetFileAttributesExW(name, 0, GuestPtr::of(&mut data)) == 0 {
        st.os_error(GetLastError());
        return None;
    }
    let attributes = data.file_attributes;
    let drive = drive_of(st, name);
    let size = file_size(data.file_size_high, data.file_size_low);
    Some(Stat64 {
        dev: drive,
        rdev: drive,
        mode: fileinfo::mode(attributes, extension(name, n, &mut [0; 3])),
        nlink: 1,
        size: if attributes & FILE_ATTRIBUTE_DIRECTORY == 0 { size } else { 0 },
        ctime: unix(data.creation_time),
        atime: unix(data.last_access_time),
        mtime: unix(data.last_write_time),
        ..Stat64::default()
    })
}

/// `_stat64`, `_wstat64` and the forms with older structures: 0 or -1. A name or a
/// buffer that is NULL is an invalid parameter with `_doserrno` 0 (native run C2).
/// ucrtbase leaves zeros at `buffer` when it fails, msvcrt what was there (native run C12).
pub fn stat_in<S: Crt, U: NameUnit, T: Status>(st: S, name: GuestPtr<U>, buffer: GuestPtr<T>) -> i32 {
    if name.is_null() || buffer.is_null() {
        return Refusal::Before.with(st, EINVAL, -1);
    }
    if !S::LEGACY_TEXT {
        buffer.write(T::default());
    }
    let status = U::with_wide(st, name, |name| status(st, name)).flatten();
    status.map_or(-1, |s| T::store(st, &s, buffer))
}

// ---------------------------------------------------------------- times

/// The access and modification times a program gives: a `struct __utimbuf64` or
/// `__utimbuf32`.
pub trait Utimbuf: Pod {
    /// The latest second it can say.
    const LAST: i64;
    /// `actime` and `modtime`.
    fn times(at: GuestPtr<Self>) -> [i64; 2];
}

impl Utimbuf for Utimbuf64 {
    const LAST: i64 = i64::MAX;

    fn times(at: GuestPtr<Utimbuf64>) -> [i64; 2] {
        [field!(at, Utimbuf64.actime).read(), field!(at, Utimbuf64.modtime).read()]
    }
}

impl Utimbuf for Utimbuf32 {
    const LAST: i64 = MAX_TIME32;

    fn times(at: GuestPtr<Utimbuf32>) -> [i64; 2] {
        [field!(at, Utimbuf32.actime).read(), field!(at, Utimbuf32.modtime).read()].map(i64::from)
    }
}

/// The times at `times`, now for NULL; `None` for one before 1970 or past the last
/// there is.
fn times_of<T: Utimbuf>(times: GuestPtr<T>) -> Option<[FileTime; 2]> {
    if times.is_null() {
        let mut now = FileTime::default();
        GetSystemTimeAsFileTime(GuestPtr::of(&mut now));
        return Some([now, now]);
    }
    let [access, write] = T::times(times).map(|t| fileinfo::filetime(t).filter(|_| t <= T::LAST));
    Some([FileTime::from_ticks(access?), FileTime::from_ticks(write?)])
}

/// `_futime64` and `_futime32` (D893): 0, or -1 with `EINVAL`, which a time that
/// cannot be is without the handler (native run C11).
pub fn futime_in<T: Utimbuf>(st: impl Files, fd: i32, times: GuestPtr<T>) -> i32 {
    let Some(open) = lowio::hold(st, fd, Refusal::ErrnoOnly) else { return -1 };
    let set = times_of(times).is_some_and(|[access, write]| lowio::set_times(&open, access, write));
    if set {
        return 0;
    }
    errno::set_in(st, EINVAL);
    -1
}

/// `_utime64`, `_utime32` and their wide forms (D796, D893; Learn "_utime, ..."):
/// `_futime` on the file opened for reading and writing, so that a directory or a
/// read-only file is `EACCES`, and no descriptor left `EMFILE`.
pub fn utime_in<U: NameUnit, T: Utimbuf>(st: impl Files, name: GuestPtr<U>, times: GuestPtr<T>) -> i32 {
    let fd = open_in(st, name, oflag::RDWR | oflag::BINARY, 0);
    if fd < 0 {
        return -1;
    }
    let done = futime_in(st, fd, times);
    let e = errno::get_in(st);
    close_in(st, fd);
    errno::set_in(st, e);
    done
}

// -------------------------------------------------- making and removing

/// Run `f` on `name`, which is no file for NULL: no invalid parameter, but `ENOENT`
/// with the OS error that Windows gives (native runs 42213276670, C2 and C11; D204).
fn with_name<U: NameUnit>(st: impl Crt, name: GuestPtr<U>, f: impl FnOnce(GuestPtr<u16>) -> i32) -> i32 {
    if name.is_null() {
        SetLastError(ERROR_PATH_NOT_FOUND);
        return os(st, 0);
    }
    U::with_wide(st, name, f).unwrap_or(-1)
}

/// `_unlink`, `remove` and their wide forms.
pub fn unlink_in<U: NameUnit>(st: impl Crt, name: GuestPtr<U>) -> i32 {
    with_name(st, name, |name| os(st, DeleteFileW(name)))
}

/// `rename` and `_wrename` (D435): a file may move to another volume, and never
/// replaces one that is there.
pub fn rename_in<U: NameUnit>(st: impl Crt, old: GuestPtr<U>, new: GuestPtr<U>) -> i32 {
    const MOVEFILE_COPY_ALLOWED: u32 = 2;
    if !old.is_null() && !new.is_null() {
        // A name that cannot be read faults before the other has a copy.
        U::length(new);
    }
    with_name(st, old, |old| with_name(st, new, |new| os(st, MoveFileExW(old, new, MOVEFILE_COPY_ALLOWED))))
}

/// `_mkdir` and `_wmkdir`.
pub fn mkdir_in<U: NameUnit>(st: impl Crt, name: GuestPtr<U>) -> i32 {
    with_name(st, name, |name| os(st, CreateDirectoryW(name, GuestPtr::null())))
}

/// `_rmdir` and `_wrmdir`: in ucrtbase a directory that is not empty is `ENOTEMPTY`. A
/// name that is no directory is `EINVAL` (native run C12, where Learn has `ENOTEMPTY`).
pub fn rmdir_in<S: Crt, U: NameUnit>(st: S, name: GuestPtr<U>) -> i32 {
    with_name(st, name, |name| {
        if RemoveDirectoryW(name) != 0 {
            return 0;
        }
        let e = GetLastError();
        st.os_error(e);
        if !S::LEGACY_TEXT && e == ERROR_DIR_NOT_EMPTY {
            errno::set_in(st, ENOTEMPTY);
        }
        -1
    })
}

// --------------------------------------------------------------- asking

/// Run `f` on `name`, an invalid parameter with `_doserrno` 0 for NULL (native run
/// C2).
fn with_given<U: NameUnit>(st: impl Crt, name: GuestPtr<U>, f: impl FnOnce(GuestPtr<u16>) -> i32) -> i32 {
    if name.is_null() {
        return Refusal::Before.with(st, EINVAL, -1);
    }
    U::with_wide(st, name, f).unwrap_or(-1)
}

/// `_chdir` and `_wchdir` (D893). The current directory is the process's, one for
/// both CRT states of ucrtbase.
pub fn chdir_in<U: NameUnit>(st: impl Crt, name: GuestPtr<U>) -> i32 {
    with_given(st, name, |name| os(st, SetCurrentDirectoryW(name)))
}

/// `_chmod` and `_wchmod`: only `_S_IWRITE` matters, as the read-only attribute.
pub fn chmod_in<U: NameUnit>(st: impl Crt, name: GuestPtr<U>, pmode: i32) -> i32 {
    with_given(st, name, |name| {
        let now = GetFileAttributesW(name);
        if now == INVALID_ATTRIBUTES {
            return os(st, 0);
        }
        let writable = pmode & S_IWRITE != 0;
        let new = if writable { now & !FILE_ATTRIBUTE_READONLY } else { now | FILE_ATTRIBUTE_READONLY };
        os(st, SetFileAttributesW(name, new))
    })
}

/// `_access` and `_waccess`: whether the file is there (0), may be written (2), read
/// (4) or both (6). A read-only file is not writable, a directory always is. A mode
/// with other bits is refused, but not by msvcrt's (native run C11).
pub fn access_in<S: Crt, U: NameUnit>(st: S, name: GuestPtr<U>, mode: i32) -> i32 {
    if !S::LEGACY_TEXT && mode & !6 != 0 {
        return Refusal::Before.with(st, EINVAL, -1);
    }
    with_given(st, name, |name| {
        let attributes = GetFileAttributesW(name);
        if attributes == INVALID_ATTRIBUTES {
            return os(st, 0);
        }
        let read_only = attributes & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_DIRECTORY) == FILE_ATTRIBUTE_READONLY;
        if mode & 2 != 0 && read_only {
            st.doserrno().write(ERROR_ACCESS_DENIED);
            errno::set_in(st, EACCES);
            return -1;
        }
        0
    })
}

/// `_access_s` and `_waccess_s` (D893): 0, or the `errno` of `_access`.
pub fn access_s_in<U: NameUnit>(st: impl Crt, name: GuestPtr<U>, mode: i32) -> i32 {
    if access_in(st, name, mode) == 0 { 0 } else { errno::get_in(st) }
}

/// `_fullpath` and `_wfullpath`: `name`'s full path in the `max` units at `buffer`, or
/// in a new block of at least `_MAX_PATH` units for NULL; an empty or NULL `name` is
/// the current directory. NULL with `ERANGE` when it does not fit; msvcrt has
/// `EINVAL` for no room at all (native run C11).
pub fn fullpath_in<S: Crt, U: NameUnit>(st: S, buffer: GuestPtr<U>, name: GuestPtr<U>, max: usize) -> GuestPtr<U> {
    if S::LEGACY_TEXT && max == 0 && !buffer.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let max = if buffer.is_null() { MAX_PATH } else { max };
    let full = if name.is_null() || name.read() == U::NUL {
        wide_result(st, GetCurrentDirectoryW)
    } else {
        U::with_wide(st, name, |name| wide_result(st, |n, to| GetFullPathNameW(name, n, to, GuestPtr::null())))
            .flatten()
    };
    dir_into(st, buffer, i32::try_from(max).unwrap_or(i32::MAX), full)
}
