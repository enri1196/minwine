//! The endpoint property store's keys and answers (D480 item 7). The store
//! is read-only and holds the properties whose values SDL supplies.

use crate::guid;
use crate::hr;

/// A `PROPERTYKEY`: the format id (16 bytes, Windows' GUID layout), then
/// the property id (u32, little-endian).
pub type Key = [u8; 20];

const fn key(fmtid: guid::Guid, pid: u32) -> Key {
    let p = pid.to_le_bytes();
    let mut k = [0u8; 20];
    let mut i = 0;
    while i < 16 {
        k[i] = fmtid[i];
        i += 1;
    }
    k[16] = p[0];
    k[17] = p[1];
    k[18] = p[2];
    k[19] = p[3];
    k
}

const DEVICE: guid::Guid = guid::of(0xA45C_254E, 0xDF1C, 0x4EFD, [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0]);

/// `PKEY_Device_FriendlyName` (`<functiondiscoverykeys_devpkey.h>`):
/// `VT_LPWSTR`, the endpoint's friendly name.
pub const PKEY_DEVICE_FRIENDLYNAME: Key = key(DEVICE, 14);
/// `PKEY_Device_DeviceDesc`: documented for every endpoint but left out
/// (D480 item 7: SDL gives one name, and splitting it would invent a
/// value).
pub const PKEY_DEVICE_DEVICEDESC: Key = key(DEVICE, 2);

/// A property the store holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prop {
    /// SDL's device name, `VT_LPWSTR`.
    FriendlyName,
}

/// The store's properties, in `GetAt` order.
const KEYS: [(Key, Prop); 1] = [(PKEY_DEVICE_FRIENDLYNAME, Prop::FriendlyName)];

/// `GetCount`.
pub fn count() -> u32 {
    KEYS.len() as u32
}

/// `GetAt(iProp)`: the key, or `E_INVALIDARG` at or past the count (to
/// check, r2 `props-*-getat-past`).
pub fn key_at(i: u32) -> Result<Key, u32> {
    KEYS.get(i as usize).map(|&(k, _)| k).ok_or(hr::E_INVALIDARG)
}

/// `GetValue(key)`: the property, or `None` for a key the store lacks,
/// which is `S_OK` with `VT_EMPTY`.
pub fn lookup(k: &Key) -> Option<Prop> {
    KEYS.iter().find(|(x, _)| x == k).map(|&(_, p)| p)
}

/// `VARTYPE`s the store gives.
pub const VT_EMPTY: u16 = 0;
pub const VT_LPWSTR: u16 = 31;

/// `STGM_*` access modes.
pub const STGM_READ: u32 = 0;
pub const STGM_WRITE: u32 = 1;
pub const STGM_READWRITE: u32 = 2;

/// `IMMDevice::OpenPropertyStore(stgmAccess)`: read gives the store; write
/// and read/write are refused as for a client that is not an administrator
/// (`E_ACCESSDENIED`, to check: r2 `props-*-open-write`); anything else is
/// "not a valid access mode", `E_INVALIDARG`.
pub fn open_mode(stgm: u32) -> Result<(), u32> {
    match stgm {
        STGM_READ => Ok(()),
        STGM_WRITE | STGM_READWRITE => Err(hr::E_ACCESSDENIED),
        _ => Err(hr::E_INVALIDARG),
    }
}

/// `SetValue` and `Commit` on the read-only store.
pub const READ_ONLY: u32 = hr::STG_E_ACCESSDENIED;
