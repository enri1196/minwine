//! Our cfgmgr32.dll (M10 target program, D770): the device-node calls Intel's
//! a third-party library and a third-party library libraries import to find an Intel adapter.
//!
//! minwine has no Plug and Play device tree (D764): only the root device
//! node exists, with no children and no property but its ID, so
//!
//! - the device ID lists are empty (one NUL, size 1);
//! - `CM_Locate_DevNodeW` of the root (a NULL or empty ID, or
//!   `HTREE\ROOT\0`, Learn) succeeds with [`DevInst::ROOT`] (observed: the root
//!   is found, native run 48516471360, D778; the handle's value is
//!   inferred); any other ID is `CR_NO_SUCH_DEVNODE`, and text that is no ID
//!   `CR_INVALID_DEVICE_ID`;
//! - `CM_Get_DevNode_PropertyW` answers `CR_INVALID_DEVNODE` for a node
//!   that is not the root and `CR_NO_SUCH_VALUE` for the root's properties
//!   but its instance ID (a limit of minwine's, which stores none);
//! - `CM_MapCrToWin32Err` maps the codes to Win32 errors by Windows'
//!   table, observed for every code from 0x00 to 0x3B (native run
//!   48516471360, D778), and any other to the caller's default.
//!
//! The codes for bad pointers, flags and filters, and which one comes first, are
//! Windows' (native run L1, D1442).

#![no_std]
#![allow(non_snake_case)]

mod ptr;

use nt_types::abi::{Guid, PropertyKey};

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
    const FAILURE: ConfigRet = ConfigRet(0x13);
    const BUFFER_SMALL: ConfigRet = ConfigRet(0x1A);
    const NO_REGISTRY_HANDLE: ConfigRet = ConfigRet(0x1C);
    const REGISTRY_ERROR: ConfigRet = ConfigRet(0x1D);
    const INVALID_DEVICE_ID: ConfigRet = ConfigRet(0x1E);
    const INVALID_DATA: ConfigRet = ConfigRet(0x1F);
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

const BACKSLASH: u16 = b'\\' as u16;
const SPACE: u16 = b' ' as u16;
const COMMA: u16 = b',' as u16;

/// Whether the NUL-terminated `text` is `enumerator\device\instance`, as a
/// device instance ID is (Learn), without a space or a comma (observed, native
/// run B1). That its parts are not empty is inferred.
fn is_device_id(text: GuestPtr<u16>) -> bool {
    let (mut parts, mut len) = (0, 0);
    for i in 0.. {
        match text.add(i).read() {
            BACKSLASH | 0 if len == 0 => return false,
            0 => break,
            SPACE | COMMA => return false,
            BACKSLASH => (parts, len) = (parts + 1, 0),
            _ => len += 1,
        }
    }
    parts == 2
}

/// Whether the NUL-terminated `text` is a GUID in braces.
fn is_guid(text: GuestPtr<u16>) -> bool {
    const FORM: &[u8; 38] = b"{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}";
    FORM.iter().enumerate().all(|(i, &form)| {
        let c = text.add(i).read();
        if form == b'x' { u8::try_from(c).is_ok_and(|c| c.is_ascii_hexdigit()) } else { c == u16::from(form) }
    }) && text.add(FORM.len()).read() == 0
}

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

/// `CM_GETIDLIST_FILTER_*` and `CM_GETIDLIST_DONOTGENERATE`: which devices a
/// list is of.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct ListOf(u32);

impl ListOf {
    const ENUMERATOR: u32 = 0x1;
    const SERVICE: u32 = 0x2;
    const CLASS: u32 = 0x200;
    /// The devices that have to do with one: `_EJECTRELATIONS`,
    /// `_REMOVALRELATIONS`, `_POWERRELATIONS`, `_BUSRELATIONS` and
    /// `_TRANSPORTRELATIONS`.
    const RELATIONS: u32 = 0x4 | 0x8 | 0x10 | 0x20 | 0x80;
    /// With `DONOTGENERATE` (0x10000040) and `PRESENT` (0x100).
    const KNOWN: u32 = 0x1000_0140 | Self::ENUMERATOR | Self::SERVICE | Self::CLASS | Self::RELATIONS;

    fn is_known(self) -> bool {
        self.0 & !Self::KNOWN == 0
    }

    fn has(self, flags: u32) -> bool {
        self.0 & flags != 0
    }

    /// Whether there is a list of the devices that `filter` picks. It is empty,
    /// but no device has any relations.
    fn look(self, filter: GuestPtr<u16>) -> ConfigRet {
        if self.has(Self::RELATIONS) {
            return ConfigRet::NO_SUCH_VALUE;
        }
        // Without one of these the filter is not looked at.
        if self.has(Self::ENUMERATOR | Self::SERVICE | Self::CLASS) && filter.is_null() {
            return ConfigRet::INVALID_POINTER;
        }
        if self.has(Self::CLASS) && !is_guid(filter) {
            return ConfigRet::INVALID_DATA;
        }
        ConfigRet::SUCCESS
    }
}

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
    if is_device_id(id) { ConfigRet::NO_SUCH_DEVNODE } else { ConfigRet::INVALID_DEVICE_ID }
}

