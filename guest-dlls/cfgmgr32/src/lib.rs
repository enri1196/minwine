//! Our cfgmgr32.dll (M10 target program, D770): the device-node calls Intel's
//! a third-party library and a third-party library libraries import to find an Intel adapter.
//!
//! minwine has no Plug and Play device tree (D764): only the root device
//! node exists, with no children and no properties, so
//!
//! - the device ID lists are empty (one NUL, size 1);
//! - `CM_Locate_DevNodeW` of the root (a NULL or empty ID, or
//!   `HTREE\ROOT\0`, Learn) succeeds with [`DevInst::ROOT`] (observed: the root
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

mod ptr;

use nt_types::abi::PropertyKey;

use ptr::GuestPtr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

/// A `CONFIGRET`. A program may pass any number to `CM_MapCrToWin32Err`, so it
/// is no enum.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd)]
#[repr(transparent)]
pub struct ConfigRet(u32);

impl ConfigRet {
    const SUCCESS: ConfigRet = ConfigRet(0x00);
    const OUT_OF_MEMORY: ConfigRet = ConfigRet(0x02);
    const INVALID_POINTER: ConfigRet = ConfigRet(0x03);
    const INVALID_FLAG: ConfigRet = ConfigRet(0x04);
    const INVALID_DEVNODE: ConfigRet = ConfigRet(0x05);
    const NO_SUCH_DEVNODE: ConfigRet = ConfigRet(0x0D);
    const ALREADY_SUCH_DEVNODE: ConfigRet = ConfigRet(0x10);
    const BUFFER_SMALL: ConfigRet = ConfigRet(0x1A);
    const NO_REGISTRY_HANDLE: ConfigRet = ConfigRet(0x1C);
    const REGISTRY_ERROR: ConfigRet = ConfigRet(0x1D);
    const INVALID_DEVICE_ID: ConfigRet = ConfigRet(0x1E);
    const NO_SUCH_VALUE: ConfigRet = ConfigRet(0x25);
    const NO_SUCH_REGISTRY_KEY: ConfigRet = ConfigRet(0x2E);
    const INVALID_MACHINENAME: ConfigRet = ConfigRet(0x2F);
    const REMOTE_COMM_FAILURE: ConfigRet = ConfigRet(0x30);
    const NO_CM_SERVICES: ConfigRet = ConfigRet(0x32);
    const ACCESS_DENIED: ConfigRet = ConfigRet(0x33);
    const CALL_NOT_IMPLEMENTED: ConfigRet = ConfigRet(0x34);
    const INVALID_PROPERTY: ConfigRet = ConfigRet(0x35);
    const NO_SUCH_DEVICE_INTERFACE: ConfigRet = ConfigRet(0x37);
    const INVALID_REFERENCE_STRING: ConfigRet = ConfigRet(0x38);
}

/// A `DEVINST`: a node of the device tree.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct DevInst(u32);

impl DevInst {
    const NONE: DevInst = DevInst(0);
    /// The root device node's (inferred: m10_witcher_imports observes
    /// Windows').
    const ROOT: DevInst = DevInst(1);
}

/// The root's device instance ID (Learn, `CM_Locate_DevNodeW`).
const ROOT_ID: &[u8] = b"HTREE\\ROOT\\0";

/// `CM_MapCrToWin32Err`'s table: (`CONFIGRET`, Win32 error), observed on
/// Windows for every code from 0x00 to 0x3B (native run 48516471360);
/// the codes not listed give the caller's default.
const CR_TO_WIN32: [(ConfigRet, u32); 19] = [
    (ConfigRet::SUCCESS, 0),
    (ConfigRet::OUT_OF_MEMORY, 8),               // ERROR_NOT_ENOUGH_MEMORY
    (ConfigRet::INVALID_POINTER, 1784),          // ERROR_INVALID_USER_BUFFER
    (ConfigRet::INVALID_FLAG, 1004),             // ERROR_INVALID_FLAGS
    (ConfigRet::INVALID_DEVNODE, 13),            // ERROR_INVALID_DATA
    (ConfigRet::NO_SUCH_DEVNODE, 1168),          // ERROR_NOT_FOUND
    (ConfigRet::ALREADY_SUCH_DEVNODE, 183),      // ERROR_ALREADY_EXISTS
    (ConfigRet::BUFFER_SMALL, 122),              // ERROR_INSUFFICIENT_BUFFER
    (ConfigRet::NO_REGISTRY_HANDLE, 6),          // ERROR_INVALID_HANDLE
    (ConfigRet::REGISTRY_ERROR, 1015),           // ERROR_REGISTRY_CORRUPT
    (ConfigRet::INVALID_DEVICE_ID, 13),          // ERROR_INVALID_DATA
    (ConfigRet::NO_SUCH_VALUE, 1168),            // ERROR_NOT_FOUND
    (ConfigRet::NO_SUCH_REGISTRY_KEY, 2),        // ERROR_FILE_NOT_FOUND
    (ConfigRet::INVALID_MACHINENAME, 13),        // ERROR_INVALID_DATA
    (ConfigRet::ACCESS_DENIED, 5),               // ERROR_ACCESS_DENIED
    (ConfigRet::CALL_NOT_IMPLEMENTED, 120),      // ERROR_CALL_NOT_IMPLEMENTED
    (ConfigRet::INVALID_PROPERTY, 13),           // ERROR_INVALID_DATA
    (ConfigRet::NO_SUCH_DEVICE_INTERFACE, 1168), // ERROR_NOT_FOUND
    (ConfigRet::INVALID_REFERENCE_STRING, 13),   // ERROR_INVALID_DATA
];

