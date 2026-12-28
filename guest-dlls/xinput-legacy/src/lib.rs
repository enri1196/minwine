//! What minwine's older XInput DLLs share over xinput1_4 (D452): the
//! xinput9_1_0.dll of Windows (D770) and the DirectX redistributable's
//! xinput1_3.dll, xinput1_2.dll and xinput1_1.dll (D852). Each of them
//! exports `XInputGetDSoundAudioDeviceGuids`, which xinput1_4 does not have
//! (Learn, "XInput Versions"); its other exports are entries that jump
//! through the import of xinput1_4's function of the same name.

#![no_std]
#![allow(non_snake_case)]

mod imports;

// For the imports of the DLLs that link this crate.
pub use guest_common::ptr::GuestPtr;
use nt_types::abi::Guid;
pub use nt_types::abi::{XInputBatteryInformation, XInputCapabilities, XInputKeystroke, XInputState, XInputVibration};

const ERROR_BAD_ARGUMENTS: u32 = 160;
const XUSER_MAX_COUNT: u32 = 4;

/// `DWORD XInputGetDSoundAudioDeviceGuids(DWORD dwUserIndex, GUID
/// *pDSoundRenderGuid, GUID *pDSoundCaptureGuid)`: a connected controller
/// has no DirectSound headset under minwine, so both GUIDs are `GUID_NULL`
/// (Learn: "GUID_NULL if no headset is attached"); a disconnected one is
/// xinput1_4's `ERROR_DEVICE_NOT_CONNECTED`. A user index beyond 3 or a
/// NULL pointer is `ERROR_BAD_ARGUMENTS` (inferred).
pub extern "system" fn XInputGetDSoundAudioDeviceGuids(
    index: u32,
    render: GuestPtr<Guid>,
    capture: GuestPtr<Guid>,
) -> u32 {
    if index >= XUSER_MAX_COUNT || render.is_null() || capture.is_null() {
        return ERROR_BAD_ARGUMENTS;
    }
    let mut state = XInputState::default();
    let r = imports::XInputGetState(index, GuestPtr::of(&mut state));
    if r != 0 {
        return r;
    }
    render.write(Guid::default());
    capture.write(Guid::default());
    0
}
