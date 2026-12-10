//! Our xinput9_1_0.dll (M10 Witcher 3, D770): the XInput 9.1.0 functions.
//! On Windows they are the DLL's own code at ordinals 2 to 5 (task29 run
//! r1); here three are entries that jump through the import of xinput1_4's
//! function of the same name (D452), and
//! `XInputGetDSoundAudioDeviceGuids` is answered from xinput1_4's state.

#![no_std]
#![allow(non_snake_case)]

#[allow(dead_code)]
mod imports;

use guest_common::ptr::GuestPtr;
use nt_types::abi::{Guid, XInputState};

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// Each an assembly label `x9_<name>` that jumps through the import of
// xinput1_4's function of the same name, exported as `<name> =
// x9_<name> @N`: a Rust function of that name would be the import's own
// symbol (as advapi32's, D667 item 1).
guest_common::own_entry! {
    import "x9_":
    XInputGetCapabilities,
    XInputGetState,
    XInputSetState,
}

// `XInputGetDSoundAudioDeviceGuids` at its ordinal (as xinput1_4's, D453).
guest_common::own_entry! {
    XInputGetDSoundAudioDeviceGuids,
}

const ERROR_BAD_ARGUMENTS: u32 = 160;
const XUSER_MAX_COUNT: u32 = 4;

/// `DWORD XInputGetDSoundAudioDeviceGuids(DWORD dwUserIndex, GUID
/// *pDSoundRenderGuid, GUID *pDSoundCaptureGuid)`: a connected controller
/// has no DirectSound headset under minwine, so both GUIDs are `GUID_NULL`
/// (Learn: "GUID_NULL if no headset is attached"); a disconnected one is
/// xinput1_4's `ERROR_DEVICE_NOT_CONNECTED`. A user index beyond 3 or a
/// NULL pointer is `ERROR_BAD_ARGUMENTS` (inferred).
pub extern "system" fn XInputGetDSoundAudioDeviceGuids(index: u32, render: u64, capture: u64) -> u32 {
    if index >= XUSER_MAX_COUNT || render == 0 || capture == 0 {
        return ERROR_BAD_ARGUMENTS;
    }
    let mut state = XInputState::default();
    let r = imports::XInputGetState(index, guest_common::ptr::addr_of(&mut state));
    if r != 0 {
        return r;
    }
    GuestPtr::<Guid>::new(render).write(Guid::default());
    GuestPtr::<Guid>::new(capture).write(Guid::default());
    0
}