/// What `CR_REMOTE_COMM_FAILURE` (0x30) to `CR_NO_CM_SERVICES` (0x32) all
/// give (observed).
const ERROR_SERVICE_NOT_ACTIVE: u32 = 1062;

/// Whether the NUL-terminated wide ID at `id` names the root: NULL, empty
/// or `HTREE\ROOT\0` without regard to case.
fn is_root(id: GuestPtr<u16>) -> bool {
    if id.is_null() {
        return true;
    }
    let at = |i: usize| id.add(i).read();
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
pub extern "system" fn CM_Locate_DevNodeW(out: GuestPtr<DevInst>, id: GuestPtr<u16>, flags: u32) -> ConfigRet {
    if out.is_null() {
        return ConfigRet::INVALID_POINTER;
    }
    if flags & !LOCATE_FLAGS != 0 {
        return ConfigRet::INVALID_FLAG;
    }
    if is_root(id) {
        out.write(DevInst::ROOT);
        return ConfigRet::SUCCESS;
    }
    out.write(DevInst::NONE);
    ConfigRet::NO_SUCH_DEVNODE
}

/// `CONFIGRET CM_Get_Device_ID_List_SizeW(PULONG pulLen, PCWSTR pszFilter,
/// ULONG ulFlags)`: 1, the empty list's NUL.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_List_SizeW(
    len: GuestPtr<u32>,
    _filter: GuestPtr<u16>,
    flags: u32,
) -> ConfigRet {
    if len.is_null() {
        return ConfigRet::INVALID_POINTER;
    }
    if flags & !IDLIST_FLAGS != 0 {
        return ConfigRet::INVALID_FLAG;
    }
    len.write(1);
    ConfigRet::SUCCESS
}

/// `CONFIGRET CM_Get_Device_ID_ListW(PCWSTR pszFilter, PZZWSTR Buffer,
/// ULONG BufferLen, ULONG ulFlags)`: the empty list.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_ListW(
    _filter: GuestPtr<u16>,
    buffer: GuestPtr<u16>,
    len: u32,
    flags: u32,
) -> ConfigRet {
    if buffer.is_null() {
        return ConfigRet::INVALID_POINTER;
    }
    if flags & !IDLIST_FLAGS != 0 {
        return ConfigRet::INVALID_FLAG;
    }
    if len == 0 {
        return ConfigRet::BUFFER_SMALL;
    }
    buffer.write(0);
    ConfigRet::SUCCESS
}

/// `CONFIGRET CM_Get_DevNode_PropertyW(DEVINST dnDevInst, const
/// DEVPROPKEY *PropertyKey, DEVPROPTYPE *PropertyType, PBYTE
/// PropertyBuffer, PULONG PropertyBufferSize, ULONG ulFlags)`. A `DEVPROPKEY`
/// is laid out as a `PROPERTYKEY`.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_DevNode_PropertyW(
    node: DevInst,
    key: GuestPtr<PropertyKey>,
    kind: GuestPtr<u32>,
    _buffer: GuestPtr<u8>,
    size: GuestPtr<u32>,
    flags: u32,
) -> ConfigRet {
    if key.is_null() || kind.is_null() || size.is_null() {
        return ConfigRet::INVALID_POINTER;
    }
    if flags != 0 {
        return ConfigRet::INVALID_FLAG;
    }
    if node == DevInst::ROOT { ConfigRet::NO_SUCH_VALUE } else { ConfigRet::INVALID_DEVNODE }
}

/// `DWORD CM_MapCrToWin32Err(CONFIGRET CmReturnCode, DWORD DefaultErr)`.
#[unsafe(no_mangle)]
pub extern "system" fn CM_MapCrToWin32Err(cr: ConfigRet, default: u32) -> u32 {
    if (ConfigRet::REMOTE_COMM_FAILURE..=ConfigRet::NO_CM_SERVICES).contains(&cr) {
        return ERROR_SERVICE_NOT_ACTIVE;
    }
    CR_TO_WIN32.iter().find(|&&(c, _)| c == cr).map_or(default, |&(_, e)| e)
}
