//! Our cfgmgr32.dll (M10 Witcher 3, D770): the device-node calls Intel's
//! XeSS and XeLL libraries import to find an Intel adapter.
//!
//! minwine has no Plug and Play device tree (D764): no device instance ID
//! exists and no device node can be located, so
//!
//! - the device ID lists are empty (one NUL, size 1);
//! - `CM_Locate_DevNodeW` answers `CR_NO_SUCH_DEVNODE`, for the root too
//!   (a limit of minwine's: Windows always has `HTREE\ROOT\0`);
//! - `CM_Get_DevNode_PropertyW` answers `CR_INVALID_DEVNODE` for every
//!   node;
//! - `CM_MapCrToWin32Err` maps the codes these return, and the common
//!   others, to Win32 errors (inferred table; m10_witcher_imports observes
//!   Windows' for every code), and any other to the caller's default.
//!
//! A NULL out pointer is `CR_INVALID_POINTER` and an unknown flag
//! `CR_INVALID_FLAG` (Learn's codes; the order of the checks is inferred).

#![no_std]
#![allow(non_snake_case)]

use guest_common::ptr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

const CR_SUCCESS: u32 = 0x00;
const CR_OUT_OF_MEMORY: u32 = 0x02;
const CR_INVALID_POINTER: u32 = 0x03;
const CR_INVALID_FLAG: u32 = 0x04;
const CR_INVALID_DEVNODE: u32 = 0x05;
const CR_NO_SUCH_DEVNODE: u32 = 0x0D;
const CR_BUFFER_SMALL: u32 = 0x1A;
const CR_INVALID_DEVICE_ID: u32 = 0x1E;
const CR_INVALID_DATA: u32 = 0x1F;
const CR_NO_SUCH_VALUE: u32 = 0x25;
const CR_NO_SUCH_REGISTRY_KEY: u32 = 0x2E;
const CR_ACCESS_DENIED: u32 = 0x33;
const CR_CALL_NOT_IMPLEMENTED: u32 = 0x34;
const CR_INVALID_PROPERTY: u32 = 0x35;

/// `CM_LOCATE_DEVNODE_NORMAL` to `_NOVALIDATION` (`0x0` to `0x4`).
const LOCATE_FLAGS: u32 = 0x7;
/// `CM_GETIDLIST_FILTER_*` and `CM_GETIDLIST_DONOTGENERATE` (`0x0` to
/// `0x10000040`).
const IDLIST_FLAGS: u32 = 0x1000_007F;

/// `CONFIGRET CM_Locate_DevNodeW(PDEVINST pdnDevInst, DEVINSTID_W
/// pDeviceID, ULONG ulFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Locate_DevNodeW(out: u64, _id: u64, flags: u32) -> u32 {
    if out == 0 {
        return CR_INVALID_POINTER;
    }
    if flags & !LOCATE_FLAGS != 0 {
        return CR_INVALID_FLAG;
    }
    ptr::write_u32(out, 0);
    CR_NO_SUCH_DEVNODE
}

/// `CONFIGRET CM_Get_Device_ID_List_SizeW(PULONG pulLen, PCWSTR pszFilter,
/// ULONG ulFlags)`: 1, the empty list's NUL.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_List_SizeW(len: u64, _filter: u64, flags: u32) -> u32 {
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
pub extern "system" fn CM_Get_Device_ID_ListW(_filter: u64, buffer: u64, len: u32, flags: u32) -> u32 {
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
    _devinst: u32,
    key: u64,
    kind: u64,
    _buffer: u64,
    size: u64,
    flags: u32,
) -> u32 {
    if key == 0 || kind == 0 || size == 0 {
        return CR_INVALID_POINTER;
    }
    if flags != 0 {
        return CR_INVALID_FLAG;
    }
    CR_INVALID_DEVNODE
}

/// `DWORD CM_MapCrToWin32Err(CONFIGRET CmReturnCode, DWORD DefaultErr)`.
#[unsafe(no_mangle)]
pub extern "system" fn CM_MapCrToWin32Err(cr: u32, default: u32) -> u32 {
    match cr {
        CR_SUCCESS => 0,
        CR_OUT_OF_MEMORY => 8,
        CR_INVALID_POINTER => 1784,
        CR_INVALID_FLAG => 1004,
        CR_INVALID_DEVNODE | CR_INVALID_DEVICE_ID | CR_INVALID_DATA | CR_INVALID_PROPERTY => 13,
        CR_NO_SUCH_DEVNODE | CR_NO_SUCH_VALUE => 1168,
        CR_BUFFER_SMALL => 122,
        CR_NO_SUCH_REGISTRY_KEY => 2,
        CR_ACCESS_DENIED => 5,
        CR_CALL_NOT_IMPLEMENTED => 120,
        _ => default,
    }
}
