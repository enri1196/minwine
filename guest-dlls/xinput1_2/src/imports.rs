//! Functions imported from our xinput1_4.dll, through the import library
//! guest-build generates from its `exports.def`. The DLL's entries jump
//! through these imports' slots; the wrappers are not called.

guest_common::imports! { "minwine_xinput1_4", raw_xinput1_4;
    fn XInputEnable(enable: u32) -> ();
    fn XInputGetCapabilities(index: u32, flags: u32, caps: u64) -> u32;
    fn XInputGetState(index: u32, state: u64) -> u32;
    fn XInputSetState(index: u32, vibration: u64) -> u32;
}
