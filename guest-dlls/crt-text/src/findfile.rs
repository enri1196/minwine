//! `_findfirst*` and `_findnext*` (D182, D893, moved here from ucrtbase by
//! D1328): one search that fills whichever `_finddata*_t` the caller has.

use crt::abi::{
    Finddata32, Finddata32i64, Finddata64, Finddata64i32, Wfinddata32, Wfinddata32i64, Wfinddata64, Wfinddata64i32,
};
use crt::fileinfo::{self, time32};
use crt::printf::Unit as _;
use guest_common::field;
use guest_common::handle::Handle;
use guest_common::ptr::{GuestPtr, GuestSlice};
use nt_types::abi::{FileTime, Win32FindDataW};

use crate::errno::{self, EINVAL, ENOENT, ENOMEM};
use crate::imports::{FindClose, FindFirstFileW, FindNextFileW, GetLastError};
use crate::locale::file_codepage_in;
use crate::names::NameUnit;
use crate::{Crt, invalid};

const INVALID_HANDLE: Handle = Handle::from_wide(u64::MAX);
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

/// A search that is ended when this goes.
pub struct Search(Handle);

impl Search {
    /// The search for the wide `pattern` and its first file.
    pub fn first(pattern: GuestPtr<u16>, data: &mut Win32FindDataW) -> Option<Search> {
        let h = FindFirstFileW(pattern, GuestPtr::of(data));
        // Not `then_some`: a search that is none would be ended, and take the error.
        (h != INVALID_HANDLE).then(|| Search(h))
    }

    /// The next file, if there is one.
    pub fn next(&self, data: &mut Win32FindDataW) -> bool {
        FindNextFileW(self.0, GuestPtr::of(data)) != 0
    }

    /// The handle for the program, which ends the search itself.
    fn into_raw(self) -> Handle {
        let h = self.0;
        core::mem::forget(self);
        h
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        FindClose(self.0);
    }
}

/// A `FILETIME` as `time_t`; -1 when the file system has none.
fn time_of(t: FileTime) -> i64 {
    let ft = t.ticks();
    if ft == 0 { -1 } else { fileinfo::unix_time(ft) }
}

/// What a search found, as the widest `_finddata*_t` holds it.
pub struct Found {
    attrib: u32,
    /// Created, last read, last written.
    times: [i64; 3],
    size: u64,
}

impl Found {
    fn of(data: &Win32FindDataW) -> Found {
        let a = data.file_attributes;
        Found {
            attrib: if a == FILE_ATTRIBUTE_NORMAL { 0 } else { a },
            times: [data.creation_time, data.last_access_time, data.last_write_time].map(time_of),
            size: u64::from(data.file_size_high) << 32 | u64::from(data.file_size_low),
        }
    }
}

/// The `_finddata*_t` a search fills (D893): the widths of its times and
/// size, and a narrow or wide name.
pub trait FindData: Sized {
    type Name: NameUnit;
    /// Store all but the name, and give the name's field: neither a hole nor the
    /// name past its NUL is written.
    fn put(out: GuestPtr<Self>, found: &Found) -> GuestSlice<Self::Name>;
}

/// `$ty`'s [`FindData`], its times and size through `$time` and `$size`: a
/// 32-bit time past 2038 is -1 (D892's rule), a 32-bit size the low half.
macro_rules! find_data {
    ($($ty:ident, $name:ty, $time:expr, $size:ty;)*) => { $(
        impl FindData for $ty {
            type Name = $name;

            fn put(out: GuestPtr<$ty>, found: &Found) -> GuestSlice<$name> {
                let [create, access, write] = found.times.map($time);
                field!(out, $ty.attrib).write(found.attrib);
                field!(out, $ty.time_create).write(create);
                field!(out, $ty.time_access).write(access);
                field!(out, $ty.time_write).write(write);
                field!(out, $ty.size).write(found.size as $size);
                GuestSlice::from(field!(out, $ty.name))
            }
        }
    )* };
}

find_data! {
    Finddata64i32, u8, |t| t, u32;
    Finddata32, u8, time32, u32;
    Finddata32i64, u8, time32, i64;
    Finddata64, u8, |t| t, i64;
    Wfinddata32, u16, time32, u32;
    Wfinddata32i64, u16, time32, i64;
    Wfinddata64, u16, |t| t, i64;
    Wfinddata64i32, u16, |t| t, u32;
}

/// Fill `out` from a `WIN32_FIND_DATAW`: a narrow name in the file-name code page
/// of `st`'s locale (ANSI, or UTF-8 in a UTF-8 locale), a wide one as found.
fn fill<D: FindData>(st: impl Crt, out: GuestPtr<D>, data: &mut Win32FindDataW) -> bool {
    let to = D::put(out, &Found::of(data));
    let name = field!(GuestPtr::of(data), Win32FindDataW.file_name).cast();
    D::Name::store(file_codepage_in(st), to.ptr(), to.len(), name)
}

/// Learn's `errno` for a failed search, in `st`: no match is `ENOENT`. `_doserrno` stays
/// (native run C11).
fn search_error(st: impl Crt) {
    let e = match GetLastError() {
        2 | 3 | 18 => ENOENT,
        8 => ENOMEM,
        _ => EINVAL,
    };
    errno::set_in(st, e);
}

/// The `intptr_t` that a search's handle is to the program; -1 is none.
pub type SearchHandle = isize;

/// `_findfirst*` filling `out` (D893): a narrow pattern converts as every
/// narrow name, a wide one is used as it is.
pub fn find_first<D: FindData>(st: impl Crt, spec: GuestPtr<D::Name>, out: GuestPtr<D>) -> SearchHandle {
    if spec.is_null() || out.is_null() {
        return invalid::fail_in(st, -1);
    }
    let mut data = Win32FindDataW::default();
    let Some(search) = D::Name::with_wide(st, spec, |w| Search::first(w, &mut data)).flatten() else {
        search_error(st);
        return -1;
    };
    if !fill(st, out, &mut data) {
        drop(search);
        errno::set_in(st, EINVAL);
        return -1;
    }
    search.into_raw().wide() as SearchHandle
}

/// `_findnext*` filling `out` (D893). A narrow one asks for the next file before it looks
/// at `out` (native run C12).
pub fn find_next<D: FindData>(st: impl Crt, handle: SearchHandle, out: GuestPtr<D>) -> i32 {
    if matches!(handle, 0 | -1) || (D::Name::WIDE && out.is_null()) {
        return invalid::fail_in(st, -1);
    }
    let mut data = Win32FindDataW::default();
    if FindNextFileW(Handle::from_wide(handle as u64), GuestPtr::of(&mut data)) == 0 {
        search_error(st);
        return -1;
    }
    if out.is_null() {
        return invalid::fail_in(st, -1);
    }
    if !fill(st, out, &mut data) {
        errno::set_in(st, EINVAL);
        return -1;
    }
    0
}

/// `_findclose`; a handle that is none is `EINVAL`, without `_doserrno` (native
/// run C2, D1461).
pub fn findclose_in(st: impl Crt, handle: SearchHandle) -> i32 {
    if FindClose(Handle::from_wide(handle as u64)) == 0 {
        errno::set_in(st, EINVAL);
        return -1;
    }
    0
}
