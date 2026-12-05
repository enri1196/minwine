//! The endpoint property store's keys and answers (D480 item 7, D490
//! item 3). The store is read-only and holds the properties whose values
//! minwine can give.

use nt_types::abi::{Guid, PropertyKey};

use crate::guid;
use crate::hr;

/// A `PROPERTYKEY`'s 20 bytes as programs pass and get them:
/// [`PropertyKey`]'s, the format id (Windows' GUID layout), then the
/// property id.
pub type Key = [u8; 20];

const fn key(fmtid: guid::Guid, pid: u32) -> Key {
    PropertyKey { fmtid: Guid::from_bytes(fmtid), pid }.to_bytes()
}

const DEVICE: guid::Guid = guid::of(0xA45C_254E, 0xDF1C, 0x4EFD, [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0]);

/// `PKEY_Device_FriendlyName` (`<functiondiscoverykeys_devpkey.h>`):
/// `VT_LPWSTR`, the endpoint's friendly name. The struct winmm passes
/// `IPropertyStore::GetValue`; [`PKEY_DEVICE_FRIENDLYNAME`] is its bytes.
pub const DEVICE_FRIENDLYNAME: PropertyKey = PropertyKey { fmtid: Guid::from_bytes(DEVICE), pid: 14 };
/// [`DEVICE_FRIENDLYNAME`]'s 20 bytes, as the store compares them.
pub const PKEY_DEVICE_FRIENDLYNAME: Key = DEVICE_FRIENDLYNAME.to_bytes();
/// `PKEY_Device_DeviceDesc`: documented for every endpoint but left out
/// (D480 item 7: SDL gives one name, and splitting it would invent a
/// value).
pub const PKEY_DEVICE_DEVICEDESC: Key = key(DEVICE, 2);

/// `PKEY_AudioEngine_DeviceFormat` (`<mmdeviceapi.h>`): `VT_BLOB`, a
/// `WAVEFORMATEX` (D490 item 3: the endpoint's mix format).
pub const PKEY_AUDIOENGINE_DEVICEFORMAT: Key =
    key(guid::of(0xF19F_064D, 0x082C, 0x4E27, [0xBC, 0x73, 0x68, 0x82, 0xA1, 0xBB, 0x8E, 0x4C]), 0);

/// A property the store holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prop {
    /// SDL's device name, `VT_LPWSTR`.
    FriendlyName,
    /// The mix format as a 40-byte `WAVEFORMATEXTENSIBLE`, `VT_BLOB` (D490
    /// item 3).
    DeviceFormat,
}

/// The store's properties, in `GetAt` order.
const KEYS: [(Key, Prop); 2] =
    [(PKEY_DEVICE_FRIENDLYNAME, Prop::FriendlyName), (PKEY_AUDIOENGINE_DEVICEFORMAT, Prop::DeviceFormat)];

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
pub const VT_BLOB: u16 = 65;

/// `STGM_*` access modes.
pub const STGM_READ: u32 = 0;
pub const STGM_WRITE: u32 = 1;
pub const STGM_READWRITE: u32 = 2;

/// `IMMDevice::OpenPropertyStore(stgmAccess)` (D480 item 7, amended by
/// D516): the three modes give the store (native run r4
/// `props-*-open-read`, `-write`, `-readwrite` all `0x0 set`, on a runner
/// whose user is an administrator); the store is read-only whatever the
/// mode ([`SET_VALUE`]). Anything else is "not a valid access mode",
/// `E_INVALIDARG` (r4 `props-*-open-bad 0x80070057 null`).
pub fn open_mode(stgm: u32) -> Result<(), u32> {
    match stgm {
        STGM_READ | STGM_WRITE | STGM_READWRITE => Ok(()),
        _ => Err(hr::E_INVALIDARG),
    }
}

/// `SetValue` on the store: `E_ACCESSDENIED` (r4
/// `props-*-setvalue-read-store 0x80070005`, and `m9_mmdevice`'s
/// `SetValue on the read-only store got 0x80070005`), not the storage
/// family's `STG_E_ACCESSDENIED` the page names (D516).
pub const SET_VALUE: u32 = hr::E_ACCESSDENIED;

/// `Commit` on the store: `S_OK`, nothing to write (r4 `m9_mmdevice`'s
/// `Commit on the read-only store got 0x0`, D516).
pub const COMMIT: u32 = hr::S_OK;
