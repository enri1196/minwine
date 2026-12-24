//! Our cfgmgr32.dll (M10 target program, D770): the device-node calls Intel's
//! a third-party library and a third-party library libraries import to find an Intel adapter.
//!
//! minwine has no Plug and Play device tree (D764): only the root device
//! node exists, with no children and no properties, so
//!
//! - the device ID lists are empty (one NUL, size 1);
//! - `CM_Locate_DevNodeW` of the root (a NULL or empty ID, or
//!   `HTREE\ROOT\0`, Learn) succeeds with [`ROOT`] (observed: the root
//!   is found, native run 48516471360, D778; the handle's value is
//!   inferred); any other ID is `CR_NO_SUCH_DEVNODE`;
//! - `CM_Get_DevNode_PropertyW` answers `CR_INVALID_DEVNODE` for a node
//!   that is not the root (observed for 0) and `CR_NO_SUCH_VALUE` for the
//!   root's properties (inferred: a limit of minwine's, which stores none);
//! - `CM_MapCrToWin32Err` maps the codes to Win32 errors by Windows'
//!   table, observed for every code from 0x00 to 0x3B (native run
//!   48516471360, D778), and any other to the caller's default.
//!
//! A NULL out pointer is `CR_INVALID_POINTER` and an unknown flag
//! `CR_INVALID_FLAG` (Learn's codes; the order of the checks is inferred).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr::{self, GuestPtr};
use nt_types::{Ptr, SPtr};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const CR_SUCCESS: u32 = 0x00;
const CR_INVALID_POINTER: u32 = 0x03;
const CR_INVALID_FLAG: u32 = 0x04;
const CR_INVALID_DEVNODE: u32 = 0x05;
const CR_NO_SUCH_DEVNODE: u32 = 0x0D;
const CR_BUFFER_SMALL: u32 = 0x1A;
const CR_NO_SUCH_VALUE: u32 = 0x25;

/// The root device node's `DEVINST` (inferred: m10_witcher_imports
/// observes Windows').
pub const ROOT: u32 = 1;

/// The root's device instance ID (Learn, `CM_Locate_DevNodeW`).
const ROOT_ID: &[u8] = b"HTREE\\ROOT\\0";

/// `CM_MapCrToWin32Err`'s table: (CONFIGRET, Win32 error), observed on
/// Windows for every code from 0x00 to 0x3B (native run 48516471360);
/// the codes not listed give the caller's default.
const CR_TO_WIN32: [(u32, u32); 19] = [
    (0x00, 0),    // CR_SUCCESS
    (0x02, 8),    // CR_OUT_OF_MEMORY: ERROR_NOT_ENOUGH_MEMORY
    (0x03, 1784), // CR_INVALID_POINTER: ERROR_INVALID_USER_BUFFER
    (0x04, 1004), // CR_INVALID_FLAG: ERROR_INVALID_FLAGS
    (0x05, 13),   // CR_INVALID_DEVNODE: ERROR_INVALID_DATA
    (0x0D, 1168), // CR_NO_SUCH_DEVNODE: ERROR_NOT_FOUND
    (0x10, 183),  // CR_ALREADY_SUCH_DEVNODE: ERROR_ALREADY_EXISTS
    (0x1A, 122),  // CR_BUFFER_SMALL: ERROR_INSUFFICIENT_BUFFER
    (0x1C, 6),    // CR_NO_REGISTRY_HANDLE: ERROR_INVALID_HANDLE
    (0x1D, 1015), // CR_REGISTRY_ERROR: ERROR_REGISTRY_CORRUPT
    (0x1E, 13),   // CR_INVALID_DEVICE_ID: ERROR_INVALID_DATA
    (0x25, 1168), // CR_NO_SUCH_VALUE: ERROR_NOT_FOUND
    (0x2E, 2),    // CR_NO_SUCH_REGISTRY_KEY: ERROR_FILE_NOT_FOUND
    (0x2F, 13),   // CR_INVALID_MACHINENAME: ERROR_INVALID_DATA
    (0x33, 5),    // CR_ACCESS_DENIED: ERROR_ACCESS_DENIED
    (0x34, 120),  // CR_CALL_NOT_IMPLEMENTED: ERROR_CALL_NOT_IMPLEMENTED
    (0x35, 13),   // CR_INVALID_PROPERTY: ERROR_INVALID_DATA
    (0x37, 1168), // CR_NO_SUCH_DEVICE_INTERFACE: ERROR_NOT_FOUND
    (0x38, 13),   // CR_INVALID_REFERENCE_STRING: ERROR_INVALID_DATA
];

