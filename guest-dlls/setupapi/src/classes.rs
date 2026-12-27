//! `SetupDiClassGuidsFromNameA/W` (D958): a setup class's GUID by its name.

use nt_types::abi::Guid;

use crate::device::{Kind, guid};
use crate::error::{Error, bool_of};
use crate::ptr::GuestPtr;
use crate::text::{Chars, Text, same};

/// The setup classes `SetupDiClassGuidsFromNameA/W` knows (D958): each
/// class's `Class` name and GUID, the system-defined device setup classes
/// Learn lists ("System-Defined Device Setup Classes Available to
/// Vendors"; the GUIDs are `devguid.h`'s). Windows reads the names from
/// the `Class` values under `HKLM\SYSTEM\CurrentControlSet\Control\Class`;
/// minwine's registry has no such keys, so the table stands in for them.
const CLASSES: [(&str, Guid); 24] = [
    ("Battery", guid(0x7263_1e54, 0x78a4, 0x11d0, [0xbc, 0xf7, 0x00, 0xaa, 0x00, 0xb7, 0xb3, 0x2a])),
    ("Biometric", guid(0x53d2_9ef7, 0x377c, 0x4d14, [0x86, 0x4b, 0xeb, 0x3a, 0x85, 0x76, 0x93, 0x59])),
    ("Bluetooth", guid(0xe0cb_f06c, 0xcd8b, 0x4647, [0xbb, 0x8a, 0x26, 0x3b, 0x43, 0xf0, 0xf9, 0x74])),
    ("Camera", guid(0xca3e_7ab9, 0xb4c3, 0x4ae6, [0x82, 0x51, 0x57, 0x9e, 0xf9, 0x33, 0x89, 0x0f])),
    ("CDROM", guid(0x4d36_e965, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Computer", guid(0x4d36_e966, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("DiskDrive", guid(0x4d36_e967, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Display", guid(0x4d36_e968, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Firmware", guid(0xf2e7_dd72, 0x6468, 0x4e36, [0xb6, 0xf1, 0x64, 0x88, 0xf4, 0x2c, 0x1b, 0x52])),
    ("HDC", guid(0x4d36_e96a, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("HIDClass", Kind::Hid.class()),
    ("Image", guid(0x6bdd_1fc6, 0x810f, 0x11d0, [0xbe, 0xc7, 0x08, 0x00, 0x2b, 0xe2, 0x09, 0x2f])),
    ("Keyboard", guid(0x4d36_e96b, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("MEDIA", guid(0x4d36_e96c, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Monitor", Kind::Monitor.class()),
    ("Mouse", guid(0x4d36_e96f, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Net", guid(0x4d36_e972, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Ports", guid(0x4d36_e978, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Printer", guid(0x4d36_e979, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("Processor", guid(0x5012_7dc3, 0x0f36, 0x415e, [0xa6, 0xcc, 0x4c, 0xb3, 0xbe, 0x91, 0x0b, 0x65])),
    ("SCSIAdapter", guid(0x4d36_e97b, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("System", guid(0x4d36_e97d, 0xe325, 0x11ce, [0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18])),
    ("USB", guid(0x36fc_9e60, 0xc465, 0x11cf, [0x80, 0x56, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00])),
    ("Volume", guid(0x71a2_7cdd, 0x812a, 0x11d0, [0xbe, 0xc7, 0x08, 0x00, 0x2b, 0xe2, 0x09, 0x2f])),
];

/// `SetupDiClassGuidsFromNameA/W`'s body (D958). The class GUIDs named `name`,
/// case ignored: `*RequiredSize` (when given) gets their count, then a list too
/// short for them is FALSE with `ERROR_INSUFFICIENT_BUFFER` (Learn's two-call
/// pattern; the code is inferred), else they are copied and the call is TRUE. A
/// name no class has is TRUE with a count of 0 (inferred); a NULL name, or a
/// NULL list with a size, is `ERROR_INVALID_PARAMETER` (inferred).
fn class_guids_from_name(name: Chars, list: GuestPtr<Guid>, size: u32, required: GuestPtr<u32>) -> Result<(), Error> {
    if name.is_null() || (list.is_null() && size != 0) {
        return Err(Error::InvalidParameter);
    }
    let named = |name: Text| CLASSES.iter().find(|(class, _)| same(name.units(), Text::from(*class).units()));
    let found = Text::read(name).and_then(named);
    if !required.is_null() {
        required.write(found.is_some().into());
    }
    if let Some((_, guid)) = found {
        if size == 0 {
            return Err(Error::InsufficientBuffer);
        }
        list.write(*guid);
    }
    Ok(())
}

/// `BOOL SetupDiClassGuidsFromNameA(PCSTR ClassName, LPGUID ClassGuidList,
/// DWORD ClassGuidListSize, PDWORD RequiredSize)` (D958): God of War
/// Ragnarök's PS PC SDK asks for `processor`'s.
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiClassGuidsFromNameA(
    name: GuestPtr<u8>,
    list: GuestPtr<Guid>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    bool_of(class_guids_from_name(Chars::Ansi(name), list, size, required))
}

/// `BOOL SetupDiClassGuidsFromNameW(PCWSTR ClassName, LPGUID ClassGuidList,
/// DWORD ClassGuidListSize, PDWORD RequiredSize)` (D958).
#[unsafe(no_mangle)]
pub extern "system" fn SetupDiClassGuidsFromNameW(
    name: GuestPtr<u16>,
    list: GuestPtr<Guid>,
    size: u32,
    required: GuestPtr<u32>,
) -> u32 {
    bool_of(class_guids_from_name(Chars::Wide(name), list, size, required))
}
