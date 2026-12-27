//! `_findfirst*` and `_findnext*` (D182, D893, moved here from ucrtbase by
//! D1328): one search that fills whichever `_finddata*_t` the caller has.

use crt::abi::{
    Finddata32, Finddata32i64, Finddata64, Finddata64i32, Wfinddata32, Wfinddata32i64, Wfinddata64, Wfinddata64i32,
};
use crt::fileinfo::{self, time32};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::abi::{FileTime, Win32FindDataW};

use crate::errno::{self, EINVAL, ENOENT, ENOMEM};
use crate::imports::*;
use crate::locale::file_codepage_in;
use crate::names::with_wide_in;
use crate::{Crt, invalid};

const INVALID_HANDLE: u64 = u64::MAX;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

/// A `FILETIME` as `time_t`; -1 when the file system has none.
fn time_of(t: FileTime) -> i64 {
    let ft = t.ticks();
    if ft == 0 { -1 } else { fileinfo::unix_time(ft) }
}

/// The `_finddata*_t` a search fills (D893): the widths of its times and
/// size, and a narrow or wide name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// `_finddata64i32_t`, the one `_findfirst64i32` fills.
    F64i32,
    F32,
    F32i64,
    F64,
    W32,
    W32i64,
    W64,
    W64i32,
}

impl Layout {
    fn wide(self) -> bool {
        matches!(self, Layout::W32 | Layout::W32i64 | Layout::W64 | Layout::W64i32)
    }
}

/// Store the attributes, the three times, the size and return the name
/// field of the `$ty` at `$out`, field by field: neither a hole nor the name
/// past its NUL is written.
macro_rules! put_find {
    ($ty:ident, $out:expr, $attrib:expr, [$c:expr, $a:expr, $w:expr], $size:expr) => {{
        let o = GuestPtr::<$ty>::new($out);
        field!(o, $ty.attrib).write($attrib);
        field!(o, $ty.time_create).write($c);
        field!(o, $ty.time_access).write($a);
        field!(o, $ty.time_write).write($w);
        field!(o, $ty.size).write($size);
        field!(o, $ty.name)
    }};
}

/// Fill the `layout` at `out` from a `WIN32_FIND_DATAW`: a 32-bit time
/// past 2038 is -1 (D892's rule), a 32-bit size the low half; a narrow
/// name in the file-name code page of `st`'s locale (ANSI, or UTF-8 in a
/// UTF-8 locale), a wide one as found.
fn fill(st: impl Crt, out: u64, data: &mut Win32FindDataW, layout: Layout) -> bool {
    let a = data.file_attributes;
    let attrib = if a == FILE_ATTRIBUTE_NORMAL { 0 } else { a };
    let [c, x, w] = [data.creation_time, data.last_access_time, data.last_write_time].map(time_of);
    let t32 = [time32(c), time32(x), time32(w)];
    let low = data.file_size_low;
    let full = (u64::from(data.file_size_high) << 32 | u64::from(low)) as i64;
    let name = field!(GuestPtr::of(data), Win32FindDataW.file_name).addr();
    let narrow = |to: GuestSlice<u8>| {
        let cp = file_codepage_in(st);
        WideCharToMultiByte(cp, 0, name, -1, to.ptr().addr(), to.len() as i32, 0, 0) > 0
    };
    let wide = |to: GuestSlice<u16>| {
        let n = ptr::wcslen(name).min(to.len() - 1);
        ptr::copy(to.ptr().addr(), name, 2 * n as u64);
        to.ptr().add(n).write(0);
        true
    };
    match layout {
        Layout::F64i32 => narrow(GuestSlice::from(put_find!(Finddata64i32, out, attrib, [c, x, w], low))),
        Layout::F32 => narrow(GuestSlice::from(put_find!(Finddata32, out, attrib, [t32[0], t32[1], t32[2]], low))),
        Layout::F32i64 => {
            narrow(GuestSlice::from(put_find!(Finddata32i64, out, attrib, [t32[0], t32[1], t32[2]], full)))
        }
        Layout::F64 => narrow(GuestSlice::from(put_find!(Finddata64, out, attrib, [c, x, w], full))),
        Layout::W32 => wide(GuestSlice::from(put_find!(Wfinddata32, out, attrib, [t32[0], t32[1], t32[2]], low))),
        Layout::W32i64 => {
            wide(GuestSlice::from(put_find!(Wfinddata32i64, out, attrib, [t32[0], t32[1], t32[2]], full)))
        }
        Layout::W64 => wide(GuestSlice::from(put_find!(Wfinddata64, out, attrib, [c, x, w], full))),
        Layout::W64i32 => wide(GuestSlice::from(put_find!(Wfinddata64i32, out, attrib, [c, x, w], low))),
    }
}

/// Learn's `errno` for a failed search, in `st`: no match is `ENOENT`.
fn search_error(st: impl Crt) {
    let e = GetLastError();
    st.os_error(e);
    errno::set_in(
        st,
        match e {
            2 | 3 | 18 => ENOENT,
            8 => ENOMEM,
            _ => EINVAL,
        },
    );
}

/// `_findfirst*` filling `layout` (D893): a narrow pattern converts as
/// every narrow name, a wide one is used as it is.
pub fn find_first(st: impl Crt, spec: u64, out: u64, layout: Layout) -> i64 {
    if spec == 0 || out == 0 {
        return invalid::fail_in(st, -1);
    }
    let mut data = Win32FindDataW::default();
    let h = if layout.wide() {
        FindFirstFileW(spec, ptr::addr_of(&mut data))
    } else {
        with_wide_in(st, spec, INVALID_HANDLE, |w| FindFirstFileW(w, ptr::addr_of(&mut data)))
    };
    if h == INVALID_HANDLE {
        search_error(st);
        return -1;
    }
    if !fill(st, out, &mut data, layout) {
        FindClose(h);
        errno::set_in(st, EINVAL);
        return -1;
    }
    h as i64
}

/// `_findnext*` filling `layout` (D893).
pub fn find_next(st: impl Crt, handle: u64, out: u64, layout: Layout) -> i32 {
    if out == 0 || handle == u64::MAX {
        return invalid::fail_in(st, -1);
    }
    let mut data = Win32FindDataW::default();
    if FindNextFileW(handle, ptr::addr_of(&mut data)) == 0 {
        search_error(st);
        return -1;
    }
    if !fill(st, out, &mut data, layout) {
        errno::set_in(st, EINVAL);
        return -1;
    }
    0
}

pub fn findclose_in(st: impl Crt, handle: u64) -> i32 {
    if FindClose(handle) == 0 {
        st.os_error(GetLastError());
        errno::set_in(st, ENOENT);
        return -1;
    }
    0
}