/// `CR_REMOTE_COMM_FAILURE` (0x30) to `CR_NO_CM_SERVICES` (0x32) all
/// give `ERROR_SERVICE_NOT_ACTIVE` (1062, observed).
const SERVICE_NOT_ACTIVE: (core::ops::RangeInclusive<u32>, u32) = (0x30..=0x32, 1062);

/// Whether the NUL-terminated wide ID at `id` names the root: NULL, empty
/// or `HTREE\ROOT\0` without regard to case.
fn is_root(id: u64) -> bool {
    if id == 0 {
        return true;
    }
    let at = |i: usize| GuestPtr::<u16>::new(id).add(i).read();
    if at(0) == 0 {
        return true;
    }
    ROOT_ID.iter().enumerate().all(|(i, &b)| {
        let c = at(i);
        c < 0x80 && (c as u8).eq_ignore_ascii_case(&b)
    }) && at(ROOT_ID.len()) == 0
}

/// `CM_LOCATE_DEVNODE_NORMAL` to `_NOVALIDATION` (`0x0` to `0x4`).
const LOCATE_FLAGS: u32 = 0x7;
/// `CM_GETIDLIST_FILTER_*` and `CM_GETIDLIST_DONOTGENERATE` (`0x0` to
/// `0x10000040`).
const IDLIST_FLAGS: u32 = 0x1000_007F;

/// `CONFIGRET CM_Locate_DevNodeW(PDEVINST pdnDevInst, DEVINSTID_W
/// pDeviceID, ULONG ulFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Locate_DevNodeW(out: Ptr, id: Ptr, flags: u32) -> u32 {
    let out = nt_types::wide(out);
    let id = nt_types::wide(id);
    if out == 0 {
        return CR_INVALID_POINTER;
    }
    if flags & !LOCATE_FLAGS != 0 {
        return CR_INVALID_FLAG;
    }
    if is_root(id) {
        ptr::write_u32(out, ROOT);
        return CR_SUCCESS;
    }
    ptr::write_u32(out, 0);
    CR_NO_SUCH_DEVNODE
}

/// `CONFIGRET CM_Get_Device_ID_List_SizeW(PULONG pulLen, PCWSTR pszFilter,
/// ULONG ulFlags)`: 1, the empty list's NUL.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_List_SizeW(len: Ptr, _filter: Ptr, flags: u32) -> u32 {
    let len = nt_types::wide(len);
    if len == 0 {
        return CR_INVALID_POINTER;
    }
    if flags & !IDLIST_FLAGS != 0 {
        return CR_INVALID_FLAG;
    }
    ptr::write_u32(len, 1);
    CR_SUCCESS
}

/// `CONFIGRET CM_Get_Device_ID_ListW(PCWSTR pszFilter, PZZWSTR Buffer,
/// ULONG BufferLen, ULONG ulFlags)`: the empty list.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_ListW(_filter: Ptr, buffer: Ptr, len: u32, flags: u32) -> u32 {
    let buffer = nt_types::wide(buffer);
    if buffer == 0 {
        return CR_INVALID_POINTER;
    }
    if flags & !IDLIST_FLAGS != 0 {
        return CR_INVALID_FLAG;
    }
    if len == 0 {
        return CR_BUFFER_SMALL;
    }
    ptr::write_u16(buffer, 0);
    CR_SUCCESS
}

/// `CONFIGRET CM_Get_DevNode_PropertyW(DEVINST dnDevInst, const
/// DEVPROPKEY *PropertyKey, DEVPROPTYPE *PropertyType, PBYTE
/// PropertyBuffer, PULONG PropertyBufferSize, ULONG ulFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_DevNode_PropertyW(
    devinst: u32,
    key: SPtr,
    kind: Ptr,
    _buffer: Ptr,
    size: Ptr,
    flags: u32,
) -> u32 {
    let key = nt_types::wide_s(key);
    let kind = nt_types::wide(kind);
    let size = nt_types::wide(size);
    if key == 0 || kind == 0 || size == 0 {
        return CR_INVALID_POINTER;
    }
    if flags != 0 {
        return CR_INVALID_FLAG;
    }
    if devinst == ROOT { CR_NO_SUCH_VALUE } else { CR_INVALID_DEVNODE }
}

/// `DWORD CM_MapCrToWin32Err(CONFIGRET CmReturnCode, DWORD DefaultErr)`.
#[unsafe(no_mangle)]
pub extern "system" fn CM_MapCrToWin32Err(cr: u32, default: u32) -> u32 {
    if SERVICE_NOT_ACTIVE.0.contains(&cr) {
        return SERVICE_NOT_ACTIVE.1;
    }
    CR_TO_WIN32.iter().find(|&&(c, _)| c == cr).map_or(default, |&(_, e)| e)
}
