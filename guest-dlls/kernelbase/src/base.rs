//! What every kernelbase function shares: last-error handling, the PEB
//! and process parameters, heap buffers, NT paths, object attributes and
//! the ANSI <-> UTF-16 conversions of the `*A` functions.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, write_u16};
use nt_types::abi::{RtlUserProcessParameters, SecurityAttributes};
use nt_types::{Handle, NtStatus};

use crate::imports::{self, HeapBlock, ProcessHeap};
use alloc::vec::Vec;

/// Win32 error codes (`winerror.h`).
pub mod err {
    pub const SUCCESS: u32 = 0;
    pub const FILE_NOT_FOUND: u32 = 2;
    pub const PATH_NOT_FOUND: u32 = 3;
    pub const ACCESS_DENIED: u32 = 5;
    pub const INVALID_HANDLE: u32 = 6;
    pub const NOT_ENOUGH_MEMORY: u32 = 8;
    pub const NO_MORE_FILES: u32 = 18;
    pub const BAD_LENGTH: u32 = 24;
    pub const HANDLE_EOF: u32 = 38;
    pub const NOT_SUPPORTED: u32 = 50;
    pub const FILE_EXISTS: u32 = 80;
    pub const INVALID_PARAMETER: u32 = 87;
    pub const CALL_NOT_IMPLEMENTED: u32 = 120;
    pub const BUFFER_OVERFLOW: u32 = 111;
    pub const INSUFFICIENT_BUFFER: u32 = 122;
    pub const INVALID_NAME: u32 = 123;
    pub const MOD_NOT_FOUND: u32 = 126;
    pub const NEGATIVE_SEEK: u32 = 131;
    pub const DIR_NOT_ROOT: u32 = 144;
    pub const DISCARDED: u32 = 157;
    pub const NOT_LOCKED: u32 = 158;
    pub const BAD_EXE_FORMAT: u32 = 193;
    pub const ALREADY_EXISTS: u32 = 183;
    pub const DUP_NAME: u32 = 52;
    pub const MORE_DATA: u32 = 234;
    pub const FILENAME_EXCED_RANGE: u32 = 206;
    pub const MR_MID_NOT_FOUND: u32 = 317;
    pub const NOACCESS: u32 = 998;
    pub const INVALID_FLAGS: u32 = 1004;
    pub const NO_UNICODE_TRANSLATION: u32 = 1113;
    pub const PRIVILEGE_NOT_HELD: u32 = 1314;
    pub const APPMODEL_NO_PACKAGE: u32 = 15700;
}

pub const TRUE: u32 = 1;
pub const FALSE: u32 = 0;
/// `INVALID_HANDLE_VALUE`.
pub const INVALID_HANDLE_VALUE: u64 = u64::MAX;

/// `n` zeros in a `Vec` on the process heap: kernelbase's own scratch
/// (D688 rule 7), `None` when the heap is out of memory.
pub fn zeros<T: Copy + Default>(n: usize) -> Option<Vec<T, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, T::default());
    Some(v)
}

pub fn set_error(e: u32) {
    ptr::set_last_error(e)
}

/// `BaseSetLastNTError`: the Win32 error for `status` (which also records
/// the status in the TEB). Returns the error.
pub fn nt_error(status: u32) -> u32 {
    let e = imports::RtlNtStatusToDosError(status);
    set_error(e);
    e
}

/// A BOOL for an NTSTATUS: TRUE on success, FALSE with the last error set.
pub fn bool_of(status: u32) -> u32 {
    if NtStatus(status).is_success() {
        TRUE
    } else {
        nt_error(status);
        FALSE
    }
}

/// `SetLastError(e)` and return FALSE.
pub fn fail(e: u32) -> u32 {
    set_error(e);
    FALSE
}

/// The process's `RTL_USER_PROCESS_PARAMETERS`.
pub fn params() -> GuestPtr<RtlUserProcessParameters> {
    ptr::process_parameters()
}

pub use guest_common::heap::process_heap;

pub use nt_types::abi::{BuffPtr, IoStatusBlock, ObjectAttributes, UnicodeString};

/// A `UNICODE_STRING` over the NUL-terminated string at `s` (no copy); an
/// empty one for NULL.
pub fn unicode_string(s: u64) -> UnicodeString {
    if s == 0 { UnicodeString::default() } else { UnicodeString::terminated(BuffPtr::new(s), ptr::wcslen(s)) }
}

/// An NT path from `RtlDosPathNameToNtPathName_U`, freed on drop.
pub struct NtPath {
    pub us: UnicodeString,
}

impl NtPath {
    /// The NT path of the NUL-terminated DOS path at `dos`.
    pub fn new(dos: u64) -> Result<NtPath, u32> {
        if dos == 0 {
            return Err(NtStatus::OBJECT_NAME_INVALID.to_raw());
        }
        let mut p = NtPath { us: UnicodeString::default() };
        let s = imports::RtlDosPathNameToNtPathName_U_WithStatus(dos, addr_of(&mut p.us), 0, 0);
        if s != 0 {
            p.us.buffer = BuffPtr::null();
            return Err(s);
        }
        Ok(p)
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        if !self.us.buffer.is_null() {
            imports::RtlFreeUnicodeString(addr_of(&mut self.us));
        }
    }
}