/// `CONFIGRET CM_Get_Device_ID_List_SizeW(PULONG pulLen, PCWSTR pszFilter,
/// ULONG ulFlags)`: 1, the empty list's NUL; 0 when there is no list.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_List_SizeW(len: GuestPtr<u32>, filter: GuestPtr<u16>, of: ListOf) -> ConfigRet {
    if len.is_null() {
        return ConfigRet::INVALID_POINTER;
    }
    if !of.is_known() {
        return ConfigRet::INVALID_FLAG;
    }
    len.write(0);
    let r = of.look(filter);
    if r == ConfigRet::SUCCESS {
        len.write(1);
    }
    r
}

/// `CONFIGRET CM_Get_Device_ID_ListW(PCWSTR pszFilter, PZZWSTR Buffer,
/// ULONG BufferLen, ULONG ulFlags)`: the empty list, also when there is none. A
/// buffer of no length is `CR_INVALID_POINTER`.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_Device_ID_ListW(
    filter: GuestPtr<u16>,
    buffer: GuestPtr<u16>,
    len: u32,
    of: ListOf,
) -> ConfigRet {
    if buffer.is_null() || len == 0 {
        return ConfigRet::INVALID_POINTER;
    }
    if !of.is_known() {
        return ConfigRet::INVALID_FLAG;
    }
    buffer.write(0);
    of.look(filter)
}

/// `DEVPKEY_Device_InstanceId` (`devpkey.h`).
const INSTANCE_ID: PropertyKey = PropertyKey {
    fmtid: Guid::from_bytes([
        0xC8, 0x4F, 0xC3, 0x78, 0x4A, 0x10, 0xCA, 0x4A, 0x9E, 0xA4, 0x52, 0x4D, 0x52, 0x99, 0x6E, 0x57,
    ]),
    pid: 256,
};
const DEVPROP_TYPE_STRING: u32 = 0x12;

/// `CONFIGRET CM_Get_DevNode_PropertyW(DEVINST dnDevInst, const
/// DEVPROPKEY *PropertyKey, DEVPROPTYPE *PropertyType, PBYTE
/// PropertyBuffer, PULONG PropertyBufferSize, ULONG ulFlags)`. A `DEVPROPKEY`
/// is laid out as a `PROPERTYKEY`. A property that the node does not have makes
/// the size 0 and leaves the type.
#[unsafe(no_mangle)]
pub extern "system" fn CM_Get_DevNode_PropertyW(
    node: DevInst,
    key: GuestPtr<PropertyKey>,
    kind: GuestPtr<u32>,
    buffer: GuestPtr<u8>,
    size: GuestPtr<u32>,
    flags: u32,
) -> ConfigRet {
    if kind.is_null() || size.is_null() {
        return ConfigRet::INVALID_POINTER;
    }
    if flags != 0 {
        return ConfigRet::INVALID_FLAG;
    }
    if node != DevInst::ROOT {
        return ConfigRet::INVALID_DEVNODE;
    }
    let room = size.read();
    if buffer.is_null() && room != 0 {
        return ConfigRet::INVALID_POINTER;
    }
    if key.is_null() {
        return ConfigRet::FAILURE;
    }
    if key.read() != INSTANCE_ID {
        size.write(0);
        return ConfigRet::NO_SUCH_VALUE;
    }
    kind.write(DEVPROP_TYPE_STRING);
    let units = ROOT_ID.iter().chain(&[0]).map(|&b| u16::from(b));
    let need = 2 * (ROOT_ID.len() as u32 + 1);
    size.write(need);
    if room < need {
        return ConfigRet::BUFFER_SMALL;
    }
    units.enumerate().for_each(|(i, c)| buffer.cast::<u16>().add(i).write(c));
    ConfigRet::SUCCESS
}

/// `DWORD CM_MapCrToWin32Err(CONFIGRET CmReturnCode, DWORD DefaultErr)`.
#[unsafe(no_mangle)]
pub extern "system" fn CM_MapCrToWin32Err(cr: ConfigRet, default: u32) -> u32 {
    if (ConfigRet::REMOTE_COMM_FAILURE..=ConfigRet::NO_CM_SERVICES).contains(&cr) {
        return ERROR_SERVICE_NOT_ACTIVE;
    }
    CR_TO_WIN32.iter().find(|&&(c, _)| c == cr).map_or(default, |&(_, e)| e)
}
