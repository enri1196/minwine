//! The interface and class identifiers DirectInput serves (Microsoft's
//! `<dinput.h>` values, as the probe names them).

use crate::base::Guid;

/// A GUID from its parts.
const fn of(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    Guid { data1: d1, data2: d2, data3: d3, data4: d4 }
}

const DI: [u8; 8] = [0xBF, 0xC7, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00];
const D7: [u8; 8] = [0x8E, 0x9D, 0x00, 0xC0, 0x4F, 0x68, 0x44, 0xAE];
const D8: [u8; 8] = [0xAA, 0x99, 0x5D, 0x64, 0xED, 0x36, 0x97, 0x00];
const DV8: [u8; 8] = [0xA4, 0x1B, 0x74, 0x8F, 0x73, 0xA3, 0x81, 0x79];

pub const IID_IUNKNOWN: Guid = Guid::from_bytes(com::guid::IID_IUNKNOWN);
pub const IID_ICLASSFACTORY: Guid = Guid::from_bytes(com::guid::IID_ICLASSFACTORY);

pub const CLSID_DIRECTINPUT: Guid = of(0x25E6_09E0, 0xB259, 0x11CF, DI);
pub const CLSID_DIRECTINPUTDEVICE: Guid = of(0x25E6_09E1, 0xB259, 0x11CF, DI);
pub const CLSID_DIRECTINPUT8: Guid = of(0x25E6_09E4, 0xB259, 0x11CF, DI);
pub const CLSID_DIRECTINPUTDEVICE8: Guid = of(0x25E6_09E5, 0xB259, 0x11CF, DI);

pub const IID_IDIRECTINPUTA: Guid = of(0x8952_1360, 0xAA8A, 0x11CF, DI);
pub const IID_IDIRECTINPUTW: Guid = of(0x8952_1361, 0xAA8A, 0x11CF, DI);
pub const IID_IDIRECTINPUT2A: Guid = of(0x5944_E662, 0xAA8A, 0x11CF, DI);
pub const IID_IDIRECTINPUT2W: Guid = of(0x5944_E663, 0xAA8A, 0x11CF, DI);
pub const IID_IDIRECTINPUT7A: Guid = of(0x9A4C_B684, 0x236D, 0x11D3, D7);
pub const IID_IDIRECTINPUT7W: Guid = of(0x9A4C_B685, 0x236D, 0x11D3, D7);
pub const IID_IDIRECTINPUT8A: Guid = of(0xBF79_8030, 0x483A, 0x4DA2, D8);
pub const IID_IDIRECTINPUT8W: Guid = of(0xBF79_8031, 0x483A, 0x4DA2, D8);

pub const IID_IDIRECTINPUTDEVICEA: Guid = of(0x5944_E680, 0xC92E, 0x11CF, DI);
pub const IID_IDIRECTINPUTDEVICEW: Guid = of(0x5944_E681, 0xC92E, 0x11CF, DI);
pub const IID_IDIRECTINPUTDEVICE2A: Guid = of(0x5944_E682, 0xC92E, 0x11CF, DI);
pub const IID_IDIRECTINPUTDEVICE2W: Guid = of(0x5944_E683, 0xC92E, 0x11CF, DI);
pub const IID_IDIRECTINPUTDEVICE7A: Guid = of(0x57D7_C6BC, 0x2356, 0x11D3, D7);
pub const IID_IDIRECTINPUTDEVICE7W: Guid = of(0x57D7_C6BD, 0x2356, 0x11D3, D7);
pub const IID_IDIRECTINPUTDEVICE8A: Guid = of(0x54D4_1080, 0xDC15, 0x4833, DV8);
pub const IID_IDIRECTINPUTDEVICE8W: Guid = of(0x54D4_1081, 0xDC15, 0x4833, DV8);

/// Which pointer of an object an IID asks for: `Some(true)` the W one,
/// `Some(false)` the A one, `None` an interface the object does not have.
/// IUnknown is the W pointer (r2 `qi8-unknown-*`).
pub fn pointer_for(iid: &Guid, w: &[Guid], a: &[Guid]) -> Option<bool> {
    if *iid == IID_IUNKNOWN || w.contains(iid) {
        Some(true)
    } else if a.contains(iid) {
        Some(false)
    } else {
        None
    }
}

/// The IDirectInput8 object's interfaces (D460).
pub const DI8_W: [Guid; 1] = [IID_IDIRECTINPUT8W];
pub const DI8_A: [Guid; 1] = [IID_IDIRECTINPUT8A];
/// The legacy IDirectInput object's: 1, 2 and 7 (D460).
pub const DI_W: [Guid; 3] = [IID_IDIRECTINPUTW, IID_IDIRECTINPUT2W, IID_IDIRECTINPUT7W];
pub const DI_A: [Guid; 3] = [IID_IDIRECTINPUTA, IID_IDIRECTINPUT2A, IID_IDIRECTINPUT7A];
/// The IDirectInputDevice8 object's.
pub const DEV8_W: [Guid; 1] = [IID_IDIRECTINPUTDEVICE8W];
pub const DEV8_A: [Guid; 1] = [IID_IDIRECTINPUTDEVICE8A];
/// The legacy device's: 1, 2 and 7.
pub const DEV_W: [Guid; 3] = [IID_IDIRECTINPUTDEVICEW, IID_IDIRECTINPUTDEVICE2W, IID_IDIRECTINPUTDEVICE7W];
pub const DEV_A: [Guid; 3] = [IID_IDIRECTINPUTDEVICEA, IID_IDIRECTINPUTDEVICE2A, IID_IDIRECTINPUTDEVICE7A];
