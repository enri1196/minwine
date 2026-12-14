//! Our xinput1_3.dll (M11 a target program, D852): XInput 1.3, which on
//! Windows comes from the DirectX June 2010 redistributable. minwine's is
//! its own DLL over xinput1_4 (D452), at the redistributable's ordinals 2
//! to 8 and 100: seven entries jump through the import of xinput1_4's
//! function of the same name, and `XInputGetDSoundAudioDeviceGuids`, which
//! xinput1_4 does not have, is the code it shares with xinput9_1_0
//! (`xinput-legacy`).

#![no_std]
#![allow(non_snake_case)]

#[allow(dead_code)]
mod imports;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

// Each an assembly label `x13_<name>` that jumps through the import of
// xinput1_4's function of the same name, exported as `<name> =
// x13_<name> @N`: a Rust function of that name would be the import's own
// symbol (D738).
guest_common::own_entry! {
    import "x13_":
    XInputGetState,
    XInputSetState,
    XInputGetCapabilities,
    XInputEnable,
    XInputGetBatteryInformation,
    XInputGetKeystroke,
    XInputGetStateEx,
}

guest_common::own_entry! {
    XInputGetDSoundAudioDeviceGuids => xinput_legacy::XInputGetDSoundAudioDeviceGuids,
}
