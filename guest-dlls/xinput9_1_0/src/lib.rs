//! Our xinput9_1_0.dll (M10 target program, D770): the XInput 9.1.0 functions.
//! On Windows they are the DLL's own code at ordinals 2 to 5 (task29 run
//! r1); here three are entries that jump through the import of xinput1_4's
//! function of the same name (D452), and
//! `XInputGetDSoundAudioDeviceGuids` is answered from xinput1_4's state by
//! the code it shares with xinput1_3, xinput1_2 and xinput1_1
//! (`xinput-legacy`, D852).

#![no_std]
#![allow(non_snake_case)]

#[allow(dead_code)]
mod imports;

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
    XInputGetDSoundAudioDeviceGuids => xinput_legacy::XInputGetDSoundAudioDeviceGuids,
}