/// `OBJ_CASE_INSENSITIVE`, `OBJ_INHERIT`.
pub const OBJ_CASE_INSENSITIVE: u32 = 0x40;
pub const OBJ_INHERIT: u32 = 0x02;

/// `bInheritHandle` of the `SECURITY_ATTRIBUTES` at `sa` (NULL: none), as
/// object attributes: `OBJ_INHERIT` or 0. Only that member is read.
pub fn inherit(sa: u64) -> u32 {
    let sa = GuestPtr::<SecurityAttributes>::new(sa);
    if !sa.is_null() && field!(sa, SecurityAttributes.inherit_handle).read() != 0 { OBJ_INHERIT } else { 0 }
}

/// Open an NT path with `NtOpenFile`.
pub fn open_nt(nt: &mut UnicodeString, access: u32, share: u32, options: u32) -> Result<u64, u32> {
    let mut oa = ObjectAttributes::new(addr_of(nt), OBJ_CASE_INSENSITIVE);
    let (mut h, mut iosb) = (0u64, IoStatusBlock::default());
    let s = imports::NtOpenFile(addr_of(&mut h), access, addr_of(&mut oa), addr_of(&mut iosb), share, options);
    if s != 0 { Err(s) } else { Ok(h) }
}

/// Open a DOS path: synchronous I/O, all sharing.
pub fn open_dos(dos: u64, access: u32, options: u32) -> Result<u64, u32> {
    let mut p = NtPath::new(dos)?;
    open_nt(
        &mut p.us,
        access | nt_types::file::access::SYNCHRONIZE,
        nt_types::file::share::VALID,
        options | nt_types::file::options::FILE_SYNCHRONOUS_IO_NONALERT,
    )
}

/// Close a handle, ignoring errors.
pub fn close(h: u64) {
    imports::NtClose(h);
}

/// The current process's pseudo-handle.
pub const CURRENT_PROCESS: u64 = Handle::CURRENT_PROCESS.0;

/// Are the `*A` file functions ANSI (TRUE) or OEM? The OEM code page is
/// M8; both convert through code page 1252 until then.
pub static FILE_APIS_ANSI: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);

/// A NUL-terminated UTF-16 copy of an ANSI string, on the process heap.
pub struct Wide {
    block: Option<HeapBlock>,
}

impl Wide {
    /// From the NUL-terminated code page 1252 string at `s`; NULL gives a
    /// NULL [`Wide::ptr`].
    pub fn from_ansi(s: u64) -> Option<Wide> {
        if s == 0 {
            return Some(Wide { block: None });
        }
        Self::from_ansi_len(s, ptr::strlen(s))
    }

    pub fn from_ansi_len(s: u64, n: usize) -> Option<Wide> {
        // Through the ANSI code page (D314).
        let units = crate::ansi::decode_len(s, n);
        let b = HeapBlock::new(2 * (units as u64 + 1))?;
        let mut at = b.addr();
        crate::ansi::decode(s, n, |u| {
            write_u16(at, u);
            at += 2;
        });
        write_u16(at, 0);
        Some(Wide { block: Some(b) })
    }

    pub fn ptr(&self) -> u64 {
        self.block.as_ref().map_or(0, HeapBlock::addr)
    }
}

/// Copy the `n` UTF-16 units at `src` to `dst` in the ANSI code page (D314)
/// with a NUL, if it fits in `size` bytes. Returns the bytes written
/// without the NUL, or the size needed with it.
pub fn to_ansi(src: u64, n: usize, dst: u64, size: usize) -> usize {
    let units = || GuestSlice::new(GuestPtr::<u16>::new(src), n).iter();
    let len = crate::ansi::encode_len(units());
    if len + 1 > size {
        return len + 1;
    }
    let mut at = dst;
    crate::ansi::encode(units(), |b| {
        ptr::write_u8(at, b);
        at += 1;
    });
    GuestPtr::<u8>::new(dst).add(len).write(0);
    len
}

/// The `std` and `dir` fields of the process parameters.
pub fn std_handle_slot(which: u32) -> Option<GuestPtr<nt_types::SPtr>> {
    let p = params();
    match which {
        0xFFFF_FFF6 => Some(field!(p, RtlUserProcessParameters.standard_input)),
        0xFFFF_FFF5 => Some(field!(p, RtlUserProcessParameters.standard_output)),
        0xFFFF_FFF4 => Some(field!(p, RtlUserProcessParameters.standard_error)),
        _ => None,
    }
}

/// The Win32 "string length" result convention: the units copied without
/// the NUL if `n + 1 <= size`, else the size needed with it.
pub fn copy_wide(src: u64, n: usize, dst: u64, size: usize) -> usize {
    if n + 1 > size {
        return n + 1;
    }
    ptr::copy(dst, src, 2 * n as u64);
    GuestPtr::<u16>::new(dst).add(n).write(0);
    n
}
