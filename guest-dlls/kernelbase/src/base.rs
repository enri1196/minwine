//! What every kernelbase function shares: last-error handling, the PEB
//! and process parameters, heap buffers, NT paths, object attributes and
//! the ANSI <-> UTF-16 conversions of the `*A` functions.

use guest_common::ptr::{self, addr_of, read_u16, read_u64, write_u16};
use nt_types::layout::{peb, process_parameters as pp};
use nt_types::{Handle, NtStatus};

use crate::imports;

/// Win32 error codes (`winerror.h`).
pub mod err {
    pub const SUCCESS: u32 = 0;
    pub const FILE_NOT_FOUND: u32 = 2;
    pub const PATH_NOT_FOUND: u32 = 3;
    pub const ACCESS_DENIED: u32 = 5;
    pub const INVALID_HANDLE: u32 = 6;
    pub const NOT_ENOUGH_MEMORY: u32 = 8;
    pub const INVALID_ACCESS: u32 = 12;
    pub const NO_MORE_FILES: u32 = 18;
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
    pub const NOT_LOCKED: u32 = 158;
    pub const ALREADY_EXISTS: u32 = 183;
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

pub fn peb_addr() -> u64 {
    read_u64(ptr::teb() + nt_types::layout::teb::PEB as u64)
}

pub fn params() -> u64 {
    read_u64(peb_addr() + peb::PROCESS_PARAMETERS as u64)
}

pub fn process_heap() -> u64 {
    read_u64(peb_addr() + peb::PROCESS_HEAP as u64)
}

/// Allocate from the process heap (0 on failure).
pub fn alloc(size: u64) -> u64 {
    imports::RtlAllocateHeap(process_heap(), 0, size)
}

pub fn free(p: u64) {
    if p != 0 {
        imports::RtlFreeHeap(process_heap(), 0, p);
    }
}

/// A process-heap block, freed on drop.
pub struct Block(pub u64);

impl Block {
    pub fn new(size: u64) -> Option<Block> {
        let p = alloc(size.max(1));
        (p != 0).then_some(Block(p))
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        free(self.0)
    }
}

/// A `UNICODE_STRING` on the stack.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UnicodeString {
    pub len: u16,
    pub max: u16,
    pub buf: u64,
}

impl UnicodeString {
    /// Over the NUL-terminated string at `s` (no copy).
    pub fn of(s: u64) -> UnicodeString {
        if s == 0 {
            return UnicodeString::default();
        }
        let n = (2 * ptr::wcslen(s)).min(0xFFFC) as u16;
        UnicodeString { len: n, max: n + 2, buf: s }
    }

    /// Over `units` units at `s`.
    pub fn counted(s: u64, units: usize) -> UnicodeString {
        let n = (2 * units).min(0xFFFC) as u16;
        UnicodeString { len: n, max: n, buf: s }
    }

    pub fn addr(&mut self) -> u64 {
        addr_of(self)
    }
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
        let s = imports::RtlDosPathNameToNtPathName_U_WithStatus(dos, p.us.addr(), 0, 0);
        if s != 0 {
            p.us.buf = 0;
            return Err(s);
        }
        Ok(p)
    }
}

impl Drop for NtPath {
    fn drop(&mut self) {
        if self.us.buf != 0 {
            imports::RtlFreeUnicodeString(addr_of(&mut self.us));
        }
    }
}

/// `OBJECT_ATTRIBUTES`.
#[repr(C)]
pub struct ObjectAttributes {
    pub length: u32,
    pub root: u64,
    pub name: u64,
    pub attributes: u32,
    pub security_descriptor: u64,
    pub security_qos: u64,
}

/// `OBJ_CASE_INSENSITIVE`, `OBJ_INHERIT`.
pub const OBJ_CASE_INSENSITIVE: u32 = 0x40;
pub const OBJ_INHERIT: u32 = 0x02;

impl ObjectAttributes {
    pub fn new(name: &mut UnicodeString, attributes: u32) -> ObjectAttributes {
        ObjectAttributes {
            length: core::mem::size_of::<ObjectAttributes>() as u32,
            root: 0,
            name: name.addr(),
            attributes,
            security_descriptor: 0,
            security_qos: 0,
        }
    }
}

/// `IO_STATUS_BLOCK`.
#[repr(C)]
#[derive(Default)]
pub struct IoStatus {
    pub status: u64,
    pub information: u64,
}

/// Open an NT path with `NtOpenFile`.
pub fn open_nt(nt: &mut UnicodeString, access: u32, share: u32, options: u32) -> Result<u64, u32> {
    let mut oa = ObjectAttributes::new(nt, OBJ_CASE_INSENSITIVE);
    let (mut h, mut iosb) = (0u64, IoStatus::default());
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
    block: Option<Block>,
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
        let b = Block::new(2 * (units as u64 + 1))?;
        let mut at = b.0;
        crate::ansi::decode(s, n, |u| {
            write_u16(at, u);
            at += 2;
        });
        write_u16(at, 0);
        Some(Wide { block: Some(b) })
    }

    pub fn ptr(&self) -> u64 {
        self.block.as_ref().map_or(0, |b| b.0)
    }
}

/// Copy the `n` UTF-16 units at `src` to `dst` in the ANSI code page (D314)
/// with a NUL, if it fits in `size` bytes. Returns the bytes written
/// without the NUL, or the size needed with it.
pub fn to_ansi(src: u64, n: usize, dst: u64, size: usize) -> usize {
    let units = || (0..n as u64).map(|i| read_u16(src + 2 * i));
    let len = crate::ansi::encode_len(units());
    if len + 1 > size {
        return len + 1;
    }
    let mut at = dst;
    crate::ansi::encode(units(), |b| {
        ptr::write_u8(at, b);
        at += 1;
    });
    ptr::write_u8(dst + len as u64, 0);
    len
}

/// The `std` and `dir` fields of the process parameters.
pub fn std_handle_slot(which: u32) -> Option<u64> {
    let off = match which {
        0xFFFF_FFF6 => pp::STANDARD_INPUT,
        0xFFFF_FFF5 => pp::STANDARD_OUTPUT,
        0xFFFF_FFF4 => pp::STANDARD_ERROR,
        _ => return None,
    };
    Some(params() + off as u64)
}

/// The Win32 "string length" result convention: the units copied without
/// the NUL if `n + 1 <= size`, else the size needed with it.
pub fn copy_wide(src: u64, n: usize, dst: u64, size: usize) -> usize {
    if n + 1 > size {
        return n + 1;
    }
    ptr::copy(dst, src, 2 * n as u64);
    write_u16(dst + 2 * n as u64, 0);
    n
}
