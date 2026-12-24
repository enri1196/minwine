//! What minwine's older XInput DLLs share over xinput1_4 (D452): the
//! xinput9_1_0.dll of Windows (D770) and the DirectX redistributable's
//! xinput1_3.dll, xinput1_2.dll and xinput1_1.dll (D852). Each of them
//! exports `XInputGetDSoundAudioDeviceGuids`, which xinput1_4 does not have
//! (Learn, "XInput Versions"); its other exports are entries that jump
//! through the import of xinput1_4's function of the same name.

#![no_std]
#![allow(non_snake_case)]

mod imports;

use guest_common::ptr::GuestPtr;
use nt_types::Ptr;
use nt_types::abi::{Guid, XInputState};

const ERROR_BAD_ARGUMENTS: u32 = 160;
const XUSER_MAX_COUNT: u32 = 4;

/// `DWORD XInputGetDSoundAudioDeviceGuids(DWORD dwUserIndex, GUID
/// *pDSoundRenderGuid, GUID *pDSoundCaptureGuid)`: a connected controller
/// has no DirectSound headset under minwine, so both GUIDs are `GUID_NULL`
/// (Learn: "GUID_NULL if no headset is attached"); a disconnected one is
/// xinput1_4's `ERROR_DEVICE_NOT_CONNECTED`. A user index beyond 3 or a
/// NULL pointer is `ERROR_BAD_ARGUMENTS` (inferred).
pub extern "system" fn XInputGetDSoundAudioDeviceGuids(index: u32, render: Ptr, capture: Ptr) -> u32 {
    let render = nt_types::wide(render);
    let capture = nt_types::wide(capture);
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
